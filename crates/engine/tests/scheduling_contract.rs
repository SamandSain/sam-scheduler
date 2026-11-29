use sam_domain::schedule::{ProjectSnapshot, Relationship, ScheduleSettings};
use sam_engine::calculate;

fn fixture() -> (ProjectSnapshot, ScheduleSettings) {
    (
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/first-schedule/input-before.json"
))
.unwrap(),
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/first-schedule/settings.json"
))
.unwrap(),
)
}
#[test]
fn first_observed_compat_chain_has_exact_dates_and_float() {
    let (p, s) = fixture();
    let r = calculate(&p, &s).unwrap();
    assert_eq!(r[0].values["early_start_date"], "2026-11-09 08:00");
    assert_eq!(r[0].values["early_end_date"], "2026-11-10 17:00");
    assert_eq!(r[1].values["early_start_date"], "2026-11-11 08:00");
    assert_eq!(r[1].values["early_end_date"], "2026-11-13 17:00");
    for a in r {
        assert_eq!(a.values["early_start_date"], a.values["late_start_date"]);
        assert_eq!(a.values["early_end_date"], a.values["late_end_date"]);
        assert_eq!(a.values["total_float_hr_cnt"], "0");
        assert_eq!(a.values["free_float_hr_cnt"], "0");
    }
}
#[test]
fn synthetic_shift_weekend_and_leap_day_arithmetic() {
    let (mut p, s) = fixture();
    p.project.planned_start = "2028-02-28 11:00".into();
    p.project.data_date = p.project.planned_start.clone();
    p.activities[0].duration_hours = sam_domain::schedule::Hours::from_whole(2);
    p.activities[1].duration_hours = sam_domain::schedule::Hours::from_whole(8);
    let r = calculate(&p, &s).unwrap();
    assert_eq!(r[0].values["early_end_date"], "2028-02-28 14:00");
    assert_eq!(r[1].values["early_end_date"], "2028-02-29 14:00");
    p.project.planned_start = "2026-11-06 16:00".into();
    p.project.data_date = p.project.planned_start.clone();
    let r = calculate(&p, &s).unwrap();
    assert_eq!(r[0].values["early_end_date"], "2026-11-09 09:00");
}
#[test]
fn synthetic_branch_float_and_row_order_are_stable() {
    let (mut p, s) = fixture();
    let mut branch = p.activities[0].clone();
    branch.id = "BRANCH".into();
    branch.duration_hours = sam_domain::schedule::Hours::from_whole(8);
    p.activities.push(branch);
    p.relationships.push(Relationship {
        predecessor: "BRANCH".into(),
        successor: "A1010".into(),
        relationship_type: "FS".into(),
        lag_hours: sam_domain::schedule::SignedHours::ZERO,
    });
    let result = calculate(&p, &s).unwrap();
    let branch = &result[2];
    assert_eq!(branch.key.activity, "BRANCH");
    assert_eq!(branch.values["total_float_hr_cnt"], "8");
    assert_eq!(branch.values["free_float_hr_cnt"], "8");
    assert_eq!(branch.values["late_end_date"], "2026-11-10 17:00");
    p.activities.reverse();
    p.relationships.reverse();
    assert_eq!(
        serde_json::to_value(result).unwrap(),
        serde_json::to_value(calculate(&p, &s).unwrap()).unwrap()
);
}
#[test]
fn invalid_graphs_and_wbs_are_errors() {
    let (mut p, s) = fixture();
    p.relationships.push(Relationship {
        predecessor: "A1010".into(),
        successor: "A1000".into(),
        relationship_type: "FS".into(),
        lag_hours: sam_domain::schedule::SignedHours::ZERO,
    });
    assert!(calculate(&p, &s).unwrap_err().contains("cycle"));
    let (mut p, s) = fixture();
    p.wbs[0].parent = Some("WORK".into());
    assert!(calculate(&p, &s).unwrap_err().contains("WBS cycle"));
    let (mut p, s) = fixture();
    p.activities[1].id = "A1000".into();
    assert!(calculate(&p, &s).is_err());
    let (mut p, s) = fixture();
    p.relationships[0].successor = "EXTERNAL".into();
    assert!(calculate(&p, &s).is_err());
}
#[test]
fn unsupported_rules_never_produce_partial_results() {
    let (p, s) = fixture();
    let mut unknown = s.clone();
    unknown.calculation_rules = Some("unknown".into());
    assert!(calculate(&p, &unknown).is_err());
    let mut v = serde_json::to_value(&p).unwrap();
    v["activities"][0]["early_start_date"] = "2020-01-01 08:00".into();
    assert!(serde_json::from_value::<ProjectSnapshot>(v).is_err());
    let mut changed = p.clone();
    changed.activities[0].actual_start = Some("2026-11-09 08:00".into());
    assert!(calculate(&changed, &s).is_err());
    let mut changed = p.clone();
    changed.relationships[0].relationship_type = "OPAQUE".into();
    assert!(calculate(&changed, &s).is_err());
    let mut changed = p.clone();
    changed
.calendar
.exceptions
.push(serde_json::json!({"date":"2026-11-09"}));
    assert!(calculate(&changed, &s).is_err());
    let mut changed = s.clone();
    changed.level_during_scheduling = true;
    // LEV-1 admits the option on Sam's own rules: leveling runs in the commands layer, so the flag alone
    // leaves the engine's dates unchanged.
    assert_eq!(
        serde_json::to_value(calculate(&p, &changed).unwrap()).unwrap(),
        serde_json::to_value(calculate(&p, &s).unwrap()).unwrap()
);
    // The common engine calculates at minute precision.
    let mut v = serde_json::to_value(&p).unwrap();
    v["activities"][0]["duration_hours"] = serde_json::json!(1.5);
    let part: ProjectSnapshot = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(calculate(&part, &s).unwrap()[0].values["early_end_date"], "2026-11-09 09:30");
    v["activities"][0]["duration_hours"] = serde_json::json!(1.001);
    assert!(serde_json::from_value::<ProjectSnapshot>(v).is_err());
}
#[test]
fn malformed_and_empty_calendars_are_rejected() {
    let (mut p, s) = fixture();
    p.calendar.working_weekdays.clear();
    assert!(calculate(&p, &s).is_err());
    let (mut p, s) = fixture();
    p.calendar.work_intervals[1] = ["11:00".into(), "17:00".into()];
    assert!(calculate(&p, &s).is_err());
    let (mut p, s) = fixture();
    p.project.data_date = "2026-02-30 08:00".into();
    assert!(calculate(&p, &s).is_err());
}

#[test]
fn omitted_rules_use_compat_project_deadline_without_changing_settings() {
    let (mut project, mut settings) = fixture();
    settings.calculation_rules = None;
    project.project.must_finish_by = Some("2026-11-12 17:00".into());
    let rows = calculate(&project, &settings).unwrap();
    assert!(settings.calculation_rules.is_none());
    assert_eq!(rows[1].values["early_end_date"], "2026-11-13 17:00");
    assert_eq!(rows[1].values["late_end_date"], "2026-11-12 17:00");
    assert_eq!(rows[1].values["total_float_hr_cnt"], "-8");
    settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    assert_eq!(serde_json::to_value(rows).unwrap(),
        serde_json::to_value(calculate(&project, &settings).unwrap()).unwrap());
}
