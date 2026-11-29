#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::assignments::{RESULT_FIELD, ResourceCalculation};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn setup(planned: &str, remaining: &str) -> Session {
    let mut s =
        Session::new(new_document("RC", "Resource calculation", "2026-11-09 08:00").unwrap())
.unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
);
    apply(
        &mut s,
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
);
    apply(
        &mut s,
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":planned,"remaining_units_hours":remaining}),
);
    s
}
fn rows(s: &Session) -> Vec<ResourceCalculation> {
    serde_json::from_str(
        &s.state().calculation.as_ref().unwrap().activities[0].values[RESULT_FIELD],
)
.unwrap()
}
#[test]
fn resource_rates_exact_windows_inputs_and_duration_edits() {
    let mut s = setup("0012.00", "10");
    let original = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), original);
    assert_eq!(rows(&s)[0].planned_units_per_hour, "3/2");
    assert_eq!(rows(&s)[0].remaining_units_per_hour, "5/4");
    assert_eq!(rows(&s)[0].start, "2026-11-09 08:00");
    assert_eq!(rows(&s)[0].finish, "2026-11-09 17:00");
    let calculated = json!(s.state());
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"A","wbs":"ROOT","duration_hours":3}),
);
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), calculated);
    assert!(s.redo());
    s.schedule().unwrap();
    assert_eq!(rows(&s)[0].remaining_units_per_hour, "10/3");
    assert_eq!(
        s.document().input.activities[0].resources,
        original["input"]["activities"][0]["resources"]
.as_array()
.unwrap()
.clone()
);
}
#[test]
fn resource_rate_numeric_boundaries_and_atomic_refusal() {
    for (text, expected) in [
        ("0.000", "0"),
        ("0000000000000000000001.0000000000000000", "1/8"),
        ("0.000000001", "1/8000000000"),
        ("999999999999999999", "999999999999999999/8"),
    ] {
        let mut s = setup(text, text);
        s.schedule().unwrap();
        assert_eq!(rows(&s)[0].planned_units_per_hour, expected);
    }
    for text in ["1000000000000000000", "0.0000000001"] {
        let mut s = setup(text, "1");
        let original = json!(s.state());
        assert!(
            s.schedule_at("2026-11-10 08:00")
.unwrap_err()
.contains("18 significant")
);
        assert_eq!(json!(s.state()), original);
        assert_eq!(s.document().input.project.data_date, "2026-11-09 08:00");
    }
}
#[test]
fn resource_raw_snapshot_unknown_refs_settings_and_progress_remain_refused() {
    let s = setup("1", "0");
    let base = s.document().clone();
    assert!(sam_engine::calculate(&base.input, &base.settings).is_err());
    // Run 7 E3 retired the old engine's settings profile, so the raw engine (now the rules) takes
    // Recalculate assignment costs (4); every unknown reference, type, record or invalid progress
    // state stays refused.
    let mut accepted = vec![];
    for mutation in 0..9 {
        let mut d = base.clone();
        match mutation {
            0 => d.input.activities[0]
.resources
.push(json!({"kind":"future","units":"3"})),
            1 => d.resource_directory.clear(),
            2 => {
                d.resource_directory[0].resource_type =
                    sam_domain::workspace::ResourceType::Material
            }
            // Level during scheduling is calculated since LEV-1; an unknown type stands in.
            3 => d.input.activities[0].activity_type = "future_type".into(),
            4 => d.settings.recalculate_assignment_costs = true,
            5 => d.input.activities[0].status = "in_progress".into(),
            // Fixed Units is calculated since B05; an unknown duration type stands in.
            6 => d.input.activities[0].duration_type = "future_type".into(),
            7 => d.input.activities[0].resources[0]["curve"] = json!("future"),
            _ => d.input.activities[0]
.constraints
.push(json!({"kind":"unknown"})),
        }
        if sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).is_ok() {
            accepted.push(mutation);
        }
    }
    assert_eq!(accepted, [4], "mutations the raw engine calculates");
    let mut d = base.clone();
    let duplicate = d.input.activities[0].resources[0].clone();
    d.input.activities[0].resources.push(duplicate);
    assert!(
        sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).is_err()
);
}
#[test]
fn resource_directory_edit_invalidates_and_cache_is_recomputed() {
    let mut s = setup("12", "4");
    s.schedule().unwrap();
    let old = json!(s.state());
    apply(
        &mut s,
        json!({"command":"edit_resource","id":"R","name":"New crew","resource_type":"nonlabor"}),
);
    assert!(s.state().calculation.is_none());
    s.undo();
    assert_eq!(json!(s.state()), old);
    s.redo();
    s.schedule().unwrap();
    assert_eq!(rows(&s)[0].remaining_units_per_hour, "1/2");
    let _test_temp = test_temp::TempDir::new();
    let root = _test_temp.path();
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join(format!(
        "resource-cache-{}.db",
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut store = sam_storage::Workspace::create(&file).unwrap();
    s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "RC").unwrap();
    assert_eq!(json!(reopened.state()), json!(s.state()));
    let mut corrupt = s.state().clone();
    corrupt.calculation.as_mut().unwrap().activities[0]
.values
.insert(RESULT_FIELD.into(), "[]".into());
    store.save(s.revision(), &corrupt).unwrap();
    assert!(
        Session::open(&store, "RC")
.err()
.unwrap()
.contains("do not match")
);
}
