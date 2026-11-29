//! Commit asks a person every time, unless an administrator listed the project in Admin Preferences (Agents). Written
use sam_agent::{Code, Context, Scope, TargetSpec, allowed_without_asking, any_allowed_without_asking, commit_without_asking, registry};
use sam_commands::{Command, Session, new_document};
use sam_domain::admin_preferences::{Change, Settings};
use serde_json::json;
use std::path::PathBuf;

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

/// Projects AG and OT (one activity each, revision 1); Admin Preferences list `allowed`.
fn workspace(allowed: &[&str]) -> (TempDir, PathBuf) {
    let dir = TempDir::new();
    let db = dir.path().join("work.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    for project in ["AG", "OT"] {
        let mut session = Session::new(new_document(project, "Project", "2025-01-06 08:00").unwrap()).unwrap();
        session.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "First".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        assert_eq!(session.save(&mut store).unwrap(), 1);
    }
    if !allowed.is_empty() {
        let mut settings = Settings::default();
        settings.agent_commits.projects = allowed.iter().map(|id| id.to_string()).collect();
        store.apply_admin_preferences(Change { expected_revision: 0, settings }).unwrap();
    }
    (dir, db)
}

fn agent(db: &PathBuf, read_only: bool) -> Context {
    Context::restricted(Scope { workspaces: vec![db.clone()], read_only, ..Scope::default() })
}

#[test]
fn commits_without_asking_only_on_projects_an_administrator_listed() {
    let (_off_dir, off) = workspace(&[]);
    assert!(allowed_without_asking(&TargetSpec::Workspace(off.clone())).unwrap().projects.is_empty(), "off by default");
    let context = agent(&off, false);
    assert!(!any_allowed_without_asking(&context));
    let preview = registry().call(&context, "activities.update.preview", json!({"project": "AG", "expected_revision": 1, "activity_id": "A", "duration_hours": 16})).unwrap();
    let body = json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]});
    assert_eq!(commit_without_asking(registry(), &context, body).unwrap_err().code, Code::NotAllowed);

    let (_on_dir, on) = workspace(&["AG"]);
    let context = agent(&on, false);
    assert!(any_allowed_without_asking(&context));
    assert!(!any_allowed_without_asking(&agent(&on, true)), "a read-only agent commits nothing");
    for project in ["AG", "OT"] {
        let preview = registry().call(&context, "activities.update.preview", json!({"project": project, "expected_revision": 1, "activity_id": "A", "duration_hours": 16})).unwrap();
        let body = json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]});
        let result = commit_without_asking(registry(), &context, body);
        match project {
            "AG" => assert_eq!(result.unwrap()["result"]["saved_revision"], 2),
            _ => assert_eq!(result.unwrap_err().code, Code::NotAllowed, "OT is not listed"),
        }
    }
    let unknown = json!({"fingerprint": "0".repeat(64), "lines": []});
    assert_eq!(commit_without_asking(registry(), &context, unknown).unwrap_err().code, Code::InvalidRequest, "no remembered Preview");
    let read_only = agent(&on, true);
    let preview = registry().call(&read_only, "activities.update.preview", json!({"project": "AG", "expected_revision": 2, "activity_id": "A", "duration_hours": 24})).unwrap();
    let body = json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]});
    assert_eq!(commit_without_asking(registry(), &read_only, body).unwrap_err().code, Code::ReadOnly);
}
