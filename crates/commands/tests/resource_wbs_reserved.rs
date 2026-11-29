#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{new_document, Session};
use sam_storage::Workspace;
use serde_json::{json, Value};

fn apply(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }

#[test]
fn move_preserves_frozen_membership_and_reopens() {
    let mut s=Session::new(new_document("RD-WBS-RESERVED","Reserved","2171-02-04 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"add_wbs","id":"EAST","name":"East","parent":"ROOT"}),
        json!({"command":"add_wbs","id":"WEST","name":"West","parent":"ROOT"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"PIPE","name":"Pipe","wbs":"EAST","duration_hours":6}),
        json!({"command":"upsert_activity","previous_id":null,"id":"CHECK","name":"Check","wbs":"WEST","duration_hours":3}),
        json!({"command":"add_resource","id":"TEAM","name":"Team","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"TEAM","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"PIPE","resource_id":"TEAM","planned_units_hours":"6","remaining_units_hours":"6"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"PIPE","resource_id":"TEAM","units_per_hour":"1"}),
        json!({"command":"set_activity_work_type","activity_id":"PIPE","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
        json!({"command":"link","predecessor":"PIPE","successor":"CHECK"}),
    ] {apply(&mut s,c);}
    s.schedule().unwrap();
    let path=std::env::temp_dir().join(format!("sam-wbs-reserved-{}.db",std::process::id()));
    let mut db=Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let baseline=s.capture_baseline("Before move").unwrap();
    s.save(&mut db).unwrap();
    let frozen=json!(s.baseline(&baseline).unwrap());
    let before=json!(s.state());
    let edit=|wbs| json!({"command":"upsert_activity","previous_id":"PIPE","id":"PIPE","name":"Pipe","wbs":wbs,"duration_hours":6});
    assert!(s.execute(serde_json::from_value(edit("MISSING")).unwrap()).is_err());
    assert_eq!(json!(s.state()),before);
    apply(&mut s,edit("WEST"));
    assert!(s.state().calculation.is_none());
    assert_eq!(json!(s.baseline(&baseline).unwrap()),frozen);
    let moved=json!(s.state());
    assert!(s.undo()); assert_eq!(json!(s.state()),before);
    assert!(s.redo()); assert_eq!(json!(s.state()),moved);
    s.save(&mut db).unwrap();
    let reopened=Session::open(&db,"RD-WBS-RESERVED").unwrap();
    assert_eq!(reopened.document().input.activities.iter().find(|a|a.id=="PIPE").unwrap().wbs,"WEST");
    assert_eq!(json!(reopened.baseline(&baseline).unwrap()),frozen);
    assert!(reopened.state().calculation.is_none());
}
