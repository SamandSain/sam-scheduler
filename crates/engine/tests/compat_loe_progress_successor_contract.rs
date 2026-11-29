use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn started_fs_successor_bounds_loe_by_actual_start_with_lag() {
    for (fixture, id, early_finish, late_finish) in [
        (include_str!("fixtures/compat_loe_progress_l04.json"), "A1090", "2027-04-26 12:30", "2027-05-21 17:30"),
        (include_str!("fixtures/compat_loe_progress_l22.json"), "A1020", "2027-05-11 11:00", "2027-05-11 11:00"),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == id).unwrap();
        assert_eq!(loe.values["early_end_date"], early_finish, "{id}");
        assert_eq!(loe.values["late_end_date"], late_finish, "{id}");
    }
}
