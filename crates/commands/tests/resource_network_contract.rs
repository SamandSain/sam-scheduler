use sam_commands::{
    Command, Session,
    lan::ProjectRevision,
    new_document,
    resource_network::{self, Request},
};
use serde_json::{Value, json};
fn base() -> Session {
    let mut s = Session::new(new_document("R", "Resources", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, d) in [("A", 8), ("B", 4)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: id.into(),
            wbs: "ROOT".into(),
            duration_hours: d,
        })
.unwrap();
    }
    s
}
fn run(s: &Session, changes: Value) -> Session {
    let r: Request =
        serde_json::from_value(json!({"expected_revision":1,"changes":changes,"schedule":true}))
.unwrap();
    resource_network::stage(
        ProjectRevision {
            revision: 1,
            state: s.state().clone(),
        },
        &r,
)
.unwrap()
}
fn save(record: Value, replace: bool) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":replace}})
}
fn setup() -> Session {
    run(
        &base(),
        json!([
         {"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"},
         {"command":"add_resource","id":"N","name":"Plant","resource_type":"nonlabor"},
         {"command":"add_resource","id":"M","name":"Cement","resource_type":"material"},
         {"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"},
         {"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"16","remaining_units_hours":"16"},
         {"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"L","units_per_hour":"2.5"},
         save(json!({"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg","units":[{"id":"bag","base_quantity":"25.4"}],"price_per_base_unit":{"currency":"USD","amount":"0.125"}}),false),
         save(json!({"kind":"sam_material_quantity_v1","activity_id":"A","resource_id":"M","unit":"bag","planned":"3","actual":"0","remaining":"2"}),false),
         save(json!({"kind":"sam_resource_role_v1","id":"WELD","name":"Welder"}),false),
         save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"WELD","proficiency":"master"}),false),
         save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"N","role_id":"WELD","proficiency":"skilled"}),false),
         save(json!({"kind":"sam_resource_role_assignment_v1","activity_id":"A","role_id":"WELD","resource_id":"L","minimum_proficiency":"expert"}),false)
        ]),
)
}
#[test]
fn exact_material_conversion_cost_and_duration_rate_recalculation_reopen() {
    let s = setup();
    let preview = resource_network::preview(&s).unwrap();
    let m = &preview.resource_report.details.materials[0];
    assert_eq!(m.planned_base_quantity, "76.2");
    assert_eq!(m.planned_cost.as_ref().unwrap().amount, "9.525");
    assert_eq!(m.remaining_cost.as_ref().unwrap().amount, "6.35");
    let changed = run(
        &s,
        json!([{"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"A","wbs":"ROOT","duration_hours":12,"activity_type":"task_dependent"}]),
);
    let assignment = &changed.document().input.activities[0].resources[0];
    assert_eq!(assignment["planned_units_hours"], "30");
    assert_eq!(assignment["remaining_units_hours"], "30");
    let restored = Session::from_persisted_state(changed.state().clone(), 2).unwrap();
    assert_eq!(json!(restored.state()), json!(changed.state()));
    assert_eq!(
        sam_domain::resource_details::report(restored.document())
.unwrap()
.materials[0]
.planned_base_quantity,
        "76.2"
);
}
#[test]
fn role_substitution_requires_qualification_preserves_units_and_undo() {
    let mut s = setup();
    let before = json!(s.state());
    let bad = json!({"command":"edit_resource_details","edit":{"operation":"substitute_role","activity_id":"A","role_id":"WELD","from_resource_id":"L","to_resource_id":"N"}});
    assert!(
        s.execute(serde_json::from_value(bad.clone()).unwrap())
.is_err()
);
    assert_eq!(json!(s.state()), before);
    s = run(
        &s,
        json!([save(
            json!({"kind":"sam_resource_proficiency_v1","resource_id":"N","role_id":"WELD","proficiency":"expert"}),
            true
)]),
);
    let before = json!(s.state());
    assert_eq!(s.execute(serde_json::from_value(bad.clone()).unwrap()).unwrap_err(),sam_commands::resource_local_review::REVIEW_REQUIRED);
    let request=serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[bad],"schedule":false})).unwrap();
    s=resource_network::stage(ProjectRevision{revision:s.revision(),state:s.state().clone()},&request).unwrap();
    assert_eq!(
        s.document().input.activities[0].resources[0]["resource_id"],
        "N"
);
    assert_eq!(
        s.document().input.activities[0].resources[0]["planned_units_hours"],
        "20"
);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
}
#[test]
fn strict_units_reference_guards_late_batch_and_preview_report_identity() {
    let s = setup();
    let before = json!(s.state());
    for command in [
        json!({"command":"delete_resource","id":"M"}),
        json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"L"}),
        json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"role:WELD"}}),
        save(
            json!({"kind":"sam_material_quantity_v1","activity_id":"A","resource_id":"M","unit":"ton","planned":"1","actual":"0","remaining":"1"}),
            true,
),
    ] {
        let r: Request = serde_json::from_value(
            json!({"expected_revision":1,"changes":[command],"schedule":true}),
)
.unwrap();
        assert!(
            resource_network::stage(
                ProjectRevision {
                    revision: 1,
                    state: s.state().clone()
                },
                &r
)
.is_err()
);
        assert_eq!(json!(s.state()), before);
    }
    let mut report = resource_network::preview(&s).unwrap();
    let original = report.preview_sha256.clone();
    report.resource_report.details.materials[0]
.planned_cost
.as_mut()
.unwrap()
.amount = "999".into();
    let tampered = sam_domain::sha256(
        &serde_json::to_vec(&(s.revision(), s.state(), &report.resource_report)).unwrap(),
);
    assert_ne!(original, tampered);
    let request=serde_json::from_value::<Request>(json!({"expected_revision":s.revision(),"changes":[{"command":"assign_resource_calendar","resource_id":"L","calendar_id":"OTHER"}]})).unwrap();
    assert!(resource_network::stage(ProjectRevision{revision:s.revision(),state:s.state().clone()},&request).is_err());
}

#[test]
fn opaque_future_resource_data_survives_recovery_but_blocks_reference_edits() {
 let s=setup(); let mut state=s.state().clone(); state.document.resource_details.push(json!({"kind":"future_resource_v2","resource_id":"L","payload":"preserve"}));
 let mut restored=Session::from_persisted_state(state.clone(),1).unwrap(); assert_eq!(json!(restored.state()),json!(state));
 assert!(resource_network::report(&restored).is_err());
 for command in [Command::EditResource{id:"L".into(),name:"changed".into(),resource_type:sam_domain::workspace::ResourceType::Labor},Command::RemoveResourceAssignment{activity_id:"A".into(),resource_id:"L".into()}] {
  assert!(restored.execute(command).is_err()); assert_eq!(json!(restored.state()),json!(state));
 }
 let mut malformed=s.state().clone(); malformed.document.resource_details.push(json!({"kind":"sam_resource_role_v1","id":"BROKEN"}));
 assert!(Session::from_persisted_state(malformed,1).is_err());
}
