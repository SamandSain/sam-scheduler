//! the end of the build by the lead.
//!
//! database and EPPM read-only; no `apply`); every write is a Preview that writes nothing, then a Commit that saves
//! exactly that Preview and refuses a stale revision, a changed fingerprint, changed lines, a locked project, a
//! read-only agent and anything outside a restricted agent's reach; outputs are create-only; no secret is accepted.
use sam_agent::{AgentError, Area, Code, Context, Effect, Kind, Scope, admits, registry, schema};
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};
use std::path::PathBuf;

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

fn command(value: Value) -> Command {
    serde_json::from_value(value).unwrap()
}

/// A workspace with project AG (activities A and B, A before B), saved once: revision 1. The folder is removed when
/// the returned guard drops.
fn workspace(_label: &str) -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("work.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(new_document("AG", "Agent project", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, name) in [("A", "First"), ("B", "Second")] {
        session.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    session.execute(command(json!({"command": "add_relationship", "predecessor": "A", "successor": "B", "relationship_type": "FS", "lag_hours": 0}))).unwrap();
    assert_eq!(session.save(&mut store).unwrap(), 1);
    (dir, db.display().to_string())
}

fn call(context: &Context, op: &str, request: Value) -> Result<Value, AgentError> {
    registry().call(context, op, request)
}

fn ok(context: &Context, op: &str, request: Value) -> Value {
    call(context, op, request).unwrap_or_else(|error| panic!("{op}: {error:?}"))
}

fn refused(context: &Context, op: &str, request: Value) -> AgentError {
    match call(context, op, request) {
        Ok(data) => panic!("{op} should have been refused: {data}"),
        Err(error) => error,
    }
}

fn revision(context: &Context, db: &str) -> i64 {
    let listed = ok(context, "projects.list", json!({"workspace": db}));
    listed["projects"][0]["revision"].as_i64().unwrap()
}

/// The Commit request for a Preview's result.
fn commit_of(preview: &Value, request: &Value) -> Value {
    json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]})
}

#[test]
fn every_operation_is_admitted_paired_and_described_truthfully() {
    let registry = registry();
    assert!(registry.refused().is_empty(), "refused at registration: {:?}", registry.refused());
    let mut names: Vec<_> = registry.operations().iter().map(|op| op.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), registry.operations().len(), "operation names are unique");
    for op in registry.operations() {
        assert!(admits(op.area, op.kind, &op.name).is_ok(), "{} passes the scope policy", op.name);
        match op.kind {
            Kind::Read => assert_eq!(op.effect, Effect::None, "{} reads write nothing", op.name),
            Kind::Preview => {
                assert_eq!(op.effect, Effect::None, "{} previews write nothing", op.name);
                let pair = registry.get(op.pair.as_deref().expect("a Preview names its Commit")).expect("the Commit exists");
                assert_eq!(pair.kind, Kind::Commit);
                assert_eq!(pair.pair.as_deref(), Some(op.name.as_str()));
                assert!(op.name.ends_with(".preview") && pair.name.ends_with(".commit"));
            }
            Kind::Commit => assert_ne!(op.effect, Effect::None, "{} says what it writes", op.name),
        }
        schema::validate(&op.input_schema, &op.example).unwrap_or_else(|e| panic!("{}: its example fails its schema: {e}", op.name));
        assert_eq!(op.input_schema["type"], "object");
    }
    // The seeded set is there.
    for name in ["workspace.open", "projects.list", "activities.list", "relationships.list", "resources.list",
        "schedule.preview", "schedule.commit", "project.edit.preview", "project.edit.commit",
        "activities.update.preview", "activities.update.commit", "export.xer.preview", "export.xer.commit", "commit"] {
        assert!(registry.get(name).is_some(), "{name} is registered");
    }
}

#[test]
fn owner_scope_is_enforced_where_operations_are_admitted() {
    assert!(admits(Area::Administration, Kind::Read, "accounts.list").is_err(), "no administration, not even reads");
    assert!(admits(Area::CompatDatabase, Kind::Read, "enterprise_db.list").is_ok());
    assert!(admits(Area::CompatDatabase, Kind::Preview, "enterprise_db.write.preview").is_err(), "the enterprise database is read-only");
    assert!(admits(Area::CompatDatabase, Kind::Commit, "enterprise_db.write.commit").is_err());
    assert!(admits(Area::Eppm, Kind::Commit, "eppm.status.commit").is_err(), "EPPM is read-only");
    assert!(admits(Area::Activities, Kind::Commit, "workspace.apply").is_err(), "workspace apply is never exposed");
    assert!(admits(Area::Activities, Kind::Commit, "apply").is_err());
    assert!(admits(Area::Activities, Kind::Commit, "Bad Name").is_err());
    for op in registry().operations() {
        assert_ne!(op.area, Area::Administration, "{}", op.name);
        if matches!(op.area, Area::CompatDatabase | Area::Eppm) {
            assert_eq!(op.kind, Kind::Read, "{}", op.name);
        }
        assert!(!op.name.split('.').any(|part| part == "apply"), "{}", op.name);
    }
}

#[test]
fn help_json_lists_every_operation_and_the_servers_codes() {
    let help = registry().help_json();
    assert_eq!(help["schema"], "sam.agent.v1");
    assert_eq!(help["operations"].as_array().unwrap().len(), registry().operations().iter().filter(|op| op.offered()).count());
    let codes: Vec<_> = help["error_codes"].as_array().unwrap().iter().map(|c| c["code"].as_str().unwrap().to_owned()).collect();
    for server in ["revision_conflict", "preview_mismatch", "project_locked", "read_only", "privilege_required",
        "project_not_found", "invalid_edit", "consent_required", "unauthorized", "server_error", "request_too_large"] {
        assert!(codes.iter().any(|c| c == server), "{server} keeps the server's name");
    }
    assert_eq!(Code::RevisionConflict.class().exit_code(), 4);
    assert_eq!(Code::InvalidRequest.class().exit_code(), 2);
}

#[test]
fn reads_open_the_workspace_and_page_the_project() {
    let (_dir, db) = workspace("reads");
    let context = Context::unrestricted(false);
    let opened = ok(&context, "workspace.open", json!({"workspace": db}));
    assert_eq!(opened["projects"], 1);
    let listed = ok(&context, "projects.list", json!({"workspace": db}));
    assert_eq!(listed["projects"][0]["id"], "AG");
    assert_eq!(listed["projects"][0]["revision"], 1);
    let page = ok(&context, "activities.list", json!({"workspace": db, "project": "AG", "limit": 1}));
    assert_eq!(page["total"], 2);
    assert_eq!(page["returned"], 1);
    assert_eq!(page["activities"][0]["id"], "A");
    assert_eq!(page["activities"][0]["name"], "First");
    let narrow = ok(&context, "activities.list", json!({"workspace": db, "project": "AG", "ids": ["B"], "fields": ["name"]}));
    assert_eq!(narrow["activities"][0], json!({"id": "B", "name": "Second"}));
    let links = ok(&context, "relationships.list", json!({"workspace": db, "project": "AG", "activity": "B"}));
    assert_eq!(links["total"], 1);
    assert_eq!(links["relationships"][0]["predecessor"], "A");
    ok(&context, "resources.list", json!({"workspace": db, "project": "AG"}));
    assert_eq!(refused(&context, "activities.list", json!({"workspace": db, "project": "NOPE"})).code, Code::ProjectNotFound);
}

#[test]
fn an_edit_preview_writes_nothing_and_its_commit_saves_exactly_it_once() {
    let (_dir, db) = workspace("edit");
    let context = Context::unrestricted(false);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1, "commands": [
        {"command": "upsert_activity_precise", "previous_id": "A", "id": "A", "name": "Excavate", "wbs": "ROOT", "duration_hours": 8}]});
    let preview = ok(&context, "project.edit.preview", request.clone());
    assert!(preview["line_count"].as_u64().unwrap() >= 1);
    assert!(preview["lines"].as_array().unwrap().iter().any(|line| line["after"] == "Excavate"), "{preview}");
    assert_eq!(revision(&context, &db), 1, "a Preview writes nothing");
    let saved = ok(&context, "project.edit.commit", commit_of(&preview, &request));
    assert_eq!(saved["result"]["saved_revision"], 2);
    let read = ok(&context, "activities.list", json!({"workspace": db, "project": "AG", "ids": ["A"]}));
    assert_eq!(read["activities"][0]["name"], "Excavate");
    // The same Commit again names a revision that has moved on: refused, nothing written.
    let again = refused(&context, "project.edit.commit", commit_of(&preview, &request));
    assert_eq!(again.code, Code::RevisionConflict);
    assert_eq!(again.current_revision, Some(2));
    assert_eq!(revision(&context, &db), 2);
}

#[test]
fn a_commit_refuses_a_changed_fingerprint_changed_lines_or_no_lines() {
    let (_dir, db) = workspace("mismatch");
    let context = Context::unrestricted(false);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1, "commands": [
        {"command": "upsert_activity_precise", "previous_id": "B", "id": "B", "name": "Backfill", "wbs": "ROOT", "duration_hours": 8}]});
    let preview = ok(&context, "project.edit.preview", request.clone());
    let mut wrong = commit_of(&preview, &request);
    wrong["fingerprint"] = json!("0".repeat(64));
    assert_eq!(refused(&context, "project.edit.commit", wrong).code, Code::PreviewMismatch);
    let mut changed = commit_of(&preview, &request);
    changed["lines"][0]["after"] = json!("Something else");
    assert_eq!(refused(&context, "project.edit.commit", changed).code, Code::PreviewMismatch);
    let mut bare = commit_of(&preview, &request);
    bare.as_object_mut().unwrap().remove("lines");
    assert_eq!(refused(&context, "project.edit.commit", bare).code, Code::InvalidRequest);
    let stale = json!({"workspace": db, "project": "AG", "expected_revision": 7, "commands": request["commands"]});
    assert_eq!(refused(&context, "project.edit.preview", stale).code, Code::RevisionConflict);
    assert_eq!(revision(&context, &db), 1, "nothing was written");
}

#[test]
fn activities_update_changes_one_field_through_the_reviewed_edit() {
    let (_dir, db) = workspace("update");
    let context = Context::unrestricted(false);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1, "activity_id": "B", "duration_hours": 16});
    let preview = ok(&context, "activities.update.preview", request.clone());
    assert!(preview["line_count"].as_u64().unwrap() >= 1);
    let saved = ok(&context, "activities.update.commit", commit_of(&preview, &request));
    assert_eq!(saved["result"]["saved_revision"], 2);
    let read = ok(&context, "activities.list", json!({"workspace": db, "project": "AG", "ids": ["B"]}));
    assert_eq!(read["activities"][0]["duration_hours"], 16);
    assert_eq!(read["activities"][0]["name"], "Second", "fields not named keep their values");
    let unknown = json!({"workspace": db, "project": "AG", "expected_revision": 2, "activity_id": "Z", "name": "x"});
    assert_eq!(refused(&context, "activities.update.preview", unknown).code, Code::NotFound);
    let nothing = json!({"workspace": db, "project": "AG", "expected_revision": 2, "activity_id": "B"});
    assert_eq!(refused(&context, "activities.update.preview", nothing).code, Code::InvalidRequest);
}

#[test]
fn schedule_previews_then_commits_the_calculated_dates() {
    let (_dir, db) = workspace("schedule");
    let context = Context::unrestricted(false);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1});
    let preview = ok(&context, "schedule.preview", request.clone());
    assert_eq!(revision(&context, &db), 1);
    let saved = ok(&context, "schedule.commit", commit_of(&preview, &request));
    assert_eq!(saved["result"]["saved_revision"], 2);
    let read = ok(&context, "activities.list", json!({"workspace": db, "project": "AG", "ids": ["B"]}));
    assert!(read["activities"][0]["calculated"].as_object().is_some_and(|values| !values.is_empty()), "{read}");
}

#[test]
fn the_generic_commit_commits_a_preview_this_context_remembers() {
    let (_dir, db) = workspace("generic");
    let context = Context::unrestricted(false);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1, "activity_id": "A", "name": "Survey"});
    let preview = ok(&context, "activities.update.preview", request);
    let saved = ok(&context, "commit", json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]}));
    assert_eq!(saved["result"]["saved_revision"], 2);
    // A context that never made the Preview needs its operation and request.
    let other = Context::unrestricted(false);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 2, "activity_id": "A", "name": "Survey again"});
    let preview = ok(&other, "activities.update.preview", request);
    let fresh = Context::unrestricted(false);
    assert_eq!(refused(&fresh, "commit", json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]})).code, Code::InvalidRequest);
}

#[test]
fn read_only_and_restricted_agents_stay_inside_their_reach() {
    let (dir, db) = workspace("reach");
    let read_only = Context::unrestricted(true);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1, "activity_id": "A", "name": "Read only"});
    let preview = ok(&read_only, "activities.update.preview", request.clone());
    assert_eq!(refused(&read_only, "activities.update.commit", commit_of(&preview, &request)).code, Code::ReadOnly);
    let (_other_dir, other_db) = workspace("reach-other");
    let restricted = Context::restricted(Scope { workspaces: vec![PathBuf::from(&db)], out_dirs: vec![dir.path().to_path_buf()], ..Scope::default() });
    assert_eq!(refused(&restricted, "projects.list", json!({"workspace": other_db})).code, Code::NotAllowed);
    let listed = ok(&restricted, "projects.list", json!({}));
    assert_eq!(listed["projects"][0]["id"], "AG", "the one registered workspace is the default");
    assert_eq!(revision(&read_only, &db), 1);
}

#[test]
fn a_project_someone_else_holds_refuses_the_commit() {
    let (_dir, db) = workspace("locked");
    let context = Context::unrestricted(false);
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1, "activity_id": "A", "name": "Held"});
    let preview = ok(&context, "activities.update.preview", request.clone());
    let mut store = sam_storage::Workspace::open(std::path::Path::new(&db)).unwrap();
    store.take_project_lock("AG", sam_commands::project_locks::LockKind::Exclusive, "someone-else").unwrap();
    drop(store);
    let held = ok(&context, "activities.update.preview", request.clone());
    assert!(held["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("holds this project")), "{held}");
    assert_eq!(refused(&context, "activities.update.commit", commit_of(&preview, &request)).code, Code::ProjectLocked);
    assert_eq!(revision(&context, &db), 1);
}

#[test]
fn an_export_writes_only_a_new_file_inside_the_export_folder() {
    let (dir, db) = workspace("export");
    let out = dir.path().join("exports");
    std::fs::create_dir_all(&out).unwrap();
    let context = Context::restricted(Scope { workspaces: vec![PathBuf::from(&db)], out_dirs: vec![out.clone()], ..Scope::default() });
    let request = json!({"project": "AG", "expected_revision": 1, "file": "ag.xer", "export_date": "2026-11-23", "currency": "USD", "mode": "inputs"});
    let preview = ok(&context, "export.xer.preview", request.clone());
    assert!(!out.join("ag.xer").exists(), "a Preview writes nothing");
    let written = ok(&context, "export.xer.commit", commit_of(&preview, &request));
    assert!(out.join("ag.xer").is_file(), "{written}");
    assert_eq!(revision(&context, &db), 1, "an export never changes the project");
    assert_eq!(refused(&context, "export.xer.preview", request).code, Code::FileExists, "outputs are create-only");
    let outside = json!({"project": "AG", "expected_revision": 1, "file": dir.path().join("outside.xer").display().to_string(),
        "export_date": "2026-11-23", "currency": "USD", "mode": "inputs"});
    assert_eq!(refused(&context, "export.xer.preview", outside).code, Code::NotAllowed);
}

#[test]
fn secrets_unknown_operations_and_unknown_fields_are_refused() {
    let (_dir, db) = workspace("refusals");
    let context = Context::unrestricted(false);
    assert_eq!(refused(&context, "projects.list", json!({"workspace": db, "password": "x"})).code, Code::InvalidRequest);
    assert_eq!(refused(&context, "projects.list", json!({"workspace": db, "nested": {"session_token": "x"}})).code, Code::InvalidRequest);
    assert_eq!(refused(&context, "workspace.apply", json!({})).code, Code::UnknownOperation);
    assert_eq!(refused(&context, "projects.list", json!({"workspace": db, "surprise": 1})).code, Code::InvalidRequest);
    let missing = dir_missing();
    assert_eq!(refused(&context, "projects.list", json!({"workspace": missing})).code, Code::InvalidRequest);
}

fn dir_missing() -> String {
    std::env::temp_dir().join("sam-agent-no-such-workspace.db").display().to_string()
}
