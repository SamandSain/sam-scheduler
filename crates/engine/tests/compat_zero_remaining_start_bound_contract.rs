use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn zero_remaining_task_uses_previous_finish_at_start_bound() {
    for (link, lag, expected) in [
        ("SS", 4, "2026-10-08 12:00"),
        ("SS", 0, "2026-10-08 17:00"),
        ("SS", -4, "2026-10-08 17:00"),
        ("FS", 4, "2026-10-08 12:00"),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_started_ss_base.json")).unwrap();
        let r = v["input"]["relationships"].as_array_mut().unwrap().iter_mut()
.find(|r| r["predecessor"] == "A1130" && r["successor"] == "A1140").unwrap();
        r["type"] = link.into();
        r["lag_hours"] = lag.into();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == "A1130").unwrap();
        assert_eq!(a.values["late_start_date"], expected, "{link} {lag}");
        assert_eq!(a.values["late_end_date"], expected, "{link} {lag}");
    }
}
