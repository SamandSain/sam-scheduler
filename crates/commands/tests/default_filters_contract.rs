//! (Critical, Primary / Secondary Constraint, Project Status). Written with the work; run once at the end of the whole
//! build.
use sam_commands::{Command, Session, new_document};
use sam_domain::layouts::{ActivityColumn as C, ActivityGrouping, ActivityLayout, DEFAULT_FILTERS, default_filter};
use serde_json::json;

const COMPAT_DEFAULT_LIST: [&str; 13] = [
    "Completed", "Critical", "Has Finish Constraint", "Has Start Constraint", "In Progress", "Level of Effort",
    "Longest Path", "Milestone", "Negative Float", "Non What-If", "Non-critical", "Normal", "Not Started",
];

fn key(name: &str) -> &'static str {
    DEFAULT_FILTERS.iter().find(|(_, n, _)| *n == name).map(|(k, _, _)| *k).unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn the_default_list_is_reference_in_reference_order_then_sams_own() {
    let names: Vec<&str> = DEFAULT_FILTERS.iter().map(|(_, n, _)| *n).collect();
    assert_eq!(&names[..13], &COMPAT_DEFAULT_LIST[..]);
    assert_eq!(names[13], "Has External Relationships", "SAM's own Default filter follows SAM's");
    for (key, name, make) in DEFAULT_FILTERS {
        assert!(key.starts_with('\u{1f}'), "{name}");
        assert!(make().validate().is_ok(), "{name} is a valid filter");
        assert_eq!(default_filter(key).map(|(n, _)| n), Some(name));
    }
}

/// Each filter's criteria against the standard values for one row (what the Activities table reports for that column).
fn passes(name: &str, row: &[(C, &str)]) -> bool {
    let (_, filter) = default_filter(key(name)).unwrap();
    filter.matches(|column| row.iter().find(|(c, _)| *c == column).map(|(_, v)| (*v).to_owned()))
}

#[test]
fn each_default_filter_has_reference_criteria() {
    assert!(passes("Completed", &[(C::Status, "completed")]) && !passes("Completed", &[(C::Status, "in_progress")]));
    assert!(passes("In Progress", &[(C::Status, "in_progress")]));
    assert!(passes("Not Started", &[(C::Status, "not_started")]));
    assert!(passes("Critical", &[(C::Critical, "Yes")]) && !passes("Critical", &[(C::Critical, "No")]));
    assert!(passes("Non-critical", &[(C::Critical, "No")]) && !passes("Non-critical", &[(C::Critical, "Yes")]));
    for kind in ["finish_on", "finish_on_or_before", "finish_on_or_after", "mandatory_finish"] {
        assert!(passes("Has Finish Constraint", &[(C::PrimaryConstraint, kind)]), "{kind}");
        assert!(passes("Has Finish Constraint", &[(C::SecondaryConstraint, kind)]), "secondary {kind}");
        assert!(!passes("Has Start Constraint", &[(C::PrimaryConstraint, kind)]), "{kind}");
    }
    for kind in ["start_on", "start_on_or_after", "start_on_or_before", "mandatory_start"] {
        assert!(passes("Has Start Constraint", &[(C::PrimaryConstraint, kind)]), "{kind}");
        assert!(passes("Has Start Constraint", &[(C::SecondaryConstraint, kind)]), "secondary {kind}");
    }
    assert!(!passes("Has Start Constraint", &[(C::PrimaryConstraint, "as_late_as_possible")]));
    assert!(passes("Level of Effort", &[(C::ActivityType, "level_of_effort")]));
    assert!(passes("Milestone", &[(C::ActivityType, "start_milestone")]) && passes("Milestone", &[(C::ActivityType, "finish_milestone")]));
    for kind in ["task_dependent", "resource_dependent", "wbs_summary"] {
        assert!(passes("Normal", &[(C::ActivityType, kind)]), "{kind}");
    }
    assert!(!passes("Normal", &[(C::ActivityType, "level_of_effort")]));
    assert!(passes("Negative Float", &[(C::TotalFloatHours, "-8")]) && !passes("Negative Float", &[(C::TotalFloatHours, "0")]));
    assert!(passes("Non What-If", &[(C::ProjectStatus, "Active")]) && !passes("Non What-If", &[(C::ProjectStatus, "What-If")]));
    // Longest Path is the standard one All-of filter: on the path and not completed.
    assert!(passes("Longest Path", &[(C::LongestPath, "Yes"), (C::Status, "in_progress")]));
    assert!(!passes("Longest Path", &[(C::LongestPath, "Yes"), (C::Status, "completed")]));
}

fn apply(s: &mut Session, v: serde_json::Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

/// A completed, B in progress, C not started with Start On or After, M a finish milestone; scheduled.
fn project() -> Session {
    let mut d = new_document("DFLT", "Default filters", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, h) in [("A", 2), ("B", 3), ("C", 4)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    s.execute(Command::UpsertTypedActivity {
        previous_id: None, id: "M".into(), name: "Done".into(), wbs: "ROOT".into(), duration_hours: 0, activity_type: "finish_milestone".into(),
    }).unwrap();
    apply(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2116-01-05 08:00","actual_finish":"2116-01-05 10:00","remaining_duration_hours":0}));
    apply(&mut s, json!({"command":"activity_progress","id":"B","status":"in_progress","actual_start":"2116-01-06 08:00","actual_finish":null,"remaining_duration_hours":2}));
    s.execute(Command::StartOnOrAfter { id: "C".into(), date: Some("2116-01-08 08:00".into()) }).unwrap();
    s.schedule().unwrap();
    s
}

fn shown(s: &Session, name: &str) -> Vec<String> {
    let layout = ActivityLayout {
        columns: vec![C::Id, C::Status, C::Critical, C::PrimaryConstraint, C::ProjectStatus],
        grouping: ActivityGrouping::None,
        active_filter: Some(key(name).into()),
..Default::default()
    };
    s.activity_report_for_layout(Some(&layout)).unwrap().rows.into_iter().map(|r| r.activity_id).collect()
}

#[test]
fn the_default_filters_select_the_activities_compat_would() {
    let s = project();
    assert_eq!(shown(&s, "Completed"), ["A"]);
    assert_eq!(shown(&s, "In Progress"), ["B"]);
    assert_eq!(shown(&s, "Not Started"), ["C", "M"]);
    assert_eq!(shown(&s, "Has Start Constraint"), ["C"]);
    assert!(shown(&s, "Has Finish Constraint").is_empty());
    assert_eq!(shown(&s, "Milestone"), ["M"]);
    assert_eq!(shown(&s, "Normal"), ["A", "B", "C"]);
    assert_eq!(shown(&s, "Non What-If").len(), 4, "a Planned project is not What-If");
    // Critical and Non-critical split the calculated activities (a completed one has no float to judge).
    let critical = shown(&s, "Critical");
    let non = shown(&s, "Non-critical");
    assert!(critical.iter().all(|id| !non.contains(id)), "{critical:?} / {non:?}");
}

#[test]
fn the_new_columns_report_reference_values() {
    let s = project();
    let layout = ActivityLayout {
        columns: vec![C::Id, C::Critical, C::PrimaryConstraint, C::SecondaryConstraint, C::ProjectStatus],
        grouping: ActivityGrouping::None,
..Default::default()
    };
    let r = s.activity_report_for_layout(Some(&layout)).unwrap();
    let cell = |id: &str, c: C| {
        let i = r.layout.columns.iter().position(|x| *x == c).unwrap();
        r.rows.iter().find(|row| row.activity_id == id).unwrap().cells[i].value.clone()
    };
    assert_eq!(cell("C", C::PrimaryConstraint).as_deref(), Some("start_on_or_after"));
    assert_eq!(cell("C", C::SecondaryConstraint), None);
    assert_eq!(cell("B", C::PrimaryConstraint), None);
    assert_eq!(cell("A", C::ProjectStatus).as_deref(), Some("Planned"));
    assert!(matches!(cell("C", C::Critical).as_deref(), Some("Yes" | "No")));
    assert_eq!(sam_domain::compat_layout::field_of(C::PrimaryConstraint), Some("cstr_type"));
    assert_eq!(sam_domain::compat_layout::column_of("cstr_type2"), Some(C::SecondaryConstraint));
}

/// User Defined filters applied from the copy the layout keeps, saved with the layout.
#[test]
fn several_selected_filters_join_by_all_or_any_and_highlight_keeps_every_row() {
    use sam_domain::layouts::{FilterCombine, FilterSelection, GLOBAL_FILTER_PREFIX};
    let s = project();
    let layout = |keys: Vec<String>, combine: FilterCombine, highlight: bool| ActivityLayout {
        columns: vec![C::Id, C::Status],
        grouping: ActivityGrouping::None,
        selection: FilterSelection { keys, combine, highlight, ..FilterSelection::default() },
..Default::default()
    };
    let ids = |l: &ActivityLayout| s.activity_report_for_layout(Some(l)).unwrap().rows.into_iter().map(|r| r.activity_id).collect::<Vec<_>>();
    let both = vec![key("Completed").to_owned(), key("In Progress").to_owned()];
    assert_eq!(ids(&layout(both.clone(), FilterCombine::Or, false)), ["A", "B"], "Any selected filter");
    assert!(ids(&layout(both.clone(), FilterCombine::And, false)).is_empty(), "All selected filters");
    let lit = layout(both, FilterCombine::Or, true);
    let report = s.activity_report_for_layout(Some(&lit)).unwrap();
    assert_eq!(report.rows.len(), 4, "Highlight keeps every activity");
    assert_eq!(report.rows.iter().filter(|r| r.highlighted).count(), 2);
    // A Global filter applies from the layout's copy; without the copy the layout is refused in words.
    let global = format!("{GLOBAL_FILTER_PREFIX}Late ones");
    let mut with_global = layout(vec![global.clone()], FilterCombine::And, false);
    assert!(with_global.validate().unwrap_err().contains("Late ones"));
    with_global.selection.snapshots.insert(global, sam_domain::layouts::milestone_filter());
    assert!(with_global.validate().is_ok());
    assert_eq!(ids(&with_global), ["M"]);
    // Saved with the layout as version 5 and read back the same.
    let text = serde_json::to_string(&with_global.migrated()).unwrap();
    let back: ActivityLayout = serde_json::from_str(&text).unwrap();
    assert_eq!(back.selection, with_global.selection);
    // An older layout has no selection.
    let older: ActivityLayout = serde_json::from_value(json!({"version": 2, "columns": ["id"], "grouping": "none", "filter": ""})).unwrap();
    assert!(older.selection.is_default());
}
