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
mod bring;
mod convert;
mod checkout;
mod direct_review;
mod connection_settings;
mod eps_order;
mod exchange_shared;
mod ipmdar;
mod cpp;
mod uncefact;
mod lan;
mod lan_import_file;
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
mod sharing;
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
use std::{collections::BTreeSet, path::Path, process::ExitCode};

const OVERVIEW: &str = "SAM Scheduler command line

  sam-scheduler help            this overview
  sam-scheduler help all        every command with its arguments
  sam-scheduler help --json     every agent operation with its input format and an example, as JSON
  sam-scheduler version         the program's version (also --version)

A workspace is one file that holds projects. Most commands work on a workspace file (DB) and a project ID (ID).
A command never overwrites a file: every file it writes must be new. Every command that changes a workspace, a project
or a saved record is two steps: a preview (it writes nothing and shows what would change and an approval code), then
the same command again with --approve CODE added at the end, which checks the project's revision and saves exactly
that. A command that only writes a new file (an export other than export-xer, a backup) writes it at once.

Everyday work
  workspace create DB                            make a new workspace
  workspace new DB ID NAME START                 make an empty project (START is YYYY-MM-DD HH:MM)
  workspace preview-xer FILE ENCODING CONTEXT.json
  workspace import-xer DB FILE ENCODING CONTEXT.json [APPROVAL]   import an XER file (preview, then repeat with the approval code)
  workspace list DB                              the projects, with their revisions
  workspace schedule DB ID REVISION [DATA_DATE]  use YYYY-MM-DD HH:MM to preview a schedule (F9); workspace commit-schedule saves it
  workspace preview-network / commit-network     add, change and delete activities and relationships
  workspace set-constraints, capture-baseline, prepare-leveling, accept-leveling
  workspace criticality-report, longest-path-report, costs-report, resources-report, check-schedule
  workspace export-xer, export-xml, export-msp, export-mpx, export-sdef, export-xlsx   write the project to a new file
  batch CONFIG.json LOG.json                     run a list of imports and exports unattended
  convert FILE_OR_FOLDER --to mpp|xml|xer        turn files of one program into another's, a whole folder at once

For AI agents
  call OPERATION REQUEST.json                    one operation as JSON in, JSON out (help --json lists them)
  login ORIGIN    sign in through your browser for lan and mcp
  logout [ORIGIN]    forget a sign-in (the most recent if you omit the address)
  mcp --workspace DB --out-dir DIR [--in-dir DIR]   an MCP server over standard input and output

Other: lan (a shared SAM server), access, offline, merge, planner, project-copy, reflection-project,
connection-settings, calculate and the other file tools. Run help all for each one.
Exit codes: 0 success; 1 mismatch; 2 invalid input, file error or refused change; 3 blocked; 4 a report holds errors.";

const HELP: &str = "  sam-scheduler calculate INPUT SETTINGS NEW_JSON NEW_LOG\n  sam-scheduler inspect-xer FILE ENCODING\n  sam-scheduler inspect-resources FILE ENCODING\n  sam-scheduler copy-xer FILE ENCODING NEW_FILE\n  sam-scheduler snapshot-xer FILE ENCODING INPUT SETTINGS SOURCE_BUILD NEW_JSON\n  sam-scheduler compare CASE_JSON\n  sam-scheduler hash FILE\n\nENCODING: utf8 or windows1252. Outputs are create-only: an existing file is never overwritten.\nExit: 0 success or match; 1 mismatch; 2 invalid input, file error or refused change; 3 blocked; 4 a resource report holds errors.\ncalculate schedules a project from JSON files. It accepts whole-hour calendars and the scheduling profile described, and refuses anything else with a message saying what it cannot do. Several activity calendars are accepted only for unstarted tasks with finish-to-start links.";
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
    // The version is the crate's, the one `version` prints (one source).
    println!("SAM Scheduler command-line tools {}\n", env!("CARGO_PKG_VERSION"));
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
            println!("  sam-scheduler login ORIGIN    Sign in through your browser for lan and mcp.");
            println!("  sam-scheduler logout [ORIGIN]    Forget the sign-in for this server or the most recent one.");
            println!("{}", mcp::HELP);
            println!(
                "  workspace preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON\nShows the old and new rows without saving anything, and returns a preview token. Local projects only.\n  workspace apply-preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON PREVIEW_TOKEN\nApplies exactly the previewed rows, then saves with a revision check."
);
            println!(
                "  sam-scheduler dated-costs DOCUMENT NEW_JSON\nReads the remaining costs from dated prices you give, on the ordinary schedule dates. Writes nothing. See the project documentation."
);
            println!("{}", xml::HELP);
            println!("{}", batch::HELP);
            println!("{}{}", convert::HELP, bring::HELP);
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
/// The usage of the command the words started: its own form (`workspace export-xer...`) when the second word names
/// one, else the command's usage when that is short. None when the help names no such command, or a whole family.
fn usage_for(words: &[&str]) -> Option<String> {
    let first = words.first()?;
    if let Some(second) = words.get(1)
        && !second.starts_with('-')
        && let Some(usage) = command_help(&format!("{first} {second}"))
    {
        return Some(usage);
    }
    command_help(first).filter(|usage| usage.lines().count() <= 25)
}
/// What a wrong command prints: only the usage of that command and where to see all (r38: a missing word printed the
/// whole 700-line help as the error).
fn usage_error(words: &[&str]) -> String {
    let first = words.first().copied().unwrap_or("");
    if let Some(usage) = usage_for(words) {
        return format!(
            "The words after `{first}` do not fit it. The usage is:\n{usage}\nsam-scheduler help all shows every command."
);
    }
    if command_help(first).is_some() {
        return format!(
            "`{first}` has no form like that. sam-scheduler help all shows every `{first}` command with its arguments."
);
    }
    format!("`{first}` is not a command. sam-scheduler help lists the commands; sam-scheduler version prints the version.")
}
/// True when an error text is a pasted dump of usage lines (a module's whole help), not a message.
fn is_usage_dump(error: &str) -> bool {
    error
.lines()
.filter(|line| line.starts_with("  sam-scheduler ") || line.starts_with("  workspace "))
.count()
        >= 4
}
fn print_json(value: &impl serde::Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    println!("{}", add_approval_code(text));
    Ok(())
}
/// One name for the approval code in every Preview the command line prints: a printed object that carries the code
/// under one of its older names (`preview_sha256`, `approval_sha256`, `fingerprint`) also carries it as `approval_code`,
/// the name every guide uses. The older names stay for scripts. The text is changed in place (one added line before the
/// older key), so the order and the form of everything else in the output are exactly what they were.
fn add_approval_code(text: String) -> String {
    with_approval_code(text, |code| std::env::args().any(|word| word == code))
}
/// `given`: the run was given this very code, so what it prints is the saved change and not a Preview (30 Dec 2026: `lan import-file...
/// CODE` and every other commit whose answer names its code said "Nothing was saved" after saving).
fn with_approval_code(mut text: String, given: impl Fn(&str) -> bool) -> String {
    // A run that saved (`"saved": true`) is not a Preview: no code and no "Nothing was saved" line are added to it.
    if text.contains("\n  \"next\": \"Nothing changes") || text.contains("\n  \"approval_code\":") || text.contains("\n  \"saved\": true") {
        return text;
    }
    for key in ["preview_sha256", "approval_sha256", "fingerprint"] {
        let marker = format!("\n  \"{key}\": \"");
        if let Some(at) = text.find(&marker) {
            let start = at + marker.len();
            if let Some(code) = text.get(start..start + 64)
                && direct_review::is_code(code)
                && text[start + 64..].starts_with('"')
            {
                if given(code) {
                    return text;
                }
                let mut line = format!("\n  \"approval_code\": \"{code}\",");
                // export-xer and preview-network printed neither); one with a refusal has nothing to approve.
                if !text.contains("\n  \"refusal\": \"") {
                    if !text.contains("\n  \"saved\":") {
                        line.push_str("\n  \"saved\": false,");
                    }
                    if !text.contains("\n  \"next\":") && text.contains("\n  \"note\": \"Nothing changes") {
                        // A Preview of a change that changes nothing has nothing to approve.
                        line.push_str("\n  \"next\": \"Nothing was saved, and nothing would be: the project already holds this, so there is nothing to approve.\",");
                    } else if !text.contains("\n  \"next\":") {
                        line.push_str(&format!("\n  \"next\": \"Nothing was saved. To save exactly this, run the same command again with --approve {code} added at the end.\","));
                    }
                }
                text.insert_str(at, &line);
                return text;
            }
        }
    }
    text
}
/// A new output file: its name is checked (no device names, no colon after the drive, no hidden direction characters), it
/// is written under a temporary name and given its own only when complete, and an existing file is never replaced.
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    sam_domain::safe_files::write_new(path, bytes)
}
/// `write_new` for a report the command was asked to put in a file: it says where the file went (r38: the command
/// printed nothing when it wrote the file, so a user could not tell it had worked).
fn write_report(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_new(path, bytes)?;
    println!("Written: {}", path.display());
    Ok(())
}
fn load_xer(file: &str, encoding: &str) -> Result<XerDocument, String> {
    let doc = XerDocument::parse(
        read_bounded(Path::new(file))?,
        TextEncoding::parse(encoding)?,
)?;
    // The release stamp is checked against the same table every import uses.
    sam_exchange::project_import::known_version(&doc.header[1])?;
    Ok(doc)
}
fn run(args: &[String]) -> Result<u8, String> {
    // r23-import (B3): a crash writes a report to SAM's crash-reports folder (nothing is sent).
    sam_storage::crash_report::install_then("SAM Scheduler command line", env!("CARGO_PKG_VERSION"), |report| {
        eprintln!("A crash report was saved at {}. Please email it to hello@samandsain.com so we can fix the error.", report.display());
    });
    match args
.iter()
.map(String::as_str)
.collect::<Vec<_>>()
.as_slice()
    {
        ["version" | "--version" | "-V"] => {
            println!("sam-scheduler {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        // `version extra` is refused as what it is.
        ["version" | "--version" | "-V", ..] if !args.iter().any(|word| word == "--help" || word == "-h") => {
            Err("`version` takes no other words. sam-scheduler version prints the version.".into())
        }
        [] | ["--help" | "-h"] | ["help"] => {
            println!("{OVERVIEW}");
            Ok(0)
        }
        ["help", "all"] | ["--help", "all"] => {
            print_full_help();
            Ok(0)
        }
        // `help version` is the version command's own help.
        ["help", "version" | "--version" | "-V"] => {
            println!("  sam-scheduler version    the program's version (also --version or -V)");
            Ok(0)
        }
        // `sam-scheduler help COMMAND...`: that command's usage (the same words as `COMMAND --help`); a word that is no
        // command is said so instead of printing the agent paragraph.
        ["help", first, rest @ ..] if *first != "--json" => {
            let words: Vec<&str> = std::iter::once(*first).chain(rest.iter().copied()).collect();
            match usage_for(&words).or_else(|| command_help(first)) {
                Some(usage) => {
                    println!("{usage}");
                    Ok(0)
                }
                None => Err(usage_error(&words)),
            }
        }
        // `sam-scheduler COMMAND... --help`: that command's usage and words.
        [command, rest @ .., "--help" | "-h"] if command_help(command).is_some() => {
            let requested = std::iter::once(*command).chain(rest.iter().copied()).collect::<Vec<_>>();
            println!("{}", usage_for(&requested).or_else(|| command_help(command)).unwrap_or_default());
            Ok(0)
        }
        // Agent forms: JSON in, JSON out, through the one operation registry (crates/agent).
        ["enterprise-db" | "eppm" | "timesheets", ..] => Err("That command is not available: SAM Scheduler works with its own workspace database only. sam-scheduler help lists the commands.".into()),
        ["call", tail @ ..] => agent::call(tail),
        ["help", "--json", tail @ ..] => agent::help_json(tail),
        // The MCP server: the same registry as tools and resources over standard input and output.
        ["login", origin] => {
            sam_lan_client::agent_login::login(origin)?;
            println!("Signed in. You can now use lan and mcp with this server.");
            Ok(0)
        }
        ["logout"] | ["logout", _] => {
            sam_lan_client::agent_login::logout(args.get(1).map(String::as_str))?;
            println!("Command-line sign-in forgotten.");
            Ok(0)
        }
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
            let doc = serde_json::from_slice(&sam_compare::read_json_bytes(Path::new(document))?)
.map_err(|e| e.to_string())?;
            let report = sam_commands::usage_grid::report(&doc, &request)?;
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
            Ok(0)
        }
        ["resource-usage", document, out] => {
            let doc = serde_json::from_slice(&sam_compare::read_json_bytes(Path::new(document))?)
.map_err(|e| e.to_string())?;
            let report = sam_commands::resource_usage(&doc)?;
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
            Ok(0)
        }
        ["dated-costs", document, out] => {
            let doc = sam_compare::read_json(Path::new(document))?;
            let report = sam_commands::dated_costs(&doc)?;
            write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
            Ok(0)
        }
        ["preview-leveling", document, request, out] => {
            let report = sam_commands::preview_leveling(
                &sam_compare::read_json_bytes(Path::new(document))?,
                &sam_compare::read_json_bytes(Path::new(request))?,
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
        ["convert", rest @ ..] => convert::run(rest),
        ["bring", rest @ ..] => bring::look_only(rest),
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
            let input_bytes = sam_compare::read_json_bytes(Path::new(input))?;
            let settings_bytes = sam_compare::read_json_bytes(Path::new(settings))?;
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
            let input_bytes = sam_compare::read_json_bytes(Path::new(input))?;
            let settings_bytes = sam_compare::read_json_bytes(Path::new(settings))?;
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
        words => Err(usage_error(words)),
    }
}
/// True for the message Rust's print macros panic with when the reader of the output has gone away (a pipe closed by
/// `head`, a closed console): the command has nothing left to tell anyone, so it ends quietly instead of panicking.
fn is_closed_output(message: &str) -> bool {
    message.starts_with("failed printing to stdout") || message.starts_with("failed printing to stderr")
}

/// One shared fix for every command that prints: a closed output pipe ends the program without a panic message.
fn end_quietly_when_output_is_closed() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload.downcast_ref::<String>().map(String::as_str).or_else(|| payload.downcast_ref::<&str>().copied()).unwrap_or("");
        if is_closed_output(message) {
            std::process::exit(1);
        }
        if sam_domain::problem_report::is_expected() { return; }
        default(info);
    }));
}

#[cfg(test)]
mod round7_words_tests {
    /// Round 7 (X-C): an unknown command word is named; a known one with too few words shows its own usage lines.
    #[test]
    fn an_unknown_command_word_is_named_and_a_short_one_shows_its_usage() {
        let help = "  lan open ORIGIN ID\n  lan projects ORIGIN";
        assert!(super::unknown_command("lan", &["frobnicate"], help).contains("`lan frobnicate`"));
        let short = super::unknown_command("lan", &["projects"], help);
        assert!(short.contains("lan projects ORIGIN") && !short.contains("lan open"), "{short}");
    }

    #[test]
    fn focused_help_names_the_time_only_where_needed() {
        let list = super::usage_for(&["workspace", "list"]).unwrap();
        assert!(list.contains("workspace list DB") && !list.contains("workspace schedule"));
        assert!(super::usage_for(&["workspace", "schedule"]).unwrap().contains("YYYY-MM-DD HH:MM"));
    }

    /// A no-op Preview has nothing to approve: its next line says so.
    #[test]
    fn a_no_op_preview_has_nothing_to_approve() {
        let code = "a".repeat(64);
        let preferences = format!("{{\n  \"next\": \"Nothing changes in User Preferences. There is nothing to save.\",\n  \"preview_sha256\": \"{code}\"\n}}");
        assert_eq!(super::add_approval_code(preferences.clone()), preferences);
        let text = format!("{{\n  \"note\": \"Nothing changes: x\",\n  \"preview_sha256\": \"{code}\"\n}}");
        let shown = super::add_approval_code(text);
        assert!(shown.contains("nothing to approve") && !shown.contains("To save exactly this"), "{shown}");
    }
}

#[cfg(test)]
mod closed_output_tests {
    #[test]
    fn a_closed_output_pipe_is_not_reported_as_a_panic() {
        assert!(super::is_closed_output("failed printing to stdout: The pipe is being closed. (os error 232)"));
        assert!(super::is_closed_output("failed printing to stderr: Broken pipe (os error 32)"));
        assert!(!super::is_closed_output("index out of bounds: the len is 3 but the index is 5"));
    }
}

/// One name for the approval code: `--approve CODE` anywhere in a `workspace`, `lan`,
/// `progress-sheet` or `undo-import` command is the same as CODE as its last word, which is where those commands read it. The
/// commands that read `--approve` themselves (time-impact, health, access, submission-pack) are not touched.
/// A word given with `--approve` that is not a code SAM prints (64 lowercase letters a-f and digits) is refused here in the
/// words every command uses, so it is never read as one more argument of the command.
fn approve_to_end(args: &mut Vec<String>) -> Result<(), String> {
    if !matches!(args.first().map(String::as_str), Some("workspace" | "lan" | "progress-sheet" | "undo-import")) {
        return Ok(());
    }
    if let Some(at) = args.iter().position(|word| word == "--approve") {
        // export-xml writes its new file at once: it has no Preview, so no word after --approve is a code.
        if args.get(1).map(String::as_str) == Some("export-xml") {
            return Err("export-xml writes a new file at once and takes no approval code. Run it without --approve. Nothing was written.".into());
        }
        if at + 1 >= args.len() {
            return Err("--approve needs the approval code the Preview printed. Nothing was saved.".into());
        }
        let code = args.remove(at + 1);
        args.remove(at);
        direct_review::check_shape(&code)?;
        args.push(code);
    }
    Ok(())
}

/// True for a command that, with the right approval, saves to a workspace, a project, a saved record or a lock: every refusal
/// it gives says "Nothing was saved". The server's `lan` commands say it in their own words.
fn saving_command(args: &[String]) -> bool {
    let word = |at: usize| args.get(at).map(String::as_str).unwrap_or("");
    match word(0) {
        "workspace" => {
            let sub = word(1);
            let by_name = ["save-", "remove-", "commit", "apply", "restore", "import", "set-", "delete-", "clear-", "capture-", "assign-", "select-", "reset-", "eps-", "accept-", "preview-network", "upgrade", "group-leveling-options", "export-xer"]
.iter()
.any(|prefix| sub.starts_with(prefix));
            (by_name && sub != "apply-actuals-report") || matches!(sub, "new" | "schedule" | "preview-schedule")
        }
        "undo-import" | "commit-user-preferences" | "import-xml" | "import-msp" | "import-sdef" => true,
        "access" => matches!(word(1), "check-out" | "check-in" | "release" | "break" | "take-exclusive" | "lan-check-out" | "lan-check-in" | "lan-release" | "lan-break" | "lan-take-exclusive"),
        "health" => args.iter().any(|a| a == "mark" || a == "unmark"),
        "time-impact" => args.iter().any(|a| a == "--save" || a == "--delete" || a == "--replace"),
        "submission-pack" => word(1) == "settings" || args.iter().any(|a| a == "settings"),
        "progress-sheet" => word(1) == "apply",
        // Every project-copy refusal says nothing was saved: a Preview writes only its review file.
        "project-copy" => true,
        _ => false,
    }
}

/// How many words a `workspace` command takes before its optional approval code (only the commands whose form is fixed).
fn words_before_approval(sub: &str) -> Option<usize> {
    Some(match sub {
        "import" | "apply-eps" => 2,
        "reset-layout" | "import-baselines" | "clear-performance" | "clear-leveling" => 3,
        "new" | "select-layout" | "delete-layout" | "capture-baseline" | "remove-baseline" | "delete-report" | "remove-issue" | "restore" | "save-performance" => 4,
        "assign-baseline" | "restore-baseline" | "save-note" | "save-step" | "save-issue" | "remove-note" | "remove-step" => 5,
        "save-layout" | "save-report" => 6,
        _ => return None,
    })
}

/// One answer for a bare last word that is not the approval code: `workspace new` said "changed after Preview",
/// the layout commands "does not fit", `schedule` and `set-constraints` read it as a date or a constraint. The word is
/// refused here, before any command reads it, in the words every command uses.
fn refuse_bare_word(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) != Some("workspace") {
        return Ok(());
    }
    let (Some(sub), Some(last)) = (args.get(1).map(String::as_str), args.last()) else { return Ok(()) };
    if args.len() < 4 || direct_review::is_code(last) || last.starts_with('-') {
        return Ok(());
    }
    let bare = last.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let refused = match sub {
        "schedule" | "preview-schedule" | "commit-schedule" => (args.len() == 6 || args.len() == 7) && !last.starts_with(|c: char| c.is_ascii_digit()),
        "set-constraints" => {
            const KINDS: [&str; 10] = ["none", "mandatory_start", "mandatory_finish", "as_late_as_possible", "finish_on", "start_on", "start_on_or_after", "start_on_or_before", "finish_on_or_before", "finish_on_or_after"];
            let before_is_option = args.get(args.len().wrapping_sub(2)).is_some_and(|w| w.starts_with("--"));
            bare && !KINDS.contains(&last.as_str()) && !before_is_option && (args.len() >= 8 || (args.len() == 7 && args[5] == "as_late_as_possible"))
        }
        other => words_before_approval(other).is_some_and(|n| args.len() == 2 + n + 1),
    };
    if refused { Err(direct_review::not_a_code(last)) } else { Ok(()) }
}

/// A Preview passes only where the save passes: the commands that save a project of a local workspace look at
/// the lock the save looks at, so another person's exclusive access or check-out is refused at the Preview, naming the
/// holder, instead of after a code was printed. Anything the check cannot read (no such file, no such project) is left to
/// the command's own words.
fn refuse_locked_preview(args: &[String]) -> Result<(), String> {
    let word = |at: usize| args.get(at).map(String::as_str).unwrap_or("");
    // The project's place in the command: restore-project names the backup file first.
    let project_at = if word(0) == "workspace" && word(1) == "restore-project" { 4 } else { 3 };
    let saves_project = match word(0) {
        "workspace" => {
            let sub = word(1);
            let by_name = ["restore", "apply", "save-", "remove-", "delete-", "reset-", "set-", "clear-", "capture-", "assign-", "select-", "import-baselines", "accept-leveling", "schedule", "preview-schedule", "commit-schedule", "preview-network", "commit-network"]
.iter()
.any(|prefix| sub.starts_with(prefix));
            by_name && !matches!(sub, "apply-eps" | "apply-actuals-report" | "save-status" | "apply-portfolios" | "apply-obs" | "apply-resource-copy" | "schedule-log" | "schedule-comparison" | "schedule-group" | "schedule-indicators" | "saved-schedule-indicators" | "schedule-in-workspace")
        }
        "progress-sheet" => word(1) == "apply",
        _ => false,
    };
    if !saves_project || word(2).is_empty() || word(project_at).is_empty() || !Path::new(word(2)).is_file() {
        return Ok(());
    }
    let Ok(store) = sam_storage::Workspace::open_read_only(Path::new(word(2))) else { return Ok(()) };
    store.require_local_project_writable(word(project_at)).map_err(|refusal| format!("{refusal} Nothing was saved."))
}

/// One answer for a command word a family does not read: `lan frobnicate`, `access lan-foo` and `offline take ORIGIN`
/// printed the whole usage list or "Unknown... command" without naming the word. A word the family knows with too few words
/// after it prints that command's own usage lines; a word it does not know is named.
pub(crate) fn unknown_command(family: &str, args: &[&str], help: &str) -> String {
    let Some(word) = args.first() else {
        return format!("`{family}` needs a command. `sam-scheduler help all` lists them.\n{help}");
    };
    let own = format!("{family} {word}");
    let usage: Vec<&str> = help
.lines()
.filter(|line| {
            let line = line.trim_start();
            line == own || line.starts_with(&format!("{own} "))
        })
.collect();
    if usage.is_empty() {
        format!("`{family} {word}` is not a command SAM reads. `sam-scheduler help all` lists the commands.")
    } else {
        format!("`{family} {word}` needs more words than were given. Its usage:\n{}", usage.join("\n"))
    }
}

/// The last words of a refusal from a command that saves: it always says nothing was saved, and a bare word where the
/// approval code goes is named as that instead of "Preview mismatch".
/// `wrote`: this run saved something before it failed (`sam_storage::wrote_in_this_process`). It is told, not asked for here: the tests
/// share one process, and what one of them saves would change the words of another.
fn final_words(args: &[String], error: String, wrote: bool) -> String {
    // A pack folder that vanished before the build began wrote nothing: say so.
    if args.first().map(String::as_str) == Some("submission-pack") && error.contains("The folder for") && error.contains("does not exist") && !error.to_ascii_lowercase().contains("nothing was saved") {
        return format!("{} Nothing was saved.", error.trim_end());
    }
    if !saving_command(args) {
        return error;
    }
    if error.contains("preview mismatch. Run Preview again") {
        if let Some(last) = args.last().filter(|w| !direct_review::is_code(w) && !w.starts_with('-')) {
            return direct_review::not_a_code(last);
        }
    }
    let lower = error.to_ascii_lowercase();
    if lower.contains("nothing was saved") || lower.contains("nothing was written") || lower.contains("nothing was changed") || lower.contains("no project was saved") {
        return error;
    }
    let mut text = error.trim_end().to_owned();
    if !text.ends_with(['.', '!', '?']) {
        text.push('.');
    }
    // A command that saved and then failed at a later step must not say nothing was saved.
    if wrote {
        // Where the change can be seen: a saved analysis is in its own list, not in the workspace's revision history.
        let shows = match args.first().map(String::as_str) {
            Some("time-impact") => "time-impact --list --workspace DB shows the saved analysis",
            Some("health") => "health marks --workspace DB --project ID shows the marks",
            Some("submission-pack") => "submission-pack list --workspace DB --project ID shows the settings and packs",
            _ => "workspace history shows it",
        };
        return format!("{text} A change was saved before this step failed: {shows}.");
    }
    format!("{text} Nothing was saved.")
}

fn main() -> ExitCode {
    end_quietly_when_output_is_closed();
    sam_lan_client::agent_login::enable();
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
    if let Err(e) = approve_to_end(&mut args) {
        eprintln!("sam-scheduler: {e}");
        return ExitCode::from(2);
    }
    if let Err(e) = refuse_bare_word(&args) {
        eprintln!("sam-scheduler: {e}");
        return ExitCode::from(2);
    }
    if let Err(e) = refuse_locked_preview(&args) {
        eprintln!("sam-scheduler: {e}");
        return ExitCode::from(2);
    }
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            let e = if is_usage_dump(&e) {
                usage_error(&args.iter().map(String::as_str).collect::<Vec<_>>())
            } else {
                e
            };
            // The desktop's words for a lost save race talk of edits that stay open; a command has none.
            let e = e.replace(
                "Your edits remain open; export them or reload the stored project.",
                "Nothing was saved: the project was saved by someone else first. Run the command again without a code for a new Preview of the project as it is now.",
);
            eprintln!("sam-scheduler: {}", final_words(&args, sam_agent::plain_words(&e), sam_storage::wrote_in_this_process()));
            ExitCode::from(2)
        }
    }
}


fn check_schedule_settings(path: Option<&str>) -> Result<sam_domain::check_schedule::Settings, String> {
    match path {
        Some(path) => sam_compare::read_json(std::path::Path::new(path)),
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

#[cfg(test)]
mod round5_words_tests {
    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| (*w).to_owned()).collect()
    }
    const CODE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// Round 5 (M-B): a bare last word that is no approval code gets one answer in every command with a fixed form.
    #[test]
    fn a_bare_word_where_the_code_goes_is_refused_in_one_set_of_words() {
        for list in [
            &["workspace", "new", "p.db", "ID", "Name", "2026-01-05 08:00", "banana"][..],
            &["workspace", "save-layout", "p.db", "ID", "3", "L", "create", "l.json", "banana"],
            &["workspace", "delete-layout", "p.db", "ID", "3", "L", "banana"],
            &["workspace", "schedule", "p.db", "ID", "3", "banana"],
            &["workspace", "set-constraints", "p.db", "ID", "3", "A1000", "start_on", "2026-01-05 08:00", "banana"],
        ] {
            let message = super::refuse_bare_word(&words(list)).unwrap_err();
            assert!(message.contains("is not the approval code") && message.contains("Nothing was saved"), "{list:?}: {message}");
        }
        // A code, a date and an option text are not refused.
        for list in [
            &["workspace", "new", "p.db", "ID", "Name", "2026-01-05 08:00", CODE][..],
            &["workspace", "schedule", "p.db", "ID", "3", "2026-01-05 08:00"],
            &["workspace", "set-constraints", "p.db", "ID", "3", "A1000", "start_on", "2026-01-05 08:00", "--primary-description", "banana"],
            &["workspace", "list", "p.db"],
        ] {
            assert!(super::refuse_bare_word(&words(list)).is_ok(), "{list:?}");
        }
    }

    /// Every refusal of a command that saves says nothing was saved; a read-only command's words are left alone.
    #[test]
    fn a_refusal_of_a_saving_command_says_nothing_was_saved() {
        let apply = words(&["workspace", "apply-eps", "p.db", "c.json", CODE]);
        assert_eq!(super::final_words(&apply, "EPS revision conflict: currently 4.".into(), false), "EPS revision conflict: currently 4. Nothing was saved.");
        assert_eq!(super::final_words(&apply, "Already said. Nothing was saved.".into(), false), "Already said. Nothing was saved.");
        // A run that saved a first step and then failed says so, and where to see it.
        assert_eq!(super::final_words(&apply, "The second step failed".into(), true), "The second step failed. A change was saved before this step failed: workspace history shows it.");
        let show = words(&["workspace", "show", "p.db", "ID"]);
        assert_eq!(super::final_words(&show, "No such project".into(), false), "No such project");
        let bare = words(&["workspace", "commit-network", "p.db", "ID", "n.json", "banana"]);
        let message = super::final_words(&bare, "Activity network preview mismatch. Run Preview again before committing.".into(), false);
        assert!(message.contains("is not the approval code") && message.contains("Nothing was saved"), "{message}");
        for list in [&["access", "release", "p.db", "ID"][..], &["undo-import", "p.db"], &["time-impact", "--save", "X"], &["health", "--workspace", "p.db", "mark"]] {
            assert!(super::saving_command(&words(list)), "{list:?}");
        }
    }

    /// Every Preview that prints a code also says it saved nothing and how to save it.
    #[test]
    fn a_preview_with_a_code_says_saved_false_and_next() {
        let text = format!("{{\n  \"project\": \"X\",\n  \"preview_sha256\": \"{CODE}\"\n}}");
        let shown = super::add_approval_code(text);
        assert!(shown.contains(&format!("\"approval_code\": \"{CODE}\"")) && shown.contains("\"saved\": false") && shown.contains("--approve"), "{shown}");
        let done = super::add_approval_code(format!("{{\n  \"saved\": true,\n  \"preview_sha256\": \"{CODE}\"\n}}"));
        assert_eq!(done.matches("\"saved\"").count(), 1, "{done}");
        // The same answer from the run that was given the code: it has saved.
        let answer = format!("{{\n  \"import\": \"X\",\n  \"preview_sha256\": \"{CODE}\"\n}}");
        assert_eq!(super::with_approval_code(answer.clone(), |code| code == CODE), answer);
        assert!(super::with_approval_code(answer, |_| false).contains("Nothing was saved"));
    }
    /// Round 6 (R-A): a saved run is not given a Preview's code and "Nothing was saved" line; a project-copy refusal and a pack
    /// folder that vanished say nothing was saved; a change saved before a failure is pointed to where it can be seen.
    #[test]
    fn round6_words_for_saved_runs_and_refusals() {
        let saved = super::add_approval_code(format!("{{\n  \"preview_sha256\": \"{CODE}\",\n  \"saved\": true\n}}"));
        assert!(!saved.contains("approval_code") && !saved.contains("Nothing was saved"), "{saved}");
        let copy = words(&["project-copy", "commit", "p.db", "r.json", "banana"]);
        assert!(super::final_words(&copy, "Use something else".into(), false).ends_with("Nothing was saved."));
        let pack = words(&["submission-pack", "build", "--workspace", "p.db", "--project", "ID"]);
        let said = super::final_words(&pack, "The folder for D:\\x\\r.pdf does not exist. Make the folder first.".into(), false);
        assert!(said.ends_with("Nothing was saved."), "{said}");
        assert!(super::saving_command(&words(&["project-copy", "preview", "p.db", "A", "B", "N", "r.json"])));
    }
}
