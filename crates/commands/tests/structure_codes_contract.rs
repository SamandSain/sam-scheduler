#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document, structure_codes as codes};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    codes::stage(
        sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap(),
)
}
fn project() -> Session {
    let mut s = Session::new(new_document("CODES", "Codes", "2027-02-01 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    command(&mut s, json!({"command":"add_resource","id":"R1","name":"Crew one","resource_type":"labor"}));
    command(&mut s, json!({"command":"add_resource","id":"R2","name":"Crew two","resource_type":"nonlabor"}));
    for (id, name) in [("ENG", "Engineer"), ("PM", "Planner")] {
        command(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":id,"name":name},"replace":false}}));
    }
    s
}
fn fresh(s: &Session) -> Session { Session::from_persisted_state(s.state().clone(), s.revision()).unwrap() }
fn subject_ids(subject: &str) -> (&'static str, &'static str) {
    match subject { "project" => ("CODES", "CODES"), "resource" => ("R1", "R2"), _ => ("ENG", "PM") }
}
fn dictionary(subject: &str) -> Value {
    json!([
        {"command":"save_code_type","subject":subject,"id":"REGION","name":"Region","max_length":8,"replace":false},
        {"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"N","name":"North","description":"Northern é 漢字"},"replace":false},
        {"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"N1","name":"North-1","description":"","parent_id":"N"},"replace":false},
        {"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"S","name":"South","description":"Southern"},"replace":false},
    ])
}

/// One lifecycle, run identically for project, resource and role codes.
#[test]
fn every_subject_previews_commits_reopens_renames_and_undoes_by_identity() {
    for subject in ["project", "resource", "role"] {
        let temp = test_temp::TempDir::new();
        let mut w = sam_storage::Workspace::create(&temp.path().join("codes.db")).unwrap();
        let mut s = project();
        s.save(&mut w).unwrap();
        let (first, second) = subject_ids(subject);
        let mut changes = dictionary(subject);
        changes.as_array_mut().unwrap().push(json!({"command":"assign_code","subject":subject,"subject_id":first,"code_id":"REGION","value_id":"N1","replace":false}));
        let staged = stage(&s, changes).unwrap();
        let preview = codes::preview(&staged).unwrap();
        assert!(s.document().structure_codes.is_empty(), "{subject}: Preview wrote nothing");
        assert_eq!(preview.codes_report["assignments"][0]["value_path"], json!(["N", "N1"]));
        assert_eq!(preview.codes_report["code_types"][0]["values"][1]["path"], json!(["N", "N1"]));
        assert_eq!(preview.codes_report["undo"]["available"], true);
        let mut committed = staged;
        committed.save(&mut w).unwrap();
        let reopened = Session::open(&w, "CODES").unwrap();
        assert_eq!(codes::report(&reopened).unwrap(), preview.codes_report, "{subject}: reopen equals Preview");
        let after_first = json!(reopened.document().structure_codes);

        // Rename the value and the code type and move the child: the assignment keeps naming
        // the same value by ID. Then (resource and role) assign the second subject.
        let mut renamed = stage(&reopened, json!([
            {"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"N1","name":"Nord-1","description":"renamed"},"replace":true},
            {"command":"save_code_type","subject":subject,"id":"REGION","name":"Area","max_length":8,"replace":true},
            {"command":"set_code_value_parent","subject":subject,"code_id":"REGION","id":"N1","parent_id":"S"},
        ])).unwrap();
        renamed.save(&mut w).unwrap();
        let mut latest_before = after_first;
        if subject != "project" {
            latest_before = json!(renamed.document().structure_codes);
            let mut second = stage(&Session::open(&w, "CODES").unwrap(), json!([{"command":"assign_code","subject":subject,"subject_id":second,"code_id":"REGION","value_id":"S","replace":false}])).unwrap();
            second.save(&mut w).unwrap();
            assert_eq!(codes::report(&second).unwrap()["assignments"][1]["subject_id"], second_id(subject));
        }
        let later = Session::open(&w, "CODES").unwrap();
        let report = codes::report(&later).unwrap();
        assert_eq!(report["assignments"][0]["subject_id"], first);
        assert_eq!(report["assignments"][0]["value_id"], "N1");
        assert_eq!(report["assignments"][0]["value_name"], "Nord-1");
        assert_eq!(report["assignments"][0]["code_name"], "Area");
        assert_eq!(report["assignments"][0]["value_path"], json!(["S", "N1"]));

        // Durable undo in a later process restores exactly the state before the latest batch.
        let mut undone = stage(&later, json!([{"command":"undo_latest"}])).unwrap();
        undone.save(&mut w).unwrap();
        let restored = Session::open(&w, "CODES").unwrap();
        let strip = |rows: Vec<Value>| -> Vec<Value> { rows.into_iter().filter(|row| row["kind"] != "sam_structure_code_undo_v1").collect() };
        assert_eq!(strip(restored.document().structure_codes.clone()), strip(serde_json::from_value(latest_before).unwrap()), "{subject}: undo restores by identity");
        assert!(restored.document().structure_codes.iter().all(|row| row["kind"] != "sam_structure_code_undo_v1"));
        assert!(stage(&restored, json!([{"command":"undo_latest"}])).err().unwrap().contains("No reviewed code change"));
    }
}

fn second_id(subject: &str) -> &'static str { subject_ids(subject).1 }

#[test]
fn secure_defaults_require_the_access_item_and_leave_existing_assignments_alone() {
    for subject in ["project", "resource", "role"] {
        let base = fresh(&project());
        let (first, second) = subject_ids(subject);
        let mut changes = dictionary(subject);
        changes[0]["secure"] = json!(true);
        changes.as_array_mut().unwrap().push(json!({"command":"set_code_default","subject":subject,"code_id":"REGION","value_id":"N1"}));
        let with_default = fresh(&stage(&base, changes).unwrap());
        assert!(base.document().structure_codes.is_empty());
        let apply = |id| json!([{"command":"apply_code_defaults","subject":subject,"subject_id":id}]);
        let request = serde_json::from_value(json!({"expected_revision":with_default.revision(),"changes":apply(first)})).unwrap();
        assert!(sam_commands::privilege_checks::secure_code_reason(with_default.document(), &request).is_some());
        let applied = fresh(&stage(&with_default, apply(first)).unwrap());
        assert_eq!(codes::report(&applied).unwrap()["assignments"][0]["value_id"], "N1");
        let chosen = fresh(&stage(&applied, json!([{"command":"assign_code","subject":subject,"subject_id":first,"code_id":"REGION","value_id":"S","replace":true}])).unwrap());
        let repeated = stage(&chosen, apply(first)).unwrap();
        assert!(!repeated.dirty());
        assert_eq!(codes::report(&repeated).unwrap()["assignments"][0]["value_id"], "S");
        if second != first {
            let filled = stage(&chosen, apply(second)).unwrap();
            assert_eq!(codes::report(&filled).unwrap()["assignments"][1]["value_id"], "N1");
        }
    }
}

#[test]
fn deletes_unknown_references_and_hierarchy_hazards_refuse_without_mutation() {
    let mut s = fresh(&project());
    let mut changes = dictionary("resource");
    for v in [dictionary("role"), dictionary("project")] { changes.as_array_mut().unwrap().extend(v.as_array().unwrap().clone()); }
    changes.as_array_mut().unwrap().extend([
        json!({"command":"assign_code","subject":"resource","subject_id":"R1","code_id":"REGION","value_id":"N1","replace":false}),
        json!({"command":"assign_code","subject":"role","subject_id":"ENG","code_id":"REGION","value_id":"S","replace":false}),
        json!({"command":"assign_code","subject":"project","subject_id":"CODES","code_id":"REGION","value_id":"N","replace":false}),
    ]);
    s = fresh(&stage(&s, changes).unwrap());
    let before = json!(s.state());
    let refused = |s: &mut Session, v: Value| {
        let error = s.execute(serde_json::from_value(v).unwrap()).err().unwrap();
        assert_eq!(json!(s.state()), before);
        error
    };
    assert!(refused(&mut s, json!({"command":"delete_resource","id":"R1"})).contains("resource code values"));
    assert!(refused(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"role:ENG"}})).contains("role code values"));
    // Unassigned subjects can still be deleted.
    let mut free = Session::from_persisted_state(s.state().clone(), s.revision()).unwrap();
    reviewed_seed::run(&mut free, json!({"command":"delete_resource","id":"R2"}));
    for (changes, message) in [
        (json!([{"command":"assign_code","subject":"resource","subject_id":"NOPE","code_id":"REGION","value_id":"N","replace":false}]), "Unknown resource NOPE"),
        (json!([{"command":"assign_code","subject":"role","subject_id":"eng","code_id":"REGION","value_id":"N","replace":false}]), "Unknown role eng"),
        (json!([{"command":"assign_code","subject":"project","subject_id":"OTHER","code_id":"REGION","value_id":"N","replace":false}]), "this project's ID"),
        (json!([{"command":"assign_code","subject":"resource","subject_id":"R2","code_id":"MISSING","value_id":"N","replace":false}]), "unknown code type MISSING"),
        (json!([{"command":"assign_code","subject":"resource","subject_id":"R2","code_id":"REGION","value_id":"n","replace":false}]), "unknown value n"),
        (json!([{"command":"assign_code","subject":"resource","subject_id":"R1","code_id":"REGION","value_id":"S","replace":false}]), "explicitly replace"),
        (json!([{"command":"remove_code_value","subject":"resource","code_id":"REGION","id":"N1"}]), "Clear or replace the assignments"),
        (json!([{"command":"remove_code_value","subject":"project","code_id":"REGION","id":"N"}]), "Clear or replace the assignments"),
        (json!([{"command":"remove_code_value","subject":"role","code_id":"REGION","id":"N"}]), "child code values"),
        (json!([{"command":"remove_code_type","subject":"role","id":"REGION"}]), "values explicitly"),
        (json!([{"command":"set_code_value_parent","subject":"role","code_id":"REGION","id":"N","parent_id":"N1"}]), "parent cycle"),
        (json!([{"command":"set_code_value_parent","subject":"role","code_id":"REGION","id":"N","parent_id":"MISSING"}]), "unknown parent value"),
        (json!([{"command":"save_code_type","subject":"role","id":"region","name":"Other","max_length":8,"replace":false}]), "Duplicate role code ID or name"),
        (json!([{"command":"save_code_value","subject":"resource","code_id":"REGION","value":{"id":"LONG","name":"TooLongXX","description":""},"replace":false}]), "exceeds maximum length 8"),
        (json!([{"command":"save_code_type","subject":"resource","id":"REGION","name":"Region","max_length":4,"replace":true}]), "exceeds maximum length 4"),
        (json!([{"command":"clear_code","subject":"resource","subject_id":"R2","code_id":"REGION"}]), "No resource code value"),
        // An invalid later change publishes no earlier change in the same batch.
        (json!([{"command":"clear_code","subject":"resource","subject_id":"R1","code_id":"REGION"},{"command":"remove_code_value","subject":"resource","code_id":"REGION","id":"MISSING"}]), "Unknown value MISSING"),
        (json!([{"command":"undo_latest"},{"command":"clear_code","subject":"resource","subject_id":"R1","code_id":"REGION"}]), "on its own"),
    ] {
        let error = stage(&s, changes).err().unwrap();
        assert!(error.contains(message), "{error} should contain {message}");
        assert_eq!(json!(s.state()), before);
    }
    // Clearing first makes the delete possible, as the refusal says.
    let cleared = stage(&s, json!([{"command":"clear_code","subject":"resource","subject_id":"R1","code_id":"REGION"}])).unwrap();
    let mut deleted = cleared;
    reviewed_seed::run(&mut deleted, json!({"command":"delete_resource","id":"R1"}));
    // Undo of the clear would name the deleted resource again, so it refuses.
    assert!(stage(&fresh(&deleted), json!([{"command":"undo_latest"}])).err().unwrap().contains("Undo cannot restore"));
    // Re-added with another stored record (here another type) also refuses; edited back to
    // the same stored record, Undo restores the value.
    reviewed_seed::run(&mut deleted, json!({"command":"add_resource","id":"R1","name":"Crew one","resource_type":"material"}));
    assert!(stage(&fresh(&deleted), json!([{"command":"undo_latest"}])).err().unwrap().contains("removed, replaced or edited"));
    reviewed_seed::run(&mut deleted, json!({"command":"edit_resource","id":"R1","name":"Crew one","resource_type":"labor"}));
    let undone = stage(&fresh(&deleted), json!([{"command":"undo_latest"}])).unwrap();
    assert_eq!(codes::report(&undone).unwrap()["assignments"][0]["subject_id"], "R1");
    // Editing an assigned resource after a code change blocks its Undo as well.
    let mut edited = fresh(&undone);
    let redo = stage(&edited, json!([{"command":"assign_code","subject":"resource","subject_id":"R1","code_id":"REGION","value_id":"S","replace":true}])).unwrap();
    edited = fresh(&redo);
    reviewed_seed::run(&mut edited, json!({"command":"edit_resource","id":"R1","name":"Crew renamed","resource_type":"labor"}));
    assert!(stage(&fresh(&edited), json!([{"command":"undo_latest"}])).err().unwrap().contains("removed, replaced or edited"));
}

#[test]
fn limits_are_refused_at_preview_with_the_largest_valid_case_accepted() {
    let s = fresh(&project());
    let types = |n: usize| -> Value { (0..n).map(|i| json!({"command":"save_code_type","subject":"resource","id":format!("T{i:02}"),"name":format!("Type {i}"),"max_length":20,"replace":false})).collect() };
    stage(&s, types(32)).unwrap();
    assert!(stage(&s, types(33)).err().unwrap().contains("at most 32 resource code types"));
    let mut values = vec![json!({"command":"save_code_type","subject":"project","id":"BIG","name":"Big","max_length":20,"replace":false})];
    values.extend((0..1000).map(|i| json!({"command":"save_code_value","subject":"project","code_id":"BIG","value":{"id":format!("V{i:04}"),"name":format!("Value {i}"),"description":""},"replace":false})));
    stage(&s, json!(values)).unwrap();
    values.push(json!({"command":"save_code_value","subject":"project","code_id":"BIG","value":{"id":"V1000","name":"Value 1000","description":""},"replace":false}));
    assert!(stage(&s, json!(values)).err().unwrap().contains("at most 1000"));
    let id40 = "I".repeat(40);
    stage(&s, json!([{"command":"save_code_type","subject":"role","id":id40,"name":"N".repeat(256),"max_length":255,"replace":false},
        {"command":"save_code_value","subject":"role","code_id":id40,"value":{"id":"V","name":"é".repeat(255),"description":"d".repeat(2048)},"replace":false}])).unwrap();
    for (bad, message) in [
        (json!({"command":"save_code_type","subject":"role","id":"I".repeat(41),"name":"N","max_length":1,"replace":false}), "1-40 ASCII"),
        (json!({"command":"save_code_type","subject":"role","id":"X","name":"N".repeat(257),"max_length":1,"replace":false}), "1..256 bytes"),
        (json!({"command":"save_code_type","subject":"role","id":"X","name":"N","max_length":256,"replace":false}), "1..255"),
        (json!({"command":"save_code_type","subject":"role","id":"X","name":"N","max_length":0,"replace":false}), "1..255"),
    ] {
        assert!(stage(&s, json!([bad])).err().unwrap().contains(message), "{message}");
    }
    let code = json!({"command":"save_code_type","subject":"role","id":"X","name":"N","max_length":255,"replace":false});
    assert!(stage(&s, json!([code, {"command":"save_code_value","subject":"role","code_id":"X","value":{"id":"V","name":"é".repeat(256),"description":""},"replace":false}])).err().unwrap().contains("exceeds maximum length 255"));
    assert!(stage(&s, json!([code, {"command":"save_code_value","subject":"role","code_id":"X","value":{"id":"V","name":"v","description":"d".repeat(2049)},"replace":false}])).err().unwrap().contains("0..2048 bytes"));
}

#[test]
fn generic_commands_admission_recovery_and_retained_source_refuse() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("admission.db")).unwrap();
    // No command file or generic route can carry the reviewed batch.
    assert!(serde_json::from_value::<Command>(json!({"command":"edit_structure_codes","changes":[]})).is_err());
    assert!(serde_json::from_value::<codes::Request>(json!({"expected_revision":0,"changes":[],"future":true})).is_err());
    let mut s = project();
    s.save(&mut w).unwrap();
    let plain = s.revision();
    let mut coded = stage(&s, json!([{"command":"save_code_type","subject":"project","id":"P","name":"Phase","max_length":4,"replace":false},
        {"command":"save_code_value","subject":"project","code_id":"P","value":{"id":"P1","name":"One","description":""},"replace":false},
        {"command":"assign_code","subject":"project","subject_id":"CODES","code_id":"P","value_id":"P1","replace":false}])).unwrap();
    coded.save(&mut w).unwrap();
    // Sam JSON export keeps the records; importing them is refused.
    let export = temp.path().join("codes.json");
    coded.export_project(&export).unwrap();
    assert!(std::fs::read_to_string(&export).unwrap().contains("sam_structure_code_type_v1"));
    assert!(sam_commands::import_project(&export).err().unwrap().contains("reviewed codes workflow"));
    // Recovery may not change the code records; recovering the head itself may.
    assert!(Session::recover(&w, "CODES", plain).err().unwrap().contains("Recovery would change"));
    let mut open = Session::open(&w, "CODES").unwrap();
    let state = json!(open.state());
    assert!(open.restore(&w, plain).err().unwrap().contains("Recovery would change"));
    assert_eq!(json!(open.state()), state);
    Session::recover(&w, "CODES", coded.revision()).unwrap();
    // A baseline captured with codes cannot become a new project.
    let id = open.capture_baseline("With codes").unwrap();
    let saved = open.save(&mut w).unwrap();
    let ledger = w.history("CODES").unwrap().len();
    assert!(Session::restore_baseline_project(&mut w, "CODES", saved, &id, "COPY").err().unwrap().contains("reviewed codes workflow"));
    assert_eq!(w.history("CODES").unwrap().len(), ledger);
    assert!(w.list().unwrap().iter().all(|p| p.id != "COPY"));
    // Unrecognized records are retained and block editing and resource deletes.
    let mut doc = new_document("OPAQUE", "Opaque", "2027-02-01 08:00").unwrap();
    doc.structure_codes.push(json!({"kind":"future_code","keep":true}));
    let mut opaque = Session::new(doc).unwrap();
    command(&mut opaque, json!({"command":"add_resource","id":"R","name":"R","resource_type":"labor"}));
    let mut opaque = fresh(&opaque);
    let before = json!(opaque.state());
    assert!(stage(&opaque, json!([{"command":"save_code_type","subject":"role","id":"X","name":"X","max_length":2,"replace":false}])).err().unwrap().contains("Unrecognized"));
    assert!(opaque.execute(serde_json::from_value(json!({"command":"delete_resource","id":"R"})).unwrap()).err().unwrap().contains("Unrecognized"));
    assert_eq!(json!(opaque.state()), before);
}

// ---- Enterprise code dictionary (STRUCTURE-005/006/007 part 1) ----

fn enterprise_request(revision: i64, types: Value) -> codes::enterprise::Request {
    serde_json::from_value(json!({"change": {"expected_revision": revision, "types": types}})).unwrap()
}
fn enterprise_types(subject: &str) -> Value {
    json!([{"subject": subject, "id": "REGION", "name": "Region", "max_length": 8, "values": [
        {"id": "N", "name": "North", "description": "Northern"},
        {"id": "N1", "name": "North-1", "description": "", "parent_id": "N"},
        {"id": "S", "name": "South", "description": ""},
    ]}])
}
fn commit_enterprise(w: &mut sam_storage::Workspace, request: codes::enterprise::Request) -> Result<sam_domain::enterprise_codes::Saved, String> {
    let preview = codes::enterprise::preview(w, &request)?;
    codes::enterprise::commit(w, sam_commands::lan::PreviewCommit { request, preview_sha256: preview.preview_sha256 })
}
fn stage_enterprise(s: &Session, saved: &sam_domain::enterprise_codes::Saved, changes: Value) -> Result<Session, String> {
    codes::stage_with(
        sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap(),
        Some(saved),
)
}

#[test]
fn enterprise_dictionary_previews_commits_reopens_and_refuses_stale_or_invalid_changes() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("enterprise.db")).unwrap();
    assert_eq!(w.enterprise_codes().unwrap().revision, 0, "a workspace that never saved one reads the empty dictionary");
    let request = enterprise_request(0, enterprise_types("resource"));
    let preview = codes::enterprise::preview(&w, &request).unwrap();
    assert_eq!(w.enterprise_codes().unwrap().revision, 0, "Preview writes nothing");
    assert!(preview.lines.iter().any(|line| line.contains("Add resource code type REGION")));
    // A different Preview identity is refused and saves nothing.
    let wrong = sam_commands::lan::PreviewCommit { request: request.clone(), preview_sha256: "0".repeat(64) };
    assert!(codes::enterprise::commit(&mut w, wrong).is_err());
    assert_eq!(w.enterprise_codes().unwrap().revision, 0);
    let saved = commit_enterprise(&mut w, request.clone()).unwrap();
    assert_eq!(saved.revision, 1);
    drop(w);
    let w = sam_storage::Workspace::open(&temp.path().join("enterprise.db")).unwrap();
    assert_eq!(w.enterprise_codes().unwrap(), saved, "reopen equals what was committed");
    // The same request is now stale; an identical dictionary is not a change; invalid dictionaries refuse.
    assert!(codes::enterprise::preview(&w, &request).unwrap_err().contains("revision 1"));
    assert!(codes::enterprise::preview(&w, &enterprise_request(1, enterprise_types("resource"))).unwrap_err().contains("already holds"));
    let duplicate = json!([enterprise_types("role")[0].clone(), enterprise_types("role")[0].clone()]);
    assert!(codes::enterprise::preview(&w, &enterprise_request(1, duplicate)).is_err());
    let mut with_parent_cycle = enterprise_types("role");
    with_parent_cycle[0]["values"][0]["parent_id"] = json!("N1");
    assert!(codes::enterprise::preview(&w, &enterprise_request(1, with_parent_cycle)).is_err());
    let mut colored = enterprise_types("project");
    colored[0]["values"][0]["color"] = json!("#112233");
    assert!(codes::enterprise::preview(&w, &enterprise_request(1, colored)).is_err());
    // A second revision names its differences in words.
    let mut changed = enterprise_types("resource");
    changed[0]["values"].as_array_mut().unwrap().pop();
    changed[0]["secure"] = json!(true);
    let next = codes::enterprise::preview(&w, &enterprise_request(1, changed)).unwrap();
    assert!(next.lines.iter().any(|line| line.contains("Remove value S")));
    assert!(next.lines.iter().any(|line| line.contains("Mark secure")));
}

#[test]
fn a_project_copies_an_enterprise_type_and_a_later_copy_follows_the_enterprise_change() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("copy.db")).unwrap();
    let saved = commit_enterprise(&mut w, enterprise_request(0, enterprise_types("role"))).unwrap();
    let mut s = project();
    s.save(&mut w).unwrap();

    // Without the dictionary, or for an unknown type, the change refuses and writes nothing.
    assert!(stage(&s, json!([{"command":"use_enterprise_code_type","subject":"role","id":"REGION"}])).is_err());
    assert!(stage_enterprise(&s, &saved, json!([{"command":"use_enterprise_code_type","subject":"role","id":"NOPE"}])).is_err());

    let mut copied = stage_enterprise(&s, &saved, json!([
        {"command":"use_enterprise_code_type","subject":"role","id":"REGION"},
        {"command":"assign_code","subject":"role","subject_id":"ENG","code_id":"REGION","value_id":"N1","replace":false},
    ])).unwrap();
    copied.save(&mut w).unwrap();
    let opened = Session::open(&w, "CODES").unwrap();
    let report = codes::report_with_enterprise(&opened, &saved).unwrap();
    assert_eq!(report["code_types"][0]["values"][1]["path"], json!(["N", "N1"]));
    assert_eq!(report["enterprise"]["types"][0]["state"], "same");

    // The enterprise type changes (N1 leaves, S gains a child T); the project is untouched until it copies again.
    let mut later = enterprise_types("role");
    later[0]["values"] = json!([
        {"id": "N", "name": "North", "description": "Northern"},
        {"id": "S", "name": "South", "description": ""},
        {"id": "T", "name": "Tail", "description": "", "parent_id": "S"},
    ]);
    let saved2 = commit_enterprise(&mut w, enterprise_request(1, later)).unwrap();
    let report = codes::report_with_enterprise(&opened, &saved2).unwrap();
    assert_eq!(report["enterprise"]["types"][0]["state"], "differs");
    // N1 is still assigned, so copying again refuses until the assignment is cleared.
    assert!(stage_enterprise(&opened, &saved2, json!([{"command":"use_enterprise_code_type","subject":"role","id":"REGION"}])).is_err());
    let mut again = stage_enterprise(&opened, &saved2, json!([
        {"command":"clear_code","subject":"role","subject_id":"ENG","code_id":"REGION"},
        {"command":"use_enterprise_code_type","subject":"role","id":"REGION"},
    ])).unwrap();
    again.save(&mut w).unwrap();
    let opened = Session::open(&w, "CODES").unwrap();
    let report = codes::report_with_enterprise(&opened, &saved2).unwrap();
    assert_eq!(report["enterprise"]["types"][0]["state"], "same");
    assert_eq!(report["code_types"][0]["values"].as_array().unwrap().len(), 3);
    assert_eq!(report["undo"]["available"], true, "the copy is one reviewed change with durable undo");
}

#[test]
fn copying_a_secure_enterprise_type_needs_the_secure_item_and_a_removed_enterprise_type_leaves_projects_alone() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("secure.db")).unwrap();
    let mut types = enterprise_types("resource");
    types[0]["secure"] = json!(true);
    let saved = commit_enterprise(&mut w, enterprise_request(0, types)).unwrap();
    let request: codes::Request = serde_json::from_value(json!({"expected_revision": 1, "changes": [
        {"command":"use_enterprise_code_type","subject":"resource","id":"REGION"}]})).unwrap();
    assert!(codes::enterprise_secure_reason(&saved, &request).unwrap().contains("secure enterprise resource code type REGION"));
    let mut s = project();
    s.save(&mut w).unwrap();
    let mut copied = stage_enterprise(&s, &saved, json!([{"command":"use_enterprise_code_type","subject":"resource","id":"REGION"}])).unwrap();
    copied.save(&mut w).unwrap();
    let opened = Session::open(&w, "CODES").unwrap();
    assert_eq!(codes::report(&opened).unwrap()["code_types"][0]["secure"], true, "the project copy keeps the secure mark");
    // Removing the type from the enterprise dictionary does not touch the project; it is now project-only.
    let emptied = commit_enterprise(&mut w, enterprise_request(1, json!([]))).unwrap();
    let report = codes::report_with_enterprise(&opened, &emptied).unwrap();
    assert_eq!(report["enterprise"]["types"][0]["state"], "project_only");
}

// ---- Desktop copy of an enterprise type (CODES-DESK, STRUCTURE-005/006/007) ----

#[test]
fn the_desktop_copy_helper_stages_the_same_result_as_the_reviewed_use_change() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("desktop-copy.db")).unwrap();
    let saved = commit_enterprise(&mut w, enterprise_request(0, enterprise_types("resource"))).unwrap();
    let s = project();
    // An unknown type refuses in words; a known one yields ordinary changes (no use_enterprise_code_type).
    assert!(codes::enterprise_copy_changes(s.document(), &saved, sam_domain::structure_codes::Subject::Resource, "NOPE").unwrap_err().contains("NOPE"));
    let changes = codes::enterprise_copy_changes(s.document(), &saved, sam_domain::structure_codes::Subject::Resource, "REGION").unwrap();
    assert!(!changes.is_empty());
    assert!(!changes.iter().any(|c| matches!(c, codes::Change::UseEnterpriseCodeType { .. })));
    let mut by_helper = fresh(&s);
    by_helper.execute(Command::EditStructureCodes { changes }).unwrap();
    let by_use = stage_enterprise(&s, &saved, json!([{"command":"use_enterprise_code_type","subject":"resource","id":"REGION"}])).unwrap();
    let helper_types = sam_domain::structure_codes::Codes::read(by_helper.document()).unwrap().types;
    let use_types = sam_domain::structure_codes::Codes::read(by_use.document()).unwrap().types;
    assert_eq!(helper_types, use_types);
    assert_eq!(helper_types[0].values.len(), 3);
}
