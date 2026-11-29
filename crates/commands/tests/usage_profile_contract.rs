#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::usage_grid::{Request, Timescale};
use sam_domain::usage_profile::{Measure, Profile, ProfileRequest, Subject};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
/// Resource R works A (60 h, 90 units) and B (24 h, 10 units); resource Q also works A (60 h, 30 units).
fn setup() -> Session {
    let mut s = Session::new(new_document("PROF", "Usage profile", "2100-01-04 08:00").unwrap()).unwrap();
    for (id, name) in [("R", "Crew"), ("Q", "Crew two")] {
        apply(&mut s, json!({"command":"add_resource","id":id,"name":name,"resource_type":"labor"}));
    }
    for (id, duration) in [("A", 60), ("B", 24)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":duration}));
    }
    for (activity, resource, units) in [("A", "R", "90"), ("B", "R", "10"), ("A", "Q", "30")] {
        apply(&mut s, json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":resource,"planned_units_hours":units,"remaining_units_hours":units}));
    }
    s.schedule().unwrap();
    s
}
fn frac(v: &str) -> (u128, u128) {
    let p = |t: &str| t.parse::<u128>().unwrap_or_else(|e| panic!("{v:?}: {e}"));
    v.split_once('/').map_or_else(|| (p(v), 1), |(a, b)| (p(a), p(b)))
}
/// Exact reduced sum of n/d texts.
fn sum<'a>(values: impl IntoIterator<Item = &'a str>) -> (u128, u128) {
    let (mut n, mut d) = (0u128, 1u128);
    for v in values {
        let (a, b) = frac(v);
        n = n * b + a * d;
        d *= b;
        let (mut x, mut y) = (n, d);
        while y != 0 { (x, y) = (y, x % y); }
        if x > 1 { n /= x; d /= x; }
    }
    (n, d)
}
fn profile(s: &Session, subject: Subject, measure: Measure, scale: Timescale) -> Profile {
    sam_commands::usage_profile::report(s.document(), &ProfileRequest::new(subject, measure, scale)).unwrap()
}
fn resource(id: &str) -> Subject { Subject::Resource { resource_id: id.into() } }
fn activity(id: &str) -> Subject { Subject::Activity { activity_id: id.into() } }

#[test]
fn resource_profile_equals_the_usage_grid_total_row_and_ends_at_the_total() {
    let s = setup();
    for scale in Timescale::ALL {
        let p = profile(&s, resource("R"), Measure::Planned, scale);
        let grid = sam_commands::usage_grid::report(s.document(), &Request::new(scale)).unwrap();
        let row = grid.rows.iter().find(|r| r.resource_id == "R" && r.activity_id.is_none()).unwrap();
        assert_eq!(p.points.len(), grid.buckets.len());
        for (point, value) in p.points.iter().zip(&row.planned_units_hours) { assert_eq!(&point.units_hours, value); }
        assert_eq!(p.total_units_hours, "100");
        assert_eq!(sum(p.points.iter().map(|x| x.units_hours.as_str())), (100, 1));
        assert_eq!(p.points.last().unwrap().cumulative_units_hours, "100");
        assert_eq!(p.total_display, "100");
        // The parts are the resource's activities.
        let parts: Vec<(&str, &str)> = p.contributors.iter().map(|c| (c.id.as_str(), c.total_units_hours.as_str())).collect();
        assert_eq!(parts, vec![("A", "90"), ("B", "10")]);
    }
}
#[test]
fn activity_profile_sums_every_resource_working_it() {
    let s = setup();
    let p = profile(&s, activity("A"), Measure::Remaining, Timescale::Day);
    assert_eq!(p.total_units_hours, "120");
    assert_eq!(sum(p.points.iter().map(|x| x.units_hours.as_str())), (120, 1));
    let parts: Vec<(&str, &str)> = p.contributors.iter().map(|c| (c.id.as_str(), c.total_units_hours.as_str())).collect();
    assert_eq!(parts, vec![("Q", "30"), ("R", "90")]);
    // Bucket by bucket the activity profile is the sum of its two resource-activity rows in the grid.
    let grid = sam_commands::usage_grid::report(s.document(), &Request::new(Timescale::Day)).unwrap();
    for (i, point) in p.points.iter().enumerate() {
        let expect = sum(grid.rows.iter().filter(|r| r.activity_id.as_deref() == Some("A")).map(|r| r.remaining_units_hours[i].as_str()));
        assert_eq!(frac(&point.units_hours), expect);
    }
}
#[test]
fn display_rounds_each_cell_half_up_and_may_not_add_to_the_total() {
    // 5 units over two 8-hour working days: 2.5 each, shown 3 and 3, while the exact total 5 shows 5 (the 22.12 release display rule).
    let mut s = Session::new(new_document("PROF2", "Display", "2100-01-04 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"C","wbs":"ROOT","duration_hours":16}));
    apply(&mut s, json!({"command":"add_resource_assignment","activity_id":"C","resource_id":"R","planned_units_hours":"5","remaining_units_hours":"5"}));
    s.schedule().unwrap();
    let p = profile(&s, resource("R"), Measure::Planned, Timescale::Day);
    let worked: Vec<&str> = p.points.iter().filter(|x| x.units_hours != "0").map(|x| x.display.as_str()).collect();
    assert_eq!(worked, vec!["3", "3"]);
    let exact: Vec<&str> = p.points.iter().filter(|x| x.units_hours != "0").map(|x| x.units_hours.as_str()).collect();
    assert_eq!(exact, vec!["5/2", "5/2"]);
    assert_eq!(p.total_display, "5");
    // Week cells are the sum of the day cells: 5 shows 5, not 6.
    let week = profile(&s, resource("R"), Measure::Planned, Timescale::Week);
    assert_eq!(week.points[0].units_hours, "5");
    assert_eq!(week.points[0].display, "5");
}
#[test]
fn window_limits_the_buckets_and_refuses_reversed_dates_and_unknown_subjects() {
    let s = setup();
    let mut request = ProfileRequest::new(resource("R"), Measure::Planned, Timescale::Day);
    request.from = Some("2100-01-05".into());
    request.to = Some("2100-01-05".into());
    let p = sam_commands::usage_profile::report(s.document(), &request).unwrap();
    assert_eq!(p.points.len(), 1);
    request.from = Some("2100-01-06".into());
    assert!(sam_commands::usage_profile::report(s.document(), &request).is_err());
    assert!(sam_commands::usage_profile::report(s.document(), &ProfileRequest::new(resource("NOPE"), Measure::Planned, Timescale::Week)).is_err());
    assert!(sam_commands::usage_profile::report(s.document(), &ProfileRequest::new(activity("NOPE"), Measure::Planned, Timescale::Week)).is_err());
}
#[test]
fn building_a_profile_changes_no_project_state() {
    let s = setup();
    let before = sam_domain::sha256(&serde_json::to_vec(s.document()).unwrap());
    let a = profile(&s, resource("R"), Measure::Remaining, Timescale::Month);
    let b = profile(&s, resource("R"), Measure::Remaining, Timescale::Month);
    assert_eq!(a, b);
    assert_eq!(a.document_sha256, before);
    assert_eq!(before, sam_domain::sha256(&serde_json::to_vec(s.document()).unwrap()));
}
