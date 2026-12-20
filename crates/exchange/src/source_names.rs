//! Patch supported project dates, WBS parents and names in retained raw source.
//! Numeric identities, other references, unknown data and imported results are retained.
use crate::{TextEncoding, XerDocument, project_import};
use sam_domain::{sha256, workspace::{ProjectDocument, XerSource}};
use sam_domain::workspace::ProjectState;
use serde_json::Value;
use serde::Serialize;
use std::collections::BTreeMap;

pub const PROFILE: &str = "xer-preserved-name-edits-v1";
pub const REQUIRED_UNCHANGED: &str = "IDs, activity/WBS sets and activity membership, activity dates, durations, relationships, calendars and XER scheduling options must match the original import.";
type Result<T> = std::result::Result<T, String>;
pub(crate) type Cell = (usize, usize, usize);

#[derive(Debug, Serialize)]
pub struct NameEdit {
    pub table: String,
    pub source_id: String,
    pub code: String,
    pub field: String,
    pub before: String,
    pub after: String,
}
#[derive(Debug, Serialize)]
pub struct ExportReport {
    pub profile: &'static str,
    pub encoding: String,
    pub source_sha256: String,
    pub sha256: String,
    pub bytes: usize,
    pub edits: Vec<NameEdit>,
    pub warnings: Vec<String>,
}
pub struct Export {
    pub bytes: Vec<u8>,
    pub report: ExportReport,
}

/// Retarget the working project slice while keeping the complete archive intact.
pub fn restore_project_source(doc: &mut ProjectDocument, destination: &str, name: &str) -> Result<()> {
    let Some(source) = &doc.source_xer else { return Ok(()) };
    let owner_id = &doc.input.project.id;
    let (xer, source_id) = crate::retained_project(source, Some(owner_id))?;
    let archive = doc.original_source_xer.as_ref().unwrap_or(source);
    let packet = crate::retained_packet(archive)?;
    project_import::archive_project_code(packet.table("PROJECT")?, &source_id, destination)?;
    let (held, held_encoding, encoding) = working_bytes(source, &[destination, name])?;
    let project_index = xer.tables.iter().position(|table| table.name == "PROJECT")
.ok_or("The working XER has no PROJECT table")?;
    let wbs_index = xer.tables.iter().position(|table| table.name == "PROJWBS")
.ok_or("The working XER has no PROJWBS table")?;
    let project = &xer.tables[project_index];
    let wbs = &xer.tables[wbs_index];
    let root_flag = wbs.field("proj_node_flag")?;
    let roots: Vec<_> = wbs.rows.iter().enumerate().filter(|(_, row)| row[root_flag] == "Y").collect();
    let [(root_index, root_row)] = roots.as_slice() else {
        return Err("Restore requires one project-root WBS in the working XER".into());
    };
    if root_row[wbs.field("proj_id")?] != source_id {
        return Err("The working XER root belongs to a different project".into());
    }
    let root = doc.input.wbs.iter().find(|wbs| wbs.parent.is_none())
.ok_or("The baseline has no project-root WBS")?;
    let cells = BTreeMap::from([
        ((project_index, 0, project.field("proj_short_name")?), encode_name(destination, 40, encoding)?),
        ((wbs_index, *root_index, wbs.field("wbs_name")?), encode_name(name, crate::MAX_WBS_NAME, encoding)?),
    ]);
    let bytes = patch_cells(&held, &cells)?;
    if bytes.len() > project_import::MAX_SOURCE_BYTES {
        return Err("Restored working XER exceeds the import size limit".into());
    }
    let working = XerSource { sha256: sha256(&bytes), bytes, encoding: held_encoding };
    doc.original_source_xer = Some(archive.clone());
    doc.source_xer = Some(working);
    doc.wbs_names.insert(root.id.clone(), name.into());
    Ok(())
}

/// "You can type a new unique ID"). The original file is kept byte for byte as the archive (`original_source_xer`);
/// the working copy names the new ID in its PROJECT record and, as codes the project's WBS node with the Project
/// ID, in that node's code. Every reader of the working copy then finds the project by its new ID, and the retained
/// write-back writes it, as the standard behaviour exports a renamed project. Returns the Project ID the original file gives this project
/// (its archive code), so the caller can record it.
pub fn rename_project_source(doc: &mut ProjectDocument, new: &str) -> Result<String> {
    let Some(source) = &doc.source_xer else { return Err("This project keeps no source file".into()) };
    if crate::xml_import::retained_xml(source)?.is_some() {
        return Err("This project keeps its original XML file, which SAM writes back by its Project Id; SAM cannot carry a new Project ID into it yet.".into());
    }
    let old = doc.input.project.id.clone();
    let (xer, source_id) = crate::retained_project(source, Some(&old))?;
    let archive = doc.original_source_xer.as_ref().unwrap_or(source);
    let packet = crate::retained_packet(archive)?;
    let projects = packet.table("PROJECT")?;
    let archive_code = project_import::archive_project_code(projects, &source_id, &old)?.to_owned();
    // The new ID may not be another project's ID in the original file (the standard behaviour keeps Project IDs unique).
    project_import::archive_project_code(projects, &source_id, new)?;
    let (held, held_encoding, encoding) = working_bytes(source, &[new])?;
    let project_index = xer.tables.iter().position(|table| table.name == "PROJECT").ok_or("The working XER has no PROJECT table")?;
    let project = &xer.tables[project_index];
    let mut cells = BTreeMap::from([((project_index, 0, project.field("proj_short_name")?), encode_name(new, 40, encoding)?)]);
    if let Some(wbs_index) = xer.tables.iter().position(|table| table.name == "PROJWBS") {
        let wbs = &xer.tables[wbs_index];
        let (flag, code, owner) = (wbs.field("proj_node_flag")?, wbs.field("wbs_short_name")?, wbs.field("proj_id")?);
        for (ri, row) in wbs.rows.iter().enumerate() {
            if row[flag] == "Y" && row[owner] == source_id && row[code] == old {
                cells.insert((wbs_index, ri, code), encode_name(new, 40, encoding)?);
            }
        }
    }
    let bytes = patch_cells(&held, &cells)?;
    if bytes.len() > project_import::MAX_SOURCE_BYTES {
        return Err("The working XER with the new Project ID exceeds the import size limit".into());
    }
    let working = XerSource { sha256: sha256(&bytes), bytes, encoding: held_encoding };
    doc.original_source_xer = Some(archive.clone());
    doc.source_xer = Some(working);
    Ok(archive_code)
}

/// The Project IDs (`proj_short_name`) the project's retained files give their projects, original and working copy
///.
pub fn archive_project_codes(doc: &ProjectDocument) -> Result<Vec<String>> {
    let mut codes = Vec::new();
    for source in [&doc.original_source_xer, &doc.source_xer].into_iter().flatten() {
        if crate::xml_import::retained_xml(source)?.is_some() {
            continue;
        }
        let packet = crate::retained_packet(source)?;
        let projects = packet.table("PROJECT")?;
        let name = projects.field("proj_short_name")?;
        codes.extend(projects.rows.iter().map(|row| row[name].clone()));
    }
    codes.sort();
    codes.dedup();
    Ok(codes)
}

/// A new working ID with the original archive and source mapping intact.
pub fn carry_working_project(doc: &mut ProjectDocument, new: &str) -> Result<()> {
    let old = doc.input.project.id.clone();
    let retained_xml = match &doc.source_xer {
        Some(source) => crate::xml_import::retained_xml(source)
.map_err(|e| format!("Project {old}: {e} Nothing was changed."))?
.is_some(),
        None => false,
    };
    if retained_xml {
        let working = crate::xml_export::rename_project_source(doc, new)
.map_err(|e| format!("Project {old}: {e} Nothing was changed."))?;
        doc.source_xer = Some(working);
    } else if doc.source_xer.is_some() {
        let file_code = rename_project_source(doc, new)
.map_err(|e| format!("Project {old}: {e} Nothing was changed."))?;
        carry_source_project_id(doc, &old, new, Some(&file_code))?;
    }
    Ok(())
}

/// Carry the mapping between a project's original source and its current ID.
pub fn carry_source_project_id(doc: &mut ProjectDocument, old: &str, new: &str, own: Option<&str>) -> Result<bool> {
    let mapped = doc.source_project_ids.iter().find(|(_, sam)| sam.as_str() == old).map(|(file, _)| file.clone());
    let file_code = match (mapped, own) {
        (Some(file), _) => file,
        (None, Some(code)) if code == old => code.to_owned(),
        (None, Some(_)) => return Ok(false),
        (None, None) => {
            let codes = archive_project_codes(doc)?;
            if !codes.iter().any(|code| code == old) || doc.source_project_ids.contains_key(old) {
                return Ok(false);
            }
            old.to_owned()
        }
    };
    // Another project of the file has the new ID there: SAM would read two of the file's projects as `new`.
    if own.is_none() {
        let codes = archive_project_codes(doc)?;
        if codes.iter().any(|code| code == new && *code != file_code) && !doc.source_project_ids.contains_key(new) {
            return Err(format!(
                "Project {}'s original source file has another project with the ID {new}, and SAM reads that file's projects by their IDs. Nothing was changed.",
                doc.input.project.id,
));
        }
    }
    doc.source_project_ids.remove(&file_code);
    if file_code != new {
        doc.source_project_ids.insert(file_code, new.to_owned());
    }
    Ok(true)
}

/// {"subject": "project", "subject_id": <Project ID>}: the project's own codes and fields.
pub fn carry_project_subjects(value: &mut Value, old: &str, new: &str) {
    match value {
        Value::Object(map) => {
            if map.get("subject").and_then(Value::as_str) == Some("project")
                && map.get("subject_id").and_then(Value::as_str) == Some(old)
            {
                map.insert("subject_id".into(), Value::String(new.to_owned()));
            }
            for child in map.values_mut() {
                carry_project_subjects(child, old, new);
            }
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| carry_project_subjects(row, old, new)),
        _ => {}
    }
}

/// Saved Level settings of an open project group name its members. True when anything changed.
pub fn carry_leveling_options(state: &mut ProjectState, old: &str, new: &str) -> bool {
    let Some(group) = state.leveling_options.as_mut().and_then(|o| o.open_group.as_mut()) else { return false };
    let mut changed = false;
    if group.options_from == old {
        group.options_from = new.to_owned();
        changed = true;
    }
    if group.member_ids.iter().any(|id| id == old) {
        for id in &mut group.member_ids {
            if id == old {
                *id = new.to_owned();
            }
        }
        group.member_ids.sort();
        changed = true;
    }
    changed
}

/// Baseline capsules keep their snapshot bytes (their ID is its digest); the Project ID they were captured under is
/// recorded beside them (`captured_as`) when it differs from the project they now belong to. `own`: the renamed
/// project's own state, whose own capsules (no `inherited_from`) were captured under `old`. Returns how many capsules
/// of another project that were restored from `old` now name `new`.
pub fn carry_baselines(state: &mut ProjectState, old: &str, new: &str, own: bool) -> Result<usize> {
    let owner_after = if own { new.to_owned() } else { state.document.input.project.id.clone() };
    let owner_before = if own { old.to_owned() } else { owner_after.clone() };
    let mut restored = 0;
    for (id, capsule) in state.baselines.iter_mut() {
        if capsule.converted_from.as_deref() == Some(old) {
            return Err(format!("Baseline {id} was converted from project {old}, which is archived and keeps its ID. Nothing was changed."));
        }
        let readable = capsule.verify(id, &owner_before).is_ok();
        let mine = capsule.inherited_from.is_none() && own;
        let from_old = capsule.inherited_from.as_deref() == Some(old);
        if !mine && !from_old {
            continue;
        }
        let captured = capsule.captured_as.clone().unwrap_or_else(|| old.to_owned());
        if from_old {
            capsule.inherited_from = Some(new.to_owned());
            restored += 1;
        }
        capsule.captured_as = (captured != new).then_some(captured);
        // A capsule that was readable must stay readable; an unreadable one stays as it was (export only).
        if readable && let Err(e) = capsule.verify(id, &owner_after) {
            return Err(format!("Baseline {id} could not follow the new Project ID ({e}). Nothing was changed."));
        }
    }
    Ok(restored)
}

fn value(v: &impl Serialize) -> Result<serde_json::Value> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// Validate a changed hierarchy and normalize only its parent references for the
/// existing full-input comparison. WBS identities and record order stay fixed.
pub(crate) fn normalize_wbs_parents(current: &mut sam_domain::schedule::ProjectSnapshot, baseline: &sam_domain::schedule::ProjectSnapshot) -> Result<bool> {
    let originals: BTreeMap<_, _> = baseline.wbs.iter().map(|w| (w.id.as_str(), w.parent.as_deref())).collect();
    let parents: BTreeMap<_, _> = current.wbs.iter().map(|w| (w.id.as_str(), w.parent.as_deref())).collect();
    if originals.len() != baseline.wbs.len() || parents.len() != current.wbs.len() || originals.len() != parents.len() || originals.keys().ne(parents.keys()) {
        return Err("Source schedule export requires the original WBS identities".into());
    }
    let changed = current.wbs.iter().any(|wbs| originals[wbs.id.as_str()] != wbs.parent.as_deref());
    if changed {
        for wbs in &current.wbs {
            let before = originals[wbs.id.as_str()];
            if before.is_none() != wbs.parent.is_none() {
                return Err("The project root WBS cannot be changed".into());
            }
            let mut cursor = Some(wbs.id.as_str());
            let mut count = 0usize;
            while let Some(id) = cursor {
                count += 1;
                if count > parents.len() { return Err("WBS hierarchy contains a cycle".into()); }
                cursor = *parents.get(id).ok_or("Unknown WBS parent")?;
            }
        }
    }
    for wbs in &mut current.wbs {
        wbs.parent = originals[wbs.id.as_str()].map(str::to_owned);
    }
    Ok(changed)
}
// Compare only top-level field names for diagnostics; never expose source values.
// The whole serialized input remains the admission check.
pub(crate) fn changed_input_fields(current: &serde_json::Value, baseline: &serde_json::Value) -> Vec<String> {
    match (current.as_object(), baseline.as_object()) {
        (Some(current), Some(baseline)) => {
            let mut keys: Vec<_> = current.keys().chain(baseline.keys()).collect();
            keys.sort_unstable();
            keys.dedup();
            keys.into_iter()
.filter(|key| current.get(*key) != baseline.get(*key))
.cloned()
.collect()
        }
        _ => vec!["input".into()],
    }
}

#[cfg(test)]
mod diagnostic_tests {
    use super::{changed_input_fields, patch_cells};
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn identifies_changed_sections_without_revealing_values() {
        let original = json!({"activities": [{"duration": 8}], "calendar": "private", "wbs": []});
        let changed = json!({"activities": [{"duration": 9}], "calendar": "private", "new": true});
        assert_eq!(changed_input_fields(&changed, &original), ["activities", "new", "wbs"]);
        assert!(changed_input_fields(&original, &original).is_empty());
        assert_eq!(changed_input_fields(&json!(null), &original), ["input"]);
    }

    #[test]
    fn patch_short_rows_without_reformatting_other_bytes() {
        let source = b"%T\tX\r\n%F\ta\tb\tc\td\r\n%R\tONE\r\n%R\tTWO\tOLD\t\t\r\n%E\r\n";
        let edits = BTreeMap::from([
            ((0, 0, 2), b"C".to_vec()), ((0, 0, 3), b"D".to_vec()),
            ((0, 1, 1), b"NEW".to_vec()),
        ]);
        assert_eq!(patch_cells(source, &edits).unwrap(), b"%T\tX\r\n%F\ta\tb\tc\td\r\n%R\tONE\t\tC\tD\r\n%R\tTWO\tNEW\t\t\r\n%E\r\n");
    }
}
/// The bytes, the encoding name and the encoding a retained working file is patched in when it must hold `names`: the
/// file as it is, unless it is Windows-1252 and a name holds a letter outside it (Arabic, Hebrew, Greek, Chinese...). That
/// letter would become "?" in the file, the file would then name a different project from the one SAM holds, and the
/// saved calculation would no longer match. Such a file is held as UTF-8 (every character kept; its lines are not changed).
fn working_bytes(source: &XerSource, names: &[&str]) -> Result<(Vec<u8>, String, TextEncoding)> {
    let encoding = TextEncoding::parse(&source.encoding)?;
    if matches!(encoding, TextEncoding::Windows1252) && names.iter().any(|name| TextEncoding::windows_1252_as_compat(name).1 > 0) {
        let (text, _, _) = encoding_rs::WINDOWS_1252.decode(&source.bytes);
        return Ok((text.as_bytes().to_vec(), "utf8".to_owned(), TextEncoding::Utf8));
    }
    Ok((source.bytes.clone(), source.encoding.clone(), encoding))
}
fn encode_name(name: &str, max: usize, encoding: TextEncoding) -> Result<Vec<u8>> {
    if name.trim().is_empty() || name.chars().count() > max || name.chars().any(char::is_control) {
        return Err(format!(
            "This XER name requires 1 to {max} characters without control characters"
));
    }
    match encoding {
        TextEncoding::Utf8 => Ok(name.as_bytes().to_vec()),
        TextEncoding::Windows1252 => {
            Ok(TextEncoding::windows_1252_as_compat(name).0)
        }
    }
}

/// No file writes. Unsupported edits fail before output, even when the engine could
/// calculate them. Local calculation choices cannot be carried by these XER cells.
pub fn export(doc: &ProjectDocument) -> Result<Export> {
    if let Some(source) = doc.source_xer.as_ref() {
        crate::xml_import::xer_export_guard(source)?;
    }
    if let Some(converted) = crate::xml_import::as_xer_origin(doc, false)? {
        return export(&converted);
    }
    if !doc.interproject_relationships.is_empty() {
        return Err("Edited XER for interproject relationships requires a linked-project export. Export Original Source to retain both endpoints.".into());
    }
    require_no_local_resources(doc)?;
    if doc
.activity_source_codes
.iter()
.any(|(current, original)| current != original)
    {
        return Err(
            "Source name edits only: Activity IDs changed. Use Source names + Activity IDs (.xer).".into(),
);
    }
    let source = doc
.source_xer
.as_ref()
.ok_or("This project has no attached source schedule")?;
    if doc.schema_version != 1
        || source.bytes.len() > project_import::MAX_SOURCE_BYTES
        || sha256(&source.bytes) != source.sha256
    {
        return Err("Attached source schedule failed its version, size or checksum check".into());
    }
    let encoding = TextEncoding::parse(&source.encoding)?;
    let preview = project_import::preview(
        source.bytes.clone(),
        encoding,
        project_import::ImportContext::from_settings(&doc.settings),
)?;
    let baseline = &preview.document;
    // Older saved imports omit this field; the attached XER remains authoritative.
    let numbering_changed = doc.activity_numbering.is_some() && doc.activity_numbering != baseline.activity_numbering;
    if numbering_changed { doc.activity_numbering.as_ref().unwrap().validated_parts()?; }
    let mut comparable_input = doc.input.clone();
    if doc.original_source_xer.is_some() {
        // Working source snapshots have a new byte hash but remain the same project case.
        comparable_input.case_id.clone_from(&baseline.input.case_id);
    }
    let project_dates_changed = comparable_input.project.planned_start != baseline.input.project.planned_start
        || comparable_input.project.data_date != baseline.input.project.data_date
        || comparable_input.project.must_finish_by != baseline.input.project.must_finish_by;
    comparable_input.project.planned_start.clone_from(&baseline.input.project.planned_start);
    comparable_input.project.data_date.clone_from(&baseline.input.project.data_date);
    comparable_input.project.must_finish_by.clone_from(&baseline.input.project.must_finish_by);
    let wbs_parents_changed = normalize_wbs_parents(&mut comparable_input, &baseline.input)?;
    let current_input = value(&comparable_input)?;
    let original_input = value(&baseline.input)?;
    if current_input != original_input {
        let changed = changed_input_fields(&current_input, &original_input).join(", ");
        return Err(format!(
            "Source XER export supports names, project dates, numbering defaults and WBS parent changes. Changed unsupported input sections: {changed}. {REQUIRED_UNCHANGED} Export SAM project (.sam.json) to preserve all edits."
));
    }
    let mut settings = doc.settings.clone();
    settings.origin.clone_from(&baseline.settings.origin);
    if value(&settings)? != value(&baseline.settings)? {
        return Err("Source XER export cannot write changed scheduling options. Export SAM project (.sam.json) to preserve them.".into());
    }
    if let Some(own) = &doc.wbs_details {
        let file = baseline.wbs_details.as_ref().map(|f| sam_domain::wbs_details::in_current_codes(doc, f)).unwrap_or_default();
        if *own != file {
            return Err("WBS status or anticipated dates changed; this names-only export cannot write them. Use Export XER, which writes them into the source file.".into());
        }
    }
    if !doc.activity_names.keys().eq(baseline.activity_names.keys())
        || !doc.wbs_names.keys().eq(baseline.wbs_names.keys())
    {
        return Err("Name maps do not match the original activity and WBS identities".into());
    }
    let root = baseline
.input
.wbs
.iter()
.find(|w| w.parent.is_none())
.ok_or("Original import has no root WBS")?;
    if doc.wbs_names.get(&root.id) != Some(&doc.name) {
        return Err("XER stores Project Name in the root WBS; those names must match".into());
    }
    if !project_dates_changed && !numbering_changed && !wbs_parents_changed && doc.activity_names == baseline.activity_names && doc.wbs_names == baseline.wbs_names {
        // A no-op export need not reparse tolerant source framing or require
        // optional columns; keep the author's bytes exactly as imported.
        return Ok(Export {
            bytes: source.bytes.clone(),
            report: ExportReport {
                profile: PROFILE,
                encoding: source.encoding.clone(),
                source_sha256: source.sha256.clone(),
                sha256: source.sha256.clone(),
                bytes: source.bytes.len(),
                edits: Vec::new(),
                warnings: vec!["The original source is unchanged.".into()],
            },
        });
    }
    let (original_xer, _) = XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding)?;
    let mut missing = Vec::new();
    if numbering_changed {
        let table = original_xer.table("PROJECT")?;
        for field in ["task_code_prefix", "task_code_base", "task_code_step"] {
            if table.field(field).is_err() { missing.push(field); }
        }
    }
    if project_dates_changed {
        let table = original_xer.table("PROJECT")?;
        if doc.input.project.planned_start != baseline.input.project.planned_start
            || doc.input.project.data_date != baseline.input.project.data_date {
            for field in ["plan_start_date", "last_recalc_date"] {
                if table.field(field).is_err() { missing.push(field); }
            }
        }
        if doc.input.project.must_finish_by != baseline.input.project.must_finish_by && table.field("plan_end_date").is_err() {
            missing.push("plan_end_date");
        }
    }
    let mut working_bytes = if missing.is_empty() { source.bytes.clone() } else { append_columns(&source.bytes, "PROJECT", &missing, true)? };
    if wbs_parents_changed && original_xer.table("PROJWBS")?.field("parent_wbs_id").is_err() {
        working_bytes = append_columns(&working_bytes, "PROJWBS", &["parent_wbs_id"], false)?;
    }
    let (xer, _) = XerDocument::parse_as_compat_loads(working_bytes.clone(), encoding)?;
    let mut cells = BTreeMap::<Cell, Vec<u8>>::new();
    let mut edits = Vec::new();
    if wbs_parents_changed {
        let ti = xer.tables.iter().position(|t| t.name == "PROJWBS").ok_or("Missing PROJWBS")?;
        let table = &xer.tables[ti];
        let id = table.field("wbs_id")?;
        let parent = table.field("parent_wbs_id")?;
        let identities = preview.report.identity_maps.get("PROJWBS").ok_or("Missing original WBS identity map")?;
        let reverse: BTreeMap<_, _> = identities.iter().map(|(source, sam)| (sam.as_str(), source.as_str())).collect();
        if reverse.len() != identities.len() { return Err("WBS source identities are not one-to-one".into()); }
        let current: BTreeMap<_, _> = doc.input.wbs.iter().map(|w| (w.id.as_str(), w)).collect();
        let originals: BTreeMap<_, _> = baseline.input.wbs.iter().map(|w| (w.id.as_str(), w)).collect();
        for (ri, row) in table.rows.iter().enumerate() {
            let sam = identities.get(&row[id]).ok_or("Missing original WBS identity")?;
            let node = current.get(sam.as_str()).ok_or("Missing current WBS")?;
            let before = originals.get(sam.as_str()).ok_or("Missing original WBS")?;
            if node.parent != before.parent {
                let after = reverse.get(node.parent.as_deref().ok_or("Project root cannot be changed")?).ok_or("Unknown source WBS parent")?;
                cells.insert((ti, ri, parent), after.as_bytes().to_vec());
                edits.push(NameEdit { table: "PROJWBS".into(), source_id: row[id].clone(), code: sam.clone(), field: "parent_wbs_id".into(), before: row[parent].clone(), after: (*after).to_owned() });
            }
        }
    }
    if numbering_changed {
        let ti = xer.tables.iter().position(|t| t.name == "PROJECT").ok_or("Missing PROJECT")?;
        let table = &xer.tables[ti];
        if table.rows.len() != 1 { return Err("Expected one PROJECT record".into()); }
        let numbering = doc.activity_numbering.as_ref().unwrap();
        for (field, after) in [("task_code_prefix", &numbering.prefix), ("task_code_base", &numbering.base), ("task_code_step", &numbering.step)] {
            let fi = table.field(field)?;
            if table.rows[0][fi] != *after || missing.contains(&field) {
                cells.insert((ti, 0, fi), after.as_bytes().to_vec());
                edits.push(NameEdit { table: "PROJECT".into(), source_id: table.rows[0][table.field("proj_id")?].clone(),
                    code: doc.input.project.id.clone(), field: field.into(), before: table.rows[0][fi].clone(), after: after.clone() });
            }
        }
    }
    if project_dates_changed {
        let ti = xer.tables.iter().position(|t| t.name == "PROJECT").ok_or("Missing PROJECT")?;
        let table = &xer.tables[ti];
        if table.rows.len() != 1 { return Err("Expected one PROJECT record".into()); }
        let start_or_data_changed = doc.input.project.planned_start != baseline.input.project.planned_start
            || doc.input.project.data_date != baseline.input.project.data_date;
        for (field, after, before) in [
            ("plan_start_date", &doc.input.project.planned_start, &baseline.input.project.planned_start),
            ("last_recalc_date", &doc.input.project.data_date, &baseline.input.project.data_date),
        ].into_iter().filter(|_| start_or_data_changed) {
            let fi = table.field(field)?;
            // A blank source date falls back to the other PROJECT date on import.
            // Preserve its displayed value if the other date changes.
            let other_changed = if field == "plan_start_date" {
                doc.input.project.data_date != baseline.input.project.data_date
            } else {
                doc.input.project.planned_start != baseline.input.project.planned_start
            };
            if after != before || (table.rows[0][fi].is_empty() && other_changed) {
                if after != before {
                    chrono::NaiveDateTime::parse_from_str(after, "%Y-%m-%d %H:%M")
.map_err(|_| format!("{field} must be a valid YYYY-MM-DD HH:MM date"))?;
                }
                cells.insert((ti, 0, fi), after.as_bytes().to_vec());
                edits.push(NameEdit { table: "PROJECT".into(), source_id: table.rows[0][table.field("proj_id")?].clone(),
                    code: doc.input.project.id.clone(), field: field.into(), before: table.rows[0][fi].clone(), after: after.clone() });
            }
        }
        if doc.input.project.must_finish_by != baseline.input.project.must_finish_by {
            let field = "plan_end_date";
            let fi = table.field(field)?;
            let after = doc.input.project.must_finish_by.as_deref().unwrap_or("");
            if !after.is_empty() {
                chrono::NaiveDateTime::parse_from_str(after, "%Y-%m-%d %H:%M")
.map_err(|_| format!("{field} must be a valid YYYY-MM-DD HH:MM date"))?;
            }
            cells.insert((ti, 0, fi), after.as_bytes().to_vec());
            edits.push(NameEdit { table: "PROJECT".into(), source_id: table.rows[0][table.field("proj_id")?].clone(),
                code: doc.input.project.id.clone(), field: field.into(), before: table.rows[0][fi].clone(), after: after.into() });
        }
    }
    for (ti, table) in xer.tables.iter().enumerate() {
        let (id, code, field, names) = match table.name.as_str() {
            "TASK" => ("task_id", "task_code", "task_name", &doc.activity_names),
            "PROJWBS" => ("wbs_id", "wbs_short_name", "wbs_name", &doc.wbs_names),
            _ => continue,
        };
        let (id, ci, fi) = (table.field(id)?, table.field(code).ok(), table.field(field)?);
        let identities = preview.report.identity_maps.get(&table.name).ok_or("Missing original identity map")?;
        for (ri, row) in table.rows.iter().enumerate() {
            // Sam's ID for the record; it differs from the code for a blank WBS code.
            let sam_id = identities.get(&row[id]).ok_or("Missing original record identity")?;
            let after = names.get(sam_id).ok_or("Missing original record name")?;
            if after != &row[fi] {
                let max = if table.name == "PROJWBS" {
                    crate::MAX_WBS_NAME
                } else {
                    crate::MAX_ACTIVITY_NAME
                };
                cells.insert((ti, ri, fi), encode_name(after, max, encoding)?);
                edits.push(NameEdit {
                    table: table.name.clone(),
                    source_id: row[id].clone(),
                    code: ci.map(|i| row[i].clone()).unwrap_or_else(|| sam_id.clone()),
                    field: field.into(),
                    before: row[fi].clone(),
                    after: after.clone(),
                });
            }
        }
    }
    let output = patch_cells(&working_bytes, &cells)?;
    if output.len() > project_import::MAX_SOURCE_BYTES {
        return Err(format!("Renamed source exceeds the {} MiB import limit", project_import::MAX_SOURCE_MIB));
    }
    if wbs_parents_changed {
        // Reimport checks sibling-code constraints, including duplicate
        // codes whose Sam display identities depend on their ancestor path.
        project_import::preview(output.clone(), encoding, project_import::ImportContext::from_settings(&doc.settings))
.map_err(|error| format!("Edited WBS hierarchy cannot be reimported: {error}"))?;
    }
    let report = ExportReport { profile: PROFILE, encoding: source.encoding.clone(),
        source_sha256: source.sha256.clone(), sha256: sha256(&output), bytes: output.len(), edits,
        warnings: vec![
            "Only edited project dates, numbering defaults, WBS parent references and existing name cells are changed. Missing PROJECT date/numbering or PROJWBS parent columns are appended when needed; other source data stays unchanged.".into(),
            "Imported dates are retained reference values, not SAM calculations. This operation does not schedule a project.".into(),
            "Local automatic-scheduling, leveling, assignment-cost recalculation and calendar-conversion choices are not exported. SAM project (.sam.json) retains the complete editable document.".into(),
        ] };
    Ok(Export {
        bytes: output,
        report,
    })
}

pub(crate) fn append_columns(source: &[u8], table_name: &str, fields: &[&str], single_row: bool) -> Result<Vec<u8>> {
    let mut output = Vec::with_capacity(source.len() + 128);
    let (mut in_table, mut headers, mut rows) = (false, 0, 0);
    let mut original_fields = 0usize;
    let table_header = format!("%T\t{table_name}");
    for line in source.split_inclusive(|b| *b == b'\n') {
        let without_lf = line.strip_suffix(b"\n").unwrap_or(line);
        let content = without_lf.strip_suffix(b"\r").unwrap_or(without_lf);
        if content.starts_with(b"%T\t") { in_table = content == table_header.as_bytes(); }
        if in_table && content.starts_with(b"%F\t") {
            headers += 1;
            let end = content.iter().rposition(|b| *b != b'\t').map(|i| i + 1).ok_or("Empty table header")?;
            original_fields = content[3..end].split(|b| *b == b'\t').count();
            output.extend_from_slice(&content[..end]);
            for field in fields { output.push(b'\t'); output.extend_from_slice(field.as_bytes()); }
            output.extend_from_slice(&content[end..]);
        } else if in_table && content.starts_with(b"%R\t") {
            rows += 1;
            if original_fields == 0 { return Err(format!("{table_name} record precedes its header")); }
            output.extend_from_slice(content);
            let present = content[3..].split(|b| *b == b'\t').count();
            for _ in present..original_fields + fields.len() { output.push(b'\t'); }
        } else {
            output.extend_from_slice(content);
        }
        output.extend_from_slice(&line[content.len()..]);
    }
    if headers != 1 || rows == 0 || (single_row && rows != 1) { return Err(format!("Unexpected {table_name} header or record count")); }
    Ok(output)
}

pub(crate) fn patch_cells(source: &[u8], cells: &BTreeMap<Cell, Vec<u8>>) -> Result<Vec<u8>> {
    // Work in byte offsets, not decoded/reformatted records. Even unusual but
    // valid original line endings and numeric spellings survive exactly.
    let mut output = Vec::with_capacity(source.len());
    let (mut table, mut row, mut offset, mut copied, mut patched) = (None, 0, 0, 0, 0);
    for line in source.split_inclusive(|b| *b == b'\n') {
        let content = line.strip_suffix(b"\n").unwrap_or(line);
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        if content.starts_with(b"%T\t") {
            table = Some(table.map_or(0, |t| t + 1));
            row = 0;
        } else if content.starts_with(b"%R\t") {
            let ti = table.ok_or("Source record has no table")?;
            let mut start = offset + 3;
            let mut present = 0usize;
            for (ci, cell) in content[3..].split(|b| *b == b'\t').enumerate() {
                present = ci + 1;
                if let Some(bytes) = cells.get(&(ti, row, ci)) {
                    output.extend_from_slice(&source[copied..start]);
                    output.extend_from_slice(bytes);
                    copied = start + cell.len();
                    patched += 1;
                }
                start += cell.len() + 1;
            }
            let end = offset + content.len();
            for (&(_, _, ci), bytes) in cells.range((ti, row, present)..=(ti, row, usize::MAX)) {
                output.extend_from_slice(&source[copied..end]);
                copied = end;
                while present <= ci { output.push(b'\t'); present += 1; }
                output.extend_from_slice(bytes);
                patched += 1;
            }
            row += 1;
        }
        offset += line.len();
    }
    if patched != cells.len() {
        return Err("Source cell mapping is incomplete; no export produced".into());
    }
    output.extend_from_slice(&source[copied..]);
    Ok(output)
}

pub(crate) fn require_no_local_resources(doc: &ProjectDocument) -> Result<()> {
    require_no_local_data(doc, false)
}

/// The XER writer carries resources, roles and assignments (resource_export.rs); every other SAM-only record refuses.
pub(crate) fn require_no_local_data(doc: &ProjectDocument, resources_allowed: bool) -> Result<()> {
    // The new-project writer (resources_allowed) carries project, resource and role codes in the code tables (CODES-ENT-2).
    if !resources_allowed && !doc.structure_codes.is_empty(){return Err("XER cannot retain SAM project, resource or role codes; keep the project in its SAM workspace or a workspace backup".into());}
    if !doc.global_changes.is_empty(){return Err("XER cannot retain SAM global change rules or undo records; use SAM JSON or workspace backup".into());}
    // The new-project writer (resources_allowed) carries the threshold definitions as PROJTHRS and THRSPARM (THRESHOLDS).
    if !resources_allowed && !doc.thresholds.is_empty(){return Err("XER cannot retain SAM thresholds, threshold history or generated-issue provenance; keep the project in its SAM workspace or a workspace backup".into());}
    // The new-project writer (resources_allowed) carries project, WBS, resource and activity fields (UDF-3).
    if !resources_allowed && !doc.subject_udfs.is_empty(){return Err("XER cannot retain SAM project, WBS or resource fields; keep the project in its SAM workspace or a workspace backup".into());}
    // The new-project writer (resources_allowed) carries financial calendars, periods and stored period performance as FINTMPL, FINDATES and TRSRCFIN (FIN-PERIOD-3).
    // It also carries WBS resource quantities as WBSRSRC and WBSRSRC_QTY (X7, project_export/period_tables.rs), which
    // this list lacked, so the export X7 built was refused.
    // The refusal names the first finance record it cannot carry, for example "funding source".
    // ev_etc_user_value in both writers (a retained file's own records come from its PROJWBS and stay read-only).
    let carried_finance = |v: &serde_json::Value| {
        v["kind"] == "sam_wbs_ev_technique_v1"
            || (resources_allowed && matches!(v["kind"].as_str(), Some("sam_financial_calendar_v1" | "sam_financial_period_v1" | "sam_period_performance_v1" | "sam_budget_log_v1" | "sam_spending_plan_v1" | "sam_benefit_plan_v1" | "sam_wbs_resource_qty_v1")))
    };
    if let Some(refused) = doc.finance.iter().find(|v| !carried_finance(v)) {
        let what = refused["kind"].as_str()
.and_then(|k| k.strip_prefix("sam_")).and_then(|k| k.strip_suffix("_v1"))
.map_or_else(|| "unrecognized".to_owned(), |k| k.replace('_', " "));
        return Err(format!("XER cannot retain some native finance records ({what}); use SAM JSON or workspace backup"));
    }
    // The new-project writer (resources_allowed) carries the assignments' cost-account links as TASKRSRC acct_id
    //.
    if !resources_allowed && !doc.resource_cost_accounts.is_empty(){return Err("XER cannot retain local resource cost-account links; use SAM JSON or workspace backup".into());}
    if !resources_allowed && !doc.resource_details.is_empty(){return Err("XER cannot retain native material units/quantities or role links; save SAM JSON or workspace backup".into());}
    // The new-project writer (resources_allowed) carries weighted steps as TASKPROC (A8-DETAILS) and work
    // products and their links as DOCUMENT and TASKDOC (X8); step templates and feedback still refuse.
    // The refusal names the record it cannot carry.
    // N19: constraint descriptions (the 26.10 release) have no XER field SAM knows; the new-project writer leaves them out and
    // its report says so (project_export.rs), so they do not block the export.
    // so the new-project writer leaves a project's remaining own templates out and its report says so.
    let carried = |v: &serde_json::Value| resources_allowed && matches!(v["kind"].as_str(),
        Some("sam_weighted_step_v1" | "sam_work_product_v1" | "sam_work_product_link_v1" | "sam_step_template_v1"
            | sam_domain::activity_details::CONSTRAINT_DESCRIPTION_KIND));
    if let Some(refused) = doc.activity_details.iter().find(|v| !carried(v)) {
        let what = match refused["kind"].as_str() {
            Some("sam_step_template_v1") => "local step templates",
            Some("sam_weighted_step_v1") => "local weighted steps",
            Some("sam_work_product_v1" | "sam_work_product_link_v1") => "local work products and their links",
            Some("sam_activity_feedback_v1") => "local activity feedback",
            Some(sam_domain::activity_details::CONSTRAINT_DESCRIPTION_KIND) => "constraint descriptions (the 26.10 release)",
            _ => "these activity details",
        };
        return Err(format!("This XER route cannot retain {what}; save SAM JSON or a workspace backup"));
    }
    if !resources_allowed && (!doc.activity_udf_definitions.is_empty() || !doc.activity_udf_values.is_empty()) {
        return Err("XER export cannot carry local activity custom fields. Export SAM project to preserve them.".into());
    }
    // The new-project writer (resources_allowed) carries activity codes and cost accounts (X-A2).
    if !resources_allowed && (!doc.activity_code_directory.is_empty() || !doc.activity_code_assignments.is_empty()) {
        return Err("XER export cannot carry local activity code definitions, values or assignments. Export SAM project to preserve them.".into());
    }
    // The new-project writer carries project issues as PROJISSU (ISSUES bundle).
    if !resources_allowed && !doc.project_issues.is_empty() {
        return Err("XER export cannot carry local project issues. Export SAM project to preserve them.".into());
    }
    // The new-project writer (resources_allowed) carries activity notes as MEMOTYPE and TASKMEMO (I-RICH-1).
    if !resources_allowed && !doc.activity_notes.is_empty() {
        return Err("XER export cannot carry local notebook records. Export SAM project to preserve them.".into());
    }
    if !resources_allowed && !doc.activity_steps.is_empty() {
        return Err(
            "XER export cannot carry local steps. Export SAM project to preserve them.".into(),
);
    }
    if !resources_allowed && !doc.cost_accounts.is_empty() {
        return Err("XER export cannot carry local cost accounts. Export SAM project (.sam.json) to preserve them.".into());
    }
    if !resources_allowed && !doc.expense_categories.is_empty() {
        return Err("XER export cannot carry local expense categories. Export SAM project (.sam.json) to preserve them.".into());
    }
    if !resources_allowed && !doc.activity_expenses.is_empty() {
        return Err("XER export cannot carry local expenses. Export SAM project (.sam.json) to preserve all expense records.".into());
    }
    if !resources_allowed && !doc.resource_directory.is_empty() {
        return Err("XER export cannot carry local resource directory records. Export SAM project (.sam.json) to preserve them; original source export remains unchanged.".into());
    }
    Ok(())
}
