#![recursion_limit = "1024"]
//! A reviewed write on a disposable copy of a REAL the 22.12 release database. The copy is the sample database of the
//! WBS element and an activity to project MFG00337 through the reviewed writer (Preview, then Commit of exactly that
//! Preview) with the core-write gate allowing this one marked test database; the written copy is then opened in the 22.12 release on
//! the clone. Skipped when the copy is not on this machine.
use rusqlite::Connection;
use sam_commands::compat_database::{self, Plan, Sqlite};
use sam_domain::admin_preferences::{CompatCoreWrites, TestDatabase};
use sam_storage::connection_settings::Settings;
use std::path::PathBuf;

const ROOT: &str = r"compat-reference/databases";

fn count(path: &PathBuf, sql: &str) -> i64 {
    Connection::open(path).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// r19: writing into an enterprise database is switched off in this release ( MVP decision) unless SAM_ENABLE_DATABASE_WRITES is 1,
/// the scripted-proof switch; these contract tests are such proofs, so each sets it.
fn enable_database_writes() {
    sam_storage::compat_write::enable_for_scripted_proofs();
}

#[test]
fn a_reviewed_write_lands_in_a_real_22_12_database_and_it_stays_a_22_12_database() {
    enable_database_writes();
    let original = PathBuf::from(ROOT).join("orig").join("SAM-COMPAT-22.db");
    if !original.exists() {
        return;
    }
    let dir = PathBuf::from(ROOT).join("written");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("SAM-COMPAT-22-written.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    std::fs::copy(&original, &path).unwrap();
    let before = (count(&path, "SELECT count(*) FROM TASK"), count(&path, "SELECT count(*) FROM PROJWBS"));

    let provider = Sqlite { path: &path, settings: Settings::default() };
    let release = compat_database::release(&provider).unwrap();
    assert_eq!(release.release.as_deref(), Some("22.12"), "{}", release.status);

    let fingerprint = compat_database::database_fingerprint(&provider).unwrap();
    let core = CompatCoreWrites { enabled: true, test_databases: vec![TestDatabase { name: "dynver3 copy of SAM-COMPAT-22".into(), fingerprint }] };
    let plan: Plan = serde_json::from_value(serde_json::json!({
        "actor": "SAMREF",
        "stamp": "2026-11-22 18:30:00",
        "changes": [
            { "table": "PROJWBS", "operation": "insert", "key": {},
              "values": { "proj_id": "4428", "parent_wbs_id": "25678", "wbs_short_name": "DYNV", "wbs_name": "Written by SAM dynver3",
                          "obs_id": "1470", "seq_num": "600", "est_wt": "1", "proj_node_flag": "N", "sum_data_flag": "Y",
                          "status_code": "WS_Open", "ev_compute_type": "EC_Cmp_pct", "ev_etc_compute_type": "EE_PF_cpi",
                          "guid": "DynverWbsGuid00000002A" },"base": null },
            { "table": "TASK", "operation": "insert", "key": {},
              "values": { "proj_id": "4428", "wbs_id": "@new:0", "clndr_id": "5829", "task_code": "DYNV1000",
                          "task_name": "Activity written by SAM", "task_type": "TT_Task", "status_code": "TK_NotStart",
                          "duration_type": "DT_FixedDrtn", "complete_pct_type": "CP_Drtn", "priority_type": "PT_Normal",
                          "rev_fdbk_flag": "N", "lock_plan_flag": "N", "auto_compute_act_flag": "Y", "est_wt": "1",
                          "phys_complete_pct": "0", "driving_path_flag": "N", "control_updates_flag": "N",
                          "target_drtn_hr_cnt": "80", "remain_drtn_hr_cnt": "80", "total_float_hr_cnt": "0", "free_float_hr_cnt": "0",
                          "act_work_qty": "0", "remain_work_qty": "0", "target_work_qty": "0", "target_equip_qty": "0",
                          "act_equip_qty": "0", "remain_equip_qty": "0", "act_this_per_work_qty": "0", "act_this_per_equip_qty": "0",
                          "target_start_date": "2026-12-01 08:00:00", "target_end_date": "2026-12-14 17:00:00",
                          "early_start_date": "2026-12-01 08:00:00", "early_end_date": "2026-12-14 17:00:00",
                          "late_start_date": "2026-12-01 08:00:00", "late_end_date": "2026-12-14 17:00:00",
                          "restart_date": "2026-12-01 08:00:00", "reend_date": "2026-12-14 17:00:00",
                          "rem_late_start_date": "2026-12-01 08:00:00", "rem_late_end_date": "2026-12-14 17:00:00",
                          "guid": "DynverTaskGuid0000002A" },
              "base": null }
        ]
    }))
.unwrap();
    let reviewed = compat_database::write_preview_gated(&provider, &plan, &core).unwrap();
    // The Preview wrote nothing.
    assert_eq!((count(&path, "SELECT count(*) FROM TASK"), count(&path, "SELECT count(*) FROM PROJWBS")), before);
    compat_database::write_commit_gated(&provider, &plan, &reviewed.sha256, &core).unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM TASK"), before.0 + 1);
    assert_eq!(count(&path, "SELECT count(*) FROM PROJWBS"), before.1 + 1);
    assert_eq!(count(&path, "SELECT count(*) FROM TASK WHERE task_code='DYNV1000' AND proj_id=4428"), 1);
    // A repeat of the same Preview is refused and writes nothing more.
    assert!(compat_database::write_commit_gated(&provider, &plan, &reviewed.sha256, &core).is_err());
    assert_eq!(count(&path, "SELECT count(*) FROM TASK"), before.0 + 1);

    // Still a 22.12 release database, and SAM reads the project back with the new activity.
    let after = compat_database::release(&provider).unwrap();
    assert_eq!(after.release.as_deref(), Some("22.12"));
    let opened = compat_database::open(&provider, 4428).unwrap();
    assert_eq!(opened.projection.report.activities, 46);
    let receipt = serde_json::json!({
        "source_sha256": "D03897FB31BA20AC5BBBC4C55FEE603A0FE331DA573B1C4DC459D4AAA494CF65",
        "detected": after.status,
        "preview_sha256": reviewed.sha256,
        "tasks_before": before.0, "tasks_after": before.0 + 1, "wbs_before": before.1, "wbs_after": before.1 + 1,
        "rows": reviewed.rows.iter().map(|r| format!("{} {:?}", r.table, r.operation)).collect::<Vec<_>>(),
    });
    std::fs::write(dir.join("write-receipt.json"), serde_json::to_string_pretty(&receipt).unwrap()).unwrap();
}

fn provider_writer<'a>(provider: &'a Sqlite<'a>) -> &'a dyn sam_storage::compat_write::Writer {
    use sam_commands::compat_database::Provider;
    provider.writer().expect("the SQLite provider has a writer")
}

fn comment_plan(task: &str, user: &str, text: &str) -> Plan {
    serde_json::from_value(serde_json::json!({
        "actor": "SAMREF", "stamp": "2026-11-22 18:40:00",
        "changes": [ { "table": "DISCUSSION", "operation": "insert", "key": {},
            "values": { "task_id": task, "proj_id": "4428", "user_id": user, "discussion_value": text,
                        "discussion_date": "2026-11-22 18:40:00", "is_rejected": "Y" }, "base": null } ]
    }))
.unwrap()
}

/// The P4 (EPPM status review) write route on a real the 22.12 release Professional database. The Professional
/// database has no WBSREVIEWERS, OBSPROJ, CHGTASK, and its DISCUSSION table has neither proj_id nor is_rejected; the route
/// must work there with Professional's own rules: Preview writes nothing, Commit writes the comment without the two columns
/// the database lacks, a row naming a task that does not exist is refused, and a status-update table (CHGTASK) is refused
/// as absent. The Admin Superuser SAMREF is the actor, as in the database.
#[test]
fn the_p4_route_works_in_a_real_professional_database() {
    enable_database_writes();
    use sam_commands::eppm::views::EppmDirectAuthority;
    let original = PathBuf::from(ROOT).join("orig").join("SAM-COMPAT-22.db");
    if !original.exists() {
        return;
    }
    let dir = PathBuf::from(ROOT).join("written");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("SAM-COMPAT-22-comment.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    std::fs::copy(&original, &path).unwrap();
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let writer = provider_writer(&provider);
    let before = count(&path, "SELECT count(*) FROM DISCUSSION");

    let plan = comment_plan("100515", "91", "comment written by SAM");
    let reviewed = sam_storage::compat_write::preview(writer, &plan, &EppmDirectAuthority).unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM DISCUSSION"), before, "a Preview writes nothing");
    let after = reviewed.rows.iter().find(|r| r.table == "DISCUSSION").unwrap().after.as_ref().unwrap();
    assert!(!after.contains_key("proj_id") && !after.contains_key("is_rejected"), "columns the database lacks are left out: {after:?}");
    assert_eq!(after["task_id"].as_deref(), Some("100515"));
    sam_storage::compat_write::commit(writer, &plan, &EppmDirectAuthority, &reviewed.sha256).unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM DISCUSSION WHERE task_id=100515 AND discussion_value='comment written by SAM'"), before + 1);
    // The same Preview cannot be committed twice.
    assert!(sam_storage::compat_write::commit(writer, &plan, &EppmDirectAuthority, &reviewed.sha256).is_err());
    assert_eq!(count(&path, "SELECT count(*) FROM DISCUSSION"), before + 1);

    // Refusals write nothing: an activity the database does not have, and a status-update table it does not have.
    let missing = comment_plan("999999999", "91", "no such activity");
    let error = sam_storage::compat_write::preview(writer, &missing, &EppmDirectAuthority).unwrap_err();
    assert!(error.contains("does not exist") || error.contains("not exactly one"), "{error}");
    let status: Plan = serde_json::from_value(serde_json::json!({
        "actor": "SAMREF", "stamp": "2026-11-22 18:40:00",
        "changes": [ { "table": "CHGTASK", "operation": "update", "key": { "transaction_id": "1", "task_id": "100515" },
                       "values": { "approval_date": "2026-11-22 18:40:00" }, "base": null } ]
    }))
.unwrap();
    let error = sam_storage::compat_write::preview(writer, &status, &EppmDirectAuthority).unwrap_err();
    assert!(error.contains("not visible"), "{error}");
    assert_eq!(count(&path, "SELECT count(*) FROM DISCUSSION"), before + 1);
}

/// The same reviewed writes on a copy of the real the 25.12 release database: the new database of 25.12.0.54843 release as
/// bytes). SAM adds a WBS element and an activity to project COV-RS-DATED-RATES-01 (core gate on that copy), then a
/// comment row through the EPPM-direct authority; the result is opened in the 25.12 release on the clone.
#[test]
fn the_real_25_12_database_takes_the_core_write_and_the_p4_comment() {
    enable_database_writes();
    use sam_commands::eppm::views::EppmDirectAuthority;
    let original = PathBuf::from(ROOT).join("w25").join("SAM-COMPAT-25-prepared.db");
    if !original.exists() {
        return;
    }
    let dir = PathBuf::from(ROOT).join("written");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("SAM-COMPAT-25-written.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    std::fs::copy(&original, &path).unwrap();
    let before = (count(&path, "SELECT count(*) FROM TASK"), count(&path, "SELECT count(*) FROM PROJWBS"), count(&path, "SELECT count(*) FROM DISCUSSION"));
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let release = compat_database::release(&provider).unwrap();
    assert_eq!(release.release.as_deref(), Some("25.12"), "{}", release.status);

    let fingerprint = compat_database::database_fingerprint(&provider).unwrap();
    let core = CompatCoreWrites { enabled: true, test_databases: vec![TestDatabase { name: "dynver5 copy of SAM-COMPAT-25".into(), fingerprint }] };
    let plan: Plan = serde_json::from_value(serde_json::json!({
        "actor": "SAMREF", "stamp": "2026-11-22 19:10:00",
        "changes": [
            { "table": "PROJWBS", "operation": "insert", "key": {},
              "values": { "proj_id": "368", "parent_wbs_id": "3680", "wbs_short_name": "DYNV", "wbs_name": "Written by SAM dynver5",
                          "obs_id": "565", "seq_num": "100", "est_wt": "1", "proj_node_flag": "N", "sum_data_flag": "Y",
                          "status_code": "WS_Open", "ev_compute_type": "EC_Cmp_pct", "ev_etc_compute_type": "EE_PF_cpi",
                          "guid": "DynverWbsGuid00000005A" }, "base": null },
            { "table": "TASK", "operation": "insert", "key": {},
              "values": { "proj_id": "368", "wbs_id": "@new:0", "clndr_id": "638", "task_code": "DYNV2000",
                          "task_name": "Activity written by SAM into 25.12", "task_type": "TT_Task", "status_code": "TK_NotStart",
                          "duration_type": "DT_FixedDrtn", "complete_pct_type": "CP_Drtn", "priority_type": "PT_Normal",
                          "rev_fdbk_flag": "N", "lock_plan_flag": "N", "auto_compute_act_flag": "Y", "est_wt": "1",
                          "phys_complete_pct": "0", "driving_path_flag": "N",
                          "target_drtn_hr_cnt": "80", "remain_drtn_hr_cnt": "80", "total_float_hr_cnt": "0", "free_float_hr_cnt": "0",
                          "act_work_qty": "0", "remain_work_qty": "0", "target_work_qty": "0", "target_equip_qty": "0",
                          "act_equip_qty": "0", "remain_equip_qty": "0", "act_this_per_work_qty": "0", "act_this_per_equip_qty": "0",
                          "target_start_date": "2027-02-01 08:00:00", "target_end_date": "2027-02-12 17:00:00",
                          "early_start_date": "2027-02-01 08:00:00", "early_end_date": "2027-02-12 17:00:00",
                          "late_start_date": "2027-02-01 08:00:00", "late_end_date": "2027-02-12 17:00:00",
                          "restart_date": "2027-02-01 08:00:00", "reend_date": "2027-02-12 17:00:00",
                          "rem_late_start_date": "2027-02-01 08:00:00", "rem_late_end_date": "2027-02-12 17:00:00",
                          "guid": "DynverTaskGuid0000005A" }, "base": null }
        ]
    }))
.unwrap();
    let reviewed = compat_database::write_preview_gated(&provider, &plan, &core).unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM TASK"), before.0, "a Preview writes nothing");
    compat_database::write_commit_gated(&provider, &plan, &reviewed.sha256, &core).unwrap();
    assert_eq!((count(&path, "SELECT count(*) FROM TASK"), count(&path, "SELECT count(*) FROM PROJWBS")), (before.0 + 1, before.1 + 1));
    assert!(compat_database::write_commit_gated(&provider, &plan, &reviewed.sha256, &core).is_err(), "a repeat is another Preview");

    // The P4 comment route, in the same database.
    let writer = provider_writer(&provider);
    let comment: Plan = serde_json::from_value(serde_json::json!({
        "actor": "SAMREF", "stamp": "2026-11-22 19:11:00",
        "changes": [ { "table": "DISCUSSION", "operation": "insert", "key": {},
            "values": { "task_id": "35845", "proj_id": "368", "user_id": "25", "discussion_value": "comment written by SAM",
                        "discussion_date": "2026-11-22 19:11:00", "is_rejected": "Y" }, "base": null } ]
    }))
.unwrap();
    let reviewed_comment = sam_storage::compat_write::preview(writer, &comment, &EppmDirectAuthority).unwrap();
    let row = reviewed_comment.rows.iter().find(|r| r.table == "DISCUSSION").unwrap().after.as_ref().unwrap();
    assert!(!row.contains_key("proj_id") && !row.contains_key("is_rejected"), "{row:?}");
    sam_storage::compat_write::commit(writer, &comment, &EppmDirectAuthority, &reviewed_comment.sha256).unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM DISCUSSION"), before.2 + 1);
    let missing: Plan = serde_json::from_value(serde_json::json!({
        "actor": "SAMREF", "stamp": "2026-11-22 19:12:00",
        "changes": [ { "table": "DISCUSSION", "operation": "insert", "key": {},
            "values": { "task_id": "999999999", "user_id": "25", "discussion_value": "nothing" }, "base": null } ]
    }))
.unwrap();
    assert!(sam_storage::compat_write::preview(writer, &missing, &EppmDirectAuthority).is_err());

    // Still a 25.12 release database; SAM reads the project back with the new activity.
    assert_eq!(compat_database::release(&provider).unwrap().release.as_deref(), Some("25.12"));
    let opened = compat_database::open(&provider, 368).unwrap();
    assert_eq!(opened.projection.report.activities, 11);
    std::fs::write(
        dir.join("write-receipt-25.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "detected": release.status, "preview_sha256": reviewed.sha256, "comment_preview_sha256": reviewed_comment.sha256,
            "tasks": [before.0, before.0 + 1], "wbs": [before.1, before.1 + 1], "discussion": [before.2, before.2 + 1],
        })).unwrap(),
)
.unwrap();
}
