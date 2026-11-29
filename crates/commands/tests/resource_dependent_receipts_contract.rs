//! reviewed resource copy, schedules as the 25.12 release scheduled it.
//!
//! single-x12-resource-dependent-02 and -): early and late dates, total float, and each assignment's
//! Units/Time, which the standard behaviour wrote as decimals (0.816326530612245 is 40/49), and early and late dates. Written in the build
//! phase; the assignment late dates were added with the RD late-date rule after E5 (resource_dependent.rs `both_finish`).
use sam_commands::{Session, resource_copy};
use sam_domain::assignments::{LATE_WINDOW_FIELD, RESULT_FIELD, ResourceCalculation, ResourceLateWindow};
use sam_exchange::{
    TextEncoding,
    project_import::{self, ImportContext},
};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const X12_02: &[u8] = include_bytes!("fixtures/rd-receipts/x12-resource-dependent-02.xer");
const X12_04: &[u8] = include_bytes!("fixtures/rd-receipts/x12-resource-dependent-04.xer");

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// Import `bytes`, run the reviewed resource copy (the crew SIXDAYCREW, rate 500, and one assignment per
/// (TASKRSRC id, task id, Activity ID)), and return the copy as a fresh Session.
fn reviewed_copy(bytes: &[u8], assignments: &[(&str, &str, &str)]) -> Session {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("sam-rd-receipts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{n}.db"));
    let _ = std::fs::remove_file(&path);
    let imported = project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    let project = imported.document.input.project.id.clone();
    let mut store = Workspace::create(&path).unwrap();
    let mut source = Session::new(imported.document).unwrap();
    source.save(&mut store).unwrap();
    let mapped: BTreeMap<&str, Value> = assignments.iter()
.map(|(id, task, activity)| (*id, json!({"source_task_id": task, "source_resource_id": "300", "target_activity_id": activity})))
.collect();
    let mapping = json!({
        "source_revision": 1, "xer_sha256": sam_domain::sha256(bytes), "source_project_id": "1000",
        "destination_id": "RD-COPY", "destination_name": "Reviewed Resource Dependent copy",
        "resources": {"300": {"source_rate_id": "500", "source_currency_id": "1", "target_resource_id": "SIXDAYCREW"}},
        "assignments": mapped,
    });
    let plan = resource_copy::prepare(&store, &project, serde_json::from_value(mapping).unwrap()).unwrap_or_else(|e| panic!("prepare: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut store, &project, &review, &sam_domain::sha256(&review)).unwrap_or_else(|e| panic!("apply: {e}"));
    let copy = Session::open(&store, "RD-COPY").unwrap().document().clone();
    let _ = std::fs::remove_file(&path);
    Session::new(copy).unwrap()
}

fn imported(bytes: &[u8]) -> Session {
    let imported = project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    assert!(imported.document.source_xer.is_some(), "a retained source schedule");
    Session::new(imported.document).unwrap()
}

/// (Activity ID, early start, early finish, late start, late finish, total float hours) as expected.
type Row<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str, f64);

fn assert_receipt(session: &mut Session, rows: &[Row<'_>], rates: &[(&str, &str)]) {
    session.schedule().unwrap_or_else(|e| panic!("schedule: {e}"));
    let results = &session.state().calculation.as_ref().unwrap().activities;
    let by_id: BTreeMap<&str, &BTreeMap<String, String>> = results.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect();
    for (id, es, ef, ls, lf, float) in rows {
        let v = by_id.get(id).unwrap_or_else(|| panic!("no result for {id}"));
        let got = (v["early_start_date"].as_str(), v["early_end_date"].as_str(), v["late_start_date"].as_str(), v["late_end_date"].as_str());
        assert_eq!(got, (*es, *ef, *ls, *lf), "{id}: dates differ from the 25.12 release");
        let total: f64 = v["total_float_hr_cnt"].parse().unwrap_or_else(|_| panic!("{id}: total float {:?}", v["total_float_hr_cnt"]));
        assert!((total - float).abs() < 1e-9, "{id}: total float {total}, the standard behaviour {float}");
    }
    for (id, rate) in rates {
        let v = by_id[id];
        let allocations: Vec<ResourceCalculation> = serde_json::from_str(&v[RESULT_FIELD]).unwrap();
        assert_eq!(allocations.len(), 1, "{id}");
        let a = &allocations[0];
        // r19: a Units/Time the file gave stays as its 15 digits where the exact fraction is the same rate to the standard precision.
        let same_rate = |sam: &str, compat: &str| {
            let number = |t: &str| match t.split_once('/') { Some((n, d)) => Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?), None => t.parse::<f64>().ok() };
            sam == compat || matches!((number(sam), number(compat)), (Some(x), Some(y)) if (x - y).abs() <= 1e-14 * y.abs().max(1.0))
        };
        assert!(a.resource_id == "SIXDAYCREW" && same_rate(&a.remaining_units_per_hour, rate) && same_rate(&a.planned_units_per_hour, rate), "{id}: Units/Time {} {}, the standard behaviour {rate}", a.remaining_units_per_hour, a.planned_units_per_hour);
        // The assignment spans the activity's window.
        assert_eq!((a.start.as_str(), a.finish.as_str()), (v["early_start_date"].as_str(), v["early_end_date"].as_str()), "{id}");
        // The standard behaviour wrote the assignment's remaining late dates (TASKRSRC rem_late_start_date and rem_late_end_date) equal to
        // the activity's late dates, which the rows above compare with the standard.
        let late: Vec<ResourceLateWindow> = serde_json::from_str(&v[LATE_WINDOW_FIELD]).unwrap();
        assert_eq!(late.len(), 1, "{id}");
        assert_eq!(
            (late[0].late_start.as_str(), late[0].late_finish.as_str()),
            (v["late_start_date"].as_str(), v["late_end_date"].as_str()),
            "{id}: assignment late dates"
);
    }
}

#[test]
fn x12_resource_dependent_02_schedules_as_compat_25_12() {
    let copy = reviewed_copy(X12_02, &[("7000", "1001", "A1010"), ("7001", "1003", "A1030"), ("7002", "1005", "A1050"), ("7003", "1007", "A1070")]);
    for mut s in [copy, imported(X12_02)] {
    assert_receipt(&mut s, &[
        ("A1000", "2027-01-11 08:00", "2027-01-11 08:00", "2027-01-11 08:00", "2027-01-11 08:00", 0.0),
        ("A1010", "2027-01-11 08:00", "2027-01-22 17:00", "2027-01-11 08:00", "2027-01-22 17:00", 0.0),
        ("A1020", "2027-01-22 08:00", "2027-02-01 17:00", "2027-01-22 08:00", "2027-02-01 17:00", 0.0),
        ("A1030", "2027-02-01 08:00", "2027-02-09 17:00", "2027-02-01 08:00", "2027-02-09 17:00", 0.0),
        ("A1040", "2027-02-08 08:00", "2027-02-09 08:00", "2027-02-12 08:00", "2027-02-12 17:00", 32.0),
        ("A1050", "2027-02-02 08:00", "2027-02-10 17:00", "2027-02-02 08:00", "2027-02-10 17:00", 0.0),
        ("A1060", "2027-02-03 08:00", "2027-02-09 17:00", "2027-02-15 08:00", "2027-02-19 17:00", 64.0),
        ("A1070", "2027-02-15 08:00", "2027-02-19 17:00", "2027-02-15 08:00", "2027-02-19 17:00", 0.0),
        ("A1080", "2027-02-19 17:00", "2027-02-19 17:00", "2027-02-19 17:00", "2027-02-19 17:00", 0.0),
    ], &[("A1010", "40/49"), ("A1030", "56/71"), ("A1050", "56/71"), ("A1070", "10/11")]);
    }
    // The imported file's calculated XER export writes each TASKRSRC row as the 25.12 release's export does: the Units/Time as
    // writes it (its double to 15 significant digits) and the remaining and late dates.
    let mut s = imported(X12_02);
    s.schedule().unwrap();
    let export = sam_exchange::source_schedule::export(s.document(), s.state().calculation.as_ref()).unwrap();
    let x = sam_exchange::XerDocument::parse(export.bytes, TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter().find(|t| t.name == "TASKRSRC").unwrap();
    let col = |name: &str| t.field(name).unwrap();
    for (id, rate, start, finish) in [
        ("7000", "0.816326530612245", "2027-01-11 08:00", "2027-01-22 17:00"),
        ("7001", "0.788732394366197", "2027-02-01 08:00", "2027-02-09 17:00"),
        ("7002", "0.788732394366197", "2027-02-02 08:00", "2027-02-10 17:00"),
        ("7003", "0.909090909090909", "2027-02-15 08:00", "2027-02-19 17:00"),
    ] {
        let row = t.rows.iter().find(|r| r[col("taskrsrc_id")] == id).unwrap();
        let got: Vec<&str> = ["target_qty_per_hr", "remain_qty_per_hr", "restart_date", "reend_date", "rem_late_start_date", "rem_late_end_date"]
.iter().map(|f| row[col(f)].as_str()).collect();
        assert_eq!(got, [rate, rate, start, finish, start, finish], "TASKRSRC {id}");
    }
}

#[test]
fn x12_resource_dependent_04_schedules_as_compat_25_12() {
    let copy = reviewed_copy(X12_04, &[("7000", "1001", "A1010"), ("7001", "1003", "A1030"), ("7002", "1005", "A1050")]);
    for mut s in [copy, imported(X12_04)] {
    assert_receipt(&mut s, &[
        ("A1000", "2027-01-11 08:00", "2027-01-11 08:00", "2027-01-11 08:00", "2027-01-11 08:00", 0.0),
        ("A1010", "2027-01-12 08:00", "2027-01-12 17:00", "2027-01-12 08:00", "2027-01-12 17:00", 0.0),
        ("A1020", "2027-01-11 08:00", "2027-01-15 17:00", "2027-01-13 08:00", "2027-01-19 17:00", 16.0),
        ("A1030", "2027-01-13 08:00", "2027-01-15 17:00", "2027-01-13 08:00", "2027-01-15 17:00", 0.0),
        ("A1040", "2027-01-18 08:00", "2027-01-19 17:00", "2027-01-18 08:00", "2027-01-19 17:00", 0.0),
        ("A1050", "2027-01-18 08:00", "2027-01-19 17:00", "2027-01-18 08:00", "2027-01-19 17:00", 0.0),
        ("A1060", "2027-01-19 17:00", "2027-01-19 17:00", "2027-01-19 17:00", "2027-01-19 17:00", 0.0),
    ], &[("A1010", "1"), ("A1030", "12/13"), ("A1050", "16/17")]);
    }
}

/// The engine rules the receipts do not settle. SAM's rules,
fn x12_04_with(edit: impl FnOnce(&mut sam_domain::workspace::ProjectDocument)) -> BTreeMap<String, BTreeMap<String, String>> {
    let s = reviewed_copy(X12_04, &[("7000", "1001", "A1010"), ("7001", "1003", "A1030"), ("7002", "1005", "A1050")]);
    let mut doc = s.document().clone();
    edit(&mut doc);
    let mut s = Session::new(doc).unwrap();
    s.schedule().unwrap_or_else(|e| panic!("schedule: {e}"));
    s.state().calculation.as_ref().unwrap().activities.iter().map(|r| (r.key.activity.clone(), r.values.clone())).collect()
}

/// A Mandatory Start on a not-started Fixed Units/Time activity starts its driving assignment at the first time both its
/// resource calendar and the activity calendar work from the date, regardless of the logic, with the work of its
/// data-date length (as Fixed Units, E5), and fixes the late dates too.
/// assignments under a Mandatory Start whose date the crew works but the activity calendar does not (or the reverse),
/// started 47 at the first common working time (a reference case a reference case R3, Mandatory Start Fri 12 Jun 08:00, crew from 07:00
/// on Monday: Mon 15 Jun 08:00; a reference case ZZ-CPP-LC1 R: Thu 11 Mar 08:00, not the crew's 07:00) and rewrote the Units/Time
/// over the data-date window (LC1 R: 1 in the file, 1.77777777777778); the other 5 start where the logic, not the date,
/// places them. This test's first form (crew calendar alone, 07:00, the file's 1/h) was SAM's unverified reading.
#[test]
fn a_mandatory_start_places_a_fixed_units_per_time_activitys_driving_assignment() {
    let v = x12_04_with(|doc| {
        let a = doc.input.activities.iter_mut().find(|a| a.id == "A1030").unwrap();
        a.duration_type = "fixed_units_per_time".into();
        a.constraints = vec![json!({"kind": "sam_mandatory_start_v1", "date": "2027-01-20 07:00"})];
    });
    // Data-date length: the six-day crew's (07:00-12:00, 13:00-17:00) hours inside the activity's 24 h from the data date
    // Mon 11 Jan 08:00 on its five-day 08:00-17:00 calendar = 26 h (receipt -04's 12/13 rate). From Wed 20 Jan 08:00, the
    // first time both calendars work: 8 h, 9 h, 9 h, ending Fri 22 Jan 17:00. The late dates end at the date plus that
    // early span on the activity calendar (24 h) and work the 26 h back.
    let a = &v["A1030"];
    assert_eq!((a["early_start_date"].as_str(), a["early_end_date"].as_str()), ("2027-01-20 08:00", "2027-01-22 17:00"));
    assert_eq!((a["late_start_date"].as_str(), a["late_end_date"].as_str()), ("2027-01-20 08:00", "2027-01-22 17:00"));
}

/// An Expected Finish in use places a Resource Dependent activity by its own duration up to that date.
#[test]
fn an_expected_finish_places_a_resource_dependent_activity_by_its_own_duration() {
    let v = x12_04_with(|doc| {
        doc.settings.use_expected_finish = true;
        doc.input.activities.iter_mut().find(|a| a.id == "A1050").unwrap().expected_finish = Some("2027-01-21 17:00".into());
    });
    // From its early start (Mon 18 Jan 08:00, as in the receipt) to the Expected Finish on its five-day calendar.
    let a = &v["A1050"];
    assert_eq!((a["early_start_date"].as_str(), a["early_end_date"].as_str()), ("2027-01-18 08:00", "2027-01-21 17:00"));
    let allocations: Vec<ResourceCalculation> = serde_json::from_str(&a[RESULT_FIELD]).unwrap();
    // 16 units over the six-day crew's hours inside the window: Mon 8 h (from 08:00), then 9 h Tue, Wed and Thu.
    assert_eq!(allocations[0].remaining_units_per_hour, "16/35");
}
