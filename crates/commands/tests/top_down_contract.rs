//! end of the whole build. The per-resource estimate figures are SAM's own rule; the window's figures (below) say
//! where each comes from.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document, top_down as commands};
use sam_domain::top_down::{self, Line, Plan};
use sam_domain::workspace::ProjectDocument;
use serde_json::{Value, json};

fn run(s: &mut Session, v: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, v)
}

/// ROOT > W1 (A1, A2), W2 (A3); every activity 8 hours; resources CREW and PUMP (labor, nonlabor).
fn setup() -> Session {
    let mut s = Session::new(new_document("TD-DEV", "Top down", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, parent) in [("W1", "ROOT"), ("W2", "ROOT")] {
        run(&mut s, json!({"command":"add_wbs","id":id,"name":id,"parent":parent})).unwrap();
    }
    for (id, wbs) in [("A1", "W1"), ("A2", "W1"), ("A3", "W2")] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":wbs,"duration_hours":8})).unwrap();
    }
    run(&mut s, json!({"command":"add_resource","id":"CREW","name":"Crew","resource_type":"labor"})).unwrap();
    run(&mut s, json!({"command":"add_resource","id":"PUMP","name":"Pump","resource_type":"nonlabor"})).unwrap();
    s
}

fn op(s: &mut Session, operation: Value) -> Result<(), String> {
    run(s, json!({"command":"top_down","op":operation}))
}

fn lines(total: &str) -> Vec<Line> {
    vec![Line { resource_id: "CREW".into(), units_hours: total.into() }]
}

fn plan(doc: &ProjectDocument, scope: &str, total: &str) -> Plan {
    top_down::plan(doc, scope, &lines(total)).unwrap()
}

fn units(p: &Plan, activity: &str) -> Option<String> {
    p.rows.iter().find(|r| r.activity_id == activity && r.resource_id == "CREW").map(|r| r.units_hours.clone())
}

fn sum(p: &Plan) -> u128 {
    p.rows.iter().map(|r| top_down::parse_units(&r.units_hours).unwrap()).sum()
}

#[test]
fn equal_weights_split_evenly_and_the_leftover_cent_goes_to_the_first_peer() {
    let s = setup();
    // ROOT splits between W1 and W2 (weight 1 each); W1 splits between A1 and A2.
    let p = plan(s.document(), "ROOT", "10.00");
    assert_eq!(units(&p, "A3").as_deref(), Some("5.00"));
    assert_eq!(units(&p, "A1").as_deref(), Some("2.50"));
    assert_eq!(units(&p, "A2").as_deref(), Some("2.50"));
    let three = plan(s.document(), "W1", "0.01");
    assert_eq!(sum(&three), 1, "a single cent still adds back exactly");
    assert_eq!(units(&three, "A1").as_deref(), Some("0.01"));
    assert_eq!(units(&three, "A2").as_deref(), Some("0.00"));
}

#[test]
fn shares_always_add_back_to_the_total() {
    let mut s = setup();
    op(&mut s, json!({"operation":"set_wbs_weight","id":"W1","weight":"2.3333"})).unwrap();
    op(&mut s, json!({"operation":"set_activity_weight","id":"A2","weight":"0.7"})).unwrap();
    for total in ["0.00", "0.01", "1.00", "99.99", "1234567.89"] {
        let p = plan(s.document(), "ROOT", total);
        assert_eq!(sum(&p), top_down::parse_units(total).unwrap(), "total {total}");
    }
}

#[test]
fn weights_set_the_split_at_wbs_and_activity_level() {
    let mut s = setup();
    op(&mut s, json!({"operation":"set_wbs_weight","id":"W1","weight":"3"})).unwrap();
    op(&mut s, json!({"operation":"set_activity_weight","id":"A2","weight":"3"})).unwrap();
    let p = plan(s.document(), "ROOT", "100.00");
    assert_eq!(units(&p, "A3").as_deref(), Some("25.00"));
    assert_eq!(units(&p, "A1").as_deref(), Some("18.75"));
    assert_eq!(units(&p, "A2").as_deref(), Some("56.25"));
    let w1 = p.wbs_rows.iter().find(|r| r.wbs_id == "W1").unwrap();
    assert_eq!(w1.units_hours, "75.00");
    // The scope element is allotted the whole total whatever its own weight.
    assert_eq!(p.wbs_rows.iter().find(|r| r.wbs_id == "ROOT").unwrap().units_hours, "100.00");
}

#[test]
fn a_weight_of_one_is_stored_as_the_default_and_a_reset_removes_it() {
    let mut s = setup();
    op(&mut s, json!({"operation":"set_wbs_weight","id":"W1","weight":"1"})).unwrap();
    assert!(s.document().top_down.is_empty());
    op(&mut s, json!({"operation":"set_wbs_weight","id":"W1","weight":"2"})).unwrap();
    assert_eq!(s.document().top_down.len(), 1);
    op(&mut s, json!({"operation":"set_wbs_weight","id":"W1","weight":null})).unwrap();
    assert!(s.document().top_down.is_empty());
}

#[test]
fn a_zero_weight_activity_receives_nothing_and_is_listed() {
    let mut s = setup();
    op(&mut s, json!({"operation":"set_activity_weight","id":"A1","weight":"0"})).unwrap();
    let p = plan(s.document(), "W1", "10.00");
    assert_eq!(units(&p, "A1"), None);
    assert_eq!(units(&p, "A2").as_deref(), Some("10.00"));
    assert!(p.skipped.iter().any(|k| k.activity_id == "A1" && k.reason == "Estimation weight 0"));
}

#[test]
fn completed_activities_and_milestones_are_skipped_and_the_rest_share_their_units() {
    let s = setup();
    let mut doc = s.document().clone();
    doc.input.activities.iter_mut().find(|a| a.id == "A1").unwrap().status = "completed".into();
    let p = plan(&doc, "W1", "10.00");
    assert_eq!(units(&p, "A1"), None);
    assert_eq!(units(&p, "A2").as_deref(), Some("10.00"));
    assert!(p.skipped.iter().any(|k| k.activity_id == "A1" && k.reason == "Completed"));
    doc.input.activities.iter_mut().find(|a| a.id == "A2").unwrap().activity_type = "finish_milestone".into();
    let p = plan(&doc, "W1", "10.00");
    assert!(p.rows.is_empty());
    assert_eq!(p.unplaced.len(), 1, "nothing can take the units, so the element reports them");
    assert_eq!(p.unplaced[0].units_hours, "10.00");
}

#[test]
fn a_scope_below_the_root_only_reaches_its_own_activities() {
    let s = setup();
    let p = plan(s.document(), "W2", "7.00");
    assert_eq!(units(&p, "A3").as_deref(), Some("7.00"));
    assert_eq!(units(&p, "A1"), None);
}

#[test]
fn bad_input_is_refused_with_nothing_written() {
    let mut s = setup();
    let before = json!(s.state());
    let revision = s.revision();
    for (scope, resource, units) in [
        ("NOPE", "CREW", "1.00"),
        ("ROOT", "GHOST", "1.00"),
        ("ROOT", "CREW", "1.005"),
        ("ROOT", "CREW", "-1"),
        ("ROOT", "CREW", "1e2"),
        ("ROOT", "CREW", ""),
    ] {
        let r = op(&mut s, json!({"operation":"apply","scope_wbs":scope,"lines":[{"resource_id":resource,"units_hours":units}]}));
        assert!(r.is_err(), "{scope} {resource} {units}");
    }
    let twice = json!({"operation":"apply","scope_wbs":"ROOT","lines":[{"resource_id":"CREW","units_hours":"1"},{"resource_id":"CREW","units_hours":"2"}]});
    assert!(op(&mut s, twice).is_err());
    assert!(op(&mut s, json!({"operation":"set_wbs_weight","id":"W1","weight":"-1"})).is_err());
    assert!(op(&mut s, json!({"operation":"set_wbs_weight","id":"GHOST","weight":"2"})).is_err());
    assert!(op(&mut s, json!({"operation":"set_activity_weight","id":"GHOST","weight":"2"})).is_err());
    assert_eq!(json!(s.state()), before);
    assert_eq!(s.revision(), revision);
    // The setup itself is reviewed (Preview and Confirm), so Undo may hold it; the refusals add nothing (state above).
}

#[test]
fn apply_creates_assignments_with_planned_equal_remaining_and_undo_restores() {
    let mut s = setup();
    let before = json!(s.state());
    op(&mut s, json!({"operation":"apply","scope_wbs":"ROOT","lines":[{"resource_id":"CREW","units_hours":"30.00"},{"resource_id":"PUMP","units_hours":"3.00"}]})).unwrap();
    let a = |id: &str| s.document().input.activities.iter().find(|a| a.id == id).unwrap().resources.clone();
    let a3 = a("A3");
    assert_eq!(a3.len(), 2);
    let crew = a3.iter().find(|v| v["resource_id"] == "CREW").unwrap();
    assert_eq!(crew["planned_units_hours"], "15.00");
    assert_eq!(crew["remaining_units_hours"], "15.00");
    assert_eq!(crew["kind"], "sam_resource_assignment_v1");
    assert!(crew.get("actual_units_hours").is_none());
    assert_eq!(a("A1").iter().find(|v| v["resource_id"] == "PUMP").unwrap()["planned_units_hours"], "0.75");
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
}

#[test]
fn apply_updates_an_existing_assignment_and_leaves_other_resources_alone() {
    let mut s = setup();
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A3","resource_id":"CREW","planned_units_hours":"4.00","remaining_units_hours":"4.00"})).unwrap();
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A3","resource_id":"PUMP","planned_units_hours":"9.00","remaining_units_hours":"9.00"})).unwrap();
    op(&mut s, json!({"operation":"apply","scope_wbs":"W2","lines":[{"resource_id":"CREW","units_hours":"12.50"}]})).unwrap();
    let a3 = &s.document().input.activities.iter().find(|a| a.id == "A3").unwrap().resources;
    assert_eq!(a3.len(), 2);
    let crew = a3.iter().find(|v| v["resource_id"] == "CREW").unwrap();
    assert_eq!((crew["planned_units_hours"].as_str(), crew["remaining_units_hours"].as_str()), (Some("12.50"), Some("12.50")));
    let pump = a3.iter().find(|v| v["resource_id"] == "PUMP").unwrap();
    assert_eq!(pump["remaining_units_hours"], "9.00");
}

#[test]
fn a_saved_estimate_keeps_its_rows_and_applies_them_after_the_weights_change() {
    let mut s = setup();
    op(&mut s, json!({"operation":"save_estimate","id":"E1","name":"First","scope_wbs":"ROOT","lines":[{"resource_id":"CREW","units_hours":"10.00"}],"replace":false})).unwrap();
    assert!(op(&mut s, json!({"operation":"save_estimate","id":"E1","name":"Again","scope_wbs":"ROOT","lines":[{"resource_id":"CREW","units_hours":"10.00"}],"replace":false})).is_err());
    op(&mut s, json!({"operation":"set_wbs_weight","id":"W2","weight":"9"})).unwrap();
    op(&mut s, json!({"operation":"apply_saved","id":"E1"})).unwrap();
    let rows = |id: &str| s.document().input.activities.iter().find(|a| a.id == id).unwrap().resources.clone();
    assert_eq!(rows("A3")[0]["remaining_units_hours"], "5.00", "saved rows, not the new weights");
    op(&mut s, json!({"operation":"remove_estimate","id":"E1"})).unwrap();
    assert!(op(&mut s, json!({"operation":"apply_saved","id":"E1"})).is_err());
}

#[test]
fn a_saved_row_for_an_activity_that_completed_since_is_skipped() {
    let s = setup();
    let rows = plan(s.document(), "ROOT", "10.00").rows;
    let mut doc = s.document().clone();
    doc.input.activities.iter_mut().find(|a| a.id == "A3").unwrap().status = "completed".into();
    let applied = commands::apply_rows(&mut doc, &rows).unwrap();
    assert_eq!(applied.created, 2);
    assert_eq!(applied.skipped.len(), 1);
    assert_eq!(applied.skipped[0].activity_id, "A3");
    assert!(doc.input.activities.iter().find(|a| a.id == "A3").unwrap().resources.is_empty());
}

#[test]
fn a_retained_source_document_is_refused() {
    let s = setup();
    let mut doc = s.document().clone();
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf-8".into(), sha256: String::new(), bytes: Vec::new() });
    assert!(commands::apply(&mut doc, top_down::Op::SetWbsWeight { id: "W1".into(), weight: Some("2".into()) }).is_err());
}

#[test]
fn a_material_resource_is_refused() {
    let mut s = setup();
    run(&mut s, json!({"command":"add_resource","id":"SAND","name":"Sand","resource_type":"material"})).unwrap();
    let r = op(&mut s, json!({"operation":"apply","scope_wbs":"ROOT","lines":[{"resource_id":"SAND","units_hours":"5.00"}]}));
    assert!(r.unwrap_err().contains("Material"));
}

// ---- The standard Top Down Estimation window. Written in the build phase, run once at
// 7 activities, 136 units); the adjustment follows the standard help example (400 units + 50 % = 600); the function point
// arithmetic follows the standard Function Point Estimation help (UFP x (0.65 + 0.01 x TDI) x Average Productivity).

use sam_domain::top_down::{EstimateInput, FunctionPoints, Method, Summary, UnitKind};

fn assign(s: &mut Session, activity: &str, resource: &str, units: &str) {
    run(s, json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":resource,"planned_units_hours":units,"remaining_units_hours":units})).unwrap();
}

fn estimate(scope: &str, units: &str) -> EstimateInput {
    EstimateInput { scope_wbs: scope.into(), estimated_units: units.into(), ..EstimateInput::default() }
}

/// (Remaining, Planned) units of the activity's assignment of the resource.
fn remaining(s: &Session, activity: &str, resource: &str) -> (String, String) {
    let a = s.document().input.activities.iter().find(|a| a.id == activity).unwrap();
    let v = a.resources.iter().find(|v| v["resource_id"] == resource).unwrap();
    (v["remaining_units_hours"].as_str().unwrap().to_owned(), v["planned_units_hours"].as_str().unwrap().to_owned())
}

#[test]
fn the_window_counts_the_not_completed_activities_and_their_remaining_units_in_scope() {
    let mut s = setup();
    assign(&mut s, "A1", "CREW", "8.00");
    assign(&mut s, "A2", "CREW", "48.00");
    assign(&mut s, "A3", "PUMP", "5.00");
    let mut doc = s.document().clone();
    let mut milestone = doc.input.activities[0].clone();
    milestone.id = "M1".into();
    milestone.wbs = "W2".into();
    milestone.activity_type = "finish_milestone".into();
    milestone.resources.clear();
    let mut done = doc.input.activities[0].clone();
    done.id = "C1".into();
    done.status = "completed".into();
    doc.input.activities.extend([milestone, done]);
    // Labor, the project's element, no resource: A1, A2 and A3 count (A3 has no labor), the milestone and the
    // completed activity do not; Current Units are the remaining labor units 8 + 48.
    assert_eq!(top_down::summary(&doc, &estimate("ROOT", "0")).unwrap(), Summary { total_activities: 3, current_units: 5_600 });
    let nonlabor = EstimateInput { kind: UnitKind::Nonlabor, ..estimate("ROOT", "0") };
    assert_eq!(top_down::summary(&doc, &nonlabor).unwrap(), Summary { total_activities: 3, current_units: 500 });
    // A resource chosen: only the activities assigned it.
    let crew = EstimateInput { resource_id: Some("CREW".into()), ..estimate("ROOT", "0") };
    assert_eq!(top_down::summary(&doc, &crew).unwrap(), Summary { total_activities: 2, current_units: 5_600 });
    assert_eq!(top_down::summary(&doc, &estimate("W2", "0")).unwrap(), Summary { total_activities: 1, current_units: 0 });
    // A resource of the other kind is refused.
    let wrong = EstimateInput { resource_id: Some("PUMP".into()), ..estimate("ROOT", "0") };
    assert!(top_down::summary(&doc, &wrong).is_err());
}

#[test]
fn apply_spreads_the_adjusted_units_by_weight_and_then_by_remaining_units() {
    let mut s = setup();
    run(&mut s, json!({"command":"add_resource","id":"MASON","name":"Mason","resource_type":"labor"})).unwrap();
    assign(&mut s, "A1", "CREW", "8.00");
    assign(&mut s, "A2", "CREW", "48.00");
    assign(&mut s, "A3", "CREW", "4.00");
    assign(&mut s, "A3", "MASON", "12.00");
    assign(&mut s, "A3", "PUMP", "5.00");
    let before = json!(s.state());
    let input = json!({"scope_wbs":"ROOT","kind":"labor","method":"prior_experience","estimated_units":"400","adjustment_percent":"50"});
    op(&mut s, json!({"operation":"apply_estimate","input":input})).unwrap();
    // 600 units: ROOT gives W1 and W2 300 each (weight 1); W1 gives A1 and A2 150 each; A3's 300 is split by its
    // remaining labor units 4: 12. Nonlabor is untouched; Not Started activities get planned = remaining.
    assert_eq!(remaining(&s, "A1", "CREW"), ("150.00".into(), "150.00".into()));
    assert_eq!(remaining(&s, "A2", "CREW"), ("150.00".into(), "150.00".into()));
    assert_eq!(remaining(&s, "A3", "CREW").0, "75.00");
    assert_eq!(remaining(&s, "A3", "MASON").0, "225.00");
    assert_eq!(remaining(&s, "A3", "PUMP").0, "5.00");
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
}

#[test]
fn apply_reaches_only_the_assignments_in_scope_and_adds_none() {
    let mut s = setup();
    assign(&mut s, "A1", "CREW", "8.00");
    let input = EstimateInput { resource_id: Some("CREW".into()), ..estimate("W1", "20") };
    let plan = top_down::plan_estimate(s.document(), &input).unwrap();
    assert_eq!(plan.rows.len(), 1);
    assert!(plan.skipped.iter().any(|k| k.activity_id == "A2" && k.reason == "Not assigned CREW"));
    op(&mut s, json!({"operation":"apply_estimate","input":serde_json::to_value(&input).unwrap()})).unwrap();
    assert_eq!(remaining(&s, "A1", "CREW").0, "20.00");
    assert!(s.document().input.activities.iter().find(|a| a.id == "A2").unwrap().resources.is_empty());
    // Labor with no labor assignment anywhere under W2: nothing can take the units.
    let none = top_down::plan_estimate(s.document(), &estimate("W2", "10")).unwrap();
    assert!(none.rows.is_empty());
    assert_eq!(none.unplaced.len(), 1);
}

#[test]
fn the_adjustment_adds_or_takes_a_percent_of_the_estimate() {
    let with = |percent: Option<&str>| EstimateInput { adjustment_percent: percent.map(str::to_owned), ..estimate("ROOT", "400") }.adjusted_units();
    assert_eq!(with(None), Ok(40_000));
    assert_eq!(with(Some("50")), Ok(60_000), "The standard example");
    assert_eq!(with(Some("-25")), Ok(30_000));
    assert_eq!(with(Some("-100")), Ok(0));
    assert_eq!(with(Some("12.5")), Ok(45_000));
    assert!(with(Some("-101")).is_err());
    assert!(with(Some("1.005")).is_err());
    assert!(with(Some("5%")).is_err());
}

#[test]
fn function_points_give_the_estimated_units() {
    // td-function-points); a person month is the Admin Preferences Hours/Month (172 in a new database).
    let points = |ufp: &str, tdi: &str, productivity: &str| FunctionPoints {
        unadjusted_count: ufp.into(),
        total_degree_of_influence: tdi.into(),
        average_productivity: productivity.into(),
..FunctionPoints::default()
    };
    let p = points("100", "35", "2.5");
    assert_eq!(p.final_count(), Ok(10_000), "100 x (0.65 + 0.35)");
    assert_eq!(p.estimated_units(), Ok(688_000), "100 / 2.5 = 40 person months x 172 h");
    let p = points("120", "20", "1.5");
    assert_eq!(p.final_count(), Ok(10_200), "120 x 0.85 = 102");
    assert_eq!(p.estimated_units(), Ok(1_169_600), "102 / 1.5 = 68 person months x 172 h");
    assert_eq!(FunctionPoints { hours_per_month_tenths: 1_600, ..points("100", "35", "2.5") }.estimated_units(), Ok(640_000));
    assert_eq!(points("100", "35", "0").estimated_units(), Ok(0), "no productivity yet: 0, as the window opens");
    assert!(points("100", "71", "1").estimated_units().is_err(), "TDI is 0 to 70");
    assert!(points("-1", "0", "1").estimated_units().is_err());
    let input = EstimateInput { method: Method::FunctionPoint, function_points: Some(points("100", "35", "2.5")), ..estimate("ROOT", "0") };
    assert_eq!(input.method_units(), Ok(688_000), "Function Point: the Prior Experience units are not used");
    let missing = EstimateInput { method: Method::FunctionPoint, ..estimate("ROOT", "0") };
    assert!(missing.method_units().is_err());
    // The Data & Transactions count (ILF, EIF, EI, EO, EQ x Low, Average, High) and the 14 characteristics.
    assert_eq!(top_down::unadjusted_count(&[[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0], [2, 0, 0]]), 7 + 7 + 6 + 2 * 3);
    assert_eq!(top_down::degree_of_influence(&[5; 14]), Ok(70));
    assert_eq!(top_down::degree_of_influence(&[top_down::DEFAULT_RATING; 14]), Ok(42), "The standard behaviour opens every characteristic at 3");
    let mut ratings = [0u8; 14];
    ratings[3] = 6;
    assert!(top_down::degree_of_influence(&ratings).is_err());
}

#[test]
fn save_as_keeps_the_estimate_and_history_applies_it_again() {
    let mut s = setup();
    assign(&mut s, "A1", "CREW", "8.00");
    assign(&mut s, "A3", "CREW", "8.00");
    let input = serde_json::to_value(estimate("ROOT", "40")).unwrap();
    op(&mut s, json!({"operation":"save_estimate_as","name":" Plan A ","notes":"Two crews","input":input,"date":"2026-11-23 19:30"})).unwrap();
    op(&mut s, json!({"operation":"save_estimate_as","name":"Plan B","input":input,"date":"2026-11-23 19:31"})).unwrap();
    let history = commands::store(s.document()).unwrap().history;
    assert_eq!(history.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    assert_eq!((history[0].name.as_str(), history[0].notes.as_str(), history[0].total_activities, history[0].applied), ("Plan A", "Two crews", 3, false));
    // Saving writes no assignment.
    assert_eq!(remaining(&s, "A1", "CREW").0, "8.00");
    let before_apply = json!(s.state());
    op(&mut s, json!({"operation":"apply_history","id":"1","date":"2026-11-24 08:00"})).unwrap();
    // 40 units: W1 and W2 20 each; A1 is W1's only CREW assignment (A2 has none), A3 is W2's.
    assert_eq!(remaining(&s, "A1", "CREW").0, "20.00");
    assert_eq!(remaining(&s, "A3", "CREW").0, "20.00");
    let history = commands::store(s.document()).unwrap().history;
    assert!(history[0].applied);
    assert_eq!(history[0].date, "2026-11-24 08:00");
    assert!(s.undo());
    assert_eq!(json!(s.state()), before_apply, "one Undo takes back the units and the history entry's date together");
    op(&mut s, json!({"operation":"remove_history","id":"2"})).unwrap();
    assert_eq!(commands::store(s.document()).unwrap().history.len(), 1);
    assert!(op(&mut s, json!({"operation":"remove_history","id":"2"})).is_err());
    assert!(op(&mut s, json!({"operation":"apply_history","id":"9","date":"2026-11-24 08:00"})).is_err());
    // A save after a delete takes the key after the largest one kept.
    op(&mut s, json!({"operation":"save_estimate_as","name":"Plan C","input":input,"date":"2026-11-24 09:00"})).unwrap();
    assert_eq!(commands::store(s.document()).unwrap().history.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(), ["1", "2"]);
}

#[test]
fn save_as_refuses_a_bad_name_date_or_value_with_nothing_written() {
    let mut s = setup();
    let before = json!(s.state());
    let good = serde_json::to_value(estimate("ROOT", "40")).unwrap();
    let long = "x".repeat(121);
    for (name, date, input) in [
        ("", "2026-11-23 19:30", good.clone()),
        (long.as_str(), "2026-11-23 19:30", good.clone()),
        ("Plan", "2026-13-01 00:00", good.clone()),
        ("Plan", "23/11/2026", good.clone()),
        ("Plan", "2026-11-23 19:30", serde_json::to_value(estimate("GHOST", "40")).unwrap()),
        ("Plan", "2026-11-23 19:30", serde_json::to_value(estimate("ROOT", "-4")).unwrap()),
        ("Plan", "2026-11-23 19:30", serde_json::to_value(EstimateInput { resource_id: Some("PUMP".into()), ..estimate("ROOT", "4") }).unwrap()),
    ] {
        assert!(op(&mut s, json!({"operation":"save_estimate_as","name":name,"input":input,"date":date})).is_err(), "{name:?} {date}");
    }
    assert!(op(&mut s, json!({"operation":"save_estimate_as","name":"Plan","notes":"n".repeat(4001),"input":good,"date":"2026-11-23 19:30"})).is_err());
    assert_eq!(json!(s.state()), before);
}

#[test]
fn the_window_apply_and_history_apply_are_reviewed_shared_writes() {
    use sam_commands::top_down_network::writes_assignments;
    use top_down::Op;
    assert!(writes_assignments(&Op::ApplyEstimate { input: estimate("ROOT", "1") }));
    assert!(writes_assignments(&Op::ApplyHistory { id: "1".into(), date: "2026-11-23 19:30".into() }));
    assert!(!writes_assignments(&Op::SaveEstimateAs { name: "P".into(), notes: String::new(), input: estimate("ROOT", "1"), date: "2026-11-23 19:30".into() }));
    assert!(!writes_assignments(&Op::RemoveHistory { id: "1".into() }));
}

#[test]
fn a_saved_estimate_follows_a_renamed_wbs_code_and_resource_id() {
    let mut s = setup();
    let input = serde_json::to_value(EstimateInput { resource_id: Some("CREW".into()), ..estimate("W1", "8") }).unwrap();
    op(&mut s, json!({"operation":"save_estimate_as","name":"Plan","input":input,"date":"2026-11-23 19:30"})).unwrap();
    run(&mut s, json!({"command":"rename_wbs_code","id":"W1","new_id":"W1X"})).unwrap();
    run(&mut s, json!({"command":"rename_resource","id":"CREW","new_id":"CREWX"})).unwrap();
    let saved = &commands::store(s.document()).unwrap().history[0];
    assert_eq!(saved.input.scope_wbs, "W1X");
    assert_eq!(saved.input.resource_id.as_deref(), Some("CREWX"));
}
