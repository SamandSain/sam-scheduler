//! The history of a project names what a person changed, and sums up what a calculation did.
use sam_commands::{Session, new_document, version_changes::{About, Part, Row, VersionChanges, between}};
use sam_domain::{privileges::{ResourceRoots, Visibility}, workspace::ProjectState};
use serde_json::{Value, json};

fn run(s: &mut Session, command: Value) { s.execute(serde_json::from_value(command).unwrap()).unwrap(); }
fn activity(s: &mut Session, id: &str, name: &str, hours: u32) {
    let previous = s.document().input.activities.iter().any(|a| a.id == id).then_some(id);
    run(s, json!({"command": "upsert_activity", "previous_id": previous, "id": id, "name": name, "wbs": "ROOT", "duration_hours": hours}));
}
fn project() -> Session {
    let mut s = Session::new(new_document("HIST", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name) in [("A1000", "Dig"), ("A1010", "Pour"), ("A1020", "Cure")] { activity(&mut s, id, name, 16); }
    run(&mut s, json!({"command": "link", "predecessor": "A1000", "successor": "A1010"}));
    run(&mut s, json!({"command": "link", "predecessor": "A1010", "successor": "A1020"}));
    s.schedule().unwrap();
    s
}
fn changes(before: &ProjectState, after: &ProjectState) -> VersionChanges { between(before.clone(), after.clone(), None).unwrap() }
fn words(changes: &VersionChanges) -> Vec<(&str, &str, &str, &str)> {
    changes.rows.iter().map(|r| (r.activity.as_str(), r.what.as_str(), r.before.as_str(), r.after.as_str())).collect()
}
fn names(changes: &VersionChanges) -> Vec<&str> { changes.parts.iter().map(|part| part.name.as_str()).collect() }

#[test]
fn what_a_person_changed_is_named_and_new_dates_are_counted() {
    let mut s = project();
    let before = s.state().clone();
    assert!(changes(&before, &before).is_empty(), "nothing changed, nothing is said");

    activity(&mut s, "A1000", "Dig the trench", 40);
    let edited = s.state().clone();
    let first = changes(&before, &edited);
    assert_eq!(words(&first), [("A1000", "Activity Name", "Dig", "Dig the trench"), ("A1000", "Original Duration", "16 h", "40 h")]);
    assert_eq!(first.total, 2);
    assert_eq!((first.scheduled, first.moved, &first.finish), (false, 0, &None), "a change without Schedule moves nothing");

    // Schedule alone: the dates of all three and the finish, in one line and no rows. The version before it has no dates,
    // so they are compared with those of the last version that had some.
    s.schedule().unwrap();
    let second = between(edited, s.state().clone(), before.calculation.as_ref()).unwrap();
    assert!(second.rows.is_empty() && second.parts.is_empty(), "{second:?}");
    assert_eq!((second.scheduled, second.moved), (true, 3));
    let (was, is) = second.finish.clone().expect("the finish moved");
    assert!(is > was, "{was} {is}");
    // Both at once.
    let both = changes(&before, s.state());
    assert_eq!((both.moved, &both.finish, &both.rows), (3, &second.finish, &first.rows));
    // The first Schedule there is moves nothing, and is still said.
    let mut never = before.clone();
    never.calculation = None;
    let scheduled = changes(&never, &before);
    assert!(scheduled.scheduled && scheduled.moved == 0 && !scheduled.is_empty(), "{scheduled:?}");
}

#[test]
fn added_and_deleted_activities_relationships_and_other_parts() {
    let mut s = project();
    let before = s.state().clone();
    activity(&mut s, "A1030", "Strip", 8);
    run(&mut s, json!({"command": "link", "predecessor": "A1020", "successor": "A1030"}));
    let mut other = s.state().clone();
    other.document.wbs_names.insert("ROOT".into(), "All works".into());
    let grown = changes(&before, &other);
    assert!(grown.rows.iter().any(|r| r.activity == "A1030" && r.name == "Strip" && r.what == "Added"), "{:?}", grown.rows);
    assert_eq!(names(&grown), ["WBS"]);
    let back = changes(s.state(), &before);
    assert!(back.rows.iter().any(|r| r.activity == "A1030" && r.what == "Deleted"));
    // A relationship is one row, with the activity it leads to.
    let mut linked = s.state().clone();
    linked.document.input.relationships.retain(|r| r.successor != "A1020");
    assert_eq!(words(&changes(s.state(), &linked)).iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), [("A1020", "Predecessors")]);
}

#[test]
fn details_read_in_words() {
    let before = project().state().clone();
    let mut after = before.clone();
    let dig = &mut after.document.input.activities[0];
    dig.constraints = vec![json!({"kind": "sam_start_on_or_after_v1", "date": "2027-01-05 08:00"})];
    dig.leveling_priority = sam_domain::schedule::LevelingPriority::High;
    dig.suspend_date = Some("2027-01-06 08:00".into());
    after.document.input.project.data_date = "2027-01-05 08:00".into();
    assert_eq!(words(&changes(&before, &after)), [
        ("", "Data Date", "2027-01-04 08:00", "2027-01-05 08:00"),
        ("A1000", "Constraints", "", "Start On or After 2027-01-05 08:00"),
        ("A1000", "Leveling Priority", "Normal", "High"),
        ("A1000", "Suspend Date", "", "2027-01-06 08:00"),
    ]);
    after.document.input.project.id = "HIST-2".into();
    assert_eq!(words(&changes(&before, &after))[0], ("", "Project ID", "HIST", "HIST-2"));
}

#[test]
fn costs_and_resources_are_left_out_for_somebody_who_may_not_see_them() {
    let row = |what: &str, about| Row { activity: "A".into(), name: "Dig".into(), what: what.into(), before: "1".into(), after: "2".into(), about };
    let part = |name: &str, about| Part { name: name.into(), about };
    let all = VersionChanges {
        rows: vec![row("Original Duration", None), row("Expenses", Some(About::Costs)), row("Resource Assignments", Some(About::Resources))], total: 3,
        parts: vec![part("WBS", None), part("Budget and funding", Some(About::Costs)), part("Resources", Some(About::Resources))], ..Default::default()
    };
    let shown = |sees: Visibility| {
        let seen = all.clone().seen_by(&sees);
        assert_eq!(seen.total, seen.rows.len());
        (seen.rows.iter().map(|r| r.what.clone()).collect::<Vec<_>>().join(", "), names(&seen).join(", "))
    };
    assert_eq!(all.clone().seen_by(&Visibility::full()), all);
    assert_eq!(shown(Visibility { costs: false, ..Visibility::full() }), ("Original Duration, Resource Assignments".into(), "WBS, Resources".into()));
    assert_eq!(shown(Visibility { resources: false, ..Visibility::full() }), ("Original Duration, Expenses".into(), "WBS, Budget and funding".into()));
    let some = Visibility { roots: ResourceRoots::Only(["R1".to_owned()].into()), ..Visibility::full() };
    assert_eq!(shown(some).1, "WBS, Budget and funding", "a row names resources of others too");

    // The rows of a real change say what they are about.
    let before = project().state().clone();
    let mut after = before.clone();
    let expense = |actual: Value| json!({"kind": "sam_activity_expense_v1", "id": "X1", "activity_id": "A1000", "name": "Crane", "vendor": "", "planned_units": "2", "price_per_unit": {"currency": "CAD", "amount": "500"}, "actual_cost": actual, "remaining_cost": null});
    after.document.activity_expenses = vec![expense(Value::Null)];
    after.document.input.activities[0].resources = vec![json!({"kind": "sam_resource_assignment_v1", "resource_id": "R1", "planned_units_hours": "8", "remaining_units_hours": "8"})];
    after.document.finance = vec![json!({"budget": "1000"})];
    let whole = changes(&before, &after);
    assert_eq!(whole.rows.iter().map(|r| (r.what.as_str(), r.about)).collect::<Vec<_>>(), [("Resource Assignments", Some(About::Resources)), ("Expenses", Some(About::Costs))]);
    assert_eq!(names(&whole), ["Budget and funding"]);
    assert_eq!(whole.rows[1].after, "X1 Crane, 2 units at 500 CAD");
    // A cost that was filled in later, and what an assignment holds beside its units.
    let mut later = after.clone();
    later.document.activity_expenses = vec![expense(json!({"currency": "CAD", "amount": "120"}))];
    later.document.input.activities[0].resources[0]["role_id"] = json!("OPERATOR");
    let costs = changes(&after, &later);
    assert_eq!(words(&costs), [("A1000", "Expenses", "X1 Crane, 2 units at 500 CAD", "X1 Crane, 2 units at 500 CAD, actual 120 CAD")]);
    assert_eq!(costs.parts, [part("Resource assignments", Some(About::Resources))]);
    let without = serde_json::to_string(&whole.seen_by(&Visibility { costs: false, resources: false, ..Visibility::full() })).unwrap();
    assert!(!without.contains("500") && !without.contains("R1") && !without.contains("Budget"), "{without}");
}
