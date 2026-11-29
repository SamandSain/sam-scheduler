//! Opening what a request names: a local workspace or the shared server, and a project in it.
//!
//! Every request may carry `workspace` (a local workspace file) or `server` (the shared server's https origin), and
//! a project operation carries `project` (its ID). The core takes these out of the request before an operation sees
//! the rest, so each operation parses only its own fields. The shared server is reached only with the person's
//! saved, encrypted sign-in (`Client::from_saved_session`); no password or token is ever read from a request.
use crate::context::{Context, TargetSpec};
use crate::error::{AgentError, Code};
use sam_commands::Session;
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde_json::{Map, Value, json};
use std::path::PathBuf;

/// Which targets an operation serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Targets {
    Local,
    Shared,
    Both,
}

impl Targets {
    pub const fn local(self) -> bool {
        matches!(self, Self::Local | Self::Both)
    }
    pub const fn shared(self) -> bool {
        matches!(self, Self::Shared | Self::Both)
    }
}

/// An opened target.
pub enum Opened {
    Local { path: PathBuf, store: Workspace },
    Shared { origin: String, client: Client },
}

impl Opened {
    /// The target as the Preview's fingerprint binds it.
    pub fn key(&self) -> String {
        match self {
            Self::Local { path, .. } => format!("local:{}", path.display()),
            Self::Shared { origin, .. } => format!("shared:{origin}"),
        }
    }
    /// The target as results name it.
    pub fn describe(&self) -> Value {
        match self {
            Self::Local { path, .. } => json!({"workspace": path.display().to_string()}),
            Self::Shared { origin, .. } => json!({"server": origin}),
        }
    }
    pub fn store(&self) -> Option<&Workspace> {
        match self {
            Self::Local { store, .. } => Some(store),
            Self::Shared { .. } => None,
        }
    }
    pub fn client(&self) -> Option<&Client> {
        match self {
            Self::Shared { client, .. } => Some(client),
            Self::Local { .. } => None,
        }
    }
    /// A writable connection of its own to the local workspace, for a project-less step's save (a `TargetRunFn`
    /// gets the target by shared reference). The save's own approval and revision checks run inside it.
    pub fn writable_store(&self) -> Result<Workspace, AgentError> {
        match self {
            Self::Local { path, .. } => Workspace::open(path).map_err(|e| AgentError::new(Code::IoError, format!("{}: {e}", path.display()))),
            Self::Shared { .. } => Err(AgentError::new(Code::NotSupported, "This step saves into a local workspace only.")),
        }
    }
}

/// An opened project: its target, its ID and the project as stored now.
pub struct Project {
    pub opened: Opened,
    pub id: String,
    pub session: Session,
}

impl Project {
    pub fn revision(&self) -> i64 {
        self.session.revision()
    }
    pub fn is_local(&self) -> bool {
        matches!(self.opened, Opened::Local { .. })
    }
}

/// The fields every request may carry, taken out before the operation reads the rest.
#[derive(Clone, Debug, Default)]
pub struct Common {
    pub workspace: Option<String>,
    pub server: Option<String>,
    pub project: Option<String>,
    pub expected_revision: Option<i64>,
}

/// The names of the common fields (the core adds them to each operation's schema).
pub const COMMON_FIELDS: [&str; 4] = ["workspace", "server", "project", "expected_revision"];

/// Splits a request into its common fields and the operation's own fields.
pub fn split(request: &Value) -> Result<(Common, Value), AgentError> {
    let Some(object) = request.as_object() else {
        return Err(AgentError::invalid("The request is a JSON object."));
    };
    let mut rest: Map<String, Value> = object.clone();
    let mut text = |name: &str| -> Result<Option<String>, AgentError> {
        match rest.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(AgentError::invalid(format!("{name} is a string."))),
        }
    };
    let workspace = text("workspace")?;
    let server = text("server")?;
    let project = text("project")?;
    let expected_revision = match rest.remove("expected_revision") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().ok_or_else(|| AgentError::invalid("expected_revision is a whole number."))?),
    };
    Ok((Common { workspace, server, project, expected_revision }, Value::Object(rest)))
}

/// Opens the named target: a workspace read-only (or writable for a Commit), or the shared server with the saved
/// sign-in.
pub fn open_target(context: &Context, common: &Common, targets: Targets, writable: bool) -> Result<Opened, AgentError> {
    match context.resolve_target(common.workspace.as_deref(), common.server.as_deref())? {
        TargetSpec::Workspace(path) => {
            if !targets.local() {
                return Err(AgentError::new(Code::NotSupported, "This operation works only on the shared server; name a server."));
            }
            if !path.is_file() {
                return Err(AgentError::invalid(format!("No SAM workspace at {}.", path.display())));
            }
            let store = if writable { Workspace::open(&path) } else { Workspace::open_read_only(&path) }
.map_err(|e| AgentError::new(Code::IoError, format!("{}: {e}", path.display())))?;
            Ok(Opened::Local { path, store })
        }
        TargetSpec::Server(origin) => {
            if !targets.shared() {
                return Err(AgentError::new(Code::NotSupported, "This operation works only on a local workspace; name a workspace."));
            }
            let client = Client::from_saved_session(&origin).map_err(|e| AgentError::sign_in(&origin, e))?;
            Ok(Opened::Shared { origin, client })
        }
    }
}

/// Opens the named project as it is stored now.
pub fn open_project(context: &Context, common: &Common, targets: Targets, writable: bool) -> Result<Project, AgentError> {
    let id = common.project.clone().ok_or_else(|| AgentError::invalid("Name the project (project: its Project ID)."))?;
    let opened = open_target(context, common, targets, writable)?;
    let session = match &opened {
        Opened::Local { store, .. } => {
            let known = store.list().map_err(AgentError::from_storage)?;
            if !known.iter().any(|row| row.id == id) {
                return Err(AgentError::new(Code::ProjectNotFound, format!("No project {id} in this workspace.")).with_project(id));
            }
            Session::open(store, &id).map_err(AgentError::from_storage)?
        }
        Opened::Shared { client, .. } => {
            let stored = client.open(&id).map_err(|e| AgentError::from_server(&e).with_project(id.clone()))?.project;
            Session::from_persisted_state(stored.state, stored.revision).map_err(AgentError::from_storage)?
        }
    };
    Ok(Project { opened, id, session })
}

/// Refuses a stale `expected_revision` before anything is staged.
pub fn check_revision(project: &Project, expected: Option<i64>) -> Result<i64, AgentError> {
    let expected = expected.ok_or_else(|| AgentError::invalid("Give expected_revision: the revision you read the project at."))?;
    let current = project.revision();
    if current != expected {
        return Err(AgentError::new(Code::RevisionConflict, format!(
            "Project {} is at revision {current}, not {expected}. Read it again and Preview again.", project.id,
)).with_revision(current).with_project(project.id.clone()));
    }
    Ok(expected)
}
