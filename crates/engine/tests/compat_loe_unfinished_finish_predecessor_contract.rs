use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn unfinished_finish_targeting_predecessor_bounds_loe_early_finish() {
    for (source, expected) in [
        (include_str!("fixtures/compat_ffpred_pred_sf.json"), "2027-05-24 10:00"),
        (include_str!("fixtures/compat_ffpred_predact.json"), "2027-06-08 12:30"),
    ] {
        let v: serde_json::Value = serde_json::from_str(source).unwrap();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == "A1030").unwrap().values["early_end_date"], expected);
    }
}

#[test]
fn signed_lag_on_unfinished_finish_predecessor_bounds_loe_finish() {
    for (source, lag, expected) in [
        (include_str!("fixtures/compat_ffpred_pred_sf.json"), 8, "2027-05-24 16:30"),
        (include_str!("fixtures/compat_ffpred_pred_sf.json"), -8, "2027-05-20 16:30"),
        (include_str!("fixtures/compat_ffpred_predact.json"), 8, "2027-06-08 16:30"),
        (include_str!("fixtures/compat_ffpred_predact.json"), -8, "2027-06-07 16:30"),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(source).unwrap();
        let rel = v["input"]["relationships"].as_array_mut().unwrap().iter_mut()
.find(|r| r["predecessor"] == "A1010" && r["successor"] == "A1030").unwrap();
        rel["lag_hours"] = lag.into();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == "A1030").unwrap().values["early_end_date"], expected, "lag {lag}");
    }
}
