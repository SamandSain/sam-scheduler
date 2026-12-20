//! r19-cli: the workspace-level operations an agent now has (EPS, portfolio and OBS editing; project copy, delete and
//! restore; backup; resource copy; group scheduling and leveling; Project Checker, Schedule Comparison and the built-in
//! reports), each as a Preview that writes nothing and a Commit of exactly that Preview. Run once at the end of the build.
use sam_agent::{AgentError, Code, Context, Kind, Scope, registry};
use sam_commands::{Session, new_document};
use serde_json::{Value, json};
use std::path::PathBuf;

#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

/// Two native projects that share a one-unit resource, each holding two activities.
fn workspace() -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("changes.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    for id in ["P1", "P2"] {
        let mut session = Session::new(new_document(id, &format!("Project {id}"), "2102-01-02 08:00").unwrap()).unwrap();
        reviewed_seed::run(&mut session, json!({"command": "add_resource", "id": "R", "name": "Crew", "resource_type": "labor"}));
        reviewed_seed::run(&mut session, json!({"command": "assign_resource_calendar", "resource_id": "R", "calendar_id": "STANDARD-5D"}));
        reviewed_seed::run(&mut session, json!({"command": "set_resource_capacity", "resource_id": "R", "units_per_hour": "1"}));
        for activity in ["A", "B"] {
            reviewed_seed::run(&mut session, json!({"command": "upsert_activity", "previous_id": null, "id": activity, "name": activity, "wbs": "ROOT", "duration_hours": 8}));
            reviewed_seed::run(&mut session, json!({"command": "add_resource_assignment", "activity_id": activity, "resource_id": "R",
                "planned_units_hours": "8", "remaining_units_hours": "8"}));
        }
        assert_eq!(session.save(&mut store).unwrap(), 1);
    }
    (dir, db.display().to_string())
}

fn context(dir: &TempDir, db: &str) -> Context {
    let out = dir.path().join("out");
    let input = dir.path().join("in");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&input).unwrap();
    Context::restricted(Scope { workspaces: vec![PathBuf::from(db)], out_dirs: vec![out], in_dirs: vec![input], ..Scope::default() })
}

fn call(context: &Context, op: &str, request: Value) -> Result<Value, AgentError> {
    registry().call(context, op, request)
}

/// Preview (checking it wrote nothing: `unchanged` reads the same before and after), then Commit exactly it.
fn reviewed(context: &Context, db: &str, op: &str, own: Value, unchanged: impl Fn() -> Value) -> Value {
    let mut request = json!({"workspace": db});
    request.as_object_mut().unwrap().extend(own.as_object().unwrap().clone());
    let before = unchanged();
    let preview = call(context, &format!("{op}.preview"), request.clone()).unwrap_or_else(|e| panic!("{op}.preview: {e:?}"));
    assert_eq!(unchanged(), before, "{op}: a Preview writes nothing");
    assert!(!preview["lines"].as_array().unwrap().is_empty(), "{op}: the Preview lists lines");
    let commit = json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]});
    call(context, &format!("{op}.commit"), commit).unwrap_or_else(|e| panic!("{op}.commit: {e:?}"));
    preview
}

fn revisions(context: &Context, db: &str) -> Value {
    call(context, "projects.list", json!({"workspace": db})).unwrap()["projects"].clone()
}

fn revision_of(context: &Context, db: &str, id: &str) -> i64 {
    revisions(context, db).as_array().unwrap().iter().find(|p| p["id"] == id).map(|p| p["revision"].as_i64().unwrap()).unwrap()
}

#[test]
fn the_new_operations_are_registered_with_descriptions_and_the_enterprise_ones_are_not_offered() {
    for name in ["eps.change", "portfolios.change", "obs.change", "projects.copy", "projects.delete", "projects.restore",
        "projects.restore_from_backup", "workspace.backup", "resources.copy", "group.schedule", "group.options", "group.level_options",
        "group.level", "report.builtin_export"] {
        let preview = registry().get(&format!("{name}.preview")).unwrap_or_else(|| panic!("{name}.preview is registered"));
        assert_eq!(preview.kind, Kind::Preview);
        assert!(registry().get(&format!("{name}.commit")).is_some(), "{name}.commit is registered");
        assert!(preview.summary.len() > 60, "{name} says what it does and what it replaces");
    }
    for name in ["projects.obs", "report.project_checker", "report.schedule_comparison", "report.builtin_list"] {
        assert_eq!(registry().get(name).unwrap_or_else(|| panic!("{name} is registered")).kind, Kind::Read);
    }
    // The enterprise database and EPPM are not offered: not in help, and a direct call refuses in plain words.
    let help = registry().help_json();
    for operation in help["operations"].as_array().unwrap() {
        let name = operation["name"].as_str().unwrap();
        assert!(!name.starts_with("enterprise_db.") && !name.starts_with("eppm."), "{name} is not offered");
    }
    let (dir, db) = workspace();
    let error = call(&context(&dir, &db), "enterprise_db.list", json!({"workspace": db})).unwrap_err();
    assert_eq!(error.code, Code::NotSupported);
    assert!(error.message.contains("its own workspace database only"), "{}", error.message);
}

#[test]
fn eps_portfolio_and_obs_changes_are_previewed_then_saved() {
    let (dir, db) = workspace();
    let context = context(&dir, &db);
    let eps = || call(&context, "projects.eps", json!({"workspace": db})).unwrap()["eps"].clone();
    let preview = reviewed(&context, &db, "eps.change", json!({"change": {"expected_revision": eps()["revision"], "nodes": {"N1": {"name": "Agent node", "parent_source_id": null}}}}), &eps);
    assert!(preview["lines"].as_array().unwrap().iter().any(|line| line["after"] == "Agent node"));
    assert_eq!(eps()["nodes"]["N1"]["name"], "Agent node");

    let portfolios = || call(&context, "projects.portfolios", json!({"workspace": db})).unwrap()["portfolios"].clone();
    reviewed(&context, &db, "portfolios.change", json!({"change": {"expected_revision": portfolios()["revision"],
        "upsert": [{"id": "PF1", "name": "Agent portfolio", "owner": "agent", "kind": "manual", "projects": ["P1"]}]}}), &portfolios);
    assert_eq!(portfolios()["portfolios"][0]["name"], "Agent portfolio");

    let obs = || call(&context, "projects.obs", json!({"workspace": db})).unwrap()["obs"].clone();
    reviewed(&context, &db, "obs.change", json!({"change": {"expected_revision": obs()["revision"], "upsert": {"O1": {"name": "Agent element"}}}}), &obs);
    assert_eq!(obs()["nodes"]["O1"]["name"], "Agent element");

    // A change made against an old revision is refused and writes nothing.
    let stale = call(&context, "eps.change.preview", json!({"workspace": db, "change": {"expected_revision": 0, "nodes": {"N2": {"name": "Late", "parent_source_id": null}}}}));
    assert!(stale.is_err(), "a stale EPS change is refused");
    assert!(eps()["nodes"].get("N2").is_none());
}

#[test]
fn a_project_is_copied_restored_and_deleted_with_plain_lines_and_a_backup_is_a_new_file() {
    let (dir, db) = workspace();
    let context = context(&dir, &db);
    let projects = || revisions(&context, &db);
    let copy = reviewed(&context, &db, "projects.copy", json!({"source": "P1", "new_id": "P1-COPY", "new_name": "P1 copy", "options": {"resources": true}}), &projects);
    assert!(copy["lines"].as_array().unwrap().iter().any(|line| line["after"].as_str().unwrap().contains("Copy project P1")));
    assert_eq!(projects().as_array().unwrap().len(), 3);

    // Back the workspace up (a new file in the export folder), then change P1 and restore it from that backup.
    reviewed(&context, &db, "workspace.backup", json!({"file": "plans-backup.db"}), &projects);
    let backup = dir.path().join("out").join("plans-backup.db");
    assert!(backup.is_file());
    let again = call(&context, "workspace.backup.preview", json!({"workspace": db, "file": "plans-backup.db"})).unwrap_err();
    assert_eq!(again.code, Code::FileExists, "a backup never overwrites a file");
    std::fs::copy(&backup, dir.path().join("in").join("plans-backup.db")).unwrap();

    let renamed = json!({"workspace": db, "project": "P1", "expected_revision": 1, "activity_id": "A", "name": "Renamed"});
    let preview = call(&context, "activities.update.preview", renamed.clone()).unwrap();
    call(&context, "activities.update.commit", json!({"request": renamed, "fingerprint": preview["fingerprint"], "lines": preview["lines"]})).unwrap();
    assert_eq!(revision_of(&context, &db, "P1"), 2);
    let restored = reviewed(&context, &db, "projects.restore_from_backup", json!({"backup_file": "plans-backup.db", "project_id": "P1", "current_revision": 2}), &projects);
    assert!(!restored["lines"].as_array().unwrap().is_empty());
    assert_eq!(revision_of(&context, &db, "P1"), 3, "the backup's state is saved as a new revision on top");

    let restore = reviewed(&context, &db, "projects.restore", json!({"project_id": "P1", "current_revision": 3, "restore_revision": 2}), &projects);
    assert!(!restore["lines"].as_array().unwrap().is_empty());
    assert!(registry().get("projects.restore.preview").unwrap().summary.contains("new revision"), "it says plainly that the old state stays in the history");
    assert_eq!(revision_of(&context, &db, "P1"), 4);
    let stale = call(&context, "projects.restore.preview", json!({"workspace": db, "project_id": "P1", "current_revision": 1, "restore_revision": 2})).unwrap_err();
    assert_eq!(stale.code, Code::RevisionConflict);

    let deleted = reviewed(&context, &db, "projects.delete", json!({"project_id": "P1-COPY"}), &projects);
    assert!(deleted["lines"].as_array().unwrap().iter().any(|line| line["after"].as_str().unwrap().contains("cannot be undone")));
    assert_eq!(projects().as_array().unwrap().len(), 2);
}

#[test]
fn a_group_is_scheduled_and_leveled_together_and_reports_are_read() {
    let (dir, db) = workspace();
    let context = context(&dir, &db);
    let projects = || revisions(&context, &db);
    let group = |key: &str| -> Vec<Value> {
        projects().as_array().unwrap().iter().map(|p| json!({key: p["id"], "revision": p["revision"]})).collect()
    };
    reviewed(&context, &db, "group.schedule", json!({"projects": group("id"), "options_from": "P1"}), &projects);
    reviewed(&context, &db, "group.level_options", json!({"request": {"projects": group("id"), "options_from": "P1"}}), &projects);
    let members: Vec<Value> = projects().as_array().unwrap().iter()
.map(|p| json!({"project_id": p["id"], "revision": p["revision"], "priorities": [{"activity_id": "A", "priority": 0}, {"activity_id": "B", "priority": 0}], "shared_resource_ids": {"R": "CREW"}})).collect();
    let leveled = reviewed(&context, &db, "group.level", json!({"request": {"projects": members}, "backup_file": "before-level.db"}), &projects);
    assert!(leveled["lines"].as_array().unwrap().iter().any(|line| line["field"] == "Leveled start"), "the lines name what starts later: {leveled}");
    assert!(dir.path().join("out").join("before-level.db").is_file(), "a backup was written before the scenarios were saved");

    let checked = call(&context, "report.project_checker", json!({"workspace": db, "projects": ["P1"], "html": true})).unwrap();
    assert!(checked["report"]["checks"].is_array() && checked["html"].as_str().unwrap().contains("<"));
    let compared = call(&context, "report.schedule_comparison", json!({"workspace": db, "comparison": {
        "original": {"kind": "project", "project_id": "P1"}, "revised": {"kind": "project", "project_id": "P2"},
        "group_by_activity": true, "project_fields": ["Project Name"], "activity_fields": ["Activity Name"], "output": {"type": "json"}}})).unwrap();
    assert!(compared["summary"].is_object());

    let listed = call(&context, "report.builtin_list", json!({"workspace": db})).unwrap();
    let runnable = listed["reports"].as_array().unwrap().iter().find(|r| r["runnable"] == true).expect("a runnable built-in report");
    let rev = revision_of(&context, &db, "P1");
    reviewed(&context, &db, "report.builtin_export", json!({"project": "P1", "expected_revision": rev, "report": runnable["id"], "kind": "html", "file": "report.html"}), &projects);
    assert!(dir.path().join("out").join("report.html").is_file());
}

#[test]
fn a_resource_copy_with_a_wrong_mapping_is_refused_in_plain_words() {
    let (dir, db) = workspace();
    let context = context(&dir, &db);
    let error = call(&context, "resources.copy.preview", json!({"workspace": db, "project_id": "P1", "mapping": {"source_revision": 1}})).unwrap_err();
    assert_eq!(error.code, Code::InvalidRequest);
    assert!(error.message.contains("mapping"), "{}", error.message);
}

#[test]
fn an_agent_writes_only_the_file_types_a_tool_makes_and_only_plain_file_names() {
    let (dir, db) = workspace();
    let context = context(&dir, &db);
    for name in ["z.exe", "backup", "plans-backup.db.exe", "CON.db", "a:hidden.db", "dots..", "bad|name.db"] {
        let refused = call(&context, "workspace.backup.preview", json!({"workspace": db, "file": name})).unwrap_err();
        // On Windows "a:hidden.db" names drive A:, so it is refused as outside the export folder; either refusal writes nothing.
        assert!(matches!(refused.code, Code::InvalidRequest | Code::NotAllowed), "{name}: {refused:?}");
    }
    let long = format!("{}.db", "n".repeat(200));
    assert_eq!(call(&context, "workspace.backup.preview", json!({"workspace": db, "file": long})).unwrap_err().code, Code::InvalidRequest);
    // Absolute and nested names inside the export folder follow the same rule.
    let inside = dir.path().join("out").join("x.exe").display().to_string();
    assert_eq!(call(&context, "workspace.backup.preview", json!({"workspace": db, "file": inside})).unwrap_err().code, Code::InvalidRequest);
    // Its own file type is accepted, in any letter case.
    call(&context, "workspace.backup.preview", json!({"workspace": db, "file": "Fine-Backup.DB"})).unwrap();
}
