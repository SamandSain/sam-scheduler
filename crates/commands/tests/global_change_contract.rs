mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, global_change as gc, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    s.allow_direct_family_editing();
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn task(s: &mut Session, id: &str, hours: u32, wbs: &str) {
    command(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Pour {id}"),"wbs":wbs,"duration_hours":hours}));
}
fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}
fn request(s: &Session, changes: Value) -> gc::Request {
    serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap()
}
fn stage(s: &Session, changes: Value) -> Result<(Session, Vec<Value>), String> {
    gc::stage(current(s), &request(s, changes))
}
fn rule() -> Value {
    json!({"id":"R1","name":"Field pours","match_mode":"all",
        "conditions":[{"field":"wbs_id","operator":"within","value":"FIELD"},{"field":"original_duration_hours","operator":"at_least","value":"8"}],
        "then":[{"field":"original_duration_hours","operator":"multiply","value":"1.5"},{"field":"activity_name","operator":"append","value":" (revised)"},
                {"field":"activity_code:PHASE","operator":"set","value":"BUILD"},{"field":"text_field:NOTE","operator":"set","value":"checked"}],
        "else":[{"field":"text_field:NOTE","operator":"clear"}]})
}
fn doc_bytes(s: &Session) -> Vec<u8> {
    let mut v = serde_json::to_value(s.document()).unwrap();
    v.as_object_mut().unwrap().remove("global_changes");
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn applying_a_saved_specification_keeps_the_project_rule_and_can_be_undone() {
    let temp = test_temp::TempDir::new();
    let mut workspace = sam_storage::Workspace::create(&temp.path().join("specification.db")).unwrap();
    let mut original = Session::new(new_document("SCOPED", "Scoped project", "2027-02-02 08:00").unwrap()).unwrap();
    task(&mut original, "A", 8, "ROOT");
    original.save(&mut workspace).unwrap();
    let project_rule = json!({
        "id": "SAME", "name": "Project rule", "match_mode": "all",
        "then": [{"field": "activity_name", "operator": "append", "value": " project"}]
    });
    let (mut saved, _) = stage(&original, json!([{"command": "save_rule", "rule": project_rule, "replace": false}])).unwrap();
    saved.save(&mut workspace).unwrap();
    let mut specification = project_rule.clone();
    specification["name"] = json!("Saved specification");
    specification["then"][0]["value"] = json!(" scoped");
    let (mut staged, operations) = stage(&saved, json!([{"command": "apply_specification", "rule": specification}])).unwrap();
    let preview = gc::preview(&staged, operations).unwrap();
    assert_eq!(preview.global_change_report["operations"][0]["rule_name"], "Saved specification");
    assert_eq!(staged.document().activity_names["A"], "Pour A scoped");
    assert_eq!(gc::rules(staged.document()).unwrap()[0].name, "Project rule");
    assert_eq!(workspace.load("SCOPED").unwrap().revision, saved.revision());
    staged.save(&mut workspace).unwrap();
    let reopened = Session::open(&workspace, "SCOPED").unwrap();
    assert_eq!(reopened.document().activity_names["A"], "Pour A scoped");
    let (mut undo, _) = stage(&reopened, json!([{"command": "undo_application", "application": 1}])).unwrap();
    undo.save(&mut workspace).unwrap();
    assert_eq!(Session::open(&workspace, "SCOPED").unwrap().document().activity_names["A"], "Pour A");
}
fn setup() -> Session {
    let mut s = Session::new(new_document("GLOBAL", "Global", "2025-01-06 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}));
    command(&mut s, json!({"command":"add_wbs","id":"DECK","name":"Deck","parent":"FIELD"}));
    task(&mut s, "A", 8, "DECK");
    task(&mut s, "B", 4, "FIELD");
    task(&mut s, "C", 10, "ROOT");
    command(&mut s, json!({"command":"save_activity_code_definition","id":"PHASE","name":"Phase","max_length":10,"replace":false}));
    for v in ["DESIGN", "BUILD"] {
        command(&mut s, json!({"command":"save_activity_code_value","code_id":"PHASE","value":{"id":v,"name":v,"description":""},"replace":false}));
    }
    command(&mut s, json!({"command":"assign_activity_code","activity_id":"A","code_id":"PHASE","value_id":"DESIGN","replace":false}));
    command(&mut s, json!({"command":"save_activity_text_field","id":"NOTE","name":"Note","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_text","activity_id":"B","field_id":"NOTE","text":"old","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_text","activity_id":"C","field_id":"NOTE","text":"old C","replace":false}));
    s
}

#[test]
fn preview_apply_reopen_and_durable_undo_are_exact_on_one_store() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("global.db")).unwrap();
    let mut s = setup();
    s.save(&mut w).unwrap();
    let mut saved = stage(&s, json!([{"command":"save_rule","rule":rule(),"replace":false}])).unwrap().0;
    saved.save(&mut w).unwrap();
    let original = doc_bytes(&saved);
    let before_state = json!(saved.state());
    let (staged, operations) = stage(&saved, json!([{"command":"apply_rule","id":"R1"}])).unwrap();
    assert_eq!(json!(saved.state()), before_state, "Preview must not touch the source session");
    let rows = &operations[0]["rows"];
    assert_eq!(operations[0]["evaluated_activities"], 3);
    assert_eq!(operations[0]["then_activities"], 1);
    assert_eq!(operations[0]["else_activities"], 2);
    assert_eq!(rows.as_array().unwrap().len(), 3, "{rows}");
    assert_eq!(rows[0], json!({"activity_id":"A","project_id":"GLOBAL","wbs_code":"DECK","branch":"then","changes":[
        {"field":"original_duration_hours","before":"8","after":"12"},
        {"field":"activity_name","before":"Pour A","after":"Pour A (revised)"},
        {"field":"activity_code:PHASE","before":"DESIGN","after":"BUILD"},
        {"field":"text_field:NOTE","before":null,"after":"checked"}]}));
    assert_eq!(rows[1], json!({"activity_id":"B","project_id":"GLOBAL","wbs_code":"FIELD","branch":"else","changes":[{"field":"text_field:NOTE","before":"old","after":null}]}));
    assert_eq!(rows[2], json!({"activity_id":"C","project_id":"GLOBAL","wbs_code":"ROOT","branch":"else","changes":[{"field":"text_field:NOTE","before":"old C","after":null}]}));
    let preview = gc::preview(&staged, operations.clone()).unwrap();
    let mut tampered = operations.clone();
    tampered[0]["rows"][0]["changes"][0]["after"] = json!("13");
    assert_ne!(gc::preview(&staged, tampered).unwrap().preview_sha256, preview.preview_sha256);
    // In-session Undo is one step and restores the complete state.
    let (mut in_session, _) = stage(&saved, json!([{"command":"apply_rule","id":"R1"}])).unwrap();
    assert!(in_session.undo());
    assert_eq!(json!(in_session.state()), before_state);
    // Commit the approved staged state, reopen in a fresh Session and undo durably.
    let mut committed = staged;
    committed.save(&mut w).unwrap();
    let reopened = Session::open(&w, "GLOBAL").unwrap();
    assert_eq!(json!(reopened.state()), json!(preview.project.state));
    assert_eq!(gc::report(&reopened).unwrap(), preview.global_change_report["result"]);
    let a = reopened.document().input.activities.iter().find(|a| a.id == "C").unwrap();
    assert_eq!(a.duration_hours.minutes(), 600, "unmatched C keeps duration");
    let (mut undone, ops) = stage(&reopened, json!([{"command":"undo_application","application":1}])).unwrap();
    assert_eq!(ops[0]["rows"][0]["changes"][0], json!({"field":"original_duration_hours","before":"12","after":"8"}));
    undone.save(&mut w).unwrap();
    let back = Session::open(&w, "GLOBAL").unwrap();
    assert_eq!(doc_bytes(&back), original, "durable undo restores the exact document");
    assert!(gc::history(back.document()).unwrap().is_empty());
    assert_eq!(gc::rules(back.document()).unwrap().len(), 1);
}

#[test]
fn stale_undo_mismatch_and_late_invalid_operations_publish_nothing() {
    let s = setup();
    let (mut applied, _) = stage(&s, json!([{"command":"save_rule","rule":rule(),"replace":false},{"command":"apply_rule","id":"R1"}])).unwrap();
    let applied_state = json!(applied.state());
    // A later edit to a value the application wrote makes durable undo refuse.
    command(&mut applied, json!({"command":"set_activity_field_text","activity_id":"A","field_id":"NOTE","text":"edited","replace":true}));
    let edited = json!(applied.state());
    assert!(stage(&applied, json!([{"command":"undo_application","application":1}])).err().unwrap().contains("undo refused"));
    assert!(stage(&applied, json!([{"command":"undo_application","application":2}])).is_err());
    assert_eq!(json!(applied.state()), edited);
    // Unrelated edits do not block it.
    let (mut fresh, _) = stage(&s, json!([{"command":"save_rule","rule":rule(),"replace":false},{"command":"apply_rule","id":"R1"}])).unwrap();
    assert_eq!(json!(fresh.state()), applied_state);
    command(&mut fresh, json!({"command":"upsert_activity","previous_id":"C","id":"C","name":"Unrelated","wbs":"ROOT","duration_hours":10}));
    let (after, _) = stage(&fresh, json!([{"command":"undo_application","application":1}])).unwrap();
    assert_eq!(after.document().activity_names["C"], "Unrelated");
    assert_eq!(after.document().activity_names["A"], "Pour A");
    // A failing later operation leaves the whole batch unpublished.
    let before = json!(s.state());
    for changes in [
        json!([{"command":"save_rule","rule":rule(),"replace":false},{"command":"apply_rule","id":"MISSING"}]),
        json!([{"command":"save_rule","rule":rule(),"replace":false},{"command":"save_rule","rule":rule(),"replace":false}]),
        json!([{"command":"remove_rule","id":"R1"}]),
        json!([{"command":"undo_application","application":1}]),
        json!([{"command":"clear_undo_history"}]),
        json!([]),
    ] {
        assert!(stage(&s, changes).is_err());
    }
    assert_eq!(json!(s.state()), before);
    // Stale expected revision refuses before staging.
    let mut stale = request(&s, json!([{"command":"save_rule","rule":rule(),"replace":false}]));
    stale.expected_revision += 1;
    assert!(gc::stage(current(&s), &stale).err().unwrap().contains("Revision conflict"));
}

#[test]
fn exact_duration_arithmetic_progress_and_strict_refusals() {
    let s = setup();
    let multiply = |factor: &str| json!({"id":"M","name":"Scale","match_mode":"any","then":[{"field":"original_duration_hours","operator":"multiply","value":factor}]});
    // 4 h x 1.33 = 319.2 minutes: refuse the whole apply instead of rounding.
    let err = stage(&s, json!([{"command":"save_rule","rule":multiply("1.33"),"replace":false},{"command":"apply_rule","id":"M"}])).err().unwrap();
    assert!(err.contains("not a whole number of minutes"), "{err}");
    let subtract = json!({"id":"S","name":"Trim","match_mode":"all","then":[{"field":"original_duration_hours","operator":"subtract","value":"5"}]});
    assert!(stage(&s, json!([{"command":"save_rule","rule":subtract,"replace":false},{"command":"apply_rule","id":"S"}])).err().unwrap().contains("negative"));
    // New projects use the rules (E1), whose durations are whole minutes: dividing by 8 gives exact minute
    // durations instead of the old whole-hour refusal.
    let half = json!({"id":"H","name":"Half","match_mode":"all","then":[{"field":"original_duration_hours","operator":"divide","value":"8"}]});
    let (divided, _) = stage(&s, json!([{"command":"save_rule","rule":half,"replace":false},{"command":"apply_rule","id":"H"}])).unwrap();
    assert_eq!(divided.document().input.activities.iter().map(|a| a.duration_hours.minutes()).collect::<Vec<_>>(), vec![60, 30, 75]);
    let (ok, ops) = stage(&s, json!([{"command":"save_rule","rule":multiply("2"),"replace":false},{"command":"apply_rule","id":"M"}])).unwrap();
    assert_eq!(ops[1]["changed_activities"], 3);
    assert_eq!(ok.document().input.activities.iter().map(|a| a.duration_hours.minutes()).collect::<Vec<_>>(), vec![960, 480, 1200]);
    // Nothing would change: refuse instead of recording an empty application.
    let same = json!({"id":"N","name":"Noop","match_mode":"all","then":[{"field":"wbs_id","operator":"set","value":"ROOT"}],"conditions":[{"field":"activity_id","operator":"equals","value":"C"}]});
    assert!(stage(&s, json!([{"command":"save_rule","rule":same,"replace":false},{"command":"apply_rule","id":"N"}])).err().unwrap().contains("No activity would change"));
    // Unknown WBS, code values and unsupported fields/operators refuse.
    for (bad, needle) in [
        (json!({"id":"X","name":"X","match_mode":"all","then":[{"field":"wbs_id","operator":"set","value":"NOPE"}]}), ""),
        (json!({"id":"X","name":"X","match_mode":"all","then":[{"field":"activity_code:PHASE","operator":"set","value":"NOPE"}]}), ""),
        (json!({"id":"X","name":"X","match_mode":"all","then":[{"field":"activity_code:MISSING","operator":"clear"}]}), "unknown activity code"),
        (json!({"id":"X","name":"X","match_mode":"all","then":[{"field":"status","operator":"set","value":"completed"}]}), "not assigned"),
        (json!({"id":"X","name":"X","match_mode":"all","then":[{"field":"expected_finish","operator":"set","value":"x"}]}), "can be tested but not assigned"),
        (json!({"id":"X","name":"X","match_mode":"all","then":[{"field":"activity_name","operator":"multiply","value":"2"}]}), "not supported"),
    ] {
        let err = stage(&s, json!([{"command":"save_rule","rule":bad,"replace":false},{"command":"apply_rule","id":"X"}])).err().unwrap();
        assert!(err.contains(needle), "{err}");
    }
    assert!(serde_json::from_value::<gc::Request>(json!({"expected_revision":0,"changes":[{"command":"apply_rule","id":"R","extra":1}]})).is_err());
    assert!(serde_json::from_value::<gc::Request>(json!({"expected_revision":0,"changes":[{"command":"apply_all"}]})).is_err());
}

#[test]
fn progressed_rows_refuse_atomically_and_undo_history_is_bounded() {
    let mut s = setup();
    command(&mut s, json!({"command":"activity_progress","id":"B","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":2}));
    let all = json!({"id":"D","name":"All plus","match_mode":"all","then":[{"field":"original_duration_hours","operator":"add","value":"1"}]});
    let before = json!(s.state());
    let err = stage(&s, json!([{"command":"save_rule","rule":all,"replace":false},{"command":"apply_rule","id":"D"}])).err().unwrap();
    assert!(err.starts_with("Activity B:"), "{err}");
    assert_eq!(json!(s.state()), before);
    let tag = json!({"id":"T","name":"Tag","match_mode":"all","conditions":[{"field":"status","operator":"equals","value":"not_started"}],
        "then":[{"field":"activity_name","operator":"prepend","value":"x"}]});
    let (mut many, _) = stage(&s, json!([{"command":"save_rule","rule":tag,"replace":false}])).unwrap();
    for _ in 0..11 {
        many = stage(&many, json!([{"command":"apply_rule","id":"T"}])).unwrap().0;
    }
    let history = gc::history(many.document()).unwrap();
    assert_eq!(history.iter().map(|a| a.application).collect::<Vec<_>>(), (2..=11).collect::<Vec<u64>>());
    assert!(!many.document().activity_names["B"].starts_with('x'));
    let (cleared, ops) = stage(&many, json!([{"command":"clear_undo_history"}])).unwrap();
    assert_eq!(ops[0]["records_removed"], 10);
    assert!(gc::history(cleared.document()).unwrap().is_empty());
    // Unknown future records are retained but make editing unavailable.
    let mut doc = new_document("OPAQUE", "Opaque", "2025-01-06 08:00").unwrap();
    doc.global_changes.push(json!({"kind":"future_global_change","payload":1}));
    let opaque = Session::new(doc).unwrap();
    assert!(stage(&opaque, json!([{"command":"save_rule","rule":rule(),"replace":false}])).is_err());
    assert!(gc::report(&opaque).unwrap()["unavailable"].is_string());
}

fn network(s: &Session, changes: Value) -> Session {
    let request = serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap();
    sam_commands::activity_network::stage(current(s), &request).unwrap()
}
fn durations(s: &Session) -> Vec<(String, u32)> {
    s.document().input.activities.iter().map(|a| (a.id.clone(), a.duration_hours.minutes() / 60)).collect()
}
fn added(id: &str, hours: u32) -> Value {
    json!({"command":"upsert_activity_precise","previous_id":null,"id":id,"name":format!("Added {id}"),"wbs":"ROOT","duration_hours":hours,"activity_type":null})
}

#[test]
fn durable_undo_restores_by_identity_after_delete_add_and_shift() {
    let mut s = Session::new(new_document("SHIFT", "Shift", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, hours) in [("Q0", 2), ("P1", 8), ("P2", 16), ("P3", 24)] {
        task(&mut s, id, hours, "ROOT");
    }
    let all40 = json!({"id":"ALL40","name":"Everything 40","match_mode":"all",
        "conditions":[{"field":"activity_id","operator":"starts_with","value":"P"}],
        "then":[{"field":"original_duration_hours","operator":"set","value":"40"}]});
    let (applied, _) = stage(&s, json!([{"command":"save_rule","rule":all40,"replace":false},{"command":"apply_rule","id":"ALL40"}])).unwrap();
    let undo = json!([{"command":"undo_application","application":1}]);
    // The verify-18 case: delete a changed activity and add another with the written value.
    let replaced = network(&applied, json!([{"command":"delete_activity","id":"P1"}, added("P4", 40)]));
    let before = json!(replaced.state());
    let err = stage(&replaced, undo.clone()).err().unwrap();
    assert!(err.contains("Activity P1 changed by global change application 1 no longer exists: it was deleted"), "{err}");
    assert_eq!(json!(replaced.state()), before, "refused undo publishes nothing");
    // A renumbered changed activity is followed: undo restores it under its new ID.
    let renamed = network(&applied, json!([{"command":"renumber_activities","rows":[{"original":"P2","proposed":"P9"}]}]));
    let (undone, _) = stage(&renamed, undo.clone()).unwrap();
    assert_eq!(durations(&undone), vec![("Q0".into(), 2), ("P1".into(), 8), ("P9".into(), 16), ("P3".into(), 24)]);
    // So is a single Activity ID edit.
    let edited = network(&applied, json!([{"command":"upsert_activity_precise","previous_id":"P3","id":"P7","name":"Pour P3","wbs":"ROOT","duration_hours":40,"activity_type":null}]));
    let (undone, _) = stage(&edited, undo.clone()).unwrap();
    assert_eq!(durations(&undone), vec![("Q0".into(), 2), ("P1".into(), 8), ("P2".into(), 16), ("P7".into(), 24)]);
    // Delete an untouched activity ahead of them and add one: same array length, shifted
    // positions. Undo restores the changed activities by identity and leaves the new one.
    let shifted = network(&applied, json!([{"command":"delete_activity","id":"Q0"}, added("P5", 40)]));
    let (undone, ops) = stage(&shifted, undo.clone()).unwrap();
    assert_eq!(durations(&undone), vec![("P1".into(), 8), ("P2".into(), 16), ("P3".into(), 24), ("P5".into(), 40)]);
    let restored = ops[0]["restored_values"].as_array().unwrap();
    assert!(!restored.is_empty());
    for value in restored {
        assert_eq!(value["path"][0], json!("input"), "{value}");
        assert_eq!(value["path"][1], json!("activities"), "{value}");
        assert!(["P1", "P2", "P3"].contains(&value["path"][2]["id"].as_str().unwrap()), "{value}");
    }
    // A later edit to an unrelated added activity does not block it; a later edit that
    // rewrites a changed activity does.
    let edited = network(&shifted, json!([{"command":"upsert_activity_precise","previous_id":"P5","id":"P5","name":"Added P5","wbs":"ROOT","duration_hours":12,"activity_type":null}]));
    assert!(stage(&edited, undo.clone()).is_ok());
    let rewritten = network(&applied, json!([{"command":"upsert_activity_precise","previous_id":"P3","id":"P3","name":"Pour P3","wbs":"ROOT","duration_hours":24,"activity_type":null}]));
    assert!(stage(&rewritten, undo).err().unwrap().contains("undo refused"));
}

#[test]
fn durable_undo_follows_a_cut_move_and_restores_code_and_text_rows_by_key() {
    let s = setup();
    let (applied, _) = stage(&s, json!([{"command":"save_rule","rule":rule(),"replace":false},{"command":"apply_rule","id":"R1"}])).unwrap();
    // Cut-move A to another WBS under the same ID: A, its code row and its Text row move
    // to the end of their arrays.
    let options = json!({"relationships":false,"only_between":false,"resources":false,"assignment_codes":false,"activity_codes":false,
        "expenses":false,"steps":false,"specifications":false,"attributes":false,"documents":false,"risks":false});
    let moved = network(&applied, json!([{"command":"paste_activities","ids":["A"],"cut":true,"wbs":"ROOT","rows":[{"original":"A","proposed":"A"}],"options":options}]));
    assert_eq!(moved.document().input.activities.last().unwrap().id, "A");
    let (undone, _) = stage(&moved, json!([{"command":"undo_application","application":1}])).unwrap();
    let doc = undone.document();
    let a = doc.input.activities.iter().find(|a| a.id == "A").unwrap();
    assert_eq!((a.duration_hours.minutes(), a.wbs.as_str()), (480, "ROOT"), "duration restored, the later move kept");
    assert_eq!(doc.activity_names["A"], "Pour A");
    let rows = |values: &[Value], field: &str| {
        let mut v: Vec<(String, String)> = values.iter().map(|r| (r["activity_id"].as_str().unwrap().into(), r[field].as_str().unwrap().into())).collect();
        v.sort();
        v
    };
    assert_eq!(rows(&doc.activity_code_assignments, "value_id"), vec![("A".to_string(), "DESIGN".to_string())]);
    assert_eq!(rows(&doc.activity_udf_values, "text"), vec![("B".to_string(), "old".to_string()), ("C".to_string(), "old C".to_string())]);
    // Without the move, undo still restores the exact original document bytes.
    let (plain, _) = stage(&applied, json!([{"command":"undo_application","application":1}])).unwrap();
    let original = stage(&s, json!([{"command":"save_rule","rule":rule(),"replace":false}])).unwrap().0;
    assert_eq!(doc_bytes(&plain), doc_bytes(&original));
}

#[test]
fn rules_naming_missing_references_refuse_at_save_and_at_apply() {
    let mut s = setup();
    command(&mut s, json!({"command":"add_wbs","id":"SPARE","name":"Spare","parent":"ROOT"}));
    let named = |conditions: Value, then: Value| json!([{"command":"save_rule","replace":false,
        "rule":{"id":"REF","name":"References","match_mode":"all","conditions":conditions,"then":then}}]);
    let append = json!([{"field":"activity_name","operator":"append","value":"*"}]);
    let before = json!(s.state());
    for (conditions, then, needle) in [
        (json!([{"field":"wbs_id","operator":"equals","value":"NOPE"}]), append.clone(), "unknown WBS NOPE"),
        (json!([{"field":"wbs_id","operator":"not_equals","value":"NOPE"}]), append.clone(), "unknown WBS NOPE"),
        (json!([{"field":"wbs_id","operator":"within","value":"NOPE"}]), append.clone(), "unknown WBS NOPE"),
        (json!([{"field":"calendar_id","operator":"equals","value":"NOPE"}]), append.clone(), "unknown calendar NOPE"),
        (json!([{"field":"calendar_id","operator":"not_equals","value":"NOPE"}]), append.clone(), "unknown calendar NOPE"),
        (json!([{"field":"activity_code:PHASE","operator":"equals","value":"NOPE"}]), append.clone(), "unknown value NOPE of activity code PHASE"),
        (json!([{"field":"activity_code:PHASE","operator":"not_equals","value":"NOPE"}]), append.clone(), "unknown value NOPE of activity code PHASE"),
        (json!([{"field":"activity_code:NOPE","operator":"is_empty"}]), append.clone(), "unknown activity code NOPE"),
        (json!([{"field":"text_field:NOPE","operator":"is_empty"}]), append.clone(), "not a Text activity field"),
        (json!([]), json!([{"field":"wbs_id","operator":"set","value":"NOPE"}]), "unknown WBS NOPE"),
        (json!([]), json!([{"field":"calendar_id","operator":"set","value":"NOPE"}]), "unknown calendar NOPE"),
        (json!([]), json!([{"field":"activity_code:PHASE","operator":"set","value":"NOPE"}]), "unknown value NOPE"),
        (json!([]), json!([{"field":"activity_code:NOPE","operator":"clear"}]), "unknown activity code NOPE"),
    ] {
        let err = stage(&s, named(conditions, then)).err().unwrap();
        assert!(err.contains(needle), "{needle}: {err}");
    }
    assert_eq!(json!(s.state()), before, "refused saves publish nothing");
    // A rule saved while its WBS existed is checked again at apply.
    let (saved, _) = stage(&s, named(json!([{"field":"wbs_id","operator":"not_equals","value":"SPARE"}]), append)).unwrap();
    let mut gone = saved;
    command(&mut gone, json!({"command":"delete_wbs","id":"SPARE"}));
    let before = json!(gone.state());
    assert!(stage(&gone, json!([{"command":"apply_rule","id":"REF"}])).err().unwrap().contains("unknown WBS SPARE"));
    assert_eq!(json!(gone.state()), before);
}

fn issue(id: &str, link: &str) -> Value {
    json!({"command":"save_issue","replace":false,"issue":{"id":id,"title":"Linked","description":"","status":"open","activity_ids":[link]}})
}
/// The verify-23 HLD-SWAP starting state.
fn swap_base() -> Session {
    let mut s = Session::new(new_document("HSWAP", "Swap", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, hours) in [("X1", 8), ("X2", 16), ("X3", 4)] {
        command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    command(&mut s, json!({"command":"save_activity_code_definition","id":"TRADE","name":"Trade","max_length":10,"replace":false}));
    for v in ["CIV", "MEC"] {
        command(&mut s, json!({"command":"save_activity_code_value","code_id":"TRADE","value":{"id":v,"name":v,"description":""},"replace":false}));
    }
    command(&mut s, json!({"command":"assign_activity_code","activity_id":"X1","code_id":"TRADE","value_id":"CIV","replace":false}));
    command(&mut s, json!({"command":"save_activity_text_field","id":"NOTE","name":"Note","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_text","activity_id":"X1","field_id":"NOTE","text":"note x1","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_text","activity_id":"X2","field_id":"NOTE","text":"note x2","replace":false}));
    command(&mut s, issue("I-X", "X1"));
    s
}
fn same_rule() -> Value {
    json!([{"command":"save_rule","replace":false,"rule":{"id":"SAME","name":"Same values","match_mode":"any",
        "conditions":[{"field":"activity_id","operator":"equals","value":"X1"},{"field":"activity_id","operator":"equals","value":"X2"}],
        "then":[{"field":"original_duration_hours","operator":"set","value":"40"},{"field":"activity_code:TRADE","operator":"set","value":"MEC"},
                {"field":"text_field:NOTE","operator":"set","value":"same"}]}}])
}

/// verify-23 M1-R: after a renumber swap, a rotation or a cut move to a new ID, undo
/// restores each activity's own values (equal to a twin that got the same later edit
/// without the application) through Preview, Commit and reopen. Delete, and delete then
/// re-add under the same ID, refuse with zero writes and stay refused.
#[test]
fn undo_records_follow_activity_identity_through_swaps_cut_moves_and_deletes() {
    let temp = test_temp::TempDir::new();
    let undo = json!([{"command":"undo_application","application":1}]);
    let options = json!({"relationships":false,"only_between":false,"resources":false,"assignment_codes":false,"activity_codes":false,
        "expenses":false,"steps":false,"specifications":false,"attributes":false,"documents":false,"risks":false});
    let cases = [
        ("swap", json!([{"command":"renumber_activities","rows":[{"original":"X1","proposed":"X2"},{"original":"X2","proposed":"X1"}]}])),
        ("rotation", json!([{"command":"renumber_activities","rows":[{"original":"X1","proposed":"X2"},{"original":"X2","proposed":"X3"},{"original":"X3","proposed":"X1"}]}])),
        ("cut move", json!([{"command":"paste_activities","ids":["X1"],"cut":true,"wbs":"ROOT","rows":[{"original":"X1","proposed":"X9"}],"options":options}])),
    ];
    for (n, (label, edit)) in cases.into_iter().enumerate() {
        let mut w = sam_storage::Workspace::create(&temp.path().join(format!("identity-{n}.db"))).unwrap();
        let mut base = swap_base();
        base.save(&mut w).unwrap();
        let mut saved = stage(&base, same_rule()).unwrap().0;
        saved.save(&mut w).unwrap();
        let mut applied = stage(&saved, json!([{"command":"apply_rule","id":"SAME"}])).unwrap().0;
        applied.save(&mut w).unwrap();
        let twin = network(&saved, edit.clone());
        let mut moved = network(&applied, edit);
        moved.save(&mut w).unwrap();
        let (previewed, ops) = stage(&Session::open(&w, "HSWAP").unwrap(), undo.clone()).unwrap();
        let preview = gc::preview(&previewed, ops).unwrap();
        assert_eq!(doc_bytes(&previewed), doc_bytes(&twin), "{label}: undo restores each activity's own values");
        let (mut committed, again) = stage(&Session::open(&w, "HSWAP").unwrap(), undo.clone()).unwrap();
        assert_eq!(gc::preview(&committed, again).unwrap().preview_sha256, preview.preview_sha256, "{label}: Commit equals Preview");
        committed.save(&mut w).unwrap();
        assert_eq!(doc_bytes(&Session::open(&w, "HSWAP").unwrap()), doc_bytes(&twin), "{label}: reopened");
        if label == "swap" {
            let doc = previewed.document();
            assert_eq!(doc.activity_names["X2"], "Task X1");
            assert_eq!(durations(&previewed)[..2], [("X2".to_string(), 8), ("X1".to_string(), 16)], "rows keep their places; Task X1 is X2 with its 8 h");
            assert_eq!(doc.project_issues[0]["activity_ids"], json!(["X2"]), "I-X stays on Task X1");
            assert_eq!(doc.activity_code_assignments, vec![json!({"activity_id":"X2","code_id":"TRADE","kind":"sam_activity_code_assignment_v1","value_id":"CIV"})]);
        }
    }
    // HLD-REUSE: delete a changed activity, alone or with a new activity under its ID.
    let saved = stage(&swap_base(), same_rule()).unwrap().0;
    let all40 = json!({"id":"ALL40","name":"All 40","match_mode":"all","then":[{"field":"original_duration_hours","operator":"set","value":"40"}]});
    let (applied, _) = stage(&saved, json!([{"command":"save_rule","rule":all40,"replace":false},{"command":"apply_rule","id":"ALL40"}])).unwrap();
    for (label, batch) in [
        ("delete", json!([{"command":"delete_activity","id":"X3"}])),
        ("delete and re-add", json!([{"command":"delete_activity","id":"X3"}, added("X3", 40)])),
    ] {
        let deleted = network(&applied, batch);
        let before = json!(deleted.state());
        let err = stage(&deleted, undo.clone()).err().unwrap();
        assert!(err.contains("Activity X3 changed by global change application 1 no longer exists: it was deleted"), "{label}: {err}");
        assert_eq!(json!(deleted.state()), before, "{label}: refused undo publishes nothing");
        assert_eq!(gc::report(&deleted).unwrap()["undo_history"][0]["deleted_activity"], "X3", "{label}");
        // A later add of the same ID never revives the record.
        let readded = if label == "delete" { network(&deleted, json!([added("X3", 40)])) } else { deleted };
        assert!(stage(&readded, undo.clone()).err().unwrap().contains("no longer exists: it was deleted"), "{label}");
    }
    // Records this build cannot read make Activity ID changes and deletes refuse.
    let mut opaque = saved.state().clone();
    opaque.document.global_changes.push(json!({"kind":"future_global_change","payload":1}));
    let opaque = Session::from_persisted_state(opaque, saved.revision()).unwrap();
    for batch in [json!([{"command":"delete_activity","id":"X3"}]), json!([{"command":"renumber_activities","rows":[{"original":"X3","proposed":"X8"}]}])] {
        let request = serde_json::from_value(json!({"expected_revision":opaque.revision(),"changes":batch})).unwrap();
        let err = sam_commands::activity_network::stage(current(&opaque), &request).err().unwrap();
        assert!(err.contains("unrecognized global change records"), "{err}");
    }
}

// CONTROLS-006 part 1 (GLOBALCHANGE): expressions, date fields and weekday mapping. Written to be
// run in the end-of-build testing phase; the comparison is behaviour.
fn constrained() -> Session {
    let mut s = setup();
    command(&mut s, json!({"command":"start_on_or_after","id":"A","date":"2025-01-08 08:00"}));
    s
}
fn staged_after(s: &Session, rule: Value) -> Result<Session, String> {
    stage(s, json!([{"command":"save_rule","rule":rule,"replace":false},{"command":"apply_rule","id":"X1"}])).map(|r| r.0)
}
fn expression_rule(conditions: Value, then: Value) -> Value {
    json!({"id":"X1","name":"Expressions","match_mode":"all","conditions":conditions,"then":then})
}
fn activity(s: &Session, id: &str) -> sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap().clone()
}

#[test]
fn numeric_and_text_expressions_read_starting_values() {
    let s = setup();
    let rule = expression_rule(json!([{"field":"wbs_id","operator":"within","value":"FIELD"}]), json!([
        {"field":"original_duration_hours","operator":"expression","value":"[original_duration_hours] * 1.5 + 2"},
        {"field":"activity_name","operator":"expression","value":"LeftString([activity_name], 4) || \"-\" || RightString([activity_id], 1) || \" \" || SubString([activity_name], 6, 9)"},
        {"field":"text_field:NOTE","operator":"expression","value":"[text_field:NOTE] || \"!\""}]));
    let (staged, ops) = stage(&s, json!([{"command":"save_rule","rule":rule,"replace":false},{"command":"apply_rule","id":"X1"}])).unwrap();
    let rows = ops[1]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "A (DECK under FIELD) and B");
    assert_eq!(activity(&staged, "A").duration_hours.minutes(), 14 * 60);
    assert_eq!(activity(&staged, "B").duration_hours.minutes(), 8 * 60);
    assert_eq!(staged.document().activity_names["A"], "Pour-A A");
    assert_eq!(rows[1]["changes"][2], json!({"field":"text_field:NOTE","before":"old","after":"old!"}));
}

#[test]
fn date_fields_arithmetic_and_weekday_mapping() {
    let s = constrained();
    let rule = expression_rule(json!([{"field":"constraint_date","operator":"less_than","value":"2025-01-09 08:00"}]), json!([
        {"field":"constraint_date","operator":"expression","value":"[constraint_date] + 7"},
        {"field":"activity_name","operator":"expression","value":"\"Day \" || DayOfWeek([constraint_date])"}]));
    let staged = staged_after(&s, rule).unwrap();
    assert_eq!(activity(&staged, "A").constraints[0], json!({"kind":"sam_start_on_or_after_v1","date":"2025-01-15 08:00"}));
    assert_eq!(staged.document().activity_names["A"], "Day 3", "2025-01-08 is a Wednesday; SAM numbers Monday as 1");
    assert!(activity(&staged, "B").constraints.is_empty(), "no constraint, so the date condition is false");
    // A date can also be set from a literal and tested against blank actuals.
    let literal = expression_rule(json!([{"field":"actual_start","operator":"is_empty"},{"field":"constraint_date","operator":"equals","value":"2025-01-08 08:00"}]),
        json!([{"field":"constraint_date","operator":"set","value":"2025-02-03 08:00"}]));
    let staged = staged_after(&s, literal).unwrap();
    assert_eq!(activity(&staged, "A").constraints[0]["date"], "2025-02-03 08:00");
}

#[test]
fn applied_date_expression_is_undone_exactly() {
    let s = constrained();
    let rule = expression_rule(json!([]), json!([{"field":"constraint_date","operator":"expression","value":"[constraint_date] - 2"}]));
    let only_a = expression_rule(json!([{"field":"constraint_date","operator":"is_not_empty"}]), json!([{"field":"constraint_date","operator":"expression","value":"[constraint_date] - 2"}]));
    assert!(staged_after(&s, rule).is_err(), "an unconstrained activity in the Then branch refuses the whole apply");
    let staged = staged_after(&s, only_a).unwrap();
    assert_eq!(activity(&staged, "A").constraints[0]["date"], "2025-01-06 08:00");
    let (undone, _) = stage(&staged, json!([{"command":"undo_application","application":1}])).unwrap();
    assert_eq!(doc_bytes(&undone), doc_bytes(&s));
}

#[test]
fn expressions_refuse_inexact_blank_and_unknown_input_without_writes() {
    let s = constrained();
    let before = json!(s.state());
    let all = json!([]);
    let cases = [
        ("original_duration_hours", "1 / 3"),
        ("original_duration_hours", "[text_field:NOTE] + 1"),
        ("original_duration_hours", "\"abc\""),
        ("activity_name", "[text_field:NOTE]"),
        ("activity_name", "DayOfWeek([actual_start])"),
        // "[constraint_date] + 0.5" is exact decimal day arithmetic since B12 GC-3.
        ("constraint_date", "\"2025-01-08 08:00\""),
    ];
    for (field, text) in cases {
        let rule = expression_rule(all.clone(), json!([{"field":field,"operator":"expression","value":text}]));
        let rule = {
            let mut r = rule;
            r["conditions"] = json!([{"field":"wbs_id","operator":"equals","value":"DECK"}]);
            r
        };
        assert!(staged_after(&s, rule).is_err(), "{field} = {text} must refuse");
    }
    let save = |field: &str, operator: &str, text: &str| {
        stage(&s, json!([{"command":"save_rule","rule":expression_rule(all.clone(), json!([{"field":field,"operator":operator,"value":text}])),"replace":false}]))
    };
    assert!(save("activity_name", "expression", "Nope(1)").is_err(), "unknown function");
    assert!(save("activity_name", "expression", "[nonsense]").is_err(), "unknown field");
    assert!(save("activity_name", "expression", "SubString([activity_name], 1)").is_err(), "arity");
    assert!(save("activity_name", "expression", "[activity_name] ||").is_err(), "incomplete");
    // activity_id is assignable since the delivered Modify Activity IDs rule (gcspecs): a change that renames an activity.
    assert!(save("activity_id", "expression", "\"x\"").is_ok(), "activity_id can be assigned by the delivered rule's route");
    assert!(save("actual_start", "set", "2025-01-08 08:00").is_err(), "actual dates are read-only");
    assert!(save("text_field:MISSING", "expression", "\"x\"").is_err(), "an expression target Text field must exist");
    assert!(save("activity_name", "expression", "[text_field:MISSING]").is_err(), "a field an expression reads must exist");
    assert_eq!(json!(s.state()), before, "refusals write nothing");
}

// CONTROLS-006 part 2 (GC-UDF): `udf_field:` reads and writes the Indicator, Integer, Number, Start date and
// Finish date activity fields. Written to be run in the end-of-build testing phase; SAM's own specification,
// no comparison.
fn with_udfs() -> Session {
    let mut s = setup();
    command(&mut s, json!({"command":"save_activity_indicator_field","id":"RAG","name":"Rag","replace":false}));
    command(&mut s, json!({"command":"save_activity_integer_field","id":"CREW","name":"Crew","replace":false}));
    command(&mut s, json!({"command":"save_activity_number_field","id":"FACTOR","name":"Factor","replace":false}));
    command(&mut s, json!({"command":"save_activity_exact_field","id":"START","name":"Start","replace":false,"data_type":"start_date"}));
    command(&mut s, json!({"command":"save_activity_exact_field","id":"COST","name":"Cost","replace":false,"data_type":"cost"}));
    command(&mut s, json!({"command":"set_activity_field_indicator","activity_id":"A","field_id":"RAG","color":"red","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_indicator","activity_id":"B","field_id":"RAG","color":"green","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_integer","activity_id":"A","field_id":"CREW","integer":"4","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_integer","activity_id":"B","field_id":"CREW","integer":"-2","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_number","activity_id":"A","field_id":"FACTOR","number":"1.25","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_exact","activity_id":"A","field_id":"START","value":"2025-02-03 08:00","replace":false}));
    command(&mut s, json!({"command":"set_activity_field_exact","activity_id":"B","field_id":"START","value":"2025-01-03 08:00","replace":false}));
    s
}
fn udf_rule(conditions: Value, then: Value, otherwise: Value) -> Value {
    let mut r = json!({"id":"U1","name":"Activity fields","match_mode":"all","conditions":conditions,"then":then});
    if otherwise != json!([]) {
        r["else"] = otherwise;
    }
    r
}
fn udf_value(s: &Session, activity: &str, field: &str) -> Option<Value> {
    s.document().activity_udf_values.iter().find(|v| v["activity_id"] == activity && v["field_id"] == field).cloned()
}

#[test]
fn udf_fields_are_read_and_written_by_type_with_exact_preview_and_undo() {
    let s = with_udfs();
    let before = doc_bytes(&s);
    let rule = udf_rule(
        json!([{"field":"udf_field:CREW","operator":"greater_than","value":"-3"},{"field":"udf_field:RAG","operator":"not_equals","value":"green"}]),
        json!([
            {"field":"udf_field:RAG","operator":"set","value":"yellow"},
            {"field":"udf_field:CREW","operator":"add","value":"3"},
            {"field":"udf_field:FACTOR","operator":"subtract","value":"0.50"},
            {"field":"udf_field:START","operator":"set","value":"2025-03-03 08:00"}]),
        json!([{"field":"udf_field:RAG","operator":"clear"}]));
    let (staged, ops) = stage(&s, json!([{"command":"save_rule","rule":rule,"replace":false},{"command":"apply_rule","id":"U1"}])).unwrap();
    let rows = ops[1]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "A takes Then and B takes Else; C has no RAG value so Else changes nothing");
    assert_eq!(rows[0]["changes"], json!([
        {"field":"udf_field:RAG","before":"red","after":"yellow"},
        {"field":"udf_field:CREW","before":"4","after":"7"},
        {"field":"udf_field:FACTOR","before":"1.25","after":"0.75"},
        {"field":"udf_field:START","before":"2025-02-03 08:00","after":"2025-03-03 08:00"}]));
    assert_eq!(udf_value(&staged, "A", "RAG").unwrap()["color"], "yellow");
    assert_eq!(udf_value(&staged, "A", "CREW").unwrap()["integer"], "7");
    assert_eq!(udf_value(&staged, "A", "FACTOR").unwrap()["number"], "0.75");
    assert_eq!(udf_value(&staged, "A", "START").unwrap()["value"], "2025-03-03 08:00");
    assert!(udf_value(&staged, "B", "RAG").is_none(), "clear removes the value");
    assert_eq!(udf_value(&staged, "B", "CREW").unwrap()["integer"], "-2", "Else did not touch it");
    // Durable undo restores every field row exactly.
    let undone = stage(&staged, json!([{"command":"undo_application","application":1}])).unwrap().0;
    assert_eq!(doc_bytes(&undone), before);
}

#[test]
fn udf_conditions_order_numbers_exactly_and_dates_as_dates() {
    let s = with_udfs();
    let hit = |conditions: Value| {
        let rule = udf_rule(conditions, json!([{"field":"udf_field:RAG","operator":"set","value":"blue"}]), json!([]));
        let (_, ops) = stage(&s, json!([{"command":"save_rule","rule":rule,"replace":false},{"command":"apply_rule","id":"U1"}])).unwrap();
        ops[1]["rows"].as_array().unwrap().iter().map(|r| r["activity_id"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(hit(json!([{"field":"udf_field:CREW","operator":"less_than","value":"0"}])), ["B"], "-2 < 0 as numbers, not as text");
    assert_eq!(hit(json!([{"field":"udf_field:CREW","operator":"at_least","value":"4"}])), ["A"]);
    assert_eq!(hit(json!([{"field":"udf_field:FACTOR","operator":"greater_than","value":"1.24"}])), ["A"], "a blank Number is neither above nor below");
    assert_eq!(hit(json!([{"field":"udf_field:START","operator":"at_most","value":"2025-01-31 08:00"}])), ["B"]);
    assert_eq!(hit(json!([{"field":"udf_field:FACTOR","operator":"is_empty"},{"field":"wbs_id","operator":"equals","value":"FIELD"}])), ["B"]);
    assert_eq!(hit(json!([{"field":"udf_field:RAG","operator":"equals","value":"red"}])), ["A"]);
}

#[test]
fn udf_refusals_write_nothing() {
    let s = with_udfs();
    let before = json!(s.state());
    let then_rag = json!([{"field":"udf_field:RAG","operator":"set","value":"blue"}]);
    let save = |conditions: Value, then: Value| stage(&s, json!([{"command":"save_rule","rule":udf_rule(conditions, then, json!([])),"replace":false}]));
    assert!(save(json!([]), json!([{"field":"udf_field:MISSING","operator":"set","value":"x"}])).is_err(), "unknown field");
    assert!(save(json!([]), json!([{"field":"udf_field:NOTE","operator":"set","value":"x"}])).is_err(), "Text fields use text_field:");
    assert!(save(json!([]), json!([{"field":"udf_field:COST","operator":"set","value":"1.00"}])).is_err(), "Cost fields are not available");
    assert!(save(json!([{"field":"udf_field:COST","operator":"is_empty"}]), then_rag.clone()).is_err(), "Cost conditions too");
    assert!(save(json!([]), json!([{"field":"udf_field:RAG","operator":"set","value":"purple"}])).is_err(), "indicator colour");
    assert!(save(json!([]), json!([{"field":"udf_field:CREW","operator":"set","value":"04"}])).is_err(), "non-canonical integer");
    assert!(save(json!([]), json!([{"field":"udf_field:FACTOR","operator":"set","value":"1.5"}])).is_err(), "Number needs two decimals");
    assert!(save(json!([]), json!([{"field":"udf_field:START","operator":"set","value":"2025-03-03"}])).is_err(), "date needs a time");
    assert!(save(json!([]), json!([{"field":"udf_field:RAG","operator":"add","value":"1"}])).is_err(), "add on an indicator");
    assert!(save(json!([]), json!([{"field":"udf_field:START","operator":"subtract","value":"1"}])).is_err(), "subtract on a date");
    assert!(save(json!([]), json!([{"field":"udf_field:CREW","operator":"add","value":"0"}])).is_err(), "add zero");
    // Expressions write Integer, Number and date fields since B12 GC-3.
    assert!(save(json!([]), json!([{"field":"udf_field:CREW","operator":"expression","value":"1"}])).is_ok(), "expression into an Integer field");
    // Expressions read activity fields since B12 GC-3.
    assert!(save(json!([]), json!([{"field":"activity_name","operator":"expression","value":"[udf_field:CREW]"}])).is_ok(), "expressions read activity fields");
    assert!(save(json!([{"field":"udf_field:RAG","operator":"greater_than","value":"red"}]), then_rag.clone()).is_err(), "indicators do not order");
    assert!(save(json!([{"field":"udf_field:CREW","operator":"contains","value":"4"}]), then_rag).is_err(), "contains is for text");
    // An addition that leaves the local Integer range refuses the whole apply.
    let mut big = with_udfs();
    command(&mut big, json!({"command":"set_activity_field_integer","activity_id":"C","field_id":"CREW","integer":"9223372036854775807","replace":false}));
    let rule = udf_rule(json!([]), json!([{"field":"udf_field:CREW","operator":"add","value":"1"}]), json!([]));
    let sample = json!(big.state());
    assert!(stage(&big, json!([{"command":"save_rule","rule":rule,"replace":false},{"command":"apply_rule","id":"U1"}])).is_err(), "C overflows, so A and B are not changed either");
    assert_eq!(json!(big.state()), sample);
    // A blank value cannot be added to.
    let rule = udf_rule(json!([]), json!([{"field":"udf_field:FACTOR","operator":"add","value":"1.00"}]), json!([]));
    assert!(stage(&s, json!([{"command":"save_rule","rule":rule,"replace":false},{"command":"apply_rule","id":"U1"}])).is_err(), "B and C have no Number value");
    assert_eq!(json!(s.state()), before, "refusals write nothing");
}

#[test]
fn selected_global_change_replans_the_schedule_and_undoes_only_the_reviewed_rows() {
    let temp = test_temp::TempDir::new();
    let mut store = sam_storage::Workspace::create(&temp.path().join("selected.db")).unwrap();
    let mut session = setup();
    session.schedule().unwrap();
    session.save(&mut store).unwrap();
    let mut saved = stage(&session, json!([{"command":"save_rule","rule":rule(),"replace":false}])).unwrap().0;
    saved.save(&mut store).unwrap();
    let before = doc_bytes(&saved);
    let (_, all) = stage(&saved, json!([{"command":"apply_rule","id":"R1"}])).unwrap();
    let selected = all[0]["reviewed_rows"][0]["row_id"].clone();
    assert_eq!(selected, json!({"project_id":"GLOBAL","activity_id":"A"}));
    let subset = json!([{"command":"apply_rule","id":"R1","included_rows":[selected]}]);
    let mut request = request(&saved, subset);
    request.schedule = true;
    let (mut staged, operations) = gc::stage(current(&saved), &request).unwrap();
    let preview = gc::preview(&staged, operations).unwrap();
    let operation = &preview.global_change_report["operations"][0];
    assert_eq!(operation["excluded_rows"], 2);
    assert_eq!(operation["rows"][0]["wbs_code"], "DECK");
    assert_eq!(operation["reviewed_rows"][1]["included"], false);
    assert_eq!(operation["schedule_effect"]["calculated"], true);
    assert!(operation["schedule_effect"]["rows"].as_array().unwrap().iter().any(|row| row["activity_id"] == "A"));
    assert_eq!(doc_bytes(&Session::open(&store, "GLOBAL").unwrap()), before);

    let mut wrong = request.clone();
    wrong.changes = serde_json::from_value(json!([{"command":"apply_rule","id":"R1","included_rows":[
        {"project_id":"GLOBAL","activity_id":"B"}]}])).unwrap();
    let (other, operations) = gc::stage(current(&saved), &wrong).unwrap();
    assert_ne!(gc::preview(&other, operations).unwrap().preview_sha256, preview.preview_sha256);
    for rows in [json!([]), json!([selected,selected]), json!([{"project_id":"OTHER","activity_id":"A"}])] {
        assert!(stage(&saved, json!([{"command":"apply_rule","id":"R1","included_rows":rows}])).is_err());
    }
    staged.save(&mut store).unwrap();
    let reopened = Session::open(&store, "GLOBAL").unwrap();
    assert_eq!(json!(reopened.state()), json!(preview.project.state));
    assert!(gc::stage(current(&reopened), &request).is_err());
    let history = gc::history(reopened.document()).unwrap();
    assert_eq!(history[0].rows.len(), 1);
    assert_eq!(history[0].rows[0].key().map(|key| json!(key)), Some(selected));
    let mut undone = stage(&reopened, json!([{"command":"undo_application","application":1}])).unwrap().0;
    undone.save(&mut store).unwrap();
    assert_eq!(doc_bytes(&Session::open(&store, "GLOBAL").unwrap()), before);
}

#[test]
fn report_records_project_and_original_wbs_for_a_move() {
    for (project, leaf) in [("FIRST", "NORTH.A"), ("SECOND", "SOUTH.A")] {
        let mut session = Session::new(new_document(project, project, "2025-01-06 08:00").unwrap()).unwrap();
        command(&mut session, json!({"command":"add_wbs","id":leaf,"name":"Work","parent":"ROOT"}));
        task(&mut session, "A", 8, leaf);
        let (_, operations) = stage(&session, json!([
            {"command":"save_rule","replace":false,"rule":{"id":"MOVE","name":"Move","match_mode":"all",
                "then":[{"field":"wbs_id","operator":"set","value":"ROOT"}]}},
            {"command":"apply_rule","id":"MOVE"}
        ])).unwrap();
        let row = &operations[1]["rows"][0];
        assert_eq!((row["project_id"].as_str(), row["wbs_code"].as_str()), (Some(project), Some(leaf)));
        assert_eq!(row["changes"][0]["after"], "ROOT");
    }
}

/// The 25.12 release writes and accepts a global change whose Then is empty (capops4_tests_two.pcf): it saves, and applying it
/// reports that no activity would change (nothing is written).
#[test]
fn a_rule_with_an_empty_then_saves_and_applies_nothing() {
    let mut s = Session::new(new_document("EMPTY", "Empty", "2036-03-03 08:00").unwrap()).unwrap();
    task(&mut s, "A", 8, "ROOT");
    let empty = json!({"id":"E1","name":"Empty then","match_mode":"all","conditions":[{"field":"activity_name","operator":"contains","value":"Pour"}],"then":[],"else":[]});
    let (saved, _) = stage(&s, json!([{"command":"save_rule","rule":empty,"replace":false}])).expect("a rule with an empty Then saves");
    assert_eq!(gc::rules(saved.document()).unwrap().len(), 1);
    let refused = stage(&saved, json!([{"command":"apply_rule","id":"E1"}])).err().expect("nothing to apply");
    assert!(refused.contains("No activity would change"), "{refused}");
    assert_eq!(doc_bytes(&saved), { let (again, _) = stage(&s, json!([{"command":"save_rule","rule":empty,"replace":false}])).unwrap(); doc_bytes(&again) });
}

#[test]
fn several_rows_on_one_field_apply_in_order_and_read_another_field() {
    // The standard Modify window takes any number of Then rows on one field, each over the field itself and another field's
    // value (capops7, ROW89): each row reads what the one before left.
    let s = setup();
    let rule = expression_rule(json!([{"field":"wbs_id","operator":"within","value":"FIELD"}]), json!([
        {"field":"original_duration_hours","operator":"expression","value":"[original_duration_hours] + [remaining_duration_hours]"},
        {"field":"original_duration_hours","operator":"expression","value":"[original_duration_hours] + [remaining_duration_hours]"},
        {"field":"original_duration_hours","operator":"expression","value":"[original_duration_hours] + [actual_duration_hours]"}]));
    let (staged, ops) = stage(&s, json!([{"command":"save_rule","rule":rule,"replace":false},{"command":"apply_rule","id":"X1"}])).unwrap();
    let before = activity(&s, "A").duration_hours.minutes();
    // Remaining Duration of a not started activity is its original duration, read before any row changes it (the standard behaviour reads
    // the row as stored): 8 + 8 = 16, then 16 + 8 = 24; a not started activity has no Actual Duration.
    assert_eq!(before, 8 * 60);
    assert_eq!(activity(&staged, "A").duration_hours.minutes(), 24 * 60);
    let rows = ops[1]["rows"].as_array().unwrap();
    let a = rows.iter().find(|r| r["activity_id"] == "A").expect("row A");
    assert_eq!(a["changes"].as_array().unwrap().len(), 1, "one change per field: {a}");
}
