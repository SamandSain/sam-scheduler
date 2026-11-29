use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn unstarted_loe_uses_completed_milestones_fs_event() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_completed_fs_milestone.json")).unwrap();
    let mut project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for kind in ["finish_milestone", "start_milestone"] {
        project.activities.iter_mut().find(|a| a.id == "A1100").unwrap().activity_type = kind.into();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == "A1020").unwrap();
        assert_eq!(loe.values["late_end_date"], "2027-07-20 08:30", "{kind}");
    }
}
