use sam_domain::schedule::{Hours, ProjectSnapshot, ScheduleSettings};

#[test]
fn zero_duration_mandatory_start_late_dates_use_previous_finish_boundary() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_zero_mandatory_start.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for (date, hours, late_start, late_finish) in [
        ("2027-05-11 07:59", 0, "2027-05-10 16:00", "2027-05-10 16:00"),
        ("2027-05-11 08:00", 0, "2027-05-10 16:00", "2027-05-10 16:00"),
        ("2027-05-11 08:01", 0, "2027-05-11 08:01", "2027-05-11 08:01"),
        ("2027-05-11 08:00", 1, "2027-05-11 08:00", "2027-05-11 09:00"),
    ] {
        let mut project = original.clone();
        let task = project.activities.iter_mut().find(|a| a.id == "A1060").unwrap();
        task.constraints[0]["date"] = date.into();
        task.duration_hours = Hours::from_whole(hours);
        task.remaining_duration_hours = None;
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1060").unwrap();
        assert_eq!(task.values["late_start_date"], late_start, "{date}, {hours}h");
        assert_eq!(task.values["late_end_date"], late_finish, "{date}, {hours}h");
    }
}
