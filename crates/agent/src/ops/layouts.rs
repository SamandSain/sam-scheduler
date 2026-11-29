//! change the command line already has: `layouts.list` is `workspace layouts` (and `lan layouts` for the layouts
//! shared with a shared project), `layouts.change` stages the same `LayoutChange` that `workspace save-layout` and
//! `delete-layout` Preview (`Session::preview_layout_change`) and applies it to a copy that the core saves exactly.
//!
//! `layouts.select` makes a saved layout the active one, or resets to the default (`select-layout`,
//! `reset-layout`), as a reviewed change. `layouts.shared_change` is the shared server's layout scopes (`lan
//! preview-layout-scope`): the server writes its layout book, so the Commit carries the project only to name the
//! shared project the layouts belong to.
use super::util::{self, parse};
use crate::error::AgentError;
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Commit, Line, Reviewed, Staged};
use crate::schema::{boolean, integer, object, one_of, open_object, string};
use crate::target::{Opened, Project, Targets};
use sam_commands::{LayoutChange, Session};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "layouts.list",
        area: Area::Layouts,
        targets: Targets::Both,
        summary: "A project's saved Activities layouts and which one is active; on the shared server also the layouts shared with the project.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(list),
    });
    builder.reviewed(&LAYOUTS_CHANGE);
    builder.reviewed(&LAYOUTS_SELECT);
    builder.reviewed(&SHARED_LAYOUTS_CHANGE);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoFields {}

fn list(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let own = util::to_json(&project.session.state().activity_layouts)?;
    Ok(match &project.opened {
        Opened::Local { .. } => json!({"project": project.id, "revision": project.revision(), "layouts": own}),
        Opened::Shared { client, .. } => {
            let shared = client.shared_layouts(&project.id).map_err(|e| AgentError::from_server(&e).with_project(project.id.clone()))?;
            json!({"project": project.id, "revision": project.revision(), "layouts": own, "shared": util::to_json(&shared)?})
        }
    })
}

pub(crate) static LAYOUTS_CHANGE: Reviewed = Reviewed {
    name: "layouts.change",
    area: Area::Layouts,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Save (create or replace) or delete one saved Activities layout of a project, as `workspace save-layout` and `delete-layout` do; the Preview names what changes.",
    schema: || object(json!({
        "action": one_of(&["save", "delete"], "Save a layout (creating it, or replacing the one of that name) or delete one."),
        "name": string("The layout's name."),
        "layout": open_object(json!({}), &[], "For save: the layout (the Activities layout JSON `workspace layouts` prints, checked strictly)."),
        "replace": boolean("For save: true replaces the existing layout of that name; false refuses a name that exists (default false)."),
    }), &["action", "name"]),
    example: || json!({"action": "delete", "name": "My layout"}),
    stage,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeRequest {
    action: String,
    name: String,
    #[serde(default)]
    layout: Option<Value>,
    #[serde(default)]
    replace: bool,
}

fn layout_change(ask: &Ask<'_>) -> Result<LayoutChange, AgentError> {
    let request: ChangeRequest = parse(ask.request)?;
    match request.action.as_str() {
        "save" => {
            let layout = request.layout.ok_or_else(|| AgentError::invalid("save needs layout."))?;
            let layout: sam_domain::layouts::ActivityLayout = serde_json::from_value(layout)
.map_err(|e| AgentError::invalid(format!("layout: {e}")))?;
            Ok(LayoutChange::Save { name: request.name, layout: Box::new(layout), replace: request.replace })
        }
        "delete" => {
            if request.layout.is_some() || request.replace {
                return Err(AgentError::invalid("delete takes only the name."));
            }
            Ok(LayoutChange::Delete { name: request.name })
        }
        other => Err(AgentError::invalid(format!("action is save or delete, not {other}."))),
    }
}

fn stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let change = layout_change(ask)?;
    let base = &ask.project.session;
    let review = base.preview_layout_change(&change).map_err(AgentError::from_command)?;
    let mut staged = Session::from_persisted_state(base.state().clone(), base.revision()).map_err(AgentError::from_command)?;
    staged.apply_layout_change(&change, Some(&review.preview_sha256)).map_err(AgentError::from_command)?;
    let name = match &change {
        LayoutChange::Save { name, .. } | LayoutChange::Delete { name } => name.clone(),
        LayoutChange::Import { .. } => String::new(),
    };
    let existed = base.state().activity_layouts.saved.contains_key(&name);
    let lines = review.changes.iter().map(|text| Line {
        subject: format!("layout {name}"),
        field: "layout".into(),
        before: if existed { "saved".into() } else { "none".into() },
        after: text.clone(),
    }).collect();
    Ok(Staged {
        identity: review.preview_sha256.clone(),
        lines,
        warnings: vec![],
        clears_calculation: false,
        always_reviewable: false,
        details: json!({"changes": review.changes}),
        commit: Commit::Save(staged),
    })
}

// ---- layouts.select: the active layout, or back to the default ----

pub(crate) static LAYOUTS_SELECT: Reviewed = Reviewed {
    name: "layouts.select",
    area: Area::Layouts,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Make one saved Activities layout the project's active layout, or (leaving the name out) reset to the default layout, as `workspace select-layout` and `reset-layout` do.",
    schema: || object(json!({
        "name": string("The saved layout to make active; left out: reset to the default layout."),
    }), &[]),
    example: || json!({"name": "My layout"}),
    stage: stage_select,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectRequest {
    #[serde(default)]
    name: Option<String>,
}

fn stage_select(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request: SelectRequest = parse(ask.request)?;
    let base = &ask.project.session;
    let before = base.state().activity_layouts.active.clone();
    let mut staged = Session::from_persisted_state(base.state().clone(), base.revision()).map_err(AgentError::from_command)?;
    staged.select_activity_layout(request.name.as_deref()).map_err(AgentError::from_command)?;
    let identity = sam_domain::sha256(&serde_json::to_vec(&("sam-layout-select-v1", &ask.project.id, base.revision(), &before, &request.name))
.map_err(|e| AgentError::new(crate::error::Code::Internal, e.to_string()))?);
    let lines = if before == request.name {
        vec![]
    } else {
        vec![Line {
            subject: "Active layout".into(),
            field: "layout".into(),
            before: before.unwrap_or_else(|| "(default)".into()),
            after: request.name.clone().unwrap_or_else(|| "(default)".into()),
        }]
    };
    Ok(Staged { identity, lines, warnings: vec![], clears_calculation: false, always_reviewable: false, details: json!({}), commit: Commit::Save(staged) })
}

// ---- layouts.shared_change: layouts shared on the shared server (user and project scopes) ----

pub(crate) static SHARED_LAYOUTS_CHANGE: Reviewed = Reviewed {
    name: "layouts.shared_change",
    area: Area::Layouts,
    targets: Targets::Shared,
    effect: Effect::Project,
    summary: "Save, delete, rename or copy one layout in the shared server's layout scopes (your own, or shared with the project; Editors change project layouts), as `lan preview-layout-scope` does. The server checks the person's standing.",
    schema: || object(json!({
        "scope": one_of(&["user", "project"], "user: kept for the signed-in account; project: shared with every user of the project."),
        "name": string("The layout's name in that scope."),
        "layout_revision": integer("The layout's revision read now (layouts.list shared records); 0 to create."),
        "action": open_object(json!({
            "command": one_of(&["save", "delete", "rename", "copy"], "What to do."),
        }), &["command"], "save {layout}, delete, rename {to}, or copy {from_scope, from_name, from_revision}; the other fields are the action's own (checked strictly)."),
    }), &["scope", "name", "layout_revision", "action"]),
    example: || json!({"scope": "user", "name": "My layout", "layout_revision": 0, "action": {"command": "delete"}}),
    stage: stage_shared,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedRequest {
    scope: sam_commands::shared_layouts::Scope,
    name: String,
    layout_revision: i64,
    action: sam_commands::shared_layouts::Action,
}

fn shared_request(ask: &Ask<'_>) -> Result<sam_commands::shared_layouts::Request, AgentError> {
    let request: SharedRequest = parse(ask.request)?;
    Ok(sam_commands::shared_layouts::Request { scope: request.scope, name: request.name, expected_revision: request.layout_revision, action: request.action })
}

fn stage_shared(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request = shared_request(ask)?;
    let client = ask.project.opened.client().ok_or_else(|| AgentError::new(crate::error::Code::NotSupported, "Shared layouts are on the shared server."))?;
    let preview = client.preview_shared_layout(&ask.project.id, &request).map_err(|e| AgentError::from_server(&e).with_project(ask.project.id.clone()))?;
    let line = Line {
        subject: format!("Layout {} ({})", preview.name, preview.who_sees),
        field: preview.action.clone(),
        before: preview.replaces.join("; "),
        after: preview.settings.join("; "),
    };
    Ok(Staged {
        identity: preview.preview_sha256.clone(),
        lines: vec![line],
        warnings: vec![],
        clears_calculation: false,
        always_reviewable: true,
        details: json!({"result_revision": preview.result_revision}),
        commit: Commit::Run(commit_shared),
    })
}

fn commit_shared(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = shared_request(ask)?;
    let client = ask.project.opened.client().ok_or_else(|| AgentError::new(crate::error::Code::NotSupported, "Shared layouts are on the shared server."))?;
    let receipt = client.commit_shared_layout(&ask.project.id, &sam_commands::lan::PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(|e| AgentError::from_server(&e).with_project(ask.project.id.clone()))?;
    Ok(util::to_json(&receipt)?)
}
