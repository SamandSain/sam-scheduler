use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

/// The 22.12 release and 25.12 both hold q8-g18l-actual A1040 late start 2026-09-24 11:30, its Not Started SS predecessor A1030's bound, not its actual start
/// (Thu 15 Oct 17:00): the cap22 recapture of both versions (evidence compat-22-vs-25/loe-late-dates.tsv). The 48 development LOEs that take their actual
/// start have no earlier Not Started start predecessor.
#[test]
fn loe_uses_started_ss_successor_actual_start_for_late_bound() {
    for (release, a1040_actual) in [(sam_domain::compat_version::P22_12, "2026-09-24 11:30"), (sam_domain::compat_version::P25_12, "2026-09-24 11:30")] {
    sam_domain::compat_version::set_release_override(Some(release));
    for (source, target, expected) in [
        (include_str!("fixtures/compat_loe_started_ss_base.json"), "A1040", "2026-09-01 11:00"),
        (include_str!("fixtures/compat_loe_started_ss_actual.json"), "A1020", "2026-10-08 12:00"),
        (include_str!("fixtures/compat_loe_started_ss_actual.json"), "A1040", a1040_actual),
        (include_str!("fixtures/compat_loe_started_ss_no_constraint.json"), "A1040", "2026-10-22 09:30"),
    ] {
        let v: serde_json::Value = serde_json::from_str(source).unwrap();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        assert_eq!(out.iter().find(|a| a.key.activity == target).unwrap().values["late_start_date"], expected, "{release:?} {target}");
    }
    }
    sam_domain::compat_version::set_release_override(None);
}
