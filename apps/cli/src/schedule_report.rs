//! `sam-scheduler schedule-report`: one of the six Schedule Reports of a saved project, written to a new.pdf,.html,.xlsx
//! or.json file. Read only: the workspace and the project are never written.
use sam_commands::schedule_reports::{self, Options, Output, Period, ReportKind};
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "\nSchedule Reports (the six reports a scheduler prints for a progress update or a submission):\n  sam-scheduler schedule-report KIND --workspace DB --project ID --out NEW_FILE [--weeks 3|6] [--from DATE] [--to DATE] [--no-wbs-groups] [--no-bars] [--all-work] [--baseline-bars] [--float-days N] [--paper \"A3 landscape\"]\nKIND is look-ahead, progress, critical, milestones, variance or open-ends. The report reads the project as saved with its last Schedule, so Schedule it first. NEW_FILE ends in .pdf, .html, .xlsx (Excel) or .json (the data the MCP operation schedule_report.run returns) and must not exist.\n  look-ahead: unfinished work that starts or runs by the end of the period (--weeks 3 or 6 from the data date, or --from and --to), by WBS unless --no-wbs-groups, with daily bars unless --no-bars, grey baseline bars with --baseline-bars; --all-work adds finished work that falls in the period.\n  progress: what started, finished or moved on from the last recorded submission's data date (or --from) to the data date (or --to).\n  critical: the longest path in order, then activities with total float of --float-days (default 10) working days or less.\n  milestones: every milestone against the project baseline. variance: start and finish against the project baseline, largest finish slip first (negative = later than the baseline; counted in working days of the project's default calendar). open-ends: activities missing a predecessor or a successor, and every constraint, with the reasons marked deliberate in Schedule Health.\n--paper is A3, A4, Letter or Tabloid with landscape or portrait (default A3 landscape) and matters for .pdf. Exit: 0 success; 2 invalid input or refusal.";

pub fn run(args: &[&str]) -> Result<u8, String> {
    let (options, workspace, project, out) = parse(args)?;
    let workspace = workspace.ok_or("Name the workspace with --workspace DB.")?;
    let project = project.ok_or("Name the project with --project ID.")?;
    let out = out.ok_or("Name the new file to write with --out NEW_FILE (.pdf, .html, .xlsx or .json).")?;
    let (options, bytes) = {
        let (options, workspace, project) = (options, workspace.clone(), project);
        sam_commands::on_command_stack(move || {
            let store = Workspace::open_read_only(Path::new(&workspace))?;
            let session = sam_commands::Session::open(&store, &project)?;
            let report = schedule_reports::run(&session, &options, Some(Path::new(&workspace)))?;
            let bytes = schedule_reports::render(&report, &options)?;
            Ok((options, bytes))
        })?
    };
    super::write_new(Path::new(&out), &bytes)?;
    println!("{} written to {out}.", options.kind.title());
    if let Some(note) = sam_commands::report_page::take_missing_letters_note() {
        println!("{note}");
    }
    Ok(0)
}

/// The options, the workspace, the project and the output file named by the arguments.
pub fn parse(args: &[&str]) -> Result<(Options, Option<String>, Option<String>, Option<String>), String> {
    let kind = ReportKind::parse(args.first().ok_or("Name the report: look-ahead, progress, critical, milestones, variance or open-ends.")?)?;
    let mut options = Options::new(kind);
    let (mut workspace, mut project, mut out) = (None::<String>, None::<String>, None::<String>);
    let (mut weeks, mut from, mut to) = (None::<u32>, None::<String>, None::<String>);
    let mut i = 1;
    let value = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).map(|a| (*a).to_owned()).ok_or_else(|| format!("{name} needs a value."))
    };
    while i < args.len() {
        match args[i] {
            "--workspace" => workspace = Some(value(&mut i, "--workspace")?),
            "--project" => project = Some(value(&mut i, "--project")?),
            "--out" => out = Some(value(&mut i, "--out")?),
            "--weeks" => weeks = Some(value(&mut i, "--weeks")?.parse().map_err(|_| "--weeks needs 3 or 6.".to_owned())?),
            "--from" => from = Some(value(&mut i, "--from")?),
            "--to" => to = Some(value(&mut i, "--to")?),
            "--no-wbs-groups" => options.group_by_wbs = false,
            "--no-bars" => options.bars = false,
            "--all-work" => options.only_unfinished = false,
            "--baseline-bars" => options.baseline_bars = true,
            "--float-days" => options.critical_float_days = value(&mut i, "--float-days")?.parse().map_err(|_| "--float-days needs a whole number of working days.".to_owned())?,
            "--paper" => options.paper = sam_commands::report_page::Paper::parse(&value(&mut i, "--paper")?)?,
            other => return Err(format!("Unknown schedule-report option {other}. Run sam-scheduler help all for the options.")),
        }
        i += 1;
    }
    if from.is_some() || to.is_some() {
        if weeks.is_some() {
            return Err("Choose either --weeks or --from / --to, not both.".into());
        }
        options.period = Some(Period::FromTo { from, to });
    } else {
        match weeks {
            Some(3) => options.period = Some(Period::Next3Weeks),
            Some(6) => options.period = Some(Period::Next6Weeks),
            Some(_) => return Err("--weeks is 3 or 6.".into()),
            None => {}
        }
    }
    if let Some(file) = &out {
        options.output = Output::from_extension(file).ok_or("The output file must end in .pdf, .html, .xlsx or .json.")?;
    }
    Ok((options, workspace, project, out))
}
