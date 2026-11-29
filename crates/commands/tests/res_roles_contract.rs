//! RESOURCES-004 roles and proficiency: the Roles view, primary role, and the order in which a
use sam_commands::{
    Command, Session,
    lan::ProjectRevision,
    new_document,
    resource_network::{self, Request},
};
use sam_domain::resource_details::{self, Proficiency};
use serde_json::{Value, json};

fn base() -> Session {
    let mut s = Session::new(new_document("R", "Roles", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "A".into(),
        name: "A".into(),
        wbs: "ROOT".into(),
        duration_hours: 8,
    })
.unwrap();
    s
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    let r: Request =
        serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes,"schedule":false})).unwrap();
    resource_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}
fn save(record: Value, replace: bool) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":replace}})
}
fn remove(key: &str) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"remove","key":key}})
}
fn setup() -> Session {
    stage(
        &base(),
        json!([
            {"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"},
            {"command":"add_resource","id":"N","name":"Plant","resource_type":"nonlabor"},
            {"command":"add_resource","id":"M","name":"Cement","resource_type":"material"},
            {"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"},
            {"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"},
            save(json!({"kind":"sam_resource_role_v1","id":"WELD","name":"Welder"}), false),
            save(json!({"kind":"sam_resource_role_v1","id":"FIT","name":"Fitter"}), false),
            save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"WELD","proficiency":"master"}), false),
            save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"N","role_id":"WELD","proficiency":"skilled"}), false),
            save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"FIT","proficiency":"proficient"}), false),
            save(json!({"kind":"sam_resource_primary_role_v1","resource_id":"L","role_id":"WELD"}), false),
            save(json!({"kind":"sam_resource_role_assignment_v1","activity_id":"A","role_id":"WELD","resource_id":"L","minimum_proficiency":"expert"}), false)
        ]),
)
.unwrap()
}

#[test]
fn roles_view_lists_qualifications_primary_role_and_links() {
    let s = setup();
    let rows = resource_details::role_rows(s.document()).unwrap();
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["FIT", "WELD"]);
    let weld = &rows[1];
    assert_eq!(weld.name, "Welder");
    assert_eq!(weld.qualifications.len(), 2);
    assert_eq!(weld.qualifications[0].resource_id, "L");
    assert_eq!(weld.qualifications[0].proficiency, Proficiency::Master);
    assert!(weld.qualifications[0].primary);
    assert!(!weld.qualifications[1].primary);
    assert_eq!(weld.links.len(), 1);
    assert_eq!(weld.links[0].minimum_proficiency, Proficiency::Expert);
    assert!(!weld.removal_blockers().is_empty());
    assert!(!rows[0].qualifications[0].primary);
}

#[test]
fn role_and_qualification_removal_follow_the_dependent_order() {
    let s = setup();
    // The role still has links and qualifications.
    let err = stage(&s, json!([remove("role:WELD")])).err().unwrap();
    assert!(err.contains("activity link"), "{err}");
    // The primary qualification and the one backing the link cannot go yet.
    let err = stage(&s, json!([remove("qualification:L:WELD")])).err().unwrap();
    assert!(err.contains("primary role"), "{err}");
    let s = stage(&s, json!([remove("primary-role:L")])).unwrap();
    let err = stage(&s, json!([remove("qualification:L:WELD")])).err().unwrap();
    assert!(err.contains("activity link"), "{err}");
    // A qualification that nothing depends on goes, and a role with none left goes with its link cleared first.
    let s = stage(&s, json!([remove("qualification:N:WELD")])).unwrap();
    let s = stage(&s, json!([remove("role-assignment:A:WELD:L"), remove("qualification:L:WELD"), remove("role:WELD")])).unwrap();
    let rows = resource_details::role_rows(s.document()).unwrap();
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["FIT"]);
}

#[test]
fn lowering_a_proficiency_below_a_link_minimum_refuses_and_a_material_cannot_be_qualified() {
    let s = setup();
    let lower = save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"WELD","proficiency":"skilled"}), true);
    // fuzzfix1 075ca3a4 / reviewfix2 F34-2: The standard behaviour holds a link below its minimum (fz-s1491565), so lowering a qualification
    // under an existing link is kept; only a link a SAM edit adds or changes must meet the minimum.
    assert!(stage(&s, json!([lower])).is_ok(), "lowering a qualification under an existing link is kept");
    let material = save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"M","role_id":"FIT","proficiency":"master"}), false);
    assert!(stage(&s, json!([material])).is_err());
    // A role keeps one primary: setting a primary for a role the resource lacks refuses.
    let bad = save(json!({"kind":"sam_resource_primary_role_v1","resource_id":"N","role_id":"FIT"}), false);
    assert!(stage(&s, json!([bad])).is_err());
}
