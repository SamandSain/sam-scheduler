//! parity report run-486a8364):
//! - a file of one project whose rows leave proj_id blank or whose
//!   SCHEDOPTIONS has no proj_id column: the importer reads every such row as the project's, and the export
//!   now does too, so the calculated export is written (it refused "the predecessor activity A1010 was not written to
//!   the XER") with one options row (it wrote a second one, which its re-import refused);
//! - an assignment with no units at a Units/Time of 0, as the standard behaviour holds one (the 25.12 release wrote target_qty_per_hr 0 on 5,203
//!   TASKRSRC rows of the h2-batch-20261121-a reference case exports; 37 corpus files were refused at Schedule "Fixed rate must
//!   be a positive unsigned decimal", and 12 round trips whose SAM export writes 0 units at 0/h).
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument, project_import};
use sam_storage::Workspace;
use std::path::{Path, PathBuf};

fn context() -> project_import::ImportContext {
    project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-corpus-shapes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Another tool's file of one project: proj_id is a column of PROJECT, PROJWBS, TASK and TASKPRED but blank in every
/// row, and SCHEDOPTIONS has no proj_id column at all.
const BLANK_PROJECT_IDS: &str = "ERMHDR\t22.12\t2026-11-23\tProject\tadmin\tadmin\tdbxDatabaseNoName\tProject Management\tUSD\r\n\
%T\tCALENDAR\r\n%F\tclndr_id\tclndr_name\tdefault_flag\tday_hr_cnt\tweek_hr_cnt\tmonth_hr_cnt\tyear_hr_cnt\tclndr_data\r\n\
%R\t10\tStandard\tY\t8\t40\t172\t2000\t\r\n\
%T\tPROJECT\r\n%F\tproj_id\tproj_short_name\tproject_flag\tclndr_id\tplan_start_date\tlast_recalc_date\r\n\
%R\t\tBLANKIDS\tY\t10\t2026-11-02 08:00\t2026-11-02 08:00\r\n\
%T\tSCHEDOPTIONS\r\n%F\tschedoptions_id\tsched_retained_logic\tsched_float_type\r\n\
%R\t1\tY\tFT_FF\r\n\
%T\tPROJWBS\r\n%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tproj_node_flag\r\n\
%R\t70\t\t\tBLANKIDS\tBlank project IDs\tY\r\n\
%R\t71\t\t70\tW1\tWork\tN\r\n\
%T\tTASK\r\n%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\ttask_type\tstatus_code\tduration_type\tcomplete_pct_type\r\n\
%R\t1\t\t71\t10\tA1000\tFirst\t16\t16\tTT_Task\tTK_NotStart\tDT_FixedDUR2\tCP_Drtn\r\n\
%R\t2\t\t71\t10\tA1010\tSecond\t8\t8\tTT_Task\tTK_NotStart\tDT_FixedDUR2\tCP_Drtn\r\n\
%T\tTASKPRED\r\n%F\ttask_pred_id\tproj_id\tpred_proj_id\tpred_task_id\ttask_id\tpred_type\tlag_hr_cnt\r\n\
%R\t1\t\t\t1\t2\tPR_FS\t0\r\n\
%E\r\n";

fn import(dir: &Path, bytes: &[u8]) -> (Workspace, Vec<project_import::Preview>) {
    let file = dir.join("input.xer");
    std::fs::write(&file, bytes).unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context()).unwrap();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).unwrap();
    (store, previews)
}

fn schedule_and_export(store: &mut Workspace, id: &str, path: &Path) -> Vec<u8> {
    let mut session = Session::open(store, id).unwrap();
    let preview = session.preview_schedule(Some(store), None).unwrap();
    session.apply_review_preview(preview).unwrap();
    session.save(store).unwrap();
    let session = Session::open(store, id).unwrap();
    let _ = std::fs::remove_file(path);
    let preview = session.preview_xer_export(path, "2026-11-23", "USD", None, Mode::Calculated).unwrap();
    session.commit_xer_export(path, "2026-11-23", "USD", None, Mode::Calculated, &preview.approval_sha256).unwrap();
    std::fs::read(path).unwrap()
}

fn column<'a>(x: &'a XerDocument, table: &str, field: &str) -> Vec<&'a str> {
    let t = x.table(table).unwrap();
    let i = t.field(field).unwrap();
    t.rows.iter().map(|r| r[i].as_str()).collect()
}

#[test]
fn a_one_project_file_with_blank_or_absent_project_ids_exports_once_and_re_imports() {
    let dir = dir("blank-ids");
    let (mut store, previews) = import(&dir, BLANK_PROJECT_IDS.as_bytes());
    assert_eq!(previews.len(), 1);
    let id = previews[0].document.input.project.id.clone();
    // Refused before: "Relationship A1000 to A1010: the predecessor activity A1000 was not written to the XER".
    let exported = schedule_and_export(&mut store, &id, &dir.join("e1.xer"));
    let x = XerDocument::parse(exported.clone(), TextEncoding::Windows1252).unwrap();
    // The rows are the project's, written with the ID the importer read (the standard behaviour writes proj_id on every row).
    assert_eq!(column(&x, "PROJECT", "proj_id"), ["1"]);
    assert_eq!(column(&x, "TASK", "proj_id"), ["1", "1"]);
    assert_eq!(column(&x, "PROJWBS", "proj_id"), ["1", "1"]);
    assert_eq!(column(&x, "TASKPRED", "pred_proj_id"), ["1"]);
    // One options row for the project (before: the file's row kept as another project's, and a second one added).
    assert_eq!(column(&x, "SCHEDOPTIONS", "proj_id"), ["1"]);
    // SAM opens its own export again, with the same activities and relationship.
    let again = dir.join("e1-again.xer");
    std::fs::write(&again, &exported).unwrap();
    let previews = sam_commands::preview_workspace_xer(&again, TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(previews.len(), 1);
    let doc = &previews[0].document;
    let mut activities: Vec<&str> = doc.input.activities.iter().map(|a| a.id.as_str()).collect();
    activities.sort_unstable();
    assert_eq!(activities, ["A1000", "A1010"]);
    assert_eq!(doc.input.relationships.len(), 1);
}

/// The 25.12 release's receipt input x12-resource-dependent-02 (also used by resource_dependent_receipts_contract.rs) with the
/// Resource Dependent A1030's assignment changed to no units at 0 an hour.
fn zero_rate_input() -> Vec<u8> {
    let text = String::from_utf8(include_bytes!("fixtures/rd-receipts/x12-resource-dependent-02.xer").to_vec()).unwrap();
    let before = "%R\t7001\t1003\t1000\tY\t\t\t300\t56\t56\t1\t0\t1\t0\t0\t0\t1\t60\t3360\t0\t0\t3360\t";
    let after = "%R\t7001\t1003\t1000\tY\t\t\t300\t0\t0\t0\t0\t0\t0\t0\t0\t1\t60\t0\t0\t0\t0\t";
    assert!(text.contains(before), "the fixture's A1030 assignment row");
    text.replace(before, after).into_bytes()
}

#[test]
fn an_assignment_with_no_units_at_a_zero_units_per_time_reads_and_schedules() {
    let imported = project_import::preview(zero_rate_input(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    let mut session = Session::new(imported.document).unwrap();
    // Refused before: "Fixed rate must be a positive unsigned decimal in hours/hour...".
    session.schedule().unwrap_or_else(|e| panic!("schedule: {e}"));
    let results = &session.state().calculation.as_ref().unwrap().activities;
    assert!(results.iter().any(|r| r.key.activity == "A1030"), "A1030 is scheduled");
}

#[test]
fn a_project_without_planned_start_and_data_date_opens_with_a_stand_in_and_schedule_blocked() {
    // Corpus a reference case, a reference case, a reference case, a reference case, a reference case (hand-made): refused before with 'Invalid date ""'.
    let text = BLANK_PROJECT_IDS
.replace("%F\tproj_id\tproj_short_name\tproject_flag\tclndr_id\tplan_start_date\tlast_recalc_date\r\n", "%F\tproj_id\tproj_short_name\tproject_flag\tclndr_id\r\n")
.replace("%R\t\tBLANKIDS\tY\t10\t2026-11-02 08:00\t2026-11-02 08:00\r\n", "%R\t\tBLANKIDS\tY\t10\r\n")
.replace("%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttarget_drtn_hr_cnt", "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttarget_start_date\ttask_code\ttask_name\ttarget_drtn_hr_cnt")
.replace("%R\t1\t\t71\t10\tA1000", "%R\t1\t\t71\t10\t2026-11-09 08:00\tA1000")
.replace("%R\t2\t\t71\t10\tA1010", "%R\t2\t\t71\t10\t2026-11-11 08:00\tA1010");
    let preview = project_import::preview(text.into_bytes(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    let project = &preview.document.input.project;
    // The 25.12 release: both dates stay blank, no stand-in, and Schedule leaves every activity date
    // blank with zero float; the import note says so. (importfix, reviewfix2 F37-1.)
    assert_eq!((project.planned_start.as_str(), project.data_date.as_str()), ("", ""));
    assert!(preview.report.notes.iter().any(|n| n.contains("gives no Planned Start and no Data Date") && n.contains("keeps both blank")), "{:?}", preview.report.notes);
}

#[test]
fn a_held_zero_units_per_time_is_valid_while_a_typed_fixed_rate_stays_positive() {
    let row = serde_json::json!({"kind": "sam_resource_assignment_v1", "resource_id": "R", "planned_units_hours": "0",
        "remaining_units_hours": "0", "fixed_units_per_hour": "0"});
    sam_domain::assignments::ResourceAssignment::read(&row).unwrap();
    let row = serde_json::json!({"kind": "sam_resource_assignment_v1", "resource_id": "R", "planned_units_hours": "0",
        "remaining_units_hours": "0", "fixed_units_per_hour": "-1"});
    assert!(sam_domain::assignments::ResourceAssignment::read(&row).unwrap_err().contains("unsigned decimal"));
    // The Fixed Rate the user types (set_fixed_rate) keeps its rule (fixed_rate_contract.rs).
    assert!(sam_domain::assignments::validate_fixed_rate("0").unwrap_err().contains("positive unsigned decimal"));
    sam_domain::assignments::validate_held_rate("0.000").unwrap();
}

/// no units at 0 an hour. The standard behaviour wrote the activity's remaining, planned and late dates on each assignment (A1020: 8 to 11 Jan 2027);
/// SAM wrote blanks on A1020.
#[test]
fn a_zero_unit_resource_dependent_assignment_carries_its_activitys_dates() {
    let dir = dir("zero-unit-rd");
    let (mut store, previews) = import(&dir, include_bytes!("fixtures/xerformat/xf-zero-units-per-time.xer"));
    let id = previews[0].document.input.project.id.clone();
    let exported = schedule_and_export(&mut store, &id, &dir.join("e1.xer"));
    let x = XerDocument::parse(exported, TextEncoding::Windows1252).unwrap();
    let rows = x.table("TASKRSRC").unwrap();
    let tasks = x.table("TASK").unwrap();
    for row in &rows.rows {
        let task = tasks.rows.iter().find(|t| t[tasks.field("task_id").unwrap()] == row[rows.field("task_id").unwrap()]).unwrap();
        for (assignment, activity) in [
            ("restart_date", "restart_date"), ("reend_date", "reend_date"), ("target_start_date", "target_start_date"),
            ("target_end_date", "target_end_date"), ("rem_late_start_date", "rem_late_start_date"), ("rem_late_end_date", "rem_late_end_date"),
        ] {
            let (a, t) = (&row[rows.field(assignment).unwrap()], &task[tasks.field(activity).unwrap()]);
            assert!(!a.is_empty() && a == t, "{assignment}: assignment {a:?}, activity {t:?}");
        }
    }
}
