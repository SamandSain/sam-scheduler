//! Bounded Activity ID edits: preserve numeric keys and all scheduling inputs.
use crate::{TextEncoding, XerDocument, project_import, source_names};
use sam_domain::{sha256, workspace::ProjectDocument};
use std::collections::{BTreeMap, BTreeSet};

pub const PROFILE: &str = "xer-preserved-activity-ids-v1";
pub const GUIDANCE: &str = "Write names, project dates, numbering defaults, WBS parent changes and Activity IDs. Numeric keys, activity relationships and activity scheduling inputs stay unchanged. Unknown schema blocks Activity ID edits. Imported activity dates remain reference values; this does not schedule a project.";
type Result<T> = std::result::Result<T, String>;

pub fn export(doc: &ProjectDocument) -> Result<source_names::Export> {
    if let Some(source) = doc.source_xer.as_ref() {
        crate::xml_import::xer_export_guard(source)?;
    }
    if let Some(converted) = crate::xml_import::as_xer_origin(doc, false)? {
        return export(&converted);
    }
    source_names::require_no_local_resources(doc)?;
    // Resolve provenance explicitly; never infer a renamed identity from position,
    // matching duration, names or a best-fit comparison.
    let mut normalized = doc.clone();
    let mut original_to_current = BTreeMap::new();
    let mut codes = BTreeSet::new();
    for a in &mut normalized.input.activities {
        let current = a.id.clone();
        let original = doc.activity_source_codes.get(&current).unwrap_or(&current);
        if original_to_current
.insert(original.clone(), current.clone())
.is_some()
        {
            return Err("Activity source identities are not one-to-one".into());
        }
        if !codes.insert(current.to_ascii_uppercase()) {
            return Err("Activity IDs must be unique ignoring ASCII letter case".into());
        }
        // The standard rule (sam_domain::workspace::check_compat_id): 40 characters, no character restricted.
        sam_domain::workspace::check_saved_compat_id(&current)?;
        a.id.clone_from(original);
    }
    if doc
.activity_source_codes
.keys()
.any(|k| !doc.activity_names.contains_key(k))
    {
        return Err("Activity provenance contains an absent current Activity ID".into());
    }
    normalized.activity_names = BTreeMap::new();
    for (current, name) in &doc.activity_names {
        let original = doc.activity_source_codes.get(current).unwrap_or(current);
        if normalized
.activity_names
.insert(original.clone(), name.clone())
.is_some()
        {
            return Err("Activity name provenance is not one-to-one".into());
        }
    }
    for r in &mut normalized.input.relationships {
        for id in [&mut r.predecessor, &mut r.successor] {
            if let Some(original) = doc.activity_source_codes.get(id) {
                id.clone_from(original);
            }
        }
    }
    normalized.activity_source_codes.clear();
    // Renamed WBS codes compare in the file's own codes; the new codes are written as cells below.
    let wbs_back = |id: &str| doc.wbs_source_code(id).to_owned();
    if doc.wbs_source_codes.keys().any(|k| !doc.input.wbs.iter().any(|w| &w.id == k)) {
        return Err("WBS provenance contains an absent current WBS code".into());
    }
    for w in &mut normalized.input.wbs {
        w.id = wbs_back(&w.id);
        if let Some(parent) = &mut w.parent {
            *parent = wbs_back(parent);
        }
    }
    for a in &mut normalized.input.activities {
        a.wbs = wbs_back(&a.wbs);
    }
    normalized.wbs_names = doc.wbs_names.iter().map(|(k, v)| (wbs_back(k), v.clone())).collect();
    normalized.wbs_categories = doc.wbs_categories.iter().map(|(k, v)| (wbs_back(k), v.clone())).collect();
    normalized.wbs_source_codes.clear();
    let source = doc.source_xer.as_ref().ok_or("Missing source schedule")?;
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
    if normalized.original_source_xer.is_some() {
        normalized.input.case_id.clone_from(&baseline.input.case_id);
    }
    let before_input = serde_json::to_value(&baseline.input).map_err(|e| e.to_string())?;
    let mut comparable_input = normalized.input.clone();
    comparable_input.project.planned_start.clone_from(&baseline.input.project.planned_start);
    comparable_input.project.data_date.clone_from(&baseline.input.project.data_date);
    comparable_input.project.must_finish_by.clone_from(&baseline.input.project.must_finish_by);
    source_names::normalize_wbs_parents(&mut comparable_input, &baseline.input)?;
    let after_input = serde_json::to_value(&comparable_input).map_err(|e| e.to_string())?;
    if before_input != after_input {
        let detail = source_names::changed_input_fields(&before_input, &after_input).join(", ");
        return Err(format!(
            "This export allows names, project dates, numbering defaults, WBS parent changes and Activity IDs. Changed input sections: {detail}. Export SAM project (.sam.json) to keep all edits."
));
    }
    let mut settings = normalized.settings.clone();
    settings.origin.clone_from(&baseline.settings.origin);
    let before = serde_json::to_value(&baseline.settings).map_err(|e| e.to_string())?;
    let after = serde_json::to_value(&settings).map_err(|e| e.to_string())?;
    if before != after {
        return Err("This export allows only names and Activity IDs. Scheduling options changed. Export SAM project (.sam.json) to keep all edits.".into());
    }
    // Retain the full original guard, now expressed in original identities.
    let mut output = source_names::export(&normalized)
.map_err(|e| format!("Source name/Activity ID export refused: {e}"))?;
    let changed = original_to_current.iter().any(|(old, new)| old != new) || !doc.wbs_source_codes.is_empty();
    if changed {
        let (xer, _) = XerDocument::parse_as_compat_loads(output.bytes.clone(), encoding)?;
        let output_preview = project_import::preview(output.bytes.clone(), encoding, project_import::ImportContext::from_settings(&doc.settings))?;
        // Textual labels in known metadata are not references. No unknown table
        // or field, even empty, is assumed to be safe for an identity edit.
        for t in &xer.tables {
            let global_fields = match t.name.as_str() {
                "CURRTYPE" => {
                    "curr_id decimal_digit_cnt curr_symbol decimal_symbol digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate"
                }
                "OBS" => "obs_id parent_obs_id guid seq_num obs_name obs_descr",
                "FINTMPL" => "fintmpl_id fintmpl_name default_flag",
                // Units of measure are labels (no activity reference); the Renumber capture (opdiff2 od-b-renum) names this
                "UMEASURE" => "unit_id seq_num unit_name unit_abbrev",
                _ => "",
            };
            if global_fields.is_empty() && !output_preview.report.interpreted_columns.contains_key(&t.name)
            {
                return Err(format!(
                    "Activity ID edits cannot preserve unproved references in table {}",
                    t.name
));
            }
            for f in &t.fields {
                if !output_preview
.report
.interpreted_columns
.get(&t.name)
.is_some_and(|known| known.contains(f))
                    && !project_import::archive_only(&t.name, f)
                    && !global_fields.split_whitespace().any(|known| known == f)
                    // Installed schema declares DATETIME; only the observed empty
                    // value is admitted here. Do not widen the import/calculation guard.
                    && !(t.name == "PROJECT" && f == "fcst_start_date"
                        && t.rows.iter().all(|row| row[t.field(f).expect("present field")].is_empty()))
                {
                    return Err(format!(
                        "Activity ID edits cannot preserve unproved references in {}.{f}",
                        t.name
));
                }
            }
        }
        let mut cells = BTreeMap::new();
        // A renamed WBS element keeps its row (its wbs_id); its code cell takes the element's own new code, as
        // stores only the last part of a WBS code.
        if !doc.wbs_source_codes.is_empty() {
            let identities = output_preview.report.identity_maps.get("PROJWBS").ok_or("Missing source WBS identities")?;
            let current_of: BTreeMap<&str, &sam_domain::schedule::Wbs> = doc.input.wbs.iter()
.map(|w| (doc.wbs_source_code(&w.id), w)).collect();
            for (ti, t) in xer.tables.iter().enumerate().filter(|(_, t)| t.name == "PROJWBS") {
                let (code, id) = (t.field("wbs_short_name")?, t.field("wbs_id")?);
                for (ri, row) in t.rows.iter().enumerate() {
                    let Some(original) = identities.get(&row[id]) else { continue };
                    let Some(current) = current_of.get(original.as_str()).filter(|w| doc.wbs_source_codes.contains_key(&w.id)) else { continue };
                    let own = current.parent.as_deref().and_then(|p| current.id.strip_prefix(p)?.strip_prefix('.')).unwrap_or(&current.id);
                    if own != row[code] {
                        cells.insert((ti, ri, code), own.as_bytes().to_vec());
                        output.report.edits.push(source_names::NameEdit {
                            table: "PROJWBS".into(), source_id: row[id].clone(), code: row[code].clone(),
                            field: "wbs_short_name".into(), before: row[code].clone(), after: own.to_owned(),
                        });
                    }
                }
            }
        }
        for (ti, t) in xer
.tables
.iter()
.enumerate()
.filter(|(_, t)| t.name == "TASK")
        {
            let ci = t.field("task_code")?;
            let id = t.field("task_id")?;
            for (ri, row) in t.rows.iter().enumerate() {
                let after = original_to_current
.get(&row[ci])
.ok_or("Missing source Activity ID")?;
                if after != &row[ci] {
                    cells.insert((ti, ri, ci), after.as_bytes().to_vec());
                    output.report.edits.push(source_names::NameEdit {
                        table: "TASK".into(),
                        source_id: row[id].clone(),
                        code: row[ci].clone(),
                        field: "task_code".into(),
                        before: row[ci].clone(),
                        after: after.clone(),
                    });
                }
            }
        }
        output.bytes = source_names::patch_cells(&output.bytes, &cells)?;
    }
    if output.bytes.len() > project_import::MAX_SOURCE_BYTES {
        return Err(format!("Edited source exceeds the {} MiB import limit", project_import::MAX_SOURCE_MIB));
    }
    output.report.profile = PROFILE;
    output.report.sha256 = sha256(&output.bytes);
    output.report.bytes = output.bytes.len();
    output.report.warnings[0] = "Only edited names, project dates, numbering defaults, WBS parents, TASK.task_code and renamed PROJWBS.wbs_short_name cells change. Numeric identities and all other source data are retained. Text mentions in known metadata are not rewritten.".into();
    Ok(output)
}
