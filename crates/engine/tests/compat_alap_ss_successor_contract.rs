use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn unstarted_alap_follows_unstarted_ss_successor_with_signed_lag() {
    for (source, lag, retained, start, finish) in [
        (include_str!("fixtures/compat_alapss_base.json"), 8, false, "2027-09-21 08:00", "2027-11-09 17:00"),
        (include_str!("fixtures/compat_alapss_base.json"), 0, false, "2027-09-21 08:00", "2027-11-09 17:00"),
        (include_str!("fixtures/compat_alapss_base.json"), -8, false, "2027-09-21 16:00", "2027-11-10 16:00"),
        (include_str!("fixtures/compat_alapss_base.json"), 8, true, "2027-09-21 08:00", "2027-11-09 17:00"),
        (include_str!("fixtures/compat_alapss_succact.json"), 8, false, "2027-06-04 08:00", "2027-07-26 17:00"),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(source).unwrap();
        let r = v["input"]["relationships"].as_array_mut().unwrap().iter_mut()
.find(|r| r["predecessor"] == "A1100" && r["successor"] == "A1190").unwrap();
        r["lag_hours"] = lag.into();
        if retained { v["settings"]["progress_mode"] = "retained_logic".into(); }
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let task = out.iter().find(|a| a.key.activity == "A1100").unwrap();
        assert_eq!(task.values["early_start_date"], start, "lag {lag}, retained {retained}");
        assert_eq!(task.values["early_end_date"], finish, "lag {lag}, retained {retained}");
    }
}
