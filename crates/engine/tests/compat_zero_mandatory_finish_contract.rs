use sam_domain::schedule::{Hours, ProjectSnapshot, ScheduleSettings};

#[test]
fn zero_duration_mandatory_finish_uses_next_working_start() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_zero_mandatory_finish.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for (date, hours, start, finish) in [
        ("2027-02-17 16:59", 0, "2027-02-17 16:59", "2027-02-17 16:59"),
        ("2027-02-17 17:00", 0, "2027-02-18 08:00", "2027-02-18 08:00"),
        ("2027-02-17 17:01", 0, "2027-02-18 08:00", "2027-02-18 08:00"),
        ("2027-02-17 17:00", 1, "2027-02-17 16:00", "2027-02-17 17:00"),
    ] {
        let mut project = original.clone();
        let task = project.activities.iter_mut().find(|a| a.id == "A1120").unwrap();
        task.constraints[0]["date"] = date.into();
        task.duration_hours = Hours::from_whole(hours);
        task.remaining_duration_hours = None;
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1120").unwrap();
        assert_eq!(task.values["early_start_date"], start, "{date}, {hours}h");
        assert_eq!(task.values["early_end_date"], finish, "{date}, {hours}h");
    }
}
