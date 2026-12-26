//! Time Impact Analysis: a fragment of new activities and ties (the event) is inserted into a copy of an update, SAM
//! calculates the copy without and with the fragment at the update's data date with the update's own saved options, and
//! the result gives the delay to the finish, the float the fragment used, the milestones moved and the driving path
//! through the event. The update is never changed: a file is only read, a workspace project is read and copied.
//!
//! Rules (design\0.4\PLAN.md section 4): delay is working days from the finish without to the finish with (positive is
//! later); added is the length in working days of the longest chain through the fragment's own activities; float used is
//! added minus delay, never below 0 nor above added. Reuses Window Analysis's update reader, calculation view, working
//! day measure and path order.
pub mod export;
pub mod report;
pub mod saved;

use crate::window_analysis::measure::{self, ActCalc, CalcView, Measure};
use crate::window_analysis::paths;
use crate::window_analysis::report::{ImportContextUsed, OptionsUsed, Source, Span, Unit};
use crate::window_analysis::updates::{self, Loaded};
use crate::{Command, Result, Session};
use report::*;
use sam_domain::schedule::{Hours, SignedHours};
use sam_domain::workspace::ProjectDocument;
use sam_exchange::project_import::ImportContext;
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
#[cfg(not(feature = "local-store"))]
use crate::window_analysis::Workspace;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn import_context(request: &Request) -> ImportContext {
    let used = request.import_context.clone().unwrap_or(ImportContextUsed {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: false,
    });
    ImportContext {
        automatic_scheduling: used.automatic_scheduling,
        level_during_scheduling: used.level_during_scheduling,
        recalculate_assignment_costs: used.recalculate_assignment_costs,
        admin_use_assigned_calendar_conversions: used.admin_use_assigned_calendar_conversions,
    }
}

#[cfg(feature = "local-store")]
fn open_store(workspace: Option<&Path>) -> Result<Option<Workspace>> {
    // Read only: the workspace is opened for reading and never written.
    workspace.map(Workspace::open_read_only).transpose()
}

#[cfg(not(feature = "local-store"))]
fn open_store(_workspace: Option<&Path>) -> Result<Option<Workspace>> {
    Ok(None)
}

fn load(request: &Request, store: Option<&Workspace>) -> Result<Loaded> {
    updates::load(&request.update, store, &import_context(request))
}

fn update_used(l: &Loaded) -> UpdateUsed {
    let doc = &l.document;
    UpdateUsed {
        label: updates::default_label(&l.source),
        name: doc.name.clone(),
        project_id: doc.input.project.id.clone(),
        data_date: doc.input.project.data_date.clone(),
        source: l.source.clone(),
        source_sha256: l.sha256.clone(),
        source_bytes: l.bytes,
        revision: match &l.source {
            Source::Revision { revision, .. } => *revision,
            _ => None,
        },
        activity_count: doc.input.activities.len(),
        relationship_count: doc.input.relationships.len(),
    }
}

/// The update the wizard's first page names ("NYPS-U04, data date 03-May-27"), read only, before anything is asked.
pub fn inspect(source: &Source, workspace: Option<&Path>) -> Result<UpdateUsed> {
    let store = open_store(workspace)?;
    let none = ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: false,
    };
    let l = updates::load(source, store.as_ref(), &none)?;
    Ok(update_used(&l))
}

/// Run an analysis, reading a workspace (when the update names one) from `workspace`. Nothing is written.
pub fn run(request: &Request, workspace: Option<&Path>) -> Result<Report> {
    let store = open_store(workspace)?;
    run_plain(request, store.as_ref())
}

/// `run` on a workspace already open (the agent operation).
pub fn run_plain(request: &Request, store: Option<&Workspace>) -> Result<Report> {
    let loaded = load(request, store)?;
    run_on(request, &loaded)
}

/// The refusals alone (the wizard's page 2 check), in plain words; empty when the fragment can be calculated.
pub fn check(request: &Request, workspace: Option<&Path>) -> Result<Vec<String>> {
    let store = open_store(workspace)?;
    let loaded = load(request, store.as_ref())?;
    Ok(refusals(request, &loaded.document))
}

pub(crate) fn minutes_per_day(doc: &ProjectDocument, calendar: Option<&str>) -> Option<i64> {
    let cal = match calendar {
        Some(id) => measure::find_calendar(doc, id)?,
        None => &doc.input.calendar,
    };
    let minutes = i64::from(cal.hours_per_day.minutes());
    Some(if minutes > 0 { minutes } else { 8 * 60 })
}

/// The ID of the calendar a fragment activity names (its ID, number or name), else the update's default calendar.
fn calendar_id_of(doc: &ProjectDocument, named: Option<&str>) -> String {
    named
.and_then(|c| measure::find_calendar(doc, c))
.map_or_else(|| named.map_or_else(|| doc.input.calendar.id.clone(), str::to_owned), |c| c.id.clone())
}

fn is_tie_type(t: &str) -> bool {
    matches!(t, "FS" | "SS" | "FF" | "SF")
}

/// The most new activities a fragment may hold: the calculation re-checks the whole schedule for each one, and a
/// fragment of 500 already takes about ten seconds.
pub const MAX_FRAGMENT_ACTIVITIES: usize = 500;
/// The most ties a fragment may hold.
pub const MAX_FRAGMENT_TIES: usize = 2000;

fn day(d: f64) -> String {
    if d.fract() == 0.0 { format!("{}d", d as i64) } else { format!("{d:.2}d") }
}

/// Everything wrong with the request's fragment against this update, in plain words and the order the screen shows it.
fn refusals(request: &Request, doc: &ProjectDocument) -> Vec<String> {
    let mut out = vec![];
    let f = &request.fragment;
    if request.event.trim().is_empty() {
        out.push("Name the event (for example the instruction or notice that caused the delay).".to_owned());
    }
    if let Err(e) = sam_domain::safe_files::refuse_disguising("The event name", &request.event) {
        out.push(e);
    }
    if chrono::NaiveDate::parse_from_str(request.notice_date.trim(), "%Y-%m-%d").is_err() {
        out.push(format!("The notice date {:?} is not a date written YYYY-MM-DD.", request.notice_date));
    }
    if f.activities.is_empty() {
        out.push("The fragment has no new activities. Add at least one activity that the event adds to the work.".to_owned());
    }
    if f.activities.len() > MAX_FRAGMENT_ACTIVITIES || f.ties.len() > MAX_FRAGMENT_TIES {
        out.push(format!(
            "The fragment has {} new activities and {} ties; a Time Impact Analysis takes at most {MAX_FRAGMENT_ACTIVITIES} new activities and {MAX_FRAGMENT_TIES} ties. Describe the event with fewer, larger activities.",
            f.activities.len(),
            f.ties.len()
));
        return out;
    }
    let existing: BTreeSet<String> = doc.input.activities.iter().map(|a| a.id.to_ascii_lowercase()).collect();
    let mut own: BTreeSet<String> = BTreeSet::new();
    for a in &f.activities {
        let id = a.id.as_str();
        if id.trim().is_empty() {
            out.push("A new activity has no ID. Give every new activity an ID the update does not use.".to_owned());
            continue;
        }
        if id.trim() != id {
            out.push(format!("The ID {id:?} starts or ends with a space. Remove it."));
        }
        if let Err(e) = sam_domain::safe_files::refuse_hidden("The new activity ID", id) {
            out.push(e);
        }
        if let Err(e) = sam_domain::safe_files::refuse_disguising("The name of the new activity", &a.name) {
            out.push(e);
        }
        if existing.contains(&id.to_ascii_lowercase()) {
            out.push(format!("{id} is already an activity in the update. Give the new activity an ID the update does not use."));
        }
        if !own.insert(id.to_ascii_lowercase()) {
            out.push(format!("{id} is listed twice in the fragment. Each new activity needs its own ID."));
        }
        if a.name.trim().is_empty() {
            out.push(format!("{id} has no name."));
        }
        if !a.duration_days.is_finite() || a.duration_days <= 0.0 {
            out.push(format!("{id} has a duration of {} working days. Give it more than 0.", a.duration_days));
        }
        if let Some(c) = a.calendar.as_deref()
            && minutes_per_day(doc, Some(c)).is_none()
        {
            out.push(format!("{id} uses the calendar {c}, which the update does not have. Its calendars are: {}. Give the ID, the number or the name of one of them.", measure::calendar_choices(doc)));
        }
    }
    let new_end = |id: &str| f.activities.iter().any(|a| a.id == id);
    let known = |id: &str| new_end(id) || doc.input.activities.iter().any(|a| a.id == id);
    let mut seen_ties: BTreeSet<(String, String)> = BTreeSet::new();
    let mut repeated: BTreeMap<(String, String), usize> = BTreeMap::new();
    for t in &f.ties {
        let (p, s) = (t.predecessor.as_str(), t.successor.as_str());
        // Every reason is reported together.
        if !is_tie_type(&t.tie_type) {
            out.push(format!("The tie {p} to {s} has the type {:?}. Use FS, SS, FF or SF.", t.tie_type));
        }
        if !t.lag_days.is_finite() {
            out.push(format!("The tie {p} to {s} has a lag that is not a number."));
        }
        let mut bad = false;
        for end in [p, s] {
            if !known(end) {
                out.push(format!("The tie {p} to {s} names {end}, which is neither in the update nor a new activity of the fragment."));
                bad = true;
            }
        }
        if bad {
            continue;
        }
        if p == s {
            out.push(format!("{p} is tied to itself. A tie joins two different activities."));
        }
        if !new_end(p) && !new_end(s) {
            out.push(format!("The tie {p} to {s} joins two activities that are already in the update. A tie of the fragment has at least one new activity at an end."));
        }
        if !seen_ties.insert((p.to_owned(), s.to_owned())) {
            *repeated.entry((p.to_owned(), s.to_owned())).or_insert(1usize) += 1;
        }
    }
    // Each repeated tie is said once, with how many times it is listed (not one line per repeat).
    for ((p, s), times) in &repeated {
        out.push(format!("{p} is tied to {s} {times} times. Keep one tie between them."));
    }
    for m in &request.milestones {
        if !doc.input.activities.iter().any(|a| a.id == *m) {
            out.push(format!("The milestone {m} is not in the update."));
        }
    }
    if let Some(c) = request.calendar.as_deref()
        && minutes_per_day(doc, Some(c)).is_none()
    {
        out.push(format!("The calendar {c} is not in the update, so working days cannot be counted on it. Its calendars are: {}. Give the ID, the number or the name of one of them.", measure::calendar_choices(doc)));
    }
    if out.is_empty()
        && let Some(found) = fragment_loop(request)
    {
        out.push(format!("The fragment's own ties make a loop: {found}. Remove or reverse one of them."));
    }
    out
}

/// A loop among the fragment's own activities, named in order, or none.
fn fragment_loop(request: &Request) -> Option<String> {
    let ids: BTreeSet<&str> = request.fragment.activities.iter().map(|a| a.id.as_str()).collect();
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for t in &request.fragment.ties {
        if ids.contains(t.predecessor.as_str()) && ids.contains(t.successor.as_str()) {
            next.entry(t.predecessor.as_str()).or_default().push(t.successor.as_str());
        }
    }
    fn walk<'a>(n: &'a str, next: &BTreeMap<&'a str, Vec<&'a str>>, stack: &mut Vec<&'a str>, done: &mut BTreeSet<&'a str>) -> Option<String> {
        if let Some(i) = stack.iter().position(|s| *s == n) {
            let mut names: Vec<&str> = stack[i..].to_vec();
            names.push(n);
            return Some(names.join(" -> "));
        }
        if done.contains(n) {
            return None;
        }
        stack.push(n);
        for m in next.get(n).into_iter().flatten() {
            if let Some(found) = walk(m, next, stack, done) {
                return Some(found);
            }
        }
        stack.pop();
        done.insert(n);
        None
    }
    let mut done = BTreeSet::new();
    for id in &ids {
        if let Some(found) = walk(id, &next, &mut vec![], &mut done) {
            return Some(found);
        }
    }
    None
}

/// The length in working days of the longest chain through the fragment's own activities: each activity starts as early
/// as its ties among the fragment's activities allow (day 0 at the earliest), and the answer is the latest finish. Ties to
/// the update's activities are not counted here: they are what the delay measures.
fn added_days(request: &Request) -> f64 {
    let acts = &request.fragment.activities;
    let index: BTreeMap<&str, usize> = acts.iter().enumerate().map(|(i, a)| (a.id.as_str(), i)).collect();
    let mut start = vec![0.0f64; acts.len()];
    // Longest-path relaxation; the fragment has no loops (refused before this), so it settles in `len` passes.
    for _ in 0..=acts.len() {
        let mut changed = false;
        for t in &request.fragment.ties {
            let (Some(&p), Some(&s)) = (index.get(t.predecessor.as_str()), index.get(t.successor.as_str())) else { continue };
            let (dp, ds) = (acts[p].duration_days, acts[s].duration_days);
            let need = match t.tie_type.as_str() {
                "SS" => start[p] + t.lag_days,
                "FF" => start[p] + dp + t.lag_days - ds,
                "SF" => start[p] + t.lag_days - ds,
                _ => start[p] + dp + t.lag_days,
            };
            if need > start[s] + 1e-9 {
                start[s] = need;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    acts.iter().enumerate().map(|(i, a)| start[i] + a.duration_days).fold(0.0, f64::max)
}

/// A copy of `doc` with the fragment inserted, built through the same commands the editor uses, and the ties left out.
/// A tie into an activity that is already finished is left out: its dates are fixed, so nothing can push it. Kept, the
/// update's own retained logic would carry the tie through the finished activity into its unfinished successors (found
fn with_fragment(doc: &ProjectDocument, request: &Request) -> Result<(Session, Vec<(String, String)>)> {
    let mut session = Session::new(doc.clone())?;
    let wbs = doc
.input
.wbs
.iter()
.find(|w| w.parent.is_none())
.or_else(|| doc.input.wbs.first())
.map(|w| w.id.clone())
.ok_or("The update has no WBS to put the new activities in.")?;
    let default_calendar = doc.input.calendar.id.clone();
    for a in &request.fragment.activities {
        let calendar = calendar_id_of(doc, a.calendar.as_deref());
        let per_day = minutes_per_day(doc, Some(&calendar)).ok_or_else(|| format!("{} uses the calendar {calendar}, which the update does not have.", a.id))?;
        let minutes = (a.duration_days * per_day as f64).round() as u32;
        session.execute(Command::UpsertActivityPrecise {
            previous_id: None,
            id: a.id.clone(),
            name: a.name.clone(),
            wbs: wbs.clone(),
            duration_hours: Hours::from_minutes(minutes),
            activity_type: None,
        })?;
        if calendar != default_calendar {
            session.execute(Command::AssignActivityCalendar { activity_id: a.id.clone(), calendar_id: calendar })?;
        }
    }
    let mut left_out: Vec<(String, String)> = Vec::new();
    for t in &request.fragment.ties {
        if doc.input.activities.iter().any(|a| a.id == t.successor && a.actual_finish.is_some()) {
            left_out.push((t.predecessor.clone(), t.successor.clone()));
            continue;
        }
        // A lag is counted in the working days of the successor's calendar.
        let calendar = session.document().input.activities.iter().find(|a| a.id == t.successor).map(|a| a.calendar.clone());
        let per_day = minutes_per_day(doc, calendar.as_deref()).unwrap_or(8 * 60);
        session.execute(Command::AddRelationshipPrecise {
            predecessor: t.predecessor.clone(),
            successor: t.successor.clone(),
            relationship_type: t.tie_type.clone(),
            lag_hours: SignedHours::from_minutes((t.lag_days * per_day as f64).round() as i32),
        })?;
    }
    Ok((session, left_out))
}

fn is_milestone(doc: &ProjectDocument, id: &str) -> bool {
    doc.input.activities.iter().any(|a| a.id == id && matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone"))
}

fn name_of(doc: &ProjectDocument, id: &str) -> String {
    doc.activity_names.get(id).cloned().unwrap_or_default()
}

fn settings_used(doc: &ProjectDocument, measure: &Measure, request: &Request) -> SettingsUsed {
    SettingsUsed {
        unit: "working_days".into(),
        calendar: measure.used(),
        options: OptionsUsed {
            critical_method: doc.settings.critical_method.clone(),
            progress_mode: doc.settings.progress_mode.clone(),
            total_float_method: doc.settings.total_float_method.clone(),
            calculation_rules: doc.settings.calculation_rules.clone(),
        },
        data_date: doc.input.project.data_date.clone(),
        milestones_chosen: request.milestones.clone(),
    }
}

fn row_lists(request: &Request, doc: &ProjectDocument, measure: &Measure) -> (Vec<ActivityRow>, Vec<TieRow>) {
    let activities = request
.fragment
.activities
.iter()
.map(|a| {
            let calendar = calendar_id_of(doc, a.calendar.as_deref());
            let per_day = minutes_per_day(doc, Some(&calendar)).unwrap_or(8 * 60);
            // Shown in days of the activity's own calendar.
            let minutes = (a.duration_days * per_day as f64).round() as i64;
            ActivityRow { id: a.id.clone(), name: a.name.clone(), duration: Span { minutes, days: a.duration_days }, calendar }
        })
.collect();
    let name = |id: &str| request.fragment.activities.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_else(|| name_of(doc, id));
    let ties = request
.fragment
.ties
.iter()
.map(|t| TieRow {
            predecessor: t.predecessor.clone(),
            predecessor_name: name(&t.predecessor),
            successor: t.successor.clone(),
            successor_name: name(&t.successor),
            tie_type: t.tie_type.clone(),
            lag: Span { minutes: (t.lag_days * measure.per_day as f64).round() as i64, days: t.lag_days },
        })
.collect();
    (activities, ties)
}

/// The driving path through the event: the longest path of the calculation with the event when it passes through the
/// fragment, else the driving chain from the fragment's last activity to the finish (one driving predecessor before the
/// fragment's first activity), in order.
fn driving_path(request: &Request, with_doc: &ProjectDocument, view: &CalcView) -> (PathKind, Vec<PathStep>) {
    let fragment: BTreeSet<&str> = request.fragment.activities.iter().map(|a| a.id.as_str()).collect();
    let step = |id: &str| {
        let c = view.acts.get(id);
        PathStep {
            activity_id: id.to_owned(),
            name: name_of(with_doc, id),
            fragment: fragment.contains(id),
            start: c.and_then(|c| c.start.clone()),
            finish: c.and_then(|c| c.finish.clone()),
        }
    };
    let longest = paths::ordered(view);
    if longest.iter().any(|id| fragment.contains(id.as_str())) {
        return (PathKind::LongestPath, longest.iter().map(|id| step(id)).collect());
    }
    // The fragment's last activity: the latest finish, then the ID.
    let last = fragment.iter().filter_map(|id| view.acts.get(*id).map(|c| (c.finish.clone().unwrap_or_default(), *id))).max();
    let Some((_, last)) = last else { return (PathKind::None, vec![]) };
    let by_float = |c: &ActCalc| c.total_float.unwrap_or(i64::MAX);
    // Forward: the successor that is tightest (least float, then earliest start, then ID) until none is left.
    let mut forward: Vec<String> = vec![];
    let mut at = last.to_owned();
    let mut seen: BTreeSet<String> = BTreeSet::from([at.clone()]);
    loop {
        let next = with_doc
.input
.relationships
.iter()
.filter(|r| r.predecessor == at && !seen.contains(&r.successor))
.filter_map(|r| view.acts.get(&r.successor).map(|c| (by_float(c), c.start.clone().unwrap_or_default(), r.successor.clone())))
.min();
        let Some((_, _, id)) = next else { break };
        seen.insert(id.clone());
        forward.push(id.clone());
        at = id;
    }
    // Backward from the fragment's last activity along the predecessor that finishes latest, through the fragment, plus
    // one driving predecessor from the update.
    let mut backward: Vec<String> = vec![];
    let mut at = last.to_owned();
    loop {
        let prev = with_doc
.input
.relationships
.iter()
.filter(|r| r.successor == at && !seen.contains(&r.predecessor))
.filter_map(|r| view.acts.get(&r.predecessor).map(|c| (c.finish.clone().unwrap_or_default(), r.predecessor.clone())))
.max();
        let Some((_, id)) = prev else { break };
        seen.insert(id.clone());
        backward.push(id.clone());
        if !fragment.contains(id.as_str()) {
            break;
        }
        at = id;
    }
    let mut ids: Vec<String> = backward.into_iter().rev().collect();
    ids.push(last.to_owned());
    ids.extend(forward);
    (PathKind::DrivingChain, ids.iter().map(|id| step(id)).collect())
}

fn blank_report(request: &Request, l: &Loaded, measure: &Measure, refusals: Vec<String>) -> Report {
    let doc = &l.document;
    let (activities, ties) = row_lists(request, doc, measure);
    Report {
        kind: REPORT_KIND.into(),
        schema_version: REPORT_VERSION,
        event: request.event.clone(),
        notice_date: request.notice_date.clone(),
        name: request.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| request.event.clone()),
        update: update_used(l),
        calculated_on_a_copy: true,
        activities,
        ties,
        finish_without: None,
        finish_with: None,
        delay: None,
        added: Span::default(),
        float_used: None,
        milestones: vec![],
        path_kind: PathKind::None,
        path: vec![],
        refusals,
        notes: vec![],
        settings: settings_used(doc, measure, request),
        analyst_notes: vec![],
    }
}

/// The analysis on an update already read. A refused fragment gives a report with the refusals and no figures.
pub(crate) fn run_on(request: &Request, l: &Loaded) -> Result<Report> {
    let doc = &l.document;
    // neither update of the window"); the report that carries the refusal counts on the update's default calendar.
    let measure = match Measure::new(Unit::WorkingDays, request.calendar.as_deref(), doc, doc) {
        Ok(measure) => measure,
        Err(_) if request.calendar.is_some() => Measure::new(Unit::WorkingDays, None, doc, doc)?,
        Err(e) => return Err(e),
    };
    let refused = refusals(request, doc);
    if !refused.is_empty() {
        return Ok(blank_report(request, l, &measure, refused));
    }
    let data_date = doc.input.project.data_date.clone();
    // Without: SAM's calculation of a copy of the update. With: the same copy plus the fragment.
    let without = measure::recalculate(doc, &data_date).map_err(|e| format!("The update could not be calculated without the event: {e}"))?;
    let (mut session, left_out) = with_fragment(doc, request)?;
    if let Err(e) = session.schedule_at(&data_date) {
        return Err(if e.contains("cycle") {
            format!("The fragment's ties make a loop with the update's logic. {e}")
        } else {
            format!("The update could not be calculated with the event: {e}")
        });
    }
    let calc = session.state().calculation.as_ref().ok_or("The schedule produced no result with the event.")?;
    let with_doc = session.document();
    let with = measure::view_of(with_doc, calc);

    let mut report = blank_report(request, l, &measure, vec![]);
    report.added = measure.span((added_days(request) * measure.per_day as f64).round() as i64);
    report.finish_without = without.finish.clone();
    report.finish_with = with.finish.clone();
    if let (Some(a), Some(b)) = (&without.finish, &with.finish) {
        let delay = measure.amount(a, b)?;
        let added = report.added.minutes;
        // A fragment with no ties uses no float: nothing joins it to the schedule.
        report.float_used = (!request.fragment.ties.is_empty()).then(|| measure.span((added - delay.minutes).clamp(0, added)));
        report.delay = Some(delay);
    } else {
        report.notes.push("The calculation gave no forecast finish, so the delay cannot be measured.".into());
    }
    // Milestones: every milestone of the update, or the chosen activities.
    let ids: Vec<String> = if request.milestones.is_empty() {
        doc.input.activities.iter().filter(|a| is_milestone(doc, &a.id)).map(|a| a.id.clone()).collect()
    } else {
        request.milestones.clone()
    };
    if ids.is_empty() {
        report.notes.push("The update has no milestones to measure. Choose activities to measure, or add milestones.".into());
    }
    let mut rows: Vec<MilestoneRow> = ids
.iter()
.map(|id| {
            let w = without.acts.get(id).and_then(|c| c.finish.clone());
            let x = with.acts.get(id).and_then(|c| c.finish.clone());
            let moved = match (&w, &x) {
                (Some(w), Some(x)) => measure.amount(w, x).ok(),
                _ => None,
            };
            MilestoneRow { activity_id: id.clone(), name: name_of(doc, id), without: w, with: x, moved }
        })
.collect();
    rows.sort_by(|a, b| {
        let m = |r: &MilestoneRow| r.moved.map_or(0, |m| m.minutes);
        m(b).cmp(&m(a)).then_with(|| a.without.cmp(&b.without)).then_with(|| a.activity_id.cmp(&b.activity_id))
    });
    report.milestones = rows;
    let (kind, path) = driving_path(request, with_doc, &with);
    report.path_kind = kind;
    report.path = path;

    let touched: BTreeSet<&str> = request.fragment.ties.iter().flat_map(|t| [t.predecessor.as_str(), t.successor.as_str()]).collect();
    for a in &request.fragment.activities {
        if !touched.contains(a.id.as_str()) {
            report.notes.push(format!("{} has no ties, so it cannot move any date.", a.id));
        } else if !request.fragment.ties.iter().any(|t| t.predecessor == a.id) {
            report.notes.push(format!("{} has no successor, so it ends with no effect on the finish.", a.id));
        }
    }
    // Ties only to finished work: a completed activity's dates are fixed, so a tie to one pushes nothing. The finish can still
    // move because the fragment's own last activity ends after it (an open end), and the warning then says that, not that
    // nothing can move.
    let finished = |id: &str| doc.input.activities.iter().any(|a| a.id == id && a.actual_finish.is_some());
    for (p, s) in &left_out {
        report.notes.push(format!("The tie {p} to {s} was left out of the calculation: {s} is already finished and its dates are fixed, so nothing can push it. The finish is measured without this tie."));
    }
    let own_ids: BTreeSet<&str> = request.fragment.activities.iter().map(|a| a.id.as_str()).collect();
    let outside: Vec<&str> = request
.fragment
.ties
.iter()
.flat_map(|t| [t.predecessor.as_str(), t.successor.as_str()])
.filter(|id| !own_ids.contains(id))
.collect();
    let later_work: Vec<&str> =
        request.fragment.ties.iter().filter(|t| own_ids.contains(t.predecessor.as_str()) && !own_ids.contains(t.successor.as_str())).map(|t| t.successor.as_str()).collect();
    let moved_days = report.delay.filter(|d| d.minutes > 0).map(|d| d.days);
    if !outside.is_empty() && outside.iter().all(|id| finished(id)) {
        report.notes.push(match moved_days {
            Some(days) => format!("Warning: every tie of the fragment is to an activity that is already finished, and a finished activity's dates are fixed, so the fragment pushes no unfinished work. The finish moves {} only because the fragment's own last activity ends after the update's finish; tie the fragment to unfinished work that follows it to measure what the event delays.", day(days)),
            None => "Warning: every tie of the fragment is to an activity that is already finished. A finished activity's dates are fixed, so this fragment cannot move the finish; tie it to work that is not finished.".into(),
        });
    } else if !later_work.is_empty() && later_work.iter().all(|id| finished(id)) {
        report.notes.push(match moved_days {
            Some(days) => format!("Warning: the only work the fragment is tied to after it is already finished, and a finished activity's dates are fixed, so the fragment pushes no unfinished work. The finish moves {} only because the fragment's own last activity ends after the update's finish; tie the fragment to unfinished work that follows it to measure what the event delays.", day(days)),
            None => "Warning: the only work the fragment is tied to after it is already finished. A finished activity's dates are fixed, so nothing after the fragment can be pushed; tie it to unfinished work that follows it.".into(),
        });
    }
    if report.delay.is_some_and(|d| d.minutes == 0) {
        report.notes.push(format!("The event does not move the finish: the fragment's {} of work fits in float.", day(report.added.days)));
    }
    if kind == PathKind::DrivingChain {
        report.notes.push("The longest path does not pass through the fragment; the path shown is the driving chain from the fragment's last activity to the finish.".into());
    }
    Ok(report)
}
