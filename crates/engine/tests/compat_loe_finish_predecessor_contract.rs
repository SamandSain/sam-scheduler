use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn unstarted_loe_early_finish_includes_ff_predecessor_bound() {
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_loe_finish_predecessor.json"
)).unwrap();
    let original: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    for (remove, successor_type, finish) in [
        (false, "FF", "2027-06-10 16:30"),
        (false, "FS", "2027-06-10 16:30"),
        (true, "FF", "2027-05-19 06:00"),
    ] {
        let mut project = original.clone();
        if remove {
            project.relationships.retain(|r| !(r.predecessor == "A1010" && r.successor == "A1030"));
        }
        project.relationships.iter_mut().find(|r| r.predecessor == "A1030" && r.successor == "A1060")
.unwrap().relationship_type = successor_type.into();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let loe = result.iter().find(|a| a.key.activity == "A1030").unwrap();
        assert_eq!(loe.values["early_end_date"], finish, "remove={remove}, successor={successor_type}");
    }
}
