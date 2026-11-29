#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document, baseline_wbs_spans as spans};
use sam_domain::baselines::BaselineSlot;
use serde_json::{Value, json};
fn command(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }
fn task(s: &mut Session, id: &str, previous: bool, h: u32, wbs: &str) {
    command(s, json!({"command":"upsert_activity","previous_id":previous.then_some(id),"id":id,"name":id,"wbs":wbs,"duration_hours":h}));
}
fn row<'a>(report: &'a Value, wbs: &str, scope: &str) -> &'a Value {
    report["rows"].as_array().unwrap().iter().find(|r| r["wbs_id"] == wbs && r["scope"] == scope).unwrap()
}
#[test]
fn wbs_span_counts_work_minutes_delta_and_refusals() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("spans.db")).unwrap();
    let mut s = Session::new(new_document("SPANS", "Spans", "2025-01-06 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"CHILD","name":"Child","parent":"ROOT"}));
    task(&mut s, "A", false, 8, "CHILD");
    task(&mut s, "B", false, 4, "ROOT");
    // No saved calculation yet: span is unavailable, not guessed.
    let none = spans::report(&s, BaselineSlot::Secondary).unwrap();
    assert!(row(&none, "ROOT", "subtree")["current"]["unavailable"].is_string());
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Frozen").unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut w).unwrap();
    // A standing project: baseline and current are the same, so the delta is zero and the span is the
    // working time of the envelope, never wall-clock time.
    let same = spans::report(&s, BaselineSlot::Primary).unwrap();
    let r = row(&same, "ROOT", "subtree");
    let minutes = r["current"]["remaining_span_minutes"].as_i64().unwrap();
    assert!(minutes > 0 && minutes % 60 == 0);
    assert_eq!(r["baseline"]["remaining_span_minutes"], r["current"]["remaining_span_minutes"]);
    assert_eq!(r["current_minus_baseline_remaining_span_minutes"], json!(0));
    assert_eq!(r["current"]["planned_span_minutes"], r["current"]["remaining_span_minutes"]);
    // Direct scope of ROOT holds only B; CHILD holds only A.
    assert!(row(&same, "ROOT", "direct")["current"]["remaining_span_minutes"].as_i64().unwrap() <= minutes);
    // A longer task lengthens the current span by whole working time; the delta is current minus baseline.
    task(&mut s, "A", true, 24, "CHILD");
    s.schedule().unwrap();
    let longer = spans::report(&s, BaselineSlot::Primary).unwrap();
    let r = row(&longer, "CHILD", "direct");
    let (a, b) = (r["baseline"]["remaining_span_minutes"].as_i64().unwrap(), r["current"]["remaining_span_minutes"].as_i64().unwrap());
    assert!(b > a);
    assert_eq!(r["current_minus_baseline_remaining_span_minutes"], json!(b - a));
    // Live slot (no baseline assigned) compares the project with itself.
    let live = spans::report(&s, BaselineSlot::Secondary).unwrap();
    assert_eq!(row(&live, "CHILD", "direct")["current_minus_baseline_remaining_span_minutes"], json!(0));
    // Reads change nothing and repeat exactly.
    assert_eq!(spans::report(&s, BaselineSlot::Primary).unwrap(), longer);
}
