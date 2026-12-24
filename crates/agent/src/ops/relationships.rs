//! Area Relationships: reading a project's relationships, tracing logic, and the reviewed changes (add, set, unlink,
//! unlink activities), each staged through the reviewed edit (edit.rs) so the core checks and saves.
use super::activities::{typed_change, typed_command};
use super::util::{self, paging_properties, parse};
use crate::error::AgentError;
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::Reviewed;
use crate::schema::{array, bounded_integer, integer, object, one_of, string};
use crate::target::{Project, Targets};
use sam_commands::Command;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "relationships.list",
        area: Area::Relationships,
        targets: Targets::Both,
        summary: "A project's relationships (predecessor, successor, type, lag in hours), one page at a time, optionally those of one activity.",
        schema: || {
            let mut properties = Map::new();
            for (name, property) in paging_properties() {
                properties.insert(name.into(), property);
            }
            properties.insert("activity".into(), string("Only the relationships this activity is the predecessor or successor of."));
            object(Value::Object(properties), &[])
        },
        example: || json!({"activity": "A1010"}),
        run: ReadRun::Project(list),
    });
    builder.read(Read {
        name: "relationships.trace",
        area: Area::Relationships,
        targets: Targets::Both,
        summary: "Trace Logic: the activity's predecessors and successors out to the chosen number of levels each way (default 1 and 1), as the Trace Logic shows them.",
        schema: || object(json!({
            "activity": string("The Activity ID to trace from."),
            "predecessor_levels": bounded_integer("Levels of predecessors to follow (0 to 255; default 1).", 0, 255),
            "successor_levels": bounded_integer("Levels of successors to follow (0 to 255; default 1).", 0, 255),
        }), &["activity"]),
        example: || json!({"activity": "A1010", "predecessor_levels": 2, "successor_levels": 2}),
        run: ReadRun::Project(trace),
    });
    builder.read(Read {
        name: "relationships.loops",
        area: Area::Relationships,
        targets: Targets::Both,
        summary: "Circular Relationships: every loop that keeps the project from being scheduled, in order, with the one relationship to delete and why. Delete it with relationships.unlink.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(loops),
    });
    builder.read(Read {
        name: "relationships.driving_path",
        area: Area::Relationships,
        targets: Targets::Both,
        summary: "Trace Driving Path: what drives an unfinished activity and what it drives, each activity with its relative float (0 is driving), from the last Schedule.",
        schema: || object(json!({
            "activity": string("The Activity ID to trace from."),
            "back": json!({"type": "boolean", "description": "What drives it (default true)."}),
            "forward": json!({"type": "boolean", "description": "What it drives (default true)."}),
            "near_hours": bounded_integer("Also list activities within this many working hours of driving (default 0).", 0, 24000),
        }), &["activity"]),
        example: || json!({"activity": "A1010", "near_hours": 40}),
        run: ReadRun::Project(driving_path),
    });
    builder.reviewed(&ADD);
    builder.reviewed(&SET);
    builder.reviewed(&UNLINK);
    builder.reviewed(&UNLINK_ACTIVITIES);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    activity: Option<String>,
}

fn list(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: ListRequest = parse(request)?;
    let document = project.session.document();
    let chosen: Vec<_> = document.input.relationships.iter()
.filter(|link| request.activity.as_ref().is_none_or(|id| &link.predecessor == id || &link.successor == id))
.collect();
    let (total, rows) = util::page(chosen, request.offset, request.limit);
    let rows = rows.into_iter().map(|link| util::to_json(link)).collect::<Result<Vec<_>, _>>()?;
    Ok(json!({
        "project": project.id,
        "revision": project.revision(),
        "total": total,
        "offset": request.offset,
        "returned": rows.len(),
        "relationships": rows,
        "external_relationships": document.interproject_relationships.len(),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TraceRequest {
    activity: String,
    #[serde(default)]
    predecessor_levels: Option<u8>,
    #[serde(default)]
    successor_levels: Option<u8>,
}

fn trace(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: TraceRequest = parse(request)?;
    let default = sam_commands::trace_logic::Options::default();
    let options = sam_commands::trace_logic::Options {
        predecessor_levels: request.predecessor_levels.unwrap_or(default.predecessor_levels),
        successor_levels: request.successor_levels.unwrap_or(default.successor_levels),
    };
    let report = sam_commands::trace_logic::trace(project.session.state(), &request.activity, &options)
.map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "trace": util::to_json(&report)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoopsRequest {}

fn loops(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let LoopsRequest {} = parse(request)?;
    let found = sam_commands::circular::find(project.session.state());
    Ok(json!({"project": project.id, "revision": project.revision(), "circular_relationships": util::to_json(&found)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DrivingRequest {
    activity: String,
    #[serde(default)]
    back: Option<bool>,
    #[serde(default)]
    forward: Option<bool>,
    #[serde(default)]
    near_hours: i64,
}

fn driving_path(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: DrivingRequest = parse(request)?;
    let traced = sam_commands::driving_path::trace(project.session.state(), &sam_commands::driving_path::Request {
        activity_id: request.activity,
        back: request.back.unwrap_or(true),
        forward: request.forward.unwrap_or(true),
        near_minutes: request.near_hours.clamp(0, 24_000) * 60,
    }).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "driving_path": util::to_json(&traced)?}))
}

const TYPES: [&str; 4] = ["FS", "SS", "FF", "SF"];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AddRequest {
    predecessor: String,
    successor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relationship_type: Option<String>,
    #[serde(default)]
    lag_hours: i32,
}

pub(crate) static ADD: Reviewed = Reviewed {
    name: "relationships.add",
    area: Area::Relationships,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Add one relationship between two activities (type FS, SS, FF or SF; lag in whole hours) through the reviewed edit.",
    schema: || object(json!({
        "predecessor": string("The predecessor's Activity ID."),
        "successor": string("The successor's Activity ID."),
        "relationship_type": one_of(&TYPES, "The relationship type (default FS)."),
        "lag_hours": integer("The lag in whole hours; negative is a lead (default 0)."),
    }), &["predecessor", "successor"]),
    example: || json!({"predecessor": "A", "successor": "B", "relationship_type": "SS", "lag_hours": 8}),
    stage: stage_add,
};

fn add_commands(ask: &crate::review::Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<AddRequest>(ask, "add_relationship")?])
}
typed_change!(stage_add, commit_add, add_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SetRequest {
    predecessor: String,
    successor: String,
    relationship_type: String,
    #[serde(default)]
    lag_hours: i32,
}

pub(crate) static SET: Reviewed = Reviewed {
    name: "relationships.set",
    area: Area::Relationships,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change the type and lag of an existing relationship between two activities through the reviewed edit.",
    schema: || object(json!({
        "predecessor": string("The predecessor's Activity ID."),
        "successor": string("The successor's Activity ID."),
        "relationship_type": one_of(&TYPES, "The new relationship type."),
        "lag_hours": integer("The new lag in whole hours; negative is a lead (default 0)."),
    }), &["predecessor", "successor", "relationship_type"]),
    example: || json!({"predecessor": "A", "successor": "B", "relationship_type": "FS", "lag_hours": 16}),
    stage: stage_set,
};

fn set_commands(ask: &crate::review::Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<SetRequest>(ask, "set_relationship")?])
}
typed_change!(stage_set, commit_set, set_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct UnlinkRequest {
    predecessor: String,
    successor: String,
}

pub(crate) static UNLINK: Reviewed = Reviewed {
    name: "relationships.unlink",
    area: Area::Relationships,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Remove the relationship between a predecessor and a successor through the reviewed edit.",
    schema: || object(json!({
        "predecessor": string("The predecessor's Activity ID."),
        "successor": string("The successor's Activity ID."),
    }), &["predecessor", "successor"]),
    example: || json!({"predecessor": "A", "successor": "B"}),
    stage: stage_unlink,
};

fn unlink_commands(ask: &crate::review::Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<UnlinkRequest>(ask, "unlink")?])
}
typed_change!(stage_unlink, commit_unlink, unlink_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Key {
    project: String,
    activity: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct UnlinkActivitiesRequest {
    activities: Vec<Key>,
}

pub(crate) static UNLINK_ACTIVITIES: Reviewed = Reviewed {
    name: "relationships.unlink_activities",
    area: Area::Relationships,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Unlink Activities: remove every relationship among the chosen activities (two or more) through the reviewed edit.",
    schema: || object(json!({
        "activities": array(object(json!({
            "project": string("The project's ID."),
            "activity": string("The Activity ID."),
        }), &["project", "activity"]), "The activities to unlink from one another."),
    }), &["activities"]),
    example: || json!({"activities": [{"project": "AG", "activity": "A"}, {"project": "AG", "activity": "B"}]}),
    stage: stage_unlink_activities,
};

fn unlink_activities_commands(ask: &crate::review::Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<UnlinkActivitiesRequest>(ask, "unlink_activities")?])
}
typed_change!(stage_unlink_activities, commit_unlink_activities, unlink_activities_commands);
