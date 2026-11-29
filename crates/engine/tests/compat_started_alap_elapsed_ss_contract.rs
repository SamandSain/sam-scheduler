use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn elapsed_started_ss_does_not_hold_alap_remaining_work() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_started_alap_elapsed_ss.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for (mode, start, finish) in [
        ("base", "2026-12-07 14:30", "2027-02-25 14:30"),
        ("lag8", "2026-12-07 14:30", "2027-02-25 14:30"),
        ("no_alap", "2026-11-26 15:45", "2027-02-16 15:45"),
        ("fs", "2026-11-26 15:45", "2027-02-16 15:45"),
    ] {
        let mut project = original.clone();
        if mode == "no_alap" {
            project.activities.iter_mut().find(|a| a.id == "A1260").unwrap().constraints.clear();
        }
        let edge = project.relationships.iter_mut().find(|r| r.predecessor == "A1260" && r.successor == "A1280").unwrap();
        if mode == "lag8" { edge.lag_hours = serde_json::from_value(serde_json::json!(8)).unwrap(); }
        if mode == "fs" { edge.relationship_type = "FS".into(); }
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1260").unwrap();
        assert_eq!(task.values["early_start_date"], start, "{mode}");
        assert_eq!(task.values["early_end_date"], finish, "{mode}");
    }
}
