// L1a (SCHEDULE-020-UNSTARTED-LEVELING): minimum preserved float, ordinary late dates and
// float beside the proposal, and material assignments left out of capacity. Every expected date
// below is written by hand from the STANDARD-5D calendar (Monday to Friday, 08:00 to 12:00 and
// 13:00 to 17:00); none is taken from the product. SAM-only: no retained case covers these.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::{leveling::LevelingReport, workspace::ProjectDocument};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}

// Mon 2026-11-09. A and B need 16 h of the one unit-per-hour crew; L is a 40 h driver with no
// resource, so the project finishes Fri 2026-11-13 17:00 and A and B have 24 working hours of float.
fn setup(material: bool) -> Session {
    let mut s = Session::new(new_document("L1A", "Unstarted leveling", "2026-11-09 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
    apply(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}));
    for (id, hours) in [("A", 16), ("B", 16), ("L", 40)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
    }
    for id in ["A", "B"] {
        apply(&mut s, json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}));
    }
    if material {
        apply(&mut s, json!({"command":"add_resource","id":"M","name":"Concrete","resource_type":"material"}));
        apply(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg","units":[],"price_per_base_unit":null},"replace":false}}));
        apply(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_material_quantity_v1","activity_id":"A","resource_id":"M","unit":"kg","planned":"100","actual":"0","remaining":"100"},"replace":false}}));
    }
    s
}
fn bytes(d: &ProjectDocument) -> Vec<u8> {
    serde_json::to_vec(d).unwrap()
}
fn run(s: &Session, extra: Value) -> Result<LevelingReport, String> {
    let document = bytes(s.document());
    let mut request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&document),
        "priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1},{"activity_id":"L","priority":2}]});
    for (k, v) in extra.as_object().unwrap() {
        request[k] = v.clone();
    }
    sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap())
}
fn row<'a>(r: &'a LevelingReport, id: &str) -> &'a sam_domain::leveling::LevelingActivity {
    r.activities.iter().find(|a| a.activity_id == id).unwrap()
}

#[test]
fn ordinary_late_dates_and_both_floats_ride_beside_the_proposal() {
    let report = run(&setup(false), json!({})).unwrap();
    // A keeps its place; B waits for the crew until Wed 08:00 (16 working hours, 48 elapsed).
    assert_eq!((row(&report, "A").proposed_start.as_str(), row(&report, "A").proposed_finish.as_str()), ("2026-11-09 08:00", "2026-11-10 17:00"));
    assert_eq!((row(&report, "B").proposed_start.as_str(), row(&report, "B").proposed_finish.as_str()), ("2026-11-11 08:00", "2026-11-12 17:00"));
    assert_eq!(row(&report, "B").delay_elapsed_hours, 48);
    // Ordinary CPM late dates and Total Float are carried unchanged: late finish is Fri 17:00 for A and B.
    for id in ["A", "B"] {
        assert_eq!(row(&report, id).late_start.as_deref(), Some("2026-11-12 08:00"));
        assert_eq!(row(&report, id).late_finish.as_deref(), Some("2026-11-13 17:00"));
        assert_eq!(row(&report, id).total_float_hours, Some(24));
    }
    assert_eq!(row(&report, "L").late_finish.as_deref(), Some("2026-11-13 17:00"));
    assert_eq!((row(&report, "L").total_float_hours, row(&report, "L").leveled_total_float_hours), (Some(0), Some(0)));
    // Leveled float: A did not move (24); B has 8 working hours left (Wed 08:00 to Thu 08:00 and Thu 17:00 to Fri 17:00).
    assert_eq!(row(&report, "A").leveled_total_float_hours, Some(24));
    assert_eq!(row(&report, "B").leveled_total_float_hours, Some(8));
    // The proposal does not rewrite anything: the same request through a saved-state-free preview is read-only.
    assert!(report.read_only);
}

#[test]
fn minimum_preserved_float_bounds_the_delay_exactly() {
    let s = setup(false);
    // Float 24 minus a reserve of 8 allows exactly the 16-hour delay to Wed 08:00 (boundary).
    for reserve in [json!(0), json!(8)] {
        let r = run(&s, json!({"within_total_float": true, "minimum_preserved_float_hours": reserve})).unwrap();
        assert!(r.unable_to_level.is_empty(), "{reserve}");
        assert_eq!(row(&r, "B").proposed_start, "2026-11-11 08:00");
        assert_eq!(row(&r, "B").leveled_total_float_hours, Some(8));
        assert_eq!(r.minimum_preserved_float_hours, reserve.as_u64().map(|v| v as u32));
    }
    // A reserve of 9 puts the latest start at Tue 16:00: the Wed 08:00 placement would keep only 8, so B
    // keeps its earliest placement (over the crew's capacity) and is listed as unable to level.
    for reserve in [9, 16, 24, 25] {
        let r = run(&s, json!({"within_total_float": true, "minimum_preserved_float_hours": reserve})).unwrap();
        assert_eq!(r.unable_to_level, ["B"], "{reserve}");
        assert_eq!(row(&r, "B").proposed_start, "2026-11-09 08:00");
        assert_eq!(row(&r, "B").proposed_finish, "2026-11-10 17:00");
        assert_eq!(row(&r, "B").leveled_total_float_hours, Some(24));
        assert_eq!(row(&r, "A").proposed_start, "2026-11-09 08:00");
    }
    // Without a resource conflict an activity is untouched whatever the reserve (L has 0 float and no crew).
    let r = run(&s, json!({"within_total_float": true, "minimum_preserved_float_hours": 40})).unwrap();
    assert_eq!(row(&r, "L").proposed_start, "2026-11-09 08:00");
    assert!(!r.unable_to_level.contains(&"L".to_string()));
}

#[test]
fn minimum_preserved_float_refusals_are_plain_and_leave_no_report() {
    let s = setup(false);
    let refused = |extra: Value| run(&s, extra).unwrap_err();
    assert!(refused(json!({"minimum_preserved_float_hours": 8})).contains("requires leveling within total float"));
    assert!(refused(json!({"within_total_float": true, "minimum_preserved_float_hours": 100001})).contains("at most 100000"));
    // The calendar cannot supply 25000 working hours inside the 3660-day horizon.
    assert!(refused(json!({"within_total_float": true, "minimum_preserved_float_hours": 25000})).contains("horizon"));
    // Largest reserve this calendar can supply inside the horizon is accepted: nothing can move.
    let r = run(&s, json!({"within_total_float": true, "minimum_preserved_float_hours": 20000})).unwrap();
    assert_eq!(r.unable_to_level, ["B"]);
    // A negative or fractional number is not a whole number of hours.
    for bad in [json!(-1), json!(1.5), json!("8")] {
        let e = refused(json!({"within_total_float": true, "minimum_preserved_float_hours": bad}));
        assert!(e.contains("Invalid leveling request"), "{e}");
    }
}

#[test]
fn material_assignments_never_take_capacity_and_are_named_in_the_report() {
    let plain = run(&setup(false), json!({})).unwrap();
    let with = run(&setup(true), json!({})).unwrap();
    assert!(plain.material_assignments_not_leveled.is_empty());
    assert_eq!(with.material_assignments_not_leveled.len(), 1);
    assert_eq!((with.material_assignments_not_leveled[0].activity_id.as_str(), with.material_assignments_not_leveled[0].resource_id.as_str()), ("A", "M"));
    for id in ["A", "B", "L"] {
        let (a, b) = (row(&plain, id), row(&with, id));
        assert_eq!((&a.proposed_start, &a.proposed_finish, a.placement_order), (&b.proposed_start, &b.proposed_finish, b.placement_order));
        assert_eq!(a.remaining_rates.len(), b.remaining_rates.len());
    }
    // Selecting the material resource is refused in plain words, not as "not assigned".
    let e = run(&setup(true), json!({"selected_resource_ids":["M"]})).unwrap_err();
    assert!(e.contains("Material") && e.contains("never leveled"), "{e}");
    // Selecting the labor crew still works beside the material assignment.
    assert!(run(&setup(true), json!({"selected_resource_ids":["R"]})).is_ok());
}

#[test]
fn reports_written_before_the_new_fields_still_parse() {
    let old = json!({"activity_id":"A","priority":0,"placement_order":1,"baseline_start":"2026-11-09 08:00","baseline_finish":"2026-11-10 17:00",
        "proposed_start":"2026-11-09 08:00","proposed_finish":"2026-11-10 17:00","delay_elapsed_hours":0,"remaining_rates":[]});
    let row: sam_domain::leveling::LevelingActivity = serde_json::from_value(old.clone()).unwrap();
    assert!(row.late_start.is_none() && row.leveled_total_float_hours.is_none());
    assert_eq!(serde_json::to_value(&row).unwrap(), old);
}

// LEV-2 (SCHEDULE-020, progressed leveling): started and finished work keeps the dates the ordinary
// calculation gave it, the remaining work of an in-progress activity takes capacity first, and unstarted
// work levels around it. Sam's own bounded rule for one local project; no receipt. Hand-worked from
// the same calendar; never run when written (the end-of-build testing runs it).
// Data Date Mon 2026-11-09 08:00. P was started Fri 2026-11-06 with 8 of its 16 hours left, so its remaining
// work is Mon 08:00-17:00 and takes the whole crew; A and B (8 h each, one crew unit per hour) follow.
fn progressed() -> Session {
    let mut s = Session::new(new_document("L2", "Progressed leveling", "2026-11-09 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
    apply(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}));
    for (id, hours) in [("P", 16), ("A", 8), ("B", 8), ("L", 40)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
    }
    // "Subtract Actual from At Completion" (B09) a fixture starting at 8 remaining ended at 0).
    apply(&mut s, json!({"command":"add_resource_assignment","activity_id":"P","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}));
    for id in ["A", "B"] {
        apply(&mut s, json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"}));
    }
    // P holds an assignment, so its progress also states the assignment's actual and remaining hours.
    apply(&mut s, json!({"command":"assigned_activity_progress","id":"P","status":"in_progress","actual_start":"2026-11-06 08:00","actual_finish":null,"remaining_duration_hours":8,"assignments":[{"resource_id":"R","actual_units_hours":"8","remaining_units_hours":"8"}]}));
    s
}
fn run_progressed(s: &Session) -> Result<LevelingReport, String> {
    let document = bytes(s.document());
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&document),
        "priorities":[{"activity_id":"P","priority":0},{"activity_id":"A","priority":1},{"activity_id":"B","priority":2},{"activity_id":"L","priority":3}]});
    sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap())
}

#[test]
fn an_in_progress_activity_keeps_its_dates_and_unstarted_work_levels_around_its_remaining_work() {
    let report = run_progressed(&progressed()).unwrap();
    let p = row(&report, "P");
    assert_eq!((p.proposed_start.as_str(), p.proposed_finish.as_str()), (p.baseline_start.as_str(), p.baseline_finish.as_str()));
    assert_eq!(p.proposed_finish, "2026-11-09 17:00");
    assert_eq!(p.delay_elapsed_hours, 0);
    assert!(p.delay.is_none());
    // The crew is taken all Monday by P's remaining work: A runs Tue, B Wed.
    assert_eq!((row(&report, "A").proposed_start.as_str(), row(&report, "A").proposed_finish.as_str()), ("2026-11-10 08:00", "2026-11-10 17:00"));
    assert_eq!((row(&report, "B").proposed_start.as_str(), row(&report, "B").proposed_finish.as_str()), ("2026-11-11 08:00", "2026-11-11 17:00"));
    assert_eq!(row(&report, "A").delay_elapsed_hours, 24);
    assert_eq!(row(&report, "B").delay_elapsed_hours, 48);
    assert!(report.unable_to_level.is_empty());
    assert_eq!(report.activities.len(), 4);
}

#[test]
fn a_completed_activity_is_kept_and_takes_no_capacity() {
    let mut s = progressed();
    apply(&mut s, json!({"command":"assigned_activity_progress","id":"P","status":"completed","actual_start":"2026-11-05 08:00","actual_finish":"2026-11-06 17:00","remaining_duration_hours":0,"assignments":[{"resource_id":"R","actual_units_hours":"16","remaining_units_hours":"0"}]}));
    let report = run_progressed(&s).unwrap();
    // Nothing is left of P, so A and B share Monday's crew in priority order with no queue behind P.
    assert_eq!(row(&report, "A").proposed_start, "2026-11-09 08:00");
    assert_eq!(row(&report, "B").proposed_start, "2026-11-10 08:00");
    let p = row(&report, "P");
    assert_eq!((p.proposed_start.as_str(), p.proposed_finish.as_str()), (p.baseline_start.as_str(), p.baseline_finish.as_str()));
    assert_eq!(p.delay_elapsed_hours, 0);
}
