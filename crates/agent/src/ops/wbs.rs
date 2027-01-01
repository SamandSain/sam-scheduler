//! Area WBS: reading the work breakdown structure and its planned value, and changing it through the family's own
//! reviewed route (`sam_commands::wbs::stage`, the one `workspace preview-wbs` / `commit-wbs` and the shared
//! server's WBS route use). The core computes the lines and saves; this file only stages.
use super::util::{self, paging_properties, parse};
use crate::error::AgentError;
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Reviewed, Staged};
use crate::schema::{bounded_array, boolean, object, open_object, string};
use crate::takes;
use crate::target::{Opened, Project, Targets};
use sam_commands::lan::{PreviewCommit, ProjectRevision};
use sam_commands::{Command, wbs};
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub(crate) static CHANGE: Reviewed = Reviewed {
    name: "wbs.change",
    area: Area::Wbs,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change the WBS hierarchy: add, edit, delete, move, copy-paste, merge, recode or categorize WBS elements, all staged together and reviewed (the project is rescheduled when its dates may move).",
    schema: || object(json!({
        "changes": bounded_array(
            open_object(json!({"command": string(
                "add_wbs {id, name, parent} | edit_wbs {id, name, parent?} | delete_wbs {id} | move_wbs {id, direction: up|down|first|last|left|right} | paste_wbs_branch {source, parent, id, name?, activities?} | merge_wbs {id} | rename_wbs_code {id, new_id} | delete_wbs_branch {id} | set_wbs_category {id, value?}")}), &["command"],
                "One WBS change; its other fields are the command's own (checked strictly)."),
            1, 200, "The changes, applied in order as one reviewed step."),
        "schedule": boolean("Schedule after the changes (default false; a hierarchy change reschedules by itself when needed)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "add_wbs", "id": "ROOT.1", "name": "Foundations", "parent": "ROOT"}]}),
    stage,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "wbs.list",
        area: Area::Wbs,
        targets: Targets::Both,
        summary: "The project's WBS elements (ID, name, parent) and how many activities each holds directly, one page at a time.",
        schema: || {
            let mut properties = Map::new();
            for (name, property) in paging_properties() {
                properties.insert(name.into(), property);
            }
            object(Value::Object(properties), &[])
        },
        example: || json!({"limit": 100}),
        run: ReadRun::Project(list),
    });
    builder.read(Read {
        name: "wbs.planned_value",
        area: Area::Wbs,
        targets: Targets::Both,
        summary: "WBS planned value at a data date over one saved baseline: budget and planned value per WBS element, direct and inclusive of its subtree (read only).",
        schema: || object(json!({
            "baseline_id": string("The baseline to measure against (a baseline ID from baselines.list)."),
            "data_date": string("The data date, YYYY-MM-DD HH:MM."),
        }), &["baseline_id", "data_date"]),
        example: || json!({"baseline_id": "B1", "data_date": "2026-11-30 08:00"}),
        run: ReadRun::Project(planned_value),
    });
    builder.reviewed(&CHANGE);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
}

fn list(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: ListRequest = parse(request)?;
    let document = project.session.document();
    let rows: Vec<Value> = document.input.wbs.iter().map(|element| {
        let activities = document.input.activities.iter().filter(|activity| activity.wbs == element.id).count();
        json!({
            "id": element.id,
            "name": document.wbs_names.get(&element.id).cloned().unwrap_or_default(),
            "parent": element.parent,
            "activities": activities,
        })
    }).collect();
    let (total, page) = util::page(rows, request.offset, request.limit);
    Ok(json!({
        "project": project.id,
        "revision": project.revision(),
        "total": total,
        "offset": request.offset,
        "returned": page.len(),
        "wbs": page,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlannedValueRequest {
    baseline_id: String,
    data_date: String,
}

fn planned_value(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: PlannedValueRequest = parse(request)?;
    let asked = sam_domain::planned_value::PlannedValueRequest {
        baseline_id: request.baseline_id,
        expected_revision: project.revision(),
        data_date: request.data_date,
    };
    let report = project.session.wbs_planned_value(&asked).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "report": util::to_json(&report)?}))
}

/// The family's request for this ask: the changes parsed strictly (the commands as SAM's WBS route takes them).
fn request_of(ask: &Ask<'_>) -> Result<wbs::Request, AgentError> {
    let object = ask.request.as_object().ok_or_else(|| AgentError::invalid("The request is a JSON object."))?;
    let changes = object.get("changes").and_then(Value::as_array).cloned().unwrap_or_default();
    let changes = changes.into_iter().enumerate().map(|(index, change)| {
        serde_json::from_value::<wbs::Change>(change.clone()).map_err(|e| AgentError::invalid(format!("changes[{index}]: {e}{}", takes::instead::<wbs::Change>(&change))))
    }).collect::<Result<Vec<_>, _>>()?;
    let schedule = object.get("schedule").and_then(Value::as_bool).unwrap_or(false);
    Ok(wbs::Request { expected_revision: ask.expected_revision, changes, schedule })
}

fn commands_of(request: &wbs::Request) -> Vec<Command> {
    request.changes.iter().cloned().map(Command::from).collect()
}

fn stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request = request_of(ask)?;
    let commands = commands_of(&request);
    let details = json!({"changes": request.changes.len(), "schedule": request.schedule});
    match &ask.project.opened {
        Opened::Local { .. } => {
            let current = ProjectRevision { revision: ask.project.revision(), state: ask.project.session.state().clone() };
            let staged = wbs::stage(current, &request).map_err(AgentError::from_command)?;
            Staged::copy(&ask.project.session, staged, commands, details)
        }
        Opened::Shared { client, .. } => {
            let preview = client.preview_wbs(&ask.project.id, &request).map_err(|e| AgentError::from_server(&e))?;
            let staged = sam_commands::Session::from_persisted_state(preview.project.state, preview.project.revision)
.map_err(AgentError::from_command)?;
            Staged::server(&ask.project.session, &staged, commands, preview.preview_sha256, commit_shared, details)
        }
    }
}

fn commit_shared(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = request_of(ask)?;
    let client = ask.project.opened.client().ok_or_else(|| AgentError::new(crate::error::Code::Internal, "No shared server client."))?;
    let saved = client.commit_wbs(&ask.project.id, &PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(|e| AgentError::from_server(&e))?;
    Ok(json!({"saved_revision": saved.revision}))
}
