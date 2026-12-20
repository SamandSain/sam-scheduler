//! A calculated XER export keeps original durations that no rule changes (round-2 G-E, finding R2 F3 and the 10-of-42 sweep).
//! - A completed activity whose driving assignment holds its own Planned Duration keeps it, though its Planned dates span less
//!   (Maple Grove 29 March / MGCC update 2 A3030: 32 h over a two-day span; the assignment of a completed activity lives only in
//!   the retained file).
//! - A Not Started Task Dependent activity changes its original duration only by the deliberate rule: Schedule moved its
//!   Remaining Duration (an Expected Finish stretched it) and Planned Duration follows Remaining. Without an Expected Finish it keeps it.
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument};
use sam_storage::Workspace;
use std::path::PathBuf;

fn fixture(parts: &[&str]) -> Vec<u8> {
    let mut path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures"].iter().collect();
    path.extend(parts);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Imports the file, schedules it and exports it calculated; returns (the file as read, the export).
fn calculated(tag: &str, bytes: Vec<u8>) -> (XerDocument, XerDocument) {
    let dir = std::env::temp_dir().join(format!("sam-calc-durations-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("input.xer");
    std::fs::write(&file, &bytes).unwrap();
    let context: sam_exchange::project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context).unwrap();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).unwrap();
    let id = previews[0].document.input.project.id.clone();
    let mut session = Session::open(&store, &id).unwrap();
    session.schedule().unwrap();
    session.save(&mut store).unwrap();
    let session = Session::open(&store, &id).unwrap();
    let out = dir.join("out.xer");
    let preview = session.preview_xer_export(&out, "2027-03-01", "USD", None, Mode::Calculated).unwrap();
    session.commit_xer_export(&out, "2027-03-01", "USD", None, Mode::Calculated, &preview.approval_sha256).unwrap();
    let exported = std::fs::read(&out).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap(), XerDocument::parse(exported, TextEncoding::Windows1252).unwrap())
}

/// Each TASK row of a file as (task_code, column -> value).
fn tasks(xer: &XerDocument) -> Vec<(String, std::collections::BTreeMap<String, String>)> {
    let table = xer.table("TASK").unwrap();
    let code = table.field("task_code").unwrap();
    table
.rows
.iter()
.map(|row| (row[code].clone(), table.fields.iter().cloned().zip(row.iter().cloned()).collect()))
.collect()
}

#[test]
fn a_completed_activity_keeps_its_original_duration_in_the_maple_grove_and_course_files() {
    for (tag, parts) in [("mgcc1", ["course-mgcc", "MGCC update 1.xer"]), ("mgcc2", ["course-mgcc", "MGCC update 2.xer"])] {
        let (before, after) = calculated(tag, fixture(&parts));
        let after = tasks(&after).into_iter().collect::<std::collections::BTreeMap<_, _>>();
        let mut checked = 0;
        for (code, row) in tasks(&before) {
            if row["status_code"] == "TK_Complete" && row["task_type"] == "TT_Task" {
                assert_eq!(after[&code]["target_drtn_hr_cnt"], row["target_drtn_hr_cnt"], "{tag} {code}: a completed activity's original duration changed");
                checked += 1;
            }
        }
        assert!(checked > 0, "{tag}: no completed activity to check");
        assert_eq!(after["A3030"]["target_drtn_hr_cnt"], "32", "{tag}: A3030 keeps 32 h");
    }
}

#[test]
fn a_not_started_task_dependent_duration_changes_only_where_an_expected_finish_stretched_it() {
    for (tag, parts) in [
        ("amp", ["calcfix2", "actual_dates_mandatory_predecessor_off.xer"]),
        ("lnsf", ["calcfix2", "loe_not_started_ff_successors_finished_progress_override.xer"]),
        ("g102", ["both-progress-flags-calcfix", "gentrial1_02.xer"]),
        ("g104", ["both-progress-flags-calcfix", "gentrial1_04.xer"]),
    ] {
        let (before, after) = calculated(tag, fixture(&parts));
        let after = tasks(&after).into_iter().collect::<std::collections::BTreeMap<_, _>>();
        let mut moved = 0;
        for (code, row) in tasks(&before) {
            if row["status_code"] == "TK_NotStart" && row["task_type"] == "TT_Task" && after[&code]["target_drtn_hr_cnt"] != row["target_drtn_hr_cnt"] {
                moved += 1;
                assert!(!row["expect_end_date"].is_empty(), "{tag} {code}: the duration changed with no Expected Finish to stretch it");
                assert_eq!(after[&code]["target_drtn_hr_cnt"], after[&code]["remain_drtn_hr_cnt"], "{tag} {code}: Planned Duration follows Remaining");
            }
        }
        assert!(moved > 0, "{tag}: the deliberate Expected Finish case did not occur");
    }
}
