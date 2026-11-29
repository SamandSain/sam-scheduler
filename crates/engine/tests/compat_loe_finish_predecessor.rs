use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn unstarted_loe_uses_finish_targeted_predecessor_events() {
    for (fixture, expected) in [
        (include_str!("fixtures/compat_q7-ffpred-pred-sf.json"), "2027-05-24 10:00"),
        (include_str!("fixtures/compat_q7-ffpred-predact.json"), "2027-06-08 12:30"),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == "A1030").unwrap();
        assert_eq!(loe.values["early_end_date"], expected);
    }
}
