use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn started_alap_uses_unfinished_successor_early_bound() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_alap_started_completed_successor.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for (mode, start, finish) in [
        ("base", "2027-05-24 12:45", "2027-05-25 11:00"),
        ("drop_sf", "2027-05-24 12:45", "2027-05-25 11:00"),
        ("sf_to_ss", "2027-05-24 12:45", "2027-05-25 11:00"),
        ("no_alap", "2027-05-12 08:00", "2027-05-13 06:15"),
    ] {
        let mut project = original.clone();
        if mode == "no_alap" {
            project.activities.iter_mut().find(|a| a.id == "A1110").unwrap().constraints.clear();
        }
        if mode == "drop_sf" {
            project.relationships.retain(|r| !(r.predecessor == "A1110" && r.successor == "A1190"));
        }
        if mode == "sf_to_ss" {
            project.relationships.iter_mut().find(|r| r.predecessor == "A1110" && r.successor == "A1190")
.unwrap().relationship_type = "SS".into();
        }
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1110").unwrap();
        assert_eq!(task.values["early_start_date"], start, "{mode}");
        assert_eq!(task.values["early_end_date"], finish, "{mode}");
    }
}

#[test]
fn started_alap_with_already_started_successor_keeps_held_dates() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_alap_started_active_successor.json"
)).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let task = result.iter().find(|a| a.key.activity == "A1080").unwrap();
    assert_eq!(task.values["early_start_date"], "2027-02-15 13:00");
    assert_eq!(task.values["early_end_date"], "2027-02-25 11:30");
}
