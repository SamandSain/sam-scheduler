use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn partially_elapsed_ss_lag_does_not_follow_delayed_remaining_start() {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_partial_ss_lag.json")).unwrap();
    for (mode, lag, expected) in [("base", 8, "2027-04-14 13:30"), ("zero", 0, "2027-04-14 06:00"), ("two", 2, "2027-04-14 07:00"), ("sixteen", 16, "2027-04-15 11:30"), ("early_off", 8, "2027-04-14 13:30")] {
        let mut p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        p.relationships.iter_mut().find(|r| r.predecessor == "A1170" && r.successor == "A1180").unwrap().lag_hours = serde_json::from_value(serde_json::json!(lag)).unwrap();
        let mut config = v["settings"].clone();
        if mode == "early_off" { config["start_to_start_lag_from"] = "actual_start".into(); }
        let s: ScheduleSettings = serde_json::from_value(config).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == "A1180").unwrap().values["early_start_date"], expected, "{mode}");
    }
}
