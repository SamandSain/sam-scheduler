//! Read-only External Relationships report (SCHEDULE-002): for the project's links to other projects,
//! whether Schedule honours or ignores each one, the closed peer's dates and where they come from,
//! and the reason a link is refused. It writes nothing and reads only what Schedule itself reads.
//! Two projects opened together in a group schedule use linked scheduling instead of closed-peer dates.
use super::{Result, Session};
use sam_domain::workspace::{ClosedPeerEvents, InterprojectEndpoint, InterprojectRelationship, ProjectDocument};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::Serialize;
use std::collections::BTreeMap;

pub const SCOPE: &str = "Lists this project's links to other projects and what a single-project Schedule does with each. Dates come from the peer's saved SAM schedule in this workspace or, for a reference-only source peer, from the original XER. Nothing is saved. Two linked projects scheduled together as a group use linked scheduling and do not read these dates.";

/// Activity IDs in this project with an admitted project-qualified inbound or
/// outbound link. Closed-peer dates and Schedule options are independent of membership.
pub(crate) fn linked_activities(doc: &ProjectDocument) -> std::collections::BTreeSet<&str> {
    let project = &doc.input.project.id;
    doc.interproject_relationships.iter().filter_map(|link| {
        match (&link.predecessor.project == project, &link.successor.project == project) {
            (true, false) => Some(link.predecessor.activity.as_str()),
            (false, true) => Some(link.successor.activity.as_str()),
            _ => None,
        }
    }).collect()
}

pub const fn external_relationship_label(has_external: bool) -> &'static str {
    if has_external { "Yes" } else { "No" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExternalRow {
    pub source_id: String,
    /// "predecessor" when the peer drives this project, "successor" when this project drives the peer.
    pub peer_role: &'static str,
    pub local_activity: String,
    pub peer_project: String,
    pub peer_activity: String,
    pub relationship_type: String,
    pub lag_hours: String,
    /// "ignored", "honored" or "refused".
    pub status: &'static str,
    /// "saved_workspace_schedule", "original_xer" or null.
    pub dates_from: Option<&'static str>,
    pub early: Option<String>,
    pub late: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExternalReport {
    pub kind: &'static str,
    pub revision: i64,
    pub project: String,
    pub ignore_external_relationships: bool,
    pub scope: &'static str,
    pub rows: Vec<ExternalRow>,
}

enum Found {
    Dates(&'static str, ClosedPeerEvents),
    Missing(String),
}

#[cfg(feature = "local-store")]
fn find_dates(
    doc: &ProjectDocument,
    workspace: Option<&Workspace>,
    available: &[String],
    relationship: &InterprojectRelationship,
    endpoint: &InterprojectEndpoint,
    successor: bool,
    peers: &mut BTreeMap<String, Session>,
) -> Found {
    
    let mut failure = None;
    if let Some(store) = workspace && available.iter().any(|id| *id == endpoint.project) {
        if !peers.contains_key(&endpoint.project) {
            match Session::open(store, &endpoint.project) {
                Ok(peer) => { peers.insert(endpoint.project.clone(), peer); }
                Err(error) => failure = Some(error),
            }
        }
        if let Some(peer) = peers.get(&endpoint.project) {
            match super::closed_project::peer_events(doc, relationship, peer) {
                Ok(events) => return Found::Dates("saved_workspace_schedule", events),
                Err(error) => failure = Some(error),
            }
        }
    }
    if let Some(source) = &doc.original_source_xer {
        match sam_exchange::project_import::retained_closed_peer_events(source, endpoint, successor) {
            Ok(Some(events)) => return Found::Dates("original_xer", events),
            Ok(None) => {}
            Err(error) => failure = failure.or(Some(error)),
        }
    }
    Found::Missing(failure.unwrap_or_else(|| format!(
        "No saved dates for {}/{}. Open both endpoint projects, then schedule the group.",
        endpoint.project, endpoint.activity,
)))
}

#[cfg(feature = "local-store")]
pub fn external_report(session: &Session, workspace: Option<&Workspace>) -> Result<ExternalReport> {
    external_report_for(session.document(), session.revision(), workspace)
}

/// The same report from a project document at a revision (it reads nothing else of the session).
#[cfg(feature = "local-store")]
pub fn external_report_for(doc: &ProjectDocument, revision: i64, workspace: Option<&Workspace>) -> Result<ExternalReport> {
    let project = doc.input.project.id.clone();
    let ignore = doc.settings.ignore_external_relationships;
    let available: Vec<String> = match (workspace, ignore) {
        (Some(store), false) => store.list()?.into_iter().map(|row| row.id).collect(),
        _ => Vec::new(),
    };
    let mut peers = BTreeMap::new();
    let mut rows = Vec::with_capacity(doc.interproject_relationships.len());
    for relationship in &doc.interproject_relationships {
        let outgoing = relationship.predecessor.project == project;
        let (local, peer) = if outgoing {
            (&relationship.predecessor, &relationship.successor)
        } else {
            (&relationship.successor, &relationship.predecessor)
        };
        let mut row = ExternalRow {
            source_id: relationship.source_id.clone(),
            peer_role: if outgoing { "successor" } else { "predecessor" },
            local_activity: local.activity.clone(),
            peer_project: peer.project.clone(),
            peer_activity: peer.activity.clone(),
            relationship_type: relationship.relationship_type.clone(),
            lag_hours: relationship.lag_hours.to_string(),
            status: "honored",
            dates_from: None,
            early: None,
            late: None,
            reason: None,
        };
        if ignore {
            row.status = "ignored";
            row.reason = Some("Ignore relationships to and from other projects is on".into());
        } else if let Some(activity) = doc.input.activities.iter().find(|a| a.id == local.activity) {
            let lag = i64::from(relationship.lag_hours.minutes());
            if let Some(reason) = sam_engine::compat::closed_link_refusal(activity, &relationship.relationship_type, lag) {
                row.status = "refused";
                row.reason = Some(reason.into());
            }
        } else {
            row.status = "refused";
            row.reason = Some(format!("Local activity {} is missing", local.activity));
        }
        if row.status == "honored" {
            match find_dates(doc, workspace, &available, relationship, peer, outgoing, &mut peers) {
                Found::Dates(from, events) => {
                    row.dates_from = Some(from);
                    row.early = Some(events.early);
                    row.late = Some(events.late);
                }
                Found::Missing(reason) => {
                    row.status = "refused";
                    row.reason = Some(reason);
                }
            }
        }
        rows.push(row);
    }
    Ok(ExternalReport { kind: "sam_external_relationships_report_v1", revision, project, ignore_external_relationships: ignore, scope: SCOPE, rows })
}
