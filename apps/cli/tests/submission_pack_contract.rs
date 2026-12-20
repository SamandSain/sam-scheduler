// The Submission Pack on the command line and as an agent operation (r24-pack): `sam-scheduler submission-pack build
// --preview` and `call submission_pack.build.preview` list the same files, a build writes exactly those files and records
//.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};
use std::process::Command as Process;

const BIN: &str = env!("CARGO_BIN_EXE_sam-scheduler");

fn make_workspace(db: &std::path::Path) {
    let mut store = sam_storage::Workspace::create(db).unwrap();
    let mut s = Session::new(new_document("SP", "Pack test", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name, hours) in [("A1", "Mobilise", 40), ("A2", "Dig", 40), ("A3", "Pour", 40), ("B1", "Side", 8)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    for (p, q, lag) in [("A1", "A2", 0), ("A2", "A3", 0), ("A1", "B1", 8)] {
        s.execute(Command::AddRelationship { predecessor: p.into(), successor: q.into(), relationship_type: "FS".into(), lag_hours: lag }).unwrap();
    }
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
}

fn call(op: &str, request: &Value) -> (i32, Value) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Process::new(BIN).args(["call", op, "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(request.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), serde_json::from_slice(&out.stdout).unwrap())
}

#[test]
fn the_command_line_and_the_agent_list_the_same_files_and_the_build_writes_them() {
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("sp.db");
    make_workspace(&db);
    let db = db.display().to_string();
    let folder = temp.path().join("UP01").display().to_string();
    let listed = Process::new(BIN).args(["submission-pack", "build", "--workspace", &db, "--project", "SP", "--folder", &folder, "--preview"]).output().unwrap();
    assert!(listed.status.success(), "{}", String::from_utf8_lossy(&listed.stderr));
    let from_cli: Vec<String> = serde_json::from_slice(&listed.stdout).unwrap();
    assert!(from_cli.iter().any(|f| f == "SP.xer") && from_cli.iter().any(|f| f == "UP01 contents.txt"));
    // A preview writes nothing.
    assert!(!std::path::Path::new(&folder).exists());
    let request = json!({"workspace": db, "project": "SP", "expected_revision": 1, "folder": folder});
    let (code, preview) = call("submission_pack.build.preview", &request);
    assert_eq!(code, 0, "{preview}");
    let from_agent: Vec<String> = preview["data"]["details"]["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_owned()).collect();
    assert_eq!(from_agent, from_cli);
    assert!(!std::path::Path::new(&folder).exists());
    // Commit writes the pack the Preview listed and records it.
    let commit = json!({"request": request, "fingerprint": preview["data"]["fingerprint"], "lines": preview["data"]["lines"]});
    let (code, done) = call("submission_pack.build.commit", &commit);
    assert_eq!(code, 0, "{done}");
    for name in from_cli.iter().filter(|f| !f.contains("printed by the desktop")) {
        assert!(std::path::Path::new(&folder).join(name).exists(), "{name}");
    }
    let (code, recorded) = call("submission_pack.list", &json!({"workspace": db, "project": "SP"}));
    assert_eq!(code, 0, "{recorded}");
    assert_eq!(recorded["data"].as_array().unwrap().len(), 1);
    // A second build into the same folder refuses and names a file.
    let again = Process::new(BIN).args(["submission-pack", "build", "--workspace", &db, "--project", "SP", "--folder", &folder, "--name", "UP02, February 2027"]).output().unwrap();
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("SP.xer"), "{}", String::from_utf8_lossy(&again.stderr));
}

#[test]
fn settings_are_shown_and_saved_and_the_help_says_what_the_command_does() {
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("sp.db");
    make_workspace(&db);
    let db = db.display().to_string();
    // A settings change is two steps: the first run shows the settings and a code and saves nothing.
    let change = ["submission-pack", "settings", "--workspace", &db, "--project", "SP", "--no-zip", "--reports", "milestones"];
    let preview = Process::new(BIN).args(change).output().unwrap();
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview: Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(preview["saved"], false);
    let code = preview["preview_sha256"].as_str().unwrap().to_owned();
    let saved = Process::new(BIN).args(change).args(["--approve", code.as_str()]).output().unwrap();
    assert!(saved.status.success(), "{}", String::from_utf8_lossy(&saved.stderr));
    let shown = Process::new(BIN).args(["submission-pack", "settings", "--workspace", &db, "--project", "SP"]).output().unwrap();
    let settings: Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert_eq!(settings["zip"], false);
    assert_eq!(settings["report_options"].as_array().unwrap().len(), 1);
    let help = Process::new(BIN).args(["help", "all"]).output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout).contains("sam-scheduler submission-pack build"));
}
