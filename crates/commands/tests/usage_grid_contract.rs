#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::usage_grid::{Request, Timescale, UsageGrid};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
/// Two activities for one labor resource: 60 h with 90 units, and 24 h with 10 units.
fn setup() -> Session {
    let mut s = Session::new(new_document("GRID", "Usage grid", "2100-01-04 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    for (id, duration, units) in [("A", 60, "90"), ("B", 24, "10")] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":duration}));
        apply(&mut s, json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":units,"remaining_units_hours":units}));
    }
    s.schedule().unwrap();
    s
}
fn grid(s: &Session, scale: Timescale, cumulative: bool) -> UsageGrid {
    let mut request = Request::new(scale);
    request.cumulative = cumulative;
    sam_commands::usage_grid::report(s.document(), &request).unwrap()
}
fn sum(values: &[String]) -> (u128, u128) {
    // Exact n/d accumulation (denominators here stay small); returns a reduced fraction.
    let (mut n, mut d) = (0u128, 1u128);
    for v in values {
        let p = |t: &str| t.parse::<u128>().unwrap_or_else(|e| panic!("{v:?}: {e}"));
        let (a, b) = v.split_once('/').map_or_else(|| (p(v), 1), |(a, b)| (p(a), p(b)));
        n = n * b + a * d;
        d *= b;
        let g = gcd(n, d);
        (n, d) = (n / g, d / g);
    }
    (n, d)
}
fn gcd(a: u128, b: u128) -> u128 { if b == 0 { a.max(1) } else { gcd(b, a % b) } }
#[test]
fn every_timescale_conserves_the_assignment_totals_exactly() {
    let s = setup();
    for scale in Timescale::ALL {
        let g = grid(&s, scale, false);
        let head = g.rows.iter().find(|r| r.resource_id == "R" && r.activity_id.is_none()).unwrap();
        assert_eq!(sum(&head.planned_units_hours), (100, 1), "{scale:?} planned");
        assert_eq!(sum(&head.remaining_units_hours), (100, 1), "{scale:?} remaining");
        assert_eq!(head.total_planned_units_hours, "100");
        let children: Vec<_> = g.rows.iter().filter(|r| r.activity_id.is_some()).collect();
        assert_eq!(children.len(), 2);
        for i in 0..g.buckets.len() {
            let parts: Vec<String> = children.iter().map(|c| c.planned_units_hours[i].clone()).collect();
            assert_eq!(sum(&parts), sum(&[head.planned_units_hours[i].clone()]), "{scale:?} bucket {i}");
        }
    }
}
#[test]
fn totals_match_remaining_usage_and_weeks_start_on_monday() {
    let s = setup();
    let usage = sam_commands::resource_usage(s.document()).unwrap();
    let g = grid(&s, Timescale::Week, false);
    assert_eq!(g.rows[0].total_remaining_units_hours, usage.resources[0].remaining_units_hours);
    assert_eq!(g.buckets[0].start, "2100-01-04");
    assert_eq!(g.buckets[0].finish, "2100-01-11");
    assert!(g.buckets.len() >= 2);
    for pair in g.buckets.windows(2) { assert_eq!(pair[0].finish, pair[1].start); }
}
#[test]
fn cumulative_ends_at_the_window_total_and_never_decreases() {
    let s = setup();
    let g = grid(&s, Timescale::Day, true);
    let head = &g.rows[0];
    assert_eq!(head.remaining_units_hours.last().unwrap(), &head.total_remaining_units_hours);
    let plain = grid(&s, Timescale::Day, false);
    assert_eq!(plain.rows[0].total_remaining_units_hours, head.total_remaining_units_hours);
    assert_eq!(plain.buckets, g.buckets);
}
#[test]
fn window_limits_the_grid_and_bad_requests_refuse_without_a_report() {
    let s = setup();
    let mut request = Request::new(Timescale::Day);
    request.from = Some("2100-01-04".into());
    request.to = Some("2100-01-04".into());
    let one = sam_commands::usage_grid::report(s.document(), &request).unwrap();
    assert_eq!(one.buckets.len(), 1);
    assert_ne!(one.rows[0].total_remaining_units_hours, "100");
    request.to = Some("2100-01-03".into());
    assert!(sam_commands::usage_grid::report(s.document(), &request).unwrap_err().contains("ends before"));
    request.to = Some("2100-02-30".into());
    assert!(sam_commands::usage_grid::report(s.document(), &request).is_err());
    assert!(Timescale::parse("fortnight").is_err());
}
#[test]
fn the_report_is_read_only() {
    let s = setup();
    let before = json!(s.state());
    let _ = grid(&s, Timescale::Month, false);
    assert_eq!(json!(s.state()), before);
}
