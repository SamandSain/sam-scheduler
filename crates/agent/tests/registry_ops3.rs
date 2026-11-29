//! Contract tests of the reports, exchange, database and EPPM operations. Written by the
//!
//! documented code) and refuses an unknown field; every export is Preview (writes nothing), Commit (writes the file),
//! then create-only; the database and EPPM areas hold reads only.
use sam_agent::{AgentError, Area, Code, Context, Effect, Kind, Scope, registry};
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};
use std::path::PathBuf;

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

fn workspace() -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("ops3.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(new_document("AG", "Agent project", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, name) in [("A", "First"), ("B", "Second")] {
        session.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    assert_eq!(session.save(&mut store).unwrap(), 1);
    (dir, db.display().to_string())
}

fn call(context: &Context, op: &str, request: Value) -> Result<Value, AgentError> {
    registry().call(context, op, request)
}

fn names(area: Area, kind: Kind) -> Vec<String> {
    registry().operations().iter().filter(|op| op.area == area && op.kind == kind).map(|op| op.name.clone()).collect()
}

#[test]
fn the_lanes_operations_are_registered_with_stable_names_and_truthful_kinds() {
    let registry = registry();
    for name in [
        "report.criticality", "report.longest_path", "report.summary", "report.finance", "report.costs", "report.distribution",
        "report.availability", "report.resources", "report.udf", "report.codes", "report.external", "report.activity", "report.source",
        "report.saved_list", "report.saved_run", "report.saved_earned_value", "report.saved_schedule_indicators",
        "report.saved_wbs_schedule_indicators", "report.float_path_context", "report.float_path", "report.earned_value",
        "report.schedule_indicators", "report.wbs_schedule_indicators", "report.planned_value", "report.wbs_planned_value", "report.tracking",
        "enterprise_db.inspect", "enterprise_db.list", "enterprise_db.open", "enterprise_db.security", "enterprise_db.settings", "enterprise_db.row", "enterprise_db.fingerprint",
        "eppm.rest_matrix", "eppm.workflows", "eppm.aliases", "eppm.db.inspect", "eppm.db.access", "eppm.db.views",
        "eppm.db.read", "eppm.db.web_fields", "eppm.db.status_updates", "eppm.db.delegates",
    ] {
        let op = registry.get(name).unwrap_or_else(|| panic!("{name} is registered"));
        assert_eq!(op.kind, Kind::Read, "{name} reads");
        assert_eq!(op.effect, Effect::None, "{name} writes nothing");
        assert!(!op.summary.is_empty(), "{name} has a description for help --json");
    }
    for name in [
        "export.xml", "export.msp", "export.mpx", "export.sdef", "export.xlsx", "export.ipmdar_spd", "export.ipmdar_cpd",
        "export.uncefact", "export.xer_original", "export.xer_names", "export.xer_activity_ids", "export.cpp",
        "import.xer", "import.xml", "import.xlsx", "import.msp", "import.sdef",
    ] {
        let preview = registry.get(&format!("{name}.preview")).unwrap_or_else(|| panic!("{name}.preview is registered"));
        let commit = registry.get(&format!("{name}.commit")).unwrap_or_else(|| panic!("{name}.commit is registered"));
        assert_eq!(preview.kind, Kind::Preview);
        assert_eq!(commit.kind, Kind::Commit);
        let expected = if name.starts_with("import.") { Effect::Project } else { Effect::File };
        assert_eq!(commit.effect, expected, "{name} writes a new file (exports) or projects (imports)");
        assert_eq!(preview.area, Area::Exchange);
    }
    assert!(names(Area::CompatDatabase, Kind::Preview).is_empty() && names(Area::CompatDatabase, Kind::Commit).is_empty(), "the enterprise database is read-only");
    assert!(names(Area::Eppm, Kind::Preview).is_empty() && names(Area::Eppm, Kind::Commit).is_empty(), "EPPM is read-only");
}

#[test]
fn every_report_read_answers_or_refuses_by_code_and_refuses_unknown_fields() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    for op in registry().operations().iter().filter(|op| op.area == Area::Reports && op.name.starts_with("report.") && op.kind == Kind::Read) {
        let mut surprise = op.example.clone();
        surprise["workspace"] = json!(db);
        surprise["surprise"] = json!(1);
        assert_eq!(call(&context, &op.name, surprise).unwrap_err().code, Code::InvalidRequest, "{}: unknown fields are refused", op.name);
    }
    // The reads that need nothing but the project answer on a project that has been Scheduled or refuse with a command-layer code.
    for name in ["report.criticality", "report.longest_path", "report.summary", "report.finance", "report.costs", "report.resources",
        "report.udf", "report.codes", "report.external", "report.source", "report.saved_list", "report.float_path_context"] {
        match call(&context, name, json!({"workspace": db, "project": "AG"})) {
            Ok(value) => assert!(value.is_object() || value.is_array(), "{name}: {value}"),
            Err(error) => assert!(matches!(error.code, Code::InvalidEdit | Code::NotSupported | Code::NotFound), "{name}: {error:?}"),
        }
    }
    let missing = call(&context, "report.saved_run", json!({"workspace": db, "project": "AG", "name": "No such report"})).unwrap_err();
    assert_eq!(missing.code, Code::NotFound);
    let tracking = call(&context, "report.tracking", json!({"workspace": db, "project": "AG"})).unwrap();
    assert!(tracking["tracking_layouts"].is_array());
}

#[test]
fn every_export_is_previewed_then_committed_as_a_new_file() {
    let (dir, db) = workspace();
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let context = Context::restricted(Scope { workspaces: vec![PathBuf::from(&db)], out_dirs: vec![out.clone()], ..Scope::default() });
    let mut written = 0;
    for (name, file, extra) in [
        ("export.xml", "ag.xml", json!({})),
        ("export.msp", "ag-msp.xml", json!({})),
        ("export.mpx", "ag.mpx", json!({})),
        ("export.sdef", "ag.sdef", json!({})),
        ("export.xlsx", "ag.xlsx", json!({"export_date": "2026-11-23", "currency": "USD"})),
        ("export.ipmdar_spd", "ag-spd.zip", json!({"units": "days", "metadata": {"contractor_id_code": "123456789"}})),
        ("export.ipmdar_cpd", "ag-cpd.zip", json!({})),
        ("export.uncefact", "ag-uncefact.xml", json!({})),
    ] {
        let mut request = json!({"project": "AG", "expected_revision": 1, "file": file});
        request.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        match call(&context, &format!("{name}.preview"), request.clone()) {
            Ok(preview) => {
                assert!(!out.join(file).exists(), "{name}: a Preview writes nothing");
                let commit = json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]});
                call(&context, &format!("{name}.commit"), commit.clone()).unwrap_or_else(|e| panic!("{name}.commit: {e:?}"));
                assert!(out.join(file).is_file(), "{name} wrote {file}");
                assert_eq!(call(&context, &format!("{name}.commit"), commit).unwrap_err().code, Code::FileExists, "{name}: outputs are create-only");
                written += 1;
            }
            // A format may refuse a project it cannot carry (for example one with no data for a dataset), with a command-layer code.
            Err(error) => assert!(matches!(error.code, Code::InvalidEdit | Code::NotSupported), "{name}.preview: {error:?}"),
        }
    }
    assert!(written >= 4, "the text exports of a plain project succeed ({written} written)");
    let outside = json!({"project": "AG", "expected_revision": 1, "file": dir.path().join("outside.xml").display().to_string()});
    assert_eq!(call(&context, "export.xml.preview", outside).unwrap_err().code, Code::NotAllowed, "a restricted agent writes only inside its export folders");
}

#[test]
fn import_previews_refuse_a_missing_file_and_a_restricted_agent_reads_only_its_folders() {
    let (dir, db) = workspace();
    let context = Context::unrestricted(false);
    let context_body = json!({"automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": false});
    for name in ["import.xer", "import.xml", "import.msp", "import.sdef", "import.xlsx"] {
        let missing = dir.path().join("no-such-file").display().to_string();
        let error = call(&context, &format!("{name}.preview"), json!({"workspace": db, "file": missing, "context": context_body})).unwrap_err();
        assert_eq!(error.code, Code::NotFound, "{name}: {error:?}");
    }
    let listed = call(&context, "projects.list", json!({"workspace": db})).unwrap();
    assert_eq!(listed["count"], 1, "an import Preview saves nothing");
    let inside = dir.path().join("in");
    std::fs::create_dir_all(&inside).unwrap();
    let outside = dir.path().join("outside.xer");
    std::fs::write(&outside, b"ERMHDR").unwrap();
    let restricted = Context::restricted(Scope { workspaces: vec![PathBuf::from(&db)], in_dirs: vec![inside], ..Scope::default() });
    let error = call(&restricted, "import.xer.preview", json!({"file": outside.display().to_string(), "context": context_body})).unwrap_err();
    assert_eq!(error.code, Code::NotAllowed, "a restricted agent reads only its --in-dir folders");
    let error = call(&restricted, "enterprise_db.list", json!({"kind": "sql_server", "server": "elsewhere", "database": "d"})).unwrap_err();
    assert_eq!(error.code, Code::NotAllowed, "a restricted agent reaches only its --host databases");
}

#[test]
fn compat_database_and_eppm_reads_refuse_bad_connections_and_secrets() {
    let (dir, db) = workspace();
    let context = Context::unrestricted(false);
    let missing = dir.path().join("no-such.db").display().to_string();
    let error = call(&context, "enterprise_db.list", json!({"workspace": db, "kind": "sqlite", "file": missing})).unwrap_err();
    assert!(matches!(error.code, Code::IoError | Code::NotFound | Code::InvalidRequest), "{error:?}");
    let error = call(&context, "enterprise_db.list", json!({"workspace": db, "kind": "sql_server", "server": "localhost"})).unwrap_err();
    assert_eq!(error.code, Code::InvalidRequest, "a SQL Server connection names its database");
    let error = call(&context, "enterprise_db.list", json!({"workspace": db, "kind": "sql_server", "server": "h", "database": "d", "password": "x"})).unwrap_err();
    assert_eq!(error.code, Code::InvalidRequest, "passwords never go into a request");
    let error = call(&context, "eppm.db.read", json!({"workspace": db, "kind": "sql_login", "request": {"object": "Activity", "fields": ["Id"]}})).unwrap_err();
    assert_eq!(error.code, Code::InvalidRequest, "SQL logins need a password, so they are not offered");
    let matrix = call(&context, "eppm.rest_matrix", json!({"workspace": db})).unwrap();
    assert!(matrix.is_object());
    let workflows = call(&context, "eppm.workflows", json!({"workspace": db})).unwrap();
    assert!(workflows.is_array());
    let unknown = call(&context, "eppm.rest_matrix", json!({"workspace": db, "service": "NoSuchService"})).unwrap_err();
    assert_eq!(unknown.code, Code::NotFound);
}
