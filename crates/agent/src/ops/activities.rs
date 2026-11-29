//! Area Activities: reading a project's activities, and changing one activity's fields through the reviewed
use super::edit::{commit_commands, stage_commands};
use super::util::{self, paging_properties, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Reviewed, Staged};
use crate::schema::{array, bounded_array, boolean, number, object, string};
use crate::target::{Project, Targets};
use sam_commands::Command;
use sam_domain::schedule::Hours;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "activities.list",
        area: Area::Activities,
        targets: Targets::Both,
        summary: "A project's activities, one page at a time: every input field, the name, and the calculated values of the last Schedule.",
        schema: || {
            let mut properties = Map::new();
            for (name, property) in paging_properties() {
                properties.insert(name.into(), property);
            }
            properties.insert("wbs".into(), string("Only activities of this WBS element (its WBS ID)."));
            properties.insert("ids".into(), array(string("An Activity ID."), "Only these activities."));
            properties.insert("fields".into(), array(string("A field name."), "Only these fields of each activity (id is always kept)."));
            properties.insert("calculated".into(), boolean("Include the last Schedule's calculated values (default true)."));
            object(Value::Object(properties), &[])
        },
        example: || json!({"wbs": "ROOT", "limit": 50, "fields": ["name", "duration_hours", "status", "calculated"]}),
        run: ReadRun::Project(list),
    });
    builder.read(Read {
        name: "activities.details",
        area: Area::Activities,
        targets: Targets::Both,
        summary: "The activity details of the project (activity text and detail records, as the Activity Details report lists them), one page of each list at a time.",
        schema: || {
            let mut properties = Map::new();
            for (name, property) in paging_properties() {
                properties.insert(name.into(), property);
            }
            object(Value::Object(properties), &[])
        },
        example: || json!({"limit": 50}),
        run: ReadRun::Project(details),
    });
    builder.read(Read {
        name: "activities.steps",
        area: Area::Activities,
        targets: Targets::Both,
        summary: "The activity steps of the project (every step record with its activity, weight and completion), one page at a time.",
        schema: || {
            let mut properties = Map::new();
            for (name, property) in paging_properties() {
                properties.insert(name.into(), property);
            }
            properties.insert("activity".into(), string("Only the steps of this activity (its Activity ID)."));
            object(Value::Object(properties), &[])
        },
        example: || json!({"activity": "A"}),
        run: ReadRun::Project(steps),
    });
    builder.reviewed(&UPDATE);
    builder.reviewed(&ADD);
    builder.reviewed(&DELETE);
    builder.reviewed(&DISSOLVE);
    builder.reviewed(&RENUMBER);
    builder.reviewed(&PASTE);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    wbs: Option<String>,
    #[serde(default)]
    ids: Option<Vec<String>>,
    #[serde(default)]
    fields: Option<Vec<String>>,
    #[serde(default)]
    calculated: Option<bool>,
}

fn list(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: ListRequest = parse(request)?;
    let document = project.session.document();
    let calculated: BTreeMap<&str, &BTreeMap<String, String>> = if request.calculated.unwrap_or(true) {
        project.session.state().displayed_calculation()
.map(|calculation| calculation.activities.iter().map(|row| (row.key.activity.as_str(), &row.values)).collect())
.unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    let chosen: Vec<_> = document.input.activities.iter()
.filter(|activity| request.wbs.as_ref().is_none_or(|wbs| &activity.wbs == wbs))
.filter(|activity| request.ids.as_ref().is_none_or(|ids| ids.contains(&activity.id)))
.collect();
    let (total, rows) = util::page(chosen, request.offset, request.limit);
    let rows = rows.into_iter().map(|activity| {
        let mut row = util::to_json(activity)?;
        row["name"] = document.activity_names.get(&activity.id).cloned().unwrap_or_default().into();
        if let Some(values) = calculated.get(activity.id.as_str()) {
            let shown: Map<String, Value> = values.iter()
.filter(|(field, _)| !field.starts_with("sam_"))
.map(|(field, value)| (field.clone(), Value::String(value.clone())))
.collect();
            row["calculated"] = Value::Object(shown);
        }
        Ok(util::select(row, request.fields.as_deref(), &["id"]))
    }).collect::<Result<Vec<_>, AgentError>>()?;
    Ok(json!({
        "project": project.id,
        "revision": project.revision(),
        "data_date": document.input.project.data_date,
        "total": total,
        "offset": request.offset,
        "returned": rows.len(),
        "activities": rows,
    }))
}

pub(crate) static UPDATE: Reviewed = Reviewed {
    name: "activities.update",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change one activity's ID, name, WBS, original duration or type (the fields not named keep their values), through the reviewed generic edit.",
    schema: || object(json!({
        "activity_id": string("The activity to change (its Activity ID now)."),
        "new_id": string("A new Activity ID."),
        "name": string("A new activity name."),
        "wbs": string("The WBS element to move it to (its WBS ID)."),
        "duration_hours": number("A new original duration, in hours (part hours such as 9.5 allowed)."),
        "activity_type": string("A new activity type, as SAM's commands name it (for example task_dependent, finish_milestone)."),
    }), &["activity_id"]),
    example: || json!({"activity_id": "A1010", "name": "Pour foundations", "duration_hours": 40}),
    stage: stage_update,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateRequest {
    activity_id: String,
    #[serde(default)]
    new_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    wbs: Option<String>,
    #[serde(default)]
    duration_hours: Option<Hours>,
    #[serde(default)]
    activity_type: Option<String>,
}

/// The one command activities.update stands for: `upsert_activity_precise` with the activity's current values for
/// every field the request leaves out.
pub(crate) fn update_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    let request: UpdateRequest = parse(ask.request)?;
    if request.new_id.is_none() && request.name.is_none() && request.wbs.is_none() && request.duration_hours.is_none()
        && request.activity_type.is_none()
    {
        return Err(AgentError::invalid("Name at least one field to change (new_id, name, wbs, duration_hours or activity_type)."));
    }
    let document = ask.project.session.document();
    let activity = document.input.activities.iter().find(|activity| activity.id == request.activity_id)
.ok_or_else(|| AgentError::new(Code::NotFound, format!("Project {} has no activity {}.", ask.project.id, request.activity_id)))?;
    Ok(vec![Command::UpsertActivityPrecise {
        previous_id: Some(activity.id.clone()),
        id: request.new_id.unwrap_or_else(|| activity.id.clone()),
        name: request.name.unwrap_or_else(|| document.activity_names.get(&activity.id).cloned().unwrap_or_default()),
        wbs: request.wbs.unwrap_or_else(|| activity.wbs.clone()),
        duration_hours: request.duration_hours.unwrap_or(activity.duration_hours),
        activity_type: request.activity_type,
    }])
}

fn stage_update(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let commands = update_commands(ask)?;
    let details = json!({"commands": util::to_json(&commands)?});
    stage_commands(ask, commands, details, commit_update)
}

fn commit_update(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    commit_commands(ask, update_commands(ask)?, identity)
}

// ---- Shared pieces for typed reviewed changes built on the generic edit (also used by relationships.rs and
// scheduling.rs): a request's own fields become one SAM editing command, staged and committed through edit.rs.

/// The request's own fields as the SAM command `name` (the request type's field names are the command's).
pub(crate) fn typed_command<T: DeserializeOwned + Serialize>(ask: &Ask<'_>, name: &str) -> Result<Command, AgentError> {
    let request: T = parse(ask.request)?;
    let mut body = util::to_json(&request)?;
    body["command"] = Value::String(name.to_owned());
    serde_json::from_value(body).map_err(|e| AgentError::invalid(format!("{name}: {e}")))
}

pub(crate) type Build = fn(&Ask<'_>) -> Result<Vec<Command>, AgentError>;

pub(crate) fn stage_built(ask: &Ask<'_>, build: Build, commit: crate::review::RunFn) -> Result<Staged, AgentError> {
    let commands = build(ask)?;
    let details = json!({"commands": util::to_json(&commands)?});
    stage_commands(ask, commands, details, commit)
}

pub(crate) fn commit_built(ask: &Ask<'_>, build: Build, identity: &str) -> Result<Value, AgentError> {
    commit_commands(ask, build(ask)?, identity)
}

/// Defines `$stage` and `$commit` for a typed change whose commands come from `$build`.
macro_rules! typed_change {
    ($stage:ident, $commit:ident, $build:path) => {
        fn $stage(ask: &$crate::review::Ask<'_>) -> Result<$crate::review::Staged, $crate::error::AgentError> {
            $crate::ops::activities::stage_built(ask, $build, $commit)
        }
        fn $commit(ask: &$crate::review::Ask<'_>, identity: &str) -> Result<serde_json::Value, $crate::error::AgentError> {
            $crate::ops::activities::commit_built(ask, $build, identity)
        }
    };
}
pub(crate) use typed_change;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AddRequest {
    id: String,
    name: String,
    wbs: String,
    duration_hours: Hours,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    activity_type: Option<String>,
}

pub(crate) static ADD: Reviewed = Reviewed {
    name: "activities.add",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Add one activity (ID, name, WBS element, original duration in hours and optionally its type) through the reviewed edit.",
    schema: || object(json!({
        "id": string("The new Activity ID (must not exist yet)."),
        "name": string("The activity name."),
        "wbs": string("The WBS element it belongs to (its WBS ID)."),
        "duration_hours": number("The original duration, in hours (part hours such as 9.5 allowed)."),
        "activity_type": string("An activity type as SAM's commands name it (for example task_dependent, start_milestone)."),
    }), &["id", "name", "wbs", "duration_hours"]),
    example: || json!({"id": "A1020", "name": "Erect steel", "wbs": "ROOT", "duration_hours": 80}),
    stage: stage_add,
};

fn add_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    let request: AddRequest = parse(ask.request)?;
    if ask.project.session.document().input.activities.iter().any(|activity| activity.id == request.id) {
        return Err(AgentError::invalid(format!("Project {} already has activity {}; activities.update changes an existing one.", ask.project.id, request.id)));
    }
    Ok(vec![Command::UpsertActivityPrecise {
        previous_id: None, id: request.id, name: request.name, wbs: request.wbs, duration_hours: request.duration_hours,
        activity_type: request.activity_type,
    }])
}
typed_change!(stage_add, commit_add, add_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DeleteRequest {
    id: String,
}

pub(crate) static DELETE: Reviewed = Reviewed {
    name: "activities.delete",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Delete one activity and its relationships and assignments through the reviewed edit (the Preview lists what goes).",
    schema: || object(json!({"id": string("The Activity ID to delete.")}), &["id"]),
    example: || json!({"id": "B"}),
    stage: stage_delete,
};

fn delete_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<DeleteRequest>(ask, "delete_activity")?])
}
typed_change!(stage_delete, commit_delete, delete_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DissolveRequest {
    id: String,
    #[serde(default)]
    retain_lag: bool,
}

pub(crate) static DISSOLVE: Reviewed = Reviewed {
    name: "activities.dissolve",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Dissolve one activity (SAM's Dissolve): delete it and reconnect each of its predecessors to each of its successors.",
    schema: || object(json!({
        "id": string("The Activity ID to dissolve."),
        "retain_lag": boolean("Give each new link the sum of the two old lags (default false: zero lag)."),
    }), &["id"]),
    example: || json!({"id": "A", "retain_lag": false}),
    stage: stage_dissolve,
};

fn dissolve_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<DissolveRequest>(ask, "dissolve_activity")?])
}
typed_change!(stage_dissolve, commit_dissolve, dissolve_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    original: String,
    proposed: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RenumberRequest {
    rows: Vec<Row>,
}

fn row_schema() -> Value {
    object(json!({
        "original": string("An existing Activity ID."),
        "proposed": string("The Activity ID it becomes."),
    }), &["original", "proposed"])
}

pub(crate) static RENUMBER: Reviewed = Reviewed {
    name: "activities.renumber",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Renumber activities (SAM's Renumber Activity IDs): each row gives an activity's current ID and the ID it becomes; the Preview lists every ID that changes.",
    schema: || object(json!({"rows": bounded_array(row_schema(), 1, 1000, "The IDs to change, original then proposed.")}), &["rows"]),
    example: || json!({"rows": [{"original": "A", "proposed": "A100"}]}),
    stage: stage_renumber,
};

fn renumber_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<RenumberRequest>(ask, "renumber_activities")?])
}
typed_change!(stage_renumber, commit_renumber, renumber_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PasteRequest {
    ids: Vec<String>,
    #[serde(default)]
    cut: bool,
    wbs: String,
    rows: Vec<Row>,
    #[serde(default)]
    options: Map<String, Value>,
}

pub(crate) static PASTE: Reviewed = Reviewed {
    name: "activities.paste",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Copy (or cut) activities into a WBS element (SAM's Copy, Cut and Paste): rows give each source activity's new ID; options choose what is carried along.",
    schema: || object(json!({
        "ids": array(string("A source Activity ID."), "The activities to copy or move."),
        "cut": boolean("True moves them (Cut and Paste); default false copies."),
        "wbs": string("The WBS element they are pasted into (its WBS ID)."),
        "rows": bounded_array(row_schema(), 1, 1000, "Each source activity (original) and the new Activity ID (proposed)."),
        "options": object(json!({
            "relationships": boolean("Copy relationships."),
            "only_between": boolean("Only relationships between the copied activities."),
            "resources": boolean("Copy resource assignments."),
            "assignment_codes": boolean("Copy assignment codes."),
            "activity_codes": boolean("Copy activity codes."),
            "expenses": boolean("Copy expenses."),
            "steps": boolean("Copy steps."),
            "specifications": boolean("Copy specifications."),
            "attributes": boolean("Copy attributes."),
            "documents": boolean("Copy documents."),
            "risks": boolean("Copy risks."),
        }), &[]),
    }), &["ids", "wbs", "rows"]),
    example: || json!({"ids": ["A"], "wbs": "ROOT", "rows": [{"original": "A", "proposed": "A2"}], "options": {"relationships": true}}),
    stage: stage_paste,
};

fn paste_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<PasteRequest>(ask, "paste_activities")?])
}
typed_change!(stage_paste, commit_paste, paste_commands);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DetailsRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
}

fn details(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: DetailsRequest = parse(request)?;
    let report = sam_domain::activity_details::report(project.session.document()).map_err(AgentError::from_command)?;
    let mut value = util::to_json(&report)?;
    let mut largest = 0;
    if let Some(object) = value.as_object_mut() {
        for (_, list) in object.iter_mut() {
            if let Value::Array(rows) = list {
                largest = largest.max(rows.len());
                let (_, page) = util::page(std::mem::take(rows), request.offset, request.limit);
                *rows = page;
            }
        }
    }
    Ok(json!({"project": project.id, "revision": project.revision(), "offset": request.offset, "largest_list": largest, "details": value}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepsRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    activity: Option<String>,
}

fn steps(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: StepsRequest = parse(request)?;
    let records = util::to_json(&project.session.document().activity_steps)?;
    let rows: Vec<Value> = match records {
        Value::Array(rows) => rows,
        other => vec![other],
    };
    let rows: Vec<Value> = rows.into_iter()
.filter(|row| request.activity.as_ref().is_none_or(|id| row.get("activity_id").and_then(Value::as_str) == Some(id)))
.collect();
    let (total, page) = util::page(rows, request.offset, request.limit);
    Ok(json!({"project": project.id, "revision": project.revision(), "total": total, "offset": request.offset, "returned": page.len(), "steps": page}))
}
