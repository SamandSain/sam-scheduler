//! The 22.12 release scheduling rules (F9, no leveling), read off
//! the project documentation states each rule and the evidence behind it.
//!
//! The rules are split by feature: `setup` builds the model, `passes` runs the
//! forward and backward loops and calls each feature's hook, `output` writes the results.
mod calendar;
mod constraints;
pub mod data_date;
pub mod driving_flag;
mod expected_finish;
mod external;
mod external_links;
mod float;
mod float_paths;
mod level;
mod loe_wbs;
mod longest_path;
mod model;
mod options;
mod output;
mod passes;
mod progress;
mod relationship_dates;
mod resource_dependent;
mod setup;
use calendar::CompatCalendar;
use chrono::NaiveDateTime;
use sam_domain::{
    ActivityKey, ActivityResult,
    schedule::{Activity, ProjectSnapshot, ScheduleSettings, SignedHours},
    workspace::{ClosedProjectLink, InterprojectRelationship},
};
use std::collections::{BTreeMap, BTreeSet};
use constraints::{Cstr, constraint};
use model::*;
use options::{Float, LagCalendar, Options};
use output::opt_format;

pub const RULES: &str = "source_22_12";
pub use calendar::{NewActivityKind, assignment_span, lagged_start, new_activity_dates, nonwork_spans, started_planned_dates, working_minutes_between};
pub use constraints::{ConstraintPlacement, constraint_placement};
pub use expected_finish::{Usage as ExpectedFinishUsage, usage as expected_finish_usage};
pub use external_links::{CLOSED_PEER_REFUSAL, closed_link_refusal};
pub use progress::{actual_duration_minutes, clear_resume_unless_in_progress, validate_expected_finish_entry, validate_suspend_resume};
pub use longest_path::{DRIVING_PATH_FLAG_KEY, LONGEST_NOT_CALCULATED, LONGEST_NOT_CALCULATED_REASON, with_longest_probe};
pub(crate) use options::validate_scheduling_options;
pub const PROFILE: &str = "source-22.12-cpm-longest-v3";
type Result<T> = std::result::Result<T, String>;
type Dt = NaiveDateTime;

/// Compare changed actual events at either end of a link, using the working lag.
/// An outstanding predecessor event is a warning even when no bound can be dated yet.
pub fn manual_progress_out_of_sequence(
    input: &ProjectSnapshot,
    settings: &ScheduleSettings,
    relationship: &sam_domain::schedule::Relationship,
    predecessor: (&Activity, &Activity),
    successor: (&Activity, &Activity),
) -> Result<bool> {
    fn actual(activity: &Activity, start: bool) -> Option<&str> {
        match activity.activity_type.as_str() {
            "start_milestone" => activity.actual_start.as_deref(),
            "finish_milestone" => activity.actual_finish.as_deref(),
            _ if start => activity.actual_start.as_deref(),
            _ => activity.actual_finish.as_deref(),
        }
    }
    let link = Link::parse(&relationship.relationship_type)?;
    let (old_source, source) = (actual(predecessor.0, link.from_start()), actual(predecessor.1, link.from_start()));
    let (old_target, target) = (actual(successor.0, link.to_start()), actual(successor.1, link.to_start()));
    if old_target == target && old_source == source { return Ok(false); }
    let Some(target) = target else { return Ok(false) };
    let target = date(target)?;
    let Some(source) = source else { return Ok(true) };
    let source = date(source)?;
    let lag = i64::from(relationship.lag_hours.minutes());
    if lag == 0 { return Ok(target < source); }
    let calendar = match settings.lag_calendar.as_str() {
        "twenty_four_hour" => {
            let bound = source.checked_add_signed(chrono::Duration::minutes(lag)).ok_or(HORIZON_ERROR)?;
            return Ok(target < bound);
        }
        "predecessor" => input.calendar_by_id(&predecessor.1.calendar),
        "successor" => input.calendar_by_id(&successor.1.calendar),
        "project_default" => Some(&input.calendar),
        other => return Err(format!("Unsupported lag calendar {other:?}")),
    }.ok_or("Missing relationship lag calendar")?;
    let weekly_work: i64 = calendar::pattern(calendar)?.0.iter().flatten().map(|(a, b)| b - a).sum();
    if weekly_work == 0 { return Err("Relationship lag calendar has no weekly work".into()); }
    let horizon = ((lag.abs() / weekly_work + 2) * 14 + 30).min(MAX_CALENDAR_DAYS / 2);
    let origin = source.date().checked_sub_signed(chrono::Duration::days(horizon)).ok_or(HORIZON_ERROR)?;
    let calendar = CompatCalendar::new(calendar, origin, (2 * horizon + 1) as usize)?;
    Ok(target < calendar.add(source, lag)?)
}

/// The start of `minutes` of work on `calendar` that finishes at `finish`
/// ("YYYY-MM-DD HH:MM"): how the standard behaviour fills the actual start of an activity a file
/// gives only an actual finish (P07: M001, 240 h before 2024-02-21 08:00 is
/// 2024-01-10 08:00).
pub fn start_before(calendar: &sam_domain::schedule::Calendar, finish: &str, minutes: i64) -> Result<String> {
    let end = date(finish)?;
    if minutes <= 0 {
        return Ok(end.format("%Y-%m-%d %H:%M").to_string());
    }
    let week = calendar::pattern(calendar)?.0.iter().flatten().map(|(a, b)| b - a).sum::<i64>();
    if week <= 0 {
        return Err("Calendar has no working time".into());
    }
    let back = usize::try_from((minutes / week + 2) * 7 * 2 + 30).map_err(|_| "Duration out of range")?;
    if back > 80_000 {
        return Err("Duration exceeds the calculation horizon".into());
    }
    let origin = end.date() - chrono::Duration::days(back as i64);
    let cal = CompatCalendar::new(calendar, origin, back + 30)?;
    Ok(cal.start(cal.pos(end)? - minutes)?.format("%Y-%m-%d %H:%M").to_string())
}

/// Finish after working minutes on the activity calendar, using the standard finish boundary.
pub fn finish_after(calendar: &sam_domain::schedule::Calendar, start: &str, minutes: i64) -> Result<String> {
    let start = date(start)?;
    if minutes < 0 { return Err("Duration must be non-negative".into()); }
    if minutes == 0 { return Ok(start.format("%Y-%m-%d %H:%M").to_string()); }
    let week = calendar::pattern(calendar)?.0.iter().flatten().map(|(a, b)| b - a).sum::<i64>();
    if week <= 0 { return Err("Calendar has no working time".into()); }
    let forward = usize::try_from((minutes / week + 2) * 7 * 2 + 30).map_err(|_| "Duration out of range")?;
    if forward > 80_000 { return Err("Duration exceeds the calculation horizon".into()); }
    let origin = start.date() - chrono::Duration::days(7);
    let cal = CompatCalendar::new(calendar, origin, forward + 7)?;
    Ok(cal.add(start, minutes)?.format("%Y-%m-%d %H:%M").to_string())
}

/// Identify zero-lag Finish-to-Start bounds that reach the saved successor
/// start. Build one working-time axis for a batch on the successor's calendar.
pub fn driving_fs_starts(
    calendar: &sam_domain::schedule::Calendar,
    bounds: &[(&str, &str)],
) -> Result<Vec<bool>> {
    let events = bounds.iter().map(|(finish, start)| Ok((date(finish)?, date(start)?)))
.collect::<Result<Vec<_>>>()?;
    let dates = || events.iter().flat_map(|&(finish, start)| [finish.date(), start.date()]);
    let (Some(first), Some(last)) = (dates().min(), dates().max()) else { return Ok(vec![]) };
    let days = (last - first).num_days() + 2;
    if days > 80_000 {
        return Err("Driving relationship dates exceed the calculation horizon".into());
    }
    let work = CompatCalendar::new(calendar, first, days as usize)?;
    events.into_iter().map(|(finish, start)| {
        Ok(finish <= start && work.next_start(finish)? == start)
    }).collect()
}

/// The calculation's shape check: besides admission, every constraint record must be one it
/// can read, as one primary and at most one secondary of a different kind.
pub fn validate_activity(a: &Activity) -> Result<()> {
    validate_activity_admission(a)?;
    let kinds = a
.constraints
.iter()
.map(|c| constraint(c).and_then(|_| crate::constraints::record_shape(c).map(|(k, _)| k)))
.collect::<Result<Vec<_>>>()?;
    crate::constraints::check_record_kinds(&kinds)
}

/// What a document on the rules must hold to be opened: a known activity type and
/// consistent progress dates. Opaque constraint records (`crate::constraints::record_shape`,
/// `check_record_kinds`) are kept as they are: the schedule and every constraint edit refuse
/// them, and other edits leave them untouched.
pub fn validate_activity_admission(a: &Activity) -> Result<()> {
    kind(&a.activity_type)?;
    validate_activity_dates(a)
}

/// A converted historical document can retain shapes that the calculation
/// cannot interpret. Continue to check recorded progress before admitting it.
pub fn validate_activity_dates(a: &Activity) -> Result<()> {
    let s = status(&a.status)?;
    let (start, finish) = (opt(&a.actual_start)?, opt(&a.actual_finish)?);
    opt(&a.expected_finish)?;
    opt(&a.suspend_date)?;
    opt(&a.resume_date)?;
    match s {
        Status::NotStarted if start.is_some() || finish.is_some() => {
            Err("Not Started activities have no actual dates".into())
        }
        Status::InProgress if start.is_none() || finish.is_some() => {
            Err("In Progress requires an Actual Start and no Actual Finish".into())
        }
        Status::Completed if start.is_none() || finish.is_none() => {
            Err("Completed requires Actual Start and Actual Finish".into())
        }
        _ if matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone") && a.duration_hours.minutes() != 0 => {
            Err("Milestones have zero duration".into())
        }
        _ => Ok(()),
    }
}

/// Low-level dates/float projection, including bounded Longest Path membership
/// when requested. Product entry points additionally validate unsupported options.
pub fn calculate(p: &ProjectSnapshot, s: &ScheduleSettings) -> Result<Vec<ActivityResult>> {
    Ok(calculate_dates_and_state(&[p], s, None, &[], &[], false, &[], None)?.remove(0).activities)
}

/// Level Resources on the rules for one project (level.rs), against the other projects' assignments in `closed`
/// ("Consider assignments in other projects"; empty without it).
pub(crate) fn level_project(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[sam_domain::workspace::LocalResource],
    rates: &BTreeMap<String, Vec<(String, crate::resource_usage::Ratio)>>,
    lengths: &BTreeMap<String, Vec<(String, i64)>>,
    request: &sam_domain::leveling::LevelingRequest,
    assigned_elsewhere: bool,
    closed: &[sam_domain::leveling::ClosedProjectDemand],
) -> Result<level::Leveled> {
    level::level(p, s, directory, rates, lengths, request, assigned_elsewhere, closed)
}

pub(crate) fn validate_relationship_type(value: &str) -> Result<()> {
    Link::parse(value).map(|_| ())
}

/// `assigned_elsewhere` says the project holds an hour or Material
/// assignment that the caller removed from `p` before this call (the resource
/// path calculates dates on a clone without assignments). Longest Path
/// membership is traced as when `p` still holds them.
pub(crate) fn calculate_schedule_with_assignments(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    group_finish: Option<&str>,
    assigned_elsewhere: bool,
) -> Result<crate::ScheduleOutcome> {
    validate_scheduling_options(s)?;
    Ok(calculate_dates_and_state(&[p], s, group_finish.map(date).transpose()?, &[], &[], assigned_elsewhere, &[], None)?.remove(0))
}

/// Resource Dependent activities on the rules (RD-1): the resource directory gives each driving assignment
/// its calendar and rate (resource_dependent.rs).
pub(crate) fn calculate_schedule_with_directory(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[sam_domain::workspace::LocalResource],
    group_finish: Option<&str>,
    assigned_elsewhere: bool,
) -> Result<crate::ScheduleOutcome> {
    validate_scheduling_options(s)?;
    Ok(calculate_dates_and_state(&[p], s, group_finish.map(date).transpose()?, &[], &[], assigned_elsewhere, &[directory], None)?.remove(0))
}

pub(super) fn calculate_closed_peer_dates(
    project: &ProjectSnapshot,
    settings: &ScheduleSettings,
    links: &[ClosedProjectLink],
    directory: &[sam_domain::workspace::LocalResource],
) -> Result<crate::ScheduleOutcome> {
    validate_scheduling_options(settings)?;
    Ok(calculate_dates_and_state(&[project], settings, None, &[], links, false, &[directory], None)?.remove(0))
}

/// The open projects of a group on one relationship graph: the interproject relationships between
/// them, and (SCHED-GROUP-2, B03) the closed-peer links of any member to a project outside the group,
/// whose saved dates bound it as for one project (external.rs).
pub(super) fn calculate_linked_dates(
    projects: &[&ProjectSnapshot],
    settings: &ScheduleSettings,
    relationships: &[InterprojectRelationship],
    closed_links: &[ClosedProjectLink],
    directories: &[&[sam_domain::workspace::LocalResource]],
    member_options: Option<&BTreeMap<&str, &ScheduleSettings>>,
) -> Result<Vec<crate::ScheduleOutcome>> {
    // A group calculated with its members' options may have no links: its float paths share one ranking (calc3, commands `ranks_group_float_paths`).
    if projects.len() < 2 || (relationships.is_empty() && closed_links.is_empty() && member_options.is_none()) {
        return Err("Linked calculation requires multiple projects and an interproject relationship".into());
    }
    calculate_dates_and_state(projects, settings, None, relationships, closed_links, false, directories, member_options)
}

/// Dates, float and (when requested) Longest Path membership for each open project.
/// Each step belongs to one feature module; the order is the order the rules need.
fn calculate_dates_and_state(
    projects: &[&ProjectSnapshot],
    s: &ScheduleSettings,
    group_finish: Option<Dt>,
    interproject_relationships: &[InterprojectRelationship],
    closed_links: &[ClosedProjectLink],
    assigned_elsewhere: bool,
    directories: &[&[sam_domain::workspace::LocalResource]],
    member_options: Option<&BTreeMap<&str, &ScheduleSettings>>,
) -> Result<Vec<crate::ScheduleOutcome>> {
    // A Level of Effort activity whose Finish to Start successors (no lag) have all started: The 25.12 release completes it at Schedule,
    // at the earliest successor's actual start, with no remaining duration and 100% Physical (a reference case a reference case, a reference case
    // A1210, a reference case; a Finish to Finish successor beside it, or a lag, leaves it In Progress). The standard import keeps it In
    // Progress, so the rule belongs to Schedule, not to the importer. The Not Started shape
    // whose predecessors are all FS links with no lag from completed activities is lifted here; an In Progress one, or one
    // its other predecessors start, is completed by `loe_wbs::progress_transitions`, which has the calendars for the start
    // its predecessors give it.
    let lifted: Vec<Vec<sam_domain::schedule::Activity>> = projects.iter().map(|p| loe_completed_by_started_successors(p)).collect();
    if lifted.iter().all(|l| l.is_empty()) {
        return calculate_undated_aware(projects, s, group_finish, interproject_relationships, closed_links, assigned_elsewhere, directories, member_options);
    }
    let changed: Vec<ProjectSnapshot> = projects.iter().zip(&lifted).map(|(p, l)| {
        let mut q = (*p).clone();
        for done in l {
            if let Some(slot) = q.activities.iter_mut().find(|a| a.id == done.id) { *slot = done.clone(); }
        }
        q
    }).collect();
    let refs: Vec<&ProjectSnapshot> = changed.iter().collect();
    let mut outcomes = calculate_undated_aware(&refs, s, group_finish, interproject_relationships, closed_links, assigned_elsewhere, directories, member_options)?;
    for (outcome, l) in outcomes.iter_mut().zip(&lifted) {
        for done in l {
            outcome.updated_activities.entry(done.id.clone()).or_insert_with(|| done.clone());
        }
    }
    Ok(outcomes)
}

/// The Not Started Level of Effort activities of a project that starts and completes at Schedule from completed FS
/// predecessors (see `calculate_dates_and_state`), each as the completed activity.
fn loe_completed_by_started_successors(p: &ProjectSnapshot) -> Vec<sam_domain::schedule::Activity> {
    let starts: BTreeMap<&str, &str> = p.activities.iter()
.filter(|x| x.status != "not_started")
.filter_map(|x| x.actual_start.as_deref().map(|d| (x.id.as_str(), d)))
.collect();
    let mut out = Vec::new();
    for a in &p.activities {
        // In Progress ones: `loe_wbs::progress_transitions` (their actual start comes from their predecessors, with lags on the
        // lag calendar; fz-s5151161 000013 kept its recorded start here and finished before it, which the export refused).
        if a.activity_type != "level_of_effort" || a.status != "not_started" { continue; }
        // A Not Started one is started and completed the same way when every predecessor is a Finish to Start link with no lag
        // from a completed activity: its actual start is the latest of their actual finishes (the 25.12 release a reference case and a reference case a reference case
        // A1270: Not Started in the file, Completed 2026-10-02 11:00 to 10-08 13:00 = A1010's actual finish and A1070's actual
        // start, which were the only links).
        let mut begun = a.actual_start.clone();
        if a.status == "not_started" {
            let incoming: Vec<_> = p.relationships.iter().filter(|l| l.successor == a.id).collect();
            let finishes: Option<Vec<&str>> = incoming.iter().map(|l| {
                let pred = p.activities.iter().find(|x| x.id == l.predecessor)?;
                (l.relationship_type == "FS" && l.lag_hours == sam_domain::schedule::SignedHours::from_minutes(0) && pred.status == "completed")
.then(|| pred.actual_finish.as_deref()).flatten()
            }).collect();
            let Some(finishes) = finishes.filter(|f| !f.is_empty()) else { continue };
            begun = finishes.into_iter().max().map(str::to_owned);
        }
        let outgoing: Vec<_> = p.relationships.iter().filter(|l| l.predecessor == a.id).collect();
        if outgoing.is_empty() || !outgoing.iter().all(|l| l.relationship_type == "FS"
            && l.lag_hours == sam_domain::schedule::SignedHours::from_minutes(0) && starts.contains_key(l.successor.as_str())) {
            continue;
        }
        let Some(finish) = outgoing.iter().filter_map(|l| starts.get(l.successor.as_str())).min() else { continue };
        // Never before its start (both are "YYYY-MM-DD HH:MM" text): a successor that started first leaves a zero-length LOE at
        // its start, as the 25.12 release wrote for fz-s5151161 000013 and fz-s2494391.
        let finish = match begun.as_deref() { Some(b) if b > *finish => b.to_owned(), _ => (*finish).to_owned() };
        let mut done = a.clone();
        done.status = "completed".into();
        done.actual_start = begun;
        done.actual_finish = Some(finish);
        done.remaining_duration_hours = Some(sam_domain::schedule::Hours::ZERO);
        done.physical_percent_complete = Some("100".into());
        out.push(done);
    }
    out
}

fn calculate_undated_aware(
    projects: &[&ProjectSnapshot],
    s: &ScheduleSettings,
    group_finish: Option<Dt>,
    interproject_relationships: &[InterprojectRelationship],
    closed_links: &[ClosedProjectLink],
    assigned_elsewhere: bool,
    directories: &[&[sam_domain::workspace::LocalResource]],
    member_options: Option<&BTreeMap<&str, &ScheduleSettings>>,
) -> Result<Vec<crate::ScheduleOutcome>> {
    // A project with neither a Planned Start nor a Data Date (an XER with blank plan_start_date and last_recalc_date):
    // The 25.12 release imports and schedules it and writes every early, late, restart and target date blank with float 0 and no
    // Scheduled Finish (xf-no-project-dates capture,). It is calculated on a stand-in start so the logic is
    // still checked, and its dates are then blanked as expected.
    let undated: Vec<bool> = projects.iter().map(|p| p.project.data_date.trim().is_empty() && p.project.planned_start.trim().is_empty()).collect();
    if !undated.iter().any(|u| *u) {
        return calculate_dates_and_state_dated(projects, s, group_finish, interproject_relationships, closed_links, assigned_elsewhere, directories, member_options);
    }
    let stand_ins: Vec<ProjectSnapshot> = projects.iter().zip(&undated).map(|(p, u)| {
        let mut q = (*p).clone();
        if *u {
            q.project.data_date = "2000-01-03 08:00".into();
            q.project.planned_start = "2000-01-03 08:00".into();
        }
        q
    }).collect();
    let refs: Vec<&ProjectSnapshot> = stand_ins.iter().collect();
    let mut outcomes = calculate_dates_and_state_dated(&refs, s, group_finish, interproject_relationships, closed_links, assigned_elsewhere, directories, member_options)?;
    for (outcome, u) in outcomes.iter_mut().zip(&undated) {
        if !*u { continue; }
        outcome.forward_finish = None;
        for row in &mut outcome.activities {
            for (field, value) in row.values.iter_mut() {
                if field.ends_with("_date") {
                    value.clear();
                } else if matches!(field.as_str(), "total_float_hr_cnt" | "free_float_hr_cnt") {
                    *value = "0".into();
                }
            }
        }
    }
    Ok(outcomes)
}

fn calculate_dates_and_state_dated(
    projects: &[&ProjectSnapshot],
    s: &ScheduleSettings,
    group_finish: Option<Dt>,
    interproject_relationships: &[InterprojectRelationship],
    closed_links: &[ClosedProjectLink],
    assigned_elsewhere: bool,
    directories: &[&[sam_domain::workspace::LocalResource]],
    member_options: Option<&BTreeMap<&str, &ScheduleSettings>>,
) -> Result<Vec<crate::ScheduleOutcome>> {
    let mut m = setup::build(projects, s, group_finish, interproject_relationships, closed_links, directories)?;
    let longest = member_options.map_or(s.critical_method == "longest_path", |options| {
        options.values().any(|settings| settings.critical_method == "longest_path")
    });
    let mut d = Dates::new(&m);
    passes::forward(&m, &mut d)?;
    // A Not Started Level of Effort whose lagged SS links start before the Data Date is started by at that time: the early
    // starts of the links' predecessors come from the forward pass, so the model is built again with the start and passed forward.
    let started = loe_wbs::post_forward_starts(&m, &d)?;
    if !started.is_empty() {
        m = setup::build_with(projects, s, group_finish, interproject_relationships, closed_links, directories, &started)?;
        d = Dates::new(&m);
        passes::forward(&m, &mut d)?;
    }
    let mut plan = longest_path::plan(&m, longest, group_finish, interproject_relationships, closed_links, assigned_elsewhere);
    let fin = float::project_finishes(&m, &d, group_finish)?;
    passes::backward(&m, &mut d, &fin)?;
    constraints::alap_pass(&m, &mut d, &fin.finishes)?;
    // As Late As Possible moves early dates up after the forward pass, and a Level of Effort spans its links' early dates as
    // they end up: The 25.12 release a reference case a reference case (SS from A1170, FF into the ALAP task A1180, early dates 11-11 15:00 to 11-12
    // 17:00) ends at 17:00 where the pre-move finish gave 09:00 (33 h, not 25 h; integration loe_wbs_progress_calcfix "LOE runs to
    // its FF successor's finish"). Its early dates are placed again from the moved ones.
    if m.acts.iter().any(|a| a.status != Status::Completed && a.has(Cstr::AsLateAsPossible).is_some()) {
        loe_wbs::forward(&m, &mut d)?;
    }
    loe_wbs::summary_dates(&m, &mut d)?;
    longest_path::trace(&m, &d, &fin.finishes, &mut plan)?;
    driving_flag::trace(&m, &mut plan);
    let mut outcomes = output::assemble(&m, &d, &fin, &plan, member_options)?;
    if let Some(options) = member_options {
        let mut automatic = None;
        for (project, (input, outcome)) in projects.iter().zip(&mut outcomes).enumerate() {
            let Some(settings) = options.get(input.project.id.as_str()).filter(|s| s.multiple_float_paths) else { continue };
            if settings.float_paths.as_ref().is_some_and(|paths| paths.endpoint.is_some()) {
                if let Some(paths) = float_paths::plan(&m, &d, &fin, settings, Some(project))? {
                    float_paths::annotate_member(&m, &paths, project, outcome);
                }
            } else {
                // Every group member inherits the same method and limit. They share the automatic ranking.
                if automatic.is_none() {
                    automatic = float_paths::plan(&m, &d, &fin, settings, None)?;
                }
                if let Some(paths) = &automatic {
                    float_paths::annotate_member(&m, paths, project, outcome);
                }
            }
        }
    } else if let Some(paths) = float_paths::plan(&m, &d, &fin, s, None)? {
        float_paths::annotate(&m, &paths, &mut outcomes);
    }
    Ok(outcomes)
}
