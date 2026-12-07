//! Area Reports: `schedule_report.run`, one of the six Schedule Reports of a project as stored now, returned as the same
//! JSON `sam-scheduler schedule-report... --out FILE.json` writes. A read: the project is never changed.
use super::util::parse;
use crate::error::AgentError;
use crate::registry::{Area, Builder, Read, ReadRun};
use crate::schema::{boolean, integer, object, one_of, open_object};
use crate::target::{Opened, Project, Targets};
use sam_commands::schedule_reports::{Options, Output};
use serde_json::{Value, json};

fn run(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let mut options: Options = parse(request)?;
    // The agent gets the data; the page layout (PDF, HTML, Excel) is the command line's and the desktop's.
    options.output = Output::Json;
    let folder = match &project.opened {
        Opened::Local { path, .. } => path.parent().map(std::path::Path::to_path_buf),
        Opened::Shared { .. } => None,
    };
    let report = sam_commands::schedule_reports::build(project.session.state(), folder.as_deref(), &options).map_err(AgentError::from_command)?;
    serde_json::to_value(&report).map_err(|e| AgentError::new(crate::error::Code::Internal, e.to_string()))
}

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "schedule_report.run",
        area: Area::Reports,
        targets: Targets::Both,
        summary: "One of the six Schedule Reports of the project as saved with its last Schedule: look_ahead, progress_this_period, critical_activities, milestones, baseline_variance or open_ends_and_constraints. Variance is in working days of the default calendar, negative = later than the baseline. Reads only.",
        schema: || {
            object(
                json!({
                    "kind": one_of(&["look_ahead", "progress_this_period", "critical_activities", "milestones", "baseline_variance", "open_ends_and_constraints"], "Which report."),
                    "period": open_object(json!({}), &["kind"], "{kind: next3_weeks | next6_weeks | since_last_submission} or {kind: from_to, from?, to?} with dates YYYY-MM-DD. Left out: the next 3 weeks (look_ahead) or since the last submission (progress_this_period)."),
                    "group_by_wbs": boolean("Group by WBS (default true)."),
                    "bars": boolean("Daily bars across the period in the look-ahead (default true)."),
                    "only_unfinished": boolean("Only unfinished work (default true)."),
                    "baseline_bars": boolean("Baseline bars in the look-ahead (needs a project baseline; default false)."),
                    "critical_float_days": integer("Critical Activities: total float in working days or less (default 10)."),
                }),
                &["kind"],
)
        },
        example: || json!({"kind": "look_ahead", "period": {"kind": "next3_weeks"}, "group_by_wbs": true}),
        run: ReadRun::Project(run),
    });
}
