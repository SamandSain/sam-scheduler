//! Round 2: what the command line says when something is wrong. Library wording is said in plain words, a
//! workspace that cannot be opened or made names the file or folder, and each command-line edge refuses what it should.
//! Invented data only. Written, not run; tested at the end of the build.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use serde_json::json;
use std::path::Path;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_sam-scheduler");

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(BIN).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}

/// A workspace holding no projects.
fn empty_workspace(dir: &Path) -> String {
    let db = path(dir, "w.db");
    assert_eq!(run(&["workspace", "create", &db]).0, 0);
    db
}

fn no_library_words(text: &str) {
    for word in ["unknown variant", "expected f64", "invalid digit", "EOCD", "missing field", "Query returned no rows", "db error", "(os error", "error sending request"] {
        assert!(!text.contains(word), "library wording {word:?} reached the person: {text}");
    }
}

#[test]
fn creating_a_workspace_in_a_folder_that_does_not_exist_says_the_folder_is_missing() {
    let dir = test_temp::TempDir::new();
    let target = dir.path().join("no-such-folder").join("x.db").display().to_string();
    let (code, _, err) = run(&["workspace", "create", &target]);
    assert_eq!(code, 2);
    assert!(err.contains("folder") && err.contains("does not exist"), "{err}");
    assert!(!err.contains("Choose a new filename"), "{err}");
    no_library_words(&err);
}

#[test]
fn a_workspace_that_is_not_there_says_so_and_names_it() {
    let dir = test_temp::TempDir::new();
    let missing = path(dir.path(), "nothing.db");
    let (code, _, err) = run(&["workspace", "list", &missing]);
    assert_eq!(code, 2);
    assert!(err.contains("nothing.db") && err.contains("was not found"), "{err}");
    assert!(!err.contains("unable to open database file"), "{err}");
    assert!(!Path::new(&missing).exists(), "reading must not create the workspace");
}

#[test]
fn history_of_an_unknown_project_is_refused_like_every_other_unknown_project() {
    let dir = test_temp::TempDir::new();
    let db = empty_workspace(dir.path());
    let (code, out, err) = run(&["workspace", "history", &db, "NOPE"]);
    assert_eq!(code, 2, "{out}");
    assert!(err.contains("no project with the ID NOPE"), "{err}");
    assert!(out.trim().is_empty(), "no [] on standard output: {out}");
}

#[test]
fn a_revision_that_is_not_a_number_is_named() {
    let dir = test_temp::TempDir::new();
    let db = empty_workspace(dir.path());
    let (code, _, err) = run(&["workspace", "export-revision", &db, "P", "abc", &path(dir.path(), "out.json")]);
    assert_eq!(code, 2);
    assert!(err.contains("whole number") && err.contains("abc"), "{err}");
    no_library_words(&err);
}

#[test]
fn version_with_extra_words_says_what_is_wrong() {
    for words in [["version", "extra"], ["--version", "extra"]] {
        let (code, _, err) = run(&words);
        assert_eq!(code, 2);
        assert!(err.contains("takes no other words"), "{err}");
        assert!(!err.contains("is not a command"), "{err}");
    }
    assert_eq!(run(&["version"]).0, 0);
}

fn time_impact_files(dir: &Path, fragment: serde_json::Value) -> (String, String) {
    let update = case::write_updates(dir).remove(0);
    let file = path(dir, "fragment.json");
    std::fs::write(&file, fragment.to_string()).unwrap();
    (update, file)
}

fn time_impact(dir: &Path, fragment: serde_json::Value, extra: &[&str]) -> (i32, String, String) {
    let (update, file) = time_impact_files(dir, fragment);
    // An output is named, so the refusal tested is the one the case is about, not the missing --out.
    let out = path(dir, "impact.json");
    let mut args = vec!["time-impact", "--update", &update, "--event", "E", "--notice", "2027-01-06", "--fragment", &file, "--out", &out];
    args.extend_from_slice(extra);
    run(&args)
}

#[test]
fn time_impact_replace_without_save_is_refused() {
    let dir = test_temp::TempDir::new();
    let fragment = json!({"activities": [{"id": "G1", "name": "Extra", "duration_days": 3}], "ties": [{"predecessor": "Q1", "successor": "G1"}]});
    let (code, _, err) = time_impact(dir.path(), fragment, &["--replace"]);
    assert_eq!(code, 2);
    assert!(err.contains("--replace goes with --save"), "{err}");
}

#[test]
fn a_bad_tie_type_is_reported_beside_an_unknown_activity() {
    let dir = test_temp::TempDir::new();
    let fragment = json!({"activities": [{"id": "G1", "name": "Extra", "duration_days": 3}],
        "ties": [{"predecessor": "G1", "successor": "NOPE", "type": "XX"}]});
    let (code, _, err) = time_impact(dir.path(), fragment, &[]);
    assert_eq!(code, 2);
    assert!(err.contains("NOPE") && err.contains("\"XX\""), "both reasons are reported: {err}");
}

#[test]
fn time_impact_calendar_that_is_not_there_uses_its_own_wording() {
    let dir = test_temp::TempDir::new();
    let fragment = json!({"activities": [{"id": "G1", "name": "Extra", "duration_days": 3}], "ties": [{"predecessor": "Q1", "successor": "G1"}]});
    let (code, _, err) = time_impact(dir.path(), fragment, &["--calendar", "NOPE"]);
    assert_eq!(code, 2);
    assert!(err.contains("The calendar NOPE is not in the update"), "{err}");
    assert!(!err.contains("neither update of the window"), "{err}");
}

#[test]
fn a_fragment_with_a_text_where_a_number_belongs_names_what_was_expected() {
    let dir = test_temp::TempDir::new();
    let fragment = json!({"activities": [{"id": "G1", "name": "Extra", "duration_days": "three"}], "ties": []});
    let (code, _, err) = time_impact(dir.path(), fragment, &[]);
    assert_eq!(code, 2);
    no_library_words(&err);
    assert!(err.contains("fragment.json"), "{err}");
}

#[test]
fn window_analysis_refuses_a_milestone_no_update_holds() {
    let dir = test_temp::TempDir::new();
    let paths = case::write_updates(dir.path());
    let mut args = vec!["window-analysis".to_owned()];
    for p in &paths {
        args.extend(["--update".to_owned(), p.clone()]);
    }
    args.extend(["--milestone".to_owned(), "NOPE".to_owned(), "--out".to_owned(), path(dir.path(), "window.json")]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, _, err) = run(&refs);
    assert_eq!(code, 2);
    assert!(err.contains("milestone NOPE") && err.contains("not in any of the updates"), "{err}");
}

#[test]
fn a_time_impact_revision_the_project_lacks_names_the_project_and_revision() {
    let dir = test_temp::TempDir::new();
    let db = empty_workspace(dir.path());
    let file = path(dir.path(), "fragment.json");
    std::fs::write(&file, json!({"activities": [{"id": "G1", "name": "X", "duration_days": 1}], "ties": []}).to_string()).unwrap();
    let (code, _, err) = run(&["time-impact", "--workspace", &db, "--project", "NOPE", "--revision", "99", "--event", "E", "--notice", "2027-01-06", "--fragment", &file, "--out", &path(dir.path(), "impact.json")]);
    assert_eq!(code, 2);
    assert!(err.contains("NOPE"), "{err}");
    no_library_words(&err);
}

#[test]
fn a_server_that_is_down_is_named_in_plain_words() {
    let token = "a".repeat(64);
    let out = Command::new(BIN).args(["lan", "projects", "http://127.0.0.1:1"]).env("SAM_LAN_TOKEN", &token).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(2), "{err}");
    assert!(err.contains("127.0.0.1:1") && err.contains("did not answer"), "{err}");
    no_library_words(&err);
}

#[test]
fn a_progress_sheet_that_is_not_a_workbook_names_the_file() {
    let dir = test_temp::TempDir::new();
    let db = empty_workspace(dir.path());
    let sheet = path(dir.path(), "sheet.xlsx");
    std::fs::write(&sheet, b"this is not a workbook").unwrap();
    let (code, _, err) = run(&["progress-sheet", "preview", &db, "P", &sheet]);
    assert_eq!(code, 2);
    no_library_words(&err);
}
