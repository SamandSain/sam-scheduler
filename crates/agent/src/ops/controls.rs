//! agentops2 with the reads and the reviewed changes the command line already has; each change stages through the
//! family's own `stage` (the one `workspace preview-controls` / `preview-risks` / `preview-thresholds` /
//! `preview-global-change` / `preview-reflection` call) and on the shared server through its reviewed route.
use super::resources::{changes_schema, family_ops};
use super::util::{self, parse};
use crate::error::AgentError;
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Reviewed, Staged};
use crate::schema::{boolean, object, one_of};
use crate::target::{Opened, Project, Targets};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "issues.list",
        area: Area::Controls,
        targets: Targets::Both,
        summary: "A project's issues (title, status, priority, owner, linked activities).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(issues),
    });
    builder.read(Read {
        name: "risks.list",
        area: Area::Controls,
        targets: Targets::Both,
        summary: "A project's risks and its risk matrix (the risks report).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(risks),
    });
    builder.read(Read {
        name: "controls.report",
        area: Area::Controls,
        targets: Targets::Both,
        summary: "The controls report: the project compared with one baseline slot, and the issues.",
        schema: || object(json!({
            "slot": one_of(&["project", "primary", "secondary", "tertiary"], "The baseline slot to compare with."),
        }), &["slot"]),
        example: || json!({"slot": "project"}),
        run: ReadRun::Project(controls),
    });
    builder.read(Read {
        name: "thresholds.report",
        area: Area::Controls,
        targets: Targets::Both,
        summary: "A project's thresholds and the results of the last threshold check.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(thresholds),
    });
    builder.read(Read {
        name: "global_change.report",
        area: Area::Controls,
        targets: Targets::Both,
        summary: "A project's Global Change rules, their planned rows and the history of applications.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(global_change),
    });
    builder.read(Read {
        name: "reflections.report",
        area: Area::Controls,
        targets: Targets::Both,
        summary: "A project's reflection (what-if copy) state: the active reflection and its changes against the source.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(reflections),
    });
    builder.reviewed(&CONTROLS_CHANGE);
    builder.reviewed(&RISKS_CHANGE);
    builder.reviewed(&THRESHOLDS_CHANGE);
    builder.reviewed(&GLOBAL_CHANGE_CHANGE);
    builder.reviewed(&REFLECTIONS_CHANGE);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoFields {}

fn issues(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "records": util::to_json(&project.session.document().project_issues)?}))
}

fn risks(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::risk_network::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "risks": report}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlsRequest {
    slot: String,
}

fn controls(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: ControlsRequest = parse(request)?;
    let slot = serde_json::from_value(Value::String(request.slot)).map_err(|e| AgentError::invalid(format!("slot: {e}")))?;
    let report = sam_commands::controls_network::report(&project.session, slot).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "controls": report}))
}

fn thresholds(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::thresholds::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "thresholds": report}))
}

fn global_change(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::global_change::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "global_change": report}))
}

fn reflections(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::reflections::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "reflections": report}))
}

// ---- controls.change: issues and baseline assignment ----

pub(crate) static CONTROLS_CHANGE: Reviewed = Reviewed {
    name: "controls.change",
    area: Area::Controls,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's issues and baseline assignments through the reviewed controls route: save or remove an issue, assign a baseline to the project, primary, secondary or tertiary slot.",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::controls_network::Request>("The controls changes: save_issue, remove_issue or assign_baseline."),
        "comparison_slot": one_of(&["project", "primary", "secondary", "tertiary"], "The slot the Preview compares with (default project)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "remove_issue", "id": "ISS-1"}]}),
    stage: stage_controls,
};

family_ops!(stage_controls, commit_controls, sam_commands::controls_network::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::controls_network::Request| sam_commands::controls_network::stage(base, request),
    preview_controls, commit_controls);

// ---- risks.change ----

pub(crate) static RISKS_CHANGE: Reviewed = Reviewed {
    name: "risks.change",
    area: Area::Controls,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's risks through the reviewed risk route: save or remove a risk, save the risk matrix.",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::risk_network::Request>("The risk changes: save_risk, remove_risk or save_risk_matrix."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "remove_risk", "id": "RISK-1"}]}),
    stage: stage_risks,
};

family_ops!(stage_risks, commit_risks, sam_commands::risk_network::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::risk_network::Request| sam_commands::risk_network::stage(base, request),
    preview_risks, commit_risks);

// ---- thresholds.change ----

pub(crate) static THRESHOLDS_CHANGE: Reviewed = Reviewed {
    name: "thresholds.change",
    area: Area::Controls,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's thresholds through the reviewed threshold route: save or remove a threshold, run the threshold check (which writes the issues it finds).",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::thresholds::Request>("The threshold changes: save_threshold, remove_threshold, check_thresholds or undo_latest."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "remove_threshold", "id": "TH-1"}]}),
    stage: stage_thresholds,
};

family_ops!(stage_thresholds, commit_thresholds, sam_commands::thresholds::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::thresholds::Request| sam_commands::thresholds::stage(base, request),
    preview_thresholds, commit_thresholds);

// ---- global_change.change ----

pub(crate) static GLOBAL_CHANGE_CHANGE: Reviewed = Reviewed {
    name: "global_change.change",
    area: Area::Controls,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project through Global Change: save or remove a rule, apply a rule or a specification to the rows it plans (the Preview lists every value that changes), undo an application.",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::global_change::Request>("The Global Change steps: save_rule, remove_rule, apply_rule, apply_specification, undo_application or clear_undo_history."),
        "schedule": boolean("Schedule the project in the same step (default false)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "remove_rule", "id": "RULE-1"}]}),
    stage: stage_global_change,
};

family_ops!(stage_global_change_family, commit_global_change, sam_commands::global_change::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::global_change::Request|
        sam_commands::global_change::stage(base, request).map(|(session, _)| session),
    preview_global_change, commit_global_change);

/// A local request that applies a specification pinned to a planner profile is checked against the saved profiles
/// and saved with its pins (`save_project_with_specifications`), as `workspace commit-global-change` does; every
/// other request goes through the family route (local copy, or the shared server, which checks the pins itself).
fn stage_global_change(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request: sam_commands::global_change::Request = super::resources::family_request(ask)?;
    match &ask.project.opened {
        Opened::Local { store, .. } if !request.pinned_specifications().is_empty() => {
            store.planner_profiles().and_then(|profiles| profiles.check_specifications(&request.pinned_specifications()))
.map_err(AgentError::from_command)?;
            let (session, operations) = sam_commands::global_change::stage(super::resources::base_revision(ask), &request)
.map_err(AgentError::from_command)?;
            let preview = sam_commands::global_change::preview(&session, operations).map_err(AgentError::from_command)?;
            let count = request.pinned_specifications().len();
            Staged::server(&ask.project.session, &session, vec![], preview.preview_sha256, commit_pinned_global_change, json!({"pinned_specifications": count}))
        }
        _ => stage_global_change_family(ask),
    }
}

fn commit_pinned_global_change(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request: sam_commands::global_change::Request = super::resources::family_request(ask)?;
    let pins = request.pinned_specifications();
    let (session, operations) = sam_commands::global_change::stage(super::resources::base_revision(ask), &request).map_err(AgentError::from_command)?;
    let preview = sam_commands::global_change::preview(&session, operations).map_err(AgentError::from_command)?;
    if preview.preview_sha256 != identity {
        return Err(AgentError::new(crate::error::Code::PreviewMismatch, "The Global Change preview changed. Nothing was written; Preview again."));
    }
    let mut store = ask.project.opened.writable_store()?;
    store.planner_profiles().and_then(|profiles| profiles.check_specifications(&pins)).map_err(AgentError::from_command)?;
    let revision = store.save_project_with_specifications(session.revision(), session.state(), session.dirty(), &pins)
.map_err(AgentError::from_storage)?;
    Ok(json!({"saved_revision": revision}))
}

// ---- reflections.change ----

pub(crate) static REFLECTIONS_CHANGE: Reviewed = Reviewed {
    name: "reflections.change",
    area: Area::Controls,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's reflection (what-if copy) through the reviewed reflection route: create, edit, merge back into the source (with an explicit rule for each conflict), undo a merge or discard.",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::reflections::Request>("The reflection steps: create_reflection, edit_reflection, merge_reflection, undo_merge or discard_reflection."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "create_reflection", "id": "WHATIF-1", "name": "Crane delay what-if"}]}),
    stage: stage_reflections,
};

family_ops!(stage_reflections, commit_reflections, sam_commands::reflections::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::reflections::Request| sam_commands::reflections::stage(base, request),
    preview_reflection, commit_reflection);
