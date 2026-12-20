//! asks a person every time (the commit tool carries requiresUserInteraction); an admin switch can allow agent
//! commits on chosen projects."
//!
//! The switch is Admin Preferences, Agents (`sam_domain::admin_preferences::AgentCommits`): the Project IDs on which
//! an agent may commit without asking. It is off by default (empty) and is read from the target the Commit goes to:
//! the workspace's own Admin Preferences, or the shared server's (which only an account with Edit Admin Preferences
//! changes). Agents never change it: administration is never admitted to the registry.
//!
//! The MCP server offers the ordinary `sam_commit` (a person approves every call) and, only while the switch lists a
//! project, `sam_commit_without_asking`, which goes through [`commit_without_asking`]: it refuses unless the project
//! the Commit names is listed, then runs exactly the generic `commit` with every one of its checks.
use crate::context::{Context, TargetSpec};
use crate::error::{AgentError, Code};
use crate::registry::Registry;
use crate::target;
use sam_domain::admin_preferences::AgentCommits;
use serde_json::Value;

/// The switch as the target holds it now: the projects agents may commit on there without asking.
pub fn allowed_without_asking(target: &TargetSpec) -> Result<AgentCommits, AgentError> {
    allowed(&Context::unrestricted(false), target)
}

fn allowed(context: &Context, target: &TargetSpec) -> Result<AgentCommits, AgentError> {
    let preferences = match target {
        TargetSpec::Workspace(path) => {
            if !path.is_file() {
                return Err(AgentError::invalid(format!("No SAM workspace at {}.", path.display())));
            }
            sam_storage::Workspace::open_read_only(path)
.map_err(|e| AgentError::new(Code::IoError, format!("{}: {e}", path.display())))?
.admin_preferences()
.map_err(AgentError::from_storage)?
        }
        TargetSpec::Server(origin) => context.client(origin)
.map_err(|e| AgentError::sign_in(origin, e))?
.project_creation_preferences()
.map_err(|e| AgentError::from_server(&e))?,
    };
    Ok(preferences.settings.agent_commits)
}

/// Every target a restricted context was given.
pub fn registered_targets(context: &Context) -> Vec<TargetSpec> {
    let scope = context.scope();
    scope.workspaces.iter().cloned().map(TargetSpec::Workspace)
.chain(scope.servers.iter().cloned().map(TargetSpec::Server))
.collect()
}

/// True when the agent may commit at all and some registered target lists at least one project. A target that cannot
/// be read now (a missing sign-in, a server out of reach) counts as listing none.
pub fn any_allowed_without_asking(context: &Context) -> bool {
    !context.read_only()
        && registered_targets(context).iter().any(|target| allowed(context, target).is_ok_and(|set| !set.is_default()))
}

/// The request a Commit body stages: its own `request`, or the request of the Preview this context remembers by the
/// body's fingerprint (the same choice `NAME.commit` makes).
fn commit_request(context: &Context, body: &Value) -> Result<Value, AgentError> {
    if let Some(request) = body.get("request").filter(|request| !request.is_null()) {
        return Ok(request.clone());
    }
    let fingerprint = body.get("fingerprint").and_then(Value::as_str).unwrap_or_default();
    context.recall_preview(fingerprint).map(|(_, request)| request).ok_or_else(|| AgentError::invalid(
        "Commit in the same session that made the Preview (its fingerprint and lines), or send the Preview's request.",
))
}

/// The generic `commit`, without a person's approval: refused unless an administrator listed the project the Commit
/// names (Admin Preferences, Agents) on the target it goes to. Every check of `commit` then applies unchanged.
pub fn commit_without_asking(registry: &Registry, context: &Context, body: Value) -> Result<Value, AgentError> {
    if context.read_only() {
        return Err(AgentError::new(Code::ReadOnly, "This agent was given read-only access: it may Preview, but not Commit."));
    }
    let request = commit_request(context, &body)?;
    let (common, _) = target::split(&request)?;
    // A Commit that names no project (an import into the workspace, for example) is never one an administrator listed.
    let project = common.project.clone().ok_or_else(|| AgentError::new(Code::NotAllowed,
        "This Commit names no project, so it is never committed without asking. Use sam_commit, which asks a person."))?;
    let target = context.resolve_target(common.workspace.as_deref(), common.server.as_deref())?;
    if !allowed(context, &target)?.allows(&project) {
        return Err(AgentError::new(Code::NotAllowed, format!(
            "Project {project} is not one an administrator lets agents commit on without asking (Admin Preferences, Options, Agents). \
             Use sam_commit, which asks a person.",
)).with_project(project));
    }
    registry.call(context, "commit", body)
}
