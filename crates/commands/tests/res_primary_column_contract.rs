//! RESOURCES-017 (part 2): the Activities table's Primary Resource column (layout column
//! `PrimaryResource`) reads the activity's primary resource ID and follows designate, replace,
use sam_commands::{
    lan::ProjectRevision,
    new_document,
    resource_network::{self, Request},
    Command, Session,
};
use sam_domain::layouts::{ActivityColumn as C, ActivityGrouping as G, ActivityLayout};
use serde_json::{json, Value};

fn staged(s: &Session, changes: Value) -> Result<Session, String> {
    let r: Request = serde_json::from_value(
        json!({"expected_revision": s.revision(), "changes": changes, "schedule": false}),
)
.unwrap();
    resource_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}
fn setup() -> Session {
    let mut s = Session::new(new_document("R", "Primary column", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        s.execute(
            serde_json::from_value::<Command>(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8})).unwrap(),
)
.unwrap();
    }
    let mut changes = vec![];
    for id in ["L", "M"] {
        changes.push(json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}));
        changes.push(json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"CAD","amount":"2.5"}}));
    }
    changes.push(json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"}));
    for id in ["L", "M"] {
        changes.push(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":"8","remaining_units_hours":"8"}));
    }
    staged(&s, json!(changes)).unwrap()
}
fn column(s: &mut Session, id: &str) -> Option<String> {
    let layout = ActivityLayout { columns: vec![C::Id, C::PrimaryResource], grouping: G::None, ..Default::default() };
    // Replace needs an existing layout; the first call creates it.
    if s.save_activity_layout("Primary", layout.clone(), true).is_err() {
        s.save_activity_layout("Primary", layout, false).unwrap();
    }
    let r = s.activity_report().unwrap();
    let i = r.layout.columns.iter().position(|c| *c == C::PrimaryResource).unwrap();
    r.rows.iter().find(|x| x.activity_id == id).unwrap().cells[i].value.clone()
}
fn set(resource: Value) -> Value {
    json!([{"command":"set_primary_resource","activity_id":"A","resource_id":resource}])
}

#[test]
fn column_follows_designate_replace_clear_and_removal() {
    let mut s = setup();
    assert!(C::ALL.contains(&C::PrimaryResource));
    assert_eq!(C::PrimaryResource.label(), "Primary Resource");
    assert_eq!(column(&mut s, "A"), None);
    let mut s = staged(&s, set(json!("L"))).unwrap();
    assert_eq!(column(&mut s, "A").as_deref(), Some("L"));
    assert_eq!(column(&mut s, "B"), None);
    let mut s = staged(&s, set(json!("M"))).unwrap();
    assert_eq!(column(&mut s, "A").as_deref(), Some("M"));
    let mut s = staged(&s, set(Value::Null)).unwrap();
    assert_eq!(column(&mut s, "A"), None);
    let s = staged(&s, set(json!("L"))).unwrap();
    let mut s = staged(&s, json!([{"command":"remove_resource_assignment","activity_id":"A","resource_id":"L"}])).unwrap();
    assert_eq!(column(&mut s, "A"), None);
}
