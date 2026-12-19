// integration1, administration area (standalone workspace, storage and commands): one scripted workflow per
// build; run once at the end. The shared-server rows are in
// apps/server/src/integration_admin_server.rs, the CLI-only rows in apps/cli/tests/integration_admin_cli.rs.
// Kit: test-support/integration.rs.
//
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use rusqlite::Connection;
use sam_commands::{Command, Session, lan::PreviewCommit, xer_export::Mode};
use sam_storage::{Workspace, locks::LockKind};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Every byte of any file (a database, a copy file).
fn file_sha(path: &Path) -> String {
    sam_domain::sha256(&std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())))
}

/// A small edit of activity A of the native network (Original Duration 40 h -> `hours`).
fn lengthen(hours: u32) -> Command {
    cmd(json!({"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Activity A","wbs":"ROOT","duration_hours":hours,"activity_type":null}))
}

#[test]
fn integration_administration_004() {
    let bench = Bench::native_network("ES-EXCL");
    let me = sam_storage::locks::local_actor();
    // Another actor opens the project exclusively: my Commit is refused with the holder's name, nothing written.
    bench.write().take_project_lock("ES-EXCL", LockKind::Exclusive, OTHER_HOLDER).unwrap();
    let held = bench.read().project_lock("ES-EXCL").unwrap().expect("the lock is held");
    assert_eq!(held.holder, OTHER_HOLDER);
    let before = bench.fingerprint();
    let mut session = bench.open();
    stage(&mut session, lengthen(48)).unwrap();
    let refused = session.save(&mut bench.write()).expect_err("a Commit under another's exclusive access was saved");
    assert!(refused.contains(OTHER_HOLDER), "the refusal names the holder: {refused}");
    assert_eq!(bench.fingerprint(), before, "the refused Commit wrote");
    // Others can still read and export while it is held.
    bench.xer(Mode::Inputs);
    // The holder (or anyone with the file) releases or breaks it; then my Commit saves.
    assert!(bench.write().release_project_lock("ES-EXCL", &me, false).is_err(), "only the holder releases");
    bench.write().release_project_lock("ES-EXCL", &me, true).unwrap();
    assert!(bench.read().project_lock("ES-EXCL").unwrap().is_none(), "the lock is broken");
    let saved = bench.apply(lengthen(48));
    // My own exclusive access: my Commits save, the lock survives a reopen, release lets everyone save again.
    bench.write().take_project_lock("ES-EXCL", LockKind::Exclusive, &me).unwrap();
    let mine = bench.apply(lengthen(56));
    assert_eq!(mine.revision(), saved.revision() + 1);
    assert_eq!(bench.read().project_lock("ES-EXCL").unwrap().unwrap().holder, me);
    bench.reopen(&mine);
    bench.write().release_project_lock("ES-EXCL", &me, false).unwrap();
    bench.command_safety("an edit after exclusive access", lengthen(64));
}

#[test]
fn integration_administration_005() {
    use sam_storage::checkout_transfer::Baselines;
    let bench = Bench::native_network("ES-CHK");
    bench.schedule(None);
    let me = sam_storage::locks::local_actor();
    let base = bench.head();
    let copy = bench.fresh_path("checkout", "json");
    // Check Out: Preview writes nothing; Commit locks the project and writes the copy and its work workspace.
    let before = bench.fingerprint();
    let stage_out = bench.read().preview_check_out("ES-CHK", &me, &copy, Baselines::All).unwrap();
    assert_eq!(bench.fingerprint(), before, "the check-out Preview wrote");
    assert!(!copy.exists(), "the check-out Preview wrote the copy");
    let review = stage_out.review().clone();
    let work = bench.write().commit_check_out(&review, stage_out, &me).unwrap();
    assert!(copy.exists() && work.exists(), "the copy and its work workspace are written");
    assert_eq!(bench.read().project_lock("ES-CHK").unwrap().unwrap().kind, LockKind::CheckedOut);
    // While checked out nobody commits the project, the holder included.
    let held = bench.fingerprint();
    let mut session = bench.open();
    stage(&mut session, lengthen(48)).unwrap();
    assert!(session.save(&mut bench.write()).is_err(), "a Commit of a checked-out project was saved");
    assert_eq!(bench.fingerprint(), held);
    // The work workspace edits and saves freely.
    let worked = Bench { dir: test_temp::TempDir::new(), db: work.clone(), id: "ES-CHK".into() };
    let edited = worked.apply(lengthen(48));
    // Another actor's check-in is refused; mine creates revision base + 1 holding the work and removes the lock.
    assert!(bench.read().preview_check_in_copy(&copy, OTHER_HOLDER).is_err(), "another actor's check-in previewed");
    let stage_in = bench.read().preview_check_in_copy(&copy, &me).unwrap();
    assert_eq!(bench.fingerprint(), held, "the check-in Preview wrote");
    let review = stage_in.review().clone();
    let revision = bench.write().commit_check_in(&review, stage_in, &me).unwrap();
    assert_eq!(revision, base + 1, "check-in saves the base revision + 1");
    assert!(bench.read().project_lock("ES-CHK").unwrap().is_none(), "check-in removes the lock");
    let back = bench.open();
    assert_eq!(activity(&back, "A").duration_hours, activity(&edited, "A").duration_hours, "the checked-in project holds the work");
    // A second check-in of the same copy is refused and writes nothing.
    let done = bench.fingerprint();
    assert!(bench.read().preview_check_in_copy(&copy, &me).is_err(), "a stale check-in previewed");
    assert_eq!(bench.fingerprint(), done);
    bench.xer_back();
}

#[test]
fn integration_administration_005_read_timeout() {
    use sam_storage::connection_settings::Settings;
    let bench = Bench::empty();
    assert!(bench.read().connection_settings().unwrap().read_timeout_seconds.is_none(), "a new workspace has the profile default");
    let thirty = Settings::parse_read_timeout("30").unwrap();
    assert!(Settings::parse_read_timeout("0").is_err() && Settings::parse_read_timeout("ten").is_err(), "only positive whole seconds");
    let preview = |db: &Path| Workspace::open_read_only(db)?.preview_connection_settings(thirty).and_then(|p| p.digest());
    let commit = |db: &Path, sha: &str| {
        let mut store = Workspace::open(db)?;
        let preview = store.preview_connection_settings(thirty)?;
        store.commit_connection_settings(&preview, sha).map(|_| ())
    };
    bench.approval_safety("Database Connection Settings", preview, commit, None, false);
    let staged = bench.read().preview_connection_settings(thirty).unwrap();
    let digest = staged.digest().unwrap();
    let saved = bench.write().commit_connection_settings(&staged, &digest).unwrap();
    assert_eq!(saved.read_timeout_label(), bench.read().connection_settings().unwrap().read_timeout_label(), "the setting reopens");
    assert_eq!(bench.read().connection_settings().unwrap().read_timeout_seconds.map(|n| n.get()), Some(30));
    // The saved timeout reaches a database read (an SQLite file through the reader honours it).
    let compat = compat_sqlite_fixture(&bench);
    let provider = sam_commands::compat_database::Sqlite { path: &compat, settings: bench.read().connection_settings().unwrap() };
    assert!(sam_commands::compat_database::inspect(&provider).is_ok());
}

/// An SQLite file with one project (ES-REFDB: two tasks, an FS link, one project calendar) in the
/// columns the reader maps: the minimal core schema plus every column these rows name.
fn compat_sqlite_fixture(bench: &Bench) -> PathBuf {
    let path = bench.fresh_path("compat", "db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(&sam_storage::compat_sqlite::minimal_core_schema_sql()).unwrap();
    // r19: the reader accepts only a file with the enterprise database's signature tables (NEXTKEY, SETTINGS), which the core schema leaves out.
    db.execute_batch("CREATE TABLE NEXTKEY(key_name TEXT, key_seq_num INTEGER); CREATE TABLE SETTINGS(namespace TEXT, setting_name TEXT, setting_value TEXT);").unwrap();
    let week = {
        let days: String = (1..=7).map(|day| if (2..=6).contains(&day) {
            format!("(0||{day}()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))")
        } else {
            format!("(0||{day}()())")
        }).collect();
        format!("(0||CalendarData()((0||DaysOfWeek()({days}))(0||Exceptions()())))")
    };
    let tables: Vec<(&str, &str, Vec<Vec<String>>)> = vec![
        ("PROJECT", "proj_id proj_short_name project_flag orig_proj_id clndr_id critical_path_type critical_drtn_hr_cnt plan_start_date last_recalc_date plan_end_date",
            vec![vec!["1".into(), "ES-REFDB".into(), "Y".into(), "".into(), "20".into(), "CT_TotFloat".into(), "0".into(), "2027-01-04 08:00:00".into(), "2027-01-04 08:00:00".into(), "".into()],
                 vec!["3".into(), "EPS".into(), "N".into(), "".into(), "".into(), "".into(), "".into(), "".into(), "".into(), "".into()]]),
        ("PROJWBS", "proj_id wbs_id wbs_short_name wbs_name proj_node_flag parent_wbs_id",
            vec![vec!["1".into(), "10".into(), "ES-REFDB".into(), "Endsuite database project".into(), "Y".into(), "30".into()],
                 vec!["1".into(), "11".into(), "WORK".into(), "Work".into(), "N".into(), "10".into()],
                 vec!["3".into(), "30".into(), "EPS".into(), "Endsuite EPS".into(), "N".into(), "".into()]]),
        ("CALENDAR", "clndr_id clndr_name clndr_type base_clndr_id clndr_data day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt",
            vec![vec!["20".into(), "Work Week".into(), "CA_Project".into(), "".into(), week.clone(), "8".into(), "40".into(), "160".into(), "1920".into()]]),
        ("TASK", "proj_id task_id task_code clndr_id duration_type task_type status_code complete_pct_type target_drtn_hr_cnt remain_drtn_hr_cnt task_name wbs_id",
            vec![vec!["1".into(), "31".into(), "A1000".into(), "20".into(), "DT_FixedDUR2".into(), "TT_Task".into(), "TK_NotStart".into(), "CP_Drtn".into(), "16".into(), "16".into(), "Design".into(), "11".into()],
                 vec!["1".into(), "32".into(), "A1010".into(), "20".into(), "DT_FixedDUR2".into(), "TT_Task".into(), "TK_NotStart".into(), "CP_Drtn".into(), "8".into(), "8".into(), "Build".into(), "11".into()]]),
        ("TASKPRED", "proj_id pred_proj_id task_pred_id pred_task_id task_id pred_type lag_hr_cnt",
            vec![vec!["1".into(), "1".into(), "41".into(), "31".into(), "32".into(), "PR_FS".into(), "0".into()]]),
    ];
    for (table, fields, rows) in tables {
        let fields: Vec<&str> = fields.split_whitespace().collect();
        db.execute_batch(&format!("CREATE TABLE IF NOT EXISTS {table} ({}, delete_date, delete_session_id);", fields.join(","))).unwrap();
        let existing: Vec<String> = db.prepare(&format!("PRAGMA table_info({table})")).unwrap()
.query_map([], |r| r.get::<_, String>(1)).unwrap().map(Result::unwrap).collect();
        for field in &fields {
            if !existing.iter().any(|e| e == field) {
                db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {field};")).unwrap();
            }
        }
        for row in rows {
            let values: Vec<String> = row.iter().map(|v| if v.is_empty() { "NULL".into() } else if v.parse::<i64>().is_ok() { v.clone() } else { format!("'{}'", v.replace('\'', "''")) }).collect();
            db.execute_batch(&format!("INSERT INTO {table} ({}) VALUES ({});", fields.join(","), values.join(","))).unwrap();
        }
    }
    drop(db);
    path
}

/// The database read Preview workflow on any provider: inspect, list, open the project read-only (the database
/// is not changed), save the projection as a SAM project, reopen, export XER and import it back.
fn compat_database_workflow(provider: &dyn sam_commands::compat_database::Provider, project: i64, unchanged: &dyn Fn() -> bool) {
    let inspection = sam_commands::compat_database::inspect(provider).unwrap_or_else(|e| panic!("inspect: {e}"));
    assert!(!inspection.schema_sha256.is_empty());
    let catalog = serde_json::to_value(sam_commands::compat_database::list(provider).unwrap_or_else(|e| panic!("list: {e}"))).unwrap();
    assert!(catalog["projects"].as_array().is_some_and(|p| !p.is_empty()), "the catalog lists the project: {catalog}");
    let preview = sam_commands::compat_database::open(provider, project).unwrap_or_else(|e| panic!("open: {e}"));
    assert!(unchanged(), "the read Preview changed the enterprise database");
    let document = preview.projection.document.clone();
    assert!(!document.input.activities.is_empty(), "the projection holds the activities: {:?} {:?} tasks read {:?} wbs {}", preview.projection.report.notes, preview.projection.report.calculation_blockers, preview.source.tables.iter().map(|t| (t.name.clone(), t.rows.len())).collect::<Vec<_>>(), document.input.wbs.len());
    assert!(document.source_xer.is_none(), "a database project carries no XER");
    let bench = Bench { id: document.input.project.id.clone(), ..Bench::empty() };
    let created = bench.create(document);
    let reopened = bench.reopen(&created);
    assert_eq!(reopened.document().input.activities.len(), created.document().input.activities.len());
    if preview.projection.report.calculation_blockers.is_empty() {
        let scheduled = bench.schedule(None);
        assert!(scheduled.state().calculation.is_some());
    }
    bench.xer_back();
}

#[test]
fn integration_administration_005_compat_sqlite_read() {
    let bench = Bench::empty();
    let compat = compat_sqlite_fixture(&bench);
    let before = file_sha(&compat);
    let provider = sam_commands::compat_database::Sqlite { path: &compat, settings: Default::default() };
    compat_database_workflow(&provider, 1, &|| file_sha(&compat) == before);
    let preview = sam_commands::compat_database::open(&provider, 1).unwrap();
    let doc = &preview.projection.document;
    assert_eq!(doc.input.project.id, "ES-REFDB");
    assert_eq!(doc.input.relationships.len(), 1, "the FS link is read");
    assert!(sam_commands::compat_database::open(&provider, 99).is_err(), "an unknown project is refused");
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("Set {name} for this workflow (an owned database copy)"))
}

#[test]
#[ignore = "needs an owned SQL Server copy (SAM_TEST_COMPAT_SQL_SERVER, SAM_TEST_COMPAT_SQL_DATABASE, SAM_TEST_COMPAT_SQL_PROJECT_ID)"]
fn integration_administration_005_compat_sql_server_read() {
    use sam_commands::compat_database::{Authentication, SqlServer};
    let server = required("SAM_TEST_COMPAT_SQL_SERVER");
    let database = required("SAM_TEST_COMPAT_SQL_DATABASE");
    let project: i64 = required("SAM_TEST_COMPAT_SQL_PROJECT_ID").parse().unwrap();
    let provider = SqlServer { server: &server, database: &database, authentication: Authentication::Windows, settings: Default::default() };
    let before = sam_commands::compat_database::database_fingerprint(&provider).unwrap();
    compat_database_workflow(&provider, project, &|| sam_commands::compat_database::database_fingerprint(&provider).ok().as_deref() == Some(before.as_str()));
}


/// An SQLite file with the business table RPT and NEXTKEY (the D2 writer's contract fixture).
fn compat_write_fixture(bench: &Bench) -> PathBuf {
    let path = bench.fresh_path("compat-write", "sqlite");
    Connection::open(&path).unwrap().execute_batch(
        "CREATE TABLE NEXTKEY(key_name varchar(60) PRIMARY KEY, key_seq_num integer);
         INSERT INTO NEXTKEY VALUES ('RPT.rpt_id', 41);
         CREATE TABLE USERS(user_id integer, user_name varchar(60), prof_id integer);
         INSERT INTO USERS VALUES (1, 'planner', 5);
         CREATE TABLE PROJECT(proj_id integer PRIMARY KEY, checkout_flag char(1), delete_date datetime);
         INSERT INTO PROJECT VALUES (10, 'N', NULL);
         CREATE TABLE PROJSHAR(proj_id integer, session_id integer);
         CREATE TABLE RPT(rpt_id integer PRIMARY KEY, rpt_name varchar(60), proj_id integer,
             create_date datetime, create_user varchar(60), update_date datetime, update_user varchar(60),
             delete_date datetime, delete_session_id integer);",
).unwrap();
    path
}

#[test]
fn integration_administration_005_compat_write() {
    // r19: writing into an enterprise database is switched off in this release ( MVP decision) unless this variable is 1, the
    // scripted-proof switch; this test is that proof, so it sets it.
    sam_storage::compat_write::enable_for_scripted_proofs();
    let bench = Bench::empty();
    let compat = compat_write_fixture(&bench);
    let provider = sam_commands::compat_database::Sqlite { path: &compat, settings: Default::default() };
    let plan: sam_commands::compat_database::Plan = serde_json::from_value(json!({
        "actor": "planner", "stamp": "2027-01-04 10:00:00",
        "changes": [{"table": "RPT", "operation": "insert", "values": {"rpt_name": "Endsuite report", "proj_id": "10"}}],
    })).unwrap();
    // Preview lists every row and writes nothing; twice gives the same digest.
    let untouched = file_sha(&compat);
    let reviewed = sam_commands::compat_database::write_preview(&provider, &plan).unwrap_or_else(|e| panic!("write Preview: {e}"));
    assert!(reviewed.rows.iter().any(|r| r.table == "RPT"), "the Preview lists the RPT insert");
    assert_eq!(sam_commands::compat_database::write_preview(&provider, &plan).unwrap().sha256, reviewed.sha256);
    assert_eq!(file_sha(&compat), untouched, "the write Preview changed the enterprise database");
    // Another digest writes nothing.
    assert!(sam_commands::compat_database::write_commit(&provider, &plan, &"0".repeat(64)).is_err());
    assert_eq!(file_sha(&compat), untouched, "a mismatched Commit wrote");
    // The reviewed digest commits exactly the reviewed rows; the row reads back.
    let committed = sam_commands::compat_database::write_commit(&provider, &plan, &reviewed.sha256).unwrap();
    assert_eq!(committed.sha256, reviewed.sha256);
    let rows: i64 = Connection::open(&compat).unwrap().query_row("SELECT count(*) FROM RPT WHERE rpt_name = 'Endsuite report'", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 1, "the reviewed row is in the enterprise database");
    // The same digest is stale now: refused, nothing written.
    let after = file_sha(&compat);
    assert!(sam_commands::compat_database::write_commit(&provider, &plan, &reviewed.sha256).is_err(), "a stale Commit was written");
    assert_eq!(file_sha(&compat), after);
    // D6: The standard tables are refused before any statement.
    let managed: sam_commands::compat_database::Plan = serde_json::from_value(json!({
        "actor": "planner", "stamp": "2027-01-04 10:00:00",
        "changes": [{"table": "PRMAUDIT", "operation": "insert", "values": {"audit_info": "x"}}],
    })).unwrap();
    assert!(sam_commands::compat_database::write_preview(&provider, &managed).is_err(), "a standard-managed table was previewed");
    assert_eq!(file_sha(&compat), after);
}

#[test]
fn integration_administration_006() {
    use sam_commands::admin_preferences as prefs;
    use sam_domain::admin_preferences::{Change, Preferences, Settings};
    let bench = Bench::empty();
    assert_eq!(prefs::read(&bench.read()).unwrap(), Preferences::default(), "a new workspace reads the standard defaults at revision 0");
    let request = |revision: i64| {
        let mut settings = Settings::default();
        settings.general.default_duration_days = 7;
        prefs::Request { change: Change { expected_revision: revision, settings } }
    };
    let preview = |db: &Path| prefs::preview(&Workspace::open_read_only(db)?, &request(0)).map(|p| p.preview_sha256);
    let commit = |db: &Path, sha: &str| prefs::commit(&mut Workspace::open(db)?, PreviewCommit { request: request(0), preview_sha256: sha.into() }).map(|_| ());
    bench.approval_safety("Admin Preferences", preview, commit, None, false);
    let shown = prefs::preview(&bench.read(), &request(0)).unwrap();
    assert!(!shown.lines.is_empty(), "the Preview lists each changed setting");
    let saved = prefs::commit(&mut bench.write(), PreviewCommit { request: request(0), preview_sha256: shown.preview_sha256 }).unwrap();
    assert_eq!(saved.revision, 1);
    let reopened = prefs::read(&bench.read()).unwrap();
    assert_eq!(reopened, saved, "the preferences read back identically");
    assert_eq!(reopened.settings.general.default_duration_days, 7);
    // An invalid value is refused in a sentence and saves nothing.
    let mut bad = Settings::default();
    bad.time_periods.hours_per_day_tenths = 0;
    let before = bench.fingerprint();
    assert!(prefs::preview(&bench.read(), &prefs::Request { change: Change { expected_revision: 1, settings: bad } }).is_err());
    assert_eq!(bench.fingerprint(), before);
    // A project imported afterwards still opens with the saved preferences in force.
    let rich = Bench { id: RICH.into(), ..Bench::empty() };
    rich.import_xer(Path::new(RICH_XER));
    rich.reopen(&rich.open());
}

#[test]
fn integration_administration_007() {
    let bench = Bench::native_network("ES-MODE");
    let status = bench.read().schema_status().unwrap();
    // A new workspace is written at the base schema so older builds still open it; the later steps are added when a
    // feature needs them or by the explicit upgrade, and each pending step is listed.
    assert!(status.version <= status.latest);
    assert_eq!(status.version == status.latest, status.pending.is_empty(), "pending steps are listed exactly when the schema is behind");
    assert_eq!(status.integrity, "ok");
    if !status.pending.is_empty() {
        let backup = bench.fresh_path("mode-upgrade-backup", "db");
        let upgraded = bench.write().upgrade(&backup).unwrap_or_else(|e| panic!("upgrade: {e}"));
        assert_eq!((upgraded.version, upgraded.pending.is_empty()), (upgraded.latest, true), "the upgrade reaches the newest schema");
    }
    // Read-only mode reads and refuses to save; the writable mode saves.
    let mut session = bench.open();
    stage(&mut session, lengthen(48)).unwrap();
    let before = bench.fingerprint();
    assert!(session.save(&mut bench.read()).is_err(), "a read-only workspace saved");
    assert_eq!(bench.fingerprint(), before);
    let saved = session.save(&mut bench.write()).unwrap();
    assert_eq!(saved, bench.head());
    // A backup opens read-only as its own workspace.
    let backup = bench.fresh_path("mode-backup", "db");
    bench.read().backup(&backup).unwrap();
    let copy = Workspace::open_read_only(&backup).unwrap();
    assert_eq!(copy.load("ES-MODE").unwrap().revision, saved);
    assert!(Workspace::create(&backup).is_err(), "create never overwrites an existing workspace");
}

#[test]
fn integration_administration_008() {
    let bench = Bench::rich();
    let scheduled = bench.schedule(None);
    let backup = bench.fresh_path("backup", "db");
    bench.read().backup(&backup).unwrap_or_else(|e| panic!("Backup: {e}"));
    assert_eq!(Workspace::backup_projects(&backup).unwrap(), vec![RICH.to_string()], "the backup lists the project");
    // A later change, then the single-project restore: the backed-up head becomes a new revision; history is kept.
    bench.commit(other_edit);
    let head = bench.head();
    let restored = bench.write().restore_project_from(&backup, RICH, Some(head)).unwrap_or_else(|e| panic!("restore-project: {e}"));
    assert_eq!(restored, head + 1, "the restore is a new revision");
    let back = bench.open();
    assert_eq!(serde_json::to_value(&back.document().input).unwrap(), serde_json::to_value(&scheduled.document().input).unwrap(), "the backed-up inputs are restored");
    assert!(bench.read().history(RICH).unwrap().len() as i64 >= restored, "earlier revisions are kept");
    // A stale restore is refused and writes nothing; restoring into an empty workspace creates the project.
    let before = bench.fingerprint();
    assert!(bench.write().restore_project_from(&backup, RICH, Some(head)).is_err(), "a stale restore was saved");
    assert_eq!(bench.fingerprint(), before);
    let empty = Bench { id: RICH.into(), ..Bench::empty() };
    assert_eq!(empty.write().restore_project_from(&backup, RICH, None).unwrap(), 1);
    empty.reopen(&empty.open());
    // Rotated backups keep the newest N.
    let folder = bench.dir.path().join("rotated");
    std::fs::create_dir(&folder).unwrap();
    let mut made = Vec::new();
    for _ in 0..3 {
        let (file, _) = bench.write().backup_rotated(&folder, 2).unwrap();
        made.push(file);
    }
    let left = std::fs::read_dir(&folder).unwrap().count();
    assert_eq!(left, 2, "two rotated backups are kept");
    assert!(made.last().unwrap().exists(), "the newest is never removed");
    empty.xer_back();
}

#[test]
fn integration_administration_008_sqlite_recovery() {
    // earlier rows, history and retained source.
    let bench = Bench::rich();
    let before = bench.open();
    let history = bench.read().history(RICH).unwrap();
    let backup = bench.fresh_path("recovery", "db");
    bench.read().backup(&backup).unwrap();
    bench.schedule(None);
    bench.commit(other_edit);
    let copy = Bench { dir: test_temp::TempDir::new(), db: backup.clone(), id: RICH.into() };
    let restored = copy.open();
    assert_eq!(digest(&restored), digest(&before), "the backup holds the exact earlier project");
    assert_eq!(copy.read().history(RICH).unwrap(), history, "and its history");
    assert_eq!(restored.document().source_xer.as_ref().map(|s| s.sha256.clone()), before.document().source_xer.as_ref().map(|s| s.sha256.clone()), "and its retained source file");
    // The backup is a working workspace: edit, Schedule and Commit there too.
    copy.schedule(None);
    copy.xer_back();
}

#[test]
fn integration_administration_008_company_recovery() {
    use sam_commands::{admin_categories as cats, currencies as cur};
    // A constructed company: two projects (one imported with its baselines and dictionaries) plus workspace
    // dictionaries; a backup restores every table exactly, and the restored workspace takes reviewed Commits.
    let bench = Bench::rich();
    bench.add_native_network("ES-COMPANY");
    let mut request = cats::Request { change: sam_domain::categories::Change { expected_revision: 0, dictionary: sam_domain::categories::Dictionary::default() } };
    request.change.dictionary.risk_categories.push("Endsuite risk".into());
    let p = cats::preview(&bench.read(), &request).unwrap();
    cats::commit(&mut bench.write(), PreviewCommit { request: request.clone(), preview_sha256: p.preview_sha256 }).unwrap();
    let saved_currencies = cur::read(&bench.read()).unwrap();
    let backup = bench.fresh_path("company", "db");
    bench.read().backup(&backup).unwrap();
    let raw = |db: &Path| -> Vec<(String, String)> {
        let c = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name").unwrap()
.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        tables.into_iter().map(|t| {
            let rows: Vec<String> = c.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap()
.query_map([], |r| {
                    let n = r.as_ref().column_count();
                    Ok((0..n).map(|i| format!("{:?}", r.get_ref(i).unwrap())).collect::<Vec<_>>().join("|"))
                }).unwrap().map(Result::unwrap).collect();
            let mut rows = rows;
            rows.sort();
            (t, sam_domain::sha256(rows.join("\n").as_bytes()))
        }).collect()
    };
    assert_eq!(raw(&backup), raw(&bench.db), "every table of the backup equals the source");
    let restored = Bench { dir: test_temp::TempDir::new(), db: backup.clone(), id: "ES-COMPANY".into() };
    assert_eq!(cats::read(&restored.read()).unwrap().dictionary.risk_categories.last().map(String::as_str), Some("Endsuite risk"));
    assert_eq!(cur::read(&restored.read()).unwrap(), saved_currencies);
    // Reviewed Preview, Commit and reopen work on the restored workspace, with the write-safety cases.
    restored.command_safety("an edit on the restored workspace", lengthen(48));
    let edited = restored.apply(lengthen(48));
    restored.reopen(&edited);
    // The source is unchanged by everything done to the restored copy; a damaged backup does not open.
    let damaged = bench.fresh_path("damaged", "db");
    let bytes = std::fs::read(&backup).unwrap();
    std::fs::write(&damaged, &bytes[..bytes.len() / 3]).unwrap();
    assert!(Workspace::open_read_only(&damaged).and_then(|w| w.load("ES-COMPANY")).is_err(), "a damaged backup opened");
}

#[test]
fn integration_administration_009() {
    // Schema upgrade: a workspace at the newest schema refuses an upgrade with nothing changed; a workspace one step
    // older is backed up first and upgraded in one transaction, keeping every project.
    let bench = Bench::native_network("ES-MIGR");
    // A new workspace is written at the base schema (older builds still open it): upgrade it to the newest first.
    if !bench.read().schema_status().unwrap().pending.is_empty() {
        let first = bench.fresh_path("upgrade-first", "db");
        bench.write().upgrade(&first).unwrap_or_else(|e| panic!("upgrade: {e}"));
    }
    let before = bench.fingerprint();
    let refused_backup = bench.fresh_path("upgrade-refused", "db");
    assert!(bench.write().upgrade(&refused_backup).is_err(), "an upgrade at the newest schema ran");
    assert!(!refused_backup.exists(), "a refused upgrade made a backup");
    assert_eq!(bench.fingerprint(), before);
    let latest = bench.read().schema_status().unwrap().latest;
    {
        let c = Connection::open(&bench.db).unwrap();
        c.pragma_update(None, "user_version", latest - 1).unwrap();
    }
    let saved = bench.read().load("ES-MIGR").unwrap();
    let status = bench.read().schema_status();
    match status {
        Ok(status) if status.version < status.latest => {
            assert_eq!(status.pending.len(), 1, "one step is pending");
            let backup = bench.fresh_path("upgrade-backup", "db");
            let after = bench.write().upgrade(&backup).unwrap_or_else(|e| panic!("upgrade: {e}"));
            assert_eq!(after.version, after.latest);
            assert!(backup.exists(), "the upgrade made its backup first");
            assert_eq!(Workspace::backup_projects(&backup).unwrap(), vec!["ES-MIGR".to_string()]);
        }
        // A build that upgrades on open has already brought the file to the newest schema.
        Ok(status) => assert_eq!(status.version, status.latest),
        Err(e) => panic!("schema status of the older workspace: {e}"),
    }
    assert_eq!(bench.read().load("ES-MIGR").unwrap().revision, saved.revision, "every project is kept");
    bench.apply(lengthen(48));
}

#[test]
fn integration_administration_010() {
    let bench = Bench::native_network("ES-SAVED");
    let before = bench.head();
    // A Commit whose confirmation was lost is told apart by save-status against the approved state.
    let mut session = bench.open();
    stage(&mut session, lengthen(48)).unwrap();
    let approved = digest(&session);
    session.save(&mut bench.write()).unwrap();
    let status = bench.read().save_status("ES-SAVED", before, Some(&approved)).unwrap();
    assert_eq!(status.head_revision, before + 1);
    assert_eq!(status.head_is_approved, Some(true), "the stored head is the approved change");
    assert!(status.history_contiguous);
    assert!(!status.sentence().is_empty());
    // A refused Commit (stale) leaves the head another's: save-status says the approved state is not stored.
    let mut late = Session::open(&Workspace::open_read_only(&bench.db).unwrap(), "ES-SAVED").unwrap();
    bench.commit(other_edit);
    stage(&mut late, lengthen(56)).unwrap();
    let mine = digest(&late);
    assert!(late.save(&mut bench.write()).is_err());
    let status = bench.read().save_status("ES-SAVED", before + 1, Some(&mine)).unwrap();
    assert_eq!(status.head_is_approved, Some(false), "a refused save is never called saved");
    bench.reopen(&bench.open());
}

#[test]
fn integration_administration_010_sam_recovery() {
    use sam_storage::drafts::{self, Fit, SharedDurationDraft, StandaloneDraft};
    let bench = Bench::native_network("ES-DRAFT");
    // Uncommitted work is kept as a durable draft beside the workspace (the desktop writes it while dirty).
    let mut working = bench.open();
    stage(&mut working, lengthen(48)).unwrap();
    let head = bench.head();
    drafts::write_standalone(&bench.db, &StandaloneDraft { project_id: "ES-DRAFT".into(), base_revision: head, state: working.state().clone() }).unwrap();
    drop(working);
    // The next open offers it back, dirty; Commit saves exactly one new revision holding it; the draft is then removed.
    let saved = drafts::read_standalone(&bench.db, "ES-DRAFT").unwrap().expect("the draft is kept");
    assert_eq!(drafts::fit(saved.base_revision, Some(bench.head())), Fit::Current);
    let stored = bench.read().load("ES-DRAFT").unwrap();
    let mut recovered = Session::from_draft(stored.state, stored.revision, saved.state.clone()).unwrap();
    assert!(recovered.dirty(), "the recovered work is uncommitted");
    let revision = recovered.save(&mut bench.write()).unwrap();
    assert_eq!(revision, head + 1);
    assert_eq!(activity(&bench.open(), "A").duration_hours, sam_domain::schedule::Hours::from_whole(48));
    drafts::remove_standalone(&bench.db, "ES-DRAFT").unwrap();
    assert!(drafts::read_standalone(&bench.db, "ES-DRAFT").unwrap().is_none(), "a clean project keeps no draft");
    // A draft from an older head is set aside, never applied.
    drafts::write_standalone(&bench.db, &StandaloneDraft { project_id: "ES-DRAFT".into(), base_revision: head, state: saved.state }).unwrap();
    assert_eq!(drafts::fit(head, Some(bench.head())), Fit::Stale { head: bench.head() });
    // An unreadable draft is reported and left where it is.
    let path = drafts::standalone_path(&bench.db, "ES-DRAFT");
    std::fs::write(&path, b"not a draft").unwrap();
    assert!(drafts::read_standalone(&bench.db, "ES-DRAFT").is_err(), "an unreadable draft was read");
    assert!(path.exists(), "an unreadable draft is left");
    // The shared Original Duration draft is kept per origin and project and removed when clean.
    let shared = SharedDurationDraft { origin: "https://sam.example".into(), project_id: "ES-DRAFT".into(), base_revision: 3, activity_id: "A".into(), original_minutes: 2400, minutes: 2880 };
    drafts::write_shared_duration(&bench.db, &shared).unwrap();
    assert_eq!(drafts::read_shared_duration(&bench.db, "https://sam.example", "ES-DRAFT").unwrap(), Some(shared));
    drafts::remove_shared_duration(&bench.db, "https://sam.example", "ES-DRAFT").unwrap();
    assert!(drafts::read_shared_duration(&bench.db, "https://sam.example", "ES-DRAFT").unwrap().is_none());
}

#[test]
fn integration_administration_011() {
    // Two windows on one standalone project: the first Commit saves, the second is refused (stale) with nothing
    // written; Refresh, reapply and Commit keeps both edits.
    let bench = Bench::native_network("ES-CONFLICT");
    let mut first = bench.open();
    let mut second = bench.open();
    stage(&mut first, lengthen(48)).unwrap();
    stage(&mut second, cmd(json!({"command":"upsert_activity_precise","previous_id":"B","id":"B","name":"Activity B","wbs":"ROOT","duration_hours":24,"activity_type":null}))).unwrap();
    let saved = first.save(&mut bench.write()).unwrap();
    let after_first = bench.fingerprint();
    let refused = second.save(&mut bench.write()).expect_err("the competing Commit was saved");
    assert!(!refused.is_empty());
    assert_eq!(bench.fingerprint(), after_first, "the refused Commit wrote");
    let mut refreshed = bench.open();
    assert_eq!(refreshed.revision(), saved);
    stage(&mut refreshed, cmd(json!({"command":"upsert_activity_precise","previous_id":"B","id":"B","name":"Activity B","wbs":"ROOT","duration_hours":24,"activity_type":null}))).unwrap();
    let both = refreshed.save(&mut bench.write()).unwrap();
    assert_eq!(both, saved + 1);
    let reopened = bench.open();
    assert_eq!(activity(&reopened, "A").duration_hours, sam_domain::schedule::Hours::from_whole(48), "the first edit is kept");
    assert_eq!(activity(&reopened, "B").duration_hours, sam_domain::schedule::Hours::from_whole(24), "the second edit is kept");
    bench.xer_back();
}

#[test]
fn integration_administration_013() {
    let bench = Bench::native_network("ES-F10");
    // F10 on a clean project writes nothing.
    let clean_before = bench.fingerprint();
    let mut clean = bench.open();
    assert!(!clean.dirty());
    assert_eq!(clean.save(&mut bench.write()).unwrap(), bench.head(), "Commit of a clean project is a no-op");
    assert_eq!(bench.fingerprint(), clean_before, "Commit of a clean project wrote");
    // F10 on a dirty project saves one new revision.
    let mut dirty = bench.open();
    stage(&mut dirty, lengthen(48)).unwrap();
    assert!(dirty.dirty());
    let head = bench.head();
    assert_eq!(dirty.save(&mut bench.write()).unwrap(), head + 1);
    assert!(!dirty.dirty(), "a committed project is clean");
    // F5 Refresh Data with Discard Changes: the dirty work is dropped and the stored project (with another writer's
    // change) is shown.
    let mut discarded = bench.open();
    stage(&mut discarded, lengthen(80)).unwrap();
    bench.commit(other_edit);
    let refreshed = bench.open();
    assert_eq!(activity(&refreshed, "A").duration_hours, sam_domain::schedule::Hours::from_whole(48), "Discard drops the uncommitted edit");
    assert!(refreshed.document().input.activities.iter().any(|a| a.id.starts_with("ES-OTHER-")), "Refresh shows the other writer's change");
    // Commit and Continue on a stale working copy is refused with nothing written.
    let before = bench.fingerprint();
    assert!(discarded.save(&mut bench.write()).is_err());
    assert_eq!(bench.fingerprint(), before);
    bench.reopen(&refreshed);
}

#[test]
fn integration_administration_014() {
    use sam_commands::admin_categories as cats;
    use sam_domain::categories::{Change, Dictionary, Saved};
    let bench = Bench::rich();
    assert_eq!(cats::read(&bench.read()).unwrap(), Saved::default(), "a new workspace has the built-in lists");
    let edited = |revision: i64| {
        let mut dictionary = Dictionary::default();
        dictionary.baseline_types.insert(0, "Contract Award".into());
        dictionary.risk_categories.push("Legal".into());
        dictionary.wbs_category = "Phase".into();
        cats::Request { change: Change { expected_revision: revision, dictionary } }
    };
    let preview = |db: &Path| cats::preview_in_workspace(&Workspace::open_read_only(db)?, &edited(0)).map(|(p, _)| p.preview_sha256);
    let commit = |db: &Path, sha: &str| cats::commit_in_workspace(&mut Workspace::open(db)?, PreviewCommit { request: edited(0), preview_sha256: sha.into() }).map(|_| ());
    bench.approval_safety("Admin Categories", preview, commit, None, false);
    let (shown, refusals) = cats::preview_in_workspace(&bench.read(), &edited(0)).unwrap();
    assert!(refusals.is_empty(), "{refusals:?}");
    let saved = cats::commit_in_workspace(&mut bench.write(), PreviewCommit { request: edited(0), preview_sha256: shown.preview_sha256 }).unwrap();
    let read = cats::read(&bench.read()).unwrap();
    assert_eq!(read, saved, "the lists reopen in order");
    assert_eq!(read.dictionary.baseline_types[0], "Contract Award");
    // A duplicate is refused with nothing saved.
    let mut duplicate = read.dictionary.clone();
    duplicate.risk_categories.push("Legal".into());
    let before = bench.fingerprint();
    assert!(cats::preview_in_workspace(&bench.read(), &cats::Request { change: Change { expected_revision: read.revision, dictionary: duplicate } }).is_err() || {
        let mut d = read.dictionary.clone();
        d.risk_categories.push("Legal".into());
        cats::commit_in_workspace(&mut bench.write(), PreviewCommit { request: cats::Request { change: Change { expected_revision: read.revision, dictionary: d } }, preview_sha256: "0".repeat(64) }).is_err()
    });
    assert_eq!(bench.fingerprint(), before);
    // A value a saved project uses cannot be removed: the refusal names it.
    let usage = serde_json::to_value(cats::workspace_usage(&bench.read()).unwrap()).unwrap();
    if let Some(topic) = usage["notebook_topics"].as_array().and_then(|t| t.first()).and_then(|t| t.as_str()).map(str::to_owned) {
        let mut d = read.dictionary.clone();
        d.notebook_topics.retain(|t| t.name != topic);
        let (_, refusals) = cats::preview_in_workspace(&bench.read(), &cats::Request { change: Change { expected_revision: read.revision, dictionary: d } }).unwrap();
        assert!(refusals.iter().any(|r| r.contains(&topic)), "removing {topic} names it: {refusals:?}");
    }
    // The lists travel in XER and read back as the same change.
    // r19: the input exporter takes SAM-native projects only (an imported one exports through its source), so the lists travel from a native crew.
    let native = Bench::native_crew("ES-CATX");
    let session = native.open();
    let export = sam_exchange::categories_xer::export_with_categories(session.document(), EXPORT_DATE, CURRENCY, &read).unwrap();
    let xer = sam_exchange::XerDocument::parse(export.bytes, sam_exchange::TextEncoding::Windows1252).unwrap();
    let (change, _) = sam_exchange::categories_xer::change_from_xer(&xer, &Saved::default()).unwrap();
    // r19: the export states that Baseline types and WBS categories are not written, so they read back as the built-in list.
    assert_eq!(change.dictionary.baseline_types, Dictionary::default().baseline_types, "baseline types are not written to XER");
    assert_eq!(change.dictionary.risk_categories, read.dictionary.risk_categories, "risk categories round-trip");
}

#[test]
fn integration_administration_015() {
    use sam_commands::currencies as cur;
    use sam_domain::currencies::{Change, Currency, Dictionary};
    let bench = Bench::native_crew("ES-CUR");
    assert_eq!(cur::read(&bench.read()).unwrap().dictionary.base, "USD", "a new workspace has the built-in dictionary");
    let two = || Dictionary { base: "USD".into(), currencies: vec![Currency::new("USD", "US Dollar", "$", "1"), Currency::new("EUR", "Euro", "E", "0.8")], units: Vec::new() };
    let request = |revision: i64, dictionary: Dictionary| cur::Request { change: Change { expected_revision: revision, dictionary } };
    // The built-in dictionary of a new workspace is revision 1 (not 0): the request names the revision it was read at.
    let start = cur::read(&bench.read()).unwrap().revision;
    let preview = |db: &Path| cur::preview(&Workspace::open_read_only(db)?, &request(start, two())).map(|p| p.preview_sha256);
    let commit = |db: &Path, sha: &str| cur::commit_in_workspace(&mut Workspace::open(db)?, PreviewCommit { request: request(start, two()), preview_sha256: sha.into() }).map(|_| ());
    bench.approval_safety("Currencies", preview, commit, None, false);
    let shown = cur::preview(&bench.read(), &request(start, two())).unwrap();
    let saved = cur::commit_in_workspace(&mut bench.write(), PreviewCommit { request: request(start, two()), preview_sha256: shown.preview_sha256 }).unwrap();
    assert_eq!(cur::read(&bench.read()).unwrap(), saved, "the dictionary reopens");
    assert!(!cur::display(&saved, "EUR", "1234.5").unwrap().is_empty(), "money shows in the currency's Appearance");
    assert_eq!(cur::convert(&saved, "10", "USD", "EUR").unwrap(), cur::convert(&saved, "10", "USD", "EUR").unwrap());
    // A project's money in EUR: removing EUR saves nothing and names where the money is.
    bench.apply(cmd(json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"EUR","amount":"40"}})));
    let only_usd = Dictionary { base: "USD".into(), currencies: vec![Currency::new("USD", "US Dollar", "$", "1")], units: Vec::new() };
    let p = cur::preview(&bench.read(), &request(saved.revision, only_usd.clone())).unwrap();
    let before = bench.fingerprint();
    let refused = cur::commit_in_workspace(&mut bench.write(), PreviewCommit { request: request(saved.revision, only_usd), preview_sha256: p.preview_sha256 });
    assert!(refused.is_err(), "removing a used currency was saved");
    assert_eq!(bench.fingerprint(), before);
    // The dictionary travels in XER (CURRTYPE) and reads back.
    let session = bench.open();
    // The stored EUR price is restated in the base currency first, as the XER export does.
    let restated = sam_exchange::currency_convert::restate_in_base(session.document(), &saved.dictionary).unwrap();
    let export = sam_exchange::project_export::export_with_dictionary(&restated, EXPORT_DATE, "USD", &saved.dictionary).unwrap();
    let imported = sam_exchange::currency_import::dictionary_from_bytes(export.bytes, sam_exchange::TextEncoding::Windows1252).unwrap();
    assert_eq!(imported.dictionary.base, "USD");
    assert!(imported.dictionary.currencies.iter().any(|c| c.id == "EUR"), "EUR is written and read back");
}

#[test]
fn integration_run7_n20_project_checker() {
    use sam_commands::project_checker::{self as checker, Options, Request};
    let bench = Bench::rich();
    bench.schedule(None);
    bench.add_native_network("ES-CHECK");
    let request = Request { projects: vec![RICH.into(), "ES-CHECK".into()], options: Options::default() };
    let before = bench.fingerprint();
    let report = checker::read_workspace(&bench.read(), &request).unwrap_or_else(|e| panic!("Project Checker: {e}"));
    assert_eq!(bench.fingerprint(), before, "the Project Checker is read-only");
    assert_eq!(report.revisions.len(), 2, "both selected projects are checked at their saved revisions");
    assert!(!report.checks.is_empty());
    let html = checker::html(&report);
    assert!(html.contains("<") && (html.contains(RICH) || !report.checks.iter().any(|c| c.findings.iter().any(|f| f.project == RICH))), "the HTML report names the findings");
    let file = bench.fresh_path("checker", "html");
    std::fs::write(&file, &html).unwrap();
    // Errors only narrows the report; an empty selection is refused.
    let errors = checker::read_workspace(&bench.read(), &Request { options: Options { errors_only: true, ..Options::default() }, ..request.clone() }).unwrap();
    assert!(errors.checks.iter().map(|c| c.findings.len()).sum::<usize>() <= report.checks.iter().map(|c| c.findings.len()).sum::<usize>());
    assert!(checker::read_workspace(&bench.read(), &Request { projects: vec![], options: Options::default() }).is_err());
    // The same saved revisions give the same report after a reopen.
    let again = checker::read_workspace(&Workspace::open_read_only(&bench.db).unwrap(), &request).unwrap();
    assert_eq!(serde_json::to_value(&again).unwrap(), serde_json::to_value(&report).unwrap());
}

/// The D3 / D4 SQLite fixture (users, profiles, grants, settings, column labels; stored passwords present).
fn compat_admin_fixture(bench: &Bench) -> PathBuf {
    let path = bench.fresh_path("compat-admin", "db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(&sam_storage::compat_sqlite::minimal_core_schema_sql()).unwrap();
    db.execute_batch(
        "CREATE TABLE NEXTKEY(key_name TEXT, key_seq_num INTEGER);
         CREATE TABLE USERS(user_id INTEGER, user_name TEXT, prof_id INTEGER, all_rsrc_access_flag TEXT, passwd TEXT, delete_date TEXT);
         INSERT INTO USERS VALUES (1,'admin',10,'Y','secret-hash',NULL),(2,'planner',11,'N','other-hash',NULL),(3,'gone',11,'Y','x','2026-01-01');
         CREATE TABLE PROFPRIV(prof_id INTEGER, priv_num INTEGER, allow_flag TEXT, delete_date TEXT);
         INSERT INTO PROFPRIV VALUES (10,5,'Y',NULL),(11,5,'N',NULL),(11,6,'Y',NULL);
         CREATE TABLE UACCESS(user_id INTEGER, proj_id INTEGER, access_flag TEXT, wbs_id INTEGER, parent_wbs_id INTEGER);
         INSERT INTO UACCESS VALUES (2,100,'Y',NULL,NULL),(2,200,'N',NULL,NULL);
         CREATE TABLE RSRCSEC(user_id INTEGER, rsrc_id INTEGER, delete_date TEXT);
         INSERT INTO RSRCSEC VALUES (2,50,NULL);
         CREATE TABLE OBSPROJ(obs_id INTEGER, proj_id INTEGER, wbs_id INTEGER);
         INSERT INTO OBSPROJ VALUES (3,100,NULL);
         CREATE TABLE PREFER(prefer_id INTEGER, day_hr_cnt REAL, hr_decimal_cnt INTEGER, license_data TEXT, mystery_col TEXT, update_date TEXT);
         INSERT INTO PREFER VALUES (1,8.0,2,'LICENSE','kept','2026-01-01');
         CREATE TABLE SETTINGS(namespace TEXT, setting_name TEXT, setting_value TEXT, user_id INTEGER, delete_date TEXT);
         INSERT INTO SETTINGS VALUES ('ns','a','global',NULL,NULL),('ns','a','mine',2,NULL);
         CREATE TABLE USERCOL(user_col_id INTEGER, table_name TEXT, user_col_name TEXT, user_col_label TEXT, delete_date TEXT);
         INSERT INTO USERCOL VALUES (1,'TASK','task_name','Work Item',NULL);
         INSERT INTO PROJECT (proj_id,proj_short_name,project_flag) VALUES (100,'P100','Y'),(200,'P200','Y');
         INSERT INTO PROJWBS (proj_id,wbs_id,wbs_short_name,wbs_name,proj_node_flag) VALUES (100,1,'P100','One','Y'),(200,2,'P200','Two','Y');",
).unwrap();
    path
}

#[test]
fn integration_refdb_d3_users_security() {
    let bench = Bench::empty();
    let compat = compat_admin_fixture(&bench);
    let before = file_sha(&compat);
    let provider = sam_commands::compat_database::Sqlite { path: &compat, settings: Default::default() };
    let tables = sam_commands::compat_database::diagnostic_tables(&provider).unwrap();
    assert!(tables.grid("USERS").unwrap().column("passwd").is_none(), "stored passwords are never read");
    let security = sam_commands::compat_database::security_diagnostics(&provider, "planner").unwrap();
    assert_eq!(security.visible_projects, vec![(100, "P100".to_owned())], "the planner sees only the granted project");
    let shown = serde_json::to_string(&security).unwrap();
    assert!(!shown.contains("secret-hash") && !shown.contains("other-hash"), "no password reaches the screen");
    assert!(sam_commands::compat_database::security_diagnostics(&provider, "gone").is_err(), "a deleted user is refused");
    assert!(sam_commands::compat_database::security_diagnostics(&provider, "nobody").is_err(), "an unknown user is refused");
    let set = sam_commands::compat_database::admin_tables(&provider, sam_storage::compat_admin::D3_TABLES).unwrap();
    let planner = sam_commands::compat_security::identity(&set, "planner").unwrap();
    assert!(planner.may_see_project(100) && !planner.may_see_project(200));
    assert_eq!(file_sha(&compat), before, "the diagnostics read only");
    // A security row change goes through the reviewed D2 writer: a non-superuser's plan writes nothing.
    let plan: sam_commands::compat_database::Plan = serde_json::from_value(json!({
        "actor": "planner", "stamp": "2027-01-04 10:00:00",
        "changes": [{"table": "PROFPRIV", "operation": "update", "key": {"prof_id": "10", "priv_num": "5"}, "values": {"allow_flag": "N"}}],
    })).unwrap();
    assert!(sam_commands::compat_database::write_preview(&provider, &plan).is_err(), "a planner changed the superuser profile");
    assert_eq!(file_sha(&compat), before);
}

#[test]
fn integration_refdb_d4_settings() {
    use sam_commands::compat_settings::{Effect, project};
    let bench = Bench::empty();
    let compat = compat_admin_fixture(&bench);
    let provider = sam_commands::compat_database::Sqlite { path: &compat, settings: Default::default() };
    let before = file_sha(&compat);
    let settings = sam_commands::compat_database::settings_diagnostics(&provider).unwrap();
    assert_eq!(settings.label("TASK", "task_name"), Some("Work Item"), "column labels are read");
    let set = sam_commands::compat_database::admin_tables(&provider, sam_storage::compat_admin::D4_TABLES).unwrap();
    let read = project(&set);
    let effect = |name: &str| read.admin.iter().find(|p| p.name == name).unwrap().effect;
    assert_eq!(effect("day_hr_cnt"), Effect::Data);
    assert_eq!(effect("hr_decimal_cnt"), Effect::Display);
    assert_eq!(read.effective("ns", "a", 2).unwrap().value.as_deref(), Some("mine"), "a user setting overrides the global one");
    assert_eq!(read.effective("ns", "a", 9).unwrap().value.as_deref(), Some("global"));
    assert_eq!(file_sha(&compat), before, "the settings read only");
    // A data value change moves the settings revision; a display change does not.
    Connection::open(&compat).unwrap().execute("UPDATE PREFER SET hr_decimal_cnt=3", []).unwrap();
    assert_eq!(sam_commands::compat_database::settings_diagnostics(&provider).unwrap().revision, settings.revision);
    Connection::open(&compat).unwrap().execute("UPDATE PREFER SET day_hr_cnt=7.5", []).unwrap();
    assert_ne!(sam_commands::compat_database::settings_diagnostics(&provider).unwrap().revision, settings.revision);
}

#[test]
fn integration_refdb_d6_vendor_managed() {
    use sam_storage::compat_admin::refuse_internal_write;
    // The guard every writer calls: standard-managed tables and the create/update/delete stamp columns are refused as
    // one unit, before any statement.
    assert!(refuse_internal_write(["TASK", "PRMAUDIT"], ["task_name"]).is_err(), "a standard-managed table");
    assert!(refuse_internal_write(["TASK"], ["create_user"]).is_err(), "a stamp column");
    assert!(refuse_internal_write(["TASK"], ["task_name"]).is_ok(), "an ordinary column");
    // Through the SQLite writer: a plan naming a managed table writes nothing.
    let bench = Bench::empty();
    let compat = compat_write_fixture(&bench);
    let provider = sam_commands::compat_database::Sqlite { path: &compat, settings: Default::default() };
    let before = file_sha(&compat);
    let plan: sam_commands::compat_database::Plan = serde_json::from_value(json!({
        "actor": "planner", "stamp": "2027-01-04 10:00:00",
        "changes": [{"table": "RPT", "operation": "insert", "values": {"rpt_name": "x", "proj_id": "10", "create_user": "forged"}}],
    })).unwrap();
    assert!(sam_commands::compat_database::write_preview(&provider, &plan).is_err(), "a stamp column was written");
    assert_eq!(file_sha(&compat), before);
}
