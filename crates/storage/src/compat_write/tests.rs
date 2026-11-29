use super::*;
use crate::{connection_settings::Settings, compat_write_dialects::SqliteWriter};
use rusqlite::Connection;
use std::{fs, path::PathBuf};

const STAMP: &str = "2026-11-21 10:00:00";

fn fixture(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sam-compat-write-{name}-{}.sqlite", std::process::id()));
    let _ = fs::remove_file(&path);
    Connection::open(&path)
.unwrap()
.execute_batch(
            "CREATE TABLE NEXTKEY(key_name varchar(60) PRIMARY KEY, key_seq_num integer);
             INSERT INTO NEXTKEY VALUES ('RPT.rpt_id', 41), ('RPTBATCH.rpt_batch_id', 7);
             CREATE TABLE USERS(user_id integer, user_name varchar(60), prof_id integer);
             INSERT INTO USERS VALUES (1, 'planner', 5);
             CREATE TABLE PROJECT(proj_id integer PRIMARY KEY, checkout_flag char(1), delete_date datetime);
             INSERT INTO PROJECT VALUES (10, 'N', NULL), (11, 'Y', NULL), (12, 'N', NULL);
             CREATE TABLE PROJSHAR(proj_id integer, session_id integer);
             INSERT INTO PROJSHAR VALUES (12, 99);
             CREATE TABLE RPT(rpt_id integer PRIMARY KEY, rpt_name varchar(60), proj_id integer,
                 create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
                 delete_date datetime, delete_session_id integer);
             INSERT INTO RPT VALUES (1, 'Weekly', 10, '2026-01-01 00:00:00', 'admin', '2026-01-02 00:00:00', 'admin', NULL, NULL);
             CREATE TABLE RPTBATCH(rpt_batch_id integer PRIMARY KEY, rpt_batch_name varchar(60) NOT NULL, proj_id integer);",
)
.unwrap();
    path
}

fn writer(path: &PathBuf) -> SqliteWriter<'_> {
    SqliteWriter { path, settings: Settings::default() }
}

fn row(pairs: &[(&str, &str)]) -> Row {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), Some((*v).to_owned()))).collect()
}

fn insert(table: &str, values: &[(&str, &str)]) -> Change {
    Change { table: table.into(), operation: Operation::Insert, key: Row::new(), values: row(values), base: None }
}

fn plan(changes: Vec<Change>) -> Plan {
    Plan { actor: "planner".into(), stamp: STAMP.into(), changes }
}

fn count(path: &PathBuf, table: &str) -> i64 {
    Connection::open(path).unwrap().query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

fn weekly_base() -> Row {
    let mut base = row(&[
        ("rpt_id", "1"), ("rpt_name", "Weekly"), ("proj_id", "10"), ("create_date", "2026-01-01 00:00:00"),
        ("create_user", "admin"), ("update_date", "2026-01-02 00:00:00"), ("update_user", "admin"),
    ]);
    base.insert("delete_date".into(), None);
    base.insert("delete_session_id".into(), None);
    base
}

fn rename(base: Row) -> Plan {
    plan(vec![Change {
        table: "RPT".into(),
        operation: Operation::Update,
        key: row(&[("rpt_id", "1")]),
        values: row(&[("rpt_name", "Monthly")]),
        base: Some(base),
    }])
}

#[test]
fn preview_lists_every_row_and_writes_nothing() {
    let path = fixture("preview");
    let before = fs::read(&path).unwrap();
    let evaluation = preview(&writer(&path), &plan(vec![insert("RPT", &[("rpt_name", "New"), ("proj_id", "10")])]), &CompatUserAuthority).unwrap();
    let tables: Vec<_> = evaluation.rows.iter().map(|r| (r.table.as_str(), r.operation)).collect();
    assert_eq!(tables, [("NEXTKEY", Operation::Update), ("RPT", Operation::Insert)]);
    assert_eq!(evaluation.rows[1].key["rpt_id"].as_deref(), Some("41"));
    assert_eq!(evaluation.rows[0].after.as_ref().unwrap()["key_seq_num"].as_deref(), Some("42"));
    assert_eq!(evaluation.rows[1].after.as_ref().unwrap()["create_user"].as_deref(), Some("planner"));
    assert_eq!(evaluation.projects, [10]);
    assert_eq!(before, fs::read(&path).unwrap());
    fs::remove_file(&path).unwrap();
}

#[test]
fn commit_writes_the_reviewed_rows_and_a_repeat_is_refused() {
    let path = fixture("commit");
    let plan = plan(vec![insert("RPT", &[("rpt_name", "New"), ("proj_id", "10")])]);
    let reviewed = preview(&writer(&path), &plan, &CompatUserAuthority).unwrap();
    let done = commit(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256).unwrap();
    assert_eq!(done.sha256, reviewed.sha256);
    let db = Connection::open(&path).unwrap();
    let stored: (String, String) = db
.query_row("SELECT rpt_name, update_user FROM RPT WHERE rpt_id=41", [], |r| Ok((r.get(0)?, r.get(1)?)))
.unwrap();
    assert_eq!(stored, ("New".into(), "planner".into()));
    let next: i64 = db.query_row("SELECT key_seq_num FROM NEXTKEY WHERE key_name='RPT.rpt_id'", [], |r| r.get(0)).unwrap();
    assert_eq!(next, 42);
    // The next key moved since the Preview, so the reviewed digest no longer matches.
    let error = commit(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256).unwrap_err();
    assert!(error.contains("no longer matches"));
    assert_eq!(count(&path, "RPT"), 2);
    // Windows does not delete a file a connection still holds open.
    drop(db);
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_changed_digest_writes_nothing() {
    let path = fixture("digest");
    let error = commit(&writer(&path), &plan(vec![insert("RPT", &[("rpt_name", "New")])]), &CompatUserAuthority, "0000").unwrap_err();
    assert!(error.contains("Nothing was written"));
    assert_eq!(count(&path, "RPT"), 1);
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_row_another_user_changed_since_the_read_is_refused() {
    let path = fixture("stale");
    let mut stale = weekly_base();
    stale.insert("update_date".into(), Some("2026-01-01 12:00:00".into()));
    let error = preview(&writer(&path), &rename(stale), &CompatUserAuthority).unwrap_err();
    assert!(error.contains("update_date changed since it was read"), "{error}");
    let good = preview(&writer(&path), &rename(weekly_base()), &CompatUserAuthority).unwrap();
    assert_eq!(good.rows[0].after.as_ref().unwrap()["rpt_name"].as_deref(), Some("Monthly"));
    fs::remove_file(&path).unwrap();
}

#[test]
fn checked_out_and_open_projects_are_refused() {
    let path = fixture("locks");
    for (project, expected) in [("11", "checked out"), ("12", "open in 1 source session")] {
        let change = plan(vec![insert("RPT", &[("rpt_name", "x"), ("proj_id", project)])]);
        let error = preview(&writer(&path), &change, &CompatUserAuthority).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_permission_lost_after_the_preview_writes_nothing() {
    let path = fixture("permission");
    let plan = plan(vec![insert("RPT", &[("rpt_name", "New")])]);
    let reviewed = preview(&writer(&path), &plan, &CompatUserAuthority).unwrap();
    Connection::open(&path).unwrap().execute("UPDATE USERS SET prof_id=6", []).unwrap();
    assert!(commit(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256).is_err());
    Connection::open(&path).unwrap().execute("DELETE FROM USERS", []).unwrap();
    assert!(commit(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256).unwrap_err().contains("USERS"));
    assert_eq!(count(&path, "RPT"), 1);
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_failed_row_rolls_the_whole_write_back() {
    let path = fixture("rollback");
    // RPTBATCH.rpt_batch_name is NOT NULL, so the second insert fails after the first applied.
    let plan = plan(vec![insert("RPT", &[("rpt_name", "New")]), insert("RPTBATCH", &[("proj_id", "10")])]);
    let reviewed = preview(&writer(&path), &plan, &CompatUserAuthority).unwrap();
    assert!(commit(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256).is_err());
    assert_eq!((count(&path, "RPT"), count(&path, "RPTBATCH")), (1, 0));
    let next: i64 = Connection::open(&path)
.unwrap()
.query_row("SELECT key_seq_num FROM NEXTKEY WHERE key_name='RPT.rpt_id'", [], |r| r.get(0))
.unwrap();
    assert_eq!(next, 41);
    fs::remove_file(&path).unwrap();
}

#[test]
fn delete_marks_a_row_that_has_delete_date_and_unlisted_tables_are_refused() {
    let path = fixture("delete");
    let delete = plan(vec![Change {
        table: "RPT".into(),
        operation: Operation::Delete,
        key: row(&[("rpt_id", "1")]),
        values: Row::new(),
        base: Some(weekly_base()),
    }]);
    let reviewed = preview(&writer(&path), &delete, &CompatUserAuthority).unwrap();
    assert!(reviewed.rows[0].soft_delete);
    commit(&writer(&path), &delete, &CompatUserAuthority, &reviewed.sha256).unwrap();
    let marked: String = Connection::open(&path).unwrap().query_row("SELECT delete_date FROM RPT WHERE rpt_id=1", [], |r| r.get(0)).unwrap();
    assert_eq!(marked, STAMP);
    // The standard behaviour shows a row as deleted by delete_session_id (its REFRDEL refresh triggers key on it): SAM writes both markers.
    let session: i64 = Connection::open(&path).unwrap().query_row("SELECT delete_session_id FROM RPT WHERE rpt_id=1", [], |r| r.get(0)).unwrap();
    assert_eq!(session.to_string(), SAM_DELETE_SESSION_ID);
    assert!(writable("TASK") && crate::compat_write::core_table("TASK").is_some());
    for table in ["SUMTASK", "JOBSVC", "TIMESHT"] {
        assert!(!writable(table));
    }
    assert!(preview(&writer(&path), &plan(vec![insert("SUMTASK", &[("proj_id", "10")])]), &CompatUserAuthority).is_err());
    fs::remove_file(&path).unwrap();
}

#[test]
fn managed_key_and_unknown_columns_cannot_be_set() {
    let path = fixture("managed");
    for (name, value) in [("update_user", "x"), ("rpt_id", "5"), ("nonexistent", "1")] {
        let change = plan(vec![insert("RPT", &[(name, value)])]);
        assert!(preview(&writer(&path), &change, &CompatUserAuthority).is_err(), "{name}");
    }
    fs::remove_file(&path).unwrap();
}

// ---------------------------------------------------------------------------------------
// D3/D4 security and settings rows (gap audit item 12). Written for the end-of-build testing
// ---------------------------------------------------------------------------------------

const ADMIN_TABLES_SQL: &str = "
    DROP TABLE USERS;
    CREATE TABLE USERS(user_id integer PRIMARY KEY, user_name varchar(60), prof_id integer, all_rsrc_access_flag char(1),
        actual_name varchar(255), email_addr varchar(120), office_phone varchar(32), passwd varchar(255),
        create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
        delete_date datetime, delete_session_id integer);
    INSERT INTO USERS VALUES
        (1, 'planner', 5, 'N', 'Plan Ner', NULL, NULL, 'planner-secret-hash', NULL, NULL, '2026-01-01 00:00:00', 'admin', NULL, NULL),
        (2, 'admin', 1, 'Y', 'Ad Min', NULL, NULL, 'admin-secret-hash', NULL, NULL, '2026-01-01 00:00:00', 'admin', NULL, NULL);
    CREATE TABLE PROFILE(prof_id integer PRIMARY KEY, superuser_flag char(1), prof_name varchar(100), prof_descr varchar(255),
        create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
        delete_date datetime, delete_session_id integer);
    INSERT INTO PROFILE VALUES (1, 'Y', 'Admin Superuser', NULL, NULL, NULL, '2026-01-01 00:00:00', 'admin', NULL, NULL),
        (5, 'N', 'Planner', NULL, NULL, NULL, '2026-01-01 00:00:00', 'admin', NULL, NULL);
    CREATE TABLE PROFPRIV(prof_id integer, priv_num integer, allow_flag char(1),
        create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
        delete_date datetime, delete_session_id integer, PRIMARY KEY(prof_id, priv_num));
    CREATE TABLE USERCOL(user_col_id integer PRIMARY KEY, table_name varchar(16), logical_data_type varchar(20),
        user_col_name varchar(32), user_col_label varchar(40),
        create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
        delete_date datetime, delete_session_id integer);
    INSERT INTO USERCOL VALUES (3, 'TASK', 'string', 'task_name', 'Activity Name', NULL, NULL, '2026-01-01 00:00:00', 'admin', NULL, NULL);
    CREATE TABLE USERSET(namespace varchar(255), setting_name varchar(255), setting_value varchar(4000), user_id integer,
        userset_blob blob, create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
        delete_date datetime, delete_session_id integer, PRIMARY KEY(namespace, setting_name, user_id));
    CREATE TABLE RSRC(rsrc_id integer PRIMARY KEY, delete_date datetime);
    INSERT INTO RSRC VALUES (7, NULL);
    CREATE TABLE RSRCSEC(user_id integer, rsrc_id integer,
        create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
        delete_date datetime, delete_session_id integer, PRIMARY KEY(user_id, rsrc_id));";

fn admin_fixture(name: &str) -> PathBuf {
    let path = fixture(name);
    Connection::open(&path).unwrap().execute_batch(ADMIN_TABLES_SQL).unwrap();
    path
}

fn by(actor: &str, changes: Vec<Change>) -> Plan {
    Plan { actor: actor.into(), stamp: STAMP.into(), changes }
}

fn update(path: &PathBuf, table: &str, key: &[(&str, &str)], values: &[(&str, Option<&str>)]) -> Change {
    let key = row(key);
    Change {
        table: table.into(),
        operation: Operation::Update,
        base: Some(read_row(&writer(path), table, &key).unwrap()),
        key,
        values: values.iter().map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned))).collect(),
    }
}

fn keyed(table: &str, operation: Operation, key: &[(&str, &str)], values: &[(&str, &str)]) -> Change {
    Change { table: table.into(), operation, key: row(key), values: row(values), base: None }
}

#[test]
fn admin_rows_need_an_admin_superuser_and_never_carry_passwords() {
    let path = admin_fixture("admin-superuser");
    let label = |path: &PathBuf| update(path, "USERCOL", &[("user_col_id", "3")], &[("user_col_label", Some("Activity"))]);
    let refused = preview(&writer(&path), &by("planner", vec![label(&path)]), &CompatUserAuthority).unwrap_err();
    assert!(refused.contains("Admin Superuser"), "{refused}");
    let plan = by("admin", vec![label(&path)]);
    let reviewed = preview(&writer(&path), &plan, &CompatUserAuthority).unwrap();
    assert_eq!(reviewed.rows[0].after.as_ref().unwrap()["user_col_label"].as_deref(), Some("Activity"));
    commit(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256).unwrap();
    let stored: (String, String) = Connection::open(&path)
.unwrap()
.query_row("SELECT user_col_label, update_user FROM USERCOL WHERE user_col_id=3", [], |r| Ok((r.get(0)?, r.get(1)?)))
.unwrap();
    assert_eq!(stored, ("Activity".into(), "admin".into()));

    let user = read_row(&writer(&path), "USERS", &row(&[("user_id", "1")])).unwrap();
    assert!(!user.contains_key("passwd"), "a stored password is never read into a row");
    let rename = by("admin", vec![update(&path, "USERS", &[("user_id", "1")], &[("actual_name", Some("Planner One"))])]);
    let shown = serde_json::to_string(&preview(&writer(&path), &rename, &CompatUserAuthority).unwrap()).unwrap();
    assert!(!shown.contains("secret-hash"), "a Preview never shows a stored password");
    let password = by("admin", vec![update(&path, "USERS", &[("user_id", "1")], &[("passwd", Some("x"))])]);
    assert!(preview(&writer(&path), &password, &CompatUserAuthority).is_err(), "a password is never written");
    fs::remove_file(&path).unwrap();
}

#[test]
fn own_settings_rows_parents_and_documented_limits() {
    let path = admin_fixture("admin-rules");
    let mine = by("planner", vec![keyed("USERSET", Operation::Insert,
        &[("namespace", "Layout"), ("setting_name", "Font"), ("user_id", "1")], &[("setting_value", "Arial")])]);
    let reviewed = preview(&writer(&path), &mine, &CompatUserAuthority).unwrap();
    commit(&writer(&path), &mine, &CompatUserAuthority, &reviewed.sha256).unwrap();
    assert_eq!(count(&path, "USERSET"), 1);
    let theirs = by("planner", vec![keyed("USERSET", Operation::Insert,
        &[("namespace", "Layout"), ("setting_name", "Font"), ("user_id", "2")], &[("setting_value", "Arial")])]);
    assert!(preview(&writer(&path), &theirs, &CompatUserAuthority).unwrap_err().contains("own settings rows"));

    let refusals = [
        (update(&path, "USERS", &[("user_id", "2")], &[("prof_id", Some("5"))]), "your own enterprise security profile"),
        (update(&path, "USERS", &[("user_id", "1")], &[("all_rsrc_access_flag", Some("maybe"))]), "Y or N"),
        (update(&path, "USERS", &[("user_id", "1")], &[("prof_id", Some("99"))]), "does not exist"),
        (update(&path, "USERCOL", &[("user_col_id", "3")], &[("user_col_name", Some("other"))]), "not a column SAM changes"),
        (update(&path, "USERCOL", &[("user_col_id", "3")], &[("user_col_label", Some("   "))]), "blank"),
        (keyed("PROFPRIV", Operation::Insert, &[("prof_id", "1"), ("priv_num", "12")], &[("allow_flag", "Y")]), "no individual privileges"),
        (keyed("USERS", Operation::Insert, &[("user_id", "3")], &[]), "does not add"),
        (keyed("RSRCSEC", Operation::Insert, &[("user_id", "1"), ("rsrc_id", "8")], &[]), "does not exist"),
    ];
    for (change, expected) in refusals {
        let error = preview(&writer(&path), &by("admin", vec![change]), &CompatUserAuthority).unwrap_err();
        assert!(error.contains(expected), "expected {expected:?} in {error}");
    }
    for allowed in [
        keyed("PROFPRIV", Operation::Insert, &[("prof_id", "5"), ("priv_num", "12")], &[("allow_flag", "Y")]),
        keyed("RSRCSEC", Operation::Insert, &[("user_id", "1"), ("rsrc_id", "7")], &[]),
        update(&path, "USERS", &[("user_id", "1")], &[("prof_id", Some("1"))]),
    ] {
        preview(&writer(&path), &by("admin", vec![allowed]), &CompatUserAuthority).unwrap();
    }
    assert!(writable("PREFER") && writable("PROFPRIV") && !writable("UACCESS") && !writable("USERDATA"));
    assert!(check_admin_value("PREFER", "week_start_day_num", Some("8")).is_err());
    assert!(check_admin_value("PREFER", "week_start_day_num", Some("2")).is_ok());
    assert!(check_admin_value("PREFER", "day_hr_cnt", Some("0")).is_err());
    assert!(check_admin_value("PREFER", "day_hr_cnt", Some("7.5")).is_ok());
    assert!(check_admin_value("PREFER", "hour_char", Some("hours")).is_err());
    assert!(check_admin_value("PREFER", "day_hr_cnt", None).is_err(), "a required column cannot be emptied");
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_superuser_profile_lost_after_the_preview_writes_nothing() {
    let path = admin_fixture("admin-lost");
    let plan = by("admin", vec![update(&path, "USERCOL", &[("user_col_id", "3")], &[("user_col_label", Some("Activity"))])]);
    let reviewed = preview(&writer(&path), &plan, &CompatUserAuthority).unwrap();
    Connection::open(&path).unwrap().execute("UPDATE USERS SET prof_id = 5 WHERE user_id = 2", []).unwrap();
    assert!(commit(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256).is_err());
    let label: String = Connection::open(&path)
.unwrap()
.query_row("SELECT user_col_label FROM USERCOL WHERE user_col_id=3", [], |r| r.get(0))
.unwrap();
    assert_eq!(label, "Activity Name", "nothing was written");
    fs::remove_file(&path).unwrap();
}

// ---- D2 core tables ----------------------------------------------------------------------

fn core_fixture(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sam-compat-core-{name}-{}.sqlite", std::process::id()));
    let _ = fs::remove_file(&path);
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime";
    Connection::open(&path)
.unwrap()
.execute_batch(&format!(
            "CREATE TABLE NEXTKEY(key_name varchar(60) PRIMARY KEY, key_seq_num integer);
             INSERT INTO NEXTKEY VALUES ('TASK.task_id', 100), ('PROJWBS.wbs_id', 200), ('TASKPRED.task_pred_id', 300), ('TASKRSRC.taskrsrc_id', 400);
             CREATE TABLE USERS(user_id integer, user_name varchar(60), prof_id integer);
             INSERT INTO USERS VALUES (1, 'planner', 5);
             CREATE TABLE PROJECT(proj_id integer PRIMARY KEY, checkout_flag char(1), delete_date datetime);
             INSERT INTO PROJECT VALUES (10, 'N', NULL), (20, 'N', NULL);
             CREATE TABLE PROJSHAR(proj_id integer, session_id integer);
             CREATE TABLE CALENDAR(clndr_id integer PRIMARY KEY, clndr_name varchar(60));
             INSERT INTO CALENDAR VALUES (5, 'Standard');
             CREATE TABLE OBS(obs_id integer PRIMARY KEY, obs_name varchar(60));
             CREATE TABLE RSRC(rsrc_id integer PRIMARY KEY, rsrc_name varchar(60), delete_date datetime);
             INSERT INTO RSRC VALUES (7, 'Crane', NULL);
             CREATE TABLE PROJWBS(wbs_id integer PRIMARY KEY, proj_id integer, parent_wbs_id integer, obs_id integer,
                 wbs_short_name varchar(40), wbs_name varchar(100), {stamps});
             INSERT INTO PROJWBS (wbs_id, proj_id, wbs_short_name, wbs_name) VALUES (1, 10, 'ROOT', 'Root'), (2, 20, 'OTHER', 'Other');
             CREATE TABLE TASK(task_id integer PRIMARY KEY, proj_id integer, wbs_id integer, clndr_id integer,
                 task_code varchar(40), task_name varchar(120), task_type varchar(20), status_code varchar(20), {stamps});
             INSERT INTO TASK (task_id, proj_id, wbs_id, clndr_id, task_code, task_name, task_type, status_code, update_date, update_user)
                 VALUES (50, 10, 1, 5, 'A1000', 'Existing', 'TT_Task', 'TK_NotStart', '2026-01-02 00:00:00', 'admin');
             CREATE TABLE TASKPRED(task_pred_id integer PRIMARY KEY, task_id integer, pred_task_id integer, proj_id integer,
                 pred_proj_id integer, pred_type varchar(10), lag_hr_cnt numeric, {stamps});
             CREATE TABLE TASKRSRC(taskrsrc_id integer PRIMARY KEY, task_id integer, proj_id integer, rsrc_id integer,
                 wbs_id integer, target_qty numeric, rate_type varchar(20), {stamps});"
))
.unwrap();
    path
}

fn allowed() -> CoreGate {
    CoreGate { allowed: true, database: "d".repeat(64) }
}

fn new_wbs_and_activity() -> Plan {
    plan(vec![
        insert("PROJWBS", &[("proj_id", "10"), ("parent_wbs_id", "1"), ("wbs_short_name", "W2"), ("wbs_name", "Second")]),
        insert("TASK", &[
            ("proj_id", "10"), ("wbs_id", "@new:0"), ("clndr_id", "5"), ("task_code", "A2000"), ("task_name", "New"),
            ("task_type", "TT_Task"), ("status_code", "TK_NotStart"),
        ]),
    ])
}

#[test]
fn core_rows_are_refused_unless_the_gate_allows_them() {
    let path = core_fixture("gate");
    let before = fs::read(&path).unwrap();
    let error = preview(&writer(&path), &new_wbs_and_activity(), &CompatUserAuthority).unwrap_err();
    assert!(error.contains("is off") && error.contains("Nothing was written"), "{error}");
    let off = preview_gated(&writer(&path), &new_wbs_and_activity(), &CompatUserAuthority, &CoreGate::off()).unwrap_err();
    assert!(off.contains("test database"), "{off}");
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_new_wbs_element_and_activity_take_allocated_keys_and_bind_the_marked_database() {
    let path = core_fixture("insert");
    let plan = new_wbs_and_activity();
    let reviewed = preview_gated(&writer(&path), &plan, &CompatUserAuthority, &allowed()).unwrap();
    let tables: Vec<_> = reviewed.rows.iter().map(|r| (r.table.as_str(), r.operation)).collect();
    assert_eq!(tables, [
        ("NEXTKEY", Operation::Update), ("NEXTKEY", Operation::Update),
        ("PROJWBS", Operation::Insert), ("TASK", Operation::Insert),
    ]);
    let task = reviewed.rows.iter().find(|r| r.table == "TASK").unwrap();
    assert_eq!(task.key["task_id"].as_deref(), Some("100"));
    assert_eq!(task.after.as_ref().unwrap()["wbs_id"].as_deref(), Some("200"));
    assert_eq!(task.after.as_ref().unwrap()["update_user"].as_deref(), Some("planner"));
    // The same plan against another marked database is another Preview: its Commit writes nothing.
    let elsewhere = CoreGate { allowed: true, database: "e".repeat(64) };
    assert!(commit_gated(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256, &elsewhere).is_err());
    assert_eq!((count(&path, "TASK"), count(&path, "PROJWBS")), (1, 2));
    // A setting turned off after the Preview writes nothing.
    assert!(commit_gated(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256, &CoreGate::off()).is_err());
    assert_eq!(count(&path, "TASK"), 1);
    commit_gated(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    assert_eq!((count(&path, "TASK"), count(&path, "PROJWBS")), (2, 3));
    assert!(commit_gated(&writer(&path), &plan, &CompatUserAuthority, &reviewed.sha256, &allowed()).is_err(), "a repeat is another Preview");
}

#[test]
fn core_parents_codes_and_duplicates_are_checked_before_anything_is_written() {
    let path = core_fixture("checks");
    let before = fs::read(&path).unwrap();
    let refused = |changes: Vec<Change>| preview_gated(&writer(&path), &plan(changes), &CompatUserAuthority, &allowed()).unwrap_err();
    let task = |wbs: &str, code: &str| insert("TASK", &[("proj_id", "10"), ("wbs_id", wbs), ("clndr_id", "5"), ("task_code", code), ("task_name", "T")]);
    assert!(refused(vec![task("2", "A3000")]).contains("belongs to project 20"));
    assert!(refused(vec![task("1", "A1000")]).contains("already an activity"));
    assert!(refused(vec![task("9", "A3000")]).contains("names no PROJWBS row"));
    let link = |pred: &str, kind: &str| insert("TASKPRED", &[
        ("task_id", "50"), ("pred_task_id", pred), ("proj_id", "10"), ("pred_proj_id", "10"), ("pred_type", kind),
    ]);
    assert!(refused(vec![link("50", "FS")]).contains("takes one of"));
    assert!(refused(vec![link("50", "PR_FS")]).contains("its own predecessor"));
    let assignment = insert("TASKRSRC", &[("task_id", "50"), ("proj_id", "10"), ("rsrc_id", "8")]);
    assert!(refused(vec![assignment]).contains("names no RSRC row"));
    let missing = insert("TASK", &[("proj_id", "10"), ("wbs_id", "1"), ("task_name", "No code")]);
    assert!(refused(vec![missing]).contains("gives task_code"));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_compat_memo_is_written_into_its_binary_column_and_read_back_as_the_reviewed_text() {
    let path = core_fixture("memo");
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime";
    Connection::open(&path)
.unwrap()
.execute_batch(&format!(
            "CREATE TABLE MEMOTYPE(memo_type_id integer PRIMARY KEY, memo_type varchar(32));
             INSERT INTO MEMOTYPE VALUES (9, 'Note');
             INSERT INTO NEXTKEY VALUES ('TASKMEMO.memo_id', 700);
             CREATE TABLE TASKMEMO(memo_id integer PRIMARY KEY, task_id integer, proj_id integer, memo_type_id integer,
                 task_memo blob, {stamps});
             ALTER TABLE TASK ADD COLUMN task_blob blob;"
))
.unwrap();
    let html = "<HTML><BODY>Pour slab \u{e9}</BODY></HTML>";
    let new_note = plan(vec![insert("TASKMEMO", &[("task_id", "50"), ("proj_id", "10"), ("memo_type_id", "9"), ("task_memo", html)])]);
    let reviewed = preview_gated(&writer(&path), &new_note, &CompatUserAuthority, &allowed()).unwrap();
    let memo = reviewed.rows.iter().find(|r| r.table == "TASKMEMO").unwrap();
    assert_eq!(memo.after.as_ref().unwrap()["task_memo"].as_deref(), Some(html), "the Preview shows the text, not bytes");
    commit_gated(&writer(&path), &new_note, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    let stored: Vec<u8> = Connection::open(&path).unwrap().query_row("SELECT task_memo FROM TASKMEMO WHERE memo_id=700", [], |r| r.get(0)).unwrap();
    assert_eq!(stored, html.as_bytes());
    // An update of the memo compares the stored text with the reviewed base and writes the new bytes.
    let key = row(&[("memo_id", "700")]);
    let base = read_row(&writer(&path), "TASKMEMO", &key).unwrap();
    assert_eq!(base["task_memo"].as_deref(), Some(html));
    let changed = "<HTML><BODY>Changed</BODY></HTML>";
    let edit = plan(vec![Change {
        table: "TASKMEMO".into(),
        operation: Operation::Update,
        key,
        values: [("task_memo".to_owned(), Some(changed.to_owned()))].into_iter().collect(),
        base: Some(base),
    }]);
    let reviewed = preview_gated(&writer(&path), &edit, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &edit, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    let stored: Vec<u8> = Connection::open(&path).unwrap().query_row("SELECT task_memo FROM TASKMEMO WHERE memo_id=700", [], |r| r.get(0)).unwrap();
    assert_eq!(stored, changed.as_bytes());
    // Any other binary column stays refused.
    let blob = plan(vec![insert("TASK", &[
        ("proj_id", "10"), ("wbs_id", "1"), ("clndr_id", "5"), ("task_code", "A3000"), ("task_name", "Blob"), ("task_blob", "x"),
    ])]);
    let refused = preview_gated(&writer(&path), &blob, &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(refused.contains("binary payload"), "{refused}");
    let nul = plan(vec![insert("TASKMEMO", &[("task_id", "50"), ("proj_id", "10"), ("memo_type_id", "9"), ("task_memo", "a\0b")])]);
    assert!(preview_gated(&writer(&path), &nul, &CompatUserAuthority, &allowed()).is_err());
    fs::remove_file(&path).unwrap();
}

// ---- dbfix: an assignment and an activity get the values itself writes ---------------------------------

/// The core fixture with a project that carries the standard defaults, a resource with its price row, and a TASKRSRC table
/// whose NOT NULL columns follow a database (no database defaults).
fn assignment_fixture(name: &str) -> PathBuf {
    let path = core_fixture(name);
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime";
    Connection::open(&path)
.unwrap()
.execute_batch(&format!(
            "DROP TABLE PROJECT; DROP TABLE RSRC; DROP TABLE TASKRSRC; DROP TABLE TASK;
             CREATE TABLE PROJECT(proj_id integer PRIMARY KEY, checkout_flag char(1), delete_date datetime, clndr_id integer,
                 plan_start_date datetime, def_duration_type varchar(20), def_task_type varchar(20),
                 def_complete_pct_type varchar(20), def_rate_type varchar(20), def_rollup_dates_flag char(1));
             INSERT INTO PROJECT VALUES (10, 'N', NULL, 5, '2027-01-08 06:00', 'DT_FixedDrtn', 'TT_Rsrc', 'CP_Units', 'COST_PER_QTY2', 'N'), (20, 'N', NULL, 5, NULL, NULL, NULL, NULL, NULL, NULL);
             CREATE TABLE RSRC(rsrc_id integer PRIMARY KEY, rsrc_name varchar(60), rsrc_type varchar(20), delete_date datetime);
             INSERT INTO RSRC VALUES (7, 'Crane', 'RT_Equip', NULL);
             CREATE TABLE RSRCRATE(rsrc_rate_id integer PRIMARY KEY, rsrc_id integer, max_qty_per_hr numeric, cost_per_qty numeric,
                 start_date datetime, delete_date datetime);
             INSERT INTO RSRCRATE VALUES (1, 7, 2, 10, '2020-01-01 00:00', NULL), (2, 7, 4, 12.5, '2026-01-01 00:00', NULL), (3, 7, 8, 99, '2028-01-01 00:00', NULL);
             CREATE TABLE TASK(task_id integer PRIMARY KEY, proj_id integer NOT NULL, wbs_id integer NOT NULL, clndr_id integer NOT NULL,
                 task_code varchar(40) NOT NULL, task_name varchar(120) NOT NULL, task_type varchar(20) NOT NULL,
                 duration_type varchar(20) NOT NULL, complete_pct_type varchar(20) NOT NULL, status_code varchar(20) NOT NULL,
                 target_start_date datetime NOT NULL, target_end_date datetime NOT NULL, guid varchar(22) NOT NULL, {stamps});
             INSERT INTO TASK (task_id, proj_id, wbs_id, clndr_id, task_code, task_name, task_type, duration_type, complete_pct_type, status_code,
                 target_start_date, target_end_date, guid)
                 VALUES (50, 10, 1, 5, 'A1000', 'Existing', 'TT_Task', 'DT_FixedDrtn', 'CP_Drtn', 'TK_NotStart', '2027-02-01 08:00', '2027-02-03 16:00', 'g');
             CREATE TABLE TASKRSRC(taskrsrc_id integer PRIMARY KEY, task_id integer NOT NULL, proj_id integer NOT NULL, rsrc_id integer,
                 wbs_id integer, cost_qty_link_flag char(1) NOT NULL, rollup_dates_flag char(1) NOT NULL, rate_type varchar(20) NOT NULL,
                 remain_qty numeric NOT NULL, target_qty numeric NOT NULL, remain_qty_per_hr numeric NOT NULL, target_qty_per_hr numeric NOT NULL,
                 target_lag_drtn_hr_cnt numeric NOT NULL, relag_drtn_hr_cnt numeric NOT NULL, act_ot_qty numeric NOT NULL, act_reg_qty numeric NOT NULL,
                 cost_per_qty numeric NOT NULL, target_cost numeric NOT NULL, act_reg_cost numeric NOT NULL, act_ot_cost numeric NOT NULL,
                 remain_cost numeric NOT NULL, ts_pend_act_end_flag char(1) NOT NULL, act_this_per_cost numeric NOT NULL,
                 act_this_per_qty numeric NOT NULL, rsrc_type varchar(20) NOT NULL, cost_per_qty_source_type varchar(20) NOT NULL,
                 target_start_date datetime, target_end_date datetime, guid varchar(22) NOT NULL, {stamps});"
))
.unwrap();
    path
}

#[test]
fn a_new_assignment_and_activity_get_the_values_compat_writes_from_the_project_task_and_resource() {
    let path = assignment_fixture("assignment");
    let changes = plan(vec![
        insert("TASK", &[("proj_id", "10"), ("wbs_id", "1"), ("task_code", "A2000"), ("task_name", "New")]),
        insert("TASKRSRC", &[("task_id", "50"), ("proj_id", "10"), ("rsrc_id", "7")]),
    ]);
    let reviewed = preview_gated(&writer(&path), &changes, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &changes, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    let db = Connection::open(&path).unwrap();
    let task: Vec<String> = db
.query_row(
            "SELECT clndr_id, task_type, duration_type, complete_pct_type, status_code, target_start_date, target_end_date, length(guid), create_user, update_user FROM TASK WHERE task_id=100",
            [],
            |r| (0..10).map(|i| r.get::<_, rusqlite::types::Value>(i).map(|v| match v {
                rusqlite::types::Value::Integer(n) => n.to_string(),
                rusqlite::types::Value::Text(t) => t,
                other => format!("{other:?}"),
            })).collect(),
)
.unwrap();
    // The project's own defaults, its planned start, and the stamps; never SAM's fixed values.
    assert_eq!(task, ["5", "TT_Rsrc", "DT_FixedDrtn", "CP_Units", "TK_NotStart", "2027-01-08 06:00", "2027-01-08 06:00", "22", "planner", "planner"]);
    let assignment: Vec<String> = db
.query_row(
            "SELECT cost_qty_link_flag, rollup_dates_flag, rate_type, target_qty_per_hr, remain_qty_per_hr, cost_per_qty, rsrc_type, cost_per_qty_source_type, target_start_date, target_end_date, act_reg_qty, ts_pend_act_end_flag FROM TASKRSRC WHERE taskrsrc_id=400",
            [],
            |r| (0..12).map(|i| r.get::<_, rusqlite::types::Value>(i).map(|v| match v {
                rusqlite::types::Value::Integer(n) => n.to_string(),
                rusqlite::types::Value::Real(f) => f.to_string(),
                rusqlite::types::Value::Text(t) => t,
                other => format!("{other:?}"),
            })).collect(),
)
.unwrap();
    // The price row in effect at the activity's planned start 2027-02-01 (4 per hour, 12.5), not the 2028 row (8, 99), the resource's type, the project's rate type.
    // The assignment's planned dates are nullable here but the standard behaviour writes them: the activity's.
    assert_eq!(assignment, ["Y", "N", "COST_PER_QTY2", "4", "4", "12.5", "RT_Equip", "ST_Rsrc", "2027-02-01 08:00", "2027-02-03 16:00", "0", "N"]);
    drop(db);
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_required_column_with_no_compat_value_is_refused_by_name_and_writes_nothing() {
    let path = assignment_fixture("refused");
    // Project 20 has no planned start, so an activity there has no source for its NOT NULL planned dates.
    let changes = plan(vec![insert("TASK", &[("proj_id", "20"), ("wbs_id", "2"), ("task_code", "B1"), ("task_name", "No dates")])]);
    let before = fs::read(&path).unwrap();
    let refused = preview_gated(&writer(&path), &changes, &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(refused.contains("target_start_date") && refused.contains("target_end_date") && refused.contains("Nothing was written"), "{refused}");
    assert!(commit_gated(&writer(&path), &changes, &CompatUserAuthority, &"0".repeat(64), &allowed()).is_err());
    assert_eq!(before, fs::read(&path).unwrap());
    fs::remove_file(&path).unwrap();
}

#[test]
fn an_assignment_never_takes_a_rate_that_starts_after_the_activity() {
    let path = assignment_fixture("futurerate");
    // The activity starts 2027-02-01; the 2028 rate row (8 per hour, 99) is in the future and must not be written.
    let changes = plan(vec![insert("TASKRSRC", &[("task_id", "50"), ("proj_id", "10"), ("rsrc_id", "7")])]);
    let reviewed = preview_gated(&writer(&path), &changes, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &changes, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    let (per_hr, price): (f64, f64) = Connection::open(&path)
.unwrap()
.query_row("SELECT target_qty_per_hr, cost_per_qty FROM TASKRSRC WHERE taskrsrc_id=400", [], |r| Ok((r.get(0)?, r.get(1)?)))
.unwrap();
    assert_eq!((per_hr, price), (4.0, 12.5));
    // With only a future rate and a rate-bearing resource, the in-effect row is absent: zero, never the future price.
    Connection::open(&path).unwrap().execute_batch("DELETE FROM RSRCRATE WHERE rsrc_rate_id IN (1, 2);").unwrap();
    let again = plan(vec![insert("TASKRSRC", &[("task_id", "50"), ("proj_id", "10"), ("rsrc_id", "7")])]);
    let reviewed = preview_gated(&writer(&path), &again, &CompatUserAuthority, &allowed()).unwrap();
    let stored = reviewed.rows.iter().find(|r| r.table == "TASKRSRC").and_then(|r| r.after.as_ref()).unwrap();
    assert_eq!(stored["cost_per_qty"].as_deref(), Some("0"));
    fs::remove_file(&path).unwrap();
}

/// The EPPM direct route lists TASK and TASKRSRC for status updates only; a new activity or assignment through it is still
/// the core write, not a refusal ("SAM does not add these rows").
struct DirectAuthority;
impl Authority for DirectAuthority {
    fn authorize(&self, tx: &mut dyn Tx, actor: &str, projects: &std::collections::BTreeSet<i64>) -> Result<String, String> {
        CompatUserAuthority.authorize(tx, actor, projects)
    }
    fn eppm_direct(&self) -> bool {
        true
    }
}

#[test]
fn a_new_activity_and_assignment_are_core_inserts_on_the_direct_route_too() {
    let path = assignment_fixture("direct-insert");
    let changes = plan(vec![
        insert("TASK", &[("proj_id", "10"), ("wbs_id", "1"), ("task_code", "A2001"), ("task_name", "New")]),
        insert("TASKRSRC", &[("task_id", "50"), ("proj_id", "10"), ("rsrc_id", "7")]),
    ]);
    let reviewed = preview_gated(&writer(&path), &changes, &DirectAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &changes, &DirectAuthority, &reviewed.sha256, &allowed()).unwrap();
    let db = Connection::open(&path).unwrap();
    let n: i64 = db.query_row("SELECT count(*) FROM TASK WHERE task_code='A2001'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
    drop(db);
    fs::remove_file(&path).unwrap();
}


/// The assignment fixture with the standard resource and role tables: NOT NULL columns and database defaults as ppmSchema 22.12
/// declares them (RSRC flags and types default in the database, clndr_id / rsrc_seq_num / codes do not), a default global
/// calendar beside a deleted one and a project calendar marked default, and a resource tree (7 with child 8).
fn resource_fixture(name: &str) -> PathBuf {
    let path = assignment_fixture(name);
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime";
    Connection::open(&path)
.unwrap()
.execute_batch(&format!(
            "DROP TABLE RSRC; DROP TABLE RSRCRATE; DROP TABLE CALENDAR;
             INSERT INTO NEXTKEY VALUES ('RSRC.rsrc_id', 500), ('RSRCRATE.rsrc_rate_id', 600), ('ROLES.role_id', 800),
                 ('ROLERATE.role_rate_id', 900), ('ROLELIMIT.rolelimit_id', 950);
             CREATE TABLE CALENDAR(clndr_id integer PRIMARY KEY, clndr_name varchar(60), default_flag char(1) NOT NULL DEFAULT 'N',
                 clndr_type varchar(16), delete_date datetime);
             INSERT INTO CALENDAR VALUES (5, 'Standard', 'N', 'CA_Base', NULL), (6, 'Company default', 'Y', 'CA_Base', NULL),
                 (4, 'Old default', 'Y', 'CA_Base', '2020-01-01 00:00'), (3, 'Project default', 'Y', 'CA_Project', NULL);
             CREATE TABLE RSRC(rsrc_id integer PRIMARY KEY, parent_rsrc_id integer, clndr_id integer NOT NULL, role_id integer,
                 rsrc_seq_num integer NOT NULL, rsrc_short_name varchar(255) NOT NULL, rsrc_name varchar(255) NOT NULL,
                 rsrc_type varchar(10) NOT NULL DEFAULT 'RT_Labor', timesheet_flag char(1) NOT NULL DEFAULT 'Y',
                 active_flag char(1) NOT NULL DEFAULT 'Y', auto_compute_act_flag char(1) NOT NULL DEFAULT 'N',
                 ot_flag char(1) NOT NULL DEFAULT 'N', def_cost_qty_link_flag char(1) NOT NULL DEFAULT 'N',
                 curr_id integer NOT NULL DEFAULT 1, def_qty_per_hr numeric, cost_qty_type varchar(24), guid varchar(22), {stamps});
             INSERT INTO RSRC (rsrc_id, parent_rsrc_id, clndr_id, rsrc_seq_num, rsrc_short_name, rsrc_name, rsrc_type) VALUES
                 (7, NULL, 5, 3, 'CRANE', 'Crane', 'RT_Equip'), (8, 7, 5, 9, 'CRANE2', 'Crane two', 'RT_Equip'),
                 (11, NULL, 5, 2, 'OLD', 'Old', 'RT_Labor');
             CREATE TABLE RSRCRATE(rsrc_rate_id integer PRIMARY KEY, rsrc_id integer NOT NULL, start_date datetime NOT NULL,
                 shift_period_id integer, max_qty_per_hr numeric, cost_per_qty numeric, cost_per_qty2 numeric, {stamps});
             INSERT INTO RSRCRATE (rsrc_rate_id, rsrc_id, start_date, max_qty_per_hr, cost_per_qty) VALUES
                 (1, 7, '2020-01-01 00:00', 2, 10), (2, 7, '2026-01-01 00:00', 4, 12.5);
             CREATE TABLE ROLES(role_id integer PRIMARY KEY, role_short_name varchar(40) NOT NULL, role_name varchar(100) NOT NULL,
                 seq_num integer NOT NULL, parent_role_id integer, def_cost_qty_link_flag char(1) NOT NULL,
                 cost_qty_type varchar(24) NOT NULL DEFAULT 'QT_Hour', {stamps});
             CREATE TABLE ROLERATE(role_rate_id integer PRIMARY KEY, role_id integer NOT NULL, start_date datetime NOT NULL,
                 max_qty_per_hr numeric DEFAULT 1, cost_per_qty numeric, {stamps});
             CREATE TABLE ROLELIMIT(rolelimit_id integer PRIMARY KEY, role_id integer NOT NULL, start_date datetime NOT NULL,
                 max_qty_per_hr numeric, {stamps});
             CREATE TABLE RSRCROLE(rsrc_id integer NOT NULL, role_id integer NOT NULL, skill_level integer, {stamps},
                 PRIMARY KEY (rsrc_id, role_id));
             ALTER TABLE TASK ADD COLUMN target_drtn_hr_cnt numeric;
             ALTER TABLE TASK ADD COLUMN remain_drtn_hr_cnt numeric;
             UPDATE TASK SET target_drtn_hr_cnt = 24, remain_drtn_hr_cnt = 16 WHERE task_id = 50;
             ALTER TABLE TASKRSRC ADD COLUMN restart_date datetime;
             ALTER TABLE TASKRSRC ADD COLUMN reend_date datetime;"
))
.unwrap();
    path
}

fn cells(path: &PathBuf, sql: &str, n: usize) -> Vec<String> {
    Connection::open(path)
.unwrap()
.query_row(sql, [], |r| {
            (0..n)
.map(|i| {
                    r.get::<_, rusqlite::types::Value>(i).map(|v| match v {
                        rusqlite::types::Value::Integer(n) => n.to_string(),
                        rusqlite::types::Value::Real(f) => f.to_string(),
                        rusqlite::types::Value::Text(t) => t,
                        other => format!("{other:?}"),
                    })
                })
.collect()
        })
.unwrap()
}

#[test]
fn a_new_resource_takes_compat_values_and_is_assigned_in_the_same_plan() {
    let path = resource_fixture("resource");
    let changes = plan(vec![
        insert("RSRC", &[("rsrc_short_name", "SAMRES1"), ("rsrc_name", "Written by SAM")]),
        insert("TASKRSRC", &[("task_id", "50"), ("proj_id", "10"), ("rsrc_id", "@new:0")]),
        insert("TASKRSRC", &[("task_id", "50"), ("proj_id", "10"), ("rsrc_id", "7")]),
    ]);
    let reviewed = preview_gated(&writer(&path), &changes, &CompatUserAuthority, &allowed()).unwrap();
    let tables: Vec<_> = reviewed.rows.iter().map(|r| (r.table.as_str(), r.operation)).collect();
    assert_eq!(tables, [
        ("NEXTKEY", Operation::Update), ("NEXTKEY", Operation::Update), ("RSRC", Operation::Insert), ("TASKRSRC", Operation::Insert),
        ("TASKRSRC", Operation::Insert),
    ]);
    let resource = reviewed.rows.iter().find(|r| r.table == "RSRC").and_then(|r| r.after.as_ref()).unwrap();
    let value = |name: &str| resource.get(name).cloned().flatten().unwrap_or_default();
    assert_eq!(value("rsrc_id"), "500");
    // The default global calendar (not the deleted one or the project calendar), last at the top level (3 + 1), and the
    // values real resources carry, including Calculate costs from units on although the database default is N.
    assert_eq!(
        ["clndr_id", "rsrc_seq_num", "rsrc_type", "def_cost_qty_link_flag", "def_qty_per_hr", "cost_qty_type", "active_flag", "auto_compute_act_flag", "ot_flag"].map(value),
        ["6", "4", "RT_Labor", "Y", "1", "QT_Hour", "Y", "N", "N"]
);
    assert_eq!(value("guid").len(), 22, "a nullable guid is still written, as the standard behaviour does");
    commit_gated(&writer(&path), &changes, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    // timesheet_flag and curr_id were left to the database defaults.
    assert_eq!(
        cells(&path, "SELECT rsrc_short_name, clndr_id, rsrc_seq_num, def_cost_qty_link_flag, timesheet_flag, curr_id, create_user FROM RSRC WHERE rsrc_id=500", 7),
        ["SAMRES1", "6", "4", "Y", "Y", "1", "planner"]
);
    // The assignment takes the new resource's type and Default Units/Time (1/h over the activity's 24 h and 16 h); it has no
    // price row, so the price and the costs are 0.
    assert_eq!(
        cells(&path, "SELECT rsrc_id, rsrc_type, target_qty_per_hr, remain_qty_per_hr, cost_per_qty, cost_per_qty_source_type, length(guid), target_qty, remain_qty, target_cost FROM TASKRSRC WHERE taskrsrc_id=400", 10),
        ["500", "RT_Labor", "1", "1", "0", "ST_Rsrc", "22", "24", "16", "0"]
);
    // An existing resource with no Default Units/Time: its price row in effect, 4/h at 12.5, over 24 h and 16 h; the
    // remaining dates are the activity's (it has no remaining dates of its own here, so its planned ones).
    assert_eq!(
        cells(&path, "SELECT target_qty_per_hr, cost_per_qty, target_qty, remain_qty, target_cost, remain_cost, cost_qty_link_flag, restart_date, reend_date FROM TASKRSRC WHERE taskrsrc_id=401", 9),
        ["4", "12.5", "96", "64", "1200", "800", "Y", "2027-02-01 08:00", "2027-02-03 16:00"]
);
    assert_eq!(cells(&path, "SELECT key_seq_num FROM NEXTKEY WHERE key_name='RSRC.rsrc_id'", 1), ["501"]);
    fs::remove_file(&path).unwrap();
}

#[test]
fn the_resources_and_roles_windows_rows_take_compat_values_and_new_keys() {
    let path = resource_fixture("roles");
    let changes = plan(vec![
        insert("ROLES", &[("role_short_name", "ENG"), ("role_name", "Engineer")]),
        insert("ROLERATE", &[("role_id", "@new:0"), ("cost_per_qty", "100")]),
        insert("ROLELIMIT", &[("role_id", "@new:0"), ("max_qty_per_hr", "2")]),
        insert("RSRC", &[("rsrc_short_name", "CRANE3"), ("rsrc_name", "Crane three"), ("parent_rsrc_id", "7"), ("role_id", "@new:0")]),
        insert("RSRCRATE", &[("rsrc_id", "@new:3"), ("cost_per_qty", "55")]),
        Change {
            table: "RSRCROLE".into(),
            operation: Operation::Insert,
            key: row(&[("rsrc_id", "@new:3"), ("role_id", "@new:0")]),
            values: Row::new(),
            base: None,
        },
    ]);
    let reviewed = preview_gated(&writer(&path), &changes, &CompatUserAuthority, &allowed()).unwrap();
    let order: Vec<_> = reviewed.rows.iter().filter(|r| r.role == Role::Authored).map(|r| r.table.as_str()).collect();
    assert_eq!(order, ["ROLES", "ROLERATE", "ROLELIMIT", "RSRC", "RSRCRATE", "RSRCROLE"], "parents before their rows");
    commit_gated(&writer(&path), &changes, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    assert_eq!(cells(&path, "SELECT role_short_name, seq_num, def_cost_qty_link_flag, cost_qty_type FROM ROLES WHERE role_id=800", 4), ["ENG", "1", "Y", "QT_Hour"]);
    // A price or limit row takes effect at the write, to the minute.
    assert_eq!(cells(&path, "SELECT role_id, start_date, max_qty_per_hr, cost_per_qty FROM ROLERATE WHERE role_rate_id=900", 4), ["800", "2026-11-21 10:00:00", "1", "100"]);
    assert_eq!(cells(&path, "SELECT role_id, start_date, max_qty_per_hr FROM ROLELIMIT WHERE rolelimit_id=950", 3), ["800", "2026-11-21 10:00:00", "2"]);
    // A child resource goes last under its parent (child 8 holds 9).
    assert_eq!(cells(&path, "SELECT parent_rsrc_id, rsrc_seq_num, role_id FROM RSRC WHERE rsrc_id=500", 3), ["7", "10", "800"]);
    assert_eq!(cells(&path, "SELECT rsrc_id, start_date, max_qty_per_hr, cost_per_qty FROM RSRCRATE WHERE rsrc_rate_id=600", 4), ["500", "2026-11-21 10:00:00", "1", "55"]);
    // A resource role takes the standard default proficiency 3 (Skilled), keyed by the new resource and role.
    assert_eq!(cells(&path, "SELECT rsrc_id, role_id, skill_level FROM RSRCROLE", 3), ["500", "800", "3"]);
    fs::remove_file(&path).unwrap();
}

#[test]
fn resource_and_role_rows_are_checked_before_anything_is_written() {
    let path = resource_fixture("resource-checks");
    let before = fs::read(&path).unwrap();
    let refused = |changes: Vec<Change>| preview_gated(&writer(&path), &plan(changes), &CompatUserAuthority, &allowed()).unwrap_err();
    let resource = |code: &str, name: &str, kind: &str| insert("RSRC", &[("rsrc_short_name", code), ("rsrc_name", name), ("rsrc_type", kind)]);
    assert!(refused(vec![resource("CRANE", "Again", "RT_Equip")]).contains("already a resource with this ID"));
    assert!(refused(vec![resource("NEW", "New", "Labor")]).contains("takes one of"));
    assert!(refused(vec![resource("NEW", "  ", "RT_Labor")]).contains("cannot be blank"));
    // The code is NOT NULL here, so the default fill names it first.
    assert!(refused(vec![insert("RSRC", &[("rsrc_name", "No code")])]).contains("rsrc_short_name"));
    assert!(refused(vec![insert("RSRCRATE", &[("rsrc_id", "99")])]).contains("names no RSRC row"));
    assert!(refused(vec![insert("RSRCRATE", &[("rsrc_id", "7"), ("start_date", "2026-01-01 00:00")])]).contains("already a price row"));
    let skill = Change {
        table: "RSRCROLE".into(),
        operation: Operation::Insert,
        key: row(&[("rsrc_id", "7"), ("role_id", "1")]),
        values: row(&[("skill_level", "7")]),
        base: None,
    };
    assert!(refused(vec![skill]).contains("proficiency"));
    assert!(refused(vec![insert("RSRCROLE", &[("rsrc_id", "7"), ("role_id", "1")])]).contains("give the complete key"));
    assert_eq!(fs::read(&path).unwrap(), before);
    // Resources are core rows: off unless the setting is on and the database is marked.
    let off = preview(&writer(&path), &plan(vec![resource("NEW", "New", "RT_Labor")]), &CompatUserAuthority).unwrap_err();
    assert!(off.contains("is off") && off.contains("RSRC"), "{off}");
    // No default global calendar: the calendar is refused by name, never guessed.
    Connection::open(&path).unwrap().execute("UPDATE CALENDAR SET default_flag='N'", []).unwrap();
    let unmarked = fs::read(&path).unwrap();
    assert!(refused(vec![resource("NEW", "New", "RT_Labor")]).contains("clndr_id"));
    assert_eq!(fs::read(&path).unwrap(), unmarked);
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_date_reviewed_to_the_minute_matches_its_read_back_with_seconds() {
    let stored = |value: &str| -> Row { row(&[("start_date", value), ("cost", "1.00")]) };
    let reviewed = Some("2026-11-25 06:30".to_owned());
    assert!(stored_as_reviewed(&stored("2026-11-25 06:30:00"), "start_date", &reviewed));
    assert!(stored_as_reviewed(&stored("2026-11-25 06:30:00.000"), "start_date", &reviewed));
    assert!(!stored_as_reviewed(&stored("2026-11-25 06:31:00"), "start_date", &reviewed));
    assert!(!stored_as_reviewed(&stored("2026-11-25 06:30:15"), "start_date", &reviewed));
    assert!(stored_as_reviewed(&stored("2026-11-25 06:30"), "cost", &Some("1".to_owned())));
    assert_eq!(whole_date("2026-11-25 06:30"), Some("2026-11-25 06:30:00".to_owned()));
    assert_eq!(whole_date("1.00"), None);
}


/// The core fixture with the standard WBS and activity columns that release writes on a new row (nullable here, so only `COMPAT_WRITES` fills
/// them): a root WBS element 1 (proj_node_flag Y) with children 3 (seq 1) and 4 (seq 2).
fn new_row_fixture(name: &str) -> PathBuf {
    let path = core_fixture(name);
    Connection::open(&path)
.unwrap()
.execute_batch(
            "ALTER TABLE PROJWBS ADD COLUMN proj_node_flag char(1);
             ALTER TABLE PROJWBS ADD COLUMN seq_num integer;
             ALTER TABLE PROJWBS ADD COLUMN est_wt numeric;
             ALTER TABLE PROJWBS ADD COLUMN sum_data_flag char(1);
             ALTER TABLE PROJWBS ADD COLUMN status_code varchar(20);
             ALTER TABLE PROJWBS ADD COLUMN ev_user_pct numeric;
             ALTER TABLE PROJWBS ADD COLUMN ev_etc_user_value numeric;
             ALTER TABLE PROJWBS ADD COLUMN ev_compute_type varchar(20);
             ALTER TABLE PROJWBS ADD COLUMN ev_etc_compute_type varchar(20);
             UPDATE PROJWBS SET proj_node_flag = 'Y', seq_num = 0 WHERE wbs_id = 1;
             INSERT INTO PROJWBS (wbs_id, proj_id, parent_wbs_id, wbs_short_name, wbs_name, proj_node_flag, seq_num)
                 VALUES (3, 10, 1, 'A', 'A', 'N', 1), (4, 10, 1, 'B', 'B', 'N', 2);
             ALTER TABLE TASK ADD COLUMN priority_type varchar(20);
             ALTER TABLE TASK ADD COLUMN est_wt numeric;
             ALTER TABLE TASK ADD COLUMN duration_type varchar(20);",
)
.unwrap();
    path
}

#[test]
fn a_new_wbs_element_and_activity_take_the_values_compat_writes() {
    let path = new_row_fixture("new-rows");
    let changes = plan(vec![
        insert("PROJWBS", &[("proj_id", "10"), ("wbs_short_name", "C")]),
        insert("PROJWBS", &[("proj_id", "10"), ("parent_wbs_id", "@new:0"), ("wbs_short_name", "C.1"), ("wbs_name", "Child")]),
        insert("TASK", &[("proj_id", "10"), ("task_code", "A3000")]),
        insert("TASK", &[("proj_id", "10"), ("task_code", "A3010"), ("task_name", "Finish"), ("task_type", "TT_FinMile")]),
    ]);
    let reviewed = preview_gated(&writer(&path), &changes, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &changes, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    // Under the root (no parent given), after its children (highest seq 2 + 1), with the standard name and earned value defaults
    // (od-b-wbsadd-r2 after\compat-export-op.xer; capops7 row 95).
    let sql = "SELECT parent_wbs_id, seq_num, wbs_name, est_wt, proj_node_flag, sum_data_flag, status_code, ev_user_pct, ev_etc_user_value, ev_compute_type, ev_etc_compute_type FROM PROJWBS WHERE wbs_id = ";
    assert_eq!(cells(&path, &format!("{sql}200"), 11), ["1", "3", "(New WBS)", "1", "N", "N", "WS_Open", "0", "0", "EC_Cmp_pct", "EE_Rem_hr"]);
    // A first child: seq 1.
    assert_eq!(cells(&path, &format!("{sql}201"), 3), ["200", "1", "Child"]);
    // A new activity with no WBS element or name: the project's root, "New Activity", the default type, PT_Normal, weight 1
    // (the 25.12 release Edit > Add, probe case rsa-addact2).
    assert_eq!(
        cells(&path, "SELECT wbs_id, task_name, task_type, priority_type, est_wt, duration_type FROM TASK WHERE task_id = 100", 6),
        ["1", "New Activity", "TT_Task", "PT_Normal", "1", "DT_FixedDUR2"]
);
    // A new milestone is DT_FixedDrtn whatever the project's default (the 25.12 release, probe cases rsi-start-ms / rsi-fin-ms).
    assert_eq!(cells(&path, "SELECT task_type, duration_type FROM TASK WHERE task_id = 101", 2), ["TT_FinMile", "DT_FixedDrtn"]);
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_project_share_row_without_a_live_session_is_a_leftover_and_one_with_a_session_refuses() {
    let path = fixture("projshar-session");
    let connection = Connection::open(&path).unwrap();
    connection
.execute_batch(
            "CREATE TABLE USESSION(session_id integer PRIMARY KEY, user_id integer, host_name varchar(60), delete_date datetime, delete_session_id integer);
             INSERT INTO PROJSHAR(proj_id, session_id) VALUES (10, 77);",
)
.unwrap();
    drop(connection);
    let write = plan(vec![insert("RPT", &[("rpt_name", "New"), ("proj_id", "10")])]);
    // No USESSION row 77: removed the session, so the share row is a leftover and does not block.
    preview(&writer(&path), &write, &CompatUserAuthority).unwrap();
    Connection::open(&path).unwrap().execute("INSERT INTO USESSION(session_id, user_id, host_name) VALUES (77, 5, 'HOST1')", []).unwrap();
    let refused = preview(&writer(&path), &write, &CompatUserAuthority).unwrap_err();
    assert!(refused.contains("session 77") && refused.contains("HOST1"), "{refused}");
    fs::remove_file(&path).unwrap();
}

#[test]
fn deleting_a_wbs_element_or_activity_with_live_dependents_is_refused_until_the_plan_deletes_them_too() {
    let path = core_fixture("dependents");
    let delete = |table: &str, id: &str, key_column: &str| {
        let key = row(&[(key_column, id)]);
        let base = read_row(&writer(&path), table, &key).unwrap();
        Change { table: table.into(), operation: Operation::Delete, key, values: Row::new(), base: Some(base) }
    };
    // WBS element 1 still holds activity 50.
    let refused = preview_gated(&writer(&path), &plan(vec![delete("PROJWBS", "1", "wbs_id")]), &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(refused.contains("still has 1 live TASK row"), "{refused}");
    // The same plan deleting the activity too is accepted.
    let both = plan(vec![delete("TASK", "50", "task_id"), delete("PROJWBS", "1", "wbs_id")]);
    preview_gated(&writer(&path), &both, &CompatUserAuthority, &allowed()).unwrap();
    fs::remove_file(&path).unwrap();
}

// r11 dbdocs: issues, risks, documents, thresholds and funding. Contract tests, written at the end of the build and not run
// until the final testing phase.
fn docs_fixture(name: &str) -> PathBuf {
    let path = core_fixture(name);
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime, delete_session_id integer";
    Connection::open(&path)
.unwrap()
.execute_batch(&format!(
            "UPDATE PROJWBS SET obs_id = 540; ALTER TABLE PROJWBS ADD COLUMN proj_node_flag char(1); UPDATE PROJWBS SET proj_node_flag = 'Y';
             INSERT INTO NEXTKEY VALUES ('projissu_issue_id', 1500), ('document_doc_id', 20000), ('taskdoc_taskdoc_id', 22000),
                 ('projfund_proj_fund_id', 700), ('fundsrc_fund_id', 180), ('projrisk_risk_id', 3000), ('doccatg_doc_catg_id', 350),
                 ('docstat_doc_status_id', 229), ('projthrs_thresh_id', 900), ('wbsmemo_wbs_memo_id', 3300);
             CREATE TABLE MEMOTYPE(memo_type_id integer PRIMARY KEY, memo_type varchar(40), proj_flag char(1), wbs_flag char(1), task_flag char(1));
             INSERT INTO MEMOTYPE VALUES (1, 'Scope', 'Y', 'Y', 'Y'), (2, 'Activity only', 'N', 'N', 'Y');
             CREATE TABLE WBSMEMO(wbs_memo_id integer PRIMARY KEY, proj_id integer, memo_type_id integer, wbs_id integer, wbs_memo blob, {stamps});
             CREATE TABLE PROJISSU(issue_id integer PRIMARY KEY, proj_id integer, wbs_id integer, task_id integer, rsrc_id integer, obs_id integer,
                 thresh_id integer, thresh_parm_id integer, add_by_name varchar(255), issue_name varchar(100), add_date datetime,
                 priority_type varchar(12), status_code varchar(12), issue_notes blob, {stamps});
             CREATE TABLE ISSUHIST(issue_id integer PRIMARY KEY, proj_id integer, issue_history blob, {stamps});
             CREATE TABLE DOCCATG(doc_catg_id integer PRIMARY KEY, seq_num integer, doc_catg_name varchar(100), {stamps});
             INSERT INTO DOCCATG (doc_catg_id, seq_num, doc_catg_name) VALUES (1, 0, 'Drawings'), (2, 100, 'Reports');
             CREATE TABLE DOCSTAT(doc_status_id integer PRIMARY KEY, seq_num integer, doc_status_code varchar(36), {stamps});
             CREATE TABLE DOCUMENT(doc_id integer PRIMARY KEY, doc_seq_num integer, deliv_flag char(1), doc_name varchar(120), parent_doc_id integer,
                 proj_id integer, doc_status_id integer, doc_catg_id integer, doc_date datetime, version_name varchar(20) NOT NULL DEFAULT '1',
                 guid varchar(22), doc_mgmt_type varchar(10), {stamps});
             INSERT INTO DOCUMENT (doc_id, doc_seq_num, doc_name, proj_id, doc_catg_id) VALUES (900, 0, 'Existing', 10, 1), (901, 100, 'Second', 10, 2);
             CREATE TABLE TASKDOC(taskdoc_id integer PRIMARY KEY, doc_id integer, proj_id integer, wbs_id integer, wp_flag char(1), task_id integer, {stamps});
             CREATE TABLE FUNDSRC(fund_id integer PRIMARY KEY, parent_fund_id integer, seq_num integer, fund_name varchar(100), fund_descr blob, {stamps});
             CREATE TABLE PROJFUND(proj_fund_id integer PRIMARY KEY, fund_id integer, proj_id integer, fund_cost numeric, fund_wt numeric, {stamps});
             CREATE TABLE PROJRISK(risk_id integer PRIMARY KEY, risk_code varchar(40), proj_id integer, status_code varchar(12), risk_name varchar(200),
                 risk_to_type varchar(12), risk_type_id integer, rsrc_id integer, {stamps});
             INSERT INTO PROJRISK (risk_id, risk_code, proj_id, risk_name) VALUES (3001, 'R001', 10, 'Existing risk');
             CREATE TABLE TASKRISK(task_id integer, risk_id integer, proj_id integer, {stamps}, PRIMARY KEY (task_id, risk_id));
             CREATE TABLE THRSPARM(thresh_parm_id integer PRIMARY KEY, seq_num integer, wbs_flag char(1), task_flag char(1), thresh_parm_type varchar(12),
                 thresh_parm_name varchar(100), thresh_field_name varchar(100), thresh_short_name varchar(12), {stamps});
             INSERT INTO THRSPARM (thresh_parm_id, thresh_parm_type, thresh_parm_name, thresh_field_name, wbs_flag, task_flag)
                 VALUES (1, 'TH_Money', 'CV', 'CV', 'Y', 'Y'), (18, 'TH_Drtn', 'Free Float', 'free_float_hr_cnt', 'N', 'Y');
             CREATE TABLE PROJTHRS(thresh_id integer PRIMARY KEY, proj_id integer, obs_id integer, thresh_parm_id integer, status_code varchar(12),
                 priority_type varchar(12), thresh_type varchar(12), wbs_id integer, lo_parm_value numeric, hi_parm_value numeric, {stamps});"
))
.unwrap();
    path
}

#[test]
fn a_new_issue_document_funding_and_risk_take_the_values_compat_writes() {
    let path = docs_fixture("docs-new");
    let changes = plan(vec![
        insert("PROJISSU", &[("proj_id", "10"), ("wbs_id", "1"), ("issue_name", "Late steel")]),
        insert("DOCUMENT", &[("proj_id", "10"), ("doc_name", "Spec"), ("doc_catg_id", "1")]),
        insert("TASKDOC", &[("doc_id", "@new:1"), ("proj_id", "10"), ("task_id", "50")]),
        insert("FUNDSRC", &[("fund_name", "Bank loan")]),
        insert("PROJFUND", &[("fund_id", "@new:3"), ("proj_id", "10")]),
        insert("PROJRISK", &[("proj_id", "10"), ("risk_code", "R002"), ("risk_name", "Weather")]),
        insert("DOCSTAT", &[("doc_status_code", "Issued")]),
    ]);
    let reviewed = preview_gated(&writer(&path), &changes, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &changes, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    assert_eq!(
        cells(&path, "SELECT issue_id, priority_type, status_code, add_by_name, add_date FROM PROJISSU", 5),
        ["1500", "PT_Normal", "IS_Open", "planner", "2026-11-21 10:00:00"]
);
    // A third document of the project: after the last (100) by 100; numbers 0, 100, 200.
    assert_eq!(
        cells(&path, "SELECT doc_id, doc_seq_num, deliv_flag, doc_mgmt_type, doc_date, version_name FROM DOCUMENT WHERE doc_id = 20000", 6),
        ["20000", "200", "N", "DM_Local", "2026-11-21 00:00:00", "1"]
);
    // The assignment takes the activity's WBS element and the standard work-product flag N.
    assert_eq!(cells(&path, "SELECT doc_id, wbs_id, wp_flag FROM TASKDOC", 3), ["20000", "1", "N"]);
    assert_eq!(cells(&path, "SELECT fund_id, seq_num FROM FUNDSRC", 2), ["180", "1"]);
    assert_eq!(cells(&path, "SELECT fund_id, fund_cost, fund_wt FROM PROJFUND", 3), ["180", "0", "0"]);
    assert_eq!(cells(&path, "SELECT risk_id, status_code, risk_to_type FROM PROJRISK WHERE risk_code = 'R002'", 3), ["3000", "RS_Open", "RT_Threat"]);
    assert_eq!(cells(&path, "SELECT doc_status_id, seq_num FROM DOCSTAT", 2), ["229", "1"]);
    fs::remove_file(&path).unwrap();
}

#[test]
fn issue_document_threshold_funding_and_risk_rows_are_checked_before_anything_is_written() {
    let path = docs_fixture("docs-checks");
    let before = fs::read(&path).unwrap();
    let refused = |changes: Vec<Change>| preview_gated(&writer(&path), &plan(changes), &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(refused(vec![insert("PROJISSU", &[("proj_id", "10"), ("wbs_id", "2"), ("issue_name", "X")])]).contains("belongs to project 20"));
    assert!(refused(vec![insert("PROJISSU", &[("proj_id", "10"), ("wbs_id", "1"), ("issue_name", "X"), ("status_code", "Open")])]).contains("takes one of"));
    assert!(refused(vec![insert("PROJISSU", &[("proj_id", "10"), ("wbs_id", "1")])]).contains("gives issue_name"));
    assert!(refused(vec![insert("DOCUMENT", &[("proj_id", "10"), ("doc_name", "X"), ("doc_catg_id", "9")])]).contains("names no DOCCATG row"));
    assert!(refused(vec![insert("TASKDOC", &[("doc_id", "900"), ("proj_id", "10")])]).contains("names a WBS element or an activity"));
    assert!(refused(vec![insert("PROJRISK", &[("proj_id", "10"), ("risk_code", "R001"), ("risk_name", "Again")])]).contains("already a risk with this ID"));
    // Free Float is an activity parameter: not a WBS one.
    assert!(refused(vec![insert("PROJTHRS", &[("proj_id", "10"), ("wbs_id", "1"), ("thresh_parm_id", "18"), ("thresh_type", "TM_WBS")])])
.contains("not defined for WBS elements"));
    let fund = |id: &str| insert("PROJFUND", &[("fund_id", id), ("proj_id", "10")]);
    assert!(refused(vec![fund("5")]).contains("names no FUNDSRC row"));
    // An activity-only topic is not offered on the project's root WBS element.
    let note = |wbs: &str, topic: &str| insert("WBSMEMO", &[("wbs_id", wbs), ("proj_id", "10"), ("memo_type_id", topic), ("wbs_memo", "<p>x</p>")]);
    { let said = refused(vec![note("1", "2")]); assert!(said.contains("not a notebook topic for projects"), "{said}"); }
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::remove_file(&path).unwrap();
}

#[test]
fn the_project_notebook_is_a_wbs_note_on_the_root_element_and_a_delete_goes_with_its_dependents() {
    let path = docs_fixture("docs-delete");
    // The project notebook (the standard behaviour has no PROJMEMO table): WBSMEMO on the root WBS element, with a project topic.
    let notebook = plan(vec![insert("WBSMEMO", &[("wbs_id", "1"), ("proj_id", "10"), ("memo_type_id", "1"), ("wbs_memo", "<p>Scope</p>")])]);
    let reviewed = preview_gated(&writer(&path), &notebook, &CompatUserAuthority, &allowed()).unwrap();
    assert!(reviewed.rows.iter().any(|r| r.table == "WBSMEMO" && r.operation == Operation::Insert));
    // A document with an assignment cannot be deleted alone; deleting both is one reviewed plan and a logical delete.
    Connection::open(&path)
.unwrap()
.execute_batch("INSERT INTO TASKDOC (taskdoc_id, doc_id, proj_id, wbs_id, task_id) VALUES (22001, 900, 10, 1, 50);")
.unwrap();
    let delete = |table: &str, column: &str, id: &str| {
        let key = row(&[(column, id)]);
        let base = read_row(&writer(&path), table, &key).unwrap();
        Change { table: table.into(), operation: Operation::Delete, key, values: Row::new(), base: Some(base) }
    };
    let alone = preview_gated(&writer(&path), &plan(vec![delete("DOCUMENT", "doc_id", "900")]), &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(alone.contains("still has 1 live TASKDOC row"), "{alone}");
    let both = plan(vec![delete("TASKDOC", "taskdoc_id", "22001"), delete("DOCUMENT", "doc_id", "900")]);
    let reviewed = preview_gated(&writer(&path), &both, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &both, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    assert_eq!(cells(&path, "SELECT delete_session_id FROM DOCUMENT WHERE doc_id = 900", 1), [SAM_DELETE_SESSION_ID]);
    assert_eq!(cells(&path, "SELECT delete_session_id FROM TASKDOC WHERE taskdoc_id = 22001", 1), [SAM_DELETE_SESSION_ID]);
    // A risk with an activity link is held back the same way.
    Connection::open(&path).unwrap().execute_batch("INSERT INTO TASKRISK (task_id, risk_id, proj_id) VALUES (50, 3001, 10);").unwrap();
    let risk = preview_gated(&writer(&path), &plan(vec![delete("PROJRISK", "risk_id", "3001")]), &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(risk.contains("still has 1 live TASKRISK row"), "{risk}");
    fs::remove_file(&path).unwrap();
}

// ---- r11 dbcal: calendars, user-defined fields and the project, resource and role code dictionaries -------------------------
// Written to be run at the end of the whole build.

/// CalendarData text of calendars the standard behaviour wrote in its own 22.12 and 25.12 databases.
const COMPAT_FOUR_TEN_WEEK: &str = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|07:00|f|17:00)())))(0||3()((0||0(s|07:00|f|17:00)())))(0||4()((0||0(s|07:00|f|17:00)())))(0||5()((0||0(s|07:00|f|17:00)())))(0||6()())(0||7()())))(0||VIEW(ShowTotal|Y)())(0||Exceptions()())))";
const COMPAT_EXCEPTIONS: &str = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(f|16:00|s|08:00)())))(0||3()((0||0(f|16:00|s|08:00)())))(0||4()((0||0(f|16:00|s|08:00)())))(0||5()((0||0(f|16:00|s|08:00)())))(0||6()((0||0(f|16:00|s|08:00)())))(0||7()())))(0||Exceptions()((0||0(d|41519)())(0||1(d|36992)((0||0(f|17:00|s|08:00)())))))))";

#[test]
fn calendar_data_encodes_back_to_the_text_compat_wrote() {
    let data = dictionaries::CalendarData::parse(COMPAT_FOUR_TEN_WEEK).unwrap();
    assert_eq!(data.encode(), COMPAT_FOUR_TEN_WEEK);
    data.check().unwrap();
    // The older property order and an Exceptions-before-VIEW layout read, and the written text reads back to the same data.
    let data = dictionaries::CalendarData::parse(COMPAT_EXCEPTIONS).unwrap();
    assert_eq!(data.exceptions, [(41519, vec![]), (36992, vec![["08:00".to_owned(), "17:00".to_owned()]])]);
    assert_eq!(dictionaries::CalendarData::parse(&data.encode()).unwrap(), data);
    // new-calendar text is Monday to Friday 08:00-16:00.
    let standard = dictionaries::CalendarData::standard();
    assert_eq!(standard.week[1], [["08:00", "16:00"]]);
    assert_eq!(dictionaries::CalendarData::parse(&standard.encode()).unwrap(), standard);
}

#[test]
fn calendar_data_refuses_what_compat_cannot_read_or_would_misread() {
    let mut data = dictionaries::CalendarData::standard();
    data.week[1] = vec![["08:00".into(), "24:00".into()]];
    assert!(data.check().unwrap_err().contains("24:00"));
    data.week[1] = vec![["08:00".into(), "12:00".into()], ["11:00".into(), "16:00".into()]];
    assert!(data.check().is_err());
    data.week[1] = vec![["00:00".into(), "00:00".into()]];
    data.check().unwrap();
    data.exceptions = vec![(41519, vec![]), (41519, vec![])];
    assert!(data.check().unwrap_err().contains("repeats"));
    assert!(dictionaries::CalendarData::parse("(0||CalendarData()((0||DaysOfWeek()())))").is_err());
}

fn dictionary_fixture(name: &str) -> PathBuf {
    let path = core_fixture(name);
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime, delete_session_id integer";
    let db = Connection::open(&path).unwrap();
    db.execute_batch(&format!(
        "DROP TABLE CALENDAR;
         CREATE TABLE CALENDAR(clndr_id integer PRIMARY KEY, default_flag char(1), clndr_name varchar(255), proj_id integer, base_clndr_id integer,
             last_chng_date datetime, clndr_type varchar(16), day_hr_cnt real, week_hr_cnt real, month_hr_cnt real, year_hr_cnt real,
             rsrc_private char(1), clndr_data blob, {stamps});
         INSERT INTO CALENDAR (clndr_id, default_flag, clndr_name, clndr_type, clndr_data) VALUES (5, 'Y', 'Standard', 'CA_Base', CAST('{COMPAT_FOUR_TEN_WEEK}' AS BLOB));
         INSERT INTO NEXTKEY VALUES ('calendar_clndr_id', 6000), ('udftype_udf_type_id', 800), ('pcattype_proj_catg_type_id', 20), ('pcatval_proj_catg_id', 70);
         CREATE TABLE UDFTYPE(udf_type_id integer PRIMARY KEY, table_name varchar(30), udf_type_name varchar(32), udf_type_label varchar(40),
             logical_data_type varchar(20), super_flag char(1), indicator_expression varchar(4000), summary_indicator_expression varchar(4000),
             formula varchar(4000), {stamps});
         CREATE TABLE UDFVALUE(udf_type_id integer, fk_id integer, proj_id integer, udf_date datetime, udf_number real, udf_text varchar(255),
             udf_code_id integer, {stamps}, PRIMARY KEY(udf_type_id, fk_id));
         CREATE TABLE PCATTYPE(proj_catg_type_id integer PRIMARY KEY, seq_num integer, proj_catg_short_len integer, proj_catg_type varchar(60),
             super_flag char(1), {stamps});
         CREATE TABLE PCATVAL(proj_catg_id integer PRIMARY KEY, proj_catg_type_id integer, seq_num integer, proj_catg_short_name varchar(60),
             parent_proj_catg_id integer, proj_catg_name varchar(100) NOT NULL, {stamps});
         CREATE TABLE PROJPCAT(proj_id integer, proj_catg_type_id integer, proj_catg_id integer, {stamps}, PRIMARY KEY(proj_id, proj_catg_type_id));
         ALTER TABLE PROJECT ADD COLUMN clndr_id integer;
         UPDATE PROJECT SET clndr_id = 5 WHERE proj_id = 10;"
))
.unwrap();
    drop(db);
    path
}

#[test]
fn a_new_calendar_takes_compat_values_and_its_data_reads_back_as_the_reviewed_text() {
    let path = dictionary_fixture("dictcal");
    let write = plan(vec![insert("CALENDAR", &[("clndr_name", "Night shift")])]);
    let reviewed = preview_gated(&writer(&path), &write, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &write, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    let stored = cells(&path, "SELECT clndr_id, clndr_type, default_flag, rsrc_private, day_hr_cnt, week_hr_cnt FROM CALENDAR WHERE clndr_name='Night shift'", 6);
    assert_eq!(stored, ["6000", "CA_Base", "N", "N", "8", "40"]);
    let data: Vec<u8> = Connection::open(&path).unwrap().query_row("SELECT clndr_data FROM CALENDAR WHERE clndr_id=6000", [], |r| r.get(0)).unwrap();
    assert_eq!(String::from_utf8(data).unwrap(), dictionaries::CalendarData::standard().encode());
    fs::remove_file(&path).unwrap();
}

#[test]
fn calendar_rows_are_checked_before_anything_is_written() {
    let path = dictionary_fixture("dictcalbad");
    let refused = |changes: Vec<Change>| preview_gated(&writer(&path), &plan(changes), &CompatUserAuthority, &allowed()).unwrap_err();
    // A project calendar needs its project, a global one has none, a base is a global calendar.
    assert!(refused(vec![insert("CALENDAR", &[("clndr_name", "P"), ("clndr_type", "CA_Project")])]).contains("names its project"));
    assert!(refused(vec![insert("CALENDAR", &[("clndr_name", "G"), ("clndr_type", "CA_Base"), ("proj_id", "10")])]).contains("belongs to no project"));
    assert!(refused(vec![insert("CALENDAR", &[("clndr_name", "B"), ("base_clndr_id", "999")])]).contains("names no CALENDAR row"));
    // Hours, data and names.
    assert!(refused(vec![insert("CALENDAR", &[("clndr_name", "H"), ("day_hr_cnt", "25")])]).contains("up to 24"));
    assert!(refused(vec![insert("CALENDAR", &[("clndr_name", "D"), ("clndr_data", "(0||CalendarData()())")])]).contains("clndr_data"));
    assert!(refused(vec![insert("CALENDAR", &[("clndr_name", "Standard")])]).contains("already a calendar named"));
    // A second default is refused; the default calendar cannot be deleted.
    assert!(refused(vec![insert("CALENDAR", &[("clndr_name", "Other default"), ("default_flag", "Y")])]).contains("already the default"));
    let key = row(&[("clndr_id", "5")]);
    let base = read_row(&writer(&path), "CALENDAR", &key).unwrap();
    let delete = Change { table: "CALENDAR".into(), operation: Operation::Delete, key, values: Row::new(), base: Some(base) };
    assert!(refused(vec![delete]).contains("default global calendar"));
    assert_eq!(count(&path, "CALENDAR"), 1);
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_user_field_and_its_value_take_compat_values_and_follow_the_data_type() {
    let path = dictionary_fixture("dictudf");
    let field = plan(vec![
        insert("UDFTYPE", &[("table_name", "TASK"), ("udf_type_label", "Crew size"), ("logical_data_type", "FT_INT")]),
        Change {
            table: "UDFVALUE".into(),
            operation: Operation::Insert,
            key: row(&[("udf_type_id", "@new:0"), ("fk_id", "50")]),
            values: row(&[("udf_number", "12")]),
            base: None,
        },
    ]);
    let reviewed = preview_gated(&writer(&path), &field, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &field, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    assert_eq!(cells(&path, "SELECT udf_type_id, udf_type_name, super_flag FROM UDFTYPE", 3), ["800", "user_field_800", "N"]);
    // The value takes the activity's project.
    assert_eq!(cells(&path, "SELECT udf_type_id, fk_id, proj_id, udf_number FROM UDFVALUE", 4), ["800", "50", "10", "12"]);
    // A text in a number field, a missing activity and a fraction in an Integer field are refused.
    let value = |fk: &str, column: &str, text: &str| {
        plan(vec![Change {
            table: "UDFVALUE".into(),
            operation: Operation::Insert,
            key: row(&[("udf_type_id", "800"), ("fk_id", fk)]),
            values: row(&[(column, text)]),
            base: None,
        }])
    };
    let refused = |p: Plan| preview_gated(&writer(&path), &p, &CompatUserAuthority, &allowed()).unwrap_err();
    { let said = refused(value("50", "udf_text", "x")); assert!(said.contains("udf_number"), "{said}"); }
    assert!(refused(value("99", "udf_number", "1")).contains("names no live TASK row"));
    assert!(refused(value("50", "udf_number", "1.5")).contains("whole number"));
    // The field cannot be deleted while it holds a value.
    let key = row(&[("udf_type_id", "800")]);
    let base = read_row(&writer(&path), "UDFTYPE", &key).unwrap();
    let delete = Change { table: "UDFTYPE".into(), operation: Operation::Delete, key, values: Row::new(), base: Some(base) };
    assert!(refused(plan(vec![delete])).contains("still has 1 live UDFVALUE"));
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_project_code_type_value_and_assignment_are_written_and_checked() {
    let path = dictionary_fixture("dictcode");
    let write = plan(vec![
        insert("PCATTYPE", &[("proj_catg_type", "Region"), ("proj_catg_short_len", "6")]),
        insert("PCATVAL", &[("proj_catg_type_id", "@new:0"), ("proj_catg_short_name", "EMEA")]),
        Change {
            table: "PROJPCAT".into(),
            operation: Operation::Insert,
            key: row(&[("proj_id", "10"), ("proj_catg_type_id", "@new:0")]),
            values: row(&[("proj_catg_id", "@new:1")]),
            base: None,
        },
    ]);
    let reviewed = preview_gated(&writer(&path), &write, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &write, &CompatUserAuthority, &reviewed.sha256, &allowed()).unwrap();
    assert_eq!(cells(&path, "SELECT proj_catg_type_id, seq_num, proj_catg_short_len, super_flag FROM PCATTYPE", 4), ["20", "1", "6", "N"]);
    assert_eq!(cells(&path, "SELECT proj_catg_id, proj_catg_type_id, seq_num, proj_catg_name FROM PCATVAL", 4), ["70", "20", "1", "EMEA"]);
    assert_eq!(cells(&path, "SELECT proj_id, proj_catg_type_id, proj_catg_id FROM PROJPCAT", 3), ["10", "20", "70"]);
    let refused = |changes: Vec<Change>| preview_gated(&writer(&path), &plan(changes), &CompatUserAuthority, &allowed()).unwrap_err();
    // A value longer than its type and a repeated value are refused.
    assert!(refused(vec![insert("PCATVAL", &[("proj_catg_type_id", "20"), ("proj_catg_short_name", "TOOLONG")])]).contains("at most 6"));
    assert!(refused(vec![insert("PCATVAL", &[("proj_catg_type_id", "20"), ("proj_catg_short_name", "EMEA")])]).contains("already has a value"));
    // The code type and its value cannot be deleted while a project holds them.
    let delete = |table: &str, column: &str, id: &str| {
        let key = row(&[(column, id)]);
        let base = read_row(&writer(&path), table, &key).unwrap();
        Change { table: table.into(), operation: Operation::Delete, key, values: Row::new(), base: Some(base) }
    };
    assert!(refused(vec![delete("PCATTYPE", "proj_catg_type_id", "20")]).contains("still has"));
    assert!(refused(vec![delete("PCATVAL", "proj_catg_id", "70")]).contains("still has 1 live PROJPCAT"));
    fs::remove_file(&path).unwrap();
}

// ---- r11 dbproj: projects, EPS nodes, baselines, notebook topics and check-out (written, not yet run) ----

fn project_fixture(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sam-compat-proj-{name}-{}.sqlite", std::process::id()));
    let _ = fs::remove_file(&path);
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime, delete_session_id integer";
    Connection::open(&path)
.unwrap()
.execute_batch(&format!(
            "CREATE TABLE NEXTKEY(key_name varchar(60) PRIMARY KEY, key_seq_num integer);
             INSERT INTO NEXTKEY VALUES ('project_proj_id', 500), ('projwbs_wbs_id', 600), ('task_task_id', 700), ('taskpred_task_pred_id', 800),
                 ('memotype_memo_type_id', 40), ('wbsmemo_wbs_memo_id', 70), ('wbsstep_wbs_step_id', 90);
             CREATE TABLE USERS(user_id integer, user_name varchar(60), prof_id integer);
             INSERT INTO USERS VALUES (1, 'planner', 5), (2, 'other', 5);
             CREATE TABLE CALENDAR(clndr_id integer PRIMARY KEY, clndr_name varchar(60), default_flag char(1), clndr_type varchar(12));
             INSERT INTO CALENDAR VALUES (5, 'Standard', 'Y', 'CA_Base');
             CREATE TABLE BASETYPE(base_type_id integer PRIMARY KEY, base_type varchar(60));
             INSERT INTO BASETYPE VALUES (111, 'Initial Plan');
             CREATE TABLE OBS(obs_id integer PRIMARY KEY, obs_name varchar(60));
             INSERT INTO OBS VALUES (7, 'Enterprise');
             CREATE TABLE FINTMPL(fintmpl_id integer PRIMARY KEY);
             INSERT INTO FINTMPL VALUES (1);
             CREATE TABLE PROJECT(proj_id integer PRIMARY KEY, proj_short_name varchar(40), project_flag char(1), orig_proj_id integer,
                 base_type_id integer, sum_base_proj_id integer, clndr_id integer, checkout_flag char(1), checkout_date datetime,
                 checkout_user_id integer, guid varchar(22), add_date datetime, add_by_name varchar(255), plan_start_date datetime,
                 last_recalc_date datetime, last_baseline_update_date datetime, fy_start_month_num integer,
                 priority_num integer, fintmpl_id integer, {stamps});
             INSERT INTO PROJECT(proj_id, proj_short_name, project_flag, checkout_flag, clndr_id, update_date, update_user)
                 VALUES (10, 'ENT', 'N', 'N', 5, '2026-01-02 00:00:00', 'admin'), (20, 'PRJ1', 'Y', 'N', 5, '2026-01-02 00:00:00', 'admin'),
                        (30, 'PRJ2', 'Y', 'N', 5, '2026-01-02 00:00:00', 'admin');
             CREATE TABLE PROJSHAR(proj_id integer, session_id integer);
             CREATE TABLE PROJWBS(wbs_id integer PRIMARY KEY, proj_id integer, parent_wbs_id integer, obs_id integer, seq_num integer,
                 proj_node_flag char(1), wbs_short_name varchar(40), wbs_name varchar(100), guid varchar(22), est_wt numeric, {stamps});
             INSERT INTO PROJWBS(wbs_id, proj_id, parent_wbs_id, obs_id, seq_num, proj_node_flag, wbs_short_name, wbs_name, update_date, update_user)
                 VALUES (1, 10, NULL, 7, 1, 'Y', 'ENT', 'Enterprise', '2026-01-02 00:00:00', 'admin'),
                        (2, 20, 1, 7, 1, 'Y', 'PRJ1', 'Project one', '2026-01-02 00:00:00', 'admin'),
                        (3, 20, 2, 7, 1, 'N', 'A', 'Area A', '2026-01-02 00:00:00', 'admin'),
                        (4, 30, 1, 7, 1, 'Y', 'PRJ2', 'Project two', '2026-01-02 00:00:00', 'admin');
             CREATE TABLE TASK(task_id integer PRIMARY KEY, proj_id integer, wbs_id integer, clndr_id integer, task_code varchar(40),
                 task_name varchar(120), guid varchar(22), {stamps});
             INSERT INTO TASK(task_id, proj_id, wbs_id, clndr_id, task_code, task_name, guid, update_date, update_user)
                 VALUES (50, 20, 3, 5, 'A1000', 'Dig', 'GUIDTASK50', '2026-01-02 00:00:00', 'admin'),
                        (51, 20, 3, 5, 'A1010', 'Pour', 'GUIDTASK51', '2026-01-02 00:00:00', 'admin');
             CREATE TABLE TASKPRED(task_pred_id integer PRIMARY KEY, task_id integer, pred_task_id integer, proj_id integer,
                 pred_proj_id integer, pred_type varchar(10), lag_hr_cnt numeric, {stamps});
             INSERT INTO TASKPRED(task_pred_id, task_id, pred_task_id, proj_id, pred_proj_id, pred_type, lag_hr_cnt, update_date, update_user)
                 VALUES (60, 51, 50, 20, 20, 'PR_FS', 0, '2026-01-02 00:00:00', 'admin');
             CREATE TABLE MEMOTYPE(memo_type_id integer PRIMARY KEY, memo_type varchar(32), seq_num integer, eps_flag char(1), proj_flag char(1),
                 wbs_flag char(1), task_flag char(1), {stamps});
             INSERT INTO MEMOTYPE(memo_type_id, memo_type, seq_num, eps_flag, proj_flag, wbs_flag, task_flag)
                 VALUES (1, 'Scope', 1, 'Y', 'Y', 'Y', 'Y'), (2, 'Activity only', 2, 'N', 'N', 'N', 'Y');
             CREATE TABLE WBSMEMO(wbs_memo_id integer PRIMARY KEY, wbs_id integer, proj_id integer, memo_type_id integer,
                 wbs_memo blob, {stamps});"
))
.unwrap();
    path
}

fn project_plan_under_enterprise(short: &str) -> Plan {
    let spec = projects::ProjectSpec { short_name: short.into(), parent_wbs_id: Some("1".into()), ..Default::default() };
    plan(projects::new_project_changes(&spec, 0))
}

#[test]
fn a_new_project_comes_with_its_root_wbs_element_and_compat_defaults() {
    let path = project_fixture("new");
    let evaluation = preview_gated(&writer(&path), &project_plan_under_enterprise("NEWP"), &CompatUserAuthority, &allowed()).unwrap();
    let project = evaluation.rows.iter().find(|r| r.table == "PROJECT").unwrap().after.clone().unwrap();
    assert_eq!(project["proj_id"].as_deref(), Some("500"));
    assert_eq!(project["project_flag"].as_deref(), Some("Y"));
    assert_eq!(project["clndr_id"].as_deref(), Some("5"));
    assert_eq!(project["plan_start_date"].as_deref(), Some("2026-11-21 00:00:00"));
    assert_eq!(project["checkout_flag"].as_deref(), Some("N"));
    assert_eq!(project["fintmpl_id"].as_deref(), Some("1"));
    let root = evaluation.rows.iter().find(|r| r.table == "PROJWBS").unwrap().after.clone().unwrap();
    assert_eq!(root["proj_id"].as_deref(), Some("500"));
    assert_eq!(root["parent_wbs_id"].as_deref(), Some("1"));
    assert_eq!(root["obs_id"].as_deref(), Some("7"));
    assert_eq!(root["wbs_short_name"].as_deref(), Some("NEWP"));
    assert_eq!(root["wbs_name"].as_deref(), Some("(New Project)"));
    assert_eq!(root["seq_num"].as_deref(), Some("2"));
    let keys: Vec<_> = evaluation.rows.iter().filter(|r| r.table == "NEXTKEY").map(|r| r.key["key_name"].clone().unwrap()).collect();
    assert_eq!(keys.len(), 2);
    commit_gated(&writer(&path), &project_plan_under_enterprise("NEWP"), &CompatUserAuthority, &evaluation.sha256, &allowed()).unwrap();
    assert_eq!(count(&path, "PROJECT"), 4); // the fixture holds the EPS node and two projects, and the new one
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_project_without_a_root_wbs_a_duplicate_id_or_a_project_parent_is_refused() {
    let path = project_fixture("refuse");
    let spec = projects::ProjectSpec { short_name: "LONE".into(), parent_wbs_id: Some("1".into()), ..Default::default() };
    let lone = plan(vec![projects::new_project_changes(&spec, 0).remove(0)]);
    let error = preview_gated(&writer(&path), &lone, &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(error.contains("exactly one root WBS element"), "{error}");
    let error = preview_gated(&writer(&path), &project_plan_under_enterprise("PRJ1"), &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(error.contains("already a project with the ID PRJ1"), "{error}");
    // Under project 20's root (a project, not an EPS node).
    let spec = projects::ProjectSpec { short_name: "BAD".into(), parent_wbs_id: Some("2".into()), ..Default::default() };
    let error = preview_gated(&writer(&path), &plan(projects::new_project_changes(&spec, 0)), &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(error.contains("only sit under an EPS node"), "{error}");
    // A project without a parent.
    let spec = projects::ProjectSpec { short_name: "TOP".into(), ..Default::default() };
    let error = preview_gated(&writer(&path), &plan(projects::new_project_changes(&spec, 0)), &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(error.contains("hangs under an EPS node"), "{error}");
    fs::remove_file(&path).unwrap();
}

#[test]
fn an_eps_node_goes_under_another_node() {
    let path = project_fixture("eps");
    let spec = projects::ProjectSpec { short_name: "DIV".into(), parent_wbs_id: Some("1".into()), ..Default::default() };
    let evaluation = preview_gated(&writer(&path), &plan(projects::new_eps_node_changes(&spec, 0)), &CompatUserAuthority, &allowed()).unwrap();
    let node = evaluation.rows.iter().find(|r| r.table == "PROJECT").unwrap().after.clone().unwrap();
    assert_eq!(node["project_flag"].as_deref(), Some("N"));
    let root = evaluation.rows.iter().find(|r| r.table == "PROJWBS").unwrap().after.clone().unwrap();
    assert_eq!(root["wbs_name"].as_deref(), Some("(New EPS)"));
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_project_notebook_topic_is_a_wbs_note_on_the_root_and_follows_the_topic_flags() {
    let path = project_fixture("notebook");
    let ok = plan(vec![insert("WBSMEMO", &[("wbs_id", "2"), ("proj_id", "20"), ("memo_type_id", "1"), ("wbs_memo", "<p>Scope</p>")])]);
    preview_gated(&writer(&path), &ok, &CompatUserAuthority, &allowed()).unwrap();
    let wrong = plan(vec![insert("WBSMEMO", &[("wbs_id", "2"), ("proj_id", "20"), ("memo_type_id", "2"), ("wbs_memo", "<p>x</p>")])]);
    let error = preview_gated(&writer(&path), &wrong, &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(error.contains("not a notebook topic for projects"), "{error}");
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_check_out_is_written_alone_by_the_holder_and_only_the_holder_releases_it() {
    let path = project_fixture("checkout");
    let base = read_row(&writer(&path), "PROJECT", &row(&[("proj_id", "20")])).unwrap();
    let take = plan(vec![projects::check_out_change(base, "1", STAMP)]);
    let evaluation = preview_gated(&writer(&path), &take, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &take, &CompatUserAuthority, &evaluation.sha256, &allowed()).unwrap();
    // An ordinary write into the checked-out project is refused.
    let write = plan(vec![insert("TASK", &[("proj_id", "20"), ("wbs_id", "3"), ("task_code", "A2000"), ("task_name", "n")])]);
    let refused = preview_gated(&writer(&path), &write, &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(refused.contains("checked out elsewhere"), "{refused}");
    let held = read_row(&writer(&path), "PROJECT", &row(&[("proj_id", "20")])).unwrap();
    assert_eq!(held["checkout_flag"].as_deref(), Some("Y"));
    // Another user cannot release it; the holder can.
    let release = plan(vec![projects::release_change(held)]);
    let mut other = release.clone();
    other.actor = "other".into();
    let error = preview_gated(&writer(&path), &other, &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(error.contains("only the holder releases"), "{error}");
    let evaluation = preview_gated(&writer(&path), &release, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &release, &CompatUserAuthority, &evaluation.sha256, &allowed()).unwrap();
    let after = read_row(&writer(&path), "PROJECT", &row(&[("proj_id", "20")])).unwrap();
    assert_eq!((after["checkout_flag"].as_deref(), after["checkout_user_id"].as_deref()), (Some("N"), None));
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_baseline_copies_the_project_under_new_keys_and_is_assigned_and_deleted_with_its_references() {
    let path = project_fixture("baseline");
    let copy = projects::baseline_changes(&writer(&path), 20, 111, None, STAMP, "planner").unwrap();
    let kinds: Vec<_> = copy.changes.iter().map(|c| c.table.as_str()).collect();
    assert_eq!(kinds, ["PROJECT", "PROJWBS", "PROJWBS", "TASK", "TASK", "TASKPRED"]);
    let evaluation = preview_gated(&writer(&path), &plan(copy.changes.clone()), &CompatUserAuthority, &allowed()).unwrap();
    let baseline = evaluation.rows.iter().find(|r| r.table == "PROJECT").unwrap().after.clone().unwrap();
    assert_eq!(baseline["orig_proj_id"].as_deref(), Some("20"));
    assert_eq!(baseline["proj_short_name"].as_deref(), Some("PRJ1 - B1"));
    let tasks: Vec<_> = evaluation.rows.iter().filter(|r| r.table == "TASK").map(|r| r.after.clone().unwrap()).collect();
    assert_eq!(tasks[0]["guid"].as_deref(), Some("GUIDTASK50"));
    assert_eq!(tasks[0]["proj_id"].as_deref(), Some("500"));
    let pred = evaluation.rows.iter().find(|r| r.table == "TASKPRED").unwrap().after.clone().unwrap();
    assert_eq!((pred["proj_id"].as_deref(), pred["pred_proj_id"].as_deref()), (Some("500"), Some("500")));
    commit_gated(&writer(&path), &plan(copy.changes), &CompatUserAuthority, &evaluation.sha256, &allowed()).unwrap();
    // Assign it, then delete it: the delete clears the assignment.
    let base = read_row(&writer(&path), "PROJECT", &row(&[("proj_id", "20")])).unwrap();
    let assign = plan(vec![projects::assign_baseline_change(base, Some("500"))]);
    let evaluation = preview_gated(&writer(&path), &assign, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &assign, &CompatUserAuthority, &evaluation.sha256, &allowed()).unwrap();
    let wrong = {
        let base = read_row(&writer(&path), "PROJECT", &row(&[("proj_id", "30")])).unwrap();
        plan(vec![projects::assign_baseline_change(base, Some("500"))])
    };
    assert!(preview_gated(&writer(&path), &wrong, &CompatUserAuthority, &allowed()).unwrap_err().contains("is not a baseline of project"));
    let delete = plan(projects::delete_project_changes(&writer(&path), 500, false).unwrap());
    let evaluation = preview_gated(&writer(&path), &delete, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &delete, &CompatUserAuthority, &evaluation.sha256, &allowed()).unwrap();
    let source = read_row(&writer(&path), "PROJECT", &row(&[("proj_id", "20")])).unwrap();
    assert_eq!(source["sum_base_proj_id"], None);
    fs::remove_file(&path).unwrap();
}

#[test]
fn deleting_a_project_removes_its_rows_and_an_unfinished_delete_is_refused() {
    let path = project_fixture("delete");
    let only_project = {
        let key = row(&[("proj_id", "20")]);
        let base = read_row(&writer(&path), "PROJECT", &key).unwrap();
        plan(vec![Change { table: "PROJECT".into(), operation: Operation::Delete, key, values: Row::new(), base: Some(base) }])
    };
    let error = preview_gated(&writer(&path), &only_project, &CompatUserAuthority, &allowed()).unwrap_err();
    assert!(error.contains("still has") && error.contains("live"), "{error}");
    let whole = plan(projects::delete_project_changes(&writer(&path), 20, true).unwrap());
    let evaluation = preview_gated(&writer(&path), &whole, &CompatUserAuthority, &allowed()).unwrap();
    commit_gated(&writer(&path), &whole, &CompatUserAuthority, &evaluation.sha256, &allowed()).unwrap();
    assert_eq!(cells(&path, "SELECT count(*) FROM TASK WHERE delete_date IS NULL", 1), ["0"]);
    fs::remove_file(&path).unwrap();
}
