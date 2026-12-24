use sam_commands::{Session, new_document};
use sam_domain::baselines::BaselineSlot;
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "sam-baseline-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
))
}
fn bytes(v: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}
fn apply(s: &mut Session, v: Value) {
    // Setup helper: persisted sessions here rename activities directly; the generic route now requires the reviewed activity route.
    s.allow_direct_family_editing();
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn fixture() -> (Session, Workspace) {
    let mut s = Session::new(new_document("BASE", "Baseline project", "2110-01-06 08:00").unwrap())
.unwrap();
    for (id, h) in [("A", 4), ("B", 6)] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}),
);
    }
    apply(
        &mut s,
        json!({"command":"link","predecessor":"A","successor":"B"}),
);
    let mut store = Workspace::create(&path("db")).unwrap();
    s.save(&mut store).unwrap();
    (s, store)
}

#[test]
fn restore_detaches_into_same_eps_and_keeps_historical_project_baseline() {
    let (mut owner, mut store) = fixture();
    owner.schedule().unwrap();
    owner.save(&mut store).unwrap();
    let reference_id = owner.capture_baseline("B1").unwrap();
    owner.save(&mut store).unwrap();
    owner.assign_baseline(BaselineSlot::Project, Some(&reference_id)).unwrap();
    owner.save(&mut store).unwrap();
    let detached_id = owner.capture_baseline("B5").unwrap();
    owner.save(&mut store).unwrap();
    // Restore inherits the Project slot from the captured revision.
    owner.assign_baseline(BaselineSlot::Project, None).unwrap();
    owner.save(&mut store).unwrap();
    store.apply_eps(serde_json::from_value(json!({
        "expected_revision": 0,
        "nodes": {"EPS1": {"name": "Projects", "parent_source_id": null}},
        "placements": {"BASE": "EPS1"}
    })).unwrap()).unwrap();

    let before = store.revision_payload("BASE", owner.revision()).unwrap();
    let snapshot = owner.baseline(&detached_id).unwrap();
    let (owner_revision, restored_revision) = Session::restore_baseline_project(
        &mut store, "BASE", owner.revision(), &detached_id, "BASE-B5",
).unwrap();
    assert_eq!((owner_revision, restored_revision), (owner.revision() + 1, 1));
    assert_eq!(store.revision_payload("BASE", owner.revision()).unwrap(), before);
    let current = Session::open(&store, "BASE").unwrap();
    let mut expected_owner = owner.state().clone();
    expected_owner.baselines.remove(&detached_id);
    assert_eq!(bytes(current.state()), bytes(&expected_owner));
    let restored = Session::open(&store, "BASE-B5").unwrap();
    assert_eq!(restored.document().name, "B5");
    assert_eq!(restored.document().input.project.id, "BASE-B5");
    assert_eq!(restored.document().settings.default_project, "BASE-B5");
    assert_eq!(restored.state().baseline_assignments[&BaselineSlot::Project], reference_id);
    let reference = &restored.state().baselines[&reference_id];
    assert_eq!(reference.inherited_from.as_deref(), Some("BASE"));
    assert_eq!(reference.snapshot_json, owner.state().baselines[&reference_id].snapshot_json);
    assert_eq!(bytes(&restored.baseline(&reference_id).unwrap()), bytes(&owner.baseline(&reference_id).unwrap()));
    let expected = snapshot.calculation.unwrap().activities;
    let actual = &restored.state().calculation.as_ref().unwrap().activities;
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual.key.project, "BASE-B5");
        assert_eq!(actual.key.activity, expected.key.activity);
        assert_eq!(actual.values, expected.values);
    }
    assert_eq!(store.eps_directory().unwrap().placements["BASE-B5"], "EPS1");
    let comparison = restored.compare_baseline(BaselineSlot::Project).unwrap();
    assert_eq!(comparison.rows.len(), 2);
    assert!(comparison.rows.iter().all(|row| row.start_delta_elapsed_minutes == Some(0)));
    assert!(sam_commands::lan::project_read_scope(restored.state()).unwrap().contains_key("BASE"));
}

#[test]
fn restore_conflicts_and_late_eps_failure_are_atomic() {
    let (mut owner, mut store) = fixture();
    let detached_id = owner.capture_baseline("B5").unwrap();
    owner.save(&mut store).unwrap();
    let before = store.revision_payload("BASE", owner.revision()).unwrap();
    let eps = store.apply_eps(serde_json::from_value(json!({
        "expected_revision": 0,
        "nodes": {"EPS1": {"name": "Projects", "parent_source_id": null}},
        "placements": {"BASE": "EPS1"}
    })).unwrap()).unwrap();
    let mut existing = Session::new(new_document("EXISTING", "Existing", "2110-01-06 08:00").unwrap()).unwrap();
    existing.save(&mut store).unwrap();
    assert!(Session::restore_baseline_project(&mut store, "BASE", owner.revision() - 1, &detached_id, "BASE-B5").is_err());
    assert!(Session::restore_baseline_project(&mut store, "BASE", owner.revision(), &detached_id, "EXISTING").is_err());

    let connection = rusqlite::Connection::open(store.path()).unwrap();
    connection.execute_batch("CREATE TRIGGER fail_restore_eps BEFORE UPDATE ON eps_directory BEGIN SELECT RAISE(ABORT, 'injected late EPS failure'); END;").unwrap();
    let error = Session::restore_baseline_project(&mut store, "BASE", owner.revision(), &detached_id, "BASE-B5").unwrap_err();
    assert!(error.contains("injected late EPS failure"));
    assert_eq!(store.load("BASE").unwrap().revision, owner.revision());
    assert_eq!(store.revision_payload("BASE", owner.revision()).unwrap(), before);
    assert_eq!(store.history("BASE").unwrap(), [2, 1]);
    assert_eq!(store.history("EXISTING").unwrap(), [1]);
    assert!(store.load("BASE-B5").is_err());
    assert!(store.history("BASE-B5").unwrap().is_empty());
    assert_eq!(store.eps_directory().unwrap(), eps);
}

#[test]
fn restore_retargets_working_xer_and_keeps_archive_and_calculation() {
    use sam_exchange::{TextEncoding, XerDocument, project_import};

    let (original, _) = fixture();
    let source = sam_exchange::project_export::export(original.document(), "2110-01-06", "CAD").unwrap().bytes;
    let context = project_import::ImportContext::from_settings(&original.document().settings);
    let imported = project_import::preview(source.clone(), TextEncoding::Utf8, context.clone()).unwrap();
    let mut owner = Session::new(imported.document).unwrap();
    let mut store = Workspace::create(&path("attached-restore.db")).unwrap();
    owner.schedule().unwrap();
    owner.save(&mut store).unwrap();
    let id = owner.capture_baseline("Historical plan").unwrap();
    owner.save(&mut store).unwrap();
    Session::restore_baseline_project(&mut store, "BASE", owner.revision(), &id, "RESTORED").unwrap();
    let restored = Session::open(&store, "RESTORED").unwrap();
    let restored_document = restored.document();
    let original_export = path("restore-archive.xer");
    restored.export_original_xer(&original_export).unwrap();
    assert_eq!(std::fs::read(original_export).unwrap(), source);
    let working = restored_document.source_xer.as_ref().unwrap();
    assert_eq!(working.sha256, sam_domain::sha256(&working.bytes));
    let (left, _) = XerDocument::parse_as_compat_loads(source, TextEncoding::Utf8).unwrap();
    let (right, _) = XerDocument::parse_as_compat_loads(working.bytes.clone(), TextEncoding::Utf8).unwrap();
    assert_eq!(left.header, right.header);
    assert_eq!(left.tables.len(), right.tables.len());
    let mut changes = Vec::new();
    for (before, after) in left.tables.iter().zip(&right.tables) {
        assert_eq!(before.name, after.name);
        assert_eq!(before.fields, after.fields);
        assert_eq!(before.rows.len(), after.rows.len());
        for (a, b) in before.rows.iter().zip(&after.rows) {
            for ((left, right), field) in a.iter().zip(b).zip(&before.fields) {
                if left != right {
                    changes.push((before.name.as_str(), field.as_str(), left.as_str(), right.as_str()));
                }
            }
        }
    }
    assert_eq!(changes, [
        ("PROJECT", "proj_short_name", "BASE", "RESTORED"),
        ("PROJWBS", "wbs_name", "Baseline project", "Historical plan"),
    ]);
    let before = owner.state().calculation.as_ref().unwrap();
    let after = restored.state().calculation.as_ref().unwrap();
    assert_eq!(before.activities.len(), after.activities.len());
    for (original, restored) in before.activities.iter().zip(&after.activities) {
        assert_eq!(restored.key.project, "RESTORED");
        assert_eq!(original.key.activity, restored.key.activity);
        assert_eq!(original.values, restored.values);
    }
    let edited = path("restore-edit.xer");
    restored.export_xer_names(&edited).unwrap();
    let reopened = project_import::preview(std::fs::read(edited).unwrap(), TextEncoding::Utf8, context).unwrap();
    assert_eq!(reopened.document.input.project.id, "RESTORED");
    assert_eq!(reopened.document.name, "Historical plan");
}

#[test]
fn stale_baseline_removal_cannot_overwrite_a_newer_revision() {
    let (mut owner, mut store) = fixture();
    let id = owner.capture_baseline("Retain on conflict").unwrap();
    owner.save(&mut store).unwrap();
    let mut stale = Session::open(&store, "BASE").unwrap();
    stale.remove_baseline(&id).unwrap();
    owner.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    owner.save(&mut store).unwrap();
    assert!(stale.save(&mut store).is_err());
    let current = Session::open(&store, "BASE").unwrap();
    assert!(current.state().baselines.contains_key(&id));
    assert_eq!(current.state().baseline_assignments.get(&BaselineSlot::Primary), Some(&id));
}
#[test]
fn removal_requires_explicit_unassignment_and_preserves_undo_and_history() {
    let (mut s, mut store) = fixture();
    let id = s.capture_baseline("Remove only after unassign").unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.assign_baseline(BaselineSlot::Secondary, Some(&id))
.unwrap();
    s.save(&mut store).unwrap();
    let revision = s.revision();
    let original = bytes(s.state());
    let frozen = s.state().baselines[&id].snapshot_json.clone();
    assert!(s.remove_baseline(&id).unwrap_err().contains("assignment"));
    assert!(s.remove_baseline("unknown").is_err());
    assert_eq!(bytes(s.state()), original);
    s.assign_baseline(BaselineSlot::Primary, None).unwrap();
    assert!(s.remove_baseline(&id).is_err());
    s.assign_baseline(BaselineSlot::Secondary, None).unwrap();
    s.remove_baseline(&id).unwrap();
    assert!(!s.state().baselines.contains_key(&id));
    assert!(s.undo());
    assert_eq!(s.state().baselines[&id].snapshot_json, frozen);
    assert!(s.redo());
    s.save(&mut store).unwrap();
    assert!(
        !Session::open(&store, "BASE")
.unwrap()
.state()
.baselines
.contains_key(&id)
);
    s.restore(&store, revision).unwrap();
    assert_eq!(s.state().baselines[&id].snapshot_json, frozen);
    assert_eq!(s.state().baseline_assignments.len(), 2);
}
#[test]
fn captures_are_frozen_across_live_edits_schedule_and_all_slots() {
    let (mut s, mut store) = fixture();
    let original = bytes(s.document());
    let no_dates = s.capture_baseline("Input only").unwrap();
    assert!(s.baseline(&no_dates).unwrap().calculation.is_none());
    assert_eq!(bytes(s.document()), original);
    s.save(&mut store).unwrap();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let calc = bytes(&s.state().calculation);
    let saved = s.capture_baseline("Approved plan").unwrap();
    let frozen = bytes(&s.baseline(&saved).unwrap());
    assert_eq!(bytes(&s.state().calculation), calc);
    for slot in [
        BaselineSlot::Project,
        BaselineSlot::Primary,
        BaselineSlot::Secondary,
        BaselineSlot::Tertiary,
    ] {
        s.assign_baseline(slot, Some(&saved)).unwrap();
    }
    s.save(&mut store).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Edited","wbs":"ROOT","duration_hours":12}),
);
    assert!(s.state().calculation.is_none());
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "BASE").unwrap();
    assert_eq!(bytes(&reopened.baseline(&saved).unwrap()), frozen);
    assert_ne!(bytes(&reopened.state().calculation), calc);
    assert!(reopened.baseline(&no_dates).unwrap().calculation.is_none());
    assert_eq!(reopened.state().baseline_assignments.len(), 4);
    assert_eq!(
        bytes(&reopened.baseline(&saved).unwrap().document),
        original
);
}
#[test]
fn refused_capture_assignment_and_exports_leave_state_unchanged() {
    let (mut s, mut store) = fixture();
    for label in ["", "bad\nname"] {
        let before = bytes(s.state());
        assert!(s.capture_baseline(label).is_err());
        assert_eq!(bytes(s.state()), before);
    }
    s.schedule().unwrap();
    assert!(
        s.capture_baseline("Unsaved")
.unwrap_err()
.contains("Commit")
);
    s.save(&mut store).unwrap();
    let id = s.capture_baseline("Plan").unwrap();
    s.save(&mut store).unwrap();
    let before = bytes(s.state());
    assert!(
        s.assign_baseline(BaselineSlot::Primary, Some("unknown"))
.is_err()
);
    assert!(s.capture_baseline("Plan ").is_err());
    assert_eq!(bytes(s.state()), before);
    let export = path("baseline.json");
    s.export_baseline(&id, &export).unwrap();
    assert_eq!(
        std::fs::read(&export).unwrap(),
        bytes(&s.baseline(&id).unwrap())
);
    assert!(s.export_baseline(&id, &export).is_err());
    let xer = path("xer");
    // exports a project that has baselines; the XER carries none of SAM's local ones and no longer warns), where it refused.
    s.export_xer(&xer, "2110-01-06", "CAD").unwrap();
    assert!(xer.exists());
    let native = path("sam.json");
    // SAM's own project file keeps the baselines since 0.4.8 (it refused a project that had any).
    s.export_project(&native).unwrap();
    assert_eq!(bytes(sam_commands::import_session(&native).unwrap().state()), before);
    std::fs::remove_file(&native).unwrap();
    s.export_document_only(&native).unwrap();
    assert_eq!(std::fs::read(native).unwrap(), bytes(s.document()));
    assert_eq!(bytes(s.state()), before);
}
#[test]
fn history_undo_backup_and_conflict_preserve_original_capture() {
    let (mut s, mut store) = fixture();
    let id = s.capture_baseline("Plan").unwrap();
    let frozen = bytes(&s.baseline(&id).unwrap());
    assert!(s.undo());
    assert!(s.state().baselines.is_empty());
    assert!(s.redo());
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut store).unwrap();
    let capture_revision = s.revision();
    let raw = store.revision_payload("BASE", capture_revision).unwrap();
    let mut stale = Session::open(&store, "BASE").unwrap();
    s.assign_baseline(BaselineSlot::Primary, None).unwrap();
    assert!(
        !s.state()
.baseline_assignments
.contains_key(&BaselineSlot::Primary)
);
    assert!(s.undo());
    assert!(s.redo());
    s.save(&mut store).unwrap();
    stale
.assign_baseline(BaselineSlot::Secondary, Some(&id))
.unwrap();
    assert!(stale.save(&mut store).unwrap_err().contains("conflict"));
    assert!(stale.dirty());
    s.restore(&store, 1).unwrap();
    assert!(s.state().baselines.is_empty());
    assert!(
        s.notices()
.iter()
.any(|n| n.contains(&id) && n.contains("Saved revision"))
);
    s.save(&mut store).unwrap();
    let mut restored = Session::recover(&store, "BASE", capture_revision).unwrap();
    assert_eq!(bytes(&restored.baseline(&id).unwrap()), frozen);
    restored.save(&mut store).unwrap();
    assert_eq!(
        store.revision_payload("BASE", capture_revision).unwrap(),
        raw
);
    let backup = path("backup.db");
    store.backup(&backup).unwrap();
    let b = Workspace::open_read_only(&backup).unwrap();
    assert_eq!(
        bytes(&Session::open(&b, "BASE").unwrap().baseline(&id).unwrap()),
        frozen
);
}
#[test]
fn storage_rejects_tampered_snapshot_and_dangling_assignment_atomically() {
    let (mut s, mut store) = fixture();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let id = s.capture_baseline("Plan").unwrap();
    s.save(&mut store).unwrap();
    let revision = s.revision();
    let raw = store.revision_payload("BASE", revision).unwrap();
    let mut changed = s.state().clone();
    changed
.baselines
.get_mut(&id)
.unwrap()
.snapshot_json
.push_str("tampered");
    assert!(store.save(revision, &changed).is_err());
    let mut dangling = s.state().clone();
    dangling
.baseline_assignments
.insert(BaselineSlot::Project, "missing".into());
    assert!(store.save(revision, &dangling).is_err());
    let mut wrong_owner = s.state().clone();
    wrong_owner.document.input.project.id = "OTHER".into();
    assert!(store.save(0, &wrong_owner).is_err());
    assert_eq!(store.load("BASE").unwrap().revision, revision);
    assert_eq!(store.revision_payload("BASE", revision).unwrap(), raw);
    let mut future = json!(s.state());
    future["baselines"][&id]["unexpected"] = json!(true);
    assert!(
        sam_domain::strict_json::parse::<sam_domain::workspace::ProjectState>(&bytes(&future))
.is_err()
);
}
#[test]
fn historic_calculation_is_preserved_without_becoming_live_output() {
    let (mut s, mut store) = fixture();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let id = s.capture_baseline("Plan").unwrap();
    let mut state = s.state().clone();
    let capsule = state.baselines.remove(&id).unwrap();
    let mut baseline = capsule.read(&id, "BASE").unwrap();
    baseline.calculation.as_mut().unwrap().engine_source_sha256 = "0".repeat(64);
    let baseline = sam_domain::baselines::Baseline::capture(&baseline).unwrap();
    let historical_id = baseline.id();
    state.baselines.insert(historical_id.clone(), baseline);
    store.save(s.revision(), &state).unwrap();
    let opened = Session::open(&store, "BASE").unwrap();
    assert_eq!(
        opened
.baseline(&historical_id)
.unwrap()
.calculation
.as_ref()
.unwrap()
.engine_source_sha256,
        "0".repeat(64)
);
    assert_ne!(
        opened
.state()
.calculation
.as_ref()
.unwrap()
.engine_source_sha256,
        "0".repeat(64)
);
}

#[test]
fn duplicate_json_keys_and_false_calculation_input_pins_are_refused() {
    let (mut s, mut store) = fixture();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let id = s.capture_baseline("Plan").unwrap();
    let mut state = s.state().clone();
    let capsule = state.baselines.remove(&id).unwrap();
    let mut baseline = capsule.read(&id, "BASE").unwrap();
    baseline.calculation.as_mut().unwrap().input_sha256 = "0".repeat(64);
    let baseline = sam_domain::baselines::Baseline::capture(&baseline).unwrap();
    state.baselines.insert(baseline.id(), baseline);
    assert!(
        store
.save(s.revision(), &state)
.unwrap_err()
.contains("provenance")
);
    let mut value = json!(s.state());
    value["baseline_assignments"] = json!({"primary":id});
    let text = serde_json::to_string(&value).unwrap().replacen(
        "\"baseline_assignments\":",
        "\"baseline_assignments\":{},\"baseline_assignments\":",
        1,
);
    assert!(
        sam_domain::strict_json::parse::<sam_domain::workspace::ProjectState>(text.as_bytes())
.is_err()
);
}

#[test]
fn imported_source_and_opaque_inputs_are_frozen_without_importing_dates_as_calculation() {
    let (s, _) = fixture();
    let export = sam_exchange::project_export::export(s.document(), "2110-01-06", "CAD").unwrap();
    let raw = String::from_utf8(export.bytes)
.unwrap()
.replace(
            "%E",
            "%T\tUNKNOWN_VENDOR\r\n%F\tpayload\r\n%R\tkeep-exact\r\n%E",
)
.into_bytes();
    let preview = sam_exchange::project_import::preview(
        raw.clone(),
        sam_exchange::TextEncoding::Utf8,
        sam_exchange::project_import::ImportContext::from_settings(&s.document().settings),
)
.unwrap();
    let mut imported = Session::new(preview.document).unwrap();
    let mut store = Workspace::create(&path("source.db")).unwrap();
    imported.save(&mut store).unwrap();
    let id = imported.capture_baseline("Source copy").unwrap();
    imported.save(&mut store).unwrap();
    assert!(imported.baseline(&id).unwrap().calculation.is_none());
    assert_eq!(
        imported
.baseline(&id)
.unwrap()
.document
.source_xer
.as_ref()
.unwrap()
.bytes,
        raw
);
    let out = path("original.xer");
    imported.export_original_xer(&out).unwrap();
    assert_eq!(std::fs::read(out).unwrap(), raw);
    // tfR2: refusefix F7 made these two exports write the file instead of refusing.
    imported.export_xer_names(&path("names.xer")).unwrap();
    imported.export_xer_source_edits(&path("codes.xer")).unwrap();
    let mut opaque = new_document("OPAQUE", "Opaque", "2110-01-06 08:00").unwrap();
    opaque
.input
.calendar
.exceptions
.push(json!({"vendor_unknown":"retained"}));
    let mut local = Session::new(opaque).unwrap();
    local.save(&mut store).unwrap();
    let opaque_id = local.capture_baseline("Opaque copy").unwrap();
    assert_eq!(
        local
.baseline(&opaque_id)
.unwrap()
.document
.input
.calendar
.exceptions,
        local.document().input.calendar.exceptions
);
}

#[test]
fn frozen_json_identity_survives_reserialization_and_legacy_source_encoding() {
    use sam_domain::baselines::Baseline;
    let golden = include_str!("../../../tests/fixtures/synthetic/baseline-v1.json");
    let capsule = Baseline {
        snapshot_json: golden.into(),
        inherited_from: None,
        xml_source: None,
        display_id: None,
        converted_from: None,
        captured_as: None,
        baseline_type: None,
        date_added: None,
        last_update: None,
        shown: None,
    };
    let id = "106ccd6c2be7be8d25a0148e4a3c109e69d31fadbc171effc67f43245f81d9fc";
    assert_eq!(capsule.id(), id);
    capsule.read(id, "BASELINE-RESERVED").unwrap();
    let spaced = Baseline {
        snapshot_json: format!("\n{golden}\n"),
        inherited_from: None,
        xml_source: None,
        display_id: None,
        converted_from: None,
        captured_as: None,
        baseline_type: None,
        date_added: None,
        last_update: None, shown: None,
    };
    let content = spaced.read(&spaced.id(), "BASELINE-RESERVED").unwrap();
    assert_ne!(sam_domain::sha256(&bytes(&content)), spaced.id());
    assert_eq!(spaced.snapshot_json, format!("\n{golden}\n"));
    let mut value: Value = serde_json::from_str(golden).unwrap();
    value["calculation"] = Value::Null;
    value["document"]["source_xer"] = json!({"encoding":"utf-8","sha256":sam_domain::sha256(b"legacy"),"bytes":b"legacy".to_vec()});
    let legacy = Baseline {
        snapshot_json: serde_json::to_string(&value).unwrap(),
        inherited_from: None,
        xml_source: None,
        display_id: None,
        converted_from: None,
        captured_as: None,
        baseline_type: None,
        date_added: None,
        last_update: None,
        shown: None,
    };
    let parsed = legacy.read(&legacy.id(), "BASELINE-RESERVED").unwrap();
    assert_eq!(
        parsed.document.source_xer.as_ref().unwrap().bytes,
        b"legacy"
);
    assert_ne!(bytes(&parsed), legacy.snapshot_json.as_bytes());
    // Today's live document validation cannot prevent retaining historical data.
    let (mut s, mut store) = fixture();
    value["document"]["input"]["project"]["id"] = json!("BASE");
    value["document"]["input"]["activities"][0]["duration_hours"] = json!(0);
    let historical = Baseline {
        snapshot_json: serde_json::to_string(&value).unwrap(),
        inherited_from: None,
        xml_source: None,
        display_id: None,
        converted_from: None,
        captured_as: None,
        baseline_type: None,
        date_added: None,
        last_update: None,
        shown: None,
    };
    let historical_id = historical.id();
    let mut state = s.state().clone();
    state.baselines.insert(historical_id.clone(), historical);
    store.save(s.revision(), &state).unwrap();
    s = Session::open(&store, "BASE").unwrap();
    assert_eq!(
        s.baseline(&historical_id)
.unwrap()
.document
.input
.activities[0]
.duration_hours,
        sam_domain::schedule::Hours::ZERO
);
}

#[test]
fn unreadable_snapshot_does_not_block_live_edit_save_raw_export_or_recovery() {
    let (mut s, mut store) = fixture();
    let id = s.capture_baseline("Retained plan").unwrap();
    s.save(&mut store).unwrap();
    let mut damaged = s.state().clone();
    damaged
.baselines
.get_mut(&id)
.unwrap()
.snapshot_json
.push_str("invalid");
    let raw = serde_json::to_string(&damaged).unwrap();
    let digest = sam_domain::sha256(raw.as_bytes());
    let c = rusqlite::Connection::open(store.path()).unwrap();
    c.execute(
        "UPDATE projects SET payload=?1,sha256=?2 WHERE project_id='BASE'",
        rusqlite::params![raw, digest],
)
.unwrap();
    c.execute(
        "UPDATE revisions SET payload=?1,sha256=?2 WHERE project_id='BASE' AND revision=2",
        rusqlite::params![raw, digest],
)
.unwrap();
    drop(c);
    let mut opened = Session::open(&store, "BASE").unwrap();
    assert!(
        opened
.notices()
.iter()
.any(|n| n.contains(&id) && n.contains("export-only"))
);
    assert!(!opened.pending_leveling_cleanup());
    assert_eq!(
        opened.list_baselines()[0].calculation,
        "unreadable_export_only"
);
    assert!(
        opened
.assign_baseline(BaselineSlot::Primary, Some(&id))
.is_err()
);
    let before_refusal = bytes(opened.state());
    assert!(opened.remove_baseline(&id).is_err());
    assert_eq!(bytes(opened.state()), before_refusal);
    let out = path("damaged.json");
    opened.export_baseline(&id, &out).unwrap();
    assert_eq!(
        std::fs::read(out).unwrap(),
        damaged.baselines[&id].snapshot_json.as_bytes()
);
    apply(
        &mut opened,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Live edit","wbs":"ROOT","duration_hours":7}),
);
    opened.save(&mut store).unwrap();
    assert_eq!(
        Session::open(&store, "BASE")
.unwrap()
.document()
.activity_names["A"],
        "Live edit"
);
    opened.restore(&store, 1).unwrap();
    opened.save(&mut store).unwrap();
    let mut recovered = Session::recover(&store, "BASE", 2).unwrap();
    recovered.save(&mut store).unwrap();
    assert_eq!(recovered.state().baselines[&id], damaged.baselines[&id]);
}
