#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, activity_summary::{activity_summary, percent}, new_document};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}

/// A (8 h) -> B (16 h); labor L at CAD 2.5/h on A and B; nonlabor N unpriced on A.
fn project() -> Session {
    let mut s = Session::new(new_document("AS", "Activity summary", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, h) in [("A", 8), ("B", 16)] {
        command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    command(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
    command(&mut s, json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"}));
    command(&mut s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2.5"}}));
    command(&mut s, json!({"command":"add_resource","id":"N","name":"Pump","resource_type":"nonlabor"}));
    for (a, r, h) in [("A", "L", "8"), ("B", "L", "16"), ("A", "N", "4")] {
        command(&mut s, json!({"command":"add_resource_assignment","activity_id":a,"resource_id":r,"planned_units_hours":h,"remaining_units_hours":h}));
    }
    s
}

#[test]
fn percent_complete_is_exact_and_truncated() {
    assert_eq!(percent("6", "7").as_deref(), Some("85.71"));
    assert_eq!(percent("8", "8").as_deref(), Some("100.00"));
    assert_eq!(percent("1", "0"), None);
}

#[test]
fn units_cost_and_dates_for_a_scheduled_activity() {
    let mut s = project();
    s.schedule().unwrap();
    let a = activity_summary(&s, "A").unwrap();
    let labor = &a.units[0];
    assert_eq!(labor.label, "Labor (h)");
    assert_eq!((labor.budgeted.as_deref(), labor.actual.as_deref(), labor.remaining.as_deref()), (Some("8"), Some("0"), Some("8")));
    assert_eq!((labor.at_completion.as_deref(), labor.variance.as_deref(), labor.percent_complete.as_deref()), (Some("8"), Some("0"), Some("0.00")));
    assert_eq!(a.units[1].budgeted.as_deref(), Some("4"), "nonlabor hours are their own row");
    let resources = a.cost.iter().find(|r| r.label == "Resources").unwrap();
    // The Pump has no price, so its cost is unknown and the Resources total is not given (a sum is never shown over
    // an unknown item).
    assert!(resources.budgeted.is_none(), "{resources:?}");
    let current = a.dates.iter().find(|d| d.label == "Current").unwrap();
    let early = a.dates.iter().find(|d| d.label == "Calculated early").unwrap();
    assert!(early.start.is_some() && early.finish.is_some());
    assert_eq!(current.start, early.start, "an unstarted activity's current dates are its early dates");
    assert!(a.dates.iter().find(|d| d.label == "Actual").unwrap().start.is_none());
    assert!(a.dates.iter().find(|d| d.label == "Original").unwrap().start.is_none(), "no baseline assigned");
    assert!(a.notes.iter().any(|n| n.contains("Original dates")));
}

#[test]
fn selection_changes_and_reopening_give_the_same_values() {
    let mut s = project();
    s.schedule().unwrap();
    let first = activity_summary(&s, "B").unwrap();
    let _other = activity_summary(&s, "A").unwrap();
    assert_eq!(activity_summary(&s, "B").unwrap(), first, "the values depend only on the saved inputs and calculation");
    assert_eq!(first.units[0].budgeted.as_deref(), Some("16"));
}

#[test]
fn unscheduled_dates_are_unknown_and_unknown_activity_is_refused() {
    let s = project();
    let a = activity_summary(&s, "A").unwrap();
    assert!(a.dates.iter().find(|d| d.label == "Calculated early").unwrap().start.is_none());
    assert!(a.notes.iter().any(|n| n.contains("run Schedule")));
    assert!(activity_summary(&s, "NOPE").is_err());
}
