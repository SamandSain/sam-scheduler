use crate::error::AgentError;
use super::util;
use crate::registry::{Area, Builder, Read, ReadRun};
use crate::schema::object;
use crate::target::{Opened, Project, Targets};
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "workspace.open",
        area: Area::Projects,
        targets: Targets::Both,
        summary: "Open a local workspace (checking its schema and integrity), or reach the shared server with the person's saved sign-in, and say how many projects it holds.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(open),
    });
    builder.read(Read {
        name: "projects.list",
        area: Area::Projects,
        targets: Targets::Both,
        summary: "List the projects: ID, name and current revision (the revision a change's expected_revision names).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(list),
    });
    builder.read(Read {
        name: "projects.history",
        area: Area::Projects,
        targets: Targets::Local,
        summary: "The saved revisions of one project in a local workspace, newest first (a Commit's expected_revision names the newest).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(history),
    });
    builder.read(Read {
        name: "projects.reflections",
        area: Area::Projects,
        targets: Targets::Both,
        summary: "The project's reflection (Reflections): how each tracked record stands on both sides, and every open change with its conflict state.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(reflections),
    });
    builder.read(Read {
        name: "projects.eps",
        area: Area::Projects,
        targets: Targets::Local,
        summary: "The enterprise project structure (EPS) of a local workspace: its nodes and where each project sits.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(eps),
    });
    builder.read(Read {
        name: "projects.portfolios",
        area: Area::Projects,
        targets: Targets::Local,
        summary: "The portfolios of a local workspace and the projects each holds.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(portfolios),
    });
}

fn history(project: &Project, _request: &Value) -> Result<Value, AgentError> {
    let store = project.opened.store().ok_or_else(|| AgentError::new(crate::error::Code::NotSupported, "Revision history is read from a local workspace."))?;
    let revisions = store.history(&project.id).map_err(AgentError::from_storage)?;
    Ok(json!({"project": project.id, "current_revision": project.revision(), "count": revisions.len(), "revisions": revisions}))
}

fn reflections(project: &Project, _request: &Value) -> Result<Value, AgentError> {
    let report = sam_commands::reflections::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "reflections": report}))
}

fn eps(opened: &Opened, _request: &Value) -> Result<Value, AgentError> {
    let Opened::Local { store, .. } = opened else {
        return Err(AgentError::new(crate::error::Code::NotSupported, "The EPS is read from a local workspace."));
    };
    let directory = store.eps_directory().map_err(AgentError::from_storage)?;
    Ok(json!({"target": opened.describe(), "eps": util::to_json(&directory)?}))
}

fn portfolios(opened: &Opened, _request: &Value) -> Result<Value, AgentError> {
    let Opened::Local { store, .. } = opened else {
        return Err(AgentError::new(crate::error::Code::NotSupported, "Portfolios are read from a local workspace."));
    };
    let listing = store.portfolio_listing().map_err(AgentError::from_storage)?;
    Ok(json!({"target": opened.describe(), "portfolios": util::to_json(&listing)?}))
}

fn open(opened: &Opened, _request: &Value) -> Result<Value, AgentError> {
    match opened {
        Opened::Local { store, .. } => {
            let status = store.schema_status().map_err(AgentError::from_storage)?;
            let projects = store.list().map_err(AgentError::from_storage)?;
            Ok(json!({"target": opened.describe(), "schema_status": status, "projects": projects.len()}))
        }
        Opened::Shared { client, .. } => {
            let catalog = client.project_catalog().map_err(|e| AgentError::from_server(&e))?;
            Ok(json!({"target": opened.describe(), "signed_in": true, "projects": catalog.projects.len()}))
        }
    }
}

fn list(opened: &Opened, _request: &Value) -> Result<Value, AgentError> {
    let projects: Vec<Value> = match opened {
        Opened::Local { store, .. } => store.list().map_err(AgentError::from_storage)?.into_iter()
.map(|row| json!({"id": row.id, "name": row.name, "revision": row.revision}))
.collect(),
        Opened::Shared { client, .. } => client.project_catalog().map_err(|e| AgentError::from_server(&e))?.projects.into_iter()
.map(|row| json!({"id": row.id, "name": row.name, "revision": row.revision, "can_edit": row.editor_grant, "status": row.status}))
.collect(),
    };
    Ok(json!({"target": opened.describe(), "count": projects.len(), "projects": projects}))
}
