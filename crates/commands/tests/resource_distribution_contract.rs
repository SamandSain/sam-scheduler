#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session,new_document};
use serde_json::{Value,json};
fn staged(s:&Session,v:Value)->Result<Session,String>{
 let request=serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[v]})).unwrap();
 sam_commands::resource_network::stage_distribution(sam_commands::lan::ProjectRevision{revision:s.revision(),state:s.state().clone()},&request)
}
fn apply(s:&mut Session,v:Value){
    let requires=v["command"]=="edit_resource_distribution" || v["command"]=="edit_resource_details";
    if requires {
        *s=staged(s,v).unwrap();s.allow_direct_family_editing();
    } else {reviewed_seed::run(s,v);}
}
fn edit(e:Value)->Value{json!({"command":"edit_resource_distribution","edit":e})}
fn curve(weights:Vec<u32>,replace:bool)->Value{json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":"RISE","name":"Étage","weights":weights},"replace":replace}})}
fn set_curve(replace:bool)->Value{edit(json!({"operation":"set_curve","activity_id":"A","resource_id":"R","curve_id":"RISE","replace":replace}))}
fn clear()->Value{edit(json!({"operation":"clear","activity_id":"A","resource_id":"R"}))}
fn setup()->Session{
    let mut s=Session::new(new_document("DIST-DEV","Distribution","2030-01-07 08:00").unwrap()).unwrap();
    for v in [json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"}),curve((0..21).collect(),false)]{apply(&mut s,v);}s
}
fn report(s:&Session)->Value{serde_json::to_value(sam_commands::resource_distribution::report(s.document()).unwrap()).unwrap()}
fn buckets()->Value{let p=["0","1","2","0","1","1","1","2"];let r=["2","1","0","0","2","1","0","2"];json!([8,9,10,11,13,14,15,16].iter().enumerate().map(|(j,h)|json!({"start":format!("2030-01-07 {h:02}:00"),"finish":format!("2030-01-07 {:02}:00",h+1),"planned_units_hours":p[j],"remaining_units_hours":r[j]})).collect::<Vec<_>>())}
fn manual(b:Value,replace:bool)->Value{edit(json!({"operation":"set_manual","activity_id":"A","resource_id":"R","buckets":b,"replace":replace}))}
#[test]
fn exact_curve_integral_conserves_units_and_undo_restores_calculation(){
    let mut s=setup();s.schedule().unwrap();let before=json!(s.state());assert!(s.state().calculation.is_some());apply(&mut s,set_curve(false));let after=json!(s.state());assert!(s.state().calculation.is_none());
    let r=report(&s);let a=&r["assignments"][0];assert_eq!(a["planned_units_hours"],"8");
    // shares changed; what stays is that the 8 hours are conserved exactly over the 8 working hours.
    let frac=|v:&Value|{let t=v.as_str().unwrap();let (n,d)=t.split_once('/').unwrap_or((t,"1"));(n.parse::<i128>().unwrap(),d.parse::<i128>().unwrap())};
    let (mut num,mut den)=(0i128,1i128);
    for i in 0..8{let (n,d)=frac(&a["intervals"][i]["planned_units_hours"]);num=num*d+n*den;den*=d;assert_eq!(a["intervals"][i]["planned_units_hours"],a["intervals"][i]["remaining_units_hours"]);}
    assert_eq!(num,8*den,"the spread sums to the 8 planned hours");
    assert_eq!(a["intervals"][4]["start"],"2030-01-07 13:00");assert_eq!(json!(s.state()),after);
    assert!(s.undo());assert_eq!(json!(s.state()),before);assert!(s.redo());assert_eq!(json!(s.state()),after);
    let reopened=Session::from_persisted_state(s.state().clone(),3).unwrap();assert_eq!(report(&reopened),r);
}
#[test]
fn manual_complete_hour_grid_and_both_totals_are_mandatory(){
    let mut s=setup();apply(&mut s,set_curve(false));let before=json!(s.state());assert!(staged(&s,manual(buckets(),true)).is_err());assert_eq!(json!(s.state()),before);
    apply(&mut s,clear());apply(&mut s,manual(buckets(),false));let r=report(&s);assert_eq!(r["assignments"][0]["mode"],"manual");assert_eq!(r["assignments"][0]["intervals"][0]["planned_units_hours"],"0");assert_eq!(r["assignments"][0]["intervals"][0]["remaining_units_hours"],"2");
    for kind in 0..3{let mut b=buckets();if kind==0{b[0]["planned_units_hours"]=json!("1");}else if kind==1{b.as_array_mut().unwrap().remove(0);}else{b[4]["start"]=json!("2030-01-07 12:00");}let before=json!(s.state());assert!(staged(&s,manual(b,true)).is_err());assert_eq!(json!(s.state()),before);}
}
#[test]
fn snapshots_outlive_master_edits_and_deletion_without_respreader(){
    let mut s=setup();apply(&mut s,set_curve(false));let original=report(&s)["assignments"].clone();apply(&mut s,curve(vec![1;21],true));assert_eq!(report(&s)["assignments"],original);
    apply(&mut s,json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"curve:RISE"}}));assert_eq!(report(&s)["assignments"],original);
    let before=json!(s.state());assert!(staged(&s,set_curve(true)).is_err());assert_eq!(json!(s.state()),before);
}
#[test]
fn basis_edits_ordinary_calculation_and_assignment_replacement_refuse_atomically(){
    // Since B17 CURVES-3 only a manual hour-by-hour plan stays pinned (a curve is a live shape, as in the standard behaviour).
    let mut s=setup();apply(&mut s,manual(buckets(),false));let before=json!(s.state());assert!(s.schedule().is_err());assert_eq!(json!(s.state()),before);
    assert!(sam_commands::resource_usage(s.document()).unwrap_err().contains("planning-only"));
    for v in [json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"9","remaining_units_hours":"9"}),json!({"command":"edit_resource","id":"R","name":"Changed","resource_type":"labor"}),json!({"command":"delete_resource","id":"R"})]{assert!(s.execute(serde_json::from_value(v).unwrap()).is_err());assert_eq!(json!(s.state()),before);}
    let regular=sam_commands::resource_network::preview(&s).unwrap();let bound=sam_commands::resource_network::preview_distribution(&s).unwrap();assert_ne!(regular.preview_sha256,bound.preview_sha256);
    apply(&mut s,clear());s.schedule().unwrap();assert!(s.state().calculation.is_some());
}
#[test]
fn strict_shape_opaque_catalog_and_late_batch_failures_preserve_state(){
    let s=setup();for weights in [vec![0;21],vec![1;20],vec![1_000_001;21]]{let before=json!(s.state());assert!(staged(&s,curve(weights,true)).is_err());assert_eq!(json!(s.state()),before);}
    let current=sam_commands::lan::ProjectRevision{revision:1,state:s.state().clone()};let request=serde_json::from_value(json!({"expected_revision":1,"schedule":false,"changes":[set_curve(false),{"command":"delete_resource","id":"missing"}]})).unwrap();assert!(sam_commands::resource_network::stage_distribution(current.clone(),&request).is_err());assert_eq!(json!(current.state),json!(s.state()));
    let mut doc=s.document().clone();doc.resource_details.push(json!({"kind":"future_curve_v3","bytes":"retain"}));let reopened=Session::new(doc.clone()).unwrap();assert_eq!(json!(reopened.document()),json!(doc));assert!(sam_commands::resource_distribution::report(&doc).is_err());
    assert!(serde_json::from_value::<sam_domain::resource_distribution::Edit>(json!({"operation":"set_curve","activity_id":"A","resource_id":"R","curve_id":"RISE","replace":false,"respread":true})).is_err());
}

#[test]
fn ordinary_commands_and_resource_staging_refuse_plan_and_template_edits() {
    let mut s=setup();
    for v in [set_curve(false),manual(buckets(),false),clear(),curve(vec![1;21],true),json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"curve:RISE"}})] {
        let before=json!(s.state());
        assert!(s.execute(serde_json::from_value(v.clone()).unwrap()).unwrap_err().contains("distribution workflow"));
        assert_eq!(json!(s.state()),before);
        let request=serde_json::from_value(json!({"expected_revision":1,"changes":[{"command":"edit_resource","id":"R","name":"Earlier staged edit","resource_type":"labor"},v]})).unwrap();
        let result=sam_commands::resource_network::stage(sam_commands::lan::ProjectRevision{revision:1,state:s.state().clone()},&request);
        assert!(result.err().unwrap().contains("distribution workflow"));assert_eq!(json!(s.state()),before);
    }
}
#[test]
fn activity_and_wbs_renames_refuse_while_full_document_report_is_pinned() {
    // Since B17 CURVES-3 only a manual hour-by-hour plan stays pinned (a curve is a live shape, as in the standard behaviour).
    let mut s=setup();apply(&mut s,manual(buckets(),false));let before=report(&s);let state=json!(s.state());
    for v in [json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Renamed activity","wbs":"ROOT","duration_hours":8}),json!({"command":"edit_wbs","id":"ROOT","name":"Renamed WBS","parent":null})] {
        assert!(s.execute(serde_json::from_value(v.clone()).unwrap()).unwrap_err().contains("document metadata"));
        if v["command"]=="upsert_activity" {
            let mut v=v;v["command"]=json!("upsert_activity_precise");v["activity_type"]=Value::Null;
            assert!(staged(&s,v).err().unwrap().contains("document metadata"));
        } else {
            let request=serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[v]})).unwrap();
            assert!(sam_commands::wbs::stage(sam_commands::lan::ProjectRevision{revision:s.revision(),state:s.state().clone()},&request).err().unwrap().contains("document metadata"));
        }
        assert_eq!(report(&s),before);assert_eq!(json!(s.state()),state);
    }
    apply(&mut s,clear());
    apply(&mut s,json!({"command":"edit_wbs","id":"ROOT","name":"Renamed WBS","parent":null}));
}

#[test]
fn manual_array_maximum_is_the_reachable_84180_not_87840() {
    use sam_domain::resource_distribution::{AssignmentDistribution,MAX_MANUAL_BUCKETS};
    assert_eq!(MAX_MANUAL_BUCKETS,84_180);
    let bucket=json!({"start":"2030-01-07 08:00","finish":"2030-01-07 09:00","planned_units_hours":"1","remaining_units_hours":"1"});
    let plan=|n|serde_json::from_value::<AssignmentDistribution>(json!({"mode":"manual","basis_sha256":"a".repeat(64),"buckets":vec![bucket.clone();n]})).unwrap();
    plan(MAX_MANUAL_BUCKETS).validate().unwrap();
    assert!(plan(MAX_MANUAL_BUCKETS+1).validate().unwrap_err().contains("1..84180"));
}

#[test]
fn raw_import_restore_clipboard_and_identity_changes_cannot_introduce_plans() {
    let mut s=setup();let before=json!(s.state());
    assert!(sam_commands::resource_distribution::require_unplanned_recovery(s.document()).is_err());
    assert!(s.renumber_activities(&[]).unwrap_err().contains("distribution workflow"));
    let clip=s.copy_activities(vec!["A".into()],false).unwrap();
    assert!(s.paste_activities(&clip,"ROOT",&[],&Default::default()).unwrap_err().contains("distribution workflow"));
    assert_eq!(json!(s.state()),before);
    apply(&mut s,set_curve(false));
    assert!(sam_commands::BaselineRestore::prepare(s.state().clone(),"absent","NEW").err().unwrap().contains("distribution workflow"));
}

#[test]
fn cli_recover_refuses_both_current_catalog_and_incoming_distribution_history() {
    let path=std::env::temp_dir().join(format!("distribution-recover-{}.db",std::process::id()));
    assert!(!path.exists());
    {
        let mut store=sam_storage::Workspace::create(&path).unwrap();
        let mut s=Session::new(new_document("DIST-REC","Recovery","2030-01-07 08:00").unwrap()).unwrap();
        s.save(&mut store).unwrap();
        apply(&mut s,curve(vec![1;21],false));s.save(&mut store).unwrap();
        let before=store.revision_payload("DIST-REC",2).unwrap();
        assert!(Session::recover(&store,"DIST-REC",1).err().unwrap().contains("distribution workflow"));
        assert_eq!(store.load("DIST-REC").unwrap().revision,2);
        assert_eq!(store.revision_payload("DIST-REC",2).unwrap(),before);
        apply(&mut s,json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"curve:RISE"}}));s.save(&mut store).unwrap();
        assert!(Session::recover(&store,"DIST-REC",2).err().unwrap().contains("distribution workflow"));
        assert_eq!(store.load("DIST-REC").unwrap().revision,3);
    }
    std::fs::remove_file(path).unwrap();
}
