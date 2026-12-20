use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn loe_finish_is_bounded_by_project_finish_when_negative_lag_extends_past_it() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_project_finish_cap.json")).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let loe = result.iter().find(|a| a.key.activity == "A1010").unwrap();
    assert_eq!(loe.values["late_end_date"], "2026-04-22 17:00");
}
