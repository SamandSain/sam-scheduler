#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document, multiple_float_paths as paths};
use serde_json::json;

fn fixture(joined: bool, tied: bool) -> Session {
    let mut s=Session::new(new_document("PATHS","Paths","2036-03-03 08:00").unwrap()).unwrap();
    for (id,h) in [("ROOT",8),("LONG",16),("SHORT",if tied {16} else {8}),("END",8)] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    for (p,q) in [("ROOT","LONG"),("ROOT","SHORT"),("LONG","END")] {
        reviewed_seed::run(&mut s, json!({"command":"link","predecessor":p,"successor":q}));
    }
    if joined {reviewed_seed::run(&mut s, json!({"command":"link","predecessor":"SHORT","successor":"END"}));}
    let mut d=s.document().clone();d.settings.calculation_rules=Some("source_22_12".into());
    let mut s=Session::new(d).unwrap();s.schedule().unwrap();
    Session::from_persisted_state(s.state().clone(),42).unwrap()
}
fn request(s:&Session,end:Option<&str>,count:u32)->paths::Request {
    let c=paths::context(s).unwrap();paths::Request{expected_revision:c.revision,state_sha256:c.state_sha256,
        method:"free_float".into(),path_count:count,endpoint:end.map(str::to_owned)}
}
fn cells(r:&paths::Report)->Vec<(String,Option<u32>,Option<usize>)>{r.rows.iter().map(|v|(v.key.activity.clone(),v.path,v.order)).collect()}

#[test]
fn rank_endpoint_count_and_read_only_state() {
    let s=fixture(true,false);let before=serde_json::to_vec(s.state()).unwrap();
    let r=paths::report(&s,&request(&s,None,2)).unwrap();
    assert_eq!(cells(&r),vec![("END".into(),Some(1),Some(3)),("LONG".into(),Some(1),Some(2)),("ROOT".into(),Some(1),Some(1)),("SHORT".into(),Some(2),Some(1))]);
    let one=paths::report(&s,&request(&s,Some("END"),1)).unwrap();assert_eq!(one.returned_count,1);assert_eq!(one.rows[3].path,None);
    let branch=paths::report(&s,&request(&s,Some("SHORT"),u32::MAX)).unwrap();assert_eq!(branch.returned_count,1);
    assert_eq!(branch.primary_endpoint.unwrap().activity,"SHORT");assert_eq!(branch.rows[0].path,None);assert_eq!(branch.rows[3].order,Some(2));
    let all=paths::report(&s,&request(&s,None,u32::MAX)).unwrap();assert_eq!(all.returned_count,2);
    assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);
    assert!(paths::report(&s,&request(&s,Some("MISSING"),1)).unwrap_err().contains("Unknown float path endpoint"));
    let separate=fixture(false,false);assert_eq!(paths::report(&separate,&request(&separate,None,2)).unwrap().returned_count,2);
}

#[test]
fn old_requests_never_alias_after_rename_delete_readd_or_revision_change() {
    let mut undone=fixture(true,false);let old_undo=request(&undone,Some("END"),2);
    reviewed_seed::run(&mut undone, json!({"command":"upsert_activity","previous_id":"END","id":"END","name":"Changed","wbs":"ROOT","duration_hours":8}));
    assert!(paths::context(&undone).is_err());assert!(undone.undo());
    assert!(paths::report(&undone,&old_undo).is_ok());
    let saved_undo=Session::from_persisted_state(undone.state().clone(),43).unwrap();
    assert!(paths::report(&saved_undo,&old_undo).unwrap_err().contains("stale"));
    let mut s=fixture(true,false);let old=request(&s,Some("SHORT"),2);
    reviewed_seed::run(&mut s, json!({"command":"delete_activity","id":"SHORT"}));
    assert!(paths::context(&s).is_err());
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"SHORT","name":"SHORT","wbs":"ROOT","duration_hours":8}));
    assert!(paths::report(&s,&old).is_err());s.schedule().unwrap();
    let reopened=Session::from_persisted_state(s.state().clone(),43).unwrap();assert!(paths::report(&reopened,&old).unwrap_err().contains("stale"));
    let s=fixture(true,false);let identical=Session::from_persisted_state(s.state().clone(),43).unwrap();
    assert!(paths::report(&identical,&old).unwrap_err().contains("stale"));
    let mut s=fixture(true,false);reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":"SHORT","id":"RENAMED","name":"Renamed","wbs":"ROOT","duration_hours":8}));s.schedule().unwrap();
    let s=Session::from_persisted_state(s.state().clone(),44).unwrap();assert!(paths::report(&s,&old).unwrap_err().contains("stale"));
    assert_eq!(paths::report(&s,&request(&s,Some("RENAMED"),1)).unwrap().primary_endpoint.unwrap().activity,"RENAMED");
}

#[test]
fn ties_and_unqualified_profiles_refuse_without_id_based_tie_breaks() {
    let tied=fixture(true,true);assert!(paths::report(&tied,&request(&tied,None,2)).unwrap_err().contains("tied"));
    // A selected branch has only one eligible path, so unrelated ranking ties do not matter.
    assert_eq!(paths::report(&tied,&request(&tied,Some("SHORT"),2)).unwrap().returned_count,1);
    let mut s=fixture(true,false);reviewed_seed::run(&mut s, json!({"command":"set_relationship_lag","predecessor":"ROOT","successor":"SHORT","lag_hours":1}));s.schedule().unwrap();
    let s=Session::from_persisted_state(s.state().clone(),43).unwrap();assert!(paths::report(&s,&request(&s,None,2)).unwrap_err().contains("zero-lag"));
}

#[test]
fn invalid_request_bounds_and_corrupt_or_missing_calculation_refuse() {
    let s=fixture(true,false);assert!(paths::report(&s,&request(&s,None,0)).unwrap_err().contains("1..4294967295"));
    let mut r=request(&s,None,2);r.method="total_float".into();assert!(paths::report(&s,&r).unwrap_err().contains("same float path method and end activity")); // r19-cli plain words
    let mut value=serde_json::to_value(request(&s,None,2)).unwrap();value["path_count"]=serde_json::json!(4294967296u64);
    assert!(serde_json::from_value::<paths::Request>(value).is_err());
    let mut state=s.state().clone();state.calculation.as_mut().unwrap().activities[0].values.insert("free_float_hr_cnt".into(),"999".into());
    if let Ok(tampered)=Session::from_persisted_state(state,42) {assert!(paths::report(&tampered,&request(&tampered,None,2)).is_err());}
    let mut state=s.state().clone();state.calculation=None;let empty=Session::from_persisted_state(state,42).unwrap();assert!(paths::report(&empty,&request(&empty,None,2)).unwrap_err().contains("Schedule"));
}

#[test]
fn saved_total_float_report_projects_exact_ranks_and_checks_the_saved_limit() {
    let fixture = fixture(true, true);
    let mut doc = fixture.document().clone();
    doc.settings.multiple_float_paths = true;
    doc.settings.float_paths = Some(sam_domain::schedule::FloatPathSettings {
        method: "total_float".into(), limit_paths: true, max_paths: 2, endpoint: Some("END".into()),
    });
    let mut scheduled = Session::new(doc).unwrap();
    scheduled.schedule().unwrap();
    let reopened = Session::from_persisted_state(scheduled.state().clone(), 43).unwrap();
    let mut request = request(&reopened, Some("END"), 2);
    request.method = "total_float".into();
    let before = serde_json::to_vec(reopened.state()).unwrap();
    let report = paths::report(&reopened, &request).unwrap();
    assert_eq!(report.kind, "sam_saved_float_path_report_v1");
    assert_eq!(report.primary_endpoint.unwrap().activity, "END");
    assert_eq!(report.returned_count, 2);
    request.path_count = 1;
    assert_eq!(paths::report(&reopened, &request).unwrap().returned_count, 1);
    request.path_count = 3;
    assert!(paths::report(&reopened, &request).unwrap_err().contains("saved limit"));
    assert_eq!(serde_json::to_vec(reopened.state()).unwrap(), before);
}
