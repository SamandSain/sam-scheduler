use sam_domain::schedule::{Hours, ProjectSnapshot, ScheduleSettings, Wbs};
use serde_json::json;

#[test]
fn started_wbs_uses_finish_float_with_progress_override() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_wbs_override.json"
)).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(fixture["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(fixture["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    for (id, total) in [("S1320", "231.5"), ("S1330", "0"), ("S1340", "0")] {
        let summary = result.iter().find(|a| a.key.activity == id).unwrap();
        assert_eq!(summary.values["total_float_hr_cnt"], total, "{id}");
    }
}

#[test]
fn stale_started_summary_with_unstarted_members_uses_minimum_float() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/compat_wbs_unstarted_members.json"
)).unwrap();
    let project: ProjectSnapshot = serde_json::from_value(fixture["input"].clone()).unwrap();
    let settings: ScheduleSettings = serde_json::from_value(fixture["settings"].clone()).unwrap();
    let result = sam_engine::compat::calculate(&project, &settings).unwrap();
    let summary = result.iter().find(|a| a.key.activity == "S1320").unwrap();
    assert_eq!(summary.values["total_float_hr_cnt"], "-90");
}

// The task and summary calendars retain the intervals and closures affecting
// GEN5-21 A1020's planned window. This reduced case uses Total Float because
// the full reference project requested Longest Path.
fn gen5_21_rollup() -> (ProjectSnapshot, ScheduleSettings) {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/compat_wbs_unstarted_members.json")).unwrap();
    let mut project: ProjectSnapshot = serde_json::from_value(fixture["input"].clone()).unwrap();
    let mut settings: ScheduleSettings = serde_json::from_value(fixture["settings"].clone()).unwrap();
    settings.critical_method = "total_float".into();
    settings.progress_mode = "actual_dates".into();
    project.project.planned_start = "2026-01-26 08:00".into();
    project.project.data_date = "2026-01-29 08:00".into();
    project.project.must_finish_by = Some("2026-03-14 17:00".into());
    project.relationships.clear();
    project.wbs = vec![Wbs { id: "P2".into(), parent: None }];

    project.calendar.id = "six-day".into();
    project.calendar.working_weekdays = (1..=6).collect();
    project.calendar.work_intervals = vec![
        ["08:00".into(), "12:00".into()],
        ["13:00".into(), "17:00".into()],
    ];
    project.calendar.weekday_intervals.clear();
    project.calendar.exceptions = vec![
        json!({"kind": "sam_dated_override_v1", "date": "2026-01-28", "work_intervals": []}),
        json!({"kind": "sam_dated_override_v1", "date": "2026-01-31", "work_intervals": []}),
    ];
    let mut summary_calendar = project.calendar.clone();
    summary_calendar.id = "all-day".into();
    summary_calendar.working_weekdays = (1..=7).collect();
    summary_calendar.work_intervals = vec![["00:00".into(), "24:00".into()]];
    summary_calendar.exceptions = vec![
        json!({"kind": "sam_dated_override_v1", "date": "2026-01-30", "work_intervals": []}),
    ];
    project.additional_calendars = vec![summary_calendar];

    let mut task = project.activities[0].clone();
    task.id = "A1020".into();
    task.wbs = "P2".into();
    task.calendar = "six-day".into();
    task.status = "in_progress".into();
    task.actual_start = Some("2026-01-27 07:30".into());
    task.duration_hours = Hours::from_whole(48);
    task.remaining_duration_hours = Some(task.duration_hours);
    let mut summary = task.clone();
    summary.id = "S1380".into();
    summary.activity_type = "wbs_summary".into();
    summary.calendar = "all-day".into();
    summary.duration_hours = Hours::from_whole(123);
    summary.remaining_duration_hours = Some(Hours::from_whole(105));
    project.activities = vec![task, summary];
    (project, settings)
}

#[test]
fn summary_rollup_uses_planned_start_on_member_calendar() {
    let (project, settings) = gen5_21_rollup();
    let result = sam_engine::calculate_schedule(&project, &settings, &[]).unwrap();
    let summary = &result.updated_activities["S1380"];
    assert_eq!(summary.duration_hours, Hours::from_whole(177));
    assert_eq!(summary.actual_start.as_deref(), Some("2026-01-27 07:30"));
    assert!(!result.updated_activities.contains_key("A1020"));
}

fn add_slow_completed_task(project: &mut ProjectSnapshot, wbs: &str) {
    let mut slow_calendar = project.calendar.clone();
    slow_calendar.id = "one-hour-per-week".into();
    slow_calendar.working_weekdays = vec![1];
    slow_calendar.work_intervals = vec![["08:00".into(), "09:00".into()]];
    project.additional_calendars.push(slow_calendar);
    let mut outside = project.activities[0].clone();
    outside.id = "DONE".into();
    outside.wbs = wbs.into();
    outside.calendar = "one-hour-per-week".into();
    outside.status = "completed".into();
    outside.duration_hours = Hours::from_whole(6_000);
    outside.remaining_duration_hours = Some(Hours::ZERO);
    outside.actual_finish = Some("2026-01-28 08:00".into());
    project.activities.push(outside);
}

#[test]
fn unrelated_completed_work_does_not_extend_summary_horizon() {
    let (mut project, settings) = gen5_21_rollup();
    project.wbs.push(Wbs { id: "outside".into(), parent: None });
    add_slow_completed_task(&mut project, "outside");
    let result = sam_engine::calculate_schedule(&project, &settings, &[]).unwrap();
    assert_eq!(result.updated_activities["S1380"].duration_hours, Hours::from_whole(177));
    assert!(!result.updated_activities.contains_key("DONE"));
}

#[test]
fn planned_summary_uses_actual_calendar_capacity_after_the_estimate_hits_the_cap() {
    let (mut project, settings) = gen5_21_rollup();
    // On this calendar, 6,000 hours require about 42,000 days. The planned
    // span estimate is twice as large and would have refused this rollup.
    add_slow_completed_task(&mut project, "P2");
    let result = sam_engine::calculate_schedule(&project, &settings, &[]).unwrap();
    assert!(result.updated_activities["S1380"].duration_hours > Hours::from_whole(6_000));

    // 12,000 hours need about 84,000 days on the same calendar. The ordinary
    // pass can still finish, but the summary's planned-finish lookup must fail.
    project.activities.iter_mut().find(|a| a.id == "DONE").unwrap().duration_hours = Hours::from_whole(12_000);
    let error = sam_engine::calculate_schedule(&project, &settings, &[]).err().unwrap();
    assert_eq!(error, "S1380: Calculated date is outside the calculation horizon");
}

#[test]
fn total_work_on_parallel_branches_can_exceed_the_horizon_estimate() {
    let (mut project, settings) = gen5_21_rollup();
    project.project.must_finish_by = None;
    project.wbs.push(Wbs { id: "outside".into(), parent: None });
    add_slow_completed_task(&mut project, "outside");
    let task = project.activities.last_mut().unwrap();
    task.id = "SLOW1".into();
    task.status = "not_started".into();
    task.actual_start = None;
    task.actual_finish = None;
    task.duration_hours = Hours::from_whole(3_000);
    task.remaining_duration_hours = None;
    let mut parallel = task.clone();
    parallel.id = "SLOW2".into();
    let early_finish = |p: &ProjectSnapshot| {
        sam_engine::compat::calculate(p, &settings).unwrap().into_iter()
.filter(|row| row.key.activity.starts_with("SLOW"))
.map(|row| row.values["early_end_date"].clone()).collect::<Vec<_>>()
    };
    let single = early_finish(&project);
    project.activities.push(parallel);
    assert_eq!(early_finish(&project), [single[0].clone(), single[0].clone()]);
}

#[test]
fn loe_completion_skips_the_summary_planned_horizon() {
    let (mut project, settings) = gen5_21_rollup();
    add_slow_completed_task(&mut project, "P2");
    let mut loe = project.activities[0].clone();
    loe.id = "LOE".into();
    loe.activity_type = "level_of_effort".into();
    project.activities.push(loe);

    let result = sam_engine::calculate_schedule(&project, &settings, &[]).unwrap();
    let loe = &result.updated_activities["LOE"];
    assert_eq!(loe.status, "completed");
    assert_eq!(loe.actual_finish.as_deref(), Some(project.project.data_date.as_str()));
    let original = &project.activities[1];
    let summary = result.updated_activities.get(&original.id).unwrap_or(original);
    assert_eq!(summary.duration_hours, Hours::from_whole(123));
}

#[test]
fn loe_keeps_calendar_range_when_a_summary_drops_its_planned_rollup() {
    let (mut project, mut settings) = gen5_21_rollup();
    project.project.planned_start = "2027-05-20 06:00".into();
    project.project.data_date = "2027-05-21 06:00".into();
    project.project.must_finish_by = None;
    settings.lag_calendar = "successor".into();

    project.calendar.working_weekdays = (1..=7).collect();
    project.calendar.work_intervals = vec![["06:00".into(), "18:00".into()]];
    project.calendar.exceptions.clear();
    let mut closed = project.calendar.clone();
    closed.id = "closed".into();
    let first_closed = chrono::NaiveDate::from_ymd_opt(2027, 5, 21).unwrap();
    closed.exceptions = (0..3_750).map(|offset| {
        let date = first_closed + chrono::Duration::days(offset);
        json!({"kind": "sam_dated_override_v1", "date": date.to_string(), "work_intervals": []})
    }).collect();
    project.additional_calendars = vec![closed];
    project.wbs.push(Wbs { id: "outside".into(), parent: None });

    let mut done = project.activities[0].clone();
    done.id = "DONE".into();
    done.status = "completed".into();
    done.actual_start = Some("2027-05-20 06:00".into());
    done.actual_finish = Some("2027-05-20 18:00".into());
    done.duration_hours = Hours::from_whole(800);
    done.remaining_duration_hours = Some(Hours::ZERO);
    let mut summary = done.clone();
    summary.id = "SUMMARY".into();
    summary.activity_type = "wbs_summary".into();
    let mut follow = done.clone();
    follow.id = "FOLLOW".into();
    follow.wbs = "outside".into();
    follow.status = "not_started".into();
    follow.actual_start = None;
    follow.actual_finish = None;
    follow.duration_hours = Hours::from_whole(8);
    follow.remaining_duration_hours = Some(follow.duration_hours);
    let mut loe = follow.clone();
    loe.id = "LOE".into();
    loe.activity_type = "level_of_effort".into();
    loe.calendar = "closed".into();
    let mut closing = loe.clone();
    closing.id = "CLOSING".into();
    closing.wbs = done.wbs.clone();
    closing.calendar = done.calendar.clone();
    closing.status = "in_progress".into();
    closing.actual_start = done.actual_start.clone();
    project.activities = vec![done, summary, loe, follow, closing];
    project.relationships = serde_json::from_value(json!([
        {"predecessor": "DONE", "successor": "LOE", "type": "FS", "lag_hours": 8},
        {"predecessor": "LOE", "successor": "FOLLOW", "type": "FS", "lag_hours": 0}
    ])).unwrap();

    let result = sam_engine::calculate_schedule(&project, &settings, &[]).unwrap();
    assert_eq!(result.updated_activities["CLOSING"].status, "completed");
    // The FS link would start the LOE at 2037-08-26 14:00, long after the Data Date: The 25.12 release leaves such a Not Started LOE
    // Not Started, so no actual start is written.
    assert_eq!(result.updated_activities.get("LOE").and_then(|a| a.actual_start.as_deref()), None);
}
