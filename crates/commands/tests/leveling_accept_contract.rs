#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::{leveling::WorkspaceLevelingProposal, sha256};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "sam-lev-accept-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
))
}
fn bytes(v: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn fixture() -> (Session, Workspace) {
    let mut s =
        Session::new(new_document("ACCEPT", "Acceptance", "2104-01-02 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}),
    ] {
        apply(&mut s, v);
    }
    for (id, d, h) in [("A", 4, "4"), ("B", 2, "2"), ("C", 2, "1")] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":d}),
);
        apply(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":h,"remaining_units_hours":h}),
);
    }
    apply(
        &mut s,
        json!({"command":"link","predecessor":"B","successor":"C"}),
);
    s.schedule().unwrap();
    let mut store = Workspace::create(&path("db")).unwrap();
    s.save(&mut store).unwrap();
    (Session::open(&store, "ACCEPT").unwrap(), store)
}
fn request(s: &Session) -> Vec<u8> {
    bytes(
        &json!({"kind":"sam_serial_leveling_v1","document_sha256":sha256(&bytes(s.document())),"priorities":[
        {"activity_id":"A","priority":1},{"activity_id":"B","priority":0},{"activity_id":"C","priority":-1}]}),
)
}
fn proposal(s: &Session) -> WorkspaceLevelingProposal {
    s.prepare_leveling(&request(s)).unwrap()
}
fn accept(s: &mut Session, store: &mut Workspace) {
    let p = proposal(s);
    s.accept_leveling(store, &bytes(&p), &path("backup.db"))
.unwrap();
}

#[test]
fn lan_full_state_scope_covers_saved_and_frozen_level_group() {
    use sam_commands::{lan::project_read_scope, leveling_group};

    let (original, mut store) = fixture();
    let mut peer_doc = original.document().clone();
    peer_doc.input.project.id = "PEER".into();
    peer_doc.settings.default_project = "PEER".into();
    let mut peer = Session::new(peer_doc).unwrap();
    peer.save(&mut store).unwrap();
    let options = serde_json::from_value(json!({
        "projects":[{"id":"ACCEPT","revision":1},{"id":"PEER","revision":1}],
        "options_from":"PEER"
    })).unwrap();
    leveling_group::save_options(&mut store, options).unwrap();
    let owner = store.load("ACCEPT").unwrap().state;
    assert_eq!(project_read_scope(&owner).unwrap().into_keys().collect::<Vec<_>>(), ["PEER"]);

    let member = |id: &str| json!({
        "project_id":id,"revision":2,"shared_resource_ids":{"R":"CREW"},
        "priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1},{"activity_id":"C","priority":2}]
    });
    let request = serde_json::from_value(json!({"projects":[member("ACCEPT"),member("PEER")]})).unwrap();
    let proposal = leveling_group::prepare_leveling(&store, request).unwrap();
    leveling_group::accept_leveling(&mut store, proposal, &path("group-backup.db")).unwrap();
    let mut owner = Session::open(&store, "ACCEPT").unwrap().state().clone();
    owner.leveling_options = None;
    assert_eq!(project_read_scope(&owner).unwrap().into_keys().collect::<Vec<_>>(), ["PEER"]);
    owner.accepted_leveling = None;
    assert!(project_read_scope(&owner).unwrap().is_empty());
}

/// Somebody who may not see costs gets the leveled dates like everybody else, and their SAM can check them.
#[test]
fn a_leveled_project_without_its_costs_keeps_its_leveled_dates() {
    use sam_domain::privileges::{Visibility, redact_value};
    let (mut s, mut store) = fixture();
    apply(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"USD","amount":"31337.5"}}));
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    accept(&mut s, &mut store);
    let sees = Visibility { costs: false, ..Visibility::full() };
    let mut answer = json!({"revision": s.revision(), "state": s.state()});
    assert!(answer.to_string().contains("31337.5"));
    redact_value(&mut answer, &sees);
    sam_commands::reader_view::finish(&mut answer, &sees).unwrap();
    assert!(!answer.to_string().contains("31337"));
    let shown: sam_domain::workspace::ProjectState = serde_json::from_value(answer["state"].clone()).unwrap();
    let opened = Session::from_persisted_state(shown, s.revision()).unwrap();
    assert!(opened.notices().is_empty(), "{:?}", opened.notices());
    let dates = |s: &Session| bytes(&s.state().accepted_leveling.as_ref().unwrap().proposal.report.activities);
    assert_eq!(dates(&opened), dates(&s));
}

#[test]
fn global_names_preview_discloses_accepted_leveling_removal() {
    let (mut s, mut store) = fixture();
    let rows = vec![sam_commands::GlobalNameChange { activity_id: "A".into(), old_name: "A".into(), new_name: "Renamed".into() }];
    assert!(!s.preview_global_names(rows.clone()).unwrap().removes_accepted_leveling());
    accept(&mut s, &mut store);
    let accepted = bytes(&s.state().accepted_leveling);
    let preview = s.preview_global_names(rows).unwrap();
    assert!(preview.removes_accepted_leveling());
    assert_eq!(bytes(&s.state().accepted_leveling), accepted);
    s.apply_global_names_preview(preview).unwrap();
    assert!(s.state().accepted_leveling.is_none());
    assert!(s.undo());
    assert_eq!(bytes(&s.state().accepted_leveling), accepted);
}

/// As an older build saved it, and with a result this build does not get: set aside on opening.
fn leveled_otherwise_by_an_older_build(state: &mut sam_domain::workspace::ProjectState) {
    let proposal = &mut state.accepted_leveling.as_mut().unwrap().proposal;
    proposal.guard_source_sha256 = "0".repeat(64);
    proposal.report.activities[0].proposed_finish = "2199-12-31 17:00".into();
}

/// A project handed over in one file (22 Dec 2026: a student hands in a leveled schedule with its baseline): everything is there on
/// import, checked as opening checks it, and a copy beside another project of the same ID keeps it all.
#[test]
fn a_project_file_keeps_the_baseline_the_leveled_result_and_the_dates() {
    let (mut s, mut store) = fixture();
    s.capture_baseline("Contract plan").unwrap();
    s.save(&mut store).unwrap();
    let p = proposal(&s);
    s.accept_leveling(&mut store, &bytes(&p), &path("hand-in-backup.db")).unwrap();
    s.save(&mut store).unwrap();
    let file = path("hand-in.sam.json");
    s.export_project(&file).unwrap();
    let mut read = sam_commands::import_session(&file).unwrap();
    assert!(read.dirty() && read.revision() == 0, "a new, unsaved project");
    assert_eq!(bytes(read.state()), bytes(s.state()));
    let leveled = |s: &Session| s.state().accepted_leveling.as_ref().unwrap().proposal.report.activities.clone();
    // The teacher's workspace, with the first student's project already in it.
    let mut teacher = Workspace::create(&path("teacher.db")).unwrap();
    read.save(&mut teacher).unwrap();
    let mut second = sam_commands::import_session(&file).unwrap();
    second.as_new_project("ACCEPT-1").unwrap();
    second.save(&mut teacher).unwrap();
    for id in ["ACCEPT", "ACCEPT-1"] {
        let held = Session::open(&teacher, id).unwrap();
        assert!(held.notices().is_empty(), "{id}: {:?}", held.notices());
        assert_eq!(held.state().baselines.len(), 1, "{id}");
        assert_eq!(leveled(&held), leveled(&s), "{id}");
        assert_eq!(held.state().calculation.is_some(), s.state().calculation.is_some(), "{id}");
    }
    // A file of a later format says so, a changed one is refused, and a project of inputs alone keeps the form every version reads.
    let text = std::fs::read_to_string(&file).unwrap();
    let later = path("later.sam.json");
    std::fs::write(&later, text.replacen("\"sam_project_file\":2", "\"sam_project_file\":3", 1)).unwrap();
    assert!(sam_commands::import_session(&later).err().unwrap().contains("newer version"));
    let changed = path("changed.sam.json");
    std::fs::write(&changed, text.replacen("\"placement_order\":1", "\"placement_order\":7", 1)).unwrap();
    assert!(sam_commands::import_session(&changed).is_err());
    let plain = Session::new(s.document().clone()).unwrap();
    assert_eq!(plain.export_project_bytes().unwrap(), bytes(plain.document()));
}

/// Every update of SAM used to set a saved leveling scenario aside, however little it changed (22 Dec 2026: a class would hand in
/// leveled schedules made with one version and opened with another).
#[test]
fn a_scenario_an_older_build_saved_stays_when_this_build_levels_the_same() {
    let (mut s, mut store) = fixture();
    accept(&mut s, &mut store);
    let mut old = s.state().clone();
    let proposal = &mut old.accepted_leveling.as_mut().unwrap().proposal;
    proposal.guard_source_sha256 = "0".repeat(64);
    proposal.report.engine_source_sha256 = "1".repeat(64);
    let scenario = bytes(&old.accepted_leveling);
    store.save(2, &old).unwrap();
    let raw = store.revision_payload("ACCEPT", 3).unwrap();
    let mut opened = Session::open(&store, "ACCEPT").unwrap();
    assert_eq!(bytes(&opened.state().accepted_leveling), scenario);
    assert!(opened.notices().is_empty() && !opened.pending_leveling_cleanup() && !opened.dirty());
    // It goes on through a change that keeps scenarios, a save and a reopen, and the saved revision is untouched.
    opened.capture_baseline("With the older scenario").unwrap();
    opened.save(&mut store).unwrap();
    assert_eq!(bytes(&Session::open(&store, "ACCEPT").unwrap().state().accepted_leveling), scenario);
    assert_eq!(store.revision_payload("ACCEPT", 3).unwrap(), raw);
    // A proposal still has to be this build's own to be accepted.
    let mut foreign = sam_domain::leveling::WorkspaceLevelingProposal::clone(&self::proposal(&s));
    foreign.guard_source_sha256 = "0".repeat(64);
    assert!(s.accept_leveling(&mut store, &bytes(&foreign), &path("foreign.db")).unwrap_err().contains("with this build"));
}

#[test]
fn global_names_preview_rejects_cleanup_transition_with_identical_state() {
    let (mut session, mut store) = fixture();
    accept(&mut session, &mut store);
    let mut old = session.state().clone();
    old.calculation = None;
    leveled_otherwise_by_an_older_build(&mut old);
    store.save(2, &old).unwrap();
    let mut session = Session::open(&store, "ACCEPT").unwrap();
    let original_revision = store.revision_payload("ACCEPT", 3).unwrap();
    assert!(session.pending_leveling_cleanup());
    session.save(&mut store).unwrap();
    let clean_state = bytes(session.state());
    let rows = vec![sam_commands::GlobalNameChange { activity_id: "B".into(), old_name: "B".into(), new_name: "Changed B".into() }];
    let stale = session.preview_global_names(rows.clone()).unwrap();
    assert!(!stale.removes_accepted_leveling());
    session.restore(&store, 3).unwrap();
    assert_eq!(bytes(session.state()), clean_state);
    assert!(session.pending_leveling_cleanup());
    assert!(session.apply_global_names_preview(stale).unwrap_err().contains("changed since preview"));
    assert_eq!(bytes(session.state()), clean_state);
    let fresh = session.preview_global_names(rows).unwrap();
    assert!(fresh.removes_accepted_leveling());
    session.apply_global_names_preview(fresh).unwrap();
    assert!(session.undo());
    assert_eq!(bytes(session.state()), clean_state);
    assert!(session.pending_leveling_cleanup());
    assert_eq!(store.revision_payload("ACCEPT", 3).unwrap(), original_revision);
}

#[test]
fn saved_layout_preserves_accepted_leveling_but_invalidates_pending_proposal_identity() {
    let (mut s, mut store) = fixture();
    let old = proposal(&s);
    s.save_activity_layout("View", Default::default(), false)
.unwrap();
    s.save(&mut store).unwrap();
    assert!(
        s.accept_leveling(&mut store, &bytes(&old), &path("no-backup.db"))
.unwrap_err()
.contains("conflict")
);
    accept(&mut s, &mut store);
    let accepted = bytes(&s.state().accepted_leveling);
    s.save_activity_layout(
        "View",
        sam_domain::layouts::ActivityLayout {
            filter: "A".into(),
..Default::default()
        },
        true,
)
.unwrap();
    s.save(&mut store).unwrap();
    let s = Session::open(&store, "ACCEPT").unwrap();
    assert_eq!(bytes(&s.state().accepted_leveling), accepted);
    let report = s.activity_report().unwrap();
    assert!(report.accepted_leveling_present);
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].activity_id, "A");
    assert!(report.scope.contains("excluded"));
    let csv = path("cpm.csv");
    s.export_csv(&csv).unwrap_or_else(|e| panic!("{e}"));
    assert!(csv.exists());
}

#[test]
fn accepted_leveling_does_not_stop_baseline_capture() {
    // baselines a leveled project: the capture is staged, the scenario is kept.
    let (mut s, mut store) = fixture();
    accept(&mut s, &mut store);
    let history = store.history("ACCEPT").unwrap();
    s.capture_baseline("Plan").unwrap_or_else(|e| panic!("capture with an accepted leveling scenario: {e}"));
    assert!(s.state().accepted_leveling.is_some());
    assert_eq!(s.state().baselines.len(), 1);
    assert_eq!(store.history("ACCEPT").unwrap(), history, "staged, not yet committed");
}

#[test]
fn acceptance_recomputes_separate_dates_backs_up_and_reopens_without_changing_inputs() {
    let (mut s, mut store) = fixture();
    let before = bytes(s.state());
    let doc = bytes(s.document());
    let calc = json!(s.state().calculation);
    let p = proposal(&s);
    assert_eq!(bytes(s.state()), before);
    assert!(!s.dirty());
    assert!(!s.can_undo());
    let rows = &p.report.activities;
    // Jan02 is Wednesday; B first, C after B, then A after both because C consumes half capacity.
    assert_eq!(rows[1].proposed_start, "2104-01-02 08:00");
    assert_eq!(rows[2].proposed_start, "2104-01-02 10:00");
    assert_eq!(rows[0].proposed_start, "2104-01-02 13:00");
    let backup = path("backup.db");
    assert_eq!(
        s.accept_leveling(&mut store, &bytes(&p), &backup).unwrap(),
        2
);
    assert_eq!(bytes(s.document()), doc);
    assert_eq!(json!(s.state().calculation), calc);
    assert!(!s.dirty());
    let b = Workspace::open(&backup).unwrap();
    assert_eq!(bytes(Session::open(&b, "ACCEPT").unwrap().state()), before);
    assert_eq!(
        bytes(Session::open(&store, "ACCEPT").unwrap().state()),
        bytes(s.state())
);
    let file = path("scenario.json");
    s.export_leveling(&file).unwrap();
    assert!(s.export_leveling(&file).is_err());
    for kind in ["csv", "xer"] {
        let out = path(kind);
        let err = if kind == "csv" {
            s.export_csv(&out)
        } else {
            s.export_xer(&out, "2104-01-02", "CAD").map(|_| ())
        };
        // The standard behaviour exports a leveled project too: the accepted scenario no longer stops the export.
        // SAM's own leveling of a local project carries the Schedule's dates and the accepted_leveling warning.
        err.unwrap_or_else(|e| panic!("{kind} export with an accepted leveling scenario: {e}"));
        assert!(out.exists(), "{kind} export wrote no file");
    }
    let input = path("sam.json");
    s.export_document_only(&input).unwrap();
    assert_eq!(std::fs::read(input).unwrap(), doc);
    assert_eq!(store.history("ACCEPT").unwrap(), vec![2, 1]);
}

#[test]
fn tampered_rows_hashes_schema_and_stale_revision_refuse_without_backup_or_history() {
    let (mut s, mut store) = fixture();
    let good = json!(proposal(&s));
    let before = bytes(s.state());
    let mut cases = vec![];
    for (field, value, needle) in [
        ("revision", json!(7), "revision/state"),
        ("state_sha256", json!("0".repeat(64)), "revision/state"),
        (
            "guard_source_sha256",
            json!("0".repeat(64)),
            "source identity",
),
        ("kind", json!("unknown"), "unknown variant"),
        ("extra", json!(true), "unknown field"),
    ] {
        let mut v = good.clone();
        v[field] = value;
        cases.push((v, needle));
    }
    for (field, value, needle) in [
        (
            "engine_source_sha256",
            json!("0".repeat(64)),
            "source identity",
),
        ("document_sha256", json!("0".repeat(64)), "recomputation"),
        ("request_sha256", json!("0".repeat(64)), "recomputation"),
        ("read_only", json!(false), "recomputation"),
        ("scope", json!("verified"), "recomputation"),
    ] {
        let mut v = good.clone();
        v["report"][field] = value;
        cases.push((v, needle));
    }
    let mut v = good.clone();
    v["report"]["activities"][0]["proposed_start"] = json!("2104-01-03 08:00");
    cases.push((v, "recomputation"));
    for (v, needle) in cases {
        let b = path("absent.db");
        let e = s.accept_leveling(&mut store, &bytes(&v), &b).unwrap_err();
        assert!(e.contains(needle), "{e}");
        assert!(!b.exists());
        assert_eq!(bytes(s.state()), before);
        assert!(!s.dirty());
        assert!(!s.can_undo());
        assert_eq!(store.history("ACCEPT").unwrap(), vec![1]);
    }
}

#[test]
fn recursive_duplicate_keys_in_raw_document_request_proposal_and_storage_refuse() {
    let (mut s, mut store) = fixture();
    let doc = String::from_utf8(bytes(s.document())).unwrap();
    let dup = doc.replacen(
        "\"remaining_units_hours\":\"4\"",
        "\"remaining_units_hours\":\"4\",\"remaining_units_hours\":\"4\"",
        1,
);
    assert_ne!(dup, doc);
    let imported = path("duplicate.sam.json");
    std::fs::write(&imported, &dup).unwrap();
    assert!(
        sam_commands::import_project(&imported)
.unwrap_err()
.contains("Duplicate JSON")
);
    let mut req: Value = serde_json::from_slice(&request(&s)).unwrap();
    req["document_sha256"] = json!(sha256(dup.as_bytes()));
    assert!(
        sam_commands::preview_leveling(dup.as_bytes(), &bytes(&req))
.unwrap_err()
.contains("Duplicate JSON")
);
    let req = String::from_utf8(request(&s)).unwrap().replacen(
        "\"priority\":1",
        "\"priority\":1,\"priority\":1",
        1,
);
    assert!(
        s.prepare_leveling(req.as_bytes())
.unwrap_err()
.contains("Duplicate JSON")
);
    let good = String::from_utf8(bytes(&proposal(&s))).unwrap();
    let dup = good.replacen("\"revision\":1", "\"revision\":1,\"revision\":1", 1);
    let b = path("absent.db");
    assert!(
        s.accept_leveling(&mut store, dup.as_bytes(), &b)
.unwrap_err()
.contains("Duplicate JSON")
);
    assert!(!b.exists());
    let state = String::from_utf8(bytes(s.state())).unwrap();
    let dup = state.replacen(
        "\"remaining_units_hours\":\"4\"",
        "\"remaining_units_hours\":\"4\",\"remaining_units_hours\":\"4\"",
        1,
);
    let con = rusqlite::Connection::open(store.path()).unwrap();
    con.execute(
        "UPDATE projects SET payload=?1,sha256=?2",
        rusqlite::params![dup, sha256(dup.as_bytes())],
)
.unwrap();
    assert!(
        Session::open(&store, "ACCEPT")
.err()
.unwrap()
.contains("Duplicate JSON")
);
    assert!(Session::recover(&store, "ACCEPT", 1).is_ok());
}

#[test]
fn editing_scheduling_clear_and_undo_redo_preserve_whole_states() {
    let (mut s, mut store) = fixture();
    accept(&mut s, &mut store);
    let accepted = bytes(s.state());
    assert!(s.undo());
    assert!(s.state().accepted_leveling.is_none());
    assert!(s.dirty());
    assert!(s.redo());
    assert_eq!(bytes(s.state()), accepted);
    assert!(!s.dirty());
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Renamed","wbs":"ROOT","duration_hours":4}),
);
    assert!(s.state().accepted_leveling.is_none());
    assert!(s.undo());
    assert_eq!(bytes(s.state()), accepted);
    assert!(s.schedule_at("invalid").is_err());
    assert_eq!(bytes(s.state()), accepted);
    s.schedule().unwrap();
    assert!(s.state().accepted_leveling.is_some());
    s.schedule_at("2104-01-03 08:00").unwrap();
    assert!(s.state().accepted_leveling.is_none());
    assert!(s.notices().iter().any(|n| n.contains("scenario removed")));
    assert!(s.undo());
    assert_eq!(bytes(s.state()), accepted);
    assert!(s.clear_leveling());
    assert!(!s.clear_leveling());
    assert!(s.undo());
    assert_eq!(bytes(s.state()), accepted);
    assert!(s.redo());
    s.save(&mut store).unwrap();
    assert!(
        Session::open(&store, "ACCEPT")
.unwrap()
.state()
.accepted_leveling
.is_none()
);
    s.restore(&store, 2).unwrap();
    assert!(s.state().accepted_leveling.is_some());
    assert!(s.state().calculation.is_none());
    s.save(&mut store).unwrap();
    let mut r = Session::recover(&store, "ACCEPT", 2).unwrap();
    assert!(r.state().accepted_leveling.is_some());
    r.save(&mut store).unwrap();
    assert!(
        Session::open(&store, "ACCEPT")
.unwrap()
.state()
.accepted_leveling
.is_some()
);
}

#[test]
fn backup_failure_dirty_and_concurrent_writers_never_commit_partial_acceptance() {
    let (mut s, mut store) = fixture();
    let p = bytes(&proposal(&s));
    let before = bytes(s.state());
    let b = path("existing.db");
    std::fs::write(&b, b"keep").unwrap();
    assert!(s.accept_leveling(&mut store, &p, &b).is_err());
    assert_eq!(std::fs::read(&b).unwrap(), b"keep");
    assert_eq!(bytes(s.state()), before);
    assert_eq!(store.history("ACCEPT").unwrap(), vec![1]);
    let mut other = Session::open(&store, "ACCEPT").unwrap();
    other.schedule_at("2104-01-03 08:00").unwrap();
    other.save(&mut store).unwrap();
    let b = path("absent.db");
    assert!(
        s.accept_leveling(&mut store, &p, &b)
.unwrap_err()
.contains("workspace revision/state")
);
    assert!(!b.exists());
    assert_eq!(bytes(s.state()), before);
    assert!(!s.can_undo());
    s.schedule_at("2104-01-03 08:00").unwrap();
    assert!(
        s.prepare_leveling(&request(&s))
.unwrap_err()
.contains("Commit")
);
    assert!(
        s.accept_leveling(&mut store, &p, &b)
.unwrap_err()
.contains("Commit")
);
}

#[test]
fn same_source_tamper_refuses_and_old_build_output_is_set_aside_with_history_intact() {
    let (mut s, mut store) = fixture();
    accept(&mut s, &mut store);
    let mut corrupt = s.state().clone();
    corrupt
.accepted_leveling
.as_mut()
.unwrap()
.proposal
.report
.activities[0]
.proposed_finish = "2104-01-03 17:00".into();
    store.save(2, &corrupt).unwrap();
    assert!(
        Session::open(&store, "ACCEPT")
.err()
.unwrap()
.contains("recomputation")
);
    assert!(Session::recover(&store, "ACCEPT", 3).is_err());
    sam_commands::export_revision(&store, "ACCEPT", 3, &path("exact.json")).unwrap();
    let mut recovered = Session::recover(&store, "ACCEPT", 2).unwrap();
    recovered.save(&mut store).unwrap();
    let mut old = recovered.state().clone();
    leveled_otherwise_by_an_older_build(&mut old);
    store.save(4, &old).unwrap();
    let raw = store.revision_payload("ACCEPT", 5).unwrap();
    let mut reopened = Session::open(&store, "ACCEPT").unwrap();
    assert!(reopened.state().accepted_leveling.is_none());
    assert!(reopened.dirty());
    assert!(reopened.notices()[0].contains("revision 5 keeps it"));
    assert_eq!(bytes(reopened.document()), bytes(&old.document));
    assert_eq!(store.revision_payload("ACCEPT", 5).unwrap(), raw);
    assert_eq!(store.load("ACCEPT").unwrap().revision, 5);
    assert!(
        Session::recover(&store, "ACCEPT", 5)
.unwrap()
.state()
.accepted_leveling
.is_none()
);
    reopened.save(&mut store).unwrap();
    assert!(reopened.notices().is_empty());
    assert!(
        Session::open(&store, "ACCEPT")
.unwrap()
.notices()
.is_empty()
);
    reopened.restore(&store, 5).unwrap();
    assert!(reopened.notices()[0].contains("revision 5 keeps it"));
    assert!(reopened.state().accepted_leveling.is_none());
    assert_eq!(store.revision_payload("ACCEPT", 5).unwrap(), raw);
    let mut r = Session::recover(&store, "ACCEPT", 1).unwrap();
    r.save(&mut store).unwrap();
    assert!(
        Session::open(&store, "ACCEPT")
.unwrap()
.state()
.accepted_leveling
.is_none()
);
}

#[test]
fn failed_history_insert_rolls_back_acceptance_and_keeps_verified_backup() {
    let (mut s, mut store) = fixture();
    let before = bytes(s.state());
    let p = bytes(&proposal(&s));
    let con = rusqlite::Connection::open(store.path()).unwrap();
    con.execute_batch("CREATE TRIGGER refuse_history BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'injected acceptance failure'); END;").unwrap();
    let backup = path("backup.db");
    assert!(
        s.accept_leveling(&mut store, &p, &backup)
.unwrap_err()
.contains("injected acceptance failure")
);
    assert_eq!(bytes(s.state()), before);
    assert!(!s.dirty());
    assert!(!s.can_undo());
    assert_eq!(s.revision(), 1);
    assert_eq!(bytes(&store.load("ACCEPT").unwrap().state), before);
    assert_eq!(store.history("ACCEPT").unwrap(), vec![1]);
    assert_eq!(
        bytes(
            &Workspace::open(&backup)
.unwrap()
.load("ACCEPT")
.unwrap()
.state
),
        before
);
}

#[test]
fn another_engines_different_result_is_set_aside_without_changing_inputs_or_cpm() {
    let (mut s, mut store) = fixture();
    accept(&mut s, &mut store);
    let mut old = s.state().clone();
    old.accepted_leveling
.as_mut()
.unwrap()
.proposal
.report
.engine_source_sha256 = "0".repeat(64);
    // Another engine that leveled the project otherwise: its dates are never shown as this one's. (With the same dates the scenario
    // stays: `a_scenario_an_older_build_saved_stays_when_this_build_levels_the_same`.)
    old.accepted_leveling.as_mut().unwrap().proposal.report.activities[0].proposed_start = "2199-12-30 08:00".into();
    store.save(2, &old).unwrap();
    let opened = Session::open(&store, "ACCEPT").unwrap();
    assert!(opened.dirty());
    assert!(opened.state().accepted_leveling.is_none());
    assert_eq!(bytes(opened.document()), bytes(&old.document));
    assert_eq!(bytes(&opened.state().calculation), bytes(&old.calculation));
    assert!(opened.notices()[0].contains("revision 3 keeps it"));
    assert!(
        store
.load_revision("ACCEPT", 3)
.unwrap()
.accepted_leveling
.is_some()
);
}

#[test]
fn cleanup_and_notices_follow_restore_undo_redo_and_explicit_clear_save() {
    let (mut s, mut store) = fixture();
    accept(&mut s, &mut store);
    let mut old = s.state().clone();
    leveled_otherwise_by_an_older_build(&mut old);
    store.save(2, &old).unwrap();
    let raw = store.revision_payload("ACCEPT", 3).unwrap();
    let mut opened = Session::open(&store, "ACCEPT").unwrap();
    assert!(opened.pending_leveling_cleanup());
    assert!(opened.clear_leveling());
    opened.save(&mut store).unwrap();
    assert!(!opened.pending_leveling_cleanup());
    assert!(opened.notices().is_empty());
    assert!(!opened.clear_leveling());
    opened.restore(&store, 3).unwrap();
    assert!(opened.pending_leveling_cleanup());
    assert_eq!(opened.notices().len(), 1);
    assert!(opened.undo());
    assert!(!opened.pending_leveling_cleanup());
    assert!(opened.notices().is_empty());
    assert!(opened.redo());
    assert!(opened.pending_leveling_cleanup());
    assert_eq!(opened.notices().len(), 1);
    opened.save(&mut store).unwrap();
    assert!(opened.notices().is_empty());
    assert_eq!(store.revision_payload("ACCEPT", 3).unwrap(), raw);
    opened.restore(&store, 3).unwrap();
    assert!(
        opened.dirty(),
        "cleanup remains explicitly savable even when input/cache equal the head"
);
    let revision = opened.revision();
    assert_eq!(opened.save(&mut store).unwrap(), revision + 1);
    assert!(opened.notices().is_empty());
}

#[test]
fn backup_readback_is_read_only_and_never_changes_its_bytes() {
    let (mut s, mut store) = fixture();
    let backup = path("backup.db");
    let p = proposal(&s);
    s.accept_leveling(&mut store, &bytes(&p), &backup).unwrap();
    let before = std::fs::read(&backup).unwrap();
    let mut read = Workspace::open_read_only(&backup).unwrap();
    assert_eq!(read.load("ACCEPT").unwrap().revision, 1);
    assert!(read.save(1, s.state()).is_err());
    drop(read);
    assert_eq!(std::fs::read(&backup).unwrap(), before);
    // SQLite may create WAL coordination sidecars even for a read-only connection;
    // payload bytes and write refusal are the preservation contract.
    let absent = path("absent.db");
    assert!(Workspace::open_read_only(&absent).is_err());
    assert!(!absent.exists());
}

#[test]
fn restored_scenario_survives_same_input_schedule_and_removal_notice_undo() {
    let (mut s, mut store) = fixture();
    accept(&mut s, &mut store);
    let scenario = bytes(&s.state().accepted_leveling);
    let calculation = bytes(&s.state().calculation);
    // Restoring the revision that is open changes nothing (it keeps its schedule), so restore it from a later one.
    s.restore(&store, 2).unwrap();
    assert_eq!(bytes(&s.state().calculation), calculation);
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Later name","wbs":"ROOT","duration_hours":4}),
);
    s.save(&mut store).unwrap();
    s.restore(&store, 2).unwrap();
    assert!(s.state().calculation.is_none());
    s.schedule().unwrap();
    assert_eq!(bytes(&s.state().calculation), calculation);
    assert_eq!(bytes(&s.state().accepted_leveling), scenario);
    s.save(&mut store).unwrap();
    assert_eq!(
        bytes(
            &Session::open(&store, "ACCEPT")
.unwrap()
.state()
.accepted_leveling
),
        scenario
);
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"New name","wbs":"ROOT","duration_hours":4}),
);
    assert!(s.notices().iter().any(|n| n.contains("scenario removed")));
    assert!(s.undo());
    assert!(s.notices().is_empty());
    assert_eq!(bytes(&s.state().accepted_leveling), scenario);
    assert!(s.redo());
    assert!(s.notices().iter().any(|n| n.contains("scenario removed")));
}
