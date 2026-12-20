// character in a baseline name, an empty health reason, an XER version no build accepts), one name and one set of words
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

fn head(db: &std::path::Path) -> i64 {
    sam_storage::Workspace::open_read_only(db).unwrap().list().unwrap()[0].revision
}

#[test]
fn workspace_apply_is_two_steps_and_names_its_code_approval_code() {
    let temp = test_temp::TempDir::new();
    let db_path = temp.path().join("r4a.db");
    make_workspace(&db_path);
    let db = db_path.display().to_string();
    let command = temp.path().join("cmd.json");
    std::fs::write(&command, r#"{"command":"upsert_activity","previous_id":null,"id":"ZNEW","name":"Zed","wbs":"ROOT","duration_hours":8}"#).unwrap();
    let command = command.display().to_string();
    let before = head(&db_path);

    // The first run is a Preview: nothing is saved, the code is printed under its one name (and the older one).
    let base = ["workspace", "apply", db.as_str(), "DR", "1", command.as_str()];
    let (ok, out, err) = sam(&base);
    assert!(ok, "{err}");
    let shown: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    assert_eq!(shown["saved"], false, "{out}");
    let code = shown["approval_code"].as_str().expect("the Preview carries approval_code").to_owned();
    assert_eq!(shown["preview_sha256"], shown["approval_code"], "the older name prints beside it");
    assert_eq!(head(&db_path), before, "a Preview saves nothing");

    // A word that is no code, and a code that is not this command's, save nothing and say so.
    let zeros = "0".repeat(64);
    for wrong in ["yes", "0000", zeros.as_str()] {
        let mut args = base.to_vec();
        args.extend(["--approve", wrong]);
        let (ok, _, err) = sam(&args);
        assert!(!ok && err.contains("Nothing was saved"), "{wrong}: {err}");
        assert_eq!(head(&db_path), before, "{wrong}: nothing saved");
    }
    // A capital-letter code is not a code (they are lowercase).
    let mut capitals = base.to_vec();
    let upper = code.to_ascii_uppercase();
    capitals.extend(["--approve", upper.as_str()]);
    let (ok, _, err) = sam(&capitals);
    assert!(!ok && err.contains("lowercase") && err.contains("Nothing was saved"), "{err}");

    // An old revision is refused with the same closing words.
    let stale = ["workspace", "apply", db.as_str(), "DR", "99", command.as_str()];
    let (ok, _, err) = sam(&stale);
    assert!(!ok && err.contains("Revision conflict") && err.contains("Nothing was saved"), "{err}");

    // The right code saves exactly once.
    let mut right = base.to_vec();
    right.extend(["--approve", code.as_str()]);
    let (ok, out, err) = sam(&right);
    assert!(ok && out.contains("Saved revision"), "{out} {err}");
    assert_eq!(head(&db_path), before + 1);
    let (ok, _, err) = sam(&right);
    assert!(!ok && err.contains("Revision conflict") && err.contains("Nothing was saved"), "a replay saves nothing: {err}");
    assert_eq!(head(&db_path), before + 1);
}

#[test]
fn schedule_with_approve_saves_what_the_preview_showed() {
    let temp = test_temp::TempDir::new();
    let db_path = temp.path().join("r4s.db");
    make_workspace(&db_path);
    let db = db_path.display().to_string();
    // A later data date, so the Schedule changes something.
    let (ok, out, err) = sam(&["workspace", "schedule", db.as_str(), "DR", "1", "2027-01-11 08:00"]);
    assert!(ok, "{err}");
    let shown: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    let code = shown["approval_code"].as_str().expect("the Schedule Preview carries approval_code").to_owned();
    assert_eq!(shown["preview_sha256"], shown["approval_code"]);
    // `--approve CODE` is the code, not a data date.
    let (ok, out, err) = sam(&["workspace", "schedule", db.as_str(), "DR", "1", "2027-01-11 08:00", "--approve", code.as_str()]);
    assert!(ok && out.contains("Scheduled and saved revision") && !err.contains("Invalid date"), "{out} {err}");
    // commit-schedule without a code is the Preview, not the usage.
    let now = head(&db_path).to_string();
    let (ok, out, err) = sam(&["workspace", "commit-schedule", db.as_str(), "DR", now.as_str()]);
    assert!(ok && out.contains("approval_code"), "{out} {err}");
    // A last word that is no code is said so in the one set of words.
    let (ok, _, err) = sam(&["workspace", "commit-schedule", db.as_str(), "DR", now.as_str(), "banana"]);
    assert!(!ok && err.contains("not the approval code") && err.contains("Nothing was saved"), "{err}");
}

#[test]
fn previews_refuse_what_their_saves_refuse() {
    let temp = test_temp::TempDir::new();
    let db_path = temp.path().join("r4p.db");
    make_workspace(&db_path);
    let db = db_path.display().to_string();
    let db: &str = &db;

    // delete-report of a name the project does not hold: refused at the Preview, no code printed.
    let (ok, out, err) = sam(&["workspace", "delete-report", db, "DR", "1", "Nope"]);
    assert!(!ok && !out.contains("approval_code") && err.contains("no saved report named") && err.contains("Nope"), "{out} {err}");

    // capture-baseline with a hidden direction character, an empty name: refused at the Preview, in plain words.
    for name in ["Evil\u{202E}fdp", "Bom\u{FEFF}name", "   "] {
        let (ok, out, err) = sam(&["workspace", "capture-baseline", db, "DR", "1", name]);
        assert!(!ok && !out.contains("approval_code") && !err.contains("invalid name"), "{name:?}: {out} {err}");
    }
    let (ok, out, err) = sam(&["workspace", "capture-baseline", db, "DR", "1", &"x".repeat(300)]);
    assert!(!ok && !out.contains("approval_code"), "{out} {err}");
    assert_eq!(head(&db_path), 1);

    // health mark with an empty or blank reason: refused before any code.
    for reason in ["", "   "] {
        let (ok, out, err) = sam(&["health", "mark", "--workspace", db, "--project", "DR", "--check", "1", "--activity", "A1", "--reason", reason]);
        assert!(!ok && !out.contains("approval_code") && err.contains("reason"), "{reason:?}: {out} {err}");
    }

    // submission-pack settings with an XER version no build accepts: refused at the Preview, nothing saved.
    let (ok, out, err) = sam(&["submission-pack", "settings", "--workspace", db, "--project", "DR", "--xer-version", "99.9"]);
    assert!(!ok && !out.contains("approval_code") && err.contains("supported export versions"), "{out} {err}");

    // export-xer: one rule for the file name (a bare ".xer", more than 120 characters, another extension).
    let dir = temp.path().display().to_string();
    for file in [".xer".to_owned(), format!("{}.xer", "n".repeat(130)), "plan.txt".to_owned()] {
        let target = format!("{dir}\\{file}");
        let (ok, out, err) = sam(&["workspace", "export-xer", db, "DR", "2027-01-04", "USD", target.as_str(), "inputs"]);
        assert!(!ok && !out.contains("approval") && err.contains("Nothing was saved"), "{file}: {out} {err}");
    }
}

#[test]
fn undo_import_takes_the_code_as_approve_and_every_word_that_is_no_code_is_refused_alike() {
    let temp = test_temp::TempDir::new();
    let db_path = temp.path().join("r4u.db");
    make_workspace(&db_path);
    let db = db_path.display().to_string();
    // A code-shaped word reaches the undo itself (there is no import in this workspace), not the usage text.
    let (ok, out, err) = sam(&["undo-import", db.as_str(), "--approve", &"a".repeat(64)]);
    assert!(!ok && err.contains("no import to undo") && !out.contains("sam-scheduler undo-import"), "{out} {err}");
    // A word that is no code is refused the same way as with every other command.
    for args in [
        vec!["undo-import", db.as_str(), "--approve", "banana"],
        vec!["undo-import", db.as_str(), "banana"],
        vec!["workspace", "capture-baseline", db.as_str(), "DR", "1", "Plain name", "banana"],
    ] {
        let (ok, _, err) = sam(&args);
        assert!(!ok && err.contains("not the approval code") && err.contains("Nothing was saved"), "{args:?}: {err}");
    }
}

#[test]
fn help_version_and_the_overview_say_what_is_true() {
    let (ok, out, err) = sam(&["help", "version"]);
    assert!(ok && out.contains("version") && !err.contains("not a command"), "{out} {err}");
    let (ok, out, _) = sam(&["help"]);
    assert!(ok && out.contains("Every command that changes a workspace, a project") && !out.contains("The reviewed commands"), "{out}");
}
