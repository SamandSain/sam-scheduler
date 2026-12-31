use sam_commands::lan::{BaselineEdit, BaselineEditRequest, BaselineRestoreRequest, EditScheduleRequest, PreviewCommit, ScheduleRequest};
use sam_domain::schedule::Hours;
use sam_lan_client::Client;

pub const HELP: &str = "Shared SAM workspaces:
  lan user-preferences ORIGIN
  lan preview-user-preferences ORIGIN CHANGE.json
  lan commit-user-preferences ORIGIN CHANGE.json PREVIEW_SHA256
  lan role-limits ORIGIN ID WINDOW.json
  lan project-detail ORIGIN ID REQUEST.json
  lan performance-fields ORIGIN ID [NEW_CSV]
  lan distribution-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-distribution SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-distribution SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan availability-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-availability SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-availability SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan projects SERVER_ORIGIN
  lan bring SERVER_ORIGIN FILE_OR_FOLDER [MORE ...] [--go] [--same newest|versions|copies] [--again newer|skip|replace|copy] [--encoding utf8|windows1252] [--log NEW_LOG.json]
    (every project of a folder and the folders inside it onto the server: .mpp, .mpx, .xml, .xer and .schd files. Without --go it only
     reads them and shows each project's finish in its old program beside SAM's. --same says what happens to files that hold the same
     project: only the newest by its data date, all of them as versions one after the other, or each older one as a project of its own.
     --again says it for a project the server has already. newer, the ordinary way: a file that has not changed is left out, a newer one
     takes the place of a project nobody has worked on in SAM since it came, and any other is left as it is and named. replace puts the
     file in its place all the same and needs an administrator. The version before always stays in Revision History.)
  lan import-file SERVER_ORIGIN FILE CONTEXT.json [encoding=windows1252|utf8] [policy=POLICY] [replace=IDS] [copy=IDS] [PREVIEW_SHA256]
    (the easy way to put a project file on the server: it reads an XER file, or a SAM XML file whose name ends .xml, and builds
     the request itself. Administrator only. CONTEXT.json holds the four local calculation choices, for example
     {\"automatic_scheduling\":false,\"level_during_scheduling\":false,\"recalculate_assignment_costs\":false,\"admin_use_assigned_calendar_conversions\":true}.
     An XER file needs its encoding (windows1252 is the usual one). POLICY is keep_existing, do_not_import or update_existing for
     the Responsible Manager; without it the server's setting is used. If the server already holds a project with the same ID
     as one in the file, say what to do with each: replace=IDS replaces the stored project (checked against its stored revision),
     copy=IDS adds the file's project as a new project under the next free ID; IDS is ID,ID,... or all.
     Run it without PREVIEW_SHA256 to see the preview, which saves nothing and prints one preview_sha256; run the same command
     again with that code added at the end to save.
     Example: lan import-file https://sam.example plan.xer context.json encoding=windows1252
              lan import-file https://sam.example plan.xer context.json encoding=windows1252 PREVIEW_SHA256)
  lan import-source SERVER_ORIGIN REQUEST.json [PREVIEW_SHA256]
    (the same import from a request you write yourself: run it without PREVIEW_SHA256 to see the preview, which prints one
     preview_sha256; run it again with that code to save. Administrator only. REQUEST.json holds the file bytes as a list of
     numbers and the four import choices, for example
     {\"source\":{\"format\":\"xer\",\"bytes\":[69,82,77],\"encoding\":\"windows1252\",\"policy\":\"keep_existing\"},
      \"context\":{\"automatic_scheduling\":false,\"level_during_scheduling\":false,\"recalculate_assignment_costs\":false,
      \"admin_use_assigned_calendar_conversions\":true},\"expected_revisions\":{\"PRJ\":3},\"new_copies\":[\"OTHER\"]}
     (for a SAM XML file the source is {\"format\":\"xml\",\"bytes\":[...]}; expected_revisions replaces stored projects,
     new_copies adds copies, both optional. Prefer import-file, which builds this for you)
  lan conversion-inventory SERVER_ORIGIN
  lan export-xer SERVER_ORIGIN PROJECT_ID source|names|activity-ids NEW_XER
  lan export-xer SERVER_ORIGIN PROJECT_ID schedule NEW_XER EXPORT_DATE CURRENCY calculated|inputs [APPROVAL_SHA256]
  lan export-xml SERVER_ORIGIN PROJECT_ID[,PROJECT_ID...] NEW_XML
  lan export-msp SERVER_ORIGIN PROJECT_ID NEW_FILE(.mpp or .xml)
  lan export-mpx SERVER_ORIGIN PROJECT_ID NEW_MPX [--resources-only]
  lan export-sdef SERVER_ORIGIN PROJECT_ID NEW_SDEF
  lan export-xlsx SERVER_ORIGIN PROJECT_ID EXPORT_DATE CURRENCY NEW_XLSX
  lan preview-global-security ORIGIN CHANGE.json
  lan apply-global-security ORIGIN CHANGE.json APPROVED_SHA256
  lan exchange-templates ORIGIN
  lan preview-exchange-template ORIGIN REQUEST.json
  lan commit-exchange-template ORIGIN REQUEST.json APPROVED_SHA256
  lan export-ipmdar-spd SERVER_ORIGIN PROJECT_ID days|hours NEW_ZIP [METADATA.json]
  lan export-ipmdar-cpd SERVER_ORIGIN PROJECT_ID NEW_ZIP [METADATA.json]
  lan export-uncefact SERVER_ORIGIN PROJECT_ID NEW_XML [TEMPLATE.json]
  lan eps-namespaces SERVER_ORIGIN
  lan eps SERVER_ORIGIN SOURCE_NAMESPACE
  lan preview-eps SERVER_ORIGIN SOURCE_NAMESPACE REQUEST.json
  lan commit-eps SERVER_ORIGIN SOURCE_NAMESPACE REQUEST.json PREVIEW_SHA256
  lan eps-order-request SERVER_ORIGIN SOURCE_NAMESPACE NEW_REQUEST.json move NODE_ID up|down
  lan eps-order-request SERVER_ORIGIN SOURCE_NAMESPACE NEW_REQUEST.json copy NODE_ID [PARENT_ID]
    (writes the request for a one-place move or a branch copy; review and save it with preview-eps and commit-eps)
  lan open SERVER_ORIGIN PROJECT_ID
  lan project-checker ORIGIN REQUEST.json [NEW_REPORT.html]\n  lan check-schedule ORIGIN ID [SETTINGS.json]\n  lan save-status SERVER_ORIGIN PROJECT_ID REVISION_BEFORE_THE_SAVE [APPROVED_STATE]
  lan convert-calendar SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan preview-network SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-network SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan calendar-used-by SERVER_ORIGIN PROJECT_ID CALENDAR_ID
  lan company-calendar-used-by SERVER_ORIGIN NAMESPACE CALENDAR_ID
  lan preview-company-calendar SERVER_ORIGIN REQUEST.json
  lan commit-company-calendar SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
  lan preview-conversion SERVER_ORIGIN REQUEST.json
  lan commit-conversion SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
  lan preview-calendars SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-calendars SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan preview-wbs SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-wbs SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan preview-baselines ORIGIN ID REQUEST.json
  lan commit-baselines ORIGIN ID REQUEST.json PREVIEW_SHA256
  lan preview-baseline-conversion ORIGIN ID REQUEST.json
  lan commit-baseline-conversion ORIGIN ID REQUEST.json PREVIEW_SHA256
  lan capture-baseline SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION NAME [--approve CODE]
  lan assign-baseline SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION SLOT BASELINE_ID_OR_current [--approve CODE]
  lan restore-baseline SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION BASELINE_ID NEW_PROJECT_ID [--approve CODE]
  lan udf-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-udfs SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-udfs SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan codes-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-codes SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-codes SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan preview-activity-codes SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-activity-codes SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan preview-activity-udfs SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-activity-udfs SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan global-change-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-global-change SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-global-change SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan summary-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan reflection-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-reflection SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-reflection SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan preview-summary SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-summary SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan thresholds-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-thresholds SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-thresholds SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan controls-report SERVER_ORIGIN PROJECT_ID SLOT [NEW_JSON]
  lan risks-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-risks SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-risks SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan preview-controls SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-controls SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan finance-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-finance SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-finance SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan costs-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-costs SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-costs SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan resources-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-resources SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-resources SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan activity-details SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan edit-schedule SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION ACTIVITY_ID HOURS
  lan float-path-context SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan float-path-report SERVER_ORIGIN PROJECT_ID REQUEST.json [NEW_JSON]
  lan longest-path-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan circular-relationships SERVER_ORIGIN PROJECT_ID
  lan driving-path SERVER_ORIGIN PROJECT_ID ACTIVITY [NEAR_HOURS]
  lan trace-logic SERVER_ORIGIN PROJECT_ID ACTIVITY [PREDECESSOR_LEVELS SUCCESSOR_LEVELS] [--text]
  lan schedule-comparison SERVER_ORIGIN REQUEST.json NEW_REPORT
  lan portfolios SERVER_ORIGIN [NEW_JSON]
  lan apply-portfolios SERVER_ORIGIN CHANGE.json
  lan share SERVER_ORIGIN PROJECT_ID [add WHO ROLE | role ACCOUNT ROLE | remove ACCOUNT | link ROLE|off | costs show|hide | editors-share on|off]
  lan obs SERVER_ORIGIN [NEW_JSON]
  lan apply-obs SERVER_ORIGIN CHANGE.json
  lan global-security SERVER_ORIGIN [NEW_JSON]
  lan apply-global-security SERVER_ORIGIN CHANGE.json
  lan external-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan criticality-report SERVER_ORIGIN PROJECT_ID [NEW_JSON]
  lan preview-schedule SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION [DATA_DATE] [--options SETTINGS.json]  (DATA_DATE is YYYY-MM-DD HH:MM)
  lan commit-schedule SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION PREVIEW_SHA256 [DATA_DATE] [--options SETTINGS.json]  (DATA_DATE is YYYY-MM-DD HH:MM)
  lan schedule-group SERVER_ORIGIN REQUEST.json
  lan open-group SERVER_ORIGIN PROJECT_ID PROJECT_ID ...
  lan group-leveling-options SERVER_ORIGIN REQUEST.json
  lan prepare-group-leveling SERVER_ORIGIN REQUEST.json NEW_REVIEW.json
  lan accept-group-leveling SERVER_ORIGIN REVIEW.json
  lan layouts SERVER_ORIGIN PROJECT_ID
  lan save-own-layout SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan reports SERVER_ORIGIN PROJECT_ID
  lan save-report SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan preview-report SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-report SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan run-report SERVER_ORIGIN PROJECT_ID REPORT_NAME
  lan preview-layout SERVER_ORIGIN PROJECT_ID REQUEST.json
  lan commit-layout SERVER_ORIGIN PROJECT_ID REQUEST.json PREVIEW_SHA256
  lan jobs SERVER_ORIGIN
  lan preview-job SERVER_ORIGIN REQUEST.json
  lan commit-job SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
  lan run-job SERVER_ORIGIN JOB_ID
  lan job-runs SERVER_ORIGIN [JOB_ID]
  lan job-run SERVER_ORIGIN RUN_ID
  lan cancel-job-run SERVER_ORIGIN RUN_ID
  lan retry-job-run SERVER_ORIGIN RUN_ID
  lan accounts SERVER_ORIGIN
  lan sign-in SERVER_ORIGIN USERNAME [--password-stdin | --password-file FILE]
  lan sign-out SERVER_ORIGIN
  lan preview-account-password SERVER_ORIGIN REQUEST.json [--password-stdin | --password-file FILE]
  lan commit-account-password SERVER_ORIGIN REVIEW.json
  lan preview-password-change SERVER_ORIGIN [--password-stdin | --password-file FILE]
  lan commit-password-change SERVER_ORIGIN REVIEW.json
  lan preview-account SERVER_ORIGIN REQUEST.json
  lan commit-account SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
  lan account-audit SERVER_ORIGIN [ACCOUNT_ID]
  lan consent SERVER_ORIGIN
  lan acknowledge-consent SERVER_ORIGIN VERSION
  lan personal-info SERVER_ORIGIN
  lan admin-consent SERVER_ORIGIN
  lan preview-consent SERVER_ORIGIN REQUEST.json
  lan commit-consent SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
  lan preview-ldif SERVER_ORIGIN REQUEST.json
  lan commit-ldif SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
  lan profiles SERVER_ORIGIN
  lan preview-profile SERVER_ORIGIN REQUEST.json
  lan commit-profile SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
Password commands ask at an interactive console. For a script, add --password-stdin (one line per prompt on standard input) or
--password-file FILE (one line per prompt; a Confirm prompt repeats the line before it); the password is never on the command line.
A profile is granted on a project with preview-account and commit-account (action grant or change-role, field profile).
Use a saved SAM password session on Windows or set SAM_LAN_TOKEN. Set SAM_LAN_CA to a trusted PEM certificate
for a private CA. LAN servers require HTTPS. HTTP is available on loopback for tests.
Open returns the saved project view when this account has access to the project alone.";

/// LAN dispatch parses strict requests and stages shared reports in this one large match.
/// Like workspace dispatch, it runs on the explicit command stack, because an unoptimized
/// build can exceed the 1 MiB Windows main-thread stack here.
pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    check_approval_word(args)?;
    sam_commands::on_command_stack(|| run_inner(args)).map_err(|message| lan_words(args, message))
}

/// Round 6: an error that names the wrong command or no thing at all is said in lan's own words, for every lan command at once.
/// An unknown project is named; a hint for `workspace baselines DB ID` is the one for `lan baselines`; an activity a request
/// names that the project does not hold is named.
pub(super) fn lan_words(args: &[&str], message: String) -> String {
    let (origin, id) = match args {
        [_, origin, id, ..] => (*origin, *id),
        _ => return message,
    };
    let mut message = message;
    if message.contains("The project does not exist or is inaccessible.") {
        message = message.replace(
            "The project does not exist or is inaccessible.",
            &format!("The project {id} does not exist on this server, or this account may not open it. `lan projects {origin}` lists the projects this account can open."),
);
    }
    let hint = format!("`lan baselines {origin} {id}` lists them.");
    message = message
.replace("`workspace baselines DB ID` lists them.", &hint)
.replace("workspace baselines DB PROJECT_ID lists them.", &hint);
    if message.contains("unknown endpoint") && matches!(args, [cmd, _, _, _, ..] if matches!(*cmd, "preview-network" | "commit-network")) {
        if let Some(names) = unknown_activities(origin, id, args[3]) && !names.is_empty() {
            // The server's sentence ends "Nothing was saved."; say that once, at the end.
            let said = message.trim_end().trim_end_matches("Nothing was saved.").trim_end().trim_end_matches('.').to_owned();
            message = format!("{said}. Project {id} has no activity {}. Check the Activity ID, then Preview again. Nothing was saved.", names.join(", "));
        }
    }
    message
}

/// The activity IDs a network request names as predecessor or successor that the project does not hold.
fn unknown_activities(origin: &str, id: &str, file: &str) -> Option<Vec<String>> {
    fn walk(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, inner) in map {
                    if matches!(key.as_str(), "predecessor" | "successor") {
                        if let Some(name) = inner.as_str() {
                            out.push(name.to_owned());
                        }
                    }
                    walk(inner, out);
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|item| walk(item, out)),
            _ => {}
        }
    }
    let request: serde_json::Value = read_request(file).ok()?;
    let opened = Client::from_env(origin).ok()?.open(id).ok()?;
    let held: std::collections::BTreeSet<&str> = opened.project.state.document.input.activities.iter().map(|a| a.id.as_str()).collect();
    let mut named = Vec::new();
    walk(&request, &mut named);
    let mut missing: Vec<String> = named.into_iter().filter(|name| !held.contains(name.as_str())).collect();
    missing.sort();
    missing.dedup();
    Some(missing)
}

/// A `commit-...` command whose approval word is not shaped like a code SAM prints (64 lowercase letters a-f and digits) is
/// word such as `yes` or `go` reached the server and came back as "409 preview_mismatch... Refresh, review"). A command
/// that carries a code-shaped word anywhere is left to its own parsing, so options after the code still work. The two
/// password commits take only a file, no code.
fn check_approval_word(args: &[&str]) -> Result<(), String> {
    let [command, rest @ ..] = args else { return Ok(()) };
    if !command.starts_with("commit-")
        || matches!(*command, "commit-account-password" | "commit-password-change" | "commit-wbs-xlsx")
        || rest.len() < 2
        || rest.iter().any(|word| super::direct_review::is_code(word))
    {
        return Ok(());
    }
    let word = match (*command, rest) {
        ("commit-schedule" | "commit-xlsx", [_, _, _, word, ..]) => word,
        (_, [.., word]) => word,
        _ => return Ok(()),
    };
    super::direct_review::check_shape(word)
}

#[inline(never)]
fn run_inner(args: &[&str]) -> Result<u8, String> {
    if let Some(result) = super::lan_passwords::run(args) { return result; }
    if let Some(result) = super::lan_import_file::run(args) { return result; }
    if let Some(result) = super::bring::run(args) { return result; }
    if let Some(result) = super::sharing::lan(args) { return result; }
    if let ["project-checker", origin, request, output @ ..] = args && output.len() <= 1 {
        let request = sam_compare::read_json(std::path::Path::new(request))?;
        let report = Client::from_env(origin)?.project_checker(&request).map_err(|error| error.to_string())?;
        return super::checker_output(&report, output.first().copied());
    }
    if let ["check-schedule", origin, id, settings @ ..] = args && settings.len() <= 1 {
        let settings = super::check_schedule_settings(settings.first().copied())?;
        let report = Client::from_env(origin)?.check_schedule(id, &settings).map_err(|error| error.to_string())?;
        super::print_json(&report)?;
        return Ok(0);
    }
    if let Some(result) = super::resource_performance::lan(args) {
        return result;
    }
    if let Some(result) = super::risks::lan(args) {
        return result;
    }
    if let Some(result) = super::wired::lan(args) {
        return result;
    }
    if let Some(result) = super::wired_reads::lan(args) {
        return result;
    }
    if let ["import-source", origin, path, approved @ ..] = args && approved.len() <= 1 {
        let request = sam_compare::read_json(std::path::Path::new(path)).map_err(sam_domain::file_messages::nothing_saved)?;
        let client = Client::from_env(origin).map_err(sam_domain::file_messages::nothing_saved)?;
        let result = match approved {
            [sha] => client.commit_compat_import(request, sha),
            _ => client.preview_compat_import(&request),
        }.map_err(|e| e.to_string())?;
        super::print_json(&result)?;
        return Ok(0);
    }
    if let ["save-status", origin, id, before, approved @ ..] = args && approved.len() <= 1 {
        let before: i64 = before.parse().map_err(|_| "REVISION_BEFORE_THE_SAVE must be a whole number.".to_string())?;
        let approved = approved.first().map(|given| sam_storage::approved_state_digest(given)).transpose()?;
        println!("{}", Client::from_env(origin)?.save_status(id, before, approved.as_deref()).map_err(|e| e.to_string())?);
        return Ok(0);
    }
    if let [op @ ("float-path-context" | "float-path-report"),origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let (value,output)=if *op=="float-path-context" {
            let output=match tail {[]=>None,[output]=>Some(*output),_=>return Err("Use lan float-path-context ORIGIN ID [NEW_JSON]".into())};
            (serde_json::to_value(sam_commands::multiple_float_paths::context(&session)?).map_err(|e|e.to_string())?,output)
        } else {
            let (request,output)=match tail {[file]=>(*file,None),[file,output]=>(*file,Some(*output)),_=>return Err("Use lan float-path-report ORIGIN ID REQUEST.json [NEW_JSON]".into())};
            let request=sam_compare::read_json(std::path::Path::new(request))?;
            (serde_json::to_value(sam_commands::multiple_float_paths::report(&session,&request)?).map_err(|e|e.to_string())?,output)
        };
        if let Some(output)=output {super::write_new(std::path::Path::new(output),&serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?)?;} else {super::print_json(&value)?;}
        return Ok(0);
    }
    if let ["external-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let report=sam_commands::external_report::external_report(&session,None)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan external-report ORIGIN ID [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["exchange-templates", origin] = args {
        super::print_json(&Client::from_env(origin)?.exchange_templates().map_err(|e| e.to_string())?)?;
        return Ok(0);
    }
    if let [action @ ("preview-exchange-template" | "commit-exchange-template"), origin, file, tail @ ..] = args {
        let request = sam_compare::read_json(std::path::Path::new(file))?;
        let client = Client::from_env(origin)?;
        let preview = match (*action, tail) {
            ("preview-exchange-template", []) => client.preview_exchange_template(&request),
            ("commit-exchange-template", [hash]) => client.commit_exchange_template(&sam_commands::lan::PreviewCommit {
                request, preview_sha256: (*hash).into(),
            }),
            _ => return Err("Use lan preview-exchange-template ORIGIN REQUEST or lan commit-exchange-template ORIGIN REQUEST APPROVED_SHA256".into()),
        }.map_err(|e| e.to_string())?;
        super::print_json(&preview)?;
        return Ok(0);
    }
    if let ["global-security",origin,tail @ ..]=args {
        let g=Client::from_env(origin)?.global_security().map_err(|e|e.to_string())?;
        let value=serde_json::json!({"settings":g.settings,"accounts":g.accounts,"project_profiles":g.project_profiles});
        match tail {[]=>super::print_json(&value)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?)?,_=>return Err("Use lan global-security ORIGIN [NEW_JSON]".into())};
        return Ok(0);
    }
    if let [action @ ("preview-global-security" | "apply-global-security"), origin, file, tail @ ..] = args {
        let request = sam_compare::read_json(std::path::Path::new(file))?;
        let client = Client::from_env(origin)?;
        match (*action, tail) {
            ("preview-global-security", []) => super::print_json(&client.preview_global_security(&request).map_err(|e| e.to_string())?)?,
            ("apply-global-security", [sha]) => {
                let saved = client.commit_global_security(&sam_commands::lan::PreviewCommit {
                    request, preview_sha256: (*sha).into(),
                }).map_err(|e| e.to_string())?;
                super::print_json(&saved)?;
            }
            _ => return Err("Use lan preview-global-security ORIGIN CHANGE or lan apply-global-security ORIGIN CHANGE APPROVED_SHA256".into()),
        }
        return Ok(0);
    }
    if let ["obs",origin,tail @ ..]=args {
        let obs=Client::from_env(origin)?.obs().map_err(|e|e.to_string())?;
        match tail {[]=>super::print_json(&obs)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&obs).map_err(|e|e.to_string())?)?,_=>return Err("Use lan obs ORIGIN [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["apply-obs",origin,change]=args {
        let change:sam_domain::obs::Change=sam_compare::read_json(std::path::Path::new(change))?;
        let obs=Client::from_env(origin)?.commit_obs(&change).map_err(|e|e.to_string())?;
        super::print_json(&serde_json::json!({"revision":obs.revision,"elements":obs.nodes.len()}))?;
        return Ok(0);
    }
    if let ["portfolios",origin,tail @ ..]=args {
        let listing=Client::from_env(origin)?.portfolios().map_err(|e|e.to_string())?;
        match tail {[]=>super::print_json(&listing)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&listing).map_err(|e|e.to_string())?)?,_=>return Err("Use lan portfolios ORIGIN [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["apply-portfolios",origin,change]=args {
        let change:sam_domain::portfolios::Change=sam_compare::read_json(std::path::Path::new(change))?;
        let listing=Client::from_env(origin)?.commit_portfolios(&change).map_err(|e|e.to_string())?;
        super::print_json(&listing)?;
        return Ok(0);
    }
    if let ["schedule-comparison",origin,request,output]=args {
        // Read-only: each project is opened through the server, which refuses a caller without access to it.
        let request:sam_commands::schedule_comparison::Request=sam_compare::read_json(std::path::Path::new(request))?;
        let client=Client::from_env(origin)?;
        let open=|id:&str|->Result<sam_commands::Session,String>{let p=client.open(id).map_err(|e|e.to_string())?.project;sam_commands::Session::from_persisted_state(p.state,p.revision).map_err(|e|e.to_string())};
        let original=open(request.original.project_id())?;
        let revised=open(request.revised.project_id())?;
        let (report,bytes)=sam_commands::schedule_comparison::run(&original,&revised,&request)?;
        super::write_new(std::path::Path::new(output),&bytes)?;
        super::print_json(&serde_json::json!({"summary":report.summary,"project_changes":report.project_changes.len(),"not_compared":report.not_compared}))?;
        return Ok(0);
    }
    // Read-only: the server's open checks the caller's access; nothing is written.
    if let ["circular-relationships",origin,id]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        super::print_json(&sam_commands::circular::find(&opened.state))?;
        return Ok(0);
    }
    if let ["driving-path",origin,id,tail @ ..]=args {
        let request=super::workspace::driving_args(tail)?;
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        super::print_json(&sam_commands::driving_path::trace(&opened.state,&request)?)?;
        return Ok(0);
    }
    if let ["trace-logic",origin,id,tail @ ..]=args {
        // Read-only: the server's open checks the caller's access (a Viewer may trace); nothing is written.
        let (activity,options,text)=super::workspace::trace_args(tail)?;
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let report=sam_commands::trace_logic::trace(session.state(),activity,&options)?;
        if text {print!("{}",sam_commands::trace_logic::text(&report));} else {super::print_json(&report)?;}
        return Ok(0);
    }
    if let ["longest-path-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let report=sam_commands::criticality::longest_path_report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan longest-path-report ORIGIN ID [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["criticality-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let report=sam_commands::criticality::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan criticality-report ORIGIN ID [NEW_JSON]".into())};
        return Ok(0);
    }

    if let [op @ ("preview-baselines"|"commit-baselines"),origin,id,file,tail @ ..]=args {
        let r=sam_compare::read_json(std::path::Path::new(file))?;let client=Client::from_env(origin)?;
        match (*op,tail){("preview-baselines",[])=>super::print_json(&client.preview_baselines(id,&r).map_err(|e|e.to_string())?)?,("commit-baselines",[sha])=>super::print_json(&client.commit_baselines(id,&PreviewCommit{request:r,preview_sha256:(*sha).into()}).map_err(|e|e.to_string())?)?,_=>return Err("Use preview-baselines ORIGIN ID REQUEST or commit-baselines ORIGIN ID REQUEST SHA256".into())};return Ok(0);
    }
    if let [op @ ("preview-baseline-conversion" | "commit-baseline-conversion"), origin, id, file, tail @ ..] = args {
        let request = sam_compare::read_json(std::path::Path::new(file))?;
        let client = Client::from_env(origin)?;
        match (*op, tail) {
            ("preview-baseline-conversion", []) => super::print_json(&client.preview_baseline_conversion(id, &request).map_err(|e| e.to_string())?)?,
            ("commit-baseline-conversion", [hash]) => super::print_json(&client.commit_baseline_conversion(
                id, &PreviewCommit { request, preview_sha256: (*hash).into() },
).map_err(|e| e.to_string())?)?,
            _ => return Err("Use preview-baseline-conversion ORIGIN ID REQUEST or commit-baseline-conversion ORIGIN ID REQUEST SHA256".into()),
        }
        return Ok(0);
    }
    if let ["finance-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::finance_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan finance-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["udf-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::subject_udf::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan udf-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["codes-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::structure_codes::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan codes-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["reflection-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::reflections::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan reflection-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["summary-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::summaries::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan summary-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["thresholds-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::thresholds::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan thresholds-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["global-change-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::global_change::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan global-change-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["controls-report",origin,id,slot,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::controls_network::report(&session,sam_domain::strict_json::parse(&serde_json::to_vec(slot).map_err(|e|e.to_string())?)?)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan controls-report ORIGIN ID SLOT [NEW_JSON]".into())};return Ok(0);
    }
    if let ["costs-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::cost_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan costs-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["distribution-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let report=sam_commands::resource_distribution::report(session.document())?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use distribution-report with database/origin, project and optional new JSON path".into())};return Ok(0);
    }
    if let ["usage-grid",origin,id,tail @ ..]=args {
        let (request,output)=super::usage_grid::parse(tail)?;
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let report=sam_commands::usage_grid::report(session.document(),&request)?;
        match output {None=>super::print_json(&report)?,Some(output)=>super::write_new(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?}
        return Ok(0);
    }
    if let ["availability-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;
        let report=sam_commands::resource_usage(session.document())?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use availability-report with database/origin, project and optional new JSON path".into())};return Ok(0);
    }
    if let ["resources-report",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?.project;
        let session=sam_commands::Session::from_persisted_state(opened.state,opened.revision)?;let report=sam_commands::resource_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use lan resources-report ORIGIN ID [NEW_JSON]".into())};return Ok(0);
    }

    if let ["activity-details",origin,id,tail @ ..]=args {
        let opened=Client::from_env(origin)?.open(id).map_err(|e|e.to_string())?;
        let report=sam_domain::activity_details::report(&opened.project.state.document)?;
        match tail {
            []=>super::print_json(&report)?,
            [output]=>super::write_report(std::path::Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,
            _=>return Err("Use lan activity-details ORIGIN ID [NEW_JSON]".into()),
        }
        return Ok(0);
    }

    match args {
        ["layouts", origin, id] => {
            super::print_json(&Client::from_env(origin)?.shared_layouts(id).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["reports", origin, id] => {
            super::print_json(&Client::from_env(origin)?.shared_reports(id).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["save-report", origin, id, file] => {
            let request: sam_commands::shared_reports::Request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.save_shared_report(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-report", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_shared_report(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-report", origin, id, file, hash] => {
            let request = read_request(file)?;
            let approval = PreviewCommit { request, preview_sha256: (*hash).into() };
            super::print_json(&Client::from_env(origin)?.commit_shared_report(id, &approval).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["run-report", origin, id, name] => {
            super::print_json(&Client::from_env(origin)?.run_shared_report(id, name).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["save-own-layout", origin, id, file] => {
            let request: sam_commands::shared_layouts::Request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.save_own_layout(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-layout", origin, id, file] => {
            let request: sam_commands::shared_layouts::Request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_shared_layout(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-layout", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request::<sam_commands::shared_layouts::Request>(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_shared_layout(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["convert-calendar", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.calendar_conversion(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-wbs", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_wbs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-wbs", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_wbs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["calendar-used-by", origin, project, id] => {
            super::print_json(&Client::from_env(origin)?.calendar_used_by(project, id).map_err(|e| e.to_string())?)?;
        }
        ["company-calendar-used-by", origin, namespace, id] => {
            super::print_json(&Client::from_env(origin)?.company_calendar_used_by(namespace, id).map_err(|e| e.to_string())?)?;
        }
        ["preview-company-calendar", origin, file] => {
            let request: serde_json::Value = read_request(file)?;
            let result: serde_json::Value = Client::from_env(origin)?.preview_company_calendar(&request).map_err(|e| e.to_string())?;
            super::print_json(&result)?;
        }
        ["commit-company-calendar", origin, file, approval] => {
            let request: serde_json::Value = read_request(file)?;
            let result: serde_json::Value = Client::from_env(origin)?.commit_company_calendar(&request, approval).map_err(|e| e.to_string())?;
            super::print_json(&result)?;
        }
        ["preview-calendars", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_calendars(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-calendars", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_calendars(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-network", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_activity_network(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-network", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_activity_network(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-conversion", origin, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_conversion(&request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["conversion-inventory", origin] => {
            let client = Client::from_env(origin)?;
            let catalog = client.project_catalog().map_err(|e| e.to_string())?;
            let rows: Vec<_> = catalog.projects.into_iter().map(|row| {
                match client.open(&row.id) {
                    Ok(opened) => serde_json::json!({
                        "id": row.id, "name": row.name, "revision": opened.project.revision,
                        "status": sam_commands::compat_conversion::status(&opened.project.state.document),
                    }),
                    Err(error) => serde_json::json!({
                        "id": row.id, "name": row.name, "revision": row.revision, "unavailable": error.to_string(),
                    }),
                }
            }).collect();
            super::print_json(&rows)?;
            return Ok(0);
        }
        ["commit-conversion", origin, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_conversion(&request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-finance", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_finance(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-finance", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_finance(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-udfs", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_udfs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-udfs", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_udfs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-codes", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_codes(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-codes", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_codes(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-activity-codes", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_activity_codes(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-activity-codes", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_activity_codes(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-activity-udfs", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_activity_udfs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-activity-udfs", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_activity_udfs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-reflection", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_reflection(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-reflection", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_reflection(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-summary", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_summary(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-summary", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_summary(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-thresholds", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_thresholds(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-thresholds", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_thresholds(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-global-change", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_global_change(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-global-change", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_global_change(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-controls", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_controls(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-controls", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_controls(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-costs", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_costs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-costs", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_costs(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-resources", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_resources(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-resources", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_resources(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-availability", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_availability(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-availability", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_availability(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-distribution", origin, id, file] => {
            let request = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_distribution(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-distribution", origin, id, file, identity] => {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_distribution(id, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["preview-schedule", origin, id, revision, arguments @ ..] => {
            let (data_date, options) = schedule_arguments(arguments)?;
            let request = ScheduleRequest {
                expected_revision: revision.parse().map_err(|_| "Enter the saved project revision.")?,
                edit: None,
                data_date,
                options,
            };
            let client = Client::from_env(origin)?;
            let preview = client.preview_schedule(id, &request).map_err(|error| error.to_string())?;
            // A Preview that would change nothing says so, as the workspace's does.
            let unchanged = client.open(id).ok().is_some_and(|held| {
                serde_json::to_value(&held.project.state).ok().is_some_and(|now| serde_json::to_value(&preview.project.state).ok() == Some(now))
            });
            let mut shown = serde_json::to_value(&preview).map_err(|error| error.to_string())?;
            if unchanged {
                shown["note"] = serde_json::json!("Nothing changes: the project is already scheduled as it stands, so saving this adds no revision.");
            }
            super::print_json(&shown)?;
            return Ok(0);
        }
        ["commit-schedule", origin, id, revision, identity, arguments @ ..] => {
            let (data_date, options) = schedule_arguments(arguments)?;
            let request = PreviewCommit {
                request: ScheduleRequest {
                    expected_revision: revision.parse().map_err(|_| "Enter the saved project revision.")?,
                    edit: None,
                    data_date,
                    options,
                },
                preview_sha256: (*identity).into(),
            };
            let before = request.request.expected_revision;
            let saved = Client::from_env(origin)?.commit_schedule(id, &request).map_err(|error| error.to_string())?;
            if saved.revision == before {
                println!("Nothing changed: the project was already scheduled as it stands, so no revision was saved. It stays at revision {before}.");
                return Ok(0);
            }
            super::print_json(&saved)?;
            return Ok(0);
        }
        ["capture-baseline", origin, id, revision, name, approval @ ..] if approval.len() <= 1 => {
            let lines = vec![format!("Capture a baseline named {name:?}: a frozen copy of project {id} as saved at revision {revision}. The project stays editable and the baseline never changes.")];
            return edit_baseline(origin, id, revision, BaselineEdit::Capture { name: (*name).into() }, ("capture-baseline", lines, serde_json::json!([origin, id, revision, name])), approval);
        }
        ["assign-baseline", origin, id, revision, slot, baseline, approval @ ..] if approval.len() <= 1 => {
            let slot_word = *slot;
            let slot = serde_json::from_value(serde_json::Value::String((*slot).into()))
.map_err(|_| "Baseline slot must be project, primary, secondary or tertiary.")?;
            let baseline_id = (*baseline != "current").then(|| (*baseline).to_owned());
            let lines = vec![if baseline_id.is_some() {
                format!("Assign baseline {baseline} to the {slot_word} slot of project {id} (saved at revision {revision}).")
            } else {
                format!("Clear the {slot_word} baseline slot of project {id} (saved at revision {revision}).")
            }];
            return edit_baseline(origin, id, revision, BaselineEdit::Assign { slot, baseline_id }, ("assign-baseline", lines, serde_json::json!([origin, id, revision, slot_word, baseline])), approval);
        }
        ["restore-baseline", origin, id, revision, baseline, destination, approval @ ..] if approval.len() <= 1 => {
            let request = BaselineRestoreRequest {
                expected_revision: revision.parse().map_err(|_| "Enter the saved project revision.")?,
                baseline_id: (*baseline).into(),
                destination_id: (*destination).into(),
            };
            let lines = vec![format!("Restore baseline {baseline} of project {id} (saved at revision {revision}) as a new project {destination}. The baseline moves out of the project {id} into the new project: the project {id} no longer holds it and is saved as a new revision (the earlier revisions keep it). The new project starts as the schedule the baseline captured.")];
            if let Some(word) = approval.first() {
                super::direct_review::check_shape(word)?;
            }
            let client = Client::from_env(origin)?;
            client.preview_baseline_restore(id, &request).map_err(|error| error.to_string())?;
            if !super::direct_review::confirmed("restore-baseline", &lines, &serde_json::json!([origin, id, revision, baseline, destination]), approval.first().copied())? {
                return Ok(0);
            }
            let receipt = client.restore_baseline(id, &request).map_err(|error| error.to_string())?;
            super::print_json(&receipt)?;
            return Ok(0);
        }
        ["open-group", origin, projects @ ..] => {
            let projects = projects.iter().map(|id| (*id).into()).collect();
            let saved = Client::from_env(origin)?.open_group(projects).map_err(|e| e.to_string())?;
            super::print_json(&saved)?;
            return Ok(0);
        }
        ["group-leveling-options", origin, file] => {
            let request = read_request(file)?;
            let saved = Client::from_env(origin)?.save_group_leveling_options(&request).map_err(|e| e.to_string())?;
            super::print_json(&saved)?;
            return Ok(0);
        }
        ["prepare-group-leveling", origin, file, output] => {
            let request = read_request(file)?;
            let review = Client::from_env(origin)?.preview_group_leveling(&request).map_err(|e| e.to_string())?;
            let bytes = serde_json::to_vec_pretty(&review).map_err(|e| e.to_string())?;
            super::write_new(std::path::Path::new(output), &bytes)?;
            return Ok(0);
        }
        ["accept-group-leveling", origin, file] => {
            let review: sam_commands::lan::GroupLevelingReview = read_request(file)?;
            let saved = Client::from_env(origin)?.accept_group_leveling(&review.confirmation()?).map_err(|e| e.to_string())?;
            super::print_json(&saved)?;
            return Ok(0);
        }
        ["eps-namespaces", origin] => {
            super::print_json(&Client::from_env(origin)?.eps_namespaces().map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["eps", origin, namespace] => {
            super::print_json(&Client::from_env(origin)?.managed_eps(namespace).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["eps-order-request", origin, namespace, output, rest @ ..] => {
            let managed = Client::from_env(origin)?.managed_eps(namespace).map_err(|e| e.to_string())?;
            super::eps_order::lan_request(&managed.directory, output, rest)?;
            return Ok(0);
        }
        ["preview-eps", origin, namespace, file] => {
            let request: sam_commands::lan::EpsRequest = read_request(file)?;
            super::print_json(&Client::from_env(origin)?.preview_eps(namespace, &request).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        ["commit-eps", origin, namespace, file, preview_sha256] => {
            let request: sam_commands::lan::EpsRequest = read_request(file)?;
            let approval = sam_commands::lan::PreviewCommit { request, preview_sha256: (*preview_sha256).into() };
            super::print_json(&Client::from_env(origin)?.commit_eps(namespace, &approval).map_err(|e| e.to_string())?)?;
            return Ok(0);
        }
        _ => {}
    }
    if let ["export-xml", tail @ ..] = args {
        super::exchange_shared::run_xml(tail)?;
        return Ok(0);
    }
    if let ["export-msp", tail @ ..] = args {
        super::msp_exchange::run_lan(tail)?;
        return Ok(0);
    }
    if let ["export-mpx", tail @ ..] = args {
        super::msp_exchange::run_lan_mpx(tail)?;
        return Ok(0);
    }
    if let ["export-sdef", tail @ ..] = args {
        super::sdef_exchange::run_lan(tail)?;
        return Ok(0);
    }
    if let ["preview-xlsx", origin, file, context, extra @ ..] = args {
        let client = Client::from_env(origin)?;
        let request = super::xlsx_exchange::workbook_request(file, context, extra, Some(&client))
.map_err(sam_domain::file_messages::nothing_saved)?;
        super::print_json(&client.preview_compat_import(&request).map_err(|e| e.to_string())?)?;
        return Ok(0);
    }
    if let ["commit-xlsx", origin, file, context, hash, extra @ ..] = args {
        let client = Client::from_env(origin)?;
        let request = super::xlsx_exchange::workbook_request(file, context, extra, Some(&client))
.map_err(sam_domain::file_messages::nothing_saved)?;
        super::print_json(&client.commit_compat_import(request, hash).map_err(|e| e.to_string())?)?;
        return Ok(0);
    }
    if let ["export-xlsx", tail @ ..] = args {
        super::xlsx_exchange::run_lan(tail)?;
        return Ok(0);
    }
    if let ["export-ipmdar-spd", tail @ ..] = args {
        super::ipmdar::run_lan(tail)?;
        return Ok(0);
    }
    if let ["export-ipmdar-cpd", tail @ ..] = args {
        super::ipmdar::run_lan_cpd(tail)?;
        return Ok(0);
    }
    if let ["export-uncefact", tail @ ..] = args {
        super::uncefact::run_lan(tail)?;
        return Ok(0);
    }
    if let ["export-xer", tail @ ..] = args {
        super::exchange_shared::run(tail)?;
        return Ok(0);
    }
    if let Some(result) = admin_jobs(args) {
        return result;
    }
    if let Some(result) = admin_accounts(args) {
        return result;
    }
    if let Some(result) = identity(args) {
        return result;
    }
    if let Some(result) = admin_profiles(args) {
        return result;
    }
    if let ["projects", origin] = args {
        let catalog = Client::from_env(origin)?.project_catalog().map_err(|error| error.to_string())?;
        super::print_json(&catalog)?;
        return Ok(0);
    }
    if let ["schedule-group", origin, file] = args {
        let request = serde_json::from_slice(&sam_compare::read_json_bytes(std::path::Path::new(file))?)
.map_err(|error| format!("Read group schedule request: {error}"))?;
        let saved = Client::from_env(origin)?.schedule_group(&request)
.map_err(|error| error.to_string())?;
        super::print_json(&saved)?;
        return Ok(0);
    }
    let (origin, project_id, edit) = match args {
        [] | ["--help"] => {
            println!("{HELP}");
            return Ok(0);
        }
        ["open", origin, project_id] => (*origin, *project_id, None),
        [
            "edit-schedule",
            origin,
            project_id,
            revision,
            activity_id,
            hours,
        ] => {
            let request = EditScheduleRequest {
                expected_revision: revision
.parse()
.map_err(|_| "Enter the saved project revision.")?,
                activity_id: (*activity_id).into(),
                duration_hours: Hours::parse(hours)?,
            };
            (*origin, *project_id, Some(request))
        }
        _ => return Err(super::unknown_command("lan", args, HELP)),
    };
    let client = Client::from_env(origin)?;
    match edit {
        Some(edit) => super::print_json(&client.edit_and_schedule(project_id, &edit)
.map_err(|error| error.to_string())?)?,
        None => super::print_json(&client.open_visible(project_id)
.map_err(|error| error.to_string())?.read)?,
    }
    Ok(0)
}

/// help's "every command that saves to a project is two steps"). The first run asks the server to check the change (it
/// saves nothing), prints what would change and the approval code; the second run repeats the command with the code.
fn edit_baseline(
    origin: &str, id: &str, revision: &str, operation: BaselineEdit,
    review: (&str, Vec<String>, serde_json::Value), approval: &[&str],
) -> Result<u8, String> {
    let expected_revision = revision.parse().map_err(|_| "Enter the saved project revision.")?;
    let request = BaselineEditRequest { expected_revision, operation };
    let (kind, lines, binding) = review;
    if let Some(word) = approval.first() {
        super::direct_review::check_shape(word)?;
    }
    let client = Client::from_env(origin)?;
    client
.preview_baselines(id, &sam_commands::baseline_network::legacy(&request))
.map_err(|error| error.to_string())?;
    if !super::direct_review::confirmed(kind, &lines, &binding, approval.first().copied())? {
        return Ok(0);
    }
    let receipt = client
.edit_baselines(id, &request)
.map_err(|error| error.to_string())?;
    super::print_json(&receipt)?;
    Ok(0)
}

fn read_request<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, String> {
    sam_compare::read_json(std::path::Path::new(path))
}

fn schedule_arguments(arguments: &[&str]) -> Result<(Option<String>, Option<sam_domain::schedule::ScheduleSettings>), String> {
    let (date, options) = match arguments {
        [] => (None, None),
        ["--options", path] => (None, Some(*path)),
        [date] if *date != "--options" => (Some((*date).to_owned()), None),
        [date, "--options", path] => (Some((*date).to_owned()), Some(*path)),
        _ => return Err("Use [DATA_DATE] [--options SETTINGS.json]  (DATA_DATE is YYYY-MM-DD HH:MM) after the schedule revision or preview identity.".into()),
    };
    Ok((date, options.map(read_request).transpose()?))
}

/// SAM job services (administrators only; SAM's own feature, not Job Services). Returns None for other commands.
fn admin_jobs(args: &[&str]) -> Option<Result<u8, String>> {
    let run = |origin: &str, post: Option<(String, serde_json::Value)>, get: Option<String>| -> Result<u8, String> {
        let client = Client::from_env(origin)?;
        let value = match (post, get) {
            (Some((path, body)), _) => client.admin_post::<serde_json::Value>(&path, &body),
            (None, Some(path)) => client.admin_get::<serde_json::Value>(&path),
            _ => unreachable!(),
        }.map_err(|error| error.to_string())?;
        super::print_json(&value)?;
        Ok(0)
    };
    let number = |text: &str| text.parse::<i64>().map_err(|_| "RUN_ID must be a whole number.".to_string());
    Some(match args {
        ["jobs", origin] => run(origin, None, Some("/api/v1/admin/jobs".into())),
        ["preview-job", origin, file] => read_request::<serde_json::Value>(file)
.and_then(|request| run(origin, Some(("/api/v1/admin/jobs-preview".to_string(), request)), None)),
        ["commit-job", origin, file, sha] => read_request::<serde_json::Value>(file)
.and_then(|request| run(origin, Some(("/api/v1/admin/jobs".to_string(), serde_json::json!({"request": request, "preview_sha256": sha}))), None)),
        ["run-job", origin, id] => run(origin, Some((format!("/api/v1/admin/jobs/{id}/run"), serde_json::Value::Null)), None),
        ["job-runs", origin] => run(origin, None, Some("/api/v1/admin/job-runs".into())),
        ["job-runs", origin, job] => run(origin, None, Some(format!("/api/v1/admin/job-runs?job={job}"))),
        ["job-run", origin, id] => number(id).and_then(|id| run(origin, None, Some(format!("/api/v1/admin/job-runs/{id}")))),
        ["cancel-job-run", origin, id] => number(id).and_then(|id| run(origin, Some((format!("/api/v1/admin/job-runs/{id}/cancel"), serde_json::Value::Null)), None)),
        ["retry-job-run", origin, id] => number(id).and_then(|id| run(origin, Some((format!("/api/v1/admin/job-runs/{id}/retry"), serde_json::Value::Null)), None)),
        _ => return None,
    })
}

/// SAM account lifecycle (server administrators only; SAM's own feature, not Admin > Users). Returns None for
/// other commands. A Commit that creates an account or rotates a token prints the new token once.
fn admin_accounts(args: &[&str]) -> Option<Result<u8, String>> {
    let run = |origin: &str, post: Option<(&str, serde_json::Value)>| -> Result<u8, String> {
        let client = Client::from_env(origin)?;
        let value = match post {
            Some((path, body)) => client.admin_post::<serde_json::Value>(path, &body),
            None => client.admin_get::<serde_json::Value>("/api/v1/admin/accounts"),
        }.map_err(|error| error.to_string())?;
        super::print_json(&value)?;
        Ok(0)
    };
    Some(match args {
        ["accounts", origin] => run(origin, None),
        ["preview-account", origin, file] => read_request::<serde_json::Value>(file)
.and_then(|request| run(origin, Some(("/api/v1/admin/accounts-preview", request)))),
        ["commit-account", origin, file, sha] => read_request::<serde_json::Value>(file)
.and_then(|request| run(origin, Some(("/api/v1/admin/accounts", serde_json::json!({"request": request, "preview_sha256": sha}))))),
        _ => return None,
    })
}

/// SAM identity (ADM-IDENTITY): the account change log, the consent notice and its acknowledgements, the account's
/// own stored personal information, and LDIF provisioning. SAM's own features, not the standard Users dialog or LDAP.
/// Returns None for other commands. A Commit that creates accounts prints each new token once.
fn identity(args: &[&str]) -> Option<Result<u8, String>> {
    let get = |origin: &str, path: &str, admin: bool| -> Result<u8, String> {
        let client = Client::from_env(origin)?;
        let value = if admin { client.admin_get::<serde_json::Value>(path) } else { client.account_get::<serde_json::Value>(path) }
.map_err(|error| error.to_string())?;
        super::print_json(&value)?;
        Ok(0)
    };
    let post = |origin: &str, path: &str, body: serde_json::Value, admin: bool| -> Result<u8, String> {
        let client = Client::from_env(origin)?;
        let value = if admin { client.admin_post::<serde_json::Value>(path, &body) } else { client.account_post::<serde_json::Value>(path, &body) }
.map_err(|error| error.to_string())?;
        super::print_json(&value)?;
        Ok(0)
    };
    let commit_body = |file: &str, sha: &str| read_request::<serde_json::Value>(file).map(|request| serde_json::json!({"request": request, "preview_sha256": sha}));
    Some(match args {
        ["account-audit", origin] => get(origin, "/api/v1/admin/accounts-audit", true),
        ["account-audit", origin, account] if account.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'@')) => {
            get(origin, &format!("/api/v1/admin/accounts-audit?account={account}"), true)
        }
        ["consent", origin] => get(origin, "/api/v1/consent", false),
        ["personal-info", origin] => get(origin, "/api/v1/me/personal-info", false),
        ["acknowledge-consent", origin, version] => version.parse::<i64>().map_err(|_| "VERSION is the consent notice version number.".to_string())
.and_then(|version| post(origin, "/api/v1/consent/acknowledge", serde_json::json!({"version": version}), false)),
        ["admin-consent", origin] => get(origin, "/api/v1/admin/consent", true),
        ["preview-consent", origin, file] => read_request::<serde_json::Value>(file).and_then(|request| post(origin, "/api/v1/admin/consent-preview", request, true)),
        ["commit-consent", origin, file, sha] => commit_body(file, sha).and_then(|body| post(origin, "/api/v1/admin/consent", body, true)),
        ["preview-ldif", origin, file] => read_request::<serde_json::Value>(file).and_then(|request| post(origin, "/api/v1/admin/ldif-preview", request, true)),
        ["commit-ldif", origin, file, sha] => commit_body(file, sha).and_then(|body| post(origin, "/api/v1/admin/ldif", body, true)),
        _ => return None,
    })
}

/// SAM security profiles (server administrators only; SAM's own named privilege sets, not the standard security profiles).
/// Returns None for other commands.
fn admin_profiles(args: &[&str]) -> Option<Result<u8, String>> {
    let run = |origin: &str, post: Option<(&str, serde_json::Value)>| -> Result<u8, String> {
        let client = Client::from_env(origin)?;
        let value = match post {
            Some((path, body)) => client.admin_post::<serde_json::Value>(path, &body),
            None => client.admin_get::<serde_json::Value>("/api/v1/admin/profiles"),
        }.map_err(|error| error.to_string())?;
        super::print_json(&value)?;
        Ok(0)
    };
    Some(match args {
        ["profiles", origin] => run(origin, None),
        ["preview-profile", origin, file] => read_request::<serde_json::Value>(file)
.and_then(|request| run(origin, Some(("/api/v1/admin/profiles-preview", request)))),
        ["commit-profile", origin, file, sha] => read_request::<serde_json::Value>(file)
.and_then(|request| run(origin, Some(("/api/v1/admin/profiles", serde_json::json!({"request": request, "preview_sha256": sha}))))),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::check_approval_word;

    #[test]
    fn a_last_word_that_is_no_code_is_refused_in_plain_words() {
        let code = "a".repeat(64);
        for args in [
            vec!["commit-schedule", "http://x", "MGCC", "3", "yes"],
            vec!["commit-account", "http://x", "acc.json", "go"],
            vec!["commit-xlsx", "http://x", "f.xlsx", "ctx.json", "yes"],
        ] {
            let error = check_approval_word(&args).unwrap_err();
            assert!(error.contains("Nothing was saved") && error.contains("approval code"), "{error}");
        }
        assert!(check_approval_word(&["commit-schedule", "http://x", "MGCC", "3", &code, "2027-01-01"]).is_ok());
        assert!(check_approval_word(&["commit-account", "http://x", "acc.json", &code]).is_ok());
        assert!(check_approval_word(&["commit-account-password", "http://x", "review.json"]).is_ok());
        assert!(check_approval_word(&["preview-schedule", "http://x", "MGCC", "3"]).is_ok());
    }

    #[test]
    fn lan_errors_name_the_project_and_point_to_lan_commands() {
        let said = super::lan_words(&["open", "http://x", "NOPE"], "The project does not exist or is inaccessible.".into());
        assert!(said.contains("NOPE") && said.contains("lan projects http://x"), "{said}");
        let export = super::lan_words(&["export-xml", "http://x", "ONE,NOPE"], said);
        assert!(export.contains("project NOPE") && !export.contains("ONE,NOPE"), "{export}");
        let said = super::lan_words(
            &["assign-baseline", "http://x", "MGCC", "3", "primary", "deadbeef"],
            "This project holds no saved baseline with the ID \"deadbeef\". `workspace baselines DB ID` lists them.".into(),
);
        assert!(said.contains("lan baselines http://x MGCC") && !said.contains("workspace baselines"), "{said}");
    }
}
