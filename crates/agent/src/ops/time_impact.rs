//! Time Impact Analysis for an agent: `time_impact.run` calculates a fragment of new activities and ties inserted into a
//! copy of an update, without and with, and returns the same report JSON as `sam-scheduler time-impact --out FILE.json`.
//! `time_impact.list_saved` and `time_impact.open_saved` read the analyses saved in the workspace; these never
//! write. `time_impact.save` and `time_impact.delete` are reviewed changes of the saved analyses, as the command line's
//! `time-impact --save NAME [--note TEXT]` and `--delete NAME` make them: the Preview calculates (or reads) and lists
//! exactly what the Commit writes or removes in the workspace, and the Commit does it only if the analysis's result
//! and the saved analysis are still what the Preview showed. The update itself and the workspace's projects are never
//! written.
use super::util::parse;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Line, ReviewedTarget, Staged, TargetAsk};
use crate::schema::{array, boolean, object, open_object, string};
use crate::target::{Opened, Targets};
use serde::Deserialize;
use serde_json::{Value, json};
use sam_commands::time_impact as tia;
use std::path::{Path, PathBuf};
use sam_commands::shared_records::RecordStore;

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
        Opened::Shared { .. } => Err(AgentError::new(Code::NotSupported, "Saved Time Impact Analyses are kept in a local workspace.")),
    }
}

/// The analysis request as `time_impact.run` takes it, with a file update checked against the agent's scope.
fn analysis_request(context: &crate::Context, request: Value) -> Result<tia::report::Request, AgentError> {
    let mut analysis: tia::report::Request = serde_json::from_value(request).map_err(|e| AgentError::invalid(format!("request: {e}")))?;
    if let sam_commands::window_analysis::report::Source::File { path } = &mut analysis.update {
        *path = context.input_path(path)?.display().to_string();
    }
    Ok(analysis)
}

fn sha256_json(value: &Value) -> Result<String, AgentError> {
    let bytes = serde_json::to_vec(value).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?;
    Ok(sam_domain::sha256(&bytes))
}

/// The saved analysis as it is now: a digest of it, and the list's row for it (event, delay, when saved), or nothing.
fn saved_now(workspace: &Path, name: &str) -> (Option<String>, Option<tia::saved::Listed>) {
    let store = RecordStore::local(workspace);
    let digest = tia::saved::stored_digest(&store, name).ok().flatten();
    let row = tia::saved::list_in(&store).ok().and_then(|rows| rows.into_iter().find(|row| row.name == name));
    (digest, row)
}

fn delay_words(days: Option<f64>) -> String {
    days.map_or("not measured".to_owned(), |d| format!("{d:+} working days"))
}

fn saved_words(row: &tia::saved::Listed) -> String {
    format!("{} (delay {}, saved {})", row.event, delay_words(row.delay_days), row.saved_at)
}

// ---- time_impact.save ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBody {
    name: String,
    request: Value,
    #[serde(default)]
    notes: Vec<String>,
    /// True to replace a saved analysis of this name (the command line's `--replace`); a name that exists is refused without it.
    #[serde(default)]
    replace: bool,
}

/// What a save writes: the name, the request and its result calculated now, the notes, and the analysis it replaces.
struct SavePlan {
    workspace: PathBuf,
    name: String,
    analysis: tia::report::Request,
    report: tia::report::Report,
    notes: Vec<tia::report::AnalystNote>,
    identity: String,
}

fn save_plan(ask: &TargetAsk<'_>) -> Result<(SavePlan, Option<tia::saved::Listed>), AgentError> {
    let body: SaveBody = parse(ask.request)?;
    let workspace = workspace_file(ask.opened)?;
    let name = tia::saved::clean_name(&body.name).map_err(AgentError::from_command)?;
    let analysis = analysis_request(ask.context, body.request)?;
    let mut report = tia::run_plain(&analysis, ask.opened.store()).map_err(AgentError::from_command)?;
    if !report.refusals.is_empty() {
        return Err(AgentError::invalid(format!("{} Nothing was saved.", report.refusal_message())));
    }
    let notes: Vec<tia::report::AnalystNote> = body.notes.iter().map(|text| tia::report::AnalystNote { text: text.clone() }).collect();
    report.analyst_notes = notes.clone();
    let (digest, row) = saved_now(&workspace, &name);
    // The same rule as the command line: a name that exists is replaced only when the request says "replace": true,
    // and "replace": true names an analysis that exists.
    let exists = digest.is_some() || row.is_some();
    if exists && !body.replace {
        return Err(AgentError::invalid(format!("A saved analysis named {name} already exists in the workspace, so nothing was saved. Choose another name, or send \"replace\": true to replace it.")));
    }
    if body.replace && !exists {
        return Err(AgentError::invalid(format!("There is no saved analysis named {name} in the workspace to replace, so nothing was saved. Leave out \"replace\" to save it as a new analysis.")));
    }
    let identity = sha256_json(&json!(["time_impact.save", workspace.display().to_string(), name, analysis, report, digest]))?;
    Ok((SavePlan { workspace, name, analysis, report, notes, identity }, row))
}

fn stage_save(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (plan, replaced) = save_plan(ask)?;
    let subject = format!("Saved Time Impact Analysis {}", plan.name);
    let line = |field: &str, before: String, after: String| Line { subject: subject.clone(), field: field.into(), before, after };
    let r = &plan.report;
    let mut lines = vec![
        line("Saved analysis", replaced.as_ref().map_or("(none)".to_owned(), saved_words), format!("{} (delay {})", r.event, delay_words(r.delay.as_ref().map(|d| d.days)))),
        line("Kept in", if replaced.is_some() { plan.workspace.display().to_string() } else { "(none)".into() }, plan.workspace.display().to_string()),
        line("Update", "(none)".into(), format!("{} (data date {})", r.update.label, r.update.data_date)),
        line("Finish without the event", "(none)".into(), r.finish_without.clone().unwrap_or_else(|| "not calculated".into())),
        line("Finish with the event", "(none)".into(), r.finish_with.clone().unwrap_or_else(|| "not calculated".into())),
    ];
    lines.extend(plan.notes.iter().map(|n| line("Note", "(none)".into(), n.text.clone())));
    let mut warnings = Vec::new();
    if replaced.is_some() {
        warnings.push(format!("A saved analysis named {} exists; the Commit replaces it with this result.", plan.name));
    }
    let details = json!({"workspace": plan.workspace.display().to_string(), "replaces": replaced.is_some(), "report": plan.report});
    Ok(Staged::target(plan.identity.clone(), lines, warnings, details, commit_save))
}

fn commit_save(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let (plan, _) = save_plan(ask)?;
    if plan.identity != identity {
        return Err(AgentError::new(Code::PreviewMismatch, "The analysis's result or the saved analysis changed since the Preview. Nothing was written; Preview again."));
    }
    tia::saved::save_with_request_in(&RecordStore::local(&plan.workspace), &plan.name, &plan.analysis, &plan.report, Some(&plan.notes), None).map_err(AgentError::from_command)?;
    Ok(json!({"saved": plan.name, "workspace": plan.workspace.display().to_string()}))
}

pub(crate) static SAVE: ReviewedTarget = ReviewedTarget {
    name: "time_impact.save",
    area: Area::Reports,
    targets: Targets::Local,
    effect: Effect::File,
    summary: "Keep a Time Impact Analysis in the workspace under a name, with its request, its result calculated now and the analyst's notes, as `sam-scheduler time-impact --save NAME` does. A saved analysis of the same name is replaced only with \"replace\": true (as the command line needs --replace); the Preview says so. Nothing is saved when the fragment cannot be calculated. The update and the workspace's projects are never changed.",
    schema: || object(json!({
        "name": string("The name to keep it under (letters, digits, spaces and - _ . ( ); other characters become _)."),
        "request": open_object(json!({}), &["update", "event", "notice_date", "fragment"], "The analysis, exactly as time_impact.run takes it."),
        "notes": array(string("One note."), "The analyst's notes kept with it; none by default."),
        "replace": boolean("True to replace the saved analysis of this name (required when the name exists, as --replace is on the command line)."),
    }), &["name", "request"]),
    example: || json!({"name": "RFI 118 pump bases", "request": {
        "update": {"kind": "revision", "project_id": "NYPS"},
        "event": "Revised pump specification (RFI 118)",
        "notice_date": "2027-05-12",
        "fragment": {
            "activities": [{"id": "F-01", "name": "Redesign pump bases", "duration_days": 15}],
            "ties": [{"predecessor": "A0820", "successor": "F-01"}, {"predecessor": "F-01", "successor": "A1300"}]}},
        "notes": ["Notice received 12 May; owner's letter ref. 0412."]}),
    stage: stage_save,
};

// ---- time_impact.delete ----

fn delete_plan(ask: &TargetAsk<'_>) -> Result<(PathBuf, String, tia::saved::Listed, String), AgentError> {
    let named: Named = parse(ask.request)?;
    let workspace = workspace_file(ask.opened)?;
    let name = tia::saved::clean_name(&named.name).map_err(AgentError::from_command)?;
    let (digest, row) = saved_now(&workspace, &name);
    let (Some(digest), Some(row)) = (digest, row) else {
        return Err(AgentError::new(Code::NotFound, format!("No saved Time Impact Analysis is named {name}. time_impact.list_saved shows the saved ones.")));
    };
    let identity = sha256_json(&json!(["time_impact.delete", workspace.display().to_string(), name, digest]))?;
    Ok((workspace, name, row, identity))
}

fn stage_delete(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (workspace, name, row, identity) = delete_plan(ask)?;
    let subject = format!("Saved Time Impact Analysis {name}");
    let lines = vec![
        Line { subject: subject.clone(), field: "Saved analysis".into(), before: saved_words(&row), after: "(deleted)".into() },
        Line { subject, field: "Kept in".into(), before: workspace.display().to_string(), after: "(deleted)".into() },
    ];
    Ok(Staged::target(identity, lines, vec![], json!({"workspace": workspace.display().to_string()}), commit_delete))
}

fn commit_delete(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let (workspace, name, _, now) = delete_plan(ask)?;
    if now != identity {
        return Err(AgentError::new(Code::PreviewMismatch, "The saved analysis changed since the Preview. Nothing was deleted; Preview again."));
    }
    tia::saved::delete_in(&RecordStore::local(&workspace), &name, None).map_err(AgentError::from_command)?;
    Ok(json!({"deleted": name, "workspace": workspace.display().to_string()}))
}

pub(crate) static DELETE: ReviewedTarget = ReviewedTarget {
    name: "time_impact.delete",
    area: Area::Reports,
    targets: Targets::Local,
    effect: Effect::File,
    summary: "Delete a Time Impact Analysis saved in the workspace, by name, as `sam-scheduler time-impact --delete NAME` does. The Preview shows the analysis (event, delay, when saved); the Commit deletes it only if the analysis is still the one the Preview read.",
    schema: || object(json!({"name": string("The saved analysis's name, as time_impact.list_saved shows it.")}), &["name"]),
    example: || json!({"name": "RFI 118 pump bases"}),
    stage: stage_delete,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed_target(&SAVE);
    builder.reviewed_target(&DELETE);
    builder.read(Read {
        name: "time_impact.run",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "Time Impact Analysis: a fragment of new activities and ties (an event) inserted into a copy of an update (an XER or XML file, or a workspace project's revision or baseline), calculated by SAM without and with the fragment. Returns the finish without and with, the delay in working days, the float the fragment used, the milestones moved and the driving path through the event. Reads only; the update is never changed. A fragment holds at most 500 new activities and 2000 ties.",
        schema: || {
            object(
                json!({"request": open_object(json!({}), &["update", "event", "notice_date", "fragment"],
                    "update: {kind: file, path} | {kind: revision, project_id, revision?} | {kind: baseline, project_id, baseline_id}; event: name; notice_date: YYYY-MM-DD; fragment: {activities: [{id, name, duration_days, calendar?}], ties: [{predecessor, successor, type? (FS, SS, FF, SF), lag_days?}]} (at most 500 new activities and 2000 ties; a larger fragment is refused); milestones?: [activity IDs] (none: every milestone); calendar?: calendar ID working days are counted on; name?.")}),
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
            let analysis = analysis_request(context, body.request)?;
            let report = tia::run_plain(&analysis, opened.store()).map_err(AgentError::from_command)?;
            // A refused fragment is an error, as time_impact.save treats it, not a success with an empty result.
            if !report.refusals.is_empty() {
                return Err(AgentError::invalid(report.refusal_message()));
            }
            show(sam_commands::window_analysis::export::without_folders(&report))
        }),
    });
    builder.read(Read {
        name: "time_impact.list_saved",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "The Time Impact Analyses saved in the workspace: name, event, update, delay and when saved. Reads only.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(|opened, request| {
            let _: Empty = parse(request)?;
            let workspace = workspace_file(opened)?;
            show(tia::saved::list_in(&RecordStore::local(&workspace)))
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
            show(tia::saved::open_in(&RecordStore::local(&workspace), &named.name, Some(&workspace)).map(|(opened, _)| opened))
        }),
    });
}
