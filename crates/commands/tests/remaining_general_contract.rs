#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{new_document, Session};
use sam_storage::Workspace;
use serde_json::{json, Value};

fn run(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }
fn edit(id: &str, wbs: &str, hours: u32) -> Value {
    json!({"command":"upsert_activity","previous_id":"PUMP","id":id,"name":"Pump revised","wbs":wbs,"duration_hours":hours})
}

#[test]
fn explicit_remaining_general_edits_are_local_atomic_and_persistent() {
    let mut initial = Session::new(new_document("REM-RESERVED", "Remaining", "2172-03-02 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"add_wbs","id":"NORTH","name":"North","parent":"ROOT"}),
        json!({"command":"add_wbs","id":"SOUTH","name":"South","parent":"ROOT"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"PUMP","name":"Pump","wbs":"NORTH","duration_hours":6}),
        json!({"command":"upsert_activity","previous_id":null,"id":"CHECK","name":"Check","wbs":"SOUTH","duration_hours":3}),
        json!({"command":"link","predecessor":"PUMP","successor":"CHECK"}),
    ] { run(&mut initial,c); }
    let mut doc=initial.document().clone();
    doc.input.activities[0].remaining_duration_hours=Some(sam_domain::schedule::Hours::from_whole(6));
    let mut s=Session::new(doc.clone()).unwrap();
    s.schedule().unwrap();
    let before=json!(s.state());
    for c in [edit("PUMP","SOUTH",7),edit("OTHER","SOUTH",6),edit("PUMP","MISSING",6)] {
        assert!(s.execute(serde_json::from_value(c).unwrap()).is_err());
        assert_eq!(json!(s.state()),before);
    }
    run(&mut s,edit("PUMP","SOUTH",6));
    let mut expected=before.clone();
    expected["document"]["input"]["activities"][0]["wbs"]=json!("SOUTH");
    expected["document"]["activity_names"]["PUMP"]=json!("Pump revised");
    expected["calculation"]=Value::Null;
    assert_eq!(json!(s.state()),expected);
    assert!(s.undo()); assert_eq!(json!(s.state()),before);
    assert!(s.redo()); assert_eq!(json!(s.state()),expected);
    let _test_temp = test_temp::TempDir::new();
    let path=_test_temp.path().join(format!("sam-rem-reserved-{}.db",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let mut db=Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let reopened=Session::open(&db,"REM-RESERVED").unwrap();
    assert_eq!(json!(reopened.document()),expected["document"]);
    let bytes=b"synthetic retained source".to_vec();
    doc.source_xer=Some(sam_domain::workspace::XerSource { encoding:"windows1252".into(),sha256:sam_domain::sha256(&bytes),bytes });
    let mut source=Session::new(doc).unwrap();
    let frozen=json!(source.state());
    assert!(source.execute(serde_json::from_value(edit("PUMP","SOUTH",6)).unwrap()).is_err());
    assert_eq!(json!(source.state()),frozen);
}

#[test]
fn explicit_remaining_refuses_both_milestone_type_changes_atomically() {
    for (from, to) in [("start_milestone", "finish_milestone"), ("finish_milestone", "start_milestone")] {
        let mut s = Session::new(new_document("REM-MILE", "Milestone", "2177-01-04 08:00").unwrap()).unwrap();
        run(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"MILE","name":"Milestone","wbs":"ROOT","duration_hours":0,"activity_type":from}));
        let mut doc = s.document().clone();
        doc.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
        let mut s = Session::new(doc).unwrap();
        let before = json!(s.state());
        let command = json!({"command":"upsert_typed_activity","previous_id":"MILE","id":"MILE","name":"Changed","wbs":"ROOT","duration_hours":0,"activity_type":to});
        assert!(s.execute(serde_json::from_value(command).unwrap()).is_err());
        assert_eq!(json!(s.state()), before);
    }
}

#[test]
fn resource_dependent_explicit_remaining_allows_name_and_wbs() {
    let mut s=Session::new(new_document("REM-RD", "Resource", "2175-03-04 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"add_wbs","id":"SOUTH","name":"South","parent":"ROOT"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"PUMP","name":"Pump","wbs":"ROOT","duration_hours":6}),
        json!({"command":"set_activity_work_type","activity_id":"PUMP","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
    ] { run(&mut s,c); }
    let mut doc=s.document().clone(); doc.input.activities[0].remaining_duration_hours=Some(sam_domain::schedule::Hours::from_whole(6));
    let mut s=Session::new(doc).unwrap();
    run(&mut s,edit("PUMP","SOUTH",6));
    assert_eq!(s.document().input.activities[0].remaining_duration_hours,Some(sam_domain::schedule::Hours::from_whole(6)));
    assert_eq!(s.document().input.activities[0].wbs,"SOUTH");
    assert_eq!(s.document().activity_names["PUMP"],"Pump revised");
}
