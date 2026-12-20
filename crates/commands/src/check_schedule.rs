//! Check Schedule report over current inputs and explicitly calculated results.
use crate::{Result, current};
use sam_domain::{
    check_schedule::{DANGLING_IDS, DANGLING_NAMES, DRIVING_ENDPOINTS, FINISH_DRIVES, NAMES, START_DRIVEN, Settings},
    schedule::{Activity, Calendar},
    workspace::{ProjectDocument, ProjectState},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScheduleCheckReport {
    pub project: String,
    pub revision: i64,
    pub checks: Vec<CheckRow>,
    /// What the figures need to be read with (for example that the project has no baseline); none when there is nothing to add.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl ScheduleCheckReport {
    pub fn new(project: String, revision: i64, checks: Vec<CheckRow>, state: &ProjectState) -> Self {
        Self { project, revision, checks, notes: report_notes(state) }
    }
}

/// The notes a Check Schedule report carries: with no project baseline, Late Activities and the Baseline Execution Index are
/// still counted, against the project's own planned dates, so they are informal figures.
pub fn report_notes(state: &ProjectState) -> Vec<String> {
    if state.baseline_assignments.contains_key(&sam_domain::baselines::BaselineSlot::Project) {
        return vec![];
    }
    vec!["This project has no baseline assigned. Late Activities and the Baseline Execution Index are counted against the project's own planned dates, so read them as informal figures; assign a baseline for a true comparison. Schedule Health does not count them without a baseline.".to_owned()]
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CheckRow {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
    pub name: String,
    pub count: usize,
    /// Activities associated with failing checks. Relationship checks include both ends.
    pub failing_activities: BTreeSet<String>,
    pub total: usize,
    pub percentage: Option<f64>,
    pub target: String,
    pub direction: String,
    pub passes: Option<bool>,
}

pub fn check_target(index: usize, count: usize, total: usize, target: &str) -> Option<bool> {
    if total == 0 || target.is_empty() {
        return None;
    }
    let target: f64 = target.parse().ok()?;
    // Compare cross-products so exact percentage boundaries are not shifted by
    // rounding the ratio before applying a strict target.
    let count = count as f64;
    let total = total as f64;
    Some(match index {
        4 => count * 100.0 > target * total,
        13 => count >= target * total,
        _ => count * 100.0 < target * total,
    })
}

pub fn parse_check_duration(text: &str, calendar: &Calendar) -> Result<i64> {
    let text = text.trim();
    let boundary = text
.find(|c: char| c.is_ascii_alphabetic())
.unwrap_or(text.len());
    let amount: f64 = text[..boundary]
.trim()
.parse()
.map_err(|_| "Enter a duration such as 44 d or 352 h")?;
    let factor = match text[boundary..].trim().to_ascii_lowercase().as_str() {
        "m" | "min" | "mins" | "minute" | "minutes" => 1.0,
        "" | "h" | "hr" | "hrs" | "hour" | "hours" => 60.0,
        "d" | "day" | "days" => calendar.hours_per_day.minutes() as f64,
        "w" | "wk" | "week" | "weeks" => calendar.hours_per_week.minutes() as f64,
        "mo" | "month" | "months" => calendar.hours_per_month.minutes() as f64,
        "y" | "yr" | "year" | "years" => calendar.hours_per_year.minutes() as f64,
        _ => return Err("Use minutes, hours, days, weeks, months or years".into()),
    };
    let minutes = amount * factor;
    if !minutes.is_finite()
        || minutes < 0.0
        || minutes > i32::MAX as f64
        || (minutes - minutes.round()).abs() > 0.0001
    {
        return Err("Duration must be non-negative and represent whole minutes".into());
    }
    Ok(minutes.round() as i64)
}

pub fn validate_check_schedule(settings: &Settings, calendar: &Calendar) -> Result<()> {
    for value in [
        &settings.long_lag,
        &settings.large_float,
        &settings.large_duration,
    ] {
        parse_check_duration(value, calendar)?;
    }
    for (index, target) in settings.targets.iter().chain(&settings.dangling.targets).enumerate() {
        if !target.is_empty()
            && !target.parse::<f64>().is_ok_and(|v| {
                v.is_finite() && (0.0..=if index == 13 { 2.0 } else { 200.0 }).contains(&v)
            })
        {
            return Err("Targets must be empty, 0–200 percent, or a BEI ratio from 0 to 2".into());
        }
    }
    Ok(())
}

fn ordinary(a: &Activity) -> bool {
    a.activity_type != "wbs_summary" && a.activity_type != "level_of_effort"
}
fn milestone(a: &Activity) -> bool {
    a.activity_type == "start_milestone" || a.activity_type == "finish_milestone"
}
fn done(a: &Activity) -> bool {
    a.status == "completed"
}
type Rows = BTreeMap<String, BTreeMap<String, String>>;
fn field<'a>(rows: &'a Rows, id: &str, key: &str) -> Result<&'a str> {
    rows.get(id)
.and_then(|r| r.get(key))
.map(String::as_str)
.filter(|s| !s.is_empty())
.ok_or_else(|| format!("{id} has no calculated {key}; schedule the project first"))
}

/// Read retained source facts by the standard stable numeric task key. Never associate
/// an assignment by row position or by guessing its resource/role identity.
fn source_facts(doc: &ProjectDocument) -> Result<(BTreeSet<String>, Rows)> {
    let Some(source) = &doc.source_xer else {
        return Ok((BTreeSet::new(), Rows::new()));
    };
    if sam_domain::sha256(&source.bytes) != source.sha256 {
        return Err("Attached source schedule checksum mismatch".into());
    }
    let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(
        source.bytes.clone(),
        sam_exchange::TextEncoding::parse(&source.encoding)?,
)?;
    let task = xer.table("TASK")?;
    let id = task.field("task_id")?;
    let code = task.field("task_code")?;
    let mut ids = BTreeMap::new();
    let mut dates = Rows::new();
    for row in &task.rows {
        if ids.insert(row[id].clone(), row[code].clone()).is_some() {
            return Err("Duplicate source task identity".into());
        }
        let mut v = BTreeMap::new();
        for (field_name, key) in [
            ("early_start_date", "early_start_date"),
            ("early_end_date", "early_end_date"),
            ("restart_date", "restart_date"),
            ("reend_date", "reend_date"),
            ("total_float_hr_cnt", "total_float_hr_cnt"),
        ] {
            if let Ok(i) = task.field(field_name) {
                if !row[i].is_empty() {
                    v.insert(key.into(), row[i].clone());
                }
            }
        }
        if task.field("target_end_date").ok().is_none_or(|i| row[i].is_empty()) {
            v.insert("sam_implicit_planned_finish".into(), "1".into());
        }
        dates.insert(row[code].clone(), v);
    }
    let mut assigned = BTreeSet::new();
    for name in ["TASKRSRC", "PROJCOST"] {
        if let Ok(table) = xer.table(name) {
            let task_id = table.field("task_id")?;
            let resource = table.field("rsrc_id").ok();
            let role = table.field("role_id").ok();
            if name == "TASKRSRC" && resource.is_none() && role.is_none() && !table.rows.is_empty()
            {
                return Err(
                    "Imported resource assignments have neither resource nor role fields".into(),
);
            }
            for row in &table.rows {
                let present = name == "PROJCOST"
                    || resource.is_some_and(|i| !row[i].is_empty())
                    || role.is_some_and(|i| !row[i].is_empty());
                if present && let Some(code) = ids.get(&row[task_id]) {
                    assigned.insert(code.clone());
                }
            }
        }
    }
    // Current IDs can be renamed; the source provenance records the original code.
    let mut current_assignments = BTreeSet::new();
    let mut current_dates = Rows::new();
    for activity in &doc.input.activities {
        let original = doc
.activity_source_codes
.get(&activity.id)
.unwrap_or(&activity.id);
        if assigned.contains(original) {
            current_assignments.insert(activity.id.clone());
        }
        if let Some(values) = dates.get(original) {
            let mut values = values.clone();
            if activity.status == "in_progress" {
                if let Some(start) = values.get("restart_date").cloned() {
                    values.insert("early_start_date".into(), start);
                }
                if let Some(finish) = values.get("reend_date").cloned() {
                    values.insert("early_end_date".into(), finish);
                }
            }
            for (key, value) in &mut values {
                if key.ends_with("date") && value.len() == 19 && value.ends_with(":00") {
                    value.truncate(16);
                }
            }
            current_dates.insert(activity.id.clone(), values);
        }
    }
    Ok((current_assignments, current_dates))
}

fn results(state: &ProjectState, source: Rows, required: bool) -> Result<Rows> {
    if let Some(calc) = &state.calculation
        && current(&state.document, calc)?
    {
        return Ok(calc
.activities
.iter()
.map(|a| (a.key.activity.clone(), a.values.clone()))
.collect());
    }
    if required && !source.is_empty() {
        // Imported results describe the attached source. Never use them after a
        // schedule-affecting edit, where they would misrepresent current dates.
        sam_exchange::source_names::export(&state.document).map_err(|_| {
            "Schedule the changed project before running date or float checks".to_string()
        })?;
        return Ok(source);
    }
    if required {
        return Err("Schedule the project before running date or float checks".into());
    }
    Ok(Rows::new())
}

/// Percentages are undefined when the relevant population is empty.
pub fn check_schedule_report(state: &ProjectState, settings: &Settings) -> Result<Vec<CheckRow>> {
    let mut normalized = settings.clone();
    normalized.normalize_bei()?;
    let settings = &normalized;
    let doc = &state.document;
    validate_check_schedule(settings, &doc.input.calendar)?;
    let acts = &doc.input.activities;
    let by_id: BTreeMap<_, _> = acts.iter().map(|a| (a.id.as_str(), a)).collect();
    let rel: Vec<_> = doc
.input
.relationships
.iter()
.filter(|r| {
            !by_id.get(r.predecessor.as_str()).is_some_and(|a| done(a))
                || !by_id.get(r.successor.as_str()).is_some_and(|a| done(a))
        })
.collect();
    let thresholds = [
        parse_check_duration(&settings.long_lag, &doc.input.calendar)?,
        parse_check_duration(&settings.large_float, &doc.input.calendar)?,
        parse_check_duration(&settings.large_duration, &doc.input.calendar)?,
    ];
    let need_results = settings
.enabled
.iter()
.enumerate()
.any(|(i, enabled)| *enabled && matches!(i, 7 | 8 | 10 | 12 | 13));
    let (source_assignments, source_rows) = if settings.enabled[11] || need_results {
        source_facts(doc)?
    } else {
        (BTreeSet::new(), Rows::new())
    };
    let implicit_plans: BTreeSet<String> = source_rows.iter()
.filter(|(_, fields)| fields.contains_key("sam_implicit_planned_finish"))
.map(|(id, _)| id.clone()).collect();
    let rows = results(state, source_rows, need_results)?;
    let mut baseline_owned = None;
    if (settings.enabled[12] || settings.enabled[13])
        && let Some(id) = state
.baseline_assignments
.get(&sam_domain::baselines::BaselineSlot::Project)
    {
        // The baseline's dates are the leveled ones when it was taken of a standard-rules leveled project.
        baseline_owned = Some(crate::baselines::dated_content(
            state
.baselines
.get(id)
.ok_or("Project baseline is missing")?
.read(id, &doc.input.project.id)?,
)?);
    }
    let base_rows: Rows = if let Some(base) = &baseline_owned {
        if let Some(calc) = &base.calculation {
            calc.activities
.iter()
.map(|a| (a.key.activity.clone(), a.values.clone()))
.collect()
        } else {
            let (_, source) = source_facts(&base.document)?;
            if (settings.enabled[12] || settings.enabled[13]) && source.is_empty() {
                return Err("The project baseline has no calculated dates".into());
            }
            if !source.is_empty() {
                sam_exchange::source_names::export(&base.document)
.map_err(|_| "The project baseline has no valid source dates".to_string())?;
            }
            source
        }
    } else {
        rows.clone()
    };
    let base_acts = baseline_owned
.as_ref()
.map(|b| b.document.input.activities.as_slice())
.unwrap_or(acts);
    let expenses: BTreeSet<String> = if settings.enabled[11] {
        doc.activity_expenses
.iter()
.map(|v| sam_domain::expenses::ActivityExpense::read(v).map(|e| e.activity_id))
.collect::<Result<_>>()?
    } else {
        BTreeSet::new()
    };
    let mut out = Vec::new();
    const IDS: [&str; 14] = [
        "logic", "negative_lags", "lags", "long_lags", "relationship_types", "hard_constraints",
        "soft_constraints", "large_float", "negative_float", "large_durations",
        "invalid_progress", "resource_cost", "late_activities", "bei",
    ];
    for i in 0..14 {
        if !settings.enabled[i] {
            continue;
        }
        let mut count = 0usize;
        let mut total = 0usize;
        let mut failing_activities = BTreeSet::new();
        if (1..=4).contains(&i) {
            total = rel.len();
            count = rel
.iter()
.filter(|r| match i {
                    1 => r.lag_hours.minutes() < 0,
                    2 => r.lag_hours.minutes() > 0,
                    3 => i64::from(r.lag_hours.minutes()) > thresholds[0],
                    _ => r.relationship_type == "FS",
                })
.count();
            for r in &rel {
                let failing = match i {
                    1 => r.lag_hours.minutes() < 0,
                    2 => r.lag_hours.minutes() > 0,
                    3 => i64::from(r.lag_hours.minutes()) > thresholds[0],
                    _ => r.relationship_type != "FS",
                };
                if failing {
                    failing_activities.insert(r.predecessor.clone());
                    failing_activities.insert(r.successor.clone());
                }
            }
        } else if i == 13 {
            count = acts
.iter()
.filter(|a| done(a) && ordinary(a) && !milestone(a))
.count();
            for a in base_acts.iter().filter(|a| ordinary(a) && !milestone(a)) {
                let finish = if done(a) {
                    a.actual_finish
.as_deref()
.ok_or("Completed baseline activity has no actual finish")?
                } else {
                    field(&base_rows, &a.id, "early_end_date")?
                };
                if finish < doc.input.project.data_date.as_str() {
                    total += 1;
                }
            }
        } else {
            for a in acts {
                let eligible = match i {
                    0 => !done(a) && a.activity_type != "wbs_summary",
                    5..=9 => !done(a) && ordinary(a),
                    10 => {
                        ordinary(a)
                            && (!done(a)
                                || a.actual_finish
.as_deref()
.is_none_or(|d| d >= doc.input.project.data_date.as_str()))
                    }
                    11 | 12 => ordinary(a) && !milestone(a),
                    _ => false,
                };
                if !eligible {
                    continue;
                }
                total += 1;
                let failed = match i {
                    0 => {
                        let pred = rel.iter().any(|r| r.successor == a.id);
                        let succ = rel.iter().any(|r| r.predecessor == a.id);
                        (!pred && a.status == "not_started" && a.activity_type != "start_milestone")
                            || !succ
                    }
                    5 | 6 => {
                        let mut found = false;
                        for constraint in &a.constraints {
                            let mut one = a.clone();
                            one.constraints = vec![constraint.clone()];
                            let primary = sam_engine::primary_constraint(&one)?;
                            found |= primary.is_some_and(|(kind, _)| {
                                use sam_engine::PrimaryKind::*;
                                let start = matches!(
                                    kind,
                                    MandatoryStart | StartOn | StartOnOrBefore | StartOnOrAfter
);
                                if start && a.status != "not_started" {
                                    return false;
                                }
                                if i == 5 {
                                    matches!(
                                        kind,
                                        MandatoryStart | MandatoryFinish | StartOn | FinishOn
)
                                } else {
                                    matches!(
                                        kind,
                                        StartOnOrBefore
                                            | StartOnOrAfter
                                            | FinishOnOrBefore
                                            | FinishOnOrAfter
                                            | AsLateAsPossible
)
                                }
                            });
                        }
                        found
                    }
                    7 | 8 => {
                        let f = sam_domain::work_time::parse_minutes(field(
                            &rows,
                            &a.id,
                            "total_float_hr_cnt",
)?)?;
                        if i == 7 { f > thresholds[1] } else { f < 0 }
                    }
                    9 => {
                        i64::from(
                            a.remaining_duration_hours
.unwrap_or(a.duration_hours)
.minutes(),
) > thresholds[2]
                    }
                    10 => match a.status.as_str() {
                        "not_started" => {
                            field(&rows, &a.id, "early_start_date")?
                                < doc.input.project.data_date.as_str()
                        }
                        "in_progress" => {
                            field(&rows, &a.id, "early_start_date")?
                                < doc.input.project.data_date.as_str()
                                || a.actual_start
.as_deref()
.is_some_and(|d| d > doc.input.project.data_date.as_str())
                        }
                        "completed" => a
.actual_finish
.as_deref()
.is_some_and(|d| d > doc.input.project.data_date.as_str()),
                        _ => return Err(format!("{} has unknown progress status", a.id)),
                    },
                    11 => {
                        a.resources.is_empty()
                            && !expenses.contains(&a.id)
                            && !source_assignments.contains(&a.id)
                    }
                    12 => {
                        if let Some(b) = baseline_owned.as_ref().and_then(|_| base_acts.iter().find(|b| b.id == a.id)) {
                            let finish = if done(a) {
                                a.actual_finish
.as_deref()
.ok_or("Completed activity has no actual finish")?
                            } else {
                                field(&rows, &a.id, "early_end_date")?
                            };
                            let base = if done(b) {
                                b.actual_finish
.as_deref()
.ok_or("Completed baseline activity has no actual finish")?
                            } else {
                                field(&base_rows, &a.id, "early_end_date")?
                            };
                            finish > base
                        } else {
                            let remaining_finish = if done(a) {
                                a.actual_finish.as_deref()
                            } else {
                                Some(field(&rows, &a.id, "early_end_date")?)
                            };
                            if let Some(finish) = remaining_finish {
                                // The standard implicit planned finish for an unstarted imported activity
                                // follows its current early finish when Current Project is the baseline.
                                if baseline_owned.is_none() && a.status == "not_started" && implicit_plans.contains(&a.id) {
                                    continue;
                                }
                                // r19-cli: an activity added after the baseline was captured has nothing to be late against, so it is
                                // not counted, instead of the whole check refusing to run.
                                let Some(planned) = doc
.activity_planned_finishes
.get(&a.id)
.or_else(|| state.activity_planned_finishes.get(&a.id))
.map(String::as_str)
                                else {
                                    continue;
                                };
                                finish > planned
                            } else {
                                false
                            }
                        }
                    }
                    _ => false,
                };
                if failed {
                    count += 1;
                    failing_activities.insert(a.id.clone());
                }
            }
        }
        out.push(CheckRow {
            id: IDS[i].into(),
            unavailable: None,
            name: NAMES[i].into(),
            count,
            failing_activities,
            total,
            percentage: (total != 0).then(|| count as f64 * 100.0 / total as f64),
            target: settings.targets[i].clone(),
            direction: match i {
                4 => ">",
                13 => "≥",
                _ => "<",
            }.into(),
            passes: check_target(i, count, total, &settings.targets[i]),
        });
    }
    for (index, enabled) in settings.dangling.enabled.iter().copied().enumerate() {
        if enabled {
            out.push(dangling_row(state, &rows, index, &settings.dangling.targets[index]));
        }
    }
    Ok(out)
}

fn dangling_row(state: &ProjectState, rows: &Rows, index: usize, target: &str) -> CheckRow {
    let eligible = state.document.input.activities.iter().filter(|a| ordinary(a) && match index {
        0 => a.status == "not_started" && a.activity_type != "start_milestone",
        _ => !done(a) && a.activity_type != "finish_milestone",
    });
    let bit = if index == 0 { START_DRIVEN } else { FINISH_DRIVES };
    let mut findings = BTreeSet::new();
    let mut total = 0;
    let mut unavailable = None;
    let closed = !state.document.settings.ignore_external_relationships
        && state.calculation.as_ref().is_some_and(|calc| calc.closed_links_v1.is_some());
    for activity in eligible {
        total += 1;
        let flags = rows.get(&activity.id).and_then(|row| row.get(DRIVING_ENDPOINTS)).and_then(|value| value.parse::<u8>().ok());
        match flags.filter(|value| *value <= 3 && !closed) {
            Some(flags) if flags & bit == 0 => { findings.insert(activity.id.clone()); }
            Some(_) => {}
            None => unavailable = Some("Driving endpoints are unavailable for this schedule. Recalculate a supported network.".to_owned()),
        }
    }
    if unavailable.is_some() { findings.clear(); }
    let count = findings.len();
    CheckRow {
        id: DANGLING_IDS[index].into(),
        name: DANGLING_NAMES[index].into(),
        count,
        total,
        failing_activities: findings,
        target: target.to_owned(),
        direction: "<".into(),
        percentage: (unavailable.is_none() && total != 0).then(|| count as f64 * 100.0 / total as f64),
        passes: unavailable.is_none().then(|| check_target(14 + index, count, total, target)).flatten(),
        unavailable,
    }
}

/// The individual Activity-table checks, distinct from the report's aggregated percentages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleViewCheck {
    RelationshipType, Logic, NegativeLags, PositiveLags, LongLags,
    HardConstraints, SoftConstraints, LargeFloat, NegativeFloat, LargeDurations,
    InvalidBefore, InvalidAfter, NoResourcesOrCost, LateActivities, MissingBaseline, DanglingStart, DanglingFinish,
    /// View > Check Schedule > Out of Sequence Activities (the 25.12 release; U2 part 2): `out_of_sequence_activities`.
    OutOfSequence,
}

/// Out of Sequence Activities (the 25.12 release lists the check under View > Check Schedule; the standard help names
/// out-of-sequence progress but does not define the check): every activity that has progressed although one of its
/// predecessor relationships does not allow it yet. Started while a Finish to Start predecessor is not finished or a
/// Start to Start predecessor not started; finished while a Finish to Finish predecessor is not finished or a Start
/// to Finish predecessor not started. SAM's reading of the check, unverified against the expected result.
pub fn out_of_sequence_activities(doc: &sam_domain::workspace::ProjectDocument) -> BTreeSet<String> {
    let status: std::collections::BTreeMap<&str, &str> =
        doc.input.activities.iter().map(|a| (a.id.as_str(), a.status.as_str())).collect();
    let started = |id: &str| status.get(id).is_some_and(|s| *s != "not_started");
    let finished = |id: &str| status.get(id) == Some(&"completed");
    doc.input.relationships.iter().filter(|r| {
        let (p, s) = (r.predecessor.as_str(), r.successor.as_str());
        match r.relationship_type.as_str() {
            "FS" => started(s) && !finished(p),
            "SS" => started(s) && !started(p),
            "FF" => finished(s) && !finished(p),
            "SF" => finished(s) && !started(p),
            _ => false,
        }
    }).map(|r| r.successor.clone()).collect()
}

pub fn check_schedule_view_activities(
    state: &ProjectState,
    settings: &Settings,
    check: ScheduleViewCheck,
) -> Result<BTreeSet<String>> {
    use ScheduleViewCheck::*;
    if check == OutOfSequence {
        return Ok(out_of_sequence_activities(&state.document));
    }
    if check == MissingBaseline {
        let Some(id) = state.baseline_assignments.get(&sam_domain::baselines::BaselineSlot::Project) else {
            return Ok(BTreeSet::new());
        };
        let base = state.baselines.get(id).ok_or("Project baseline is missing")?.read(id, &state.document.input.project.id)?;
        let ids: BTreeSet<_> = base.document.input.activities.iter().map(|a| a.id.as_str()).collect();
        return Ok(state.document.input.activities.iter().filter(|a| !ids.contains(a.id.as_str())).map(|a| a.id.clone()).collect());
    }
    if matches!(check, DanglingStart | DanglingFinish) {
        let index = (check == DanglingFinish) as usize;
        let rows = results(state, Rows::new(), false)?;
        let row = dangling_row(state, &rows, index, &settings.dangling.targets[index]);
        return row.unavailable.map_or(Ok(row.failing_activities), Err);
    }
    let index = match check {
        RelationshipType => 4, Logic => 0, NegativeLags => 1, PositiveLags => 2, LongLags => 3,
        HardConstraints => 5, SoftConstraints => 6, LargeFloat => 7, NegativeFloat => 8,
        LargeDurations => 9, InvalidBefore | InvalidAfter => 10, NoResourcesOrCost => 11,
        LateActivities => 12, MissingBaseline | DanglingStart | DanglingFinish | OutOfSequence => unreachable!(),
    };
    let mut selected = settings.clone();
    selected.enabled = [false; 14];
    selected.dangling.enabled = [false; 2];
    selected.enabled[index] = true;
    let mut ids = check_schedule_report(state, &selected)?.remove(0).failing_activities;
    if matches!(check, InvalidBefore | InvalidAfter) {
        let (_, source) = source_facts(&state.document)?;
        let rows = results(state, source, true)?;
        let data_date = state.document.input.project.data_date.as_str();
        ids.retain(|id| {
            let Some(a) = state.document.input.activities.iter().find(|a| &a.id == id) else { return false; };
            if check == InvalidAfter {
                a.actual_start.as_deref().is_some_and(|v| v > data_date)
                    || a.actual_finish.as_deref().is_some_and(|v| v > data_date)
            } else {
                a.status != "completed" && rows.get(id).and_then(|r| r.get("early_start_date")).is_some_and(|v| v.as_str() < data_date)
            }
        });
    }
    Ok(ids)
}

#[cfg(test)]
mod out_of_sequence_tests {
    use super::*;
    use crate::{Command, Session, new_document};

    /// U2 part 2, SAM's reading of 25.12 release's check (unverified): a successor that progressed before its link allows it.
    #[test]
    fn a_successor_that_progressed_before_its_link_allows_it_is_out_of_sequence() {
        let mut s = Session::new(new_document("OOS", "Out of sequence", "2026-01-05 08:00").unwrap()).unwrap();
        for id in ["A", "B", "C", "D"] {
            s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: id.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        }
        for (p, q) in [("A", "B"), ("C", "D")] {
            s.execute(Command::Link { predecessor: p.into(), successor: q.into() }).unwrap();
        }
        let mut doc = s.document().clone();
        let set = |doc: &mut sam_domain::workspace::ProjectDocument, id: &str, status: &str| {
            doc.input.activities.iter_mut().find(|a| a.id == id).unwrap().status = status.into();
        };
        assert!(out_of_sequence_activities(&doc).is_empty(), "nothing has started");
        set(&mut doc, "B", "in_progress");
        set(&mut doc, "C", "completed");
        set(&mut doc, "D", "in_progress");
        // B started while its FS predecessor A has not finished; D started after C finished.
        assert_eq!(out_of_sequence_activities(&doc), BTreeSet::from(["B".to_string()]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duration_units_use_project_hours_per_period() {
        let doc = crate::new_document("UNITS", "Units", "2160-01-09 08:00").unwrap();
        let c = &doc.input.calendar;
        for (value, minutes) in [
            ("60 m", 60),
            ("1 h", 60),
            ("1 d", i64::from(c.hours_per_day.minutes())),
            ("1 w", i64::from(c.hours_per_week.minutes())),
            ("1 mo", i64::from(c.hours_per_month.minutes())),
            ("1 y", i64::from(c.hours_per_year.minutes())),
        ] {
            assert_eq!(parse_check_duration(value, c).unwrap(), minutes, "{value}");
        }
        assert!(parse_check_duration("-1 h", c).is_err());
        assert!(parse_check_duration("4 frogs", c).is_err());
        let mut settings = Settings::default();
        settings.targets[13] = "1.5".into();
        assert!(validate_check_schedule(&settings, c).is_ok());
        settings.targets[13] = "2.01".into();
        assert!(validate_check_schedule(&settings, c).is_err());
        assert_eq!(check_target(0, 1, 20, "5"), Some(false));
        assert_eq!(check_target(0, 29, 100, "29"), Some(false));
        assert_eq!(check_target(4, 9, 10, "90"), Some(false));
        assert_eq!(check_target(13, 95, 100, "0.95"), Some(true));
        assert_eq!(check_target(13, 94, 100, "0.95"), Some(false));
        assert_eq!(check_target(0, 0, 0, "5"), None);
    }
}
