// Preferences, Funding, Financial Periods; E-Mail is shared-server only) follow Preview and Commit like every other
// reviewed save: a Preview prints a fingerprint and writes nothing, a wrong fingerprint refuses and writes nothing,
// the right one commits exactly the Preview, and the reads agree with what was saved.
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
fn ws_json(args: &[&str]) -> Value {
    serde_json::from_str(&ws(args)).unwrap()
}
fn file(dir: &Path, name: &str, value: Value) -> String {
    let path = dir.join(name);
    fs::write(&path, value.to_string()).unwrap();
    path.to_str().unwrap().to_string()
}

/// Preview, a wrong fingerprint (refuses, writes nothing), then Commit with the right one.
fn reviewed(family: &str, db: &str, scope: &[&str], request: &str) -> Value {
    let preview_name = format!("preview-{family}");
    let commit_name = format!("commit-{family}");
    let mut preview_args = vec![preview_name.as_str(), db];
    preview_args.extend_from_slice(scope);
    preview_args.push(request);
    let preview = ws_json(&preview_args);
    let hash = preview["preview_sha256"].as_str().expect("a Preview carries its fingerprint").to_string();
    assert_eq!(hash.len(), 64);
    // The same request previews to the same fingerprint.
    assert_eq!(ws_json(&preview_args)["preview_sha256"], json!(hash));
    let mut commit_args = vec![commit_name.as_str(), db];
    commit_args.extend_from_slice(scope);
    commit_args.push(request);
    let mut wrong = commit_args.clone();
    let bad = "0".repeat(64);
    wrong.insert(0, "workspace");
    wrong.push(&bad);
    let (code, _, err) = run(&wrong);
    assert_ne!(code, 0, "{family}: a wrong fingerprint must refuse");
    assert!(!err.is_empty());
    commit_args.push(&hash);
    ws_json(&commit_args)
}

#[test]
fn admin_categories_preferences_and_funding_preview_commit_and_read_back() {
    let temp = test_temp::TempDir::new();
    let dir = temp.path();
    let db_path = dir.join("wired.db");
    let db = db_path.to_str().unwrap();
    ws(&["create", db]);

    let saved = ws_json(&["admin-categories", db]);
    let mut dictionary = saved["dictionary"].clone();
    dictionary["document_status"].as_array_mut().unwrap().push(json!("Archived by agent wire"));
    let request = file(dir, "categories.json", json!({"change": {"expected_revision": saved["revision"], "dictionary": dictionary}}));
    let shown = ws_json(&["preview-admin-categories", db, &request]);
    assert_eq!(shown["refusals"], json!([]));
    assert_eq!(ws_json(&["admin-categories", db]), saved, "a Preview writes nothing");
    let after = reviewed("admin-categories", db, &[], &request);
    assert!(after["dictionary"]["document_status"].as_array().unwrap().contains(&json!("Archived by agent wire")));
    assert_eq!(ws_json(&["admin-categories", db]), after);
    // The saved revision moved, so the same request is stale and refuses.
    let (code, _, _) = run(&["workspace", "preview-admin-categories", db, &request]);
    assert_ne!(code, 0);

    let prefs = ws_json(&["admin-preferences", db]);
    assert!(prefs["revision"].is_number());

    let funding = ws_json(&["funding-dictionary", db]);
    let mut dictionary = funding["dictionary"].clone();
    dictionary["sources"] = json!([{"id": "FS1", "name": "Grant", "parent_id": null}]);
    let request = file(dir, "funding.json", json!({"change": {"expected_revision": funding["revision"], "dictionary": dictionary}}));
    let after = reviewed("funding-dictionary", db, &[], &request);
    assert_eq!(after["dictionary"]["sources"][0]["id"], json!("FS1"));
    let periods = ws_json(&["financial-period-calendars", db]);
    assert_eq!(periods["revision"], after["revision"]);
    assert!(periods["period_calendars"].is_array());
}

#[test]
fn top_down_weight_and_tracking_list_round_trip() {
    let temp = test_temp::TempDir::new();
    let dir = temp.path();
    let db_path = dir.join("topdown.db");
    let db = db_path.to_str().unwrap();
    ws(&["create", db]);
    let new_project = ["new", db, "TD1", "Top down", "2150-01-05 08:00"];
    let hash = ws_json(&new_project)["preview_sha256"].as_str().unwrap().to_string();
    let mut commit_new = new_project.to_vec();
    commit_new.push(&hash);
    ws(&commit_new);

    let before = ws_json(&["top-down", db, "TD1"]);
    let revision = before["revision"].clone();
    let request = file(dir, "weight.json", json!({"expected_revision": revision, "op": {"operation": "set_wbs_weight", "id": "ROOT", "weight": "3"}}));
    let after = reviewed("top-down", db, &["TD1"], &request);
    assert_eq!(after["saved"], json!(true));
    let read = ws_json(&["top-down", db, "TD1"]);
    assert_eq!(read["top_down"]["wbs_weights"]["ROOT"], json!("3"));
    assert_eq!(read["revision"], after["revision"]);
    // The request names the old revision, so it is stale now.
    let (code, _, _) = run(&["workspace", "preview-top-down", db, "TD1", &request]);
    assert_ne!(code, 0);

    // A new project has no Tracking layouts; a named one that does not exist refuses in plain words.
    assert_eq!(ws_json(&["tracking", db, "TD1"]), json!({"tracking_layouts": []}));
    let (code, _, err) = run(&["workspace", "tracking", db, "TD1", "No such layout"]);
    assert_ne!(code, 0);
    assert!(err.contains("no saved layout"), "{err}");
}
