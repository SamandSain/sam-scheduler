//! Primary and secondary constraints on the rules (ACTIVITIES-009): the SetActivityConstraints
//! command, its refusals, milestones, started activities and the scheduled effect of a pair.
//! Written for the end-of-build testing; not run when written.
//! Calendar: Monday to Friday 08:00-12:00 and 13:00-17:00; Data Date Monday 2027-01-04 08:00.
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn session(compat: bool) -> Session {
    let mut doc = new_document("CS", "Constraints", "2027-01-04 08:00").unwrap();
    if compat {
        doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
        doc.settings.origin = "Hand written project".into();
    }
    let mut s = Session::new(doc).unwrap();
    // L starts as a task: the typed-activity command creates only Task Dependent and milestones.
    for (id, kind, hours) in [("A", "task_dependent", 16), ("SM", "start_milestone", 0), ("FM", "finish_milestone", 0), ("L", "task_dependent", 8)] {
        cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours,"activity_type":kind}));
    }
    let mut doc = s.document().clone();
    doc.input.activities.iter_mut().find(|a| a.id == "L").unwrap().activity_type = "level_of_effort".into();
    Session::new(doc).unwrap()
}
fn cmd(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn try_cmd(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn set(id: &str, primary: Value, secondary: Value) -> Value {
    json!({"command":"set_activity_constraints","id":id,"primary":primary,"secondary":secondary})
}
fn constraints(s: &Session, id: &str) -> Vec<Value> {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap().constraints.clone()
}
fn result(s: &Session, id: &str, field: &str) -> String {
    s.state().calculation.as_ref().unwrap().activities.iter()
.find(|r| r.key.activity == id).unwrap().values[field].clone()
}

#[test]
fn a_primary_and_a_secondary_are_stored_in_order_and_cleared_together() {
    let mut s = session(true);
    cmd(&mut s, set("A", json!({"kind":"start_on_or_after","date":"2027-01-06 08:00"}), json!({"kind":"finish_on_or_before","date":"2027-01-12 17:00"})));
    assert_eq!(constraints(&s, "A"), vec![
        json!({"kind":"sam_start_on_or_after_v1","date":"2027-01-06 08:00"}),
        json!({"kind":"sam_finish_on_or_before_v1","date":"2027-01-12 17:00"}),
    ]);
    // A primary alone drops the secondary; no primary clears both.
    cmd(&mut s, set("A", json!({"kind":"start_on_or_after","date":"2027-01-06 08:00"}), Value::Null));
    assert_eq!(constraints(&s, "A").len(), 1);
    cmd(&mut s, set("A", json!({"kind":"finish_on_or_after","date":"2027-01-07 17:00"}), json!({"kind":"start_on_or_before","date":"2027-01-06 08:00"})));
    assert_eq!(constraints(&s, "A").len(), 2);
    cmd(&mut s, set("A", Value::Null, Value::Null));
    assert!(constraints(&s, "A").is_empty());
}

#[test]
fn refusals_name_the_rule_and_leave_the_activity_unchanged() {
    let mut s = session(true);
    let secondary = json!({"kind":"finish_on_or_before","date":"2027-01-12 17:00"});
    for (id, primary, secondary, expect) in [
        ("A", Value::Null, secondary.clone(), "needs a primary"),
        ("A", json!({"kind":"mandatory_start","date":"2027-01-06 08:00"}), secondary.clone(), "does not pair"),
        ("A", json!({"kind":"start_on","date":"2027-01-06 08:00"}), secondary.clone(), "does not pair"),
        ("A", json!({"kind":"as_late_as_possible"}), secondary.clone(), "does not pair"),
        ("A", json!({"kind":"finish_on_or_after","date":"2027-01-06 17:00"}), secondary.clone(), "does not pair"),
        ("A", json!({"kind":"start_on_or_after","date":"2027-01-06 08:00"}), json!({"kind":"start_on_or_before","date":"2027-01-07 08:00"}), "does not pair"),
        ("A", json!({"kind":"as_late_as_possible","date":"2027-01-06 08:00"}), Value::Null, "date-free"),
        ("A", json!({"kind":"start_on_or_after"}), Value::Null, "needs a Constraint Date"),
        ("A", json!({"kind":"start_on_or_after","date":"not-a-date"}), Value::Null, "Constraint Date"),
        ("A", json!({"kind":"somewhere_around"}), Value::Null, "Unknown constraint kind"),
        ("L", json!({"kind":"start_on","date":"2027-01-06 08:00"}), Value::Null, "Level of Effort"),
        ("SM", json!({"kind":"finish_on","date":"2027-01-06 17:00"}), Value::Null, "not available on a Start Milestone"),
        ("FM", json!({"kind":"start_on","date":"2027-01-06 08:00"}), Value::Null, "not available on a Finish Milestone"),
        ("ZZ", json!({"kind":"start_on","date":"2027-01-06 08:00"}), Value::Null, "Unknown activity"),
    ] {
        let before = if id == "ZZ" { Vec::new() } else { constraints(&s, id) };
        let error = try_cmd(&mut s, set(id, primary, secondary)).unwrap_err();
        assert!(error.contains(expect), "{expect}: {error}");
        if id != "ZZ" {
            assert_eq!(constraints(&s, id), before);
        }
    }
}

#[test]
fn milestones_take_their_own_side_and_as_late_as_possible() {
    let mut s = session(true);
    cmd(&mut s, set("SM", json!({"kind":"start_on_or_after","date":"2027-01-05 08:00"}), Value::Null));
    cmd(&mut s, set("SM", json!({"kind":"as_late_as_possible"}), Value::Null));
    cmd(&mut s, set("FM", json!({"kind":"mandatory_finish","date":"2027-01-07 17:00"}), Value::Null));
    assert_eq!(constraints(&s, "FM"), vec![json!({"kind":"sam_mandatory_finish_v1","date":"2027-01-07 17:00"})]);
}

#[test]
fn the_compat_rules_calculate_a_pair_and_a_started_activity_takes_a_finish_constraint() {
    let mut s = session(true);
    // Early start no sooner than Wednesday; late finish no later than Tuesday evening: the
    // two bounds cannot both hold, so total float is negative.
    cmd(&mut s, set("A", json!({"kind":"start_on_or_after","date":"2027-01-06 08:00"}), json!({"kind":"finish_on_or_before","date":"2027-01-05 17:00"})));
    s.schedule().unwrap();
    assert_eq!(result(&s, "A", "early_start_date"), "2027-01-06 08:00");
    assert!(result(&s, "A", "total_float_hr_cnt").starts_with('-'), "{}", result(&s, "A", "total_float_hr_cnt"));

    // In progress: the Start On or After no longer moves it; the finish deadline still applies.
    let mut s = session(true);
    cmd(&mut s, json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2027-01-04 08:00","actual_finish":null,"remaining_duration_hours":8}));
    cmd(&mut s, set("A", json!({"kind":"finish_on_or_before","date":"2027-01-04 17:00"}), Value::Null));
    s.schedule().unwrap();
    assert_eq!(result(&s, "A", "early_start_date"), "2027-01-04 08:00");
}

#[test]
fn a_completed_activity_is_refused_and_a_legacy_project_keeps_the_edit_for_its_conversion() {
    let mut s = session(true);
    // Finished the week before the Data Date (Mon 2027-01-04 08:00).
    cmd(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2026-12-28 08:00","actual_finish":"2026-12-29 17:00","remaining_duration_hours":0}));
    let before = serde_json::to_value(s.state()).unwrap();
    let error = try_cmd(&mut s, set("A", json!({"kind":"start_on","date":"2027-01-06 08:00"}), Value::Null)).unwrap_err();
    assert!(error.contains("Completed"), "{error}");
    assert_eq!(serde_json::to_value(s.state()).unwrap(), before, "a refused edit writes nothing");
    // A new project starts on the rules (Run 7 E1), so session(false) is one too. A legacy project
    // saved on Sam's own rules takes the same command since E3 (every constraint command goes through
    // the rules; the "rules only" refusal belonged to the retired single-constraint route): the
    // input is kept for its reviewed conversion, before which it takes no Schedule.
    let mut doc = session(false).document().clone();
    doc.native_compat = None;
    doc.settings = sam_commands::default_settings("CS");
    assert!(sam_commands::compat_conversion::is_legacy(&doc));
    let mut legacy = Session::new(doc).unwrap();
    try_cmd(&mut legacy, set("A", json!({"kind":"start_on","date":"2027-01-06 08:00"}), Value::Null)).unwrap();
    assert_eq!(constraints(&legacy, "A").len(), 1);
    assert!(legacy.schedule().unwrap_err().contains("Convert to Source Rules"));
}

#[test]
fn an_opaque_record_blocks_the_edit_and_is_never_discarded() {
    let mut doc = session(true).document().clone();
    doc.input.activities.iter_mut().find(|a| a.id == "A").unwrap().constraints = vec![json!({"kind":"compat_unknown","date":"2027-01-06 08:00"})];
    // The project still opens with the record kept (the project documentation: an opaque record blocks the edit and is
    let mut s = Session::new(doc).unwrap();
    let error = try_cmd(&mut s, set("A", Value::Null, Value::Null)).unwrap_err();
    assert!(error.contains("Opaque") || error.contains("Unrecognized"), "{error}");
    assert!(s.schedule().is_err());
    assert_eq!(constraints(&s, "A").len(), 1);
}
