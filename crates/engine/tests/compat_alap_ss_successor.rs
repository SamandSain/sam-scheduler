use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn alap_start_link_can_move_early_dates_past_late_finish() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_alap_ss_successor.json")).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let activity = result.iter().find(|a| a.key.activity == "A1100").unwrap();
    assert_eq!(activity.values["early_start_date"], "2027-09-21 08:00");
    assert_eq!(activity.values["early_end_date"], "2027-11-09 17:00");
}
