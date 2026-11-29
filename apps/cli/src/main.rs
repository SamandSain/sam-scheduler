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
mod planner_profiles;
mod xml;
mod xml_exchange;
mod xlsx_exchange;
use std::{collections::BTreeSet, fs::OpenOptions, io::Write, path::Path, process::ExitCode};

const HELP: &str = "SAM Scheduler command-line tools 0.2.10\n\n  sam-scheduler calculate INPUT SETTINGS NEW_JSON NEW_LOG\n  sam-scheduler inspect-xer FILE ENCODING\n  sam-scheduler inspect-resources FILE ENCODING\n  sam-scheduler copy-xer FILE ENCODING NEW_FILE\n  sam-scheduler snapshot-xer FILE ENCODING INPUT SETTINGS SOURCE_BUILD NEW_JSON\n  sam-scheduler compare CASE_JSON\n  sam-scheduler hash FILE\n\nENCODING: utf8 or windows1252. Outputs are create-only.\nExit: 0 match/success; 1 mismatch; 2 invalid input/I/O; 3 blocked evidence; 4 resource report contains errors.\nBounded engine: whole-hour calendars, explicit scheduling profiles; multiple activity calendars require unstarted tasks and FS links.\nUnsupported rules fail explicitly. No full source compatibility claim.";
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
    match args
.iter()
.map(String::as_str)
.collect::<Vec<_>>()
.as_slice()
    {
        [] | ["--help"] | ["help"] => {
            println!("{HELP}");
            println!(
                "  sam-scheduler resource-usage DOCUMENT NEW_JSON\nRead-only current-project remaining demand, explicit capacity, no leveling or compatibility."
);
            println!("{}", workspace::HELP);
            println!("{}", wired::help());
            println!("{}", wired_reads::help());
            println!("{}", planner_profiles::HELP);
            println!("{}", lan::HELP);
            println!("{}", checkout::HELP);
            println!("{}", connection_settings::HELP);
            println!("{}", compat_database::HELP);
            println!("{}", eppm::HELP);
            println!("{}", timesheets::HELP);
            println!("{}", project_copy::HELP);
            println!("{}", reflection_project::HELP);
            println!("{}", offline::HELP);
            println!("{}", record_merge::HELP);
            println!("{}", ldap::HELP);
            println!("{}", agent::HELP);
            println!("{}", mcp::HELP);
            println!(
                "  workspace preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON\nRead-only validation and old/new rows; returns a preview token. Local projects only; compatibility unverified.\n  workspace apply-preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON PREVIEW_TOKEN\nApply the exact previewed rows and state, then save with revision checks. Generic apply is independent and unbound."
);
            println!(
                "  sam-scheduler dated-costs DOCUMENT NEW_JSON\nRead-only exact remaining costs from explicit dated prices on ordinary CPM dates. See the project documentation."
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
            println!("{}", usage_grid::HELP);
            println!("{}", resource_preview::HELP);
            println!("{}", resource_preview::DEADLINE_HELP);
            println!(
                "  sam-scheduler preview-leveling DOCUMENT REQUEST NEW_JSON\nRead-only scenario for the exact document and explicit activity priorities. For a saved project, use workspace prepare-leveling and accept-leveling or the desktop Level Resources dialog. See the project documentation."
);
            Ok(0)
        }
        // Agent forms: JSON in, JSON out, through the one operation registry (crates/agent).
        ["call", tail @ ..] => agent::call(tail),
        ["help", "--json", tail @ ..] => agent::help_json(tail),
        // The MCP server: the same registry as tools and resources over standard input and output.
        ["mcp", tail @ ..] => mcp::run(tail),
        ["enterprise-db", tail @ ..] => compat_database::run(tail),
        ["eppm", tail @ ..] => eppm::run(tail),
        ["timesheets", tail @ ..] => timesheets::run(tail),
        ["hash", file] => {
            println!("{}", sha256(&read_bounded(Path::new(file))?));
            Ok(0)
        }
        ["planner", tail @ ..] => planner_profiles::run(tail),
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
            eprintln!("sam-scheduler: {e}");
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
