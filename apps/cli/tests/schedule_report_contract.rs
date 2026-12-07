// Schedule Reports on the command line and as an agent operation (r24-reports): the same report through
// `sam-scheduler schedule-report variance... --out report.json` and `call schedule_report.run` gives identical JSON, and
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::baselines::BaselineSlot;
use serde_json::{Value, json};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_sam-scheduler");

fn exec(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

fn activity(s: &mut Session, id: &str, hours: u32) {
    let old = s.document().input.activities.iter().any(|a| a.id == id).then_some(id);
    exec(s, json!({"command":"upsert_activity","previous_id":old,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":hours}));
}

fn call(request: &Value) -> (i32, Value) {
    use std::io::Write;
    let mut child = Command::new(BIN).args(["call", "schedule_report.run", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(request.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), serde_json::from_slice(&out.stdout).unwrap())
}

#[test]
fn the_command_line_and_the_agent_operation_give_identical_json() {
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("sr.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut s = Session::new(new_document("INV", "Invented", "2027-05-03 08:00").unwrap()).unwrap();
    for (id, h) in [("A", 8), ("B", 16), ("C", 8)] {
        activity(&mut s, id, h);
    }
    for (a, b) in [("A", "B"), ("B", "C")] {
        exec(&mut s, json!({"command":"add_relationship","predecessor":a,"successor":b,"relationship_type":"FS","lag_hours":0}));
    }
    s.schedule().unwrap();
    // A baseline is captured from a saved project (Session::capture_baseline refuses uncommitted changes).
    s.save(&mut store).unwrap();
    let id = s.capture_baseline("UP00").unwrap();
    s.assign_baseline(BaselineSlot::Project, Some(&id)).unwrap();
    activity(&mut s, "B", 56);
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    drop(store);
    let db = db.display().to_string();

    let out = temp.path().join("report.json");
    let output = Command::new(BIN).args(["schedule-report", "variance", "--workspace", &db, "--project", "INV", "--out", &out.display().to_string()]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let from_cli: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let (code, called) = call(&json!({"workspace": db, "project": "INV", "kind": "baseline_variance"}));
    assert_eq!(code, 0, "{called}");
    assert_eq!(called["ok"], true);
    assert_eq!(called["data"], from_cli);

    let pdf = temp.path().join("report.pdf");
    let output = Command::new(BIN).args(["schedule-report", "variance", "--workspace", &db, "--project", "INV", "--paper", "A4 portrait", "--out", &pdf.display().to_string()]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
}
