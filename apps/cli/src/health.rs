//! `sam-scheduler health`: Schedule Health, the 14 standard schedule checks on a project, printed as JSON or written to a new
//!.json,.html or.xlsx file; and the deliberate marks (`health marks`, `health mark`, `health unmark`). Reads the
//! project and changes nothing in it; marking writes only the marks file beside the workspace.
use sam_commands::schedule_health::{self, export, report::{Contents, MarkSubject}};
use sam_domain::check_schedule::Settings;
use std::path::Path;

pub const HELP: &str = "\nSchedule Health (the 14 standard schedule checks: what passes, what fails, which activities cause each failure and how to fix it):\n  sam-scheduler health (--workspace DB | --server ORIGIN) --project ID [--settings SETTINGS.json] [--out NEW_FILE] [--no-items] [--no-fix] [--no-review]\n  sam-scheduler health marks --workspace DB --project ID\n  sam-scheduler health mark --workspace DB --project ID --check N (--activity ID | --predecessor ID --successor ID --type FS) --reason TEXT\n  sam-scheduler health unmark --workspace DB --project ID --check N (--activity ID | --predecessor ID --successor ID --type FS)\nThe checks use the project's saved Check Schedule settings (or --settings, a Check Schedule settings file); checks 1 to 11 and 14 are Check Schedule's own, so the two never disagree. Check 12 adds 600 working days to the first unfinished activity on the longest path in a copy and sees whether the finish follows; check 13 is the critical path length index against the finish target. A check that cannot be counted (for example it needs a baseline) says so; it is never a silent pass or fail. The project is never changed. Without --out the report is printed as JSON; NEW_FILE ends in .json, .html, .xlsx or .pdf and must not exist. --no-items leaves out the activities behind each failed check, --no-fix the advice, --no-review the review items and the deliberate marks. A mark says an item is right on purpose and why; the item is still counted, and every output shows it as deliberate with the reason. Marks are kept inside the workspace file (a backup or copy of the workspace carries them); on a shared server they are kept with the project. Items can be marked on checks 1 to 11 and 14 (checks 2, 3 and 4 list relationships; the others list activities). Exit: 0 success; 2 invalid input or refusal.";

#[derive(Default)]
struct Args {
    workspace: Option<String>,
    server: Option<String>,
    project: Option<String>,
    settings: Option<String>,
    out: Option<String>,
    check: Option<u32>,
    activity: Option<String>,
    predecessor: Option<String>,
    successor: Option<String>,
    kind: Option<String>,
    reason: Option<String>,
    items: bool,
    fix: bool,
    review: bool,
}

fn parse(args: &[&str]) -> Result<Args, String> {
    let mut a = Args { items: true, fix: true, review: true, ..Args::default() };
    let mut i = 0;
    let value = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).map(|v| (*v).to_owned()).ok_or_else(|| format!("{name} needs a value."))
    };
    while i < args.len() {
        match args[i] {
            "--workspace" => a.workspace = Some(value(&mut i, "--workspace")?),
            "--server" => a.server = Some(value(&mut i, "--server")?),
            "--project" => a.project = Some(value(&mut i, "--project")?),
            "--settings" => a.settings = Some(value(&mut i, "--settings")?),
            "--out" => a.out = Some(value(&mut i, "--out")?),
            "--check" => a.check = Some(value(&mut i, "--check")?.parse().map_err(|_| "--check needs a check number from 1 to 14.".to_owned())?),
            "--activity" => a.activity = Some(value(&mut i, "--activity")?),
            "--predecessor" => a.predecessor = Some(value(&mut i, "--predecessor")?),
            "--successor" => a.successor = Some(value(&mut i, "--successor")?),
            "--type" => a.kind = Some(value(&mut i, "--type")?.to_ascii_uppercase()),
            "--reason" => a.reason = Some(value(&mut i, "--reason")?),
            "--no-items" => a.items = false,
            "--no-fix" => a.fix = false,
            "--no-review" => a.review = false,
            other => return Err(format!("Unknown health option {other}. Run sam-scheduler help all for the options.")),
        }
        i += 1;
    }
    Ok(a)
}

fn subject(a: &Args) -> Result<MarkSubject, String> {
    match (&a.activity, &a.predecessor, &a.successor, &a.kind) {
        (Some(activity), None, None, None) => Ok(MarkSubject::Activity { activity: activity.clone() }),
        (None, Some(p), Some(s), Some(t)) => Ok(MarkSubject::Relationship { predecessor: p.clone(), successor: s.clone(), relationship_type: t.clone() }),
        _ => Err("Name the item: --activity ID for an activity, or --predecessor ID --successor ID --type FS for a relationship.".into()),
    }
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    let (command, rest) = match args.first() {
        Some(&c @ ("marks" | "mark" | "unmark")) => (c, &args[1..]),
        _ => ("run", args),
    };
    let a = parse(rest)?;
    let project = a.project.clone().ok_or("Name the project with --project ID.")?;
    if a.workspace.is_some() == a.server.is_some() {
        return Err("Name where the project is: --workspace DB or --server ORIGIN (not both).".into());
    }
    if command != "run" && a.server.is_some() {
        return Err("Deliberate marks are kept beside a local workspace file; name the project with --workspace DB.".into());
    }
    let settings: Option<Settings> = match &a.settings {
        Some(path) => Some(sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(path))?)?),
        None => None,
    };
    let request = schedule_health::Request { settings };
    let contents = Contents { items: a.items, how_to_fix: a.fix, review_and_deliberate: a.review };
    let a_ref = &a;
    sam_commands::on_command_stack(move || {
        let (state, store) = open(a_ref, &project)?;
        match command {
            "marks" => {
                let report = schedule_health::run_plain(&state, store.as_ref(), &request)?;
                super::print_json(&report.deliberate)?;
            }
            "mark" => {
                let store = store.as_ref().ok_or("Marks need a local workspace.")?;
                let check = a_ref.check.ok_or("Name the check with --check N.")?;
                let reason = a_ref.reason.clone().ok_or("Give the reason it is deliberate with --reason TEXT.")?;
                let mark = schedule_health::mark_item(&state, store, check, subject(a_ref)?, &reason)?;
                super::print_json(&mark)?;
            }
            "unmark" => {
                let store = store.as_ref().ok_or("Marks need a local workspace.")?;
                let check = a_ref.check.ok_or("Name the check with --check N.")?;
                let removed = schedule_health::unmark_item(store, &project, check, &subject(a_ref)?)?;
                super::print_json(&serde_json::json!({"removed": removed}))?;
            }
            _ => {
                let report = schedule_health::run_plain(&state, store.as_ref(), &request)?;
                match &a_ref.out {
                    Some(out) => {
                        let path = Path::new(out);
                        let format = export::format_for_path(path)?;
                        export::write(&report, format, contents, path)?;
                        println!("Schedule Health written to {out}: {}.", report.summary.line);
                    }
                    None => {
                        let bytes = export::to_json(&report, &contents)?;
                        println!("{}", String::from_utf8_lossy(&bytes));
                    }
                }
            }
        }
        Ok(0u8)
    })
}

/// The project as stored now, and the workspace it came from (none on a shared server).
fn open(a: &Args, project: &str) -> Result<(sam_domain::workspace::ProjectState, Option<sam_storage::Workspace>), String> {
    if let Some(path) = &a.workspace {
        let store = sam_storage::Workspace::open_read_only(Path::new(path))?;
        let session = sam_commands::Session::open(&store, project)?;
        return Ok((session.state().clone(), Some(store)));
    }
    let origin = a.server.as_deref().ok_or("Name where the project is.")?;
    let opened = sam_lan_client::Client::from_env(origin)?.open(project).map_err(|e| e.to_string())?.project;
    let session = sam_commands::Session::from_persisted_state(opened.state, opened.revision)?;
    Ok((session.state().clone(), None))
}
