// Contract tests of `sam-scheduler mcp`. Each test starts the
// real program as an MCP client does (standard input and output, one JSON-RPC message per line) and speaks the
// rule,).
//
// registry's reads and Previews plus one sam_commit that a person approves every time; a Preview then a Commit goes
// through the protocol; a Commit without its matching Preview writes nothing; no administration and no database or
// EPPM write is reachable; the admin switch (Admin Preferences, Agents) adds sam_commit_without_asking for the listed
// projects only.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_agent::{Area, Kind, registry};
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command as Process, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use test_temp::TempDir;

const TIMEOUT: Duration = Duration::from_secs(120);

/// A workspace with project AG (activities A and B, A before B) and project OT (activity X), each saved once
/// (revision 1). With `allowed`, Admin Preferences let agents commit on those projects without asking.
fn workspace(allowed: &[&str]) -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("work.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(new_document("AG", "Agent project", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, name) in [("A", "First"), ("B", "Second")] {
        session.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    session.execute(serde_json::from_value(json!({"command": "add_relationship", "predecessor": "A", "successor": "B", "relationship_type": "FS", "lag_hours": 0})).unwrap()).unwrap();
    assert_eq!(session.save(&mut store).unwrap(), 1);
    let mut other = Session::new(new_document("OT", "Other project", "2025-01-06 08:00").unwrap()).unwrap();
    other.execute(Command::UpsertActivity { previous_id: None, id: "X".into(), name: "Only".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    assert_eq!(other.save(&mut store).unwrap(), 1);
    if !allowed.is_empty() {
        let mut settings = sam_domain::admin_preferences::Settings::default();
        settings.agent_commits.projects = allowed.iter().map(|id| id.to_string()).collect();
        store.apply_admin_preferences(sam_domain::admin_preferences::Change { expected_revision: 0, settings }).unwrap();
    }
    (dir, db.display().to_string())
}

/// One MCP session with a running `sam-scheduler mcp`.
struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next: u64,
}

impl Client {
    fn start(args: &[&str]) -> Self {
        let mut child = Process::new(env!("CARGO_BIN_EXE_sam-scheduler")).arg("mcp").args(args)
.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let stdin = child.stdin.take();
        let mut client = Self { child, stdin, lines, next: 1 };
        let init = client.request("initialize", json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "sam-mcp-contract", "version": "1"},
        }));
        assert_eq!(init["result"]["serverInfo"]["name"], "sam-scheduler", "{init}");
        assert!(init["result"]["capabilities"]["tools"].is_object() && init["result"]["capabilities"]["resources"].is_object());
        assert!(init["result"]["instructions"].as_str().unwrap().len() <= 4096);
        client.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    /// Sends a request and returns its response (notifications in between are skipped).
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self.lines.recv_timeout(TIMEOUT).unwrap_or_else(|_| panic!("no answer to {method} within {TIMEOUT:?}"));
            let message: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("standard output carries only protocol messages ({e}): {line}"));
            if message["id"] == id {
                return message;
            }
        }
    }

    fn tools(&mut self) -> Vec<Value> {
        let listed = self.request("tools/list", json!({}));
        listed["result"]["tools"].as_array().unwrap_or_else(|| panic!("{listed}")).clone()
    }

    /// Calls a tool and returns its result: (isError, structuredContent).
    fn call(&mut self, tool: &str, arguments: Value) -> (bool, Value) {
        let answer = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        let result = &answer["result"];
        assert!(result.is_object(), "{tool} answers with a tool result: {answer}");
        (result["isError"] == true, result["structuredContent"].clone())
    }

    fn ok(&mut self, tool: &str, arguments: Value) -> Value {
        let (error, content) = self.call(tool, arguments);
        assert!(!error && content["ok"] == true, "{tool}: {content}");
        assert_eq!(content["schema"], "sam.agent.v1");
        content["data"].clone()
    }

    /// The machine error code of a refused tool call.
    fn refused(&mut self, tool: &str, arguments: Value) -> String {
        let (error, content) = self.call(tool, arguments);
        assert!(error && content["ok"] == false, "{tool} should have been refused: {content}");
        content["error"]["code"].as_str().unwrap().to_owned()
    }

    fn revision(&mut self, project: &str) -> i64 {
        let listed = self.ok("sam_projects_list", json!({}));
        listed["projects"].as_array().unwrap().iter().find(|row| row["id"] == project).unwrap()["revision"].as_i64().unwrap()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A property anywhere in a schema named like a password, secret, credential or token.
fn secret_field(schema: &Value) -> Option<String> {
    match schema {
        Value::Object(fields) => {
            if let Some(Value::Object(properties)) = fields.get("properties") {
                for name in properties.keys() {
                    let lower = name.to_ascii_lowercase();
                    if ["password", "secret", "credential", "token"].iter().any(|word| lower.contains(word)) {
                        return Some(name.clone());
                    }
                }
            }
            fields.values().find_map(secret_field)
        }
        Value::Array(items) => items.iter().find_map(secret_field),
        _ => None,
    }
}

fn tool_names(tools: &[Value]) -> Vec<String> {
    tools.iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_tool_list_is_the_registrys_reads_and_previews_plus_one_commit_a_person_approves() {
    let (_dir, db) = workspace(&[]);
    let mut client = Client::start(&["--workspace", &db]);
    let tools = client.tools();
    let names = tool_names(&tools);
    let mut expected: Vec<String> = registry().operations().iter()
.filter(|op| op.offered() && matches!(op.kind, Kind::Read | Kind::Preview))
.map(|op| format!("sam_{}", op.name.replace('.', "_")))
.collect();
    expected.push("sam_commit".into());
    assert_eq!(names, expected, "one tool per read and Preview, in registry order, then sam_commit");
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "tool names are unique");
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        assert!(name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'), "{name} is a portable tool name");
        if name == "sam_commit" {
            assert_eq!(tool["_meta"]["anthropic/requiresUserInteraction"], true, "a person approves every Commit");
            assert_eq!(tool["annotations"]["readOnlyHint"], false);
            assert_eq!(tool["annotations"]["destructiveHint"], true);
            assert_eq!(tool["inputSchema"], registry().get("commit").unwrap().input_schema);
            continue;
        }
        let op = registry().get(tool["title"].as_str().unwrap()).unwrap_or_else(|| panic!("{name} names its operation"));
        assert_eq!(tool["inputSchema"], op.input_schema, "{name} carries its operation's schema");
        assert_eq!(tool["annotations"]["readOnlyHint"], true, "{name}: reads and Previews write nothing");
        assert!(tool.get("_meta").is_none_or(|meta| meta.get("anthropic/requiresUserInteraction").is_none()));
    }
    assert!(!names.iter().any(|name| name.ends_with("_commit") && name != "sam_commit"), "NAME.commit is reached only through sam_commit");
    assert!(!names.contains(&"sam_commit_without_asking".to_owned()), "off by default: every Commit asks a person");
}

#[test]
fn a_preview_then_its_commit_saves_through_the_protocol() {
    let (_dir, db) = workspace(&[]);
    let mut client = Client::start(&["--workspace", &db]);
    let preview = client.ok("sam_activities_update_preview", json!({"project": "AG", "expected_revision": 1, "activity_id": "B", "duration_hours": 16}));
    assert!(preview["line_count"].as_u64().unwrap() >= 1);
    assert_eq!(client.revision("AG"), 1, "a Preview writes nothing");
    // The server remembers its Previews, so the Commit sends just the fingerprint and the exact lines.
    let saved = client.ok("sam_commit", json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]}));
    assert_eq!(saved["result"]["saved_revision"], 2);
    assert_eq!(client.revision("AG"), 2);
    let read = client.ok("sam_activities_list", json!({"project": "AG", "ids": ["B"]}));
    assert_eq!(read["activities"][0]["duration_hours"], 16);
    // The same Commit again is refused: the project moved on.
    let again = client.refused("sam_commit", json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"],
        "request": {"project": "AG", "expected_revision": 1, "activity_id": "B", "duration_hours": 16}, "op": "activities.update"}));
    assert_eq!(again, "revision_conflict");
}

#[test]
fn a_commit_without_its_matching_preview_writes_nothing() {
    let (_dir, db) = workspace(&[]);
    let mut client = Client::start(&["--workspace", &db]);
    let request = json!({"project": "AG", "expected_revision": 1, "activity_id": "B", "duration_hours": 24});
    // No Preview at all: an unknown fingerprint and no request.
    assert_eq!(client.refused("sam_commit", json!({"fingerprint": "0".repeat(64), "lines": []})), "invalid_request");
    let preview = client.ok("sam_activities_update_preview", request.clone());
    // A made-up fingerprint for the same request.
    let wrong = json!({"op": "activities.update", "request": request, "fingerprint": "0".repeat(64), "lines": preview["lines"]});
    assert_eq!(client.refused("sam_commit", wrong), "preview_mismatch");
    // The Preview's fingerprint with lines other than the ones it showed.
    let mut lines = preview["lines"].clone();
    lines[0]["after"] = json!("999");
    assert_eq!(client.refused("sam_commit", json!({"fingerprint": preview["fingerprint"], "lines": lines})), "preview_mismatch");
    // The Preview's fingerprint for another request.
    let other = json!({"op": "activities.update", "fingerprint": preview["fingerprint"], "lines": preview["lines"],
        "request": {"project": "AG", "expected_revision": 1, "activity_id": "B", "duration_hours": 32}});
    assert_eq!(client.refused("sam_commit", other), "preview_mismatch");
    assert_eq!(client.revision("AG"), 1, "nothing was written");
    let read = client.ok("sam_activities_list", json!({"project": "AG", "ids": ["B"]}));
    assert_eq!(read["activities"][0]["duration_hours"], 8);
}

#[test]
fn administration_is_absent() {
    let (_dir, db) = workspace(&[]);
    let mut client = Client::start(&["--workspace", &db]);
    let tools = client.tools();
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        for word in ["admin", "account", "password", "security_profile", "sign_in", "ldap", "consent"] {
            assert!(!name.contains(word), "{name}: no administration or sign-in tool");
        }
        assert_eq!(secret_field(&tool["inputSchema"]), None, "{name}: no field may hold a secret");
        if let Some(op) = tool["title"].as_str().and_then(|title| registry().get(title)) {
            assert_ne!(op.area, Area::Administration, "{name}");
        }
    }
    let answer = client.request("tools/call", json!({"name": "sam_admin_preferences_preview", "arguments": {}}));
    assert!(answer["error"].is_object(), "an administration tool does not exist: {answer}");
    assert_eq!(answer["error"]["data"]["code"], "unknown_operation");
    // Through the generic Commit either.
    let code = client.refused("sam_commit", json!({"op": "admin_preferences", "fingerprint": "0".repeat(64), "lines": []}));
    assert_eq!(code, "unknown_operation");
    assert_eq!(client.refused("sam_projects_list", json!({"password": "x"})), "invalid_request", "no password in any argument");
}

#[test]
fn no_compat_database_or_eppm_write_is_reachable() {
    let (_dir, db) = workspace(&[]);
    let mut client = Client::start(&["--workspace", &db]);
    let tools = client.tools();
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        let Some(op) = tool["title"].as_str().and_then(|title| registry().get(title)) else { continue };
        if matches!(op.area, Area::CompatDatabase | Area::Eppm) {
            assert_eq!(op.kind, Kind::Read, "{name}: the enterprise database and EPPM are read-only for agents");
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
        }
    }
    for op in registry().operations() {
        if matches!(op.area, Area::CompatDatabase | Area::Eppm) {
            assert_eq!(op.kind, Kind::Read, "{}", op.name);
        }
    }
    for op in ["enterprise_db.write", "compat_database.write", "eppm.status", "eppm.write"] {
        let code = client.refused("sam_commit", json!({"op": op, "fingerprint": "0".repeat(64), "lines": []}));
        assert_eq!(code, "unknown_operation", "{op}");
    }
}

#[test]
fn the_admin_switch_lets_agents_commit_without_asking_on_listed_projects_only() {
    let (_dir, db) = workspace(&["AG"]);
    let mut client = Client::start(&["--workspace", &db]);
    let tools = client.tools();
    let unattended = tools.iter().find(|tool| tool["name"] == "sam_commit_without_asking").expect("listed while a project is allowed");
    assert!(unattended.get("_meta").is_none_or(|meta| meta.get("anthropic/requiresUserInteraction").is_none()));
    assert_eq!(unattended["annotations"]["destructiveHint"], true);
    let asks = tools.iter().find(|tool| tool["name"] == "sam_commit").expect("sam_commit stays");
    assert_eq!(asks["_meta"]["anthropic/requiresUserInteraction"], true);
    // On an allowed project the Commit needs no person, and every check still applies.
    let preview = client.ok("sam_activities_update_preview", json!({"project": "AG", "expected_revision": 1, "activity_id": "A", "duration_hours": 16}));
    let mut lines = preview["lines"].clone();
    lines[0]["after"] = json!("999");
    assert_eq!(client.refused("sam_commit_without_asking", json!({"fingerprint": preview["fingerprint"], "lines": lines})), "preview_mismatch");
    let saved = client.ok("sam_commit_without_asking", json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]}));
    assert_eq!(saved["result"]["saved_revision"], 2);
    // On any other project it is refused, and sam_commit (a person approves) still works there.
    let other = client.ok("sam_activities_update_preview", json!({"project": "OT", "expected_revision": 1, "activity_id": "X", "duration_hours": 16}));
    let body = json!({"fingerprint": other["fingerprint"], "lines": other["lines"]});
    assert_eq!(client.refused("sam_commit_without_asking", body.clone()), "not_allowed");
    assert_eq!(client.revision("OT"), 1, "nothing was written");
    client.ok("sam_commit", body);
    assert_eq!(client.revision("OT"), 2);
}

#[test]
fn the_reach_is_fixed_at_start_and_read_only_lists_no_commit() {
    let (_dir, db) = workspace(&["AG"]);
    let mut client = Client::start(&["--workspace", &db, "--read-only"]);
    let names = tool_names(&client.tools());
    assert!(!names.iter().any(|name| name.starts_with("sam_commit")), "a read-only agent gets no Commit tool: {names:?}");
    let preview = client.ok("sam_activities_update_preview", json!({"project": "AG", "expected_revision": 1, "activity_id": "B", "duration_hours": 16}));
    assert_eq!(client.refused("sam_commit", json!({"fingerprint": preview["fingerprint"], "lines": preview["lines"]})), "read_only");
    let elsewhere = _dir.path().join("elsewhere.db").display().to_string();
    assert_eq!(client.refused("sam_projects_list", json!({"workspace": elsewhere})), "not_allowed", "tool arguments cannot reach other files");
    drop(client);
    // Without a workspace or server the server does not start; standard output stays empty.
    let out = Process::new(env!("CARGO_BIN_EXE_sam-scheduler")).arg("mcp").stdin(Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--workspace"));
    let missing = _dir.path().join("no-such-folder").display().to_string();
    let out = Process::new(env!("CARGO_BIN_EXE_sam-scheduler")).args(["mcp", "--workspace", &db, "--in-dir", &missing]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "a named folder must exist");
    assert!(out.stdout.is_empty());
}

#[test]
fn projects_and_activities_are_readable_resources() {
    let (_dir, db) = workspace(&[]);
    let mut client = Client::start(&["--workspace", &db]);
    let listed = client.request("resources/list", json!({}));
    let uris: Vec<&str> = listed["result"]["resources"].as_array().unwrap().iter().map(|r| r["uri"].as_str().unwrap()).collect();
    assert_eq!(uris, ["sam://registry", "sam://local/projects"]);
    let templates = client.request("resources/templates/list", json!({}));
    assert_eq!(templates["result"]["resourceTemplates"].as_array().unwrap().len(), 2);
    let read = |client: &mut Client, uri: &str| -> Value {
        let answer = client.request("resources/read", json!({"uri": uri}));
        let text = answer["result"]["contents"][0]["text"].as_str().unwrap_or_else(|| panic!("{uri}: {answer}"));
        serde_json::from_str(text).unwrap()
    };
    let projects = read(&mut client, "sam://local/projects");
    assert_eq!(projects["count"], 2);
    assert_eq!(projects["projects"][0]["uri"], "sam://local/projects/AG");
    let project = read(&mut client, "sam://local/projects/AG");
    assert_eq!(project["project"]["revision"], 1);
    assert_eq!(project["activities"], "sam://local/projects/AG/activities");
    let page = read(&mut client, "sam://local/projects/AG/activities?limit=1");
    assert_eq!(page["activities"].as_array().unwrap().len(), 1);
    let registry_resource = read(&mut client, "sam://registry");
    assert_eq!(registry_resource["schema"], "sam.agent.v1");
    let missing = client.request("resources/read", json!({"uri": "sam://local/projects/NOPE"}));
    assert_eq!(missing["error"]["data"]["code"], "project_not_found", "{missing}");
    let unknown = client.request("resources/read", json!({"uri": "sam://elsewhere/projects"}));
    assert_eq!(unknown["error"]["data"]["code"], "not_found", "{unknown}");
}

#[test]
fn unreadable_input_gets_a_json_rpc_error_and_the_next_request_is_still_answered() {
    let (_dir, db) = workspace(&[]);
    let mut client = Client::start(&["--workspace", &db]);
    // Not JSON, then cut off, then JSON that is no message: each is answered, with id null.
    for (line, code) in [("this is not json", -32700), ("{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/li", -32700), ("[1,2]", -32600)] {
        let stdin = client.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        let reply: Value = serde_json::from_str(&client.lines.recv_timeout(TIMEOUT).expect("an unreadable line must be answered")).unwrap();
        assert_eq!(reply["error"]["code"], code, "{reply}");
        assert!(reply["id"].is_null(), "{reply}");
    }
    // Invalid UTF-8 and a line over the limit are answered too.
    let stdin = client.stdin.as_mut().unwrap();
    stdin.write_all(&[0xff, 0xfe, b'\n']).unwrap();
    let mut long = vec![b'x'; 13 * 1024 * 1024];
    long.push(b'\n');
    stdin.write_all(&long).unwrap();
    stdin.flush().unwrap();
    for code in [-32700, -32600] {
        let reply: Value = serde_json::from_str(&client.lines.recv_timeout(TIMEOUT).expect("answered")).unwrap();
        assert_eq!(reply["error"]["code"], code, "{reply}");
    }
    assert!(!client.tools().is_empty(), "the server still answers a good request");
}
