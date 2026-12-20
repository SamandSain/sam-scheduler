//! The agent forms of the command line:
//!
//!   sam-scheduler call OP REQUEST.json|- [--workspace PATH]... [--server ORIGIN]... [--out-dir PATH]... [--in-dir PATH]... [--host HOST]... [--scratch-dir PATH] [--read-only]
//!   sam-scheduler help --json [OP]
//!
//! JSON in, JSON out: the request is a JSON file or `-` for standard input; the result is always one JSON object on
//! standard output ({"ok": true, "data":...} or {"ok": false, "error": {"code",...}}), and the exit code is the
//! error's class (0 ok, 2 invalid, 3 not found, 4 conflict, 5 refused, 6 failed). The operations, their schemas and
//! the Preview then Commit protocol come from the one registry (crates/agent), which the MCP server reads too.
//! Without options a request may name any workspace, server or new file, as every other command may; with
//! --workspace, --server, --out-dir, --in-dir (folders it may read) or --host (database hosts it may read) only
//! those. --scratch-dir names where scratch files go, and --read-only allows no Commit. Every existing command is
//! unchanged.
use sam_agent::{AgentError, Code, Context, Scope, envelope, registry};
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

pub const HELP: &str = "  sam-scheduler call OP REQUEST.json|- [--workspace PATH]... [--server ORIGIN]... [--out-dir PATH]... [--in-dir PATH]... [--host HOST]... [--scratch-dir PATH] [--read-only]\n  sam-scheduler help --json [OP]\ncall runs one operation with a JSON request and prints one JSON result; the exit code is 0 for ok, 2 invalid, 3 not found, 4 conflict, 5 refused, 6 failed.\nEvery change takes two calls: NAME.preview (it writes nothing and returns the exact lines and a fingerprint), then NAME.commit with that fingerprint, those lines and the same request. help --json lists every operation with its input format and an example.\nWith --workspace, --out-dir and the other options the call can reach only what they name; --read-only refuses every commit.";

fn print(value: &Value) -> Result<(), String> {
    println!("{}", serde_json::to_string_pretty(value).map_err(|e| e.to_string())?);
    Ok(())
}

fn refuse(op: &str, error: AgentError) -> Result<u8, String> {
    let code = error.exit_code();
    print(&envelope(op, &Err(error)))?;
    Ok(code)
}

fn context(options: &[&str]) -> Result<Context, AgentError> {
    let mut scope = Scope::default();
    let mut restricted = false;
    let mut words = options.iter();
    while let Some(word) = words.next() {
        let mut value = |name: &str| words.next().copied().ok_or_else(|| AgentError::new(Code::InvalidRequest, format!("{name} needs a value.")));
        match *word {
            "--workspace" => { scope.workspaces.push(PathBuf::from(value("--workspace")?)); restricted = true; }
            "--server" => { scope.servers.push(value("--server")?.to_owned()); restricted = true; }
            "--out-dir" => { scope.out_dirs.push(PathBuf::from(value("--out-dir")?)); restricted = true; }
            "--in-dir" => { scope.in_dirs.push(PathBuf::from(value("--in-dir")?)); restricted = true; }
            "--host" => { scope.hosts.push(value("--host")?.to_owned()); restricted = true; }
            "--scratch-dir" => scope.scratch = Some(PathBuf::from(value("--scratch-dir")?)),
            "--read-only" => scope.read_only = true,
            other => return Err(AgentError::new(Code::InvalidRequest, format!(
                "Unknown option {other}. The options are --workspace PATH, --server ORIGIN, --out-dir PATH, --in-dir PATH, --host HOST, --scratch-dir PATH and --read-only."
))),
        }
    }
    Ok(if restricted { Context::restricted(scope) } else { Context::unrestricted_with(scope) })
}

fn read_request(source: &str) -> Result<Value, AgentError> {
    let bytes = if source == "-" {
        let limit = sam_domain::request_policy::MAX_REQUEST_BYTES as u64;
        let mut bytes = Vec::new();
        std::io::stdin().take(limit + 1).read_to_end(&mut bytes)
.map_err(|e| AgentError::new(Code::IoError, format!("Standard input: {e}")))?;
        bytes
    } else {
        sam_compare::read_bounded(std::path::Path::new(source)).map_err(|e| {
            // A request file that is not there is a not-found answer (exit 3), not a failure of SAM.
            AgentError::new(if std::path::Path::new(source).exists() { Code::IoError } else { Code::NotFound }, e)
        })?
    };
    // Strict JSON: a duplicate key is refused, as in every SAM request file.
    sam_domain::strict_json::parse(&bytes).map_err(|e| AgentError::new(Code::InvalidRequest, format!("The request is not valid JSON: {e}")))
}

/// `call OP REQUEST.json|- [options]`.
pub fn call(args: &[&str]) -> Result<u8, String> {
    let [op, source, options @ ..] = args else {
        return refuse("call", AgentError::new(Code::InvalidRequest, format!("Use:\n{HELP}")));
    };
    let context = match context(options) {
        Ok(context) => context,
        Err(error) => return refuse(op, error),
    };
    let request = match read_request(source) {
        Ok(request) => request,
        Err(error) => return refuse(op, error),
    };
    let result = registry().call(&context, op, request);
    print(&envelope(op, &result))?;
    Ok(match &result {
        Ok(_) => 0,
        Err(error) => error.exit_code(),
    })
}

/// `help --json [OP]`: the whole registry, or one operation.
pub fn help_json(args: &[&str]) -> Result<u8, String> {
    let registry = registry();
    match args {
        [] => {
            print(&registry.help_json())?;
            Ok(0)
        }
        [op] => match registry.get(op) {
            Some(operation) => {
                print(&operation.describe())?;
                Ok(0)
            }
            None => refuse(op, AgentError::new(Code::UnknownOperation, format!("No operation {op}. `sam-scheduler help --json` lists every operation."))),
        },
        _ => refuse("help", AgentError::new(Code::InvalidRequest, "Use: sam-scheduler help --json [OP]")),
    }
}
