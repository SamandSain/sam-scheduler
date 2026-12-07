use sam_domain::schedule::{Activity, Calendar, Hours, Project, ProjectSnapshot, ScheduleSettings, SignedHours, Wbs};
use sam_domain::workspace::{InterprojectEndpoint, InterprojectRelationship};
use sam_engine::{LinkedScheduleMember, ScheduleOutcome, calculate_linked_schedule, calculate_linked_schedule_with_member_options};
use std::collections::BTreeMap;

fn project(id: &str, data_date: &str, close: &str, work: u32) -> ProjectSnapshot {
    let hours = Hours::from_whole(work);
    ProjectSnapshot {
        case_id: id.into(),
        origin: "synthetic".into(),
        project: Project {
            id: id.into(),
            planned_start: "2025-01-01 08:00".into(),
            data_date: data_date.into(),
            must_finish_by: None,
        },
        calendar: Calendar {
            id: "STANDARD".into(),
            working_weekdays: (1..=5).collect(),
            work_intervals: vec![["08:00".into(), close.into()]],
            weekday_intervals: Default::default(),
            exceptions: Vec::new(),
            hours_per_day: hours,
            hours_per_week: Hours::from_whole(work * 5),
            hours_per_month: Hours::from_whole(work * 20),
            hours_per_year: Hours::from_whole(work * 250),
            calendar_type: None,
            base_calendar_id: None,
            personal: false,
            mspdi_exceptions: vec![],
        },
        additional_calendars: Vec::new(),
        wbs: vec![Wbs { id: "ROOT".into(), parent: None }],
        activities: vec![Activity {
            id: "A100".into(),
            wbs: "ROOT".into(),
            activity_type: "task_dependent".into(),
            calendar: "STANDARD".into(),
            duration_hours: hours,
            remaining_duration_hours: None,
            status: "not_started".into(),
            duration_type: "fixed_duration_and_units".into(),
            percent_complete_type: "duration".into(),
            physical_percent_complete: None,
            auto_compute_actuals: false,
            leveling_priority: sam_domain::schedule::LevelingPriority::Normal,
            actual_start: None,
            actual_finish: None,
            constraints: Vec::new(),
            resources: Vec::new(),
            expected_finish: None,
            suspend_date: None,            resume_date: None,
            external_early_start: None,
            external_late_finish: None,
        }],
        relationships: Vec::new(),
    }
}

fn link(from: &str, to: &str) -> InterprojectRelationship {
    let endpoint = |project: &str| InterprojectEndpoint {
        project: project.into(),
        activity: "A100".into(),
        source_project_id: project.into(),
        source_activity_id: "101".into(),
    };
    InterprojectRelationship {
        source_id: "1".into(),
        predecessor: endpoint(from),
        successor: endpoint(to),
        relationship_type: "FS".into(),
        lag_hours: SignedHours::from_whole(0),
    }
}

fn settings(scope: &str) -> ScheduleSettings {
    let doc: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_wbs_override.json")).unwrap();
    let mut settings: ScheduleSettings = serde_json::from_value(doc["settings"].clone()).unwrap();
    settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    settings.progress_mode = "retained_logic".into();
    settings.critical_method = "total_float".into();
    settings.total_float_method = "finish_float".into();
    settings.float_end_date = scope.into();
    settings.make_open_ended_critical = false;
    settings.ignore_external_relationships = false;
    settings
}

fn schedule(a: &ProjectSnapshot, b: &ProjectSnapshot, scope: &str, links: &[InterprojectRelationship])
    -> Result<Vec<ScheduleOutcome>, String>
{
    let members = [
        LinkedScheduleMember { input: a, resources: &[] },
        LinkedScheduleMember { input: b, resources: &[] },
    ];
    calculate_linked_schedule(&members, &settings(scope), links)
}

#[test]
fn owning_dates_and_calendars_propagate_forward_late_dates_and_free_float() {
    let mut a = project("CIVIL", "2025-01-23 08:00", "16:00", 8);
    let mut long = a.activities[0].clone();
    long.id = "LONG".into();
    long.duration_hours = Hours::from_whole(40);
    a.activities.push(long);
    let b = project("ELECTRICAL", "2025-01-27 08:00", "14:00", 6);
    for (scope, from_total, to_latest) in [
        ("each_project", "8", "2025-01-27 08:00"),
        ("all_projects", "24", "2025-01-29 08:00"),
    ] {
        let results = schedule(&b, &a, scope, &[link("CIVIL", "ELECTRICAL")]).unwrap();
        let to = &results[0].activities[0];
        let from = &results[1].activities[0];
        assert_eq!(from.key.project, "CIVIL");
        assert_eq!(to.key.project, "ELECTRICAL");
        assert_eq!(from.key.activity, to.key.activity);
        assert_eq!(from.values["early_end_date"], "2025-01-23 16:00");
        assert_eq!(from.values["free_float_hr_cnt"], "8");
        assert_eq!(from.values["total_float_hr_cnt"], from_total);
        assert_eq!(to.values["early_start_date"], "2025-01-27 08:00");
        assert_eq!(to.values["early_end_date"], "2025-01-27 14:00");
        assert_eq!(to.values["late_start_date"], to_latest);
    }

    let mut later = a.clone();
    later.project.data_date = "2025-01-28 08:00".into();
    let results = schedule(&later, &b, "each_project", &[link("CIVIL", "ELECTRICAL")]).unwrap();
    assert_eq!(results[1].activities[0].values["early_start_date"], "2025-01-29 08:00");
}

#[test]
fn a_cycle_spanning_members_is_rejected() {
    let a = project("A", "2025-01-23 08:00", "16:00", 8);
    let b = project("B", "2025-01-23 08:00", "16:00", 8);
    let err = schedule(&a, &b, "each_project", &[link("A", "B"), link("B", "A")]).err().unwrap();
    assert!(err.starts_with("Activity relationship cycle: the relationships loop back on themselves: "), "{err}");
}

/// Calc r8: "Ignore relationships to and from other projects" concerns projects that are not open; links between the
/// projects scheduled together are scheduled (the 25.12 release fuzz fz-s1705563, every project SD_None: FZ-S17055631 A1040 restarts
/// at its FS 16 predecessor FZ-S1705563 A1600's finish plus 16 h). So a two-way link is still a cycle, and a one-way link
/// still moves its successor.
#[test]
fn open_links_are_scheduled_even_when_other_project_relationships_are_ignored() {
    let a = project("A", "2025-01-23 08:00", "16:00", 8);
    let b = project("B", "2025-01-23 08:00", "14:00", 6);
    let members = [
        LinkedScheduleMember { input: &a, resources: &[] },
        LinkedScheduleMember { input: &b, resources: &[] },
    ];
    let mut options = settings("each_project");
    options.ignore_external_relationships = true;
    let err = calculate_linked_schedule(&members, &options, &[link("A", "B"), link("B", "A")]).err().unwrap();
    assert!(err.starts_with("Activity relationship cycle: the relationships loop back on themselves: "), "{err}");
    let outcomes = calculate_linked_schedule(&members, &options, &[link("A", "B")]).unwrap();
    assert_eq!(outcomes[0].activities[0].values["early_start_date"], "2025-01-23 08:00");
    assert_ne!(outcomes[1].activities[0].values["early_start_date"], "2025-01-23 08:00");
}

#[test]
fn each_member_uses_its_own_critical_method_and_project_qualified_path_endpoint() {
    let a = project("A", "2025-01-23 08:00", "16:00", 8);
    let b = project("B", "2025-01-23 08:00", "14:00", 6);
    let members = [
        LinkedScheduleMember { input: &a, resources: &[] },
        LinkedScheduleMember { input: &b, resources: &[] },
    ];
    let mut source = settings("all_projects");
    source.multiple_float_paths = true;
    source.float_paths = Some(sam_domain::schedule::FloatPathSettings {
        method: "free_float".into(), limit_paths: true, max_paths: 1, endpoint: Some("A100".into()),
    });
    let mut other = source.clone();
    other.critical_method = "longest_path".into();
    let links = [link("A", "B")];
    let options = BTreeMap::from([("A", &source), ("B", &other)]);
    let outcomes = calculate_linked_schedule_with_member_options(&members, &source, &links, &[], Some(&options)).unwrap();
    let a = &outcomes[0].activities[0].values;
    let b = &outcomes[1].activities[0].values;
    assert_eq!(a["float_path_order"], "1");
    assert_eq!(b["float_path_order"], "2");
    assert!(!a.contains_key("sam_longest_path_v1"));
    assert_eq!(b["sam_longest_path_v1"], "Y");

    let replay_options = BTreeMap::from([("B", &other)]);
    let replay = calculate_linked_schedule_with_member_options(&members, &other, &links, &[], Some(&replay_options)).unwrap();
    assert_eq!(replay[1].activities[0].values, *b);
}
