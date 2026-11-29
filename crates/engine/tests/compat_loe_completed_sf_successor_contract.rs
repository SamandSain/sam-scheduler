use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn completed_sf_successor_bounds_started_loe_late_start() {
    for (source, target, remove, expected) in [
        (include_str!("fixtures/compat_completed_sf_g12.json"), "A1190", None, "2026-09-25 09:00"),
        (include_str!("fixtures/compat_completed_sf_g12.json"), "A1190", Some(("A1190", "A1210")), "2026-09-25 09:00"),
        (include_str!("fixtures/compat_completed_sf_g23.json"), "A1140", None, "2026-06-24 21:45"),
        (include_str!("fixtures/compat_completed_sf_g23.json"), "A1140", Some(("A1130", "A1140")), "2026-06-24 21:45"),
        (include_str!("fixtures/compat_completed_sf_g23.json"), "A1140", Some(("A1090", "A1140")), "2026-06-24 21:45"),
    ] {
        let v: serde_json::Value = serde_json::from_str(source).unwrap();
        let mut p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        if let Some((pred, succ)) = remove {
            p.relationships.retain(|r| !(r.predecessor == pred && r.successor == succ));
        }
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == target).unwrap();
        assert_eq!(a.values["late_start_date"], expected, "{target} {remove:?}");
    }
}

#[test]
fn completed_sf_successor_uses_signed_lag_for_loe_late_start() {
    for (lag, expected) in [(-8, "2026-06-25 05:45"), (0, "2026-06-24 21:45"), (8, "2026-06-24 13:45")] {
        let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_completed_sf_g23.json")).unwrap();
        let mut p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        p.relationships.iter_mut().find(|r| r.predecessor == "A1140" && r.successor == "A1250")
.unwrap().lag_hours = serde_json::from_value(serde_json::json!(lag)).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == "A1140").unwrap().values["late_start_date"], expected, "lag {lag}");
    }
}

#[test]
fn actual_dates_ignores_completed_sf_successor_bound() {
    for (pred_start, succ_start, lag, expected) in [
        ("2026-06-19 00:00", "2026-06-19 00:00", 0, "2026-06-19 00:00"),
        ("2026-06-19 00:00", "2026-06-18 00:00", 0, "2026-06-19 00:00"),
        ("2026-06-19 00:00", "2026-06-20 00:00", 0, "2026-06-19 00:00"),
        ("2026-06-18 00:00", "2026-06-19 00:00", 0, "2026-06-18 00:00"),
        ("2026-06-20 00:00", "2026-06-19 00:00", 0, "2026-06-20 00:00"),
        ("2026-06-19 00:00", "2026-06-19 00:00", 8, "2026-06-19 00:00"),
        ("2026-06-19 00:00", "2026-06-19 00:00", -8, "2026-06-19 00:00"),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_completed_sf_actual_q9.json")).unwrap();
        let acts = v["input"]["activities"].as_array_mut().unwrap();
        acts.iter_mut().find(|a| a["id"] == "A1130").unwrap()["actual_start"] = pred_start.into();
        acts.iter_mut().find(|a| a["id"] == "A1250").unwrap()["actual_start"] = succ_start.into();
        let link = v["input"]["relationships"].as_array_mut().unwrap().iter_mut()
.find(|r| r["predecessor"] == "A1140" && r["successor"] == "A1250").unwrap();
        link["lag_hours"] = lag.into();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == "A1140").unwrap().values["late_start_date"], expected, "pred {pred_start}, succ {succ_start}, lag {lag}");
    }
}
