//! `sam-scheduler time-impact`: a Time Impact Analysis of a fragment (new activities and ties) inserted into a copy of an
//! update, written to a new.json,.html,.xlsx or.pdf file, and the saved analyses kept in a workspace. Read only: the
//! update and the workspace project are never written; saving writes only the analysis's own record in the workspace.
use sam_commands::time_impact::{self, export, report::{AnalystNote, Fragment, Request}, saved};
use sam_commands::shared_records::RecordStore;
use sam_commands::window_analysis::report::Source;
use std::path::Path;

pub const HELP: &str = "\nTime Impact Analysis (what an event does to the finish: its new activities and ties are put into a copy of the last update and SAM calculates it without and with them):\n  sam-scheduler time-impact (--update FILE | --workspace DB --project ID [--revision N | --baseline ID]) --event NAME --notice YYYY-MM-DD --fragment FRAGMENT.json [--milestone ID ...] [--calendar ID] [--name NAME] [--import-context CONTEXT.json] [--save NAME [--replace [--approve APPROVAL_CODE]] [--note TEXT ...]] [--out NEW_FILE]\n  sam-scheduler time-impact --list --workspace DB\n  sam-scheduler time-impact --open NAME --workspace DB [--out NEW_FILE]\n  sam-scheduler time-impact --delete NAME --workspace DB [--approve APPROVAL_CODE]\nThe update is an MPP, XER or XML file (or a ZIP of one), or a workspace project's current state, saved revision (--revision) or baseline (--baseline); it is read, never changed. FRAGMENT.json holds {\"activities\": [{\"id\", \"name\", \"duration_days\", \"calendar\"?}], \"ties\": [{\"predecessor\", \"successor\", \"type\"? (FS, SS, FF or SF; default FS), \"lag_days\"? (default 0)}]}; each end of a tie is an activity of the update or a new one. SAM calculates a copy of the update at its data date with its own saved options, then the same copy plus the fragment. Delay is the working days from the finish without to the finish with; added is the longest chain through the fragment's own activities; float used is added minus delay, never below 0 nor above added. --milestone chooses the milestones measured (none: every milestone); --calendar picks the calendar working days are counted on (default the update's). NEW_FILE ends in .json (the report), .html (one page), .xlsx or .pdf (the printed report) and must not exist. --save keeps the analysis, its result and notes inside the workspace file under NAME (a backup or copy of the workspace carries it); a name already saved is refused unless --replace is given, and --replace (like --delete) first shows what would be lost and a APPROVAL_CODE and saves nothing; run it again with --approve APPROVAL_CODE to do it; opening one names a source that has changed. A fragment that cannot be calculated (an ID already in the update, a tie to an unknown activity, a loop, no activities) is refused with the reason. Exit: 0 success; 2 invalid input or refusal.";

#[derive(Default)]
struct Args {
    request: Option<Request>,
    workspace: Option<String>,
    out: Option<String>,
    save: Option<String>,
    replace: bool,
    notes: Vec<String>,
    list: bool,
    open: Option<String>,
    delete: Option<String>,
    /// The approval code of a Preview (`--approve`): deleting or replacing a saved analysis shows what would change first.
    approve: Option<String>,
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
        let workspace = need_workspace("--delete")?;
        let store = RecordStore::local(Path::new(&workspace));
        let kept = saved::clean_name(name)?;
        let digest = saved::stored_digest(&store, &kept)?.ok_or_else(|| format!("There is no saved analysis named {kept} in {workspace}. Run time-impact --list --workspace DB for the names."))?;
        let lines = vec![format!("Delete the saved analysis {kept} from the workspace {workspace}, with its result and notes. A backup of the workspace made earlier still holds it; nothing else is changed.")];
        if !super::direct_review::confirmed("time-impact-delete", &lines, &(&workspace, &kept, &digest), a.approve.as_deref())? {
            return Ok(0);
        }
        saved::delete_in(&store, name, None)?;
        println!("Deleted the saved analysis {name}.");
        return Ok(0);
    }
    if let Some(name) = &a.open {
        let ws = need_workspace("--open")?;
        let (opened, _) = saved::open_in(&RecordStore::local(Path::new(&ws)), name, Some(Path::new(&ws))).map_err(|e| {
            // Like --delete, a name that is not saved points to the list of the names that are.
            if e.contains("There is no saved analysis named") && !e.contains("--list") { format!("{e} Run time-impact --list --workspace DB for the names.") } else { e }
        })?;
        for c in &opened.changed {
            eprintln!("{}: {}", c.label, c.reason);
        }
        match &a.out {
            Some(out) => {
                export::write(&opened.report, Path::new(out))?;
                println!("Saved analysis {name} written to {out}.");
                if let Some(note) = sam_commands::report_page::take_missing_letters_note() {
                    println!("{note}");
                }
            }
            None => println!("{}", String::from_utf8(export::to_json(&opened.report)?).map_err(|e| e.to_string())?),
        }
        return Ok(0);
    }
    let request = a.request.clone().ok_or("Name the update (--update FILE, or --workspace DB --project ID), the event (--event), the notice date (--notice) and the fragment (--fragment FILE.json).")?;
    if a.out.is_none() && a.save.is_none() {
        return Err("Name the new file to write with --out NEW_FILE (.json, .html, .xlsx or .pdf), or keep the analysis with --save NAME.".into());
    }
    // saved the analysis, and then failed on the file).
    if let Some(out) = &a.out && Path::new(out).exists() {
        return Err(format!("{out} already exists, and an existing file is never replaced. Choose a new file name with --out. Nothing was saved."));
    }
    let ws = a.workspace.clone();
    let to_run = request.clone();
    let mut report = sam_commands::on_command_stack(move || time_impact::run(&to_run, ws.as_deref().map(Path::new)))?;
    if !report.refusals.is_empty() {
        return Err(report.refusal_message());
    }
    let notes: Vec<AnalystNote> = a.notes.iter().map(|t| AnalystNote { text: t.clone() }).collect();
    report.analyst_notes = notes.clone();
    if let Some(name) = &a.save {
        let workspace = need_workspace("--save")?;
        let kept = saved::clean_name(name)?;
        let store = RecordStore::local(Path::new(&workspace));
        let replacing = saved::exists_in(&store, &kept)?;
        if replacing && !a.replace {
            return Err(format!("A saved analysis named {kept} already exists in the workspace {workspace}, so nothing was saved. Choose another name with --save, or add --replace to replace it."));
        }
        if a.replace && !replacing {
            // `--replace` names a saved analysis to replace.
            return Err(format!("There is no saved analysis named {kept} in the workspace {workspace} to replace, so nothing was saved. Drop --replace to save it as a new analysis, or run time-impact --list --workspace DB for the names."));
        }
        // Saving is a Preview first, new or replacing: what would be kept, what it
        // would replace, and the code that saves exactly this.
        let digest = saved::stored_digest(&store, &kept)?.unwrap_or_default();
        let mut lines = vec![if replacing {
            format!("Replace the saved analysis {kept} in the workspace {workspace}: the earlier result and notes are overwritten and cannot be opened again.")
        } else {
            format!("Save the result as a new analysis named {kept} in the workspace {workspace}. Nothing else in the workspace changes.")
        }];
        lines.push(format!("The result: finish without {}, with {}; delay {} working days.", report.finish_without.clone().unwrap_or_default(), report.finish_with.clone().unwrap_or_default(), report.delay.map_or("not measured".to_owned(), |d| format!("{:+}", d.days))));
        let binding = (&workspace, &kept, &digest, &request, &a.notes, &report.finish_without, &report.finish_with);
        if !super::direct_review::confirmed(if replacing { "time-impact-replace" } else { "time-impact-save" }, &lines, &binding, a.approve.as_deref())? {
            return Ok(0);
        }
        saved::save_with_request_in(&store, &kept, &request, &report, Some(&notes), None)?;
        if replacing {
            println!("Saved as {kept} in the workspace {workspace}, replacing the earlier analysis of that name.");
        } else {
            println!("Saved as {kept} in the workspace {workspace}.");
        }
    }
    if let Some(out) = &a.out {
        export::write(&report, Path::new(out))?;
        println!("Time Impact Analysis written to {out}.");
        if let Some(note) = sam_commands::report_page::take_missing_letters_note() {
            println!("{note}");
        }
    }
    let float = match report.float_used {
        Some(used) => format!("float used {} of {} days added", used.days, report.added.days),
        None => format!("float used none: the fragment has no ties, so nothing joins its {} days added to the schedule", report.added.days),
    };
    println!(
        "{}: finish without {}, with {}; delay {} working days; {float}.",
        report.event,
        report.finish_without.clone().unwrap_or_default(),
        report.finish_with.clone().unwrap_or_default(),
        report.delay.map_or("not measured".to_owned(), |d| format!("{:+}", d.days))
);
    // A warning in the report's notes is shown here too, not only in the saved file.
    for note in report.notes.iter().filter(|n| n.starts_with("Warning")) {
        println!("{note}");
    }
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
        args.get(*i).map(|v| (*v).to_owned()).ok_or_else(|| super::direct_review::needs_value(name))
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
            "--name" => {
                let text = value(&mut i, "--name")?;
                sam_domain::safe_files::refuse_disguising_limited("The analysis name", &text, 300).map_err(|e| format!("{e} Nothing was saved."))?;
                name = Some(text);
            }
            "--import-context" => context = Some(value(&mut i, "--import-context")?),
            "--save" => a.save = Some(value(&mut i, "--save")?),
            "--replace" => a.replace = true,
            "--note" => {
                let text = value(&mut i, "--note")?;
                sam_domain::safe_files::refuse_disguising_note("The note", &text, 5000).map_err(|e| format!("{e} Nothing was saved."))?;
                a.notes.push(text);
            }
            "--list" => a.list = true,
            "--open" => a.open = Some(value(&mut i, "--open")?),
            "--delete" => a.delete = Some(value(&mut i, "--delete")?),
            "--approve" => a.approve = Some(value(&mut i, "--approve")?),
            "--out" => a.out = Some(value(&mut i, "--out")?),
            // A bare word at the end is the one thing a person types after the Preview: it is no approval code.
            other if !other.starts_with('-') && i + 1 == args.len() => return Err(super::direct_review::not_a_code(other)),
            other => return Err(format!("Unknown time-impact option {other}. Run sam-scheduler help all for the options.")),
        }
        i += 1;
    }
    if a.replace && a.save.is_none() {
        return Err("--replace goes with --save NAME: it replaces the saved analysis of that name. Add --save NAME, or drop --replace.".into());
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
    let bytes = sam_compare::read_json_bytes(std::path::Path::new(&fragment_path))?;
    let fragment: Fragment = serde_json::from_slice(&bytes).map_err(|e| format!("{fragment_path} is not a fragment file: {e}. Run sam-scheduler help all for its layout."))?;
    let import_context = match context {
        Some(path) => Some(serde_json::from_slice(&sam_compare::read_json_bytes(std::path::Path::new(&path))?).map_err(|e| format!("{path} is not a valid import context file: {e}"))?),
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
