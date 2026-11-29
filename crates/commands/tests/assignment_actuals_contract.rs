//! copy, kept, scheduled and written back.
//!
//! imported, and placed an in-progress assignment's remaining work over its activity's remaining window (TASKRSRC
//! Written in the build phase; not run.
use sam_commands::{Session, resource_copy};
use sam_domain::assignments::{RESULT_FIELD, ResourceAssignment, ResourceCalculation};
use sam_exchange::{
    TextEncoding,
    project_import::{self, ImportContext},
};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const DD_MIXED_CALENDARS_03: &[u8] = include_bytes!("fixtures/asg-actuals/dd-mixed-calendars-03.xer");
const E5_RD_MANDATORY_01: &[u8] = include_bytes!("fixtures/asg-actuals/e5-rd-mandatory-01.xer");

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// Import `bytes`, run the reviewed resource copy with `resources` (source id, rate id, SAM id) and `assignments`
/// (TASKRSRC id, task id, source resource id, Activity ID), and return the copy.
fn reviewed_copy(bytes: &[u8], resources: &[(&str, &str, &str)], assignments: &[(&str, &str, &str, &str)]) -> Session {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("sam-asg-actuals-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{n}.db"));
    let _ = std::fs::remove_file(&path);
    let imported = project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    let project = imported.document.input.project.id.clone();
    let mut store = Workspace::create(&path).unwrap();
    Session::new(imported.document).unwrap().save(&mut store).unwrap();
    let resources: BTreeMap<&str, Value> = resources.iter()
.map(|(id, rate, target)| (*id, json!({"source_rate_id": rate, "source_currency_id": "1", "target_resource_id": target})))
.collect();
    let assignments: BTreeMap<&str, Value> = assignments.iter()
.map(|(id, task, resource, activity)| (*id, json!({"source_task_id": task, "source_resource_id": resource, "target_activity_id": activity})))
.collect();
    let mapping = json!({
        "source_revision": 1, "xer_sha256": sam_domain::sha256(bytes), "source_project_id": "1000",
        "destination_id": "ASG-COPY", "destination_name": "Reviewed copy with assignment progress",
        "resources": resources, "assignments": assignments,
    });
    let plan = resource_copy::prepare(&store, &project, serde_json::from_value(mapping).unwrap()).unwrap_or_else(|e| panic!("prepare: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut store, &project, &review, &sam_domain::sha256(&review)).unwrap_or_else(|e| panic!("apply: {e}"));
    let copy = Session::open(&store, "ASG-COPY").unwrap().document().clone();
    let _ = std::fs::remove_file(&path);
    Session::new(copy).unwrap()
}

fn dd_copy() -> Session {
    let resources = [("300", "500", "RESOURCE1"), ("301", "501", "RESOURCE2"), ("302", "502", "RESOURCE3")];
    let assignments: Vec<(String, String, String, String)> = (0..11)
.map(|i| (format!("{}", 7000 + i), format!("{}", 1001 + i), format!("{}", 300 + i % 3), format!("A{}", 1010 + 10 * i)))
.collect();
    let assignments: Vec<(&str, &str, &str, &str)> =
        assignments.iter().map(|(a, b, c, d)| (a.as_str(), b.as_str(), c.as_str(), d.as_str())).collect();
    reviewed_copy(DD_MIXED_CALENDARS_03, &resources, &assignments)
}

fn assignment(s: &Session, activity: &str) -> ResourceAssignment {
    let a = s.document().input.activities.iter().find(|a| a.id == activity).unwrap();
    ResourceAssignment::read(&a.resources[0]).unwrap()
}

#[test]
fn a_compat_files_assignment_progress_is_typed_and_kept() {
    let s = dd_copy();
    // A1010 finished: 24 units at 60, 1440 (the priced cost, so no entered cost is kept).
    let done = assignment(&s, "A1010");
    assert_eq!((done.actual_units_hours.as_deref(), done.remaining_units_hours.as_str()), (Some("24"), "0"));
    assert_eq!((done.actual_start.as_deref(), done.actual_finish.as_deref()), (Some("2027-01-04 08:00"), Some("2027-01-06 17:00")));
    assert!(done.actual_cost.is_none());
    // A1050 in progress: 10 of 20 units, started, not finished.
    let started = assignment(&s, "A1050");
    assert_eq!((started.actual_units_hours.as_deref(), started.remaining_units_hours.as_str()), (Some("10"), "10"));
    assert_eq!((started.actual_start.as_deref(), started.actual_finish.as_deref()), (Some("2027-01-06 06:00"), None));
    // A1070 not started: no progress.
    let waiting = assignment(&s, "A1070");
    assert_eq!((waiting.actual_units_hours, waiting.actual_start), (None, None));
}

#[test]
fn in_progress_assignments_schedule_their_remaining_work_as_compat_25_12_did() {
    let mut s = dd_copy();
    s.schedule().unwrap_or_else(|e| panic!("schedule: {e}"));
    let results = &s.state().calculation.as_ref().unwrap().activities;
    let v = |id: &str| &results.iter().find(|r| r.key.activity == id).unwrap().values;
    // (Activity ID, remaining early start and finish = the standard TASKRSRC restart_date and reend_date.)
    for (id, start, finish) in [
        ("A1050", "2027-01-11 08:00", "2027-01-13 08:00"),
        ("A1060", "2027-01-11 08:00", "2027-01-21 17:00"),
        ("A1070", "2027-01-11 08:00", "2027-01-25 08:00"),
    ] {
        assert_eq!((v(id)["early_start_date"].as_str(), v(id)["early_end_date"].as_str()), (start, finish), "{id}: activity dates");
        let allocations: Vec<ResourceCalculation> = serde_json::from_str(&v(id)[RESULT_FIELD]).unwrap();
        assert_eq!((allocations[0].start.as_str(), allocations[0].finish.as_str()), (start, finish), "{id}: assignment remaining window");
    }
}

#[test]
fn the_native_xer_export_writes_assignment_actual_dates_back() {
    let mut s = dd_copy();
    s.schedule().unwrap();
    let written = sam_exchange::project_export::export(s.document(), "2027-01-11", "USD").unwrap_or_else(|e| panic!("export: {e}"));
    let text = String::from_utf8(written.bytes).unwrap();
    let mut lines = text.lines().skip_while(|l| *l != "%T\tTASKRSRC");
    lines.next();
    let fields: Vec<&str> = lines.next().unwrap().split('\t').skip(1).collect();
    let rows: Vec<Vec<&str>> = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).collect()).collect();
    let col = |name: &str| fields.iter().position(|f| *f == name).unwrap_or_else(|| panic!("no column {name}"));
    let dated: Vec<(&str, &str, &str)> = rows.iter().filter(|r| !r[col("act_start_date")].is_empty())
.map(|r| (r[col("act_start_date")], r[col("act_end_date")], r[col("act_reg_qty")])).collect();
    assert!(dated.contains(&("2027-01-04 08:00", "2027-01-06 17:00", "24")), "{dated:?}");
    assert!(dated.contains(&("2027-01-06 06:00", "", "10")), "{dated:?}");
}

/// The reviewed progress route, as assignment_progress_contract applies it: a reviewed command goes through its Preview.
fn apply(s: &mut Session, command: sam_commands::Command) -> Result<(), String> {
    match s.route_for_review(command.clone())? {
        sam_commands::ReviewRoute::Review(preview) => s.apply_review_preview(preview),
        sam_commands::ReviewRoute::Direct => s.execute(command),
    }
}

#[test]
fn assignment_actual_dates_follow_the_reviewed_progress_route_rules() {
    let mut s = dd_copy();
    let held = assignment(&s, "A1050");
    // A finish before the start, a finish without a start, a finish on an assignment with remaining units and a date not
    // written YYYY-MM-DD HH:MM are refused.
    for (start, finish) in [
        (Some("2027-01-06 06:00"), Some("2027-01-05 06:00")),
        (None, Some("2027-01-07 06:00")),
        (Some("2027-01-06 06:00"), Some("2027-01-08 06:00")),
        (Some("2027-01-06 6:00"), None),
    ] {
        let mut row = held.clone();
        row.actual_start = start.map(str::to_owned);
        row.actual_finish = finish.map(str::to_owned);
        assert!(row.validate_units().is_err(), "{start:?} {finish:?}");
    }
    // Progress entered without dates keeps the held ones; an activity set back to Not Started clears them.
    let progress = |status: &str, actual: &str, remaining: &str, hours: u32| sam_commands::Command::AssignedActivityProgress {
        id: "A1050".into(), status: status.into(),
        actual_start: (status != "not_started").then(|| "2027-01-06 06:00".to_owned()), actual_finish: None,
        remaining_duration_hours: sam_domain::schedule::Hours::from_whole(hours),
        assignments: vec![sam_domain::assignments::AssignmentProgress {
            resource_id: "RESOURCE2".into(), actual_units_hours: actual.into(), remaining_units_hours: remaining.into(),
            actual_start: None, actual_finish: None,
        }],
    };
    apply(&mut s, progress("in_progress", "12", "8", 16)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(assignment(&s, "A1050").actual_start.as_deref(), Some("2027-01-06 06:00"));
    apply(&mut s, progress("not_started", "0", "20", 40)).unwrap_or_else(|e| panic!("{e}"));
    let row = assignment(&s, "A1050");
    assert_eq!((row.actual_start, row.actual_finish), (None, None));
}

#[test]
fn e5_rd_mandatory_01_passes_the_reviewed_copy_with_its_assignment_progress() {
    let resources = [("300", "500", "CREWFOURTEN"), ("301", "501", "CREWSTANDARD")];
    let assignments = [
        ("7000", "1007", "300", "A1070"), ("7001", "1008", "300", "A1080"), ("7002", "1009", "300", "A1090"), ("7003", "1009", "301", "A1090"),
    ];
    let s = reviewed_copy(E5_RD_MANDATORY_01, &resources, &assignments);
    let done = assignment(&s, "A1080");
    assert_eq!((done.actual_units_hours.as_deref(), done.actual_start.as_deref(), done.actual_finish.as_deref()),
        (Some("24"), Some("2027-01-05 08:00"), Some("2027-01-07 17:00")));
}
