//! agentops2 with the reads and the reviewed change the command line already has. `calendars.change` stages through
//! `calendars::stage_with_source` (the one `workspace preview-calendars` calls) and on the shared server through its
//! reviewed calendar route.
//!
//! `calendars.global_change` is the project-less reviewed change of the workspace's global calendar catalog
//! (`workspace preview-global-calendar`, local workspaces only: the shared server's company calendars are
//! administration). A calendar copy from another saved project saves that project's revision pin with it.
use super::resources::{changes_schema, family_ops};
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Line, Reviewed, ReviewedTarget, Staged, TargetAsk};
use crate::schema::{boolean, integer, object, one_of, open_object, string};
use crate::target::{Opened, Project, Targets};
use sam_commands::lan::ProjectRevision;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "calendars.list",
        area: Area::Calendars,
        targets: Targets::Both,
        summary: "A project's calendars (its default calendar and the additional ones): working week, shifts, exceptions and duration conversions.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(calendars),
    });
    builder.read(Read {
        name: "calendars.used_by",
        area: Area::Calendars,
        targets: Targets::Both,
        summary: "What in a project uses one calendar: the project default, activities, resources and other calendars.",
        schema: || object(json!({"calendar_id": string("The calendar to look up (its Calendar ID).")}), &["calendar_id"]),
        example: || json!({"calendar_id": "STD"}),
        run: ReadRun::Project(used_by),
    });
    builder.read(Read {
        name: "calendars.convert",
        area: Area::Calendars,
        targets: Targets::Both,
        summary: "Converts one duration, lag or units value to hours with a calendar's conversion factors, as the project would. Writes nothing.",
        schema: || object(json!({
            "calendar_id": string("The calendar whose conversion factors apply."),
            "quantity": one_of(&["duration", "lag", "units"], "What the value is."),
            "value": string("The value as typed, for example 2d or 3w."),
        }), &["calendar_id", "quantity", "value"]),
        example: || json!({"calendar_id": "STD", "quantity": "duration", "value": "2d"}),
        run: ReadRun::Project(convert),
    });
    builder.read(Read {
        name: "calendars.global_list",
        area: Area::Calendars,
        targets: Targets::Local,
        summary: "The workspace's global and resource calendar catalog: each calendar with its revision and the projects bound to it.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(global_list),
    });
    builder.read(Read {
        name: "calendars.global_get",
        area: Area::Calendars,
        targets: Targets::Local,
        summary: "One calendar of the workspace's global and resource calendar catalog, with its revision and the projects bound to it.",
        schema: || object(json!({"calendar_id": string("The catalog calendar's ID.")}), &["calendar_id"]),
        example: || json!({"calendar_id": "CORP"}),
        run: ReadRun::Target(global_get),
    });
    builder.read(Read {
        name: "calendars.catalog_used_by",
        area: Area::Calendars,
        targets: Targets::Local,
        summary: "What in the workspace's projects uses one catalog calendar.",
        schema: || object(json!({"calendar_id": string("The catalog calendar's ID.")}), &["calendar_id"]),
        example: || json!({"calendar_id": "CORP"}),
        run: ReadRun::Target(catalog_used_by),
    });
    builder.reviewed(&CALENDARS_CHANGE);
    builder.reviewed_target(&GLOBAL_CALENDAR_CHANGE);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoFields {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CalendarId {
    calendar_id: String,
}

fn calendars(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let input = &project.session.document().input;
    let rows: Vec<&sam_domain::schedule::Calendar> = input.calendars().collect();
    Ok(json!({
        "project": project.id, "revision": project.revision(),
        "project_calendar": input.calendar.id,
        "calendars": util::to_json(&rows)?,
    }))
}

fn used_by(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: CalendarId = parse(request)?;
    let document = project.session.document();
    if document.input.calendar_by_id(&request.calendar_id).is_none() {
        return Err(AgentError::new(Code::NotFound, format!("Project {} has no calendar {}.", project.id, request.calendar_id)));
    }
    let usage = sam_commands::calendars::used_by(document, &request.calendar_id);
    Ok(json!({"project": project.id, "revision": project.revision(), "calendar_id": request.calendar_id, "used_by": util::to_json(&usage)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConvertRequest {
    calendar_id: String,
    quantity: sam_commands::calendars::Quantity,
    value: String,
}

fn convert(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: ConvertRequest = parse(request)?;
    let current = ProjectRevision { revision: project.revision(), state: project.session.state().clone() };
    let conversion = sam_commands::calendars::convert(&current, &sam_commands::calendars::ConversionRequest {
        expected_revision: project.revision(),
        calendar_id: request.calendar_id,
        quantity: request.quantity,
        value: request.value,
    }).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "conversion": util::to_json(&conversion)?}))
}

fn catalog_store(opened: &Opened) -> Result<&sam_storage::Workspace, AgentError> {
    opened.store().ok_or_else(|| AgentError::new(Code::NotSupported, "The global calendar catalog is read from a local workspace."))
}

fn catalog_row(id: &str, calendar: &sam_storage::GlobalCalendar) -> Value {
    json!({"calendar_id": id, "revision": calendar.revision, "calendar": calendar.calendar, "bindings": calendar.bindings})
}

fn global_list(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let rows: Vec<Value> = catalog_store(opened)?.global_calendars().map_err(AgentError::from_storage)?
.into_iter().filter(|(_, calendar)| calendar.calendar.is_some()).map(|(id, calendar)| catalog_row(&id, &calendar)).collect();
    Ok(json!({"calendars": rows}))
}

fn global_get(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let request: CalendarId = parse(request)?;
    let calendar = catalog_store(opened)?.global_calendar(&request.calendar_id).map_err(AgentError::from_storage)?
.ok_or_else(|| AgentError::new(Code::NotFound, format!("No global calendar {}.", request.calendar_id)))?;
    Ok(json!({"calendar": catalog_row(&request.calendar_id, &calendar)}))
}

fn catalog_used_by(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let request: CalendarId = parse(request)?;
    let usage = sam_commands::calendars::catalog_used_by(catalog_store(opened)?, &request.calendar_id).map_err(AgentError::from_command)?;
    Ok(json!({"calendar_id": request.calendar_id, "used_by": util::to_json(&usage)?}))
}

// ---- calendars.change ----

pub(crate) static CALENDARS_CHANGE: Reviewed = Reviewed {
    name: "calendars.change",
    area: Area::Calendars,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's calendars through the reviewed calendar route: add, update, copy or delete a calendar, change the week and conversion factors, assign a calendar to an activity or a resource (the changes `workspace preview-calendars` takes).",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::calendars::Request>("The calendar changes: add_calendar, calendar_update, copy_calendar, copy_project_calendar, weekly_calendar, delete_calendar, assign_activity_calendar, assign_resource_calendar, calendar_conversions or assigned_calendar_conversions. A calendar looks as calendars.list shows it: weekday 1 is Monday, work_intervals are [[\"08:00\", \"12:00\"], ...], and a day of its own is an exception {\"kind\": \"sam_dated_override_v1\", \"date\": \"2026-11-26\", \"work_intervals\": []} (empty: no work)."),
        "schedule": boolean("Schedule the project in the same step (default false; a calendar change schedules automatically when the project's settings say so)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "assign_activity_calendar", "activity_id": "A1010", "calendar_id": "STD"}]}),
    stage: stage_calendars,
};

family_ops!(stage_calendars_family, commit_calendars, sam_commands::calendars::Request,
    |_: &Ask<'_>, base: ProjectRevision, request: &sam_commands::calendars::Request|
        sam_commands::calendars::stage_with_source(base, request, None),
    preview_calendars, commit_calendars);

/// A local copy from another saved project is staged and saved with that project's revision pin
/// (`preview_workspace` / `commit_workspace`, the pair `workspace preview-calendars` / `commit-calendars` use);
/// everything else goes through the family route (local copy, or the shared server's reviewed route).
fn stage_calendars(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request: sam_commands::calendars::Request = super::resources::family_request(ask)?;
    let from_other = request.copy_source().is_some_and(|pin| pin.project_id != ask.project.id);
    match &ask.project.opened {
        Opened::Local { store, .. } if from_other => {
            let preview = sam_commands::calendars::preview_workspace(store, &ask.project.id, &request).map_err(AgentError::from_command)?;
            let staged = sam_commands::Session::from_persisted_state(preview.project.state, preview.project.revision).map_err(AgentError::from_command)?;
            let source = request.copy_source().map(|pin| pin.project_id.clone());
            Staged::server(&ask.project.session, &staged, vec![], preview.preview_sha256, commit_other_project_copy, json!({"source_project": source}))
        }
        _ => stage_calendars_family(ask),
    }
}

fn commit_other_project_copy(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request: sam_commands::calendars::Request = super::resources::family_request(ask)?;
    let Opened::Local { path, .. } = &ask.project.opened else {
        return Err(AgentError::new(Code::Internal, "A copy from another project commits locally."));
    };
    let saved = sam_commands::calendars::commit_workspace(path, &ask.project.id, &request, identity).map_err(AgentError::from_command)?;
    Ok(json!({"saved_revision": saved.revision}))
}

// ---- calendars.global_change: the workspace's global and resource calendar catalog (project-less) ----

pub(crate) static GLOBAL_CALENDAR_CHANGE: ReviewedTarget = ReviewedTarget {
    name: "calendars.global_change",
    area: Area::Calendars,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Create, change, copy or delete one calendar of the workspace's global and resource calendar catalog, with the bindings of the projects that use it, saved only if the catalog and those projects are still at the revisions read (the request `workspace preview-global-calendar` takes).",
    schema: || object(json!({
        "calendar_id": string("The catalog calendar's ID."),
        "expected_catalog_revision": integer("The calendar's catalog revision read now (0 to create)."),
        "calendar": {"type": ["object", "null"], "description": "The calendar definition (as calendars.global_get shows it); null deletes the calendar (bindings must then be empty)."},
        "copy": open_object(json!({}), &[], "Copy a project calendar into the catalog: {source: {project_id, expected_revision, calendar_id}, destination_type}."),
        "bindings": open_object(json!({}), &[], "Project ID to the calendar ID it is bound to after the change (every bound project named explicitly)."),
        "expected_revisions": open_object(json!({}), &[], "Project ID to the revision read now, for every project the change touches."),
        "schedule": boolean("Schedule the bound projects in the same step (default false)."),
    }), &["calendar_id", "expected_catalog_revision", "calendar", "bindings", "expected_revisions"]),
    example: || json!({"calendar_id": "CORP", "expected_catalog_revision": 0, "calendar": null, "bindings": {}, "expected_revisions": {}}),
    stage: stage_global_calendar,
};

fn catalog_request(ask: &TargetAsk<'_>) -> Result<sam_commands::calendars::CatalogRequest, AgentError> {
    parse(ask.request)
}

fn stage_global_calendar(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let store = ask.opened.store().ok_or_else(|| AgentError::new(Code::NotSupported, "The global calendar catalog changes in a local workspace."))?;
    let request = catalog_request(ask)?;
    let staged = sam_commands::calendars::stage_catalog(store, &request).map_err(AgentError::from_command)?;
    let subject = format!("Global calendar {}", request.calendar_id);
    let mut lines: Vec<Line> = match &staged.preview {
        Value::Object(fields) => fields.iter().map(|(field, value)| Line {
            subject: subject.clone(), field: field.clone(), before: String::new(), after: value.to_string(),
        }).collect(),
        other => vec![Line { subject: subject.clone(), field: "change".into(), before: String::new(), after: other.to_string() }],
    };
    if lines.is_empty() {
        lines.push(Line { subject, field: "change".into(), before: String::new(), after: "no field".into() });
    }
    Ok(Staged::target(staged.preview_sha256, lines, vec![], json!({"projects_written": staged.sessions.len()}), commit_global_calendar))
}

fn commit_global_calendar(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = catalog_request(ask)?;
    let Opened::Local { path, .. } = ask.opened else {
        return Err(AgentError::new(Code::NotSupported, "The global calendar catalog changes in a local workspace."));
    };
    sam_commands::calendars::commit_catalog(path, &request, identity).map_err(AgentError::from_command)
}
