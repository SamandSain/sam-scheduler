//! `sam-scheduler window-analysis`: the Window Analysis report from schedule updates, written to a new.json,.html or.xlsx
//! file. Read only: the update files and the workspace are never written.
use sam_commands::window_analysis::{self, Request, UpdateRequest, export, report::{Basis, Source, Unit}};
use std::path::Path;

pub const HELP: &str = "\nWindow Analysis (how far each period between two schedule updates moved the finish, split into progress and revisions):\n  sam-scheduler window-analysis --update FILE [--update FILE ...] [--workspace DB --project ID [--current] [--revision N ...] [--baseline ID ...]] [--milestone ID ...] [--calendar-days | --calendar ID] [--no-half-step] [--use-file-dates] [--near DAYS] [--name NAME] [--window-end-date YYYY-MM-DD ...] [--window-end-milestone ID ...] [--import-context CONTEXT.json] --out NEW_FILE\nUpdates are MPP, XER or XML files (or a ZIP of one) and, with --workspace and --project, that project's current state (--current), saved revisions (--revision) and baselines (--baseline). They are read, never changed, and sorted by data date. Each is recalculated by SAM at its own data date with its own saved options; the file's own dates are kept beside. A window is the time between two updates next to each other, or, with --window-end-date or --window-end-milestone, from one chosen end to the next. Movement is counted in working days of each window's project default calendar (--calendar ID picks another, --calendar-days counts calendar days). --milestone adds a finish to measure. --near is how many days of total float count as near the longest path (default 15). --no-half-step skips the progress / revision split; --use-file-dates uses each file's own dates as they are (no recalculation, no split). NEW_FILE ends in .json (the report), .html (one page) or .xlsx (one sheet per section) and must not exist. Two updates with the same data date, or of different projects, are refused with the reason. Exit: 0 success; 2 invalid input or refusal.";

pub fn run(args: &[&str]) -> Result<u8, String> {
    let (request, workspace, out) = parse(args)?;
    let out = out.ok_or("Name the new file to write with --out NEW_FILE (.json, .html or .xlsx).")?;
    // The workspace connection is opened on the command stack's own thread.
    let report = sam_commands::on_command_stack(move || {
        let store = match &workspace {
            Some(path) => Some(sam_storage::Workspace::open(Path::new(path))?),
            None => None,
        };
        window_analysis::run_plain(&request, store.as_ref()).map(|report| report)
    })?;
    export::write(&report, Path::new(&out))?;
    println!("Window analysis written to {out}: {}, {}; the forecast finish moved {}.",
        sam_commands::window_analysis::counted(report.summary.updates, "update", "updates"),
        sam_commands::window_analysis::counted(report.summary.windows, "window", "windows"),
        report.summary.total_movement.as_ref().map_or("by an amount that could not be measured".to_owned(), |m| format!("{:+} {}", m.days, match report.settings.unit { Unit::WorkingDays => "working days", Unit::CalendarDays => "calendar days" })));
    Ok(0)
}

/// `YYYY-MM-DD` naming a day that exists (2027-02-30 does not).
fn is_calendar_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let [y, m, d] = parts.as_slice() else { return false };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 || !text.bytes().all(|b| b == b'-' || b.is_ascii_digit()) {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<u32>(), m.parse::<u32>(), d.parse::<u32>()) else { return false };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=last).contains(&d)
}

/// The request, the workspace path and the output file named by the arguments.
pub fn parse(args: &[&str]) -> Result<(Request, Option<String>, Option<String>), String> {
    let mut updates: Vec<UpdateRequest> = vec![];
    let (mut workspace, mut project, mut out) = (None::<String>, None::<String>, None::<String>);
    let (mut current, mut revisions, mut baselines) = (false, vec![], vec![]);
    let mut request = Request::new(vec![]);
        let mut i = 0;
    let value = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).map(|a| (*a).to_owned()).ok_or_else(|| format!("{name} needs a value."))
    };
    while i < args.len() {
        match args[i] {
            "--update" => updates.push(UpdateRequest::file(&value(&mut i, "--update")?)),
            "--workspace" => workspace = Some(value(&mut i, "--workspace")?),
            "--project" => project = Some(value(&mut i, "--project")?),
            "--current" => current = true,
            "--revision" => revisions.push(value(&mut i, "--revision")?.parse::<i64>().map_err(|_| "--revision needs a revision number.".to_owned())?),
            "--baseline" => baselines.push(value(&mut i, "--baseline")?),
            "--milestone" => request.settings.milestones.push(value(&mut i, "--milestone")?),
            "--calendar-days" => request.settings.unit = Unit::CalendarDays,
            "--calendar" => request.settings.calendar = Some(value(&mut i, "--calendar")?),
            "--no-half-step" => request.settings.half_step = false,
            "--use-file-dates" => request.settings.basis = Basis::FileDates,
            "--near" => request.settings.near_days = value(&mut i, "--near")?.parse().map_err(|_| "--near needs a whole number of days.".to_owned())?,
            "--name" => {
                let name = value(&mut i, "--name")?;
                if name.trim().is_empty() {
                    return Err("--name needs a name for the analysis, not an empty one. Give it words, or leave --name out.".into());
                }
                request.name = Some(name);
            }
            "--window-end-date" => {
                let date = value(&mut i, "--window-end-date")?;
                if !is_calendar_date(date.trim()) {
                    return Err(format!("{date} is not a date. Write --window-end-date as YYYY-MM-DD, for example 2027-03-01. For a milestone use --window-end-milestone ID."));
                }
                request.settings.window_ends.push(date.trim().to_owned());
            }
            "--window-end-milestone" => request.settings.window_ends.push(value(&mut i, "--window-end-milestone")?),
            "--import-context" => {
                let path = value(&mut i, "--import-context")?;
                let bytes = sam_compare::read_json_bytes(std::path::Path::new(&path))?;
                request.settings.import_context = Some(serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?);
            }
            "--out" => out = Some(value(&mut i, "--out")?),
            other => return Err(format!("Unknown window-analysis option {other}. Run sam-scheduler help all for the options.")),
        }
        i += 1;
    }
    if request.settings.unit == Unit::CalendarDays && request.settings.calendar.is_some() {
        return Err("Choose either --calendar-days or --calendar ID, not both.".into());
    }
    if let Some(project_id) = &project {
        if workspace.is_none() {
            return Err("--project names a workspace project: add --workspace DB.".into());
        }
        if current {
            updates.push(UpdateRequest { source: Source::Revision { project_id: project_id.clone(), revision: None }, label: None, included: true, left_out_reason: None });
        }
        for r in revisions {
            updates.push(UpdateRequest { source: Source::Revision { project_id: project_id.clone(), revision: Some(r) }, label: None, included: true, left_out_reason: None });
        }
        for b in baselines {
            updates.push(UpdateRequest { source: Source::Baseline { project_id: project_id.clone(), baseline_id: b }, label: None, included: true, left_out_reason: None });
        }
    } else if current || !revisions.is_empty() || !baselines.is_empty() {
        return Err("--current, --revision and --baseline need --workspace DB --project ID.".into());
    }
    request.updates = updates;
    if !request.settings.window_ends.is_empty() {
        request.settings.windows = "chosen".into();
    }
    Ok((request, workspace, out))
}
