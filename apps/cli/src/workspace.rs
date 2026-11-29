use sam_commands::{Command, Session, import_project};
use sam_storage::Workspace;
use sha2::{Digest, Sha256};
use std::path::Path;
pub const HELP: &str = "\nLocal workspaces:\n  workspace user-preferences DB\n  workspace preview-user-preferences DB CHANGE.json\n  workspace commit-user-preferences DB CHANGE.json PREVIEW_SHA256\n  workspace role-limits DB ID WINDOW.json\n  workspace project-detail DB ID REQUEST.json\n  workspace performance-fields DB ID [NEW_CSV]\n  workspace set-constraints DB ID REVISION ACTIVITY PRIMARY [DATE] [SECONDARY DATE] [--primary-description TEXT] [--secondary-description TEXT]\n  workspace constraint-descriptions DB ID ACTIVITY\n  workspace schedule-log DB ID NEW_LOG\n  workspace reflection-report DB ID [NEW_JSON]\n  workspace preview-reflection DB ID REQUEST.json\n  workspace commit-reflection DB ID REQUEST.json PREVIEW_SHA256\n  workspace udf-report DB ID [NEW_JSON]\n  workspace preview-udfs DB ID REQUEST.json\n  workspace commit-udfs DB ID REQUEST.json PREVIEW_SHA256\n  workspace summary-report DB ID [NEW_JSON]\n  workspace preview-summary DB ID REQUEST.json\n  workspace commit-summary DB ID REQUEST.json PREVIEW_SHA256\n  workspace enterprise-codes DB\n  workspace preview-enterprise-codes DB REQUEST.json\n  workspace commit-enterprise-codes DB REQUEST.json PREVIEW_SHA256\n  workspace codes-report DB ID [NEW_JSON]\n  workspace preview-codes DB ID REQUEST.json\n  workspace commit-codes DB ID REQUEST.json PREVIEW_SHA256\n  workspace preview-activity-codes DB ID REQUEST.json\n  workspace commit-activity-codes DB ID REQUEST.json PREVIEW_SHA256\n  workspace preview-activity-udfs DB ID REQUEST.json\n  workspace commit-activity-udfs DB ID REQUEST.json PREVIEW_SHA256\n  workspace float-path-context DB ID [NEW_JSON]\n  workspace float-path-report DB ID REQUEST.json [NEW_JSON]\n  workspace longest-path-report DB ID [NEW_JSON]\n  workspace trace-logic DB ID ACTIVITY [PREDECESSOR_LEVELS SUCCESSOR_LEVELS] [--text]\n  workspace schedule-comparison DB REQUEST.json NEW_REPORT\n  workspace portfolios DB [NEW_JSON]\n  workspace apply-portfolios DB CHANGE.json\n  workspace obs DB [NEW_JSON]\n  workspace apply-obs DB CHANGE.json\n  workspace obs-from-xer DB XER [PREVIEW_SHA256]\n  workspace obs-from-xml DB XML_FILE [PREVIEW_SHA256]\n  workspace external-report DB ID [NEW_JSON]\n  workspace criticality-report DB ID [NEW_JSON]\n  workspace preview-baselines DB ID REQUEST.json\n  workspace commit-baselines DB ID REQUEST.json PREVIEW_SHA256\n  workspace global-change-report DB ID [NEW_JSON]\n  workspace preview-global-change DB ID REQUEST.json\n  workspace commit-global-change DB ID REQUEST.json PREVIEW_SHA256\n  workspace thresholds-report DB ID [NEW_JSON]\n  workspace preview-thresholds DB ID REQUEST.json\n  workspace commit-thresholds DB ID REQUEST.json PREVIEW_SHA256\n  workspace controls-report DB ID SLOT [NEW_JSON]\n  workspace risks DB ID [NEW_JSON]\n  workspace preview-risks DB ID REQUEST.json\n  workspace commit-risks DB ID REQUEST.json PREVIEW_SHA256\n  workspace risks-from-xer DB ID XER ENCODING NEW_REQUEST_JSON
  workspace risks-from-xml DB ID XML_FILE NEW_REQUEST_JSON
  workspace codes-from-xer DB ID XER ENCODING NEW_REQUEST_JSON\n  workspace thresholds-from-xer DB ID XER ENCODING NEW_REQUEST_JSON\n  workspace enterprise-finance-report DB\n  workspace preview-controls DB ID REQUEST.json\n  workspace commit-controls DB ID REQUEST.json PREVIEW_SHA256\n  workspace finance-report DB ID [NEW_JSON]\n  workspace preview-finance DB ID REQUEST.json\n  workspace commit-finance DB ID REQUEST.json PREVIEW_SHA256\n  workspace distribution-report DB ID [NEW_JSON]\n  workspace preview-distribution DB ID REQUEST.json\n  workspace commit-distribution DB ID REQUEST.json PREVIEW_SHA256\n  workspace availability-report DB ID [NEW_JSON]\n  workspace preview-availability DB ID REQUEST.json\n  workspace commit-availability DB ID REQUEST.json PREVIEW_SHA256\n  workspace activity-details DB ID [NEW_JSON]\n  workspace costs-report DB ID [NEW_JSON]\n  workspace preview-costs DB ID REQUEST.json\n  workspace commit-costs DB ID REQUEST.json PREVIEW_SHA256\n  workspace resources-report DB ID [NEW_JSON]\n  workspace preview-resources DB ID REQUEST.json\n  workspace commit-resources DB ID REQUEST.json PREVIEW_SHA256\n  workspace preview-network DB ID REQUEST.json\n  workspace commit-network DB ID REQUEST.json PREVIEW_SHA256\n  workspace apply-actuals-report DB ID DATA_DATE\n  workspace update-progress-report DB ID DATA_DATE [ACTIVITY_ID,ACTIVITY_ID...]\n  workspace project-checker DB REQUEST.json [NEW_REPORT.html]\n  workspace check-schedule DB ID [SETTINGS.json]\n  workspace create NEW_DB\n  workspace global-calendars DB\n  workspace calendar-used-by DB PROJECT_ID CALENDAR_ID\n  workspace catalog-calendar-used-by DB CALENDAR_ID\n  workspace global-calendar DB ID\n  workspace preview-global-calendar DB REQUEST.json\n  workspace commit-global-calendar DB REQUEST.json PREVIEW_SHA256\n  workspace convert-calendar DB ID REQUEST.json\n  workspace preview-calendars DB ID REQUEST.json\n  workspace commit-calendars DB ID REQUEST.json PREVIEW_SHA256\n  workspace currency-dictionary DB
  workspace preview-currency-dictionary DB REQUEST.json
  workspace commit-currency-dictionary DB REQUEST.json PREVIEW_SHA256
  workspace preview-project-record DB ID REQUEST.json
  workspace commit-project-record DB ID REQUEST.json PREVIEW_SHA256
  workspace preview-wbs DB ID REQUEST.json\n  workspace commit-wbs DB ID REQUEST.json PREVIEW_SHA256\n  workspace list DB\n  workspace conversion-inventory DB\n  workspace preview-conversion DB REQUEST.json\n  workspace commit-conversion DB REQUEST.json PREVIEW_SHA256\n  workspace eps DB\n  workspace apply-eps DB CHANGE_JSON\n  workspace eps-move DB NODE_ID up|down\n  workspace eps-copy DB NODE_ID [PARENT_ID]\n  workspace new DB ID NAME START [PREVIEW_SHA256]\n  workspace import DB SAM_PROJECT_JSON\n  workspace preview-xer XER ENCODING CONTEXT_JSON\n  workspace import-xer DB XER ENCODING CONTEXT_JSON [policy=POLICY] [PREVIEW_SHA256]\n  workspace import-xer-actions DB XER ENCODING CONTEXT_JSON CHOICES_JSON [policy=POLICY] [PREVIEW_SHA256]\n  workspace source-report DB ID\n  workspace prepare-resource-copy DB ID MAPPING_JSON NEW_REVIEW_JSON\n  workspace apply-resource-copy DB ID REVIEW_JSON REVIEW_SHA256\n  workspace export-source DB ID NEW_XER\n  workspace export-xer-names DB ID NEW_XER\n  workspace export-xer-source-edits DB ID NEW_XER\n  workspace leveling-source-selection DB ID\n  workspace leveling-source-priorities DB ID\n  workspace prepare-leveling DB ID EXPECTED_REVISION REQUEST_JSON NEW_PROPOSAL_JSON\n  workspace accept-leveling DB ID EXPECTED_REVISION PROPOSAL_JSON NEW_BACKUP_DB\n  workspace clear-leveling DB ID EXPECTED_REVISION\n  workspace export-leveling DB ID NEW_SCENARIO_JSON\n  workspace capture-baseline DB ID EXPECTED_REVISION NAME\n  workspace import-baselines DB ID EXPECTED_REVISION\n  workspace remove-baseline DB ID EXPECTED_REVISION BASELINE_ID\n  workspace restore-baseline DB ID EXPECTED_REVISION BASELINE_ID NEW_PROJECT_ID\n  workspace baselines DB ID\n  workspace save-performance DB ID create|replace REQUEST_JSON\n  workspace clear-performance DB ID EXPECTED_REVISION\n  workspace performance-inputs DB ID\n  workspace wbs-schedule-indicators DB ID REQUEST_JSON\n  workspace export-wbs-schedule-indicators DB ID REQUEST_JSON NEW_JSON\n  workspace saved-wbs-schedule-indicators DB ID\n  workspace export-saved-wbs-schedule-indicators DB ID NEW_JSON\n  workspace schedule-indicators DB ID REQUEST_JSON\n  workspace export-schedule-indicators DB ID REQUEST_JSON NEW_JSON\n  workspace saved-schedule-indicators DB ID\n  workspace export-saved-schedule-indicators DB ID NEW_JSON\n  workspace saved-earned-value DB ID\n  workspace export-saved-earned-value DB ID NEW_JSON\n  workspace wbs-planned-value DB ID REQUEST_JSON\n  workspace export-wbs-planned-value DB ID REQUEST_JSON NEW_REPORT_JSON\n  workspace planned-value DB ID REQUEST_JSON\n  workspace export-planned-value DB ID REQUEST_JSON NEW_REPORT_JSON\n  workspace earned-value DB ID REQUEST_JSON\n  workspace export-earned-value DB ID REQUEST_JSON NEW_JSON\n  workspace compare-baseline DB ID SLOT\n  workspace export-compare-baseline DB ID SLOT NEW_JSON\n  workspace assign-baseline DB ID EXPECTED_REVISION SLOT BASELINE_ID_OR_current\n  workspace export-baseline DB ID BASELINE_ID NEW_JSON\n  workspace layouts DB ID\n  workspace save-layout DB ID EXPECTED_REVISION NAME create|replace LAYOUT_JSON [PREVIEW_SHA256]\n  workspace select-layout DB ID EXPECTED_REVISION NAME\n  workspace reset-layout DB ID EXPECTED_REVISION\n  workspace delete-layout DB ID EXPECTED_REVISION NAME [PREVIEW_SHA256]\n  workspace reports DB ID\n  workspace save-report DB ID EXPECTED_REVISION NAME create|replace REPORT_JSON\n  workspace delete-report DB ID EXPECTED_REVISION NAME\n  workspace run-report DB ID NAME\n  workspace export-report-csv DB ID NAME NEW_CSV\n  workspace source-reports\n  workspace run-source-report DB ID REPORT_ID html|text NEW_FILE [RUN_DATE]\n    (the built-in reports as HTML or delimited text files; RUN_DATE YYYY-MM-DD, default today)\n  workspace website-options DB ID\n  workspace publish-website DB ID OPTIONS_JSON|default NEW_FOLDER\n  workspace activity-report DB ID\n  workspace export-activity-report DB ID NEW_JSON\n  workspace export-activity-layout-csv DB ID NEW_CSV\n  workspace activity-fields DB ID\n  workspace activity-udf-source DB ID\n  workspace activity-codes DB ID\n  workspace activity-code-assignments DB ID\n  workspace steps DB ID\n  workspace step-summary DB ID\n  workspace save-step DB ID EXPECTED_REVISION create|replace STEP_JSON [PREVIEW_SHA256]\n  workspace remove-step DB ID EXPECTED_REVISION ACTIVITY_ID STEP_ID [PREVIEW_SHA256]\n  workspace issues DB ID\n  workspace save-issue DB ID EXPECTED_REVISION create|replace ISSUE_JSON [PREVIEW_SHA256]\n  workspace remove-issue DB ID EXPECTED_REVISION ISSUE_ID [PREVIEW_SHA256]\n  workspace notes DB ID\n  workspace save-note DB ID EXPECTED_REVISION create|replace NOTE_JSON [PREVIEW_SHA256]\n  workspace remove-note DB ID EXPECTED_REVISION ACTIVITY_ID TOPIC_ID [PREVIEW_SHA256]\n    (save-/remove- note, step and issue: without PREVIEW_SHA256 the command prints the Preview and writes nothing; with it, it commits exactly that Preview)\n  workspace expenses DB ID\n  workspace export-expenses DB ID NEW_JSON\n  workspace show DB ID\n  workspace commit DB ID EXPECTED_REVISION\n  workspace preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON\n  workspace apply-preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON PREVIEW_TOKEN\n  workspace apply DB ID EXPECTED_REVISION COMMAND_JSON\n  workspace schedule DB ID EXPECTED_REVISION [DATA_DATE] (Preview)\n  workspace commit-schedule DB ID EXPECTED_REVISION PREVIEW_SHA256 [DATA_DATE]\n  workspace group-default DB REQUEST.json\n  workspace schedule-group DB REQUEST_JSON (Preview)\n  workspace commit-group-schedule DB REQUEST_JSON PREVIEW_SHA256\n  workspace export-xer-group DB REQUEST_JSON NEW_XER [APPROVAL_SHA256]\n  workspace group-options DB REQUEST_JSON selected|default (Preview)\n  workspace commit-group-options DB REQUEST_JSON selected|default PREVIEW_SHA256\n  workspace group-leveling-options DB REQUEST_JSON\n  workspace prepare-group-leveling DB REQUEST_JSON NEW_PROPOSAL_JSON\n  workspace accept-group-leveling DB PROPOSAL_JSON NEW_BACKUP_DB\n  workspace export DB ID FORMAT NEW_FILE\n  workspace export-xer DB ID EXPORT_DATE CURRENCY NEW_FILE calculated|inputs [version=XER_VERSION] [APPROVAL_SHA256]\n  workspace history DB ID\n  workspace export-revision DB ID REVISION NEW_RECOVERY_FILE\n  workspace restore DB ID EXPECTED_REVISION OLD_REVISION\n  workspace backup DB NEW_DB\n  workspace schema DB\n  workspace upgrade DB NEW_BACKUP_DB\n  workspace backup-rotate DB FOLDER KEEP\n  workspace backup-projects BACKUP_DB\n  workspace restore-project DB BACKUP_DB PROJECT_ID [EXPECTED_REVISION]\n  workspace save-status DB ID REVISION_BEFORE_THE_SAVE [APPROVED_STATE]\n    (APPROVED_STATE: the 64-character digest of the approved Preview's state, or the saved Preview file; without it a moved head is never called Saved)\nLocal EPS batches and examples: the project documentation.\nSTART is explicit YYYY-MM-DD HH:MM. FORMAT: sam or csv.\nXER export previews the exact file and reports unsupported fields. Choose calculated for a current Schedule result or inputs otherwise. EXPORT_DATE is YYYY-MM-DD; CURRENCY is a three-letter uppercase code for native projects.\nBaselines are immutable local snapshots. SLOT: project/primary/secondary/tertiary; current selects the live project. Capture requires committed changes and refuses accepted leveling. Desktop maintenance/assignment and read-only comparison available. Separate CLI manual resource earned-cost scenario: the project documentation; no full earned value or compatibility. See the project documentation.\nLocal activity Text and Indicator fields: activity-fields lists definitions and values with current labels. Field definitions save through workspace preview-activity-udfs and commit-activity-udfs (save_activity_*_field and remove_activity_*_field changes in REQUEST.json; Preview writes nothing and Commit equals the approved Preview); workspace apply supports set_activity_field_text and clear_activity_field_text. Indicator value commands: set_activity_field_indicator (color: red/yellow/green/blue), clear_activity_field_indicator. IDs/types stay fixed. Text/Indicator desktop editing is available. Integer value commands: set_activity_field_integer (integer: canonical signed-64 decimal STRING), clear_activity_field_integer. Integer desktop editing is available; local bounds are not verified source bounds. Explicit replacement and revision checks; empty text differs from absence. Local bounds, accepted-leveling consequences and limits: the project documentation.\nLocal activity codes: workspace activity-codes lists guarded project definitions/values; code definitions and values save through workspace preview-activity-codes and commit-activity-codes (save_activity_code_definition, remove_activity_code_definition, save_activity_code_value, set_activity_code_value_parent, move_activity_code_value (code_id, id, direction up/down), set_activity_code_value_color (code_id, id, color #RRGGBB or null) and remove_activity_code_value in REQUEST.json; Preview writes nothing and Commit equals the approved Preview). Assign with assign_activity_code (activity_id, code_id, value_id, replace); clear_activity_code takes activity_id/code_id. workspace activity-code-assignments resolves current labels. workspace activity-code-source-links DB PROJECT reports retained source code value and assignment references. See the project documentation.\nLocal expense categories: save_expense_category takes category {kind:sam_expense_category_v1,id,name} and replace; remove_expense_category takes id and refuses assigned categories. Report expenses includes the directory/resolved names. See the project documentation.\nManual local expenses: save_expense takes expense and an explicit replace boolean; remove_expense takes id. See the project documentation.\nGlobal name changes can remove accepted leveling. Direct apply refuses that case; preview-global-names shows the consequence and apply-preview-global-names applies the reviewed token.\nEach command file contains one tagged editing command. Saves check revisions.\nadd_resource and edit_resource accept id, name and resource_type (labor/nonlabor/material); delete_resource accepts id. IDs stay fixed. Project-local directory; assignments use add_resource_assignment/edit_resource_assignment/remove_resource_assignment with activity_id/resource_id and explicit planned_units_hours/remaining_units_hours strings. Schedule computes exact rational planned/original-duration and remaining/remaining-duration rates for bounded Task Dependent progress; workspace show includes sam_resource_calculation_v1. Completed assignments have no remaining window. Progress uses the source logic and calendar settings. Flat costs and separately accepted leveling scenarios have bounded local support. Edited resource XER export remains unsupported. assigned_activity_progress records all assignment actual/remaining hours atomically with activity status/dates. Resource Dependent Fixed Units/Time also supports the bounded equal-unit signed-FS profile. See the project documentation.\nactivity_progress stages id, status (not_started/in_progress/completed), actual_start, actual_finish and remaining_duration_hours atomically. repair_activity_progress uses the same fields. Schedule Options control out-of-sequence progress. See the project documentation. Optional schedule DATA_DATE changes the date and calculates atomically.\nApply Actuals (Tools > Apply Actuals): apply-actuals-report lists, and writes nothing, what planned work up to DATA_DATE (YYYY-MM-DD HH:MM) would become progress; save it with preview-network and commit-network and a single {\"command\":\"apply_actuals\",\"data_date\":\"...\"} change (the same Preview and Commit as any progress edit; lan preview-network and commit-network for a shared project). See the project documentation.\nweekly_calendar edits weekdays, shifts and conversion factors; calendar ID and exceptions stay unchanged. calendar_update edits the week and explicit dated overrides atomically, retaining opaque exception records. See the project documentation.\nupsert_typed_activity edits Activity Type and duration atomically with previous_id, id, name and wbs; milestones require zero hours. See the project documentation.\nmandatory_finish sets id/date (null removes). Forces early/late finishes under SAM's rules. See the project documentation.\nmandatory_start sets id/date (null removes). Forces early/late starts under SAM's rules. Supported relationship warnings appear in workspace show. See the project documentation.\nas_late_as_possible sets a date-free primary constraint using id and enabled (true to set, false to remove). Only positive total float may move early work; successor dates and late bounds remain respected. See the project documentation.\nset_assignment_fixed_rate sets activity_id/resource_id/units_per_hour (required string or explicit null to clear). Saved hypothetical rate only; Task Dependent Schedule derives allocations. See the project documentation.\nRelationships (add_relationship FS/SS/FF/SF with predecessor, successor, relationship_type and signed lag_hours; set_relationship type/lag; unlink), activity names and Activity ID edits, delete, renumber, paste, notes, steps and activity details save through workspace preview-network and commit-network (REQUEST.json changes); workspace apply refuses them and names that route. The explicit save-note, save-step and their remove commands use the same authority. Issues save through preview-controls and commit-controls or the explicit save-issue and remove-issue. Creating an activity and changing duration, constraints or work type with the name unchanged still use workspace apply. See the project documentation.\nsave_activity_number_field uses id/name/replace and remove_activity_number_field uses id (both in a preview-activity-udfs request). set_activity_field_number uses activity_id/field_id/number/replace; number must be a canonical JSON string with exactly two decimal places, never numeric JSON. clear_activity_field_number uses activity_id/field_id. Local bounds -92233720368547758.08..92233720368547758.07; no rounding. The value commands use workspace apply and explicit revisions. Desktop Number editing is available; numeric compatibility remains unverified. See the project documentation.";
fn legacy_baseline(path:&str,id:&str,revision:&str,change:sam_commands::baseline_network::Change)->Result<(i64,sam_commands::baseline_network::Report),String>{
 let store=Workspace::open_read_only(Path::new(path))?;let current=open_session(&store,id)?;
 let request=sam_commands::baseline_network::Request{expected_revision:revision.parse().map_err(|_|"Enter the saved project revision")?,changes:vec![change]};
 let(p,changed)=sam_commands::baseline_network::preview(sam_commands::lan::ProjectRevision{revision:current.revision(),state:current.state().clone()},&request)?;
 // Existing explicit single-action commands authorize this exact deterministic staged result.
 // No remote result is trusted on this local path; persist only the reviewed state under CAS.
 drop(store);let revision=Workspace::open(Path::new(path))?.save_project_group([(p.project.revision,&p.project.state,changed)])?[0];Ok((revision,p.baseline_report))
}
fn expected(session: &Session, text: &str) -> Result<(), String> {
    if text.parse::<i64>().map_err(|e| e.to_string())? != session.revision() {
        return Err(format!(
            "Revision conflict: currently {}",
            session.revision()
));
    }
    Ok(())
}
// A fingerprint for the exact proposal and persisted state a CLI user reviewed.
fn global_preview_token(
    id: &str,
    session: &Session,
    changes: &[sam_commands::GlobalNameChange],
) -> Result<String, String> {
    let bytes = serde_json::to_vec(&(
        "sam-global-names-preview-v1",
        id,
        session.revision(),
        session.state(),
        session.pending_leveling_cleanup(),
        changes,
))
.map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
pub fn run(args: &[&str]) -> Result<u8, String> {
    sam_commands::on_command_stack(|| run_inner(args))
}

#[inline(never)]
/// Returns true when the OBS review handled this import. Ordinary imports without
/// source manager references retain their existing command and output.
pub(super) fn obs_import_review(
    store: &mut Workspace,
    members: Vec<(i64, sam_domain::workspace::ProjectDocument)>,
    policy: sam_domain::obs::ImportPolicy,
    approved: &[&str],
) -> Result<bool, String> {
    if let [sha] = approved {
        super::print_json(&sam_commands::obs_import::commit_with_policy(store, members, policy, sha)?)?;
        return Ok(true);
    }
    if let Some(preview) = sam_commands::obs_import::preview_with_policy(store, &members, policy)? {
        super::print_json(&preview)?;
        return Ok(true);
    }
    Ok(false)
}

pub(super) fn manager_policy(value: &str) -> Result<sam_domain::obs::ImportPolicy, String> {
    use sam_domain::obs::ImportPolicy::*;
    match value {
        "keep_existing" => Ok(KeepExisting),
        "do_not_import" => Ok(DoNotImport),
        "update_existing" => Ok(UpdateExisting),
        _ => Err("Responsible Manager policy must be keep_existing, do_not_import or update_existing.".into()),
    }
}

fn xer_review_opts<'a>(store: &Workspace, args: &'a [&'a str]) -> Result<(sam_domain::obs::ImportPolicy, &'a [&'a str]), String> {
    let (policy, approved) = match args {
        [option, rest @ ..] if option.starts_with("policy=") => (manager_policy(&option[7..])?, rest),
        _ => (store.admin_preferences()?.settings.xer_responsible_manager, args),
    };
    if approved.len() > 1 {
        return Err("Supply one Responsible Manager policy followed by one Preview SHA-256.".into());
    }
    Ok((policy, approved))
}

fn run_inner(args: &[&str]) -> Result<u8, String> {
    if let ["project-checker", db, request, output @ ..] = args && output.len() <= 1 {
        let workspace = Workspace::open_read_only(Path::new(db))?;
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
        let report = sam_commands::project_checker::read_workspace(&workspace, &request)?;
        return super::checker_output(&report, output.first().copied());
    }
    if let ["check-schedule", db, id, settings @ ..] = args && settings.len() <= 1 {
        let workspace = Workspace::open_read_only(Path::new(db))?;
        let record = workspace.load(id)?;
        let settings = match settings.first() {
            Some(path) => super::check_schedule_settings(Some(path))?,
            None => workspace.check_schedule_settings(id)?.map(|(settings, _)| settings)
.or_else(|| record.state.check_schedule.clone()).unwrap_or_default(),
        };
        let checks = sam_commands::check_schedule_report(&record.state, &settings)?;
        super::print_json(&sam_commands::ScheduleCheckReport { project: (*id).into(), revision: record.revision, checks })?;
        return Ok(0);
    }
    if let Some(result) = super::resource_performance::workspace(args) {
        return result;
    }
    if let Some(result) = super::risks::workspace(args) {
        return result;
    }
    if let Some(result) = super::wired::workspace(args) {
        return result;
    }
    if let ["save-status", path, id, before, approved @ ..] = args && approved.len() <= 1 {
        let before: i64 = before.parse().map_err(|_| "REVISION_BEFORE_THE_SAVE must be a whole number.".to_string())?;
        let approved = approved.first().map(|given| sam_storage::approved_state_digest(given)).transpose()?;
        println!("{}", Workspace::open(Path::new(path))?.save_status(id, before, approved.as_deref())?.sentence());
        return Ok(0);
    }
    if let [op @ ("float-path-context" | "float-path-report"),path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let session=open_session(&store,id)?;
        let (value,output)=if *op=="float-path-context" {
            let output=match tail {[]=>None,[output]=>Some(*output),_=>return Err("Use workspace float-path-context DB ID [NEW_JSON]".into())};
            (serde_json::to_value(sam_commands::multiple_float_paths::context(&session)?).map_err(|e|e.to_string())?,output)
        } else {
            let (request,output)=match tail {[file]=>(*file,None),[file,output]=>(*file,Some(*output)),_=>return Err("Use workspace float-path-report DB ID REQUEST.json [NEW_JSON]".into())};
            let request=sam_domain::strict_json::parse(&sam_compare::read_bounded(std::path::Path::new(request))?)?;
            (serde_json::to_value(sam_commands::multiple_float_paths::report(&session,&request)?).map_err(|e|e.to_string())?,output)
        };
        if let Some(output)=output {super::write_new(std::path::Path::new(output),&serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?)?;} else {super::print_json(&value)?;}
        return Ok(0);
    }
    if let ["external-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let session=open_session(&store,id)?;
        let report=sam_commands::external_report::external_report(&session,Some(&store))?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace external-report DB ID [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["schedule-log",path,id,output]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let session=open_session(&store,id)?;
        let text=sam_commands::schedule_log::session_report(&session,&sam_commands::schedule_log::now_stamp())?;
        super::write_new(Path::new(output),&sam_commands::schedule_log::to_file_bytes(&text))?;
        return Ok(0);
    }
    if let ["obs",path,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let obs=store.obs()?;
        match tail {[]=>super::print_json(&obs)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&obs).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace obs DB [NEW_JSON]".into())};
        return Ok(0);
    }
    if let [kind @ ("obs-from-xml" | "obs-from-xer"), path, file, approved @ ..] = args {
        let bytes = sam_compare::read_bounded(Path::new(file))?;
        let mut store = Workspace::open(Path::new(path))?;
        let current = store.obs()?;
        let (change, notes) = if *kind == "obs-from-xml" {
            sam_commands::obs_xer::change_from_xml(&current, bytes)?
        } else {
            let xer = sam_exchange::XerDocument::parse(bytes, sam_exchange::TextEncoding::Windows1252)?;
            sam_commands::obs_xer::change_from_xer(&current, &xer)?
        };
        match approved {
            [] => {
                let preview = sam_commands::obs_xer::preview_import(&current, &change)?;
                super::print_json(&serde_json::json!({"preview": preview, "notes": notes}))?;
            }
            [sha] => {
                let saved = sam_commands::obs_xer::commit_import(&mut store, &change, sha)?;
                super::print_json(&serde_json::json!({"revision":saved.revision,"added":change.upsert.len(),"notes":notes}))?;
            }
            _ => return Err("Supply one approved OBS import Preview SHA-256.".into()),
        }
        return Ok(0);
    }
    if let ["apply-obs",path,change]=args {
        let change:sam_domain::obs::Change=sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(change))?)?;
        let mut store=Workspace::open(Path::new(path))?;
        let saved=store.apply_obs(&change)?;
        super::print_json(&serde_json::json!({"revision":saved.revision,"elements":saved.nodes.len()}))?;
        return Ok(0);
    }
    if let ["portfolios",path,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let listing=store.portfolio_listing()?;
        match tail {[]=>super::print_json(&listing)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&listing).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace portfolios DB [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["apply-portfolios",path,change]=args {
        let change:sam_domain::portfolios::Change=sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(change))?)?;
        let mut store=Workspace::open(Path::new(path))?;
        let saved=store.apply_portfolios(&change)?;
        super::print_json(&serde_json::json!({"revision":saved.revision,"portfolios":saved.portfolios.len()}))?;
        return Ok(0);
    }
    if let ["schedule-comparison",path,request,output]=args {
        // Read-only: both sides come from saved projects (or their baselines) in this workspace.
        let request:sam_commands::schedule_comparison::Request=sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
        let store=Workspace::open_read_only(Path::new(path))?;
        let original=open_session(&store,request.original.project_id())?;
        let revised=open_session(&store,request.revised.project_id())?;
        let (report,bytes)=sam_commands::schedule_comparison::run(&original,&revised,&request)?;
        super::write_new(Path::new(output),&bytes)?;
        super::print_json(&serde_json::json!({"summary":report.summary,"project_changes":report.project_changes.len(),"not_compared":report.not_compared}))?;
        return Ok(0);
    }
    if let ["trace-logic",path,id,tail @ ..]=args {
        let (activity,options,text)=trace_args(tail)?;
        let store=Workspace::open_read_only(Path::new(path))?;
        let session=open_session(&store,id)?;
        let report=sam_commands::trace_logic::trace(session.state(),activity,&options)?;
        if text {print!("{}",sam_commands::trace_logic::text(&report));} else {super::print_json(&report)?;}
        return Ok(0);
    }
    if let ["longest-path-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let session=open_session(&store,id)?;
        let report=sam_commands::criticality::longest_path_report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace longest-path-report DB ID [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["apply-actuals-report", path, id, date] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let session = open_session(&store, id)?;
        let plan = sam_commands::apply_actuals::plan(session.state(), date)?;
        super::print_json(&serde_json::json!({"revision": session.revision(), "scope": sam_commands::apply_actuals::SCOPE, "plan": plan}))?;
        return Ok(0);
    }
    if let ["update-progress-report", path, id, date, tail @ ..] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let session = open_session(&store, id)?;
        let ids: Option<Vec<String>> = match tail {
            [] => None,
            [list] => Some(list.split(',').map(str::to_string).collect()),
            _ => return Err("Use workspace update-progress-report DB ID DATA_DATE [ACTIVITY_ID,ACTIVITY_ID...]".into()),
        };
        let plan = sam_commands::update_progress::plan(session.state(), date, ids.as_deref())?;
        super::print_json(&serde_json::json!({"revision": session.revision(), "scope": sam_commands::update_progress::SCOPE, "plan": plan}))?;
        return Ok(0);
    }
    if let ["criticality-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let session=open_session(&store,id)?;
        let report=sam_commands::criticality::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace criticality-report DB ID [NEW_JSON]".into())};
        return Ok(0);
    }

    if let [op @ ("preview-baselines"|"commit-baselines"),path,id,file,tail @ ..]=args {
        let r=sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let read = Workspace::open_read_only(Path::new(path))?;
        let p = sam_commands::baseline_network::preview_workspace(&read, id, &r)?;
        match (*op, tail) {
            ("preview-baselines", []) => super::print_json(&p)?,
            ("commit-baselines", [sha]) => {
                if *sha != p.preview_sha256 {
                    return Err("Baseline maintenance preview mismatch. Run Preview again before committing.".into());
                }
                drop(read);
                let saved = sam_commands::baseline_network::commit_workspace(
                    &mut Workspace::open(Path::new(path))?, id,
                    &sam_commands::lan::PreviewCommit { request: r, preview_sha256: (*sha).into() },
)?;
                super::print_json(&saved)?;
            }
            _ => return Err("Use preview-baselines DB ID REQUEST or commit-baselines DB ID REQUEST SHA256".into()),
        }
        return Ok(0);
    }
    if let [op @ ("preview-baseline-conversion" | "commit-baseline-conversion"), path, id, file, tail @ ..] = args {
        use sam_commands::baseline_conversion as conversion;
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let read = Workspace::open_read_only(Path::new(path))?;
        let preview = conversion::preview_workspace(&read, id, &request)?;
        match (*op, tail) {
            ("preview-baseline-conversion", []) => super::print_json(&preview)?,
            ("commit-baseline-conversion", [hash]) if *hash == preview.preview_sha256 => {
                drop(read);
                super::print_json(&conversion::commit_workspace(
                    &mut Workspace::open(Path::new(path))?, id,
                    &sam_commands::lan::PreviewCommit { request, preview_sha256: (*hash).into() },
)?)?;
            }
            ("commit-baseline-conversion", [_]) => return Err("Baseline conversion Preview mismatch. Review the changes again.".into()),
            _ => return Err("Use preview-baseline-conversion DB ID REQUEST or commit-baseline-conversion DB ID REQUEST SHA256".into()),
        }
        return Ok(0);
    }
    if let ["baseline-match-from-pm-ini", path, file, tail @ ..] = args {
        use sam_domain::{baselines::MatchMode, user_preferences::Change};
        let bytes = sam_compare::read_bounded(Path::new(file))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| "Use a UTF-8 PM.ini export.")?;
        let mode = MatchMode::from_pm_ini(text)?.ok_or("The PM.ini file has no MATCHBASETASKBYGUID setting.")?;
        let read = Workspace::open_read_only(Path::new(path))?;
        let before = read.user_preferences()?;
        let mut settings = before.settings.clone();
        settings.baseline_match = mode;
        let request = Change { expected_revision: before.revision, settings };
        let review = before.preview(&request)?;
        match tail {
            [] => super::print_json(&review)?,
            [hash] if *hash == review.preview_sha256 => {
                drop(read);
                let saved = Workspace::open(Path::new(path))?.commit_user_preferences(&request, hash)?;
                super::print_json(&saved)?;
            }
            [_] => return Err("User Preferences Preview changed. Review the setting again.".into()),
            _ => return Err("Use baseline-match-from-pm-ini DB PM_INI [PREVIEW_SHA256].".into()),
        }
        return Ok(0);
    }
    if let ["calendar-used-by", path, project, id] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let doc = store.load(project)?.state.document;
        doc.input.calendar_by_id(id).ok_or("Unknown project calendar")?;
        super::print_json(&sam_commands::calendars::used_by(&doc, id))?;
        return Ok(0);
    }
    if let ["catalog-calendar-used-by", path, id] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        super::print_json(&sam_commands::calendars::catalog_used_by(&store, id)?)?;
        return Ok(0);
    }
    if let ["global-calendars", path] = args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let rows: Vec<_>=store.global_calendars()?.into_iter().filter(|(_,c)|c.calendar.is_some())
.map(|(id,c)|serde_json::json!({"calendar_id":id,"revision":c.revision,"calendar":c.calendar,"bindings":c.bindings})).collect();
        super::print_json(&rows)?;
        return Ok(0);
    }
    if let ["global-calendar", path, id] = args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let c=store.global_calendar(id)?.ok_or("Unknown global calendar")?;
        super::print_json(&serde_json::json!({"calendar_id":id,"revision":c.revision,"calendar":c.calendar,"bindings":c.bindings}))?;
        return Ok(0);
    }
    if let ["convert-calendar", path, id, file] = args {
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let store = Workspace::open_read_only(Path::new(path))?;
        let session = open_session(&store,id)?;
        let current = sam_commands::lan::ProjectRevision { revision: session.revision(), state: session.state().clone() };
        super::print_json(&sam_commands::calendars::convert(&current,&request)?)?;
        return Ok(0);
    }
    if let [operation @ ("preview-global-calendar" | "commit-global-calendar"), path, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-global-calendar", []) => None,
            ("commit-global-calendar", [identity]) => Some(*identity),
            _ => return Err("Use preview-global-calendar DB REQUEST.json or commit-global-calendar DB REQUEST.json PREVIEW_SHA256.".into()),
        };
        let request: sam_commands::calendars::CatalogRequest = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        if let Some(approval) = approval {
            let result = sam_commands::calendars::commit_catalog(Path::new(path), &request, approval)?;
            super::print_json(&result)?;
        } else {
            let store = Workspace::open_read_only(Path::new(path))?;
            let staged = sam_commands::calendars::stage_catalog(&store, &request)?;
            super::print_json(&serde_json::json!({"preview_sha256":staged.preview_sha256,"preview":staged.preview}))?;
        }
        return Ok(0);
    }
    if let ["reflection-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::reflections::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use reflection-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["summary-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::summaries::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use summary-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["thresholds-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::thresholds::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use thresholds-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["global-change-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::global_change::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use global-change-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["eps-performance-fields", path, id, tail @ ..] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let report = sam_commands::baseline_fields::eps_fields_in_workspace(&store, id)?;
        match tail {
            [] => super::print_json(&report)?,
            [output] => super::write_new(Path::new(output), &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?)?,
            _ => return Err("Use eps-performance-fields DB NODE_ID [NEW_JSON]".into()),
        }
        return Ok(0);
    }
    if let ["baseline-fields", path, id, slot, tail @ ..] = args {
        let slot = sam_domain::strict_json::parse(&serde_json::to_vec(slot).map_err(|e| e.to_string())?)
.map_err(|_| "Baseline slot must be project, primary, secondary or tertiary")?;
        let store = Workspace::open_read_only(Path::new(path))?;
        let session = open_session(&store, id)?;
        match tail {
            [] => super::print_json(&session.baseline_fields(slot, None)?)?,
            [output] => session.export_baseline_fields(slot, Path::new(output))?,
            _ => return Err("Use baseline-fields DB ID SLOT [NEW_JSON]".into()),
        }
        return Ok(0);
    }
    if let ["controls-report",path,id,slot,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let slot=sam_domain::strict_json::parse(&serde_json::to_vec(slot).map_err(|e|e.to_string())?)?;
        let report=sam_commands::controls_network::report(&session,slot)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use controls-report DB ID SLOT [NEW_JSON]".into())};return Ok(0);
    }
    if let ["finance-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::finance_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use finance-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["costs-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::cost_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use costs-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["distribution-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::resource_distribution::report(session.document())?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use distribution-report with database/origin, project and optional new JSON path".into())};return Ok(0);
    }
    if let ["usage-grid",path,id,tail @ ..]=args {
        let (request,output)=super::usage_grid::parse(tail)?;
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::usage_grid::report(session.document(),&request)?;
        match output {None=>super::print_json(&report)?,Some(output)=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?}
        return Ok(0);
    }
    if let ["availability-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::resource_usage(session.document())?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use availability-report with database/origin, project and optional new JSON path".into())};return Ok(0);
    }
    if let ["resources-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::resource_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use resources-report DB ID [NEW_JSON]".into())};return Ok(0);
    }

    if let ["activity-details", path, id, tail @ ..] = args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let current=open_session(&store,id)?;
        let report=sam_domain::activity_details::report(current.document())?;
        match tail {
            []=>super::print_json(&report)?,
            [output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,
            _=>return Err("Use activity-details DB ID [NEW_JSON]".into()),
        }
        return Ok(0);
    }

    if let [operation @ ("preview-wbs" | "commit-wbs"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-wbs", []) => None,
            ("commit-wbs", [identity]) => Some(*identity),
            _ => return Err("Use preview-wbs DB ID REQUEST.json or commit-wbs DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::wbs::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview_sha256 = sam_commands::lan::preview_identity([(session.revision(), session.state())])?;
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("WBS preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else { super::print_json(&sam_commands::lan::SchedulePreview { project, preview_sha256 })?; }
        return Ok(0);
    }
    // Currency dictionary (Admin > Currencies): the saved dictionary, and its reviewed Preview and Commit. An XER export
    // restates amounts in the dictionary's other currencies in its base, so a project with money in two
    // currencies needs the second one listed here with its exchange rate.
    if let ["currency-dictionary", path] = args {
        super::print_json(&sam_commands::currencies::read(&Workspace::open_read_only(Path::new(path))?)?)?;
        return Ok(0);
    }
    if let [operation @ ("preview-currency-dictionary" | "commit-currency-dictionary"), path, file, tail @ ..] = args {
        let request: sam_commands::currencies::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        match (*operation, tail) {
            ("preview-currency-dictionary", []) => {
                super::print_json(&sam_commands::currencies::preview(&Workspace::open_read_only(Path::new(path))?, &request)?)?;
            }
            ("commit-currency-dictionary", [identity]) => {
                let mut store = Workspace::open(Path::new(path))?;
                let saved = sam_commands::currencies::commit(&mut store, sam_commands::lan::PreviewCommit { request, preview_sha256: (*identity).to_string() })?;
                super::print_json(&saved)?;
            }
            _ => return Err("Use preview-currency-dictionary DB REQUEST.json or commit-currency-dictionary DB REQUEST.json PREVIEW_SHA256.".into()),
        }
        return Ok(0);
    }
    // Project Details (name, dates, status, priority, fiscal year, Defaults): the reviewed project-record route, the same
    // request the shared server's /project-record-preview and /project-record take.
    if let [operation @ ("preview-project-record" | "commit-project-record"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-project-record", []) => None,
            ("commit-project-record", [identity]) => Some(*identity),
            _ => return Err("Use preview-project-record DB ID REQUEST.json or commit-project-record DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::project_record::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::project_record::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::project_record::preview(&session)?;
        let preview_sha256 = preview.preview_sha256.clone();
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("Project record preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else { super::print_json(&preview)?; }
        return Ok(0);
    }
    if let [operation @ ("preview-calendars" | "commit-calendars"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-calendars", []) => None,
            ("commit-calendars", [identity]) => Some(*identity),
            _ => return Err("Use preview-calendars DB ID REQUEST.json or commit-calendars DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        if let Some(approval) = approval {
            let saved = sam_commands::calendars::commit_workspace(Path::new(path), id, &request, approval)?;
            super::print_json(&saved)?;
        } else {
            let preview = sam_commands::calendars::preview_workspace(&Workspace::open_read_only(Path::new(path))?, id, &request)?;
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    if let [operation @ ("preview-network" | "commit-network"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-network", []) => None,
            ("commit-network", [identity]) => Some(*identity),
            _ => return Err("Use preview-network DB ID REQUEST.json or commit-network DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = store.load(id)?;
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::activity_network::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision, state: current.state,
        }, &request)?;
        let preview_sha256 = sam_commands::lan::preview_identity([(session.revision(), session.state())])?;
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("Activity network preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else { super::print_json(&sam_commands::lan::SchedulePreview { project, preview_sha256 })?; }
        return Ok(0);
    }

    if let [operation @ ("preview-finance" | "commit-finance"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-finance", []) => None,
            ("commit-finance", [identity]) => Some(*identity),
            _ => return Err("Use preview-finance DB ID REQUEST.json or commit-finance DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::finance_network::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::finance_network::preview(&session)?;
        let preview_sha256 = preview.preview_sha256.clone();
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("Finance preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else {
            // asks before it deletes a financial period; the Preview is that question here.
            let raw: serde_json::Value = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let deletes_period = raw["changes"].as_array().is_some_and(|changes| changes.iter().any(|c| {
                c["edit"]["operation"] == "remove" && c["edit"]["key"].as_str().is_some_and(|k| k.starts_with("period:"))
            }));
            let mut shown = serde_json::to_value(&preview).map_err(|e| e.to_string())?;
            if deletes_period {
                shown["confirmation"] = sam_domain::finance_periods::DELETE_CONFIRM.into();
            }
            super::print_json(&shown)?;
        }
        return Ok(0);
    }
    if let ["udf-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::subject_udf::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use udf-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let [operation @ ("preview-udfs" | "commit-udfs"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-udfs", []) => None,
            ("commit-udfs", [identity]) => Some(*identity),
            _ => return Err("Use preview-udfs DB ID REQUEST.json or commit-udfs DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::subject_udf::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::subject_udf::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let mut preview = sam_commands::subject_udf::preview(&session)?;
        let followers = sam_commands::enterprise_sharing::followers_in(&store, current.revision(), session.state())?;
        sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.udf_report, &mut preview.preview_sha256, &followers)?;
        let revision = if let Some(approval) = approval {
            if approval != preview.preview_sha256 {
                return Err("Fields preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            sam_commands::enterprise_sharing::save_group(&mut Workspace::open(Path::new(path))?, &[
                (session.revision(), session.state(), session.dirty()),
            ], &followers)?[0]
        } else { session.revision() };
        if approval.is_some() {
            super::print_json(&sam_commands::lan::ProjectRevision { revision, state: session.state().clone() })?;
        } else {
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    // CODES-ENT-2: XER exchange of the enterprise code dictionary. The first writes a project XER that carries the
    // workspace's dictionary in the code tables; the second turns an XER's code tables into a request for the
    // reviewed enterprise Preview and Commit (preview-enterprise-codes, commit-enterprise-codes).
    if let ["export-xer-enterprise-codes", path, id, date, currency, file] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let session = open_session(&store, id)?;
        super::print_json(&session.export_xer_with_enterprise_codes(Path::new(file), date, currency, &store.enterprise_codes()?)?)?;
        return Ok(0);
    }
    // B31: a file's project, resource and role codes and this project's assignments as a reviewed codes request;
    // review it with preview-codes and save it with commit-codes.
    if let ["codes-from-xer", path, id, xer_file, encoding, request_file] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let session = open_session(&store, id)?;
        let xer = sam_exchange::XerDocument::parse(sam_compare::read_bounded(Path::new(xer_file))?, sam_exchange::TextEncoding::parse(encoding)?)?;
        let (request, notes) = sam_commands::structure_codes::request_from_xer(session.document(), &xer, session.revision())?;
        super::write_new(Path::new(request_file), &serde_json::to_vec_pretty(&request).map_err(|e| e.to_string())?)?;
        super::print_json(&serde_json::json!({
            "request": request_file, "changes": request.changes.len(), "notes": notes,
            "next": format!("workspace preview-codes {path} {id} {request_file}"),
        }))?;
        return Ok(0);
    }
    if let ["enterprise-finance-report", path] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        super::print_json(&sam_commands::finance_dictionary::enterprise_report_in_workspace(&store)?)?;
        return Ok(0);
    }
    if let ["thresholds-from-xer", path, id, xer_file, encoding, request_file] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let session = open_session(&store, id)?;
        let xer = sam_exchange::XerDocument::parse(sam_compare::read_bounded(Path::new(xer_file))?, sam_exchange::TextEncoding::parse(encoding)?)?;
        let (request, notes) = sam_commands::thresholds::request_from_xer(session.document(), &xer, session.revision())?;
        super::write_new(Path::new(request_file), &serde_json::to_vec_pretty(&request).map_err(|e| e.to_string())?)?;
        super::print_json(&serde_json::json!({
            "request": request_file, "changes": request.changes.len(), "notes": notes,
            "next": format!("workspace preview-thresholds {path} {id} {request_file}"),
        }))?;
        return Ok(0);
    }
    if let ["enterprise-codes-from-xer", path, xer_file, encoding, request_file] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let xer = sam_exchange::XerDocument::parse(sam_compare::read_bounded(Path::new(xer_file))?, sam_exchange::TextEncoding::parse(encoding)?)?;
        let (change, imported) = sam_exchange::enterprise_codes_xer::change_from_xer(&xer, &store.enterprise_codes()?)?;
        let request = sam_commands::structure_codes::enterprise::Request { change };
        super::write_new(Path::new(request_file), &serde_json::to_vec_pretty(&request).map_err(|e| e.to_string())?)?;
        super::print_json(&serde_json::json!({
            "request": request_file, "code_types_in_file": imported.types.len(),
            "code_values_in_file": imported.types.iter().map(|t| t.values.len()).sum::<usize>(),
            "warnings": imported.warnings,
            "next": "Review it with preview-enterprise-codes DB REQUEST.json; nothing is saved until commit-enterprise-codes.",
        }))?;
        return Ok(0);
    }
    if let ["enterprise-codes", path] = args {
        super::print_json(&Workspace::open_read_only(Path::new(path))?.enterprise_codes()?)?;
        return Ok(0);
    }
    if let [operation @ ("preview-enterprise-codes" | "commit-enterprise-codes"), path, file, tail @ ..] = args {
        use sam_commands::structure_codes::enterprise;
        let request: enterprise::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        match (*operation, tail) {
            ("preview-enterprise-codes", []) => super::print_json(&enterprise::preview(&Workspace::open_read_only(Path::new(path))?, &request)?)?,
            ("commit-enterprise-codes", [identity]) => {
                let commit = sam_commands::lan::PreviewCommit { request, preview_sha256: (*identity).to_string() };
                super::print_json(&enterprise::commit(&mut Workspace::open(Path::new(path))?, commit)?)?
            }
            _ => return Err("Use preview-enterprise-codes DB REQUEST.json or commit-enterprise-codes DB REQUEST.json PREVIEW_SHA256.".into()),
        }
        return Ok(0);
    }
    if let ["codes-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::structure_codes::report_with_enterprise(&session,&store.enterprise_codes()?)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_new(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use codes-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let [operation @ ("preview-codes" | "commit-codes"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-codes", []) => None,
            ("commit-codes", [identity]) => Some(*identity),
            _ => return Err("Use preview-codes DB ID REQUEST.json or commit-codes DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::structure_codes::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::structure_codes::stage_with(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request, Some(&store.enterprise_codes()?))?;
        let mut preview = sam_commands::structure_codes::preview(&session)?;
        let followers = sam_commands::enterprise_sharing::followers_in(&store, current.revision(), session.state())?;
        sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.codes_report, &mut preview.preview_sha256, &followers)?;
        let revision = if let Some(approval) = approval {
            if approval != preview.preview_sha256 {
                return Err("Codes preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            sam_commands::enterprise_sharing::save_group(&mut Workspace::open(Path::new(path))?, &[
                (session.revision(), session.state(), session.dirty()),
            ], &followers)?[0]
        } else { session.revision() };
        if approval.is_some() {
            super::print_json(&sam_commands::lan::ProjectRevision { revision, state: session.state().clone() })?;
        } else {
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    if let [operation @ ("preview-activity-codes" | "commit-activity-codes"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-activity-codes", []) => None,
            ("commit-activity-codes", [identity]) => Some(*identity),
            _ => return Err("Use preview-activity-codes DB ID REQUEST.json or commit-activity-codes DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::activity_code_definitions::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        // EPS branch.
        if request.workspace_codes().next().is_some() {
            let eps_path = sam_domain::global_dictionaries::eps_path(&store.eps_directory()?, id);
            request.require_workspace_codes(&store.global_dictionaries()?, &eps_path)?;
        }
        let staged = sam_commands::activity_code_definitions::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let session = &staged.session;
        let mut preview = sam_commands::activity_code_definitions::preview(&staged)?;
        let followers = sam_commands::enterprise_sharing::followers_in(&store, current.revision(), session.state())?;
        sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.definitions_report, &mut preview.preview_sha256, &followers)?;
        let revision = if let Some(approval) = approval {
            if approval != preview.preview_sha256 {
                return Err("Activity code definitions preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            sam_commands::enterprise_sharing::save_group(&mut Workspace::open(Path::new(path))?, &[
                (session.revision(), session.state(), session.dirty()),
            ], &followers)?[0]
        } else { session.revision() };
        if approval.is_some() {
            super::print_json(&sam_commands::lan::ProjectRevision { revision, state: session.state().clone() })?;
        } else {
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    if let [operation @ ("preview-activity-udfs" | "commit-activity-udfs"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-activity-udfs", []) => None,
            ("commit-activity-udfs", [identity]) => Some(*identity),
            _ => return Err("Use preview-activity-udfs DB ID REQUEST.json or commit-activity-udfs DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::activity_udf_definitions::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let staged = sam_commands::activity_udf_definitions::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let session = &staged.session;
        let preview = sam_commands::activity_udf_definitions::preview(&staged)?;
        let revision = if let Some(approval) = approval {
            if approval != preview.preview_sha256 {
                return Err("Activity field definitions preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        if approval.is_some() {
            super::print_json(&sam_commands::lan::ProjectRevision { revision, state: session.state().clone() })?;
        } else {
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    if let [operation @ ("preview-global-change" | "commit-global-change"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-global-change", []) => None,
            ("commit-global-change", [identity]) => Some(*identity),
            _ => return Err("Use preview-global-change DB ID REQUEST.json or commit-global-change DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::global_change::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let pins = request.pinned_specifications();
        if !pins.is_empty() {
            store.planner_profiles()?.check_specifications(&pins)?;
        }
        let (session, operations) = sam_commands::global_change::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::global_change::preview(&session, operations)?;
        let preview_sha256 = preview.preview_sha256.clone();
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("Global change preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_with_specifications(
                session.revision(), session.state(), session.dirty(), &pins,
)?
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else { super::print_json(&preview)?; }
        return Ok(0);
    }
    if let [operation @ ("preview-reflection" | "commit-reflection"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-reflection", []) => None,
            ("commit-reflection", [identity]) => Some(*identity),
            _ => return Err("Use preview-reflection DB ID REQUEST.json or commit-reflection DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::reflections::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::reflections::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::reflections::preview(&session)?;
        let revision = if let Some(approval) = approval {
            if approval != preview.preview_sha256 {
                return Err("Reflection preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        if approval.is_some() {
            super::print_json(&sam_commands::lan::ProjectRevision { revision, state: session.state().clone() })?;
        } else {
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    if let [operation @ ("preview-summary" | "commit-summary"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-summary", []) => None,
            ("commit-summary", [identity]) => Some(*identity),
            _ => return Err("Use preview-summary DB ID REQUEST.json or commit-summary DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::summaries::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::summaries::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::summaries::preview(&session)?;
        let revision = if let Some(approval) = approval {
            if approval != preview.preview_sha256 {
                return Err("Summary preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        if approval.is_some() {
            super::print_json(&sam_commands::lan::ProjectRevision { revision, state: session.state().clone() })?;
        } else {
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    if let [operation @ ("preview-thresholds" | "commit-thresholds"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-thresholds", []) => None,
            ("commit-thresholds", [identity]) => Some(*identity),
            _ => return Err("Use preview-thresholds DB ID REQUEST.json or commit-thresholds DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::thresholds::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::thresholds::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::thresholds::preview(&session)?;
        let revision = if let Some(approval) = approval {
            if approval != preview.preview_sha256 {
                return Err("Threshold preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        if approval.is_some() {
            super::print_json(&sam_commands::lan::ProjectRevision { revision, state: session.state().clone() })?;
        } else {
            super::print_json(&preview)?;
        }
        return Ok(0);
    }
    if let [operation @ ("preview-controls" | "commit-controls"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-controls", []) => None,
            ("commit-controls", [identity]) => Some(*identity),
            _ => return Err("Use preview-controls DB ID REQUEST.json or commit-controls DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::controls_network::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::controls_network::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::controls_network::preview(&session, request.comparison_slot)?;
        let preview_sha256 = preview.preview_sha256.clone();
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("Controls preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else { super::print_json(&preview)?; }
        return Ok(0);
    }
    if let [operation @ ("preview-costs" | "commit-costs"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-costs", []) => None,
            ("commit-costs", [identity]) => Some(*identity),
            _ => return Err("Use preview-costs DB ID REQUEST.json or commit-costs DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let session = sam_commands::cost_network::stage(sam_commands::lan::ProjectRevision {
            revision: current.revision(), state: current.state().clone(),
        }, &request)?;
        let preview = sam_commands::cost_network::preview(&session)?;
        let preview_sha256 = preview.preview_sha256.clone();
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("Cost preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            Workspace::open(Path::new(path))?.save_project_group([
                (session.revision(), session.state(), session.dirty()),
            ])?[0]
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else { super::print_json(&preview)?; }
        return Ok(0);
    }
    if let [operation @ ("preview-resources" | "commit-resources" | "preview-availability" | "commit-availability" | "preview-distribution" | "commit-distribution"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-resources" | "preview-availability" | "preview-distribution", []) => None,
            ("commit-resources" | "commit-availability" | "commit-distribution", [identity]) => Some(*identity),
            _ => return Err("Use preview-resources DB ID REQUEST.json or commit-resources DB ID REQUEST.json PREVIEW_SHA256.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
        let project = sam_commands::lan::ProjectRevision { revision: current.revision(), state: current.state().clone() };
        let session = if operation.ends_with("distribution") {
            sam_commands::resource_network::stage_distribution(project, &request)?
        } else { sam_commands::resource_network::stage(project, &request)? };
        let mut preview = if operation.ends_with("distribution") { sam_commands::resource_network::preview_distribution(&session)? } else { sam_commands::resource_network::preview_with_availability(&session, operation.ends_with("availability"))? };
        let followers = sam_commands::enterprise_sharing::followers_in(&store, current.revision(), session.state())?;
        preview.bind_followers(&followers)?;
        let preview_sha256 = preview.preview_sha256.clone();
        let revision = if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err("Activity network preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            sam_commands::enterprise_sharing::save_group(&mut Workspace::open(Path::new(path))?, &[
                (session.revision(), session.state(), session.dirty()),
            ], &followers)?[0]
        } else { session.revision() };
        let project = sam_commands::lan::ProjectRevision { revision, state: session.state().clone() };
        if approval.is_some() { super::print_json(&project)?; }
        else { super::print_json(&preview)?; }
        return Ok(0);
    }

    match args {
        ["eps", path] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&store.eps_directory()?)?;
        }
        ["apply-eps", path, file] => {
            let change = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let mut store = Workspace::open(Path::new(path))?;
            super::print_json(&store.apply_eps(change)?)?;
        }
        ["eps-move", path, node, direction] => super::eps_order::workspace(path, &["move", node, direction])?,
        ["eps-copy", path, node] => super::eps_order::workspace(path, &["copy", node])?,
        ["eps-copy", path, node, parent] => super::eps_order::workspace(path, &["copy", node, parent])?,
        ["leveling-source-selection", path, project] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&store, project)?;
            let source = session.document().source_xer.as_ref().ok_or("This project has no retained XER")?;
            let selection = sam_exchange::source_leveling::read(source, project)?;
            super::print_json(&serde_json::json!({"revision":session.revision(),"source_leveling_selection":selection}))?;
        }
        ["leveling-source-priorities", path, project] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&store, project)?;
            let source = session.document().source_xer.as_ref().ok_or("This project has no retained XER")?;
            let priorities = sam_exchange::source_leveling::read_priorities(source, project)?;
            super::print_json(&serde_json::json!({"revision":session.revision(),"source_leveling_priorities":priorities}))?;
        }
        ["prepare-resource-copy", path, project, map, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let mapping = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(map))?)?;
            let plan = sam_commands::resource_copy::prepare(&store, project, mapping)?;
            let mut bytes = serde_json::to_vec_pretty(&plan).map_err(|error| error.to_string())?;
            bytes.push(b'\n');
            sam_commands::write_new(Path::new(output), &bytes)?;
            super::print_json(&serde_json::json!({"review_sha256":sam_domain::sha256(&bytes),"target_writes":0}))?;
        }
        ["apply-resource-copy", path, project, plan, sha] => {
            let bytes = sam_compare::read_bounded(Path::new(plan))?;
            let mut store = Workspace::open(Path::new(path))?;
            super::print_json(&sam_commands::resource_copy::apply(&mut store, project, &bytes, sha)?)?;
        }
        ["activity-udf-source", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            let source = s.document().source_xer.as_ref().ok_or("This project has no retained XER")?;
            let retained = sam_exchange::source_activity_fields::read_activity_udfs(source, id)?;
            super::print_json(&serde_json::json!({
                "revision": s.revision(),
                "retained_activity_udfs": retained
            }))?;
        }
        ["activity-fields", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            if let Some(source) = &s.document().source_xer {
                let retained = sam_exchange::source_activity_fields::read(source)?;
                super::print_json(&serde_json::json!({
                    "revision": s.revision(),
                    "scope": "retained Activity Text fields",
                    "retained_activity_text": retained
                }))?;
                return Ok(0);
            }
            let (definitions, values) = sam_commands::activity_custom_fields(s.document())?;
            let rows: Vec<_> = values.iter().map(|v| {
                let field = definitions.iter().find(|d| d.id == v.field_id()).expect("validated field");
                let mut row = serde_json::json!({"activity_id":v.activity_id(),"field_id":v.field_id(),"field_name":field.name,"data_type":field.data_type});
                match v {
                    sam_domain::activity_udf::FieldValue::Text(v) => row["text"] = serde_json::json!(v.text),
                    sam_domain::activity_udf::FieldValue::Indicator(v) => row["color"] = serde_json::json!(v.color),
                    sam_domain::activity_udf::FieldValue::Integer(v) => row["integer"] = serde_json::json!(v.integer),
                    sam_domain::activity_udf::FieldValue::Number(v) => row["number"] = serde_json::json!(v.number),
                    sam_domain::activity_udf::FieldValue::Exact(v) => row["value"] = serde_json::json!(v.value),
                }
                row
            }).collect();
            super::print_json(&serde_json::json!({"revision":s.revision(), "scope":sam_domain::activity_udf::SCOPE,"definitions":definitions,"values":rows}))?;
        }
        ["activity-code-assignments", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            let codes = sam_commands::activity_code_directory(s.document())?;
            let assignments = sam_commands::activity_code_assignments(s.document())?;
            let rows: Vec<_> = assignments.iter().map(|r| {
                let code = codes.iter().find(|c| c.id == r.code_id).expect("validated code");
                let value = code.values.iter().find(|v| v.id == r.value_id).expect("validated value");
                serde_json::json!({"activity_id":r.activity_id,"code_id":r.code_id,"value_id":r.value_id,"code_name":code.name,"value_name":value.name,"description":value.description})
            }).collect();
            super::print_json(&serde_json::json!({"revision":s.revision(),"scope":sam_domain::activity_codes::SCOPE,"assignments":rows}))?;
        }
        ["activity-code-source-links", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            let source = s.document().source_xer.as_ref().ok_or("This project has no retained XER")?;
            let retained = sam_exchange::source_activity_code_definitions::read_links(source, id)?;
            super::print_json(&serde_json::json!({"revision":s.revision(), "retained_activity_code_links":retained}))?;
        }
        ["activity-codes", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            if let Some(source) = &s.document().source_xer {
                let retained = sam_exchange::source_activity_code_definitions::read(source, id)?;
                super::print_json(&serde_json::json!({
                    "revision": s.revision(),
                    "scope": "retained source project activity code definitions",
                    "retained_project_activity_codes": retained
                }))?;
                return Ok(0);
            }
            let rows = sam_commands::activity_code_directory(s.document())?;
            super::print_json(&serde_json::json!({"revision":s.revision(), "scope":sam_domain::activity_codes::SCOPE,"definitions":rows}))?;
        }
        ["issues", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(), "records":s.document().project_issues}),
)?;
        }
        ["save-issue", path, id, revision, mode, file, tail @ ..] => {
            let replace = match *mode {
                "create" => false,
                "replace" => true,
                _ => return Err("Issue mode must be create or replace".into()),
            };
            let issue =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            explicit_review(path, id, revision, tail, "save-issue", "project_issues", |d| serde_json::to_value(&d.project_issues), |s| {
                explicit_issue_route(s, vec![sam_commands::controls_network::Change::SaveIssue { issue, replace }])
            })?;
        }
        ["remove-issue", path, id, revision, issue_id, tail @ ..] => {
            explicit_review(path, id, revision, tail, "remove-issue", "project_issues", |d| serde_json::to_value(&d.project_issues), |s| {
                explicit_issue_route(s, vec![sam_commands::controls_network::Change::RemoveIssue { id: (*issue_id).into() }])
            })?;
        }
        ["notes", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(), "records":s.document().activity_notes}),
)?;
        }
        ["save-note", path, id, revision, mode, file, tail @ ..] => {
            let replace = match *mode {
                "create" => false,
                "replace" => true,
                _ => return Err("Note mode must be create or replace".into()),
            };
            let note =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            explicit_review(path, id, revision, tail, "save-note", "activity_notes", |d| serde_json::to_value(&d.activity_notes), |s| {
                explicit_network_route(s, vec![sam_commands::activity_network::Change::SaveNote { note, replace }])
            })?;
        }
        ["remove-note", path, id, revision, activity_id, topic_id, tail @ ..] => {
            explicit_review(path, id, revision, tail, "remove-note", "activity_notes", |d| serde_json::to_value(&d.activity_notes), |s| {
                explicit_network_route(s, vec![sam_commands::activity_network::Change::RemoveNote {
                    activity_id: (*activity_id).into(),
                    topic_id: (*topic_id).into(),
                }])
            })?;
        }
        ["step-summary", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            let rows = sam_domain::activity_steps::summarize_document(s.document())?;
            super::print_json(&serde_json::json!({"revision": s.revision(), "activities": rows}))?;
        }
        ["steps", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(), "records":s.document().activity_steps}),
)?;
        }
        ["save-step", path, id, revision, mode, file, tail @ ..] => {
            let replace = match *mode {
                "create" => false,
                "replace" => true,
                _ => return Err("Step mode must be create or replace".into()),
            };
            let step =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            explicit_review(path, id, revision, tail, "save-step", "activity_steps", |d| serde_json::to_value(&d.activity_steps), |s| {
                explicit_network_route(s, vec![sam_commands::activity_network::Change::SaveStep { step, replace }])
            })?;
        }
        ["remove-step", path, id, revision, activity_id, step_id, tail @ ..] => {
            explicit_review(path, id, revision, tail, "remove-step", "activity_steps", |d| serde_json::to_value(&d.activity_steps), |s| {
                explicit_network_route(s, vec![sam_commands::activity_network::Change::RemoveStep {
                    activity_id: (*activity_id).into(),
                    id: (*step_id).into(),
                }])
            })?;
        }
        ["expenses", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.expense_report()?)?;
        }
        ["export-expenses", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_expenses(Path::new(output))?;
            println!("Exported local manual expenses: {output}. No compatibility claim.");
        }
        ["save-performance", path, id, mode, file] => {
            let replace = match *mode {
                "create" => false,
                "replace" => true,
                _ => return Err("Performance mode must be create or replace".into()),
            };
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            s.stage_performance_inputs(&request, replace)?;
            println!(
                "Saved manual performance inputs at revision {}",
                s.save(&mut store)?
);
        }
        ["clear-performance", path, id, revision] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.clear_performance_inputs()?;
            println!("Saved revision {}", s.save(&mut store)?);
        }
        ["performance-inputs", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            let report = s.saved_earned_value();
            super::print_json(&serde_json::json!({
                "revision":s.revision(), "working_copy":s.dirty(),
                "inputs":s.state().performance_inputs,
                "report_available":report.is_ok(), "report_error":report.err(),
            }))?;
        }
        ["saved-earned-value", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.saved_earned_value()?)?;
        }
        ["wbs-schedule-indicators", path, id, file] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.wbs_schedule_indicator_inputs(&request)?)?;
        }
        ["export-wbs-schedule-indicators", path, id, file, output] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?
.export_wbs_schedule_indicators(&request, Path::new(output))?;
            println!(
                "Exported frozen WBS resource schedule indicators: {output}. No compatibility claim."
);
        }
        ["saved-wbs-schedule-indicators", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.saved_wbs_schedule_indicators()?)?;
        }
        ["export-saved-wbs-schedule-indicators", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_saved_wbs_schedule_indicators(Path::new(output))?;
            println!(
                "Exported saved-input frozen WBS resource schedule indicators: {output}. No compatibility claim."
);
        }
        ["schedule-indicators", path, id, file] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.schedule_indicators(&request)?)?;
        }
        ["export-schedule-indicators", path, id, file, output] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_schedule_indicators(&request, Path::new(output))?;
            println!("Exported local resource schedule indicators: {output}. No compatibility claim.");
        }
        ["saved-schedule-indicators", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.saved_schedule_indicators()?)?;
        }
        ["export-saved-schedule-indicators", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_saved_schedule_indicators(Path::new(output))?;
            println!(
                "Exported saved-input local resource schedule indicators: {output}. No compatibility claim."
);
        }
        ["export-saved-earned-value", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_saved_earned_value(Path::new(output))?;
            println!(
                "Exported saved-input manual resource earned cost: {output}. No compatibility claim."
);
        }
        ["wbs-planned-value", path, id, file] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.wbs_planned_value(&request)?)?;
        }
        ["export-wbs-planned-value", path, id, file, output] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_wbs_planned_value(&request, Path::new(output))?;
            println!(
                "Exported frozen WBS resource-only planned value: {output}. No compatibility claim."
);
        }
        ["planned-value", path, id, file] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.planned_value(&request)?)?;
        }
        ["export-planned-value", path, id, file, output] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_planned_value(&request, Path::new(output))?;
            println!("Exported local resource-only planned value: {output}. No compatibility claim.");
        }
        ["earned-value", path, id, file] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.earned_value(&request)?)?;
        }
        ["export-earned-value", path, id, file, output] => {
            let request =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_earned_value(&request, Path::new(output))?;
            println!(
                "Exported manual resource earned-cost scenario: {output}. No compatibility claim."
);
        }
        ["layouts", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.state().activity_layouts)?;
        }
        ["save-layout", path, id, revision, name, mode, file, approval @ ..] if approval.len() <= 1 => {
            let replace = match *mode {
                "create" => false,
                "replace" => true,
                _ => return Err("Layout mode must be create or replace".into()),
            };
            let layout: sam_domain::layouts::ActivityLayout =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let change = sam_commands::LayoutChange::Save { name: (*name).into(), layout: Box::new(layout), replace };
            if s.layout_change_needs_review(&change) && approval.is_empty() {
                super::print_json(&s.preview_layout_change(&change)?)?;
            } else {
                s.apply_layout_change(&change, approval.first().copied())?;
                println!("Saved revision {}", s.save(&mut store)?);
            }
        }
        ["select-layout", path, id, revision, name] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.select_activity_layout(Some(name))?;
            println!("Saved revision {}", s.save(&mut store)?);
        }
        ["reset-layout", path, id, revision] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.select_activity_layout(None)?;
            println!("Saved revision {}", s.save(&mut store)?);
        }
        ["delete-layout", path, id, revision, name, approval @ ..] if approval.len() <= 1 => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let change = sam_commands::LayoutChange::Delete { name: (*name).into() };
            if s.layout_change_needs_review(&change) && approval.is_empty() {
                super::print_json(&s.preview_layout_change(&change)?)?;
            } else {
                s.apply_layout_change(&change, approval.first().copied())?;
                println!("Saved revision {}", s.save(&mut store)?);
            }
        }
        ["reports", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(open_session(&store, id)?.report_definitions())?;
        }
        ["save-report", path, id, revision, name, mode, file, tail @ ..] => {
            let replace = match *mode {
                "create" => false,
                "replace" => true,
                _ => return Err("Report mode must be create or replace".into()),
            };
            let definition: sam_domain::reports::ReportDefinition =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let read = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&read, id)?;
            expected(&session, revision)?;
            let review_required = definition.uses_baseline_variables()
                || session.report_definitions().get(*name).is_some_and(|old| old.uses_baseline_variables());
            let approval = match tail {
                [] if review_required => {
                    let (sheet, hash) = session.preview_report_save(name, &definition, replace)?;
                    super::print_json(&serde_json::json!({
                        "preview_sha256": hash, "baseline_header": sheet.baseline_page_text(&sheet.header),
                        "baseline_footer": sheet.baseline_page_text(&sheet.footer), "sheet": sheet,
                    }))?;
                    return Ok(0);
                }
                [] => None,
                [hash] => Some(*hash),
                _ => return Err("Supply one report Preview SHA-256.".into()),
            };
            if let Some(hash) = approval && hash != session.preview_report_save(name, &definition, replace)?.1 {
                return Err("Report Preview mismatch. Review the report again.".into());
            }
            drop(read);
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            if let Some(hash) = approval && hash != s.preview_report_save(name, &definition, replace)?.1 {
                return Err("Report Preview mismatch. Review the report again.".into());
            }
            s.save_report_definition(name, definition, replace)?;
            println!("Saved revision {}", s.save(&mut store)?);
        }
        ["delete-report", path, id, revision, name] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.delete_report_definition(name)?;
            println!("Saved revision {}", s.save(&mut store)?);
        }
        ["run-report", path, id, name] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.run_report(name)?)?;
        }
        ["website-options", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.website_default_options())?;
        }
        ["publish-website", path, id, options, folder] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&store, id)?;
            let options: sam_commands::WebsiteOptions = if *options == "default" {
                session.website_default_options()
            } else {
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(options))?)?
            };
            let written = session.publish_website(&options, Path::new(folder))?;
            println!("Published {} files to {folder}: {}", written.len(), written.join(", "));
        }
        ["export-report-csv", path, id, name, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_report_csv(name, Path::new(output))?;
            println!(
                "Exported report CSV: {output}. Values only; run-report prints the JSON sheet. Potential formula prefixes are refused; signed numbers are written."
);
        }
        ["source-reports"] => {
            for r in sam_commands::compat_builtin_reports::builtin_reports()? {
                let group = if r.group.is_empty() { "(group not captured)".to_owned() } else { r.group.join(" / ") };
                let runs = if r.runnable { "runs" } else { "definition not captured" };
                println!("{}  |  {}  |  {}  |  {}  |  {runs}", r.id, r.name, group, r.scope);
            }
        }
        ["run-source-report", path, id, report, kind, output, rest @ ..] if rest.len() <= 1 => {
            let file = sam_commands::compat_builtin_reports::file_kind(kind)?;
            let run_date = sam_commands::compat_builtin_reports::run_date(rest.first().copied())?;
            let store = Workspace::open_read_only(Path::new(path))?;
            let out = open_session(&store, id)?.export_builtin_report(report, run_date, file, Path::new(output))?;
            println!("{} written to {output} ({} records).", out.name, out.records);
        }
        ["activity-report", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.activity_report()?)?;
        }
        ["export-activity-report", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_activity_report(Path::new(output))?;
            println!(
                "Exported activity report: {output}. Local layout and ordinary CPM; no compatibility claim."
);
        }
        ["export-activity-layout-csv", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_activity_layout_csv(Path::new(output))?;
            println!(
                "Exported active layout CSV: {output}. Values only; export activity-report JSON for provenance. Potential formula prefixes are refused; signed numbers are written; spreadsheets may reinterpret other values."
);
        }
        [
            operation @ ("compare-baseline" | "export-compare-baseline"),
            path,
            id,
            slot,
            rest @ ..,
        ] => {
            if (*operation == "compare-baseline" && !rest.is_empty())
                || (*operation == "export-compare-baseline" && rest.len() != 1)
            {
                return Err(
                    "compare-baseline takes SLOT; export-compare-baseline takes SLOT NEW_JSON"
.into(),
);
            }
            use sam_domain::baselines::BaselineSlot;
            let slot = match *slot {
                "project" => BaselineSlot::Project,
                "primary" => BaselineSlot::Primary,
                "secondary" => BaselineSlot::Secondary,
                "tertiary" => BaselineSlot::Tertiary,
                _ => {
                    return Err(
                        "Baseline slot must be project, primary, secondary or tertiary".into(),
);
                }
            };
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&store, id)?;
            if *operation == "compare-baseline" {
                super::print_json(&session.compare_baseline(slot)?)?;
            } else {
                session.export_baseline_comparison(slot, Path::new(rest[0]))?;
                println!(
                    "Exported local baseline comparison: {}. No compatibility claim.",
                    rest[0]
);
            }
        }
        ["import-baselines", path, id, revision] => {
            let(saved,report)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::ImportFromSource)?;
            super::print_json(&serde_json::json!({"revision":saved,"imported_baseline_ids":report.imported_ids}))?;
        }
        ["capture-baseline", path, id, revision, name] => {
            let(saved,report)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::Capture{name:(*name).into()})?;
            super::print_json(&serde_json::json!({"revision":saved,"baseline_id":report.captured_id}))?;
        }
        ["baselines", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(),"baselines":s.list_baselines(),"assignments":s.state().baseline_assignments,"unassigned_slot":"current_project","scope":"Local snapshots and paired CPM comparison; manual resource earned-cost CLI is separate, no full earned-value or compatibility claim"}),
)?;
        }
        ["remove-baseline", path, id, revision, baseline_id] => {
            let(saved,_)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::Remove{id:(*baseline_id).into()})?;
            println!("Saved revision {saved}. Earlier revisions retain the snapshot.");
        }
        ["restore-baseline", path, id, revision, baseline_id, destination_id] => {
            let mut store = Workspace::open(Path::new(path))?;
            let (owner_revision, restored_revision) = Session::restore_baseline_project(
                &mut store, id, revision.parse::<i64>().map_err(|error| error.to_string())?, baseline_id, destination_id,
)?;
            super::print_json(&serde_json::json!({
                "owner_revision": owner_revision,
                "restored_project_id": destination_id,
                "restored_revision": restored_revision,
            }))?;
        }
        ["assign-baseline", path, id, revision, slot, baseline_id] => {
            use sam_domain::baselines::BaselineSlot;
            let slot = match *slot {
                "project" => BaselineSlot::Project,
                "primary" => BaselineSlot::Primary,
                "secondary" => BaselineSlot::Secondary,
                "tertiary" => BaselineSlot::Tertiary,
                _ => {
                    return Err(
                        "Baseline slot must be project, primary, secondary or tertiary".into(),
);
                }
            };
            let selection=if *baseline_id=="current"{sam_commands::baseline_network::Selection::Current}else{sam_commands::baseline_network::Selection::Snapshot{id:(*baseline_id).into()}};
            let(saved,_)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::Assign{slot,selection})?;
            if saved.to_string()==*revision {println!("Unchanged (revision {saved})");}else{println!("Saved revision {saved}");}
        }
        ["export-baseline", path, id, baseline_id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_baseline(baseline_id, Path::new(output))?;
            println!(
                "Exported immutable local baseline: {output}. Historical output is not current Schedule or compatibility proof."
);
        }
        ["commit", path, id, revision] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            println!("Saved revision {}", s.save(&mut store)?);
        }
        ["create", path] => {
            Workspace::create(Path::new(path))?;
            println!("Created {path}");
        }
        ["list", path] => {
            for p in Workspace::open(Path::new(path))?.list()? {
                println!("{}\t{}\t{}", p.id, p.name, p.revision);
            }
        }
        ["conversion-inventory", path] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let rows: Vec<_> = store.list()?.into_iter().map(|row| {
                match store.load(&row.id) {
                    Ok(record) => serde_json::json!({
                        "id": row.id, "name": row.name, "revision": record.revision,
                        "status": sam_commands::compat_conversion::status(&record.state.document),
                    }),
                    Err(error) => serde_json::json!({
                        "id": row.id, "name": row.name, "revision": row.revision, "unavailable": error,
                    }),
                }
            }).collect();
            super::print_json(&rows)?;
        }
        [operation @ ("preview-conversion" | "commit-conversion"), path, file, tail @ ..] => {
            use sam_commands::compat_conversion;
            let approval = match (*operation, tail) {
                ("preview-conversion", []) => None,
                ("commit-conversion", [identity]) => Some(*identity),
                _ => return Err("Use preview-conversion DB REQUEST.json or commit-conversion DB REQUEST.json PREVIEW_SHA256.".into()),
            };
            let request: compat_conversion::Request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            if let Some(approval) = approval {
                let mut store = Workspace::open(Path::new(path))?;
                super::print_json(&compat_conversion::commit_workspace(&mut store, &request, approval)?)?;
            } else {
                let store = Workspace::open_read_only(Path::new(path))?;
                super::print_json(&compat_conversion::preview_workspace(&store, &request)?)?;
            }
        }
        // One New Project path (U3 wizard request, E1 rules through new_document).
        ["new", path, id, name, start, approval @ ..] if approval.len() <= 1 => {
            let request = sam_domain::new_project::Request {
                id: (*id).into(), name: (*name).into(), planned_start: (*start).into(), confirmed_start: (*start).into(),
                must_finish_by: None, placement: None, manager: None, rate_type: 1,
            };
            let state = sam_commands::new_project::state(&request)?;
            if let Some(sha) = approval.first() {
                let store = &mut Workspace::open(Path::new(path))?;
                let saved = store.commit_new_project(&request, &state, sha)?;
                if sam_commands::finance_dictionary::seed_default_calendar(Path::new(path), id)? {
                    println!("The project took the default financial period calendar.");
                }
                println!("Saved revision {}", saved.revision);
            } else {
                let store = Workspace::open_read_only(Path::new(path))?;
                super::print_json(&store.preview_new_project(&request, &state)?)?;
            }
        }
        ["import", path, file] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = Session::new(import_project(Path::new(file))?)?;
            println!("Saved revision {}", s.save(&mut store)?);
        }
        ["preview-xer", file, encoding, context] => {
            let mut projects = xer_preview(None, file, encoding, context)?;
            if projects.len() == 1 {
                super::print_json(&projects.remove(0).report)?;
            } else {
                let reports: Vec<_> = projects.into_iter().map(|project| project.report).collect();
                super::print_json(&serde_json::json!({"projects": reports}))?;
            }
        }
        ["import-xer", path, file, encoding, context, options @ ..] => {
            reviewed_xer_import(path, xer_preview(Some(path), file, encoding, context)?, &Default::default(), options)?;
        }
        ["import-xer-actions", path, file, encoding, context, choices, options @ ..] => {
            // EXCHANGE-001 part 4: CHOICES_JSON maps project ID to create_new, replace or exclude.
            let projects = xer_preview(Some(path), file, encoding, context)?;
            let choices: std::collections::BTreeMap<String, sam_commands::xer_import_actions::ImportAction> =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(choices))?)?;
            reviewed_xer_import(path, projects, &choices, options)?;
        }
        ["source-report", path, id] => {
            let store = Workspace::open(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(&sam_commands::source_report(s.document())?)?;
        }
        ["export-source", path, id, file] => {
            let store = Workspace::open(Path::new(path))?;
            open_session(&store, id)?.export_original_xer(Path::new(file))?;
            println!("Exported unchanged original source: {file}");
        }
        ["export-xer-names", path, id, file] => {
            let store = Workspace::open(Path::new(path))?;
            let report = open_session(&store, id)?.export_xer_names(Path::new(file))?;
            super::print_json(&report)?;
        }
        ["export-xer-source-edits", path, id, file] => {
            let store = Workspace::open(Path::new(path))?;
            let report = open_session(&store, id)?.export_xer_source_edits(Path::new(file))?;
            super::print_json(&report)?;
        }
        ["prepare-leveling", path, id, revision, request, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            expected(&s, revision)?;
            let proposal = s.prepare_workspace_leveling(&store, &sam_compare::read_bounded(Path::new(request))?)?;
            sam_commands::write_new(
                Path::new(output),
                &serde_json::to_vec_pretty(&proposal).map_err(|e| e.to_string())?,
)?;
            println!(
                "Prepared separate leveling scenario: {output}. Original input and CPM unchanged."
);
        }
        ["accept-leveling", path, id, revision, proposal, backup] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let saved = s.accept_leveling(
                &mut store,
                &sam_compare::read_bounded(Path::new(proposal))?,
                Path::new(backup),
)?;
            println!(
                "Accepted separate leveling scenario at revision {saved}; backup: {backup}. The project inputs and ordinary CPM dates and float are preserved."
);
        }
        ["clear-leveling", path, id, revision] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            if !s.clear_leveling() {
                return Err("No accepted leveling scenario to clear".into());
            }
            println!(
                "Cleared leveling scenario at revision {}",
                s.save(&mut store)?
);
        }
        ["export-leveling", path, id, output] => {
            let store = Workspace::open(Path::new(path))?;
            open_session(&store, id)?.export_leveling(Path::new(output))?;
            println!("Exported separate accepted leveling scenario: {output}");
        }
        ["show", path, id] => {
            let store = Workspace::open(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(),"state":s.state(),"notices":s.notices()}),
)?;
        }
        ["preview-global-names", path, id, revision, file] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            expected(&s, revision)?;
            let bytes = sam_compare::read_bounded(Path::new(file))?;
            let command: Command = sam_domain::strict_json::parse(&bytes)?;
            let Command::GlobalNames { changes } = command else {
                return Err("Expected a global_names command".into());
            };
            let preview = s.preview_global_names(changes)?;
            let token = global_preview_token(id, &s, preview.rows())?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(),"changes":preview.rows(),"removes_accepted_leveling":preview.removes_accepted_leveling(),"preview_token":token,"scope":"Local activity name changes; use apply-preview-global-names with this token to apply these reviewed rows. compatibility unverified"}),
)?;
        }
        [
            "apply-preview-global-names",
            path,
            id,
            revision,
            file,
            token,
        ] => {
            let command: Command =
                sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)?;
            let Command::GlobalNames { changes } = command else {
                return Err("Expected a global_names command".into());
            };
            // Reject invalid or stale previews before opening the workspace writable,
            // which can otherwise change SQLite's journal mode even on refusal.
            {
                let store = Workspace::open_read_only(Path::new(path))?;
                let s = open_session(&store, id)?;
                expected(&s, revision)?;
                let preview = s.preview_global_names(changes.clone())?;
                if global_preview_token(id, &s, preview.rows())? != *token {
                    return Err(
                        "Preview token does not match the current project and command; preview again."
.into(),
);
                }
            }
            // Revalidate against the writable session: the project may have changed
            // between the read-only preflight and this open.
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let preview = s.preview_global_names(changes)?;
            if global_preview_token(id, &s, preview.rows())? != *token {
                return Err(
                    "Preview token does not match the current project and command; preview again."
.into(),
);
            }
            let removes_leveling = preview.removes_accepted_leveling();
            s.apply_global_names_preview(preview)?;
            println!("Saved revision {}", s.save(&mut store)?);
            if removes_leveling {
                eprintln!(
                    "Accepted leveling scenario removed; restore its saved revision to recover."
);
            }
        }
        ["apply", path, id, revision, file] => {
            let bytes = sam_compare::read_bounded(Path::new(file))?;
            let command: Command = sam_domain::strict_json::parse(&bytes)?;
            if let Command::GlobalNames { changes } = &command {
                let store = Workspace::open_read_only(Path::new(path))?;
                let s = open_session(&store, id)?;
                expected(&s, revision)?;
                if s.preview_global_names(changes.clone())?.removes_accepted_leveling() {
                    return Err("This change would remove the accepted leveling scenario. Use preview-global-names to review the consequence, then apply-preview-global-names with its token to proceed.".into());
                }
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            if let Command::GlobalNames { changes } = &command {
                eprintln!(
                    "This is an unbound direct apply. To apply reviewed rows use preview-global-names and apply-preview-global-names."
);
                if s.preview_global_names(changes.clone())?
.removes_accepted_leveling()
                {
                    return Err("This change would remove the accepted leveling scenario. Use preview-global-names to review the consequence, then apply-preview-global-names with its token to proceed.".into());
                }
            }
            let notice = match &command {
                Command::MandatoryStart {
                    id,
                    date: Some(date),
                } => Some((sam_engine::PrimaryKind::MandatoryStart, id, date)),
                Command::MandatoryFinish {
                    id,
                    date: Some(date),
                } => Some((sam_engine::PrimaryKind::MandatoryFinish, id, date)),
                Command::StartOn {
                    id,
                    date: Some(date),
                } => Some((sam_engine::PrimaryKind::StartOn, id, date)),
                Command::FinishOn {
                    id,
                    date: Some(date),
                } => Some((sam_engine::PrimaryKind::FinishOn, id, date)),
                _ => None,
            };
            if let Some((kind, id, date)) = notice {
                let input = &s.document().input;
                let activity = input
.activities
.iter()
.find(|a| &a.id == id)
.ok_or("Unknown activity")?;
                let calendar = input
.calendar_by_id(&activity.calendar)
.ok_or("Unknown Calendar ID")?;
                // The rules' reading, the one Schedule uses (the retired engine's rounding is not shown).
                match sam_engine::compat::constraint_placement(calendar, date, kind, activity) {
                    Ok(Some(notice)) => eprintln!(
                        "Warning before Apply: {}",
                        notice.format_with(str::to_owned)
),
                    Ok(None) => {}
                    Err(error) => eprintln!("Constraint calendar warning unavailable: {error}"),
                }
            }
            if matches!(&command, sam_commands::Command::SetActivityWorkType { .. }) {
                eprintln!(
                    "Input choice only: durations, units and rates are preserved. A changed pair clears Schedule results. {}",
                    sam_commands::RESOURCE_SCHEDULE_SCOPE
);
            }
            if matches!(
                &command,
                sam_commands::Command::AssignedActivityProgress { .. }
) {
                eprintln!("{}", sam_commands::ASSIGNMENT_PROGRESS_SCOPE);
            }
            let had_leveling = s.state().accepted_leveling.is_some();
            s.execute(command)?;
            println!("Saved revision {}", s.save(&mut store)?);
            if had_leveling && s.state().accepted_leveling.is_none() {
                eprintln!(
                    "Accepted leveling scenario removed; restore its saved revision to recover."
);
            }
        }
        ["set-constraints", path, id, revision, activity, rest @ ..] => {
            // CONSTRAINTS-2: standard-rules primary and secondary constraints. "none" as the primary clears both;
            // as_late_as_possible takes no date. N19: --primary-description and --secondary-description set a
            // slot's description ("" clears it); without them a slot keeps its description.
            const USAGE: &str = "Use workspace set-constraints DB ID REVISION ACTIVITY PRIMARY [DATE] [SECONDARY DATE] [--primary-description TEXT] [--secondary-description TEXT]";
            let split = rest.iter().position(|word| word.starts_with("--")).unwrap_or(rest.len());
            let (positional, options) = rest.split_at(split);
            let mut descriptions: [Option<String>; 2] = [None, None];
            let mut options = options.iter();
            while let Some(option) = options.next() {
                let slot = match *option {
                    "--primary-description" => 0,
                    "--secondary-description" => 1,
                    _ => return Err(USAGE.into()),
                };
                let text = options.next().ok_or_else(|| format!("{option} needs a text (\"\" clears the description)"))?;
                descriptions[slot] = Some(text.to_string());
            }
            let mut words = positional.iter();
            let mut next = |label: &str, slot: usize| -> Result<Option<sam_commands::compat_constraints::ConstraintInput>, String> {
                let Some(kind) = words.next() else { return Ok(None) };
                if *kind == "none" { return Ok(None); }
                let date = if *kind == "as_late_as_possible" { None } else {
                    Some(words.next().ok_or_else(|| format!("{label} {kind} needs a date (YYYY-MM-DD HH:MM)"))?.to_string())
                };
                Ok(Some(sam_commands::compat_constraints::ConstraintInput { kind: kind.to_string(), date, description: descriptions[slot].clone() }))
            };
            let primary = next("Primary", 0)?;
            let secondary = next("Secondary", 1)?;
            if words.next().is_some() {
                return Err(USAGE.into());
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let described = sam_commands::constraint_descriptions::of_activity(s.document(), activity)?.iter().any(Option::is_some);
            if descriptions.iter().any(Option::is_some) || described {
                // Descriptions are activity details: the reviewed activity-network route holds their authority and
                // records who changed them (SAM_ACTOR or the operating system user) and when.
                let request = sam_commands::activity_network::Request {
                    expected_revision: s.revision(),
                    changes: vec![sam_commands::activity_network::Change::SetActivityConstraints { id: activity.to_string(), primary, secondary }],
                    schedule: false,
                };
                let current = sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() };
                let mut staged = sam_commands::activity_network::stage(current, &request)?;
                println!("Saved revision {}", staged.save(&mut store)?);
            } else {
                s.execute(Command::SetActivityConstraints { id: activity.to_string(), primary, secondary })?;
                println!("Saved revision {}", s.save(&mut store)?);
            }
        }
        ["constraint-descriptions", path, id, activity] => {
            // N19: an activity's constraint descriptions with who changed them and when (UTC).
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            let [primary, secondary] = sam_commands::constraint_descriptions::of_activity(s.document(), activity)?;
            let entry = |slot: Option<(String, String, String)>| slot.map(|(description, changed_by, changed_at)| {
                serde_json::json!({"description": description, "changed_by": changed_by, "changed_at": changed_at})
            });
            super::print_json(&serde_json::json!({"activity_id": activity, "primary": entry(primary), "secondary": entry(secondary),
                "note": "Source constraint descriptions, built from the release notes; unconfirmed until compared with the 26.10 release"}))?;
        }
        ["prepare-group-leveling", path, request, output] => {
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            let proposal = sam_commands::leveling_group::prepare_leveling(&store, request)?;
            sam_commands::write_new(
                Path::new(output),
                &serde_json::to_vec_pretty(&proposal).map_err(|error| error.to_string())?,
)?;
        }
        ["accept-group-leveling", path, proposal, backup] => {
            let proposal = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(proposal))?)?;
            let mut store = Workspace::open(Path::new(path))?;
            super::print_json(&sam_commands::leveling_group::accept_leveling(&mut store, proposal, Path::new(backup))?)?;
        }
        ["group-leveling-options", path, request] => {
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let mut store = Workspace::open(Path::new(path))?;
            super::print_json(&sam_commands::leveling_group::save_options(&mut store, request)?)?;
        }
        ["group-options" | "preview-group-options", path, request, choice] => {
            let choice = match *choice {
                "selected" => sam_commands::project_group::SavedOptions::Selected,
                "default" => sam_commands::project_group::SavedOptions::Default,
                _ => return Err("Group options action must be selected or default".into()),
            };
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&sam_commands::project_group::preview_saved_options(&store, request, choice)?)?;
        }
        ["commit-group-options", path, request, choice, preview_sha256] => {
            let choice = match *choice {
                "selected" => sam_commands::project_group::SavedOptions::Selected,
                "default" => sam_commands::project_group::SavedOptions::Default,
                _ => return Err("Group options action must be selected or default".into()),
            };
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let mut store = Workspace::open(Path::new(path))?;
            let projects = sam_commands::project_group::persist_saved_options(&mut store, request, choice, preview_sha256)?;
            super::print_json(&serde_json::json!({"projects": projects}))?;
        }
        ["schedule-group" | "preview-group-schedule", path, request] => {
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            let preview = sam_commands::group_schedule_review::preview_saved(&store, request)?;
            super::print_json(&serde_json::json!({
                "projects": preview.projects(),
                "options_from": preview.source(),
                "preview_sha256": preview.preview_sha256(),
                "lines": preview.lines(),
            }))?;
        }
        ["commit-group-schedule", path, request, preview_sha256] => {
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let mut store = Workspace::open(Path::new(path))?;
            let projects = sam_commands::group_schedule_review::commit_saved(&mut store, request, preview_sha256)?;
            super::print_json(&serde_json::json!({"projects": projects}))?;
        }
        ["group-default", path, request] => {
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&sam_commands::project_group::default_report_saved(&store, request)?)?;
        }
        ["export-xer-group", path, request, file] | ["export-xer-group", path, request, file, _] => {
            let request = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(request))?)?;
            let store = Workspace::open_read_only(Path::new(path))?;
            if let Some(approved) = args.get(4) {
                super::print_json(&sam_commands::project_group::commit_xer_saved(&store, request, Path::new(file), approved)?)?;
            } else {
                super::print_json(&sam_commands::project_group::preview_xer_saved(&store, request, Path::new(file))?)?;
            }
        }
        ["schedule" | "preview-schedule", path, id, revision]
        | ["schedule" | "preview-schedule", path, id, revision, _] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&store, id)?;
            expected(&session, revision)?;
            let preview = session.preview_schedule(Some(&store), args.get(4).copied())?;
            super::print_json(&serde_json::json!({
                "project": id,
                "revision": session.revision(),
                "preview_sha256": preview.preview_sha256()?,
                "lines": preview.lines(),
            }))?;
        }
        ["commit-schedule", path, id, revision, approved]
        | ["commit-schedule", path, id, revision, approved, _] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut session = open_session(&store, id)?;
            expected(&session, revision)?;
            let preview = session.preview_schedule(Some(&store), args.get(5).copied())?;
            if preview.preview_sha256()? != *approved {
                return Err("Schedule differs from the Preview. Nothing was saved.".into());
            }
            session.apply_review_preview(preview)?;
            let saved = session.save(&mut store)?;
            println!("Scheduled and saved revision {saved}");
            // returns, so Schedule does not wait for it; an export before it is stored rebuilds the file as before.
            if session.document().source_xer.is_some() {
                sam_commands::xer_export::mark_base_pending(Path::new(path), id, saved);
                spawn_export_base_builder(path, id);
            }
        }
        ["build-export-base", path, id] => {
            // Internal (started by commit-schedule): builds the calculated XER of the project's head and stores it as
            // the head's export base when the head is still what it was read as.
            sam_commands::xer_export::build_export_base(Path::new(path), id)?;
        }
        ["export", path, id, format, file] => {
            let store = Workspace::open(Path::new(path))?;
            let s = open_session(&store, id)?;
            match *format {
                "sam" => s.export_document_only(Path::new(file))?,
                "csv" => s.export_csv(Path::new(file))?,
                _ => return Err("Format must be sam or csv".into()),
            }
            if s.state().accepted_leveling.is_some() {
                eprintln!(
                    "Input-only SAM document: accepted leveling is excluded. Use export-leveling, export-revision or backup to retain it."
);
            }
            if !s.state().baselines.is_empty() {
                eprintln!(
                    "Document/CPM-only export: local baselines and assignments are excluded. Use export-baseline, export-revision or backup to retain them."
);
            }
            if s.state().performance_inputs.is_some() {
                eprintln!(
                    "Document/CPM-only export: saved manual performance inputs are excluded. Use export-revision or backup to retain them."
);
            }
            if !s.state().activity_layouts.is_empty() {
                eprintln!(
                    "Saved layouts are excluded from this document/CPM export. Use export-activity-report for the active layout, or export-revision/backup to retain all layouts."
);
            }
            println!("Exported {file}");
        }
        ["export-xer", path, id, date, currency, file, mode, approval @ ..] => {
            sam_exchange::trace_phase("export-xer start");
            let store = Workspace::open_read_only_deferred(Path::new(path))?;
            // printed or written only after it passes, and a project the check sets aside is opened again the
            // ordinary way.
            if crate::exchange_shared::export_from_base(&store, id, Path::new(file), date, currency, mode, approval)? {
                return Ok(0);
            }
            sam_exchange::trace_phase("base not served");
            let (s, check_owed) = Session::open_unverified(&store, id)?;
            sam_exchange::trace_phase("session opened");
            let obs = store.obs()?;
            if crate::exchange_shared::review_overlapped(&store, &s, check_owed, Path::new(file), date, currency, Some(&obs), mode, approval)? {
                print_notices(&s);
            } else {
                let s = open_session(&store, id)?;
                crate::exchange_shared::review(&s, Path::new(file), date, currency, Some(&obs), mode, approval)?;
            }
        }
        ["history", path, id] => {
            super::print_json(&Workspace::open(Path::new(path))?.history(id)?)?;
        }
        ["export-revision", path, id, revision, file] => {
            let store = Workspace::open(Path::new(path))?;
            let receipt = sam_commands::export_revision(
                &store,
                id,
                revision.parse::<i64>().map_err(|e| e.to_string())?,
                Path::new(file),
)?;
            super::print_json(&receipt)?;
        }
        ["restore", path, id, revision, old] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s =
                Session::recover(&store, id, old.parse::<i64>().map_err(|e| e.to_string())?)?;
            expected(&s, revision)?;
            print_notices(&s);
            println!("Recovered into revision {}", s.save(&mut store)?);
        }
        ["backup", path, to] => {
            Workspace::open(Path::new(path))?.backup(Path::new(to))?;
            println!("Backup verified: {to}");
        }
        // ADMIN-DB (B32): schema status and upgrade, rotated backups, single-project restore.
        ["schema", path] => super::print_json(&Workspace::open_read_only(Path::new(path))?.schema_status()?)?,
        ["upgrade", path, backup] => super::print_json(&Workspace::open(Path::new(path))?.upgrade(Path::new(backup))?)?,
        ["backup-rotate", path, folder, keep] => {
            let keep = keep.parse::<usize>().map_err(|_| "KEEP is a whole number of backups to keep")?;
            let (made, removed) = Workspace::open(Path::new(path))?.backup_rotated(Path::new(folder), keep)?;
            super::print_json(&serde_json::json!({"backup": made, "removed": removed}))?;
        }
        ["backup-projects", backup] => super::print_json(&Workspace::backup_projects(Path::new(backup))?)?,
        ["restore-project", path, backup, project] => {
            let revision = Workspace::open(Path::new(path))?.restore_project_from(Path::new(backup), project, None)?;
            println!("Project {project} restored from {backup} as a new project at revision {revision}");
        }
        ["restore-project", path, backup, project, expected] => {
            let expected = expected.parse::<i64>().map_err(|_| "EXPECTED_REVISION is the project's current revision")?;
            let revision = Workspace::open(Path::new(path))?.restore_project_from(Path::new(backup), project, Some(expected))?;
            println!("Project {project} restored from {backup} as revision {revision}");
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}
fn xer_preview(
    workspace: Option<&str>,
    file: &str,
    encoding: &str,
    context: &str,
) -> Result<Vec<sam_exchange::project_import::Preview>, String> {
    let context = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(context))?)?;
    // The database the file goes into: the workspace's global calendars, plus SAM_IMPORT_GLOBAL_DATA.
    let existing = match workspace {
        Some(path) => sam_commands::workspace_global_data(&Workspace::open_read_only(Path::new(path))?)?,
        None => Default::default(),
    };
    sam_commands::preview_workspace_xer_into(
        Path::new(file),
        sam_exchange::TextEncoding::parse(encoding)?,
        context,
        &sam_commands::with_environment_global_data(existing)?,
)
}

fn reviewed_xer_import(
    path: &str,
    projects: Vec<sam_exchange::project_import::Preview>,
    choices: &std::collections::BTreeMap<String, sam_commands::xer_import_actions::ImportAction>,
    options: &[&str],
) -> Result<(), String> {
    use sam_commands::xer_import_actions::{commit_reviewed_at_with_policy, review_with_policy};
    let path = Path::new(path);
    let store = Workspace::open_read_only(path)?;
    let (policy, approval) = xer_review_opts(&store, options)?;
    match approval {
        [] => {
            let plan = review_with_policy(&store, &projects, choices, policy)?;
            let reports: Vec<_> = projects.into_iter().map(|p| p.report).collect();
            let managers = plan.obs.map(|obs| serde_json::json!({
                "obs_revision": obs.obs_revision,
                "additions": obs.additions,
                "updates": obs.updates,
                "projects": obs.projects,
                "manager_paths": obs.manager_paths,
                "notes": obs.notes,
            }));
            super::print_json(&serde_json::json!({
                "preview_sha256": plan.preview_sha256,
                "actions": plan.rows,
                "responsible_manager_policy": plan.policy,
                "obs_import": managers,
                "projects": reports,
                "written": false,
            }))
        }
        [approval] => {
            drop(store);
            let ids: Vec<String> = projects.iter().map(|p| p.document.input.project.id.clone()).collect();
            let receipt = commit_reviewed_at_with_policy(path, projects, choices, policy, approval)?;
            for id in &ids {
                // A project that was added takes the default financial period calendar (replaced ones keep their own).
                let _ = sam_commands::finance_dictionary::seed_default_calendar(path, id);
            }
            super::print_json(&receipt)
        }
        _ => Err("Give one optional Preview SHA-256 to commit the XER import.".into()),
    }
}

/// Starts `workspace build-export-base` for a project as a separate process that outlives this one. On Windows a plain
/// child would inherit this process's output pipe and a script waiting for this command would wait for the build
/// (measured: Schedule Commit then took as long as the build), so Windows PowerShell's Start-Process starts it through
/// the shell, which passes no handle on. Elsewhere a child with null standard streams in its own process group is
/// enough. Failure to start it only means the export rebuilds the file.
fn spawn_export_base_builder(path: &str, id: &str) {
    use std::process::{Command, Stdio};
    let Ok(exe) = std::env::current_exe() else { return };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let quote = |text: &str| text.replace(char::from(39), "''");
        let script = format!(
            "Start-Process -WindowStyle Hidden -FilePath '{}' -ArgumentList '\"workspace\" \"build-export-base\" \"{}\" \"{}\"'",
            quote(&exe.to_string_lossy()), quote(path), quote(id),
);
        let _ = Command::new("powershell")
.args(["-NoProfile", "-NonInteractive", "-Command", &script])
.stdin(Stdio::null())
.stdout(Stdio::null())
.stderr(Stdio::null())
.creation_flags(0x0800_0000)
.status();
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        let _ = Command::new(exe)
.args(["workspace", "build-export-base", path, id])
.stdin(Stdio::null())
.stdout(Stdio::null())
.stderr(Stdio::null())
.process_group(0)
.spawn();
    }
}
fn print_notices(s: &Session) {
    for notice in s.notices() {
        eprintln!("Notice: {notice}");
    }
}
/// Preview and Commit for the explicit one-record saves. Without a trailing PREVIEW_SHA256 the
/// command prints the Preview (its hash and the exact rows before and after) and writes nothing.
/// With one, it stages the same change again, refuses a stale revision or a different Preview,
/// and commits exactly that staged state through the same group transaction as commit-network.
fn explicit_review(
    path: &str,
    id: &str,
    revision: &str,
    tail: &[&str],
    command: &str,
    collection: &str,
    rows: impl Fn(&sam_domain::workspace::ProjectDocument) -> Result<serde_json::Value, serde_json::Error>,
    stage: impl FnOnce(&Session) -> Result<Session, String>,
) -> Result<(), String> {
    let approval = match tail {
        [] => None,
        [identity] => Some(*identity),
        _ => return Err(format!("Use {command} with at most one trailing PREVIEW_SHA256 after the arguments.")),
    };
    let store = Workspace::open_read_only(Path::new(path))?;
    let current = open_session(&store, id)?;
    expected(&current, revision)?;
    let staged = stage(&current)?;
    let preview_sha256 = sam_commands::lan::preview_identity([(staged.revision(), staged.state())])?;
    let before = rows(current.document()).map_err(|e| e.to_string())?;
    let after = rows(staged.document()).map_err(|e| e.to_string())?;
    let rows_only_in = |a: &serde_json::Value, b: &serde_json::Value| -> Vec<serde_json::Value> {
        let b = b.as_array().cloned().unwrap_or_default();
        a.as_array().cloned().unwrap_or_default().into_iter().filter(|row| !b.contains(row)).collect()
    };
    match approval {
        None => super::print_json(&serde_json::json!({
            "command": command,
            "expected_revision": current.revision(),
            "collection": collection,
            "preview_sha256": preview_sha256,
            "before": rows_only_in(&before, &after),
            "after": rows_only_in(&after, &before),
            "written": false,
        })),
        Some(approval) => {
            if approval != preview_sha256 {
                return Err("Preview mismatch. Run the command without the approval to see the Preview again.".into());
            }
            drop(store);
            let saved = Workspace::open(Path::new(path))?
.save_project_group([(staged.revision(), staged.state(), staged.dirty())])?[0];
            println!("Saved revision {saved}");
            Ok(())
        }
    }
}
/// The explicit one-record save-note, save-step and remove-* commands stage through the
/// activity-network route's own authority (the same one preview-network uses), so these
/// families are never written by the generic apply route.
fn explicit_network_route(s: &Session, changes: Vec<sam_commands::activity_network::Change>) -> Result<Session, String> {
    sam_commands::activity_network::stage(
        sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &sam_commands::activity_network::Request { expected_revision: s.revision(), changes, schedule: false },
)
}

/// The explicit save-issue and remove-issue commands stage through the controls route's own
/// authority (the one preview-controls uses).
fn explicit_issue_route(s: &Session, changes: Vec<sam_commands::controls_network::Change>) -> Result<Session, String> {
    sam_commands::controls_network::stage(
        sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &sam_commands::controls_network::Request { expected_revision: s.revision(), changes, comparison_slot: sam_domain::baselines::BaselineSlot::Project },
)
}

/// `ACTIVITY [PRED_LEVELS SUCC_LEVELS] [--text]` for trace-logic (INTERFACE-010).
pub(crate) fn trace_args<'a>(tail: &[&'a str]) -> Result<(&'a str, sam_commands::trace_logic::Options, bool), String> {
    let text = tail.last() == Some(&"--text");
    let rest = if text { &tail[..tail.len() - 1] } else { tail };
    let level = |s: &str| s.parse::<u8>().map_err(|_| format!("Levels are whole numbers from 0 to {}", sam_commands::trace_logic::MAX_LEVELS));
    match rest {
        [activity] => Ok((activity, Default::default(), text)),
        [activity, p, s] => Ok((activity, sam_commands::trace_logic::Options { predecessor_levels: level(p)?, successor_levels: level(s)? }, text)),
        _ => Err("Use trace-logic ... ACTIVITY [PREDECESSOR_LEVELS SUCCESSOR_LEVELS] [--text]".into()),
    }
}

fn open_session(store: &Workspace, id: &str) -> Result<Session, String> {
    let s = Session::open(store, id)?;
    print_notices(&s);
    Ok(s)
}
