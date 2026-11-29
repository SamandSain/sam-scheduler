#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::{resource_distribution::CurveRequest, usage_grid::Timescale};
use serde_json::{Value, json};
fn staged(s: &Session, v: Value) -> Result<Session, String> {
    let request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [v]})).unwrap();
    sam_commands::resource_network::stage_distribution(sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request)
}
fn save_curve(s: &mut Session, id: &str, weights: Vec<u32>) {
    let v = json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":id,"name":id,"weights":weights},"replace":false}});
    *s = staged(s, v).unwrap();
    s.allow_direct_family_editing();
}
/// One 24-hour Task Dependent activity (three working days) with 24 planned and 12 remaining hours.
fn setup() -> Session {
    let mut s = Session::new(new_document("CURVE-CALC", "Curves", "2030-01-07 08:00").unwrap()).unwrap();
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
fn request(curve: &str, timescale: Timescale) -> CurveRequest {
    CurveRequest { activity_id: "A".into(), resource_id: "R".into(), curve_id: curve.into(), timescale }
}
fn sum(values: &[String]) -> (u128, u128) {
    let (mut n, mut d) = (0u128, 1u128);
    for v in values {
        // Exact values print as a whole number, n/d, or a decimal.
        let (a, b) = match (v.split_once('/'), v.split_once('.')) {
            (Some((a, b)), _) => (a.parse::<u128>().unwrap(), b.parse::<u128>().unwrap()),
            (None, Some((w, f))) => ((w.to_owned() + f).parse::<u128>().unwrap(), 10u128.pow(f.len() as u32)),
            (None, None) => (v.parse::<u128>().unwrap(), 1),
        };
        n = n * b + a * d;
        d *= b;
        let g = gcd(n, d);
        (n, d) = (n / g, d / g);
    }
    (n, d)
}
fn gcd(a: u128, b: u128) -> u128 { if b == 0 { a.max(1) } else { gcd(b, a % b) } }
#[test]
fn uniform_curve_gives_five_percent_per_twentieth_and_equal_days() {
    let mut s = setup();
    // The standard rule (reference cases, CURVES-LEVEL-2): point 0 is a first-day lump, so a uniform spread is point 0 at zero
    // and points 1 to 20 equal.
    let mut flat = vec![1; 21];
    flat[0] = 0;
    save_curve(&mut s, "FLAT", flat);
    let profile = sam_commands::resource_distribution::curve_profile(s.document(), "FLAT").unwrap();
    assert_eq!(profile.percent_per_five.len(), 20);
    assert!(profile.percent_per_five.iter().all(|p| p == "5"));
    let day = sam_commands::resource_distribution::curve_preview(s.document(), &request("FLAT", Timescale::Day)).unwrap();
    assert_eq!(day.buckets.len(), 3);
    for b in &day.buckets { assert_eq!(b.planned_units_hours, "8"); assert_eq!(b.remaining_units_hours, "4"); }
    let week = sam_commands::resource_distribution::curve_preview(s.document(), &request("FLAT", Timescale::Week)).unwrap();
    assert_eq!(week.buckets.len(), 1);
    assert_eq!(week.buckets[0].planned_units_hours, "24");
    assert_eq!(week.buckets[0].remaining_units_hours, "12");
}
#[test]
fn rising_curve_back_loads_and_conserves_both_totals_on_every_timescale() {
    let mut s = setup();
    save_curve(&mut s, "RISE", (0..21).map(|i| i * 10).collect());
    let profile = sam_commands::resource_distribution::curve_profile(s.document(), "RISE").unwrap();
    assert_eq!(sum(&profile.percent_per_five), (100, 1));
    assert!(sum(&profile.percent_per_five[..1]).0 * sum(&profile.percent_per_five[19..]).1 < sum(&profile.percent_per_five[19..]).0 * sum(&profile.percent_per_five[..1]).1);
    for scale in Timescale::ALL {
        let p = sam_commands::resource_distribution::curve_preview(s.document(), &request("RISE", scale)).unwrap();
        let planned: Vec<String> = p.buckets.iter().map(|b| b.planned_units_hours.clone()).collect();
        let remaining: Vec<String> = p.buckets.iter().map(|b| b.remaining_units_hours.clone()).collect();
        assert_eq!(sum(&planned), (24, 1), "{scale:?} planned");
        assert_eq!(sum(&remaining), (12, 1), "{scale:?} remaining");
    }
    let day = sam_commands::resource_distribution::curve_preview(s.document(), &request("RISE", Timescale::Day)).unwrap();
    let first = sum(&[day.buckets[0].planned_units_hours.clone()]);
    let last = sum(&[day.buckets[2].planned_units_hours.clone()]);
    assert!(first.0 * last.1 < last.0 * first.1, "a rising curve puts more units in the last day");
}
#[test]
fn preview_is_read_only_and_refuses_unknown_curves_assignments_and_started_work() {
    let mut s = setup();
    save_curve(&mut s, "FLAT", vec![1; 21]);
    let before = json!(s.state());
    assert!(sam_commands::resource_distribution::curve_preview(s.document(), &request("MISSING", Timescale::Day)).unwrap_err().contains("Unknown resource curve"));
    let mut other = request("FLAT", Timescale::Day);
    other.resource_id = "NOBODY".into();
    assert!(sam_commands::resource_distribution::curve_preview(s.document(), &other).is_err());
    let mut doc = s.document().clone();
    doc.input.activities[0].status = "in_progress".into();
    assert!(sam_commands::resource_distribution::curve_preview(&doc, &request("FLAT", Timescale::Day)).is_err());
    assert_eq!(json!(s.state()), before);
    assert!(serde_json::from_value::<CurveRequest>(json!({"activity_id":"A","resource_id":"R","curve_id":"FLAT","timescale":"day","extra":1})).is_err());
}
