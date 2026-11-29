use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn alap_uses_started_successors_actual_start_in_actual_dates_mode() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_alap_actual_started_succ.json")).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let activity = result.iter().find(|a| a.key.activity == "A1100").unwrap();
    assert_eq!(activity.values["early_start_date"], "2027-06-04 08:00");
    assert_eq!(activity.values["early_end_date"], "2027-07-26 17:00");
}
