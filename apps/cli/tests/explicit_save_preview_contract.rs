// The explicit one-record saves (save-note, remove-note, save-step, remove-step, save-issue,
// remove-issue) follow Preview, Commit and reopen like every other reviewed save: without an
// approval they print the Preview, its hash and the exact rows before and after, and write
// nothing; with the approval they commit exactly that Preview. A wrong hash and a stale
// revision refuse with zero writes. These commands exist on the SQLite workspace only; the
// shared server reaches the same records through activity-network and controls-network Previews.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_sam-scheduler")).args(args).output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}
fn ws(args: &[&str]) -> String {
    let mut all = vec!["workspace"];
    all.extend_from_slice(args);
    let (code, out, err) = run(&all);
    assert_eq!(code, 0, "{args:?}: {err}");
    out
}
fn show(db: &str) -> Value {
    serde_json::from_str(&ws(&["show", db, "EXP1"])).unwrap()
}
fn file(dir: &Path, name: &str, value: Value) -> String {
    let path = dir.join(name);
    fs::write(&path, value.to_string()).unwrap();
    path.to_str().unwrap().to_string()
}

/// Preview (writes nothing), a wrong hash and a stale revision (refuse, write nothing), then Commit.
fn reviewed(db: &str, args: &[&str], expect_before: usize, expect_after: usize) -> Value {
    let before = show(db);
    let revision = before["revision"].to_string();
    let with_revision = |name: &str, rest: &[&str]| -> Vec<String> {
        let mut v = vec!["workspace".to_string(), name.to_string(), db.to_string(), "EXP1".to_string(), revision.clone()];
        v.extend(rest.iter().map(|s| s.to_string()));
        v
    };
    let command = args[0];
    let rest = &args[1..];
    let preview_args = with_revision(command, rest);
    let refs: Vec<&str> = preview_args.iter().map(String::as_str).collect();
    let (code, out, err) = run(&refs);
    assert_eq!(code, 0, "{command} preview: {err}");
    let preview: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(preview["written"], json!(false));
    assert_eq!(preview["command"], json!(command));
    assert_eq!(preview["expected_revision"], before["revision"]);
    assert_eq!(preview["before"].as_array().unwrap().len(), expect_before, "{command}: {preview}");
    assert_eq!(preview["after"].as_array().unwrap().len(), expect_after, "{command}: {preview}");
    let hash = preview["preview_sha256"].as_str().unwrap().to_string();
    assert_eq!(hash.len(), 64);
    assert_eq!(show(db), before, "{command}: a Preview writes nothing");
    // The same request previews to the same hash.
    let (_, again, _) = run(&refs);
    assert_eq!(serde_json::from_str::<Value>(&again).unwrap()["preview_sha256"], json!(hash));
    // A different hash refuses and writes nothing.
    let mut wrong = preview_args.clone();
    wrong.push("0".repeat(64));
    let refs_wrong: Vec<&str> = wrong.iter().map(String::as_str).collect();
    let (code, _, err) = run(&refs_wrong);
    assert_ne!(code, 0);
    assert!(err.contains("Preview mismatch"), "{command}: {err}");
    assert_eq!(show(db), before, "{command}: a mismatch writes nothing");
    // A stale revision refuses and writes nothing.
    let mut stale = preview_args.clone();
    stale[4] = (before["revision"].as_i64().unwrap() - 1).to_string();
    stale.push(hash.clone());
    let refs_stale: Vec<&str> = stale.iter().map(String::as_str).collect();
    let (code, _, err) = run(&refs_stale);
    assert_ne!(code, 0);
    assert!(err.contains("Revision conflict"), "{command}: {err}");
    assert_eq!(show(db), before, "{command}: a stale revision writes nothing");
    // Commit with the approval saves exactly the previewed state.
    let mut commit = preview_args.clone();
    commit.push(hash);
    let refs_commit: Vec<&str> = commit.iter().map(String::as_str).collect();
    let (code, out, err) = run(&refs_commit);
    assert_eq!(code, 0, "{command} commit: {err}");
    assert!(out.starts_with("Saved revision "), "{out}");
    let after = show(db);
    assert_eq!(after["revision"].as_i64().unwrap(), before["revision"].as_i64().unwrap() + 1);
    after
}

#[test]
fn explicit_note_step_and_issue_saves_preview_commit_and_reopen() {
    let temp = test_temp::TempDir::new();
    let dir = temp.path();
    let db_path = dir.join("explicit.db");
    let db = db_path.to_str().unwrap();
    ws(&["create", db]);
    // New Project is itself a reviewed save since U3 (a21686f2): Preview, then Commit with its hash.
    let new_project = ["new", db, "EXP1", "Explicit saves", "2150-01-05 08:00"];
    let preview: Value = serde_json::from_str(&ws(&new_project)).unwrap();
    let hash = preview["preview_sha256"].as_str().unwrap().to_string();
    let mut commit_new = new_project.to_vec();
    commit_new.push(&hash);
    assert!(ws(&commit_new).starts_with("Saved revision 1"));
    let activity = file(dir, "activity.json", json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Alpha","wbs":"ROOT","duration_hours":8}));
    // `apply` is two steps like every saving command: the Preview, then the same command with its code.
    let apply_preview: Value = serde_json::from_str(&ws(&["apply", db, "EXP1", "1", &activity])).unwrap();
    let apply_code = apply_preview["approval_code"].as_str().unwrap().to_string();
    ws(&["apply", db, "EXP1", "1", &activity, &apply_code]);

    let note = file(dir, "note.json", json!({"activity_id":"A","topic_id":"SITE","topic":"Site","text":"Gate code"}));
    let after = reviewed(db, &["save-note", "create", &note], 0, 1);
    assert_eq!(after["state"]["document"]["activity_notes"][0]["text"], json!("Gate code"));
    let edited = file(dir, "note2.json", json!({"activity_id":"A","topic_id":"SITE","topic":"Site","text":"New code"}));
    let after = reviewed(db, &["save-note", "replace", &edited], 1, 1);
    assert_eq!(after["state"]["document"]["activity_notes"][0]["text"], json!("New code"));
    let after = reviewed(db, &["remove-note", "A", "SITE"], 1, 0);
    assert!(after["state"]["document"]["activity_notes"].as_array().is_none_or(|rows| rows.is_empty()));

    let step = file(dir, "step.json", json!({"activity_id":"A","id":"S1","name":"Inspect","completed":false}));
    let after = reviewed(db, &["save-step", "create", &step], 0, 1);
    assert_eq!(after["state"]["document"]["activity_steps"].as_array().unwrap().len(), 1);
    let after = reviewed(db, &["remove-step", "A", "S1"], 1, 0);
    assert!(after["state"]["document"]["activity_steps"].as_array().is_none_or(|rows| rows.is_empty()));

    let issue = file(dir, "issue.json", json!({"id":"I1","title":"Access","description":"","status":"open"}));
    let after = reviewed(db, &["save-issue", "create", &issue], 0, 1);
    assert_eq!(after["state"]["document"]["project_issues"][0]["title"], json!("Access"));
    let after = reviewed(db, &["remove-issue", "I1"], 1, 0);
    assert!(after["state"]["document"]["project_issues"].as_array().is_none_or(|rows| rows.is_empty()));

    // A fresh process reads the committed state back.
    let reopened = show(db);
    assert_eq!(reopened, after);
}
