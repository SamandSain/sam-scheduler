use sam_commands::{Command, Session};
use sam_storage::Workspace;
use sha2::{Digest, Sha256};
use std::path::Path;
pub const HELP: &str = "\nLocal workspaces:\n  workspace user-preferences DB\n  workspace preview-user-preferences DB CHANGE.json\n  workspace commit-user-preferences DB CHANGE.json APPROVAL_CODE\n  workspace role-limits DB ID WINDOW.json\n  workspace project-detail DB ID REQUEST.json\n  workspace performance-fields DB ID [NEW_CSV]\n  workspace set-constraints DB ID REVISION ACTIVITY PRIMARY [DATE] [SECONDARY DATE] [--primary-description TEXT] [--secondary-description TEXT] [APPROVAL_CODE]\n  workspace constraint-descriptions DB ID ACTIVITY\n  workspace schedule-log DB ID NEW_LOG\n  workspace reflection-report DB ID [NEW_JSON]\n  workspace preview-reflection DB ID REQUEST.json\n  workspace commit-reflection DB ID REQUEST.json APPROVAL_CODE\n  workspace udf-report DB ID [NEW_JSON]\n  workspace preview-udfs DB ID REQUEST.json\n  workspace commit-udfs DB ID REQUEST.json APPROVAL_CODE\n  workspace summary-report DB ID [NEW_JSON]\n  workspace preview-summary DB ID REQUEST.json\n  workspace commit-summary DB ID REQUEST.json APPROVAL_CODE\n  workspace enterprise-codes DB\n  workspace preview-enterprise-codes DB REQUEST.json\n  workspace commit-enterprise-codes DB REQUEST.json APPROVAL_CODE\n  workspace codes-report DB ID [NEW_JSON]\n  workspace preview-codes DB ID REQUEST.json\n  workspace commit-codes DB ID REQUEST.json APPROVAL_CODE\n  workspace preview-activity-codes DB ID REQUEST.json\n  workspace commit-activity-codes DB ID REQUEST.json APPROVAL_CODE\n  workspace preview-activity-udfs DB ID REQUEST.json\n  workspace commit-activity-udfs DB ID REQUEST.json APPROVAL_CODE\n  workspace float-path-context DB ID [NEW_JSON]\n  workspace float-path-report DB ID REQUEST.json [NEW_JSON]\n  workspace longest-path-report DB ID [NEW_JSON]\n  workspace circular-relationships DB ID\n  workspace driving-path DB ID ACTIVITY [NEAR_HOURS]\n  workspace trace-logic DB ID ACTIVITY [PREDECESSOR_LEVELS SUCCESSOR_LEVELS] [--text]\n  workspace schedule-comparison DB REQUEST.json NEW_REPORT\n  workspace portfolios DB [NEW_JSON]\n  workspace apply-portfolios DB CHANGE.json [APPROVAL_CODE]\n  workspace obs DB [NEW_JSON]\n  workspace apply-obs DB CHANGE.json [APPROVAL_CODE]\n  workspace obs-from-xer DB XER [APPROVAL_CODE]\n  workspace obs-from-xml DB XML_FILE [APPROVAL_CODE]\n  workspace external-report DB ID [NEW_JSON]\n  workspace criticality-report DB ID [NEW_JSON]\n  workspace preview-baselines DB ID REQUEST.json\n  workspace commit-baselines DB ID REQUEST.json APPROVAL_CODE\n  workspace global-change-report DB ID [NEW_JSON]\n  workspace preview-global-change DB ID REQUEST.json\n  workspace commit-global-change DB ID REQUEST.json APPROVAL_CODE\n  workspace thresholds-report DB ID [NEW_JSON]\n  workspace preview-thresholds DB ID REQUEST.json\n  workspace commit-thresholds DB ID REQUEST.json APPROVAL_CODE\n  workspace controls-report DB ID SLOT [NEW_JSON]\n  workspace risks DB ID [NEW_JSON]\n  workspace preview-risks DB ID REQUEST.json\n  workspace commit-risks DB ID REQUEST.json APPROVAL_CODE\n  workspace risks-from-xer DB ID XER ENCODING NEW_REQUEST_JSON
  workspace risks-from-xml DB ID XML_FILE NEW_REQUEST_JSON
  workspace codes-from-xer DB ID XER ENCODING NEW_REQUEST_JSON\n  workspace thresholds-from-xer DB ID XER ENCODING NEW_REQUEST_JSON\n  workspace enterprise-finance-report DB\n  workspace preview-controls DB ID REQUEST.json\n  workspace commit-controls DB ID REQUEST.json APPROVAL_CODE\n  workspace finance-report DB ID [NEW_JSON]\n  workspace preview-finance DB ID REQUEST.json\n  workspace commit-finance DB ID REQUEST.json APPROVAL_CODE\n  workspace distribution-report DB ID [NEW_JSON]\n  workspace preview-distribution DB ID REQUEST.json\n  workspace commit-distribution DB ID REQUEST.json APPROVAL_CODE\n  workspace availability-report DB ID [NEW_JSON]\n  workspace preview-availability DB ID REQUEST.json\n  workspace commit-availability DB ID REQUEST.json APPROVAL_CODE\n  workspace activity-details DB ID [NEW_JSON]\n  workspace costs-report DB ID [NEW_JSON]\n  workspace preview-costs DB ID REQUEST.json\n  workspace commit-costs DB ID REQUEST.json APPROVAL_CODE\n  workspace resources-report DB ID [NEW_JSON]\n  workspace preview-resources DB ID REQUEST.json\n  workspace commit-resources DB ID REQUEST.json APPROVAL_CODE\n  workspace preview-network DB ID REQUEST.json\n  workspace commit-network DB ID REQUEST.json APPROVAL_CODE\n  workspace apply-actuals-report DB ID DATA_DATE\n  workspace update-progress-report DB ID DATA_DATE [ACTIVITY_ID,ACTIVITY_ID...]\n  workspace project-checker DB REQUEST.json [NEW_REPORT.html]\n  workspace check-schedule DB ID [SETTINGS.json]\n  workspace create NEW_DB\n  workspace global-calendars DB\n  workspace calendar-used-by DB PROJECT_ID CALENDAR_ID\n  workspace catalog-calendar-used-by DB CALENDAR_ID\n  workspace global-calendar DB ID\n  workspace preview-global-calendar DB REQUEST.json\n  workspace commit-global-calendar DB REQUEST.json APPROVAL_CODE\n  workspace convert-calendar DB ID REQUEST.json\n  workspace preview-calendars DB ID REQUEST.json\n  workspace commit-calendars DB ID REQUEST.json APPROVAL_CODE\n  workspace currency-dictionary DB
  workspace preview-currency-dictionary DB REQUEST.json
  workspace commit-currency-dictionary DB REQUEST.json APPROVAL_CODE
  workspace preview-project-record DB ID REQUEST.json
  workspace commit-project-record DB ID REQUEST.json APPROVAL_CODE
  workspace preview-wbs DB ID REQUEST.json\n  workspace commit-wbs DB ID REQUEST.json APPROVAL_CODE\n  workspace list DB\n  workspace conversion-inventory DB\n  workspace preview-conversion DB REQUEST.json\n  workspace commit-conversion DB REQUEST.json APPROVAL_CODE\n  workspace eps DB\n  workspace apply-eps DB CHANGE_JSON [APPROVAL_CODE]\n  workspace eps-move DB NODE_ID up|down [APPROVAL_CODE]\n  workspace eps-copy DB NODE_ID [PARENT_ID] [APPROVAL_CODE]\n  workspace new DB ID NAME START [APPROVAL_CODE]\n  workspace import DB SAM_PROJECT_JSON [APPROVAL_CODE]\n  workspace preview-xer XER ENCODING CONTEXT_JSON\n  workspace import-xer DB XER ENCODING CONTEXT_JSON [policy=POLICY] [APPROVAL_CODE]\n  workspace import-xer-actions DB XER ENCODING CONTEXT_JSON CHOICES_JSON [policy=POLICY] [APPROVAL_CODE]\nFor a file with a project that is already stored (a second update of it): CHOICES_JSON maps each project ID to create_new (adds a copy as ID-1), replace (saves a new revision; the old one stays in Revision History) or exclude, for example {\"MGCC\": \"replace\"}. A project with no choice is created, or refused when its ID is stored. Preview first, then repeat with the approval code.\n  workspace source-report DB ID\n  workspace prepare-resource-copy DB ID MAPPING_JSON NEW_REVIEW_JSON\n  workspace apply-resource-copy DB ID REVIEW_JSON APPROVAL_CODE\n  workspace export-source DB ID NEW_XER\n  workspace export-xer-names DB ID NEW_XER\n  workspace export-xer-source-edits DB ID NEW_XER\n  workspace leveling-source-selection DB ID\n  workspace leveling-source-priorities DB ID\n  workspace prepare-leveling DB ID EXPECTED_REVISION REQUEST_JSON NEW_PROPOSAL_JSON\n  workspace accept-leveling DB ID EXPECTED_REVISION PROPOSAL_JSON NEW_BACKUP_DB\n  workspace clear-leveling DB ID EXPECTED_REVISION [APPROVAL_CODE]\n  workspace export-leveling DB ID NEW_SCENARIO_JSON\n  workspace capture-baseline DB ID EXPECTED_REVISION NAME [APPROVAL_CODE]\n  workspace import-baselines DB ID EXPECTED_REVISION [APPROVAL_CODE]\n  workspace remove-baseline DB ID EXPECTED_REVISION BASELINE_ID [APPROVAL_CODE]\n  workspace restore-baseline DB ID EXPECTED_REVISION BASELINE_ID NEW_PROJECT_ID [APPROVAL_CODE]\n  workspace baselines DB ID\n  workspace save-performance DB ID create|replace REQUEST_JSON [APPROVAL_CODE]\n  workspace clear-performance DB ID EXPECTED_REVISION [APPROVAL_CODE]\n  workspace performance-inputs DB ID\n  workspace wbs-schedule-indicators DB ID REQUEST_JSON\n  workspace export-wbs-schedule-indicators DB ID REQUEST_JSON NEW_JSON\n  workspace saved-wbs-schedule-indicators DB ID\n  workspace export-saved-wbs-schedule-indicators DB ID NEW_JSON\n  workspace schedule-indicators DB ID REQUEST_JSON\n  workspace export-schedule-indicators DB ID REQUEST_JSON NEW_JSON\n  workspace saved-schedule-indicators DB ID\n  workspace export-saved-schedule-indicators DB ID NEW_JSON\n  workspace saved-earned-value DB ID\n  workspace export-saved-earned-value DB ID NEW_JSON\n  workspace wbs-planned-value DB ID REQUEST_JSON\n  workspace export-wbs-planned-value DB ID REQUEST_JSON NEW_REPORT_JSON\n  workspace planned-value DB ID REQUEST_JSON\n  workspace export-planned-value DB ID REQUEST_JSON NEW_REPORT_JSON\n  workspace earned-value DB ID REQUEST_JSON\n  workspace export-earned-value DB ID REQUEST_JSON NEW_JSON\n  workspace compare-baseline DB ID SLOT\n  workspace export-compare-baseline DB ID SLOT NEW_JSON\n  workspace assign-baseline DB ID EXPECTED_REVISION SLOT BASELINE_ID_OR_current [APPROVAL_CODE]\n  workspace export-baseline DB ID BASELINE_ID NEW_JSON\n  workspace layouts DB ID\n  workspace save-layout DB ID EXPECTED_REVISION NAME create|replace LAYOUT_JSON [APPROVAL_CODE]\n  workspace select-layout DB ID EXPECTED_REVISION NAME [APPROVAL_CODE]\n  workspace reset-layout DB ID EXPECTED_REVISION [APPROVAL_CODE]\n  workspace delete-layout DB ID EXPECTED_REVISION NAME [APPROVAL_CODE]\n  workspace reports DB ID\n  workspace save-report DB ID EXPECTED_REVISION NAME create|replace REPORT_JSON [APPROVAL_CODE]\n  workspace delete-report DB ID EXPECTED_REVISION NAME [APPROVAL_CODE]\n  workspace run-report DB ID NAME\n  workspace export-report-csv DB ID NAME NEW_CSV\n  workspace source-reports\n  workspace run-source-report DB ID REPORT_ID html|text NEW_FILE [RUN_DATE]\n    (the built-in reports as HTML or delimited text files; RUN_DATE YYYY-MM-DD, default today)\n  workspace website-options DB ID\n  workspace publish-website DB ID OPTIONS_JSON|default NEW_FOLDER\n  workspace activity-report DB ID\n  workspace export-activity-report DB ID NEW_JSON\n  workspace export-activity-layout-csv DB ID NEW_CSV\n  workspace activity-fields DB ID\n  workspace activity-udf-source DB ID\n  workspace activity-codes DB ID\n  workspace activity-code-assignments DB ID\n  workspace steps DB ID\n  workspace step-summary DB ID\n  workspace save-step DB ID EXPECTED_REVISION create|replace STEP_JSON [APPROVAL_CODE]\n  workspace remove-step DB ID EXPECTED_REVISION ACTIVITY_ID STEP_ID [APPROVAL_CODE]\n  workspace issues DB ID\n  workspace save-issue DB ID EXPECTED_REVISION create|replace ISSUE_JSON [APPROVAL_CODE]\n  workspace remove-issue DB ID EXPECTED_REVISION ISSUE_ID [APPROVAL_CODE]\n  workspace notes DB ID\n  workspace save-note DB ID EXPECTED_REVISION create|replace NOTE_JSON [APPROVAL_CODE]\n  workspace remove-note DB ID EXPECTED_REVISION ACTIVITY_ID TOPIC_ID [APPROVAL_CODE]\n    (save-/remove- note, step and issue: without APPROVAL_CODE the command prints the Preview and writes nothing; with it, it commits exactly that Preview)\n  workspace expenses DB ID\n  workspace export-expenses DB ID NEW_JSON\n  workspace show DB ID\n  workspace commit DB ID EXPECTED_REVISION\n  workspace preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON\n  workspace apply-preview-global-names DB ID EXPECTED_REVISION COMMAND_JSON PREVIEW_TOKEN\n  workspace apply DB ID EXPECTED_REVISION COMMAND_JSON [APPROVAL_CODE]\n  workspace schedule DB ID EXPECTED_REVISION [DATA_DATE] [APPROVAL_CODE]  (DATA_DATE is YYYY-MM-DD HH:MM) (without the code: the Preview; with it, or --approve CODE: the same as commit-schedule)\n  workspace commit-schedule DB ID EXPECTED_REVISION [APPROVAL_CODE] [DATA_DATE]  (DATA_DATE is YYYY-MM-DD HH:MM) (without the code it shows the Preview)\n  workspace group-default DB REQUEST.json\n  workspace schedule-group DB REQUEST_JSON (Preview)\n  workspace commit-group-schedule DB REQUEST_JSON APPROVAL_CODE\n  workspace export-xer-group DB REQUEST_JSON NEW_XER [APPROVAL_CODE]\n  workspace group-options DB REQUEST_JSON selected|default (Preview)\n  workspace commit-group-options DB REQUEST_JSON selected|default APPROVAL_CODE\n  workspace group-leveling-options DB REQUEST_JSON [APPROVAL_CODE]\n  workspace prepare-group-leveling DB REQUEST_JSON NEW_PROPOSAL_JSON\n  workspace accept-group-leveling DB PROPOSAL_JSON NEW_BACKUP_DB\n  workspace export DB ID FORMAT NEW_FILE\n  workspace export-xer DB ID EXPORT_DATE CURRENCY NEW_FILE calculated|inputs [version=XER_VERSION] [APPROVAL_CODE]\n  workspace history DB ID\n  workspace export-revision DB ID REVISION NEW_RECOVERY_FILE\n  workspace restore DB ID EXPECTED_REVISION OLD_REVISION [APPROVAL_CODE]\n  workspace backup DB NEW_DB\n  workspace schema DB\n  workspace upgrade DB NEW_BACKUP_DB\n  workspace backup-rotate DB FOLDER KEEP\n  workspace backup-projects BACKUP_DB\n  workspace restore-project DB BACKUP_DB PROJECT_ID [EXPECTED_REVISION] [APPROVAL_CODE]\n  workspace save-status DB ID REVISION_BEFORE_THE_SAVE [APPROVED_STATE]\n    (APPROVED_STATE: the 64-character digest of the approved Preview's state, or the saved Preview file; without it a moved head is never called Saved)\nLocal EPS batches and examples: the project documentation.\nTwo steps for every command that saves to a workspace, a project or a saved record: the first run shows what would change and an approval code and saves nothing; the same command again with --approve CODE added at the end (or the code as its last word, written APPROVAL_CODE above) saves exactly that. The Preview runs every check the save runs, so a Preview that passes is a save that passes. A code fits only that command on what is saved now: if anything moved, it is refused and a new Preview is needed. A new project from a Preview (new, import-xer, import-xer-actions, the import commands) has its own steps in the same way. time-impact --delete and --save --replace, health mark and health unmark, and submission-pack settings take --approve CODE the same way.\nSTART is explicit YYYY-MM-DD HH:MM. FORMAT: sam or csv.\nExporting a project: workspace export-xer writes a new XER file and shows the exact file in a preview first. Choose calculated to export the last Schedule's dates, or inputs to export only what a planner entered. EXPORT_DATE is YYYY-MM-DD and CURRENCY is a three-letter code such as USD. Existing files are never overwritten.\nBaselines are saved snapshots of a schedule that never change. SLOT is project, primary, secondary or tertiary; current means the live project. A capture needs every change committed first and is refused while a leveling scenario is saved. See the project documentation.\nEditing commands: each is a JSON object tagged with its name. workspace apply reads one of them as its COMMAND_JSON file, for example {\"command\":\"as_late_as_possible\",\"id\":\"A1000\",\"enabled\":true}; it refuses the families that have their own reviewed route and names that route (relationships, names, WBS, notes, steps and activity details go through preview-network and commit-network). preview-network and the other preview and commit pairs read a REQUEST.json holding the commands, for example {\"expected_revision\":3,\"changes\":[{\"command\":\"add_relationship\",\"predecessor\":\"A1000\",\"successor\":\"A1010\",\"relationship_type\":\"FS\",\"lag_hours\":0}]}. A preview writes nothing; a commit saves exactly what its preview showed, and every save checks the project's revision. The commands are:\n  Relationships: add_relationship (FS, SS, FF or SF with predecessor, successor, relationship_type and a signed lag_hours), set_relationship, unlink. Activities: renaming, changing an Activity ID, delete, renumber, paste, notes, steps and activity details go through workspace preview-network and commit-network; workspace apply refuses them and names that route. Creating an activity or changing its duration, constraints or work type (with the name unchanged) uses workspace apply. See the project documentation.\n  Progress: activity_progress sets id, status (not_started, in_progress or completed), actual_start, actual_finish and remaining_duration_hours together; repair_activity_progress takes the same fields. assigned_activity_progress also records every assignment's actual and remaining hours. Apply Actuals: apply-actuals-report lists, and writes nothing, what planned work up to DATA_DATE (YYYY-MM-DD HH:MM) would become progress; save it with preview-network and commit-network and the change {\"command\":\"apply_actuals\",\"data_date\":\"...\"} (lan preview-network and commit-network for a shared project). An optional DATA_DATE on schedule changes the date and calculates in one step. See the project documentation.\n  Constraints: mandatory_start and mandatory_finish take id and date (null removes it); as_late_as_possible takes id and enabled (true sets it, false removes it); set_activity_constraints sets a primary and a secondary constraint. See the project documentation.\n  Work type: upsert_typed_activity changes the activity type and duration together, with previous_id, id, name and wbs; milestones need zero hours. See the project documentation.\n  Calendars: weekly_calendar edits weekdays, shifts and conversion factors (the calendar ID and exceptions stay); calendar_update edits the week and dated exceptions together. See the project documentation.\n  Resources: add_resource and edit_resource take id, name and resource_type (labor, nonlabor or material); delete_resource takes id. Assignments use add_resource_assignment, edit_resource_assignment and remove_resource_assignment with activity_id, resource_id and planned_units_hours and remaining_units_hours as text. set_assignment_fixed_rate takes activity_id, resource_id and units_per_hour (text, or null to clear). Edited resources are not written by the XER export. See the project documentation, the project documentation.\n  Activity fields: save_activity_text_field, save_activity_indicator_field, save_activity_integer_field and save_activity_number_field (id, name, replace) and the matching remove_ commands (id) go through workspace preview-activity-udfs and commit-activity-udfs. Values are set with set_activity_field_text, set_activity_field_indicator (color red, yellow, green or blue), set_activity_field_integer (a whole number written as text) and set_activity_field_number (a decimal written as text with exactly two decimal places), and cleared with the matching clear_ commands. See the project documentation.\n  Activity codes: workspace activity-codes lists the definitions and values; they are saved through workspace preview-activity-codes and commit-activity-codes with save_activity_code_definition, remove_activity_code_definition, save_activity_code_value, set_activity_code_value_parent, move_activity_code_value (code_id, id, direction up or down), set_activity_code_value_color (code_id, id, color #RRGGBB or null) and remove_activity_code_value. Assign with assign_activity_code (activity_id, code_id, value_id, replace); clear_activity_code takes activity_id and code_id. workspace activity-code-assignments shows the current names. See the project documentation.\n  Expenses: save_expense_category takes category {kind, id, name} and replace; remove_expense_category takes id and refuses a category that is in use. save_expense takes expense and replace; remove_expense takes id. See the project documentation.\nGlobal name changes can remove a saved leveling scenario. workspace apply refuses that case; preview-global-names shows the consequence and apply-preview-global-names applies the reviewed change.";
fn legacy_baseline(path:&str,id:&str,revision:&str,change:sam_commands::baseline_network::Change)->Result<(i64,sam_commands::baseline_network::Report),String>{
 let store=Workspace::open_read_only(Path::new(path))?;let current=open_session(&store,id)?;
 let request=sam_commands::baseline_network::Request{expected_revision:revision.parse().map_err(|_|"Enter the saved project revision")?,changes:vec![change]};
 let(p,changed)=sam_commands::baseline_network::preview(sam_commands::lan::ProjectRevision{revision:current.revision(),state:current.state().clone()},&request)?;
 // Existing explicit single-action commands authorize this exact deterministic staged result.
 // No remote result is trusted on this local path; persist only the reviewed state under CAS.
 drop(store);let revision=Workspace::open(Path::new(path))?.save_project_group([(p.project.revision,&p.project.state,changed)])?[0];Ok((revision,p.baseline_report))
}
/// A revision number the command line was given: a wrong word is named and the way to see the real ones is said
///.
pub(crate) fn revision_number(text: &str) -> Result<i64, String> {
    text.trim().parse::<i64>().map_err(|_| {
        format!("The revision must be a whole number such as 3, not {text:?}. `workspace history DB PROJECT_ID` lists a project's revisions.")
    })
}
/// What a save printed, told truthfully: a save that changed nothing makes no revision, so it says that instead of
/// "Saved revision N" with the revision the project already had.
fn say_saved(session: &mut Session, store: &mut Workspace) -> Result<(), String> {
    let before = session.revision();
    let after = session.save(store)?;
    if after == before {
        println!("Nothing changed, so no revision was saved. The project stays at revision {after}.");
    } else {
        println!("Saved revision {after}");
    }
    Ok(())
}
/// The two steps for a saved-project change with no Preview of its own: without an approval code it prints what would change
/// and the code and returns false; with the code of exactly this change on exactly this revision it returns true and the
/// caller saves. Reads only; the workspace is opened for writing afterwards.
fn gate_project(path: &str, id: &str, revision: &str, kind: &str, lines: Vec<String>, request: &impl serde::Serialize, approval: &[&str]) -> Result<bool, String> {
    let store = Workspace::open_read_only(Path::new(path))?;
    let current = open_session(&store, id)?;
    expected(&current, revision)?;
    super::direct_review::confirmed(kind, &lines, &(id, current.revision(), request), approval.first().copied())
}
/// The two steps of a layout save or delete in the shape every other command uses: no code prints what would change and the
/// code (and saves nothing, false); the right code returns true (the caller applies the change and saves); another code is
/// refused in the same words as everywhere else.
fn layout_two_steps(s: &Session, change: &sam_commands::LayoutChange, approval: &[&str]) -> Result<bool, String> {
    let review = s.preview_layout_change(change)?;
    match approval.first() {
        None => {
            super::print_json(&serde_json::json!({
                "revision": review.revision,
                "changes": review.changes,
                "preview": review.changes,
                "preview_sha256": review.preview_sha256,
                "saved": false,
                "next": format!("Nothing was saved. To save exactly this, run the same command again with --approve {} added at the end.", review.preview_sha256),
            }))?;
            Ok(false)
        }
        Some(code) if *code == review.preview_sha256 => Ok(true),
        Some(code) if !super::direct_review::is_code(code) => Err(super::direct_review::not_a_code(code)),
        Some(_) => Err(super::direct_review::REFUSED.into()),
    }
}
/// A Preview runs every check its commit runs: the saved project is opened for reading, the change is staged on it
/// in memory (nothing is written) and anything the commit would refuse is refused here, before a code is printed.
fn dry_run(path: &str, id: &str, revision: &str, stage: impl FnOnce(&mut Session) -> Result<(), String>) -> Result<(), String> {
    let store = Workspace::open_read_only(Path::new(path))?;
    let mut session = open_session(&store, id)?;
    expected(&session, revision)?;
    stage(&mut session)
}
/// `dry_run` on a session that is already open (the project is read once): the change is staged on a copy of it.
fn session_dry_run(session: &Session, stage: impl FnOnce(&mut Session) -> Result<(), String>) -> Result<(), String> {
    let mut staged = Session::from_persisted_state(session.state().clone(), session.revision())?;
    stage(&mut staged)
}
/// `dry_run` for a baseline maintenance change: the same Preview the commit stages (`legacy_baseline`), nothing saved.
fn baseline_check(path: &str, id: &str, revision: &str, change: sam_commands::baseline_network::Change) -> Result<(), String> {
    let store = Workspace::open_read_only(Path::new(path))?;
    let current = open_session(&store, id)?;
    expected(&current, revision)?;
    let request = sam_commands::baseline_network::Request { expected_revision: revision_number(revision)?, changes: vec![change] };
    sam_commands::baseline_network::preview(sam_commands::lan::ProjectRevision { revision: current.revision(), state: current.state().clone() }, &request)?;
    Ok(())
}
/// How a saved baseline is named in a Preview: by its name. An ID the
/// project does not hold is shown as given.
fn baseline_label(path: &str, id: &str, baseline_id: &str) -> String {
    Workspace::open_read_only(Path::new(path))
.ok()
.and_then(|store| open_session(&store, id).ok())
.and_then(|session| session.list_baselines().into_iter().find(|b| b.id == baseline_id).map(|b| format!("{:?} ({})", b.name, b.display_id)))
.unwrap_or_else(|| baseline_id.to_owned())
}
/// `gate_project` for a command that names no revision: the code is bound to the revision the project has now.
fn gate_current(path: &str, id: &str, kind: &str, lines: Vec<String>, request: &impl serde::Serialize, approval: &[&str]) -> Result<bool, String> {
    let store = Workspace::open_read_only(Path::new(path))?;
    let current = open_session(&store, id)?;
    super::direct_review::confirmed(kind, &lines, &(id, current.revision(), request), approval.first().copied())
}
/// The two steps for a change to the workspace itself (EPS, portfolios, OBS, group leveling): the code is bound to every
/// project's revision and to the request.
fn gate_workspace(path: &str, kind: &str, lines: Vec<String>, request: &impl serde::Serialize, approval: &[&str]) -> Result<bool, String> {
    let store = Workspace::open_read_only(Path::new(path))?;
    let heads: Vec<(String, i64)> = store.list()?.into_iter().map(|p| (p.id, p.revision)).collect();
    super::direct_review::confirmed(kind, &lines, &(heads, request), approval.first().copied())
}
fn expected(session: &Session, text: &str) -> Result<(), String> {
    if revision_number(text)? != session.revision() {
        return Err(format!(
            "Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.",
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
        super::direct_review::check_shape(sha)?;
        // The run that saves says so.
        let committed = sam_commands::obs_import::commit_with_policy(store, members, policy, sha)?;
        let mut shown = serde_json::to_value(&committed).map_err(|e| e.to_string())?;
        if let serde_json::Value::Object(map) = &mut shown {
            map.insert("saved".into(), serde_json::Value::Bool(true));
            map.insert("message".into(), serde_json::Value::String("Saved. The import is done; the details below are what was imported. `undo-import DB` previews taking it back.".into()));
        }
        super::print_json(&shown)?;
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
        let request = sam_compare::read_json(Path::new(request))?;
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
        super::print_json(&sam_commands::ScheduleCheckReport::new((*id).into(), record.revision, checks, &record.state))?;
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
            let request=sam_compare::read_json(std::path::Path::new(request))?;
            (serde_json::to_value(sam_commands::multiple_float_paths::report(&session,&request)?).map_err(|e|e.to_string())?,output)
        };
        if let Some(output)=output {super::write_new(std::path::Path::new(output),&serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?)?;} else {super::print_json(&value)?;}
        return Ok(0);
    }
    if let ["external-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let session=open_session(&store,id)?;
        let report=sam_commands::external_report::external_report(&session,Some(&store))?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace external-report DB ID [NEW_JSON]".into())};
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
        match tail {[]=>super::print_json(&obs)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&obs).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace obs DB [NEW_JSON]".into())};
        return Ok(0);
    }
    if let [kind @ ("obs-from-xml" | "obs-from-xer"), path, file, approved @ ..] = args {
        let bytes = sam_compare::read_bounded(Path::new(file))?;
        let mut store = Workspace::open(Path::new(path))?;
        let current = store.obs()?;
        let (change, notes) = if *kind == "obs-from-xml" {
            sam_commands::obs_xer::change_from_xml(&current, bytes)?
        } else {
            let (xer, note) = sam_exchange::XerDocument::parse_detected(bytes)?;
            let (change, mut notes) = sam_commands::obs_xer::change_from_xer(&current, &xer)?;
            notes.extend(note);
            (change, notes)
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
    if let ["apply-obs",path,change,approval @ ..]=args && approval.len()<=1 {
        let file=*change;
        let change:sam_domain::obs::Change=sam_compare::read_json(Path::new(change))?;
        {
            // The Preview runs the change on the saved OBS in memory, so it refuses what the save would refuse.
            let read=Workspace::open_read_only(Path::new(path))?;
            read.obs()?.apply(&change,&read.obs_in_use()?)?;
            let lines=vec![format!("Change the workspace's OBS as {file} says. Nothing else in the workspace changes.")];
            if !gate_workspace(path,"apply-obs",lines,&(&change,read.obs()?),approval)? {
                return Ok(0);
            }
        }
        let mut store=Workspace::open(Path::new(path))?;
        let saved=store.apply_obs(&change)?;
        super::print_json(&serde_json::json!({"revision":saved.revision,"elements":saved.nodes.len()}))?;
        return Ok(0);
    }
    if let ["portfolios",path,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let listing=store.portfolio_listing()?;
        match tail {[]=>super::print_json(&listing)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&listing).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace portfolios DB [NEW_JSON]".into())};
        return Ok(0);
    }
    if let ["apply-portfolios",path,change,approval @ ..]=args && approval.len()<=1 {
        let file=*change;
        let change:sam_domain::portfolios::Change=sam_compare::read_json(Path::new(change))?;
        {
            // The Preview runs the change on the saved portfolios in memory, so it refuses what the save would refuse.
            let read=Workspace::open_read_only(Path::new(path))?;
            let known:std::collections::BTreeSet<String>=read.list()?.into_iter().map(|p|p.id).collect();
            read.portfolios()?.apply(&change,&sam_storage::locks::local_actor(),true,&known)?;
            let lines=vec![format!("Change the workspace's project portfolios as {file} says. Nothing else in the workspace changes.")];
            if !gate_workspace(path,"apply-portfolios",lines,&(&change,read.portfolios()?),approval)? {
                return Ok(0);
            }
        }
        let mut store=Workspace::open(Path::new(path))?;
        let saved=store.apply_portfolios(&change)?;
        super::print_json(&serde_json::json!({"revision":saved.revision,"portfolios":saved.portfolios.len()}))?;
        return Ok(0);
    }
    if let ["schedule-comparison",path,request,output]=args {
        // Read-only: both sides come from saved projects (or their baselines) in this workspace.
        let request:sam_commands::schedule_comparison::Request=sam_compare::read_json(Path::new(request))?;
        let store=Workspace::open_read_only(Path::new(path))?;
        let original=open_session(&store,request.original.project_id())?;
        let revised=open_session(&store,request.revised.project_id())?;
        let (report,bytes)=sam_commands::schedule_comparison::run(&original,&revised,&request)?;
        super::write_new(Path::new(output),&bytes)?;
        super::print_json(&serde_json::json!({"summary":report.summary,"project_changes":report.project_changes.len(),"not_compared":report.not_compared}))?;
        return Ok(0);
    }
    if let ["circular-relationships",path,id]=args {
        let session=open_session(&Workspace::open_read_only(Path::new(path))?,id)?;
        super::print_json(&sam_commands::circular::find(session.state()))?;
        return Ok(0);
    }
    if let ["driving-path",path,id,tail @ ..]=args {
        let request=driving_args(tail)?;
        let session=open_session(&Workspace::open_read_only(Path::new(path))?,id)?;
        super::print_json(&sam_commands::driving_path::trace(session.state(),&request)?)?;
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
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace longest-path-report DB ID [NEW_JSON]".into())};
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
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use workspace criticality-report DB ID [NEW_JSON]".into())};
        return Ok(0);
    }

    if let [op @ ("preview-baselines"|"commit-baselines"),path,id,file,tail @ ..]=args {
        let r=sam_compare::read_json(Path::new(file))?;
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
        let request = sam_compare::read_json(Path::new(file))?;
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
            ("commit-baseline-conversion", [_]) => return Err("Baseline conversion Preview mismatch. Nothing was saved. Review the changes again.".into()),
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
            _ => return Err("Use baseline-match-from-pm-ini DB PM_INI [APPROVAL_CODE].".into()),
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
        let request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-global-calendar DB REQUEST.json or commit-global-calendar DB REQUEST.json APPROVAL_CODE.".into()),
        };
        let request: sam_commands::calendars::CatalogRequest = sam_compare::read_json(Path::new(file))?;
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
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use reflection-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["summary-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::summaries::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use summary-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["thresholds-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::thresholds::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use thresholds-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["global-change-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::global_change::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use global-change-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["eps-performance-fields", path, id, tail @ ..] = args {
        let store = Workspace::open_read_only(Path::new(path))?;
        let report = sam_commands::baseline_fields::eps_fields_in_workspace(&store, id)?;
        match tail {
            [] => super::print_json(&report)?,
            [output] => super::write_report(Path::new(output), &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?)?,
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
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use controls-report DB ID SLOT [NEW_JSON]".into())};return Ok(0);
    }
    if let ["finance-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::finance_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use finance-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["costs-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::cost_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use costs-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let ["distribution-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::resource_distribution::report(session.document())?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use distribution-report with database/origin, project and optional new JSON path".into())};return Ok(0);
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
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use availability-report with database/origin, project and optional new JSON path".into())};return Ok(0);
    }
    if let ["resources-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::resource_network::report(&session)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use resources-report DB ID [NEW_JSON]".into())};return Ok(0);
    }

    if let ["activity-details", path, id, tail @ ..] = args {
        let store=Workspace::open_read_only(Path::new(path))?;
        let current=open_session(&store,id)?;
        let report=sam_domain::activity_details::report(current.document())?;
        match tail {
            []=>super::print_json(&report)?,
            [output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,
            _=>return Err("Use activity-details DB ID [NEW_JSON]".into()),
        }
        return Ok(0);
    }

    if let [operation @ ("preview-wbs" | "commit-wbs"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-wbs", []) => None,
            ("commit-wbs", [identity]) => Some(*identity),
            _ => return Err("Use preview-wbs DB ID REQUEST.json or commit-wbs DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_compare::read_json(Path::new(file))?;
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
        let request: sam_commands::currencies::Request = sam_compare::read_json(Path::new(file))?;
        match (*operation, tail) {
            ("preview-currency-dictionary", []) => {
                super::print_json(&sam_commands::currencies::preview(&Workspace::open_read_only(Path::new(path))?, &request)?)?;
            }
            ("commit-currency-dictionary", [identity]) => {
                let mut store = Workspace::open(Path::new(path))?;
                let saved = sam_commands::currencies::commit(&mut store, sam_commands::lan::PreviewCommit { request, preview_sha256: (*identity).to_string() })?;
                super::print_json(&saved)?;
            }
            _ => return Err("Use preview-currency-dictionary DB REQUEST.json or commit-currency-dictionary DB REQUEST.json APPROVAL_CODE.".into()),
        }
        return Ok(0);
    }
    // Project Details (name, dates, status, priority, fiscal year, Defaults): the reviewed project-record route, the same
    // request the shared server's /project-record-preview and /project-record take.
    if let [operation @ ("preview-project-record" | "commit-project-record"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-project-record", []) => None,
            ("commit-project-record", [identity]) => Some(*identity),
            _ => return Err("Use preview-project-record DB ID REQUEST.json or commit-project-record DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::project_record::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-calendars DB ID REQUEST.json or commit-calendars DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-network DB ID REQUEST.json or commit-network DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = store.load(id)?;
        let request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-finance DB ID REQUEST.json or commit-finance DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_compare::read_json(Path::new(file))?;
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
            let raw: serde_json::Value = sam_compare::read_json(Path::new(file))?;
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
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use udf-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let [operation @ ("preview-udfs" | "commit-udfs"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-udfs", []) => None,
            ("commit-udfs", [identity]) => Some(*identity),
            _ => return Err("Use preview-udfs DB ID REQUEST.json or commit-udfs DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::subject_udf::Request = sam_compare::read_json(Path::new(file))?;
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
        let request: enterprise::Request = sam_compare::read_json(Path::new(file))?;
        match (*operation, tail) {
            ("preview-enterprise-codes", []) => super::print_json(&enterprise::preview(&Workspace::open_read_only(Path::new(path))?, &request)?)?,
            ("commit-enterprise-codes", [identity]) => {
                let commit = sam_commands::lan::PreviewCommit { request, preview_sha256: (*identity).to_string() };
                super::print_json(&enterprise::commit(&mut Workspace::open(Path::new(path))?, commit)?)?
            }
            _ => return Err("Use preview-enterprise-codes DB REQUEST.json or commit-enterprise-codes DB REQUEST.json APPROVAL_CODE.".into()),
        }
        return Ok(0);
    }
    if let ["codes-report",path,id,tail @ ..]=args {
        let store=Workspace::open_read_only(Path::new(path))?;let session=open_session(&store,id)?;
        let report=sam_commands::structure_codes::report_with_enterprise(&session,&store.enterprise_codes()?)?;
        match tail {[]=>super::print_json(&report)?,[output]=>super::write_report(Path::new(output),&serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?)?,_=>return Err("Use codes-report DB ID [NEW_JSON]".into())};return Ok(0);
    }
    if let [operation @ ("preview-codes" | "commit-codes"), path, id, file, tail @ ..] = args {
        let approval = match (*operation, tail) {
            ("preview-codes", []) => None,
            ("commit-codes", [identity]) => Some(*identity),
            _ => return Err("Use preview-codes DB ID REQUEST.json or commit-codes DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::structure_codes::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-activity-codes DB ID REQUEST.json or commit-activity-codes DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::activity_code_definitions::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-activity-udfs DB ID REQUEST.json or commit-activity-udfs DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::activity_udf_definitions::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-global-change DB ID REQUEST.json or commit-global-change DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::global_change::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-reflection DB ID REQUEST.json or commit-reflection DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::reflections::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-summary DB ID REQUEST.json or commit-summary DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::summaries::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-thresholds DB ID REQUEST.json or commit-thresholds DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::thresholds::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-controls DB ID REQUEST.json or commit-controls DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request: sam_commands::controls_network::Request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-costs DB ID REQUEST.json or commit-costs DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_compare::read_json(Path::new(file))?;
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
            _ => return Err("Use preview-resources DB ID REQUEST.json or commit-resources DB ID REQUEST.json APPROVAL_CODE.".into()),
        };
        let store = Workspace::open_read_only(Path::new(path))?;
        let current = open_session(&store, id)?;
        let request = sam_compare::read_json(Path::new(file))?;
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
        ["apply-eps", path, file, approval @ ..] if approval.len() <= 1 => {
            // The Preview runs the change on the saved EPS in memory (the same rules and the same project checks), so it refuses
            // what the save would refuse.
            {
                let read = Workspace::open_read_only(Path::new(path))?;
                let next = read.eps_directory()?.apply(sam_compare::read_json(Path::new(file))?)?;
                let held: Vec<String> = read.list()?.into_iter().map(|p| p.id).collect();
                if let Some(missing) = next.placements.keys().find(|project| !held.contains(project)) {
                    return Err(format!("Project {missing} does not exist in this workspace. Nothing was saved."));
                }
            }
            let raw: serde_json::Value = sam_compare::read_json(Path::new(file))?;
            let lines = vec![format!("Change the workspace's EPS as {file} says. Nothing else in the workspace changes.")];
            if !gate_workspace(path, "apply-eps", lines, &(raw, Workspace::open_read_only(Path::new(path))?.eps_directory()?), approval)? {
                return Ok(0);
            }
            let change = sam_compare::read_json(Path::new(file))?;
            let mut store = Workspace::open(Path::new(path))?;
            super::print_json(&store.apply_eps(change)?)?;
        }
        ["eps-move", path, node, direction, approval @ ..] if approval.len() <= 1 => super::eps_order::workspace(path, &["move", node, direction], approval)?,
        ["eps-copy", path, node, rest @ ..] if rest.len() <= 2 => {
            // NODE [PARENT] [CODE]: a lone word of 64 hexadecimal characters is the approval code, not a parent.
            let is_code = |word: &&str| word.len() == 64 && word.bytes().all(|b| b.is_ascii_hexdigit());
            match rest {
                [] => super::eps_order::workspace(path, &["copy", node], &[])?,
                [one] if is_code(one) => super::eps_order::workspace(path, &["copy", node], rest)?,
                [parent] => super::eps_order::workspace(path, &["copy", node, parent], &[])?,
                [parent, code] => super::eps_order::workspace(path, &["copy", node, parent], &[*code])?,
                _ => return Err(HELP.into()),
            }
        }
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
            let mapping = sam_compare::read_json(Path::new(map))?;
            let plan = sam_commands::resource_copy::prepare(&store, project, mapping)?;
            let mut bytes = serde_json::to_vec_pretty(&plan).map_err(|error| error.to_string())?;
            bytes.push(b'\n');
            sam_commands::write_new(Path::new(output), &bytes)?;
            super::print_json(&serde_json::json!({"review_sha256":sam_domain::sha256(&bytes),"target_writes":0}))?;
        }
        ["apply-resource-copy", path, project, plan, sha] => {
            let bytes = sam_compare::read_json_bytes(Path::new(plan))?;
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
                sam_compare::read_json(Path::new(file))?;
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
                sam_compare::read_json(Path::new(file))?;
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
                sam_compare::read_json(Path::new(file))?;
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
            println!("Exported local manual expenses: {output}.");
        }
        ["save-performance", path, id, mode, file, approval @ ..] if approval.len() <= 1 => {
            let replace = match *mode {
                "create" => false,
                "replace" => true,
                _ => return Err("Performance mode must be create or replace".into()),
            };
            let request =
                sam_compare::read_json(Path::new(file))?;
            {
                let read = Workspace::open_read_only(Path::new(path))?;
                let mut check = open_session(&read, id)?;
                check.stage_performance_inputs(&request, replace)?;
            }
            let lines = vec![format!("{} the project's manual performance inputs (earned value) from {file}.", if replace { "Replace" } else { "Save" })];
            if !gate_current(path, id, "save-performance", lines, &(mode, &request), approval)? {
                return Ok(0);
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            s.stage_performance_inputs(&request, replace)?;
            println!(
                "Saved manual performance inputs at revision {}",
                s.save(&mut store)?
);
        }
        ["clear-performance", path, id, revision, approval @ ..] if approval.len() <= 1 => {
            dry_run(path, id, revision, |s| {
                if s.state().performance_inputs.is_none() {
                    return Err("This project has no saved performance inputs to clear. Nothing was saved.".into());
                }
                s.clear_performance_inputs()
            })?;
            let lines = vec!["Clear the project's saved manual performance inputs (earned value). Earlier revisions keep them.".to_owned()];
            if !gate_project(path, id, revision, "clear-performance", lines, &"performance", approval)? {
                return Ok(0);
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.clear_performance_inputs()?;
            say_saved(&mut s, &mut store)?;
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
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.wbs_schedule_indicator_inputs(&request)?)?;
        }
        ["export-wbs-schedule-indicators", path, id, file, output] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?
.export_wbs_schedule_indicators(&request, Path::new(output))?;
            println!(
                "Exported frozen WBS resource schedule indicators: {output}."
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
                "Exported saved-input frozen WBS resource schedule indicators: {output}."
);
        }
        ["schedule-indicators", path, id, file] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.schedule_indicators(&request)?)?;
        }
        ["export-schedule-indicators", path, id, file, output] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_schedule_indicators(&request, Path::new(output))?;
            println!("Exported local resource schedule indicators: {output}.");
        }
        ["saved-schedule-indicators", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.saved_schedule_indicators()?)?;
        }
        ["export-saved-schedule-indicators", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_saved_schedule_indicators(Path::new(output))?;
            println!(
                "Exported saved-input local resource schedule indicators: {output}."
);
        }
        ["export-saved-earned-value", path, id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_saved_earned_value(Path::new(output))?;
            println!(
                "Exported saved-input manual resource earned cost: {output}."
);
        }
        ["wbs-planned-value", path, id, file] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.wbs_planned_value(&request)?)?;
        }
        ["export-wbs-planned-value", path, id, file, output] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_wbs_planned_value(&request, Path::new(output))?;
            println!(
                "Exported frozen WBS resource-only planned value: {output}."
);
        }
        ["planned-value", path, id, file] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.planned_value(&request)?)?;
        }
        ["export-planned-value", path, id, file, output] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_planned_value(&request, Path::new(output))?;
            println!("Exported local resource-only planned value: {output}.");
        }
        ["earned-value", path, id, file] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&open_session(&store, id)?.earned_value(&request)?)?;
        }
        ["export-earned-value", path, id, file, output] => {
            let request =
                sam_compare::read_json(Path::new(file))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_earned_value(&request, Path::new(output))?;
            println!(
                "Exported manual resource earned-cost scenario: {output}."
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
                sam_compare::read_json(Path::new(file))?;
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let change = sam_commands::LayoutChange::Save { name: (*name).into(), layout: Box::new(layout), replace };
            // Every layout save, new or replacing, is a Preview and then the same command with its approval code.
            if layout_two_steps(&s, &change, approval)? {
                s.apply_layout_change(&change, approval.first().copied())?;
                say_saved(&mut s, &mut store)?;
            }
        }
        ["select-layout", path, id, revision, name, approval @ ..] if approval.len() <= 1 => {
            let lines = vec![format!("Make the saved layout {name:?} the project's selected layout; nothing in the layout changes.")];
            dry_run(path, id, revision, |s| {
                s.select_activity_layout(Some(name))?;
                Ok(())
            })?;
            if !gate_project(path, id, revision, "select-layout", lines, &name, approval)? {
                return Ok(0);
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.select_activity_layout(Some(name))?;
            say_saved(&mut s, &mut store)?;
        }
        ["reset-layout", path, id, revision, approval @ ..] if approval.len() <= 1 => {
            let lines = vec!["Return the project to its default layout; the saved layouts stay saved.".to_owned()];
            if !gate_project(path, id, revision, "reset-layout", lines, &"default", approval)? {
                return Ok(0);
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.select_activity_layout(None)?;
            say_saved(&mut s, &mut store)?;
        }
        ["delete-layout", path, id, revision, name, approval @ ..] if approval.len() <= 1 => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let change = sam_commands::LayoutChange::Delete { name: (*name).into() };
            // A delete is always a Preview and an approval code.
            if layout_two_steps(&s, &change, approval)? {
                s.apply_layout_change(&change, approval.first().copied())?;
                say_saved(&mut s, &mut store)?;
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
                sam_compare::read_json(Path::new(file))?;
            let read = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&read, id)?;
            expected(&session, revision)?;
            let review_required = definition.uses_baseline_variables()
                || session.report_definitions().get(*name).is_some_and(|old| old.uses_baseline_variables());
            let approval = match tail {
                // Every other report save, create or replace, is the two steps of every saving command.
                [] | [_] if !review_required => {
                    let bytes = serde_json::to_vec(&definition).map_err(|e| e.to_string())?;
                    let what = if replace { "Replace the saved report" } else { "Save a new report" };
                    let lines = vec![format!("{what} {name:?} from {file}. The project's other saved reports stay as they are.")];
                    // character or an over-long name passed the Preview and were refused by the save).
                    session_dry_run(&session, |staged| staged.save_report_definition(name, definition.clone(), replace))?;
                    if !gate_project(path, id, revision, "save-report", lines, &(name, mode, sam_domain::sha256(&bytes)), tail)? {
                        return Ok(0);
                    }
                    None
                }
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
                return Err("Report Preview mismatch: the report or the project changed since the Preview. Nothing was saved. Review the report again.".into());
            }
            drop(read);
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            if let Some(hash) = approval && hash != s.preview_report_save(name, &definition, replace)?.1 {
                return Err("Report Preview mismatch: the report or the project changed since the Preview. Nothing was saved. Review the report again.".into());
            }
            s.save_report_definition(name, definition, replace)?;
            say_saved(&mut s, &mut store)?;
        }
        ["delete-report", path, id, revision, name, approval @ ..] if approval.len() <= 1 => {
            let lines = vec![format!("Delete the saved report {name:?} from the project. Earlier revisions keep it.")];
            dry_run(path, id, revision, |staged| staged.delete_report_definition(name))?;
            if !gate_project(path, id, revision, "delete-report", lines, &name, approval)? {
                return Ok(0);
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            s.delete_report_definition(name)?;
            say_saved(&mut s, &mut store)?;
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
                sam_compare::read_json(Path::new(options))?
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
                "Exported activity report: {output}. Local layout and ordinary schedule dates."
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
                    "Exported local baseline comparison: {}.",
                    rest[0]
);
            }
        }
        ["import-baselines", path, id, revision, approval @ ..] if approval.len() <= 1 => {
            let lines = vec!["Import the baselines held in the project's source file as saved baselines of the project.".to_owned()];
            baseline_check(path, id, revision, sam_commands::baseline_network::Change::ImportFromSource)?;
            if !gate_project(path, id, revision, "import-baselines", lines, &"source", approval)? {
                return Ok(0);
            }
            let(saved,report)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::ImportFromSource)?;
            super::print_json(&serde_json::json!({"revision":saved,"imported_baseline_ids":report.imported_ids}))?;
        }
        ["capture-baseline", path, id, revision, name, approval @ ..] if approval.len() <= 1 => {
            let lines = vec![format!("Capture a baseline named {name:?}: a frozen copy of the project as saved at revision {revision}. The project stays editable and the baseline never changes.")];
            baseline_check(path, id, revision, sam_commands::baseline_network::Change::Capture { name: (*name).into() })?;
            if !gate_project(path, id, revision, "capture-baseline", lines, &name, approval)? {
                return Ok(0);
            }
            let(saved,report)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::Capture{name:(*name).into()})?;
            super::print_json(&serde_json::json!({"revision":saved,"baseline_id":report.captured_id}))?;
        }
        ["baselines", path, id] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(),"baselines":s.list_baselines(),"assignments":s.state().baseline_assignments,"unassigned_slot":"current_project","scope":"Local snapshots and paired CPM comparison; manual resource earned-cost CLI is separate"}),
)?;
        }
        ["remove-baseline", path, id, revision, baseline_id, approval @ ..] if approval.len() <= 1 => {
            let lines = vec![format!("Remove the saved baseline {} from the project. Earlier revisions keep the snapshot.", baseline_label(path, id, baseline_id))];
            baseline_check(path, id, revision, sam_commands::baseline_network::Change::Remove { id: (*baseline_id).into() })?;
            if !gate_project(path, id, revision, "remove-baseline", lines, &baseline_id, approval)? {
                return Ok(0);
            }
            let(saved,_)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::Remove{id:(*baseline_id).into()})?;
            println!("Saved revision {saved}. Earlier revisions retain the snapshot.");
        }
        ["restore-baseline", path, id, revision, baseline_id, destination_id, approval @ ..] if approval.len() <= 1 => {
            let lines = vec![format!("Restore the saved baseline {} as a new project {destination_id}. The baseline moves out of the project {id} into the new project: the project {id} no longer holds it and is saved as a new revision (the earlier revisions keep it). The new project starts as the schedule the baseline captured.", baseline_label(path, id, baseline_id))];
            {
                let read = Workspace::open_read_only(Path::new(path))?;
                Session::check_restore_baseline_project(&read, id, revision_number(revision)?, baseline_id, destination_id)?;
            }
            if !gate_project(path, id, revision, "restore-baseline", lines, &(baseline_id, destination_id), approval)? {
                return Ok(0);
            }
            let mut store = Workspace::open(Path::new(path))?;
            let (owner_revision, restored_revision) = Session::restore_baseline_project(
                &mut store, id, revision_number(revision)?, baseline_id, destination_id,
)?;
            super::print_json(&serde_json::json!({
                "owner_revision": owner_revision,
                "restored_project_id": destination_id,
                "restored_revision": restored_revision,
            }))?;
        }
        ["assign-baseline", path, id, revision, slot, baseline_id, approval @ ..] if approval.len() <= 1 => {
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
            let lines = vec![format!("Use {} for the {} baseline slot; reports and Health read it from then on.", if *baseline_id == "current" { "the current project".to_owned() } else { format!("the saved baseline {}", baseline_label(path, id, baseline_id)) }, match slot { BaselineSlot::Project => "project", BaselineSlot::Primary => "primary", BaselineSlot::Secondary => "secondary", BaselineSlot::Tertiary => "tertiary" })];
            {
                let selection = if *baseline_id == "current" { sam_commands::baseline_network::Selection::Current } else { sam_commands::baseline_network::Selection::Snapshot { id: (*baseline_id).into() } };
                baseline_check(path, id, revision, sam_commands::baseline_network::Change::Assign { slot, selection })?;
            }
            if !gate_project(path, id, revision, "assign-baseline", lines, &(format!("{slot:?}"), baseline_id), approval)? {
                return Ok(0);
            }
            let selection=if *baseline_id=="current"{sam_commands::baseline_network::Selection::Current}else{sam_commands::baseline_network::Selection::Snapshot{id:(*baseline_id).into()}};
            let(saved,_)=legacy_baseline(path,id,revision,sam_commands::baseline_network::Change::Assign{slot,selection})?;
            if saved.to_string()==*revision {println!("Unchanged (revision {saved})");}else{println!("Saved revision {saved}");}
        }
        ["export-baseline", path, id, baseline_id, output] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            open_session(&store, id)?.export_baseline(baseline_id, Path::new(output))?;
            println!(
                "Exported immutable local baseline: {output}. It shows the saved state, not the current Schedule."
);
        }
        ["commit", path, id, revision] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            say_saved(&mut s, &mut store)?;
        }
        ["create", path] => {
            Workspace::create(Path::new(path))?;
            println!("Created {path}");
        }
        ["list", path] => {
            for p in Workspace::open(Path::new(path))?.list()? {
                println!("{}\t{}\t{}", p.id, p.name, p.revision);
                if let Some(note) = sam_domain::workspace::hidden_saved_id_note(&p.id) {
                    eprintln!("{note}");
                }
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
                _ => return Err("Use preview-conversion DB REQUEST.json or commit-conversion DB REQUEST.json APPROVAL_CODE.".into()),
            };
            let request: compat_conversion::Request = sam_compare::read_json(Path::new(file))?;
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
        ["import", path, file, approval @ ..] if approval.len() <= 1 => {
            let schd = sam_commands::schd::is_schd(Path::new(file)).then(|| sam_commands::schd::open_file(Path::new(file))).transpose()?;
            let mut s = match &schd { Some(file) => file.session(None)?, None => sam_commands::import_session(Path::new(file))? };
            let project = s.document().input.project.id.clone();
            let along = schd.as_ref().map(|file| sam_commands::schd::counted(file.counts).join(", ")).filter(|text| !text.is_empty());
            let mut lines = vec![format!("Add the project {project} ({} activities) from {file} to this workspace as a new project.", s.document().input.activities.len()),
                format!("With it: {} baselines, {}, {}.", s.state().baselines.len(), if s.state().accepted_leveling.is_some() { "a leveled result" } else { "no leveled result" },
                    if s.state().calculation.is_some() { "its scheduled dates" } else { "no scheduled dates (choose Schedule)" })];
            if let Some(along) = &along { lines.push(format!("Its saved work: {along}.")); }
            let bytes = serde_json::to_vec(s.state()).map_err(|e| e.to_string())?;
            super::direct_review::require_new_project(path, &project)?;
            if !super::direct_review::confirmed("import", &lines, &(project, sam_domain::sha256(&bytes)), approval.first().copied())? {
                return Ok(0);
            }
            let mut store = Workspace::open(Path::new(path))?;
            say_saved(&mut s, &mut store)?;
            if let Some(file) = &schd {
                drop(store);
                file.add_records(Path::new(path), &s.document().input.project.id)?;
            }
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
                sam_compare::read_json(Path::new(choices))?;
            reviewed_xer_import(path, projects, &choices, options)?;
        }
        ["source-report", path, id] => {
            let store = Workspace::open(Path::new(path))?;
            let s = open_session(&store, id)?;
            super::print_json(&sam_commands::source_report(s.document())?)?;
        }
        ["export-source", path, id, file] => {
            let store = Workspace::open(Path::new(path))?;
            open_session(&store, id)?.export_unchanged_source(Path::new(file))?;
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
            let proposal = s.prepare_workspace_leveling(&store, &sam_compare::read_json_bytes(Path::new(request))?)?;
            sam_commands::write_new(
                Path::new(output),
                &serde_json::to_vec_pretty(&proposal).map_err(|e| e.to_string())?,
)?;
            println!(
                "Prepared separate leveling scenario: {output}. Original input and CPM unchanged."
);
        }
        // prepare-leveling is this command's Preview: it writes the proposal file that is read and accepted here.
        ["accept-leveling", path, id, revision, proposal, backup] => {
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = open_session(&store, id)?;
            expected(&s, revision)?;
            let saved = s.accept_leveling(
                &mut store,
                &sam_compare::read_json_bytes(Path::new(proposal))?,
                Path::new(backup),
)?;
            println!(
                "Accepted separate leveling scenario at revision {saved}; backup: {backup}. The project inputs and ordinary CPM dates and float are preserved."
);
        }
        ["clear-leveling", path, id, revision, approval @ ..] if approval.len() <= 1 => {
            dry_run(path, id, revision, |s| {
                if s.clear_leveling() { Ok(()) } else { Err("No accepted leveling scenario to clear".into()) }
            })?;
            let lines = vec!["Clear the project's accepted leveling scenario. Earlier revisions keep it.".to_owned()];
            if !gate_project(path, id, revision, "clear-leveling", lines, &"leveling", approval)? {
                return Ok(0);
            }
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
            if let Some(note) = sam_domain::workspace::hidden_saved_id_note(id) {
                eprintln!("{note}");
            }
            super::print_json(
                &serde_json::json!({"revision":s.revision(),"state":s.state(),"notices":s.notices()}),
)?;
        }
        ["preview-global-names", path, id, revision, file] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let s = open_session(&store, id)?;
            expected(&s, revision)?;
            let command: Command = sam_compare::read_json(Path::new(file))?;
            let Command::GlobalNames { changes } = command else {
                return Err("Expected a global_names command".into());
            };
            let preview = s.preview_global_names(changes)?;
            let token = global_preview_token(id, &s, preview.rows())?;
            super::print_json(
                &serde_json::json!({"revision":s.revision(),"changes":preview.rows(),"removes_accepted_leveling":preview.removes_accepted_leveling(),"preview_token":token,"scope":"Local activity name changes; use apply-preview-global-names with this token to apply these reviewed rows."}),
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
                sam_compare::read_json(Path::new(file))?;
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
                        "Preview token does not match the current project and command. Preview again."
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
                    "Preview token does not match the current project and command. Preview again."
.into(),
);
            }
            let removes_leveling = preview.removes_accepted_leveling();
            s.apply_global_names_preview(preview)?;
            say_saved(&mut s, &mut store)?;
            if removes_leveling {
                eprintln!(
                    "Accepted leveling scenario removed; restore its saved revision to recover."
);
            }
        }
        ["apply", path, id, revision, file, approval @ ..] if approval.len() <= 1 => {
            // The bytes bind the approval code; a file that is not JSON names the file.
            let bytes = sam_compare::read_bounded(Path::new(file))?;
            let command: Command = sam_domain::strict_json::parse_named(&bytes, file)?;
            if let Command::GlobalNames { changes } = &command {
                let store = Workspace::open_read_only(Path::new(path))?;
                let s = open_session(&store, id)?;
                expected(&s, revision)?;
                if s.preview_global_names(changes.clone())?.removes_accepted_leveling() {
                    return Err("This change would remove the accepted leveling scenario. Use preview-global-names to review the consequence, then apply-preview-global-names with its token to proceed.".into());
                }
            }
            // Two steps like every saving command. The Preview stages the command
            // on the saved project in memory, so it refuses whatever the save would refuse; the code is bound to the project's
            // revision and to the exact command.
            {
                let lines = vec![format!(
                    "Apply this editing command to project {id} at revision {revision} and save the result as a new revision: {}",
                    serde_json::to_string(&command).map_err(|e| e.to_string())?
)];
                dry_run(path, id, revision, |staged| staged.execute(command.clone()).map(|_| ()))?;
                if !gate_project(path, id, revision, "apply", lines, &sam_domain::sha256(&bytes), approval)? {
                    return Ok(0);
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
            say_saved(&mut s, &mut store)?;
            if had_leveling && s.state().accepted_leveling.is_none() {
                eprintln!(
                    "Accepted leveling scenario removed; restore its saved revision to recover."
);
            }
        }
        ["set-constraints", path, id, revision, activity, rest @ ..] => {
            // The approval code is the last word, 64 hexadecimal characters (a date or a description never is one).
            let (rest, approval): (&[&str], &[&str]) = match rest.split_last() {
                Some((last, head)) if last.len() == 64 && last.bytes().all(|b| b.is_ascii_hexdigit()) => (head, std::slice::from_ref(last)),
                _ => (rest, &[]),
            };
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
            // The Preview stages the change on the saved project in memory, so it refuses what the save would refuse.
            dry_run(path, id, revision, |s| {
                let described = sam_commands::constraint_descriptions::of_activity(s.document(), activity)?.iter().any(Option::is_some);
                if descriptions.iter().any(Option::is_some) || described {
                    let request = sam_commands::activity_network::Request {
                        expected_revision: s.revision(),
                        changes: vec![sam_commands::activity_network::Change::SetActivityConstraints { id: activity.to_string(), primary: primary.clone(), secondary: secondary.clone() }],
                        schedule: false,
                    };
                    let current = sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() };
                    sam_commands::activity_network::stage(current, &request)?;
                } else {
                    s.execute(Command::SetActivityConstraints { id: activity.to_string(), primary: primary.clone(), secondary: secondary.clone() })?;
                }
                Ok(())
            })?;
            let lines = vec![format!("Set the constraints of activity {activity} to: {}. The project is saved as a new revision.", positional.join(" "))];
            if !gate_project(path, id, revision, "set-constraints", lines, &(activity, positional, &descriptions), approval)? {
                return Ok(0);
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
                say_saved(&mut s, &mut store)?;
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
                "note": "The text each constraint carries, with who last changed it and when (UTC)."}))?;
        }
        ["prepare-group-leveling", path, request, output] => {
            let request = sam_compare::read_json(Path::new(request))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            let proposal = sam_commands::leveling_group::prepare_leveling(&store, request)?;
            sam_commands::write_new(
                Path::new(output),
                &serde_json::to_vec_pretty(&proposal).map_err(|error| error.to_string())?,
)?;
        }
        // prepare-group-leveling is this command's Preview (the proposal file).
        ["accept-group-leveling", path, proposal, backup] => {
            let proposal = sam_compare::read_json(Path::new(proposal))?;
            let mut store = Workspace::open(Path::new(path))?;
            super::print_json(&sam_commands::leveling_group::accept_leveling(&mut store, proposal, Path::new(backup))?)?;
        }
        ["group-leveling-options", path, request, approval @ ..] if approval.len() <= 1 => {
            let request_bytes = sam_compare::read_bounded(Path::new(request))?;
            let lines = vec![format!("Save the group leveling options in {request} for the workspace.")];
            if !gate_workspace(path, "group-leveling-options", lines, &sam_domain::sha256(&request_bytes), approval)? {
                return Ok(0);
            }
            let request = sam_compare::read_json(Path::new(request))?;
            let mut store = Workspace::open(Path::new(path))?;
            super::print_json(&sam_commands::leveling_group::save_options(&mut store, request)?)?;
        }
        ["group-options" | "preview-group-options", path, request, choice] => {
            let choice = match *choice {
                "selected" => sam_commands::project_group::SavedOptions::Selected,
                "default" => sam_commands::project_group::SavedOptions::Default,
                _ => return Err("Group options action must be selected or default".into()),
            };
            let request = sam_compare::read_json(Path::new(request))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&sam_commands::project_group::preview_saved_options(&store, request, choice)?)?;
        }
        ["commit-group-options", path, request, choice, preview_sha256] => {
            let choice = match *choice {
                "selected" => sam_commands::project_group::SavedOptions::Selected,
                "default" => sam_commands::project_group::SavedOptions::Default,
                _ => return Err("Group options action must be selected or default".into()),
            };
            let request = sam_compare::read_json(Path::new(request))?;
            let mut store = Workspace::open(Path::new(path))?;
            let projects = sam_commands::project_group::persist_saved_options(&mut store, request, choice, preview_sha256)?;
            super::print_json(&serde_json::json!({"projects": projects}))?;
        }
        ["schedule-group" | "preview-group-schedule", path, request] => {
            let request = sam_compare::read_json(Path::new(request))?;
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
            let request = sam_compare::read_json(Path::new(request))?;
            let mut store = Workspace::open(Path::new(path))?;
            let projects = sam_commands::group_schedule_review::commit_saved(&mut store, request, preview_sha256)?;
            super::print_json(&serde_json::json!({"projects": projects}))?;
        }
        ["group-default", path, request] => {
            let request = sam_compare::read_json(Path::new(request))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            super::print_json(&sam_commands::project_group::default_report_saved(&store, request)?)?;
        }
        ["export-xer-group", path, request, file] | ["export-xer-group", path, request, file, _] => {
            let request = sam_compare::read_json(Path::new(request))?;
            let store = Workspace::open_read_only(Path::new(path))?;
            if let Some(approved) = args.get(4) {
                super::print_json(&sam_commands::project_group::commit_xer_saved(&store, request, Path::new(file), approved)?)?;
            } else {
                super::print_json(&sam_commands::project_group::preview_xer_saved(&store, request, Path::new(file))?)?;
            }
        }
        // `schedule DB ID REVISION --approve CODE` (and with a data date before the code) saves what the Preview showed, the same
        // as `commit-schedule`.
        ["schedule" | "preview-schedule", path, id, revision, code] if super::direct_review::is_code(code) => {
            return run_inner(&["commit-schedule", *path, *id, *revision, *code]);
        }
        ["schedule" | "preview-schedule", path, id, revision, date, code] if super::direct_review::is_code(code) => {
            return run_inner(&["commit-schedule", *path, *id, *revision, *code, *date]);
        }
        ["schedule" | "preview-schedule", path, id, revision]
        | ["schedule" | "preview-schedule", path, id, revision, _] => {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = open_session(&store, id)?;
            expected(&session, revision)?;
            let preview = session.preview_schedule(Some(&store), args.get(4).copied())?;
            let mut shown = serde_json::json!({
                "project": id,
                "revision": session.revision(),
                "preview_sha256": preview.preview_sha256()?,
                "lines": preview.lines(),
            });
            if preview.lines().is_empty() {
                shown["note"] = serde_json::json!("Nothing changes: the project is already scheduled as it stands, so saving this adds no revision.");
            }
            super::print_json(&shown)?;
        }
        // Without a code `commit-schedule` shows the Preview, the same as `schedule`.
        ["commit-schedule", path, id, revision] => return run_inner(&["schedule", *path, *id, *revision]),
        ["commit-schedule", path, id, revision, approved]
        | ["commit-schedule", path, id, revision, approved, _] => {
            super::direct_review::check_shape(approved)?;
            let mut store = Workspace::open(Path::new(path))?;
            let mut session = open_session(&store, id)?;
            expected(&session, revision)?;
            let preview = session.preview_schedule(Some(&store), args.get(5).copied())?;
            if preview.preview_sha256()? != *approved {
                return Err("Schedule differs from the Preview. Nothing was saved.".into());
            }
            session.apply_review_preview(preview)?;
            let before = session.revision();
            let saved = session.save(&mut store)?;
            if saved == before {
                println!("Nothing changed: the project was already scheduled as it stands, so no revision was saved. It stays at revision {saved}.");
                return Ok(0);
            }
            println!("Scheduled and saved revision {saved}");
            // returns, so Schedule does not wait for it; an export before it is stored rebuilds the file as before.
            if session.document().source_xer.is_some() {
                let _pending = sam_commands::xer_export::mark_base_pending(Path::new(path), id, saved);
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
                // SAM's own file with everything of the project; the name decides between.schd and the older.sam.json.
                "project" if sam_commands::schd::is_schd(Path::new(file)) => {
                    let store = sam_commands::shared_records::RecordStore::local(Path::new(path));
                    let (bytes, counts) = sam_commands::schd::pack(&s, Some(&store), env!("CARGO_PKG_VERSION"))?;
                    sam_commands::write_new(Path::new(file), &bytes)?;
                    if !counts.none() { println!("With it: {}.", sam_commands::schd::counted(counts).join(", ")); }
                    return Ok(0);
                }
                "project" => {
                    s.export_project(Path::new(file))?;
                    return Ok(0);
                }
                "sam" => s.export_document_only(Path::new(file))?,
                "csv" => s.export_csv(Path::new(file))?,
                _ => return Err("Format must be project (everything the project holds), sam (its inputs only) or csv".into()),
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
            super::direct_review::check_xer_file_name(file)?;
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
            super::print_json(&Workspace::open(Path::new(path))?.history_of_known_project(id)?)?;
        }
        ["export-revision", path, id, revision, file] => {
            let store = Workspace::open(Path::new(path))?;
            let receipt = sam_commands::export_revision(
                &store,
                id,
                revision_number(revision)?,
                Path::new(file),
)?;
            super::print_json(&receipt)?;
        }
        ["restore", path, id, revision, old, approval @ ..] if approval.len() <= 1 => {
            let old_revision = revision_number(old)?;
            // The Preview reads only: the workspace is opened for writing once the approval code is in.
            {
                let read = Workspace::open_read_only(Path::new(path))?;
                let shown = Session::recover(&read, id, old_revision)?;
                expected(&shown, revision)?;
                if !shown.dirty() {
                    println!("Nothing changes. Project {id} already holds revision {old_revision}'s contents. There is nothing to approve. Nothing was saved.");
                    return Ok(0);
                }
                let lines = vec![format!("Make revision {old_revision} the project's newest revision again, saved as a new revision after revision {revision}. Revision {revision} and every other earlier revision stay in Revision History.")];
                if !super::direct_review::confirmed("restore", &lines, &(id, shown.revision(), old_revision, sam_domain::sha256(&serde_json::to_vec(shown.state()).map_err(|e| e.to_string())?)), approval.first().copied())? {
                    print_notices(&shown);
                    return Ok(0);
                }
            }
            let mut store = Workspace::open(Path::new(path))?;
            let mut s = Session::recover(&store, id, old_revision)?;
            expected(&s, revision)?;
            print_notices(&s);
            println!("Recovered into revision {}", s.save(&mut store)?);
        }
        ["backup", path, to] => {
            Workspace::open(Path::new(path))?.backup(Path::new(to))?;
            println!("Backup verified: {to} (the schedule history and every saved submission, analysis, mark and setting were checked against the workspace)");
        }
        // ADMIN-DB (B32): schema status and upgrade, rotated backups, single-project restore.
        ["schema", path] => super::print_json(&Workspace::open_read_only(Path::new(path))?.schema_status()?)?,
        ["upgrade", path, backup] => super::print_json(&Workspace::open(Path::new(path))?.upgrade(Path::new(backup))?)?,
        ["backup-rotate", path, folder, keep] => {
            let keep = keep.parse::<usize>().map_err(|_| "KEEP is a whole number of backups to keep")?;
            let made = Workspace::open(Path::new(path))?.backup_rotated_report(Path::new(folder), keep)?;
            super::print_json(&serde_json::json!({"backup": made.backup, "removed": made.removed, "older_left_in_place": made.older_left_in_place, "message": made.message}))?;
        }
        ["backup-projects", backup] => super::print_json(&Workspace::backup_projects(Path::new(backup))?)?,
        ["restore-project", path, backup, project, rest @ ..] if rest.len() <= 2 => {
            // EXPECTED_REVISION is a whole number; the approval code is 64 hex characters, so the two never mix.
            let (expected, approval) = match rest {
                [] => (None, None),
                [one] => match one.parse::<i64>() {
                    Ok(revision) => (Some(revision), None),
                    Err(_) => (None, Some(*one)),
                },
                [revision, code] => (Some(revision.parse::<i64>().map_err(|_| "EXPECTED_REVISION is the project's current revision")?), Some(*code)),
                _ => return Err(HELP.into()),
            };
            // A read-only look leaves nothing beside the files: the
            // side files that were not there before are removed once both are closed.
            let sidecars = |name: &str| [format!("{name}-wal"), format!("{name}-shm")];
            let before: Vec<bool> = [*path, *backup].iter().flat_map(|name| sidecars(name)).map(|file| Path::new(&file).exists()).collect();
            let looked = (|| -> Result<(Option<i64>, (i64, String)), String> {
                let here = Workspace::open_read_only(Path::new(path))?;
                let source = Workspace::open_read_only(Path::new(backup))?;
                let record = source.load(project).map_err(|e| format!("The backup has no readable project {project}: {e}"))?;
                let head = here.list()?.into_iter().find(|p| p.id == *project).map(|p| p.revision);
                Ok((head, (record.revision, sam_domain::sha256(&serde_json::to_vec(&record.state).map_err(|e| e.to_string())?))))
            })();
            for (file, existed) in [*path, *backup].iter().flat_map(|name| sidecars(name)).zip(before) {
                if !existed {
                    let _ = std::fs::remove_file(&file);
                }
            }
            let (held, backed_up) = looked?;
            // Every refusal of the restore itself is made here, so a Preview that passes is a restore that passes.
            if std::fs::canonicalize(backup).ok() == std::fs::canonicalize(path).ok() {
                return Err("Choose a backup file, not the open workspace. Nothing was saved.".into());
            }
            match (held, expected) {
                (Some(head), None) => return Err(format!("This workspace already holds {project} at revision {head}. To replace it with the backup's copy as a new revision, repeat the command with its current revision number after the project ID (workspace restore-project DB BACKUP {project} {head}). Nothing was saved.")),
                (Some(head), Some(given)) if head != given => return Err(format!("Revision conflict: {project} is at revision {head} in this workspace, not {given}. Nothing was saved.")),
                (None, Some(_)) => return Err(format!("This workspace does not hold {project}; leave out the revision number to add it as a new project. Nothing was saved.")),
                _ => {}
            }
            let lines = vec![match held {
                Some(head) => format!("Replace the head of project {project} (revision {head}) with its copy in the backup (backup revision {}), saved as a new revision. Revision {head} stays in Revision History; the project's saved marks, submissions and settings in the backup are copied back where none are held here.", backed_up.0),
                None => format!("Add project {project} to this workspace as a new project from its copy in the backup (backup revision {}), with its saved marks, submissions and settings.", backed_up.0),
            }];
            let binding = (std::fs::canonicalize(backup).map(|p| p.display().to_string()).unwrap_or_else(|_| (*backup).to_owned()), project, expected, held, &backed_up);
            if !super::direct_review::confirmed("restore-project", &lines, &binding, approval)? {
                return Ok(0);
            }
            match expected {
                None => {
                    let revision = Workspace::open(Path::new(path))?.restore_project_from(Path::new(backup), project, None)?;
                    println!("Project {project} restored from {backup} as a new project at revision {revision}");
                }
                Some(expected) => {
                    let revision = Workspace::open(Path::new(path))?.restore_project_from(Path::new(backup), project, Some(expected))?;
                    println!("Project {project} restored from {backup} as revision {revision}");
                }
            }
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
    let context = sam_compare::read_json(Path::new(context))?;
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
            let receipt = commit_reviewed_at_with_policy(path, projects, choices, policy, approval)?;
            for project in &receipt.imported {
                // A project that was added takes the default financial period calendar (replaced ones keep their own).
                // A copy of a stored project is stored as ID-1, ID-2,...
                let _ = sam_commands::finance_dictionary::seed_default_calendar(path, &project.project_id);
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
/// Preview and Commit for the explicit one-record saves. Without a trailing APPROVAL_CODE the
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
        _ => return Err(format!("Use {command} with at most one trailing APPROVAL_CODE after the arguments.")),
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
    let unchanged = rows_only_in(&before, &after).is_empty() && rows_only_in(&after, &before).is_empty();
    match approval {
        None => {
            let mut preview = serde_json::json!({
                "command": command,
                "expected_revision": current.revision(),
                "collection": collection,
                "preview_sha256": preview_sha256,
                "before": rows_only_in(&before, &after),
                "after": rows_only_in(&after, &before),
                "written": false,
            });
            if unchanged {
                preview["note"] = serde_json::json!("Nothing changes: the project already holds exactly this, so saving it adds no revision.");
            }
            super::print_json(&preview)
        }
        Some(approval) => {
            super::direct_review::check_shape(approval)?;
            if approval != preview_sha256 {
                return Err("Preview mismatch: the project or the request changed since the Preview. Nothing was saved. Run the command without the approval to see the Preview again.".into());
            }
            drop(store);
            let saved = Workspace::open(Path::new(path))?
.save_project_group([(staged.revision(), staged.state(), staged.dirty())])?[0];
            if unchanged && saved == current.revision() {
                println!("Nothing changed: the project already held exactly this, so no revision was saved. It stays at revision {saved}.");
            } else {
                println!("Saved revision {saved}");
            }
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

/// `ACTIVITY [NEAR_HOURS]` for driving-path.
pub(crate) fn driving_args(tail: &[&str]) -> Result<sam_commands::driving_path::Request, String> {
    let (activity, near) = match tail {
        [activity] => (*activity, "0"),
        [activity, near] => (*activity, *near),
        _ => return Err("Use driving-path ... ACTIVITY [NEAR_HOURS]".into()),
    };
    let near: i64 = near.parse().ok().filter(|h| (0..=24_000).contains(h)).ok_or("NEAR_HOURS is a whole number of working hours from 0 to 24000")?;
    Ok(sam_commands::driving_path::Request { activity_id: activity.into(), back: true, forward: true, near_minutes: near * 60 })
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
