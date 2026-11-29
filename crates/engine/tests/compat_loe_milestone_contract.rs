use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn completed_finish_milestone_supplies_actual_event_to_started_loe() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_loe_finish_milestone.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(fixture["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(fixture["settings"].clone()).unwrap();
    for link in ["SS", "FS"] {
        let mut project = original.clone();
        project.relationships.iter_mut().find(|r| r.successor == "A1160")
.unwrap().relationship_type = link.into();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == "A1160").unwrap();
        assert_eq!(loe.values["late_start_date"], "2027-04-05 09:00", "{link}");
        assert_eq!(loe.values["total_float_hr_cnt"], "-38", "{link}");
    }
}
