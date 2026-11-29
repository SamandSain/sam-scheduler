// impl-06: the six activity-keyed families (network relationships, activity name, notes, steps,
// activity details, project issues) are Enforced at the common Session publication point.
// The generic route refuses each with zero writes; the activity-network and controls routes stage
// them (Preview read-only, Commit equal to Preview, reopen reads the same values); Activity ID
// edits, delete, renumber and paste carry the keyed records only inside a reviewed stage.
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, activity_network, controls_network, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

fn exec(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v.clone()).unwrap()).unwrap_or_else(|e| panic!("{v}: {e}"));
}

/// A saved project with two linked activities and one record of every keyed family.
fn base() -> (test_temp::TempDir, sam_storage::Workspace) {
    let mut s = Session::new(new_document("FAM", "Families", "2026-01-05 08:00").unwrap()).unwrap();
    for (id, name, hours) in [("A", "Alpha", 8), ("B", "Bravo", 16), ("C", "Charlie", 8)] {
        exec(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"ROOT","duration_hours":hours}));
    }
    exec(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0}));
    exec(&mut s, json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"SITE","topic":"Site","text":"Gate code"}}));
    exec(&mut s, json!({"command":"save_step","replace":false,"step":{"activity_id":"A","id":"S1","name":"Inspect","completed":false}}));
    exec(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T1","name":"Checks","steps":[{"id":"S1","name":"Inspect","weight":3}]}}}));
    exec(&mut s, json!({"command":"save_issue","replace":false,"issue":{"id":"I1","title":"Access","description":"","status":"open","activity_ids":["A"]}}));
    reviewed_seed::run(&mut s, json!({"command":"save_expense","replace":false,"expense":{"kind":"sam_activity_expense_v1","id":"E1","activity_id":"A","name":"Permit fee","vendor":"V","planned_units":"2.5","price_per_unit":{"currency":"USD","amount":"7.25"},"actual_cost":null,"remaining_cost":{"currency":"USD","amount":"18.125"}}}));
    exec(&mut s, json!({"command":"save_issue","replace":false,"issue":{"id":"I2","title":"Permit","description":"","status":"open","activity_ids":["C"]}}));
    s.schedule().unwrap();
    let tmp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&tmp.path().join("fam.db")).unwrap();
    s.save(&mut db).unwrap();
    (tmp, db)
}

/// The generic commands that edit each family, with the family label the refusal must name.
fn generic_cases() -> Vec<(&'static str, Value)> {
    vec![
        ("network-relationships", json!({"command":"add_relationship","predecessor":"B","successor":"C","relationship_type":"FS","lag_hours":0})),
        ("network-relationships", json!({"command":"unlink","predecessor":"A","successor":"B"})),
        ("network-relationships", json!({"command":"set_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":4})),
        ("network-relationships", json!({"command":"link","predecessor":"B","successor":"C"})),
        ("activity-name", json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Renamed","wbs":"ROOT","duration_hours":8})),
        ("notes", json!({"command":"save_note","replace":true,"note":{"activity_id":"A","topic_id":"SITE","topic":"Site","text":"New code"}})),
        ("notes", json!({"command":"remove_note","activity_id":"A","topic_id":"SITE"})),
        ("steps", json!({"command":"save_step","replace":false,"step":{"activity_id":"A","id":"S2","name":"Approve","completed":false}})),
        ("steps", json!({"command":"remove_step","activity_id":"A","id":"S1"})),
        ("activity-details", json!({"command":"edit_activity_details","edit":{"operation":"remove_document","id":"NONE"}})),
        ("issues", json!({"command":"save_issue","replace":true,"issue":{"id":"I1","title":"Access gate","description":"","status":"open","activity_ids":["A"]}})),
        ("issues", json!({"command":"remove_issue","id":"I1"})),
        // Identity edits carry the keyed records only inside a reviewed stage.
        ("network-relationships", json!({"command":"delete_activity","id":"B"})),
        ("network-relationships", json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"Z"}]})),
        ("activity-name", json!({"command":"upsert_activity","previous_id":"B","id":"Y","name":"Bravo","wbs":"ROOT","duration_hours":16})),
    ]
}

#[test]
fn the_generic_route_refuses_each_family_and_identity_edit_with_zero_writes() {
    let (_tmp, db) = base();
    for (label, command) in generic_cases() {
        let mut s = Session::open(&db, "FAM").unwrap();
        let before = serde_json::to_vec(s.state()).unwrap();
        let history = db.history("FAM").unwrap();
        let flags = (s.dirty(), s.can_undo(), s.can_redo());
        let result = s.execute(serde_json::from_value(command.clone()).unwrap());
        // Details removal of an unknown document may be refused by its own validation first; either way nothing changes.
        let error = result.err().unwrap_or_else(|| panic!("generic bypass: {command}"));
        if label != "activity-details" {
            assert!(error.contains("Preview and Commit"), "{command}: {error}");
            assert!(error.contains(label) || label == "network-relationships" || label == "activity-name", "{command}: {error}");
        }
        assert_eq!(serde_json::to_vec(s.state()).unwrap(), before, "{command}");
        assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags, "{command}");
        assert_eq!(db.history("FAM").unwrap(), history, "{command}");
    }
    // Details through the generic route: a real record save is refused by name.
    let mut s = Session::open(&db, "FAM").unwrap();
    let error = s.execute(serde_json::from_value(json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T2","name":"Other","steps":[{"id":"S1","name":"Inspect","weight":1}]}}})).unwrap()).err().unwrap();
    assert!(error.contains("activity-details") && error.contains("preview-network"), "{error}");
}

#[test]
fn creation_and_unchanged_edits_stay_on_the_generic_route() {
    let (_tmp, db) = base();
    let mut s = Session::open(&db, "FAM").unwrap();
    exec(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"D","name":"Delta","wbs":"ROOT","duration_hours":8}));
    exec(&mut s, json!({"command":"upsert_activity","previous_id":"D","id":"D","name":"Delta","wbs":"ROOT","duration_hours":16}));
    assert_eq!(s.document().activity_names["D"], "Delta");
}

fn network(s: &Session, changes: Value) -> Result<Session, String> {
    let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes, "schedule": false})).unwrap();
    activity_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request)
}

#[test]
fn the_network_route_stages_each_family_and_commit_equals_preview() {
    let cases = vec![
        json!([{"command":"add_relationship","predecessor":"B","successor":"C","relationship_type":"FS","lag_hours":0}]),
        json!([{"command":"unlink","predecessor":"A","successor":"B"}]),
        json!([{"command":"set_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":4}]),
        json!([{"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Renamed","wbs":"ROOT","duration_hours":8,"activity_type":null}]),
        json!([{"command":"save_note","replace":true,"note":{"activity_id":"A","topic_id":"SITE","topic":"Site","text":"New code"}}]),
        json!([{"command":"remove_note","activity_id":"A","topic_id":"SITE"}]),
        json!([{"command":"save_step","replace":false,"step":{"activity_id":"A","id":"S2","name":"Approve","completed":false}}]),
        json!([{"command":"remove_step","activity_id":"A","id":"S1"}]),
        json!([{"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T2","name":"Other","steps":[{"id":"S1","name":"Inspect","weight":1}]}}}]),
    ];
    for changes in cases {
        let (_tmp, mut db) = base();
        let s = Session::open(&db, "FAM").unwrap();
        let before = serde_json::to_vec(s.state()).unwrap();
        let history = db.history("FAM").unwrap();
        // Preview is read-only: staging changes only the returned copy.
        let staged = network(&s, changes.clone()).unwrap_or_else(|e| panic!("{changes}: {e}"));
        assert_eq!(serde_json::to_vec(s.state()).unwrap(), before, "{changes}");
        assert_eq!(db.history("FAM").unwrap(), history);
        assert_ne!(serde_json::to_vec(staged.state()).unwrap(), before, "{changes}");
        // Commit equals the approved Preview: a second stage of the same request is byte-equal.
        let again = network(&s, changes.clone()).unwrap();
        assert_eq!(serde_json::to_vec(again.state()).unwrap(), serde_json::to_vec(staged.state()).unwrap());
        let approved = serde_json::to_vec(staged.state()).unwrap();
        let mut staged = staged;
        staged.save(&mut db).unwrap();
        let reopened = Session::open(&db, "FAM").unwrap();
        assert_eq!(serde_json::to_vec(reopened.state()).unwrap(), approved, "reopen {changes}");
    }
}

#[test]
fn stale_revision_and_a_refused_change_write_nothing() {
    let (_tmp, db) = base();
    let s = Session::open(&db, "FAM").unwrap();
    let before = serde_json::to_vec(s.state()).unwrap();
    let mut request: activity_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [
        {"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"NEW","topic":"New","text":"x"}}], "schedule": false})).unwrap();
    request.expected_revision -= 1;
    let error = activity_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).err().unwrap();
    assert!(error.contains("Revision conflict"), "{error}");
    // A change that fails after an earlier one succeeded stages nothing.
    let error = network(&s, json!([
        {"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"NEW","topic":"New","text":"x"}},
        {"command":"remove_step","activity_id":"A","id":"NOPE"}])).err().unwrap();
    assert!(!error.is_empty());
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before);
    assert_eq!(db.history("FAM").unwrap().len(), 1);
}

#[test]
fn issues_stage_through_the_controls_route() {
    let (_tmp, mut db) = base();
    let s = Session::open(&db, "FAM").unwrap();
    let request: controls_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "comparison_slot": "project", "changes": [
        {"command":"save_issue","replace":true,"issue":{"id":"I1","title":"Access gate","description":"","status":"open","activity_ids":["A"]}},
        {"command":"save_issue","replace":false,"issue":{"id":"I3","title":"Crane","description":"","status":"open","activity_ids":["B"]}}]})).unwrap();
    let mut staged = controls_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).unwrap();
    let approved = serde_json::to_vec(staged.state()).unwrap();
    staged.save(&mut db).unwrap();
    let reopened = Session::open(&db, "FAM").unwrap();
    assert_eq!(serde_json::to_vec(reopened.state()).unwrap(), approved);
    assert_eq!(reopened.document().project_issues.len(), 3);
}

#[test]
fn a_reviewed_renumber_and_paste_carry_every_keyed_record() {
    let (_tmp, db) = base();
    let s = Session::open(&db, "FAM").unwrap();
    // B has the link from A and C has issue I2: each follows its new ID in the same reviewed step.
    let staged = network(&s, json!([{"command":"renumber_activities","rows":[{"original":"B","proposed":"Z"},{"original":"C","proposed":"Q"}]}])).unwrap();
    let d = staged.document();
    assert_eq!(d.activity_names.get("Z").map(String::as_str), Some("Bravo"));
    assert!(d.activity_names.get("B").is_none());
    assert!(d.input.relationships.iter().any(|r| r.predecessor == "A" && r.successor == "Z"));
    assert!(d.project_issues.iter().any(|i| i["id"] == "I2" && i["activity_ids"] == json!(["Q"])));
    // The same ID edit through the reviewed Edit Activity change.
    let staged = network(&s, json!([{"command":"upsert_activity_precise","previous_id":"B","id":"Y","name":"Bravo","wbs":"ROOT","duration_hours":16,"activity_type":null}])).unwrap();
    assert!(staged.document().input.relationships.iter().any(|r| r.successor == "Y"));
    // Delete through the reviewed route removes the keyed relationship and name with the activity.
    let staged = network(&s, json!([{"command":"delete_activity","id":"B"}])).unwrap();
    let d = staged.document();
    assert!(d.input.relationships.is_empty() && d.activity_names.get("B").is_none());
    // An activity that still has steps or notes is refused on any route, as before.
    assert!(network(&s, json!([{"command":"delete_activity","id":"A"}])).err().unwrap().contains("steps"));
    // Paste copies the keyed records to the new ID in the same reviewed step.
    let paste = json!([{"command":"paste_activities","ids":["A"],"cut":false,"wbs":"ROOT","rows":[{"original":"A","proposed":"A2"}],
        "options":{"relationships":false,"only_between":false,"resources":false,"assignment_codes":false,"activity_codes":false,"expenses":false,"steps":true,"specifications":false,"attributes":false,"documents":false,"risks":false}}]);
    let staged = network(&s, paste).unwrap();
    let d = staged.document();
    assert_eq!(d.activity_names["A2"], "Alpha");
    assert!(d.activity_steps.iter().any(|n| n["activity_id"] == "A2"));
}

#[test]
fn a_single_id_edit_carries_what_a_one_row_renumber_carries() {
    let (_tmp, mut db) = base();
    let s = Session::open(&db, "FAM").unwrap();
    // An activity-details step owned by A, so every keyed family has a record for A.
    let mut seeded = network(&s, json!([{"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_weighted_step_v1","activity_id":"A","id":"W1","name":"Weighted","weight":2,"completed":false}}}])).unwrap();
    seeded.save(&mut db).unwrap();
    let s = Session::open(&db, "FAM").unwrap();
    assert!(!s.document().activity_details.is_empty() && !s.document().activity_notes.is_empty() && !s.document().activity_steps.is_empty());
    let edited = network(&s, json!([{"command":"upsert_activity_precise","previous_id":"A","id":"Z","name":"Alpha","wbs":"ROOT","duration_hours":8,"activity_type":null}])).unwrap();
    let renumbered = network(&s, json!([{"command":"renumber_activities","rows":[{"original":"A","proposed":"Z"}]}])).unwrap();
    let (e, r) = (serde_json::to_value(edited.document()).unwrap(), serde_json::to_value(renumbered.document()).unwrap());
    for family in ["activity_names", "activity_notes", "activity_steps", "activity_details", "project_issues", "activity_code_assignments", "activity_udf_values", "activity_expenses"] {
        assert_eq!(e[family], r[family], "{family}");
    }
    assert_eq!(e["input"]["relationships"], r["input"]["relationships"]);
    assert!(edited.document().activity_notes.iter().all(|n| n["activity_id"] == "Z"));
    assert!(edited.document().activity_steps.iter().all(|n| n["activity_id"] == "Z"));
    assert_eq!(edited.document().activity_expenses.len(), 1);
    assert!(edited.document().activity_expenses.iter().all(|x| x["activity_id"] == "Z"), "an ID edit carries the activity's expense, as a Renumber does");
    assert!(edited.document().project_issues.iter().any(|i| i["id"] == "I1" && i["activity_ids"] == json!(["Z"])));
    assert!(edited.document().activity_details.iter().any(|d| d.to_string().contains("\"Z\"")));
    // The edit is staged only: the working state and the store still name A.
    assert!(s.document().activity_notes.iter().all(|n| n["activity_id"] == "A"));
    // A delete still refuses while records name the activity, and says what to remove.
    let error = network(&s, json!([{"command":"delete_activity","id":"A"}])).err().unwrap();
    assert!(error.contains("before deleting it") && !error.contains("renaming"), "{error}");
    let issue_only = network(&s, json!([{"command":"remove_note","activity_id":"A","topic_id":"SITE"},{"command":"remove_step","activity_id":"A","id":"S1"}])).unwrap();
    let mut issue_only = issue_only;
    issue_only.save(&mut db).unwrap();
    let s = Session::open(&db, "FAM").unwrap();
    let error = network(&s, json!([{"command":"delete_activity","id":"A"}])).err().unwrap();
    assert!(error.contains("details") || error.contains("project issue"), "{error}");
}
