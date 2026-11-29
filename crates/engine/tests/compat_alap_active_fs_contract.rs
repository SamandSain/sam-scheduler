use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn actual_dates_alap_ignores_started_fs_successor() {
    for (lag, link, retained, start, finish) in [
        (8, "FS", false, "2027-06-04 08:00", "2027-07-26 17:00"),
        (0, "FS", false, "2027-06-04 08:00", "2027-07-26 17:00"),
        (-8, "FS", false, "2027-06-04 08:00", "2027-07-26 17:00"),
        (8, "FF", false, "2027-08-10 09:00", "2027-09-29 09:00"),
        (8, "FS", true, "2027-08-02 08:00", "2027-09-20 17:00"),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_alap_active_fs.json")).unwrap();
        let r = v["input"]["relationships"].as_array_mut().unwrap().iter_mut()
.find(|r| r["predecessor"] == "A1100" && r["successor"] == "A1190").unwrap();
        r["lag_hours"] = lag.into();
        r["type"] = link.into();
        if retained { v["settings"]["progress_mode"] = "retained_logic".into(); }
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let task = out.iter().find(|a| a.key.activity == "A1100").unwrap();
        assert_eq!(task.values["early_start_date"], start, "{link} lag {lag}, retained {retained}");
        assert_eq!(task.values["early_end_date"], finish, "{link} lag {lag}, retained {retained}");
    }
}
