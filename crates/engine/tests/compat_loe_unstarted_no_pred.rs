use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn unstarted_loe_with_successors_and_no_predecessors_stays_unstarted() {
    let source: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_unstarted_no_pred.json")).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let loe = result.iter().find(|a| a.key.activity == "A1020").unwrap();
    assert_eq!(loe.values["late_end_date"], "2027-07-20 08:30");
}
