//! A new activity written into a database gets the duration and dates the standard behaviour gives one: the Admin Preferences
//! default duration (PREFER.def_target_drtn_hr_cnt), a start at the first working time of its calendar on or after the project's
//! data date, and a finish the duration's work later on that calendar; an assignment added in the same plan takes its units over
//! that duration. The calendar is the 25.12 release's own "Standard 5 Day Workweek" text.
use rusqlite::Connection;
use sam_commands::compat_database::{self, Plan, Sqlite};
use sam_storage::connection_settings::Settings;
use sam_storage::compat_write::{self, CoreGate, CompatUserAuthority};
use sam_storage::compat_write_dialects::SqliteWriter;
use std::path::PathBuf;

/// and 13:00-17:00, two holidays in May and June 2027.
const FIVE_BY_EIGHT: &str = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||3()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||4()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||5()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||6()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||7()())))(0||Exceptions()((0||0(d|46525)())(0||1(d|46560)())))))";

/// CALENDAR 597 of PS-0.xer: Monday to Friday 08:00-12:00 and 13:00-17:00 (numbers Sunday 1 to Saturday 7).
const STANDARD: &str = "(0||CalendarData()(    (0||DaysOfWeek()(      (0||1()())      (0||2()(        (0||0(s|08:00|f|12:00)())        (0||1(s|13:00|f|17:00)())))      (0||3()(        (0||0(s|08:00|f|12:00)())        (0||1(s|13:00|f|17:00)())))      (0||4()(        (0||0(s|08:00|f|12:00)())        (0||1(s|13:00|f|17:00)())))      (0||5()(        (0||0(s|08:00|f|12:00)())        (0||1(s|13:00|f|17:00)())))      (0||6()(        (0||0(s|08:00|f|12:00)())        (0||1(s|13:00|f|17:00)())))      (0||7()())))    (0||Exceptions()())))";

fn fixture(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sam-compat-new-activity-{name}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let stamps = "create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60), delete_date datetime";
    Connection::open(&path)
.unwrap()
.execute_batch(&format!(
            "CREATE TABLE NEXTKEY(key_name varchar(60) PRIMARY KEY, key_seq_num integer);
             INSERT INTO NEXTKEY VALUES ('TASK.task_id', 100), ('TASKRSRC.taskrsrc_id', 400);
             CREATE TABLE USERS(user_id integer, user_name varchar(60), prof_id integer);
             INSERT INTO USERS VALUES (1, 'planner', 5);
             CREATE TABLE PREFER(prefer_id integer PRIMARY KEY, def_target_drtn_hr_cnt numeric NOT NULL, day_hr_cnt numeric, delete_date datetime);
             INSERT INTO PREFER VALUES (1, 40, 8, NULL);
             CREATE TABLE PROJECT(proj_id integer PRIMARY KEY, checkout_flag char(1), delete_date datetime, clndr_id integer,
                 last_recalc_date datetime, plan_start_date datetime, def_task_type varchar(20), task_code_prefix varchar(20),
                 task_code_base integer, task_code_step integer);
             INSERT INTO PROJECT VALUES (10, 'N', NULL, 597, '2026-11-23 00:00:00', '2026-11-01 00:00:00', 'TT_Task', 'A', 1000, 10),
                 (20, 'N', NULL, 597, NULL, '2026-11-27 16:00', 'TT_Mile', 'CP', 5, 5);
             CREATE TABLE PROJSHAR(proj_id integer, session_id integer);
             CREATE TABLE CALENDAR(clndr_id integer PRIMARY KEY, clndr_name varchar(60), clndr_data text, day_hr_cnt numeric,
                 week_hr_cnt numeric, month_hr_cnt numeric, year_hr_cnt numeric, delete_date datetime);
             INSERT INTO CALENDAR VALUES (597, 'Standard 5 Day Workweek', '{STANDARD}', 8, 40, 172, 2000, NULL);
             CREATE TABLE PROJWBS(wbs_id integer PRIMARY KEY, proj_id integer, parent_wbs_id integer, wbs_short_name varchar(40),
                 wbs_name varchar(100), {stamps});
             INSERT INTO PROJWBS (wbs_id, proj_id, wbs_short_name, wbs_name) VALUES (1, 10, 'ROOT', 'Root'), (2, 20, 'ROOT2', 'Root two');
             CREATE TABLE TASK(task_id integer PRIMARY KEY, proj_id integer, wbs_id integer, clndr_id integer, task_code varchar(40),
                 task_name varchar(120), task_type varchar(20), target_drtn_hr_cnt numeric, remain_drtn_hr_cnt numeric,
                 target_start_date datetime, target_end_date datetime, early_start_date datetime, early_end_date datetime,
                 restart_date datetime, reend_date datetime, guid varchar(22), {stamps});
             INSERT INTO TASK (task_id, proj_id, wbs_id, task_code, task_name, delete_date) VALUES
                 (1, 10, 1, 'A1000', 'One', NULL), (2, 10, 1, 'a1010', 'Two, lower case', NULL), (3, 10, 1, 'A1020', 'Deleted', '2026-01-01 00:00'),
                 (4, 20, 2, 'CP5', 'Other project', NULL);
             CREATE TABLE RSRC(rsrc_id integer PRIMARY KEY, rsrc_name varchar(60), rsrc_type varchar(10), def_qty_per_hr numeric, delete_date datetime);
             INSERT INTO RSRC VALUES (7, 'Crane', 'RT_Equip', 1, NULL);
             CREATE TABLE TASKRSRC(taskrsrc_id integer PRIMARY KEY, task_id integer, proj_id integer, rsrc_id integer,
                 cost_qty_link_flag char(1), rate_type varchar(20), rsrc_type varchar(10), cost_per_qty_source_type varchar(20),
                 target_qty_per_hr numeric, remain_qty_per_hr numeric, cost_per_qty numeric, target_qty numeric, remain_qty numeric,
                 target_cost numeric, remain_cost numeric, target_start_date datetime, target_end_date datetime,
                 restart_date datetime, reend_date datetime, guid varchar(22), {stamps});"
))
.unwrap();
    path
}

fn plan(changes: serde_json::Value) -> Plan {
    serde_json::from_value(serde_json::json!({ "actor": "planner", "stamp": "2026-11-25 09:00:00", "changes": changes })).unwrap()
}

fn value(plan: &Plan, index: usize, name: &str) -> Option<String> {
    plan.changes[index].values.get(name).cloned().flatten()
}

/// r19: writing into an enterprise database is switched off in this release ( MVP decision) unless SAM_ENABLE_DATABASE_WRITES is 1,
/// the scripted-proof switch; these contract tests are such proofs, so each sets it.
fn enable_database_writes() {
    sam_storage::compat_write::enable_for_scripted_proofs();
}

#[test]
fn a_new_activity_takes_the_default_duration_from_the_data_date_on_its_calendar() {
    enable_database_writes();
    let path = fixture("dates");
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let given = plan(serde_json::json!([
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "10", "wbs_id": "1", "task_code": "N1", "task_name": "New" }, "base": null },
        // A milestone (the project's default type in project 20) from a Friday 16:00 data date: no duration, at that minute.
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "20", "wbs_id": "2", "task_code": "M1", "task_name": "Milestone" }, "base": null },
        // A duration the plan gives is kept: 16 h from Friday 16:00 is Friday's last hour, Monday, and Tuesday to 16:00.
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "20", "wbs_id": "2", "task_code": "T16", "task_name": "Given", "task_type": "TT_Task", "target_drtn_hr_cnt": "16" }, "base": null },
        { "table": "TASKRSRC", "operation": "insert", "key": {}, "values": { "task_id": "@new:0", "proj_id": "10", "rsrc_id": "7" }, "base": null }
    ]));
    let done = compat_database::complete_new_activities(&provider, &given).unwrap();
    let dates = |index: usize| {
        ["target_drtn_hr_cnt", "remain_drtn_hr_cnt", "target_start_date", "target_end_date", "restart_date", "reend_date"]
.map(|name| value(&done, index, name).unwrap_or_default())
    };
    // Monday data date: a task starts at the data date itself (the standard behaviour keeps 00:00), and its 40 h end Friday.
    assert_eq!(dates(0), ["40", "40", "2026-11-23 00:00", "2026-11-27 17:00", "2026-11-23 00:00", "2026-11-27 17:00"]);
    // The standard behaviour writes no early or late dates for a new activity until it schedules (the 25.12 release Edit > Add, probe case rsa-addact2).
    assert_eq!((value(&done, 0, "early_start_date"), value(&done, 0, "early_end_date")), (None, None));
    // No data date: the planned start (Friday 16:00, inside working time) is where the milestone sits.
    assert_eq!(dates(1), ["0", "0", "2026-11-27 16:00", "2026-11-27 16:00", "2026-11-27 16:00", "2026-11-27 16:00"]);
    assert_eq!(dates(2)[..4], ["16", "16", "2026-11-27 16:00", "2026-12-01 16:00"]);
    // The assignment change is untouched here; the writer fills it from the activity it names.
    assert_eq!(done.changes[3].values, given.changes[3].values);
    // A plan without a new activity comes back as it was.
    let only_assignment = plan(serde_json::json!([{ "table": "TASKRSRC", "operation": "insert", "key": {}, "values": { "task_id": "5", "proj_id": "10", "rsrc_id": "7" }, "base": null }]));
    assert_eq!(serde_json::to_value(compat_database::complete_new_activities(&provider, &only_assignment).unwrap()).unwrap(), serde_json::to_value(&only_assignment).unwrap());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_assignment_of_a_new_activity_carries_units_over_its_duration_through_preview_and_commit() {
    enable_database_writes();
    let path = fixture("assign");
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let writer = SqliteWriter { path: &path, settings: Settings::default() };
    let gate = CoreGate { allowed: true, database: "d".repeat(64) };
    let given = plan(serde_json::json!([
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "10", "wbs_id": "1", "task_code": "N2", "task_name": "New with crane" }, "base": null },
        { "table": "TASKRSRC", "operation": "insert", "key": {}, "values": { "task_id": "@new:0", "proj_id": "10", "rsrc_id": "7" }, "base": null }
    ]));
    let completed = compat_database::complete_new_activities(&provider, &given).unwrap();
    let reviewed = compat_write::preview_gated(&writer, &completed, &CompatUserAuthority, &gate).unwrap();
    // Commit completes the plan again from the same database: the same digest.
    let again = compat_database::complete_new_activities(&provider, &given).unwrap();
    compat_write::commit_gated(&writer, &again, &CompatUserAuthority, &reviewed.sha256, &gate).unwrap();
    let db = Connection::open(&path).unwrap();
    let task: (f64, String, String) = db
.query_row("SELECT target_drtn_hr_cnt, target_start_date, target_end_date FROM TASK WHERE task_id=100", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
.unwrap();
    assert_eq!(task, (40.0, "2026-11-23 00:00".into(), "2026-11-27 17:00".into()));
    // 1 unit per hour (the crane's Default Units/Time) over 40 h: 40 budgeted and remaining units; the activity's dates.
    let assignment: (f64, f64, f64, String, String) = db
.query_row("SELECT target_qty_per_hr, target_qty, remain_qty, target_start_date, target_end_date FROM TASKRSRC WHERE taskrsrc_id=400", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
.unwrap();
    assert_eq!(assignment, (1.0, 40.0, 40.0, "2026-11-23 00:00".into(), "2026-11-27 17:00".into()));
    drop(db);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_new_activity_without_an_activity_id_takes_the_next_free_one() {
    enable_database_writes();
    let path = fixture("codes");
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let given = plan(serde_json::json!([
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "10", "wbs_id": "1", "task_name": "No ID" }, "base": null },
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "10", "wbs_id": "1", "task_code": "A1040", "task_name": "Given ID" }, "base": null },
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "10", "wbs_id": "1", "task_name": "No ID either" }, "base": null },
        { "table": "TASK", "operation": "insert", "key": {}, "values": { "proj_id": "20", "wbs_id": "2", "task_name": "Other sequence" }, "base": null }
    ]));
    let done = compat_database::complete_new_activities(&provider, &given).unwrap();
    let codes: Vec<String> = (0..4).map(|i| value(&done, i, "task_code").unwrap_or_default()).collect();
    // Project 10 (A, 1000, 10) holds A1000, a1010 (case ignored) and a deleted A1020 (never reused): the first free ID is A1030;
    // the plan's own A1040 is kept and skipped, so the next is A1050. Project 20 (CP, 5, 5) holds CP5: CP10.
    assert_eq!(codes, ["A1030", "A1040", "A1050", "CP10"]);
    // The writer takes the filled plan: Preview, then Commit of exactly that Preview, read back.
    let writer = SqliteWriter { path: &path, settings: Settings::default() };
    let gate = CoreGate { allowed: true, database: "d".repeat(64) };
    let reviewed = compat_write::preview_gated(&writer, &done, &CompatUserAuthority, &gate).unwrap();
    let again = compat_database::complete_new_activities(&provider, &given).unwrap();
    compat_write::commit_gated(&writer, &again, &CompatUserAuthority, &reviewed.sha256, &gate).unwrap();
    let stored: String = Connection::open(&path).unwrap().query_row("SELECT task_code FROM TASK WHERE task_id = 100", [], |r| r.get(0)).unwrap();
    assert_eq!(stored, "A1030");
    let _ = std::fs::remove_file(&path);
}

/// cases rsh-task-mid, rsh-task-eve, rsi-start-ms, rsi-start-ms-mid, rsi-fin-ms, rsi-fin-ms-mid, rsi-fin-ms-eve and the WBS
#[test]
fn a_new_activity_is_placed_as_compat_25_12_places_it_at_each_data_date() {
    enable_database_writes();
    use sam_engine::compat::{NewActivityKind as Kind, new_activity_dates};
    let calendar = sam_exchange::project_import::compat_calendar_row("638", FIVE_BY_EIGHT, [Some("8"), Some("40"), Some("160"), Some("2080")]).unwrap();
    let at = |from: &str, minutes: i64, kind: Kind| {
        let (start, finish) = new_activity_dates(&calendar, &format!("2027-04-28 {from}"), minutes, kind).unwrap();
        [start, finish]
    };
    // A 40 h task keeps the data date as its start, even outside working time; the finish is the calendar finish of 40 h from there.
    assert_eq!(at("08:00", 2400, Kind::Task), ["2027-04-28 08:00", "2027-05-04 17:00"]);
    assert_eq!(at("00:00", 2400, Kind::Task), ["2027-04-28 00:00", "2027-05-04 17:00"]);
    assert_eq!(at("19:00", 2400, Kind::Task), ["2027-04-28 19:00", "2027-05-05 17:00"]);
    // A start milestone moves to the next working start.
    assert_eq!(at("08:00", 0, Kind::StartMilestone), ["2027-04-28 08:00", "2027-04-28 08:00"]);
    assert_eq!(at("00:00", 0, Kind::StartMilestone), ["2027-04-28 08:00", "2027-04-28 08:00"]);
    // A finish milestone sits at the end of that working day; after hours, the next day's.
    assert_eq!(at("08:00", 0, Kind::FinishMilestone), ["2027-04-28 17:00", "2027-04-28 17:00"]);
    assert_eq!(at("00:00", 0, Kind::FinishMilestone), ["2027-04-28 17:00", "2027-04-28 17:00"]);
    assert_eq!(at("19:00", 0, Kind::FinishMilestone), ["2027-04-29 17:00", "2027-04-29 17:00"]);
    // A WBS summary's start moves to the next working time (00:00 became 08:00).
    assert_eq!(at("00:00", 2400, Kind::WbsSummary), ["2027-04-28 08:00", "2027-05-04 17:00"]);
    // A Resource Dependent and a Level of Effort activity (probe2 pm-rd-mid / -eve, pm-loe-mid / -eve, 40 h) snap to the next working
    // start, unlike a Task Dependent task: 00:00 gives 04-28 08:00, 19:00 gives 04-29 08:00; a start milestone from 19:00 likewise.
    for code in ["TT_Rsrc", "TT_LOE"] {
        assert_eq!(Kind::of(code), Kind::ResourceDependent);
        assert_eq!(at("00:00", 2400, Kind::of(code)), ["2027-04-28 08:00", "2027-05-04 17:00"]);
        assert_eq!(at("19:00", 2400, Kind::of(code)), ["2027-04-29 08:00", "2027-05-05 17:00"]);
    }
    assert_eq!(at("19:00", 0, Kind::StartMilestone), ["2027-04-29 08:00", "2027-04-29 08:00"]);
    assert_eq!(Kind::of("TT_Task"), Kind::Task);
}
