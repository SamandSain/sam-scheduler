use super::{ProjectDocument, Result, Session};
#[cfg(feature = "local-store")]
use super::Workspace;
use sam_domain::workspace::{ClosedPeerEvents, ClosedProjectLink, InterprojectEndpoint, InterprojectRelationship};

fn peer_for<'a>(
    relationship: &'a InterprojectRelationship,
    project: &str,
) -> (&'a InterprojectEndpoint, bool) {
    if relationship.predecessor.project == project {
        (&relationship.successor, true)
    } else {
        (&relationship.predecessor, false)
    }
}

fn retains_relationship(doc: &ProjectDocument, peer: &ProjectDocument, relationship: &InterprojectRelationship) -> bool {
    if peer.interproject_relationships.contains(relationship) {
        return true;
    }
    let (Some(archive), Some(peer_archive)) = (&doc.original_source_xer, &peer.original_source_xer) else {
        return false;
    };
    if archive.sha256 != peer_archive.sha256 {
        return false;
    }
    // A restored project has a new code. Both validated documents still
    // identify the same raw relationship and numeric XER endpoints.
    peer.interproject_relationships.iter().any(|candidate| {
        if candidate.source_id != relationship.source_id {
            return false;
        }
        let (original, _) = peer_for(candidate, &peer.input.project.id);
        let mut redirected = candidate.clone();
        redirected.rekey_project(&original.project, &doc.input.project.id);
        redirected == *relationship
    })
}

fn saved_events(peer: &Session, endpoint: &InterprojectEndpoint, successor: bool) -> Result<ClosedPeerEvents> {
    let activity = peer.document().input.activities.iter()
.find(|activity| activity.id == endpoint.activity)
.ok_or_else(|| format!("Closed peer {}/{} is missing", endpoint.project, endpoint.activity))?;
    if activity.activity_type != "task_dependent" || activity.status != "not_started" {
        return Err(format!("Closed peer {}/{} must be a Not Started task-dependent activity", endpoint.project, endpoint.activity));
    }
    let result = peer.state().displayed_calculation()
.and_then(|schedule| schedule.activities.iter().find(|result| {
            result.key.project == endpoint.project && result.key.activity == endpoint.activity
        }))
.ok_or_else(|| format!("Closed peer {}/{} has no saved schedule. Open both endpoint projects, then schedule the group.",
            endpoint.project, endpoint.activity))?;
    let (early, late) = if successor {
        ("early_start_date", "late_start_date")
    } else {
        ("early_end_date", "late_end_date")
    };
    let event = |key| result.values.get(key).filter(|value| !value.is_empty()).cloned()
.ok_or_else(|| format!("Closed peer {}/{} has no saved {key}", endpoint.project, endpoint.activity));
    Ok(ClosedPeerEvents { early: event(early)?, late: event(late)?, revision: Some(peer.revision()) })
}

pub(super) fn peer_events(doc: &ProjectDocument, relationship: &InterprojectRelationship, peer: &Session) -> Result<ClosedPeerEvents> {
    let (endpoint, successor) = peer_for(relationship, &doc.input.project.id);
    if !retains_relationship(doc, peer.document(), relationship) {
        return Err(format!("Closed peer {} does not retain the same relationship {}", endpoint.project, relationship.source_id));
    }
    saved_events(peer, endpoint, successor)
}

#[cfg(feature = "local-store")]
pub(super) fn capture(doc: &ProjectDocument, workspace: Option<&Workspace>) -> Result<Vec<ClosedProjectLink>> {
    let available = if doc.settings.ignore_external_relationships { Vec::new() } else { workspace.map(Workspace::list).transpose()?.unwrap_or_default() };
    let mut peers = std::collections::BTreeMap::new();
    capture_with(doc, |relationship, endpoint| {
        if let Some(store) = workspace && available.iter().any(|row| row.id == endpoint.project) {
            if !peers.contains_key(endpoint.project.as_str()) {
                peers.insert(endpoint.project.clone(), Session::open(store, &endpoint.project)?);
            }
            peer_events(doc, relationship, &peers[endpoint.project.as_str()]).map(Some)
        } else {
            Ok(None)
        }
    })
}

/// `capture` with no workspace: no peer is opened, so a link falls back to the saved dates the project retains.
pub(super) fn capture_standalone(doc: &ProjectDocument) -> Result<Vec<ClosedProjectLink>> {
    capture_with(doc, |_, _| Ok(None))
}

pub(super) fn capture_with(
    doc: &ProjectDocument,
    mut peer: impl FnMut(&InterprojectRelationship, &InterprojectEndpoint) -> Result<Option<ClosedPeerEvents>>,
) -> Result<Vec<ClosedProjectLink>> {
    let project = &doc.input.project.id;
    doc.interproject_relationships.iter().map(|relationship| {
        let (endpoint, successor) = peer_for(relationship, project);
        let events = if doc.settings.ignore_external_relationships {
            None
        } else if let Some(events) = peer(relationship, endpoint)? {
            Some(events)
        } else {
            let events = doc.original_source_xer.as_ref().map(|source| {
                sam_exchange::project_import::retained_closed_peer_events(source, endpoint, successor)
            }).transpose()?.flatten();
            Some(events.ok_or_else(|| format!(
                "Interproject relationships require linked-project scheduling or saved dates for {}. Open both endpoint projects, then schedule the group.",
                endpoint.project,
))?)
        };
        Ok(ClosedProjectLink { relationship: relationship.clone(), events })
    }).collect()
}

/// SCHED-GROUP-2 (B03): the closed-peer links of a group member, its interproject relationships whose
/// other endpoint is not an open member of the group. Their dates are the peer's dates kept in the
/// member's retained packet (a group route opens no other project), or none when the group's options
/// ignore relationships to other projects.
pub(super) fn group_links(
    doc: &ProjectDocument,
    open: &std::collections::BTreeSet<String>,
    ignore: bool,
) -> Result<Vec<ClosedProjectLink>> {
    let project = &doc.input.project.id;
    doc.interproject_relationships.iter()
.filter(|relationship| !open.contains(&peer_for(relationship, project).0.project))
.map(|relationship| {
            let (endpoint, successor) = peer_for(relationship, project);
            let events = if ignore {
                None
            } else {
                let events = doc.original_source_xer.as_ref().map(|source| {
                    sam_exchange::project_import::retained_closed_peer_events(source, endpoint, successor)
                }).transpose()?.flatten();
                Some(events.ok_or_else(|| format!(
                    "Project {project}: open linked project {} before scheduling the group; this project keeps no saved dates for it",
                    endpoint.project,
))?)
            };
            Ok(ClosedProjectLink { relationship: relationship.clone(), events })
        })
.collect()
}

/// A saved group closed-peer link of this member: its dates are still the ones its retained packet
/// reports (or none, when relationships to other projects were ignored).
pub(super) fn check_group_link(doc: &ProjectDocument, link: &ClosedProjectLink) -> Result<()> {
    let Some(events) = &link.events else { return Ok(()) };
    if events.revision.is_some() {
        return Err("A group's closed-peer dates come from the member's source packet".into());
    }
    let source = doc.original_source_xer.as_ref().ok_or("Missing original source packet")?;
    let (endpoint, successor) = peer_for(&link.relationship, &doc.input.project.id);
    if sam_exchange::project_import::retained_closed_peer_events(source, endpoint, successor)?.as_ref() != Some(events) {
        return Err("Closed-peer dates differ from the original source packet".into());
    }
    Ok(())
}

pub(super) fn calculate(doc: &ProjectDocument, links: &[ClosedProjectLink]) -> Result<sam_engine::ScheduleOutcome> {
    if links.len() != doc.interproject_relationships.len()
        || links.iter().zip(&doc.interproject_relationships).any(|(closed, source)| closed.relationship != *source)
    {
        return Err("Closed calculation does not match the retained relationship list".into());
    }
    for link in links {
        if let Some(events) = &link.events {
            match events.revision {
                Some(revision) if revision < 1 => return Err("Invalid closed peer revision".into()),
                None => {
                    let source = doc.original_source_xer.as_ref().ok_or("Missing original source packet")?;
                    let (endpoint, successor) = peer_for(&link.relationship, &doc.input.project.id);
                    let reported = sam_exchange::project_import::retained_closed_peer_events(source, endpoint, successor)?;
                    if reported.as_ref() != Some(events) {
                        return Err("Closed-peer dates differ from the original source packet".into());
                    }
                }
                _ => {}
            }
        }
    }
    sam_engine::calculate_schedule_with_closed_peers(&doc.input, &doc.settings, &doc.resource_directory, links)
}
