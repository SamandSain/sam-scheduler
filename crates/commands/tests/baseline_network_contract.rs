use sam_commands::{Session,new_document,baseline_network as network,lan::ProjectRevision};
use sam_domain::baselines::{Baseline,BaselineContent,BaselineKind};
use serde_json::{json,Value};
fn base()->ProjectRevision{let s=Session::new(new_document("BASE-DEV","Baseline","2036-03-03 08:00").unwrap()).unwrap();ProjectRevision{revision:1,state:s.state().clone()}}
fn preview(p:ProjectRevision,changes:Value)->Result<network::Preview,String>{let r=serde_json::from_value(json!({"expected_revision":p.revision,"changes":changes})).unwrap();network::preview(p,&r).map(|p|p.0)}
fn assign(slot:&str,selection:Value)->Value{json!({"command":"assign","slot":slot,"selection":selection})}
#[test]
fn capture_and_all_four_slots_bind_complete_frozen_state(){
 let before=base();let p=preview(before.clone(),json!([{"command":"capture","name":" Approved "},assign("project",json!({"source":"captured"})),assign("primary",json!({"source":"captured"})),assign("secondary",json!({"source":"captured"})),assign("tertiary",json!({"source":"captured"}))])).unwrap();
 let id=p.baseline_report.captured_id.unwrap();assert_eq!(p.project.state.baselines[&id].read(&id,"BASE-DEV").unwrap().name,"Approved");assert_eq!(p.project.state.baseline_assignments.len(),4);
 assert_eq!(serde_json::to_value(&before.state.document).unwrap(),serde_json::to_value(&p.project.state.document).unwrap());assert!(before.state.baselines.is_empty());
 let r=serde_json::from_value(json!({"expected_revision":1,"changes":[{"command":"capture","name":" Approved "}]})).unwrap();let(mut s,_)=network::stage(before.clone(),&r).unwrap();assert!(s.undo());assert_eq!(json!(s.state()),json!(before.state));assert!(s.redo());assert_eq!(s.state().baselines.len(),1);
}
#[test]
fn clear_references_then_remove_is_atomic_and_unreadable_is_export_only(){
 let mut p=preview(base(),json!([{"command":"capture","name":"One"},assign("primary",json!({"source":"captured"}))])).unwrap().project;
 let id=p.state.baselines.keys().next().unwrap().clone();p.revision=2;
 assert!(preview(p.clone(),json!([{"command":"remove","id":id}])).err().unwrap().contains("Clear every"));
 let done=preview(p.clone(),json!([assign("primary",json!({"source":"current"})),{"command":"remove","id":id}])).unwrap();assert!(done.project.state.baselines.is_empty());assert!(done.project.state.baseline_assignments.is_empty());
 p.state.baselines.get_mut(&id).unwrap().snapshot_json="unreadable original bytes".into();assert!(preview(p,json!([assign("secondary",json!({"source":"snapshot","id":id}))])).is_err());
}
#[test]
fn stale_missing_references_late_failure_and_shape_errors_write_nothing(){
 let p=base();let mut r:network::Request=serde_json::from_value(json!({"expected_revision":0,"changes":[assign("primary",json!({"source":"current"}))]})).unwrap();assert!(network::preview(p.clone(),&r).err().unwrap().contains("Revision conflict"));
 r.expected_revision=1;assert!(preview(p.clone(),json!([{"command":"capture","name":"One"},assign("primary",json!({"source":"snapshot","id":"missing"}))])).is_err());assert!(p.state.baselines.is_empty());
 assert!(preview(p.clone(),json!([assign("primary",json!({"source":"captured"}))])).is_err());
 assert!(preview(p,json!([assign("primary",json!({"source":"current"})),{"command":"capture","name":"Late"}])).is_err());
 assert!(serde_json::from_value::<network::Request>(json!({"expected_revision":1,"changes":[],"schedule":true})).is_err());
}
#[test]
fn exact_batch_and_name_boundaries_and_noops(){
 let p=base();assert!(preview(p.clone(),json!([])).err().unwrap().contains("1..32"));
 let c=assign("project",json!({"source":"current"}));assert_eq!(json!(preview(p.clone(),json!(vec![c.clone();32])).unwrap().project.state),json!(p.state));assert!(preview(p.clone(),json!(vec![c;33])).err().unwrap().contains("1..32"));
 assert!(preview(p.clone(),json!([{"command":"capture","name":"x".repeat(256)}])).is_ok());assert!(preview(p,json!([{"command":"capture","name":"x".repeat(257)}])).is_err());
}
#[test]
fn approval_binds_request_report_and_state(){
 let p=base();let a=preview(p.clone(),json!([assign("project",json!({"source":"current"}))])).unwrap();let b=preview(p,json!([assign("primary",json!({"source":"current"}))])).unwrap();assert_eq!(json!(a.project.state),json!(b.project.state));assert_ne!(a.preview_sha256,b.preview_sha256);
 let r=serde_json::from_value(json!({"expected_revision":1,"changes":[assign("project",json!({"source":"current"}))]})).unwrap();
 let mut altered=a.baseline_report;altered.slots.insert(sam_domain::baselines::BaselineSlot::Project,Some("forged".into()));
 assert_ne!(a.preview_sha256,network::identity(&r,&a.project.state,&altered).unwrap());
}
fn capsule(doc:&sam_domain::workspace::ProjectDocument,label:String)->Baseline{Baseline::capture(&BaselineContent{kind:BaselineKind::Snapshot,name:label,source_revision:1,document:doc.clone(),calculation:None,leveled:None}).unwrap()}
fn boundary(id:&str,extra:usize)->ProjectRevision{
 let s=Session::new(new_document(id,"Boundary","2036-03-03 08:00").unwrap()).unwrap();let mut state=s.state().clone();let doc=state.document.clone();let edge=capsule(&doc,"Edge".into());
 let entry=serde_json::to_vec(&std::collections::BTreeMap::from([(edge.id(),edge)])).unwrap().len()-1;
 let target=sam_commands::MAX_FILE_BYTES as usize-entry+extra;let first=capsule(&doc,"Fixture0".into());state.baselines.insert(first.id(),first);let mut size=serde_json::to_vec(&state).unwrap().len();
 for i in 1..100000 {let b=capsule(&doc,format!("Fixture{i}"));let delta=serde_json::to_vec(&std::collections::BTreeMap::from([(b.id(),b.clone())])).unwrap().len()-2+usize::from(!state.baselines.is_empty());if size+delta>target{break;}size+=delta;state.baselines.insert(b.id(),b);}
 let keys:Vec<_>=state.baselines.keys().take(32).cloned().collect();let mut remain=target-size;
 for k in keys {if remain==0{break;}let old=state.baselines.remove(&k).unwrap();let mut content=old.read(&k,id).unwrap();let add=(256-content.name.len()).min(remain);content.name.push_str(&"x".repeat(add));let b=Baseline::capture(&content).unwrap();state.baselines.insert(b.id(),b);remain-=add;}
 assert_eq!(remain,0);assert_eq!(serde_json::to_vec(&state).unwrap().len(),target);ProjectRevision{revision:1,state}
}
#[test]
fn exact_payload_limit_and_first_invalid_generate_replayable_fixtures(){
 for(id,extra,valid)in[("CAPA",0,true),("CAPB",1,false)]{
  let p=boundary(id,extra);if let Ok(dir)=std::env::var("SAM_BASELINE_BOUNDARY_FIXTURES"){let dir=std::path::Path::new(&dir);std::fs::create_dir_all(dir).unwrap();let file=dir.join(format!("{id}.json"));assert!(!file.exists());std::fs::write(file,serde_json::to_vec(&p.state).unwrap()).unwrap();}
  let r=preview(p,json!([{"command":"capture","name":"Edge"}]));if valid{let p=r.unwrap();assert_eq!(serde_json::to_vec(&p.project.state).unwrap().len(),sam_commands::MAX_FILE_BYTES as usize);}else{assert!(r.err().unwrap().contains("16 MiB"));}
 }
}
