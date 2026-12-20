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
fn a_preview_refuses_what_its_save_would_refuse() {
    let temp = test_temp::TempDir::new();
    let db_path = temp.path().join("r3.db");
    make_workspace(&db_path);
    let db = db_path.display().to_string();
    let db: &str = &db;

    // An unknown layout, an unknown baseline, a clear with nothing to clear: refused at the Preview, no code printed.
    for args in [
        vec!["workspace", "select-layout", db, "DR", "1", "Nope view"],
        vec!["workspace", "remove-baseline", db, "DR", "1", "no-such-baseline"],
        vec!["workspace", "assign-baseline", db, "DR", "1", "primary", "no-such-baseline"],
        vec!["workspace", "clear-performance", db, "DR", "1"],
        vec!["workspace", "import-baselines", db, "DR", "1"],
    ] {
        let (ok, out, err) = sam(&args);
        assert!(!ok && !out.contains("preview_sha256"), "{args:?}: {out} {err}");
    }
    assert_eq!(head(&db_path), 1, "nothing was saved");

    // An XER export into a folder that is not there is refused at the Preview, as the save refuses it.
    let missing = temp.path().join("nodir").join("x.xer").display().to_string();
    let (ok, out, err) = sam(&["workspace", "export-xer", db, "DR", "2027-01-04", "USD", missing.as_str(), "inputs"]);
    assert!(!ok && !out.contains("approval_sha256") && err.contains("does not exist"), "{out} {err}");

    // --first and --compared-with cannot both be asked.
    let (ok, _, err) = sam(&["submission-pack", "build", "--workspace", db, "--project", "DR", "--first", "--compared-with", "UP01", "--preview"]);
    assert!(!ok && err.contains("--first"), "{err}");

    // A pack folder that is an existing file is refused at the Preview.
    let file = temp.path().join("afile");
    std::fs::write(&file, b"x").unwrap();
    let (ok, _, err) = sam(&["submission-pack", "build", "--workspace", db, "--project", "DR", "--folder", file.display().to_string().as_str(), "--name", "UP01", "--first", "--preview"]);
    assert!(!ok && err.contains("is a file, not a folder"), "{err}");
}

#[test]
fn set_constraints_and_save_layout_are_two_steps_with_one_name_for_the_code() {
    let temp = test_temp::TempDir::new();
    let db_path = temp.path().join("r3.db");
    make_workspace(&db_path);
    let db = db_path.display().to_string();
    let db: &str = &db;

    // set-constraints: the first run saves nothing; --approve CODE saves; a wrong code saves nothing.
    let base = ["workspace", "set-constraints", db, "DR", "1", "A2", "start_on_or_after", "2027-01-11 08:00"];
    let (ok, out, err) = sam(&base);
    assert!(ok, "{err}");
    let shown: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(shown["saved"], false);
    assert!(shown["next"].as_str().unwrap().contains("--approve"), "{out}");
    assert_eq!(head(&db_path), 1);
    let code = shown["preview_sha256"].as_str().unwrap().to_owned();
    let mut wrong = base.to_vec();
    wrong.extend(["--approve", "0000"]);
    let (ok, _, err) = sam(&wrong);
    assert!(!ok && err.contains("Nothing was saved"), "{err}");
    assert_eq!(head(&db_path), 1);
    let mut right = base.to_vec();
    right.extend(["--approve", code.as_str()]);
    let (ok, out, err) = sam(&right);
    assert!(ok && out.contains("Saved revision 2"), "{out} {err}");

    // save-layout: an Activities layout is described as one, a wrong code says nothing was saved, then --approve CODE saves.
    let layout = temp.path().join("layout.json");
    std::fs::write(&layout, r#"{"columns":["id","name"],"grouping":"wbs","filter":""}"#).unwrap();
    let layout = layout.display().to_string();
    let base = ["workspace", "save-layout", db, "DR", "2", "L1", "create", layout.as_str()];
    let (ok, out, err) = sam(&base);
    assert!(ok, "{err}");
    let shown: Value = serde_json::from_str(&out).unwrap();
    let said = shown["preview"][0].as_str().unwrap();
    assert!(said.contains("Activities layout") && !said.contains("Timescaled"), "{said}");
    assert_eq!(shown["saved"], false);
    let code = shown["preview_sha256"].as_str().unwrap().to_owned();
    let mut wrong = base.to_vec();
    wrong.extend(["--approve", "0000"]);
    let (ok, _, err) = sam(&wrong);
    assert!(!ok && err.contains("Nothing was saved"), "{err}");
    assert_eq!(head(&db_path), 2);
    let mut right = base.to_vec();
    right.extend(["--approve", code.as_str()]);
    let (ok, out, err) = sam(&right);
    assert!(ok && out.contains("Saved revision 3"), "{out} {err}");
}
