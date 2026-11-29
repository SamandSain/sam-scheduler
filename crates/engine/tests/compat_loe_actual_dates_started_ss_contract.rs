use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

/// A started LOE's late start under Actual Dates. The 22.12 release and the 25.12 release give the same values for the probe q7-loels (cap22 recapture of both
/// versions, evidence compat-22-vs-25/loe-late-dates.tsv): A1250, started Tue 27 Oct 07:00, takes the late start of its Not Started SS/FS predecessor A1080
/// (2026-10-05 09:30, 09:00 with no lag, 10-07 14:00 as an FS link), and its actual start when its only start predecessor is one already started
/// (drop_wait). The 48 development LOEs that take their actual start have no earlier Not Started start predecessor.
#[test]
fn actual_dates_started_loe_ignores_started_ss_predecessor_late_bound() {
    let table = [("base", "2026-10-05 09:30"), ("zero", "2026-10-05 09:00"), ("fs", "2026-10-07 14:00"), ("drop_wait", "2026-10-27 07:00"), ("retained", "2026-10-01 14:15")];
    for release in [sam_domain::compat_version::P22_12, sam_domain::compat_version::P25_12] {
    sam_domain::compat_version::set_release_override(Some(release));
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_actual_dates_started_ss.json")).unwrap();
    for (mode, expected) in table {
        let mut p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let mut config = v["settings"].clone();
        if mode == "retained" { config["progress_mode"] = "retained_logic".into(); }
        let s: ScheduleSettings = serde_json::from_value(config).unwrap();
        if mode == "drop_wait" { p.relationships.retain(|r| !(r.predecessor == "A1080" && r.successor == "A1250")); }
        if mode == "zero" || mode == "fs" {
            let r = p.relationships.iter_mut().find(|r| r.predecessor == "A1080" && r.successor == "A1250").unwrap();
            if mode == "zero" { r.lag_hours = serde_json::from_value(serde_json::json!(0)).unwrap(); }
            if mode == "fs" { r.relationship_type = "FS".into(); }
        }
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == "A1250").unwrap();
        assert_eq!(a.values["late_start_date"], expected, "{release:?} {mode}");
    }
    }
    sam_domain::compat_version::set_release_override(None);
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_actual_dates_completed_fs.json")).unwrap();
    let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
    let out = sam_engine::compat::calculate(&p, &s).unwrap();
    assert_eq!(out.iter().find(|a| a.key.activity == "A1020").unwrap().values["late_start_date"], "2027-05-10 08:30");
}
