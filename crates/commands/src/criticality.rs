//! Read-only classification of a replay-verified ordinary CPM calculation.
use crate::{Session, Result, current, json, verify_saved_calculation};
use sam_domain::{ActivityKey, work_time::parse_minutes};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Row {
    pub key: ActivityKey,
    pub status: String,
    pub total_float_hours: Option<String>,
    pub total_float_minutes: Option<i64>,
    pub free_float_hours: Option<String>,
    pub critical: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub kind: &'static str,
    pub revision: i64,
    pub project_id: String,
    pub state_sha256: String,
    pub calculation_sha256: String,
    pub engine_source_sha256: String,
    pub total_float_method: String,
    pub threshold_hours: i32,
    pub make_open_ended_critical: bool,
    pub scope: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Debug, Serialize)]
pub struct LongestRow {
    pub key: ActivityKey,
    pub member: bool,
    pub total_float_hours: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct LongestReport {
    pub kind: &'static str,
    pub revision: i64,
    pub state_sha256: String,
    pub calculation_sha256: String,
    pub engine_source_sha256: String,
    pub profile: String,
    /// Said when the project finds critical activities by total float: the path was worked out for this report alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
    pub rows: Vec<LongestRow>,
}

const WORKED_OUT: &str = "This project finds critical activities by total float. Its longest path was worked out for this report from the same schedule; nothing in the project was changed.";

pub fn longest_path_report(session: &Session) -> Result<LongestReport> {
    if session.document().settings.critical_method=="longest_path" { return read_longest(session,None); }
    let calc=session.state().calculation.as_ref().ok_or(NOT_SCHEDULED)?;
    if !current(session.document(),calc)? { return Err(NOT_SCHEDULED.into()); }
    // The same schedule with the other setting, beside the project.
    let mut state=session.state().clone();
    state.document.settings.critical_method="longest_path".into();
    state.calculation=None;
    let mut beside=Session::from_persisted_state(state,session.revision())?;
    beside.schedule()?;
    let mut report=read_longest(&beside,Some(WORKED_OUT))?;
    report.state_sha256=sam_domain::sha256(&json(session.state())?);
    Ok(report)
}

const NOT_SCHEDULED: &str = "The longest path needs a Schedule first: schedule the project, then read the longest path.";

fn read_longest(session: &Session, note: Option<&'static str>) -> Result<LongestReport> {
    let doc=session.document();
    // Membership is traced with multiple float paths on as well (B04); the paths are ranked separately.
    let calc=session.state().calculation.as_ref().ok_or(NOT_SCHEDULED)?;
    if !current(doc,calc)? || verify_saved_calculation(doc,calc)?!=Some(true) {
        return Err("Longest Path report requires a current replay-verified calculation; run Schedule first".into());
    }
    let mut rows=Vec::with_capacity(calc.activities.len());
    for r in &calc.activities {
        if r.values.get("sam_longest_path_v1").map(String::as_str)==Some(sam_engine::compat::LONGEST_NOT_CALCULATED) {
            return Err(r.values.get("sam_longest_path_reason_v1").cloned().unwrap_or_else(||sam_engine::compat::LONGEST_NOT_CALCULATED_REASON.into()).into());
        }
        let member=match r.values.get("sam_longest_path_v1").map(String::as_str) {
            Some("Y")=>true,Some("N")=>false,_=>return Err("Longest Path calculation is missing qualified membership".into()),
        };
        rows.push(LongestRow{key:r.key.clone(),member,total_float_hours:r.values.get("total_float_hr_cnt").filter(|s|!s.is_empty()).cloned()});
    }
    rows.sort_by(|a,b|a.key.cmp(&b.key));
    Ok(LongestReport{kind:"sam_longest_path_report_v1",revision:session.revision(),
        state_sha256:sam_domain::sha256(&json(session.state())?),calculation_sha256:sam_domain::sha256(&json(calc)?),
        engine_source_sha256:calc.engine_source_sha256.clone(),profile:calc.profile.clone(),note,rows})
}

pub fn report(session: &Session) -> Result<Report> {
    let doc = session.document();
    if doc.settings.critical_method != "total_float" || doc.settings.multiple_float_paths {
        return Err("The criticality report needs critical activities to be found by total float with multiple float paths off. Set the schedule option critical_method to total_float (and turn multiple float paths off), schedule again, then read it. The longest path report is for the longest path method.".into());
    }
    let calc = session.state().calculation.as_ref()
.ok_or("Criticality report requires a current ordinary calculation; run Schedule first")?;
    if !current(doc, calc)? || verify_saved_calculation(doc, calc)? != Some(true) {
        return Err("Criticality report requires a current replay-verified ordinary calculation; run Schedule first".into());
    }
    let mut results = BTreeMap::new();
    for row in &calc.activities {
        if row.key.project != doc.input.project.id || results.insert(row.key.activity.as_str(), row).is_some() {
            return Err("Criticality report calculation has duplicate or foreign activity identity".into());
        }
    }
    let threshold = i64::from(doc.settings.critical_threshold_hours) * 60;
    let mut rows = Vec::with_capacity(doc.input.activities.len());
    for activity in &doc.input.activities {
        let result = results.remove(activity.id.as_str()).ok_or("Criticality report calculation is missing an activity")?;
        let total = result.values.get("total_float_hr_cnt").filter(|s| !s.is_empty()).cloned();
        let minutes = total.as_deref().map(parse_minutes).transpose()?;
        rows.push(Row {
            key: result.key.clone(), status: activity.status.clone(),
            critical: minutes.map(|m| m <= threshold), total_float_minutes: minutes,
            total_float_hours: total,
            free_float_hours: result.values.get("free_float_hr_cnt").filter(|s| !s.is_empty()).cloned(),
        });
    }
    if !results.is_empty() { return Err("Criticality report calculation contains an unknown activity".into()); }
    rows.sort_by(|a,b| a.key.cmp(&b.key));
    Ok(Report {
        kind: "sam_total_float_criticality_v1", revision: session.revision(),
        project_id: doc.input.project.id.clone(),
        state_sha256: sam_domain::sha256(&json(session.state())?),
        calculation_sha256: sam_domain::sha256(&json(calc)?),
        engine_source_sha256: calc.engine_source_sha256.clone(),
        total_float_method: doc.settings.total_float_method.clone(),
        threshold_hours: doc.settings.critical_threshold_hours,
        make_open_ended_critical: doc.settings.make_open_ended_critical,
        scope: "Read-only ordinary CPM Total Float <= configured whole-hour threshold, compared in exact minutes. Missing float is unavailable, not zero. Uses the saved Start/Finish/Smallest float policy; no new float calculation, Longest Path, multiple-path rank, driving-path flag, accepted leveling or native UI equivalence.", rows,
    })
}
