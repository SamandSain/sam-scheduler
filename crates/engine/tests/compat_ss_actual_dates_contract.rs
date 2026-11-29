use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn actual_dates_uses_elapsed_started_ss_event() {
    for (fixture, early_start, early_finish) in [
        (include_str!("fixtures/compat_ss_actual_base.json"), "2027-04-14 06:00", "2027-06-03 16:30"),
        (include_str!("fixtures/compat_ss_actual_drop-ss.json"), "2027-04-14 06:00", "2027-06-03 16:30"),
        (include_str!("fixtures/compat_ss_actual_ss-to-fs.json"), "2027-04-21 10:15", "2027-06-14 10:15"),
        (include_str!("fixtures/compat_ss_actual_pred-unstart.json"), "2027-04-21 09:00", "2027-06-14 09:00"),
    ] {
        let source: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let project: ProjectSnapshot = serde_json::from_value(source["input"].clone()).unwrap();
        let settings: ScheduleSettings = serde_json::from_value(source["settings"].clone()).unwrap();
        let result = sam_engine::compat::calculate(&project, &settings).unwrap();
        let task = result.iter().find(|a| a.key.activity == "A1180").unwrap();
        assert_eq!(task.values["early_start_date"], early_start);
        assert_eq!(task.values["early_end_date"], early_finish);
    }
}

#[test]
fn actual_dates_started_ss_successor_uses_predecessor_actual_start_and_full_lag() {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_ss_actual_both_started.json")).unwrap();
    let p: sam_domain::schedule::ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let s: sam_domain::schedule::ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
    let out = sam_engine::compat::calculate(&p, &s).unwrap();
    let a = out.iter().find(|a| a.key.activity == "A1180").unwrap();
    assert_eq!(a.values["early_start_date"], "2027-04-14 13:30");
    assert_eq!(a.values["early_end_date"], "2027-06-07 13:30");
    let pred = out.iter().find(|a| a.key.activity == "A1170").unwrap();
    assert_eq!(pred.values["free_float_hr_cnt"], "262.75");
}
