use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn loe_late_finish_uses_started_predecessor_actual_event() {
    for (fixture, id, late_finish) in [
        (include_str!("fixtures/compat_loe_finish_event_base.json"), "A1130", "2026-03-25 10:30"),
        (include_str!("fixtures/compat_loe_finish_event_ff.json"), "A1130", "2026-03-26 15:15"),
        (include_str!("fixtures/compat_loe_finish_event_active.json"), "A1130", "2026-03-25 10:30"),
        (include_str!("fixtures/compat_loe_finish_event_drop.json"), "A1130", "2026-03-05 12:00"),
        (include_str!("fixtures/compat_loe_finish_event_notstarted.json"), "A1020", "2027-06-22 11:00"),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == id).unwrap();
        assert_eq!(loe.values["late_end_date"], late_finish, "{id}");
    }
}
