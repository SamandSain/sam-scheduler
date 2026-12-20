// Schedule Health on the command line and as an agent operation (r24-health): `sam-scheduler health --out report.json` and
// `call schedule_health.run` give the identical report JSON (the minute it was calculated apart), and marking through the
//.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};
use std::process::Command as Process;

const BIN: &str = env!("CARGO_BIN_EXE_sam-scheduler");

fn make_workspace(db: &std::path::Path) {
    let mut store = sam_storage::Workspace::create(db).unwrap();
    let mut s = Session::new(new_document("SH", "Health test", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name, hours) in [("A1", "Mobilise", 40), ("A2", "Dig", 40), ("A3", "Pour", 40), ("A4", "Finish", 40), ("B1", "Side", 8)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    for (p, q, lag) in [("A1", "A2", 0), ("A2", "A3", 0), ("A3", "A4", 0), ("A1", "B1", 8)] {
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

fn without_time(mut report: Value) -> Value {
    report["calculated"]["at"] = json!("");
    report
}

#[test]
fn the_command_line_and_the_agent_operation_give_identical_json() {
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("sh.db");
    make_workspace(&db);
    let db = db.display().to_string();
    let out = temp.path().join("report.json");
    let output = Process::new(BIN).args(["health", "--workspace", &db, "--project", "SH", "--out", &out.display().to_string()]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let from_cli: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let (code, called) = call("schedule_health.run", &json!({"workspace": db, "project": "SH"}));
    assert_eq!(code, 0, "{called}");
    assert_eq!(without_time(called["data"].clone()), without_time(from_cli.clone()));
    assert_eq!(from_cli["kind"], "sam_schedule_health_v1");
    assert_eq!(from_cli["checks"].as_array().unwrap().len(), 14);
    // The command line never overwrites its output.
    assert!(!Process::new(BIN).args(["health", "--workspace", &db, "--project", "SH", "--out", &out.display().to_string()]).output().unwrap().status.success());
    // HTML and Excel are written; a PDF is refused in plain words.
    for name in ["report.html", "report.xlsx"] {
        let file = temp.path().join(name).display().to_string();
        assert!(Process::new(BIN).args(["health", "--workspace", &db, "--project", "SH", "--out", &file]).output().unwrap().status.success(), "{name}");
    }
    // 0.4 integration: the command line writes the PDF too, through the report page writer.
    let pdf = temp.path().join("report.pdf");
    assert!(Process::new(BIN).args(["health", "--workspace", &db, "--project", "SH", "--out", &pdf.display().to_string()]).output().unwrap().status.success());
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
}

#[test]
fn marking_through_the_command_line_writes_only_the_marks_record() {
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("sh.db");
    make_workspace(&db);
    let project_before = {
        let record = sam_storage::Workspace::open_read_only(&db).unwrap().load("SH").unwrap();
        (record.revision, serde_json::to_string(&record.state).unwrap())
    };
    let db_path = db.clone();
    let db = db.display().to_string();
    let mark_args = ["health", "mark", "--workspace", &db, "--project", "SH", "--check", "3", "--predecessor", "A1", "--successor", "B1", "--type", "FS", "--reason", "Supplier lead time"];
    // Round-2 finding R5-2: a mark is a Preview first, then the same command with the approval code.
    let preview = Process::new(BIN).args(mark_args).output().unwrap();
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let shown: Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(shown["saved"], false);
    let code = shown["preview_sha256"].as_str().expect("the Preview carries an approval code").to_owned();
    let none = Process::new(BIN).args(["health", "marks", "--workspace", &db, "--project", "SH"]).output().unwrap();
    let none: Value = serde_json::from_slice(&none.stdout).unwrap();
    assert!(none.as_array().is_some_and(|marks| marks.is_empty()), "a Preview marks nothing: {none}");
    let wrong = Process::new(BIN).args(mark_args).args(["--approve", "0000"]).output().unwrap();
    assert!(!wrong.status.success() && String::from_utf8_lossy(&wrong.stderr).contains("Nothing was saved"), "{}", String::from_utf8_lossy(&wrong.stderr));
    let output = Process::new(BIN).args(mark_args).args(["--approve", &code]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let record = sam_storage::Workspace::open_read_only(&db_path).unwrap().load("SH").unwrap();
    assert_eq!(project_before, (record.revision, serde_json::to_string(&record.state).unwrap()), "the project is untouched");
    assert!(!temp.path().join("schedule-health").exists(), "no folder is made beside the workspace; the mark is in the workspace file");
    let marks = Process::new(BIN).args(["health", "marks", "--workspace", &db, "--project", "SH"]).output().unwrap();
    let list: Value = serde_json::from_slice(&marks.stdout).unwrap();
    assert_eq!(list[0]["status"], "counted");
    assert_eq!(list[0]["mark"]["reason"], "Supplier lead time");
}
