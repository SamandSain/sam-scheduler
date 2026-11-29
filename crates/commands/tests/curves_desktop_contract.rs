//! CURVES-DESKTOP: the standalone desktop saves and removes curve dictionary entries through Review Changes
//! (`route_for_review` / `apply_review_preview`) with distribution authority for curve templates only.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, ReviewRoute, Session, new_document};
use sam_domain::{resource_distribution::CurveRequest, usage_grid::Timescale};
use serde_json::{Value, json};
fn setup() -> Session {
    let mut s = Session::new(new_document("CURVE-DESK", "Curves", "2030-01-07 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":24}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"24","remaining_units_hours":"12"}),
    ] {
        reviewed_seed::run(&mut s, v);
    }
    s.schedule().unwrap();
    s
}
fn command(v: Value) -> Command { serde_json::from_value(v).unwrap() }
fn save(id: &str, weights: Vec<u32>, replace: bool) -> Command {
    command(json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":id,"name":id,"weights":weights},"replace":replace}}))
}
fn review(s: &mut Session, c: Command) {
    match s.route_for_review(c).unwrap() {
        ReviewRoute::Review(p) => s.apply_review_preview(p).unwrap(),
        ReviewRoute::Direct => panic!("a curve template change must be reviewed"),
    }
}
fn request(curve: &str) -> CurveRequest {
    CurveRequest { activity_id: "A".into(), resource_id: "R".into(), curve_id: curve.into(), timescale: Timescale::Day }
}
#[test]
fn curve_save_is_reviewed_then_applied_and_ordinary_execute_still_refuses() {
    let mut s = setup();
    // A uniform curve has point 0 at zero since CURVES-LEVEL-2 (the standard point 0 is a first-day lump).
    let c = save("FLAT", std::iter::once(0).chain(std::iter::repeat_n(1, 20)).collect(), false);
    assert!(s.execute(c.clone()).unwrap_err().contains("Preview and Commit"));
    let before = serde_json::to_vec(s.document()).unwrap();
    let ReviewRoute::Review(preview) = s.route_for_review(c).unwrap() else { panic!("expected a review") };
    assert_eq!(before, serde_json::to_vec(s.document()).unwrap(), "routing alone changes nothing");
    s.apply_review_preview(preview).unwrap();
    let profile = sam_commands::resource_distribution::curve_profile(s.document(), "FLAT").unwrap();
    assert!(profile.percent_per_five.iter().all(|p| p == "5"));
    let day = sam_commands::resource_distribution::curve_preview(s.document(), &request("FLAT")).unwrap();
    assert_eq!(day.buckets.len(), 3);
    assert!(day.buckets.iter().all(|b| b.planned_units_hours == "8" && b.remaining_units_hours == "4"));
}
#[test]
fn curve_replace_and_remove_go_through_review_and_undo() {
    let mut s = setup();
    review(&mut s, save("C", vec![1; 21], false));
    review(&mut s, save("C", (0..21).collect(), true));
    let rising = sam_commands::resource_distribution::curve_profile(s.document(), "C").unwrap();
    assert_ne!(rising.percent_per_five[0], rising.percent_per_five[19]);
    assert!(s.route_for_review(save("C", vec![1; 21], false)).is_err(), "adding an existing id without replace refuses");
    review(&mut s, command(json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"curve:C"}})));
    assert!(sam_commands::resource_distribution::curve_profile(s.document(), "C").is_err());
    assert!(s.undo());
    assert!(sam_commands::resource_distribution::curve_profile(s.document(), "C").is_ok());
}
#[test]
fn invalid_curves_refuse_with_zero_changes() {
    let s = setup();
    let before = serde_json::to_vec(s.document()).unwrap();
    assert!(s.route_for_review(save("Z", vec![0; 21], false)).is_err(), "zero area");
    assert!(s.route_for_review(save("Z", vec![1_000_001; 21], false)).is_err(), "weight above 1,000,000");
    assert!(s.route_for_review(save("Z", vec![1; 20], false)).is_err(), "not 21 weights");
    assert_eq!(before, serde_json::to_vec(s.document()).unwrap());
}
#[test]
fn assignment_plan_edits_are_reviewed_and_never_written_directly() {
    // Run 7 A1 (RESOURCES-005, BUILT-07): the standalone desktop's Activity Resources now edits an
    // assignment's curve plan through Review Changes with distribution authority, where it used to
    // be refused there. It is still never a direct write: the generic route refuses it, routing
    // alone changes nothing, and only the approved Preview applies it.
    let mut s = setup();
    review(&mut s, save("FLAT", vec![1; 21], false));
    let plan = command(json!({"command":"edit_resource_distribution","edit":{"operation":"set_curve","activity_id":"A","resource_id":"R","curve_id":"FLAT","replace":false}}));
    let before = serde_json::to_vec(s.state()).unwrap();
    assert!(s.execute(plan.clone()).is_err(), "no generic write path");
    assert_eq!(before, serde_json::to_vec(s.state()).unwrap());
    let ReviewRoute::Review(preview) = s.route_for_review(plan).unwrap() else { panic!("a plan edit must be reviewed") };
    assert_eq!(before, serde_json::to_vec(s.state()).unwrap(), "routing alone changes nothing");
    s.apply_review_preview(preview).unwrap();
    assert_ne!(before, serde_json::to_vec(s.state()).unwrap());
}
