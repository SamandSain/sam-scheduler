use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn root_loe_waits_for_successor_progress() {
    for (source, mode, early, late) in [
        (include_str!("fixtures/compat_rootloe_base.json"), "base", "2027-08-04 10:15", "2027-07-20 08:30"),
        (include_str!("fixtures/compat_rootloe_base.json"), "drop_fs", "2027-08-04 10:15", "2027-07-27 12:30"),
        (include_str!("fixtures/compat_rootloe_base.json"), "done_ff", "2027-08-04 10:15", "2027-07-20 08:30"),
        (include_str!("fixtures/compat_rootloe_base.json"), "succ_ff", "2027-07-23 07:00", "2027-08-05 12:00"),
        (include_str!("fixtures/compat_rootloe_succact.json"), "active", "2027-07-23 07:00", "2027-07-20 08:30"),
        (include_str!("fixtures/compat_rootloe_drop_ss.json"), "complete", "2027-07-23 07:00", ""),
    ] {
        let v: serde_json::Value = serde_json::from_str(source).unwrap();
        let mut p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        if mode == "drop_fs" { p.relationships.retain(|r| !(r.predecessor == "A1020" && r.successor == "A1100")); }
        if mode == "done_ff" { p.relationships.iter_mut().find(|r| r.predecessor == "A1020" && r.successor == "A1100").unwrap().relationship_type = "FF".into(); }
        if mode == "succ_ff" { p.relationships.iter_mut().find(|r| r.predecessor == "A1020" && r.successor == "A1070").unwrap().relationship_type = "FF".into(); }
        let out = sam_engine::compat::calculate(&p, &s).unwrap();
        let a = out.iter().find(|a| a.key.activity == "A1020").unwrap();
        assert_eq!(a.values["early_start_date"], early, "{mode} early");
        if mode != "active" {
            assert_eq!(a.values.get("late_start_date").map(String::as_str).unwrap_or(""), late, "{mode} late");
        }
    }
}
