// The two steps for the commands that used to save at once (round-2 finding R5-2): capture-baseline, assign-baseline,
// remove-baseline, restore and restore-project each print what would change and an approval code first and save nothing;
// the same command with the code saves exactly that; a wrong code, or a code from before the project moved, saves nothing.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::Value;
use std::process::Command as Process;

const BIN: &str = env!("CARGO_BIN_EXE_sam-scheduler");

fn make_workspace(db: &std::path::Path) {
    let mut store = sam_storage::Workspace::create(db).unwrap();
    let mut s = Session::new(new_document("DR", "Direct review", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name) in [("A1", "Mobilise"), ("A2", "Dig")] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 40 }).unwrap();
    }
    s.execute(Command::AddRelationship { predecessor: "A1".into(), successor: "A2".into(), relationship_type: "FS".into(), lag_hours: 0 }).unwrap();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
}

fn sam(args: &[&str]) -> (bool, String, String) {
    let out = Process::new(BIN).args(args).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn ws_json(args: &[&str]) -> Value {
    let mut all = vec!["workspace"];
    all.extend_from_slice(args);
    let (ok, out, err) = sam(&all);
    assert!(ok, "{err}");
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"))
}

/// Run a gated command three ways: the Preview (nothing saved, a code), a wrong code (refused, nothing saved), the right code.
/// Returns what the right code printed. `unchanged` reads what the workspace holds, to prove the first two saved nothing.
fn gated(args: &[&str], unchanged: &dyn Fn() -> String) -> String {
    let before = unchanged();
    let mut preview = vec!["workspace"];
    preview.extend_from_slice(args);
    let (ok, out, err) = sam(&preview);
    assert!(ok, "{err}");
    let shown: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    assert_eq!(shown["saved"], false, "{out}");
    let code = shown["preview_sha256"].as_str().expect("the Preview carries an approval code").to_owned();
    assert!(!shown["preview"].as_array().unwrap().is_empty(), "the Preview says what would change: {out}");
    assert_eq!(unchanged(), before, "a Preview saves nothing");
    let mut wrong = preview.clone();
    wrong.push("0000");
    let (ok, _, err) = sam(&wrong);
    assert!(!ok && err.contains("Nothing was saved"), "{err}");
    assert_eq!(unchanged(), before, "a wrong code saves nothing");
    let mut right = preview;
    right.push(&code);
    let (ok, out, err) = sam(&right);
    assert!(ok, "{err}");
    assert_ne!(unchanged(), before, "the right code saves");
    out
}

#[test]
fn baseline_and_restore_commands_show_a_preview_and_save_only_with_its_code() {
    let temp = test_temp::TempDir::new();
    let db_path = temp.path().join("dr.db");
    make_workspace(&db_path);
    let db = db_path.display().to_string();
    let head = || sam_storage::Workspace::open_read_only(&db_path).unwrap().list().unwrap()[0].revision;
    let state = || format!("{}{}", head(), ws_json(&["baselines", &db, "DR"]));

    // Capture: revision 1 -> 2.
    let out = gated(&["capture-baseline", &db, "DR", "1", "Approved"], &state);
    let captured: Value = serde_json::from_str(&out).unwrap();
    let baseline = captured["baseline_id"].as_str().unwrap().to_owned();
    assert_eq!(captured["revision"], 2);

    // Assign: 2 -> 3.
    gated(&["assign-baseline", &db, "DR", "2", "primary", &baseline], &state);
    assert_eq!(ws_json(&["baselines", &db, "DR"])["assignments"]["primary"], baseline.as_str());

    // A code from before the project moved is refused: the Preview made at revision 3 does not fit revision 4.
    let (_, out, _) = sam(&["workspace", "assign-baseline", &db, "DR", "3", "primary", "current"]);
    let code = serde_json::from_str::<Value>(&out).unwrap()["preview_sha256"].as_str().unwrap().to_owned();
    // Restore revision 2 (the captured baseline, no assignment yet) as the newest revision: 3 -> 4.
    gated(&["restore", &db, "DR", "3", "2"], &state);
    assert_eq!(head(), 4);
    let (ok, _, err) = sam(&["workspace", "assign-baseline", &db, "DR", "4", "primary", "current", &code]);
    assert!(!ok, "{err}");
    assert_eq!(head(), 4, "the stale code changed nothing");
    assert!(ws_json(&["baselines", &db, "DR"])["assignments"].get("primary").is_none(), "the restored revision has no assignment");

    // Restore of a project from a backup: the backup is a second workspace file.
    let backup = temp.path().join("backup.db").display().to_string();
    let (ok, _, err) = sam(&["workspace", "backup", &db, &backup]);
    assert!(ok, "{err}");
    gated(&["restore-project", &db, &backup, "DR", &head().to_string()], &state);
    assert_eq!(head(), 5);

    // Remove: the baseline goes only with the code.
    gated(&["remove-baseline", &db, "DR", &head().to_string(), &baseline], &state);
    assert!(ws_json(&["baselines", &db, "DR"])["baselines"].as_array().unwrap().is_empty());
}

#[test]
fn an_mpx_import_without_its_preview_code_is_a_preview_and_writes_nothing() {
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("dr.db");
    sam_storage::Workspace::create(&db).unwrap();
    let context = temp.path().join("context.json");
    std::fs::write(&context, r#"{"automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":false}"#).unwrap();
    let (ok, _, err) = sam(&["workspace", "import-msp", "mpx", &db.display().to_string(), "plan.mpx", &context.display().to_string()]);
    // The first run is the Preview: it reads the file (missing here), so it stops there and writes nothing.
    assert!(!ok && !err.is_empty(), "{err}");
    assert!(sam_storage::Workspace::open_read_only(&db).unwrap().list().unwrap().is_empty());
}
