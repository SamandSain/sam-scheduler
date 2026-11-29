//! Source-preserving export of a project imported from XML (EXCHANGE-004-XML-TASK-PROFILE).
//!
//! An unchanged project exports the retained XML bytes. After edits through the reviewed
//! route that touch only modelled fields (an activity name, an unstarted activity's
//! duration, a relationship's type or lag, a non-root WBS name or parent), exactly the elements those edits own are rewritten in
//! place and every other byte of the original is kept. Any other change is refused and
//! writes nothing.
use crate::project_import::ImportContext;
use crate::xml::CompatXmlDocument;
use crate::xml_import;
use sam_domain::{sha256, work_time::format_minutes, workspace::ProjectDocument};
use serde::Serialize;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Serialize)]
pub struct XmlEdit {
    pub element: String,
    pub before: String,
    pub after: String,
}
#[derive(Debug, Serialize)]
pub struct XmlExportReport {
    pub profile: &'static str,
    pub source_sha256: String,
    pub sha256: String,
    pub bytes: usize,
    pub unchanged: bool,
    pub edits: Vec<XmlEdit>,
    pub note: &'static str,
    /// X9: what SAM holds for this project but this file does not carry (for example a link between projects whose
    /// Relationship is in the other project's XML, or a local baseline selection).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_written: Vec<String>,
}
pub struct XmlExport {
    pub bytes: Vec<u8>,
    pub report: XmlExportReport,
}

/// X9: several projects' XML joined into one file (`xml_import::packet::merge`).
#[derive(Debug, Serialize)]
pub struct XmlSetExportReport {
    pub sha256: String,
    pub bytes: usize,
    pub projects: Vec<(String, XmlExportReport)>,
    pub notes: Vec<String>,
}
pub struct XmlSetExport {
    pub bytes: Vec<u8>,
    pub report: XmlSetExportReport,
}

/// Join the projects' exports (each from `export`) into one XML. Nothing is written to disk here.
pub fn export_set(parts: Vec<(String, XmlExport)>) -> Result<XmlSetExport> {
    let joined: Vec<(String, Vec<u8>)> = parts.iter().map(|(code, part)| (code.clone(), part.bytes.clone())).collect();
    let (bytes, notes) = xml_import::packet::merge(&joined)?;
    Ok(XmlSetExport {
        report: XmlSetExportReport {
            sha256: sha256(&bytes),
            bytes: bytes.len(),
            projects: parts.into_iter().map(|(code, part)| (code, part.report)).collect(),
            notes,
        },
        bytes,
    })
}

const NOTE: &str = "Only the elements named in edits changed; every other byte is the imported file. Dates and float in the file are the imported ones: SAM does not write calculated dates into XML yet, so they are recalculated when the file is scheduled again.";

fn child(d: &CompatXmlDocument, parent: usize, name: &str) -> Option<usize> {
    d.kids(parent).iter().copied().find(|&k| d.compat_name(k) == Some(name))
}
fn text(d: &CompatXmlDocument, parent: usize, name: &str) -> Option<String> {
    child(d, parent, name).filter(|&k| d.plain_leaf(k) && !d.is_nil(k)).map(|k| d.text_of(k).to_owned())
}
fn xml_text(text: &str, cdata: bool) -> Result<String> {
    if text.contains(['\t', '\r', '\n', '\0']) || !text.chars().all(|c| matches!(c, '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')) {
        return Err(format!("The text {text:?} cannot be written into XML (tab, line break or a character XML does not allow). Nothing was written."));
    }
    Ok(if cdata {
        format!("<![CDATA[{}]]>", text.replace("]]>", "]]]]><![CDATA[>"))
    } else {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    })
}

struct Patch {
    start: usize,
    end: usize,
    with: String,
    edit: XmlEdit,
}
fn replace_text(d: &CompatXmlDocument, node: usize, new: &str, element: String, patches: &mut Vec<Patch>) -> Result<()> {
    let (start, end, cdata) = d.content_span(node)?;
    let before = d.text_of(node).to_owned();
    if before == new {
        return Ok(());
    }
    patches.push(Patch { start, end, with: xml_text(new, cdata)?, edit: XmlEdit { element, before, after: new.to_owned() } });
    Ok(())
}

/// A date leaf the standard behaviour writes as `xsi:nil` when empty: a value replaces the whole element with
/// a text element of the same name, no value with a nil element; an unchanged value writes nothing.
fn replace_leaf(d: &CompatXmlDocument, xml: &[u8], node: usize, new: Option<&str>, nil_prefix: &str, element: String, patches: &mut Vec<Patch>) -> Result<()> {
    let before = if d.is_nil(node) { String::new() } else { d.text_of(node).to_owned() };
    if before == new.unwrap_or_default() {
        return Ok(());
    }
    if !d.is_nil(node) && let Some(value) = new {
        return replace_text(d, node, value, element, patches);
    }
    let (start, end) = d.span_of(node);
    let tag: String = xml[start + 1..end]
.iter()
.take_while(|b| !b.is_ascii_whitespace() && **b != b'/' && **b != b'>')
.map(|&b| b as char)
.collect();
    let with = match new {
        Some(value) => format!("<{tag}>{}</{tag}>", xml_text(value, false)?),
        None => format!("<{tag} {nil_prefix}:nil=\"true\" />"),
    };
    patches.push(Patch { start, end, with, edit: XmlEdit { element, before, after: new.unwrap_or_default().to_owned() } });
    Ok(())
}

/// The prefix the file declares for the XML Schema instance namespace (the standard behaviour writes `xsi`).
fn schema_instance_prefix(xml: &[u8]) -> String {
    let text = String::from_utf8_lossy(xml);
    let marker = "=\"http://www.w3.org/2001/XMLSchema-instance\"";
    text.find(marker)
.and_then(|at| text[..at].rfind("xmlns:").map(|from| text[from + 6..at].to_owned()))
.filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
.unwrap_or_else(|| "xsi".to_owned())
}

/// Write `patches` into `xml` (the offsets are those of the parse the patches came from).
fn apply_patches(xml: &[u8], mut patches: Vec<Patch>) -> Vec<u8> {
    patches.sort_by_key(|p| std::cmp::Reverse(p.start));
    let mut out = xml.to_vec();
    for p in &patches {
        out.splice(p.start..p.end, p.with.bytes());
    }
    out
}

/// the renamed project names the new ID). The project's `Id` element is rewritten in the working copy of the XML (the
/// ObjectIds that every link and reference use stay), and the working copy is read back from the rewritten file.
/// Returns the new working source; the project (not yet renamed in `doc`) is read by its old ID.
pub fn rename_project_source(doc: &ProjectDocument, new: &str) -> Result<sam_domain::workspace::XerSource> {
    let source = doc.source_xer.as_ref().ok_or("This project has no attached source schedule")?;
    let xml = xml_import::retained_xml(source)?.ok_or("This project did not come from XML.")?;
    let old = doc.input.project.id.as_str();
    let d = CompatXmlDocument::parse(xml.clone())?;
    let project = xml_import::packet::main_project(&d).ok_or("The retained XML holds no Project")?;
    let id = child(&d, project, "Id").ok_or("The retained XML's Project has no Id element")?;
    if d.text_of(id).trim() != old {
        return Err(format!("The retained XML names the project {}, not {old}, so SAM cannot carry the new Project ID into it.", d.text_of(id).trim()));
    }
    let taken = d.kids(0).iter().copied().any(|k| d.compat_name(k) == Some("Project") && text(&d, k, "Id").is_some_and(|other| other.trim() == new));
    if taken {
        return Err(format!("The retained XML already has a project with the ID {new}, and SAM reads that file's projects by their IDs."));
    }
    let mut patches = vec![];
    let (start, end, cdata) = d.content_span(id)?;
    patches.push(Patch { start, end, with: xml_text(new, cdata)?, edit: XmlEdit { element: "Project/Id".into(), before: old.to_owned(), after: new.to_owned() } });
    let out = apply_patches(&xml, patches);
    let read = xml_import::project_only(out, ImportContext::from_settings(&doc.settings), true)?.document;
    if read.input.project.id != new {
        return Err("The rewritten XML did not read back under the new Project ID, so SAM cannot carry it into the file.".into());
    }
    read.source_xer.ok_or_else(|| "The rewritten XML kept no source".to_owned())
}

/// A new code for WBS element `id` of a project that keeps its XML: the element's `Code` is rewritten
/// in the working copy and the working copy is read back from it, where the element is named by the new code. Refused
/// when the element is named by its path (its code repeats elsewhere in the file) or the new code is in the file.
/// Returns the new working source; `doc` is not changed.
pub fn rename_wbs_source(doc: &ProjectDocument, id: &str, new: &str) -> Result<sam_domain::workspace::XerSource> {
    let source = doc.source_xer.as_ref().ok_or("This project has no attached source schedule")?;
    let xml = xml_import::retained_xml(source)?.ok_or("This project did not come from XML.")?;
    let context = ImportContext::from_settings(&doc.settings);
    let imported = xml_import::project_only(xml.clone(), context.clone(), true)?;
    let object = imported.wbs_identities.iter().find(|(_, sam)| sam.as_str() == id).map(|(source, _)| source.clone())
.ok_or_else(|| format!("WBS {id} has no element in the retained XML"))?;
    let d = CompatXmlDocument::parse(xml.clone())?;
    let project = xml_import::packet::main_project(&d).ok_or("The retained XML holds no Project")?;
    let wbs: Vec<usize> = d.kids(project).iter().copied().filter(|&k| d.compat_name(k) == Some("WBS")).collect();
    let node = wbs.iter().copied().find(|&n| text(&d, n, "ObjectId").is_some_and(|o| o.trim() == object))
.ok_or("The retained XML has no matching WBS")?;
    let code = child(&d, node, "Code").ok_or("The WBS element has no Code")?;
    if d.text_of(code).trim() != id {
        return Err(format!("WBS {id} is named by its path through its parents, because its code repeats elsewhere in the file, which is allowed; SAM cannot yet give it a new code in the original XML."));
    }
    if wbs.iter().any(|&n| text(&d, n, "Code").is_some_and(|c| c.trim() == new)) {
        return Err(format!("The original XML already has a WBS element coded {new}, which would make SAM name the elements by their paths."));
    }
    let (start, end, cdata) = d.content_span(code)?;
    let patch = Patch { start, end, with: xml_text(new, cdata)?, edit: XmlEdit { element: format!("WBS[{id}]/Code"), before: id.to_owned(), after: new.to_owned() } };
    let out = apply_patches(&xml, vec![patch]);
    let read = xml_import::project_only(out, context, true)?;
    if read.wbs_identities.get(&object).map(String::as_str) != Some(new) {
        return Err(format!("The rewritten XML did not read back with WBS {id} coded {new}, so SAM cannot carry the new code into the file."));
    }
    read.document.source_xer.ok_or_else(|| "The rewritten XML kept no source".to_owned())
}

/// `calculated` is true when SAM holds a calculation for the project: its dates cannot be written yet.
pub fn export(doc: &ProjectDocument, calculated: bool) -> Result<XmlExport> {
    let source = doc.source_xer.as_ref().ok_or("This project has no attached source schedule")?;
    if sha256(&source.bytes) != source.sha256 {
        return Err("The attached source schedule failed its checksum check".into());
    }
    let xml = xml_import::retained_xml(source)?.ok_or("This project did not come from XML. Use the XER exports.")?;
    let source_sha = sha256(&xml);
    let imported = xml_import::project_only(xml.clone(), ImportContext::from_settings(&doc.settings), true)?;
    let original = imported.document;
    if original.source_xer.as_ref().map(|s| &s.bytes) != Some(&source.bytes) {
        return Err("The retained source no longer matches the imported XML, so SAM cannot write it back. Nothing was written.".into());
    }
    // Detect the supported edits.
    let mut expected = original.clone();
    // A new Project ID or WBS code rewrites the working XML (so its hash); the project keeps its case identity.
    expected.input.case_id.clone_from(&doc.input.case_id);
    let mut hierarchy = doc.input.clone();
    let reparented = crate::source_names::normalize_wbs_parents(&mut hierarchy, &original.input)?;
    if reparented {
        for (old, edited) in expected.input.wbs.iter_mut().zip(&doc.input.wbs) {
            if old.id != edited.id { return Err("The retained XML requires WBS identities in their original order.".into()); }
            old.parent.clone_from(&edited.parent);
        }
    }
    let renamed_wbs = doc.wbs_names != original.wbs_names;
    if renamed_wbs {
        for wbs in original.input.wbs.iter().filter(|wbs| wbs.parent.is_some()) {
            let name = doc.wbs_names.get(&wbs.id).ok_or("A WBS name is missing")?;
            expected.wbs_names.insert(wbs.id.clone(), name.clone());
        }
    }
    let ids: Vec<&str> = doc.input.activities.iter().map(|a| a.id.as_str()).collect();
    let was: Vec<&str> = original.input.activities.iter().map(|a| a.id.as_str()).collect();
    if ids != was {
        return Err("Added, deleted, renumbered or reordered activities cannot be written into XML yet. Nothing was written.".into());
    }
    let mut names: Vec<(String, String, String)> = vec![];
    let mut durations: Vec<(String, i64, i64)> = vec![];
    for (new, old) in doc.input.activities.iter().zip(&original.input.activities) {
        if doc.activity_names.get(&new.id) != original.activity_names.get(&new.id) {
            let (a, b) = (original.activity_names.get(&new.id).cloned().unwrap_or_default(), doc.activity_names.get(&new.id).cloned().unwrap_or_default());
            names.push((new.id.clone(), a, b));
        }
        if new.duration_hours != old.duration_hours || new.remaining_duration_hours != old.remaining_duration_hours {
            if !crate::source_schedule::unstarted_task(old) || !crate::source_schedule::unstarted_task(new) {
                return Err(format!("Activity {}: only the duration of an unstarted task can be written into XML. Nothing was written.", new.id));
            }
            durations.push((new.id.clone(), i64::from(old.duration_hours.minutes()), i64::from(new.duration_hours.minutes())));
        }
    }
    let rel_key = |r: &sam_domain::schedule::Relationship| (r.predecessor.clone(), r.successor.clone());
    let (nk, ok): (Vec<_>, Vec<_>) = (doc.input.relationships.iter().map(rel_key).collect(), original.input.relationships.iter().map(rel_key).collect());
    if nk != ok {
        return Err("Added, deleted or retargeted relationships cannot be written into XML yet. Nothing was written.".into());
    }
    let relationship_edits: Vec<_> = doc.input.relationships.iter().zip(&original.input.relationships)
.filter(|(new, old)| new.lag_hours != old.lag_hours || new.relationship_type != old.relationship_type).collect();
    for (id, _, new) in &names {
        expected.activity_names.insert(id.clone(), new.clone());
    }
    for (a, b) in expected.input.activities.iter_mut().zip(&doc.input.activities) {
        a.duration_hours = b.duration_hours;
        a.remaining_duration_hours = b.remaining_duration_hours;
    }
    for (a, b) in expected.input.relationships.iter_mut().zip(&doc.input.relationships) {
        a.lag_hours = b.lag_hours;
        a.relationship_type.clone_from(&b.relationship_type);
    }
    // X9: a part of a multi-project packet keeps its relationships to the other projects in the XML; they must
    // be unchanged in SAM. Links held by the other project's XML are reported, not written.
    let not_written = xml_import::packet::check_links(&xml, &doc.interproject_relationships)?;
    expected.interproject_relationships.clone_from(&doc.interproject_relationships);
    let mut compared = doc.clone();
    // file). A document that never read them keeps the file's.
    // retained file: top-down edits need a native document).
    if let (Ok(mut own), Ok(file)) = (sam_domain::top_down::read(&compared), sam_domain::top_down::read(&expected))
        && own.activity_weights.is_empty()
        && !file.activity_weights.is_empty()
    {
        own.activity_weights = file.activity_weights;
        compared.top_down = sam_domain::top_down::record(&own)?;
    }
    let technique = |v: &serde_json::Value| v["kind"] == "sam_wbs_ev_technique_v1";
    if !compared.finance.iter().any(technique) {
        let file: Vec<serde_json::Value> = expected.finance.iter().filter(|v| technique(v)).cloned().collect();
        let rest = std::mem::take(&mut compared.finance);
        compared.finance = file.into_iter().chain(rest).collect();
    }
    // the file's; otherwise each element whose values changed is written into its WBS element (the project's own
    // element's anticipated dates into the Project element). An empty map and no map say the same thing here.
    if compared.wbs_details.is_none() {
        compared.wbs_details.clone_from(&expected.wbs_details);
    }
    compared.wbs_details = compared.wbs_details.filter(|m| !m.is_empty());
    expected.wbs_details = expected.wbs_details.filter(|m| !m.is_empty());
    let details_changed: Vec<(String, sam_domain::wbs_details::WbsDetails)> = doc
.input
.wbs
.iter()
.map(|w| (w.id.clone(), compared.wbs_details.as_ref().and_then(|m| m.get(&w.id)).cloned().unwrap_or_default()))
.filter(|(id, now)| expected.wbs_details.as_ref().and_then(|m| m.get(id)).cloned().unwrap_or_default() != *now)
.collect();
    expected.wbs_details.clone_from(&compared.wbs_details);
    if let Some(record) = compared.project_record.as_mut() {
        if !record.imported_responsible_managers.is_empty()
            && record.responsible_managers == record.imported_responsible_managers
        {
            // These aliases represent the untouched OBSObjectId values already in the XML.
            record.responsible_managers.clear();
            record.imported_responsible_managers.clear();
            if *record == sam_domain::project_record::ProjectRecord::default()
                && expected.project_record.is_none()
            {
                compared.project_record = None;
            }
        }
    }
    let (have, want) = (serde_json::to_value(&compared).map_err(|e| e.to_string())?, serde_json::to_value(&expected).map_err(|e| e.to_string())?);
    if have != want {
        let key = have.as_object().zip(want.as_object()).and_then(|(h, w)| {
            let mut keys: Vec<&String> = h.keys().chain(w.keys()).collect();
            keys.sort();
            keys.dedup();
            keys.into_iter().find(|k| h.get(*k) != w.get(*k)).cloned()
        });
        return Err(format!("This project changed in a way XML export cannot carry yet ({}). Only activity names, unstarted durations, relationship types and lags, non-root WBS names and parents, and WBS status and anticipated dates can be written. Nothing was written.", key.unwrap_or_else(|| "document".into())));
    }
    if names.is_empty() && durations.is_empty() && relationship_edits.is_empty() && !reparented && !renamed_wbs && details_changed.is_empty() {
        return Ok(XmlExport {
            report: XmlExportReport { profile: xml_import::PROFILE, source_sha256: source_sha.clone(), sha256: source_sha, bytes: xml.len(), unchanged: true, edits: vec![], note: NOTE, not_written },
            bytes: xml,
        });
    }
    if calculated {
        return Err("SAM holds a calculated schedule for this project, and its dates cannot be written into XML yet. Nothing was written.".into());
    }
    // Locate and patch.
    let d = CompatXmlDocument::parse(xml.clone())?;
    let project = xml_import::packet::main_project(&d).ok_or("The retained XML holds no Project")?;
    let activity = |id: &str| d.kids(project).iter().copied().find(|&k| d.compat_name(k) == Some("Activity") && text(&d, k, "Id").as_deref() == Some(id));
    let mut patches: Vec<Patch> = vec![];
    if reparented || renamed_wbs {
        let source_ids: BTreeMap<_, _> = imported.wbs_identities.iter().map(|(source, sam)| (sam.as_str(), source.as_str())).collect();
        for (old, edited) in original.input.wbs.iter().zip(&doc.input.wbs).filter(|(old, _)| old.parent.is_some()) {
            let name_changed = original.wbs_names.get(&old.id) != doc.wbs_names.get(&old.id);
            let parent_changed = old.parent != edited.parent;
            if !name_changed && !parent_changed { continue; }
            let source_id = source_ids.get(old.id.as_str()).ok_or("A retained WBS identity is missing")?;
            let node = d.kids(project).iter().copied().find(|&n| d.compat_name(n) == Some("WBS")
                && text(&d, n, "ObjectId").is_some_and(|id| id.trim() == *source_id)).ok_or("The retained XML has no matching WBS")?;
            if name_changed {
                let element = child(&d, node, "Name").ok_or("WBS Name is missing")?;
                replace_text(&d, element, &doc.wbs_names[&old.id], format!("WBS[{}]/Name", old.id), &mut patches)?;
            }
            if parent_changed {
                let parent = edited.parent.as_deref().and_then(|id| source_ids.get(id)).ok_or("A retained parent WBS identity is missing")?;
                let element = child(&d, node, "ParentObjectId").ok_or("The original WBS omits ParentObjectId. Keep this edit in SAM.")?;
                replace_text(&d, element, parent, format!("WBS[{}]/ParentObjectId", old.id), &mut patches)?;
            }
        }
    }
    if !details_changed.is_empty() {
        let source_ids: BTreeMap<_, _> = imported.wbs_identities.iter().map(|(source, sam)| (sam.as_str(), source.as_str())).collect();
        let root = doc.input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.as_str());
        let nil_prefix = schema_instance_prefix(&xml);
        for (id, now) in &details_changed {
            let node = if Some(id.as_str()) == root {
                project
            } else {
                let source_id = source_ids.get(id.as_str()).ok_or("A retained WBS identity is missing")?;
                d.kids(project).iter().copied().find(|&n| d.compat_name(n) == Some("WBS")
                    && text(&d, n, "ObjectId").is_some_and(|o| o.trim() == *source_id)).ok_or("The retained XML has no matching WBS")?
            };
            if Some(id.as_str()) != root {
                let element = child(&d, node, "Status").ok_or("The original WBS omits Status. Keep this edit in SAM.")?;
                replace_text(&d, element, now.status.label(), format!("WBS[{id}]/Status"), &mut patches)?;
            }
            for (name, value) in [("AnticipatedStartDate", &now.anticipated_start), ("AnticipatedFinishDate", &now.anticipated_finish)] {
                let element = child(&d, node, name).ok_or_else(|| format!("The original WBS element omits {name}. Keep this edit in SAM."))?;
                let xml_value = value.as_deref().map(|v| format!("{}T{}:00", &v[..10], &v[11..]));
                replace_leaf(&d, &xml, element, xml_value.as_deref(), &nil_prefix, format!("WBS[{id}]/{name}"), &mut patches)?;
            }
        }
    }
    for (id, _, new) in &names {
        let a = activity(id).ok_or_else(|| format!("Activity {id} is not in the retained XML"))?;
        let n = child(&d, a, "Name").ok_or("Activity Name is missing")?;
        replace_text(&d, n, new, format!("Activity[{id}]/Name"), &mut patches)?;
    }
    for (id, old, new) in &durations {
        let a = activity(id).ok_or_else(|| format!("Activity {id} is not in the retained XML"))?;
        // The standard behaviour recomputes an assigned activity's units and costs from its duration, and SAM cannot write those.
        if let Some(object_id) = text(&d, a, "ObjectId") {
            let assigned = d.kids(project).iter().any(|&k| d.compat_name(k) == Some("ResourceAssignment") && text(&d, k, "ActivityObjectId").as_deref() == Some(object_id.as_str()));
            if assigned {
                return Err(format!("Activity {id}: its duration cannot be written into XML because the activity holds resource assignments whose units and costs would be recalculated. Nothing was written."));
            }
        }
        let text_of = |name: &str| text(&d, a, name).ok_or_else(|| format!("Activity {id}: {name} is missing"));
        let (planned, remaining, complete) = (text_of("PlannedDuration")?, text_of("RemainingDuration")?, text_of("AtCompletionDuration")?);
        let minutes = |t: &str, n: &str| crate::precision::exact_minutes(t, &format!("Activity {id} {n}"));
        if minutes(&planned, "PlannedDuration")? != *old || minutes(&remaining, "RemainingDuration")? != *old || minutes(&complete, "AtCompletionDuration")? != *old {
            return Err(format!("Activity {id}: PlannedDuration, RemainingDuration and AtCompletionDuration differ in the retained XML, so SAM cannot tell which to rewrite. Nothing was written."));
        }
        let new_text = format_minutes(*new);
        for name in ["PlannedDuration", "RemainingDuration", "AtCompletionDuration"] {
            let n = child(&d, a, name).ok_or("Duration element is missing")?;
            replace_text(&d, n, &new_text, format!("Activity[{id}]/{name}"), &mut patches)?;
        }
    }
    if !relationship_edits.is_empty() {
        let mut object_of: BTreeMap<String, String> = BTreeMap::new();
        for &k in d.kids(project) {
            if d.compat_name(k) == Some("Activity") {
                if let (Some(id), Some(oid)) = (text(&d, k, "Id"), text(&d, k, "ObjectId")) {
                    object_of.insert(id, oid);
                }
            }
        }
        for (new, old) in relationship_edits {
            let (pred, succ) = (&new.predecessor, &new.successor);
            let (po, so) = (object_of.get(pred), object_of.get(succ));
            if po.is_none() || so.is_none() { return Err("Relationship endpoints are missing from the retained XML. Nothing was written.".into()); }
            let found: Vec<usize> = d.kids(project).iter().copied().filter(|&k| {
                d.compat_name(k) == Some("Relationship")
                    && text(&d, k, "PredecessorActivityObjectId").as_ref() == po
                    && text(&d, k, "SuccessorActivityObjectId").as_ref() == so
            }).collect();
            let [r] = found.as_slice() else {
                return Err(format!("Relationship {pred} to {succ} is not unique in the retained XML. Nothing was written."));
            };
            if new.lag_hours != old.lag_hours {
                let n = child(&d, *r, "Lag").ok_or("Relationship Lag is missing")?;
                replace_text(&d, n, &format_minutes(i64::from(new.lag_hours.minutes())), format!("Relationship[{pred}->{succ}]/Lag"), &mut patches)?;
            }
            if new.relationship_type != old.relationship_type {
                let code = format!("PR_{}", new.relationship_type);
                let value = xml_import::RELATIONSHIP_TYPES.iter().find(|(_, key)| *key == code)
.map(|(name, _)| *name).ok_or("Unsupported relationship type")?;
                let n = child(&d, *r, "Type").ok_or("Relationship Type is missing")?;
                replace_text(&d, n, value, format!("Relationship[{pred}->{succ}]/Type"), &mut patches)?;
            }
        }
    }
    patches.sort_by_key(|p| std::cmp::Reverse(p.start));
    let mut out = xml.clone();
    for p in &patches {
        out.splice(p.start..p.end, p.with.bytes());
    }
    // The patched file must read back as exactly the edited project.
    let mut check = xml_import::project_only(out.clone(), ImportContext::from_settings(&doc.settings), false)?.document;
    check.input.case_id = doc.input.case_id.clone();
    check.source_xer = doc.source_xer.clone();
    check.interproject_relationships.clone_from(&doc.interproject_relationships);
    // An unstarted task read from XML has no separate remaining duration; the edited project may state it equal
    // to the duration, which is the same thing.
    for (c, d) in check.input.activities.iter_mut().zip(&doc.input.activities) {
        if c.remaining_duration_hours.is_none() && c.duration_hours == d.duration_hours && d.remaining_duration_hours == Some(d.duration_hours) {
            c.remaining_duration_hours = d.remaining_duration_hours;
        }
    }
    let back = serde_json::to_value(&check).map_err(|e| e.to_string())?;
    if back != have {
        // Name the first field that differs, so the refusal says what XML could not carry.
        let at = first_difference(&have, &back, String::new()).unwrap_or_default();
        return Err(format!("The edited XML did not read back as the edited project (first difference at {at}). Nothing was written."));
    }
    patches.reverse();
    Ok(XmlExport {
        report: XmlExportReport {
            profile: xml_import::PROFILE,
            source_sha256: source_sha,
            sha256: sha256(&out),
            bytes: out.len(),
            unchanged: false,
            edits: patches.into_iter().map(|p| p.edit).collect(),
            note: NOTE,
            not_written,
        },
        bytes: out,
    })
}

/// The JSON path of the first value that differs between two documents.
fn first_difference(a: &serde_json::Value, b: &serde_json::Value, path: String) -> Option<String> {
    use serde_json::Value;
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().find_map(|k| match (x.get(k), y.get(k)) {
                (Some(p), Some(q)) => first_difference(p, q, format!("{path}/{k}")),
                _ => Some(format!("{path}/{k}")),
            })
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| first_difference(p, q, format!("{path}/{i}")))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: {a} became {b}")),
    }
}
