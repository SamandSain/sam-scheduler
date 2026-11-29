use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

// The critical activity method leaves Level of Effort and Mandatory dates and float alone.
#[test]
fn longest_path_on_loe_and_mandatory_networks_schedules_dates_and_traces_membership() {
    for source in [
        include_str!("fixtures/compat_loe_actual_dates_started_ss.json"),
        include_str!("fixtures/compat_loe_completed_fs_milestone.json"),
        include_str!("fixtures/compat_mandatory_start_late.json"),
    ] {
        let v: serde_json::Value = serde_json::from_str(source).unwrap();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let mut longest: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        longest.critical_method = "longest_path".into();
        let mut total = longest.clone();
        total.critical_method = "total_float".into();

        let by_longest = sam_engine::compat::calculate(&p, &longest).unwrap();
        let by_total = sam_engine::compat::calculate(&p, &total).unwrap();
        assert_eq!(by_longest.len(), by_total.len());
        for (l, t) in by_longest.iter().zip(&by_total) {
            assert_eq!(l.key, t.key);
            for field in ["early_start_date", "early_end_date", "late_start_date", "late_end_date",
                "total_float_hr_cnt", "free_float_hr_cnt", "remain_drtn_hr_cnt"] {
                assert_eq!(l.values[field], t.values[field], "{} {field}", l.key.activity);
            }
            assert!(matches!(l.values["sam_longest_path_v1"].as_str(), "Y" | "N" | "not_calculated"));
            assert!(!t.values.contains_key("sam_longest_path_v1"));
        }
    }
}

// An ALAP and progressed network is inside the admitted dimensions: membership is calculated.
#[test]
fn longest_path_on_an_alap_progressed_network_calculates_membership() {
    for source in [
        include_str!("fixtures/compat_alapss_base.json"),
        include_str!("fixtures/compat_alapss_succact.json"),
    ] {
        let v: serde_json::Value = serde_json::from_str(source).unwrap();
        let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
        let mut longest: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
        longest.critical_method = "longest_path".into();
        let rows = sam_engine::compat::calculate(&p, &longest).unwrap();
        assert!(rows.iter().all(|a| matches!(a.values["sam_longest_path_v1"].as_str(), "Y" | "N")));
        assert!(rows.iter().any(|a| a.values["sam_longest_path_v1"] == "Y"));
        assert!(rows.iter().all(|a| !a.values.contains_key("sam_longest_path_probe_v1")));
    }
}

// Two projects opened together, joined by a link, with float taken to the latest finish of all
// of them (the shape the standard behaviour was captured on in MOM5): membership is calculated, and the path ends at
// the latest finish of the whole set, so a project that finishes strictly earlier and has no
// driving link into the later chain carries no Longest Path activity. Each Project float scope
// with the same link stays outside the profile. The comparison (MOM5's 10 activities) is run
// in the end testing, not here.
fn linked_pair() -> (ProjectSnapshot, ProjectSnapshot, ScheduleSettings, sam_domain::workspace::InterprojectRelationship) {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_alapss_base.json")).unwrap();
    let a: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let mut b = a.clone();
    b.case_id = "linked-b".into();
    b.project.id = "linked-b".into();
    let mut settings: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
    settings.critical_method = "longest_path".into();
    settings.float_end_date = "all_projects".into();
    let end = |p: &ProjectSnapshot| serde_json::json!({
        "project": p.project.id, "activity": "A1000", "source_project_id": p.project.id, "source_activity_id": "A1000"
    });
    let link = serde_json::from_value(serde_json::json!({
        "source_id": "LP-LINK-1", "predecessor": end(&a), "successor": end(&b), "relationship_type": "FS", "lag_hours": 0
    })).unwrap();
    (a, b, settings, link)
}

#[test]
fn linked_projects_opened_together_calculate_longest_path_to_the_latest_finish_of_all() {
    let (a, b, settings, link) = linked_pair();
    let members = [
        sam_engine::LinkedScheduleMember { input: &a, resources: &[] },
        sam_engine::LinkedScheduleMember { input: &b, resources: &[] },
    ];
    let outcomes = sam_engine::calculate_linked_schedule(&members, &settings, &[link]).unwrap();
    let all: Vec<_> = outcomes.iter().flat_map(|o| &o.activities).collect();
    assert!(all.iter().all(|r| matches!(r.values["sam_longest_path_v1"].as_str(), "Y" | "N")), "calculated, not refused");
    assert!(all.iter().any(|r| r.values["sam_longest_path_v1"] == "Y"));
    // The latest open finish across both projects.
    let latest = |o: &sam_engine::ScheduleOutcome| o.activities.iter()
.filter(|r| r.values["remain_drtn_hr_cnt"] != "0")
.filter_map(|r| r.values.get("early_end_date").cloned()).max();
    let (la, lb) = (latest(&outcomes[0]), latest(&outcomes[1]));
    for (own, other, o) in [(&la, &lb, &outcomes[0]), (&lb, &la, &outcomes[1])] {
        if own < other {
            assert!(o.activities.iter().all(|r| r.values["sam_longest_path_v1"] == "N"),
                "a project that finishes earlier carries no Longest Path activity");
        }
    }
}

// Since B04 LP-REST-2, Each Project float scope traces each project's own path from its own
// latest finish.
#[test]
fn linked_projects_under_each_project_float_scope_trace_each_projects_own_path() {
    let (a, b, mut settings, link) = linked_pair();
    settings.float_end_date = "each_project".into();
    let members = [
        sam_engine::LinkedScheduleMember { input: &a, resources: &[] },
        sam_engine::LinkedScheduleMember { input: &b, resources: &[] },
    ];
    let outcomes = sam_engine::calculate_linked_schedule(&members, &settings, &[link]).unwrap();
    assert!(outcomes.iter().flat_map(|o| &o.activities).all(|r| matches!(r.values["sam_longest_path_v1"].as_str(), "Y" | "N")));
    for o in &outcomes {
        assert!(o.activities.iter().any(|r| r.values["sam_longest_path_v1"] == "Y"), "each project seeds its own path");
    }
}
