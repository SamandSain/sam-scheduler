//! `sam-scheduler mcp`: SAM Scheduler as an MCP server over
//! standard input and output, so AI agents can operate SAM.
//!
//!   sam-scheduler mcp [--workspace PATH]... [--server ORIGIN]... [--out-dir PATH]... [--in-dir PATH]... [--host HOST]...
//!                     [--scratch-dir PATH] [--read-only]
//!
//! Everything comes from the one operation registry (crates/agent), which `sam-scheduler call` reads too:
//! - one tool per read and per Preview operation, with the operation's JSON Schema (`sam_` and the operation name with
//!   its dots as underscores, for example `sam_activities_list`, `sam_schedule_preview`); both are read-only, because a
//!   Preview writes nothing;
//! - one `sam_commit` (the registry's generic `commit`: the Preview's fingerprint and exact lines), marked
//!   `_meta["anthropic/requiresUserInteraction"]` so a person approves every Commit;
//! - `sam_commit_without_asking`, listed only while Admin Preferences (Options, Agents) name projects agents may commit
//!   on without asking, and refused on every other project;
//! - resources: the registry, each target's projects, one project, and a project's activities a page at a time.
//!
use rmcp::ServiceExt;
use sam_agent::{Scope, mcp::SamMcp};
use serde_json::{Value, json};
use std::path::PathBuf;

pub const HELP: &str = "  sam-scheduler mcp [--workspace PATH]... [--server ORIGIN]... [--out-dir PATH]... [--in-dir PATH]... [--host HOST]... [--scratch-dir PATH] [--read-only]\nThe MCP server for AI agents, over standard input and output. Name at least one\nworkspace or server: the agent reaches only those. Exports go only into --out-dir folders, imports read only from\n--in-dir folders, databases only on --host hosts, and --read-only allows no commit. Its tools are every read and every\npreview in help --json, plus sam_commit, which a person approves every time. the project documentation has a worked example.\nThe shared server is reached with the saved sign-in (sam-scheduler login ORIGIN).";

/// The registered reach from the start-up options; at least one workspace or server.
pub fn scope(args: &[&str]) -> Result<Scope, String> {
    let mut scope = Scope::default();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = |name: &str| words.next().copied().ok_or_else(|| format!("{name} needs a value.\n{HELP}"));
        match *word {
            "--workspace" => scope.workspaces.push(PathBuf::from(value("--workspace")?)),
            "--server" => scope.servers.push(value("--server")?.to_owned()),
            "--out-dir" => scope.out_dirs.push(PathBuf::from(value("--out-dir")?)),
            // The same reach options `call` takes: folders an import may read, database hosts, and a
            // scratch folder.
            "--in-dir" => scope.in_dirs.push(PathBuf::from(value("--in-dir")?)),
            "--host" => scope.hosts.push(value("--host")?.to_owned()),
            "--scratch-dir" => scope.scratch = Some(PathBuf::from(value("--scratch-dir")?)),
            "--read-only" => scope.read_only = true,
            other => return Err(format!("Unknown option {other}.\n{HELP}")),
        }
    }
    if scope.workspaces.is_empty() && scope.servers.is_empty() {
        return Err(format!("Name at least one --workspace or --server: an agent reaches only what it is given.\n{HELP}"));
    }
    if let Some(missing) = scope.workspaces.iter().find(|path| !path.is_file()) {
        return Err(format!("No SAM workspace at {}.", missing.display()));
    }
    if let Some(missing) = scope.out_dirs.iter().find(|dir| !dir.is_dir()) {
        return Err(format!("The export folder {} does not exist.", missing.display()));
    }
    if let Some(missing) = scope.in_dirs.iter().chain(&scope.scratch).find(|dir| !dir.is_dir()) {
        return Err(format!("The folder {} does not exist.", missing.display()));
    }
    Ok(scope)
}

/// The longest request line the server reads (12 MiB). A longer line is refused with an invalid-request reply.
pub const MAX_LINE_BYTES: usize = 12 * 1024 * 1024;

/// What the guard in front of the protocol library decides about one input line.
#[derive(Debug, PartialEq)]
pub enum Guarded {
    /// A well-formed JSON-RPC message: handed on to the protocol library.
    Pass,
    /// Nothing to do (an empty line).
    Skip,
    /// Answer the client with this one-line JSON-RPC error reply and read on.
    Reply(String),
}

fn error_reply(id: Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

/// The reply to a line longer than [`MAX_LINE_BYTES`].
pub fn too_long_reply() -> String {
    error_reply(Value::Null, -32600, &format!("Invalid request: the line is longer than {} MiB, so it was not read. Send a shorter request; nothing was done.", MAX_LINE_BYTES / 1024 / 1024))
}

/// JSON-RPC 2.0 at the door: a line that is not UTF-8, not JSON, cut off or nested too deeply gets a parse error
/// (-32700, id null); JSON that is not a request, a notification or a response gets an invalid-request error (-32600).
/// Everything else goes to the protocol library unchanged.
pub fn guard_line(bytes: &[u8]) -> Guarded {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.trim(),
        Err(_) => return Guarded::Reply(error_reply(Value::Null, -32700, "Parse error: the line is not valid UTF-8 text. Send one JSON message per line.")),
    };
    if text.is_empty() {
        return Guarded::Skip;
    }
    // serde_json stops at 128 levels of nesting with an error, so a deeply nested line cannot overflow the stack.
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(e) => return Guarded::Reply(error_reply(Value::Null, -32700, &format!("Parse error: the line is not complete JSON ({e}). Send one whole JSON message per line."))),
    };
    let Some(object) = value.as_object() else {
        return Guarded::Reply(error_reply(Value::Null, -32600, "Invalid request: a JSON-RPC message is one JSON object per line (batches are not supported)."));
    };
    let id = match object.get("id") {
        Some(id) if id.is_string() || id.is_number() => id.clone(),
        _ => Value::Null,
    };
    let is_call = object.get("method").map_or(false, |m| m.is_string());
    let is_answer = object.contains_key("result") || object.contains_key("error");
    if !is_call && !is_answer {
        return Guarded::Reply(error_reply(id, -32600, "Invalid request: a JSON-RPC message needs a \"method\" text."));
    }
    // The protocol library answers these with a bare "Invalid request" and no id; say what is wrong, with the id.
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Guarded::Reply(error_reply(id, -32600, "Invalid request: \"jsonrpc\" must be the text \"2.0\". Nothing was done."));
    }
    if object.get("id").is_some_and(|id| !(id.is_string() || id.is_number())) {
        return Guarded::Reply(error_reply(Value::Null, -32600, "Invalid request: \"id\" must be a text or a number (a message with no reply wanted has no \"id\" at all). Nothing was done."));
    }
    if is_call && object.get("method").and_then(Value::as_str) == Some("tools/call") && object.contains_key("id") {
        let params = object.get("params").and_then(Value::as_object);
        let named = params.is_some_and(|p| p.get("name").is_some_and(Value::is_string));
        let arguments_ok = params.is_some_and(|p| p.get("arguments").map_or(true, Value::is_object));
        if !named || !arguments_ok {
            return Guarded::Reply(error_reply(id, -32602, "Invalid params: tools/call needs \"params\" holding the tool's \"name\" (text) and, if it takes any, its \"arguments\" as an object. Nothing was done."));
        }
    }
    Guarded::Pass
}

/// One line read from standard input.
enum Line {
    Text(Vec<u8>),
    TooLong,
}

/// Reads up to the next newline, keeping at most `limit` bytes (the rest of a longer line is read and dropped, so the
/// line after it is not lost). `None` at the end of input.
async fn read_line<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R, limit: usize) -> std::io::Result<Option<Line>> {
    use tokio::io::AsyncBufReadExt;
    let mut kept: Vec<u8> = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let buffer = reader.fill_buf().await?;
        if buffer.is_empty() {
            return Ok(match (any, too_long) {
                (false, _) => None,
                (true, true) => Some(Line::TooLong),
                (true, false) => Some(Line::Text(kept)),
            });
        }
        any = true;
        let newline = buffer.iter().position(|b| *b == b'\n');
        let part = &buffer[..newline.unwrap_or(buffer.len())];
        if !too_long {
            if kept.len() + part.len() > limit {
                too_long = true;
                kept = Vec::new();
            } else {
                kept.extend_from_slice(part);
            }
        }
        let used = part.len() + usize::from(newline.is_some());
        reader.consume(used);
        if newline.is_some() {
            return Ok(Some(if too_long { Line::TooLong } else { Line::Text(kept) }));
        }
    }
}

/// Writes one whole line to standard output (one lock for the whole line, so replies never interleave).
fn write_stdout_line(line: &[u8]) {
    use std::io::Write;
    let out = std::io::stdout();
    let mut out = out.lock();
    let _ = out.write_all(line);
    if !line.ends_with(b"\n") {
        let _ = out.write_all(b"\n");
    }
    let _ = out.flush();
}

/// `mcp [options]`: serves until the client closes standard input. Standard input goes through [`guard_line`] first, so a
/// line the protocol library cannot read still gets its JSON-RPC error reply instead of silence.
pub fn run(args: &[&str]) -> Result<u8, String> {
    let server = SamMcp::new(scope(args)?);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()
.map_err(|e| format!("Cannot start the MCP server: {e}"))?;
    runtime.block_on(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut into_server, server_in) = tokio::io::duplex(1 << 20);
        let (server_out, mut from_server) = tokio::io::duplex(1 << 20);
        // Standard input to the server, line by line, through the guard.
        let feeder = tokio::spawn(async move {
            let mut input = tokio::io::BufReader::new(tokio::io::stdin());
            loop {
                match read_line(&mut input, MAX_LINE_BYTES).await {
                    Ok(Some(Line::Text(bytes))) => match guard_line(&bytes) {
                        Guarded::Pass => {
                            let mut line = bytes;
                            line.push(b'\n');
                            if into_server.write_all(&line).await.is_err() {
                                break;
                            }
                        }
                        Guarded::Skip => {}
                        Guarded::Reply(reply) => write_stdout_line(reply.as_bytes()),
                    },
                    Ok(Some(Line::TooLong)) => write_stdout_line(too_long_reply().as_bytes()),
                    Ok(None) | Err(_) => break,
                }
            }
            // Dropping the writer ends the server's input, as closing standard input did.
        });
        // The server's replies to standard output, whole lines only.
        let printer = tokio::spawn(async move {
            let mut pending: Vec<u8> = Vec::new();
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                match from_server.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&chunk[..n]);
                        while let Some(at) = pending.iter().position(|b| *b == b'\n') {
                            let line: Vec<u8> = pending.drain(..=at).collect();
                            write_stdout_line(&line);
                        }
                    }
                }
            }
            if !pending.is_empty() {
                write_stdout_line(&pending);
            }
        });
        let running = server.serve((server_in, server_out)).await.map_err(|e| format!("The MCP client did not start a session: {e}"))?;
        let outcome = running.waiting().await.map_err(|e| format!("The MCP server stopped: {e}"));
        let _ = printer.await;
        feeder.abort();
        outcome?;
        Ok::<u8, String>(0)
    })
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    fn code_of(reply: &str) -> (i64, Value) {
        let value: Value = serde_json::from_str(reply).unwrap();
        (value["error"]["code"].as_i64().unwrap(), value["id"].clone())
    }

    #[test]
    fn unreadable_lines_get_a_parse_error_with_a_null_id() {
        for bytes in [&b"not json"[..], &b"{\"jsonrpc\":\"2.0\",\"id\":1,\"meth"[..], &[0xff, 0xfe, 0x20][..]] {
            let Guarded::Reply(reply) = guard_line(bytes) else { panic!("{bytes:?} should be answered") };
            assert_eq!(code_of(&reply), (-32700, Value::Null));
        }
        // 5000 levels deep: refused by the parser's depth limit, not a crash.
        let deep = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
        let Guarded::Reply(reply) = guard_line(deep.as_bytes()) else { panic!("deep nesting should be answered") };
        assert_eq!(code_of(&reply).0, -32700);
    }

    #[test]
    fn json_that_is_not_a_message_gets_invalid_request() {
        for text in ["[]", "123", "{}", "{\"jsonrpc\":\"2.0\",\"id\":7}"] {
            let Guarded::Reply(reply) = guard_line(text.as_bytes()) else { panic!("{text} should be answered") };
            assert_eq!(code_of(&reply).0, -32600, "{text}");
        }
        let Guarded::Reply(reply) = guard_line(b"{\"jsonrpc\":\"2.0\",\"id\":7}") else { panic!() };
        assert_eq!(code_of(&reply).1, json!(7), "the request's own id is kept");
    }

    #[test]
    fn good_lines_pass_and_empty_lines_are_skipped() {
        assert_eq!(guard_line(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}"), Guarded::Pass);
        assert_eq!(guard_line(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\r"), Guarded::Pass);
        assert_eq!(guard_line(b"  \r"), Guarded::Skip);
    }

    #[test]
    fn a_wrong_version_id_or_tool_call_is_said_in_words() {
        for (text, code) in [
            ("{\"jsonrpc\":\"1.0\",\"id\":1,\"method\":\"tools/list\"}", -32600),
            ("{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"tools/list\"}", -32600),
            ("{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"tools/list\"}", -32600),
            ("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\"}", -32602),
            ("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"x\",\"arguments\":[]}}", -32602),
        ] {
            let Guarded::Reply(reply) = guard_line(text.as_bytes()) else { panic!("{text} should be answered") };
            assert_eq!(code_of(&reply).0, code, "{text}");
            assert!(reply.contains("Nothing was done"), "{reply}");
        }
        assert_eq!(code_of(match &guard_line(b"{\"jsonrpc\":\"1.0\",\"id\":9,\"method\":\"x\"}") { Guarded::Reply(r) => r, _ => panic!() }).1, json!(9));
        assert_eq!(guard_line(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"x\",\"arguments\":{}}}"), Guarded::Pass);
    }

    #[test]
    fn a_line_over_the_limit_is_reported_and_the_next_line_is_kept() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let mut data = vec![b'x'; 100];
            data.extend_from_slice(b"\nshort\nlast");
            let mut reader = tokio::io::BufReader::with_capacity(16, &data[..]);
            assert!(matches!(read_line(&mut reader, 50).await.unwrap(), Some(Line::TooLong)));
            assert!(matches!(read_line(&mut reader, 50).await.unwrap(), Some(Line::Text(t)) if t == b"short"));
            assert!(matches!(read_line(&mut reader, 50).await.unwrap(), Some(Line::Text(t)) if t == b"last"));
            assert!(read_line(&mut reader, 50).await.unwrap().is_none());
        });
        assert!(serde_json::from_str::<Value>(&too_long_reply()).unwrap()["error"]["code"] == -32600);
    }
}
