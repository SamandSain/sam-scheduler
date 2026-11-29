// Window Analysis on the command line and as an agent operation (r20-wa): one analysis of the reference case through
// `sam-scheduler window-analysis --out report.json` and through `call window_analysis.run` gives the identical report JSON.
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
    let mut child = Command::new(BIN).args(["call", "window_analysis.run", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(request.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), serde_json::from_slice(&out.stdout).unwrap())
}

#[test]
fn the_command_line_and_the_agent_operation_give_identical_json() {
    let temp = test_temp::TempDir::new();
    let paths = case::write_updates(temp.path());
    let db = temp.path().join("wa.db").display().to_string();
    assert!(Command::new(BIN).args(["workspace", "create", &db]).output().unwrap().status.success());
    let out = temp.path().join("report.json");
    let mut args = vec!["window-analysis".to_owned()];
    for p in &paths {
        args.extend(["--update".to_owned(), p.clone()]);
    }
    args.extend(["--out".to_owned(), out.display().to_string()]);
    let output = Command::new(BIN).args(&args).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let from_cli: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let updates: Vec<Value> = paths.iter().map(|p| json!({"source": {"kind": "file", "path": p}})).collect();
    let (code, called) = call(&json!({"workspace": db, "request": {"updates": updates}}));
    assert_eq!(code, 0, "{called}");
    assert_eq!(called["ok"], true);
    assert_eq!(called["data"], from_cli, "the agent operation returns the command line's report");
    assert_eq!(from_cli["kind"], "sam_window_analysis_v1");
    assert_eq!(from_cli["windows"].as_array().unwrap().len(), 3);
    // The command line never overwrites its output.
    assert!(!Command::new(BIN).args(&args).output().unwrap().status.success());
}

#[test]
fn the_help_names_window_analysis_and_the_operation_is_listed() {
    let help = Command::new(BIN).args(["help", "all"]).output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout).contains("window-analysis"));
    let listed = Command::new(BIN).args(["help", "--json", "window_analysis.run"]).output().unwrap();
    assert!(listed.status.success());
}
