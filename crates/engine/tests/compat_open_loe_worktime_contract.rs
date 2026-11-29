use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn started_open_loe_completes_only_during_its_work_interval() {
    for (fixture, id, early, late_finish, total_blank) in [
        (include_str!("fixtures/compat_loe_work_pfs-start.json"), "A1250", "2026-05-25 06:00", "", true),
        (include_str!("fixtures/compat_loe_work_pfs-end.json"), "A1250", "2026-05-26 06:00", "2026-06-22 17:00", false),
        (include_str!("fixtures/compat_loe_work_gss-base.json"), "A1200", "2027-02-06 07:00", "2027-02-17 17:30", false),
        (include_str!("fixtures/compat_loe_work_gss-start.json"), "A1200", "2027-02-06 07:00", "", true),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == id).unwrap();
        assert_eq!(loe.values["early_start_date"], early, "{id}");
        assert_eq!(loe.values["early_end_date"], early, "{id}");
        assert_eq!(loe.values["late_end_date"], late_finish, "{id}");
        assert_eq!(loe.values["total_float_hr_cnt"].is_empty(), total_blank, "{id}");
    }
}
