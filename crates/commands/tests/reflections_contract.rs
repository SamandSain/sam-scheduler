mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, lan::ProjectRevision, new_document, reflections as rf};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    s.allow_direct_family_editing();
    let before=sam_commands::lan::ProjectRevision{revision:s.revision(),state:s.state().clone()};
    let command=serde_json::from_value(v.clone()).unwrap();
    match s.execute(command) {
        Ok(())=>{},
        Err(e) if e==sam_commands::resource_local_review::REVIEW_REQUIRED => {
            let r=serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[v],"schedule":false})).unwrap();
            *s=sam_commands::resource_network::stage(before,&r).unwrap();
        },
        Err(e)=>panic!("{v}: {e}"),
    }
}
fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    rf::stage(current(s), &serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap())
}
fn bytes(s: &Session) -> Vec<u8> {
    serde_json::to_vec(s.state()).unwrap()
}
fn report(s: &Session) -> Value {
    rf::report(s).unwrap()
}
fn change<'a>(r: &'a Value, id: &str) -> &'a Value {
    r["changes"].as_array().unwrap().iter().find(|c| c["change"] == id).unwrap_or_else(|| panic!("no change {id} in {}", r["changes"]))
}
fn ids(r: &Value) -> Vec<String> {
    r["changes"].as_array().unwrap().iter().map(|c| c["change"].as_str().unwrap().to_owned()).collect()
}
fn activity<'a>(s: &'a Session, id: &str) -> &'a sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap_or_else(|| panic!("no activity {id}"))
}
fn ledger(s: &Session, side: &str, kind: &str, token: &str) -> Value {
    s.state().reflections[0][side][kind][token].clone()
}
fn edit(commands: Value) -> Value {
    json!({"command":"edit_reflection","commands":commands})
}
fn merge(select: Value, rules: Value) -> Value {
    json!({"command":"merge_reflection","select":select,"resolutions":rules})
}

/// FIELD and OFFICE; A, B in FIELD, C in OFFICE; resources L, N; code PHASE (V1, V2) with A=V1;
/// issue I1 owned by L linking A; issue I2 linking C.
fn project(w: &mut sam_storage::Workspace) -> Session {
    let mut s = Session::new(new_document("RF", "Reflections", "2025-01-06 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}),
        json!({"command":"add_wbs","id":"OFFICE","name":"Office","parent":"ROOT"}),
        json!({"command":"add_wbs","id":"SPARE","name":"Spare","parent":"ROOT"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Alpha","wbs":"FIELD","duration_hours":8}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Bravo","wbs":"FIELD","duration_hours":16}),
        json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"Charlie","wbs":"OFFICE","duration_hours":4}),
        json!({"command":"link","predecessor":"A","successor":"B"}),
        json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource","id":"N","name":"Pump","resource_type":"nonlabor"}),
        json!({"command":"save_activity_code_definition","id":"PHASE","name":"Phase","max_length":8,"replace":false}),
        json!({"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V1","name":"One","description":""},"replace":false}),
        json!({"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V2","name":"Two","description":""},"replace":false}),
        json!({"command":"assign_activity_code","activity_id":"A","code_id":"PHASE","value_id":"V1","replace":false}),
        json!({"command":"save_issue","issue":{"id":"I1","title":"Access","description":"","status":"open","owner_resource_id":"L","activity_ids":["A"]},"replace":false}),
        json!({"command":"save_issue","issue":{"id":"I2","title":"Permit","description":"","status":"open","activity_ids":["C"]},"replace":false}),
    ] {
        command(&mut s, v);
    }
    s.save(w).unwrap();
    s
}

#[test]
fn create_edit_merge_by_identity_with_conflicts_and_undo() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("rf.db")).unwrap();
    let s = project(&mut w);
    let saved = bytes(&s);
    assert!(report(&s)["reflection"].is_null());

    // Create: Preview writes nothing, changes only the reflection, and lists no changes.
    let mut created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"What if"}])).unwrap();
    let preview = rf::preview(&created).unwrap();
    assert_eq!(bytes(&Session::open(&w, "RF").unwrap()), saved, "preview writes nothing");
    assert_eq!(rf::preview(&stage(&s, json!([{"command":"create_reflection","id":"R1","name":"What if"}])).unwrap()).unwrap().preview_sha256, preview.preview_sha256);
    assert_eq!(serde_json::to_value(&created.state().document).unwrap(), serde_json::to_value(&s.state().document).unwrap());
    assert_eq!(preview.reflection_report["counts"]["changes"], 0);
    created.save(&mut w).unwrap();
    let reopened = Session::open(&w, "RF").unwrap();
    assert_eq!(bytes(&reopened), serde_json::to_vec(&preview.project.state).unwrap(), "commit equals preview after reopen");

    // Edit the reflection: swap A and B by renumber, rename A, lengthen B, assign V2 to C,
    // retitle I1, add a WBS and an activity in it, delete the empty SPARE WBS.
    let edits = json!([
        {"command":"renumber_activities","rows":[{"original":"A","proposed":"B"},{"original":"B","proposed":"A"}]},
        {"command":"upsert_activity","previous_id":"B","id":"B","name":"Alpha 2","wbs":"FIELD","duration_hours":8},
        {"command":"upsert_activity","previous_id":"A","id":"A","name":"Bravo","wbs":"FIELD","duration_hours":24},
        {"command":"assign_activity_code","activity_id":"C","code_id":"PHASE","value_id":"V2","replace":false},
        {"command":"save_issue","issue":{"id":"I1","title":"Site access","description":"","status":"open","owner_resource_id":"L","activity_ids":["B"]},"replace":true},
        {"command":"add_wbs","id":"NEW","name":"New","parent":"FIELD"},
        {"command":"upsert_activity","previous_id":null,"id":"D","name":"Delta","wbs":"NEW","duration_hours":2},
        {"command":"delete_wbs","id":"SPARE"}
    ]);
    let mut edited = stage(&reopened, json!([edit(edits.clone())])).unwrap();
    assert_eq!(serde_json::to_value(&edited.state().document).unwrap(), serde_json::to_value(&reopened.state().document).unwrap(), "editing the reflection never touches the source");
    assert_eq!(ledger(&edited, "reflection_ids", "activity", "A"), "B", "token A follows the swap");
    assert_eq!(ledger(&edited, "reflection_ids", "activity", "B"), "A");
    assert_eq!(ledger(&edited, "reflection_ids", "wbs", "SPARE"), Value::Null);
    let r = report(&edited);
    for id in ["activity:A:id", "activity:A:name", "activity:B:id", "activity:B:duration_hours", "assignment:C/PHASE", "issue:I1:title", "wbs:+NEW", "activity:+D", "wbs:SPARE"] {
        assert_eq!(change(&r, id)["state"], "clean", "{id}: {r}");
    }
    assert!(!ids(&r).contains(&"issue:I1:activities".to_owned()), "the link follows the swap by identity: {r}");
    assert!(!ids(&r).contains(&"assignment:A/PHASE:value".to_owned()), "the assignment follows A by identity");
    // Non-reflection commands are refused inside a reflection.
    // Relationships are reflection edits since REFLECT-MERGE-1; a summary is not.
    let refused = stage(&reopened, json!([edit(json!([{"command":"clear_summary"}]))])).err().unwrap();
    assert!(refused.contains("is not a reflection edit in this profile"), "{refused}");
    edited.save(&mut w).unwrap();

    // Meanwhile the source: cut-paste C to C9 (identity follows), rename A (a conflict), rename B (no conflict),
    // and an in-session renumber that Undo reverses together with the ledger.
    let mut source = Session::open(&w, "RF").unwrap();
    command(&mut source, json!({"command":"paste_activities","ids":["C"],"cut":true,"wbs":"OFFICE","rows":[{"original":"C","proposed":"C9"}],"options":{}}));
    assert_eq!(ledger(&source, "source_ids", "activity", "C"), "C9");
    command(&mut source, json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"X"}]}));
    assert_eq!(ledger(&source, "source_ids", "activity", "A"), "X");
    assert!(source.undo());
    assert_eq!(ledger(&source, "source_ids", "activity", "A"), "A", "Undo restores the ledger by identity");
    command(&mut source, json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Alpha source","wbs":"FIELD","duration_hours":8}));
    command(&mut source, json!({"command":"upsert_activity","previous_id":"B","id":"B","name":"Bravo source","wbs":"FIELD","duration_hours":16}));
    source.save(&mut w).unwrap();
    let source = Session::open(&w, "RF").unwrap();
    let r = report(&source);
    let name = change(&r, "activity:A:name");
    assert_eq!((name["state"].as_str(), name["conflict"].as_str()), (Some("conflict"), Some("changed_in_source")), "{r}");
    assert_eq!(name["source"], "Alpha source");
    assert_eq!(change(&r, "assignment:C/PHASE")["state"], "clean", "C9 is token C");
    assert_eq!(r["counts"]["conflicts"], 1);

    // Selection is explicit; conflicts need a stated rule.
    let all: Vec<String> = ids(&r);
    let missing = stage(&source, json!([merge(json!(all), json!({}))])).err().unwrap();
    assert!(missing.contains("state the rule") && missing.contains("activity:A:name"), "{missing}");
    for (select, rules, needle) in [
        (json!([]), json!({}), "Select at least one change"),
        (json!(["activity:Z:name"]), json!({}), "Unknown change"),
        (json!(["issue:I1:title", "issue:I1:title"]), json!({}), "selected twice"),
        (json!(["issue:I1:title"]), json!({"issue:I1:title":"reflection"}), "has no conflict"),
        (json!(["issue:I1:title"]), json!({"activity:A:name":"reflection"}), "not a selected change"),
    ] {
        let error = stage(&source, json!([merge(select, rules)])).err().unwrap();
        assert!(error.contains(needle), "{needle}: {error}");
    }
    // Merge everything, the conflict resolved by the reflection value.
    let mut merged = stage(&source, json!([merge(json!(all), json!({"activity:A:name":"reflection"}))])).unwrap();
    let p = rf::preview(&merged).unwrap();
    assert_eq!(p.reflection_report["reflection"]["status"], "merged");
    // Token A (source ID A) now carries the reflection's ID B and name; token B the reverse.
    let a = activity(&merged, "B");
    assert_eq!(a.duration_hours, activity(&source, "A").duration_hours, "token A keeps its own duration");
    assert_eq!(merged.document().activity_names["B"], "Alpha 2");
    assert_eq!(merged.document().activity_names["A"], "Bravo source", "token B keeps the source's own name change");
    assert_eq!(serde_json::to_value(activity(&merged, "A").duration_hours).unwrap(), json!(serde_json::to_value(sam_domain::schedule::Hours::from_whole(24)).unwrap()));
    assert!(merged.document().input.relationships.iter().any(|r| r.predecessor == "B" && r.successor == "A"), "the A->B link follows identity");
    let codes: Vec<Value> = merged.document().activity_code_assignments.clone();
    assert!(codes.iter().any(|c| c["activity_id"] == "B" && c["value_id"] == "V1"), "A's code follows its record: {codes:?}");
    assert!(codes.iter().any(|c| c["activity_id"] == "C9" && c["value_id"] == "V2"), "the reflection's C assignment lands on C9: {codes:?}");
    let issue = merged.document().project_issues.iter().find(|i| i["id"] == "I1").unwrap();
    assert_eq!((issue["title"].as_str(), issue["activity_ids"].clone()), (Some("Site access"), json!(["B"])));
    assert!(activity(&merged, "D").wbs == "NEW" && merged.document().wbs_names["NEW"] == "New");
    assert!(!merged.document().wbs_names.contains_key("SPARE"));
    merged.save(&mut w).unwrap();
    let after_merge = Session::open(&w, "RF").unwrap();
    assert_eq!(bytes(&after_merge), serde_json::to_vec(&p.project.state).unwrap());
    assert!(report(&after_merge)["merge"]["undo_available"].as_bool().unwrap());
    // A merged reflection is read-only.
    assert!(stage(&after_merge, json!([edit(json!([{"command":"delete_wbs","id":"NEW"}]))])).err().unwrap().contains("already merged"));

    // Undo merge restores the exact source document and reopens the reflection.
    let mut undone = stage(&after_merge, json!([{"command":"undo_merge"}])).unwrap();
    assert_eq!(serde_json::to_value(&undone.state().document).unwrap(), serde_json::to_value(&source.state().document).unwrap());
    assert_eq!(undone.state().reflections, source.state().reflections, "the ledger returns to its pre-merge state");
    assert_eq!(report(&undone)["counts"]["conflicts"], 1);
    undone.save(&mut w).unwrap();
    // Undo merge is refused once the source changed after the merge.
    let mut later = Session::open(&w, "RF").unwrap();
    let mut remerged = stage(&later, json!([merge(json!(["issue:I1:title"]), json!({}))])).unwrap();
    remerged.save(&mut w).unwrap();
    later = Session::open(&w, "RF").unwrap();
    command(&mut later, json!({"command":"upsert_activity","previous_id":"C9","id":"C9","name":"Charlie 9","wbs":"OFFICE","duration_hours":4}));
    later.save(&mut w).unwrap();
    let later = Session::open(&w, "RF").unwrap();
    assert!(stage(&later, json!([{"command":"undo_merge"}])).err().unwrap().contains("changed after the merge"));
    assert_eq!(report(&later)["merge"]["undo_available"], false);
    // Discard removes the record; creating twice is refused while one exists.
    assert!(stage(&later, json!([{"command":"create_reflection","id":"R2","name":"Again"}])).err().unwrap().contains("already has a reflection"));
    let discarded = stage(&later, json!([{"command":"discard_reflection"}])).unwrap();
    assert!(discarded.state().reflections.is_empty());
    assert!(stage(&discarded, json!([{"command":"discard_reflection"}])).is_err());
}

#[test]
fn delete_and_readd_are_never_matched() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("rf.db")).unwrap();
    let s = project(&mut w);
    let mut created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Readd"}])).unwrap();
    created.save(&mut w).unwrap();
    let opened = Session::open(&w, "RF").unwrap();
    // Reflection: rename C, N and SPARE, retitle I2 and assign V2 to B.
    let mut edited = stage(&opened, json!([edit(json!([
        {"command":"upsert_activity","previous_id":"C","id":"C","name":"Charlie R","wbs":"OFFICE","duration_hours":4},
        {"command":"edit_resource","id":"N","name":"Pump R","resource_type":"nonlabor"},
        {"command":"edit_wbs","id":"SPARE","name":"Spare R","parent":"ROOT"},
        {"command":"save_issue","issue":{"id":"I2","title":"Permit R","description":"","status":"open","activity_ids":["C"]},"replace":true},
        {"command":"assign_activity_code","activity_id":"B","code_id":"PHASE","value_id":"V2","replace":false}
    ]))])).unwrap();
    edited.save(&mut w).unwrap();
    // Source: delete and re-add each record under the same ID.
    let mut source = Session::open(&w, "RF").unwrap();
    for v in [
        json!({"command":"remove_issue","id":"I2"}),
        json!({"command":"delete_activity","id":"C"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"Charlie","wbs":"OFFICE","duration_hours":4}),
        json!({"command":"save_issue","issue":{"id":"I2","title":"Permit","description":"","status":"open","activity_ids":["C"]},"replace":false}),
        json!({"command":"delete_resource","id":"N"}),
        json!({"command":"add_resource","id":"N","name":"Pump","resource_type":"nonlabor"}),
        json!({"command":"delete_wbs","id":"SPARE"}),
        json!({"command":"add_wbs","id":"SPARE","name":"Spare","parent":"ROOT"}),
        json!({"command":"remove_activity_code_value","code_id":"PHASE","id":"V2"}),
        json!({"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V2","name":"Two","description":""},"replace":false}),
    ] {
        command(&mut source, v);
    }
    for (kind, token) in [("activity", "C"), ("issue", "I2"), ("resource", "N"), ("wbs", "SPARE"), ("code_value", "PHASE/V2")] {
        assert_eq!(ledger(&source, "source_ids", kind, token), Value::Null, "{kind} {token} is gone, not matched to its re-added namesake");
    }
    source.save(&mut w).unwrap();
    let source = Session::open(&w, "RF").unwrap();
    let r = report(&source);
    for (id, conflict) in [("activity:C:name", "deleted_in_source"), ("resource:N:name", "deleted_in_source"), ("wbs:SPARE:name", "deleted_in_source"),
                           ("issue:I2:title", "deleted_in_source"), ("assignment:B/PHASE", "reference_deleted_in_source")] {
        let c = change(&r, id);
        assert_eq!((c["conflict"].as_str(), c["resolutions"].clone()), (Some(conflict), json!(["source"])), "{id}: {r}");
    }
    let identity = r["identity"].as_array().unwrap();
    assert!(identity.iter().any(|row| row["kind"] == "activity" && row["token"] == "C" && row["source_state"] == "deleted" && row["source_id_reused"] == true), "{identity:?}");
    // The reflection value can never be forced onto the re-added record.
    let error = stage(&source, json!([merge(json!(["activity:C:name"]), json!({"activity:C:name":"reflection"}))])).err().unwrap();
    assert!(error.contains("only the source value can be kept"), "{error}");
    // Keeping the source value merges nothing onto it.
    let mut kept = stage(&source, json!([merge(json!(["activity:C:name", "assignment:B/PHASE"]), json!({"activity:C:name":"source", "assignment:B/PHASE":"source"}))])).unwrap();
    assert_eq!(serde_json::to_value(&kept.state().document).unwrap(), serde_json::to_value(&source.state().document).unwrap());
    let rows = kept.state().reflections[0]["merge"]["rows"].as_array().unwrap().clone();
    assert!(rows.iter().all(|row| row["applied"] == false && row["rule"] == "source"), "{rows:?}");
    kept.save(&mut w).unwrap();

    // Reflection side: delete and re-add the same ID inside the reflection is shown as a delete
    // and a separate addition, never as an edit of the original record.
    let fresh = Session::open(&w, "RF").unwrap();
    let mut again = stage(&fresh, json!([{"command":"discard_reflection"}, {"command":"create_reflection","id":"R2","name":"Reflection readd"}])).unwrap();
    again.save(&mut w).unwrap();
    let fresh = Session::open(&w, "RF").unwrap();
    let readd = stage(&fresh, json!([edit(json!([
        {"command":"remove_issue","id":"I2"},
        {"command":"delete_activity","id":"C"},
        {"command":"upsert_activity","previous_id":null,"id":"C","name":"Other C","wbs":"OFFICE","duration_hours":6}
    ]))])).unwrap();
    assert_eq!(ledger(&readd, "reflection_ids", "activity", "C"), Value::Null);
    let r = report(&readd);
    assert_eq!(change(&r, "activity:C")["op"], "delete");
    assert_eq!(change(&r, "activity:+C")["conflict"], "id_in_use", "{r}");
    assert!(!ids(&r).iter().any(|id| id.starts_with("activity:C:")), "no field edit of the original C: {r}");
}

#[test]
fn recovery_admission_and_limits() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("rf.db")).unwrap();
    let s = project(&mut w);
    let first = s.revision();
    let mut created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Guard"}])).unwrap();
    created.save(&mut w).unwrap();
    let mut opened = Session::open(&w, "RF").unwrap();
    let error = opened.restore(&w, first).err().unwrap();
    assert!(error.contains("Recovery would change the reflection"), "{error}");
    let error = Session::recover(&w, "RF", first).err().unwrap();
    assert!(error.contains("Recovery would change the reflection"), "{error}");
    // Identifier rules and an empty request.
    assert!(stage(&s, json!([{"command":"create_reflection","id":"R 1","name":"x"}])).is_err());
    assert!(stage(&s, json!([{"command":"create_reflection","id":"R1","name":" x"}])).is_err());
    assert!(stage(&s, json!([])).err().unwrap().contains("at least one reflection change"));
    assert!(stage(&s, json!([{"command":"undo_merge"}])).err().unwrap().contains("no reflection"));
    // A generic command file cannot carry reflection work.
    assert!(serde_json::from_value::<sam_commands::Command>(json!({"command":"create_reflection","id":"R","name":"x"})).is_err());
}

#[test]
fn undo_merge_never_revives_a_deleted_and_identically_readded_target() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("identity.db")).unwrap();
    let s = project(&mut w);
    let created = stage(&s, json!([{"command":"create_reflection","id":"R","name":"Identity"}])).unwrap();
    let edited = stage(&created, json!([edit(json!([{"command":"edit_resource","id":"N","name":"Pump merged","resource_type":"nonlabor"}]))])).unwrap();
    let mut merged = stage(&edited, json!([merge(json!(["resource:N:name"]), json!({}))])).unwrap();
    merged.save(&mut w).unwrap();
    let original = serde_json::to_value(merged.document()).unwrap();
    command(&mut merged, json!({"command":"delete_resource","id":"N"}));
    let deleted = bytes(&merged);
    assert!(stage(&merged, json!([{"command":"undo_merge"}])).err().unwrap().contains("changed after the merge"));
    assert_eq!(bytes(&merged), deleted);
    command(&mut merged, json!({"command":"add_resource","id":"N","name":"Pump merged","resource_type":"nonlabor"}));
    assert_eq!(serde_json::to_value(merged.document()).unwrap(), original);
    merged.save(&mut w).unwrap();
    let reopened = Session::open(&w, "RF").unwrap();
    let before = bytes(&reopened);
    assert_eq!(report(&reopened)["merge"]["undo_available"], false);
    assert!(stage(&reopened, json!([{"command":"undo_merge"}])).err().unwrap().contains("changed after the merge"));
    assert_eq!(bytes(&Session::open(&w, "RF").unwrap()), before);
}

fn relationship(s: &Session, from: &str, to: &str) -> Option<(String, i64)> {
    s.document().input.relationships.iter().find(|r| r.predecessor == from && r.successor == to)
.map(|r| (r.relationship_type.clone(), i64::from(r.lag_hours.minutes()) / 60))
}

// CONTROLS-005 part 1: relationships are tracked by the tokens of their two activities.
#[test]
fn relationships_merge_by_identity_with_conflicts_cascade_and_undo() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("rel.db")).unwrap();
    let s = project(&mut w);
    assert_eq!(relationship(&s, "A", "B"), Some(("FS".into(), 0)));
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Links"}])).unwrap();
    // Swap A and B by renumber (the relationship follows its activities), retype and lag it,
    // and join the reflection's A (token B) to C.
    let mut edited = stage(&created, json!([edit(json!([
        {"command":"renumber_activities","rows":[{"original":"A","proposed":"B"},{"original":"B","proposed":"A"}]},
        {"command":"set_relationship","predecessor":"B","successor":"A","relationship_type":"SS","lag_hours":4},
        {"command":"add_relationship","predecessor":"A","successor":"C","relationship_type":"FS","lag_hours":0}
    ]))])).unwrap();
    let r = report(&edited);
    assert_eq!(change(&r, "relationship:A>B:type")["state"], "clean");
    assert_eq!(change(&r, "relationship:A>B:type")["reflection"], "SS");
    assert_eq!(change(&r, "relationship:A>B:lag_hours")["state"], "clean");
    assert_eq!(change(&r, "relationship:B>C")["op"], "add");
    edited.save(&mut w).unwrap();

    // Without a merge the source is untouched; a merge of two of the three changes applies
    // exactly those, through the existing relationship commands.
    let reopened = Session::open(&w, "RF").unwrap();
    let before = serde_json::to_value(reopened.document()).unwrap();
    let merged = stage(&reopened, json!([merge(json!(["relationship:A>B:type", "relationship:B>C"]), json!({}))])).unwrap();
    assert_eq!(relationship(&merged, "A", "B"), Some(("SS".into(), 0)), "type merged, lag not selected");
    assert_eq!(relationship(&merged, "B", "C"), Some(("FS".into(), 0)), "the reflection's A holds token B, which the source still calls B");
    let undone = stage(&merged, json!([{"command":"undo_merge"}])).unwrap();
    assert_eq!(serde_json::to_value(undone.document()).unwrap(), before, "Undo merge restores the relationships");

    // The source changes the same lag meanwhile: a conflict that needs an explicit rule.
    let mut source = Session::open(&w, "RF").unwrap();
    command(&mut source, json!({"command":"set_relationship_lag","predecessor":"A","successor":"B","lag_hours":2}));
    source.save(&mut w).unwrap();
    let source = Session::open(&w, "RF").unwrap();
    let r = report(&source);
    assert_eq!(change(&r, "relationship:A>B:lag_hours")["conflict"], "changed_in_source");
    let select = json!(["relationship:A>B:lag_hours"]);
    assert!(stage(&source, json!([merge(select.clone(), json!({}))])).err().unwrap().contains("state the rule"));
    let kept = stage(&source, json!([merge(select.clone(), json!({"relationship:A>B:lag_hours":"source"}))])).unwrap();
    assert_eq!(relationship(&kept, "A", "B"), Some(("FS".into(), 2)));
    let taken = stage(&source, json!([merge(select, json!({"relationship:A>B:lag_hours":"reflection"}))])).unwrap();
    assert_eq!(relationship(&taken, "A", "B").map(|(_, lag)| lag), Some(4));

    // The source deletes the relationship: the reflection's change to it conflicts and only
    // the source rule is allowed.
    let mut gone = Session::open(&w, "RF").unwrap();
    command(&mut gone, json!({"command":"unlink","predecessor":"A","successor":"B"}));
    let r = report(&gone);
    assert_eq!(change(&r, "relationship:A>B:type")["conflict"], "deleted_in_source");
}

#[test]
fn deleting_an_activity_in_the_reflection_removes_its_relationships_on_merge() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("cascade.db")).unwrap();
    let s = project(&mut w);
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Cascade"}])).unwrap();
    let edited = stage(&created, json!([edit(json!([{"command":"delete_activity","id":"B"}]))])).unwrap();
    let r = report(&edited);
    assert_eq!(change(&r, "relationship:A>B")["op"], "delete");
    // Selecting only the activity deletion also drops the relationship, as the command does.
    let merged = stage(&edited, json!([merge(json!(["activity:B"]), json!({}))])).unwrap();
    assert!(merged.document().input.relationships.is_empty());
    assert!(merged.document().input.activities.iter().all(|a| a.id != "B"));
    // Selecting both is the same result, the relationship removed first.
    let both = stage(&edited, json!([merge(json!(["activity:B", "relationship:A>B"]), json!({}))])).unwrap();
    assert!(both.document().input.relationships.is_empty());
}

#[test]
fn progress_and_constraints_merge_through_their_existing_commands() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("progress.db")).unwrap();
    let s = project(&mut w);
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Progress"}])).unwrap();
    let edited = stage(&created, json!([edit(json!([
        {"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4}
    ]))])).unwrap();
    let r = report(&edited);
    for id in ["activity:A:status", "activity:A:actual_start", "activity:A:remaining_duration_hours"] {
        assert_eq!(change(&r, id)["state"], "clean", "{id}");
    }
    assert!(!ids(&r).iter().any(|id| id == "activity:A:actual_finish"), "an unchanged field is not a change");
    // The three fields together are one progress edit on the source.
    let select = json!(["activity:A:status", "activity:A:actual_start", "activity:A:remaining_duration_hours"]);
    let merged = stage(&edited, json!([merge(select, json!({}))])).unwrap();
    let a = activity(&merged, "A");
    assert_eq!(a.status, "in_progress");
    assert_eq!(a.actual_start.as_deref(), Some("2025-01-06 08:00"));
    // The status alone would leave an in-progress activity without a start: the progress
    // command refuses it and the merge names the change.
    let err = stage(&edited, json!([merge(json!(["activity:A:status"]), json!({}))])).err().unwrap();
    assert!(err.contains("activity:A:status"), "{err}");
    let undone = stage(&merged, json!([{"command":"undo_merge"}])).unwrap();
    assert_eq!(activity(&undone, "A").status, "not_started");

    // A constraint is one field.
    let created = stage(&s, json!([{"command":"create_reflection","id":"R2","name":"Constraint"}])).unwrap();
    let edited = stage(&created, json!([edit(json!([{"command":"start_on_or_after","id":"C","date":"2025-01-08 08:00"}]))])).unwrap();
    let r = report(&edited);
    assert_eq!(change(&r, "activity:C:constraints")["state"], "clean");
    let merged = stage(&edited, json!([merge(json!(["activity:C:constraints"]), json!({}))])).unwrap();
    assert_eq!(activity(&merged, "C").constraints, vec![json!({"kind":"sam_start_on_or_after_v1","date":"2025-01-08 08:00"})]);
    // An activity added with a constraint and a relationship carries both with the addition.
    let added = stage(&created, json!([edit(json!([
        {"command":"upsert_activity","previous_id":null,"id":"D","name":"Delta","wbs":"OFFICE","duration_hours":2},
        {"command":"finish_on_or_before","id":"D","date":"2025-02-03 17:00"},
        {"command":"add_relationship","predecessor":"C","successor":"D","relationship_type":"FS","lag_hours":0}
    ]))])).unwrap();
    let merged = stage(&added, json!([merge(json!(["activity:+D", "relationship:C>+D"]), json!({}))])).unwrap();
    assert_eq!(activity(&merged, "D").constraints, vec![json!({"kind":"sam_finish_on_or_before_v1","date":"2025-02-03 17:00"})]);
    assert_eq!(relationship(&merged, "C", "D"), Some(("FS".into(), 0)));
    // The relationship cannot be merged without the activity it joins.
    assert!(stage(&added, json!([merge(json!(["relationship:C>+D"]), json!({}))])).err().unwrap().contains("select that addition too"));
}

// A reflection created before part 1 has a base without relationships or the new activity
// fields; they stay out of its comparison, as they were.
#[test]
fn a_base_written_before_part_1_ignores_relationships_and_progress_fields() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("legacy.db")).unwrap();
    let s = project(&mut w);
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Old"}])).unwrap();
    let mut state = created.state().clone();
    {
        let base = state.reflections[0]["base"].as_object_mut().unwrap();
        base.remove("relationship");
        for record in base["activity"].as_object_mut().unwrap().values_mut() {
            for field in ["status", "actual_start", "actual_finish", "remaining_duration_hours", "constraints"] {
                record.as_object_mut().unwrap().remove(field);
            }
        }
    }
    let old = Session::from_persisted_state(state, created.revision()).unwrap();
    let edited = stage(&old, json!([edit(json!([
        {"command":"set_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":4},
        {"command":"upsert_activity","previous_id":"C","id":"C","name":"Charlie R","wbs":"OFFICE","duration_hours":4}
    ]))])).unwrap();
    let r = report(&edited);
    assert!(ids(&r).iter().all(|id| !id.starts_with("relationship:")), "{:?}", ids(&r));
    assert_eq!(change(&r, "activity:C:name")["state"], "clean");
    let merged = stage(&edited, json!([merge(json!(["activity:C:name"]), json!({}))])).unwrap();
    assert_eq!(relationship(&merged, "A", "B"), Some(("FS".into(), 0)), "the legacy reflection does not merge relationships");
}

// CONTROLS-005 part 2: code dictionaries, activity fields (UDFs) and calendars.
fn night(s: &Session, id: &str) -> Value {
    let mut c = serde_json::to_value(&s.document().input.calendar).unwrap();
    c["id"] = id.into();
    c["working_weekdays"] = json!([2, 4, 6]);
    json!({"command":"add_calendar","calendar":c})
}
fn code_values(s: &Session, code: &str) -> Vec<Value> {
    s.document().activity_code_directory.iter().find(|c| c["id"] == code).map(|c| c["values"].as_array().unwrap().clone()).unwrap_or_default()
}

#[test]
fn codes_fields_and_calendars_merge_through_their_existing_commands() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("dict.db")).unwrap();
    let s = project(&mut w);
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Dictionaries"}])).unwrap();
    let edited = stage(&created, json!([edit(json!([
        night(&s, "NIGHT"),
        {"command":"assign_activity_calendar","activity_id":"B","calendar_id":"NIGHT"},
        {"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V3","name":"Three","description":"","parent_id":"V1","color":"#FF0000"},"replace":false},
        {"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V2","name":"Two R","description":""},"replace":true},
        {"command":"save_activity_text_field","id":"NOTE","name":"Note","replace":false},
        {"command":"set_activity_field_text","activity_id":"A","field_id":"NOTE","text":"hello","replace":false}
    ]))])).unwrap();
    let r = report(&edited);
    for id in ["calendar:+NIGHT", "activity:B:calendar", "code_value:+PHASE/V3", "code_value:PHASE/V2:name", "udf:+NOTE", "udf_value:A/+NOTE"] {
        assert_eq!(change(&r, id)["state"], "clean", "{id}");
    }
    // A change that names a record the merge does not add is refused with what to select.
    let alone = stage(&edited, json!([merge(json!(["activity:B:calendar"]), json!({}))])).err().unwrap();
    assert!(alone.contains("select that addition too"), "{alone}");
    let value_alone = stage(&edited, json!([merge(json!(["udf_value:A/+NOTE"]), json!({}))])).err().unwrap();
    assert!(value_alone.contains("select that addition too"), "{value_alone}");

    let select = json!(["calendar:+NIGHT", "activity:B:calendar", "code_value:+PHASE/V3", "code_value:PHASE/V2:name", "udf:+NOTE", "udf_value:A/+NOTE"]);
    let merged = stage(&edited, json!([merge(select, json!({}))])).unwrap();
    let doc = merged.document();
    assert!(doc.input.calendar_by_id("NIGHT").is_some());
    assert_eq!(activity(&merged, "B").calendar, "NIGHT");
    let values = code_values(&merged, "PHASE");
    let v3 = values.iter().find(|v| v["id"] == "V3").unwrap();
    assert_eq!((v3["parent_id"].as_str(), v3["color"].as_str()), (Some("V1"), Some("#FF0000")));
    assert_eq!(values.iter().find(|v| v["id"] == "V2").unwrap()["name"], "Two R");
    assert_eq!(doc.activity_udf_definitions.len(), 1);
    assert_eq!(doc.activity_udf_values.len(), 1);
    assert_eq!(doc.activity_udf_values[0]["text"], "hello");
    let undone = stage(&merged, json!([{"command":"undo_merge"}])).unwrap();
    assert_eq!(serde_json::to_value(undone.document()).unwrap(), serde_json::to_value(s.document()).unwrap(), "Undo merge restores the dictionaries");
}

#[test]
fn removed_dictionary_records_merge_in_a_safe_order() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("remove.db")).unwrap();
    let mut s = project(&mut w);
    for v in [
        night(&s, "ALT"),
        json!({"command":"save_activity_text_field","id":"NOTE","name":"Note","replace":false}),
        json!({"command":"set_activity_field_text","activity_id":"A","field_id":"NOTE","text":"x","replace":false}),
        json!({"command":"set_activity_code_value_parent","code_id":"PHASE","id":"V2","parent_id":"V1"}),
    ] {
        command(&mut s, v);
    }
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Remove"}])).unwrap();
    let edited = stage(&created, json!([edit(json!([
        {"command":"clear_activity_field_text","activity_id":"A","field_id":"NOTE"},
        {"command":"remove_activity_text_field","id":"NOTE"},
        {"command":"delete_calendar","id":"ALT"},
        {"command":"clear_activity_code","activity_id":"A","code_id":"PHASE"},
        {"command":"remove_activity_code_value","code_id":"PHASE","id":"V2"},
        {"command":"remove_activity_code_value","code_id":"PHASE","id":"V1"},
        {"command":"remove_activity_code_definition","id":"PHASE"}
    ]))])).unwrap();
    let r = report(&edited);
    let select: Vec<String> = ids(&r);
    for id in ["udf:NOTE", "udf_value:A/NOTE", "calendar:ALT", "assignment:A/PHASE", "code_value:PHASE/V1", "code_value:PHASE/V2", "code_type:PHASE"] {
        assert!(select.iter().any(|s| s == id), "{id} in {select:?}");
    }
    let merged = stage(&edited, json!([merge(json!(select), json!({}))])).unwrap();
    let doc = merged.document();
    assert!(doc.activity_code_directory.is_empty() && doc.activity_code_assignments.is_empty());
    assert!(doc.activity_udf_definitions.is_empty() && doc.activity_udf_values.is_empty());
    assert!(doc.input.calendar_by_id("ALT").is_none());
}

#[test]
fn source_changes_conflict_and_secure_code_types_are_never_merged() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("secure.db")).unwrap();
    let s = project(&mut w);
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Conflicts"}])).unwrap();
    let edited = stage(&created, json!([edit(json!([
        {"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V2","name":"Two R","description":""},"replace":true}
    ]))])).unwrap();
    // The source renames the same value meanwhile: a conflict that needs a rule.
    let mut source = Session::from_persisted_state(edited.state().clone(), edited.revision()).unwrap();
    command(&mut source, json!({"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V2","name":"Two S","description":""},"replace":true}));
    assert_eq!(change(&report(&source), "code_value:PHASE/V2:name")["conflict"], "changed_in_source");
    let select = json!(["code_value:PHASE/V2:name"]);
    assert!(stage(&source, json!([merge(select.clone(), json!({}))])).err().unwrap().contains("state the rule"));
    let taken = stage(&source, json!([merge(select.clone(), json!({"code_value:PHASE/V2:name":"reflection"}))])).unwrap();
    assert_eq!(code_values(&taken, "PHASE").iter().find(|v| v["id"] == "V2").unwrap()["name"], "Two R");
    // The source then marks the type secure: the merge refuses, whatever the rule.
    command(&mut source, json!({"command":"set_activity_code_secure","id":"PHASE","secure":true}));
    let refused = stage(&source, json!([merge(select, json!({"code_value:PHASE/V2:name":"reflection"}))])).err().unwrap();
    assert!(refused.contains("secure"), "{refused}");
}

#[test]
fn a_base_written_before_part_2_ignores_dictionaries_and_calendars() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("legacy2.db")).unwrap();
    let s = project(&mut w);
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"Part 1"}])).unwrap();
    let mut state = created.state().clone();
    {
        let base = state.reflections[0]["base"].as_object_mut().unwrap();
        for kind in ["code_type", "udf", "udf_value", "calendar"] {
            base.remove(kind);
        }
        for record in base["activity"].as_object_mut().unwrap().values_mut() {
            record.as_object_mut().unwrap().remove("calendar");
        }
        for record in base["code_value"].as_object_mut().unwrap().values_mut() {
            *record = json!({"id": record["id"]});
        }
    }
    let old = Session::from_persisted_state(state, created.revision()).unwrap();
    let edited = stage(&old, json!([edit(json!([
        night(&s, "NIGHT"),
        {"command":"assign_activity_calendar","activity_id":"B","calendar_id":"NIGHT"},
        {"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"V2","name":"Two R","description":""},"replace":true},
        {"command":"upsert_activity","previous_id":"C","id":"C","name":"Charlie R","wbs":"OFFICE","duration_hours":4}
    ]))])).unwrap();
    let r = report(&edited);
    let all = ids(&r);
    assert!(all.iter().all(|id| id.starts_with("activity:")), "{all:?}");
    assert_eq!(change(&r, "activity:C:name")["state"], "clean");
    let merged = stage(&edited, json!([merge(json!(["activity:C:name"]), json!({}))])).unwrap();
    assert!(merged.document().input.calendar_by_id("NIGHT").is_none(), "an older reflection does not merge calendars");
}

fn rp_request(reflection: &str, new_id: &str) -> sam_commands::reflection_project::Request {
    sam_commands::reflection_project::Request {
        source: "RF".into(), reflection: reflection.into(), new_id: new_id.into(), new_name: "What if project".into(), options: Default::default(),
    }
}

/// CONTROLS-005 part 3: a reflection with one edited activity, saved in the workspace.
fn project_with_edited_reflection(w: &mut sam_storage::Workspace) -> Session {
    let s = project(w);
    stage(&s, json!([{"command":"create_reflection","id":"R1","name":"What if"}])).unwrap().save(w).unwrap();
    let reopened = Session::open(w, "RF").unwrap();
    let edits = json!([{"command":"upsert_activity","previous_id":"A","id":"A","name":"Alpha 2","wbs":"FIELD","duration_hours":40}]);
    stage(&reopened, json!([edit(edits)])).unwrap().save(w).unwrap();
    Session::open(w, "RF").unwrap()
}

#[test]
fn a_reflection_becomes_its_own_unscheduled_project_and_the_source_is_untouched() {
    use sam_commands::{lan::PreviewCommit, reflection_project as rpj};
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("rp.db")).unwrap();
    project_with_edited_reflection(&mut w);
    let before = w.load("RF").unwrap();
    let request = rp_request("R1", "RF-R1");
    let preview = rpj::preview(&w, &request).unwrap();
    assert_eq!(preview.preview_sha256, rpj::preview(&w, &request).unwrap().preview_sha256, "Preview is repeatable");
    assert!(preview.lines.iter().any(|l| l.contains("working copy of reflection R1")));
    assert!(w.list().unwrap().iter().all(|p| p.id != "RF-R1"), "Preview writes nothing");

    let receipt = rpj::commit(&mut w, PreviewCommit { request: request.clone(), preview_sha256: preview.preview_sha256.clone() }).unwrap();
    assert_eq!((receipt.project.as_str(), receipt.revision), ("RF-R1", 1));
    let made = w.load("RF-R1").unwrap().state;
    assert_eq!(made.document.input.project.id, "RF-R1");
    assert_eq!(made.document.name, "What if project");
    let a = made.document.input.activities.iter().find(|a| a.id == "A").unwrap();
    assert_eq!(made.document.activity_names.get("A").map(String::as_str), Some("Alpha 2"), "the project holds the reflection's name");
    let source_a = before.state.document.input.activities.iter().find(|a| a.id == "A").unwrap();
    assert_ne!(json!(a.duration_hours), json!(source_a.duration_hours), "and the reflection's duration, not the source's");
    assert!(made.reflections.is_empty() && made.calculation.is_none() && made.activity_planned_finishes.is_empty());

    let after = w.load("RF").unwrap();
    assert_eq!(after.revision, before.revision, "the source is not written");
    assert_eq!(json!(after.state), json!(before.state), "the source and its reflection are unchanged");
    let again = rpj::commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 });
    assert!(again.unwrap_err().contains("already exists"), "the ID is taken now");
}

#[test]
fn a_reflection_project_refuses_wrong_reflections_and_changes_since_the_preview() {
    use sam_commands::{lan::PreviewCommit, reflection_project as rpj};
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("rp2.db")).unwrap();
    let s = project(&mut w);
    assert!(rpj::preview(&w, &rp_request("R1", "X1")).unwrap_err().contains("no reflection"));
    stage(&s, json!([{"command":"create_reflection","id":"R1","name":"What if"}])).unwrap().save(&mut w).unwrap();
    assert!(rpj::preview(&w, &rp_request("R9", "X1")).unwrap_err().contains("not R9"));
    assert!(rpj::preview(&w, &rp_request("R1", "RF")).is_err(), "the new ID must differ from the source");
    let request = rp_request("R1", "X1");
    let preview = rpj::preview(&w, &request).unwrap();
    let reopened = Session::open(&w, "RF").unwrap();
    let edits = json!([{"command":"upsert_activity","previous_id":"B","id":"B","name":"Bravo 2","wbs":"FIELD","duration_hours":16}]);
    stage(&reopened, json!([edit(edits)])).unwrap().save(&mut w).unwrap();
    let stale = rpj::commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 });
    assert!(stale.is_err(), "a reflection edited after the Preview writes nothing");
    assert!(w.list().unwrap().iter().all(|p| p.id != "X1"));
}
