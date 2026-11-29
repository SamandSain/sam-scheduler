#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    let mut v = v;
    if v["command"] == "link" { v["command"] = json!("add_relationship"); v["relationship_type"] = json!("FS"); v["lag_hours"] = json!(0); }
    if v["command"] == "upsert_activity" { v["command"] = json!("upsert_activity_precise"); }
    let current = sam_commands::lan::ProjectRevision { revision:s.revision(), state:s.state().clone() };
    if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::resource_network::stage(current, &sam_commands::resource_network::Request { expected_revision:s.revision(), changes:vec![change], schedule:false }).unwrap();
    } else if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::activity_network::stage(current, &sam_commands::activity_network::Request { expected_revision:s.revision(), changes:vec![change], schedule:false }).unwrap();
    } else { s.execute(serde_json::from_value(v).unwrap()).unwrap(); }
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("RS", "Resource schedule", "2026-11-09 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Crew","wbs":"ROOT","duration_hours":40}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"06.00","remaining_units_hours":"6"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1.5"}),
    ] {
        apply(&mut s, v);
    }
    s
}
#[test]
fn resource_schedule_saved_rate_drives_dates_without_rewriting_original_duration() {
    let mut s = setup();
    let original = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), original);
    let v = &s.state().calculation.as_ref().unwrap().activities[0].values;
    assert_eq!(v["early_start_date"], "2026-11-09 08:00");
    assert_eq!(v["early_end_date"], "2026-11-09 12:00");
    assert_eq!(v["remain_drtn_hr_cnt"], "4");
    assert_eq!(v["total_float_hr_cnt"], "0");
}

#[test]
fn resource_schedule_disjoint_windows_release_and_float_are_not_original_duration() {
    let mut s = setup();
    let mut am = s.document().input.calendar.clone();
    am.id = "AM".into();
    am.work_intervals = vec![["08:00".into(), "12:00".into()]];
    am.exceptions =
        vec![json!({"kind":"sam_dated_override_v1","date":"2026-11-10","work_intervals":[]})];
    let mut pm = am.clone();
    pm.id = "PM".into();
    pm.exceptions.clear();
    pm.work_intervals = vec![["13:00".into(), "17:00".into()]];
    for v in [
        json!({"command":"add_calendar","calendar":am}),
        json!({"command":"add_calendar","calendar":pm}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"AM"}),
        json!({"command":"add_resource","id":"S","name":"Evening","resource_type":"nonlabor"}),
        json!({"command":"assign_resource_calendar","resource_id":"S","calendar_id":"PM"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"S","planned_units_hours":"2","remaining_units_hours":"2"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"S","units_per_hour":"1"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"P","name":"Before","wbs":"ROOT","duration_hours":3}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"After","wbs":"ROOT","duration_hours":2}),
        json!({"command":"upsert_activity","previous_id":null,"id":"Z","name":"Parallel","wbs":"ROOT","duration_hours":32}),
        json!({"command":"link","predecessor":"P","successor":"A"}),
        json!({"command":"link","predecessor":"A","successor":"B"}),
    ] {
        apply(&mut s, v);
    }
    let before = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(before, json!(s.document()));
    let v = &s
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|r| r.key.activity == "A")
.unwrap()
.values;
    assert_eq!(v["early_start_date"], "2026-11-09 11:00");
    assert_eq!(v["early_end_date"], "2026-11-11 11:00");
    assert_eq!(v["late_start_date"], "2026-11-12 08:00");
    assert_eq!(v["late_end_date"], "2026-11-12 15:00");
    assert_eq!(v["remain_drtn_hr_cnt"], "16");
    assert_eq!(v["total_float_hr_cnt"], "11");
    assert_eq!(v["free_float_hr_cnt"], "0");
    let rows: Vec<sam_domain::assignments::ResourceCalculation> =
        serde_json::from_str(&v[sam_domain::assignments::RESULT_FIELD]).unwrap();
    assert_eq!(rows[0].finish, "2026-11-11 11:00");
    assert_eq!(rows[1].finish, "2026-11-09 15:00");
    // total cap, but different start/finish margins (21h versus 13h).
    apply(
        &mut s,
        json!({"command":"unlink","predecessor":"A","successor":"B"}),
);
    s.schedule().unwrap();
    let detached = &s
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|r| r.key.activity == "A")
.unwrap()
.values;
    assert_eq!(detached["total_float_hr_cnt"], "13");
    assert_eq!(detached["free_float_hr_cnt"], "13");
    for row in &s.state().calculation.as_ref().unwrap().activities {
        let free = row.values["free_float_hr_cnt"].parse::<i64>().unwrap();
        let total = row.values["total_float_hr_cnt"].parse::<i64>().unwrap();
        assert!(free >= 0 && free <= total);
    }
}

#[test]
fn resource_schedule_refusals_are_atomic_and_inputs_repairable() {
    let base = setup().document().clone();
    // Run 7 E3 moved Resource Dependent shapes outside SAM's bounded placement onto the passes
    // (BUILT-04), which calculate remaining units at the saved rate: remaining units that differ
    // from planned (0), units and a rate that disagree (3), a stored remaining duration on unstarted
    // work, whose duration comes from its units (10), and a Project Must Finish By date (11). Their
    // and a missing rate, calendar, assignment or driver (1, 2, 4, 6) stay refused, as do Level
    // resources during scheduling (8) and an expected finish (9) on this activity; every refused
    // Schedule writes nothing.
    let mut accepted = vec![];
    for mutation in 0..13 {
        let mut d = base.clone();
        match mutation {
            0 => d.input.activities[0].resources[0]["remaining_units_hours"] = json!("3"),
            1 => {
                d.input.activities[0].resources[0]
.as_object_mut()
.unwrap()
.remove("fixed_units_per_hour");
            }
            2 => d.resource_directory[0].calendar_id = None,
            3 => d.input.activities[0].resources[0]["fixed_units_per_hour"] = json!("4"),
            4 => d.input.activities[0].resources.clear(),
            5 => d.input.activities[0]
.constraints
.push(json!({"kind":"future"})),
            6 => d.input.activities[0].resources[0]["drives_activity"] = json!(false),
            7 => d.input.calendar.exceptions.push(json!({"future":1})),
            8 => d.settings.level_during_scheduling = true,
            9 => d.input.activities[0].expected_finish = Some("2026-11-10 08:00".into()),
            10 => d.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(4)),
            11 => d.input.project.must_finish_by = Some("2026-11-10 08:00".into()),
            _ => d.input.activities[0].status = "completed".into(),
        }
        if let Ok(mut s) = Session::new(d) {
            let before = json!(s.state());
            if s.schedule_at("2026-11-10 08:00").is_ok() {
                accepted.push(mutation);
            } else {
                assert_eq!(json!(s.state()), before, "mutation {mutation}");
            }
        }
    }
    // activity's calendar, so mutation 2 (the directory resource's calendar removed) is calculated, not refused.
    // assignment, 6: none driving) by its own duration (dc166dcf, xercorpus) and an Expected Finish (9) on the crew calendar
    //, so those three are calculated too and no longer refused.
    // A driving assignment with no saved Units/Time (1) is calculated too: it takes the resource's Max Units/Time, the standard default
    // for a new assignment's Units/Time (engine compat/resource_dependent.rs rate fallback), so it is no longer refused.
    assert_eq!(accepted, [0, 1, 2, 3, 4, 6, 9, 10, 11], "mutations the Schedule calculates");
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"After","wbs":"ROOT","duration_hours":2}),
);
    apply(
        &mut s,
        json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":1}),
);
    s.schedule().unwrap();
    apply(
        &mut s,
        json!({"command":"set_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":0}),
);
    // Run 7 E3: an SS link takes the passes instead of SAM's FS-only placement (no longer refused).
    s.schedule().unwrap();
    // (A Resource Dependent activity's own placement notes may still be written; the FS-only placement note is not.)
    assert!(s.state().calculation.as_ref().unwrap().activities.iter()
.all(|r| r.values.get(sam_engine::SCHEDULE_COMPATIBILITY_FIELD).is_none_or(|note| !note.contains("signed FS"))));
    apply(
        &mut s,
        json!({"command":"set_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0}),
);
    s.schedule().unwrap();
}

#[test]
fn resource_schedule_reopen_cache_history_and_conflicting_save() {
    let _test_temp = test_temp::TempDir::new();
    let root = _test_temp.path();
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join(format!(
        "resource-schedule-{}.db",
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut db = sam_storage::Workspace::create(&path).unwrap();
    let mut s = setup();
    s.schedule().unwrap();
    s.save(&mut db).unwrap();
    let mut other = Session::open(&db, "RS").unwrap();
    assert_eq!(json!(s.state()), json!(other.state()));
    let old = json!(s.state());
    apply(
        &mut s,
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"3"}),
);
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), old);
    assert!(s.redo());
    s.schedule().unwrap();
    s.save(&mut db).unwrap();
    apply(
        &mut other,
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"6"}),
);
    assert!(other.save(&mut db).is_err());
    let reopened = Session::open(&db, "RS").unwrap();
    assert_eq!(json!(s.state()), json!(reopened.state()));
    let mut corrupt = s.state().clone();
    corrupt.calculation.as_mut().unwrap().activities[0]
.values
.insert("sam_resource_late_windows_v1".into(), "[]".into());
    db.save(s.revision(), &corrupt).unwrap();
    assert!(
        Session::open(&db, "RS")
.err()
.unwrap()
.contains("do not match")
);
}

#[test]
fn resource_schedule_original_anchor_horizon_and_source_boundaries() {
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"P","name":"Long predecessor","wbs":"ROOT","duration_hours":84179}),
);
    apply(
        &mut s,
        json!({"command":"link","predecessor":"P","successor":"A"}),
);
    let mut d = s.document().clone();
    d.input.calendar.working_weekdays = (1..=7).collect();
    d.input.calendar.work_intervals = vec![["00:00".into(), "23:00".into()]];
    d.input.activities[0].resources[0]["planned_units_hours"] = json!("1");
    d.input.activities[0].resources[0]["remaining_units_hours"] = json!("1");
    d.input.activities[0].resources[0]["fixed_units_per_hour"] = json!("1");
    let mut exact = Session::new(d.clone()).unwrap();
    exact.schedule().unwrap();
    let endpoint = chrono::NaiveDateTime::parse_from_str("2026-11-09 08:00", "%Y-%m-%d %H:%M")
.unwrap()
        + chrono::TimeDelta::days(3660);
    assert_eq!(
        exact
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|r| r.key.activity == "A")
.unwrap()
.values["early_end_date"],
        endpoint.format("%Y-%m-%d %H:%M").to_string()
);
    d.input.activities[0].resources[0]["planned_units_hours"] = json!("2");
    d.input.activities[0].resources[0]["remaining_units_hours"] = json!("2");
    let mut beyond = Session::new(d).unwrap();
    let before = json!(beyond.state());
    assert!(
        beyond
.schedule()
.unwrap_err()
.contains("original Data Date")
);
    assert_eq!(before, json!(beyond.state()));

    let mut d = setup().document().clone();
    let mut plain = d.clone();
    plain.resource_directory.clear();
    plain.input.activities[0].resources.clear();
    plain.input.activities[0].activity_type = "task_dependent".into();
    plain.input.activities[0].duration_type = "fixed_duration_and_units".into();
    let bytes = sam_exchange::project_export::export(&plain, "2026-11-08", "CAD")
.unwrap()
.bytes;
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes,
    });
    // retainedit: an imported project whose file's resources and assignments are typed into the document (adopted) schedules
    // on them, so a retained source beside typed assignments is admitted; an imported project that still holds its resources
    // only in the retained file refuses, as before (its assignments are typed from the file for Schedule, the reviewed copy).
    assert!(
        sam_commands::require_local_assignment_calculation(&d).is_ok(),
        "a retained source beside typed resources and assignments is an adopted project"
);
    let mut untyped = d.clone();
    untyped.resource_directory.clear();
    untyped.input.activities[0].resources.clear();
    let mut source = Session::new(untyped).unwrap();
    let before = json!(source.state());
    assert!(
        sam_commands::require_local_assignment_calculation(source.document())
.unwrap_err()
.contains("local documents")
);
    // project straight after import): this file holds none, so the Resource Dependent activity is placed by its own duration.
    let _ = before;
    source.schedule().unwrap();
    assert!(
        sam_engine::calculate(&setup().document().input, &setup().document().settings).is_err()
);
}
