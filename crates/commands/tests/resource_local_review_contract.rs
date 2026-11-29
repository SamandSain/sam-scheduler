mod test_temp {include!(concat!(env!("CARGO_MANIFEST_DIR"),"/../../test-support/temp_dir.rs"));}
use sam_commands::{Session,new_document,resource_network,resource_local_review};
use serde_json::{Value,json};
fn stage(s:&Session, changes:Vec<Value>, schedule:bool)->Result<Session,String>{
 resource_network::stage(sam_commands::lan::ProjectRevision{revision:s.revision(),state:s.state().clone()},&serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes,"schedule":schedule})).unwrap())
}
fn setup()->Session {
 let s=Session::new(new_document("LOCAL","Local resources","2027-01-04 08:00").unwrap()).unwrap();
 stage(&s,vec![json!({"command":"upsert_activity_precise","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8,"activity_type":null}),json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"}),json!({"command":"add_resource","id":"N","name":"Pump","resource_type":"nonlabor"}),json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"0007.031250","remaining_units_hours":"3.5"})],true).unwrap()
}
#[test]
fn generic_core_edits_and_clipboard_refuse_without_writes(){
 let tmp=test_temp::TempDir::new();let mut db=sam_storage::Workspace::create(&tmp.path().join("local.db")).unwrap();let mut initial=setup();initial.save(&mut db).unwrap();
 for value in [json!({"command":"add_resource","id":"X","name":"X","resource_type":"labor"}),json!({"command":"edit_resource","id":"N","name":"Other","resource_type":"nonlabor"}),json!({"command":"delete_resource","id":"N"}),json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"4"}),json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"L"}),json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"L","units_per_hour":"2"}),json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"B"}]})] {
  let mut s=Session::open(&db,"LOCAL").unwrap();let before=serde_json::to_vec(s.state()).unwrap();let history=db.history("LOCAL").unwrap();
  assert_eq!(s.execute(serde_json::from_value(value).unwrap()).unwrap_err(),resource_local_review::REVIEW_REQUIRED);assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);assert!(!s.dirty());assert!(!s.can_undo());s.save(&mut db).unwrap();assert_eq!(db.history("LOCAL").unwrap(),history);
 }
 let mut s=Session::open(&db,"LOCAL").unwrap();let before=serde_json::to_vec(s.state()).unwrap();let clip=s.copy_activities(vec!["A".into()],true).unwrap();assert_eq!(s.paste_activities(&clip,"ROOT",&[sam_commands::RenumberRow{original:"A".into(),proposed:"B".into()}],&Default::default()).unwrap_err(),resource_local_review::REVIEW_REQUIRED);assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);
}
#[test]
fn reviewed_edit_exact_reopen_and_other_fields_keep_existing_routes(){
 let tmp=test_temp::TempDir::new();let mut db=sam_storage::Workspace::create(&tmp.path().join("local.db")).unwrap();let mut s=setup();s.save(&mut db).unwrap();let mut next=stage(&s,vec![json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"0008.00","remaining_units_hours":"4.000"})],true).unwrap();let expected=serde_json::to_vec(next.state()).unwrap();next.save(&mut db).unwrap();assert_eq!(serde_json::to_vec(Session::open(&db,"LOCAL").unwrap().state()).unwrap(),expected);
 // Name-only activity metadata does not change this bundle's resource-owned data.
 next.allow_direct_family_editing();// Setup: activity names now stage through the reviewed activity route.
 next.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Metadata","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
 assert_eq!(next.execute(serde_json::from_value(json!({"command":"edit_resource","id":"N","name":"After review","resource_type":"nonlabor"})).unwrap()).unwrap_err(),resource_local_review::REVIEW_REQUIRED);
}
#[test]
fn documented_storage_and_arithmetic_limits_are_distinct(){
 let s=setup();let id="R".repeat(40);let name="n".repeat(256);
 let valid=stage(&s,vec![json!({"command":"add_resource","id":id,"name":name,"resource_type":"labor"})],false).unwrap();
 assert!(stage(&s,vec![json!({"command":"add_resource","id":"R".repeat(256),"name":"N","resource_type":"labor"})],false).is_err());assert!(stage(&s,vec![json!({"command":"add_resource","id":"X","name":"n".repeat(257),"resource_type":"labor"})],false).is_err());
 let edit=|hours:String|json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":hours,"remaining_units_hours":"0"});
 assert!(stage(&valid,vec![edit(format!("{}7","0".repeat(127)))],true).is_ok());assert!(stage(&valid,vec![edit(format!("{}7","0".repeat(128)))],false).is_err());
 assert!(stage(&s,vec![edit("999999999999999999".into())],true).is_ok());assert!(stage(&s,vec![edit("1000000000000000000".into())],true).is_err());
 assert!(stage(&s,vec![edit("0.999999999".into())],true).is_ok());assert!(stage(&s,vec![edit("0.0000000001".into())],false).is_ok());assert!(stage(&s,vec![edit("0.0000000001".into())],true).is_err());
}

#[test]
fn unreviewed_assignment_schedule_and_group_refuse_before_staging(){
 let mut s=setup();let before=serde_json::to_vec(s.state()).unwrap();
 assert_eq!(s.schedule_in_workspace(None,None).unwrap_err(),resource_local_review::REVIEW_REQUIRED);assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);
 let mut t=Session::new(new_document("EMPTY","Unassigned Task","2027-01-04 08:00").unwrap()).unwrap();let other=serde_json::to_vec(t.state()).unwrap();
 // Since E3 the direct Group Schedule names the reviewed Group Schedule for any member with hours.
 assert_eq!(sam_commands::project_group::schedule(&mut[&mut s,&mut t],"LOCAL",None).unwrap_err(),sam_commands::project_group::GROUP_LEVELING_REVIEW_REQUIRED);assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);assert_eq!(serde_json::to_vec(t.state()).unwrap(),other);
 assert!(stage(&s,vec![],true).unwrap().state().calculation.is_some());
 t.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"T","name":"T","wbs":"ROOT","duration_hours":4})).unwrap()).unwrap();t.schedule_in_workspace(None,None).unwrap();
}

#[test]
fn existing_reviewed_duration_gateways_keep_local_but_not_rd_authority(){
 let fixed=stage(&setup(),vec![json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"20","remaining_units_hours":"20"}),json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"L","units_per_hour":"2.5"}),json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"})],false).unwrap();
 let mut lan=Session::from_persisted_state(fixed.state().clone(),1).unwrap();
 sam_commands::lan::stage_duration(&mut lan,"A",serde_json::from_value(json!(4)).unwrap()).unwrap();
 assert_eq!(lan.document().input.activities[0].resources[0]["planned_units_hours"],"10");
 assert_eq!(lan.execute(serde_json::from_value(json!({"command":"edit_resource","id":"N","name":"Raw","resource_type":"nonlabor"})).unwrap()).unwrap_err(),resource_local_review::REVIEW_REQUIRED);
 let request=serde_json::from_value(json!({"expected_revision":fixed.revision(),"changes":[{"command":"save_rule","replace":false,"rule":{"id":"SHORT","name":"Shorten","match_mode":"all","conditions":[{"field":"original_duration_hours","operator":"at_least","value":"8"}],"then":[{"field":"original_duration_hours","operator":"set","value":"4"}],"else":[]}},{"command":"apply_rule","id":"SHORT"}]})).unwrap();
 let (changed,_)=sam_commands::global_change::stage(sam_commands::lan::ProjectRevision{revision:fixed.revision(),state:fixed.state().clone()},&request).unwrap();
 assert_eq!(changed.document().input.activities[0].resources[0]["planned_units_hours"],"10");
 let id=fixed.document().input.calendar.id.clone();let mut rd=stage(&fixed,vec![json!({"command":"assign_resource_calendar","resource_id":"L","calendar_id":id}),json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"})],false).unwrap();
 let before=serde_json::to_vec(rd.state()).unwrap();let error=sam_commands::lan::stage_duration(&mut rd,"A",serde_json::from_value(json!(4)).unwrap()).unwrap_err();assert!(error.contains("Resource Dependent"),"{error}");assert_eq!(serde_json::to_vec(rd.state()).unwrap(),before);
}


#[test]
fn pricing_batch_previews_every_field_and_refuses_stale_or_invalid_state() {
    let mut s = setup();
    let changes: Vec<resource_network::Change> = serde_json::from_value(json!([
        {"command":"set_assignment_pricing","activity_id":"A","resource_id":"L","price_type":2,
         "override_price_per_hour":{"currency":"USD","amount":"17.125"}},
        {"command":"set_overtime_factor","activity_id":"A","resource_id":"L","factor":"1.5"}
    ])).unwrap();
    let before = s.state().clone();
    let mut invalid = changes.clone();
    invalid.push(resource_network::Change::SetOvertimeFactor {
        activity_id: Some("A".into()), resource_id: "L".into(), factor: Some("bad".into()),
    });
    assert!(s.review_resource_changes(invalid).is_err());
    assert_eq!(serde_json::to_value(&before).unwrap(), serde_json::to_value(s.state()).unwrap());
    let sam_commands::ReviewRoute::Review(preview) = s.review_resource_changes(changes.clone()).unwrap() else { panic!() };
    let sam_commands::ReviewRoute::Review(stale) = s.review_resource_changes(changes).unwrap() else { panic!() };
    assert_eq!(serde_json::to_value(&before).unwrap(), serde_json::to_value(s.state()).unwrap());
    s.apply_review_preview(preview).unwrap();
    let row = &s.document().input.activities[0].resources[0];
    assert_eq!(row["pricing"]["override_price_per_hour"]["amount"], "17.125");
    assert_eq!(row["overtime_factor"], "1.5");
    let after = serde_json::to_value(s.state()).unwrap();
    assert!(s.apply_review_preview(stale).is_err());
    assert_eq!(serde_json::to_value(s.state()).unwrap(), after);
    assert!(s.undo());
    assert_eq!(serde_json::to_value(s.state()).unwrap(), serde_json::to_value(before).unwrap());
}
