//! `sam-scheduler time-impact`: a Time Impact Analysis of a fragment (new activities and ties) inserted into a copy of an
//! update, written to a new.json,.html,.xlsx or.pdf file, and the saved analyses kept in a workspace. Read only: the
//! update and the workspace project are never written; saving writes only the analysis's own record in the workspace.
use sam_commands::time_impact::{self, export, report::{AnalystNote, Fragment, Request}, saved};
use sam_commands::shared_records::RecordStore;
use sam_commands::window_analysis::report::Source;
use std::path::Path;

pub const HELP: &str = "\nTime Impact Analysis (what an event does to the finish: its new activities and ties are put into a copy of the last update and SAM calculates it without and with them):\n  sam-scheduler time-impact (--update FILE | --workspace DB --project ID [--revision N | --baseline ID]) --event NAME --notice YYYY-MM-DD --fragment FRAGMENT.json [--milestone ID ...] [--calendar ID] [--name NAME] [--import-context CONTEXT.json] [--save NAME [--note TEXT ...]] [--out NEW_FILE]\n  sam-scheduler time-impact --list --workspace DB\n  sam-scheduler time-impact --open NAME --workspace DB [--out NEW_FILE]\n  sam-scheduler time-impact --delete NAME --workspace DB\nThe update is an XER or XML file (or a ZIP of one), or a workspace project's current state, saved revision (--revision) or baseline (--baseline); it is read, never changed. FRAGMENT.json holds {\"activities\": [{\"id\", \"name\", \"duration_days\", \"calendar\"?}], \"ties\": [{\"predecessor\", \"successor\", \"type\"? (FS, SS, FF or SF; default FS), \"lag_days\"? (default 0)}]}; each end of a tie is an activity of the update or a new one. SAM calculates a copy of the update at its data date with its own saved options, then the same copy plus the fragment. Delay is the working days from the finish without to the finish with; added is the longest chain through the fragment's own activities; float used is added minus delay, never below 0 nor above added. --milestone chooses the milestones measured (none: every milestone); --calendar picks the calendar working days are counted on (default the update's). NEW_FILE ends in .json (the report), .html (one page), .xlsx or .pdf (the printed report) and must not exist. --save keeps the analysis, its result and notes inside the workspace file under NAME (a backup or copy of the workspace carries it); opening one names a source that has changed. A fragment that cannot be calculated (an ID already in the update, a tie to an unknown activity, a loop, no activities) is refused with the reason. Exit: 0 success; 2 invalid input or refusal.";

#[derive(Default)]
struct Args {
    request: Option<Request>,
    workspace: Option<String>,
    out: Option<String>,
    save: Option<String>,
    notes: Vec<String>,
    list: bool,
    open: Option<String>,
    delete: Option<String>,
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    let a = parse(args)?;
    let need_workspace = |what: &str| a.workspace.clone().ok_or_else(|| format!("{what} needs --workspace DB."));
    if a.list {
        let rows = saved::list_in(&RecordStore::local(Path::new(&need_workspace("--list")?)))?;
        println!("{}", serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?);
        return Ok(0);
    }
    if let Some(name) = &a.delete {
        saved::delete_in(&RecordStore::local(Path::new(&need_workspace("--delete")?)), name, None)?;
        println!("Deleted the saved analysis {name}.");
        return Ok(0);
    }
    if let Some(name) = &a.open {
        let ws = need_workspace("--open")?;
        let (opened, _) = saved::open_in(&RecordStore::local(Path::new(&ws)), name, Some(Path::new(&ws)))?;
        for c in &opened.changed {
            eprintln!("{}: {}", c.label, c.reason);
        }
        match &a.out {
            Some(out) => {
                export::write(&opened.report, Path::new(out))?;
                println!("Saved analysis {name} written to {out}.");
            }
            None => println!("{}", String::from_utf8(export::to_json(&opened.report)?).map_err(|e| e.to_string())?),
        }
        return Ok(0);
    }
    let request = a.request.clone().ok_or("Name the update (--update FILE, or --workspace DB --project ID), the event (--event), the notice date (--notice) and the fragment (--fragment FILE.json).")?;
    if a.out.is_none() && a.save.is_none() {
        return Err("Name the new file to write with --out NEW_FILE (.json, .html, .xlsx or .pdf), or keep the analysis with --save NAME.".into());
    }
    let ws = a.workspace.clone();
    let to_run = request.clone();
    let mut report = sam_commands::on_command_stack(move || time_impact::run(&to_run, ws.as_deref().map(Path::new)))?;
    if !report.refusals.is_empty() {
        let lines: Vec<String> = report.refusals.iter().map(|r| format!("- {r}")).collect();
        return Err(format!("The fragment was not calculated:\n{}", lines.join("\n")));
    }
    let notes: Vec<AnalystNote> = a.notes.iter().map(|t| AnalystNote { text: t.clone() }).collect();
    report.analyst_notes = notes.clone();
    if let Some(name) = &a.save {
        let workspace = need_workspace("--save")?;
        let kept = saved::clean_name(name)?;
        saved::save_with_request_in(&RecordStore::local(Path::new(&workspace)), &kept, &request, &report, Some(&notes), None)?;
        println!("Saved as {kept} in the workspace {workspace}.");
    }
    if let Some(out) = &a.out {
        export::write(&report, Path::new(out))?;
        println!("Time Impact Analysis written to {out}.");
    }
    println!(
        "{}: finish without {}, with {}; delay {} working days; float used {} of {} days added.",
        report.event,
        report.finish_without.clone().unwrap_or_default(),
        report.finish_with.clone().unwrap_or_default(),
        report.delay.map_or("not measured".to_owned(), |d| format!("{:+}", d.days)),
        report.float_used.map_or(0.0, |u| u.days),
        report.added.days
);
    Ok(0)
}

fn parse(args: &[&str]) -> Result<Args, String> {
    let mut a = Args::default();
    let (mut update, mut project, mut revision, mut baseline) = (None::<String>, None::<String>, None::<i64>, None::<String>);
    let (mut event, mut notice, mut fragment) = (None::<String>, None::<String>, None::<String>);
    let (mut milestones, mut calendar, mut name, mut context) = (vec![], None::<String>, None::<String>, None::<String>);
    let mut i = 0;
    let value = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).map(|v| (*v).to_owned()).ok_or_else(|| format!("{name} needs a value."))
    };
    while i < args.len() {
        match args[i] {
            "--update" => update = Some(value(&mut i, "--update")?),
            "--workspace" => a.workspace = Some(value(&mut i, "--workspace")?),
            "--project" => project = Some(value(&mut i, "--project")?),
            "--revision" => revision = Some(value(&mut i, "--revision")?.parse().map_err(|_| "--revision needs a revision number.".to_owned())?),
            "--baseline" => baseline = Some(value(&mut i, "--baseline")?),
            "--event" => event = Some(value(&mut i, "--event")?),
            "--notice" => notice = Some(value(&mut i, "--notice")?),
            "--fragment" => fragment = Some(value(&mut i, "--fragment")?),
            "--milestone" => milestones.push(value(&mut i, "--milestone")?),
            "--calendar" => calendar = Some(value(&mut i, "--calendar")?),
            "--name" => name = Some(value(&mut i, "--name")?),
            "--import-context" => context = Some(value(&mut i, "--import-context")?),
            "--save" => a.save = Some(value(&mut i, "--save")?),
            "--note" => a.notes.push(value(&mut i, "--note")?),
            "--list" => a.list = true,
            "--open" => a.open = Some(value(&mut i, "--open")?),
            "--delete" => a.delete = Some(value(&mut i, "--delete")?),
            "--out" => a.out = Some(value(&mut i, "--out")?),
            other => return Err(format!("Unknown time-impact option {other}. Run sam-scheduler help all for the options.")),
        }
        i += 1;
    }
    if a.list || a.open.is_some() || a.delete.is_some() {
        return Ok(a);
    }
    let source = match (update, project) {
        (Some(_), Some(_)) => return Err("Choose either --update FILE or --workspace DB --project ID, not both.".into()),
        (Some(path), None) => Source::File { path },
        (None, Some(project_id)) => {
            if a.workspace.is_none() {
                return Err("--project names a workspace project: add --workspace DB.".into());
            }
            match baseline {
                Some(baseline_id) if revision.is_none() => Source::Baseline { project_id, baseline_id },
                Some(_) => return Err("Choose either --revision N or --baseline ID, not both.".into()),
                None => Source::Revision { project_id, revision },
            }
        }
        (None, None) => return Err("Name the update: --update FILE, or --workspace DB --project ID.".into()),
    };
    let fragment_path = fragment.ok_or("Name the fragment file with --fragment FRAGMENT.json.")?;
    let bytes = std::fs::read(&fragment_path).map_err(|e| format!("{fragment_path}: {e}"))?;
    let fragment: Fragment = serde_json::from_slice(&bytes).map_err(|e| format!("{fragment_path} is not a fragment file: {e}. Run sam-scheduler help all for its layout."))?;
    let import_context = match context {
        Some(path) => Some(serde_json::from_slice(&std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))?),
        None => None,
    };
    a.request = Some(Request {
        name,
        update: source,
        event: event.ok_or("Name the event with --event NAME.")?,
        notice_date: notice.ok_or("Give the date notice was given with --notice YYYY-MM-DD.")?,
        fragment,
        milestones,
        calendar,
        import_context,
    });
    Ok(a)
}
