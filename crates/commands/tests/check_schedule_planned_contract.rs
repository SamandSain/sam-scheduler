use sam_commands::{Command, Session, new_document};

#[test]
fn planned_finish_is_fixed_on_first_schedule_and_tracks_identity() {
    let mut session =
        Session::new(new_document("PLAN", "Plan", "2160-01-07 08:00").unwrap()).unwrap();
    let upsert = |old: Option<&str>, id: &str, hours| Command::UpsertActivity {
        previous_id: old.map(str::to_owned),
        id: id.into(),
        name: "Activity".into(),
        wbs: "ROOT".into(),
        duration_hours: hours,
    };
    session.execute(upsert(None, "A", 8)).unwrap();
    session.schedule().unwrap();
    let planned = session.state().activity_planned_finishes["A"].clone();
    // A not started activity's duration edit drops its kept Planned Finish (the standard behaviour resets planned dates to the early dates; commit
    // 8b45d559, integration CONTROLS-006): the next Schedule keeps the new length's finish.
    session.execute(upsert(Some("A"), "A", 16)).unwrap();
    assert!(!session.state().activity_planned_finishes.contains_key("A"));
    session.schedule().unwrap();
    let longer = session.state().activity_planned_finishes["A"].clone();
    assert!(longer > planned);
    assert_eq!(
        session.state().calculation.as_ref().unwrap().activities[0].values["early_end_date"],
        longer
);
    // An identity change (no duration change) keeps it.
    session.execute(upsert(Some("A"), "B", 16)).unwrap();
    assert_eq!(session.state().activity_planned_finishes["B"], longer);
    assert!(session.undo());
    assert_eq!(session.state().activity_planned_finishes["A"], longer);
}

#[test]
fn late_activity_without_baseline_uses_frozen_local_planned_finish() {
    let path = std::env::temp_dir().join(format!("check-planned-{}.db", std::process::id()));
    let mut store = sam_storage::Workspace::create(&path).unwrap();
    let mut session =
        Session::new(new_document("LATE", "Late", "2160-01-07 08:00").unwrap()).unwrap();
    let upsert = |old: Option<&str>, id: &str, hours| Command::UpsertActivity {
        previous_id: old.map(str::to_owned),
        id: id.into(),
        name: id.into(),
        wbs: "ROOT".into(),
        duration_hours: hours,
    };
    session.execute(upsert(None, "B", 8)).unwrap();
    session.schedule().unwrap();
    session.save(&mut store).unwrap();
    let baseline = session.capture_baseline("Plan").unwrap();
    session
.assign_baseline(
            sam_domain::baselines::BaselineSlot::Project,
            Some(&baseline),
)
.unwrap();
    session.execute(upsert(None, "A", 8)).unwrap();
    session.schedule().unwrap();
    // A is delayed by logic (a duration edit would reset its planned dates): its frozen first Planned Finish is now early.
    session.allow_direct_family_editing();
    session.execute(Command::AddRelationship {
        predecessor: "B".into(), successor: "A".into(), relationship_type: "FS".into(), lag_hours: 0,
    }).unwrap();
    session.schedule().unwrap();
    let mut settings = sam_domain::check_schedule::Settings::default();
    settings.enabled = [false; 14];
    settings.enabled[12] = true;
    let report = sam_commands::check_schedule_report(session.state(), &settings).unwrap();
    assert_eq!((report[0].count, report[0].total), (1, 2));
    assert_eq!(report[0].percentage, Some(50.0));
}

#[test]
fn unassigned_baseline_uses_recorded_planned_finish() {
    let mut session = Session::new(new_document("NOBASE", "No baseline", "2160-01-07 08:00").unwrap()).unwrap();
    let upsert = |previous_id, duration_hours| Command::UpsertActivity {
        previous_id, id: "A".into(), name: "Activity".into(), wbs: "ROOT".into(), duration_hours,
    };
    session.execute(upsert(None, 8)).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "B".into(), name: "B".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    session.schedule().unwrap();
    // Delayed by logic, not by a duration edit (that resets a not started activity's planned dates).
    session.allow_direct_family_editing();
    session.execute(Command::AddRelationship {
        predecessor: "B".into(), successor: "A".into(), relationship_type: "FS".into(), lag_hours: 0,
    }).unwrap();
    session.schedule().unwrap();
    let mut settings = sam_domain::check_schedule::Settings::default();
    settings.enabled = [false; 14];
    settings.enabled[12] = true;
    let report = sam_commands::check_schedule_report(session.state(), &settings).unwrap();
    assert_eq!(report[0].count, 1);
    assert_eq!(sam_commands::check_schedule_view_activities(session.state(), &settings, sam_commands::ScheduleViewCheck::LateActivities).unwrap().into_iter().collect::<Vec<_>>(), ["A"]);
}


#[test]
fn dangling_checks_use_driving_endpoints_and_refuse_missing_driving_data() {
    use sam_commands::{ScheduleViewCheck, check_schedule_report, check_schedule_view_activities};
    use sam_domain::check_schedule::Settings;
    let doc = new_document("DANGLE", "Logic", "2026-11-23 08:00").unwrap();
    // One scheduling engine since Run 7 E3: a new project is on the rules (E1), and a legacy one
    // takes no Schedule until its reviewed conversion (compat_conversion::require_scheduling).
    assert_eq!(doc.settings.calculation_rules.as_deref(), Some(sam_engine::compat::RULES));
    {
        let mut session = Session::new(doc.clone()).unwrap();
        session.allow_direct_family_editing();
        for (id, hours) in [("A", 16), ("B", 8), ("C", 8), ("D", 8), ("E", 8)] {
            session.execute(Command::UpsertActivity {
                previous_id: None, id: id.into(), name: id.into(), wbs: "ROOT".into(), duration_hours: hours,
            }).unwrap();
        }
        for (predecessor, successor, kind) in [("A", "B", "SS"), ("A", "C", "FF"), ("E", "C", "SS")] {
            session.execute(Command::AddRelationship {
                predecessor: predecessor.into(), successor: successor.into(), relationship_type: kind.into(), lag_hours: 0,
            }).unwrap();
        }
        let mut settings = Settings::default();
        settings.enabled = [false; 14];
        settings.dangling.enabled = [true; 2];
        settings.dangling.targets = ["81".into(), "80".into()];
        let missing = check_schedule_report(session.state(), &settings).unwrap();
        assert!(missing.iter().all(|row| row.unavailable.is_some() && row.passes.is_none() && row.failing_activities.is_empty()));
        session.schedule().unwrap();
        let rows = check_schedule_report(session.state(), &settings).unwrap();
        assert_eq!((rows[0].id.as_str(), rows[0].count, rows[0].total, rows[0].passes), ("dangling_start", 4, 5, Some(true)));
        assert_eq!((rows[1].id.as_str(), rows[1].count, rows[1].total, rows[1].passes), ("dangling_finish", 4, 5, Some(false)));
        assert_eq!(rows[0].failing_activities.iter().map(String::as_str).collect::<Vec<_>>(), ["A", "C", "D", "E"]);
        assert_eq!(rows[1].failing_activities.iter().map(String::as_str).collect::<Vec<_>>(), ["B", "C", "D", "E"]);
        assert_eq!(check_schedule_view_activities(session.state(), &settings, ScheduleViewCheck::DanglingStart).unwrap(),
            rows[0].failing_activities);
    }
}
