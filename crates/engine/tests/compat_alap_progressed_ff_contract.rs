use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn alap_uses_progressed_finish_successor_when_deadline_is_earlier() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_alap_progressed_ff.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(fixture["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(fixture["settings"].clone()).unwrap();
    for (lag, start, finish) in [
        (-8, "2026-06-09 11:45", "2026-06-11 16:30"),
        (8, "2026-06-08 11:45", "2026-06-10 16:30"),
    ] {
        let mut project = original.clone();
        project.relationships.iter_mut().find(|r| r.predecessor == "A1060")
.unwrap().lag_hours = serde_json::from_value(serde_json::json!(lag)).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1060").unwrap();
        assert_eq!(task.values["early_start_date"], start, "lag {lag}");
        assert_eq!(task.values["early_end_date"], finish, "lag {lag}");
    }
}
