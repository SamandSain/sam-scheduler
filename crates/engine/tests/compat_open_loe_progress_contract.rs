use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn open_started_loe_with_unstarted_predecessors_loses_progress() {
    for (fixture, target, remove_successor, expected_early, expected_late) in [
        (include_str!("fixtures/compat_q9_prog_base.json"), "A1140", true, "2026-07-01 20:00", "2026-07-12 00:00"),
        (include_str!("fixtures/compat_q8_open_pred_wait.json"), "A1250", false, "2026-05-26 07:00", "2026-06-22 17:00"),
    ] {
        let v: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let mut p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        if remove_successor {
            p.relationships.retain(|r| r.predecessor != target);
        }
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == target).unwrap();
        assert_eq!(a.values["early_start_date"], expected_early, "{target}");
        assert_eq!(a.values["early_end_date"], expected_early, "{target}");
        assert_eq!(a.values["late_start_date"], expected_late, "{target}");
    }
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_q9_prog_base.json")).unwrap();
    let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
    let out = sam_engine::compat::calculate(&p, &s).unwrap();
    assert_eq!(out.iter().find(|a| a.key.activity == "A1140").unwrap().values["late_start_date"], "2026-06-24 21:45");
}
