//! The dates an imported file stores: The standard behaviour shows them as soon as a project is opened, so SAM shows the
//! same until its own first Schedule. They are read from the retained source, kept apart from SAM's calculation
//! (`ProjectState::file_dates_v1`), and only the screens read them (`ProjectState::display_calculation`).
use sam_domain::{ActivityKey, ActivityResult, workspace::{CalculatedSchedule, ProjectDocument, ProjectState}};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The TASK columns shown: dates, float, durations and the driving flag, as the file wrote them.
const COLUMNS: &[&str] = &[
    "early_start_date", "early_end_date", "late_start_date", "late_end_date", "restart_date", "reend_date",
    "target_start_date", "target_end_date", "rem_late_start_date", "rem_late_end_date", "act_start_date", "act_end_date",
    "expect_end_date", "total_float_hr_cnt", "free_float_hr_cnt", "target_drtn_hr_cnt", "remain_drtn_hr_cnt",
    "driving_path_flag",
];

/// Profile name that marks the result as the file's, not SAM's.
pub const PROFILE: &str = "file-dates-v1";

type Held = Option<(String, Option<Arc<CalculatedSchedule>>)>;

/// The file's dates for a project that has no calculation yet; None for any other project.
pub fn derive(state: &ProjectState) -> Option<Arc<CalculatedSchedule>> {
    static LAST: Mutex<Held> = Mutex::new(None);
    if state.calculation.is_some() || state.prior_options_schedule_v1.is_some() {
        return None;
    }
    let doc = &state.document;
    let source = doc.source_xer.as_ref().filter(|_| doc.has_compat_source() && !sam_exchange::msp_xml::is_xml_origin(doc))?;
    let key = format!("{}|{}", source.sha256, doc.input.project.id);
    if let Ok(held) = LAST.lock() {
        if let Some((k, v)) = held.as_ref() {
            if *k == key {
                return v.clone();
            }
        }
    }
    let read = read(doc, &source.bytes, &source.encoding).map(Arc::new);
    if let Ok(mut held) = LAST.lock() {
        *held = Some((key, read.clone()));
    }
    read
}

fn read(doc: &ProjectDocument, bytes: &[u8], encoding: &str) -> Option<CalculatedSchedule> {
    let encoding = sam_exchange::TextEncoding::parse(encoding).ok()?;
    let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(bytes.to_vec(), encoding).ok()?;
    let task = xer.table("TASK").ok()?;
    let code = task.field("task_code").ok()?;
    // The rows of this project only (a packet may hold others).
    let file_project = doc.input.project.id.clone();
    let own_rows: Option<String> = xer.table("PROJECT").ok().and_then(|t| {
        let (id, short) = (t.field("proj_id").ok()?, t.field("proj_short_name").ok()?);
        t.rows.iter().find(|r| r[short] == file_project).map(|r| r[id].clone())
    });
    let project_at = task.field("proj_id").ok();
    let to_current: BTreeMap<&str, &str> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str), a.id.as_str()))
.collect();
    let mut activities = Vec::new();
    for row in &task.rows {
        if let (Some(at), Some(own)) = (project_at, own_rows.as_ref()) {
            if &row[at] != own {
                continue;
            }
        }
        let Some(&current) = to_current.get(row[code].as_str()) else { continue };
        let mut values = BTreeMap::new();
        for name in COLUMNS {
            if let Ok(at) = task.field(name) {
                if !row[at].is_empty() {
                    values.insert((*name).to_owned(), row[at].clone());
                }
            }
        }
        activities.push(ActivityResult { key: ActivityKey { project: doc.input.project.id.clone(), activity: current.to_owned() }, values });
    }
    if activities.iter().all(|a| !a.values.contains_key("early_start_date") && !a.values.contains_key("target_start_date")) {
        return None;
    }
    Some(held(activities))
}

/// Dates of a file, marked as such.
pub(crate) fn held(activities: Vec<ActivityResult>) -> CalculatedSchedule {
    CalculatedSchedule {
        input_sha256: String::new(),
        settings_sha256: String::new(),
        engine_source_sha256: String::new(),
        profile: PROFILE.into(),
        activities,
        transition_v1: None,
        open_project_finishes_v1: None,
        linked_schedule_v1: None,
        closed_links_v1: None,
        compat_conversion_v1: None,
        project_finish_v1: None, leveled_v1: false,
    }
}
