//! `sam-scheduler progress-sheet export | preview | apply`: the Excel progress sheet. Export writes a new workbook;
//! preview reads a sheet and writes nothing (the workbook and the project are only read); apply is the same Preview
//! then Commit the command line uses for every reviewed edit.
use sam_commands::progress_sheet::{ActivityChoice, ExportColumns, ExportOptions, apply, export, import};
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "\nProgress sheet (an Excel workbook the field fills in with actual dates, remaining days and notes, then brought back):\n  sam-scheduler progress-sheet export DB PROJECT_ID NEW_FILE.xlsx [--by YYYY-MM-DD | --all | --activities ID,ID,...] [--one-sheet] [--percent] [--no-actuals] [--no-notes]\n  sam-scheduler progress-sheet preview DB PROJECT_ID SHEET.xlsx [--data-date DATE] [NEW_PREVIEW.json]\n  sam-scheduler progress-sheet apply DB PROJECT_ID SHEET.xlsx [--data-date DATE] [APPROVAL_CODE] [--full-json]\nExport writes a new .xlsx file (never over an existing one) with the unfinished work: by default the work starting within three weeks of the data date (--by chooses another date, --all every unfinished activity, --activities the IDs you name). It makes one sheet per WBS element for each foreman (--one-sheet makes one). The shaded cells are the ones to fill: Actual Start, Actual Finish and Remaining (days), then % Complete with --percent and a Notes column unless --no-notes. The sheet carries this project's fingerprint and data date; everything but the shaded cells is protected (no password).\nPreview reads the sheet and says, in plain words, what each filled cell would do: unchanged, changes, or needs you (a value that cannot be read, a finish without a start, a date after the data date, an activity not in the project, out of sequence). A sheet that is not from this project is refused. Nothing is written: not the workbook, not the project; give NEW_PREVIEW.json to keep the full report. When the sheet holds actual dates after the project's data date, the preview names the data date it suggests (suggested_data_date); --data-date DATE (YYYY-MM-DD or YYYY-MM-DD HH:MM) reads the sheet against that new data date, so those dates become ordinary changes, and apply then moves the project's data date there first, in the same change.\nApply without APPROVAL_CODE shows the exact change as the other reviewed edits do and writes nothing; with the APPROVAL_CODE it printed, it saves exactly that. Either way it prints a short summary and the approval code; --full-json also prints the whole project as JSON. The activities take the sheet's actual dates, remaining duration and status; notes go into each activity's Notebook under the topic Progress. Then run Schedule (F9). Exit: 0 success; 2 invalid input or a refused sheet.";

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["export", db, id, file, rest @ ..] => run_export(db, id, file, rest),
        ["preview", db, id, sheet, rest @ ..] => run_preview(db, id, sheet, rest),
        ["apply", db, id, sheet, rest @ ..] => run_apply(db, id, sheet, rest),
        _ => Err(format!("Use:{HELP}")),
    }
}

fn run_export(db: &str, id: &str, file: &str, rest: &[&str]) -> Result<u8, String> {
    let store = Workspace::open_read_only(Path::new(db))?;
    let current = store.load(id)?;
    let mut choice = None;
    let mut columns = ExportColumns::default();
    let mut per_wbs = true;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--by" => {
                i += 1;
                choice = Some(ActivityChoice::StartingBy { date: rest.get(i).ok_or("--by needs a date, YYYY-MM-DD.")?.to_string() });
            }
            "--all" => choice = Some(ActivityChoice::AllUnfinished),
            "--activities" => {
                i += 1;
                let ids = rest.get(i).ok_or("--activities needs Activity IDs separated by commas.")?;
                choice = Some(ActivityChoice::Given { ids: ids.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect() });
            }
            "--one-sheet" => per_wbs = false,
            "--percent" => columns.percent_complete = true,
            "--no-actuals" => columns.actuals = false,
            "--no-notes" => columns.notes = false,
            other => return Err(format!("Unknown progress-sheet export option {other}.{HELP}")),
        }
        i += 1;
    }
    let choice = match choice {
        Some(c) => c,
        None => ActivityChoice::StartingBy { date: export::summary(&current.state, &[], None)?.default_date },
    };
    let options = ExportOptions { activities: choice, one_sheet_per_wbs: per_wbs, columns, file: file.to_owned() };
    let report = export::write_new(&current.state, current.revision, &options, &export::exported_now())?;
    println!("{}", report.text);
    super::print_json(&report)?;
    Ok(0)
}

fn run_preview(db: &str, id: &str, sheet: &str, rest: &[&str]) -> Result<u8, String> {
    let store = Workspace::open_read_only(Path::new(db))?;
    let current = store.load(id)?;
    let (date, rest) = data_date_option(rest)?;
    let preview = import::preview_file_at(&current.state, current.revision, Path::new(sheet), date.as_deref())?;
    match rest {
        [] => super::print_json(&preview)?,
        [out] => {
            super::write_new(Path::new(out), &serde_json::to_vec_pretty(&preview).map_err(|e| e.to_string())?)?;
            println!("{}", summary(&preview));
        }
        _ => return Err(format!("Use:{HELP}")),
    }
    Ok(if preview.refused.is_some() { 2 } else { 0 })
}

/// An optional leading `--data-date DATE`, and the rest of the arguments.
fn data_date_option<'a, 'b>(rest: &'b [&'a str]) -> Result<(Option<String>, &'b [&'a str]), String> {
    match rest {
        ["--data-date", date, tail @ ..] => Ok((Some((*date).to_owned()), tail)),
        ["--data-date"] => Err("--data-date needs a date, YYYY-MM-DD or YYYY-MM-DD HH:MM.".into()),
        _ => Ok((None, rest)),
    }
}

fn summary(p: &sam_commands::progress_sheet::ImportPreview) -> String {
    match &p.refused {
        Some(why) => why.clone(),
        None => format!("{}{} Values: {} change, {} unchanged, {} need you.", p.belongs.text, p.suggested_data_date.as_ref().map_or(String::new(), |d| format!(" Suggested data date {d}; read again with --data-date.")), p.counts.values_change, p.counts.unchanged, p.counts.need_you),
    }
}

fn run_apply(db: &str, id: &str, sheet: &str, rest: &[&str]) -> Result<u8, String> {
    // --full-json also prints the whole project as JSON (it is long, and buries the one line a user needs).
    let full_json = rest.contains(&"--full-json");
    let rest: Vec<&str> = rest.iter().copied().filter(|word| *word != "--full-json").collect();
    let (date, rest) = data_date_option(&rest)?;
    let approval = match rest {
        [] => None,
        [sha] => Some(*sha),
        _ => return Err(format!("Use:{HELP}")),
    };
    let store = Workspace::open_read_only(Path::new(db))?;
    let current = store.load(id)?;
    let preview = import::preview_file_at(&current.state, current.revision, Path::new(sheet), date.as_deref())?;
    if let Some(why) = &preview.refused {
        println!("{why}");
        return Ok(2);
    }
    let session = apply::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state }, &preview)?;
    let preview_sha256 = sam_commands::lan::preview_identity([(session.revision(), session.state())])?;
    let revision = if let Some(approval) = approval {
        super::direct_review::check_shape(approval)?;
        if approval != preview_sha256 {
            return Err("The sheet or the project changed since that Preview. Nothing was saved. Run Preview again before committing.".into());
        }
        drop(store);
        Workspace::open(Path::new(db))?.save_project_group([(session.revision(), session.state(), session.dirty())])?[0]
    } else {
        session.revision()
    };
    let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
    if approval.is_some() {
        println!("{} Saved: project {id} is now at revision {}. Run Schedule (F9) to recalculate.", summary(&preview), project.revision);
        if full_json {
            super::print_json(&project)?;
        }
    } else {
        println!("{} Nothing was saved; to save exactly this, run the same command with --approve {preview_sha256} at the end.", summary(&preview));
        println!("Approval code: {preview_sha256}");
        if full_json {
            super::print_json(&sam_commands::lan::SchedulePreview { project, preview_sha256 })?;
        }
    }
    Ok(0)
}
