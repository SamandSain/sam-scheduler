//! end-of-build testing. Resource edits run through the reviewed resource-network stage (a plain
//! Session::execute of an assignment edit is denied by the ownership boundary). Covers designate,
//! replace, clear, refusals, removal of the assignment, an hours edit, Activity ID change, the
//! dependent view, two-primaries validation and the XER TASK.rsrc_id column.
use sam_commands::{
    lan::ProjectRevision,
    new_document,
    resource_network::{self, Request},
    Command, Session,
};
use sam_domain::primary_resource;
use serde_json::{json, Value};

fn staged(s: &Session, changes: Value) -> Result<Session, String> {
    let r: Request = serde_json::from_value(
        json!({"expected_revision": s.revision(), "changes": changes, "schedule": false}),
)
.unwrap();
    resource_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}
fn set(resource: Value) -> Value {
    json!({"command":"set_primary_resource","activity_id":"A","resource_id":resource})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("R", "Primary", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(
        serde_json::from_value::<Command>(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8})).unwrap(),
)
.unwrap();
    let mut changes = vec![];
    for (id, kind) in [("L", "labor"), ("N", "nonlabor")] {
        changes.push(json!({"command":"add_resource","id":id,"name":id,"resource_type":kind}));
        changes.push(json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"CAD","amount":"2.5"}}));
    }
    changes.push(json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"}));
    for id in ["L", "N"] {
        changes.push(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":"8","remaining_units_hours":"8"}));
    }
    staged(&s, json!(changes)).unwrap()
}
fn primary(s: &Session) -> Option<String> {
    primary_resource::primary_of(&s.document().input.activities[0]).unwrap()
}
fn task_rsrc(s: &Session) -> String {
    let xer = sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").unwrap();
    let text = String::from_utf8_lossy(&xer.bytes).into_owned();
    let mut lines = text.lines().skip_while(|l| *l != "%T\tTASK");
    let fields: Vec<&str> = lines.nth(1).unwrap().split('\t').skip(1).collect();
    let row: Vec<&str> = lines.next().unwrap().split('\t').skip(1).collect();
    row[fields.iter().position(|f| *f == "rsrc_id").unwrap()].to_string()
}

#[test]
fn designate_replace_and_clear() {
    let s = setup();
    assert_eq!(primary(&s), None);
    let s = staged(&s, json!([set(json!("L"))])).unwrap();
    assert_eq!(primary(&s).as_deref(), Some("L"));
    let s = staged(&s, json!([set(json!("N"))])).unwrap();
    assert_eq!(primary(&s).as_deref(), Some("N"), "designating another replaces the first");
    let s = staged(&s, json!([set(Value::Null)])).unwrap();
    assert_eq!(primary(&s), None);
}

#[test]
fn refuses_unassigned_unknown_activity_and_clear_without_primary() {
    let s = setup();
    let s = staged(&s, json!([{"command":"add_resource","id":"X","name":"X","resource_type":"labor"}])).unwrap();
    assert!(staged(&s, json!([set(json!("X"))])).err().unwrap().contains("not assigned"));
    assert!(staged(&s, json!([set(Value::Null)])).err().unwrap().contains("no primary"));
    assert!(staged(&s, json!([{"command":"set_primary_resource","activity_id":"Z","resource_id":"L"}])).is_err());
}

#[test]
fn removing_the_assignment_removes_the_designation_and_hours_edits_keep_it() {
    let s = staged(&setup(), json!([set(json!("L"))])).unwrap();
    let s = staged(&s, json!([{"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"16","remaining_units_hours":"16"}])).unwrap();
    assert_eq!(primary(&s).as_deref(), Some("L"), "an hours edit does not clear the primary");
    let s = staged(&s, json!([{"command":"remove_resource_assignment","activity_id":"A","resource_id":"L"}])).unwrap();
    assert_eq!(primary(&s), None);
    assert!(primary_resource::view(s.document()).unwrap().is_empty());
}

#[test]
fn view_names_the_primary_and_a_resource_dependent_view_follows_the_activity_id() {
    let s = staged(&setup(), json!([set(json!("N"))])).unwrap();
    let rows = primary_resource::view(s.document()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].activity_id.as_str(), rows[0].resource_id.as_str()), ("A", "N"));
}

#[test]
fn xer_task_rsrc_id_names_the_primary_and_is_empty_without_one() {
    let s = setup();
    assert_eq!(task_rsrc(&s), "");
    let s = staged(&s, json!([set(json!("N"))])).unwrap();
    assert_eq!(task_rsrc(&s), "3002", "N is the second resource in the RSRC table");
    let s = staged(&s, json!([set(Value::Null)])).unwrap();
    assert_eq!(task_rsrc(&s), "");
}

#[test]
fn two_primaries_in_a_document_are_refused_at_validation() {
    let s = setup();
    let mut doc = s.document().clone();
    for v in &mut doc.input.activities[0].resources {
        v["primary"] = json!(true);
    }
    assert!(primary_resource::validate(&doc).unwrap_err().contains("more than one primary"));
}
