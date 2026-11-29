//! Expected finish dates ("Use Expected Finish Dates"): a task's remaining duration is taken from its
//! expected finish. Not-started As Late As Possible tasks keep their original duration.
use super::*;

/// A not-started ALAP activity keeps its original duration even with an expected finish. An In Progress one
/// keeps its remaining duration too: The 25.12 release public corpus, the single-project files with Use Expected Finish Dates on
/// kept it in 17 of 17 In Progress ALAP tasks, Expected Finish passed or not (a reference case, Expected Finish 11-02 before
pub(super) fn alap_not_started(st: Status, constraints: &[(Cstr, Option<Dt>)]) -> bool {
    st != Status::Completed && constraints.iter().any(|(k, _)| *k == Cstr::AsLateAsPossible)
}

/// The expected finish a task's remaining duration is taken from, when the project uses expected
/// finish dates and the task is not completed.
/// `rd_window`: a Resource Dependent activity in the window placement takes its
/// Expected Finish as a task does (unverified).
pub(super) fn expect(s: &ScheduleSettings, a: &Activity, st: Status, alap_not_started: bool, rd_window: bool) -> Result<Option<Dt>> {
    if s.use_expected_finish && st != Status::Completed && !alap_not_started && (rd_window || kind(&a.activity_type)? == Kind::Task) {
        opt(&a.expected_finish)
    } else {
        Ok(None)
    }
}

/// Forward pass: the remaining duration of a task with an expected finish.
pub(super) fn remaining_from_expected(a: &Act<'_>, cal: &CompatCalendar, start: Dt, dd_start: Dt, dur: &mut i64) -> Result<()> {
    // With expected finish dates in use, a task's remaining duration
    // is the work time from its early start to its expected finish,
    // none if that has passed (seen: R08 A1050 and A1120, 18 h and
    // 1 h to 0; Q03 A1060 77 h to 10 h; R12 A1040 and A1050;
    // N18 A1170; not started, P01 A1140, A1760, A1780, A1810; not
    // with the option off, R14 A1040).
    // Tried and removed (calcP,): keeping the remaining duration when a Resume Date pushed the start past the Expected
    // Finish fits a reference case and 13 more corpus tasks but not 12 others (a reference case, a reference case, a reference case, a reference case,
    // a reference case...: The standard behaviour leaves 0), and no field in the files separates them; the passed Expected Finish leaves 0.
    if let Some(x) = a.expect {
        let _ = dd_start;
        //:
        // ALAP 17 of 17 kept, against 9 kept / 31 to 0 for
        // unconstrained ones (the rule above).
        if a.has(constraints::Cstr::AsLateAsPossible).is_some() && cal.pos(x)? <= cal.pos(start)? {
            return Ok(());
        }
        *dur = (cal.pos(x)? - cal.pos(start)?).max(0);
    }
    Ok(())
}

/// Forward pass: whether a not-started task whose expected finish is still ahead of its start (`dur`, the
/// remaining duration `remaining_from_expected` left, is positive) keeps that placement against a
/// finish bound past it. restores the original duration back from the FF bound when the start that
/// gives is not before the task's start-side bound, and otherwise keeps the expected finish placement
/// 2027-01-19 11:45 to the FF bound 01-26 11:45 after its start bound 2026-11-09 08:30; a reference case
/// keeps 2026-10-23 11:15 to its Expected Finish 10-27 17:30, 19.75 h, as 38 h back from its FF bound
/// expected finish already passed, and In Progress tasks, keep the earlier rule (no receipt).
pub(super) fn keeps_expected_placement(a: &Act<'_>, dur: i64, restored: i64, restored_start: i64, start: i64) -> bool {
    a.status == Status::NotStarted && a.expect.is_some() && dur > 0 && restored != dur && restored_start < start
}

/// Forward pass: a driving FF link restores the original duration for a not-started task with an
/// expected finish.
pub(super) fn restore_original_on_driving_ff(a: &Act<'_>, ff_bounds: &[Dt], bound: Dt, dur: &mut i64) {
    if a.status == Status::NotStarted && a.expect.is_some() && ff_bounds.contains(&bound) {
        *dur = a.original;
    }
    // Calc4 r8: an In Progress task with an Expected Finish still ahead keeps its input remaining duration, started back from
    // efpast4 listing, In Progress, Expected Finish after the data date): 5 of 5 whose finish is held by an FF link keep the
    // remaining (a reference case a reference case: remaining 50 h, FF 4 from A1140, early 9 Jan 10:00 to 16 Jan 12:00, SAM 14 Jan 12:00 to
    // 16 Jan 12:00 with the 16 h the Expected Finish gave; a reference case, a reference case, a reference case, a reference case), against 17
    // with an FF link that does not hold the finish, which take the Expected Finish's remaining.
    if a.status == Status::InProgress && a.kind == Kind::Task && a.rd.is_empty() && a.expect.is_some() && *dur > 0 && ff_bounds.contains(&bound) {
        *dur = a.remaining;
    }
}

/// Free float is zero for an activity with an expected finish.
pub(super) fn zero_free_float(s: &ScheduleSettings, a: &Act<'_>) -> bool {
    s.use_expected_finish && a.expected_finish
}

/// How a Schedule treated the Expected Finish dates a project holds (EF-1). It mirrors `expect`
/// and `alap_not_started` on the stored activities, so the notice the Schedule gives names the
/// same activities the passes used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Not completed Task Dependent activities whose remaining duration came from the Expected Finish.
    pub used: usize,
    /// Not Started As Late As Possible activities that kept their original duration.
    pub kept_original: usize,
    /// Expected Finish dates a Schedule did not use because Use Expected Finish Dates is off.
    pub ignored: usize,
}

/// Count the Expected Finish dates in `activities` by what a Schedule under `s` does with them.
/// Milestones, Level of Effort, WBS Summary and completed activities never use one.
pub fn usage(s: &ScheduleSettings, activities: &[Activity]) -> Usage {
    let mut u = Usage::default();
    for a in activities {
        if a.expected_finish.is_none() || a.activity_type != "task_dependent" || a.status == "completed" {
            continue;
        }
        let alap = a.status == "not_started"
            && a.constraints.iter().any(|c| c.get("kind").and_then(|k| k.as_str()) == Some("sam_as_late_as_possible_v1"));
        if !s.use_expected_finish {
            u.ignored += 1;
        } else if alap {
            u.kept_original += 1;
        } else {
            u.used += 1;
        }
    }
    u
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(kind: &str, status: &str, expected: Option<&str>, constraints: Vec<serde_json::Value>) -> Activity {
        let mut a: Activity = serde_json::from_value(serde_json::json!({
            "id": "A", "wbs": "W", "type": kind, "calendar": "C", "duration_hours": 8,
            "status": status, "duration_type": "fixed_duration_and_units", "percent_complete_type": "duration",
            "actual_start": null, "actual_finish": null, "constraints": constraints, "resources": [],
            "expected_finish": expected,
        }))
.expect("activity");
        a.expected_finish = expected.map(str::to_owned);
        a
    }

    fn settings(on: bool) -> ScheduleSettings {
        let mut s = base_settings();
        s.use_expected_finish = on;
        s
    }

    fn base_settings() -> ScheduleSettings {
        serde_json::from_value(serde_json::json!({
            "origin": "test", "ignore_external_relationships": false, "make_open_ended_critical": false,
            "use_expected_finish": true, "automatic_scheduling": false, "level_during_scheduling": false,
            "recalculate_assignment_costs": false, "progress_mode": "retained_logic",
            "start_to_start_lag_from": "actual_start", "critical_method": "total_float",
            "critical_threshold_hours": 0, "float_end_date": "each_project",
            "total_float_method": "smallest_of_start_and_finish", "lag_calendar": "predecessor",
            "multiple_float_paths": false, "admin_use_assigned_calendar_conversions": true,
            "forecast_start_during_scheduling": false, "default_project": "P"
        }))
.expect("settings")
    }

    #[test]
    fn usage_counts_by_what_the_schedule_does() {
        let alap = serde_json::json!({"kind": "sam_as_late_as_possible_v1"});
        let all = [
            activity("task_dependent", "not_started", Some("2026-01-09 17:00"), vec![]),
            activity("task_dependent", "in_progress", Some("2026-01-09 17:00"), vec![]),
            activity("task_dependent", "not_started", Some("2026-01-09 17:00"), vec![alap]),
            activity("task_dependent", "completed", Some("2026-01-09 17:00"), vec![]),
            activity("finish_milestone", "not_started", Some("2026-01-09 17:00"), vec![]),
            activity("task_dependent", "not_started", None, vec![]),
        ];
        assert_eq!(usage(&settings(true), &all), Usage { used: 2, kept_original: 1, ignored: 0 });
        assert_eq!(usage(&settings(false), &all), Usage { used: 0, kept_original: 0, ignored: 3 });
    }
}
