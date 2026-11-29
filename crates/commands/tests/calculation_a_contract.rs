//! Run 7 calc6: Resource Dependent activities placed by their Expected Finish (RD-EF) and the E5 Mandatory placements,
//! against the 25.12 release (fixtures/calc6/expected.json: every TASK, TASKRSRC and PROJECT scheduling value of each case the standard behaviour wrote, the
//! input pinned by SHA-256; values SAM still differs on are left out and named in the test notes).
//!   to Wednesday 27 Jan and to Friday 29 Jan, a day the four-day crew does not work): the completed A1080 that reopens by its
//!   Expected Finish works its crew calendar's hours from its own actual finish (Thu 7 Jan 17:00) to the crew's last working
//!   finish at or before the Expected Finish (120 h, 110 h, 120 h), from the data date Mon 11 Jan 08:00: early end Mon 1 Feb
//!   08:00, Thu 28 Jan 08:00, Mon 1 Feb 08:00; remaining 112 h, 96 h, 112 h; late dates that length back on the crew calendar
//!   from the last time both calendars work before its late bound (11 Jan 06:00 to 28 Jan 17:00, total float -8). A1070's
//!   Mandatory Start on an activity-calendar holiday the crew works (Thu 14 Jan 06:00) holds its late start there, so A1030,
//!   A1010, A1020 and A1000 take their late dates from it; A1070's float counts from its assignment's finish (-10).
//! - Capture c3 (a reference case, the 25.12 release): crew Monday to Thursday 08:00-19:00, Expected Finish Fri 12 Mar 17:00, data date Mon 8 Mar
//!   08:00: 40 crew hours, early end Thu 11 Mar 19:00, remaining 32 h, late 4 Mar 17:00 to 11 Mar 17:00. Left out (SAM still
//!   differs): the started activity's Planned Finish and its actual units (target_end_date, act_work_qty, act_reg_qty).
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;
use std::collections::BTreeMap;

fn check(only: &[&str]) {
    let dir = format!("{}/tests/fixtures/calc6", env!("CARGO_MANIFEST_DIR"));
    let expected: Value = serde_json::from_slice(&std::fs::read(format!("{dir}/expected.json")).unwrap()).unwrap();
    let mut seen = 0;
    for (name, e) in expected.as_object().unwrap() {
        if !only.contains(&name.as_str()) {
            continue;
        }
        seen += 1;
        let context = project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        };
        let bytes = std::fs::read(format!("{dir}/{name}.xer")).unwrap();
        assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
        let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
        let mut session = sam_commands::Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let calc = session.state().calculation.as_ref().unwrap();
        let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
        let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
        let rows = |table: &str| -> Vec<BTreeMap<String, String>> {
            xer.table(table).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
        };
        let tasks = rows("TASK");
        let codes: BTreeMap<String, String> = tasks.iter().map(|r| (r["task_id"].clone(), r["task_code"].clone())).collect();
        let resources: BTreeMap<String, String> = rows("RSRC").iter().map(|r| (r["rsrc_id"].clone(), r["rsrc_short_name"].clone())).collect();
        let mut keyed: BTreeMap<(&str, String), BTreeMap<String, String>> = BTreeMap::new();
        for r in &tasks {
            keyed.insert(("TASK", r["task_code"].clone()), r.clone());
        }
        for r in rows("TASKRSRC") {
            let key = format!("{}|{}", codes.get(&r["task_id"]).cloned().unwrap_or_default(), resources.get(&r["rsrc_id"]).cloned().unwrap_or_default());
            keyed.insert(("TASKRSRC", key), r);
        }
        for r in rows("PROJECT") {
            keyed.insert(("PROJECT", "$project".into()), r);
        }
        let mut differences = Vec::new();
        let mut compared = 0;
        for (table, table_rows) in e["tables"].as_object().unwrap() {
            for (key, fields) in table_rows.as_object().unwrap() {
                let row = keyed.get(&(table.as_str(), key.clone())).unwrap_or_else(|| panic!("{name} {table} {key}"));
                for (field, value) in fields.as_object().unwrap() {
                    let (sam, compat) = (row.get(field).map(String::as_str).unwrap_or(""), value.as_str().unwrap());
                    let numeric = ["_cost", "_qty", "_hr_cnt", "_per_hr"].iter().any(|s| field.ends_with(s));
                    let same = match (numeric, sam.parse::<f64>(), compat.parse::<f64>()) {
                        (true, Ok(a), Ok(b)) => (a - b).abs() < 1e-9,
                        _ => sam == compat,
                    };
                    if !same {
                        differences.push(format!("{name} {table} {key} {field}: SAM {sam:?}, the standard behaviour {compat:?}"));
                    }
                    compared += 1;
                }
            }
        }
        assert!(compared > 0, "{name}");
        assert!(differences.is_empty(), "{} of {compared} values differ from the 25.12 release:\n{}", differences.len(), differences.join("\n"));
    }
    assert_eq!(seen, only.len(), "fixtures named in the test are in expected.json");
}

/// every value that follows from them.
#[test]
fn completed_rd_activity_reopened_by_expected_finish_works_crew_hours_from_its_actual_finish() {
    check(&["rd_expected_finish_reopened"]);
}

/// The same input with A1080's Expected Finish on Wednesday 27 Jan 17:00 (110 crew hours, early end Thu 28 Jan 08:00, remaining
/// 96 h, late 11 Jan 09:00 to 28 Jan 09:00) and on Friday 29 Jan 17:00, a crew day off (the same placement as Thursday's).
#[test]
fn rd_expected_finish_ends_at_the_crews_last_working_finish() {
    check(&["rd_expected_finish_wednesday", "rd_expected_finish_friday"]);
}

/// Capture c3: the crew works past the activity calendar's day (08:00-19:00), so the early end is the crew's 19:00 and the late
/// finish the last time both calendars work (17:00), 40 crew hours back to Thu 4 Mar 17:00.
#[test]
fn rd_expected_finish_early_end_on_crew_hours_late_end_on_both_calendars() {
    check(&["rd_expected_finish_crew_hours_end"]);
}

/// hours back from Mon 1 Feb 17:00 (Fri 29 Jan 08:00); its early dates are the crew's next start after that and 18 crew hours on
/// (Mon 1 Feb 06:00 to Tue 2 Feb 15:00), its assignment 08:00 to 17:00 (restart and reend), total float -8 from the assignment.
#[test]
fn rd_mandatory_finish_early_dates_start_at_the_crews_next_working_time() {
    check(&["rd_mandatory_finish_crew_span"]);
}

/// pub-compat-mcp-typ-rd-lag-ss (coverage development case, the 25.12 release): a Fixed Duration and Units Resource Dependent activity whose two
/// crews carry their own Units/Time (1 an hour) is placed by them: the six-day crew from the first common working time Thu 5 Mar
/// 08:00 to Wed 11 Mar 08:00, the ten-hour crew 16 h of lag later, 9 Mar 14:30 to 16 Mar 14:30; remaining 61.5 h, late start 17 Mar
/// 10:30 (the lagged crew's late start 18 Mar 17:00 less its lag), late ends at the last time both calendars work (25 Mar 15:00 and
/// 17:00), total float 66.5, free float 58.5. Left out: the assignments' act_ot_qty (release 0, SAM blank).
#[test]
fn fixed_duration_rd_activity_is_placed_by_its_assignments_with_their_lag() {
    check(&["rd_fixed_duration_assignment_lag"]);
}

/// 2027-01-08 17:00 after 16 working hours, without a Resume Date; the lag elapsed only while it worked, so the In Progress A1100
/// restarts 24 h after A1050's restart Mon 18 Jan 08:00, at Thu 21 Jan 08:00 (the standard values for every activity).
#[test]
fn ss_lag_from_a_suspended_predecessor_elapses_only_while_it_worked() {
    check(&["suspended_predecessor_ss_lag"]);
}

/// The Suspend Date now lives in the model (calc6): the import reads TASK.suspend_date (with or without a Resume Date), the Schedule
/// sees it, and the calculated XER export writes both dates back as the file held them (the same R2b input).
#[test]
fn suspend_and_resume_dates_round_trip_through_the_model() {
    let dir = format!("{}/tests/fixtures/calc6", env!("CARGO_MANIFEST_DIR"));
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let bytes = std::fs::read(format!("{dir}/suspended_predecessor_ss_lag.xer")).unwrap();
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    let a = |id: &str| preview.document.input.activities.iter().find(|a| a.id == id).unwrap().clone();
    assert_eq!((a("A1050").suspend_date.as_deref(), a("A1050").resume_date.as_deref()), (Some("2027-01-08 17:00"), None));
    assert_eq!((a("A1100").suspend_date.as_deref(), a("A1100").resume_date.as_deref()), (Some("2027-01-08 17:00"), Some("2027-01-20 08:00")));
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let calc = session.state().calculation.as_ref().unwrap();
    let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
    let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
    let t = xer.table("TASK").unwrap();
    let (code, suspend, resume) = (t.field("task_code").unwrap(), t.field("suspend_date").unwrap(), t.field("resume_date").unwrap());
    let row = |id: &str| t.rows.iter().find(|r| r[code] == id).unwrap();
    assert_eq!((row("A1050")[suspend].as_str(), row("A1050")[resume].as_str()), ("2027-01-08 17:00", ""));
    assert_eq!((row("A1100")[suspend].as_str(), row("A1100")[resume].as_str()), ("2027-01-08 17:00", "2027-01-20 08:00"));
}

/// start bound from the negative-lag SS link wins the tie with the FF bound whatever the order, late start Thu 11 Mar 17:00. (The
/// development case itself, unswapped, is compared in the 475 list.)
#[test]
fn negative_ss_start_bound_wins_a_late_date_tie() {
    check(&["late_tie_negative_ss_rows_swapped"]);
}

/// a zero-duration task (not started, or In Progress with no remaining work) held by an FF link that ends a work period sits at the
/// start of the next work period (Friday 17:00 -> Saturday 07:00 on a six-day calendar, Saturday 17:00 -> Monday 07:00, 12:00 ->
/// 13:00 after the lunch break), not at the link's date.
#[test]
fn zero_duration_task_held_by_ff_at_a_period_end_takes_the_next_work_start() {
    check(&["zero_duration_ff_period_end_friday", "zero_duration_ff_period_end_saturday", "zero_duration_ff_lunch", "zero_remaining_in_progress_ff"]);
}

/// remaining work and only an SF successor takes its late start from that successor under Progress Override (A1030 late start
/// Fri 19 Mar 08:00, 16 h before A1020's late finish), and an In Progress LOE after a completed FS 2.5 h predecessor with FF successors
/// only takes its re-derived actual start Thu 11 Mar 10:30 as its late start (total float -13.5 under start float).
#[test]
fn in_progress_loe_late_start_follows_compat() {
    check(&["loe_late_start_progress_override", "loe_late_start_retained_logic"]);
}

/// Apr 17:00, 160 h remaining) even with an FS successor driven earlier; and the same LOE started by this Schedule (Not Started in the
/// file, without Planned dates) takes Planned Start Mon 8 Mar 08:00 (its early start) and Planned Finish 200 h on, Fri 9 Apr 17:00.
#[test]
fn in_progress_loe_ends_with_its_sf_predecessor() {
    check(&["loe_sf_predecessor_finish", "loe_started_by_schedule_planned_start"]);
    let dir = format!("{}/tests/fixtures/calc6", env!("CARGO_MANIFEST_DIR"));
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    for (name, start, finish) in [
        ("loe_started_by_schedule_planned_start", "2027-03-08 08:00", "2027-04-09 17:00"),
        ("loe_late_start_retained_logic", "2027-03-01 08:00", "2027-03-17 12:00"),
    ] {
        let bytes = std::fs::read(format!("{dir}/{name}.xer")).unwrap();
        let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context.clone()).unwrap();
        let mut session = sam_commands::Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let calc = session.state().calculation.as_ref().unwrap();
        let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
        let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
        let t = xer.table("TASK").unwrap();
        let (code, ts, te) = (t.field("task_code").unwrap(), t.field("target_start_date").unwrap(), t.field("target_end_date").unwrap());
        let row = t.rows.iter().find(|r| r[code] == "A1050").unwrap();
        assert_eq!((row[ts].as_str(), row[te].as_str()), (start, finish), "{name} A1050 Planned dates");
    }
}

/// date as expected.
#[test]
fn start_milestone_with_mandatory_start_at_its_logic_date_schedules_as_compat() {
    check(&["start_milestone_mandatory_at_logic"]);
}

/// (or one-shift) calendar with an SF 12.25 h successor. Under Actual Dates the standard behaviour keeps the whole lag in the backward pass: the
/// remaining late start is 12.25 h of the lag calendar before the successor's late finish (2027-03-09 20:45 two shifts, 11:45 one
/// shift and on the successor's calendar), late finish that plus the 24 h remaining; under Retained Logic the elapsed lag is used.
#[test]
fn sf_successor_lag_of_an_in_progress_task_under_actual_dates() {
    check(&["sf_late_in_progress_actual_dates", "sf_late_one_shift", "sf_late_lag_calendar_successor", "sf_late_retained_logic"]);
}

/// and whose only successor (FF) is complete loses its actual start: Not Started, early dates at the predecessor's finish with no
/// duration (Thu 11 Mar 08:00), late dates at the successor's actual finish (Thu 4 Mar 17:00), total float -32.
#[test]
fn in_progress_loe_with_an_open_predecessor_and_a_completed_successor_restarts() {
    check(&["loe_open_predecessor_completed_successor", "loe_open_predecessor_actual_dates"]);
}

/// starts the Longest Path (A1050 Y with A1000, A1010, A1030, A1040, A1070; A1020 and A1060 N), as in the five development cases
/// a reference case/-108/-206/-208/-210 (A1180).
#[test]
fn in_progress_loe_at_the_open_finish_is_on_the_longest_path() {
    check(&["loe_ff_predecessor_at_project_finish"]);
    let dir = format!("{}/tests/fixtures/calc6", env!("CARGO_MANIFEST_DIR"));
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let bytes = std::fs::read(format!("{dir}/loe_ff_predecessor_at_project_finish.xer")).unwrap();
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let calc = session.state().calculation.as_ref().unwrap();
    let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
    let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
    let t = xer.table("TASK").unwrap();
    let (code, flag) = (t.field("task_code").unwrap(), t.field("driving_path_flag").unwrap());
    let flags: BTreeMap<&str, &str> = t.rows.iter().map(|r| (r[code].as_str(), r[flag].as_str())).collect();
    for (activity, compat) in [("A1000", "Y"), ("A1010", "Y"), ("A1020", "N"), ("A1030", "Y"), ("A1040", "Y"), ("A1050", "Y"), ("A1060", "N"), ("A1070", "Y")] {
        assert_eq!(flags.get(activity).copied(), Some(compat), "{activity} driving_path_flag");
    }
}

/// Schedules a calc6 fixture input and returns its exported TASK and TASKRSRC rows by activity ID (the assignment rows as
/// (activity ID, rsrc_id) pairs).
fn exported_rows(name: &str) -> (BTreeMap<String, BTreeMap<String, String>>, Vec<(String, BTreeMap<String, String>)>) {
    let dir = format!("{}/tests/fixtures/calc6", env!("CARGO_MANIFEST_DIR"));
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let bytes = std::fs::read(format!("{dir}/{name}.xer")).unwrap();
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let calc = session.state().calculation.as_ref().unwrap();
    let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
    let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
    let rows = |table: &str| -> Vec<BTreeMap<String, String>> {
        let t = xer.table(table).unwrap();
        t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()
    };
    let tasks: BTreeMap<String, BTreeMap<String, String>> = rows("TASK").into_iter().map(|r| (r["task_code"].clone(), r)).collect();
    let code_of: BTreeMap<String, String> = tasks.values().map(|t| (t["task_id"].clone(), t["task_code"].clone())).collect();
    let assignments = rows("TASKRSRC").into_iter().map(|r| (code_of[&r["task_id"]].clone(), r)).collect();
    (tasks, assignments)
}

/// Dependent activity without Planned dates whose crew works Monday to Thursday 06:00-11:00 and 12:00-17:00 beside a five-day
/// 08:00-17:00 activity calendar. Its Planned Start is the crew's first working time at or after the actual start (Fri 5 Mar 08:00 ->
/// Mon 8 Mar 06:00; Thu 4 Mar 06:00 stays), its Planned Finish the actual start plus 60 h on the activity calendar moved back to the
/// crew's last working finish (Mon 15 Mar 12:00 -> 11:00), its Planned Duration the activity calendar's hours between them (51,
/// 59, 59); A1030, with a second assignment on the activity calendar, starts with the earlier of its assignments; each assignment's
/// planned Units/Time spreads its units over its own calendar from its own Planned Start (A1020 60 over 55 h from Thu 06:00).
#[test]
fn started_rd_activity_planned_dates_follow_its_crew_calendar() {
    check(&["rd_started_on_crew_day_off", "rd_started_before_activity_hours", "rd_started_crew_lunch_finish"]);
    for (name, a1020, a1030_start, crew_rates) in [
        ("rd_started_on_crew_day_off", ("2027-03-08 06:00", "2027-03-16 11:00", "51"), "2027-03-05 08:00", ("1.09090909090909", "1.2")),
        ("rd_started_before_activity_hours", ("2027-03-04 06:00", "2027-03-15 11:00", "59"), "2027-03-04 06:00", ("1.09090909090909", "1.2")),
        ("rd_started_crew_lunch_finish", ("2027-03-04 08:00", "2027-03-15 11:00", "59"), "2027-03-04 08:00", ("1.13207547169811", "1.33333333333333")),
    ] {
        let (tasks, assignments) = exported_rows(name);
        let t = &tasks["A1020"];
        assert_eq!((t["target_start_date"].as_str(), t["target_end_date"].as_str(), t["target_drtn_hr_cnt"].as_str()), a1020, "{name} A1020");
        assert_eq!(tasks["A1030"]["target_start_date"], a1030_start, "{name} A1030 Planned Start");
        assert_eq!(tasks["A1030"]["target_drtn_hr_cnt"], "24", "{name} A1030 Planned Duration");
        let crew = |code: &str| assignments.iter().find(|(c, r)| c == code && r["rsrc_id"] == "300").map(|(_, r)| r).unwrap();
        assert_eq!(crew("A1020")["target_qty_per_hr"], crew_rates.0, "{name} A1020 crew rate");
        assert_eq!(crew("A1030")["target_qty_per_hr"], crew_rates.1, "{name} A1030 crew rate");
    }
}

/// (finished Fri 5 Mar 17:00) whose only FF successor finished Thu 4 Mar 17:00 is completed by the Schedule, actual start and finish
/// Fri 5 Mar 17:00 (data date Mon 8 Mar 08:00), as Retained Logic already does.
#[test]
fn loe_finished_by_its_ff_successor_under_actual_dates() {
    check(&["loe_completed_by_ff_successor_actual_dates"]);
}

/// completed Resource Dependent A1010, Mon 1 Mar 08:00 to Tue 2 Mar 17:00 on a five-day 08:00-17:00 calendar, its crew on a six-day
/// 07:00-17:00 one: the assignment's planned Units/Time is its 16 units over the crew's 17 h between them, 0.941176470588235.
/// (The capture is leveled; this checks the completed activity, which leveling does not move.)
#[test]
fn completed_rd_assignment_on_a_crew_calendar_spreads_its_units_over_the_crew_hours() {
    let (_, assignments) = exported_rows("rd_completed_crew_calendar_rate");
    let row = assignments.iter().find(|(code, _)| code == "A1010").map(|(_, r)| r).unwrap();
    assert_eq!(row["target_qty_per_hr"], "0.941176470588235");
}

/// Finish): A1030 in progress with its Expected Finish Thu 11 Mar 17:00 before the data date Mon 15 Mar 08:00 has no remaining
/// duration and stays at the data date (early dates 03-15 08:00) whatever its SF 8 predecessor A1020 bounds: not started (bound
/// 03-15 17:00, which the standard behaviour does not apply) or completed; its late dates and A1020's follow the SF link backward (A1020 late start
/// 03-12 08:00, total float -8).
#[test]
fn in_progress_task_past_its_expected_finish_ignores_finish_side_bounds() {
    check(&["expected_finish_passed_sf_from_not_started", "expected_finish_passed_sf_from_completed"]);
}
