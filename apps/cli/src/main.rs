use sam_compare::{Verdict, read_bounded, run_case};
use sam_domain::sha256;
use sam_domain::{
    Calculation, Producer, RunOutput,
    schedule::{ProjectSnapshot, ScheduleSettings},
};
use sam_exchange::{TextEncoding, XerDocument};
// them in a fraction of the Windows heap's time. Behaviour and output are unchanged.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
mod agent;
mod mcp;
mod batch;
mod checkout;
mod connection_settings;
mod eps_order;
mod exchange_shared;
mod ipmdar;
mod cpp;
mod uncefact;
mod lan;
mod lan_passwords;
mod msp_exchange;
mod sdef_exchange;
mod offline;
mod record_merge;
mod ldap;
mod compat_database;
mod eppm;
mod timesheets;
mod project_changes;
mod project_copy;
mod reflection_project;
mod risks;
mod wired;
mod wired_reads;
mod resource_preview;
mod usage_grid;
mod resource_performance;
mod workspace;
mod time_impact;
mod window_analysis;
mod progress_sheet;
mod health;
mod submission_pack;
mod schedule_report;
mod planner_profiles;
mod undo_import;
mod xml;
mod xml_exchange;
mod xlsx_exchange;
use std::{collections::BTreeSet, fs::OpenOptions, io::Write, path::Path, process::ExitCode};

const OVERVIEW: &str = "SAM Scheduler command line

  sam-scheduler help            this overview
  sam-scheduler help all        every command with its arguments
  sam-scheduler help --json     every agent operation with its input format and an example, as JSON

A workspace is one file that holds projects. Most commands work on a workspace file (DB) and a project ID (ID).
A command never overwrites a file: every file it writes must be new. The reviewed commands change a project in
two steps: a preview (it writes nothing and shows what would change), then a commit that repeats the preview's
approval code and checks the project's revision.

Everyday work
  workspace create DB                            make a new workspace
  workspace new DB ID NAME START                 make an empty project (START is YYYY-MM-DD HH:MM)
  workspace preview-xer FILE ENCODING CONTEXT.json
  workspace import-xer DB FILE ENCODING CONTEXT.json [APPROVAL]   import an XER file (preview, then repeat with the approval code)
  workspace list DB                              the projects, with their revisions
  workspace schedule DB ID REVISION [DATA_DATE]  preview a schedule (F9); workspace commit-schedule saves it
  workspace preview-network / commit-network     add, change and delete activities and relationships
  workspace set-constraints, capture-baseline, prepare-leveling, accept-leveling
  workspace criticality-report, longest-path-report, costs-report, resources-report, check-schedule
  workspace export-xer, export-xml, export-msp, export-mpx, export-sdef, export-xlsx   write the project to a new file
  batch CONFIG.json LOG.json                     run a list of imports and exports unattended

For AI agents
  call OPERATION REQUEST.json                    one operation as JSON in, JSON out (help --json lists them)
  mcp --workspace DB --out-dir DIR [--in-dir DIR]   an MCP server over standard input and output

Other: lan (a shared SAM server), access, offline, merge, planner, project-copy, reflection-project,
connection-settings, calculate and the other file tools. Run help all for each one.
Exit codes: 0 success; 1 mismatch; 2 invalid input, file error or refused change; 3 blocked; 4 a report holds errors.";

const HELP: &str = "SAM Scheduler command-line tools 0.4.1\n\n  sam-scheduler calculate INPUT SETTINGS NEW_JSON NEW_LOG\n  sam-scheduler inspect-xer FILE ENCODING\n  sam-scheduler inspect-resources FILE ENCODING\n  sam-scheduler copy-xer FILE ENCODING NEW_FILE\n  sam-scheduler snapshot-xer FILE ENCODING INPUT SETTINGS SOURCE_BUILD NEW_JSON\n  sam-scheduler compare CASE_JSON\n  sam-scheduler hash FILE\n\nENCODING: utf8 or windows1252. Outputs are create-only: an existing file is never overwritten.\nExit: 0 success or match; 1 mismatch; 2 invalid input, file error or refused change; 3 blocked; 4 a resource report holds errors.\ncalculate schedules a project from JSON files. It accepts whole-hour calendars and the scheduling profile described, and refuses anything else with a message saying what it cannot do. Several activity calendars are accepted only for unstarted tasks with finish-to-start links.";
/// Every command with its arguments (`sam-scheduler help all`).
/// Every command's help, as `sam-scheduler help all` prints it.
fn full_help() -> String {
    let mut out = String::new();
    // The sections below were written as prints; here they gather into the text instead.
    macro_rules! println {
        ($($t:tt)*) => {{
            out.push_str(&format!($($t)*));
            out.push('\n');
        }};
    }
    println!("{HELP}");
            println!(
                "  sam-scheduler resource-usage DOCUMENT NEW_JSON\nReports the remaining resource demand of the current project against the capacity you give. It only reads; it does not level."
);
            println!("{}", workspace::HELP);
            println!("{}", wired::help());
            println!("{}", wired_reads::help());
            println!("{}", planner_profiles::HELP);
            println!("{}", undo_import::HELP);
            println!("{}", lan::HELP);
            println!("{}", checkout::HELP);
            println!("{}", connection_settings::HELP);
            println!("{}", project_copy::HELP);
            println!("{}", reflection_project::HELP);
            println!("{}", offline::HELP);
            println!("{}", record_merge::HELP);
            println!("{}", ldap::HELP);
            println!("{}", agent::HELP);
            println!("{}", mcp::HELP);
            println!(
                "  workspace preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON\nShows the old and new rows without saving anything, and returns a preview token. Local projects only.\n  workspace apply-preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON PREVIEW_TOKEN\nApplies exactly the previewed rows, then saves with a revision check."
);
            println!(
                "  sam-scheduler dated-costs DOCUMENT NEW_JSON\nReads the remaining costs from dated prices you give, on the ordinary schedule dates. Writes nothing. See the project documentation."
);
            println!("{}", xml::HELP);
            println!("{}", batch::HELP);
            println!("{}", xml_exchange::HELP);
            println!("{}", msp_exchange::HELP);
            println!("{}", sdef_exchange::HELP);
            println!("{}", xlsx_exchange::HELP);
            println!("{}", ipmdar::HELP);
            println!("{}", cpp::HELP);
            println!("{}", uncefact::HELP);
            println!("{}", project_changes::HELP);
            println!("{}", window_analysis::HELP);
            println!("{}", time_impact::HELP);
            println!("{}", progress_sheet::HELP);
            println!("{}", health::HELP);
            println!("{}", submission_pack::HELP);
            println!("{}", schedule_report::HELP);
            println!("{}", usage_grid::HELP);
            println!("{}", resource_preview::HELP);
            println!("{}", resource_preview::DEADLINE_HELP);
            println!(
                "  sam-scheduler preview-leveling DOCUMENT REQUEST NEW_JSON\nShows what leveling would do to the document, with the activity priorities you give. Writes nothing to a project. For a saved project use workspace prepare-leveling and accept-leveling, or the desktop Level Resources window. See the project documentation."
);
    out
}
fn print_full_help() {
    print!("{}", full_help());
}
/// One command's help (r29: `sam-scheduler window-analysis --help` was refused as an unknown option, and so was --help
/// after every other command): the usage lines of the whole help that start `sam-scheduler COMMAND` (or `COMMAND` for
/// the forms written without it), each with the words under it. None when the help names no such command.
fn command_help(command: &str) -> Option<String> {
    let mut out = vec![];
    let mut taking = false;
    for line in full_help().lines() {
        if line.starts_with("  ") && !line.starts_with("   ") {
            let usage = line.trim_start();
            let rest = usage.strip_prefix("sam-scheduler ").unwrap_or(usage);
            taking = rest == command || rest.starts_with(&format!("{command} "));
            if taking {
                out.push(line.to_owned());
            }
        } else if line.trim().is_empty() {
            taking = false;
        } else if taking {
            out.push(line.to_owned());
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}
fn print_json(value: &impl serde::Serialize) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|e| e.to_string())?
);
    Ok(())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
.write(true)
.create_new(true)
.open(path)
.map_err(|e| format!("{}: {e}; choose a new output filename", path.display()))?;
    file.write_all(bytes)
.and_then(|()| file.sync_all())
.map_err(|e| {
            format!(
                "{}: incomplete output may remain; source is unchanged: {e}",
                path.display()
)
        })
}
fn load_xer(file: &str, encoding: &str) -> Result<XerDocument, String> {
    XerDocument::parse(
        read_bounded(Path::new(file))?,
        TextEncoding::parse(encoding)?,
)
}
fn run(args: &[String]) -> Result<u8, String> {
    // r23-import (B3): a crash writes a report to SAM's crash-reports folder (nothing is sent).
    sam_storage::crash_report::install("SAM Scheduler command line", env!("CARGO_PKG_VERSION"));
    match args
.iter()
.map(String::as_str)
.collect::<Vec<_>>()
.as_slice()
    {
        [] | ["--help"] | ["help"] => {
            println!("{OVERVIEW}");
            Ok(0)
        }
        ["help", "all"] | ["--help", "all"] => {
            print_full_help();
            Ok(0)
        }
        // `sam-scheduler COMMAND... --help`: that command's usage and words.
        [command, .., "--help" | "-h"] if command_help(command).is_some() => {
            println!("{}", command_help(command).unwrap_or_default());
            Ok(0)
        }
        // Agent forms: JSON in, JSON out, through the one operation registry (crates/agent).
        ["enterprise-db" | "eppm" | "timesheets", ..] => Err("That command is not available: SAM Scheduler works with its own workspace database only. sam-scheduler help lists the commands.".into()),
        ["call", tail @ ..] => agent::call(tail),
        ["help", "--json", tail @ ..] => agent::help_json(tail),
        // The MCP server: the same registry as tools and resources over standard input and output.
        ["mcp", tail @ ..] => mcp::run(tail),
        ["hash", file] => {
            println!("{}", sha256(&read_bounded(Path::new(file))?));
            Ok(0)
        }
        ["planner", tail @ ..] => planner_profiles::run(tail),
        [command @ ("last-import" | "undo-import"), tail @ ..] => undo_import::run(command, tail),
        ["usage-grid", document, tail @ ..] => {
            let (request, out) = usage_grid::parse(tail)?;
            let out = out.ok_or("Use usage-grid DOCUMENT TIMESCALE ... NEW_JSON")?;
            let doc = serde_json::from_slice(&read_bounded(Path::new(document))?)
.map_err(|e| e.to_string())?;
            let report = sam_commands::usage_grid::report(&doc, &request)?;
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
            Ok(0)
        }
        ["resource-usage", document, out] => {
            let doc = serde_json::from_slice(&read_bounded(Path::new(document))?)
.map_err(|e| e.to_string())?;
            let report = sam_commands::resource_usage(&doc)?;
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
            Ok(0)
        }
        ["dated-costs", document, out] => {
            let doc = sam_domain::strict_json::parse(&read_bounded(Path::new(document))?)?;
            let report = sam_commands::dated_costs(&doc)?;
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
            Ok(0)
        }
        ["preview-leveling", document, request, out] => {
            let report = sam_commands::preview_leveling(
                &read_bounded(Path::new(document))?,
                &read_bounded(Path::new(request))?,
)?;
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
            Ok(0)
        }
        ["workspace", "export-source", db, id, _] if msp_exchange::came_from_msp(db, id) => {
            Err("This project came from a Microsoft Project or SDEF file, so it has no original XER. Use the Microsoft Project XML export (workspace export-msp) or the SDEF export (workspace export-sdef).".into())
        }
        ["workspace", "preview-sdef" | "import-sdef" | "export-sdef", ..] => {
            sdef_exchange::run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        }
        ["workspace", "preview-msp" | "import-msp" | "export-msp" | "export-mpx", ..] => {
            msp_exchange::run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        }
        ["workspace", "preview-xml" | "import-xml" | "export-xml", ..] => {
            xml_exchange::run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        }
        ["workspace" | "lan", "export-wbs-xlsx" | "preview-wbs-xlsx" | "commit-wbs-xlsx", ..]
        | ["workspace", "preview-xlsx" | "preview-xlsx-import" | "import-xlsx" | "export-xlsx", ..] | ["xer-to-xlsx" | "xlsx-to-xer" | "xlsx-template", ..] => {
            xlsx_exchange::run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        }
        ["workspace", "export-ipmdar-spd" | "export-ipmdar-cpd", ..] | ["ipmdar-check", ..] => ipmdar::run(&args.iter().map(String::as_str).collect::<Vec<_>>()),
        ["workspace", "cpp-templates" | "cpp-template-preview" | "cpp-template-commit" | "export-cpp", ..] =>
            cpp::workspace(&args[1..].iter().map(String::as_str).collect::<Vec<_>>()),
        ["lan", "cpp-templates" | "cpp-template-preview" | "cpp-template-commit" | "export-cpp", ..] =>
            cpp::lan(&args[1..].iter().map(String::as_str).collect::<Vec<_>>()),
        ["workspace", "export-uncefact", ..] | ["uncefact-check", ..] => uncefact::run(&args.iter().map(String::as_str).collect::<Vec<_>>()),
        ["workspace", rest @ ..] => workspace::run(rest),
        ["lan", rest @ ..] => lan::run(rest),
        ["batch", rest @ ..] => batch::run(rest),
        ["connection-settings", rest @ ..] => connection_settings::run(rest),
        ["access", rest @ ..] => checkout::run(rest),
        ["project-copy", rest @ ..] => project_copy::run(rest),
        ["reflection-project", rest @ ..] => reflection_project::run(rest),
        ["offline", rest @ ..] => offline::run(rest),
        ["merge", rest @ ..] => record_merge::run(rest),
        ["ldap", rest @ ..] => ldap::run(rest),
        ["inspect-xml" | "copy-xml" | "snapshot-xml", ..] => {
            xml::run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        }
        ["compare-projects", before, after] => project_changes::run(before, after),
        ["window-analysis", rest @ ..] => window_analysis::run(rest),
        ["time-impact", rest @ ..] => time_impact::run(rest),
        ["progress-sheet", rest @ ..] => progress_sheet::run(rest),
        ["health", rest @ ..] => health::run(rest),
        ["submission-pack", rest @ ..] => submission_pack::run(rest),
        ["schedule-report", rest @ ..] => schedule_report::run(rest),
        ["preview-saved-resource-dates", document, activity, out] => {
            resource_preview::run_saved(document, activity, out)
        }
        ["preview-resource-dates", document, request, out] => {
            resource_preview::run(document, request, out)
        }
        ["preview-resource-deadline", document, request, out] => {
            resource_preview::run_deadline(document, request, out)
        }
        ["calculate", input, settings, out, log] => {
            if Path::new(out).exists()
                || Path::new(log).exists()
                || Path::new(out) == Path::new(log)
            {
                return Err("Calculation needs two distinct, new output filenames".into());
            }
            let input_bytes = read_bounded(Path::new(input))?;
            let settings_bytes = read_bounded(Path::new(settings))?;
            let snapshot: ProjectSnapshot = serde_json::from_slice(&input_bytes)
.map_err(|e| format!("Invalid scheduling input: {e}"))?;
            let options: ScheduleSettings = serde_json::from_slice(&settings_bytes)
.map_err(|e| format!("Invalid scheduling settings: {e}"))?;
            let activities = sam_engine::calculate(&snapshot, &options)?;
            let source = sam_engine::source_hash();
            let result = RunOutput {
                schema_version: 1,
                producer: Producer::SamEngine,
                version: format!(
                    "{} / {} / {}",
                    env!("CARGO_PKG_VERSION"),
                    sam_engine::PROFILE,
                    source
),
                calculation: Calculation::Independent,
                input_sha256: sha256(&input_bytes),
                settings_sha256: sha256(&settings_bytes),
                source_sha256: None,
                activities,
            };
            let log_data = serde_json::json!({"engine_profile":sam_engine::PROFILE,"engine_source_sha256":source,
                "input_sha256":result.input_sha256,"settings_sha256":result.settings_sha256,
                "activities_calculated":result.activities.len(),"relationships":snapshot.relationships.len(),
                "independent_calculation":true,"imported_result_dates_used":false,"source_parity_verified":false,
                "warning":"Initial bounded engine. Only explicit supported inputs are accepted. Reopen/changed-input source comparisons are still required."});
            let result_bytes = serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?;
            let log_bytes = serde_json::to_vec_pretty(&log_data).map_err(|e| e.to_string())?;
            write_new(Path::new(log), &log_bytes)?;
            write_new(Path::new(out), &result_bytes)
.map_err(|e| format!("{e}; calculation log remains at {log}"))?;
            println!(
                "Independent calculation saved: {out}. Profile: {}. No parity attestation.",
                sam_engine::PROFILE
);
            Ok(0)
        }
        ["inspect-xer", file, encoding] => {
            print_json(&load_xer(file, encoding)?.inspect())?;
            Ok(0)
        }
        ["inspect-resources", file, encoding] => {
            let doc = load_xer(file, encoding)?;
            let report = sam_exchange::resource_import::project(&doc);
            print_json(&report)?;
            Ok(if report.has_errors() { 4 } else { 0 })
        }
        ["copy-xer", file, encoding, out] => {
            let doc = load_xer(file, encoding)?;
            write_new(Path::new(out), doc.original_bytes())?;
            println!("Original bytes copied without edits: {out}");
            Ok(0)
        }
        ["snapshot-xer", file, encoding, input, settings, build, out] => {
            if build.trim().is_empty() {
                return Err("Exact source build is required".into());
            }
            let doc = load_xer(file, encoding)?;
            let input_bytes = read_bounded(Path::new(input))?;
            let settings_bytes = read_bounded(Path::new(settings))?;
            let snapshot: ProjectSnapshot = serde_json::from_slice(&input_bytes)
.map_err(|e| format!("Invalid input snapshot: {e}"))?;
            let options: ScheduleSettings = serde_json::from_slice(&settings_bytes)
.map_err(|e| format!("Invalid schedule settings: {e}"))?;
            if options.default_project != snapshot.project.id {
                return Err("Settings default_project differs from input project".into());
            }
            let mut expected = BTreeSet::new();
            for activity in &snapshot.activities {
                if !expected.insert(sam_domain::ActivityKey {
                    project: snapshot.project.id.clone(),
                    activity: activity.id.clone(),
                }) {
                    return Err(format!("Duplicate input activity ID: {}", activity.id));
                }
            }
            if doc.table("PROJECT")?.rows.len() != 1 {
                return Err("XER must contain exactly one PROJECT row".into());
            }
            let result = doc.task_results(&input_bytes, &settings_bytes, build)?;
            let actual: BTreeSet<_> = result.activities.iter().map(|a| a.key.clone()).collect();
            if actual != expected {
                return Err("XER project/activity keys differ from input snapshot".into());
            }
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?,
)?;
            println!(
                "TASK comparison projection saved: {out}. External export only; independent recalculation is not established."
);
            Ok(0)
        }
        ["compare", manifest] => {
            let report = run_case(Path::new(manifest))?;
            let code = match report.verdict {
                Verdict::Match => 0,
                Verdict::Mismatch => 1,
                Verdict::Blocked => 3,
            };
            print_json(&report)?;
            Ok(code)
        }
        _ => Err(format!(
            "Unknown command or incorrect argument count.\n{HELP}"
)),
    }
}
fn main() -> ExitCode {
    // SAM_IMPORT_GLOBAL_DATA names the database every command works in (the global calendars and currencies a new
    // database holds): imports reuse its records and a calculated XER export writes them as expected.
    let _database = match sam_commands::with_environment_global_data(Default::default()) {
        Ok(data) if !data.is_empty() => Some(sam_exchange::project_import::enter_global_data(&data)),
        Ok(_) => None,
        Err(e) => {
            eprintln!("sam-scheduler: {e}");
            return ExitCode::from(2);
        }
    };
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    sam_domain::legacy_names::normalise_args(&mut args);
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("sam-scheduler: {}", sam_agent::plain_words(&e));
            ExitCode::from(2)
        }
    }
}


fn check_schedule_settings(path: Option<&str>) -> Result<sam_domain::check_schedule::Settings, String> {
    match path {
        Some(path) => sam_domain::strict_json::parse(&sam_compare::read_bounded(std::path::Path::new(path))?),
        None => Ok(sam_domain::check_schedule::Settings::default()),
    }
}

fn checker_output(report: &sam_commands::project_checker::Report, output: Option<&str>) -> Result<u8, String> {
    if let Some(path) = output {
        sam_commands::write_new(
            std::path::Path::new(path), sam_commands::project_checker::html(report).as_bytes(),
)?;
    } else {
        print_json(report)?;
    }
    Ok(0)
}
