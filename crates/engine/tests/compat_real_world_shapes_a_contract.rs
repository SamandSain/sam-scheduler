//! files stay in the evidence folder, so these networks are small stand-ins of the same shape on a five-day 08:00-17:00
//! calendar). Each test names the real-file activity and the values stored there.
use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};
use serde_json::{Value, json};

fn activity(id: &str, kind: &str, hours: u32, status: &str, actual: (Option<&str>, Option<&str>), remaining: Option<u32>, constraints: Value) -> Value {
    json!({
        "id": id, "wbs": "W", "type": kind, "calendar": "C", "duration_hours": hours,
        "remaining_duration_hours": remaining, "status": status, "duration_type": "fixed_duration_and_units",
        "percent_complete_type": "duration", "actual_start": actual.0, "actual_finish": actual.1,
        "constraints": constraints, "resources": [], "expected_finish": null
    })
}

fn not_started(id: &str, kind: &str, hours: u32) -> Value {
    activity(id, kind, hours, "not_started", (None, None), None, json!([]))
}

fn link(pred: &str, succ: &str, kind: &str) -> Value {
    json!({"predecessor": pred, "successor": succ, "type": kind, "lag_hours": 0})
}

fn schedule(data_date: &str, activities: Vec<Value>, relationships: Vec<Value>) -> Vec<sam_domain::ActivityResult> {
    let project: ProjectSnapshot = serde_json::from_value(json!({
        "case_id": "calc6", "origin": "calc6 stand-in",
        "project": {"id": "P", "data_date": data_date, "planned_start": data_date, "must_finish_by": null},
        "calendar": {"id": "C", "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 160, "hours_per_year": 2080,
            "work_intervals": [["08:00", "12:00"], ["13:00", "17:00"]], "working_weekdays": [1, 2, 3, 4, 5], "exceptions": []},
        "wbs": [{"id": "W", "parent": null}],
        "activities": activities,
        "relationships": relationships,
    }))
.unwrap();
    let settings: ScheduleSettings = serde_json::from_value(json!({
        "admin_use_assigned_calendar_conversions": true, "automatic_scheduling": false, "calculation_rules": "source_22_12",
        "critical_method": "total_float", "critical_threshold_hours": 0, "default_project": "P", "float_end_date": "each_project",
        "forecast_start_during_scheduling": false, "ignore_external_relationships": false, "lag_calendar": "predecessor",
        "level_during_scheduling": false, "make_open_ended_critical": false, "multiple_float_paths": false, "origin": "calc6",
        "progress_mode": "retained_logic", "recalculate_assignment_costs": false, "start_to_start_lag_from": "early_start",
        "total_float_method": "smallest_of_start_and_finish", "use_expected_finish": true
    }))
.unwrap();
    sam_engine::compat::calculate(&project, &settings).unwrap()
}

fn value(out: &[sam_domain::ActivityResult], id: &str, field: &str) -> String {
    out.iter().find(|a| a.key.activity == id).unwrap().values[field].clone()
}

/// but an LOE keeps that working start as its late date (the 19.12 release: 2025-12-01 07:00 late start, late finish, remaining late
/// dates), not the end of the day before.
#[test]
fn start_on_start_milestone_late_date_is_the_working_start() {
    let out = schedule("2027-03-01 08:00", vec![
        not_started("T", "task_dependent", 40),
        activity("M", "start_milestone", 0, "not_started", (None, None), None,
            json!([{"kind": "sam_start_on_v1", "date": "2027-03-03 08:00"}])),
    ], vec![]);
    assert_eq!(value(&out, "M", "late_start_date"), "2027-03-03 08:00");
    assert_eq!(value(&out, "M", "late_end_date"), "2027-03-03 08:00");
}

/// (Mon 2022-05-02 07:00), not the previous working end on Friday.
#[test]
fn alap_start_milestone_sits_at_the_start_of_the_next_work() {
    let out = schedule("2027-03-01 08:00", vec![
        not_started("P", "task_dependent", 8),
        activity("M", "start_milestone", 0, "not_started", (None, None), None, json!([{"kind": "sam_as_late_as_possible_v1"}])),
        not_started("Q", "task_dependent", 40),
        not_started("S", "task_dependent", 8),
    ], vec![link("P", "M", "FS"), link("M", "S", "FS"), link("Q", "S", "FS")]);
    assert_eq!(value(&out, "M", "early_start_date"), "2027-03-08 08:00");
    assert_eq!(value(&out, "M", "early_end_date"), "2027-03-08 08:00");
}

/// early finish (the 19.12 release: 2024-10-10 17:00, 60 h remaining), not at its own start.
#[test]
fn successor_free_loe_ends_with_its_open_ff_predecessors() {
    let out = schedule("2027-03-03 08:00", vec![
        activity("A", "task_dependent", 40, "in_progress", (Some("2027-03-01 08:00"), None), Some(24), json!([])),
        not_started("F", "task_dependent", 24),
        activity("L", "level_of_effort", 0, "in_progress", (Some("2027-03-01 08:00"), None), Some(0), json!([])),
    ], vec![link("A", "F", "FS"), link("A", "L", "SS"), link("F", "L", "FF")]);
    assert_eq!(value(&out, "L", "early_end_date"), "2027-03-10 17:00");
}

/// the next work (the 19.12 release: early and remaining dates 2026-03-23 07:00 after its predecessor's 03-22 17:00).
#[test]
fn in_progress_zero_remaining_task_held_by_ff_takes_the_next_start() {
    let out = schedule("2027-03-01 08:00", vec![
        not_started("F", "task_dependent", 16),
        activity("Z", "task_dependent", 8, "in_progress", (Some("2027-02-25 08:00"), None), Some(0), json!([])),
    ], vec![link("F", "Z", "FF")]);
    assert_eq!(value(&out, "Z", "early_start_date"), "2027-03-03 08:00");
    assert_eq!(value(&out, "Z", "early_end_date"), "2027-03-03 08:00");
}

/// (the completed activity sits at its latest bound), past its own late finish (the 19.12 release: 2024-05-27 07:00 to 17:00, free float 0).
#[test]
fn alap_task_moves_to_its_completed_successors_early_date() {
    let out = schedule("2027-03-01 08:00", vec![
        not_started("X", "task_dependent", 40),
        activity("A", "task_dependent", 8, "not_started", (None, None), None, json!([{"kind": "sam_as_late_as_possible_v1"}])),
        activity("C", "task_dependent", 8, "completed", (Some("2027-02-22 08:00"), Some("2027-02-22 17:00")), Some(0), json!([])),
    ], vec![link("A", "C", "FS"), link("X", "C", "FS")]);
    assert_eq!(value(&out, "C", "early_start_date"), "2027-03-05 17:00", "the completed successor sits at its latest bound");
    assert_eq!(value(&out, "A", "early_start_date"), "2027-03-05 08:00");
    assert_eq!(value(&out, "A", "early_end_date"), "2027-03-05 17:00");
}

/// Progress predecessor that is suspended (no Resume Date) elapses only while the predecessor worked, from its actual start to its
/// suspend date (16 h there), and the rest counts from its remaining start (A1100 restarted 24 h after A1050's 2027-01-18 08:00, at
/// 01-21 08:00). Here: 16 h worked, SS 24, 8 h left after P's restart Mon 8 Mar 08:00.
#[test]
fn ss_lag_from_a_suspended_predecessor_elapses_only_while_it_worked() {
    let mut p = activity("P", "task_dependent", 40, "in_progress", (Some("2027-03-01 08:00"), None), Some(24), json!([]));
    p["suspend_date"] = json!("2027-03-02 17:00");
    let s = activity("S", "task_dependent", 16, "in_progress", (Some("2027-03-02 08:00"), None), Some(8), json!([]));
    let mut ss = link("P", "S", "SS");
    ss["lag_hours"] = json!(24);
    let out = schedule("2027-03-08 08:00", vec![p, s], vec![ss]);
    assert_eq!(value(&out, "P", "early_start_date"), "2027-03-08 08:00");
    assert_eq!(value(&out, "S", "early_start_date"), "2027-03-09 08:00");
    // Free float counts the lag the same way: S starts 8 h after P's
    // restart, which leaves P no room; counting the lag as elapsed since P's actual start would leave 8 h.
    assert_eq!(value(&out, "P", "free_float_hr_cnt"), "0");
}
