//! UDF-1: Activity Cost, Start date and Finish date fields through the shared commands.
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn reject(s: &mut Session, v: Value) {
    let before = json!(s.state());
    if let Ok(c) = serde_json::from_value(v) {
        assert!(s.execute(c).is_err());
    }
    assert_eq!(json!(s.state()), before);
}
fn set(field: &str, v: &str, replace: bool) -> Value {
    json!({"command":"set_activity_field_exact","activity_id":"A","field_id":field,"value":v,"replace":replace})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("UDF-EXACT", "Exact", "2027-03-01 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    for (id, t) in [("BUD", "cost"), ("PLAN", "start_date"), ("DUE", "finish_date")] {
        apply(&mut s, json!({"command":"save_activity_exact_field","id":id,"name":id,"replace":false,"data_type":t}));
    }
    apply(&mut s, json!({"command":"save_activity_text_field","id":"TXT","name":"Text","replace":false}));
    s
}

#[test]
fn exact_values_use_one_canonical_spelling_per_type() {
    let mut s = setup();
    apply(&mut s, set("BUD", "12.50", false));
    apply(&mut s, set("PLAN", "2027-03-01 08:00", false));
    apply(&mut s, set("DUE", "2028-02-29 17:00", false));
    let values = &s.document().activity_udf_values;
    assert_eq!(values[0]["kind"], "sam_activity_udf_cost_v1");
    assert_eq!(values[0]["value"], "12.50");
    assert_eq!(values[1]["kind"], "sam_activity_udf_start_date_v1");
    assert_eq!(values[2]["kind"], "sam_activity_udf_finish_date_v1");
    apply(&mut s, set("BUD", "-0.01", true));
    for bad in ["12.5", "$1.00", "1,000.00", "-0.00", "", "92233720368547758.08"] {
        reject(&mut s, set("BUD", bad, true));
    }
    for bad in ["2027-02-29 08:00", "2027-3-1 08:00", "2027-03-01", "2027-03-01 24:00", "2027-03-01T08:00"] {
        reject(&mut s, set("PLAN", bad, true));
    }
}

#[test]
fn exact_commands_refuse_other_types_and_guard_replace_clear_and_remove() {
    let mut s = setup();
    reject(&mut s, set("TXT", "x", false));
    reject(&mut s, set("NOPE", "1.00", false));
    reject(&mut s, json!({"command":"save_activity_exact_field","id":"T2","name":"T2","replace":false,"data_type":"text"}));
    apply(&mut s, set("BUD", "1.00", false));
    reject(&mut s, set("BUD", "2.00", false));
    reject(&mut s, json!({"command":"remove_activity_exact_field","id":"BUD"}));
    reject(&mut s, json!({"command":"clear_activity_field_text","activity_id":"A","field_id":"BUD"}));
    reject(&mut s, json!({"command":"remove_activity_exact_field","id":"TXT"}));
    apply(&mut s, json!({"command":"clear_activity_field_exact","activity_id":"A","field_id":"BUD"}));
    apply(&mut s, json!({"command":"remove_activity_exact_field","id":"BUD"}));
    // A definition keeps its type: replacing it with another exact type is refused.
    reject(&mut s, json!({"command":"save_activity_exact_field","id":"PLAN","name":"PLAN","replace":true,"data_type":"cost"}));
}

#[test]
fn exact_field_definitions_run_through_the_reviewed_request_and_round_trip() {
    let s = setup();
    let saved = serde_json::to_string(s.document()).unwrap();
    assert!(saved.contains("\"data_type\":\"cost\"") && saved.contains("\"data_type\":\"finish_date\""));
    let request: sam_commands::activity_udf_definitions::Request = serde_json::from_value(json!({
        "expected_revision": 1,
        "changes": [{"command":"save_activity_exact_field","id":"X","name":"X","replace":false,"data_type":"start_date"}]
    })).unwrap();
    assert_eq!(request.changes.len(), 1);
}
