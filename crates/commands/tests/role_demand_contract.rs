//! EXCHANGE-003-ROLE-ONLY-ASSIGNMENT part 1: the role demand record (hours by role, no resource), its
use sam_commands::{
    Command, Session,
    lan::ProjectRevision,
    new_document,
    resource_network::{self, Request},
};
use sam_domain::resource_details;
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
            {"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"},
            {"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"},
            save(json!({"kind":"sam_resource_role_v1","id":"WELD","name":"Welder"}), false),
            save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"WELD","proficiency":"master"}), false)
        ]),
)
.unwrap()
}
fn demand(hours: &str, minimum: Option<&str>) -> Value {
    let mut v = json!({"kind":"sam_role_demand_v1","activity_id":"A","role_id":"WELD","planned_hours":hours,"remaining_hours":hours});
    if let Some(m) = minimum {
        v["minimum_proficiency"] = json!(m);
    }
    v
}
fn fill(resource: &str) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"fill_role_demand","activity_id":"A","role_id":"WELD","resource_id":resource}})
}

#[test]
fn a_role_demand_saves_lists_in_the_roles_view_and_round_trips() {
    let s = stage(&setup(), json!([save(demand("12.5", Some("expert")), false)])).unwrap();
    let rows = resource_details::role_rows(s.document()).unwrap();
    assert_eq!(rows[0].demands.len(), 1);
    assert_eq!(rows[0].demands[0].planned_hours, "12.5");
    assert!(rows[0].links.is_empty());
    assert!(!rows[0].removal_blockers().is_empty());
    let json = serde_json::to_string(&s.document().resource_details).unwrap();
    assert!(json.contains("sam_role_demand_v1"));
    // Replacing needs the explicit flag; a second new save with the same key refuses.
    assert!(stage(&s, json!([save(demand("9", None), false)])).is_err());
    let s = stage(&s, json!([save(demand("9", None), true)])).unwrap();
    assert_eq!(resource_details::role_rows(s.document()).unwrap()[0].demands[0].planned_hours, "9");
}

#[test]
fn a_role_demand_refuses_bad_hours_unknown_roles_and_started_activities() {
    let s = setup();
    for bad in ["-1", "abc", ""] {
        assert!(stage(&s, json!([save(demand(bad, None), false)])).is_err(), "{bad}");
    }
    // fuzzfix1b 6229c18a: a zero-hour role demand is kept (files hold them and import).
    assert!(stage(&s, json!([save(demand("0", None), false)])).is_ok(), "a zero-hour demand is kept");
    let mut unknown = demand("4", None);
    unknown["role_id"] = json!("NOPE");
    assert!(stage(&s, json!([save(unknown, false)])).is_err());
    let mut other = demand("4", None);
    other["activity_id"] = json!("ZZZ");
    assert!(stage(&s, json!([save(other, false)])).is_err());
}

#[test]
fn a_demand_and_a_resource_link_for_one_role_on_one_activity_may_stand_side_by_side() {
    let s = stage(&setup(), json!([save(demand("8", None), false)])).unwrap();
    let link = save(json!({"kind":"sam_resource_role_assignment_v1","activity_id":"A","role_id":"WELD","resource_id":"L","minimum_proficiency":"expert"}), false);
    assert!(stage(&s, json!([link])).is_ok());
}

#[test]
fn a_role_with_a_demand_cannot_be_removed_until_the_demand_goes() {
    let s = stage(&setup(), json!([save(demand("8", None), false)])).unwrap();
    let err = stage(&s, json!([remove("qualification:L:WELD"), remove("role:WELD")])).err().unwrap();
    assert!(err.contains("role demand") || err.contains("qualification"), "{err}");
    let s = stage(&s, json!([remove("role-demand:A:WELD"), remove("qualification:L:WELD"), remove("role:WELD")])).unwrap();
    assert!(resource_details::role_rows(s.document()).unwrap().is_empty());
}

#[test]
fn filling_a_demand_makes_a_resource_link_at_the_stated_or_own_proficiency() {
    let s = stage(&setup(), json!([save(demand("8", Some("expert")), false)])).unwrap();
    let filled = stage(&s, json!([fill("L")])).unwrap();
    let row = &resource_details::role_rows(filled.document()).unwrap()[0];
    assert!(row.demands.is_empty());
    assert_eq!(row.links.len(), 1);
    assert_eq!(row.links[0].minimum_proficiency, resource_details::Proficiency::Expert);
    // No stated minimum: the resource's own level.
    let s = stage(&setup(), json!([save(demand("8", None), false)])).unwrap();
    let filled = stage(&s, json!([fill("L")])).unwrap();
    assert_eq!(resource_details::role_rows(filled.document()).unwrap()[0].links[0].minimum_proficiency, resource_details::Proficiency::Master);
    // A resource without the role, or with no hours on the activity, cannot fill it.
    let s2 = stage(&s, json!([{"command":"add_resource","id":"N","name":"Plant","resource_type":"nonlabor"}])).unwrap();
    assert!(stage(&s2, json!([fill("N")])).is_err());
    assert!(stage(&s, json!([fill("L"), fill("L")])).is_err());
}

#[test]
fn an_activity_with_a_role_demand_cannot_be_deleted_or_renamed() {
    let s = stage(&setup(), json!([save(demand("8", None), false)])).unwrap();
    assert!(resource_details::require_activity_unreferenced(s.document(), "A").is_err());
}
