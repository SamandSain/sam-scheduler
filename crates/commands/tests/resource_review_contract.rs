mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document, resource_network as resources, resource_schedule_review};
use serde_json::{Value,json};
fn stage(s: &Session, changes: Vec<Value>, schedule: bool) -> Session {
    let request = serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes,"schedule":schedule})).unwrap();
    resources::stage(sam_commands::lan::ProjectRevision { revision:s.revision(),state:s.state().clone() }, &request).unwrap()
}
fn setup() -> Session {
    let s = Session::new(new_document("REVIEW", "Approval", "2026-11-09 08:00").unwrap()).unwrap();
    stage(&s,vec![
        json!({"command":"upsert_activity_precise","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"R","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
    ],false)
}
#[test]
fn resource_review_direct_edits_and_clipboard_are_atomic() {
    let base=setup();let mut calendar=base.document().input.calendar.clone();calendar.work_intervals=vec![["09:00".into(),"17:00".into()]];
    for command in [
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"2"}),
        json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"4","remaining_units_hours":"4"}),
        json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"R"}),
        json!({"command":"edit_resource","id":"R","name":"Changed","resource_type":"nonlabor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":null}),
        json!({"command":"calendar_update","calendar":calendar}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration_and_units"}),
        json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"B"}]}),
        json!({"command":"paste_activities","ids":["A"],"cut":false,"wbs":"ROOT","rows":[{"original":"A","proposed":"B"}],"options":{"resources":true}}),
    ] {
        let mut s=Session::from_persisted_state(base.state().clone(),1).unwrap();let before=json!(s.state());
        assert_eq!(s.execute(serde_json::from_value(command).unwrap()).unwrap_err(),resource_schedule_review::REVIEW_REQUIRED);
        assert_eq!(json!(s.state()),before);assert!(!s.dirty());assert!(!s.can_undo());
    }
    let mut td=stage(&base,vec![json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration_and_units"})],false);
    let before=json!(td.state());
    assert_eq!(td.execute(serde_json::from_value(json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"})).unwrap()).unwrap_err(),resource_schedule_review::REVIEW_REQUIRED);assert_eq!(json!(td.state()),before);
}
#[test]
fn resource_review_schedule_only_and_task_edits_keep_their_scope() {
    let base=setup();let mut scheduled=stage(&base,vec![],true);assert!(scheduled.state().calculation.is_some());
    // A failed generic command does not retain the private reviewed capability.
    let before=json!(scheduled.state());assert!(scheduled.execute(serde_json::from_value(json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"2"})).unwrap()).is_err());assert_eq!(json!(scheduled.state()),before);
    let mut td=Session::new(new_document("TASK","Task","2026-11-09 08:00").unwrap()).unwrap();
    td.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"T","name":"Task","wbs":"ROOT","duration_hours":4})).unwrap()).unwrap();td.schedule().unwrap();
    let mut mixed=setup();mixed.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"T","name":"Task","wbs":"ROOT","duration_hours":4})).unwrap()).unwrap();
}
#[test]
fn resource_review_recovery_refuses_changed_or_removed_resource() {
    let temp=test_temp::TempDir::new();let path=temp.path().join("recovery.db");
    let mut db=sam_storage::Workspace::create(&path).unwrap();let mut original=stage(&setup(),vec![],true);original.save(&mut db).unwrap();let historical=original.state().clone();
    // An unchanged resource directory permits explicit whole-revision recovery.
    assert!(Session::recover(&db,"REVIEW",1).is_ok());
    for removed in [false,true] {
        let mut head=historical.clone();head.calculation=None;
        if removed { head.document.input.activities.clear();head.document.activity_names.clear();head.document.resource_directory.clear(); }
        else { head.document.resource_directory[0].name="Different resource".into(); }
        let revision=db.load("REVIEW").unwrap().revision;db.save(revision,&head).unwrap();let before=db.history("REVIEW").unwrap();
        assert!(Session::recover(&db,"REVIEW",1).err().unwrap().contains("changed or was removed"));assert_eq!(db.history("REVIEW").unwrap(),before);
    }
}

#[test]
fn desktop_workspace_schedule_refuses_rd_before_staging_or_save() {
    let temp=test_temp::TempDir::new();
    let mut db=sam_storage::Workspace::create(&temp.path().join("desktop-schedule.db")).unwrap();
    let mut original=setup();original.save(&mut db).unwrap();
    let history=db.history("REVIEW").unwrap();
    let persisted=serde_json::to_vec(&db.load("REVIEW").unwrap().state).unwrap();
    for has_store in [false,true] {
        let mut s=Session::open(&db,"REVIEW").unwrap();
        let before=serde_json::to_vec(s.state()).unwrap();
        // Same date and changed date both refuse before calculation, cache or Undo changes.
        for date in [None,Some("2026-11-10 08:00")] {
            let error=s.schedule_in_workspace(if has_store {Some(&db)} else {None},date).unwrap_err();
            assert_eq!(error,resource_schedule_review::REVIEW_REQUIRED);
            assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);
            assert!(!s.dirty());assert!(!s.can_undo());
            assert_eq!(db.history("REVIEW").unwrap(),history);
            assert_eq!(serde_json::to_vec(&db.load("REVIEW").unwrap().state).unwrap(),persisted);
        }
    }
    // The existing reviewed schedule-only request still previews without writing and saves/reopens.
    let opened=Session::open(&db,"REVIEW").unwrap();let mut reviewed=stage(&opened,vec![],true);
    let expected=serde_json::to_vec(reviewed.state()).unwrap();assert!(reviewed.state().calculation.is_some());
    assert_eq!(db.history("REVIEW").unwrap(),history);reviewed.save(&mut db).unwrap();
    assert_eq!(serde_json::to_vec(Session::open(&db,"REVIEW").unwrap().state()).unwrap(),expected);
    // Task-only desktop workspace Schedule retains its existing staging and save behavior.
    let mut task=Session::new(new_document("TD","Task only","2026-11-09 08:00").unwrap()).unwrap();
    task.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"T","name":"Task","wbs":"ROOT","duration_hours":4})).unwrap()).unwrap();
    task.save(&mut db).unwrap();task.schedule_in_workspace(Some(&db),Some("2026-11-10 08:00")).unwrap();assert!(task.state().calculation.is_some());
    task.save(&mut db).unwrap();assert!(Session::open(&db,"TD").unwrap().state().calculation.is_some());
}
