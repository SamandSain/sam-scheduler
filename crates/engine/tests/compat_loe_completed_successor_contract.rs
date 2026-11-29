use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn unstarted_loe_uses_completed_ff_successor_actual_finish() {
    for (fixture, id, late_finish) in [
        (include_str!("fixtures/compat_loe_completed_g408.json"), "A1180", "2027-03-19 05:45"),
        (include_str!("fixtures/compat_loe_completed_g210.json"), "A1210", "2026-07-20 16:00"),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == id).unwrap();
        assert_eq!(loe.values["late_end_date"], late_finish, "{id}");
        assert_eq!(loe.values["late_start_date"], late_finish, "{id}");
    }
}
