//! Save Level options from one open project across a revision-pinned project group.
use crate::{Result, json, project_group::ExpectedProject};
use sam_domain::{
    leveling::{
        AcceptedLeveling, AcceptedLevelingKind, GroupLevelingInput, GroupLevelingProposal,
        GroupLevelingRequest, LevelingCapacityCalendar, LevelingOptionsSource, LevelingReport,
        SavedLevelingOptions, WorkspaceLevelingKind, WorkspaceLevelingProposal,
    },
    sha256,
    workspace::{ProjectDocument, ProjectState},
};
use sam_domain::leveling::{ActivityPriority, GroupLevelingMember};
use sam_exchange::source_leveling::{self, ACTIVITY_PRIORITY_ASCENDING};
#[cfg(feature = "local-store")]
use sam_storage::{Record, Workspace};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OptionsRequest {
    pub projects: Vec<ExpectedProject>,
    pub options_from: String,
    /// Level's minimum float for the whole group, in working hours. Omitted keeps what the source
    /// project's saved Level settings hold; 0 clears it; a nonzero value needs the settings to be
    /// within total float. Saved on every member with the other group Level settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_preserved_float_hours: Option<u32>,
}

#[derive(Deserialize, Serialize)]
pub struct OptionsReceipt {
    pub options: SavedLevelingOptions,
    pub projects: Vec<ExpectedProject>,
}

pub type LevelingHead<'a> = (i64, &'a ProjectState);

pub(crate) fn retained_options(doc: &ProjectDocument) -> Result<SavedLevelingOptions> {
    let source = doc.source_xer.as_ref().ok_or("No retained XER Level options.")?;
    let raw = source_leveling::read(source, &doc.input.project.id)?;
    let within_total_float = match raw.within_total_float.as_str() {
        "Y" => true,
        "N" => false,
        _ => return Err("Retained Level within Total Float must be Y or N.".into()),
    };
    if !raw.all_resources || raw.include_other_projects != "N" || raw.preserve_schedule_dates != "Y"
        || raw.priority_order != ACTIVITY_PRIORITY_ASCENDING
        || raw.minimum_float_hours.as_ref().is_some_and(|hours|
            !sam_domain::costs::decimal(hours).is_ok_and(|(value, _)| value == 0))
    {
        return Err("Retained open-project Level settings require all resources, zero minimum float, preserved CPM and Activity Leveling Priority ascending.".into());
    }
    let options = SavedLevelingOptions {
        within_total_float,
        overallocation_percent: raw.overallocation_percent,
        open_group: None,
        minimum_preserved_float_hours: None,
        preserve_scheduled_dates: None,
    };
    options.validate(&doc.input.project.id)?;
    Ok(options)
}

fn effective_options(state: &ProjectState) -> Result<SavedLevelingOptions> {
    if let Some(options) = &state.leveling_options {
        return Ok(options.clone());
    }
    if state.document.source_xer.is_some() {
        return retained_options(&state.document);
    }
    if state.requires_leveling_options_review {
        return Err("This reviewed copy requires supported Level settings from another open project before it can be the source.".into());
    }
    Ok(SavedLevelingOptions {
        within_total_float: false,
        overallocation_percent: "0".into(),
        open_group: None,
        minimum_preserved_float_hours: None,
        preserve_scheduled_dates: None,
    })
}

#[cfg(feature = "local-store")]
pub fn save_options(store: &mut Workspace, request: OptionsRequest) -> Result<OptionsReceipt> {
    if request.projects.len() < 2 {
        return Err("Open at least two projects before saving group Level settings.".into());
    }
    let ids: Vec<_> = request.projects.iter().map(|project| project.id.as_str()).collect();
    // Use saved records directly. Opening an interactive session can set aside
    // derived data from older builds, but saving options must preserve it.
    let members = store.load_project_group(&ids)?;
    let heads: Vec<_> = members.iter().map(|record| (record.revision, &record.state)).collect();
    let (options, next) = stage_options(&request, &heads)?;
    let revisions = store.save_project_group(members.iter().zip(&next).map(|(member, state)| {
        (member.revision, state, member.state.leveling_options != state.leveling_options)
    }))?;
    let projects = next.into_iter().zip(revisions).map(|(state, revision)| ExpectedProject {
        id: state.document.input.project.id,
        revision,
    }).collect();
    Ok(OptionsReceipt { options, projects })
}

pub fn stage_options(request: &OptionsRequest, heads: &[LevelingHead<'_>])
    -> Result<(SavedLevelingOptions, Vec<ProjectState>)>
{
    check_heads(request.projects.iter().map(|member| (member.id.as_str(), member.revision)), heads)?;
    let source = heads.iter().find(|(_, state)| state.document.input.project.id == request.options_from)
.ok_or("Level settings source must be an open project.")?;
    let mut options = effective_options(source.1)?;
    if let Some(hours) = request.minimum_preserved_float_hours {
        options.minimum_preserved_float_hours = (hours > 0).then_some(hours);
    }
    let mut member_ids: Vec<_> = heads.iter().map(|(_, state)| state.document.input.project.id.clone()).collect();
    member_ids.sort();
    options.open_group = Some(LevelingOptionsSource { options_from: request.options_from.clone(), member_ids });
    options.validate(&request.options_from)?;
    let next = heads.iter().map(|(_, saved)| {
        let mut state = (*saved).clone();
        state.leveling_options = Some(options.clone());
        state.requires_leveling_options_review = false;
        state
    }).collect();
    Ok((options, next))
}

fn check_heads<'a>(
    expected: impl ExactSizeIterator<Item = (&'a str, i64)>,
    heads: &[LevelingHead<'_>],
) -> Result<()> {
    if heads.len() < 2 || expected.len() != heads.len() {
        return Err("Group Level requires at least two matching project heads.".into());
    }
    let mut unique = std::collections::BTreeSet::new();
    for ((id, revision), (current, state)) in expected.zip(heads) {
        if id != state.document.input.project.id || !unique.insert(id) {
            return Err("Group Level requires distinct project IDs matching the saved heads.".into());
        }
        if *current != revision {
            return Err(format!("Project {id}: expected revision {revision}, stored revision {current}"));
        }
    }
    Ok(())
}

#[cfg(feature = "local-store")]
fn load_level_members(store: &Workspace, request: &GroupLevelingRequest) -> Result<Vec<Record>> {
    if request.projects.len() < 2 {
        return Err("Group Level requires at least two open projects.".into());
    }
    let ids: Vec<_> = request.projects.iter().map(|member| member.project_id.as_str()).collect();
    let records = store.load_project_group(&ids)?;
    for (record, member) in records.iter().zip(&request.projects) {
        if member.revision != record.revision {
            return Err(format!("Project {}: expected revision {}, stored revision {}",
                member.project_id, member.revision, record.revision));
        }
    }
    Ok(records)
}

fn group_reports(
    request: &GroupLevelingRequest,
    options: &SavedLevelingOptions,
    inputs: &[GroupLevelingInput],
) -> Result<BTreeMap<String, LevelingReport>> {
    let scope = options.open_group.as_ref().ok_or("Save open-project Level settings first.")?;
    options.validate(&scope.options_from)?;
    let mut ids: Vec<_> = request.projects.iter().map(|member| member.project_id.clone()).collect();
    ids.sort();
    if ids != scope.member_ids || inputs.len() != request.projects.len() {
        return Err("The requested project group differs from the saved Level settings group.".into());
    }
    let docs = inputs.iter().zip(&request.projects).map(|(input, member)| {
        if input.project_id != member.project_id || member.revision < 1
            || input.state_sha256.len() != 64 || !input.state_sha256.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err("Group Level input identity differs from the request.".into());
        }
        let doc: ProjectDocument = sam_domain::strict_json::parse(input.document_json.as_bytes())?;
        if doc.input.project.id != member.project_id || !doc.interproject_relationships.is_empty() {
            return Err("Group Level requires matching project IDs and no interproject relationships in this profile.".into());
        }
        crate::validate(&doc)?;
        crate::require_capacity_edit(&doc)?;
        crate::require_local_assignment_calculation(&doc)?;
        Ok(doc)
    }).collect::<Result<Vec<_>>>()?;
    let members: Vec<_> = docs.iter().zip(&request.projects).map(|(doc, member)| sam_engine::OpenLevelingMember {
        input: &doc.input,
        settings: &doc.settings,
        directory: &doc.resource_directory,
        priorities: &member.priorities,
        shared_resource_ids: &member.shared_resource_ids,
    }).collect();
    let mut outcome = sam_engine::preview_open_leveling(&members, options)?;
    let request_sha256 = sha256(&json(request)?);
    docs.into_iter().zip(inputs).map(|(doc, input)| {
        let material_assignments_not_leveled = crate::leveling::material_assignments(&doc)?;
        let project_id = doc.input.project.id;
        let placement = outcome.remove(&project_id).ok_or("Missing group placement result.")?;
        let report = LevelingReport {
            kind: "sam_open_project_leveling_report_v1".into(),
            document_sha256: sha256(input.document_json.as_bytes()),
            request_sha256: request_sha256.clone(),
            engine_source_sha256: sam_engine::source_hash(),
            project_id: project_id.clone(),
            data_date: doc.input.project.data_date,
            scope: "Read-only group Level with independent ordinary CPM and activity-calendar capacities. Lower numeric priority, Project ID and Activity ID order ready activities.".into(),
            read_only: true,
            selected_resource_ids: None,
            capacity_calendar: Some(LevelingCapacityCalendar::Activity),
            within_total_float: options.within_total_float,
            overallocation_percent: Some(options.overallocation_percent.clone()),
            unable_to_level: placement.unable_to_level,
            overallocated_within_float: placement.overallocated_within_float,
            closed_project_demand_sha256: None,
            minimum_preserved_float_hours: options.minimum_preserved_float_hours.filter(|hours| *hours > 0),
            material_assignments_not_leveled,
            activities: placement.activities,
            compat_schedule: None,
            leveled_costs: Vec::new(),
        };
        Ok((project_id, report))
    }).collect()
}

pub fn prepare_from_heads(request: GroupLevelingRequest, heads: &[LevelingHead<'_>]) -> Result<GroupLevelingProposal> {
    check_heads(request.projects.iter().map(|member| (member.project_id.as_str(), member.revision)), heads)?;
    let options = heads.first().and_then(|(_, state)| state.leveling_options.as_ref())
.ok_or("Save open-project Level settings first.")?;
    if heads.iter().any(|(_, state)| state.leveling_options.as_ref() != Some(options)) {
        return Err("Save the chosen Level settings across every open member before preview.".into());
    }
    let inputs = heads.iter().map(|(_, state)| Ok(GroupLevelingInput {
        project_id: state.document.input.project.id.clone(),
        state_sha256: sha256(&json(state)?),
        document_json: String::from_utf8(json(&state.document)?).map_err(crate::error)?,
    })).collect::<Result<Vec<_>>>()?;
    let reports = group_reports(&request, options, &inputs)?;
    Ok(GroupLevelingProposal {
        guard_source_sha256: crate::leveling::guard_source_hash(),
        request,
        options: options.clone(),
        inputs,
        reports,
    })
}

#[cfg(feature = "local-store")]
pub fn prepare_leveling(store: &Workspace, request: GroupLevelingRequest) -> Result<GroupLevelingProposal> {
    let records = load_level_members(store, &request)?;
    let heads: Vec<_> = records.iter().map(|record| (record.revision, &record.state)).collect();
    prepare_from_heads(request, &heads)
}

pub(crate) fn verify_accepted_member(
    document: &ProjectDocument,
    proposal: &WorkspaceLevelingProposal,
    group: &GroupLevelingProposal,
) -> Result<()> {
    let id = &document.input.project.id;
    let member = group.request.projects.iter().find(|member| &member.project_id == id)
.ok_or("Accepted Level group omits this project.")?;
    let input = group.inputs.iter().find(|input| &input.project_id == id)
.ok_or("Accepted Level group omits this project's calculation input.")?;
    if group.guard_source_sha256 != proposal.guard_source_sha256
        || !proposal.closed_project_demand.is_empty()
        || proposal.request_json.as_bytes() != json(&group.request)?
        || proposal.revision != member.revision
        || proposal.state_sha256 != input.state_sha256
        || input.document_json.as_bytes() != json(document)?
        || group.reports.get(id) != Some(&proposal.report)
        || group_reports(&group.request, &group.options, &group.inputs)? != group.reports
    {
        return Err("Stored group Level proposal does not match independent recomputation.".into());
    }
    Ok(())
}

/// Build accepted states only from a freshly prepared proposal that has passed
/// confirmation. Pin each saved head again before changing the derived result.
pub fn accepted_states(
    proposal: &GroupLevelingProposal, heads: &[LevelingHead<'_>],
) -> Result<Vec<ProjectState>> {
    check_heads(proposal.request.projects.iter().map(|member| (member.project_id.as_str(), member.revision)), heads)?;
    if proposal.inputs.len() != heads.len() {
        return Err("Group Level input count differs from saved heads.".into());
    }
    let request_json = String::from_utf8(json(&proposal.request)?).map_err(crate::error)?;
    heads.iter().zip(&proposal.inputs).map(|((revision, saved), input)| {
        if input.project_id != saved.document.input.project.id || input.state_sha256 != sha256(&json(saved)?) {
            return Err("Group Level inputs differ from saved heads.".into());
        }
        let mut state = (*saved).clone();
        state.accepted_leveling = Some(AcceptedLeveling {
            kind: AcceptedLevelingKind::Accepted,
            proposal: WorkspaceLevelingProposal {
                kind: WorkspaceLevelingKind::Proposal,
                revision: *revision,
                state_sha256: input.state_sha256.clone(),
                guard_source_sha256: proposal.guard_source_sha256.clone(),
                request_json: request_json.clone(),
                closed_project_demand: Vec::new(),
                open_group: Some(Box::new(proposal.clone())),
                report: proposal.reports.get(&input.project_id).ok_or("Missing group Level report.")?.clone(),
            },
        });
        if json(&state)?.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("Accepted group Level state exceeds 16 MiB storage limit.".into());
        }
        Ok(state)
    }).collect()
}

#[cfg(feature = "local-store")]
pub fn accept_leveling(
    store: &mut Workspace,
    proposal: GroupLevelingProposal,
    backup: &Path,
) -> Result<Vec<ExpectedProject>> {
    let records = load_level_members(store, &proposal.request)?;
    let heads: Vec<_> = records.iter().map(|record| (record.revision, &record.state)).collect();
    if prepare_from_heads(proposal.request.clone(), &heads)? != proposal {
        return Err("Group Level proposal does not match independent recomputation.".into());
    }
    let states = accepted_states(&proposal, &heads)?;
    store.backup(backup)?;
    let backup_store = Workspace::open_read_only(backup)?;
    let backed = load_level_members(&backup_store, &proposal.request)?;
    for (record, input) in backed.iter().zip(&proposal.inputs) {
        if sha256(&json(&record.state)?) != input.state_sha256 {
            return Err("Group Level backup state conflict. No acceptance was committed.".into());
        }
    }
    drop(backup_store);
    let revisions = store.save_project_group(records.iter().zip(&states).map(|(record, state)| {
        (record.revision, state, true)
    }))?;
    Ok(proposal.request.projects.into_iter().zip(revisions).map(|(member, revision)| ExpectedProject {
        id: member.project_id,
        revision,
    }).collect())
}

/// Level resources during scheduling for an open-project group (LEV-3A, SAM's own rules).
///
/// `states` are the staged Schedule results of every member, `revisions` the committed revisions
/// they were staged from. All members are leveled together over shared resource capacity and each
/// saves its own accepted scenario carrying the frozen group proposal, so it reopens and verifies
/// like a scenario accepted from Tools > Level Resources. The Schedule dates, float and critical
/// paths stay each project's ordinary CPM results.
///
/// Settings, in order: the options source project's saved Level settings (within total float,
/// overallocation), else the defaults. Each member keeps the priorities its held scenario carries
/// (a single-project or group scenario), new activities take priority 0. A resource ID that two
/// or more members define with the same type and the same explicit capacity is one shared resource
/// (a held group scenario keeps its own sharing); any other resource stays that project's own.
pub(crate) fn schedule_scenarios(source: &str, revisions: &[i64], states: &mut [ProjectState]) -> Result<()> {
    if states.len() < 2 || revisions.len() != states.len() {
        return Err("Group leveling during scheduling needs at least two projects with their revisions.".into());
    }
    let mut order: Vec<usize> = (0..states.len()).collect();
    order.sort_by(|a, b| states[*a].document.input.project.id.cmp(&states[*b].document.input.project.id));
    let ids: Vec<String> = order.iter().map(|i| states[*i].document.input.project.id.clone()).collect();
    let source_state = order.iter().map(|i| &states[*i]).find(|state| state.document.input.project.id == source)
.ok_or("The scheduling options source must be an open project")?;
    let base = effective_options(source_state)?;
    let options = SavedLevelingOptions {
        within_total_float: base.within_total_float,
        overallocation_percent: base.overallocation_percent,
        open_group: Some(LevelingOptionsSource { options_from: source.to_string(), member_ids: ids.clone() }),
        minimum_preserved_float_hours: base.minimum_preserved_float_hours,
        preserve_scheduled_dates: base.preserve_scheduled_dates,
    };
    options.validate(source)?;
    let shared = default_shared_ids(order.iter().map(|i| &states[*i].document));
    let mut projects = Vec::with_capacity(order.len());
    for (slot, index) in order.iter().enumerate() {
        let state = &states[*index];
        let id = &state.document.input.project.id;
        let mut kept: BTreeMap<String, i32> = BTreeMap::new();
        let mut shared_resource_ids = shared[slot].clone();
        if let Some(held) = &state.accepted_leveling {
            if let Some(group) = &held.proposal.open_group {
                let same_group = group.request.projects.iter().map(|m| m.project_id.as_str()).eq(ids.iter().map(String::as_str));
                if let (true, Some(member)) = (same_group, group.request.projects.iter().find(|m| &m.project_id == id)) {
                    kept = member.priorities.iter().map(|row| (row.activity_id.clone(), row.priority)).collect();
                    shared_resource_ids = member.shared_resource_ids.clone();
                }
            } else {
                let request = crate::leveling::parse_request(held.proposal.request_json.as_bytes())?;
                if request.closed_projects.is_some() || !held.proposal.closed_project_demand.is_empty() {
                    return Err(format!("Project {id}: the leveling scenario it holds uses closed projects; run Level Resources again to renew it, or clear it before scheduling the group with Level resources during scheduling"));
                }
                kept = request.priorities.iter().map(|row| (row.activity_id.clone(), row.priority)).collect();
            }
        }
        let mut activity_ids: Vec<&str> = state.document.input.activities.iter().map(|a| a.id.as_str()).collect();
        activity_ids.sort_unstable();
        // A kept priority stays; the others take the activity's own Leveling Priority field.
        let own: BTreeMap<&str, i32> = state.document.input.activities.iter().map(|a| (a.id.as_str(), a.leveling_priority.native_rank())).collect();
        projects.push(GroupLevelingMember {
            project_id: id.clone(),
            revision: revisions[*index].max(1),
            priorities: activity_ids.into_iter()
.map(|a| ActivityPriority { activity_id: a.to_string(), priority: kept.get(a).copied().unwrap_or_else(|| own.get(a).copied().unwrap_or(0)) })
.collect(),
            shared_resource_ids,
        });
    }
    let request = GroupLevelingRequest { projects };
    let inputs = order.iter().map(|i| {
        let state = &states[*i];
        Ok(GroupLevelingInput {
            project_id: state.document.input.project.id.clone(),
            state_sha256: sha256(&json(state)?),
            document_json: String::from_utf8(json(&state.document)?).map_err(crate::error)?,
        })
    }).collect::<Result<Vec<_>>>()?;
    let reports = group_reports(&request, &options, &inputs)
.map_err(|why| format!("Level resources during scheduling could not level this project group ({why})"))?;
    let proposal = GroupLevelingProposal {
        guard_source_sha256: crate::leveling::guard_source_hash(),
        request,
        options,
        inputs,
        reports,
    };
    let accepted = {
        let heads: Vec<LevelingHead<'_>> = order.iter().zip(&proposal.request.projects)
.map(|(i, member)| (member.revision, &states[*i])).collect();
        accepted_states(&proposal, &heads)?
    };
    for (index, state) in order.iter().zip(accepted) {
        crate::leveling::verify_saved(&state)?;
        states[*index] = state;
    }
    Ok(())
}

/// For each member (in the given order) the shared-resource mapping Schedule uses when no held
/// group scenario says otherwise: an ID defined by two or more members with one type and one
/// explicit flat capacity maps to itself; everything else stays the project's own.
fn default_shared_ids<'a>(documents: impl Iterator<Item = &'a ProjectDocument>) -> Vec<BTreeMap<String, String>> {
    let documents: Vec<&ProjectDocument> = documents.collect();
    let mut seen: BTreeMap<&str, Vec<(sam_domain::workspace::ResourceType, Option<&str>)>> = BTreeMap::new();
    for document in &documents {
        for resource in &document.resource_directory {
            seen.entry(resource.id.as_str()).or_default()
.push((resource.resource_type, resource.capacity_units_per_hour.as_deref()));
        }
    }
    documents.iter().map(|document| {
        document.resource_directory.iter().filter(|resource| {
            let rows = &seen[resource.id.as_str()];
            rows.len() > 1 && resource.capacity_units_per_hour.is_some() && rows.iter().all(|row| *row == rows[0])
        }).map(|resource| (resource.id.clone(), resource.id.clone())).collect()
    }).collect()
}

/// The words a group Schedule adds to its log after it levels the whole group.
pub(crate) fn schedule_notice(group: &GroupLevelingProposal, report: &LevelingReport) -> String {
    let delayed = report.activities.iter().filter(|row| row.delay_elapsed_hours > 0).count();
    let shared = group.request.projects.iter().flat_map(|m| m.shared_resource_ids.values())
.collect::<std::collections::BTreeSet<_>>().len();
    let mut words = format!(
        "Resources leveled during scheduling across {} projects ({shared} shared resources): {delayed} of {} activities of this project start later than their Schedule dates",
        group.request.projects.len(),
        report.activities.len()
);
    if !report.unable_to_level.is_empty() {
        words.push_str(&format!("; {} could not be leveled ({})", report.unable_to_level.len(), report.unable_to_level.join(", ")));
    }
    words.push_str(". The leveled dates are the project's leveling scenario; the Schedule dates are unchanged.");
    words
}

// LEV-3A unit tests. Written to be run at the end of the whole build. Dates are not hand-computed:
// the group places P1's A before P2's B (one shared unit-per-hour crew R, 16 h each, same priority,
// Project ID order), so B must start later than its Schedule date and A must not move.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::{Value, json};
    #[allow(dead_code)]
    mod reviewed_seed {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs"));
    }

    fn member(id: &str, activity: &str, capacity: &str) -> Session {
        let mut s = Session::new(new_document(id, id, "2026-11-09 08:00").unwrap()).unwrap();
        let run = |s: &mut Session, v: Value| reviewed_seed::run(s, v);
        run(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
        run(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
        run(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":capacity}));
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":activity,"wbs":"ROOT","duration_hours":16}));
        run(&mut s, json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}));
        s.schedule_at("2026-11-09 08:00").unwrap();
        s
    }
    fn report_row<'a>(state: &'a ProjectState, activity: &str) -> &'a sam_domain::leveling::LevelingActivity {
        state.accepted_leveling.as_ref().unwrap().proposal.report.activities.iter()
.find(|row| row.activity_id == activity).unwrap()
    }

    #[test]
    fn a_shared_crew_levels_across_the_group_and_every_member_reopens_its_scenario() {
        let (a, b) = (member("P1", "A", "1"), member("P2", "B", "1"));
        let mut states = vec![b.state().clone(), a.state().clone()]; // deliberately not in Project ID order
        schedule_scenarios("P1", &[1, 1], &mut states).unwrap();
        let (b_state, a_state) = (&states[0], &states[1]);
        for state in [a_state, b_state] {
            let group = state.accepted_leveling.as_ref().unwrap().proposal.open_group.as_ref().expect("a group scenario");
            assert_eq!(group.options.open_group.as_ref().unwrap().member_ids, vec!["P1".to_string(), "P2".to_string()]);
            assert_eq!(group.request.projects[0].shared_resource_ids.get("R").map(String::as_str), Some("R"));
            crate::leveling::verify_saved(state).expect("the saved group scenario verifies on reopen");
            assert!(state.calculation.is_some(), "the ordinary Schedule results stay");
        }
        assert_eq!(report_row(a_state, "A").delay_elapsed_hours, 0);
        assert!(report_row(b_state, "B").delay_elapsed_hours > 0, "P2's B waits for the shared crew");
        assert!(report_row(b_state, "B").proposed_start > report_row(b_state, "B").baseline_start);
        let notice = crate::leveling::schedule_notice(b_state.accepted_leveling.as_ref().unwrap());
        assert!(notice.starts_with("Resources leveled during scheduling across 2 projects (1 shared resources): 1 of 1 activities"), "{notice}");
    }

    #[test]
    fn a_crew_with_different_capacity_stays_each_projects_own_and_nothing_waits() {
        let (a, b) = (member("P1", "A", "1"), member("P2", "B", "2"));
        let mut states = vec![a.state().clone(), b.state().clone()];
        schedule_scenarios("P1", &[1, 1], &mut states).unwrap();
        let group = states[0].accepted_leveling.as_ref().unwrap().proposal.open_group.as_ref().unwrap();
        assert!(group.request.projects.iter().all(|m| m.shared_resource_ids.is_empty()));
        assert_eq!(report_row(&states[1], "B").delay_elapsed_hours, 0);
    }

    #[test]
    fn a_held_group_scenario_keeps_its_priorities_when_the_group_is_scheduled_again() {
        let (a, b) = (member("P1", "A", "1"), member("P2", "B", "1"));
        let one = a.state().clone();
        let mut states = vec![one.clone(), b.state().clone()];
        schedule_scenarios("P1", &[1, 1], &mut states).unwrap();
        // Hold a group scenario, give B priority -1 (more urgent than A's 0) and rebuild it.
        let mut held = states[1].clone();
        let accepted = held.accepted_leveling.as_mut().unwrap();
        let mut group = accepted.proposal.open_group.take().unwrap();
        group.request.projects[1].priorities[0].priority = -1;
        accepted.proposal.open_group = Some(group);
        let mut again = vec![one, held];
        // The held group scenario no longer verifies (hand-edited), but the rebuild reads only its request.
        schedule_scenarios("P1", &[1, 1], &mut again).unwrap();
        assert!(report_row(&again[0], "A").delay_elapsed_hours > 0, "B was more urgent, so A waits");
        assert_eq!(report_row(&again[1], "B").delay_elapsed_hours, 0);
    }
}
