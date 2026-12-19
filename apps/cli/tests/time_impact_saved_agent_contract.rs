// Saving and deleting a Time Impact Analysis as an agent (r30): `time_impact.save.preview` calculates the analysis and
// lists what it keeps, writing nothing; `time_impact.save.commit` writes exactly the record `sam-scheduler time-impact
// --save` writes (the same request, result and notes); a save of an existing name says it replaces it; a fragment that
// cannot be calculated saves nothing; `time_impact.delete` lists the analysis and removes it, and an analysis changed after
// the Preview is not deleted. Reference case: test-support/window_analysis_case.rs, first update. Written by the
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use serde_json::{Value, json};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_sam-scheduler");

fn call(op: &str, request: &Value) -> (i32, Value) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(BIN).args(["call", op, "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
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

/// The saved analysis (a record of the workspace) without the moment it was saved, so two saves of the same analysis
/// compare equal; none when there is no such analysis.
fn saved_body(db: &str, name: &str) -> Option<Value> {
    let row = sam_storage::Workspace::open_read_only(std::path::Path::new(db)).unwrap().record_read("", "time-impact", name).unwrap()?;
    let mut v: Value = serde_json::from_str(&row.body).unwrap();
    v.as_object_mut().unwrap().remove("saved_at");
    Some(v)
}

fn commit(op: &str, request: &Value, preview: &Value) -> (i32, Value) {
    call(op, &json!({"request": request, "fingerprint": preview["data"]["fingerprint"], "lines": preview["data"]["lines"]}))
}

#[test]
fn an_agent_saves_and_deletes_exactly_what_the_command_line_does() {
    let temp = test_temp::TempDir::new();
    let update = case::write_updates(temp.path()).remove(0);
    let db = temp.path().join("ti.db").display().to_string();
    assert!(Command::new(BIN).args(["workspace", "create", &db]).output().unwrap().status.success());

    // The command line keeps one under "By the command line".
    let fragment_file = temp.path().join("fragment.json");
    std::fs::write(&fragment_file, fragment().to_string()).unwrap();
    let cli = Command::new(BIN)
.args(["time-impact", "--update", &update, "--event", "Revised scope (RFI 1)", "--notice", "2027-01-06", "--fragment", &fragment_file.display().to_string(),
            "--workspace", &db, "--save", "By the command line", "--note", "Owner letter 12."])
.output()
.unwrap();
    assert!(cli.status.success(), "{}", String::from_utf8_lossy(&cli.stderr));

    // The agent's Preview writes nothing and lists the analysis it keeps.
    let analysis = json!({"update": {"kind": "file", "path": update}, "event": "Revised scope (RFI 1)", "notice_date": "2027-01-06", "fragment": fragment()});
    let save = json!({"workspace": db, "name": "By the agent", "request": analysis, "notes": ["Owner letter 12."]});
    let (code, preview) = call("time_impact.save.preview", &save);
    assert_eq!(code, 0, "{preview}");
    assert!(saved_body(&db, "By the agent").is_none(), "a Preview writes nothing");
    let lines = preview["data"]["lines"].as_array().unwrap();
    assert!(lines.iter().any(|l| l["field"] == "Saved analysis" && l["before"] == "(none)"), "{preview}");
    assert!(lines.iter().any(|l| l["field"] == "Note" && l["after"] == "Owner letter 12."), "{preview}");

    // The Commit writes the same analysis the command line saved (request, result, notes).
    let (code, done) = commit("time_impact.save.commit", &save, &preview);
    assert_eq!(code, 0, "{done}");
    let (mut by_agent, mut by_cli) = (saved_body(&db, "By the agent").unwrap(), saved_body(&db, "By the command line").unwrap());
    by_agent.as_object_mut().unwrap().remove("name");
    by_cli.as_object_mut().unwrap().remove("name");
    by_agent["request"].as_object_mut().unwrap().remove("name");
    by_cli["request"].as_object_mut().unwrap().remove("name");
    assert_eq!(by_agent, by_cli, "the agent keeps what the command line keeps");
    let (code, listed) = call("time_impact.list_saved", &json!({"workspace": db}));
    assert_eq!(code, 0, "{listed}");
    assert_eq!(listed["data"].as_array().unwrap().len(), 2);

    // Saving the same name again says it replaces the saved one.
    let (code, again) = call("time_impact.save.preview", &save);
    assert_eq!(code, 0, "{again}");
    assert!(again["data"]["lines"].as_array().unwrap().iter().any(|l| l["field"] == "Saved analysis" && l["before"] != "(none)"), "{again}");

    // A fragment that cannot be calculated is refused and saves nothing.
    let bad = json!({"workspace": db, "name": "Refused", "request": {"update": {"kind": "file", "path": update}, "event": "E", "notice_date": "2027-01-06",
        "fragment": {"activities": [{"id": "P1", "name": "Again", "duration_days": 1}], "ties": []}}});
    let (code, refused) = call("time_impact.save.preview", &bad);
    assert_ne!(code, 0, "{refused}");
    assert!(saved_body(&db, "Refused").is_none());
    assert!(!temp.path().join("time-impact").exists(), "no folder is made beside the workspace");

    // Delete: the Preview lists it, an analysis changed after the Preview is not deleted, a fresh Preview's Commit deletes it.
    let delete = json!({"workspace": db, "name": "By the agent"});
    let (code, preview) = call("time_impact.delete.preview", &delete);
    assert_eq!(code, 0, "{preview}");
    assert!(preview["data"]["lines"].as_array().unwrap().iter().any(|l| l["after"] == "(deleted)"), "{preview}");
    assert!(saved_body(&db, "By the agent").is_some(), "a Preview deletes nothing");
    let resave = json!({"workspace": db, "name": "By the agent", "request": analysis, "notes": ["A different note."]});
    let (code, _) = commit("time_impact.save.commit", &resave, &call("time_impact.save.preview", &resave).1);
    assert_eq!(code, 0, "saved again with another note, so the analysis changed after the delete Preview");
    let (code, stale) = commit("time_impact.delete.commit", &delete, &preview);
    assert_ne!(code, 0, "{stale}");
    assert!(saved_body(&db, "By the agent").is_some(), "a stale Preview deletes nothing");
    let (code, preview) = call("time_impact.delete.preview", &delete);
    assert_eq!(code, 0, "{preview}");
    let (code, done) = commit("time_impact.delete.commit", &delete, &preview);
    assert_eq!(code, 0, "{done}");
    assert!(saved_body(&db, "By the agent").is_none());
    assert!(saved_body(&db, "By the command line").is_some(), "only the named analysis is deleted");
    let (code, missing) = call("time_impact.delete.preview", &delete);
    assert_ne!(code, 0, "{missing}");
}
