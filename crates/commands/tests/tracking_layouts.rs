//! Tracking layouts (CONTROLS-007): written to be run at the end of the whole build.
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, lan::ProjectRevision, new_document, summaries as sm};
use sam_domain::layouts::ActivityLayout;
use sam_domain::tracking_layout::{TrackingField, TrackingSettings, TrackingSort, TrackingSubject};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}

/// FIELD holds EAST; A (EAST, 8 h) -> B (FIELD, 16 h); C (OFFICE, 4 h). Labor L on A and B.
fn summarized(period: Option<&str>) -> Session {
    let mut s = Session::new(new_document("TR", "Tracking", "2025-01-06 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}));
    command(&mut s, json!({"command":"add_wbs","id":"EAST","name":"East","parent":"FIELD"}));
    command(&mut s, json!({"command":"add_wbs","id":"OFFICE","name":"Office","parent":"ROOT"}));
    for (id, wbs, h) in [("A", "EAST", 8), ("B", "FIELD", 16), ("C", "OFFICE", 4)] {
        command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":wbs,"duration_hours":h}));
    }
    command(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
    command(&mut s, json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"}));
    for (a, h) in [("A", "8"), ("B", "16")] {
        command(&mut s, json!({"command":"add_resource_assignment","activity_id":a,"resource_id":"L","planned_units_hours":h,"remaining_units_hours":h}));
    }
    s.schedule().unwrap();
    let current = ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let request = json!({"expected_revision": s.revision(), "changes": [{"command":"summarize","period":period}]});
    sm::stage(current, &serde_json::from_value(request).unwrap()).unwrap()
}

fn tracking(settings: TrackingSettings) -> ActivityLayout {
    ActivityLayout { version: 5, tracking: settings, ..Default::default() }
}
fn row<'a>(r: &'a sam_commands::tracking::TrackingReport, id: &str) -> &'a sam_commands::tracking::TrackingRow {
    r.rows.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("no row {id}"))
}

#[test]
fn wbs_table_is_in_tree_order_with_inclusive_counts() {
    let mut s = summarized(None);
    let t = TrackingSettings { subject: Some(TrackingSubject::Wbs), fields: vec![TrackingField::ActivityCount, TrackingField::PercentComplete], ..Default::default() };
    s.save_activity_layout("Track", tracking(t), false).unwrap();
    let r = s.tracking_report("Track").unwrap();
    assert!(r.current, "{:?}", r.stale_reasons);
    assert_eq!(r.columns, ["Activities", "% Activities Complete"]);
    let index = |id: &str| r.rows.iter().position(|x| x.id == id).unwrap();
    assert!(index("FIELD") < index("EAST"), "a child follows its parent");
    assert_eq!(row(&r, "EAST").depth, row(&r, "FIELD").depth + 1);
    assert_eq!(row(&r, "FIELD").cells[0], "2");
    assert_eq!(row(&r, "EAST").cells[0], "1");
    assert_eq!(row(&r, "OFFICE").cells[0], "1");
    assert_eq!(row(&r, "OFFICE").cells[1], "0.0%");
}

#[test]
fn depth_hide_and_sort_shape_the_wbs_rows() {
    let mut s = summarized(None);
    let root_depth = 1;
    let mut t = TrackingSettings { subject: Some(TrackingSubject::Wbs), wbs_depth: Some(root_depth), ..Default::default() };
    s.save_activity_layout("Top", tracking(t.clone()), false).unwrap();
    let top = s.tracking_report("Top").unwrap();
    assert!(top.rows.iter().all(|x| x.depth == 1) && !top.rows.iter().any(|x| x.id == "EAST"));
    t.wbs_depth = None;
    t.fields = vec![TrackingField::ActivityCount];
    t.sort = Some(TrackingSort { field: TrackingField::ActivityCount, descending: true });
    s.save_activity_layout("Sorted", tracking(t), false).unwrap();
    let sorted = s.tracking_report("Sorted").unwrap();
    let counts: Vec<u64> = sorted.rows.iter().map(|x| x.cells[0].parse().unwrap()).collect();
    assert!(counts.windows(2).all(|w| w[0] >= w[1]), "{counts:?}");
}

#[test]
fn project_and_resource_tables() {
    let mut s = summarized(None);
    s.save_activity_layout("P", tracking(TrackingSettings { subject: Some(TrackingSubject::Project), ..Default::default() }), false).unwrap();
    let p = s.tracking_report("P").unwrap();
    assert_eq!(p.rows.len(), 1);
    assert_eq!(p.rows[0].id, "TR");
    assert_eq!(p.rows[0].cells[0], "3", "Activities is the first default column");
    s.save_activity_layout("R", tracking(TrackingSettings { subject: Some(TrackingSubject::Resources), ..Default::default() }), false).unwrap();
    let r = s.tracking_report("R").unwrap();
    assert_eq!(row(&r, "L").cells[1], "2", "Crew has two assignments");
    assert!(sam_commands::tracking::to_text(&r).contains("Crew"));
}

#[test]
fn period_columns_follow_the_stored_summary() {
    let mut s = summarized(Some("week"));
    let t = TrackingSettings { subject: Some(TrackingSubject::Project), fields: vec![TrackingField::ActivityCount], period_columns: true, ..Default::default() };
    s.save_activity_layout("Weeks", tracking(t), false).unwrap();
    let r = s.tracking_report("Weeks").unwrap();
    assert!(r.columns.len() > 1 && (r.columns.len() - 1) % 4 == 0, "{:?}", r.columns);
    assert_eq!(r.rows[0].cells.len(), r.columns.len());
    // With totals only the request is kept and explained.
    let mut totals = summarized(None);
    let t = TrackingSettings { subject: Some(TrackingSubject::Project), period_columns: true, ..Default::default() };
    totals.save_activity_layout("W", tracking(t), false).unwrap();
    assert!(totals.tracking_report("W").unwrap().notes.iter().any(|n| n.contains("no periods")));
}

#[test]
fn refusals_are_plain() {
    let mut s = summarized(None);
    s.save_activity_layout("Plain", ActivityLayout::default(), false).unwrap();
    assert!(s.tracking_report("Plain").unwrap_err().contains("not a Tracking layout"));
    assert!(s.tracking_report("Nope").unwrap_err().contains("no saved layout"));
    let bad = TrackingSettings { subject: Some(TrackingSubject::Project), wbs_depth: Some(2), ..Default::default() };
    assert!(s.save_activity_layout("Bad", tracking(bad), false).unwrap_err().contains("WBS"));
    // A project with no stored summary.
    let mut none = Session::new(new_document("NS", "No summary", "2025-01-06 08:00").unwrap()).unwrap();
    none.save_activity_layout("T", tracking(TrackingSettings { subject: Some(TrackingSubject::Project), ..Default::default() }), false).unwrap();
    assert!(none.tracking_report("T").unwrap_err().contains("no stored summary"));
}

#[test]
fn tracking_settings_force_version_5_and_stay_out_of_other_layouts() {
    let text = r#"{"version":5,"columns":["id"],"grouping":"none","filter":"","tracking":{"subject":"wbs","fields":["start","finish"],"hide_finished":true}}"#;
    let layout: ActivityLayout = serde_json::from_str(text).unwrap();
    assert!(layout.tracking.is_tracking() && layout.uses_version_5());
    let old = text.replace("\"version\":5", "\"version\":4");
    assert!(serde_json::from_str::<ActivityLayout>(&old).unwrap_err().to_string().contains("Tracking"));
    let plain = serde_json::to_string(&ActivityLayout::default()).unwrap();
    assert!(!plain.contains("tracking"));
}
