//! SCHEDULE-002 (MULTI-2): a zero-lag Finish-to-Start link from a closed (reference-only) project to
//! a Not Started task is scheduled under every progressed-activity option, not only Retained Logic.
//! The option acts on progressed activities (the 22.12 release help, Schedule Options), and this task has no
//! progress. Written to be run at the end of the whole build; reference cases confirms against the expected result.
use sam_domain::schedule::{Activity, ProjectSnapshot, ScheduleSettings, SignedHours};
use sam_domain::workspace::{ClosedPeerEvents, ClosedProjectLink};

const PEER_FINISH: &str = "2031-03-03 08:00";
const PEER_LATE: &str = "2031-03-10 08:00";

fn base() -> (ProjectSnapshot, ScheduleSettings, String) {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_alapss_base.json")).unwrap();
    let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
    let with_predecessor: std::collections::BTreeSet<_> = p.relationships.iter().map(|r| r.successor.clone()).collect();
    let local = p
.activities
.iter()
.find(|a: &&Activity| {
            a.status == "not_started"
                && a.activity_type == "task_dependent"
                && a.constraints.is_empty()
                && a.external_early_start.is_none()
                && a.external_late_finish.is_none()
                && !with_predecessor.contains(&a.id)
        })
.expect("the fixture has a plain Not Started task with no predecessor")
.id
.clone();
    (p, s, local)
}

fn link(local: &str, project: &str, events: Option<ClosedPeerEvents>) -> ClosedProjectLink {
    ClosedProjectLink {
        relationship: serde_json::from_value(serde_json::json!({
            "source_id": "CP-1",
            "predecessor": {"project": "closed-peer", "activity": "PEER1", "source_project_id": "900", "source_activity_id": "9001"},
            "successor": {"project": project, "activity": local, "source_project_id": "1", "source_activity_id": "1"},
            "relationship_type": "FS", "lag_hours": 0
        }))
.unwrap(),
        events,
    }
}

fn early_start(p: &ProjectSnapshot, s: &ScheduleSettings, links: &[ClosedProjectLink], local: &str) -> Result<String, String> {
    let outcome = sam_engine::calculate_schedule_with_closed_peers(p, s, &[], links)?;
    Ok(outcome.activities.iter().find(|r| r.key.activity == local).unwrap().values["early_start_date"].clone())
}

#[test]
fn every_progressed_activity_option_honours_the_closed_predecessor() {
    let (p, base_settings, local) = base();
    let events = ClosedPeerEvents { early: PEER_FINISH.into(), late: PEER_LATE.into(), revision: Some(1) };
    let mut starts = Vec::new();
    for mode in ["retained_logic", "progress_override", "actual_dates"] {
        let mut s = base_settings.clone();
        s.progress_mode = mode.into();
        s.ignore_external_relationships = false;
        let links = [link(&local, &p.project.id, Some(events.clone()))];
        let start = early_start(&p, &s, &links, &local).unwrap_or_else(|e| panic!("{mode}: {e}"));
        assert!(start.as_str() >= PEER_FINISH, "{mode}: started {start} before the peer finishes at {PEER_FINISH}");
        starts.push(start);
    }
    assert!(starts.windows(2).all(|w| w[0] == w[1]), "the option does not change a Not Started task's date: {starts:?}");
}

#[test]
fn ignoring_external_relationships_leaves_the_task_on_its_own_dates_under_every_option() {
    let (p, base_settings, local) = base();
    for mode in ["retained_logic", "progress_override", "actual_dates"] {
        let mut s = base_settings.clone();
        s.progress_mode = mode.into();
        s.ignore_external_relationships = true;
        let links = [link(&local, &p.project.id, None)];
        let start = early_start(&p, &s, &links, &local).unwrap_or_else(|e| panic!("{mode}: {e}"));
        assert!(start.as_str() < PEER_FINISH, "{mode}: ignored link still moved the task to {start}");
    }
}

#[test]
fn ignored_finish_to_finish_into_a_milestone_needs_no_closed_peer_date_rule() {
    let (mut p, mut s, local) = base();
    let activity = p.activities.iter_mut().find(|a| a.id == local).unwrap();
    activity.activity_type = "finish_milestone".into();
    activity.duration_hours = sam_domain::schedule::Hours::ZERO;
    activity.remaining_duration_hours = None;
    let events = ClosedPeerEvents { early: PEER_FINISH.into(), late: PEER_LATE.into(), revision: Some(1) };
    let mut ff = link(&local, &p.project.id, Some(events));
    ff.relationship.relationship_type = "FF".into();

    s.ignore_external_relationships = false;
    let error = early_start(&p, &s, std::slice::from_ref(&ff), &local).unwrap_err();
    assert_eq!(error, sam_engine::compat::CLOSED_PEER_REFUSAL);

    s.ignore_external_relationships = true;
    let error = early_start(&p, &s, std::slice::from_ref(&ff), &local).unwrap_err();
    assert_eq!(error, "Closed-peer dates do not agree with Schedule Options");
    ff.events = None;
    // An ignored link leaves the milestone exactly where the ordinary schedule (no closed-peer
    // link at all) puts it. The closed-peer entry point refuses an empty link list by design.
    let local_values = |outcome: sam_engine::ScheduleOutcome| {
        outcome.activities.into_iter().find(|row| row.key.activity == local).unwrap().values
    };
    let ignored = local_values(sam_engine::calculate_schedule_with_closed_peers(&p, &s, &[], &[ff]).unwrap());
    let ordinary = local_values(sam_engine::calculate_schedule(&p, &s, &[]).unwrap());
    assert_eq!(ignored, ordinary);
}

#[test]
fn a_started_task_or_a_nonzero_lag_is_still_refused_with_the_reason_the_report_gives() {
    let (mut p, mut s, local) = base();
    s.ignore_external_relationships = false;
    let events = ClosedPeerEvents { early: PEER_FINISH.into(), late: PEER_LATE.into(), revision: Some(1) };
    let mut lagged = link(&local, &p.project.id, Some(events));
    lagged.relationship.lag_hours = SignedHours::from_whole(8);
    let error = early_start(&p, &s, &[lagged], &local).unwrap_err();
    assert_eq!(error, sam_engine::compat::CLOSED_PEER_REFUSAL);
    let activity = p.activities.iter_mut().find(|a| a.id == local).unwrap();
    assert!(sam_engine::compat::closed_link_refusal(activity, "FS", 0).is_none());
    assert!(sam_engine::compat::closed_link_refusal(activity, "FS", 480).is_some());
    assert!(sam_engine::compat::closed_link_refusal(activity, "SS", 0).is_some());
    activity.status = "in_progress".into();
    assert!(sam_engine::compat::closed_link_refusal(activity, "FS", 0).is_some());
}
