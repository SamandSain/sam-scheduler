//! Area Reports: the reports and reads the command line prints (`workspace X-report`, `earned-value`, `tracking`, the
//! saved reports), registered as reads. Lane agentops3.
//!
//! Every operation here is a read of one project as stored now (a local workspace or the shared server) and returns
//! the same JSON the command line prints. They are named `report.NAME`. A request that needs a structured body (the
//! earned value family, the float path report) carries it in `request`, because `expected_revision` at the top level
//! is the registry's own field. Files the command line can write beside a report (`[NEW_JSON]`) are not part of a
//! read: an agent keeps the JSON it is given.
use super::util::parse;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Read, ReadRun};
use crate::schema::{object, open_object, string};
use crate::target::{Opened, Project, Targets};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    request: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    #[serde(default)]
    layout: Option<String>,
}

fn show<T: serde::Serialize>(result: Result<T, String>) -> Result<Value, AgentError> {
    let value = result.map_err(AgentError::from_command)?;
    serde_json::to_value(value).map_err(|e| AgentError::new(Code::Internal, e.to_string()))
}

fn typed<T: serde::de::DeserializeOwned>(request: &Value) -> Result<T, AgentError> {
    let body: Body = parse(request)?;
    serde_json::from_value(body.request).map_err(|e| AgentError::invalid(format!("request: {e}")))
}

/// A project read that takes no fields of its own.
macro_rules! plain {
    ($builder:expr, $name:literal, $summary:literal, $run:expr) => {
        $builder.read(Read {
            name: $name,
            area: Area::Reports,
            targets: Targets::Both,
            summary: $summary,
            schema: || object(json!({}), &[]),
            example: || json!({}),
            run: ReadRun::Project(|project: &Project, request: &Value| {
                let _: Empty = parse(request)?;
                let run: fn(&Project) -> Result<Value, AgentError> = $run;
                run(project)
            }),
        });
    };
}

/// A project read that takes one structured `request` body.
macro_rules! bodied {
    ($builder:expr, $name:literal, $summary:literal, $description:literal, $example:expr, $run:expr) => {
        $builder.read(Read {
            name: $name,
            area: Area::Reports,
            targets: Targets::Both,
            summary: $summary,
            schema: || object(json!({"request": open_object(json!({}), &[], $description)}), &["request"]),
            example: || json!({"request": $example}),
            run: ReadRun::Project(|project: &Project, request: &Value| {
                let run: fn(&Project, &Value) -> Result<Value, AgentError> = $run;
                run(project, request)
            }),
        });
    };
}

fn earned_example() -> Value {
    json!({
        "baseline_id": "BL1", "expected_revision": 12, "data_date": "2026-11-23",
        "performance": [{"activity_id": "A1000", "percent": "50"}],
    })
}

fn planned_example() -> Value {
    json!({"baseline_id": "BL1", "expected_revision": 12, "data_date": "2026-11-23"})
}

pub(crate) fn register(builder: &mut Builder) {
    register_window_analysis(builder);
    plain!(builder, "report.criticality", "The criticality report: every activity's float, critical flag and driving path position from the last Schedule.",
        |p| show(sam_commands::criticality::report(&p.session)));
    plain!(builder, "report.longest_path", "The longest path of the last Schedule, activity by activity.",
        |p| show(sam_commands::criticality::longest_path_report(&p.session)));
    plain!(builder, "report.summary", "The stored project summary (period buckets and roll-ups) and whether it is still current.",
        |p| show(sam_commands::summaries::report(&p.session)));
    plain!(builder, "report.finance", "The finance report: funding, cost accounts and budget roll-up of the project.",
        |p| show(sam_commands::finance_network::report(&p.session)));
    plain!(builder, "report.costs", "The costs report: activity and assignment costs of the project.",
        |p| show(sam_commands::cost_network::report(&p.session)));
    plain!(builder, "report.distribution", "The resource distribution report: planned units per resource over time.",
        |p| show(sam_commands::resource_distribution::report(p.session.document())));
    plain!(builder, "report.availability", "The resource availability and usage report: demand against limits per resource.",
        |p| show(sam_commands::resource_usage(p.session.document())));
    plain!(builder, "report.resources", "The resources report: resources, roles and their assignments in the project.",
        |p| show(sam_commands::resource_network::report(&p.session)));
    plain!(builder, "report.udf", "The user defined fields report: definitions and values on the project's subjects.",
        |p| show(sam_commands::subject_udf::report(&p.session)));
    plain!(builder, "report.codes", "The codes report: activity, structure and enterprise codes with their values and use.",
        |p| match &p.opened {
            Opened::Local { store, .. } => {
                let enterprise = store.enterprise_codes().map_err(AgentError::from_storage)?;
                show(sam_commands::structure_codes::report_with_enterprise(&p.session, &enterprise))
            }
            Opened::Shared { .. } => show(sam_commands::structure_codes::report(&p.session)),
        });
    plain!(builder, "report.external", "The external relationships report: links to activities of other projects and whether those projects are present.",
        |p| match &p.opened {
            Opened::Local { store, .. } => show(sam_commands::external_report::external_report(&p.session, Some(store))),
            Opened::Shared { .. } => show(sam_commands::external_report::external_report(&p.session, None)),
        });
    plain!(builder, "report.activity", "The activity report of the local layout: the rows and columns the activity table shows.",
        |p| show(p.session.activity_report()));
    plain!(builder, "report.source", "The import report of the file the project came from (what was carried, what was not).",
        |p| show(sam_commands::source_report(p.session.document())));
    plain!(builder, "report.saved_list", "The names and definitions of the project's saved reports.",
        |p| show(Ok::<_, String>(p.session.report_definitions())));
    plain!(builder, "report.saved_earned_value", "Earned cost of the saved performance inputs (manual percent complete, resource costs only).",
        |p| show(p.session.saved_earned_value()));
    plain!(builder, "report.saved_schedule_indicators", "Schedule performance indicators from the saved performance inputs.",
        |p| show(p.session.saved_schedule_indicators()));
    plain!(builder, "report.saved_wbs_schedule_indicators", "Schedule performance indicators rolled up the WBS from the saved performance inputs.",
        |p| show(p.session.saved_wbs_schedule_indicators()));
    plain!(builder, "report.float_path_context", "The state identity and activity list a float path request must quote (call before report.float_path).",
        |p| show(sam_commands::multiple_float_paths::context(&p.session)));

    builder.read(Read {
        name: "report.saved_run",
        area: Area::Reports,
        targets: Targets::Both,
        summary: "Run one saved report of the project and return its sheet.",
        schema: || object(json!({"name": string("The saved report's name (report.saved_list names them).")}), &["name"]),
        example: || json!({"name": "Critical activities"}),
        run: ReadRun::Project(|project, request| {
            let named: Named = parse(request)?;
            if !project.session.report_definitions().contains_key(&named.name) {
                return Err(AgentError::new(Code::NotFound, format!("No saved report named {}.", named.name)));
            }
            show(project.session.run_report(&named.name))
        }),
    });
    builder.read(Read {
        name: "report.tracking",
        area: Area::Reports,
        targets: Targets::Both,
        summary: "Tracking layouts: with no layout the saved Tracking layout names; with one, its table read from the stored summary.",
        schema: || object(json!({"layout": string("The saved Tracking layout's name. Left out: list the layout names.")}), &[]),
        example: || json!({"layout": "Tracking by WBS"}),
        run: ReadRun::Project(|project, request| {
            let request: Layout = parse(request)?;
            match request.layout {
                None => Ok(json!({"tracking_layouts": project.session.tracking_layout_names()})),
                Some(layout) => show(sam_commands::tracking::report(&project.session, &layout)),
            }
        }),
    });
    bodied!(builder, "report.float_path", "Multiple float paths to one endpoint, for the context report.float_path_context named.",
        "expected_revision, state_sha256 (both from report.float_path_context), method, path_count and an optional endpoint (an activity key).",
        json!({"expected_revision": 12, "state_sha256": "<from report.float_path_context>", "method": "total_float", "path_count": 3, "endpoint": null}),
        |p, r| {
            let request: sam_commands::multiple_float_paths::Request = typed(r)?;
            show(sam_commands::multiple_float_paths::report(&p.session, &request))
        });
    bodied!(builder, "report.earned_value", "Earned cost for explicit performance inputs (percent complete per activity) against a saved baseline; nothing is saved.",
        "baseline_id, expected_revision, data_date (YYYY-MM-DD) and performance: [{activity_id, percent}].",
        earned_example(),
        |p, r| {
            let request: sam_domain::earned_value::EarnedValueRequest = typed(r)?;
            show(p.session.earned_value(&request))
        });
    bodied!(builder, "report.schedule_indicators", "Schedule performance indicators (earned value against planned value) for explicit performance inputs.",
        "The same body as report.earned_value.",
        earned_example(),
        |p, r| {
            let request: sam_domain::earned_value::EarnedValueRequest = typed(r)?;
            show(p.session.schedule_indicators(&request))
        });
    bodied!(builder, "report.wbs_schedule_indicators", "Schedule performance indicators rolled up the WBS for explicit performance inputs.",
        "The same body as report.earned_value.",
        earned_example(),
        |p, r| {
            let request: sam_domain::earned_value::EarnedValueRequest = typed(r)?;
            show(p.session.wbs_schedule_indicator_inputs(&request))
        });
    bodied!(builder, "report.planned_value", "Resource-only planned value at a data date, from one saved baseline's frozen assignments.",
        "baseline_id, expected_revision and data_date (YYYY-MM-DD).",
        planned_example(),
        |p, r| {
            let request: sam_domain::planned_value::PlannedValueRequest = typed(r)?;
            show(p.session.planned_value(&request))
        });
    bodied!(builder, "report.wbs_planned_value", "Resource-only planned value rolled up the WBS at a data date.",
        "baseline_id, expected_revision and data_date (YYYY-MM-DD).",
        planned_example(),
        |p, r| {
            let request: sam_domain::planned_value::PlannedValueRequest = typed(r)?;
            show(p.session.wbs_planned_value(&request))
        });
}

/// Window Analysis: how far each period between two schedule updates moved the finish, split into progress and
/// revisions. Read only: the update files and the workspace are never written; a restricted agent reads the update files
/// only from its read folders. The result is the same report JSON as `sam-scheduler window-analysis --out FILE.json`.
fn register_window_analysis(builder: &mut Builder) {
    builder.read(Read {
        name: "window_analysis.run",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "Window Analysis of schedule updates (XER or XML files, or the workspace project's revisions and baselines): per window the forecast finish movement, the progress and revision split, the longest path, the progress and revisions behind it, and the update checks. Reads only.",
        schema: || {
            object(
                json!({"request": open_object(json!({}), &["updates"],
                    "updates: [{source: {kind: file, path} | {kind: revision, project_id, revision?} | {kind: baseline, project_id, baseline_id}, label?, included?, left_out_reason?}] (at least two); settings?: {basis: sam_recalculation | file_dates, unit: working_days | calendar_days, calendar?, half_step, near_days, milestones: [activity IDs], windows: consecutive | chosen, window_ends: [dates or activity IDs]}; name?; notes?: [[window id, {code, text}]].")}),
                &["request"],
)
        },
        example: || json!({"request": {"updates": [
            {"source": {"kind": "file", "path": "D:/Schedules/NYPS/NYPS-UP01.xer"}},
            {"source": {"kind": "file", "path": "D:/Schedules/NYPS/NYPS-UP02.xer"}}],
            "settings": {"unit": "working_days", "half_step": true, "near_days": 15, "milestones": ["A2900"]}}}),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let mut analysis: sam_commands::window_analysis::Request = typed(request)?;
            for update in &mut analysis.updates {
                if let sam_commands::window_analysis::report::Source::File { path } = &mut update.source {
                    *path = context.input_path(path)?.display().to_string();
                }
            }
            show(sam_commands::window_analysis::run_plain(&analysis, opened.store()).and_then(|report| sam_commands::window_analysis::export::without_folders(&report)))
        }),
    });
}
