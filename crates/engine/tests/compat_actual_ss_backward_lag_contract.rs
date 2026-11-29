use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn backward_actual_dates_uses_full_ss_lag_from_started_predecessor() {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_partial_ss_lag.json")).unwrap();
    for (mode, lag, start, finish) in [
        ("base", 8, "2027-04-13 15:30", "2027-04-14 06:15"),
        ("negative", -8, "2027-04-14 14:30", "2027-04-14 15:45"),
        ("two", 2, "2027-04-13 15:30", "2027-04-14 06:15"),
        ("sixteen", 16, "2027-04-13 15:30", "2027-04-14 06:15"),
        ("early_off", 8, "2027-04-13 15:30", "2027-04-14 06:15"),
        ("lag24", 8, "2027-04-13 16:30", "2027-04-14 07:15"),
    ] {
        let mut p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        p.relationships.iter_mut().find(|r| r.predecessor == "A1170" && r.successor == "A1180").unwrap().lag_hours = serde_json::from_value(serde_json::json!(lag)).unwrap();
        let mut config = v["settings"].clone();
        if mode == "early_off" { config["start_to_start_lag_from"] = "actual_start".into(); }
        if mode == "lag24" { config["lag_calendar"] = "twenty_four_hour".into(); }
        let s: ScheduleSettings = serde_json::from_value(config).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == "A1170").unwrap();
        assert_eq!(a.values["late_start_date"], start, "{mode} start");
        assert_eq!(a.values["late_end_date"], finish, "{mode} finish");
    }
}
