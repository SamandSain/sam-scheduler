#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session,new_document,controls_network as controls};
use sam_domain::baselines::BaselineSlot;
use serde_json::{json,Value};
fn command(s:&mut Session,v:Value){reviewed_seed::run(s, v);}
fn task(s:&mut Session,id:&str,previous:bool,h:u32,wbs:&str){command(s,json!({"command":"upsert_activity","previous_id":previous.then_some(id),"id":id,"name":id,"wbs":wbs,"duration_hours":h}));}
fn issue()->Value{json!({"id":"I-1","title":"Access é 漢字","description":"First\nSecond","status":"open","owner_resource_id":"L","priority":"high","activity_ids":["A"]})}
fn stage(s:&Session,changes:Value,slot:&str)->Result<Session,String>{controls::stage(sam_commands::lan::ProjectRevision{revision:s.revision(),state:s.state().clone()},&serde_json::from_value(json!({"expected_revision":s.revision(),"comparison_slot":slot,"changes":changes})).unwrap())}
#[test]
fn issue_links_status_priority_atomic_refusals_and_hash_binding(){
 let temp=test_temp::TempDir::new();let mut w=sam_storage::Workspace::create(&temp.path().join("issues.db")).unwrap();let mut s=Session::new(new_document("CONTROL","Controls","2025-01-06 08:00").unwrap()).unwrap();
 task(&mut s,"A",false,8,"ROOT");command(&mut s,json!({"command":"add_resource","id":"L","name":"Owner","resource_type":"labor"}));s.save(&mut w).unwrap();
 let mut staged=stage(&s,json!([{"command":"save_issue","issue":issue(),"replace":false}]),"primary").unwrap();let preview=controls::preview(&staged,BaselineSlot::Primary).unwrap();assert!(s.document().project_issues.is_empty());assert_eq!(preview.controls_report["issues"][0]["owner_resource_id"],"L");
 assert_ne!(preview.preview_sha256,controls::preview(&staged,BaselineSlot::Secondary).unwrap().preview_sha256);
 let before=json!(staged.state());
 assert!(staged.execute(serde_json::from_value(json!({"command":"delete_resource","id":"L"})).unwrap()).is_err());assert_eq!(json!(staged.state()),before);
 for mut bad in [issue(),issue(),issue()] {bad["activity_ids"]=json!(["MISSING"]);assert!(stage(&s,json!([{"command":"save_issue","issue":bad,"replace":false}]),"primary").is_err());assert_eq!(json!(s.state()),json!(Session::open(&w,"CONTROL").unwrap().state()));}
 staged.save(&mut w).unwrap();assert_eq!(controls::report(&staged,BaselineSlot::Primary).unwrap(),preview.controls_report);
 let mut edited=issue();edited["status"]=json!("on_hold");edited["priority"]=json!("low");edited["activity_ids"]=json!([]);edited["owner_resource_id"]=Value::Null;
 let mut next=stage(&staged,json!([{"command":"save_issue","issue":edited,"replace":true}]),"primary").unwrap();next.save(&mut w).unwrap();assert_eq!(controls::report(&Session::open(&w,"CONTROL").unwrap(),BaselineSlot::Primary).unwrap()["issues"][0]["status"],"on_hold");
 let before=json!(next.state());assert!(stage(&next,json!([{"command":"remove_issue","id":"I-1"},{"command":"remove_issue","id":"unknown"}]),"primary").is_err());assert_eq!(json!(next.state()),before);
 let mut removed=stage(&next,json!([{"command":"remove_issue","id":"I-1"}]),"primary").unwrap();removed.save(&mut w).unwrap();assert!(Session::open(&w,"CONTROL").unwrap().document().project_issues.is_empty());
}
#[test]
fn paired_wbs_dates_duration_units_costs_frozen_and_live_selection(){
 let temp=test_temp::TempDir::new();let mut w=sam_storage::Workspace::create(&temp.path().join("baseline.db")).unwrap();let mut s=Session::new(new_document("PAIRS","Pairs","2025-01-06 08:00").unwrap()).unwrap();
 command(&mut s,json!({"command":"add_wbs","id":"CHILD","name":"Child","parent":"ROOT"}));task(&mut s,"A",false,8,"CHILD");task(&mut s,"B",false,4,"ROOT");
 command(&mut s,json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}));command(&mut s,json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2.5"}}));command(&mut s,json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"}));
 s.schedule().unwrap();s.save(&mut w).unwrap();let id=s.capture_baseline("Frozen").unwrap();s.assign_baseline(BaselineSlot::Primary,Some(&id)).unwrap();s.save(&mut w).unwrap();let capsule=s.state().baselines[&id].clone();
 task(&mut s,"A",true,10,"CHILD");command(&mut s,json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12","remaining_units_hours":"12"}));s.schedule().unwrap();s.save(&mut w).unwrap();
 let report=controls::report(&s,BaselineSlot::Primary).unwrap();let root=report["baseline"]["wbs"].as_array().unwrap().iter().find(|r|r["wbs_id"]=="ROOT"&&r["scope"]=="subtree").unwrap();assert_eq!(root["values"]["baseline"]["planned_duration_sum_minutes"],720);assert_eq!(root["values"]["current"]["planned_duration_sum_minutes"],840);assert_eq!(root["values"]["current_minus_baseline"]["labor_hours_planned"],"4");assert_eq!(root["values"]["current_minus_baseline"]["planned_cost"],json!({"currency":"CAD","amount":"10"}));assert_eq!(root["values"]["current_minus_baseline"]["remaining_finish_elapsed_minutes"],1020);
 let live=controls::report(&s,BaselineSlot::Secondary).unwrap();assert!(live["baseline"]["comparison"]["baseline_id"].is_null());assert_eq!(s.state().baselines[&id],capsule);assert_eq!(report,controls::report(&Session::open(&w,"PAIRS").unwrap(),BaselineSlot::Primary).unwrap());
}
#[test]
fn unknown_issue_records_source_and_strict_request_refuse_without_mutation(){
 let mut doc=new_document("OPAQUE","Opaque","2025-01-06 08:00").unwrap();doc.project_issues.push(json!({"kind":"future_issue","payload":"keep"}));let s=Session::new(doc).unwrap();let before=json!(s.state());assert!(stage(&s,json!([{"command":"remove_issue","id":"I-1"}]),"primary").is_err());assert_eq!(json!(s.state()),before);
 assert!(serde_json::from_value::<controls::Request>(json!({"expected_revision":0,"comparison_slot":"invalid","changes":[]})).is_err());assert!(serde_json::from_value::<controls::Request>(json!({"expected_revision":0,"comparison_slot":"primary","changes":[],"future":true})).is_err());
}


#[test]
fn a_request_without_a_comparison_slot_defaults_to_the_project_baseline() {
    let request: controls::Request = serde_json::from_value(json!({"expected_revision":1,"changes":[{"command":"remove_issue","id":"X"}]})).unwrap();
    assert_eq!(request.comparison_slot, sam_domain::baselines::BaselineSlot::Project);
    assert!(serde_json::from_value::<controls::Request>(json!({"expected_revision":1,"comparison_slot":"invalid","changes":[]})).is_err());
}
