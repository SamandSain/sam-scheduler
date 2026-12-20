//! Update Progress, check schedule and the path reports.
//!
//! The local Preview is the desktop's and the CLI's own (`Session::preview_schedule`, closed-peer links read from
//! the workspace); the Commit applies exactly that staged result and saves it with the revision check. On the shared
//! server the server stages and commits (`schedule-preview`, `schedule`), and the lines are worded as the shared
//! desktop words them. The calculated XER export base that `workspace commit-schedule` starts building afterwards is
//! not started here: a later export builds the file from the project, as before.
use super::activities::{typed_change, typed_command};
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Reviewed, Staged};
use crate::schema::{array, bounded_integer, object, open_object, string};
use crate::target::{Opened, Project, Targets};
use sam_commands::Command;
use sam_commands::lan::{PreviewCommit, ProjectRevision, ScheduleRequest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(crate) static SCHEDULE: Reviewed = Reviewed {
    name: "schedule",
    area: Area::Scheduling,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Schedule the project (SAM's F9), optionally at a new data date; the lines list every input and calculated value that changes.",
    schema: || object(json!({
        "data_date": string("A new data date, YYYY-MM-DD HH:MM. Left out: the project's own data date."),
    }), &[]),
    example: || json!({"data_date": "2026-11-30 08:00"}),
    stage,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed(&SCHEDULE);
    builder.reviewed(&APPLY_ACTUALS);
    builder.reviewed(&UPDATE_PROGRESS);
    builder.reviewed(&SUMMARIZE);
    builder.read(Read {
        name: "scheduling.check",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "Check Schedule: the schedule quality checks (open ends, constraints, float, lags and the rest) with counts and the activities that fail each, using the saved check settings or the ones given.",
        schema: || object(json!({"settings": open_object(json!({}), &[], "Check settings to use instead of the saved ones (the check settings JSON).")}), &[]),
        example: || json!({}),
        run: ReadRun::Project(check),
    });
    builder.read(Read {
        name: "scheduling.longest_path",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "The longest path of the last Schedule: the activities that drive the project finish, in order (read only).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(longest_path),
    });
    builder.read(Read {
        name: "scheduling.criticality",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "Criticality report of the last Schedule: each activity's total float and whether it is critical (read only).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(criticality),
    });
    builder.read(Read {
        name: "scheduling.float_path_context",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "The activities a float path can end at, with the state fingerprint the float path report needs (the project must be saved and scheduled).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(float_path_context),
    });
    builder.read(Read {
        name: "scheduling.float_path_report",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "Multiple float paths: the chosen number of paths to an end activity by total float or free float (read only; needs a Schedule first).",
        schema: || object(json!({
            "method": string("The float path method, as the report names it (for example total_float or free_float)."),
            "path_count": bounded_integer("How many paths to return.", 1, 4294967295),
            "endpoint": string("The end activity (an Activity ID from scheduling.float_path_context); left out: the project finish."),
        }), &["method", "path_count"]),
        example: || json!({"method": "total_float", "path_count": 3}),
        run: ReadRun::Project(float_path_report),
    });
    builder.read(Read {
        name: "scheduling.apply_actuals_plan",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "What Apply Actuals would do up to a new data date, activity by activity, without changing anything (read only).",
        schema: || object(json!({"data_date": string("The new data date, YYYY-MM-DD HH:MM.")}), &["data_date"]),
        example: || json!({"data_date": "2026-12-07 08:00"}),
        run: ReadRun::Project(apply_actuals_plan),
    });
    builder.read(Read {
        name: "scheduling.update_progress_plan",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "What Update Progress would do up to a new data date for all or the chosen activities, without changing anything (read only).",
        schema: || object(json!({
            "data_date": string("The new data date, YYYY-MM-DD HH:MM."),
            "activity_ids": array(string("An Activity ID."), "Only these activities; left out: all."),
        }), &["data_date"]),
        example: || json!({"data_date": "2026-12-07 08:00"}),
        run: ReadRun::Project(update_progress_plan),
    });
    builder.read(Read {
        name: "scheduling.summary",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "The stored summarization of the project and whether a fresh one would match it (read only).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(summary),
    });
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckRequest {
    #[serde(default)]
    settings: Option<Value>,
}

fn check(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: CheckRequest = parse(request)?;
    let given: Option<sam_domain::check_schedule::Settings> = match request.settings {
        Some(value) => Some(serde_json::from_value(value).map_err(|e| AgentError::invalid(format!("settings: {e}")))?),
        None => None,
    };
    let settings = match given {
        Some(settings) => settings,
        None => {
            let saved = match project.opened.store() {
                Some(store) => store.check_schedule_settings(&project.id).map_err(AgentError::from_storage)?.map(|(settings, _)| settings),
                None => None,
            };
            saved.or_else(|| project.session.state().check_schedule.clone()).unwrap_or_default()
        }
    };
    let checks = sam_commands::check_schedule_report(project.session.state(), &settings).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "checks": util::to_json(&checks)?, "notes": sam_commands::check_schedule_notes(project.session.state())}))
}

fn longest_path(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let report = sam_commands::criticality::longest_path_report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "report": util::to_json(&report)?}))
}

fn criticality(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let report = sam_commands::criticality::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "report": util::to_json(&report)?}))
}

fn float_path_context(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let context = sam_commands::multiple_float_paths::context(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "context": util::to_json(&context)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FloatPathRequest {
    method: String,
    path_count: u32,
    #[serde(default)]
    endpoint: Option<String>,
}

fn float_path_report(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: FloatPathRequest = parse(request)?;
    let context = sam_commands::multiple_float_paths::context(&project.session).map_err(AgentError::from_command)?;
    let asked = sam_commands::multiple_float_paths::Request {
        expected_revision: context.revision,
        state_sha256: context.state_sha256,
        method: request.method,
        path_count: request.path_count,
        endpoint: request.endpoint,
    };
    let report = sam_commands::multiple_float_paths::report(&project.session, &asked).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "report": util::to_json(&report)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DataDateRequest {
    data_date: String,
}

fn apply_actuals_plan(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: DataDateRequest = parse(request)?;
    let plan = sam_commands::apply_actuals::plan(project.session.state(), &request.data_date).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "scope": sam_commands::apply_actuals::SCOPE, "plan": util::to_json(&plan)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateProgressRequest {
    data_date: String,
    #[serde(default)]
    activity_ids: Option<Vec<String>>,
}

fn update_progress_plan(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: UpdateProgressRequest = parse(request)?;
    let plan = sam_commands::update_progress::plan(project.session.state(), &request.data_date, request.activity_ids.as_deref())
.map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "scope": sam_commands::update_progress::SCOPE, "plan": util::to_json(&plan)?}))
}

fn summary(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let report = sam_commands::summaries::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "summary": report}))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ApplyActualsChange {
    data_date: String,
}

pub(crate) static APPLY_ACTUALS: Reviewed = Reviewed {
    name: "scheduling.apply_actuals",
    area: Area::Scheduling,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Apply Actuals (SAM's Tools menu): bring the planned work up to a new data date as progress, then Schedule; the lines list every activity and value that changes.",
    schema: || object(json!({"data_date": string("The new data date, YYYY-MM-DD HH:MM.")}), &["data_date"]),
    example: || json!({"data_date": "2026-12-07 08:00"}),
    stage: stage_apply_actuals,
};

fn apply_actuals_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<ApplyActualsChange>(ask, "apply_actuals")?])
}
typed_change!(stage_apply_actuals, commit_apply_actuals, apply_actuals_commands);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct UpdateProgressChange {
    data_date: String,
    #[serde(default)]
    activity_ids: Option<Vec<String>>,
}

pub(crate) static UPDATE_PROGRESS: Reviewed = Reviewed {
    name: "scheduling.update_progress",
    area: Area::Scheduling,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Update Progress (SAM's Tools menu): Apply Actuals limited to the chosen activities (all when none are named), moving the data date and scheduling; reviewed line by line.",
    schema: || object(json!({
        "data_date": string("The new data date, YYYY-MM-DD HH:MM."),
        "activity_ids": array(string("An Activity ID."), "Only these activities; left out: all."),
    }), &["data_date"]),
    example: || json!({"data_date": "2026-12-07 08:00", "activity_ids": ["A"]}),
    stage: stage_update_progress,
};

fn update_progress_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    Ok(vec![typed_command::<UpdateProgressChange>(ask, "update_progress")?])
}
typed_change!(stage_update_progress, commit_update_progress, update_progress_commands);

pub(crate) static SUMMARIZE: Reviewed = Reviewed {
    name: "scheduling.summarize",
    area: Area::Scheduling,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Summarize (SAM's Summarize Project): store the project, WBS and resource totals at the data date by period, or clear the stored summary; reviewed before it is stored.",
    schema: || object(json!({
        "period": string("The summary period (for example week, month, financial_period); left out: the default period."),
        "financial_calendar": string("With period financial_period: the financial calendar whose periods are the buckets."),
        "clear": crate::schema::boolean("True clears the stored summary instead of summarizing (default false)."),
    }), &[]),
    example: || json!({"period": "month"}),
    stage: stage_summarize,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SummarizeRequest {
    #[serde(default)]
    period: Option<String>,
    #[serde(default)]
    financial_calendar: Option<String>,
    #[serde(default)]
    clear: bool,
}

fn summary_request(ask: &Ask<'_>) -> Result<sam_commands::summaries::Request, AgentError> {
    use sam_commands::summaries::{Change, Request};
    let request: SummarizeRequest = parse(ask.request)?;
    let change = if request.clear {
        Change::ClearSummary
    } else {
        Change::Summarize { period: request.period, financial_calendar: request.financial_calendar }
    };
    Ok(Request { expected_revision: ask.expected_revision, changes: vec![change] })
}

fn stage_summarize(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request = summary_request(ask)?;
    match &ask.project.opened {
        Opened::Local { .. } => {
            let current = ProjectRevision { revision: ask.project.revision(), state: ask.project.session.state().clone() };
            let staged = sam_commands::summaries::stage(current, &request).map_err(AgentError::from_command)?;
            Staged::copy(&ask.project.session, staged, vec![], json!({}))
        }
        Opened::Shared { client, .. } => {
            let preview = client.preview_summary(&ask.project.id, &request).map_err(|e| AgentError::from_server(&e))?;
            let staged = sam_commands::Session::from_persisted_state(preview.project.state, preview.project.revision)
.map_err(AgentError::from_command)?;
            Staged::server(&ask.project.session, &staged, vec![], preview.preview_sha256, commit_summarize, json!({"summary_report": preview.summary_report}))
        }
    }
}

fn commit_summarize(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = summary_request(ask)?;
    let client = ask.project.opened.client().ok_or_else(|| AgentError::new(Code::Internal, "No shared server client."))?;
    let saved = client.commit_summary(&ask.project.id, &PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(|e| AgentError::from_server(&e))?;
    Ok(json!({"saved_revision": saved.revision}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(default)]
    data_date: Option<String>,
}

fn server_request(ask: &Ask<'_>) -> Result<ScheduleRequest, AgentError> {
    let request: Request = parse(ask.request)?;
    Ok(ScheduleRequest { expected_revision: ask.expected_revision, edit: None, data_date: request.data_date, options: None })
}

fn stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let mut staged = match &ask.project.opened {
        Opened::Local { store, .. } => {
            let request: Request = parse(ask.request)?;
            let preview = ask.project.session.preview_schedule(Some(store), request.data_date.as_deref())
.map_err(AgentError::from_command)?;
            Staged::review(preview, json!({"data_date": request.data_date}))?
        }
        Opened::Shared { client, .. } => {
            let request = server_request(ask)?;
            let data_date = request.data_date.clone();
            let preview = client.preview_schedule(&ask.project.id, &request).map_err(|e| AgentError::from_server(&e))?;
            let staged = sam_commands::Session::from_persisted_state(preview.project.state, preview.project.revision)
.map_err(AgentError::from_command)?;
            Staged::server(&ask.project.session, &staged, vec![], preview.preview_sha256, commit_shared, json!({"data_date": data_date}))?
        }
    };
    // A Schedule that reproduces the saved results is still a Preview (nothing changes), as on the desktop.
    staged.always_reviewable = true;
    Ok(staged)
}

fn commit_shared(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = server_request(ask)?;
    let client = ask.project.opened.client().ok_or_else(|| AgentError::new(Code::Internal, "No shared server client."))?;
    let saved = client.commit_schedule(&ask.project.id, &PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(|e| AgentError::from_server(&e))?;
    Ok(json!({"saved_revision": saved.revision}))
}
