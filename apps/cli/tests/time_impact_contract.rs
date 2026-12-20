// Time Impact Analysis on the command line and as an agent operation (r24-tia): one analysis of the reference case
// (test-support/window_analysis_case.rs, first update) through `sam-scheduler time-impact --out report.json` and through
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use serde_json::{Value, json};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_sam-scheduler");

fn call(request: &Value) -> (i32, Value) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(BIN).args(["call", "time_impact.run", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(request.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), serde_json::from_slice(&out.stdout).unwrap())
}

fn fragment() -> Value {
    json!({
        "activities": [{"id": "G1", "name": "Extra work", "duration_days": 3}],
        "ties": [{"predecessor": "Q1", "successor": "G1"}, {"predecessor": "G1", "successor": "F"}]
    })
}

#[test]
fn the_command_line_and_the_agent_operation_give_identical_json() {
    let temp = test_temp::TempDir::new();
    let update = case::write_updates(temp.path()).remove(0);
    let db = temp.path().join("ti.db").display().to_string();
    assert!(Command::new(BIN).args(["workspace", "create", &db]).output().unwrap().status.success());
    let fragment_file = temp.path().join("fragment.json");
    std::fs::write(&fragment_file, fragment().to_string()).unwrap();
    let out = temp.path().join("report.json");
    let args = ["time-impact", "--update", &update, "--event", "Revised scope (RFI 1)", "--notice", "2027-01-06", "--fragment", &fragment_file.display().to_string(), "--out", &out.display().to_string()];
    let output = Command::new(BIN).args(args).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let from_cli: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let (code, called) = call(&json!({"workspace": db, "request": {
        "update": {"kind": "file", "path": update},
        "event": "Revised scope (RFI 1)", "notice_date": "2027-01-06", "fragment": fragment()}}));
    assert_eq!(code, 0, "{called}");
    assert_eq!(called["ok"], true);
    assert_eq!(called["data"], from_cli, "the agent operation returns the command line's report");
    assert_eq!(from_cli["kind"], "sam_time_impact_v1");
    assert_eq!(from_cli["delay"]["minutes"], 960);
    // The command line never overwrites its output, and a refused fragment writes nothing.
    assert!(!Command::new(BIN).args(args).output().unwrap().status.success());
    let bad = temp.path().join("bad.json");
    std::fs::write(&fragment_file, json!({"activities": [{"id": "P1", "name": "Again", "duration_days": 1}], "ties": []}).to_string()).unwrap();
    let refused = Command::new(BIN)
.args(["time-impact", "--update", &update, "--event", "E", "--notice", "2027-01-06", "--fragment", &fragment_file.display().to_string(), "--out", &bad.display().to_string()])
.output()
.unwrap();
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("already an activity"));
    assert!(!bad.exists());
}

#[test]
fn the_help_names_time_impact_and_the_operation_is_listed() {
    let help = Command::new(BIN).args(["help", "all"]).output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout).contains("time-impact"));
    assert!(Command::new(BIN).args(["help", "--json", "time_impact.run"]).output().unwrap().status.success());
}

#[test]
fn a_fragment_tied_only_to_finished_work_is_warned_about() {
    let temp = test_temp::TempDir::new();
    // The third update has P1 complete.
    let update = case::write_updates(temp.path()).remove(2);
    let db = temp.path().join("ti.db").display().to_string();
    assert!(Command::new(BIN).args(["workspace", "create", &db]).output().unwrap().status.success());
    let request = |fragment: Value| json!({"workspace": db, "request": {
        "update": {"kind": "file", "path": update}, "event": "Extra", "notice_date": "2027-02-01", "fragment": fragment}});
    let (code, called) = call(&request(json!({"activities": [{"id": "G1", "name": "Extra", "duration_days": 2}], "ties": [{"predecessor": "P1", "successor": "G1"}]})));
    assert_eq!(code, 0, "{called}");
    let notes = called["data"]["notes"].to_string();
    assert!(notes.contains("already finished") && notes.contains("cannot move the finish"), "{notes}");
    // Tied to work that is not finished: no such warning.
    let (_, called) = call(&request(json!({"activities": [{"id": "G1", "name": "Extra", "duration_days": 2}], "ties": [{"predecessor": "Q1", "successor": "G1"}]})));
    assert!(!called["data"]["notes"].to_string().contains("already finished"), "{called}");
}

#[test]
fn a_very_large_fragment_is_refused_up_front_with_the_limit_in_words() {
    let temp = test_temp::TempDir::new();
    let update = case::write_updates(temp.path()).remove(0);
    let db = temp.path().join("ti.db").display().to_string();
    assert!(Command::new(BIN).args(["workspace", "create", &db]).output().unwrap().status.success());
    let activities: Vec<Value> = (0..501).map(|n| json!({"id": format!("Z{n}"), "name": "Bulk", "duration_days": 1})).collect();
    let started = std::time::Instant::now();
    let (_, called) = call(&json!({"workspace": db, "request": {
        "update": {"kind": "file", "path": update}, "event": "Big", "notice_date": "2027-01-06",
        "fragment": {"activities": activities, "ties": []}}}));
    assert!(started.elapsed() < std::time::Duration::from_secs(30), "refused without calculating");
    assert!(called.to_string().contains("at most 500 new activities"), "{called}");
    assert!(called["data"]["delay"].is_null(), "no figures for a refused fragment: {called}");
    let help = Command::new(BIN).args(["help", "--json", "time_impact.run"]).output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout).contains("at most 500 new activities"), "the tool description states the limit");
}
