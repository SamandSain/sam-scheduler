use sam_commands::{Command, Session, new_document};
use sam_storage::Workspace;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "sam-workflow-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
))
}
fn activity(id: &str, hours: u32) -> Command {
    Command::UpsertActivity {
        previous_id: None,
        id: id.into(),
        name: format!("Task {id}"),
        wbs: "WORK".into(),
        duration_hours: hours,
    }
}
fn sample() -> Session {
    let mut s =
        Session::new(new_document("HP-01", "Heritage pump station", "2026-11-09 08:00").unwrap())
.unwrap();
    s.execute(Command::AddWbs {
        id: "WORK".into(),
        name: "Enabling works".into(),
        parent: "ROOT".into(),
    })
.unwrap();
    s.execute(activity("A1000", 16)).unwrap();
    s.execute(activity("A1010", 24)).unwrap();
    s.execute(Command::Link {
        predecessor: "A1000".into(),
        successor: "A1010".into(),
    })
.unwrap();
    s
}

#[test]
fn compat_schedule_commits_and_reopens_level_of_effort_transition() {
    let mut base = sample();
    base.execute(activity("LOE", 1)).unwrap();
    let mut doc = base.document().clone();
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    let id = doc.input.activities.iter().position(|a| a.id == "LOE").unwrap();
    doc.input.activities[id].activity_type = "level_of_effort".into();
    doc.input.activities[id].duration_hours = sam_domain::schedule::Hours::ZERO;
    let mut store = Workspace::create(&path("loe.db")).unwrap();
    let mut session = Session::new(doc.clone()).unwrap();
    session.save(&mut store).unwrap();
    session.schedule().unwrap();
    let schedule_dates = |s: &Session| {
        s.state().calculation.as_ref().unwrap().activities.iter()
.find(|row| row.key.activity == "LOE").unwrap().values.clone()
    };
    assert_eq!(session.document().input.activities[id].status, "completed");
    assert_eq!(session.document().input.activities[id].actual_finish.as_deref(),
               Some("2026-11-09 08:00"));
    assert_eq!(schedule_dates(&session)["early_start_date"], "2026-11-09 08:00");
    assert!(session.undo());
    assert_eq!(session.document().input.activities[id].status, "not_started");
    assert!(session.state().calculation.is_none());
    assert!(session.redo());
    session.save(&mut store).unwrap();

    let mut reopened = Session::open(&store, "HP-01").unwrap();
    assert_eq!(reopened.document().input.activities[id].status, "completed");
    assert_eq!(schedule_dates(&reopened)["early_start_date"], "2026-11-09 08:00");
    reopened.schedule_at("2026-11-10 08:00").unwrap();
    let completed = &reopened.document().input.activities[id];
    assert_eq!(completed.actual_start.as_deref(), Some("2026-11-09 08:00"));
    assert_eq!(completed.actual_finish.as_deref(), Some("2026-11-09 08:00"));
    assert_eq!(schedule_dates(&reopened)["early_start_date"], "");
    assert!(reopened.state().calculation.as_ref().unwrap().transition_v1.is_none());

    let mut forged = session.state().clone();
    forged.calculation.as_mut().unwrap().transition_v1.as_mut().unwrap()
.before_input_sha256 = "invalid".into();
    store.save(session.revision(), &forged).unwrap();
    let error = Session::open(&store, "HP-01").err().unwrap();
    assert!(error.contains("Stored calculated values do not match"), "{error}");

    let mut forged = session.state().clone();
    let result = forged.calculation.as_mut().unwrap().activities.iter_mut()
.find(|row| row.key.activity == "LOE").unwrap();
    result.values.insert("early_start_date".into(), "2026-11-10 08:00".into());
    store.save(session.revision() + 1, &forged).unwrap();
    let error = Session::open(&store, "HP-01").err().unwrap();
    assert!(error.contains("Stored calculated values do not match"), "{error}");

    for (method, paths) in [("longest_path", false), ("total_float", true), ("invalid", false)] {
        doc.settings.critical_method = method.into();
        doc.settings.multiple_float_paths = paths;
        let mut session = Session::new(doc.clone()).unwrap();
        let before = serde_json::to_value(session.state()).unwrap();
        if method == "longest_path" {
            // Outside the bounded Longest Path profile (this network has a
            // Level of Effort) dates are calculated; membership is not.
            session.schedule().unwrap();
            let calculation = session.state().calculation.as_ref().unwrap();
            // Membership is traced on every network since B04 LP-REST-2.
            assert!(calculation.activities.iter().all(|row| matches!(row.values["sam_longest_path_v1"].as_str(), "Y" | "N")));
            continue;
        }
        assert!(session.schedule().is_err());
        assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
    }
}

#[test]
fn unsupported_inputs_remain_editable_and_exportable_without_calculated_dates() {
    let mut doc = sample().document().clone();
    doc.input.project.data_date = "2026-11-10 08:15".into();
    doc.input.activities[0].status = "in_progress".into();
    doc.input.activities[0].actual_start = Some("2026-11-09 08:15".into());
    doc.input
.calendar
.exceptions
.push(serde_json::json!({"date":"2026-11-11","work":[]}));
    doc.input.relationships[0].relationship_type = "SS".into();
    doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(-2);
    doc.settings.progress_mode = "progress_override".into();
    let original = serde_json::to_value(&doc).unwrap();
    let mut store = Workspace::create(&path("db")).unwrap();
    let mut s = Session::new(doc).unwrap();
    s.save(&mut store).unwrap();
    let mut s = Session::open(&store, "HP-01").unwrap();
    // Setup: this persisted session renames activities directly; the generic route now requires the reviewed activity route.
    s.allow_direct_family_editing();
    assert_eq!(serde_json::to_value(s.document()).unwrap(), original);
    assert!(!s.dirty());
    assert!(s.schedule().is_err());
    assert!(s.state().calculation.is_none());
    s.execute(Command::UpsertActivity {
        previous_id: Some("A1000".into()),
        id: "A1000".into(),
        name: "Renamed".into(),
        wbs: "WORK".into(),
        duration_hours: 16,
    })
.unwrap();
    assert_eq!(s.document().input.activities[0].status, "in_progress");
    assert!(s.undo());
    assert_eq!(serde_json::to_value(s.document()).unwrap(), original);
    let file = path("sam.json");
    s.export_project(&file).unwrap();
    assert_eq!(
        serde_json::to_value(sam_commands::import_project(&file).unwrap()).unwrap(),
        original
);
    let xer = path("xer");
    assert!(s.export_xer(&xer, "2026-11-07", "CAD").is_err());
    assert!(!xer.exists());
    // A forged cache with current provenance cannot prevent intact input recovery
    // or expose dates for a profile the engine cannot calculate.
    let mut forged = s.state().clone();
    forged.calculation = Some(sam_domain::workspace::CalculatedSchedule {
        transition_v1: None,
        open_project_finishes_v1: None,
        linked_schedule_v1: None,
        closed_links_v1: None,
        compat_conversion_v1: None,
        project_finish_v1: None, leveled_v1: false,
        input_sha256: sam_domain::sha256(&serde_json::to_vec(&forged.document.input).unwrap()),
        settings_sha256: sam_domain::sha256(
            &serde_json::to_vec(&forged.document.settings).unwrap(),
),
        engine_source_sha256: sam_engine::source_hash(),
        profile: sam_engine::PROFILE.into(),
        activities: vec![],
    });
    store.save(1, &forged).unwrap();
    let reopened = Session::open(&store, "HP-01").unwrap();
    assert!(reopened.state().calculation.is_none());
    assert!(reopened.dirty());
}
#[test]
fn document_integrity_is_checked_without_engine_support() {
    let original = sample().document().clone();
    let mut d = original.clone();
    d.input.activities.push(d.input.activities[0].clone());
    assert!(
        sam_commands::validate(&d)
.unwrap_err()
.contains("Duplicate")
);
    let mut d = original.clone();
    d.input.wbs.push(d.input.wbs[1].clone());
    assert!(sam_commands::validate(&d).is_err());
    let mut d = original.clone();
    d.input.activities[0].wbs = "MISSING".into();
    assert!(sam_commands::validate(&d).is_err());
    let mut d = original.clone();
    d.input.relationships[0].successor = "MISSING".into();
    assert!(sam_commands::validate(&d).is_err());
    let mut d = original.clone();
    d.input.wbs[1].parent = Some("WORK".into());
    assert!(sam_commands::validate(&d).is_err());
    let mut d = original.clone();
    d.input.project.data_date = "2026-02-30 08:00".into();
    assert!(sam_commands::validate(&d).is_err());
    let mut d = original;
    d.input.calendar.work_intervals[1][0] = "11:59".into();
    assert!(sam_commands::validate(&d).is_err());
}
#[test]
fn raw_revision_export_preserves_unreadable_state_and_checks_integrity() {
    let db = path("db");
    let mut store = Workspace::create(&db).unwrap();
    let mut s = sample();
    s.save(&mut store).unwrap();
    let raw = store.revision_payload("HP-01", 1).unwrap();
    let mut future: serde_json::Value = serde_json::from_str(&raw).unwrap();
    future["document"]["future_data"] = serde_json::json!({"preserve":"exactly"});
    let future = serde_json::to_string_pretty(&future).unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute(
        "UPDATE revisions SET payload=?1,sha256=?2",
        rusqlite::params![future, sam_domain::sha256(future.as_bytes())],
)
.unwrap();
    c.execute("UPDATE projects SET payload='broken'", [])
.unwrap();
    assert!(Session::open(&store, "HP-01").is_err());
    assert!(store.load_revision("HP-01", 1).is_err());
    let file = path("sam-recovery.json");
    let report = sam_commands::export_revision(&store, "HP-01", 1, &file).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), future.as_bytes());
    assert_eq!(report.sha256, sam_domain::sha256(future.as_bytes()));
    assert!(sam_commands::export_revision(&store, "HP-01", 1, &file).is_err());
    assert_eq!(store.history("HP-01").unwrap(), vec![1]);
    c.execute("UPDATE revisions SET sha256='bad'", []).unwrap();
    let rejected = path("sam-recovery.json");
    assert!(sam_commands::export_revision(&store, "HP-01", 1, &rejected).is_err());
    assert!(!rejected.exists());
}
#[test]
fn xer_export_is_create_only_and_project_names_stay_consistent() {
    let mut s = sample();
    s.execute(Command::ProjectDetails {
        name: "Renamed project".into(),
        planned_start: "2026-11-09 08:00".into(),
        data_date: "2026-11-09 08:00".into(),
    })
.unwrap();
    assert_eq!(s.document().wbs_names["ROOT"], "Renamed project");
    s.execute(Command::EditWbs {
        id: "ROOT".into(),
        name: "Root rename".into(),
        parent: None,
    })
.unwrap();
    assert_eq!(s.document().name, "Root rename");
    assert!(s.undo());
    assert_eq!(s.document().name, "Renamed project");
    let file = path("xer");
    let report = s.export_xer(&file, "2026-11-07", "CAD").unwrap();
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(report.sha256, sam_domain::sha256(&bytes));
    assert!(!report.calculated_dates_included);
    assert!(s.export_xer(&file, "2026-11-07", "CAD").is_err());
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    std::fs::remove_file(file).unwrap();
    let invalid = path("xer");
    assert!(s.export_xer(&invalid, "bad-date", "CAD").is_err());
    assert!(!invalid.exists());
}

#[test]
fn native_xer_preview_binds_mode_state_destination_and_calculated_columns() {
    use sam_commands::xer_export::Mode;
    use sam_exchange::{TextEncoding, XerDocument};

    let mut s = sample();
    let output = path("xer");
    let other = path("xer");
    assert!(s.preview_xer_export(&output, "2026-11-09", "CAD", None, Mode::Calculated).is_err());
    let input = s.preview_xer_export(&output, "2026-11-09", "CAD", None, Mode::Inputs).unwrap();
    assert!(!input.report.calculated_dates_included);
    s.schedule().unwrap();
    let review = s.preview_xer_export(&output, "2026-11-09", "CAD", None, Mode::Calculated).unwrap();
    assert!(review.report.calculated_dates_included);
    assert!(!output.exists());
    assert!(s.commit_xer_export(&other, "2026-11-09", "CAD", None, Mode::Calculated, &review.approval_sha256).is_err());
    assert!(s.commit_xer_export(&output, "2026-11-09", "CAD", None, Mode::Inputs, &input.approval_sha256).is_err());
    assert!(!output.exists() && !other.exists());
    s.commit_xer_export(&output, "2026-11-09", "CAD", None, Mode::Calculated, &review.approval_sha256).unwrap();
    let bytes = std::fs::read(&output).unwrap();
    assert_eq!(sam_domain::sha256(&bytes), review.report.sha256);
    let xer = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let task = xer.table("TASK").unwrap();
    let result = s.state().calculation.as_ref().unwrap().activities.iter()
.find(|r| r.key.activity == "A1000").unwrap();
    let row = task.rows.iter().find(|row| row[task.field("task_code").unwrap()] == "A1000").unwrap();
    for field in ["early_start_date", "early_end_date", "late_end_date", "total_float_hr_cnt"] {
        assert_eq!(row[task.field(field).unwrap()], result.values[field]);
    }
    // (the 22.12 release export RLF1.xer), before any column of SAM's own.
    let compat = XerDocument::parse(include_bytes!("fixtures/check-schedule/RLF1.xer").to_vec(), TextEncoding::Windows1252).unwrap();
    for name in ["TASK", "PROJWBS"] {
        let theirs = &compat.table(name).unwrap().fields;
        let ours = &xer.table(name).unwrap().fields;
        assert_eq!(&ours[..theirs.len().min(ours.len())], &theirs[..], "{name}");
    }
    assert!(s.commit_xer_export(&output, "2026-11-09", "CAD", None, Mode::Calculated, &review.approval_sha256).is_err());
    std::fs::remove_file(output).unwrap();
}
#[test]
fn id_validation_changes_keep_only_schedules_that_still_replay() {
    let mut session = sample();
    session.schedule().unwrap();
    let mut state = session.state().clone();
    state.calculation.as_mut().unwrap().engine_source_sha256 =
        "8b6fcf169cbae02f23fefc8aea75257dfc47331696ab90f7f301e04fa21f89bc".into();
    assert!(Session::check_pending_calculation(&state).unwrap());
    state.calculation.as_mut().unwrap().activities[0].values.clear();
    assert!(!Session::check_pending_calculation(&state).unwrap());
}

#[test]
fn schedule_save_reopen_edit_undo_and_export() {
    let db = path("db");
    let mut store = Workspace::create(&db).unwrap();
    let mut s = sample();
    s.schedule().unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_end_date"],
        "2026-11-13 17:00"
);
    s.save(&mut store).unwrap();
    drop(s);
    drop(store);
    let mut store = Workspace::open(&db).unwrap();
    let mut s = Session::open(&store, "HP-01").unwrap();
    // Setup: this persisted session renames activities directly; the generic route now requires the reviewed activity route.
    s.allow_direct_family_editing();
    assert!(!s.dirty());
    s.execute(Command::UpsertActivity {
        previous_id: Some("A1000".into()),
        id: "A1000".into(),
        name: "Revised work".into(),
        wbs: "WORK".into(),
        duration_hours: 24,
    })
.unwrap();
    assert!(s.state().calculation.is_none());
    assert!(s.export_csv(&path("csv")).is_err());
    assert!(s.undo());
    assert!(s.state().calculation.is_some());
    assert!(!s.dirty());
    assert!(s.redo());
    s.schedule().unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_end_date"],
        "2026-11-16 17:00"
);
    s.save(&mut store).unwrap();
    let csv = path("csv");
    s.export_csv(&csv).unwrap();
    assert!(s.export_csv(&csv).is_err());
    assert!(
        std::fs::read_to_string(csv)
.unwrap()
.contains("2026-11-16 17:00")
);
    let export = path("sam.json");
    s.export_project(&export).unwrap();
    let restored = sam_commands::import_project(&export).unwrap();
    assert_eq!(
        serde_json::to_value(restored).unwrap(),
        serde_json::to_value(s.document()).unwrap()
);
    s.restore(&store, 1).unwrap();
    assert!(s.state().calculation.is_none());
    s.save(&mut store).unwrap();
    assert_eq!(s.revision(), 3);
    assert_eq!(s.document().input.activities[0].duration_hours, sam_domain::schedule::Hours::from_whole(16));
}
#[test]
fn rejected_edits_are_atomic_and_conflicts_keep_local_work() {
    let mut s = sample();
    let before = serde_json::to_vec(s.state()).unwrap();
    assert!(
        s.execute(Command::Link {
            predecessor: "A1010".into(),
            successor: "A1000".into()
        })
.is_err()
);
    assert!(s.execute(Command::DeleteWbs { id: "WORK".into() }).is_err());
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before);
    let db = path("db");
    let mut a = Workspace::create(&db).unwrap();
    s.save(&mut a).unwrap();
    let mut b = Workspace::open(&db).unwrap();
    let mut stale = Session::open(&b, "HP-01").unwrap();
    s.execute(activity("A1020", 8)).unwrap();
    s.save(&mut a).unwrap();
    stale.execute(activity("A1030", 8)).unwrap();
    assert!(stale.save(&mut b).unwrap_err().contains("conflict"));
    assert!(stale.dirty());
    assert!(stale.document().activity_names.contains_key("A1030"));
    assert!(
        !Session::open(&a, "HP-01")
.unwrap()
.document()
.activity_names
.contains_key("A1030")
);
}
#[test]
fn activity_rename_updates_links_and_removal_can_be_undone() {
    let mut s = sample();
    s.execute(Command::UpsertActivity {
        previous_id: Some("A1000".into()),
        id: "START".into(),
        name: "Start".into(),
        wbs: "WORK".into(),
        duration_hours: 16,
    })
.unwrap();
    assert_eq!(s.document().input.relationships[0].predecessor, "START");
    s.execute(Command::DeleteActivity { id: "START".into() })
.unwrap();
    assert!(s.document().input.relationships.is_empty());
    s.undo();
    assert_eq!(s.document().input.relationships[0].predecessor, "START");
}

#[test]
fn recover_unreadable_head_without_losing_concurrent_revision() {
    let db = path("db");
    let mut store = Workspace::create(&db).unwrap();
    let mut s = sample();
    s.save(&mut store).unwrap();
    s.execute(activity("A1020", 8)).unwrap();
    s.save(&mut store).unwrap();
    let mut unchanged = Session::recover(&store, "HP-01", 2).unwrap();
    assert!(!unchanged.dirty());
    assert_eq!(unchanged.save(&mut store).unwrap(), 2);
    assert_eq!(store.history("HP-01").unwrap(), vec![2, 1]);
    let damage = rusqlite::Connection::open(&db).unwrap();
    damage
.execute(
            "UPDATE projects SET payload='broken JSON' WHERE project_id='HP-01'",
            [],
)
.unwrap();
    assert!(Session::open(&store, "HP-01").is_err());
    assert_eq!(store.list().unwrap()[0].revision, 2);
    let mut recovery = Session::recover(&store, "HP-01", 1).unwrap();
    assert_eq!(recovery.revision(), 2);
    assert!(recovery.dirty());
    assert!(recovery.state().calculation.is_none());
    let mut competitor = Session::recover(&store, "HP-01", 2).unwrap();
    assert_eq!(recovery.save(&mut store).unwrap(), 3);
    assert!(
        competitor
.save(&mut store)
.unwrap_err()
.contains("conflict")
);
    let reopened = Session::open(&store, "HP-01").unwrap();
    assert_eq!(reopened.document().input.activities.len(), 2);
    assert_eq!(store.history("HP-01").unwrap(), vec![3, 2, 1]);
}
