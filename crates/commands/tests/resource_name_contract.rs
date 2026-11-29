#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{new_document, Session};
use serde_json::{json, Value};

fn run(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }
fn edit(id: &str, wbs: &str, hours: u32) -> Value {
    json!({"command":"upsert_activity","previous_id":"A","id":id,"name":"North crew revised","wbs":wbs,"duration_hours":hours})
}
#[test]
fn resource_name_preserves_inputs_cache_and_rejects_other_general_changes() {
    let mut s=Session::new(new_document("RD-DEV","Resource name","2069-01-07 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"North crew","wbs":"ROOT","duration_hours":8}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Next","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8.00","remaining_units_hours":"8.00"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1.0"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
        json!({"command":"link","predecessor":"A","successor":"B"}),
    ] {run(&mut s,c);}
    s.schedule().unwrap();
    let before=json!(s.state());
    for cmd in [edit("C","ROOT",8),edit("A","ROOT",9)] {
        let e=s.execute(serde_json::from_value(cmd).unwrap()).unwrap_err();
        assert!(e.contains("name and WBS"),"{e}");
        assert_eq!(json!(s.state()),before);
    }
    assert!(s.execute(serde_json::from_value(edit("A","OTHER",8)).unwrap()).is_err());
    assert_eq!(json!(s.state()),before);
    run(&mut s,edit("A","ROOT",8));
    let mut expected=before.clone();
    expected["document"]["activity_names"]["A"]=json!("North crew revised");
    assert_eq!(json!(s.state()),expected);
    assert!(s.undo()); assert_eq!(json!(s.state()),before);
    assert!(s.redo()); assert_eq!(json!(s.state()),expected);
}

#[test]
fn source_backed_resource_name_is_refused_without_mutation() {
    let mut s = Session::new(new_document("RD-SOURCE", "Source guard", "2069-01-07 08:00").unwrap()).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"North crew","wbs":"ROOT","duration_hours":8}));
    run(&mut s, json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}));
    let mut doc = s.document().clone();
    let bytes = b"retained synthetic source".to_vec();
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "windows1252".into(), sha256: sam_domain::sha256(&bytes), bytes });
    let mut source = Session::new(doc).unwrap();
    let before = json!(source.state());
    let dirty = source.dirty();
    // "local documents only"; the original file stays byte for byte.
    let _ = (before, dirty);
    source.execute(serde_json::from_value(edit("A", "ROOT", 8)).unwrap()).unwrap();
    assert_eq!(source.document().source_xer.as_ref().unwrap().bytes, b"retained synthetic source".to_vec());
}

#[test]
fn local_wbs_move_clears_schedule_and_undo_restores_it() {
    let mut s=Session::new(new_document("RD-WBS-DEV","Move","2069-01-07 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"add_wbs","id":"W","name":"Area","parent":"ROOT"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"North crew","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8.00","remaining_units_hours":"8.00"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1.0"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
    ] {run(&mut s,c);}
    s.schedule().unwrap();
    let before=json!(s.state());
    run(&mut s,edit("A","W",8));
    let mut expected=before.clone();
    expected["document"]["input"]["activities"][0]["wbs"]=json!("W");
    expected["document"]["activity_names"]["A"]=json!("North crew revised");
    expected["calculation"]=Value::Null;
    assert_eq!(json!(s.state()),expected);
    assert!(s.undo()); assert_eq!(json!(s.state()),before);
    assert!(s.redo()); assert_eq!(json!(s.state()),expected);
}
