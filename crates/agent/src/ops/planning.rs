//! Everyday planning operations the command library already had but an agent could reach only through the generic
//! `project.edit` (r19-cli): an activity's constraints, progress and calendar, the schedule options, and Level Resources.
//! Each is a reviewed change like every other: a Preview that writes nothing, then a Commit of exactly that Preview.
use super::activities::{typed_change, typed_command};
use super::util::{self, parse};
use crate::error::AgentError;
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Line, Reviewed, Staged};
use crate::schema::{array, boolean, integer, number, object, one_of, open_object, string};
use crate::target::{Opened, Project, Targets};
use sam_commands::Command;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed(&CONSTRAINTS);
    builder.reviewed(&PROGRESS);
    builder.reviewed(&CALENDAR);
    builder.reviewed(&OPTIONS_CHANGE);
    builder.reviewed(&LEVEL);
    builder.read(Read {
        name: "scheduling.options",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "The project's schedule options (the settings F9 uses: how critical activities are found, retained logic or progress override, calendars for lags and the rest), exactly as scheduling.options_change takes them.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(options),
    });
}

fn options(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "options": util::to_json(&project.session.document().settings)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

// ---- an activity's constraints ----

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ConstraintsChange {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    primary: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secondary: Option<Value>,
}

fn constraint_schema(what: &str) -> Value {
    open_object(json!({
        "kind": one_of(&["mandatory_start", "mandatory_finish", "as_late_as_possible", "finish_on", "start_on", "start_on_or_after",
            "start_on_or_before", "finish_on_or_before", "finish_on_or_after"], "The constraint."),
        "date": string("The constraint date, YYYY-MM-DD HH:MM (left out for as_late_as_possible)."),
        "description": string("An optional note on the constraint."),
    }), &["kind"], what)
}

pub(crate) static CONSTRAINTS: Reviewed = Reviewed {
    name: "activities.constraints",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Set one activity's primary and secondary constraints (start on, finish on or before, mandatory start and so on). A constraint left out is removed; leave both out to remove every constraint.",
    schema: || object(json!({
        "id": string("The Activity ID."),
        "primary": constraint_schema("The primary constraint."),
        "secondary": constraint_schema("The secondary constraint (needs a primary that allows one)."),
    }), &["id"]),
    example: || json!({"id": "A1020", "primary": {"kind": "start_on_or_after", "date": "2026-12-07 08:00"}}),
    stage: stage_constraints,
};

fn constraints_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<ConstraintsChange>(ask, "set_activity_constraints")?])
}
typed_change!(stage_constraints, commit_constraints, constraints_commands);

// ---- an activity's progress ----

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProgressChange {
    id: String,
    status: String,
    #[serde(default)]
    actual_start: Option<String>,
    #[serde(default)]
    actual_finish: Option<String>,
    remaining_duration_hours: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assignments: Option<Vec<Value>>,
}

pub(crate) static PROGRESS: Reviewed = Reviewed {
    name: "activities.progress",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Record one activity's progress: its status (not started, in progress or completed), actual start and finish dates and the hours of duration still remaining. An activity that has resource assignments can be given the progress of each assignment (assignments); without it the assignments follow the activity's progress.",
    schema: || object(json!({
        "id": string("The Activity ID."),
        "status": one_of(&["not_started", "in_progress", "completed"], "Where the activity stands."),
        "actual_start": string("The actual start, YYYY-MM-DD HH:MM (in progress and completed activities)."),
        "actual_finish": string("The actual finish, YYYY-MM-DD HH:MM (completed activities)."),
        "remaining_duration_hours": number("Hours of duration still to do (0 for a completed activity)."),
        "assignments": array(open_object(json!({
            "resource_id": string("The resource's ID."),
            "actual_units_hours": string("Units worked so far, in hours, as text (for example \"4\")."),
            "remaining_units_hours": string("Units still to work, in hours, as text."),
        }), &["resource_id", "actual_units_hours", "remaining_units_hours"], "One assignment's progress."),
            "The progress of every assignment, recorded together with the activity's; leave it out and the assignments follow the activity's progress."),
    }), &["id", "status", "remaining_duration_hours"]),
    example: || json!({"id": "A1020", "status": "in_progress", "actual_start": "2026-12-01 08:00", "remaining_duration_hours": 40}),
    stage: stage_progress,
};

fn progress_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    let request: ProgressChange = parse(ask.request)?;
    let name = if request.assignments.is_some() { "assigned_activity_progress" } else { "activity_progress" };
    Ok(vec![typed_command::<ProgressChange>(ask, name)?])
}
typed_change!(stage_progress, commit_progress, progress_commands);

// ---- an activity's calendar ----

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CalendarChange {
    activity_id: String,
    calendar_id: String,
}

pub(crate) static CALENDAR: Reviewed = Reviewed {
    name: "activities.calendar",
    area: Area::Activities,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Give one activity a calendar from the project's calendars (calendars.list names them).",
    schema: || object(json!({
        "activity_id": string("The Activity ID."),
        "calendar_id": string("The calendar's ID."),
    }), &["activity_id", "calendar_id"]),
    example: || json!({"activity_id": "A1020", "calendar_id": "CAL-1"}),
    stage: stage_calendar,
};

fn calendar_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<CalendarChange>(ask, "assign_activity_calendar")?])
}
typed_change!(stage_calendar, commit_calendar, calendar_commands);

// ---- the schedule options ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionsRequest {
    changes: serde_json::Map<String, Value>,
}

pub(crate) static OPTIONS_CHANGE: Reviewed = Reviewed {
    name: "scheduling.options_change",
    area: Area::Scheduling,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change some of the project's schedule options and keep the rest (read scheduling.options for the names and values). Saves the options only; run schedule afterwards to calculate with them, for example critical_method longest_path before reading the longest path.",
    schema: || object(json!({
        "changes": open_object(json!({}), &[], "The option names and their new values, for example {\"critical_method\": \"longest_path\"}."),
    }), &["changes"]),
    example: || json!({"changes": {"critical_method": "longest_path"}}),
    stage: stage_options,
};

fn options_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    let request: OptionsRequest = parse(ask.request)?;
    if request.changes.is_empty() {
        return Err(AgentError::invalid("changes names no option. scheduling.options lists them."));
    }
    let mut settings = util::to_json(&ask.project.session.document().settings)?;
    let known = settings.as_object().cloned().unwrap_or_default();
    for (name, value) in request.changes {
        if !known.contains_key(&name) {
            return Err(AgentError::invalid(format!(
                "{name} is not a schedule option. scheduling.options lists them: {}.",
                known.keys().cloned().collect::<Vec<_>>().join(", ")
)));
        }
        settings[&name] = value;
    }
    let command = serde_json::from_value(json!({"command": "save_schedule_options", "settings": settings}))
.map_err(|e| AgentError::invalid(format!("The schedule options are not valid: {e}")))?;
    Ok(vec![command])
}
typed_change!(stage_options, commit_options, options_commands);

// ---- Level Resources ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LevelRequest {
    #[serde(default)]
    clear: bool,
    #[serde(default)]
    within_total_float: Option<bool>,
    #[serde(default)]
    resource_ids: Option<Vec<String>>,
    #[serde(default)]
    priorities: Vec<PriorityRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PriorityRow {
    activity_id: String,
    priority: i32,
}

pub(crate) static LEVEL: Reviewed = Reviewed {
    name: "scheduling.level",
    area: Area::Scheduling,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Level Resources: delay activities so no resource is overallocated, on the project's own resources, and keep the result as the project's leveling scenario (the Schedule dates stay as they are). The lines list each activity that starts later. With clear true, remove the saved leveling scenario instead. The project must be saved and scheduled first.",
    schema: || object(json!({
        "clear": boolean("True removes the saved leveling scenario instead of leveling (default false)."),
        "within_total_float": boolean("True delays activities only within their total float; left out: the project's saved Level setting."),
        "resource_ids": array(string("A Resource ID."), "Level only these resources; left out: every assigned resource."),
        "priorities": array(object(json!({
            "activity_id": string("The Activity ID."),
            "priority": integer("The leveling priority: a lower number is leveled first (default 0)."),
        }), &["activity_id", "priority"]), "Leveling priorities for chosen activities."),
    }), &[]),
    example: || json!({"within_total_float": true}),
    stage: stage_level,
};

fn stage_level(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request: LevelRequest = parse(ask.request)?;
    if matches!(ask.project.opened, Opened::Shared { .. }) {
        return Err(AgentError::new(crate::error::Code::NotSupported, "Level Resources runs on a local workspace only."));
    }
    let base = &ask.project.session;
    let staged = if request.clear {
        base.stage_clear_leveling()
    } else {
        base.stage_level_resources(
            request.within_total_float,
            request.resource_ids,
            request.priorities.into_iter().map(|row| (row.activity_id, row.priority)).collect(),
)
    }
.map_err(AgentError::from_command)?;
    let lines = level_lines(&staged, request.clear);
    let mut staged = Staged::copy(base, staged, vec![], json!({}))?;
    if !lines.is_empty() {
        staged.lines = lines;
    }
    Ok(staged)
}

/// One line per activity the leveling scenario moves, and one for each it could not level.
fn level_lines(staged: &sam_commands::Session, cleared: bool) -> Vec<Line> {
    if cleared {
        return vec![Line { subject: "Project".into(), field: "Leveling scenario".into(), before: "Saved".into(), after: "Removed".into() }];
    }
    let Some(scenario) = &staged.state().accepted_leveling else { return Vec::new() };
    let report = &scenario.proposal.report;
    let mut lines: Vec<Line> = report
.activities
.iter()
.filter(|row| row.delay_elapsed_hours > 0)
.map(|row| Line {
            subject: format!("Activity {}", row.activity_id),
            field: "Leveled start".into(),
            before: row.baseline_start.clone(),
            after: row.proposed_start.clone(),
        })
.collect();
    lines.extend(report.unable_to_level.iter().map(|id| Line {
        subject: format!("Activity {id}"),
        field: "Leveling".into(),
        before: "Not leveled".into(),
        after: "Could not be leveled".into(),
    }));
    if lines.is_empty() {
        lines.push(Line { subject: "Project".into(), field: "Leveling scenario".into(), before: "None".into(), after: "Saved; no activity needs to move".into() });
    }
    lines
}
