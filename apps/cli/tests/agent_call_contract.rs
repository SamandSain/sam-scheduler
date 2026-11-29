// The agent forms of the command line: `call OP REQUEST.json|-` takes one JSON request (a file or
// standard input) and prints exactly one JSON object on standard output, with the exit code of the error's class;
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&Value>) -> (i32, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sam-scheduler")).args(args)
.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    {
        let mut input = child.stdin.take().unwrap();
        if let Some(request) = stdin {
            input.write_all(request.to_string().as_bytes()).unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?} printed one JSON object ({e}): {text}"));
    (out.status.code().unwrap(), value)
}

fn workspace(dir: &std::path::Path) -> String {
    let db = dir.join("agent.db").display().to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_sam-scheduler")).args(["workspace", "create", &db]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    db
}

#[test]
fn help_json_lists_the_registry() {
    let (code, help) = run(&["help", "--json"], None);
    assert_eq!(code, 0);
    assert_eq!(help["schema"], "sam.agent.v1");
    let operations = help["operations"].as_array().unwrap();
    assert!(operations.iter().any(|op| op["name"] == "schedule.preview" && op["kind"] == "preview"));
    assert!(operations.iter().any(|op| op["name"] == "schedule.commit" && op["kind"] == "commit" && op["effect"] == "project"));
    let (code, one) = run(&["help", "--json", "projects.list"], None);
    assert_eq!(code, 0);
    assert_eq!(one["name"], "projects.list");
    let (code, unknown) = run(&["help", "--json", "workspace.apply"], None);
    assert_eq!(code, 2);
    assert_eq!(unknown["error"]["code"], "unknown_operation");
}

#[test]
fn call_reads_stdin_or_a_file_and_exits_with_the_error_class() {
    let temp = test_temp::TempDir::new();
    let db = workspace(temp.path());
    let (code, listed) = run(&["call", "projects.list", "-"], Some(&json!({"workspace": db})));
    assert_eq!(code, 0, "{listed}");
    assert_eq!(listed["ok"], true);
    assert_eq!(listed["data"]["count"], 0);
    let file = temp.path().join("request.json");
    std::fs::write(&file, json!({"workspace": db}).to_string()).unwrap();
    let (code, from_file) = run(&["call", "workspace.open", file.to_str().unwrap()], None);
    assert_eq!(code, 0, "{from_file}");
    let (code, missing) = run(&["call", "activities.list", "-"], Some(&json!({"workspace": db, "project": "NOPE"})));
    assert_eq!((code, missing["error"]["code"].as_str()), (3, Some("project_not_found")));
    let (code, secret) = run(&["call", "projects.list", "-"], Some(&json!({"workspace": db, "password": "x"})));
    assert_eq!((code, secret["error"]["code"].as_str()), (2, Some("invalid_request")));
    let (code, unknown) = run(&["call", "workspace.apply", "-"], Some(&json!({})));
    assert_eq!((code, unknown["error"]["code"].as_str()), (2, Some("unknown_operation")));
    let (code, bad) = run(&["call", "projects.list", "-"], None);
    assert_eq!((code, bad["ok"].as_bool()), (2, Some(false)), "an empty request is not JSON");
}

#[test]
fn options_restrict_the_reach_and_read_only_refuses_every_commit() {
    let temp = test_temp::TempDir::new();
    let db = workspace(temp.path());
    let other = temp.path().join("other.db").display().to_string();
    let (code, outside) = run(&["call", "projects.list", "-", "--workspace", &db], Some(&json!({"workspace": other})));
    assert_eq!((code, outside["error"]["code"].as_str()), (5, Some("not_allowed")));
    let (code, default) = run(&["call", "projects.list", "-", "--workspace", &db], Some(&json!({})));
    assert_eq!(code, 0, "{default}");
    let commit = json!({"op": "schedule", "fingerprint": "0", "lines": [],
        "request": {"workspace": db, "project": "P", "expected_revision": 1}});
    let (code, refused) = run(&["call", "commit", "-", "--read-only"], Some(&commit));
    assert_eq!((code, refused["error"]["code"].as_str()), (5, Some("read_only")));
    let (code, scratch_only) = run(&["call", "projects.list", "-", "--scratch-dir", temp.path().to_str().unwrap()], Some(&json!({"workspace": db})));
    assert_eq!(code, 0, "{scratch_only}");
    let (code, host_only) = run(&["call", "projects.list", "-", "--host", "refsql"], Some(&json!({"workspace": db})));
    assert_eq!((code, host_only["error"]["code"].as_str()), (5, Some("not_allowed")));
    let (code, unknown) = run(&["call", "projects.list", "-", "--everything"], Some(&json!({})));
    assert_eq!((code, unknown["error"]["code"].as_str()), (2, Some("invalid_request")));
}
