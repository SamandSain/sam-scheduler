#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::assignments::{RESULT_FIELD, ResourceCalculation};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("AC", "Allocation", "2095-02-10 17:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
);
    for (id, planned) in [("R1", "0012.5000"), ("R2", "7.50")] {
        apply(
            &mut s,
            json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}),
);
        apply(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":planned,"remaining_units_hours":planned}),
);
    }
    // The stored rate is written into the document: these two assignments' units and rate cannot
    // all hold under the standard duration-type table (B05: units = rate x duration), and the tests are about progress keeping
    // a stored rate, not about the rate edit.
    let mut d = s.document().clone();
    for r in &mut d.input.activities[0].resources {
        r["fixed_units_per_hour"] = json!("0.500");
    }
    let mut s = Session::new(d).unwrap();
    apply(&mut s, progress(false));
    s
}
fn progress(done: bool) -> Value {
    json!({"command":"assigned_activity_progress","id":"A","status":if done {"completed"}else{"in_progress"},"actual_start":"2095-02-08 08:00","actual_finish":if done{Some("2095-02-10 16:00")}else{None},"remaining_duration_hours":if done{0}else{6},"assignments":[{"resource_id":"R1","actual_units_hours":"15.250","remaining_units_hours":if done{"0.000"}else{"4.750"}},{"resource_id":"R2","actual_units_hours":"0.000","remaining_units_hours":"0.000"}]})
}
fn rows(s: &Session) -> Vec<ResourceCalculation> {
    let a = s
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|a| a.key.activity == "A")
.unwrap();
    serde_json::from_str(&a.values[RESULT_FIELD]).unwrap()
}
#[test]
fn explicit_progress_rates_keep_actuals_and_original_inputs() {
    let mut s = setup();
    let original = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), original);
    let r = rows(&s);
    assert_eq!(
        (&r[0].planned_units_per_hour, &r[0].remaining_units_per_hour),
        (&"25/32".into(), &"19/24".into())
);
    assert_eq!(
        (&r[1].planned_units_per_hour, &r[1].remaining_units_per_hour),
        (&"15/32".into(), &"0".into())
);
    let a = &s.state().calculation.as_ref().unwrap().activities[0];
    assert_eq!(r[0].start, a.values["early_start_date"]);
    assert_eq!(r[0].finish, a.values["early_end_date"]);
    // The rules engine (sole engine since E3) does not echo actual dates into its results; they stay inputs
    //.
    assert!(!a.values.contains_key("act_start_date"));
    assert_eq!(s.document().input.activities[0].actual_start.as_deref(), Some("2095-02-08 08:00"));
    assert!(sam_engine::calculate(&s.document().input, &s.document().settings).is_err());
    assert!(
        sam_commands::preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A")
.is_err()
);
    // Progress with its assignment actuals is written since B08 PROGRESS-C.
    assert!(sam_exchange::project_export::export(s.document(), "2095-02-10", "CAD").is_ok());
}
#[test]
fn completed_has_no_future_allocation_and_zero_rate_without_division() {
    let mut s = setup();
    apply(&mut s, progress(true));
    let before = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), before);
    for r in rows(&s) {
        assert_eq!(r.remaining_units_per_hour, "0");
        assert_eq!(r.start, "");
        assert_eq!(r.finish, "");
    }
    let a = &s.state().calculation.as_ref().unwrap().activities[0];
    // Actual dates stay inputs on the rules engine.
    assert_eq!(s.document().input.activities[0].actual_finish.as_deref(), Some("2095-02-10 16:00"));
    assert_eq!(a.values["total_float_hr_cnt"], "");
}
#[test]
fn raw_engine_progress_validation_cannot_be_bypassed() {
    let s = setup();
    // Mutation 2 (an Actual Start after the Data Date) is kept apart: the rules the raw engine
    // runs since Run 7 E3 take recorded actual dates as they stand, as the standard behaviour does for a file whose Data
    // Date was moved back, so the guard against entering such a date lives on the progress route,
    // which refuses it with nothing written.
    let mut d = s.document().clone();
    d.input.activities[0].actual_start = Some("2096-01-01 08:00".into());
    assert!(sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).is_ok());
    let mut entry = Session::new(s.document().clone()).unwrap();
    let before = json!(entry.state());
    let mut future = progress(false);
    future["actual_start"] = json!("2096-01-01 08:00");
    let error = reviewed_seed::try_run(&mut entry, future).unwrap_err();
    assert!(error.contains("Data Date"), "{error}");
    assert_eq!(json!(entry.state()), before);
    // Every other mutation stays refused by the raw engine, except Recalculate assignment costs (8):
    // Run 7 E3 retired the old engine's settings profile that refused it. A Resource Dependent type
    // its own works the activity's calendar, as the standard behaviour does for a file's resources typed by ID and type only.
    let mut accepted = vec![];
    for mutation in (0..10).filter(|m| *m != 2) {
        let mut d = s.document().clone();
        match mutation {
            0 => {
                d.input.activities[0].resources[0]
.as_object_mut()
.unwrap()
.remove("actual_units_hours");
            }
            1 => d.input.activities[0].remaining_duration_hours = None,
            3 => {
                d.input.activities[0].status = "completed".into();
                d.input.activities[0].actual_finish = Some("2095-02-10 16:00".into());
                d.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
            }
            4 => d.input.activities[0].resources[0]["future"] = json!(1),
            5 => d.resource_directory.clear(),
            6 => {
                d.input.activities[0].resources[0]["remaining_units_hours"] = json!("0.0000000001")
            }
            7 => d.input.activities[0].activity_type = "resource_dependent".into(),
            8 => d.settings.recalculate_assignment_costs = true,
            _ => d.input.activities[0]
.constraints
.push(json!({"kind":"future"})),
        }
        if sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).is_ok() {
            accepted.push(mutation);
        }
    }
    assert_eq!(accepted, [7, 8], "mutations the raw engine calculates");
    let mut d = s.document().clone();
    d.input.activities[0].resources[0]["actual_units_hours"] =
        json!("123456789012345678901234567890.000000000001");
    assert!(
        sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).is_ok()
);
}
#[test]
fn task_allocation_ignores_resource_calendar_and_progress_follows_the_activity_calendar() {
    let s = setup();
    let mut d = s.document().clone();
    let baseline =
        sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).unwrap();
    let mut other = d.input.calendar.clone();
    other.id = "OTHER".into();
    other.working_weekdays = vec![6];
    d.input.additional_calendars.push(other);
    d.resource_directory[0].calendar_id = Some("OTHER".into());
    assert_eq!(
        json!(
            sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory)
.unwrap()
),
        json!(baseline)
);
    // Run 7 E3 retired the refusal of progress on a non-default activity calendar: the passes
    // place the activity's remaining work on its own (Saturday-only) calendar.
    d.input.activities[0].calendar = "OTHER".into();
    let moved = sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).unwrap();
    let finish = &moved.iter().find(|r| r.key.activity == "A").unwrap().values["early_end_date"];
    let day = chrono::NaiveDateTime::parse_from_str(finish, "%Y-%m-%d %H:%M").unwrap();
    assert_eq!(chrono::Datelike::weekday(&day), chrono::Weekday::Sat, "{finish}");
}
#[test]
fn out_of_sequence_assigned_progress_schedules_and_a_refused_schedule_is_atomic() {
    // A started before its predecessor P. Sam's retired engine refused every Schedule of it; on the
    // rules (Run 7 E1/E3) Retained Logic schedules it and never moves the recorded actuals or
    // assignment units.
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"P","name":"Prior","wbs":"ROOT","duration_hours":8}),
);
    apply(
        &mut s,
        json!({"command":"add_relationship","predecessor":"P","successor":"A","relationship_type":"FS","lag_hours":0}),
);
    let input = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), input);
    // A Schedule that is refused (a Data Date that is not a date) changes nothing, flags included.
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    assert!(s.schedule_at("2095-02-30 08:00").is_err());
    assert_eq!(json!(s.state()), before);
    assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags);
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"P","status":"completed","actual_start":"2095-02-04 08:00","actual_finish":"2095-02-07 17:00","remaining_duration_hours":0}),
);
    s.schedule().unwrap();
    // A Data Date before P's Actual Finish (2095-02-07 17:00) was refused by the retired engine; the
    // rules schedule it and keep every actual and assignment unit as entered, as
    // progress_contract asserts for an unassigned project. Undo restores the earlier state exactly
    // (fix-05 review N3).
    let before = json!(s.state());
    let actuals = json!(s.document().input.activities);
    s.schedule_at("2095-02-06 08:00").unwrap();
    assert_eq!(json!(s.document().input.activities), actuals);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    // A lag that releases A after its recorded start is a fact Retained Logic schedules around.
    apply(
        &mut s,
        json!({"command":"set_relationship_lag","predecessor":"P","successor":"A","lag_hours":8}),
);
    let input = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), input);
}
#[test]
fn progressed_cache_reopen_csv_and_edit_invalidation() {
    let _test_temp = test_temp::TempDir::new();
    let root = _test_temp.path()

.join(format!(
            "assignment-calc-{}",
            std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    std::fs::create_dir_all(&root).unwrap();
    let mut store = sam_storage::Workspace::create(&root.join("workspace.db")).unwrap();
    let mut s = setup();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    assert_eq!(
        json!(Session::open(&store, "AC").unwrap().state()),
        json!(s.state())
);
    s.export_csv(&root.join("report.csv")).unwrap();
    let csv = std::fs::read_to_string(root.join("report.csv")).unwrap();
    assert!(csv.contains("Assignment Inputs (hours)"));
    assert!(csv.contains("actual 15.250 h"));
    assert!(csv.contains("remaining 19/24 h/h"));
    let before = json!(s.state());
    let mut v = progress(false);
    v["assignments"][0]["actual_units_hours"] = json!("16.000");
    apply(&mut s, v);
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    let mut corrupt = s.state().clone();
    corrupt.calculation.as_mut().unwrap().activities[0]
.values
.insert(RESULT_FIELD.into(), "[]".into());
    store.save(s.revision(), &corrupt).unwrap();
    assert!(
        Session::open(&store, "AC")
.err()
.unwrap()
.contains("do not match")
);
}
