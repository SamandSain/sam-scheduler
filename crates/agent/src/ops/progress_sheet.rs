//! The Excel progress sheet for an agent (plan 0.4, section 3): `progress_sheet.export` writes a new workbook (a reviewed
//! file: Preview, then Commit), `progress_sheet.preview` reads a sheet and says what each filled cell would do (a read:
//! the workbook and the project are never changed), and `progress_sheet.import` (named as the desktop's Import Progress Sheet; a name with "apply" is refused by the agent policy) stages the sheet's changes as the ordinary
//! activity edits through the reviewed Preview and Commit, so nothing is written before the Commit. The reads and
//! reviewed steps are the command line's own (`sam-scheduler progress-sheet export | preview | apply`).
use super::activities::{commit_built, stage_built};
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Line, Reviewed, Staged};
use crate::schema::{array, boolean, object, one_of, open_object, string};
use crate::target::Targets;
use sam_commands::Command;
use sam_commands::progress_sheet::{ActivityChoice, ExportColumns, ExportOptions, apply, export, import};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed(&EXPORT);
    builder.reviewed(&APPLY);
    builder.read(Read {
        name: "progress_sheet.preview",
        area: Area::Exchange,
        targets: Targets::Both,
        summary: "Read a progress sheet (an .xlsx written by progress_sheet.export and filled in) and say, per filled cell, whether it is unchanged, changes (with its knock-ons), needs a person or is not read (an activity not in the project), plus the notes for each Notebook. A sheet without the SAM fingerprint or from another project is refused in plain words. Reads only: the workbook and the project are not changed. progress_sheet.import stages the changes.",
        schema: || object(json!({"file": string("The filled-in progress sheet (.xlsx). A restricted agent reads only inside its read folders."), "data_date": string("Optional: move the project's data date here (YYYY-MM-DD or YYYY-MM-DD HH:MM) before the sheet's actuals; actuals up to it are valid. progress_sheet.preview names the date the sheet suggests (suggested_data_date).")}), &["file"]),
        example: || json!({"file": "D:/Schedules/NYPS/Progress/NYPS progress to 24-May-27.xlsx"}),
        run: ReadRun::ScopedProject(|context, project, request| {
            let request: FileRequest = parse(request)?;
            let path = context.input_path(&request.file)?;
            let preview = import::preview_file_at(project.session.state(), project.revision(), &path, request.data_date.as_deref()).map_err(AgentError::from_command)?;
            util::to_json(&preview)
        }),
    });
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRequest {
    file: String,
    /// Move the project's data date here (YYYY-MM-DD or YYYY-MM-DD HH:MM) before the sheet's actuals.
    #[serde(default)]
    data_date: Option<String>,
}

// ---- export ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    file: String,
    #[serde(default)]
    activities: Option<ActivityChoice>,
    #[serde(default = "yes")]
    one_sheet_per_wbs: bool,
    #[serde(default)]
    columns: Option<ExportColumns>,
}

fn yes() -> bool {
    true
}

pub(crate) static EXPORT: Reviewed = Reviewed {
    name: "progress_sheet.export",
    area: Area::Exchange,
    targets: Targets::Both,
    effect: Effect::File,
    summary: "Write the unfinished work as a new Excel progress sheet for the field to fill in: one sheet per WBS element (or one sheet), planned dates, and shaded cells for Actual Start, Actual Finish, Remaining (days), optionally % Complete and Notes. The sheet carries this project's fingerprint and data date. Reviewed: the Preview lists the sheets and counts, the Commit writes the new file (never over an existing one).",
    schema: || object(json!({
        "file": string("The new .xlsx file. A restricted agent writes only inside its export folders (a bare name goes into the first)."),
        "activities": open_object(json!({
            "kind": one_of(&["starting_by", "all_unfinished", "given"], "Which activities."),
            "date": string("starting_by: the date, YYYY-MM-DD."),
            "ids": array(string("An Activity ID."), "given: the Activity IDs."),
        }), &["kind"], "Default: unfinished work starting within three weeks of the data date."),
        "one_sheet_per_wbs": boolean("True (default): one sheet per WBS element; false: one sheet."),
        "columns": open_object(json!({
            "actuals": boolean("Actual Start, Actual Finish and Remaining (default true)."),
            "percent_complete": boolean("% Complete (default false)."),
            "notes": boolean("A notes column (default true)."),
        }), &[], "Which cells to fill."),
    }), &["file"]),
    example: || json!({"file": "NYPS progress.xlsx", "activities": {"kind": "starting_by", "date": "2027-05-24"}}),
    stage: stage_export,
};

fn export_options(ask: &Ask<'_>) -> Result<ExportOptions, AgentError> {
    let request: ExportRequest = parse(ask.request)?;
    let path = ask.context.output_path_ext(&request.file, &["xlsx"])?;
    let state = ask.project.session.state();
    let activities = match request.activities {
        Some(a) => a,
        None => ActivityChoice::StartingBy { date: export::summary(state, &[], None).map_err(AgentError::from_command)?.default_date },
    };
    Ok(ExportOptions { activities, one_sheet_per_wbs: request.one_sheet_per_wbs, columns: request.columns.unwrap_or_default(), file: path.display().to_string() })
}

/// What the Preview's approval is bound to: the project, its revision and the sheets the file will hold.
fn export_identity(ask: &Ask<'_>, options: &ExportOptions) -> Result<(String, sam_commands::progress_sheet::ExportReport), AgentError> {
    let (_, report) = export::build(ask.project.session.state(), ask.project.revision(), options, "").map_err(AgentError::from_command)?;
    let bound = json!([ask.project.id, ask.project.revision(), options, report.sheets, report.activities, report.columns]);
    let bytes = serde_json::to_vec(&bound).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?;
    Ok((sam_domain::sha256(&bytes), report))
}

fn stage_export(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let options = export_options(ask)?;
    let (identity, report) = export_identity(ask, &options)?;
    let line = |field: &str, after: String| Line { subject: "Progress sheet".into(), field: field.into(), before: "(none)".into(), after };
    let mut lines = vec![line("File", options.file.clone()), line("Activities", report.activities.to_string()), line("Columns", report.columns.join(", "))];
    lines.extend(report.sheets.iter().map(|s| line("Sheet", format!("{} ({} activities)", s.name, s.activities))));
    let details = json!({"file": options.file, "report": util::to_json(&report)?});
    Ok(Staged::file(identity, lines, Vec::new(), details, write_export))
}

fn write_export(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let options = export_options(ask)?;
    let (now, _) = export_identity(ask, &options)?;
    if now != identity {
        return Err(AgentError::new(Code::PreviewMismatch, "The project changed since the Preview. Preview again."));
    }
    let report = export::write_new(ask.project.session.state(), ask.project.revision(), &options, &export::exported_now()).map_err(AgentError::from_command)?;
    util::to_json(&report)
}

// ---- apply ----

pub(crate) static APPLY: Reviewed = Reviewed {
    name: "progress_sheet.import",
    area: Area::Exchange,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Bring a filled-in progress sheet into the project as the ordinary activity edits: actual start, actual finish, remaining duration and status (an actual finish makes Remaining 0 and the status Completed; an actual start makes it In Progress), % Complete, and the sheet's notes in each activity's Notebook under the topic Progress. The Preview lists every change and writes nothing; the Commit saves exactly that. Cells that need a person (see progress_sheet.preview) are left out. Run schedule afterwards.",
    schema: || object(json!({"file": string("The filled-in progress sheet (.xlsx). A restricted agent reads only inside its read folders."), "data_date": string("Optional: move the project's data date here (YYYY-MM-DD or YYYY-MM-DD HH:MM) before the sheet's actuals; actuals up to it are valid. progress_sheet.preview names the date the sheet suggests (suggested_data_date).")}), &["file"]),
    example: || json!({"file": "D:/Schedules/NYPS/Progress/NYPS progress to 24-May-27.xlsx"}),
    stage: stage_apply,
};

fn apply_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    let request: FileRequest = parse(ask.request)?;
    let path = ask.context.input_path(&request.file)?;
    let preview = import::preview_file_at(ask.project.session.state(), ask.project.revision(), &path, request.data_date.as_deref()).map_err(AgentError::from_command)?;
    let changes = apply::changes(ask.project.session.state(), &preview).map_err(AgentError::invalid)?;
    Ok(changes.into_iter().map(Command::from).collect())
}

fn stage_apply(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    stage_built(ask, apply_commands, commit_apply)
}

fn commit_apply(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    commit_built(ask, apply_commands, identity)
}
