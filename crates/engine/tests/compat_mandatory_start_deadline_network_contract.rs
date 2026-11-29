use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn mandatory_start_after_deadline_uses_deadline_even_with_earlier_successor() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_mandatory_start_deadline_network.json"
)).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    for (id, start, finish) in [
        ("A1230", "2027-07-20 00:00", "2027-07-21 00:00"),
        ("A1160", "2027-07-13 16:30", "2027-07-13 16:30"),
        ("A1140", "2027-06-21 06:00", "2027-07-20 16:30"),
    ] {
        let task = result.iter().find(|a| a.key.activity == id).unwrap();
        assert_eq!(task.values["late_start_date"], start, "{id} late start");
        assert_eq!(task.values["late_end_date"], finish, "{id} late finish");
    }
}
