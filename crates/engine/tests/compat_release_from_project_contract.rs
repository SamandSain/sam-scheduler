//! The engine takes the release from the project's own settings (`ScheduleSettings::compat_release`, read from its file or
//! database) with no environment variable and no override set and the override still wins when set. The In Progress
//! LOE late start under Actual Dates no longer depends on it: The 22.12 release and 25.12 give the same values (cap22 recapture,
//! One test, because the override is process-wide.
use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

fn late_start(project_release: Option<&str>) -> String {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_loe_actual_dates_started_ss.json")).unwrap();
    let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let mut config = v["settings"].clone();
    if let Some(r) = project_release {
        config["rules_release"] = r.into();
    }
    let s: ScheduleSettings = serde_json::from_value(config).unwrap();
    let out = sam_engine::compat::calculate(&p, &s).unwrap();
    out.iter().find(|a| a.key.activity == "A1250").unwrap().values["late_start_date"].to_owned()
}

#[test]
fn the_loe_late_start_rule_is_the_same_for_every_release() {
    assert!(std::env::var(sam_domain::compat_version::RELEASE_ENV).is_err(), "run with SAM_COMPAT_RELEASE unset");
    sam_domain::compat_version::set_release_override(None);
    for release in [Some("22.12"), Some("25.12"), None, Some("24.12")] {
        assert_eq!(late_start(release), "2026-10-05 09:30", "{release:?}");
    }
    for forced in [sam_domain::compat_version::P25_12, sam_domain::compat_version::P22_12] {
        sam_domain::compat_version::set_release_override(Some(forced));
        assert_eq!(late_start(Some("22.12")), "2026-10-05 09:30");
        assert_eq!(late_start(Some("25.12")), "2026-10-05 09:30");
    }
    sam_domain::compat_version::set_release_override(None);
}
