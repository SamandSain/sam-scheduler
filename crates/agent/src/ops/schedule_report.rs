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
    let workspace = match &project.opened {
        Opened::Local { path, .. } => Some(path.to_path_buf()),
        Opened::Shared { .. } => None,
    };
    let report = sam_commands::schedule_reports::build(project.session.state(), workspace.as_deref(), &options).map_err(AgentError::from_command)?;
    serde_json::to_value(&report).map_err(|e| AgentError::new(crate::error::Code::Internal, e.to_string()))
}

/// What a company added to its own version of SAM: the pages of its report, or the text of its file.
fn run_own(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let refused = |text: String| AgentError::from_command(text);
    let id = request.get("id").and_then(Value::as_str).unwrap_or_default();
    let piece = sam_own::OWN.find(id).ok_or_else(|| refused(format!("\"{id}\" is not there. {} has: {}.", sam_own::OWN.company, sam_own::OWN.ids())))?;
    let workspace = match &project.opened { Opened::Local { path, .. } => Some(path.as_path()), Opened::Shared { .. } => None };
    let bytes = piece.bytes(&sam_commands::own::Given::new(project.session.state(), workspace, None), Output::Json, sam_commands::report_page::Paper::default()).map_err(AgentError::from_command)?;
    if let sam_commands::own::Makes::File { extension, .. } = &piece.makes {
        let text = String::from_utf8(bytes).map_err(|_| refused(format!("This .{extension} file is not text. Write it with: sam-scheduler schedule-report {id} --out FILE.{extension}")))?;
        return Ok(json!({ "name": piece.name, "extension": extension, "text": text }));
    }
    let pages: Value = serde_json::from_slice(&bytes).map_err(|e| AgentError::new(crate::error::Code::Internal, e.to_string()))?;
    Ok(json!({ "name": piece.name, "pages": pages }))
}

pub(crate) fn register(builder: &mut Builder) {
    // Only in a version that has some.
    if !sam_own::OWN.pieces.is_empty() {
        builder.read(Read {
            name: "own_report.run",
            area: Area::Reports,
            targets: Targets::Both,
            summary: "A report or a file that this company added to its own version of SAM, made of the project as saved. The request schema lists them. Nothing is changed.",
            schema: || object(json!({ "id": one_of(&sam_own::OWN.pieces.iter().map(|piece| piece.id).collect::<Vec<_>>(), "Which one.") }), &["id"]),
            example: || json!({ "id": sam_own::OWN.pieces.first().map(|piece| piece.id) }),
            run: ReadRun::Project(run_own),
        });
    }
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
