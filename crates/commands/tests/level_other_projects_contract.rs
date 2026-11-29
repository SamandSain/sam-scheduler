//! project made in SAM: the workspace's projects sharing a Labor Resource ID form the closed-project scope, and a SAM
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::{leveling::{ClosedProjectScope, WorkspaceLevelingProposal}, sha256};
use sam_storage::Workspace;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("sam-level-other-{}-{}.{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), ext))
}

/// A project on Monday 2104-01-07 with resource R (1 unit an hour) on each activity, scheduled and saved.
fn project(store: &mut Workspace, id: &str, activities: &[(&str, u32)]) -> Session {
    let mut s = Session::new(new_document(id, id, "2104-01-07 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}),
    ] {
        reviewed_seed::run(&mut s, v);
    }
    for (activity, hours) in activities {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":activity,"wbs":"ROOT","duration_hours":hours}));
        reviewed_seed::run(&mut s, json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":"R","planned_units_hours":hours.to_string(),"remaining_units_hours":hours.to_string()}));
    }
    s.schedule().unwrap();
    s.save(store).unwrap();
    Session::open(store, id).unwrap()
}

fn level(target: &Session, store: &Workspace, scope: Option<ClosedProjectScope>) -> WorkspaceLevelingProposal {
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sha256(&serde_json::to_vec(target.document()).unwrap()),
        "priorities":[{"activity_id":"A","priority":0}],"closed_projects":scope});
    target.prepare_workspace_leveling(store, &serde_json::to_vec(&request).unwrap()).unwrap()
}

#[test]
fn a_sam_made_project_at_or_above_the_priority_holds_its_shared_resource() {
    let mut store = Workspace::create(&path("db")).unwrap();
    let target = project(&mut store, "TARGET", &[("A", 2)]);
    project(&mut store, "PEER", &[("X", 4)]);
    // PEER shares R (by Resource ID) and holds the default project priority, 10.
    let scope = target.other_projects_scope(&store, 10).unwrap().expect("PEER shares R");
    assert_eq!(scope.projects.len(), 1);
    assert_eq!((scope.projects[0].project_id.as_str(), scope.projects[0].resource_ids.get("R").map(String::as_str)), ("PEER", Some("R")));
    let proposal = level(&target, &store, Some(scope));
    let peer = &proposal.closed_project_demand[0];
    assert_eq!((peer.project_id.as_str(), peer.priority, peer.reservations.len()), ("PEER", 10, 1));
    let x = &peer.reservations[0];
    assert_eq!((x.resource_id.as_str(), x.start.as_str(), x.remaining_units.as_str()), ("R", "2104-01-07 08:00", "4"));
    let a = proposal.report.activities.iter().find(|row| row.activity_id == "A").unwrap();
    assert!(a.proposed_start.as_str() >= x.finish.as_str(), "A waits for PEER's X on R: {a:?}");
    // Below the priority (PEER is 10, the cutoff 5): in scope but holding nothing, so A starts at the Data Date.
    let scope = target.other_projects_scope(&store, 5).unwrap().unwrap();
    let proposal = level(&target, &store, Some(scope));
    assert!(proposal.closed_project_demand[0].reservations.is_empty());
    let a = proposal.report.activities.iter().find(|row| row.activity_id == "A").unwrap();
    assert_eq!(a.proposed_start, "2104-01-07 08:00");
    // The standard 1 to 100.
    assert!(target.other_projects_scope(&store, 0).is_err() && target.other_projects_scope(&store, 101).is_err());
}

#[test]
fn a_peer_changed_after_level_refuses_acceptance_and_one_sharing_nothing_is_left_out() {
    let mut store = Workspace::create(&path("db")).unwrap();
    let mut target = project(&mut store, "TARGET", &[("A", 2)]);
    let mut peer = project(&mut store, "PEER", &[("X", 4)]);
    let mut other = Session::new(new_document("ALONE", "ALONE", "2104-01-07 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut other, json!({"command":"add_resource","id":"Q","name":"Other crew","resource_type":"labor"}));
    other.save(&mut store).unwrap();
    let scope = target.other_projects_scope(&store, 10).unwrap().unwrap();
    assert_eq!(scope.projects.iter().map(|p| p.project_id.as_str()).collect::<Vec<_>>(), ["PEER"], "ALONE shares no resource");
    let proposal = level(&target, &store, Some(scope));
    reviewed_seed::run(&mut peer, json!({"command":"upsert_activity","previous_id":"X","id":"X","name":"Renamed","wbs":"ROOT","duration_hours":4}));
    peer.save(&mut store).unwrap();
    let refused = target.accept_leveling(&mut store, &serde_json::to_vec(&proposal).unwrap(), &path("backup.db"));
    assert!(refused.as_ref().is_err_and(|e| e.contains("changed")), "{refused:?}");
    assert!(target.state().accepted_leveling.is_none());
}

/// Review F10-1: The standard Level reads the other projects as they are stored and never schedules them. A leveled SAM-made
/// peer is considered at its leveled dates; a peer edited and saved without a new Schedule is refused with the reason.
#[test]
fn a_sam_made_peer_is_read_as_stored_leveled_dates_included() {
    let mut store = Workspace::create(&path("db")).unwrap();
    let target = project(&mut store, "TARGET", &[("A", 2)]);
    let mut peer = project(&mut store, "PEER", &[("X1", 4), ("X2", 4)]);
    // PEER levels X2 after X1 (both need R at 1 unit an hour) and keeps that scenario.
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sha256(&serde_json::to_vec(peer.document()).unwrap()),
        "priorities":[{"activity_id":"X1","priority":0},{"activity_id":"X2","priority":0}]});
    let leveled = peer.prepare_leveling(&serde_json::to_vec(&request).unwrap()).unwrap();
    peer.accept_leveling(&mut store, &serde_json::to_vec(&leveled).unwrap(), &path("backup.db")).unwrap();
    let x2 = leveled.report.activities.iter().find(|r| r.activity_id == "X2").unwrap().clone();
    let scope = target.other_projects_scope(&store, 10).unwrap().unwrap();
    let proposal = level(&target, &store, Some(scope));
    let held = &proposal.closed_project_demand[0].reservations;
    let second = held.iter().find(|r| r.source_assignment_id == "X2/R").unwrap();
    assert_eq!((second.start.as_str(), second.finish.as_str()), (x2.proposed_start.as_str(), x2.proposed_finish.as_str()), "the peer's leveled window");
    let a = proposal.report.activities.iter().find(|row| row.activity_id == "A").unwrap();
    assert!(a.proposed_start.as_str() >= x2.proposed_finish.as_str(), "A waits for X2's leveled window: {a:?}");
    // Edited and saved without a new Schedule (the scenario is cleared with it): refused, nothing recalculated.
    reviewed_seed::run(&mut peer, json!({"command":"upsert_activity","previous_id":null,"id":"X3","name":"X3","wbs":"ROOT","duration_hours":2}));
    reviewed_seed::run(&mut peer, json!({"command":"add_resource_assignment","activity_id":"X3","resource_id":"R","planned_units_hours":"2","remaining_units_hours":"2"}));
    peer.save(&mut store).unwrap();
    let scope = target.other_projects_scope(&store, 10).unwrap().unwrap();
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sha256(&serde_json::to_vec(target.document()).unwrap()),
        "priorities":[{"activity_id":"A","priority":0}],"closed_projects":scope});
    let refused = target.prepare_workspace_leveling(&store, &serde_json::to_vec(&request).unwrap());
    assert!(refused.as_ref().is_err_and(|e| e.contains("no current saved Schedule")), "{refused:?}");
}
