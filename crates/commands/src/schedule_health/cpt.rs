//! Check 12, the critical path test. On a copy of the project, 600 working days are added to the first unfinished activity
//! on the longest path (in path order: the relationships between its activities, ties by the earlier early start, finish and Activity ID), the copy is recalculated with the project's own
//! schedule options at its data date, and the project finish is compared with the original. An unbroken path moves the
//! finish by all 600 days. When it does not, the original longest path is walked from the tested activity: the first
//! activity that moved less is the break, with its cause in plain words. The project is never changed; the copy is dropped.
//!
//! When the longest path begins at an activity a constraint holds (a Mandatory Finish on a milestone, say), the work that
//! drives into it is off the path, and a delay to that work never reaches the finish: the break this test exists to find.
//! So the test starts upstream: back from the path's first activity through each one's latest-finishing predecessor (the
//! one that drives it by its dates), and the walk then meets the held activity as the break (0.4 end-of-build finding,
//! 2 Dec 2026, on the pump station case the screens use).
use super::report::*;
use super::texts::{self, days, relationship_word};
use super::{Ctx, norm, round2};
use sam_domain::schedule::{Activity, Hours};
use std::collections::{BTreeMap, BTreeSet};

const ROWS_NOTE: &str = "The longest path from the tested activity; the first that moved less is where it breaks.";

/// The check's table row and the detail under it. The copy is recalculated once.
pub(super) fn run(ctx: &Ctx) -> (Check, CriticalPathTest) {
    let (detail, reason) = match test(ctx) {
        Ok(detail) => (detail, None),
        Err(reason) => (not_run(&reason), Some(reason)),
    };
    let words = &texts::WORDS[11];
    let (state, counted, counted_text, result_text) = match (&reason, detail.finish_moved_days) {
        (None, Some(moved)) => (
            if detail.passed { State::Pass } else { State::Fail },
            Some(moved.max(0.0).round() as u64),
            format!("{} of {TEST_DAYS} days", days(moved.max(0.0))),
            if detail.passed { "Unbroken" } else { "Broken" }.to_owned(),
),
        _ => (State::NotCounted, None, String::new(), String::new()),
    };
    let check = Check {
        number: 12,
        id: words.id.into(),
        name: words.name.into(),
        what_counted: "Finish moves with 600 days on the path".into(),
        counted,
        total: counted.map(|_| u64::from(TEST_DAYS)),
        counted_text,
        result_text,
        target_text: format!("all {TEST_DAYS}"),
        state,
        state_text: super::state_text(state, reason.as_deref()),
        not_counted_reason: reason.clone(),
        item_unit: "activities".into(),
        items_note: String::new(),
        activities: vec![],
        relationships: vec![],
        means: words.means.into(),
        how_to_fix: detail.how_to_fix.clone(),
        headline: format!("12 · {}: {}", words.name, detail.headline),
        deliberate_count: 0,
        fix_first_rank: None,
    };
    (check, detail)
}

fn not_run(reason: &str) -> CriticalPathTest {
    CriticalPathTest {
        tested: None,
        added_days: TEST_DAYS,
        finish_before: None,
        finish_after: None,
        finish_moved_days: None,
        of_days: TEST_DAYS,
        passed: false,
        headline: format!("not counted: {reason}"),
        explanation: format!("The test could not run: {reason}."),
        how_to_fix: if reason == texts::NOT_SCHEDULED { texts::NOT_SCHEDULED_FIX.into() } else { String::new() },
        rows: vec![],
        rows_note: String::new(),
        break_activity: None,
        cause: None,
        cause_text: None,
    }
}

/// A constraint that holds an activity's dates in the forward pass: its label and its date as printed.
fn holding_constraint(a: &Activity) -> Option<(&'static str, Option<String>)> {
    use sam_engine::PrimaryKind::*;
    for constraint in &a.constraints {
        let mut one = a.clone();
        one.constraints = vec![constraint.clone()];
        if let Ok(Some((kind, date))) = sam_engine::primary_constraint(&one)
            && matches!(kind, MandatoryStart | MandatoryFinish | StartOn | FinishOn | StartOnOrAfter | FinishOnOrAfter)
        {
            return Some((kind.label(), date.map(date_text)));
        }
    }
    None
}

/// The work that drives into the longest path's first activity when a constraint holds that activity, nearest first;
/// empty when the path's first activity is not held.
fn upstream_chain(ctx: &Ctx, members: &BTreeSet<String>) -> (Vec<String>, Option<String>) {
    let doc = ctx.doc;
    let by_id: BTreeMap<&str, &Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let on_path: Vec<&Activity> = doc.input.activities.iter().filter(|a| members.contains(&a.id) && ctx.start_of(a).is_some()).collect();
    let on_path = ctx.in_path_order(on_path);
    let Some(first) = on_path.first().copied() else { return (vec![], None) };
    if holding_constraint(first).is_none() {
        return (vec![], None);
    }
    let mut chain = Vec::new();
    let mut seen = BTreeSet::new();
    let mut at = first;
    loop {
        let driver = doc
.input
.relationships
.iter()
.filter(|r| r.successor == at.id)
.filter_map(|r| by_id.get(r.predecessor.as_str()).copied())
.filter(|p| !matches!(p.activity_type.as_str(), "level_of_effort" | "wbs_summary"))
.filter(|p| ctx.finish_of(p).is_some())
.max_by(|a, b| ctx.finish_of(a).cmp(&ctx.finish_of(b)).then_with(|| b.id.cmp(&a.id)));
        let Some(p) = driver else { break };
        if members.contains(&p.id) || !seen.insert(p.id.clone()) {
            break;
        }
        chain.push(p.id.clone());
        at = p;
    }
    (chain, Some(first.id.clone()))
}

fn moved_text(days_moved: f64) -> String {
    if days_moved > 0.0 { format!("+{}d", days(days_moved)) } else { format!("{}d", days(days_moved)) }
}

fn title(id: &str, name: &str) -> String {
    if name.is_empty() { id.to_owned() } else { format!("{id} {name}") }
}

fn test(ctx: &Ctx) -> Result<CriticalPathTest, String> {
    let doc = ctx.doc;
    if ctx.calc.is_none() {
        return Err(texts::NOT_SCHEDULED.into());
    }
    let path_members = ctx.path_members();
    let (upstream, held_start) = upstream_chain(ctx, &path_members);
    let mut members = path_members.clone();
    members.extend(upstream.iter().cloned());
    let candidates: Vec<&Activity> = doc
.input
.activities
.iter()
.filter(|a| members.contains(&a.id) && a.status != "completed")
.filter(|a| !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary" | "start_milestone" | "finish_milestone"))
.collect();
    let candidates = ctx.in_path_order(candidates);
    let tested = *candidates.first().ok_or("nothing on the longest path is unfinished")?;
    let before = ctx.project_finish().ok_or("the project has no finish date")?;

    // The copy: the tested activity's duration (and remaining duration) grows by 600 of its own calendar's working days.
    let add = u32::try_from(i64::from(TEST_DAYS) * ctx.day_of(tested)).map_err(|_| "600 working days are too long to add to this activity's duration".to_owned())?;
    let mut copy = doc.clone();
    {
        let a = copy.input.activities.iter_mut().find(|a| a.id == tested.id).ok_or("the tested activity is missing")?;
        let (old_duration, remaining) = (a.duration_hours, a.remaining_duration_hours.unwrap_or(a.duration_hours));
        a.duration_hours = Hours::from_minutes(a.duration_hours.minutes().saturating_add(add));
        if a.status != "not_started" || a.remaining_duration_hours.is_some() {
            a.remaining_duration_hours = Some(Hours::from_minutes(remaining.minutes().saturating_add(add)));
        }
        // R26-UNITS: the activity's assignments follow its longer duration by its duration type, as a planner's own edit would
        // (the units follow a held Units/Time, the Units/Time follows held units), so the copy can be calculated.
        crate::assignments::follow_duration_change(a, old_duration, remaining).map_err(|e| format!("the copy could not be calculated ({e})"))?;
    }
    let mut session = crate::Session::new(copy).map_err(|e| format!("the copy could not be calculated ({e})"))?;
    session.schedule_at(&doc.input.project.data_date).map_err(|e| format!("the copy could not be calculated ({e})"))?;
    let calc2 = session.state().calculation.as_ref().ok_or("the copy produced no calculation")?;
    let values2: BTreeMap<&str, &BTreeMap<String, String>> = calc2.activities.iter().map(|a| (a.key.activity.as_str(), &a.values)).collect();
    let finish2 = |a: &Activity| -> Option<String> {
        a.actual_finish
.as_deref()
.map(norm)
.or_else(|| values2.get(a.id.as_str()).and_then(|v| v.get("early_end_date")).filter(|v| !v.trim().is_empty()).map(|v| norm(v)))
    };
    let after = calc2.project_finish_v1.as_deref().map(norm).or_else(|| {
        session
.document()
.input
.activities
.iter()
.filter(|a| !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary"))
.filter_map(&finish2)
.max()
    });
    let after = after.ok_or("the copy has no finish date")?;
    let moved = ctx.working_days(&before, &after)?;
    let full = f64::from(TEST_DAYS) - 0.005;
    let passed = moved >= full;

    // The longest path from the tested activity, in path order.
    let path: Vec<&Activity> = doc
.input
.activities
.iter()
.filter(|a| members.contains(&a.id) && !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary"))
.filter(|a| ctx.finish_of(a).is_some())
.collect();
    let path = ctx.in_path_order(path);
    let at = path.iter().position(|a| a.id == tested.id).unwrap_or(0);
    let mut rows = Vec::new();
    let mut break_at: Option<usize> = None;
    for a in &path[at..] {
        let finish_before = ctx.finish_of(a);
        let moved_days = match (&finish_before, finish2(a)) {
            (Some(b), Some(f)) => ctx.working_days(b, &f).ok(),
            _ => None,
        };
        let fully = moved_days.is_some_and(|d| d >= full);
        let is_break = !fully && break_at.is_none() && !passed;
        if is_break {
            break_at = Some(rows.len());
        }
        rows.push(PathRow {
            id: a.id.clone(),
            name: ctx.name(&a.id),
            note: holding_constraint(a).map(|(label, _)| label.to_owned()),
            finish_before_text: finish_before.as_deref().map(date_text).unwrap_or_default(),
            finish_before,
            moved_days,
            moved_text: moved_days.map(moved_text).unwrap_or_default(),
            moved_fully: fully,
            is_break,
        });
        if is_break {
            break;
        }
    }

    let tested_ref = ActivityRef { id: tested.id.clone(), name: ctx.name(&tested.id) };
    let intro = match (&held_start, upstream.contains(&tested.id)) {
        (Some(held), true) => format!(
            "In a copy, SAM added {TEST_DAYS} working days to {}, the first unfinished activity of the work leading into {}, where the longest path begins, and recalculated.",
            title(&tested.id, &tested_ref.name),
            title(held, &ctx.name(held))
),
        _ => format!(
            "In a copy, SAM added {TEST_DAYS} working days to {}, the first unfinished activity on the longest path, and recalculated.",
            title(&tested.id, &tested_ref.name)
),
    };
    let headline = format!("the finish moved {} of {TEST_DAYS} days", days(moved.max(0.0)));
    if passed {
        return Ok(CriticalPathTest {
            tested: Some(tested_ref),
            added_days: TEST_DAYS,
            finish_before: Some(before),
            finish_after: Some(after),
            finish_moved_days: Some(round2(moved)),
            of_days: TEST_DAYS,
            passed: true,
            headline,
            explanation: format!("{intro} The finish moved by all {TEST_DAYS} days, so a delay on the longest path reaches the project finish. The schedule itself was not changed."),
            how_to_fix: "Nothing to fix: the longest path carries a delay through to the finish.".into(),
            rows,
            rows_note: ROWS_NOTE.into(),
            break_activity: None,
            cause: None,
            cause_text: None,
        });
    }

    // Where it broke and why: the cause is looked for in this order.
    let break_activity: Option<ActivityRef>;
    let cause: Option<BreakCause>;
    let cause_text: Option<String>;
    let sentence: String;
    let fix: String;
    if let Some(k) = break_at {
        let b = path[at + k];
        let b_ref = ActivityRef { id: b.id.clone(), name: ctx.name(&b.id) };
        let b_title = title(&b_ref.id, &b_ref.name);
        let previous = (k > 0).then(|| path[at + k - 1]);
        if let Some((label, date)) = holding_constraint(b) {
            let with_date = match &date {
                Some(d) => format!("{label} ({d})"),
                None => label.to_owned(),
            };
            cause = Some(BreakCause::Constraint);
            cause_text = Some(format!("its {with_date} holds it and everything after it"));
            sentence = format!("the path breaks at {b_title}, whose {with_date} holds it and everything after it.");
            let replacement = if label.contains("Start") { "Start On or Before" } else { "Finish On or Before" };
            fix = format!(
                "Replace the {label} with a {replacement} constraint, or move the date to the project's Must Finish By, so lateness shows as negative float while the finish moves with the work. The schedule itself was not changed."
);
        } else if !doc.input.relationships.iter().any(|r| r.predecessor == b.id) {
            cause = Some(BreakCause::OpenEnd);
            cause_text = Some("it has no successor, so the delay stops there (an open end)".into());
            sentence = format!("the path breaks at {b_title}, which has no successor, so the delay stops there (an open end).");
            fix = format!("Link {} to a successor (usually the project's finish milestone) so a delay on it reaches the project finish. The schedule itself was not changed.", b.id);
        } else if let Some((p, r)) = previous.and_then(|p| {
            doc.input.relationships.iter().find(|r| r.predecessor == p.id && r.successor == b.id && (r.relationship_type != "FS" || r.lag_hours.minutes() != 0)).map(|r| (p, r))
        }) {
            let lag = round2(f64::from(r.lag_hours.minutes()) / ctx.day as f64);
            let lag_words = if r.lag_hours.minutes() != 0 { format!(" with a lag of {}d", days(lag)) } else { String::new() };
            let text = format!("the link into it from {} is {}{lag_words}, so the delay does not carry through in full", p.id, relationship_word(&r.relationship_type));
            cause = Some(BreakCause::Link);
            sentence = format!("the path breaks at {b_title}: {text}.");
            cause_text = Some(text);
            fix = format!(
                "Make the link from {} to {} finish to start with no lag, or put the wait or the overlap into activities of their own. The schedule itself was not changed.",
                p.id, b.id
);
        } else {
            cause = Some(BreakCause::OtherPath);
            cause_text = Some("it is driven by another path, so the delay on this one does not reach it".into());
            sentence = format!("the path breaks at {b_title}, which is driven by another path, so the delay on this one does not reach it.");
            fix = format!("{} is held by another path that finishes later; look at that path's logic and constraints to see why it ends there. The schedule itself was not changed.", b.id);
        }
        break_activity = Some(b_ref);
    } else {
        break_activity = None;
        cause = Some(BreakCause::OtherPath);
        cause_text = Some("the finish is driven by another path".into());
        sentence = "every activity on the longest path moved, but the project finish did not follow: another path drives the finish.".into();
        fix = "Look at the path that drives the project finish and the constraints and open ends on it. The schedule itself was not changed.".into();
    }
    Ok(CriticalPathTest {
        tested: Some(tested_ref),
        added_days: TEST_DAYS,
        finish_before: Some(before),
        finish_after: Some(after),
        finish_moved_days: Some(round2(moved)),
        of_days: TEST_DAYS,
        passed: false,
        headline,
        explanation: format!("{intro} An unbroken path moves the finish by all {TEST_DAYS} days. This one did not: {sentence}"),
        how_to_fix: fix,
        rows,
        rows_note: ROWS_NOTE.into(),
        break_activity,
        cause,
        cause_text,
    })
}
