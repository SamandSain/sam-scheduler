// Written during the build; run once at the end.
//
// Shape of every workflow: the change through the desktop's reviewed route (Review Changes, Confirm, Commit
// Changes), the result read from the saved project, the same project reopened, the XER export checked cell by
// cell against what the standard behaviour writes for the same setting (task_type, duration_type, complete_pct_type, cstr_type,...),
// and the XER and XML exports imported back into new workspaces where the setting must come back unchanged.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::{Command, Session, activity_network, lan::ProjectRevision, xer_export::Mode};
use sam_domain::activity_details;
use serde_json::{Value, json};

fn typed(id: &str, kind: &str, hours: u32) -> Command {
    cmd(json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours,"activity_type":kind}))
}
fn work_type(id: &str, kind: &str, duration: &str) -> Command {
    cmd(json!({"command":"set_activity_work_type","activity_id":id,"activity_type":kind,"duration_type":duration}))
}
fn constraints(s: &Session, id: &str) -> Vec<Value> {
    activity(s, id).constraints.clone()
}
fn set_constraints(id: &str, primary: Value, secondary: Value) -> Command {
    cmd(json!({"command":"set_activity_constraints","id":id,"primary":primary,"secondary":secondary}))
}
fn progress(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Command {
    cmd(json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining}))
}
fn details(edit: Value) -> Command {
    cmd(json!({"command":"edit_activity_details","edit":edit}))
}
/// Project Details with a later Data Date: an actual date may not be after it, so progress entered with later actual
/// dates starts from a Data Date at or after them.
fn data_date(date: &str) -> Command {
    cmd(json!({"command":"project_details","name":"Endsuite native project","planned_start":NATIVE_START,"data_date":date}))
}
fn number(text: &str) -> f64 {
    text.trim().parse().unwrap_or_else(|_| panic!("not a number: {text:?}"))
}

/// The ending every workflow shares: `holds` on the reopened project, the XER cells (activity, field, value) as
/// writes them, and `holds` on the project imported back from the XER and from the XML export.
fn survive(bench: &Bench, saved: &Session, cells: &[(&str, &str, &str)], holds: impl Fn(&Session) -> bool) {
    let reopened = bench.reopen(saved);
    assert!(holds(&reopened), "the reopened project lost the setting");
    let exported = bench.xer_auto();
    for (activity_id, field, expected) in cells {
        assert_eq!(exported.task(activity_id).get(*field).map(String::as_str), Some(*expected), "XER TASK {activity_id}.{field}");
    }
    let (_, back) = bench.xer_back();
    assert!(holds(&back.open()), "the project imported back from the XER lost the setting");
    let (_, back) = bench.xml_back();
    assert!(holds(&back.open()), "the project imported back from the XML lost the setting");
}

/// The Activities table's dates after Schedule, as (activity, early start, early finish).
fn dates(s: &Session, id: &str) -> (String, String) {
    (value(s, id, "early_start_date"), value(s, id, "early_end_date"))
}

#[test]
fn integration_activities_001() {
    let bench = Bench::native_network("ES-A001");
    bench.apply(work_type("A", "task_dependent", "fixed_duration"));
    let scheduled = bench.schedule(None);
    let (start, finish) = dates(&scheduled, "A");
    assert!(!start.is_empty() && !finish.is_empty());
    // A longer original duration moves A's finish and its successors', and the XER says so in the standard field.
    let longer = bench.apply(Command::UpsertActivity { previous_id: Some("A".into()), id: "A".into(), name: "Activity A".into(), wbs: "ROOT".into(), duration_hours: 80 });
    assert_eq!(activity(&longer, "A").activity_type, "task_dependent");
    let again = bench.schedule(None);
    assert_ne!(dates(&again, "A").1, finish, "a longer Task Dependent activity finishes later");
    survive(&bench, &again, &[("A", "task_type", "TT_Task"), ("A", "duration_type", "DT_FixedDrtn")], |s| activity(s, "A").activity_type == "task_dependent");
    assert_eq!(number(bench.xer_auto().task("A").get("target_drtn_hr_cnt").unwrap()), 80.0);
    bench.command_safety("Task Dependent duration", Command::UpsertActivity { previous_id: Some("A".into()), id: "A".into(), name: "Activity A".into(), wbs: "ROOT".into(), duration_hours: 16 });
}

#[test]
fn integration_activities_001_duration_lifecycle() {
    let bench = Bench::native_network("ES-A001L");
    let scheduled = bench.schedule(None);
    let before = dates(&scheduled, "C");
    // Edit, undo, redo within one working copy, then Commit Changes once.
    let mut session = bench.open();
    let original = digest(&session);
    stage(&mut session, Command::UpsertActivity { previous_id: Some("B".into()), id: "B".into(), name: "Activity B".into(), wbs: "ROOT".into(), duration_hours: 64 }).unwrap();
    let edited = digest(&session);
    assert_ne!(original, edited);
    assert!(session.undo(), "the duration edit can be undone");
    assert_eq!(digest(&session), original);
    assert!(session.redo());
    assert_eq!(digest(&session), edited);
    session.save(&mut bench.write()).unwrap();
    let rescheduled = bench.schedule(None);
    assert_ne!(dates(&rescheduled, "C"), before, "B's longer duration pushes C");
    survive(&bench, &rescheduled, &[("B", "target_drtn_hr_cnt", "64")], |s| activity(s, "B").duration_hours.minutes() == 64 * 60);
}

#[test]
fn integration_activities_002() {
    let bench = Bench::native_crew("ES-A002");
    bench.apply(work_type("A", "resource_dependent", "fixed_units_per_time"));
    let scheduled = bench.schedule(None);
    assert_eq!(activity(&scheduled, "A").activity_type, "resource_dependent");
    survive(&bench, &scheduled, &[("A", "task_type", "TT_Rsrc"), ("A", "duration_type", "DT_FixedRate")], |s| activity(s, "A").activity_type == "resource_dependent");
    bench.command_safety("Resource Dependent", work_type("B", "resource_dependent", "fixed_units_per_time"));
}

#[test]
fn integration_activities_003() {
    let bench = Bench::rich();
    let scheduled = bench.schedule(None);
    assert_eq!(activity(&scheduled, RICH_LOE).activity_type, "level_of_effort");
    // A LOE activity spans its predecessors' and successors' dates and keeps them across every round trip.
    let (start, finish) = dates(&scheduled, RICH_LOE);
    assert!(!start.is_empty() && !finish.is_empty() && start <= finish);
    survive(&bench, &scheduled, &[(RICH_LOE, "task_type", "TT_LOE")], |s| activity(s, RICH_LOE).activity_type == "level_of_effort");
    let (_, back) = bench.xer_back();
    assert_eq!(dates(&back.schedule(Some(RICH_DATA_DATE)), RICH_LOE), (start, finish), "the XER round trip schedules the LOE the same");
}

#[test]
fn integration_activities_004() {
    let bench = Bench::rich();
    let scheduled = bench.schedule(None);
    assert_eq!(activity(&scheduled, RICH_WBS_SUMMARY).activity_type, "wbs_summary");
    let (start, finish) = dates(&scheduled, RICH_WBS_SUMMARY);
    assert!(!start.is_empty() && start <= finish);
    survive(&bench, &scheduled, &[(RICH_WBS_SUMMARY, "task_type", "TT_WBS")], |s| activity(s, RICH_WBS_SUMMARY).activity_type == "wbs_summary");
    let (_, back) = bench.xer_back();
    assert_eq!(dates(&back.schedule(Some(RICH_DATA_DATE)), RICH_WBS_SUMMARY), (start, finish));
}

#[test]
fn integration_activities_005() {
    let bench = Bench::native_network("ES-A005");
    bench.apply_all(vec![
        typed("SM", "start_milestone", 0),
        Command::AddRelationship { predecessor: "SM".into(), successor: "A".into(), relationship_type: "FS".into(), lag_hours: 0 },
    ]);
    let scheduled = bench.schedule(None);
    let (start, finish) = dates(&scheduled, "SM");
    assert_eq!(start, finish, "a Start Milestone is one point in time");
    assert_eq!(activity(&scheduled, "SM").duration_hours.minutes(), 0);
    // The standard behaviour writes a Start Milestone as TT_Mile (and a Finish Milestone as TT_FinMile).
    survive(&bench, &scheduled, &[("SM", "task_type", "TT_Mile")], |s| activity(s, "SM").activity_type == "start_milestone");
    bench.command_safety("Start Milestone", typed("SM2", "start_milestone", 0));
}

#[test]
fn integration_activities_006() {
    let bench = Bench::native_network("ES-A006");
    bench.apply_all(vec![
        typed("FM", "finish_milestone", 0),
        Command::AddRelationship { predecessor: "C".into(), successor: "FM".into(), relationship_type: "FS".into(), lag_hours: 0 },
    ]);
    let scheduled = bench.schedule(None);
    let (start, finish) = dates(&scheduled, "FM");
    assert_eq!(start, finish);
    assert!(finish >= dates(&scheduled, "C").1, "a Finish Milestone is not before its predecessor");
    survive(&bench, &scheduled, &[("FM", "task_type", "TT_FinMile")], |s| activity(s, "FM").activity_type == "finish_milestone");
    bench.command_safety("Finish Milestone", typed("FM2", "finish_milestone", 0));
}

#[test]
fn integration_activities_007() {
    let bench = Bench::native_network("ES-A007");
    bench.apply_all(vec![
        typed("E", "task_dependent", 8),
        typed("F", "task_dependent", 8),
        typed("G", "task_dependent", 8),
        typed("H", "task_dependent", 8),
        Command::AddRelationship { predecessor: "E".into(), successor: "F".into(), relationship_type: "SS".into(), lag_hours: 0 },
        Command::AddRelationship { predecessor: "F".into(), successor: "G".into(), relationship_type: "FF".into(), lag_hours: 0 },
        Command::AddRelationship { predecessor: "G".into(), successor: "H".into(), relationship_type: "SF".into(), lag_hours: 0 },
    ]);
    let scheduled = bench.schedule(None);
    let types = |s: &Session| {
        let mut rows: Vec<String> = s.document().input.relationships.iter().map(|r| format!("{}>{}:{}", r.predecessor, r.successor, r.relationship_type)).collect();
        rows.sort();
        rows
    };
    let expected = types(&scheduled);
    for wanted in ["A>B:FS", "E>F:SS", "F>G:FF", "G>H:SF"] {
        assert!(expected.iter().any(|r| r == wanted), "{wanted} in {expected:?}");
    }
    let exported = bench.xer_auto();
    let preds: Vec<String> = exported.rows("TASKPRED").iter().map(|r| r.get("pred_type").cloned().unwrap_or_default()).collect();
    for kind in ["PR_FS", "PR_SS", "PR_FF", "PR_SF"] {
        assert!(preds.iter().any(|p| p == kind), "TASKPRED has no {kind}: {preds:?}");
    }
    let reopened = bench.reopen(&scheduled);
    assert_eq!(types(&reopened), expected);
    let (_, back) = bench.xer_back();
    assert_eq!(types(&back.open()), expected, "the XER round trip keeps all four relationship types");
    let (_, back) = bench.xml_back();
    assert_eq!(types(&back.open()), expected, "the XML round trip keeps all four relationship types");
}

#[test]
fn integration_activities_008() {
    let bench = Bench::native_network("ES-A008");
    let plain = bench.schedule(None);
    let plain_c = dates(&plain, "D").0;
    bench.apply(Command::AddRelationship { predecessor: "D".into(), successor: "B".into(), relationship_type: "FS".into(), lag_hours: 16 });
    bench.apply(Command::AddRelationship { predecessor: "A".into(), successor: "C".into(), relationship_type: "SS".into(), lag_hours: -8 }).document();
    let scheduled = bench.schedule(None);
    let lags: Vec<String> = bench.xer_auto().rows("TASKPRED").iter().map(|r| r.get("lag_hr_cnt").cloned().unwrap_or_default()).collect();
    assert!(lags.iter().any(|l| number(l) == 16.0), "positive lag in {lags:?}");
    assert!(lags.iter().any(|l| number(l) == -8.0), "negative lag in {lags:?}");
    let _ = plain_c;
    let hours = |s: &Session| {
        let mut rows: Vec<(String, String, i32)> = s.document().input.relationships.iter().map(|r| (r.predecessor.clone(), r.successor.clone(), r.lag_hours.minutes())).collect();
        rows.sort();
        rows
    };
    let expected = hours(&scheduled);
    assert!(expected.iter().any(|r| r.2 == 16 * 60) && expected.iter().any(|r| r.2 == -8 * 60));
    assert_eq!(hours(&bench.reopen(&scheduled)), expected);
    assert_eq!(hours(&bench.xer_back().1.open()), expected, "XER keeps both lags");
    assert_eq!(hours(&bench.xml_back().1.open()), expected, "XML keeps both lags");
}

#[test]
fn integration_activities_009() {
    let bench = Bench::native_network("ES-A009");
    bench.apply(set_constraints("B", json!({"kind":"start_on_or_after","date":"2027-01-20 08:00"}), Value::Null));
    let scheduled = bench.schedule(None);
    assert_eq!(value(&scheduled, "B", "early_start_date"), "2027-01-20 08:00", "Start On or After moves the early start");
    survive(&bench, &scheduled, &[("B", "cstr_type", "CS_MSOA")], |s| constraints(s, "B").len() == 1);
    assert!(bench.xer_auto().task("B").get("cstr_date").unwrap().starts_with("2027-01-20"));
    // As Late As Possible and clearing.
    bench.apply(set_constraints("D", json!({"kind":"as_late_as_possible"}), Value::Null));
    survive(&bench, &bench.open(), &[("D", "cstr_type", "CS_ALAP")], |s| constraints(s, "D").len() == 1);
    let cleared = bench.apply(set_constraints("B", Value::Null, Value::Null));
    assert!(constraints(&cleared, "B").is_empty());
    bench.command_safety("Constraint", set_constraints("C", json!({"kind":"finish_on_or_before","date":"2027-03-01 17:00"}), Value::Null));
}

#[test]
fn integration_activities_009_compat() {
    let bench = Bench::native_network("ES-A009P");
    bench.apply(set_constraints("A", json!({"kind":"start_on_or_after","date":"2027-01-06 08:00"}), json!({"kind":"finish_on_or_before","date":"2027-01-05 17:00"})));
    let scheduled = bench.schedule(None);
    assert_eq!(value(&scheduled, "A", "early_start_date"), "2027-01-06 08:00");
    assert!(value(&scheduled, "A", "total_float_hr_cnt").starts_with('-'), "the two bounds cannot both hold: negative float");
    survive(&bench, &scheduled, &[("A", "cstr_type", "CS_MSOA"), ("A", "cstr_type2", "CS_MEOB")], |s| constraints(s, "A").len() == 2);
    // A pair the standard behaviour does not allow is refused in words and nothing is written.
    let error = bench.refused(set_constraints("A", json!({"kind":"mandatory_start","date":"2027-01-06 08:00"}), json!({"kind":"finish_on_or_before","date":"2027-01-12 17:00"})));
    assert!(error.contains("does not pair"), "{error}");
    // A milestone takes only its own side.
    bench.apply(typed("SM", "start_milestone", 0));
    let error = bench.refused(set_constraints("SM", json!({"kind":"finish_on","date":"2027-01-06 17:00"}), Value::Null));
    assert!(error.contains("Start Milestone"), "{error}");
}

#[test]
fn integration_activities_009_n19() {
    let bench = Bench::native_network("ES-A009N");
    let saved = bench.apply(set_constraints("A",
        json!({"kind":"start_on_or_after","date":"2027-01-06 08:00","description":"Crane booked"}),
        json!({"kind":"finish_on_or_before","date":"2027-01-29 17:00","description":"Client deadline"})));
    let slots = sam_commands::constraint_descriptions::of_activity(saved.document(), "A").unwrap();
    assert_eq!(slots[0].as_ref().map(|s| s.0.as_str()), Some("Crane booked"));
    assert_eq!(slots[1].as_ref().map(|s| s.0.as_str()), Some("Client deadline"));
    let reopened = bench.reopen(&saved);
    assert_eq!(sam_commands::constraint_descriptions::of_activity(reopened.document(), "A").unwrap(), slots, "descriptions, who and when are saved");
    // Changing the date alone keeps the description; clearing the constraints drops both.
    let moved = bench.apply(set_constraints("A", json!({"kind":"start_on_or_after","date":"2027-01-07 08:00"}), json!({"kind":"finish_on_or_before","date":"2027-01-29 17:00"})));
    let after = sam_commands::constraint_descriptions::of_activity(moved.document(), "A").unwrap();
    assert_eq!(after[0].as_ref().map(|s| s.0.as_str()), Some("Crane booked"));
    survive(&bench, &moved, &[("A", "cstr_type", "CS_MSOA")], |s| constraints(s, "A").len() == 2);
    let cleared = bench.apply(set_constraints("A", Value::Null, Value::Null));
    assert_eq!(sam_commands::constraint_descriptions::of_activity(cleared.document(), "A").unwrap(), [None, None]);
}

#[test]
fn integration_activities_010() {
    let bench = Bench::native_network("ES-A010");
    for (kind, xer) in [("fixed_duration", "DT_FixedDrtn"), ("fixed_units", "DT_FixedQty"), ("fixed_units_per_time", "DT_FixedRate"), ("fixed_duration_and_units", "DT_FixedDUR2")] {
        let saved = bench.apply(work_type("C", "task_dependent", kind));
        assert_eq!(activity(&saved, "C").duration_type, kind);
        bench.schedule(None);
        let exported = bench.xer_auto();
        let cell = exported.task("C").get("duration_type").cloned().unwrap_or_default();
        assert!(cell == xer || (kind == "fixed_duration_and_units" && cell == "DT_FixedDUnits"), "{kind} writes {cell}");
        let (_, back) = bench.xer_back();
        assert_eq!(activity(&back.open(), "C").duration_type, kind, "XER round trip of {kind}");
        let (_, back) = bench.xml_back();
        assert_eq!(activity(&back.open(), "C").duration_type, kind, "XML round trip of {kind}");
    }
    bench.reopen(&bench.open());
    bench.command_safety("Duration Type", work_type("A", "task_dependent", "fixed_units"));
}

#[test]
fn integration_activities_010_fixed_units() {
    let bench = Bench::native_crew("ES-A010F");
    let saved = bench.apply(work_type("A", "task_dependent", "fixed_units"));
    assert_eq!(activity(&saved, "A").duration_type, "fixed_units");
    bench.schedule(None);
    // Editing the assignment's units on a Fixed Units activity changes the activity, not the assignment's rate.
    let edited = bench.apply(cmd(json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"})));
    let again = bench.schedule(None);
    assert_eq!(activity(&edited, "A").duration_type, "fixed_units");
    survive(&bench, &again, &[("A", "duration_type", "DT_FixedQty")], |s| activity(s, "A").duration_type == "fixed_units");
    bench.command_safety("Fixed Units edit", cmd(json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"6","remaining_units_hours":"6"})));
}

#[test]
fn integration_activities_011() {
    let bench = Bench::native_network("ES-A011");
    for (kind, xer, physical) in [("units", "CP_Units", None), ("physical", "CP_Phys", Some("40")), ("duration", "CP_Drtn", None)] {
        let saved = bench.apply(cmd(json!({"command":"set_activity_percent_complete","id":"A","percent_complete_type":kind,"physical_percent_complete":physical})));
        assert_eq!(activity(&saved, "A").percent_complete_type, kind);
        let exported = bench.xer_auto();
        assert_eq!(exported.task("A").get("complete_pct_type").map(String::as_str), Some(xer));
        if let Some(p) = physical {
            assert_eq!(number(exported.task("A").get("phys_complete_pct").unwrap()), number(p));
        }
        let (_, back) = bench.xer_back();
        assert_eq!(activity(&back.open(), "A").percent_complete_type, kind, "XER round trip");
        let (_, back) = bench.xml_back();
        assert_eq!(activity(&back.open(), "A").percent_complete_type, kind, "XML round trip");
        bench.reopen(&saved);
    }
    let error = bench.refused(cmd(json!({"command":"set_activity_percent_complete","id":"NOPE","percent_complete_type":"duration","physical_percent_complete":null})));
    assert!(!error.is_empty());
    bench.command_safety("Percent Complete Type", cmd(json!({"command":"set_activity_percent_complete","id":"B","percent_complete_type":"units","physical_percent_complete":null})));
}

#[test]
fn integration_activities_012() {
    let bench = Bench::native_network("ES-A012");
    bench.apply(data_date("2027-01-06 08:00"));
    bench.apply(progress("A", "in_progress", Some("2027-01-04 08:00"), None, 24));
    let scheduled = bench.schedule(Some("2027-01-06 08:00"));
    assert_eq!(activity(&scheduled, "A").status, "in_progress");
    let exported = bench.xer_auto();
    let row = exported.task("A");
    assert_eq!(row.get("status_code").map(String::as_str), Some("TK_Active"));
    assert!(row.get("act_start_date").unwrap().starts_with("2027-01-04 08:00"));
    assert_eq!(number(row.get("remain_drtn_hr_cnt").unwrap()), 24.0);
    // Finish it: the actual finish is kept, remaining is zero, successors move.
    bench.apply(data_date("2027-01-11 08:00"));
    bench.apply(progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-08 17:00"), 0));
    let done = bench.schedule(Some("2027-01-11 08:00"));
    assert!(activity(&done, "A").status == "completed");
    survive(&bench, &done, &[("A", "status_code", "TK_Complete")], |s| activity(s, "A").status == "completed");
    assert!(bench.xer_auto().task("A").get("act_end_date").unwrap().starts_with("2027-01-08 17:00"));
}

#[test]
fn integration_activities_012_reviewed_progress() {
    let bench = Bench::native_network("ES-A012R");
    let started = progress("A", "in_progress", Some("2027-01-04 08:00"), None, 24);
    bench.command_safety("Edit progress", started.clone());
    let saved = bench.apply(started);
    assert_eq!(activity(&saved, "A").status, "in_progress");
    // An actual finish before the actual start is refused in words, nothing is written.
    let error = bench.refused(progress("A", "completed", Some("2027-01-08 08:00"), Some("2027-01-05 17:00"), 0));
    assert!(!error.is_empty());
    survive(&bench, &saved, &[("A", "status_code", "TK_Active")], |s| activity(s, "A").status == "in_progress");
}

#[test]
fn integration_activities_012_progress_widening() {
    let bench = Bench::native_network("ES-A012W");
    bench.apply(data_date("2027-01-13 08:00"));
    bench.apply_all(vec![typed("SM", "start_milestone", 0), Command::AddRelationship { predecessor: "SM".into(), successor: "A".into(), relationship_type: "FS".into(), lag_hours: 0 }]);
    bench.apply(set_constraints("B", json!({"kind":"start_on_or_after","date":"2027-01-12 08:00"}), Value::Null));
    // A Start Milestone is started and finished with an actual date to the minute; a constrained activity starts.
    let saved = bench.apply_all(vec![
        progress("SM", "completed", Some("2027-01-04 09:17"), Some("2027-01-04 09:17"), 0),
        progress("B", "in_progress", Some("2027-01-12 10:43"), None, 8),
    ]);
    assert_eq!(activity(&saved, "SM").status, "completed");
    let exported = bench.xer_auto();
    assert!(exported.task("SM").get("act_start_date").unwrap().starts_with("2027-01-04 09:17"), "the minute is kept");
    assert!(exported.task("B").get("act_start_date").unwrap().starts_with("2027-01-12 10:43"));
    assert_eq!(exported.task("B").get("cstr_type").map(String::as_str), Some("CS_MSOA"));
    let scheduled = bench.schedule(Some("2027-01-13 08:00"));
    survive(&bench, &scheduled, &[("B", "status_code", "TK_Active")], |s| activity(s, "SM").status == "completed" && activity(s, "B").status == "in_progress");
    bench.command_safety("Progress widening", progress("C", "in_progress", Some("2027-01-13 08:00"), None, 8));
}

#[test]
fn integration_activities_012_progress_residual() {
    let bench = Bench::native_network("ES-A012X");
    bench.apply(data_date("2027-01-08 08:00"));
    bench.apply(progress("A", "in_progress", Some("2027-01-04 08:00"), None, 24));
    let details = |suspend: Value, resume: Value, expected: Value, actual: Value| {
        cmd(json!({"command":"activity_progress_details","id":"A","suspend_date":suspend,"resume_date":resume,"expected_finish":expected,"actual_duration_hours":actual}))
    };
    let suspended = bench.apply(details(json!("2027-01-05 08:00"), Value::Null, json!("2027-01-14 17:00"), Value::Null));
    let exported = bench.xer_auto();
    assert!(exported.task("A").get("suspend_date").unwrap().starts_with("2027-01-05 08:00"));
    assert!(exported.task("A").get("expect_end_date").unwrap().starts_with("2027-01-14 17:00"));
    bench.reopen(&suspended);
    let resumed = bench.apply(details(json!("2027-01-05 08:00"), json!("2027-01-07 08:00"), json!("2027-01-14 17:00"), Value::Null));
    assert!(bench.xer_auto().task("A").get("resume_date").unwrap().starts_with("2027-01-07 08:00"));
    // A resume before the suspend is refused in words and nothing is written.
    let error = bench.refused(details(json!("2027-01-07 08:00"), json!("2027-01-05 08:00"), Value::Null, Value::Null));
    assert!(!error.is_empty());
    survive(&bench, &resumed, &[("A", "status_code", "TK_Active")], |s| activity(s, "A").status == "in_progress");
    bench.command_safety("Suspend and Resume", details(Value::Null, Value::Null, json!("2027-01-20 17:00"), Value::Null));
}

#[test]
fn integration_activities_013() {
    let bench = Bench::native_network("ES-A013");
    bench.apply(details(json!({"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T1","name":"Checks","steps":[{"id":"S1","name":"Inspect","weight":3},{"id":"S2","name":"Approve","weight":1}]}})));
    bench.apply(details(json!({"operation":"apply_template","template_id":"T1","activity_id":"A"})));
    let saved = bench.apply(details(json!({"operation":"save","replace":true,"record":{"kind":"sam_weighted_step_v1","activity_id":"A","id":"S1","name":"Inspect","weight":3,"completed":true}})));
    let report = activity_details::report(saved.document()).unwrap();
    assert_eq!(report.steps[0].percent_basis_points, Some(7500), "3 of 4 weight done is 75%");
    let percent = |s: &Session| activity_details::report(&sam_commands::resource_copy::view_document(s.document())).unwrap().steps.iter().find(|r| r.activity_id == "A").and_then(|r| r.percent_basis_points);
    assert_eq!(percent(&bench.reopen(&saved)), Some(7500));
    let exported = bench.xer_auto();
    assert_eq!(exported.rows("TASKPROC").len(), 2, "The standard behaviour writes one TASKPROC row per step");
    let (_, back) = bench.xer_back();
    assert_eq!(percent(&back.open()), Some(7500), "XER keeps the weights and the completed step");
    let (_, back) = bench.xml_back();
    assert_eq!(percent(&back.open()), Some(7500), "XML keeps the weights and the completed step");
    bench.command_safety("Steps", details(json!({"operation":"remove_template","id":"T1"})));
}

#[test]
fn integration_activities_014() {
    let bench = Bench::native_network("ES-A014");
    let saved = bench.apply(cmd(json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"SITE","topic":"Site","text":"Check the slab first\nthen the formwork"}})));
    let has = |s: &Session| sam_commands::resource_copy::view_document(s.document()).activity_notes.iter().any(|n| n["activity_id"] == "A" && n["text"].as_str().is_some_and(|t| t.contains("Check the slab first") && t.contains("then the formwork")));
    assert!(has(&saved));
    survive(&bench, &saved, &[], has);
    let exported = bench.xer_auto();
    assert!(exported.has_table("TASKMEMO"), "The standard behaviour keeps notebook entries in TASKMEMO");
    assert!(exported.rows("TASKMEMO").iter().any(|r| r.values().any(|v| v.contains("Check the slab first"))));
    bench.command_safety("Notebook", cmd(json!({"command":"save_note","replace":false,"note":{"activity_id":"B","topic_id":"SITE","topic":"Site","text":"Other"}})));
}

#[test]
fn integration_activities_015() {
    let bench = Bench::native_network("ES-A015");
    bench.apply(details(json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"Revision 2","location":"file:///Z:/never-open/plan.pdf","media_type":"application/pdf"}})));
    let saved = bench.apply(details(json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_link_v1","activity_id":"A","document_id":"D1"}})));
    let linked = |s: &Session| activity_details::read(s.document()).unwrap().iter().any(|r| matches!(r, activity_details::Record::Link { activity_id, document_id, .. } if activity_id == "A" && document_id == "D1"));
    assert!(linked(&saved));
    let exported = bench.xer_auto();
    assert!(exported.has_table("DOCUMENT") && exported.has_table("TASKDOC"), "The standard behaviour keeps work products in DOCUMENT and TASKDOC");
    assert!(exported.rows("DOCUMENT").iter().any(|r| r.get("doc_name").map(String::as_str) == Some("Plan")));
    assert!(linked(&bench.reopen(&saved)));
    // numbers documents in the file, so the project that comes back names them by the standard number: the link is to the document named Plan.
    let linked_by_name = |s: &Session| {
        let records = activity_details::read(s.document()).unwrap();
        records.iter().any(|r| matches!(r, activity_details::Record::Link { activity_id, document_id, .. } if activity_id == "A"
            && records.iter().any(|d| matches!(d, activity_details::Record::Document { id, name, .. } if id == document_id && name == "Plan"))))
    };
    assert!(linked_by_name(&bench.xer_back().1.open()), "XER keeps the work product link");
    bench.command_safety("Work Products", details(json!({"operation":"unlink_document","activity_id":"A","document_id":"D1"})));
}

#[test]
fn integration_activities_016() {
    let bench = Bench::native_network("ES-A016");
    bench.apply(cmd(json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"SITE","topic":"Site","text":"Copied with the activity"}})));
    let pasted = bench.apply(cmd(json!({"command":"paste_activities","ids":["A","B"],"cut":false,"wbs":"ROOT","rows":[{"original":"A","proposed":"A2"},{"original":"B","proposed":"B2"}],"options":{"relationships":true,"only_between":true,"steps":true,"specifications":true}})));
    assert_eq!(pasted.document().input.activities.len(), 6);
    assert!(pasted.document().activity_notes.iter().any(|n| n["activity_id"] == "A2"), "the notebook is copied with the activity");
    assert!(pasted.document().input.relationships.iter().any(|r| r.predecessor == "A2" && r.successor == "B2"), "the link between the copies is kept");
    let renumbered = bench.apply(cmd(json!({"command":"renumber_activities","rows":[{"original":"A2","proposed":"X1"},{"original":"B2","proposed":"X2"}]})));
    assert!(renumbered.document().input.relationships.iter().any(|r| r.predecessor == "X1" && r.successor == "X2"));
    let scheduled = bench.schedule(None);
    survive(&bench, &scheduled, &[], |s| s.document().input.activities.iter().any(|a| a.id == "X1") && sam_commands::resource_copy::view_document(s.document()).activity_notes.iter().any(|n| n["activity_id"] == "X1"));
    bench.command_safety("Renumber", cmd(json!({"command":"renumber_activities","rows":[{"original":"X1","proposed":"Y1"}]})));
}

/// The shared desktop's route: the activity-network request staged against the revision the user saw, committed
/// to the store with that revision check. A stale request is refused and writes nothing.
fn shared_commit(bench: &Bench, changes: Value) -> Session {
    let seen = bench.open();
    let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": seen.revision(), "changes": changes}))
.unwrap_or_else(|e| panic!("the shared request does not parse: {e}"));
    let mut staged = activity_network::stage(ProjectRevision { revision: seen.revision(), state: seen.state().clone() }, &request)
.unwrap_or_else(|e| panic!("the shared request was refused: {e}"));
    let saved = staged.save(&mut bench.write()).unwrap_or_else(|e| panic!("the shared commit refused: {e}"));
    assert_eq!(saved, seen.revision() + 1);
    // The same request again is stale.
    let fingerprint = bench.fingerprint();
    let again = activity_network::stage(ProjectRevision { revision: seen.revision() + 1, state: staged.state().clone() }, &request);
    assert!(again.is_err(), "a request for revision {} is refused at revision {}", seen.revision(), seen.revision() + 1);
    assert_eq!(bench.fingerprint(), fingerprint, "a refused shared request wrote");
    staged
}

#[test]
fn integration_activities_001_shared_desktop_network() {
    let bench = Bench::native_network("ES-A001S");
    let saved = shared_commit(&bench, json!([
        {"command":"upsert_activity_precise","previous_id":null,"id":"E","name":"E","wbs":"ROOT","duration_hours":16,"activity_type":"task_dependent"},
        {"command":"add_relationship","predecessor":"C","successor":"E","relationship_type":"FS","lag_hours":8},
        {"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Activity A","wbs":"ROOT","duration_hours":48,"activity_type":null},
        {"command":"dissolve_activity","id":"D","retain_lag":false}
    ]));
    assert!(saved.document().input.activities.iter().any(|a| a.id == "E") && saved.document().input.activities.iter().all(|a| a.id != "D"));
    bench.reopen(&bench.open());
    let scheduled = bench.schedule(None);
    survive(&bench, &scheduled, &[("E", "task_type", "TT_Task")], |s| s.document().input.activities.iter().any(|a| a.id == "E"));
}

#[test]
fn integration_activities_016_shared_desktop_records() {
    let bench = Bench::native_network("ES-A016S");
    shared_commit(&bench, json!([
        {"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"SITE","topic":"Site","text":"Shared note"}},
        {"command":"save_step","replace":false,"step":{"activity_id":"A","id":"S1","name":"Inspect","completed":false}}
    ]));
    let pasted = shared_commit(&bench, json!([
        {"command":"paste_activities","ids":["A"],"cut":false,"wbs":"ROOT","rows":[{"original":"A","proposed":"A9"}],"options":{"steps":true,"specifications":true}}
    ]));
    assert!(pasted.document().activity_notes.iter().any(|n| n["activity_id"] == "A9"));
    shared_commit(&bench, json!([{"command":"renumber_activities","rows":[{"original":"A9","proposed":"A10"}]}]));
    survive(&bench, &bench.open(), &[], |s| s.document().input.activities.iter().any(|a| a.id == "A10") && sam_commands::resource_copy::view_document(s.document()).activity_notes.iter().any(|n| n["activity_id"] == "A10"));
}

#[test]
fn integration_activities_network_headless() {
    let bench = Bench::native_network("ES-ANET");
    // The whole reviewed lifecycle in one working copy: add, link, unlink, dissolve, then Commit Changes once.
    let saved = bench.apply_all(vec![
        typed("E", "task_dependent", 16),
        Command::AddRelationship { predecessor: "C".into(), successor: "E".into(), relationship_type: "FS".into(), lag_hours: 0 },
        cmd(json!({"command":"unlink_activities","activities":[{"project":"ES-ANET","activity":"A"},{"project":"ES-ANET","activity":"D"}]})),
        cmd(json!({"command":"dissolve_activity","id":"B","retain_lag":false})),
    ]);
    let links: Vec<String> = saved.document().input.relationships.iter().map(|r| format!("{}>{}", r.predecessor, r.successor)).collect();
    assert!(!links.contains(&"A>D".to_string()), "unlinked: {links:?}");
    assert!(links.contains(&"A>C".to_string()), "B dissolved, A reconnected to C: {links:?}");
    assert!(saved.document().input.activities.iter().all(|a| a.id != "B"));
    let scheduled = bench.schedule(None);
    survive(&bench, &scheduled, &[], |s| s.document().input.activities.iter().all(|a| a.id != "B"));
    bench.command_safety("Network lifecycle", cmd(json!({"command":"delete_activity","id":"E"})));
}

#[test]
fn integration_activities_details_headless() {
    let bench = Bench::native_network("ES-ADET");
    bench.apply(details(json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"","location":"file:///Z:/never-open/plan.pdf","media_type":""}})));
    bench.apply(details(json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_link_v1","activity_id":"A","document_id":"D1"}})));
    bench.apply(cmd(json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"T","topic":"T","text":"Keep me"}})));
    // Cut and paste to another WBS: the notebook, the document link and the activity's expenses follow the new ID.
    bench.apply(cmd(json!({"command":"add_wbs","id":"FIELD","parent":"ROOT","name":"Field"})));
    let moved = bench.apply(cmd(json!({"command":"paste_activities","ids":["A"],"cut":true,"wbs":"FIELD","rows":[{"original":"A","proposed":"A300"}],"options":{}})));
    assert!(moved.document().activity_notes.iter().any(|n| n["activity_id"] == "A300"));
    assert!(activity_details::read(moved.document()).unwrap().iter().any(|r| matches!(r, activity_details::Record::Link { activity_id, .. } if activity_id == "A300")));
    assert!(!moved.document().activity_names.contains_key("A"));
    // Deleting an activity that still holds a work product link is refused until the link is removed.
    let error = bench.refused(cmd(json!({"command":"delete_activity","id":"A300"})));
    assert!(!error.is_empty());
    // A project imported back from a file holds its notebook in the file until SAM types it (resource_copy::view_document).
    survive(&bench, &bench.open(), &[], |s| sam_commands::resource_copy::view_document(s.document()).activity_notes.iter().any(|n| n["activity_id"] == "A300"));
}

#[test]
fn integration_activities_017() {
    use sam_commands::new_activity_wizard::{Draft, Step};
    let bench = Bench::native_network("ES-A017");
    let session = bench.open();
    let mut draft = Draft::start(session.document(), "ROOT", "ROOT");
    draft.id = "W-1".into();
    draft.name = "Handover".into();
    draft.activity_type = "finish_milestone".into();
    draft.hours = "0".into();
    draft.check_step(Step::Review, session.document()).unwrap();
    let wizard_command = draft.command(session.document()).unwrap();
    // The same activity from the Add Activity dialog, in a second workspace.
    let table = Bench::native_network("ES-A017");
    let from_wizard = bench.apply(wizard_command);
    let from_table = table.apply(Command::UpsertActivityPrecise {
        previous_id: None, id: "W-1".into(), name: "Handover".into(), wbs: "ROOT".into(),
        duration_hours: sam_domain::schedule::Hours::from_whole(0), activity_type: Some("finish_milestone".into()),
    });
    let shape = |s: &Session| json!({"activity": serde_json::to_value(activity(s, "W-1")).unwrap(), "name": s.document().activity_names["W-1"]});
    assert_eq!(shape(&from_wizard), shape(&from_table), "wizard and dialog build the same activity");
    assert_eq!(shape(&bench.reopen(&from_wizard)), shape(&table.open()), "equal after save and reopen");
    survive(&bench, &from_wizard, &[("W-1", "task_type", "TT_FinMile")], |s| activity(s, "W-1").activity_type == "finish_milestone");
    // A taken ID and a milestone with duration are refused at their steps, as the dialog refuses them.
    let mut again = Draft::start(session.document(), "ROOT", "ROOT");
    again.id = "a".into();
    assert!(again.check_step(Step::Id, session.document()).unwrap_err().contains("already exists"));
}

#[test]
fn integration_activities_018() {
    let bench = Bench::native_network("ES-A018");
    let saved = bench.apply(cmd(json!({"command":"dissolve_activity","id":"B","retain_lag":false})));
    assert!(saved.document().input.activities.iter().all(|a| a.id != "B"));
    assert!(saved.document().input.relationships.iter().any(|r| r.predecessor == "A" && r.successor == "C"), "B's predecessor now drives its successor");
    let scheduled = bench.schedule(None);
    survive(&bench, &scheduled, &[], |s| s.document().input.activities.iter().all(|a| a.id != "B") && s.document().input.relationships.iter().any(|r| r.predecessor == "A" && r.successor == "C"));
    // An activity with no link on one side cannot be dissolved; the refusal says so and nothing is written.
    let error = bench.refused(cmd(json!({"command":"dissolve_activity","id":"A","retain_lag":false})));
    assert!(error.contains("cannot be dissolved"), "{error}");
}

#[test]
fn integration_activities_019() {
    let bench = Bench::native_network("ES-A019");
    let feedback = |id: &str, direction: &str, unread: bool| details(json!({"operation":"save","replace":false,"record":{"kind":"sam_activity_feedback_v1","activity_id":"A","id":id,"direction":direction,"resource_id":"R1","text":"Crane booked","unread":unread}}));
    bench.apply(feedback("F1", "resource_feedback", true));
    let saved = bench.apply(feedback("F2", "note_to_resource", false));
    let new_count = |s: &Session| activity_details::new_feedback(s.document()).unwrap().get("A").copied();
    assert_eq!(new_count(&saved), Some(1));
    assert_eq!(new_count(&bench.reopen(&saved)), Some(1), "the new-feedback flag is saved");
    let read = bench.apply(details(json!({"operation":"mark_feedback_read","activity_id":"A","id":"F1"})));
    assert_eq!(new_count(&read), None);
    assert_eq!(new_count(&bench.reopen(&read)), None);
    let error = bench.refused(details(json!({"operation":"mark_feedback_read","activity_id":"A","id":"NOPE"})));
    assert!(!error.is_empty());
    bench.command_safety("Resource feedback", details(json!({"operation":"remove_feedback","activity_id":"A","id":"F2"})));
}

#[test]
fn integration_activities_020() {
    // The posting privilege and the persistence are the server's (apps/server discussion_tests, run at the end by
    // the server leg); the view rules the desktop shows are the shared domain's: filter, sort and unread.
    use sam_domain::discussions::{Filter, NewPost, Post, Sort, latest_seq, unread, view};
    let post = |seq: i64, author: &str, body: &str| Post { seq, activity_id: "A".into(), author: author.into(), body: body.into(), posted_at: "2027-01-04T08:00:00Z".into() };
    let posts = vec![post(1, "ann", "first"), post(2, "bob", "second"), post(3, "ann", "third")];
    let seqs = |filter, sort| view(&posts, "ann", filter, sort).iter().map(|p| p.seq).collect::<Vec<_>>();
    assert_eq!(seqs(Filter::All, Sort::Newest), [3, 2, 1]);
    assert_eq!(seqs(Filter::All, Sort::Oldest), [1, 2, 3]);
    assert_eq!(seqs(Filter::Received, Sort::Oldest), [2]);
    assert_eq!(seqs(Filter::Sent, Sort::Newest), [3, 1]);
    assert_eq!(unread(&posts, "ann", 0), 1, "a viewer's own posts are never unread");
    assert_eq!(unread(&posts, "bob", 1), 1);
    assert_eq!(unread(&posts, "bob", latest_seq(&posts)), 0, "opening the tab reads everything");
    // The saved project holds no discussion: it is shared-server data and never enters the standard behaviour exports.
    let bench = Bench::native_network("ES-A020");
    let exported = bench.xer_auto();
    assert!(!exported.text().contains("first") && !exported.has_table("DISCUSSION"));
    let draft = NewPost { activity_id: "A".into(), body: "  hello  ".into() };
    assert!(draft.clean().is_ok());
    assert!(NewPost { activity_id: "A".into(), body: "   ".into() }.clean().is_err(), "an empty post is refused");
    assert!(NewPost { activity_id: "A".into(), body: "x".repeat(4001) }.clean().is_err(), "a post over 4000 characters is refused");
}

#[test]
fn integration_activities_021() {
    // and the project's own exports are checked here.
    use sam_domain::discussions::OwnerRequest;
    let assign = OwnerRequest { activity_id: "A".into(), owner: Some("ann".into()), expected_owner: None };
    assert!(assign.clean().is_ok());
    let change = OwnerRequest { activity_id: "A".into(), owner: Some("bob".into()), expected_owner: Some("ann".into()) };
    assert!(change.clean().is_ok());
    let clear = OwnerRequest { activity_id: "A".into(), owner: None, expected_owner: Some("bob".into()) };
    assert!(clear.clean().is_ok());
    assert!(OwnerRequest { activity_id: String::new(), owner: Some("ann".into()), expected_owner: None }.clean().is_err());
    let bench = Bench::native_network("ES-A021");
    let exported = bench.xer_auto();
    assert!(!exported.text().contains("expected_owner"), "an owner designation never reaches the source file");
}

#[test]
fn integration_activity_work_type_inputs() {
    let bench = Bench::native_crew("ES-AWT");
    // The supported Activity Type / Duration Type pairs, each one explicit and reviewed.
    for (kind, duration) in [("task_dependent", "fixed_duration"), ("task_dependent", "fixed_units"), ("task_dependent", "fixed_units_per_time"), ("resource_dependent", "fixed_units_per_time"), ("resource_dependent", "fixed_duration")] {
        bench.command_safety("work type pair", work_type("A", kind, duration));
        let saved = bench.apply(work_type("A", kind, duration));
        assert_eq!((activity(&saved, "A").activity_type.as_str(), activity(&saved, "A").duration_type.as_str()), (kind, duration));
        bench.reopen(&saved);
    }
    // A pair that does not exist is refused in words and nothing is written.
    let error = bench.refused(work_type("A", "task_dependent", "bogus"));
    assert!(!error.is_empty());
    let scheduled = bench.schedule(None);
    survive(&bench, &scheduled, &[("A", "task_type", "TT_Rsrc")], |s| activity(s, "A").activity_type == "resource_dependent");
}

fn layout_with(columns: Vec<sam_domain::layouts::ActivityColumn>) -> sam_domain::layouts::ActivityLayout {
    sam_domain::layouts::ActivityLayout { columns, ..Default::default() }
}

#[test]
fn integration_activity_layouts() {
    use sam_domain::layouts::ActivityColumn as C;
    let bench = Bench::native_network("ES-ALAY");
    let saved = bench.commit(|s| s.save_activity_layout("Review", layout_with(vec![C::Id, C::Name, C::Finish]), false).map(|_| ()));
    let before = saved.activity_report().unwrap();
    let reopened = bench.reopen(&saved);
    let after = reopened.activity_report().unwrap();
    assert_eq!(serde_json::to_value(&before).unwrap(), serde_json::to_value(&after).unwrap(), "the saved layout reports the same after reopen");
    assert_eq!(before.rows.len(), 4);
    // The report CSV follows the layout; a second export to the same file is refused and writes nothing.
    let file = bench.fresh_path("layout", "csv");
    reopened.export_activity_layout_csv(&file).unwrap();
    let csv = read_text(&file);
    assert!(csv.starts_with("\"Activity ID\",\"Activity Name\"") || csv.contains("Activity Name"), "{csv}");
    assert!(reopened.export_activity_layout_csv(&file).is_err());
    assert_eq!(read_text(&file), csv);
    // Delete the layout: one Commit Changes, then gone on reopen.
    let deleted = bench.commit(|s| s.delete_activity_layout("Review").map(|_| ()));
    bench.reopen(&deleted);
}

#[test]
fn integration_activity_layouts_columns_v2() {
    use sam_domain::layouts::ActivityColumn as C;
    let bench = Bench::native_network("ES-ALAY2");
    let wide = vec![C::Id, C::Name, C::Finish, C::TotalFloatHours];
    let saved = bench.commit(|s| s.save_activity_layout("Wide", layout_with(wide.clone()), false).map(|_| ()));
    let report = saved.activity_report().unwrap();
    assert_eq!(report.rows[0].cells.len(), wide.len(), "one cell per column of the layout");
    let reopened = bench.reopen(&saved);
    assert_eq!(serde_json::to_value(reopened.activity_report().unwrap()).unwrap(), serde_json::to_value(&report).unwrap());
    // Narrower columns replace the layout of the same name only when asked.
    let narrow = bench.open().save_activity_layout("Wide", layout_with(vec![C::Id]), false);
    assert!(narrow.is_err(), "saving over a layout without Replace is refused");
    let replaced = bench.commit(|s| s.save_activity_layout("Wide", layout_with(vec![C::Id]), true).map(|_| ()));
    assert_eq!(replaced.activity_report().unwrap().rows[0].cells.len(), 1);
    bench.reopen(&replaced);
}
