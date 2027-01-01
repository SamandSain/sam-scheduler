//! get the unbound `workspace apply`).
//!
//! It takes a list of the shared editing commands (the `Command` JSON every SAM route uses, for example
//! `{"command": "upsert_activity_precise",...}`) and stages all of them on a copy, each under the authority its own
//! Review would hold, or through the ordinary route when it has none (`Session::review_agent_commands`). So every
//! root `workspace apply` writes directly today (activity fields, constraints, code and field values, risks,
//! top-down, project dates) is reviewed here: the Preview lists the exact before and after values, and the Commit
//! applies exactly that. On the shared server the same list goes through the server's reviewed activity-network
//! route, which takes the activity, relationship, constraint, progress, step, note and detail changes.
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect};
use crate::review::{Ask, Reviewed, RunFn, Staged};
use crate::schema::{bounded_array, object, open_object, string};
use crate::takes;
use crate::target::{Opened, Targets};
use sam_commands::{Command, activity_network, lan::PreviewCommit};
use serde_json::{Value, json};

/// The most commands one edit may stage.
pub(crate) const MAX_COMMANDS: usize = 500;

pub(crate) static PROJECT_EDIT: Reviewed = Reviewed {
    name: "project.edit",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project with SAM's editing commands (the same command JSON every SAM route takes), all staged together and reviewed.",
    schema: || object(json!({
        "commands": bounded_array(
            open_object(json!({"command": string("The command name, for example upsert_activity_precise, add_relationship, set_activity_constraints.")}), &["command"],
                "One SAM editing command; its other fields are the command's own (checked strictly: a refusal names the ones it takes)."),
            1, MAX_COMMANDS, "The changes, applied in order as one reviewed step."),
    }), &["commands"]),
    example: || json!({"commands": [{"command": "add_relationship", "predecessor": "A1000", "successor": "A1010",
        "relationship_type": "FS", "lag_hours": 0}]}),
    stage,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed(&PROJECT_EDIT);
}

fn commands_of(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    let commands = ask.request.get("commands").and_then(Value::as_array).cloned().unwrap_or_default();
    commands.into_iter().enumerate().map(|(index, command)| {
        serde_json::from_value::<Command>(command.clone()).map_err(|e| AgentError::invalid(format!("commands[{index}]: {e}{}", takes::instead::<Command>(&command))))
    }).collect()
}

fn stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    stage_commands(ask, commands_of(ask)?, json!({}), commit_shared)
}

fn commit_shared(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    commit_commands(ask, commands_of(ask)?, identity)
}

/// Stages `commands` as one reviewed edit of the asked project: locally through `review_agent_commands`, on the
/// shared server through its reviewed activity-network Preview. Operations that build commands from their own
/// fields (activities.update) stage through here too, so every agent edit is the same Review; their `commit` builds
/// the same commands again from the request and calls `commit_commands`.
pub(crate) fn stage_commands(ask: &Ask<'_>, commands: Vec<Command>, details: Value, commit: RunFn) -> Result<Staged, AgentError> {
    if commands.is_empty() {
        return Err(AgentError::invalid("Give at least one command."));
    }
    match &ask.project.opened {
        Opened::Local { .. } => {
            let preview = ask.project.session.review_agent_commands(commands).map_err(AgentError::from_command)?;
            Staged::review(preview, details)
        }
        Opened::Shared { client, .. } => {
            let request = network_request(ask.expected_revision, &commands)?;
            let preview = client.preview_activity_network(&ask.project.id, &request).map_err(|e| AgentError::from_server(&e))?;
            let staged = sam_commands::Session::from_persisted_state(preview.project.state, preview.project.revision)
.map_err(AgentError::from_command)?;
            Staged::server(&ask.project.session, &staged, commands, preview.preview_sha256, commit, details)
        }
    }
}

/// The shared Commit of `commands`: the server stages the same request again and saves only if its Preview identity
/// (`identity`, from the fresh Preview the core just checked) still matches.
pub(crate) fn commit_commands(ask: &Ask<'_>, commands: Vec<Command>, identity: &str) -> Result<Value, AgentError> {
    let request = network_request(ask.expected_revision, &commands)?;
    let client = ask.project.opened.client().ok_or_else(|| AgentError::new(Code::Internal, "No shared server client."))?;
    let saved = client.commit_activity_network(&ask.project.id, &PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(|e| AgentError::from_server(&e))?;
    Ok(json!({"saved_revision": saved.revision}))
}

/// The shared server's reviewed route for these commands, or not_supported naming the first it cannot take.
fn network_request(expected_revision: i64, commands: &[Command]) -> Result<activity_network::Request, AgentError> {
    let changes = commands.iter().enumerate().map(|(index, command)| {
        let value = serde_json::to_value(command).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?;
        let name = value.get("command").and_then(Value::as_str).unwrap_or("?").to_owned();
        serde_json::from_value::<activity_network::Change>(value).map_err(|_| AgentError::new(Code::NotSupported, format!(
            "commands[{index}] ({name}) has no reviewed route on the shared server yet; the shared project.edit takes activity, relationship, constraint, progress, step, note and detail changes."
)))
    }).collect::<Result<Vec<_>, _>>()?;
    Ok(activity_network::Request { expected_revision, changes, schedule: false })
}
