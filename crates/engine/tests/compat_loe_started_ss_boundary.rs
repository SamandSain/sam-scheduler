use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn started_loe_and_zero_duration_activity_keep_compat_late_bounds() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_started_ss_boundary.json")).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let get = |id: &str| result.iter().find(|a| a.key.activity == id).unwrap();
    assert_eq!(get("A1040").values["late_start_date"], "2026-09-01 11:00");
    assert_eq!(get("A1130").values["late_start_date"], "2026-10-08 12:00");
    assert_eq!(get("A1130").values["late_end_date"], "2026-10-08 12:00");
}

#[test]
fn progress_override_uses_started_successors_actual_start() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_override_started_ss.json")).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let loe = result.iter().find(|a| a.key.activity == "A1120").unwrap();
    assert_eq!(loe.values["late_start_date"], "2027-03-22 08:00");
}
