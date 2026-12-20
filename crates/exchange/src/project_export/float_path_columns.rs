//! Multiple float path columns of the XER (FP-3, SCHEDULE-017 and SCHEDULE-018 part 3).
//!
//! Inputs, written with every export: the SCHEDOPTIONS settings the 22.12 release keeps for multiple float paths
//! (`limit_multiple_longest_path_calc`, `max_multiple_longest_path`, `use_total_float_multiple_longest_paths`,
//! `key_activity_for_multiple_longest_paths`), taken from `ScheduleSettings.float_paths`.
//!
//! Calculated values, written only by `export_with_float_paths` (the plain export is input-only): TASK
//! `float_path` and `float_path_order`, and TASKPRED `float_path`. The relationship column follows the retained
//! The 22.12 release files (scope-map/multiple-float-paths, FPF2, FPF1, FPFA, FPT2): a relationship carries its path
//! number when both activities are on the same path and the successor's order is the predecessor's plus one;
//! every other relationship is blank.
use super::{task, Ctx, Export, Record};
use sam_domain::{
    schedule::{ScheduleSettings, FLOAT_PATH_TOTAL_FLOAT},
    sha256,
    workspace::ProjectDocument,
};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Refusals: with the option on, the saved settings are complete and the ending activity is in the project.
/// With it off, saved settings are only carried, so a stale ending activity is written blank.
pub(super) fn check(doc: &ProjectDocument) -> Result<(), String> {
    let s = &doc.settings;
    if !s.multiple_float_paths {
        return Ok(());
    }
    let settings = s.float_paths.as_ref().ok_or("Multiple float paths are on, but their method, count and ending activity were never chosen")?;
    if let Some(problem) = settings.problem() {
        return Err(problem.into());
    }
    if let Some(id) = settings.endpoint.as_deref() {
        if !doc.input.activities.iter().any(|a| a.id == id) {
            return Err(format!("The float path ending activity {id:?} is not in the project"));
        }
    }
    Ok(())
}

/// The settings the writer's own validation calculation uses: the path ranking is not part of what the
/// input export proves (a tie in the ranking must not stop the settings being written).
pub(super) fn validation_settings(s: &ScheduleSettings) -> Cow<'_, ScheduleSettings> {
    if s.multiple_float_paths {
        let mut copy = s.clone();
        copy.multiple_float_paths = false;
        Cow::Owned(copy)
    } else {
        Cow::Borrowed(s)
    }
}

/// The SCHEDOPTIONS columns for the saved settings; none when no settings were ever chosen.
pub(super) fn schedoptions_columns(ctx: &Ctx) -> Record {
    let Some(f) = ctx.doc.settings.float_paths.as_ref() else { return vec![] };
    let key = f.endpoint.as_deref().and_then(|id| ctx.task_ids.get(id)).map(|t| t.to_string()).unwrap_or_default();
    settings_columns(f, key)
}

pub(crate) fn settings_columns(f: &sam_domain::schedule::FloatPathSettings, key: String) -> Record {
    row![
        "limit_multiple_longest_path_calc" => yn(f.limit_paths),
        "max_multiple_longest_path" => f.max_paths,
        "use_total_float_multiple_longest_paths" => yn(f.method == FLOAT_PATH_TOTAL_FLOAT),
        "key_activity_for_multiple_longest_paths" => key
    ]
}
fn yn(on: bool) -> &'static str {
    if on { "Y" } else { "N" }
}

/// The relationship Float Path of the standard behaviour: the path number when the link joins two neighbours on one path.
pub(crate) fn relationship_path(pred: Option<(u32, u32)>, succ: Option<(u32, u32)>) -> Option<u32> {
    match (pred, succ) {
        (Some((a, p)), Some((b, s))) if a == b && p.checked_add(1) == Some(s) => Some(a),
        _ => None,
    }
}

/// The same export as `export`, with the saved float paths written as TASK `float_path` and
/// `float_path_order` and TASKPRED `float_path`. `paths` maps an Activity ID to its (path, order), both at
/// least 1; an activity missing from the map is on no path and its cells are blank.
pub fn export_with_float_paths(
    doc: &ProjectDocument, exported_on: &str, currency: &str, paths: &BTreeMap<String, (u32, u32)>,
) -> Result<Export, String> {
    let mut out = super::export(doc, exported_on, currency)?;
    if paths.is_empty() {
        return Ok(out);
    }
    for (id, (path, order)) in paths {
        if !doc.input.activities.iter().any(|a| &a.id == id) {
            return Err(format!("Float path of activity {id:?}: the activity is not in the project"));
        }
        if *path == 0 || *order == 0 {
            return Err(format!("Float path of activity {id}: the path and its order start at 1"));
        }
    }
    let (text, _) = crate::TextEncoding::decode_written(&out.bytes);
    let tasks = task::ordered(doc);
    let by_task: BTreeMap<String, &str> = task::ids(&tasks).into_iter().map(|(id, n)| (n.to_string(), id)).collect();
    let cell = |task_id: &str| by_task.get(task_id).and_then(|id| paths.get(*id)).copied();
    let mut table = String::new();
    let mut fields: Vec<String> = vec![];
    let mut lines: Vec<String> = vec![];
    for line in text.split("\r\n") {
        let mut parts: Vec<String> = line.split('\t').map(str::to_owned).collect();
        match parts.first().map(String::as_str) {
            Some("%T") => table = parts.get(1).cloned().unwrap_or_default(),
            Some("%F") if table == "TASK" => {
                fields = parts[1..].to_vec();
                parts.push("float_path".into());
                parts.push("float_path_order".into());
            }
            Some("%F") if table == "TASKPRED" => {
                fields = parts[1..].to_vec();
                parts.push("float_path".into());
            }
            Some("%R") if table == "TASK" || table == "TASKPRED" => {
                let at = |name: &str| fields.iter().position(|f| f == name).and_then(|i| parts.get(i + 1)).cloned().unwrap_or_default();
                let added: Vec<String> = if table == "TASK" {
                    let (path, order) = cell(&at("task_id")).map(|(p, o)| (p.to_string(), o.to_string())).unwrap_or_default();
                    vec![path, order]
                } else {
                    let (pred, succ) = (cell(&at("pred_task_id")), cell(&at("task_id")));
                    vec![relationship_path(pred, succ).map(|p| p.to_string()).unwrap_or_default()]
                };
                parts.extend(added);
            }
            _ => {}
        }
        lines.push(parts.join("\t"));
    }
    let joined = lines.join("\r\n");
    let (bytes, written_as) = crate::TextEncoding::encode_written(&joined);
    if matches!(written_as, crate::TextEncoding::Utf8) {
        out.report.encoding = "utf8";
    }
    out.bytes = bytes;
    out.report.bytes = out.bytes.len();
    out.report.sha256 = sha256(&out.bytes);
    out.report.warnings.push("Float Path and Float Path Order (and the relationship Float Path) are written from the saved calculation; other calculated dates and float are still not exported, so calculate again after opening the file.".into());
    Ok(out)
}
