//! `sam-scheduler submission-pack`: builds the month's submission package from a project (`build`), lists the recorded
//! submissions (`list`) and shows or changes the project's pack settings (`settings`). The same engine as the desktop's
//! Tools > Submission Pack and the MCP operation `submission_pack.build`; the layouts are printed to PDF by the desktop,
//! so a pack built here lists them as "printed by the desktop" in contents.txt.
use sam_commands::submission_pack::{self, Choices};
use std::path::Path;

pub const HELP: &str = "\nSubmission Pack (the month's package from one update: schedule file, Schedule Health report, changes since the last submission, reports, narrative draft, contents list):\n  sam-scheduler submission-pack build --workspace DB --project ID [--folder DIR] [--name NAME] [--compared-with SUBMISSION | --first] [pack choices] [--preview]\n  sam-scheduler submission-pack list --workspace DB --project ID\n  sam-scheduler submission-pack settings --workspace DB --project ID [pack choices]\nPack choices: --no-xer, --xer-version VERSION, --no-health, --no-changes, --no-layouts, --layout NAME (a saved layout of the project to print; repeat it for several; they replace the saved choice), --no-reports, --reports milestones,baseline-variance,critical-activities (the reports to include, replacing the saved choice), --no-narrative, --window-analysis NAME (a saved Window Analysis of the project), --no-zip. Without choices the project's saved ones are used (everything but the Window Analysis). settings with choices saves them for the next pack; build uses them for this pack and saves them. The name defaults to the next number and the data date's month (UP04, May 2027), the comparison to the last recorded submission, the folder to Submission Packs\\PROJECT\\UP04 beside the workspace. --preview lists the files the pack would hold and writes nothing. The pack never overwrites: a file that exists in the folder refuses the build, named. A failing Schedule Health check never blocks the pack. The project is never changed; the pack is recorded inside the workspace file so the next pack compares against it and Window Analysis can add it as an update. The layouts are printed by the desktop: a pack built here lists them as printed by the desktop in contents.txt. Exit: 0 success; 2 invalid input or refusal.";

#[derive(Default)]
struct Args {
    workspace: Option<String>,
    project: Option<String>,
    preview: bool,
    choices: Choices,
}

fn parse(args: &[&str]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut i = 0;
    let value = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).map(|v| (*v).to_owned()).ok_or_else(|| format!("{name} needs a value."))
    };
    while i < args.len() {
        let c = &mut a.choices;
        match args[i] {
            "--workspace" => a.workspace = Some(value(&mut i, "--workspace")?),
            "--project" => a.project = Some(value(&mut i, "--project")?),
            "--folder" => c.folder = Some(value(&mut i, "--folder")?),
            "--name" => c.name = Some(value(&mut i, "--name")?),
            "--compared-with" => c.compared_with = Some(value(&mut i, "--compared-with")?),
            "--first" => c.first = true,
            "--preview" => a.preview = true,
            "--no-xer" => c.xer = Some(false),
            "--xer-version" => c.xer_version = Some(value(&mut i, "--xer-version")?),
            "--no-health" => c.health = Some(false),
            "--no-changes" => c.changes = Some(false),
            "--no-layouts" => c.layouts = Some(false),
            "--layout" => c.layout_names.get_or_insert_with(Vec::new).push(value(&mut i, "--layout")?),
            "--no-reports" => c.reports = Some(false),
            "--reports" => c.report_kinds = Some(value(&mut i, "--reports")?.split(',').map(|w| w.trim().to_owned()).filter(|w| !w.is_empty()).collect()),
            "--no-narrative" => c.narrative = Some(false),
            "--window-analysis" => c.window_analysis = Some(value(&mut i, "--window-analysis")?),
            "--no-zip" => c.zip = Some(false),
            other => return Err(format!("Unknown submission-pack option {other}. Run sam-scheduler help all for the options.")),
        }
        i += 1;
    }
    Ok(a)
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    let (command, rest) = match args.first() {
        Some(&c @ ("build" | "list" | "settings")) => (c, &args[1..]),
        _ => return Err("Say what to do: submission-pack build, list or settings. Run sam-scheduler help all for the options.".into()),
    };
    let a = parse(rest)?;
    let project = a.project.clone().ok_or("Name the project with --project ID.")?;
    let workspace = a.workspace.clone().ok_or("Name the workspace with --workspace DB (a pack is built from a local workspace).")?;
    let a_ref = &a;
    sam_commands::on_command_stack(move || {
        let workspace = Path::new(&workspace);
        match command {
            "list" => {
                let records = submission_pack::record::list(workspace, &project);
                super::print_json(&records)?;
            }
            "settings" => {
                let saved = submission_pack::settings::load(workspace, &project)?;
                if a_ref.choices.changes_settings() {
                    let next = a_ref.choices.apply(saved)?;
                    submission_pack::settings::save(workspace, &project, &next)?;
                    super::print_json(&next)?;
                } else {
                    super::print_json(&saved)?;
                }
            }
            _ => {
                let store = sam_storage::Workspace::open_read_only(workspace)?;
                let session = sam_commands::Session::open(&store, &project)?;
                let request = submission_pack::resolve(&session, workspace, &a_ref.choices)?;
                if a_ref.preview {
                    let files = submission_pack::plan(&session, workspace, &request)?;
                    super::print_json(&files)?;
                } else {
                    let built = submission_pack::build(&session, workspace, &request)?;
                    submission_pack::settings::save(workspace, &project, &request.settings)?;
                    println!("{}", built.summary);
                    println!("{}", built.recorded);
                    for note in &built.notes {
                        println!("{note}");
                    }
                    super::print_json(&built.files)?;
                }
            }
        }
        Ok(0u8)
    })
}
