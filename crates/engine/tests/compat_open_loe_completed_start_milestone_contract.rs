use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn open_started_loe_uses_finish_after_completed_start_milestone() {
    for (source, expected) in [
        (include_str!("fixtures/compat_open_base.json"), "2026-06-22 17:00"),
        (include_str!("fixtures/compat_open_lag_plus8.json"), "2026-06-22 17:00"),
        (include_str!("fixtures/compat_open_pred_task.json"), "2026-05-21 07:00"),
        (include_str!("fixtures/compat_open_pred_finish.json"), "2026-05-21 07:00"),
    ] {
        let v: serde_json::Value = serde_json::from_str(source).unwrap();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == "A1250").unwrap().values["late_start_date"], expected);
    }
}

#[test]
fn open_started_loe_uses_predecessor_bound_with_signed_lag_and_progress_mode() {
    for (lag, mode, expected) in [
        (-8, "retained_logic", "2026-06-22 09:00"),
        (0, "retained_logic", "2026-06-22 17:00"),
        (8, "retained_logic", "2026-06-22 17:00"),
        (0, "actual_dates", "2026-05-21 07:00"),
        (0, "progress_override", "2026-06-22 17:00"),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_open_base.json")).unwrap();
        v["input"]["relationships"][0]["lag_hours"] = lag.into();
        v["settings"]["progress_mode"] = mode.into();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == "A1250").unwrap().values["late_start_date"], expected, "lag {lag} mode {mode}");
    }
}
