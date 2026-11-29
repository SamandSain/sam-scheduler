//! and hosts, scratch folders sit beside the work (never the system temp folder) and remove themselves, and a
//! project-less reviewed change (projects.create, the model for import.*) is a Preview that writes nothing, then a
use sam_agent::{AgentError, Code, Context, Kind, Scope, registry};
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};
use std::path::PathBuf;

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

/// A workspace with project AG (one activity), saved once.
fn workspace() -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("work.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(new_document("AG", "Agent project", "2025-01-06 08:00").unwrap()).unwrap();
    session.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "First".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    session.save(&mut store).unwrap();
    (dir, db.display().to_string())
}

fn ok(context: &Context, op: &str, request: Value) -> Value {
    registry().call(context, op, request).unwrap_or_else(|error| panic!("{op}: {error:?}"))
}

fn refused(context: &Context, op: &str, request: Value) -> AgentError {
    match registry().call(context, op, request) {
        Ok(data) => panic!("{op} should have been refused: {data}"),
        Err(error) => error,
    }
}

fn project_ids(context: &Context, db: &str) -> Vec<String> {
    ok(context, "projects.list", json!({"workspace": db}))["projects"].as_array().unwrap().iter()
.map(|row| row["id"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn a_restricted_agent_reads_only_inside_its_read_and_export_folders() {
    let dir = TempDir::new();
    let inside = dir.path().join("in");
    let out = dir.path().join("out");
    let elsewhere = dir.path().join("elsewhere");
    for folder in [&inside, &out, &elsewhere] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(inside.join("plan.xer"), "x").unwrap();
    std::fs::write(out.join("made.xer"), "x").unwrap();
    std::fs::write(elsewhere.join("secret.xer"), "x").unwrap();
    let context = Context::restricted(Scope { in_dirs: vec![inside.clone()], out_dirs: vec![out.clone()], ..Scope::default() });
    assert!(context.input_path("plan.xer").unwrap().ends_with("plan.xer"), "a bare name is read from the first read folder");
    assert!(context.input_path(inside.join("plan.xer").to_str().unwrap()).is_ok());
    assert!(context.input_path(out.join("made.xer").to_str().unwrap()).is_ok(), "its own exports are readable");
    assert_eq!(context.input_path(elsewhere.join("secret.xer").to_str().unwrap()).unwrap_err().code, Code::NotAllowed);
    let escape = inside.join("..").join("elsewhere").join("secret.xer");
    assert_eq!(context.input_path(escape.to_str().unwrap()).unwrap_err().code, Code::NotAllowed, "no way out with ..");
    assert_eq!(context.input_path("missing.xer").unwrap_err().code, Code::NotFound);
    let nothing = Context::restricted(Scope::default());
    assert_eq!(nothing.input_path(inside.join("plan.xer").to_str().unwrap()).unwrap_err().code, Code::NotAllowed);
    let open = Context::unrestricted(false);
    assert!(open.input_path(elsewhere.join("secret.xer").to_str().unwrap()).is_ok(), "the command line's default reads any file");
}

#[test]
fn a_restricted_agent_reads_only_its_registered_hosts() {
    let context = Context::restricted(Scope { hosts: vec!["REFSQL".into(), "db2:1433".into()], ..Scope::default() });
    assert!(context.check_host("refsql").is_ok());
    assert!(context.check_host("REFSQL:1433").is_ok(), "an entry without a port allows any port");
    assert!(context.check_host("db2:1433").is_ok());
    assert_eq!(context.check_host("db2:1500").unwrap_err().code, Code::NotAllowed);
    assert_eq!(context.check_host("other").unwrap_err().code, Code::NotAllowed);
    assert!(Context::unrestricted(false).check_host("anything").is_ok());
}

#[test]
fn scratch_folders_sit_beside_the_work_and_remove_themselves() {
    let dir = TempDir::new();
    let out = dir.path().join("out");
    let chosen = dir.path().join("scratch");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&chosen).unwrap();
    let named = Context::restricted(Scope { out_dirs: vec![out.clone()], scratch: Some(chosen.clone()), ..Scope::default() });
    let scratch = named.scratch(&out.join("file.xml")).unwrap();
    assert!(scratch.path().starts_with(&chosen) && scratch.path().is_dir());
    let path = scratch.path().to_path_buf();
    drop(scratch);
    assert!(!path.exists(), "a scratch folder removes itself");
    let export = Context::restricted(Scope { out_dirs: vec![out.clone()], ..Scope::default() });
    let scratch = export.scratch(&dir.path().join("anything")).unwrap();
    assert!(scratch.path().starts_with(std::fs::canonicalize(&out).unwrap()) || scratch.path().starts_with(&out), "{}", scratch.path().display());
    drop(scratch);
    let beside = Context::unrestricted(false);
    let scratch = beside.scratch(&dir.path().join("new.xml")).unwrap();
    assert!(scratch.path().starts_with(dir.path()), "beside the output file, not the system temp folder");
}

#[test]
fn a_project_less_change_previews_then_commits_exactly_once() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let preview_op = registry().get("projects.create.preview").expect("projects.create is registered");
    assert_eq!(preview_op.kind, Kind::Preview);
    let required: Vec<_> = preview_op.input_schema["required"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(!required.contains(&"project") && !required.contains(&"expected_revision"), "no project, no revision: {required:?}");
    let request = json!({"workspace": db, "id": "NEW", "name": "New project", "planned_start": "2026-12-01 08:00"});
    let preview = ok(&context, "projects.create.preview", request.clone());
    assert!(preview["lines"].as_array().unwrap().iter().any(|line| line["after"].as_str().is_some_and(|after| after.contains("2026-12-01 08:00"))), "{preview}");
    assert!(preview.get("project").is_none() && preview.get("revision").is_none());
    assert_eq!(project_ids(&context, &db), ["AG"], "a Preview writes nothing");
    let commit = |preview: &Value| json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]});
    let mut wrong = commit(&preview);
    wrong["lines"][0]["after"] = json!("Something else");
    assert_eq!(refused(&context, "projects.create.commit", wrong).code, Code::PreviewMismatch);
    let saved = ok(&context, "projects.create.commit", commit(&preview));
    assert_eq!(saved["result"]["project"], "NEW");
    assert_eq!(project_ids(&context, &db), ["AG", "NEW"]);
    // The same Commit again: the project exists now, so a fresh stage refuses; nothing more is written.
    assert!(registry().call(&context, "projects.create.commit", commit(&preview)).is_err());
    assert_eq!(project_ids(&context, &db), ["AG", "NEW"]);
}

#[test]
fn a_project_less_commit_obeys_read_only_and_the_generic_commit() {
    let (_dir, db) = workspace();
    let request = json!({"workspace": db, "id": "RO", "name": "Read only", "planned_start": "2026-12-01 08:00"});
    let read_only = Context::unrestricted(true);
    let preview = ok(&read_only, "projects.create.preview", request.clone());
    let body = json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]});
    assert_eq!(refused(&read_only, "projects.create.commit", body).code, Code::ReadOnly);
    let context = Context::restricted(Scope { workspaces: vec![PathBuf::from(&db)], ..Scope::default() });
    let preview = ok(&context, "projects.create.preview", json!({"id": "GEN", "name": "Generic", "planned_start": "2026-12-01 08:00"}));
    let saved = ok(&context, "commit", json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]}));
    assert_eq!(saved["result"]["project"], "GEN");
    assert_eq!(project_ids(&context, &db), ["AG", "GEN"]);
}
