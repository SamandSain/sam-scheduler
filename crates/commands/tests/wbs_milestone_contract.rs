//! WBS earned-value milestone technique and weights (STRUCTURE-003 item 4): validation of the
//! weighted milestone records and the derived percent saved with the performance inputs.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{
    Session,
    finance_network::{self, Request},
    lan::ProjectRevision,
    new_document,
};
use serde_json::{Value, json};

fn command(s: &mut Session, c: Value) {
    s.allow_direct_family_editing();
    reviewed_seed::run(s, c);
}
fn save(record: Value) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}})
}
fn clean(s: &Session, rev: i64) -> Session {
    Session::from_persisted_state(s.state().clone(), rev).unwrap()
}
fn milestone(id: &str, weight: Value, activity: Value) -> Value {
    json!({"kind":"sam_wbs_milestone_v1","id":id,"wbs_id":"ROOT","name":format!("Milestone {id}"),"weight":weight,"activity_id":activity})
}
fn base() -> Session {
    let mut s = Session::new(new_document("MILE", "Milestones", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}));
    }
    clean(&s, 1)
}
fn stage(s: &Session, changes: Vec<Value>) -> Result<Session, String> {
    let r: Request = serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).map_err(|e| e.to_string())?;
    finance_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}

#[test]
fn milestone_weights_and_activity_links_are_validated() {
    let s = base();
    assert!(stage(&s, vec![save(milestone("M1", json!(40), json!("A")))]).is_ok());
    assert!(stage(&s, vec![save(milestone("M1", json!(40), Value::Null))]).is_ok(), "a milestone may wait for its activity");
    for weight in [json!(0), json!(100001), json!(-1), json!(1.5)] {
        assert!(stage(&s, vec![save(milestone("M1", weight, Value::Null))]).is_err());
    }
    assert!(stage(&s, vec![save(milestone("M1", json!(10), json!("NOPE")))]).is_err(), "unknown activity");
    assert!(stage(&s, vec![save(milestone("M1", json!(10), Value::Null)), save(milestone("m1", json!(10), Value::Null))]).is_err(), "IDs differ by more than case");
}

#[test]
fn milestone_technique_derives_the_weighted_percent_of_completed_milestones() {
    let mut s = base();
    command(&mut s, json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}));
    for id in ["A", "B"] {
        command(&mut s, json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"}));
    }
    command(&mut s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2"}}));
    s.schedule().unwrap();
    s = clean(&s, 2);
    let baseline = s.capture_baseline("Frozen").unwrap();
    s = clean(&s, 3);
    let request: Request = serde_json::from_value(json!({
        "expected_revision": 3,
        "changes": [
            save(json!({"kind":"sam_wbs_ev_technique_v1","wbs_id":"ROOT","technique":{"kind":"wbs_milestones"}})),
            save(milestone("M1", json!(1), json!("A"))),
            save(milestone("M2", json!(2), json!("B"))),
            {"command":"assigned_activity_progress","id":"A","status":"completed","actual_start":"2025-01-06 08:00","actual_finish":"2025-01-06 16:00","remaining_duration_hours":0,"assignments":[{"resource_id":"L","actual_units_hours":"8","remaining_units_hours":"0"}]}
        ],
        "schedule": true,
        "data_date": "2025-01-06 16:00",
        "performance": {"operation":"save","baseline_id":baseline,"performance":[],"replace":false}
    })).unwrap();
    // progress was checked against the 08:00 Data Date).
    let mut state = s.state().clone();
    state.document.input.project.data_date = "2025-01-06 16:00".into();
    let mut moved = Session::from_persisted_state(state, 3).unwrap();
    moved.schedule().unwrap();
    let moved = clean(&moved, 3);
    let staged = finance_network::stage(ProjectRevision { revision: 3, state: moved.state().clone() }, &request).unwrap();
    let inputs = staged.state().performance_inputs.as_ref().expect("saved inputs");
    let percent = |id: &str| inputs.request.performance.iter().find(|p| p.activity_id == id).and_then(|p| p.percent.clone());
    // Weights 1 (A, completed) and 2 (B, open): one third, to four places.
    assert_eq!(percent("A").as_deref(), Some("33.3333"));
    assert_eq!(percent("B").as_deref(), Some("33.3333"));
}

#[test]
fn milestone_technique_without_milestones_refuses() {
    let mut s = base();
    command(&mut s, json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}));
    command(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"}));
    command(&mut s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2"}}));
    s.schedule().unwrap();
    s = clean(&s, 2);
    let baseline = s.capture_baseline("Frozen").unwrap();
    s = clean(&s, 3);
    let request: Request = serde_json::from_value(json!({
        "expected_revision": 3,
        "changes": [
            save(json!({"kind":"sam_wbs_ev_technique_v1","wbs_id":"ROOT","technique":{"kind":"wbs_milestones"}})),
            {"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"L","actual_units_hours":"3","remaining_units_hours":"5"}]}
        ],
        "schedule": true,
        "data_date": "2025-01-06 13:00",
        "performance": {"operation":"save","baseline_id":baseline,"performance":[],"replace":false}
    })).unwrap();
    let error = finance_network::stage(ProjectRevision { revision: 3, state: s.state().clone() }, &request).err().expect("refused");
    assert!(error.contains("weighted milestone"), "{error}");
}
