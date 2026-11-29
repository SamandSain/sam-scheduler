#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
fn run(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value::<Command>(v).unwrap())
}
fn step(a: &str, id: &str, done: bool) -> Value {
    json!({"activity_id":a,"id":id,"name":"Inspect","completed":done})
}
#[test]
fn summary_refuses_opaque_rows_without_changing_document() {
    let mut s = Session::new(new_document("SUM86", "Summary", "2151-06-03 08:00").unwrap()).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    run(&mut s, json!({"command":"save_step","step":step("A","one",true),"replace":false})).unwrap();
    let mut doc = s.document().clone();
    doc.activity_steps.push(json!({"kind":"future_step","activity_id":"A","completed":false}));
    let before = json!(doc);
    assert!(sam_domain::activity_steps::summarize_document(&doc).is_err());
    assert_eq!(json!(doc), before);
}
#[test]
fn move_steps_keeps_other_activity_and_guards() {
    let mut s = Session::new(new_document("MOVE29", "Move", "2150-01-01 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    }
    for (a,id) in [("A","one"),("B","other"),("A","two"),("A","three")] {
        run(&mut s, json!({"command":"save_step","step":step(a,id,false),"replace":false})).unwrap();
    }
    let original = s.document().activity_steps.clone();
    let mv = |id: &str, up: bool| json!({"command":"move_step","activity_id":"A","id":id,"up":up});
    for invalid in [mv("one",true),mv("three",false),mv("missing",true)] {
        let before = json!(s.state());
        assert!(run(&mut s,invalid).is_err());
        assert_eq!(json!(s.state()),before);
    }
    run(&mut s,mv("two",true)).unwrap();
    let mut expected = original.clone();
    expected.swap(0,2);
    assert_eq!(s.document().activity_steps,expected);
    assert!(s.undo());
    assert_eq!(s.document().activity_steps,original);
    assert!(s.redo());
    assert_eq!(s.document().activity_steps,expected);
    run(&mut s,mv("two",false)).unwrap();
    assert_eq!(s.document().activity_steps,original);
    let _test_temp = test_temp::TempDir::new();
    let path = _test_temp.path()

.join(format!("move-{}.db", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    run(&mut s,mv("two",true)).unwrap();
    let mut store = Workspace::create(&path).unwrap();
    s.save(&mut store).unwrap();
    assert_eq!(Session::open(&store,"MOVE29").unwrap().document().activity_steps,expected);
    let mut opaque = s.document().clone();
    opaque.activity_steps.push(json!({"kind":"future"}));
    let mut opaque = Session::new(opaque).unwrap();
    let before = json!(opaque.state());
    assert!(run(&mut opaque,mv("two",true)).is_err());
    assert_eq!(json!(opaque.state()),before);
}
#[test]
fn stored_steps_and_reference_guards() {
    let mut s =
        Session::new(new_document("STEPS17", "Steps", "2150-01-01 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        run(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":id,"name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    }
    for (a, id) in [("A", "one"), ("A", "two"), ("B", "one")] {
        run(
            &mut s,
            json!({"command":"save_step","step":step(a,id,false),"replace":false}),
)
.unwrap();
    }
    let before = json!(s.state());
    for bad in [
        json!({"command":"save_step","step":step("A","ONE",false),"replace":false}),
        json!({"command":"save_step","step":step("missing","x",false),"replace":false}),
        json!({"command":"delete_activity","id":"A"}),
    ] {
        assert!(run(&mut s, bad).is_err());
        assert_eq!(json!(s.state()), before);
    }
    // A single Activity ID edit carries the activity's steps with it, as a renumber does.
    let mut edited = Session::new(s.document().clone()).unwrap();
    run(&mut edited, json!({"command":"upsert_activity","previous_id":"A","id":"C","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    let owners: Vec<_> = edited.document().activity_steps.iter().map(|v| v["activity_id"].as_str().unwrap().to_string()).collect();
    assert_eq!(owners, vec!["C".to_string(), "C".to_string(), "B".to_string()]);
    run(
        &mut s,
        json!({"command":"save_step","step":step("A","two",true),"replace":true}),
)
.unwrap();
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    let path = std::env::temp_dir().join(format!("sam-step-{}.db", std::process::id()));
    let mut w = Workspace::create(&path).unwrap();
    let revision = s.save(&mut w).unwrap();
    let reopened = Session::open(&w, "STEPS17").unwrap();
    assert_eq!(
        reopened.document().activity_steps,
        s.document().activity_steps
);
    // Steps are written as TASKPROC rows since A8-DETAILS.
    assert!(
        reopened
.export_xer(&path.with_extension("xer"), "2150-01-01", "USD")
.is_ok()
);
    run(
        &mut s,
        json!({"command":"remove_step","activity_id":"A","id":"one"}),
)
.unwrap();
    assert_eq!(s.document().activity_steps.len(), 2);
    s.save(&mut w).unwrap();
    let recovered = Session::recover(&w, "STEPS17", revision).unwrap();
    assert_eq!(
        recovered.document().activity_steps,
        reopened.document().activity_steps
);
    assert!(
        sam_exchange::project_export::export(recovered.document(), "2150-01-01", "USD").is_ok()
);
    assert!(sam_exchange::source_names::export(recovered.document()).is_err());
    assert!(sam_exchange::source_codes::export(recovered.document()).is_err());
}
#[test]
fn opaque_rows_survive_and_block_edits() {
    let mut d = new_document("OPAQUE17", "Steps", "2150-01-01 08:00").unwrap();
    let mut setup = Session::new(d).unwrap();
    run(&mut setup, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    d = setup.document().clone();
    let opaque = json!({"kind":"future","references":["A"]});
    d.activity_steps.push(opaque.clone());
    let mut s = Session::new(d).unwrap();
    assert!(
        run(
            &mut s,
            json!({"command":"save_step","step":step("A","one",false),"replace":false})
)
.is_err()
);
    assert_eq!(s.document().activity_steps[0], opaque);
    let before = json!(s.state());
    for command in [
        json!({"command":"delete_activity","id":"A"}),
        json!({"command":"upsert_activity","previous_id":"A","id":"C","name":"Task","wbs":"ROOT","duration_hours":8}),
        json!({"command":"remove_step","activity_id":"A","id":"one"}),
    ] {
        assert!(run(&mut s, command).is_err());
        assert_eq!(json!(s.state()), before);
    }
}

#[test]
fn source_backed_steps_are_refused_and_original_bytes_survive() {
    let mut native =
        Session::new(new_document("SOURCE18", "Source", "2150-01-01 08:00").unwrap()).unwrap();
    run(&mut native, json!({"command":"upsert_activity","previous_id":null,"id":"T1","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    let source = sam_exchange::project_export::export(native.document(), "2150-01-01", "USD")
.unwrap()
.bytes;
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let doc = sam_exchange::project_import::preview(
        source.clone(),
        sam_exchange::TextEncoding::Windows1252,
        context,
)
.unwrap()
.document;
    let id = doc.input.activities[0].id.clone();
    let mut s = Session::new(doc).unwrap();
    let before = json!(s.state());
    assert!(
        run(
            &mut s,
            json!({"command":"save_step","step":step(&id,"one",false),"replace":false})
)
.is_err()
);
    assert!(
        run(
            &mut s,
            json!({"command":"remove_step","activity_id":id,"id":"one"})
)
.is_err()
);
    let refusal = run(&mut s, json!({"command":"move_step","activity_id":id,"id":"one","up":true})).unwrap_err();
    assert!(refusal.contains("source-backed"), "{refusal}");
    assert_eq!(json!(s.state()), before);
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, source);
    let mut invalid = s.document().clone();
    invalid
.activity_steps
.push(json!({"kind":"future","ref":"T1"}));
    for error in [
        sam_exchange::source_names::export(&invalid).err().unwrap(),
        sam_exchange::source_codes::export(&invalid).err().unwrap(),
    ] {
        assert!(error.contains("local steps"), "{error}");
    }
    assert!(sam_exchange::project_export::export(&invalid, "2150-01-01", "USD").is_err());
    assert!(Session::new(invalid).is_err());
    let out = std::env::temp_dir().join(format!("sam-steps-source-{}.xer", std::process::id()));
    s.export_original_xer(&out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), source);
    std::fs::remove_file(out).unwrap();
}
