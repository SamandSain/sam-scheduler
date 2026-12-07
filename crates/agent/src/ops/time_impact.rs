//! Time Impact Analysis for an agent: `time_impact.run` calculates a fragment of new activities and ties inserted into a
//! copy of an update, without and with, and returns the same report JSON as `sam-scheduler time-impact --out FILE.json`.
//! `time_impact.list_saved` and `time_impact.open_saved` read the analyses saved beside the workspace. All read only:
//! the update and the workspace are never written. Saving and deleting a saved analysis write a file beside the
//! workspace, so they are done from the command line (`time-impact --save`, `--delete`) and the desktop, not here.
use super::util::parse;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Read, ReadRun};
use crate::schema::{object, open_object, string};
use crate::target::{Opened, Targets};
use serde::Deserialize;
use serde_json::{Value, json};
use sam_commands::time_impact as tia;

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
struct Empty {}

fn show<T: serde::Serialize>(result: Result<T, String>) -> Result<Value, AgentError> {
    let value = result.map_err(AgentError::from_command)?;
    serde_json::to_value(value).map_err(|e| AgentError::new(Code::Internal, e.to_string()))
}

fn workspace_file(opened: &Opened) -> Result<std::path::PathBuf, AgentError> {
    match opened {
        Opened::Local { path, .. } => Ok(path.clone()),
        Opened::Shared { .. } => Err(AgentError::new(Code::NotSupported, "Saved Time Impact Analyses are kept beside a local workspace.")),
    }
}

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "time_impact.run",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "Time Impact Analysis: a fragment of new activities and ties (an event) inserted into a copy of an update (an XER or XML file, or a workspace project's revision or baseline), calculated by SAM without and with the fragment. Returns the finish without and with, the delay in working days, the float the fragment used, the milestones moved and the driving path through the event. Reads only; the update is never changed.",
        schema: || {
            object(
                json!({"request": open_object(json!({}), &["update", "event", "notice_date", "fragment"],
                    "update: {kind: file, path} | {kind: revision, project_id, revision?} | {kind: baseline, project_id, baseline_id}; event: name; notice_date: YYYY-MM-DD; fragment: {activities: [{id, name, duration_days, calendar?}], ties: [{predecessor, successor, type? (FS, SS, FF, SF), lag_days?}]}; milestones?: [activity IDs] (none: every milestone); calendar?: calendar ID working days are counted on; name?.")}),
                &["request"],
)
        },
        example: || json!({"request": {
            "update": {"kind": "file", "path": "D:/Schedules/NYPS/NYPS-U04.xer"},
            "event": "Revised pump specification (RFI 118)",
            "notice_date": "2027-05-12",
            "fragment": {
                "activities": [
                    {"id": "F-01", "name": "Redesign pump bases", "duration_days": 15},
                    {"id": "F-02", "name": "Approve revised pump bases", "duration_days": 10}],
                "ties": [
                    {"predecessor": "A0820", "successor": "F-01"},
                    {"predecessor": "F-01", "successor": "F-02"},
                    {"predecessor": "F-02", "successor": "A1300"}]}}}),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let body: Body = parse(request)?;
            let mut analysis: tia::report::Request = serde_json::from_value(body.request).map_err(|e| AgentError::invalid(format!("request: {e}")))?;
            if let sam_commands::window_analysis::report::Source::File { path } = &mut analysis.update {
                *path = context.input_path(path)?.display().to_string();
            }
            show(tia::run_plain(&analysis, opened.store()))
        }),
    });
    builder.read(Read {
        name: "time_impact.list_saved",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "The Time Impact Analyses saved beside the workspace: name, event, update, delay and when saved. Reads only.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(|opened, request| {
            let _: Empty = parse(request)?;
            let folder = tia::saved::folder(&workspace_file(opened)?);
            show(Ok::<_, String>(tia::saved::list(&folder)))
        }),
    });
    builder.read(Read {
        name: "time_impact.open_saved",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "Open a saved Time Impact Analysis by name: its request, its result, its notes and the sources that have changed since it was saved. Reads only.",
        schema: || object(json!({"name": string("The saved analysis's name, as time_impact.list_saved shows it.")}), &["name"]),
        example: || json!({"name": "Revised pump specification (RFI 118)"}),
        run: ReadRun::Target(|opened, request| {
            let named: Named = parse(request)?;
            let workspace = workspace_file(opened)?;
            let path = tia::saved::path_for(&tia::saved::folder(&workspace), &named.name).map_err(AgentError::from_command)?;
            show(tia::saved::open(&path, Some(&workspace)))
        }),
    });
}
