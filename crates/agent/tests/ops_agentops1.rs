//! answer on a real workspace, and each reviewed change's Preview must list change lines and write nothing.
use sam_agent::{AgentError, Code, Context, Kind, registry, schema};
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

const READS: [&str; 22] = [
    "projects.history", "projects.reflections", "projects.eps", "projects.portfolios",
    "wbs.list", "wbs.planned_value", "activities.details", "activities.steps", "relationships.trace", "relationships.loops", "relationships.driving_path",
    "baselines.list", "baselines.compare", "baselines.planned_value",
    "scheduling.check", "scheduling.longest_path", "scheduling.criticality", "scheduling.float_path_context",
    "scheduling.float_path_report", "scheduling.apply_actuals_plan", "scheduling.update_progress_plan", "scheduling.summary",
];
const CHANGES: [&str; 14] = [
    "wbs.change", "baselines.change", "activities.add", "activities.delete", "activities.dissolve", "activities.renumber",
    "activities.paste", "relationships.add", "relationships.set", "relationships.unlink", "relationships.unlink_activities",
    "scheduling.apply_actuals", "scheduling.update_progress", "scheduling.summarize",
];

/// A workspace with project AG (activities A, B, C; A before B), scheduled and saved: revision 1.
fn workspace() -> (TempDir, String) {
    workspace_with("total_float")
}

fn workspace_with(method: &str) -> (TempDir, String) {
    workspace_full(method, false)
}

fn workspace_full(method: &str, chained: bool) -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("work.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(new_document("AG", "Agent project", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, name) in [("A", "First"), ("B", "Second"), ("C", "Third")] {
        session.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    session.execute(serde_json::from_value(json!({"command": "add_relationship", "predecessor": "A", "successor": "B", "relationship_type": "FS", "lag_hours": 0})).unwrap()).unwrap();
    if chained {
        session.execute(serde_json::from_value(json!({"command": "add_relationship", "predecessor": "B", "successor": "C", "relationship_type": "FS", "lag_hours": 0})).unwrap()).unwrap();
    }
    // r19: scheduling.longest_path reports only a project whose critical activities are defined by the longest path, and
    // scheduling.criticality only one defined by Total Float, so the two reads each get their own project.
    let mut document = session.document().clone();
    document.settings.critical_method = method.into();
    let mut session = Session::new(document).unwrap();
    session.schedule().unwrap();
    assert_eq!(session.save(&mut store).unwrap(), 1);
    (dir, db.display().to_string())
}

fn call(op: &str, request: Value) -> Result<Value, AgentError> {
    registry().call(&Context::unrestricted(false), op, request)
}

#[test]
fn every_agentops1_operation_is_registered_with_an_example_its_schema_accepts() {
    let registry = registry();
    for name in READS {
        let op = registry.get(name).unwrap_or_else(|| panic!("{name} is registered"));
        assert_eq!(op.kind, Kind::Read, "{name}");
        assert!(!op.summary.is_empty(), "{name} has a description");
        schema::validate(&op.input_schema, &op.example).unwrap_or_else(|e| panic!("{name}: example fails its schema: {e}"));
    }
    for name in CHANGES {
        for (suffix, kind) in [("preview", Kind::Preview), ("commit", Kind::Commit)] {
            let full = format!("{name}.{suffix}");
            let op = registry.get(&full).unwrap_or_else(|| panic!("{full} is registered"));
            assert_eq!(op.kind, kind, "{full}");
            assert!(!op.summary.is_empty(), "{full} has a description");
            schema::validate(&op.input_schema, &op.example).unwrap_or_else(|e| panic!("{full}: example fails its schema: {e}"));
        }
    }
}

#[test]
fn the_reads_answer_on_a_real_workspace() {
    let (_dir, db) = workspace();
    for name in ["projects.history", "projects.reflections", "wbs.list", "activities.details", "activities.steps",
        "baselines.list", "scheduling.check", "scheduling.criticality",
        "scheduling.float_path_context", "scheduling.summary"] {
        let mut request = json!({"workspace": db, "project": "AG"});
        if name == "activities.details" || name == "activities.steps" {
            request["limit"] = json!(10);
        }
        call(name, request).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
    let (_longest_dir, longest_db) = workspace_with("longest_path");
    call("scheduling.longest_path", json!({"workspace": longest_db, "project": "AG"})).unwrap_or_else(|e| panic!("scheduling.longest_path: {e:?}"));
    for name in ["projects.eps", "projects.portfolios"] {
        call(name, json!({"workspace": db})).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
    let wbs = call("wbs.list", json!({"workspace": db, "project": "AG"})).unwrap();
    assert!(wbs["total"].as_u64().unwrap() >= 1);
    let trace = call("relationships.trace", json!({"workspace": db, "project": "AG", "activity": "B"})).unwrap();
    assert!(trace["trace"].to_string().contains('A'));
    let plan = call("scheduling.apply_actuals_plan", json!({"workspace": db, "project": "AG", "data_date": "2025-01-08 08:00"})).unwrap();
    assert!(plan["plan"].is_object() || plan["plan"].is_array());
    call("scheduling.update_progress_plan", json!({"workspace": db, "project": "AG", "data_date": "2025-01-08 08:00", "activity_ids": ["A"]})).unwrap();
    // Reads that need a baseline or a fingerprint refuse a bad request in plain words rather than failing inside.
    for (name, extra) in [
        ("baselines.compare", json!({"slot": "primary"})),
        ("baselines.planned_value", json!({"baseline_id": "NOPE", "data_date": "2025-01-08 08:00"})),
        ("wbs.planned_value", json!({"baseline_id": "NOPE", "data_date": "2025-01-08 08:00"})),
        ("scheduling.float_path_report", json!({"method": "total_float", "path_count": 1})),
    ] {
        let mut request = json!({"workspace": db, "project": "AG"});
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        if let Err(error) = call(name, request) {
            assert_ne!(error.code, Code::Internal, "{name}: {error:?}");
        }
    }
    assert_eq!(call("wbs.list", json!({"workspace": db, "project": "AG", "bogus": 1})).unwrap_err().code, Code::InvalidRequest);
}

fn revision(db: &str) -> i64 {
    call("projects.list", json!({"workspace": db})).unwrap()["projects"][0]["revision"].as_i64().unwrap()
}

#[test]
fn every_reviewed_change_previews_lines_and_writes_nothing() {
    let (_dir, db) = workspace();
    let cases: Vec<(&str, Value)> = vec![
        ("wbs.change", json!({"changes": [{"command": "add_wbs", "id": "ROOT.1", "name": "Foundations", "parent": "ROOT"}]})),
        ("baselines.change", json!({"changes": [{"command": "capture", "name": "Contract baseline"}]})),
        ("activities.add", json!({"id": "D", "name": "Fourth", "wbs": "ROOT", "duration_hours": 16})),
        ("activities.delete", json!({"id": "C"})),
        ("activities.dissolve", json!({"id": "B"})), // r19: only an activity with a predecessor and a successor can be dissolved (its preview runs on a chained project)
        ("activities.renumber", json!({"rows": [{"original": "C", "proposed": "C100"}]})),
        ("activities.paste", json!({"ids": ["C"], "wbs": "ROOT", "rows": [{"original": "C", "proposed": "C2"}], "options": {"relationships": true}})),
        ("relationships.add", json!({"predecessor": "B", "successor": "C", "relationship_type": "FS", "lag_hours": 8})),
        ("relationships.set", json!({"predecessor": "A", "successor": "B", "relationship_type": "SS", "lag_hours": 8})),
        ("relationships.unlink", json!({"predecessor": "A", "successor": "B"})),
        ("relationships.unlink_activities", json!({"activities": [{"project": "AG", "activity": "A"}, {"project": "AG", "activity": "B"}]})),
        ("scheduling.apply_actuals", json!({"data_date": "2025-01-08 08:00"})),
        ("scheduling.update_progress", json!({"data_date": "2025-01-08 08:00", "activity_ids": ["A"]})),
        ("scheduling.summarize", json!({})),
    ];
    assert_eq!(cases.len(), CHANGES.len());
    for (name, own) in cases {
        let mut request = json!({"workspace": db, "project": "AG", "expected_revision": 1});
        for (key, value) in own.as_object().unwrap() {
            request[key] = value.clone();
        }
        let (_chain_dir, chain_db);
        if name == "activities.dissolve" {
            (_chain_dir, chain_db) = workspace_full("total_float", true);
            request["workspace"] = json!(chain_db.clone());
        }
        let preview = call(&format!("{name}.preview"), request).unwrap_or_else(|e| panic!("{name}.preview: {e:?}"));
        assert!(preview["line_count"].as_u64().unwrap() >= 1, "{name} lists change lines: {preview}");
        assert!(preview["fingerprint"].is_string(), "{name}");
        assert_eq!(revision(&db), 1, "{name}: a Preview writes nothing");
    }
}

#[test]
fn a_typed_change_commits_exactly_its_preview_once() {
    let (_dir, db) = workspace();
    let request = json!({"workspace": db, "project": "AG", "expected_revision": 1, "predecessor": "B", "successor": "C", "relationship_type": "SS", "lag_hours": 8});
    let preview = call("relationships.add.preview", request.clone()).unwrap();
    let commit = json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]});
    let saved = call("relationships.add.commit", commit.clone()).unwrap();
    assert_eq!(saved["result"]["saved_revision"], 2);
    let links = call("relationships.list", json!({"workspace": db, "project": "AG", "activity": "C"})).unwrap();
    assert_eq!(links["total"], 1);
    assert_eq!(call("relationships.add.commit", commit).unwrap_err().code, Code::RevisionConflict);
    assert_eq!(revision(&db), 2);
}
