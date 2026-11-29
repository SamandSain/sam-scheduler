//! round trip,: 24 public files exported and then refused "Import requires exactly one project-root WBS",
//! because the export wrote the column blank). The export now writes Y on the one node without a parent and N on the
//! others, as the importer reads the file and as the standard behaviour writes its project node; a column blank on every node is also read
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument};
use sam_storage::Workspace;
use std::path::{Path, PathBuf};

fn context() -> sam_exchange::project_import::ImportContext {
    sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-rootflag-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A file from another tool: PROJWBS has no proj_node_flag column (the importer takes the one node without a parent).
const NO_ROOT_FLAG: &str = "ERMHDR\t22.12\t2026-11-23\tProject\tadmin\tadmin\tdbxDatabaseNoName\tProject Management\tUSD\r\n\
%T\tCALENDAR\r\n%F\tclndr_id\tclndr_name\tdefault_flag\tday_hr_cnt\tweek_hr_cnt\tmonth_hr_cnt\tyear_hr_cnt\tclndr_data\r\n\
%R\t10\tStandard\tY\t8\t40\t172\t2000\t\r\n\
%T\tPROJECT\r\n%F\tproj_id\tproj_short_name\tproject_flag\tclndr_id\tplan_start_date\tlast_recalc_date\r\n\
%R\t7\tROOTFLAG\tY\t10\t2026-11-02 08:00\t2026-11-02 08:00\r\n\
%T\tPROJWBS\r\n%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\r\n\
%R\t70\t7\t\tROOTFLAG\tRoot flag\r\n\
%R\t71\t7\t70\tW1\tWork\r\n\
%T\tTASK\r\n%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\ttask_type\tstatus_code\tduration_type\tcomplete_pct_type\r\n\
%R\t1\t7\t71\t10\tA1000\tFirst\t16\t16\tTT_Task\tTK_NotStart\tDT_FixedDUR2\tCP_Drtn\r\n\
%R\t2\t7\t71\t10\tA1010\tSecond\t8\t8\tTT_Task\tTK_NotStart\tDT_FixedDUR2\tCP_Drtn\r\n\
%T\tTASKPRED\r\n%F\ttask_pred_id\tproj_id\tpred_proj_id\tpred_task_id\ttask_id\tpred_type\tlag_hr_cnt\r\n\
%R\t1\t7\t7\t1\t2\tPR_FS\t0\r\n\
%E\r\n";

fn import(dir: &Path, bytes: &[u8]) -> (Workspace, Vec<sam_exchange::project_import::Preview>) {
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

#[test]
fn the_calculated_export_of_a_file_without_root_flags_marks_the_root_and_re_imports() {
    let dir = dir("export");
    let (mut store, previews) = import(&dir, NO_ROOT_FLAG.as_bytes());
    let id = previews[0].document.input.project.id.clone();
    let exported = schedule_and_export(&mut store, &id, &dir.join("e1.xer"));
    let x = XerDocument::parse(exported.clone(), TextEncoding::Windows1252).unwrap();
    let wbs = x.table("PROJWBS").unwrap();
    let (key, flag) = (wbs.field("wbs_id").unwrap(), wbs.field("proj_node_flag").unwrap());
    let flags: Vec<(&str, &str)> = wbs.rows.iter().map(|r| (r[key].as_str(), r[flag].as_str())).collect();
    assert_eq!(flags, [("70", "Y"), ("71", "N")]);
    // SAM opens its own export again (refused before: "Import requires exactly one project-root WBS").
    let again = dir.join("e1-again.xer");
    std::fs::write(&again, &exported).unwrap();
    let previews = sam_commands::preview_workspace_xer(&again, TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(previews[0].document.input.wbs.iter().filter(|w| w.parent.is_none()).count(), 1);
}

#[test]
fn a_root_flag_column_blank_on_every_node_reads_as_the_node_without_a_parent() {
    let blank = NO_ROOT_FLAG
.replace("%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\r\n", "%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tproj_node_flag\r\n")
.replace("%R\t70\t7\t\tROOTFLAG\tRoot flag\r\n", "%R\t70\t7\t\tROOTFLAG\tRoot flag\t\r\n")
.replace("%R\t71\t7\t70\tW1\tWork\r\n", "%R\t71\t7\t70\tW1\tWork\t\r\n");
    let preview = sam_exchange::project_import::preview(blank.into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    let root: Vec<&str> = preview.document.input.wbs.iter().filter(|w| w.parent.is_none()).map(|w| w.id.as_str()).collect();
    assert_eq!(root, ["ROOTFLAG"]);
    assert!(preview.report.notes.iter().any(|n| n.contains("proj_node_flag blank on every node")), "{:?}", preview.report.notes);
}
