use sam_domain::schedule::{Hours, ProjectSnapshot, ScheduleSettings};

#[test]
fn zero_duration_alap_uses_next_working_start_at_finish_boundary() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_zero_alap_boundary.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for (mode, early_start, early_finish) in [
        ("base", "2027-01-18 08:00", "2027-01-18 08:00"),
        ("successor_ff", "2027-01-18 08:00", "2027-01-18 08:00"),
        ("no_alap", "2026-12-16 08:00", "2026-12-16 08:00"),
        ("one_hour", "2027-01-16 16:00", "2027-01-16 17:00"),
    ] {
        let mut project = original.clone();
        let task = project.activities.iter_mut().find(|a| a.id == "A1300").unwrap();
        if mode == "no_alap" { task.constraints.clear(); }
        if mode == "one_hour" { task.duration_hours = Hours::from_whole(1); task.remaining_duration_hours = None; }
        if mode == "successor_ff" {
            project.relationships.iter_mut().find(|r| r.predecessor == "A1300" && r.successor == "A1500")
.unwrap().relationship_type = "FF".into();
        }
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1300").unwrap();
        assert_eq!(task.values["early_start_date"], early_start, "{mode}");
        assert_eq!(task.values["early_end_date"], early_finish, "{mode}");
    }
}
