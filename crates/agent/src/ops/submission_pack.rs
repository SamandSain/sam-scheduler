//! The Submission Pack for an agent (plan 0.4, section 5): `submission_pack.build` writes the month's package into a folder
//! (a reviewed file effect: the Preview lists every file the pack would write and the folder, the Commit writes them, never
//! over an existing file, and records the pack in the workspace as the submission the next one compares against), and
//! `submission_pack.list` reads the recorded submissions. The same engine and the same file list as
//! `sam-scheduler submission-pack`; the layouts are printed to PDF by the desktop, so an agent's pack lists them as
//! printed by the desktop. Nothing is written into the project.
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Line, Reviewed, Staged};
use crate::schema::{array, boolean, object, string};
use crate::target::{Opened, Project, Targets};
use sam_commands::submission_pack::{self, BuildRequest, Choices};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

fn workspace_file(project: &Project) -> Result<PathBuf, AgentError> {
    match &project.opened {
        Opened::Local { path, .. } => Ok(path.clone()),
        Opened::Shared { .. } => Err(AgentError::new(Code::NotSupported, "A Submission Pack is recorded in a local workspace; name a workspace.")),
    }
}

fn list(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let workspace = workspace_file(project)?;
    util::to_json(&submission_pack::record::list(&workspace, &project.id))
}

/// The folder the pack goes into: an existing folder or a new one, inside the agent's export folders when restricted.
fn pack_folder(ask: &Ask<'_>, folder: &str) -> Result<PathBuf, AgentError> {
    let probe = Path::new(folder).join(".sam-pack-probe");
    if let Ok(path) = ask.context.output_path(&probe.display().to_string())
        && let Some(parent) = path.parent()
    {
        return Ok(parent.to_path_buf());
    }
    ask.context.output_path(folder)
}

/// The request to build and the files it would write, with the folder checked against the agent's scope.
fn built_request(ask: &Ask<'_>) -> Result<(BuildRequest, Vec<String>, PathBuf), AgentError> {
    let choices: Choices = parse(ask.request)?;
    let workspace = workspace_file(ask.project)?;
    let mut request = submission_pack::resolve(&ask.project.session, &workspace, &choices).map_err(AgentError::from_command)?;
    let folder = pack_folder(ask, &request.folder)?;
    request.folder = folder.display().to_string();
    let files = submission_pack::plan(&ask.project.session, &workspace, &request).map_err(AgentError::from_command)?;
    Ok((request, files, workspace))
}

fn stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let (request, files, workspace) = built_request(ask)?;
    let identity = sam_domain::sha256(&serde_json::to_vec(&json!([ask.project.id, ask.project.revision(), request.name, request.compared_with, request.settings, request.folder, files])).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?);
    let line = |field: &str, after: String| Line { subject: "Submission Pack".into(), field: field.into(), before: "(none)".into(), after };
    let mut lines = vec![
        line("Pack", request.name.clone()),
        line("Folder", request.folder.clone()),
        line("Compared with", request.compared_with.clone().unwrap_or_else(|| "Nothing: the first submission".into())),
    ];
    lines.extend(files.iter().map(|f| line("File", f.clone())));
    let details = json!({"folder": request.folder, "files": files, "pack_settings_kept_in": workspace.display().to_string()});
    Ok(Staged::file(identity, lines, vec![], details, write))
}

fn write(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let (request, files, workspace) = built_request(ask)?;
    let now = sam_domain::sha256(&serde_json::to_vec(&json!([ask.project.id, ask.project.revision(), request.name, request.compared_with, request.settings, request.folder, files])).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?);
    if now != identity {
        return Err(AgentError::new(Code::PreviewMismatch, "The project or the pack's choices changed since the Preview. Preview again."));
    }
    let built = submission_pack::build(&ask.project.session, &workspace, &request).map_err(AgentError::from_command)?;
    submission_pack::settings::save(&workspace, &ask.project.id, &request.settings).map_err(AgentError::from_command)?;
    util::to_json(&built)
}

fn schema() -> Value {
    object(
        json!({
            "name": string("The pack's name, for example \"UP04, May 2027\"; default: the next number after the recorded submissions and the data date's month."),
            "folder": string("The folder to build into (created when missing); default: Submissions\\PROJECT\\UP04 beside the workspace. A restricted agent writes only inside its export folders."),
            "compared_with": string("The recorded submission to compare with (its short name, for example \"UP03\"); default: the last recorded."),
            "first": boolean("True: compare with nothing (the first submission)."),
            "xer": boolean("The schedule file (XER); default true."),
            "xer_version": string("The XER file version, one of the versions the XER export offers; default \"22.12 and later\" (the file carries a 22.12 header or newer; the old name \"25.12 or later\" is still accepted)."),
            "health": boolean("The Schedule Health report (PDF); default true. A failing check never blocks the pack."),
            "changes": boolean("The changes since the compared-with submission (PDF and Excel); default true; none when there is nothing to compare with."),
            "layouts": boolean("Layouts to print to PDF. Only the desktop draws a layout: this operation prints no layout PDF; the pack lists the layouts as to be printed by the desktop (Tools > Submission Pack)."),
            "layout_names": array(string("The name of a saved layout of the project."), "The saved layouts to print, replacing the saved choice. This operation draws no layout PDF; the pack lists each as to be printed by the desktop (Tools > Submission Pack). A name the project does not have is refused."),
            "reports": boolean("The chosen reports in one PDF; default true."),
            "report_kinds": array(string("milestones, variance, critical, look-ahead, progress or open-ends."), "The reports to include, replacing the saved choice."),
            "narrative": boolean("The narrative draft (Word) with the facts filled in; default true."),
            "window_analysis": string("The name of a saved Window Analysis of this project to include."),
            "zip": boolean("Also one .zip holding the files and contents.txt; default true."),
        }),
        &[],
)
}

pub(crate) static BUILD: Reviewed = Reviewed {
    name: "submission_pack.build",
    area: Area::Exchange,
    targets: Targets::Local,
    effect: Effect::File,
    summary: "Build the month's Submission Pack into a folder: the schedule file (XER), the Schedule Health report, the changes since the last submission (PDF and Excel), the chosen reports, a narrative draft (Word) with the facts filled in, contents.txt with every file's size and SHA-256, and a .zip. Records the pack inside the workspace as the submission the next pack compares against. Reviewed: the Preview lists every file; the Commit writes them, never over an existing file. The project is not changed; a failing Schedule Health check never blocks. The layouts are printed by the desktop and are listed as printed by the desktop.",
    schema,
    example: || json!({"name": "UP04, May 2027", "folder": "NYPS UP04"}),
    stage,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed(&BUILD);
    builder.read(Read {
        name: "submission_pack.list",
        area: Area::Exchange,
        targets: Targets::Local,
        summary: "The submissions recorded for the project, newest first: name, data date, when packed, folder, every file with its SHA-256, and a copy of the schedule file the next pack compares against (kept in the workspace). Reads only.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(list),
    });
}
