//! `projects.create`: a new, empty project, the first project-less reviewed operation, and the model for
//! the import Commits (import.*). It is the command line's own reviewed New Project (`workspace new DB ID NAME START
//! [PREVIEW_SHA256]`): the Preview is the workspace's `preview_new_project` (its hash binds the request, the prepared
//! project, and the EPS, OBS and Admin Preferences revisions), and the Commit is `commit_new_project` with that hash,
//! which stages again inside its own write transaction and refuses anything that changed. As the command line does,
//! the new project then takes the default financial period calendar when the workspace has one.
use super::util::parse;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect};
use crate::review::{Line, ReviewedTarget, Staged, TargetAsk};
use crate::schema::{bounded_integer, object, string};
use crate::target::Targets;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) static PROJECT_CREATE: ReviewedTarget = ReviewedTarget {
    name: "projects.create",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Create a new, empty project in the workspace (SAM's New Project): its ID, name, Planned Start (also the first Data Date), and optionally Must Finish By, EPS node, responsible manager and default rate type.",
    schema: || object(json!({
        "id": string("The new Project ID."),
        "name": string("The project name."),
        "planned_start": string("Planned Start and the first Data Date, YYYY-MM-DD HH:MM."),
        "must_finish_by": string("Must Finish By, YYYY-MM-DD HH:MM (left out: none)."),
        "eps_node": string("The EPS node to place the project under (its ID; left out: unplaced)."),
        "manager": string("The responsible manager (an OBS element ID; left out: unassigned)."),
        "rate_type": bounded_integer("The default rate type, 1 to 5 (default 1).", 1, 5),
    }), &["id", "name", "planned_start"]),
    example: || json!({"id": "P2000", "name": "New warehouse", "planned_start": "2026-12-01 08:00"}),
    stage,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed_target(&PROJECT_CREATE);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    name: String,
    planned_start: String,
    #[serde(default)]
    must_finish_by: Option<String>,
    #[serde(default)]
    eps_node: Option<String>,
    #[serde(default)]
    manager: Option<String>,
    #[serde(default)]
    rate_type: Option<u8>,
}

/// The New Project request and the project it prepares, exactly as `workspace new` builds them.
fn prepared(ask: &TargetAsk<'_>) -> Result<(sam_domain::new_project::Request, sam_domain::workspace::ProjectState), AgentError> {
    let request: Request = parse(ask.request)?;
    let request = sam_domain::new_project::Request {
        id: request.id,
        name: request.name,
        confirmed_start: request.planned_start.clone(),
        planned_start: request.planned_start,
        must_finish_by: request.must_finish_by,
        placement: request.eps_node.map(|node| sam_domain::new_project::Placement { namespace: None, node }),
        manager: request.manager,
        rate_type: request.rate_type.unwrap_or(1),
    };
    let state = sam_commands::new_project::state(&request).map_err(AgentError::from_command)?;
    Ok((request, state))
}

fn stage(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let store = ask.opened.store().ok_or_else(|| AgentError::new(Code::NotSupported, "projects.create works on a local workspace."))?;
    let (request, state) = prepared(ask)?;
    let preview = store.preview_new_project(&request, &state).map_err(AgentError::from_command)?;
    // Each Preview line reads "Label: value"; the first names the project.
    let lines = preview.lines.iter().map(|text| {
        let (field, after) = text.split_once(": ").unwrap_or(("Project", text.as_str()));
        Line { subject: format!("New project {}", request.id), field: field.to_owned(), before: "(none)".into(), after: after.to_owned() }
    }).collect();
    Ok(Staged::target(preview.preview_sha256, lines, vec![], json!({"project": request.id}), commit))
}

fn commit(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let (request, state) = prepared(ask)?;
    let mut store = ask.opened.writable_store()?;
    let receipt = store.commit_new_project(&request, &state, identity).map_err(AgentError::from_command)?;
    let calendar = sam_commands::finance_dictionary::seed_default_calendar_in(&mut store, &request.id)
.map_err(AgentError::from_command)?;
    let revision = store.head_stamp(&request.id).map(|(revision, _)| revision).unwrap_or(receipt.revision);
    Ok(json!({"project": receipt.project, "saved_revision": revision, "default_financial_period_calendar": calendar}))
}
