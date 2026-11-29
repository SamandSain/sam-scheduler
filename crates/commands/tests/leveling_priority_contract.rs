//! The standard Activity Leveling Priority (TASK.priority_type) as an activity field:
//! - an XER import reads it (Top, High, Normal, Low, Lowest) and Level uses it as the activity's rank, as the retained
//!   file's own list did (fixtures/level-compat/activity_priority.xer: The 25.12 release's leveled values for the case
//!   a reference case, request priorities in expected.json);
//! - SetActivityLevelingPriority edits a SAM project and the XER export writes it back as TASK.priority_type, so the
//!   file round trips; a retained file takes it too and the export writes the changed TASK cell;
//! - Level resources during scheduling takes the fields as its priorities (retained: The standard rank 0 to 4; native: Normal
//!   stays SAM's default 0, Top -2 to Lowest 2).
use sam_commands::{Command, Session, new_document};
use sam_domain::schedule::LevelingPriority;
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;
use std::collections::BTreeMap;

fn dir() -> String {
    format!("{}/tests/fixtures/level-compat", env!("CARGO_MANIFEST_DIR"))
}

fn expected() -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/expected.json", dir())).unwrap()).unwrap()
}

fn import(level_during_scheduling: bool) -> Session {
    let e = &expected()["activity_priority"];
    let bytes = std::fs::read(format!("{}/activity_priority.xer", dir())).unwrap();
    let mut context: project_import::ImportContext = serde_json::from_value(e["import_context"].clone()).unwrap_or(project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    });
    context.level_during_scheduling = level_during_scheduling;
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    Session::new(preview.document).unwrap()
}

/// The request priorities of the standard Level settings for the case: activity ID to rank (0 Top to 4 Lowest).
fn compat_ranks() -> BTreeMap<String, i64> {
    expected()["activity_priority"]["request"]["priorities"].as_array().unwrap().iter()
.map(|row| (row["activity_id"].as_str().unwrap().to_owned(), row["priority"].as_i64().unwrap()))
.collect()
}

#[test]
fn an_xer_import_reads_each_activitys_leveling_priority() {
    let session = import(false);
    let ranks = compat_ranks();
    let read: BTreeMap<String, i64> = session.document().input.activities.iter().map(|a| (a.id.clone(), i64::from(a.leveling_priority.rank()))).collect();
    assert_eq!(read, ranks);
    // The case uses every one of the standard five priorities.
    let kinds: std::collections::BTreeSet<_> = session.document().input.activities.iter().map(|a| a.leveling_priority).collect();
    assert_eq!(kinds.len(), 5, "{kinds:?}");
}

#[test]
fn level_during_scheduling_takes_a_retained_projects_priorities_from_the_fields() {
    let mut session = import(true);
    session.schedule().unwrap();
    let held = session.state().accepted_leveling.as_ref().expect("Schedule saved a leveling scenario");
    let request: Value = serde_json::from_str(&held.proposal.request_json).unwrap();
    let got: BTreeMap<String, i64> = request["priorities"].as_array().unwrap().iter()
.map(|row| (row["activity_id"].as_str().unwrap().to_owned(), row["priority"].as_i64().unwrap()))
.collect();
    assert_eq!(got, compat_ranks());
}

#[test]
fn a_retained_compat_file_and_a_native_project_both_take_the_edit() {
    let mut retained = import(false);
    let first = retained.document().input.activities[0].id.clone();
    retained.execute(Command::SetActivityLevelingPriority { id: first.clone(), priority: LevelingPriority::Top }).unwrap();
    assert_eq!(retained.document().input.activities.iter().find(|a| a.id == first).unwrap().leveling_priority, LevelingPriority::Top);

    let mut native = Session::new(new_document("LP", "Priorities", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A", "B", "C"] {
        native.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: id.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    native.execute(Command::SetActivityLevelingPriority { id: "A".into(), priority: LevelingPriority::Lowest }).unwrap();
    native.execute(Command::SetActivityLevelingPriority { id: "C".into(), priority: LevelingPriority::Top }).unwrap();
    assert!(native.execute(Command::SetActivityLevelingPriority { id: "NOPE".into(), priority: LevelingPriority::Low }).is_err());
    let by_id = |s: &Session| -> BTreeMap<String, LevelingPriority> { s.document().input.activities.iter().map(|a| (a.id.clone(), a.leveling_priority)).collect() };
    assert_eq!(by_id(&native)[&"A".to_owned()], LevelingPriority::Lowest);
    assert_eq!(by_id(&native)[&"B".to_owned()], LevelingPriority::Normal);
    assert_eq!(by_id(&native)[&"C".to_owned()], LevelingPriority::Top);

    // The export writes TASK.priority_type and an import of that file reads the same priorities back.
    let dir = std::env::temp_dir().join(format!("sam-leveling-priority-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("native.xer");
    let _ = std::fs::remove_file(&path);
    native.export_xer(&path, "2025-01-06", "USD").unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let xer = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    let tasks = xer.table("TASK").unwrap();
    let (code, kind) = (tasks.field("task_code").unwrap(), tasks.field("priority_type").unwrap());
    let written: BTreeMap<&str, &str> = tasks.rows.iter().map(|r| (r[code].as_str(), r[kind].as_str())).collect();
    assert_eq!(written["A"], "PT_Lowest");
    assert_eq!(written["B"], "PT_Normal");
    assert_eq!(written["C"], "PT_Top");
    let context = project_import::ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true };
    let again = Session::new(project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap().document).unwrap();
    assert_eq!(by_id(&again), by_id(&native));
}
