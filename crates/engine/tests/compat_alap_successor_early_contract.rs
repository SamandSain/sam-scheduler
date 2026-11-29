use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn alap_follows_successor_early_event_even_with_earlier_late_bound() {
    for (fixture, target, successor, mode, start, finish) in [
        (include_str!("fixtures/compat_alap_successor_a17.json"), "A1100", "A1190", "base", "2027-08-02 08:00", "2027-09-20 17:00"),
        (include_str!("fixtures/compat_alap_successor_a17.json"), "A1100", "A1190", "no_alap", "2027-06-04 08:00", "2027-07-26 17:00"),
        (include_str!("fixtures/compat_alap_successor_a17.json"), "A1100", "A1190", "ff", "2027-08-10 09:00", "2027-09-29 09:00"),
        (include_str!("fixtures/compat_alap_successor_a17.json"), "A1100", "A1190", "zero_lag", "2027-08-02 08:00", "2027-09-20 17:00"),
        (include_str!("fixtures/compat_alap_successor_a24.json"), "A1080", "A1180", "base", "2026-05-12 17:00", "2026-05-15 15:30"),
        (include_str!("fixtures/compat_alap_successor_a24.json"), "A1080", "A1180", "no_alap", "2026-04-30 15:30", "2026-05-06 09:30"),
        (include_str!("fixtures/compat_alap_successor_a24.json"), "A1080", "A1180", "zero_lag", "2026-05-14 13:00", "2026-05-18 17:30"),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let mut project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        if mode == "no_alap" {
            project.activities.iter_mut().find(|a| a.id == target).unwrap().constraints.clear();
        }
        let link = project.relationships.iter_mut().find(|r| r.predecessor == target && r.successor == successor).unwrap();
        if mode == "ff" { link.relationship_type = "FF".into(); }
        if mode == "zero_lag" { link.lag_hours = serde_json::from_value(serde_json::json!(0)).unwrap(); }
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == target).unwrap();
        assert_eq!(task.values["early_start_date"], start, "{target} {mode}");
        assert_eq!(task.values["early_end_date"], finish, "{target} {mode}");
    }
}
