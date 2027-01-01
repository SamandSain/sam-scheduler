//! Area Baselines: reading baselines, comparing a slot with the current schedule, baseline planned value, and the
//! reviewed baseline maintenance (capture, assign, copy, update, rename, remove, import), staged through the
//! family's own route (`sam_commands::baseline_network::stage`, the one `workspace preview-baselines` /
//! `commit-baselines` and the shared server's baseline-maintenance route use). The core computes the lines and saves.
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Reviewed, Staged};
use crate::schema::{bounded_array, object, one_of, open_object, string};
use crate::takes;
use crate::target::{Opened, Project, Targets};
use sam_commands::baseline_network::{self, Change};
use sam_commands::lan::{PreviewCommit, ProjectRevision};
use sam_domain::baselines::BaselineSlot;
use serde::Deserialize;
use serde_json::{Value, json};

const SLOTS: [&str; 4] = ["project", "primary", "secondary", "tertiary"];

pub(crate) static CHANGE: Reviewed = Reviewed {
    name: "baselines.change",
    area: Area::Baselines,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Maintain baselines: capture the current schedule, assign a baseline to a slot, copy, update, rename, remove or import baselines, staged together and reviewed.",
    schema: || object(json!({
        "changes": bounded_array(
            open_object(json!({"command": string(
                "capture {name} (first and only capture) | assign {slot: project|primary|secondary|tertiary, selection: {source: current|snapshot|captured|copied|replaced, id? (with snapshot)}} | remove {id} | copy {source_id, name?} | update {id, options?} (first change) | rename {id, name} | import_from_source (first change) | import_selected {names} (first change)")}), &["command"],
                "One baseline change; its other fields are the command's own (checked strictly)."),
            1, 32, "The changes, applied in order as one reviewed step (1 to 32)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "capture", "name": "Contract baseline"}]}),
    stage,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "baselines.list",
        area: Area::Baselines,
        targets: Targets::Both,
        summary: "The project's saved baselines (ID, name, data date, activity count, the slots each fills) and which baseline each slot uses now.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(list),
    });
    builder.read(Read {
        name: "baselines.compare",
        area: Area::Baselines,
        targets: Targets::Both,
        summary: "Compare the current schedule with the baseline in one slot: activities, dates, durations and logic that differ (read only).",
        schema: || object(json!({"slot": one_of(&SLOTS, "The baseline slot to compare with.")}), &["slot"]),
        example: || json!({"slot": "primary"}),
        run: ReadRun::Project(compare),
    });
    builder.read(Read {
        name: "baselines.planned_value",
        area: Area::Baselines,
        targets: Targets::Both,
        summary: "Resource planned value of the activities at a data date over one saved baseline: budget and planned value per activity (read only).",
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
struct Empty {}

fn list(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let session = &project.session;
    Ok(json!({
        "project": project.id,
        "revision": project.revision(),
        "baselines": util::to_json(&session.list_baselines())?,
        "assignments": util::to_json(&session.state().baseline_assignments)?,
        "unassigned_slot": "current_project",
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareRequest {
    slot: String,
}

fn compare(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: CompareRequest = parse(request)?;
    let slot = match request.slot.as_str() {
        "project" => BaselineSlot::Project,
        "primary" => BaselineSlot::Primary,
        "secondary" => BaselineSlot::Secondary,
        "tertiary" => BaselineSlot::Tertiary,
        other => return Err(AgentError::invalid(format!("Baseline slot {other} is not project, primary, secondary or tertiary."))),
    };
    let comparison = project.session.compare_baseline(slot).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "slot": request.slot, "comparison": util::to_json(&comparison)?}))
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
    let report = project.session.planned_value(&asked).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "report": util::to_json(&report)?}))
}

/// The family's request for this ask: the changes parsed strictly.
fn request_of(ask: &Ask<'_>) -> Result<baseline_network::Request, AgentError> {
    let changes = ask.request.get("changes").and_then(Value::as_array).cloned().unwrap_or_default();
    let changes = changes.into_iter().enumerate().map(|(index, change)| {
        serde_json::from_value::<Change>(change.clone()).map_err(|e| AgentError::invalid(format!("changes[{index}]: {e}{}", takes::instead::<Change>(&change))))
    }).collect::<Result<Vec<_>, _>>()?;
    let mut request = baseline_network::Request { expected_revision: ask.expected_revision, changes };
    request.set_match_mode(ask.project.session.baseline_match_mode());
    Ok(request)
}

fn stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request = request_of(ask)?;
    match &ask.project.opened {
        Opened::Local { .. } => {
            let current = ProjectRevision { revision: ask.project.revision(), state: ask.project.session.state().clone() };
            let (staged, report) = baseline_network::stage(current, &request).map_err(AgentError::from_command)?;
            let mut result = Staged::copy(&ask.project.session, staged, vec![], json!({"baseline_report": util::to_json(&report)?}))?;
            if result.lines.is_empty() {
                result.lines = report_lines(&report);
            }
            Ok(result)
        }
        Opened::Shared { client, .. } => {
            let preview = client.preview_baselines(&ask.project.id, &request).map_err(|e| AgentError::from_server(&e))?;
            let staged = sam_commands::Session::from_persisted_state(preview.project.state, preview.project.revision)
.map_err(AgentError::from_command)?;
            let details = json!({"baseline_report": util::to_json(&preview.baseline_report)?});
            let mut result = Staged::server(&ask.project.session, &staged, vec![], preview.preview_sha256, commit_shared, details)?;
            if result.lines.is_empty() {
                result.lines = report_lines(&preview.baseline_report);
            }
            Ok(result)
        }
    }
}

/// r19: baselines are kept beside the project document, so a document comparison finds nothing to list for a capture, copy, removal
/// or import; the review lists what the baseline report says changed.
fn report_lines(report: &baseline_network::Report) -> Vec<crate::review::Line> {
    let line = |subject: String, field: &str, after: String| crate::review::Line { subject, field: field.into(), before: String::new(), after };
    let mut lines = Vec::new();
    for (ids, field) in [(report.captured_id.iter().cloned().collect::<Vec<_>>(), "Captured"), (report.copied_ids.clone(), "Copied"), (report.imported_ids.clone(), "Imported"), (report.removed_ids.clone(), "Removed")] {
        for id in ids {
            lines.push(line(format!("Baseline {id}"), field, "yes".into()));
        }
    }
    for replacement in &report.replaced {
        lines.push(line(format!("Baseline {}", replacement.from), "Replaced by", replacement.to.clone()));
    }
    lines
}

fn commit_shared(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = request_of(ask)?;
    let client = ask.project.opened.client().ok_or_else(|| AgentError::new(Code::Internal, "No shared server client."))?;
    let saved = client.commit_baselines(&ask.project.id, &PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(|e| AgentError::from_server(&e))?;
    Ok(json!({"saved_revision": saved.revision}))
}
