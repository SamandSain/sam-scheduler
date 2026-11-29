mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session,new_document,project_group as group,project_creation,resource_network,lan::ProjectRevision};
use serde_json::json;
fn session(id:&str,rd:bool)->Session {
 let s=Session::new(new_document(id,id,"2036-03-03 08:00").unwrap()).unwrap();
 let mut changes=vec![json!({"command":"upsert_activity_precise","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":2})];
 if rd {changes.extend([
  json!({"command":"add_resource","id":"R","name":"R","resource_type":"labor"}),
  json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
  json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"2","remaining_units_hours":"2"}),
  json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"}),
  json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"})]);}
 resource_network::stage(ProjectRevision{revision:0,state:s.state().clone()},&serde_json::from_value(json!({"expected_revision":0,"changes":changes,"schedule":false})).unwrap()).unwrap()
}
#[test]
fn resource_group_refuses_before_cache_dirty_or_history_changes() {
 for flags in [[true,true],[true,false],[false,true]] {
  let mut a=session("A",flags[0]);let mut b=session("B",flags[1]);
  let before=json!([a.state(),b.state()]);let dirty=[a.dirty(),b.dirty()];
  assert_eq!(group::schedule(&mut [&mut a,&mut b],"A",Some("2036-03-04 08:00")).unwrap_err(),group::GROUP_LEVELING_REVIEW_REQUIRED);
  assert_eq!(json!([a.state(),b.state()]),before);assert_eq!([a.dirty(),b.dirty()],dirty);
  let temp=test_temp::TempDir::new();let mut db=sam_storage::Workspace::create(&temp.path().join("groups.db")).unwrap();
  for s in [&mut a,&mut b] { let preview=project_creation::preview(&db,s).unwrap();project_creation::commit(&mut db,s,&preview.preview_sha256).unwrap(); }
  let heads=json!([db.load("A").unwrap().state,db.load("B").unwrap().state]);
  let req=group::Request{projects:vec![group::ExpectedProject{id:"A".into(),revision:1},group::ExpectedProject{id:"B".into(),revision:1}],options_from:"A".into(),data_date:None};
  assert_eq!(group::schedule_saved(&mut db,req).err().unwrap(),group::GROUP_LEVELING_REVIEW_REQUIRED);
  assert_eq!(db.history("A").unwrap(),vec![1]);assert_eq!(db.history("B").unwrap(),vec![1]);assert_eq!(json!([db.load("A").unwrap().state,db.load("B").unwrap().state]),heads);
  assert!(group::preview_saved_options(&db,group::OptionsRequest{projects:vec![group::ExpectedProject{id:"A".into(),revision:1},group::ExpectedProject{id:"B".into(),revision:1}],options_from:"A".into()},group::SavedOptions::Default).is_ok());
  assert_eq!(db.history("A").unwrap(),vec![1]);assert_eq!(db.history("B").unwrap(),vec![1]);
 }
}
#[test]
fn resource_group_task_only_preserves_normal_calculation() {
 let mut a=session("A",false);let mut b=session("B",false);group::schedule(&mut [&mut a,&mut b],"A",None).unwrap();
 for s in [a,b] {assert!(s.state().calculation.is_some());assert_eq!(s.state().calculation.as_ref().unwrap().activities[0].values["remain_drtn_hr_cnt"],"2");}
}
