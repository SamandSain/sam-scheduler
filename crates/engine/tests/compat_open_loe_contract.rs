use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn loe_successor_prevents_open_end_criticality() {
    for (fixture, late_finish) in [
        (include_str!("fixtures/compat_open_loe_control.json"), "2027-05-20 17:00"),
        (include_str!("fixtures/compat_open_loe_base.json"), "2027-04-13 17:00"),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let activity = result.iter().find(|a| a.key.activity == "A1060").unwrap();
        assert_eq!(activity.values["late_end_date"], late_finish);
    }
}
