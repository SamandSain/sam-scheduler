use crate::{Result, json};
use sam_domain::{
    assignments::{RESULT_FIELD, ResourceAssignment, ResourceCalculation},
    leveling::{ClosedProjectDemand, ClosedProjectReservation, ClosedProjectScope, ClosedProjectSource},
    workspace::{ProjectDocument, ResourceType},
};
use sam_exchange::{TextEncoding, project_import::{ImportContext, preview_source}, source_leveling};
#[cfg(feature = "local-store")]
use sam_storage::{Record, Workspace};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(feature = "local-store")]
pub(super) fn resolve(
    store: &Workspace,
    document: &ProjectDocument,
    scope: &ClosedProjectScope,
) -> Result<(Vec<ClosedProjectDemand>, Vec<Record>)> {
    if !(1..=100).contains(&scope.priority_cutoff) || scope.projects.is_empty() {
        return Err("Closed-project leveling requires a cutoff from 1 to 100 and at least one source project.".into());
    }
    let mut ids = BTreeSet::new();
    let mut demand = Vec::new();
    let mut records = Vec::new();
    let labor = target_labor(document)?;
    for peer in &scope.projects {
        if peer.project_id == document.input.project.id || !ids.insert(&peer.project_id) {
            return Err("Closed-project sources must be distinct projects other than the leveling target.".into());
        }
        let record = store.load(&peer.project_id)?;
        let doc = &record.state.document;
        let Some(source) = doc.source_xer.as_ref() else {
            // A project made in SAM: its own Schedule's remaining windows.
            check_mapping(&labor, peer)?;
            demand.push(own_demand(&record, peer, scope.priority_cutoff)?);
            records.push(record);
            continue;
        };
        if record.revision != peer.revision || peer.xer_sha256 != source.sha256 {
            return Err(format!("Closed project {} changed. Review its current revision and XER again.", peer.project_id));
        }
        check_mapping(&labor, peer)?;
        let native = source_leveling::read_closed_demand(
            source, &peer.project_id, &peer.resource_ids, scope.priority_cutoff,
)?;
        let mut calendars = BTreeMap::new();
        let mut reservations = Vec::new();
        if native.priority <= scope.priority_cutoff {
            let preview = preview_source(
                source.bytes.clone(), TextEncoding::parse(&source.encoding)?,
                ImportContext::from_settings(&doc.settings),
)?;
            if !preview.report.calculation_blockers.is_empty() || without_managers(&preview.document)? != without_managers(doc)? {
                // An edited imported peer: its file no longer describes it, so the standard rule applies, its demand
                // is from its current assignments and dates (the saved Schedule's windows), as a SAM-made peer's.
                demand.push(edited_demand(&record, peer, scope.priority_cutoff)?);
                records.push(record);
                continue;
            }
            let activities: BTreeMap<_, _> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
            // A Resource Dependent assignment's remaining dates are on its resource's calendar (the file's RSRC clndr_id,
            // as the imported project's own Schedule types it), else on the activity's.
            let mut resource_calendars: Option<BTreeMap<String, Option<String>>> = None;
            for row in native.assignments {
                let activity = activities.get(row.activity_id.as_str())
.ok_or("Closed assignment activity is missing from the retained projection.")?;
                let calendar_id = demand_calendar(peer, activity)?;
                let calendar_id = if activity.activity_type == "resource_dependent" {
                    let map = match &mut resource_calendars {
                        Some(map) => map,
                        None => resource_calendars.insert(retained_resource_calendars(doc)?),
                    };
                    map.get(&row.source_resource_id).cloned().flatten()
.filter(|id| doc.input.calendar_by_id(id).is_some())
.unwrap_or_else(|| calendar_id.to_owned())
                } else {
                    calendar_id.to_owned()
                };
                let calendar = resolved_calendar(doc, &calendar_id)?;
                calendars.entry(calendar.id.clone()).or_insert(calendar);
                reservations.push(ClosedProjectReservation {
                    source_assignment_id: row.id,
                    resource_id: row.resource_id,
                    calendar_id,
                    start: row.start,
                    finish: row.finish,
                    units_per_hour: row.units_per_hour,
                    remaining_units: row.remaining_units,
                });
            }
        }
        demand.push(ClosedProjectDemand {
            project_id: peer.project_id.clone(),
            priority: native.priority,
            calendars: calendars.into_values().collect(),
            reservations,
        });
        records.push(record);
    }
    Ok((demand, records))
}

/// A project's document as an unedited import leaves it, apart from the Responsible Managers the OBS import maps onto it
/// (committing the import writes them; a fresh preview of the same file does not hold them).
fn without_managers(document: &ProjectDocument) -> Result<Vec<u8>> {
    let mut document = document.clone();
    if let Some(record) = document.project_record.as_mut() {
        record.responsible_managers.clear();
        record.imported_responsible_managers = Default::default();
    }
    json(&document)
}

/// Each shared source resource maps to a distinct Labor resource of the target.
fn check_mapping(labor: &BTreeSet<String>, peer: &ClosedProjectSource) -> Result<()> {
    let mut targets = BTreeSet::new();
    if peer.resource_ids.is_empty() || peer.resource_ids.values().any(|id| !targets.insert(id) || !labor.contains(id)) {
        return Err("Map each shared source resource to a distinct target Labor resource.".into());
    }
    Ok(())
}

/// The leveling target's Labor Resource IDs: its own directory's and, for a project imported from the standard behaviour, those its Schedule
/// types from the retained file (`resource_copy::schedule_projection`, keyed by the standard Resource ID), which Level levels
///.
fn target_labor(document: &ProjectDocument) -> Result<BTreeSet<String>> {
    let labor = |directory: &[sam_domain::workspace::LocalResource]| directory.iter()
.filter(|r| r.resource_type == ResourceType::Labor).map(|r| r.id.clone()).collect::<Vec<_>>();
    let mut ids: BTreeSet<String> = labor(&document.resource_directory).into_iter().collect();
    if document.source_xer.is_some()
        && let Some(projection) = crate::schedule_projection_for(document)?
    {
        ids.extend(labor(&projection.directory));
    }
    Ok(ids)
}

/// A closed assignment's activity: Task Dependent or Resource Dependent, unstarted or started (its remaining work is the
/// demand; "Assignments in closed projects are considered", the standard behaviour 25.x help). Other kinds are not read yet, in words.
fn demand_calendar<'a>(peer: &ClosedProjectSource, activity: &'a sam_domain::schedule::Activity) -> Result<&'a str> {
    if !matches!(activity.activity_type.as_str(), "task_dependent" | "resource_dependent")
        || !matches!(activity.status.as_str(), "not_started" | "in_progress")
    {
        return Err(format!(
            "Closed project {}: activity {} holds remaining work on a shared resource, but only Task Dependent and Resource Dependent activities that are not finished are read as other-project demand.",
            peer.project_id, activity.id,
));
    }
    Ok(activity.calendar.as_str())
}

/// The calendar a closed reservation books on, with its base calendar applied (Level reads it on its own, away from the
/// other project).
fn resolved_calendar(doc: &ProjectDocument, id: &str) -> Result<sam_domain::schedule::Calendar> {
    let calendar = doc.input.calendar_by_id(id).ok_or("Closed assignment calendar is missing.")?;
    doc.input.resolved(calendar)
}

/// Each RSRC rsrc_id of a retained file with the calendar its project's Schedule types for it (None: none of its own).
fn retained_resource_calendars(doc: &ProjectDocument) -> Result<BTreeMap<String, Option<String>>> {
    let source = doc.source_xer.as_ref().ok_or("This project has no retained source file")?;
    let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(source.bytes.clone(), TextEncoding::parse(&source.encoding)?)?;
    let table = xer.table("RSRC")?;
    let (id, short) = (table.field("rsrc_id")?, table.field("rsrc_short_name")?);
    let directory = crate::schedule_projection_for(doc)?.map(|p| p.directory).unwrap_or_default();
    Ok(table.rows.iter().map(|row| {
        let calendar = directory.iter().find(|r| r.id == row[short]).and_then(|r| r.calendar_id.clone());
        (row[id].clone(), calendar)
    }).collect())
}

/// The SHA-256 a project made in SAM is pinned by in a closed-project scope: its saved state's (`xer_sha256` holds it,
/// as it holds a retained file's for an imported project).
fn state_sha256(record: &Record) -> Result<String> {
    Ok(sam_domain::sha256(&json(&record.state)?))
}

/// A SAM-made peer's remaining windows as it stores them (review F10-1: The standard Level reads the other projects as stored
/// and never schedules them, as the retained-file path reads TASKRSRC): the leveled dates and rates of its accepted
/// leveling scenario when it holds one, else its saved Schedule's resource windows. A peer with neither a scenario
/// nor a current saved Schedule is refused with the reason. Rows are (activity, resource, start, finish, units / h).
fn stored_windows(record: &Record, peer_id: &str) -> Result<Vec<(String, String, String, String, String)>> {
    let state = &record.state;
    let mut out = Vec::new();
    if let Some(accepted) = &state.accepted_leveling {
        for row in &accepted.proposal.report.activities {
            for rate in &row.remaining_rates {
                out.push((row.activity_id.clone(), rate.resource_id.clone(), row.proposed_start.clone(), row.proposed_finish.clone(), rate.units_per_hour.clone()));
            }
        }
        return Ok(out);
    }
    let calc = state.calculation.as_ref().filter(|c| crate::current(&state.document, c).unwrap_or(false))
.ok_or_else(|| format!("Closed project {peer_id} has no current saved Schedule. Schedule it and commit (F10), then Level again."))?;
    for result in &calc.activities {
        let Some(text) = result.values.get(RESULT_FIELD) else { continue };
        let allocations: Vec<ResourceCalculation> = serde_json::from_str(text).map_err(crate::error)?;
        for row in allocations {
            out.push((result.key.activity.clone(), row.resource_id, row.start, row.finish, row.remaining_units_per_hour));
        }
    }
    Ok(out)
}

/// A project made in SAM as another project's closed demand: its
/// stored remaining window for each mapped Labor assignment (`stored_windows`; keys are its own Resource IDs), at its
/// project Leveling Priority. Task Dependent and Resource Dependent activities, unstarted or started, as a retained file's
/// (the engine checks rate times working hours equals the remaining units).
fn own_demand(record: &Record, peer: &ClosedProjectSource, cutoff: u8) -> Result<ClosedProjectDemand> {
    let doc = &record.state.document;
    if record.revision != peer.revision || peer.xer_sha256 != state_sha256(record)? {
        return Err(format!("Closed project {} changed. Review its current revision again.", peer.project_id));
    }
    if peer.resource_ids.keys().any(|id| !doc.resource_directory.iter().any(|r| &r.id == id && r.resource_type == ResourceType::Labor)) {
        return Err("Closed-project mapping requires the source project's own Labor Resource IDs.".into());
    }
    demand_from_windows(record, peer, cutoff, &doc.input, &doc.resource_directory, &peer.resource_ids)
}

/// An edited imported peer: its saved Schedule's windows and its typed assignments (`schedule_projection_for`), its
/// RSRC rsrc_ids mapped by Resource ID to the target's.
fn edited_demand(record: &Record, peer: &ClosedProjectSource, cutoff: u8) -> Result<ClosedProjectDemand> {
    let doc = &record.state.document;
    let projection = crate::schedule_projection_for(doc)?
.ok_or_else(|| format!("Closed project {} has no assignments its Schedule reads.", peer.project_id))?;
    let source = doc.source_xer.as_ref().ok_or("This project has no retained source file")?;
    let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(source.bytes.clone(), TextEncoding::parse(&source.encoding)?)?;
    let table = xer.table("RSRC")?;
    let (id, short) = (table.field("rsrc_id")?, table.field("rsrc_short_name")?);
    let by_short: BTreeMap<String, String> = table.rows.iter()
.filter_map(|row| peer.resource_ids.get(&row[id]).map(|target| (row[short].clone(), target.clone())))
.collect();
    let identity: BTreeMap<String, String> = by_short.keys().map(|k| (k.clone(), k.clone())).collect();
    let mut demand = demand_from_windows(record, peer, cutoff, &projection.input, &projection.directory, &identity)?;
    for reservation in &mut demand.reservations {
        if let Some(target) = by_short.get(&reservation.resource_id) {
            reservation.resource_id = target.clone();
        }
    }
    Ok(demand)
}

fn demand_from_windows(
    record: &Record,
    peer: &ClosedProjectSource,
    cutoff: u8,
    input: &sam_domain::schedule::ProjectSnapshot,
    directory: &[sam_domain::workspace::LocalResource],
    resource_ids: &BTreeMap<String, String>,
) -> Result<ClosedProjectDemand> {
    let doc = &record.state.document;
    let priority = u8::try_from(sam_domain::project_record::effective(doc).leveling_priority).ok()
.filter(|p| (1..=100).contains(p))
.ok_or("Project leveling priority must be between 1 and 100.")?;
    let mut calendars = BTreeMap::new();
    let mut reservations = Vec::new();
    if priority <= cutoff {
        let activities: BTreeMap<_, _> = input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
        for (activity_id, resource_id, start, finish, units_per_hour) in stored_windows(record, &peer.project_id)? {
            let Some(target) = resource_ids.get(&resource_id) else { continue };
            let activity = activities.get(activity_id.as_str()).ok_or("Closed allocation has an unknown activity.")?;
            let row = (resource_id, start, finish, units_per_hour);
                let assignment = activity.resources.iter().filter(|v| ResourceAssignment::recognized(v))
.filter_map(|v| ResourceAssignment::read(v).ok())
.find(|a| a.resource_id == row.0)
.ok_or("Closed allocation has no assignment.")?;
                if sam_domain::costs::decimal(&assignment.remaining_units_hours).is_ok_and(|(value, _)| value == 0) {
                    continue;
                }
                // Task Dependent and Resource Dependent, unstarted or started, as a retained file's (`demand_calendar`); a
                // Resource Dependent window is on the resource's own calendar (its directory entry), else the activity's.
                let activity_calendar = demand_calendar(peer, activity)?;
                let calendar_id = if activity.activity_type == "resource_dependent" {
                    directory.iter().find(|r| r.id == row.0).and_then(|r| r.calendar_id.clone())
.filter(|id| input.calendar_by_id(id).is_some())
.unwrap_or_else(|| activity_calendar.to_owned())
                } else {
                    activity_calendar.to_owned()
                };
                let calendar = resolved_calendar(doc, &calendar_id)?;
                let calendar_id = calendar.id.clone();
                calendars.entry(calendar_id.clone()).or_insert(calendar);
                reservations.push(ClosedProjectReservation {
                    source_assignment_id: format!("{}/{}", activity.id, row.0),
                    resource_id: target.clone(),
                    calendar_id,
                    start: row.1,
                    finish: row.2,
                    units_per_hour: row.3,
                    remaining_units: assignment.remaining_units_hours,
                });
        }
    }
    Ok(ClosedProjectDemand {
        project_id: peer.project_id.clone(),
        priority,
        calendars: calendars.into_values().collect(),
        reservations,
    })
}

/// The other projects the standard "Consider assignments in other projects with priority equal/higher than" reads:
/// every other project in the workspace that shares a Labor resource with `document`, matched by Resource ID, since
/// The standard resources are one enterprise list and the same resource carries the same ID in every project. A project with a
/// retained file is read from that file (each RSRC rsrc_id whose rsrc_short_name is one of this project's Labor
/// Resource IDs maps to it). A project sharing no Labor resource holds nothing to consider and is left out, as in the standard behaviour.
/// A project made in SAM is read from its own Schedule (`own_demand`), its own Resource IDs mapping to the same IDs.
#[cfg(feature = "local-store")]
pub(super) fn other_projects(
    store: &Workspace,
    document: &ProjectDocument,
    priority_cutoff: u8,
) -> Result<Option<ClosedProjectScope>> {
    if !(1..=100).contains(&priority_cutoff) {
        return Err("Consider assignments in other projects needs a priority from 1 to 100.".into());
    }
    let labor = target_labor(document)?;
    let mut projects = Vec::new();
    for summary in store.list()? {
        if summary.id == document.input.project.id {
            continue;
        }
        let record = store.load(&summary.id)?;
        let peer = &record.state.document;
        let Some(source) = peer.source_xer.as_ref() else {
            let resource_ids: BTreeMap<String, String> = peer.resource_directory.iter()
.filter(|r| r.resource_type == ResourceType::Labor && labor.contains(r.id.as_str()))
.map(|r| (r.id.clone(), r.id.clone()))
.collect();
            if !resource_ids.is_empty() {
                projects.push(ClosedProjectSource {
                    project_id: summary.id.clone(),
                    revision: record.revision,
                    xer_sha256: state_sha256(&record)?,
                    resource_ids,
                });
            }
            continue;
        };
        let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(source.bytes.clone(), TextEncoding::parse(&source.encoding)?)?;
        let table = xer.table("RSRC")?;
        let (id, short) = (table.field("rsrc_id")?, table.field("rsrc_short_name")?);
        let resource_ids: BTreeMap<String, String> = table.rows.iter()
.filter(|row| !row[id].is_empty() && labor.contains(row[short].as_str()))
.map(|row| (row[id].clone(), row[short].clone()))
.collect();
        if resource_ids.is_empty() {
            continue;
        }
        projects.push(ClosedProjectSource {
            project_id: summary.id.clone(),
            revision: record.revision,
            xer_sha256: source.sha256.clone(),
            resource_ids,
        });
    }
    Ok((!projects.is_empty()).then_some(ClosedProjectScope { priority_cutoff, projects }))
}
