use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn mandatory_start_does_not_override_earlier_network_late_start() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_mandatory_start_late.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for mode in ["base", "no_constraint", "drop_link"] {
        let mut project = original.clone();
        if mode == "no_constraint" {
            project.activities.iter_mut().find(|a| a.id == "A1170").unwrap().constraints.clear();
        }
        if mode == "drop_link" {
            project.relationships.retain(|r| !(r.predecessor == "A1130" && r.successor == "A1170"));
        }
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let mandatory = result.iter().find(|a| a.key.activity == "A1170").unwrap();
        assert_eq!(mandatory.values["late_start_date"], "2027-06-28 08:00", "{mode}");
        assert_eq!(mandatory.values["late_end_date"], "2027-07-02 17:00", "{mode}");
        let predecessor = result.iter().find(|a| a.key.activity == "A1130").unwrap();
        let expected = if mode == "drop_link" { "2027-06-30 12:00" } else { "2027-06-27 18:00" };
        assert_eq!(predecessor.values["late_end_date"], expected, "{mode}");
    }
}
