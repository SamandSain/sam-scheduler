use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn completed_fs_successor_sets_unstarted_loe_late_finish() {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_completed_fs_successor.json")).unwrap();
    let base: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
    for (lag, expected) in [(0, "2027-07-20 08:30"), (-8, "2027-07-20 17:00"), (8, "2027-07-19 10:30")] {
        let mut p = base.clone();
        p.relationships.iter_mut().find(|r| r.predecessor == "A1020" && r.successor == "A1100").unwrap().lag_hours = serde_json::from_value(serde_json::json!(lag)).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == "A1020").unwrap();
        assert_eq!(a.values["late_end_date"], expected, "lag {lag}");
        assert_eq!(a.values["late_start_date"], expected, "lag {lag}");
    }
}

#[test]
fn completed_fs_successor_bounds_loe_across_successor_type_and_progress() {
    for (source, task_successor, early) in [
        (include_str!("fixtures/compat_loe_completed_fs_successor.json"), true, "2027-08-04 10:15"),
        (include_str!("fixtures/compat_rootloe_succact.json"), false, "2027-07-23 07:00"),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(source).unwrap();
        if task_successor {
            let a = v["input"]["activities"].as_array_mut().unwrap().iter_mut()
.find(|a| a["id"] == "A1100").unwrap();
            a["type"] = "task_dependent".into();
        }
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == "A1020").unwrap();
        assert_eq!(a.values["early_start_date"], early);
        assert_eq!(a.values["late_start_date"], "2027-07-20 08:30");
        assert_eq!(a.values["late_end_date"], "2027-07-20 08:30");
    }
}
