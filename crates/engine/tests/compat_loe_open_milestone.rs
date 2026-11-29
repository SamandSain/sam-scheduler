use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn open_started_loe_uses_predecessor_event_for_milestone_type() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_open_milestone.json")).unwrap();
    let mut project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for (kind, expected) in [("start_milestone", "2026-06-22 17:00"), ("finish_milestone", "2026-05-21 07:00"), ("task_dependent", "2026-05-21 07:00")] {
        project.activities.iter_mut().find(|a| a.id == "A1080").unwrap().activity_type = kind.into();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == "A1250").unwrap();
        assert_eq!(loe.values["late_start_date"], expected, "{kind}");
    }
}
