use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn actual_dates_uses_started_sf_predecessor_actual_start() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_sf_actual_dates.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let original_settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for lag in [-16, -8, 0, 8] {
        let mut project = original.clone();
        project.relationships.iter_mut().find(|r| r.predecessor == "A1170" && r.successor == "A1220")
.unwrap().lag_hours = serde_json::from_value(serde_json::json!(lag)).unwrap();
        let result = sam_engine::compat::calculate(&project, &original_settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1220").unwrap();
        assert_eq!(task.values["early_start_date"], "2027-04-14 06:00", "lag={lag}");
        assert_eq!(task.values["early_end_date"], "2027-04-19 12:30", "lag={lag}");
    }
}
