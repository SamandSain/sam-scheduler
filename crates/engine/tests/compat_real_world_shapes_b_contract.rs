//! these networks are small stand-ins of the same shape on five-day 08:00-17:00 calendars). Each test names the real-file case and
use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};
use serde_json::{Value, json};

fn activity(id: &str, kind: &str, calendar: &str, hours: u32, status: &str, actual: (Option<&str>, Option<&str>)) -> Value {
    json!({
        "id": id, "wbs": "W", "type": kind, "calendar": calendar, "duration_hours": hours,
        "remaining_duration_hours": if status == "not_started" { None } else { Some(0) }, "status": status,
        "duration_type": "fixed_duration_and_units", "percent_complete_type": "duration", "actual_start": actual.0,
        "actual_finish": actual.1, "constraints": [], "resources": [], "expected_finish": null
    })
}

fn link(pred: &str, succ: &str, kind: &str) -> Value {
    json!({"predecessor": pred, "successor": succ, "type": kind, "lag_hours": 0})
}

fn calendar(id: &str, closed: &[&str]) -> Value {
    json!({"id": id, "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 160, "hours_per_year": 2080,
        "work_intervals": [["08:00", "12:00"], ["13:00", "17:00"]], "working_weekdays": [1, 2, 3, 4, 5],
        "exceptions": closed.iter().map(|d| json!({"kind": "sam_dated_override_v1", "date": d, "work_intervals": []})).collect::<Vec<_>>()})
}

/// A completed task G, then an In Progress LOE L (on its own calendar) FF 0 into D; D follows the not-started X (FS) and ends the
/// project on Wed 10 Mar 17:00. `loe_closed` are the LOE calendar's non-working days. Retained Logic, Longest Path.
fn schedule(loe_closed: &[&str]) -> Vec<sam_domain::ActivityResult> {
    let project: ProjectSnapshot = serde_json::from_value(json!({
        "case_id": "calc8", "origin": "calc8 stand-in",
        "project": {"id": "P", "data_date": "2027-03-01 08:00", "planned_start": "2027-02-22 08:00", "must_finish_by": null},
        "calendar": calendar("C", &[]),
        "additional_calendars": [calendar("S", loe_closed)],
        "wbs": [{"id": "W", "parent": null}],
        "activities": [
            activity("G", "task_dependent", "C", 8, "completed", (Some("2027-02-22 08:00"), Some("2027-02-22 17:00"))),
            activity("L", "level_of_effort", "S", 0, "in_progress", (Some("2027-02-23 08:00"), None)),
            activity("X", "task_dependent", "C", 56, "not_started", (None, None)),
            activity("D", "task_dependent", "C", 8, "not_started", (None, None)),
        ],
        "relationships": [link("G", "L", "FS"), link("L", "D", "FF"), link("X", "D", "FS")],
    }))
.unwrap();
    let settings: ScheduleSettings = serde_json::from_value(json!({
        "admin_use_assigned_calendar_conversions": true, "automatic_scheduling": false, "calculation_rules": "source_22_12",
        "critical_method": "longest_path", "critical_threshold_hours": 0, "default_project": "P", "float_end_date": "each_project",
        "forecast_start_during_scheduling": false, "ignore_external_relationships": false, "lag_calendar": "predecessor",
        "level_during_scheduling": false, "make_open_ended_critical": false, "multiple_float_paths": false, "origin": "calc8",
        "progress_mode": "retained_logic", "recalculate_assignment_costs": false, "start_to_start_lag_from": "early_start",
        "total_float_method": "smallest_of_start_and_finish", "use_expected_finish": true
    }))
.unwrap();
    sam_engine::compat::calculate(&project, &settings).unwrap()
}

fn value(out: &[sam_domain::ActivityResult], id: &str, field: &str) -> String {
    out.iter().find(|a| a.key.activity == id).unwrap().values[field].clone()
}

/// not-started task two months later): the LOE's own seasonal calendar does not work between its end and the date its successor
/// takes, which another predecessor sets. The LOE ends earlier on the clock, so it does not drive the successor: The standard behaviour leaves it, and
/// the completed work behind it, off the Longest Path. Here L ends Tue 9 Mar 17:00 (its calendar is closed on Wed 10 Mar) and D
/// finishes Wed 10 Mar 17:00 after X.
#[test]
fn loe_ending_in_its_own_calendars_gap_before_the_successor_does_not_drive_it() {
    let out = schedule(&["2027-03-10"]);
    assert_eq!(value(&out, "L", "early_end_date"), "2027-03-09 17:00");
    assert_eq!(value(&out, "D", "early_end_date"), "2027-03-10 17:00");
    assert_eq!(value(&out, "D", "sam_longest_path_v1"), "Y");
    assert_eq!(value(&out, "X", "sam_longest_path_v1"), "Y");
    assert_eq!(value(&out, "L", "sam_longest_path_v1"), "N");
    assert_eq!(value(&out, "G", "sam_longest_path_v1"), "N");
}

/// The same network with the LOE's calendar open on Wed 10 Mar: L ends with D, and the tie keeps it (and G behind it) on the path.
#[test]
fn loe_ending_with_its_successor_still_drives_it() {
    let out = schedule(&[]);
    assert_eq!(value(&out, "L", "early_end_date"), "2027-03-10 17:00");
    assert_eq!(value(&out, "L", "sam_longest_path_v1"), "Y");
}

/// starts and whose finish three not-started As Late As Possible FF predecessors tie. The standard path runs back through P, not through
/// the As Late As Possible predecessor with the later early finish. Here Q (As Late As Possible, after B) is moved up to finish
/// with X on Thu 4 Mar 17:00; P finishes Wed 3 Mar 17:00 and starts X on Thu 08:00; E ends the project.
#[test]
fn free_float_path_takes_the_starting_predecessor_before_an_alap_one_tied_by_its_placement() {
    let mut p = activity("P", "task_dependent", "C", 40, "in_progress", (Some("2027-02-22 08:00"), None));
    p["remaining_duration_hours"] = json!(24);
    let mut x = activity("X", "task_dependent", "C", 16, "in_progress", (Some("2027-02-23 08:00"), None));
    x["remaining_duration_hours"] = json!(8);
    let mut q = activity("Q", "task_dependent", "C", 16, "not_started", (None, None));
    q["constraints"] = json!([{"kind": "sam_as_late_as_possible_v1"}]);
    let project: ProjectSnapshot = serde_json::from_value(json!({
        "case_id": "calc8", "origin": "calc8 stand-in",
        "project": {"id": "P", "data_date": "2027-03-01 08:00", "planned_start": "2027-02-22 08:00", "must_finish_by": null},
        "calendar": calendar("C", &[]),
        "wbs": [{"id": "W", "parent": null}],
        "activities": [activity("B", "task_dependent", "C", 8, "not_started", (None, None)), p, q, x,
            activity("E", "task_dependent", "C", 8, "not_started", (None, None))],
        "relationships": [link("B", "Q", "FS"), link("P", "X", "FS"), link("Q", "X", "FF"), link("X", "E", "FS")],
    }))
.unwrap();
    let settings: ScheduleSettings = serde_json::from_value(json!({
        "admin_use_assigned_calendar_conversions": true, "automatic_scheduling": false, "calculation_rules": "source_22_12",
        "critical_method": "total_float", "critical_threshold_hours": 0, "default_project": "P", "float_end_date": "each_project",
        "forecast_start_during_scheduling": false, "ignore_external_relationships": false, "lag_calendar": "predecessor",
        "level_during_scheduling": false, "make_open_ended_critical": false, "multiple_float_paths": true,
        "float_paths": {"method": "free_float", "limit_paths": true, "max_paths": 1, "endpoint": null}, "origin": "calc8",
        "progress_mode": "retained_logic", "recalculate_assignment_costs": false, "start_to_start_lag_from": "early_start",
        "total_float_method": "smallest_of_start_and_finish", "use_expected_finish": true
    }))
.unwrap();
    let out = sam_engine::compat::calculate(&project, &settings).unwrap();
    assert_eq!(value(&out, "Q", "early_end_date"), "2027-03-04 17:00", "As Late As Possible moved Q up to X's finish");
    assert_eq!(value(&out, "X", "early_start_date"), "2027-03-04 08:00");
    for (id, order) in [("P", "1"), ("X", "2"), ("E", "3")] {
        assert_eq!(value(&out, id, "float_path"), "1", "{id}");
        assert_eq!(value(&out, id, "float_path_order"), order, "{id}");
    }
    for id in ["Q", "B"] {
        let row = out.iter().find(|a| a.key.activity == id).unwrap();
        assert!(!row.values.contains_key("float_path") || row.values["float_path"].is_empty(), "{id} is on no path");
    }
}
