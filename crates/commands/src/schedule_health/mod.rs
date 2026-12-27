//! Schedule Health: the 14 standard schedule-quality checks on the open project, with the activities behind each failure,
//! how to fix it, review items a reviewer will ask about, and the planner's deliberate marks. Read only: the project is
//! never changed (the critical path test runs on a copy held in memory and drops it). Checks 1 to 11 and 14 start from Check
//! Schedule's rows and thresholds and are judged by the published standard (`standard`), or by the planner's own targets where
//! those were changed in Check Schedule Parameters; checks 12 (critical path test) and 13 (critical path length index) are new.
//! Plan: design\0.4\PLAN.md, section 1.
//!
//! The same `Report` is what the desktop shows, `export` writes, `sam-scheduler health` prints and the agent operation
//! `schedule_health.run` returns.
mod cpli;
mod cpt;
pub mod export;
pub mod marks;
mod review;
pub mod report;
pub mod said;
mod standard;
mod texts;

use crate::Result;
use report::*;
use sam_domain::{
    baselines::BaselineSlot,
    check_schedule::Settings,
    schedule::Activity,
    work_time::parse_minutes,
    workspace::{CalculatedSchedule, ProjectDocument, ProjectState},
};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use texts::{days, days_d};

/// What is asked: the Check Schedule settings to use; left out, the project's saved ones. A target left at Check Schedule's default
/// means the published standard's limit (`standard`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(default)]
    pub settings: Option<Settings>,
}

/// Run on a project as stored: the saved Check Schedule settings come from `store` (a local workspace) when it has them,
/// else from the project; the deliberate marks come from the workspace folder. Nothing is written.
#[cfg(feature = "local-store")]
pub fn run_plain(state: &ProjectState, store: Option<&Workspace>, request: &Request) -> Result<Report> {
    let records = store.map(|s| crate::shared_records::RecordStore::local(s.path()));
    run_plain_with(state, store, records.as_ref(), request)
}

/// `run_plain` with the deliberate marks read through a records store (the workspace's files, or a shared project's
/// server records).
#[cfg(feature = "local-store")]
pub fn run_plain_with(state: &ProjectState, store: Option<&Workspace>, records: Option<&crate::shared_records::RecordStore>, request: &Request) -> Result<Report> {
    let project_id = state.document.input.project.id.clone();
    let settings = match (&request.settings, store) {
        (Some(s), _) => Some(s.clone()),
        (None, Some(store)) => store.check_schedule_settings(&project_id)?.map(|(s, _)| s),
        (None, None) => None,
    };
    let marks = match records {
        Some(records) => marks::load_in(records, &project_id)?,
        None => vec![],
    };
    run_state(state, settings.as_ref(), &marks)
}

/// The desktop's entry: the session's project, the Check Schedule settings to use, and the workspace file the deliberate
/// marks sit beside (none: no marks). Nothing is written.
pub fn run(session: &crate::Session, settings: &Settings, workspace: Option<&std::path::Path>) -> Result<Report> {
    let records = workspace.map(crate::shared_records::RecordStore::local);
    run_with(session, settings, records.as_ref())
}

/// `run` with the marks read through a records store (a shared project's marks are the team's).
pub fn run_with(session: &crate::Session, settings: &Settings, records: Option<&crate::shared_records::RecordStore>) -> Result<Report> {
    let state = session.state();
    let marks = match records {
        Some(records) => marks::load_in(records, &state.document.input.project.id)?,
        None => vec![],
    };
    run_state(state, Some(settings), &marks)
}

/// The core: `settings` None means the project's own saved ones, else none: the published standard.
pub fn run_state(state: &ProjectState, settings: Option<&Settings>, marks: &[Mark]) -> Result<Report> {
    crate::on_command_stack(|| build(state, settings, marks))
}

/// The state's calculation, when it is the current one for the document.
fn current_calculation(state: &ProjectState) -> Option<&CalculatedSchedule> {
    state.calculation.as_ref().filter(|c| crate::current(&state.document, c).unwrap_or(false))
}

/// What every part of the report reads from the project.
pub(crate) struct Ctx<'a> {
    pub state: &'a ProjectState,
    pub doc: &'a ProjectDocument,
    /// The current calculation, when there is one.
    pub calc: Option<&'a CalculatedSchedule>,
    pub values: BTreeMap<&'a str, &'a BTreeMap<String, String>>,
    /// Minutes in one working day of the project's default calendar.
    pub day: i64,
}

impl<'a> Ctx<'a> {
    fn new(state: &'a ProjectState) -> Self {
        let doc = &state.document;
        let calc = current_calculation(state);
        let values = calc.map(|c| c.activities.iter().map(|a| (a.key.activity.as_str(), &a.values)).collect()).unwrap_or_default();
        let minutes = i64::from(doc.input.calendar.hours_per_day.minutes());
        Self { state, doc, calc, values, day: if minutes > 0 { minutes } else { 480 } }
    }
    pub fn name(&self, id: &str) -> String {
        self.doc.activity_names.get(id).cloned().unwrap_or_default()
    }
    pub fn activity(&self, id: &str) -> Option<&'a Activity> {
        self.doc.input.activities.iter().find(|a| a.id == id)
    }
    pub fn value(&self, id: &str, key: &str) -> Option<&'a str> {
        self.values.get(id).and_then(|v| v.get(key)).map(String::as_str).filter(|s| !s.trim().is_empty())
    }
    /// Minutes in one working day of the activity's own calendar.
    pub fn day_of(&self, a: &Activity) -> i64 {
        let minutes = self.doc.input.calendar_by_id(&a.calendar).map_or(self.day, |c| i64::from(c.hours_per_day.minutes()));
        if minutes > 0 { minutes } else { self.day }
    }
    /// The activity's finish: the actual, else the calculated early finish.
    pub fn finish_of(&self, a: &Activity) -> Option<String> {
        a.actual_finish
.as_deref()
.map(norm)
.or_else(|| self.value(&a.id, "early_end_date").map(norm))
.or_else(|| self.value(&a.id, "act_end_date").map(norm))
    }
    /// Activities of the longest path in path order (`crate::path_order`): the project's relationships between them, ties by
    /// the early start of the last Schedule, the early finish, then Activity ID.
    pub fn in_path_order<'b>(&self, acts: Vec<&'b Activity>) -> Vec<&'b Activity> {
        let items: Vec<crate::path_order::PathItem> = acts
.iter()
.map(|a| crate::path_order::PathItem {
                id: a.id.clone(),
                remaining_start: self.value(&a.id, "early_start_date").map(norm).or_else(|| self.start_of(a)).unwrap_or_default(),
                finish: self.finish_of(a).unwrap_or_default(),
            })
.collect();
        crate::path_order::order_path(&items, &self.doc.input.relationships).into_iter().map(|i| acts[i]).collect()
    }
    pub fn start_of(&self, a: &Activity) -> Option<String> {
        a.actual_start.as_deref().map(norm).or_else(|| self.value(&a.id, "early_start_date").map(norm))
    }
    /// The project's finish: the calculation's scheduled finish, else the latest early finish.
    pub fn project_finish(&self) -> Option<String> {
        self.calc.and_then(|c| c.project_finish_v1.as_deref()).map(norm).or_else(|| {
            self.doc
.input
.activities
.iter()
.filter(|a| !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary"))
.filter_map(|a| self.finish_of(a))
.max()
        })
    }
    /// Working time between two dates on the project's default calendar, in days (negative when `to` is earlier).
    pub fn working_days(&self, from: &str, to: &str) -> Result<f64> {
        let minutes = sam_engine::compat::working_minutes_between(&self.doc.input.calendar, &norm(from), &norm(to))?;
        Ok(round2(minutes as f64 / self.day as f64))
    }
    /// The longest path's members as the calculation flags them, else (no flag) the activities with no float left.
    pub fn path_members(&self) -> BTreeSet<String> {
        let acts = &self.doc.input.activities;
        let flags = |key: &str| -> Option<BTreeSet<String>> {
            let mut members = BTreeSet::new();
            for a in acts {
                match self.value(&a.id, key) {
                    Some("Y") => {
                        members.insert(a.id.clone());
                    }
                    Some("N") => {}
                    _ => return None,
                }
            }
            (!acts.is_empty()).then_some(members)
        };
        flags("sam_longest_path_v1").or_else(|| flags("sam_driving_path_v1")).or_else(|| flags("driving_path_flag")).unwrap_or_else(|| {
            acts.iter()
.filter(|a| a.status != "completed")
.filter(|a| self.value(&a.id, "total_float_hr_cnt").and_then(|v| parse_minutes(v).ok()).is_some_and(|m| m <= 0))
.map(|a| a.id.clone())
.collect()
        })
    }
}

/// `YYYY-MM-DD HH:MM` from a date the project holds (a bare date gets midnight; seconds are dropped).
pub(crate) fn norm(date: &str) -> String {
    let date = date.trim();
    match date.len() {
        10 => format!("{date} 00:00"),
        n if n > 16 => date[..16].to_owned(),
        _ => date.to_owned(),
    }
}

pub(crate) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The baseline's finishes by activity (a completed one its actual finish), read as Check Schedule reads them; empty when
/// the project has no project baseline or it holds no calculated dates.
pub(crate) struct Baseline {
    pub assigned: bool,
    pub finishes: BTreeMap<String, String>,
    /// The baseline's own finish (its scheduled finish), when it has one.
    pub finish: Option<String>,
}

fn load_baseline(state: &ProjectState) -> Result<Baseline> {
    let Some(id) = state.baseline_assignments.get(&BaselineSlot::Project) else {
        return Ok(Baseline { assigned: false, finishes: BTreeMap::new(), finish: None });
    };
    let project_id = &state.document.input.project.id;
    let content = crate::baselines::dated_content(state.baselines.get(id).ok_or("The project baseline is missing.")?.read(id, project_id)?)?;
    let mut finishes = BTreeMap::new();
    let mut latest: Option<String> = None;
    if let Some(calc) = &content.calculation {
        let rows: BTreeMap<&str, &BTreeMap<String, String>> = calc.activities.iter().map(|a| (a.key.activity.as_str(), &a.values)).collect();
        for a in &content.document.input.activities {
            let finish = if a.status == "completed" {
                a.actual_finish.as_deref().map(norm)
            } else {
                rows.get(a.id.as_str()).and_then(|v| v.get("early_end_date")).filter(|v| !v.trim().is_empty()).map(|v| norm(v))
            };
            if let Some(finish) = finish {
                if !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary") && latest.as_ref().is_none_or(|l| finish > *l) {
                    latest = Some(finish.clone());
                }
                finishes.insert(a.id.clone(), finish);
            }
        }
        if let Some(f) = &calc.project_finish_v1 {
            latest = Some(norm(f));
        }
    }
    Ok(Baseline { assigned: true, finishes, finish: latest })
}

/// The row ids of the 12 shared checks, by check number.
const SHARED: [(u32, &str); 12] = [
    (1, "logic"),
    (2, "negative_lags"),
    (3, "lags"),
    (4, "relationship_types"),
    (5, "hard_constraints"),
    (6, "large_float"),
    (7, "negative_float"),
    (8, "large_durations"),
    (9, "invalid_progress"),
    (10, "resource_cost"),
    (11, "late_activities"),
    (14, "bei"),
];
/// The Check Schedule indexes of the rows that need the calculation's dates and float.
const NEEDS_RESULTS: [usize; 5] = [7, 8, 10, 12, 13];

fn build(state: &ProjectState, saved: Option<&Settings>, marks: &[Mark]) -> Result<Report> {
    let doc = &state.document;
    let ctx = Ctx::new(state);
    let defaults = Settings::default();
    let mut settings = saved.or(state.check_schedule.as_ref()).cloned().unwrap_or_else(Settings::default);
    settings.normalize_bei()?;
    let own = settings.targets != defaults.targets || settings.large_float != defaults.large_float || settings.large_duration != defaults.large_duration;
    let source = if own { "Check Schedule Parameters" } else { "the published 14-point standard" };
    // All 14 standard checks run whatever Check Schedule has switched on or off for its own report.
    let mut asked = settings.clone();
    asked.enabled = [true; 14];
    asked.dangling.enabled = [false; 2];
    let (rows, unscheduled) = match crate::check_schedule_report(state, &asked) {
        Ok(rows) => (rows, false),
        Err(first) => {
            if ctx.calc.is_some() {
                return Err(first);
            }
            // No current calculation: the checks that read dates and float are "not counted"; the rest still run.
            for i in NEEDS_RESULTS {
                asked.enabled[i] = false;
            }
            (crate::check_schedule_report(state, &asked).map_err(|_| first)?, true)
        }
    };
    let baseline = load_baseline(state)?;
    let mut checks: Vec<Check> = Vec::with_capacity(14);
    let (cpt_check, cpt_detail) = cpt::run(&ctx);
    let (cpli_check, cpli_detail) = cpli::run(&ctx, &baseline);
    let (mut cpt_check, mut cpli_check) = (Some(cpt_check), Some(cpli_check));
    for number in 1..=14u32 {
        let check = match number {
            12 => cpt_check.take().expect("check 12 is built once"),
            13 => cpli_check.take().expect("check 13 is built once"),
            _ => {
                let id = SHARED.iter().find(|(n, _)| *n == number).map_or("", |(_, id)| *id);
                let row = rows.iter().find(|r| r.id == id);
                let ends_kept = if number == 1 { row.map(|r| without_project_ends(&ctx, r)) } else { None };
                let counted = ends_kept.as_ref().or(row).map(|r| standard::row(&ctx, number, r, &baseline));
                shared_check(&ctx, number, counted.as_ref(), &settings, &defaults, &baseline, unscheduled)
            }
        };
        checks.push(check);
    }
    let review_items = review::items(&ctx);
    // Marks: merged onto the items; a mark whose item no longer fails is listed as such.
    let mut deliberate = Vec::new();
    for mark in marks {
        let Some(check) = checks.iter_mut().find(|c| c.number == mark.check) else { continue };
        let note = DeliberateNote { reason: mark.reason.clone(), by: mark.by.clone(), at: mark.at.clone() };
        let mut found: Option<String> = None;
        match &mark.subject {
            MarkSubject::Activity { activity } => {
                if let Some(item) = check.activities.iter_mut().find(|i| &i.id == activity) {
                    item.deliberate = Some(note.clone());
                    found = Some(item_line(&item.id, &item.name, &item.value));
                }
            }
            MarkSubject::Relationship { predecessor, successor, relationship_type } => {
                if let Some(item) = check.relationships.iter_mut().find(|i| {
                    &i.predecessor == predecessor && &i.successor == successor && &i.relationship_type == relationship_type
                }) {
                    item.deliberate = Some(note.clone());
                    found = Some(format!(
                        "{} {} to {} {}, {}, lag {}",
                        item.predecessor, item.predecessor_name, item.successor, item.successor_name, item.relationship_type, item.lag
));
                }
            }
        }
        let status = if found.is_some() { MarkStatus::Counted } else { MarkStatus::NoLongerFailing };
        let item_text = found.unwrap_or_else(|| match &mark.subject {
            MarkSubject::Activity { activity } => item_line(activity, &ctx.name(activity), ""),
            MarkSubject::Relationship { predecessor, successor, relationship_type } => {
                format!("{predecessor} to {successor}, {relationship_type}")
            }
        });
        deliberate.push(DeliberateItem {
            mark: mark.clone(),
            status,
            status_text: if status == MarkStatus::Counted { "Counted" } else { "No longer failing" }.into(),
            check_text: format!("{} {}", check.number, check.name),
            item_text,
        });
    }
    for check in &mut checks {
        check.deliberate_count = check.activities.iter().filter(|i| i.deliberate.is_some()).count()
            + check.relationships.iter().filter(|i| i.deliberate.is_some()).count();
    }
    let deliberate_line = deliberate_line(&deliberate);
    let (summary, fix_first) = summarize(&mut checks);
    let calendar = &doc.input.calendar;
    Ok(Report {
        kind: REPORT_KIND.into(),
        version: REPORT_VERSION,
        project: ProjectLine {
            id: doc.input.project.id.clone(),
            name: doc.name.clone(),
            data_date: doc.input.project.data_date.get(..10).unwrap_or(&doc.input.project.data_date).to_owned(),
            data_date_text: date_text(&doc.input.project.data_date),
            activities: doc.input.activities.len(),
            relationships: doc.input.relationships.len(),
            calendar: calendar.id.clone(),
            hours_per_day: round2(ctx.day as f64 / 60.0),
        },
        calculated: CalculatedBy {
            by: "SAM Scheduler".into(),
            sam_version: env!("CARGO_PKG_VERSION").into(),
            at: marks::now(),
            basis: if ctx.calc.is_some() {
                "SAM's calculation at the data date, as saved".into()
            } else {
                "the project's dates as it holds them (it has not been scheduled since it last changed)".into()
            },
        },
        settings: settings_used(&ctx, &settings, &defaults, source),
        summary,
        fix_first,
        checks,
        review_items,
        critical_path_test: cpt_detail,
        critical_path_length_index: cpli_detail,
        deliberate,
        deliberate_line,
        footer: "Calculated by SAM Scheduler from the project as saved; nothing was changed.".into(),
    })
}

fn item_line(id: &str, name: &str, value: &str) -> String {
    let mut text = id.to_owned();
    if !name.is_empty() {
        text.push(' ');
        text.push_str(name);
    }
    if !value.is_empty() {
        text.push_str(", ");
        text.push_str(value);
    }
    text
}

/// "1 item marked deliberate by you: A0005 Contract award, Start On 03-Jan-27 (the contract's commencement date)."
fn deliberate_line(items: &[DeliberateItem]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let counted: Vec<&DeliberateItem> = items.iter().filter(|i| i.status == MarkStatus::Counted).collect();
    let gone = items.len() - counted.len();
    let mut text = String::new();
    if !counted.is_empty() {
        let list: Vec<String> = counted.iter().map(|i| format!("{} ({})", i.item_text, i.mark.reason.trim().trim_end_matches('.'))).collect();
        text = format!(
            "{} {} marked deliberate by you: {}.",
            counted.len(),
            if counted.len() == 1 { "item" } else { "items" },
            list.join("; ")
);
    }
    if gone > 0 {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&format!("{gone} marked {} no longer fails.", if gone == 1 { "item" } else { "items" }));
    }
    text
}

fn settings_used(ctx: &Ctx, settings: &Settings, defaults: &Settings, source: &str) -> SettingsUsed {
    let calendar = &ctx.doc.input.calendar;
    let in_days = |text: &str| crate::parse_check_duration(text, calendar).map(|m| round2(m as f64 / ctx.day as f64)).unwrap_or(0.0);
    let mut targets = Vec::new();
    for number in 1..=14u32 {
        let (saved, text) = match number {
            12 => (String::new(), format!("all {TEST_DAYS}")),
            13 => (format!("{INDEX_TARGET}"), format!("{INDEX_TARGET:.2} or more")),
            _ => {
                let target = standard::target(number, settings, defaults);
                (target.number, target.text)
            }
        };
        targets.push(TargetUsed { number, name: texts::name(number).to_owned(), saved, text });
    }
    SettingsUsed {
        large_float: settings.large_float.clone(),
        large_float_days: in_days(&settings.large_float),
        large_duration: settings.large_duration.clone(),
        large_duration_days: in_days(&settings.large_duration),
        source: source.to_owned(),
        targets,
        test_days: TEST_DAYS,
        index_target: INDEX_TARGET,
    }
}

/// Check 1 (Logic) without the project's own ends (r28 walk J1): the check's words say only the first activity may have
/// no predecessor and only the last no successor, and the standard checks leave the project's start and finish
/// milestones out, but Check Schedule counts them, so a fully tied schedule failed (M9000 "No successor", 1 of 9). The
/// one unfinished start milestone with no predecessor and the one unfinished finish milestone with no successor (each
/// tied on its other side) are not counted; a project that ends on a task, or has several open ends, still counts them.
fn without_project_ends(ctx: &Ctx, row: &crate::CheckRow) -> crate::CheckRow {
    let rel = &ctx.doc.input.relationships;
    let open: Vec<(&str, bool, bool)> = row
.failing_activities
.iter()
.filter_map(|id| ctx.activity(id).filter(|a| a.status != "completed").map(|a| (id.as_str(), rel.iter().any(|r| r.successor == *id), rel.iter().any(|r| r.predecessor == *id))))
.collect();
    let mut ends = Vec::new();
    for (kind, has_pred, has_succ) in [("start_milestone", false, true), ("finish_milestone", true, false)] {
        let candidates: Vec<&str> = open.iter().filter(|(_, p, s)| *p == has_pred && *s == has_succ).map(|(id, ..)| *id).collect();
        if let [only] = candidates.as_slice()
            && ctx.activity(only).is_some_and(|a| a.activity_type == kind)
        {
            ends.push((*only).to_owned());
        }
    }
    let mut kept = row.clone();
    if ends.is_empty() {
        return kept;
    }
    kept.failing_activities.retain(|id| !ends.contains(id));
    kept.count = kept.count.saturating_sub(ends.len());
    kept.percentage = (kept.total > 0).then(|| kept.count as f64 * 100.0 / kept.total as f64);
    kept.passes = crate::check_schedule::check_target(0, kept.count, kept.total, &kept.target);
    kept
}

/// The index of check `number` in Check Schedule's own list of 14 (checks 12 and 13 have none).
fn settings_index(number: u32) -> usize {
    match number {
        1 => 0,
        2 => 1,
        3 => 2,
        4 => 4,
        5 => 5,
        6 => 7,
        7 => 8,
        8 => 9,
        9 => 10,
        10 => 11,
        11 => 12,
        _ => 13,
    }
}

/// The planner's own target as the table prints it. Check Schedule passes a check when the share is strictly under (or, for
/// relationship types, strictly over) its target, and the words say exactly that.
fn target_text(index: usize, target: &str) -> String {
    let target = target.trim();
    if target.is_empty() {
        return "none set".into();
    }
    match index {
        13 => format!("{target} or more"),
        4 => format!("over {target}%"),
        _ if target.parse::<f64>().is_ok_and(|v| v == 0.0) => "none allowed".into(),
        _ => format!("under {target}%"),
    }
}

fn pct(count: u64, total: u64) -> String {
    if count == 0 { "0%".into() } else { format!("{:.1}%", count as f64 * 100.0 / total.max(1) as f64) }
}

pub(crate) fn state_text(state: State, reason: Option<&str>) -> String {
    match state {
        State::Pass => "Pass".into(),
        State::Fail => "Fail".into(),
        State::NotCounted => if reason.is_some_and(|r| r.contains("baseline")) { "No baseline" } else { "Not counted" }.into(),
    }
}

fn what_counted(ctx: &Ctx, number: u32, settings: &Settings) -> String {
    let calendar = &ctx.doc.input.calendar;
    let threshold = |text: &str| crate::parse_check_duration(text, calendar).map(|m| days(round2(m as f64 / ctx.day as f64))).unwrap_or_default();
    match number {
        1 => "Unfinished, missing a predecessor or successor".into(),
        2 => "Relationships with a negative lag".into(),
        3 => "Relationships with a positive lag".into(),
        4 => "Finish-to-start relationships".into(),
        5 => "Activities with a hard constraint".into(),
        6 => format!("Total float over {} working days", threshold(&settings.large_float)),
        7 => "Total float below zero".into(),
        8 => format!("Remaining duration over {} working days", threshold(&settings.large_duration)),
        9 => "Dates on the wrong side of the data date".into(),
        10 => "Duration but no resource or expense".into(),
        11 => "Due by the data date, finishing later than the baseline".into(),
        _ => "Finished / due by the data date".into(),
    }
}

fn unit_of(number: u32) -> &'static str {
    if matches!(number, 2..=4) { "relationships" } else { "activities" }
}

fn shared_check(ctx: &Ctx, number: u32, row: Option<&crate::CheckRow>, settings: &Settings, defaults: &Settings, baseline: &Baseline, unscheduled: bool) -> Check {
    let words = &texts::WORDS[number as usize - 1];
    let limit = standard::target(number, settings, defaults);
    let target = limit.text.clone();
    let mut reason: Option<String> = None;
    let mut state = State::NotCounted;
    let (mut counted, mut total) = (None, None);
    match row {
        None => reason = Some(if unscheduled { texts::NOT_SCHEDULED } else { "the check could not be run" }.into()),
        Some(row) => {
            if let Some(r) = &row.unavailable {
                reason = Some(r.clone());
            } else if number == 14 && !baseline.assigned {
                reason = Some(texts::NEEDS_BASELINE.into());
            } else if number == 11 && !baseline.assigned {
                // Without a project baseline Check Schedule compares the project with itself, which can never find a
                // missed activity: a silent pass. PLAN 0.4: missed activities need a baseline, so not counted (end-of-build
                // walkthrough finding, 2 Dec 2026).
                reason = Some(texts::NEEDS_BASELINE.into());
            } else if let Some(passes) = standard::passes(number, row.count, row.total, &limit) {
                state = if passes { State::Pass } else { State::Fail };
                counted = Some(row.count as u64);
                total = Some(row.total as u64);
            } else if row.total == 0 {
                reason = Some("there is nothing of this kind in the project to count".into());
            } else {
                reason = Some("no target is set in Check Schedule Parameters".into());
            }
        }
    }
    let counted_text = match (counted, total) {
        (Some(c), Some(t)) => format!("{c} of {t}"),
        _ => String::new(),
    };
    let result_text = match (counted, total) {
        (Some(c), Some(t)) if number == 14 => format!("{:.2}", c as f64 / t.max(1) as f64),
        (Some(c), Some(t)) => pct(c, t),
        _ => String::new(),
    };
    let unit = unit_of(number);
    let (activities, relationships, items_note) = match row {
        Some(row) if state != State::NotCounted => items(ctx, number, row, baseline),
        _ => (vec![], vec![], String::new()),
    };
    let needs_baseline = reason.as_deref() == Some(texts::NEEDS_BASELINE);
    let (means, fix) = if needs_baseline {
        (texts::no_baseline_means(number), texts::NO_BASELINE_FIX)
    } else if unscheduled && row.is_none() {
        (words.means, texts::NOT_SCHEDULED_FIX)
    } else {
        (words.means, words.how_to_fix)
    };
    let headline = match (counted, total) {
        (Some(c), Some(t)) if number == 4 => format!("4 · {}: {c} of {t} relationships are finish-to-start ({}), target {target}", words.name, pct(c, t)),
        (Some(c), Some(t)) if number == 14 => format!("14 · {}: {result_text} ({c} of {t}), target {target}", words.name),
        (Some(c), Some(t)) => format!("{number} · {}: {c} of {t} {unit} ({}), target {target}", words.name, pct(c, t)),
        _ => format!("{number} · {}: {}", words.name, reason.as_deref().unwrap_or("not counted")),
    };
    Check {
        number,
        id: words.id.into(),
        name: words.name.into(),
        what_counted: what_counted(ctx, number, settings),
        counted,
        total,
        counted_text,
        result_text,
        target_text: target,
        state,
        state_text: state_text(state, reason.as_deref()),
        not_counted_reason: reason,
        item_unit: unit.into(),
        items_note,
        activities,
        relationships,
        means: means.into(),
        how_to_fix: fix.into(),
        headline,
        deliberate_count: 0,
        fix_first_rank: None,
    }
}

/// Largest value first (or, for negative float, the most negative first); ties by the value's words, then Activity ID.
fn sort_items(items: &mut [ActivityItem], ascending: bool) {
    items.sort_by(|a, b| {
        let by_value = if ascending { a.value_days.partial_cmp(&b.value_days) } else { b.value_days.partial_cmp(&a.value_days) };
        by_value.unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.value.cmp(&b.value)).then_with(|| a.id.cmp(&b.id))
    });
}

fn activity_item(ctx: &Ctx, id: &str, value: String, value_days: Option<f64>) -> ActivityItem {
    ActivityItem { id: id.to_owned(), name: ctx.name(id), value, value_days, deliberate: None }
}

pub(crate) fn relationship_item(ctx: &Ctx, r: &sam_domain::schedule::Relationship) -> RelationshipItem {
    let lag_days = round2(f64::from(r.lag_hours.minutes()) / ctx.day as f64);
    RelationshipItem {
        predecessor: r.predecessor.clone(),
        predecessor_name: ctx.name(&r.predecessor),
        successor: r.successor.clone(),
        successor_name: ctx.name(&r.successor),
        relationship_type: r.relationship_type.clone(),
        lag: days_d(lag_days),
        lag_days,
        deliberate: None,
    }
}

pub(crate) fn activity_item_plain(ctx: &Ctx, id: &str, value: String) -> ActivityItem {
    activity_item(ctx, id, value, None)
}

/// The text of the constraint on `a` that `keep` accepts ("Start On 03-Jan-27").
pub(crate) fn constraint_text(a: &Activity, keep: impl Fn(sam_engine::PrimaryKind) -> bool) -> Option<(sam_engine::PrimaryKind, String)> {
    for constraint in &a.constraints {
        let mut one = a.clone();
        one.constraints = vec![constraint.clone()];
        if let Ok(Some((kind, date))) = sam_engine::primary_constraint(&one)
            && keep(kind)
        {
            let text = match date {
                Some(d) => format!("{} {}", kind.label(), date_text(d)),
                None => kind.label().to_owned(),
            };
            return Some((kind, text));
        }
    }
    None
}

fn items(ctx: &Ctx, number: u32, row: &crate::CheckRow, baseline: &Baseline) -> (Vec<ActivityItem>, Vec<RelationshipItem>, String) {
    let doc = ctx.doc;
    let done = |id: &str| ctx.activity(id).is_some_and(|a| a.status == "completed");
    let rel: Vec<_> = doc.input.relationships.iter().filter(|r| !done(&r.predecessor) || !done(&r.successor)).collect();
    let data_date = norm(&doc.input.project.data_date);
    if matches!(number, 2..=4) {
        let mut list: Vec<RelationshipItem> = rel
.iter()
.filter(|r| match number {
                2 => r.lag_hours.minutes() < 0,
                3 => r.lag_hours.minutes() > 0,
                _ => r.relationship_type != "FS",
            })
.map(|r| relationship_item(ctx, r))
.collect();
        let order = match number {
            2 => "most negative first",
            3 => "longest lags first",
            _ => "grouped by type",
        };
        list.sort_by(|a, b| {
            let lag = if number == 2 { a.lag_days.partial_cmp(&b.lag_days) } else { b.lag_days.partial_cmp(&a.lag_days) }.unwrap_or(std::cmp::Ordering::Equal);
            let first = if number == 4 { a.relationship_type.cmp(&b.relationship_type) } else { std::cmp::Ordering::Equal };
            first.then(lag).then_with(|| a.predecessor.cmp(&b.predecessor)).then_with(|| a.successor.cmp(&b.successor))
        });
        let n = list.len();
        let noun = if n == 1 { "relationship" } else { "relationships" };
        return (vec![], list, format!("{n} {noun}, {order}. Go To opens the chosen one's successor in Activities."));
    }
    let mut list = Vec::new();
    match number {
        14 => {
            for a in &doc.input.activities {
                let ordinary = !matches!(a.activity_type.as_str(), "wbs_summary" | "level_of_effort" | "start_milestone" | "finish_milestone");
                let Some(planned) = baseline.finishes.get(&a.id) else { continue };
                if !ordinary || a.status == "completed" || *planned >= data_date {
                    continue;
                }
                let late = ctx.working_days(planned, &data_date).unwrap_or(0.0);
                list.push(activity_item(ctx, &a.id, format!("Due {}, not finished", date_text(planned)), Some(late)));
            }
        }
        11 => {
            for id in &row.failing_activities {
                let Some(a) = ctx.activity(id) else { continue };
                let planned = baseline
.finishes
.get(id)
.cloned()
.or_else(|| doc.activity_planned_finishes.get(id).or_else(|| ctx.state.activity_planned_finishes.get(id)).map(|v| norm(v)));
                match (ctx.finish_of(a), planned) {
                    (Some(f), Some(p)) => {
                        let late = ctx.working_days(&p, &f).unwrap_or(0.0);
                        list.push(activity_item(ctx, id, format!("Finishes {}, baseline {}", date_text(&f), date_text(&p)), Some(late)));
                    }
                    _ => list.push(activity_item(ctx, id, String::new(), None)),
                }
            }
        }
        _ => {
            for id in &row.failing_activities {
                let Some(a) = ctx.activity(id) else { continue };
                let (value, value_days) = match number {
                    1 => {
                        let pred = rel.iter().any(|r| r.successor == *id);
                        let succ = rel.iter().any(|r| r.predecessor == *id);
                        let text = match (pred, succ) {
                            (false, false) => "No predecessor or successor",
                            (false, true) => "No predecessor",
                            _ => "No successor",
                        };
                        (text.to_owned(), None)
                    }
                    5 => {
                        (standard::hard_text(a).unwrap_or_default(), None)
                    }
                    6 | 7 => match ctx.value(id, "total_float_hr_cnt").and_then(|v| parse_minutes(v).ok()) {
                        Some(m) => {
                            let d = round2(m as f64 / ctx.day_of(a) as f64);
                            (days_d(d), Some(d))
                        }
                        None => (String::new(), None),
                    },
                    8 => {
                        let m = i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes());
                        let d = round2(m as f64 / ctx.day_of(a) as f64);
                        (days_d(d), Some(d))
                    }
                    9 => {
                        let early_before = ctx.value(id, "early_start_date").is_some_and(|d| norm(d) < data_date);
                        let text = match a.status.as_str() {
                            "not_started" => "Starts before the data date",
                            "completed" => "Actual finish after the data date",
                            _ if a.actual_start.as_deref().is_some_and(|d| norm(d) > data_date) => "Actual start after the data date",
                            _ if early_before => "Remaining work starts before the data date",
                            _ => "Dates on the wrong side of the data date",
                        };
                        (text.to_owned(), None)
                    }
                    10 => ("No resource or expense".to_owned(), None),
                    _ => (String::new(), None),
                };
                list.push(activity_item(ctx, id, value, value_days));
            }
        }
    }
    sort_items(&mut list, number == 7);
    let n = list.len();
    let noun = if n == 1 { "activity" } else { "activities" };
    let order = match number {
        6 | 8 | 11 | 14 => "largest first",
        7 => "most negative first",
        _ => "by Activity ID",
    };
    (list, vec![], format!("{n} {noun}, {order}. Go To selects the chosen one in Activities."))
}

fn summarize(checks: &mut [Check]) -> (Summary, FixFirst) {
    let pass = checks.iter().filter(|c| c.state == State::Pass).count();
    let fail = checks.iter().filter(|c| c.state == State::Fail).count();
    let not_counted = checks.len() - pass - fail;
    let counted = pass + fail;
    let all_baseline = checks.iter().filter(|c| c.state == State::NotCounted).all(|c| c.not_counted_reason.as_deref() == Some(texts::NEEDS_BASELINE));
    let not_counted_text = match (not_counted, all_baseline) {
        (0, _) => String::new(),
        (n, true) => format!("{n} need a baseline"),
        (n, false) => format!("{n} not counted"),
    };
    let line = if not_counted == 0 { format!("{pass} of {counted} checks pass") } else { format!("{pass} of {counted} counted checks pass") };
    let mut numbers = Vec::new();
    for n in FIX_FIRST_ORDER {
        if let Some(c) = checks.iter_mut().find(|c| c.number == n && c.state == State::Fail) {
            numbers.push(n);
            c.fix_first_rank = Some(numbers.len());
        }
    }
    let text = if numbers.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = numbers.iter().map(|n| format!("{n} {}", texts::name(*n))).collect();
        format!("Fix first, by what each failure does to the dates: {}", list.join(" · "))
    };
    (
        Summary { pass, fail, not_counted, counted, pass_text: format!("{pass} pass"), fail_text: format!("{fail} fail"), not_counted_text, line },
        FixFirst { numbers, text },
)
}

/// A subject that is not a failing item of the check is refused in plain words.
pub fn require_failing(report: &Report, check: u32, subject: &MarkSubject) -> Result<()> {
    let found = report.checks.iter().find(|c| c.number == check).ok_or_else(|| format!("There is no check {check}; the checks are numbered 1 to 14."))?;
    if marks::check_takes_relationships(check).is_none() {
        return Err(format!("Check {check} lists no items to mark. Items can be marked on checks 1 to 11 and 14."));
    }
    let present = match subject {
        MarkSubject::Activity { activity } => found.activities.iter().any(|i| &i.id == activity),
        MarkSubject::Relationship { predecessor, successor, relationship_type } => found
.relationships
.iter()
.any(|i| &i.predecessor == predecessor && &i.successor == successor && &i.relationship_type == relationship_type),
    };
    if present {
        Ok(())
    } else {
        Err(format!("That item is not one check {check} ({}) lists as failing, so there is nothing to mark.", found.name))
    }
}

/// Mark an item deliberate on a workspace project: the item must be one the check lists as failing now and the reason is
/// required. Writes only the marks file beside the workspace, never the project.
#[cfg(feature = "local-store")]
pub fn mark_item(state: &ProjectState, store: &Workspace, check: u32, subject: MarkSubject, reason: &str) -> Result<Mark> {
    mark_item_in(state, store.path(), check, subject, reason)
}

/// `mark_item` for a workspace file path (the agent operation, which holds the opened project).
pub fn mark_item_in(state: &ProjectState, workspace: &std::path::Path, check: u32, subject: MarkSubject, reason: &str) -> Result<Mark> {
    mark_item_with(state, &crate::shared_records::RecordStore::local(workspace), check, subject, reason)
}

/// `mark_item` through a records store: the workspace's marks file, or a shared project's server record.
pub fn mark_item_with(state: &ProjectState, records: &crate::shared_records::RecordStore, check: u32, subject: MarkSubject, reason: &str) -> Result<Mark> {
    let id = state.document.input.project.id.clone();
    let marks_now = marks::load_in(records, &id)?;
    let report = run_state(state, None, &marks_now)?;
    require_failing(&report, check, &subject)?;
    marks::add_in(records, &id, check, subject, reason, &marks::actor())
}

/// Take a mark back (Remove Mark). Returns whether there was one. Writes only the marks file.
#[cfg(feature = "local-store")]
pub fn unmark_item(store: &Workspace, project_id: &str, check: u32, subject: &MarkSubject) -> Result<bool> {
    marks::remove(store.path(), project_id, check, subject)
}

/// `unmark_item` through a records store.
pub fn unmark_item_with(records: &crate::shared_records::RecordStore, project_id: &str, check: u32, subject: &MarkSubject) -> Result<bool> {
    marks::remove_in(records, project_id, check, subject)
}
