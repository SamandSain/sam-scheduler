use crate::{Result, Session, json};
use sam_domain::{
    leveling::{
        AcceptedLeveling, AcceptedLevelingKind, LevelingReport, LevelingRequest,
        WorkspaceLevelingKind, WorkspaceLevelingProposal,
    },
    workspace::{CalculatedSchedule, ProjectDocument, ProjectState},
};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use std::path::Path;
#[cfg(feature = "local-store")]
#[path = "leveling_closed.rs"]
mod closed;

/// Conservative identity of the admission, schema, persistence and dependency contract.
pub fn guard_source_hash() -> String {
    sam_domain::sha256(
        concat!(
            include_str!("leveling.rs"),
            include_str!("leveling_closed.rs"),
            include_str!("leveling_group.rs"),
            include_str!("../../exchange/src/source_leveling.rs"),
            include_str!("lib.rs"),
            include_str!("validation.rs"),
            include_str!("resource_usage.rs"),
            include_str!("assignments.rs"),
            include_str!("costs.rs"),
            include_str!("../../domain/src/lib.rs"),
            include_str!("../../domain/src/workspace.rs"),
            include_str!("../../domain/src/schedule.rs"),
            include_str!("../../domain/src/assignments.rs"),
            include_str!("../../domain/src/leveling.rs"),
            include_str!("../../domain/src/strict_json.rs"),
            include_str!("../../storage/src/lib.rs"),
            include_str!("../../../Cargo.lock")
)
.as_bytes(),
)
}

/// `saved`: a scenario the project holds, which an earlier build may have made; a proposal being accepted must be this build's.
fn verify_proposal(document: &ProjectDocument, proposal: &WorkspaceLevelingProposal, saved: bool) -> Result<()> {
    if proposal.revision < 1
        || proposal.state_sha256.len() != 64
        || !proposal.state_sha256.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err("Invalid leveling proposal revision/state identity".into());
    }
    if !saved && !this_build(proposal) {
        return Err(
            "Leveling source identity conflict: prepare a new proposal with this build".into(),
);
    }
    if let Some(group) = &proposal.open_group {
        return crate::leveling_group::verify_accepted_member(document, proposal, group);
    }
    let recomputed = preview_with_closed_demand(
        &json(document)?, proposal.request_json.as_bytes(), &proposal.closed_project_demand,
)?;
    if !same_result(&recomputed, &proposal.report) {
        return Err("Leveling proposal does not match independent recomputation".into());
    }
    Ok(())
}

/// Whether this build prepared the proposal.
fn this_build(proposal: &WorkspaceLevelingProposal) -> bool {
    proposal.guard_source_sha256 == guard_source_hash() && proposal.report.engine_source_sha256 == sam_engine::source_hash()
}

/// The same leveled dates, delays and reasons, whichever build calculated them.
fn same_result(now: &LevelingReport, saved: &LevelingReport) -> bool {
    let mut now = now.clone();
    now.engine_source_sha256.clone_from(&saved.engine_source_sha256);
    if let (Some(now), Some(saved)) = (&mut now.compat_schedule, &saved.compat_schedule) { crate::leave_out_unsaved_costs(&mut now.activities, &saved.activities); }
    if saved.leveled_costs.is_empty() { now.leveled_costs.clear(); }
    now == *saved
}

/// A baseline's marked leveled dates against the same leveling run again on its frozen document.
pub(crate) fn verify_leveled_dates(document: &ProjectDocument, saved: &sam_domain::baselines::LeveledDates) -> Result<()> {
    let recomputed = preview_with_closed_demand(&json(document)?, saved.request_json.as_bytes(), &[])?;
    let schedule = recomputed.compat_schedule.ok_or("The baseline's leveled dates cannot be reproduced on the rules")?;
    if schedule.activities != saved.activities || schedule.scheduled_finish != saved.scheduled_finish {
        return Err("The baseline's leveled dates do not match independent recomputation".into());
    }
    Ok(())
}

/// The scenario of a project whose Project ID changed: the same leveling of `document` under its new ID, when it gives the same
/// leveled dates. None otherwise, and for a project group's scenario, whose other projects are not at hand.
pub(crate) fn under_new_id(document: &ProjectDocument, accepted: &AcceptedLeveling) -> Option<AcceptedLeveling> {
    if accepted.proposal.open_group.is_some() {
        return None;
    }
    let bytes = json(document).ok()?;
    let mut request = parse_request(accepted.proposal.request_json.as_bytes()).ok()?;
    request.document_sha256 = sam_domain::sha256(&bytes);
    let request_json = String::from_utf8(json(&request).ok()?).ok()?;
    let report = preview_with_closed_demand(&bytes, request_json.as_bytes(), &accepted.proposal.closed_project_demand).ok()?;
    if report.activities != accepted.proposal.report.activities {
        return None;
    }
    let mut next = accepted.clone();
    next.proposal.guard_source_sha256 = guard_source_hash();
    next.proposal.request_json = request_json;
    next.proposal.report = report;
    Some(next)
}

pub(crate) fn verify_saved(state: &ProjectState) -> Result<()> {
    if let Some(accepted) = &state.accepted_leveling {
        verify_proposal(&state.document, &accepted.proposal, true).map_err(|e|
            format!("Stored leveling scenario refused: {e}. Export the exact revision for recovery or restore a known-good revision without this scenario."))?;
    }
    Ok(())
}

/// Old-build derived output must never lock intact original project input. A scenario an earlier build saved stays when this build
/// levels the project to the same result (every update of SAM used to set it aside); a project group's is set aside as before,
/// because its other projects are not at hand here.
pub(crate) fn reconcile_saved(state: &mut ProjectState, revision: i64) -> Result<Vec<String>> {
    if let Some(accepted) = &state.accepted_leveling
        && !this_build(&accepted.proposal)
        && (accepted.proposal.open_group.is_some() || verify_proposal(&state.document, &accepted.proposal, true).is_err())
    {
        state.accepted_leveling = None;
        return Ok(vec![format!(
            "Leveling scenario from another build set aside; revision {revision} keeps it. Original input is unchanged. The next save commits this derived-state cleanup. Export the preserved revision from History or the workspace CLI for recovery; prepare a new proposal before acceptance."
)]);
    }
    verify_saved(state)?;
    Ok(vec![])
}

/// The Level settings a project holds without a leveling scenario: an imported project without saved Level settings
/// reads its retained file's own (SCHEDOPTIONS, `compat_source_request`); otherwise the saved Level settings, or none
/// (the standard defaults). Schedule's leveling uses them, and Level Resources opens on them.
fn held_request(state: &ProjectState) -> Result<LevelingRequest> {
    let document = &state.document;
    if state.leveling_options.is_none() && document.source_xer.is_some() {
        return compat_source_request(document, state.calculation.as_ref());
    }
    let (within_total_float, overallocation_percent, minimum_preserved_float_hours, preserve_scheduled_dates) = match &state.leveling_options {
        Some(options) => {
            let (value, _) = sam_domain::costs::decimal(&options.overallocation_percent)
.map_err(|_| "Saved Level overallocation must be a nonnegative decimal percentage")?;
            (options.within_total_float, (value > 0).then(|| options.overallocation_percent.clone()),
                options.minimum_preserved_float_hours.filter(|hours| *hours > 0), options.preserve_scheduled_dates)
        }
        None => (false, None, None, None),
    };
    Ok(LevelingRequest {
        kind: sam_domain::leveling::LevelingKind::Serial,
        document_sha256: String::new(),
        priorities: Vec::new(),
        selected_resource_ids: None,
        capacity_calendar: None,
        within_total_float,
        overallocation_percent,
        closed_projects: None,
        minimum_preserved_float_hours,
        preserve_scheduled_dates,
        recalculate_assignment_costs: false,
    })
}

/// The leveling scenario a Schedule saves when "Level resources during scheduling" is selected
/// (LEV-1). It is the same separate scenario Tools > Level Resources accepts: the ordinary CPM dates
/// the Schedule just calculated are not overwritten. `state` is the staged
/// state after the CPM results are in; `revision` is the committed revision it was staged from.
///
/// Settings come from, in order: the scenario the project already holds (its request is reused with
/// every priority, selected resource, capacity basis, float limit and reserve it carries), the saved
/// Level settings (`ProjectState.leveling_options`: within total float and overallocation), then the
/// defaults (every Activity Leveling Priority 0, all assigned resources, Resource calendars, no float
/// limit). A scenario that was prepared with closed projects is not rebuilt here: those allocations
/// come from other workspace records, so it must be re-run from Level Resources.
pub(crate) type SchedulePeers = (sam_domain::leveling::ClosedProjectScope, Vec<sam_domain::leveling::ClosedProjectDemand>);

/// The other projects a Schedule's leveling considers: an imported project whose own Level settings consider
/// assignments in other projects (SCHEDOPTIONS level_outer_assign_flag Y, level_outer_assign_priority), read as Tools >
/// Level Resources reads them (the 25.12 release levels around them when Schedule levels). None when it does not consider them or
/// no other project shares a Labor resource.
#[cfg(feature = "local-store")]
pub(crate) fn schedule_peers(store: &Workspace, state: &ProjectState) -> Result<Option<SchedulePeers>> {
    let document = &state.document;
    let Some(source) = document.source_xer.as_ref() else { return Ok(None) };
    let Ok(raw) = sam_exchange::source_leveling::read(source, &document.input.project.id) else { return Ok(None) };
    if raw.include_other_projects != "Y" {
        return Ok(None);
    }
    let Some(cutoff) = raw.other_projects_priority.as_deref().and_then(|p| p.trim().parse::<u8>().ok()).filter(|p| (1..=100).contains(p)) else {
        return Ok(None);
    };
    let Some(scope) = closed::other_projects(store, document, cutoff)? else { return Ok(None) };
    let (demand, _) = closed::resolve(store, document, &scope)?;
    Ok(Some((scope, demand)))
}

pub(crate) fn schedule_scenario(state: &ProjectState, revision: i64, peers: Option<&SchedulePeers>) -> Result<AcceptedLeveling> {
    schedule_scenario_with(state, revision, peers, &|_| {})
}

/// The same scenario with the caller's own settings applied to the request before every activity gets its priority.
pub(crate) fn schedule_scenario_with(
    state: &ProjectState,
    revision: i64,
    peers: Option<&SchedulePeers>,
    tweak: &dyn Fn(&mut LevelingRequest),
) -> Result<AcceptedLeveling> {
    let document = &state.document;
    let mut request = match &state.accepted_leveling {
        Some(held) => {
            let request = parse_request(held.proposal.request_json.as_bytes())?;
            if peers.is_none() && (request.closed_projects.is_some() || !held.proposal.closed_project_demand.is_empty()) || held.proposal.open_group.is_some() {
                return Err("The leveling scenario this project holds uses closed projects or an open project group; run Level Resources again to renew it, or clear it before scheduling with Level resources during scheduling".into());
            }
            request
        }
        None => held_request(state)?,
    };
    request.closed_projects = peers.map(|(scope, _)| scope.clone());
    tweak(&mut request);
    let closed_demand: Vec<sam_domain::leveling::ClosedProjectDemand> = peers.map(|(_, demand)| demand.clone()).unwrap_or_default();
    // Every activity once, in Activity ID order: kept priorities stay, new activities start at 0. An imported
    // project leveled on the standard rules keeps the standard list (an empty one levels in Activity ID order) and a new activity
    // takes the standard Normal rank.
    if document.source_xer.is_none() || !request.priorities.is_empty() {
        let kept: std::collections::BTreeMap<String, i32> =
            request.priorities.iter().map(|row| (row.activity_id.clone(), row.priority)).collect();
        let mut ids: Vec<&str> = document.input.activities.iter().map(|a| a.id.as_str()).collect();
        ids.sort_unstable();
        // A kept priority stays; any other activity takes its own Leveling Priority field: The standard rank 0 to 4 on
        // an imported project, SAM's rank around its default 0 (Normal 0, Top -2... Lowest 2) on a native one.
        let own: std::collections::BTreeMap<&str, sam_domain::schedule::LevelingPriority> =
            document.input.activities.iter().map(|a| (a.id.as_str(), a.leveling_priority)).collect();
        let imported = document.source_xer.is_some();
        request.priorities = ids
.into_iter()
.map(|id| {
                let field = own.get(id).copied().unwrap_or_default();
                let default = if imported { field.rank() } else { field.native_rank() };
                sam_domain::leveling::ActivityPriority { activity_id: id.to_string(), priority: kept.get(id).copied().unwrap_or(default) }
            })
.collect();
    }
    let document_bytes = json(document)?;
    request.document_sha256 = sam_domain::sha256(&document_bytes);
    let request_bytes = json(&request)?;
    let report = preview_with_closed_demand(&document_bytes, &request_bytes, &closed_demand)
.map_err(|why| format!("Level resources during scheduling could not level this project ({why})"))?;
    Ok(AcceptedLeveling {
        kind: AcceptedLevelingKind::Accepted,
        proposal: WorkspaceLevelingProposal {
            kind: WorkspaceLevelingKind::Proposal,
            revision: revision.max(1),
            state_sha256: sam_domain::sha256(&json(state)?),
            guard_source_sha256: guard_source_hash(),
            request_json: String::from_utf8(request_bytes).map_err(crate::error)?,
            closed_project_demand: closed_demand,
            open_group: None,
            report,
        },
    })
}

/// An imported project whose own Level settings consider assignments in other projects (SCHEDOPTIONS
/// level_outer_assign_flag Y; the standard "Consider assignments in other projects with priority equal/higher than"): Schedule's
/// piece 3). Tools > Level Resources levels it around them (`Session::other_projects_scope`). None otherwise.
pub(crate) fn schedule_other_projects_notice(document: &ProjectDocument) -> Option<String> {
    let source = document.source_xer.as_ref()?;
    let raw = sam_exchange::source_leveling::read(source, &document.input.project.id).ok()?;
    (raw.include_other_projects == "Y").then(|| "This project's Level settings consider assignments in other projects; leveling during scheduling levels it on its own. Use Tools > Level Resources with Consider assignments in other projects to level it around them.".to_owned())
}

/// The words a Schedule adds to its log after it levels: what moved and what could not.
pub(crate) fn schedule_notice(scenario: &AcceptedLeveling) -> String {
    if let Some(group) = &scenario.proposal.open_group {
        return crate::leveling_group::schedule_notice(group, &scenario.proposal.report);
    }
    let report = &scenario.proposal.report;
    let delayed = report.activities.iter().filter(|row| row.delay_elapsed_hours > 0).count();
    let mut words = format!(
        "Resources leveled during scheduling: {delayed} of {} activities start later than their Schedule dates",
        report.activities.len()
);
    if !report.unable_to_level.is_empty() {
        words.push_str(&format!("; {} could not be leveled ({})", report.unable_to_level.len(), report.unable_to_level.join(", ")));
    }
    words.push_str(". The leveled dates are the project's leveling scenario; the Schedule dates are unchanged.");
    words
}

impl Session {
    fn require_saved_leveling(&self) -> Result<()> {
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before preparing or accepting leveling".into());
        }
        Ok(())
    }

    /// Binds the existing pure proposal to a committed Session. No history/cache writes.
    pub fn prepare_leveling(&self, request: &[u8]) -> Result<WorkspaceLevelingProposal> {
        #[cfg(feature = "local-store")]
        {
            self.prepare_leveling_inner(request, None)
        }
        #[cfg(not(feature = "local-store"))]
        {
            self.require_saved_leveling()?;
            if parse_request(request)?.closed_projects.is_some() {
                return Err("Closed-project leveling requires a saved workspace preview.".into());
            }
            self.leveling_proposal(request, Vec::new())
        }
    }

    /// The browser try-out holds its project in memory with no workspace and nothing to Commit first: the proposal for
    /// the project's own resources as it is now (other projects' assignments need a workspace and are refused).
    pub fn prepare_leveling_in_memory(&self, request: &[u8]) -> Result<WorkspaceLevelingProposal> {
        if parse_request(request)?.closed_projects.is_some() {
            return Err("Other projects' assignments are not part of this project's leveling here.".into());
        }
        self.leveling_proposal(request, Vec::new())
    }

    /// The browser try-out's acceptance of a proposal from `prepare_leveling_in_memory`: the same checks as the
    /// workspace's acceptance (the project is the one the proposal was made from, the build is the same, the leveled
    /// dates recompute identically), then the scenario is kept with the project in memory as one undoable step.
    pub fn accept_leveling_in_memory(&mut self, proposal: &[u8]) -> Result<()> {
        let proposal: WorkspaceLevelingProposal = sam_domain::strict_json::parse(proposal)?;
        if proposal.open_group.is_some() || !proposal.closed_project_demand.is_empty() {
            return Err("Accept this Level proposal for its entire open project group.".into());
        }
        if proposal.revision != self.revision()
            || proposal.state_sha256 != sam_domain::sha256(&json(self.state())?)
        {
            return Err("Leveling revision/state conflict: prepare a new proposal from the project as it is now".into());
        }
        if proposal.guard_source_sha256 != guard_source_hash()
            || proposal.report.engine_source_sha256 != sam_engine::source_hash()
        {
            return Err("Leveling source identity conflict: prepare a new proposal with this build".into());
        }
        let recomputed = preview_with_closed_demand(&json(self.document())?, proposal.request_json.as_bytes(), &[])?;
        if recomputed != proposal.report {
            return Err("Leveling proposal does not match independent recomputation".into());
        }
        let mut next = self.state.clone();
        next.accepted_leveling = Some(AcceptedLeveling {
            kind: AcceptedLevelingKind::Accepted,
            proposal,
        });
        self.replace(next);
        Ok(())
    }

    #[cfg(feature = "local-store")]
    pub fn prepare_workspace_leveling(&self, store: &Workspace, request: &[u8]) -> Result<WorkspaceLevelingProposal> {
        self.prepare_leveling_inner(request, Some(store))
    }

    /// opens on the project's own settings): an imported project's retained SCHEDOPTIONS, or the saved Level settings.
    /// None when they cannot be read.
    pub fn held_leveling_request(&self) -> Option<LevelingRequest> {
        held_request(self.state()).ok()
    }

    /// The ordered priority list an imported project's own Level settings hold, for Level Resources to open on, and the entries of it
    /// SAM has no such field for (A23). None with a leveling scenario or saved Level settings, or without a list.
    pub fn held_leveling_priorities(&self) -> Option<(Vec<crate::leveling_priorities::PriorityRow>, Vec<String>)> {
        let state = self.state();
        if state.accepted_leveling.is_some() || state.leveling_options.is_some() {
            return None;
        }
        let source = state.document.source_xer.as_ref()?;
        let raw = sam_exchange::source_leveling::read(source, &state.document.input.project.id).ok()?;
        Some(crate::leveling_priorities::from_source(&raw.priority_order)).filter(|(rows, unread)| !rows.is_empty() || !unread.is_empty())
    }

    /// What the leveling priorities sort each activity by: its own fields, and the current schedule result's dates and float.
    pub fn leveling_facts(&self) -> Vec<crate::leveling_priorities::Facts> {
        let state = self.state();
        crate::leveling_priorities::facts(&state.document, state.calculation.as_ref(), sam_domain::schedule::LevelingPriority::native_rank)
    }

    /// The "Consider assignments in other projects with priority equal/higher than" priority an imported project's own
    /// Level settings hold (SCHEDOPTIONS level_outer_assign_flag Y, level_outer_assign_priority), when it holds
    /// neither a leveling scenario nor saved Level settings: The standard behaviour opens Level Resources with the box marked at it
    ///. None otherwise.
    pub fn held_other_projects_priority(&self) -> Option<u8> {
        let state = self.state();
        if state.accepted_leveling.is_some() || state.leveling_options.is_some() {
            return None;
        }
        let source = state.document.source_xer.as_ref()?;
        let raw = sam_exchange::source_leveling::read(source, &state.document.input.project.id).ok()?;
        (raw.include_other_projects == "Y").then_some(())?;
        raw.other_projects_priority?.trim().parse::<u8>().ok().filter(|p| (1..=100).contains(p))
    }

    /// Level Resources' "Consider assignments in other projects with priority equal/higher than": the
    /// workspace's other projects sharing a Labor resource with this one (by Resource ID), as the request's
    /// closed-project scope (None when no other project shares one).
    #[cfg(feature = "local-store")]
    pub fn other_projects_scope(
        &self,
        store: &Workspace,
        priority_cutoff: u8,
) -> Result<Option<sam_domain::leveling::ClosedProjectScope>> {
        closed::other_projects(store, self.document(), priority_cutoff)
    }

    #[cfg(feature = "local-store")]
    fn prepare_leveling_inner(&self, request: &[u8], store: Option<&Workspace>) -> Result<WorkspaceLevelingProposal> {
        self.require_saved_leveling()?;
        // Schedule goes on without the resources of a file it cannot read; leveling without them would do nothing and look done.
        if crate::assignments::retained_assignments(self.document()) && let Err(why) = crate::resource_copy::schedule_projection(self.document()) {
            return Err(format!("Level Resources cannot read the resources of the imported file, so nothing was leveled. {why}"));
        }
        let parsed = parse_request(request)?;
        let closed_project_demand = if let Some(scope) = &parsed.closed_projects {
            let store = store.ok_or("Closed-project leveling requires a saved workspace preview.")?;
            closed::resolve(store, self.document(), scope)?.0
        } else {
            Vec::new()
        };
        self.leveling_proposal(request, closed_project_demand)
    }

    /// The proposal for `request` over this committed Session, with the closed-project demand already resolved.
    fn leveling_proposal(&self, request: &[u8], closed_project_demand: Vec<sam_domain::leveling::ClosedProjectDemand>) -> Result<WorkspaceLevelingProposal> {
        let report = preview_with_closed_demand(&json(self.document())?, request, &closed_project_demand)?;
        Ok(WorkspaceLevelingProposal {
            kind: WorkspaceLevelingKind::Proposal,
            revision: self.revision(),
            state_sha256: sam_domain::sha256(&json(self.state())?),
            guard_source_sha256: guard_source_hash(),
            request_json: String::from_utf8(request.to_vec()).map_err(crate::error)?,
            closed_project_demand,
            open_group: None,
            report,
        })
    }

    /// Validate/recompute, create a consistent backup, then CAS commit. Failure never
    /// changes this Session. A backup can remain if another writer wins the CAS.
    #[cfg(feature = "local-store")]
    pub fn accept_leveling(
        &mut self,
        store: &mut Workspace,
        proposal: &[u8],
        backup: &Path,
) -> Result<i64> {
        self.require_saved_leveling()?;
        let proposal: WorkspaceLevelingProposal = sam_domain::strict_json::parse(proposal)?;
        if proposal.open_group.is_some() {
            return Err("Accept this Level proposal for its entire open project group.".into());
        }
        if proposal.revision != self.revision()
            || proposal.state_sha256 != sam_domain::sha256(&json(self.state())?)
        {
            return Err("Leveling revision/state conflict: prepare a new proposal from the committed project".into());
        }
        verify_proposal(self.document(), &proposal, false)?;
        let request = parse_request(proposal.request_json.as_bytes())?;
        let peer_records = if let Some(scope) = &request.closed_projects {
            let (demand, records) = closed::resolve(store, self.document(), scope)?;
            if demand != proposal.closed_project_demand {
                return Err("Closed-project demand differs from the reviewed workspace sources.".into());
            }
            records
        } else {
            Vec::new()
        };
        // Check the chosen workspace as well as Session identity before making a backup.
        let record = store.load(&self.document().input.project.id)?;
        if record.revision != self.revision() || json(&record.state)? != *self.saved_bytes {
            return Err("Leveling workspace revision/state conflict; reload the project".into());
        }
        let mut next = self.state.clone();
        next.accepted_leveling = Some(AcceptedLeveling {
            kind: AcceptedLevelingKind::Accepted,
            proposal,
        });
        let bytes = json(&next)?;
        if bytes.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("Accepted leveling state exceeds 16 MiB storage limit".into());
        }
        store.backup(backup)?;
        let backup_store = Workspace::open_read_only(backup)?;
        let backed = backup_store.load(&self.document().input.project.id)?;
        if backed.revision != self.revision() || json(&backed.state)? != *self.saved_bytes {
            return Err("Leveling backup revision/state conflict; no acceptance committed".into());
        }
        for record in &peer_records {
            let peer = backup_store.load(&record.state.document.input.project.id)?;
            if peer.revision != record.revision {
                return Err("Closed-project backup revision conflict; no acceptance committed.".into());
            }
        }
        drop(backup_store);
        let revision = store.save_project_group(
            std::iter::once((self.revision(), &next, true))
.chain(peer_records.iter().map(|peer| (peer.revision, &peer.state, false))),
)?[0];
        self.replace(next);
        self.revision = revision;
        self.saved_bytes = std::sync::Arc::new(bytes);
        self.dirty = false;
        self.notices.clear();
        self.pending_leveling_cleanup = false;
        Ok(revision)
    }

    /// r19-cli: the project as it would be after Level Resources on its own resources (the settings the project holds, or the
    /// given ones), as a staged copy for a reviewed Preview. Writes nothing; the caller saves the copy with the revision check.
    pub fn stage_level_resources(
        &self,
        within_total_float: Option<bool>,
        selected_resource_ids: Option<Vec<String>>,
        priorities: Vec<(String, i32)>,
) -> Result<Session> {
        self.require_saved_leveling()?;
        let tweak = |request: &mut LevelingRequest| {
            if let Some(within) = within_total_float {
                request.within_total_float = within;
            }
            if selected_resource_ids.is_some() {
                request.selected_resource_ids = selected_resource_ids.clone();
            }
            for (activity_id, priority) in &priorities {
                match request.priorities.iter_mut().find(|row| &row.activity_id == activity_id) {
                    Some(row) => row.priority = *priority,
                    None => request.priorities.push(sam_domain::leveling::ActivityPriority { activity_id: activity_id.clone(), priority: *priority }),
                }
            }
        };
        let scenario = schedule_scenario_with(self.state(), self.revision(), None, &tweak)?;
        let mut next = self.state.clone();
        next.accepted_leveling = Some(scenario);
        let mut staged = Session::from_persisted_state(next, self.revision())?;
        staged.dirty = true;
        Ok(staged)
    }

    /// r19-cli: the project without its accepted leveling scenario, as a staged copy for a reviewed Preview.
    pub fn stage_clear_leveling(&self) -> Result<Session> {
        self.require_saved_leveling()?;
        if self.state.accepted_leveling.is_none() {
            return Err("This project holds no leveling scenario to clear.".into());
        }
        let mut next = self.state.clone();
        next.accepted_leveling = None;
        let mut staged = Session::from_persisted_state(next, self.revision())?;
        staged.dirty = true;
        Ok(staged)
    }

    /// Stage removal as an ordinary undoable change; caller commits explicitly.
    pub fn clear_leveling(&mut self) -> bool {
        if self.deferral.is_some() { return false; }
        if self.state.accepted_leveling.is_none() {
            return self.pending_leveling_cleanup;
        }
        let mut next = self.state.clone();
        next.accepted_leveling = None;
        self.replace(next);
        true
    }

    pub fn export_leveling(&self, path: &Path) -> Result<()> {
        verify_saved(self.state())?;
        let accepted = self
.state
.accepted_leveling
.as_ref()
.ok_or("No accepted leveling scenario. If a scenario was set aside, export its preserved revision from History or the workspace CLI for recovery.")?;
        crate::write_new(path, &json(accepted)?)
    }

    /// The calculation every dated output and baseline carries: The standard leveled dates when the accepted scenario was
    /// leveled on the standard rules, else the Schedule's.
    pub(crate) fn output_calculation(&self) -> Result<Option<sam_domain::workspace::CalculatedSchedule>> {
        Ok(match self.compat_leveled_calculation()? {
            Some(leveled) => Some(leveled),
            None => self.state.calculation.clone(),
        })
    }
}

/// Hash-check exact caller bytes, then produce a scenario without touching Session/storage.
pub fn preview_leveling(document: &[u8], request: &[u8]) -> Result<LevelingReport> {
    preview_with_closed_demand(document, request, &[])
}

/// The ordinary admission checks for a Level run. Saved curve or manual plans do not stop Level
/// (CURVES-LEVEL): `validate` has already proved every plan against its pinned basis, and the other
/// checks run on the same document without the plans; the engine then levels with the per-hour units.
fn require_level_calculation(doc: &ProjectDocument) -> Result<()> {
    if !sam_domain::resource_distribution::present(&doc.input) {
        return crate::require_local_assignment_calculation(doc);
    }
    crate::validate(doc)?;
    let mut flat = doc.clone();
    flat.input = sam_engine::without_distribution(&doc.input)?;
    crate::require_local_assignment_calculation(&flat)
}

pub(crate) fn parse_request(request: &[u8]) -> Result<LevelingRequest> {
    if request.len() > 16 * 1024 * 1024 {
        return Err("Leveling inputs must each be at most 16 MiB".into());
    }
    sam_domain::strict_json::parse(request).map_err(|e| format!("Invalid leveling request: {e}"))
}

fn preview_with_closed_demand(
    document: &[u8],
    request: &[u8],
    closed_demand: &[sam_domain::leveling::ClosedProjectDemand],
) -> Result<LevelingReport> {
    if document.len() > 16 * 1024 * 1024 || request.len() > 16 * 1024 * 1024 {
        return Err("Leveling inputs must each be at most 16 MiB".into());
    }
    let req = parse_request(request)?;
    if req.document_sha256 != sam_domain::sha256(document) {
        return Err("Leveling document hash conflict: export the intended revision and update the request explicitly".into());
    }
    let doc: ProjectDocument = sam_domain::strict_json::parse(document)
.map_err(|e| format!("Invalid SAM document: {e}"))?;
    crate::validate(&doc)?;
    if doc.source_xer.is_some() {
        return preview_compat(document, request, &doc, &req, closed_demand);
    }
    crate::require_capacity_edit(&doc)?;
    // A project made in SAM with SS/FF/SF links, leads or lags, constraints or other shapes the native leveler
    // does not take is leveled on the general rules, as an imported project is.
    if !native_leveler_takes(&doc.input) {
        return preview_compat(document, request, &doc, &req, closed_demand);
    }
    require_level_calculation(&doc)?;
    let outcome = sam_engine::preview_leveling(
        &doc.input,
        &doc.settings,
        &doc.resource_directory,
        &req,
        closed_demand,
)?;
    let material_assignments_not_leveled = material_assignments(&doc)?;
    let leveled_costs = if req.recalculate_assignment_costs { leveled_costs(&doc, &outcome.activities)? } else { Vec::new() };
    Ok(LevelingReport {
        kind: "sam_leveling_proposal_v1".into(),
        document_sha256: sam_domain::sha256(document),
        request_sha256: sam_domain::sha256(request),
        engine_source_sha256: sam_engine::source_hash(),
        project_id: doc.input.project.id,
        data_date: doc.input.project.data_date,
        scope: sam_domain::leveling::SCOPE.into(),
        read_only: true,
        selected_resource_ids: req.selected_resource_ids,
        capacity_calendar: req.capacity_calendar,
        within_total_float: req.within_total_float,
        overallocation_percent: req.overallocation_percent,
        unable_to_level: outcome.unable_to_level,
        overallocated_within_float: outcome.overallocated_within_float,
        closed_project_demand_sha256: (!closed_demand.is_empty())
.then(|| json(&closed_demand).map(|bytes| sam_domain::sha256(&bytes)))
.transpose()?,
        minimum_preserved_float_hours: req.minimum_preserved_float_hours,
        material_assignments_not_leveled,
        activities: outcome.activities,
        compat_schedule: None,
        leveled_costs,
    })
}

/// Whether the engine's native leveler takes this project: Task Dependent activities only, zero-lag Finish-to-Start
/// links and no constraints or expected finish (the shape its `leveling_baseline` checks again). A project outside it is
/// leveled on the general rules (`level_compat`), which take every relationship type, leads and lags, constraints and
/// Resource Dependent work.
/// It lives here and not in the engine: the engine's source identity decides whether saved dates are current, and a
/// change there makes every schedule saved by an earlier release look out of date.
fn native_leveler_takes(p: &sam_domain::schedule::ProjectSnapshot) -> bool {
    let progress_taken = |a: &sam_domain::schedule::Activity| match a.status.as_str() {
        "not_started" => {
            a.actual_start.is_none() && a.actual_finish.is_none() && a.remaining_duration_hours.is_none_or(|v| v == a.duration_hours)
        }
        "in_progress" => {
            a.actual_start.is_some() && a.actual_finish.is_none() && a.remaining_duration_hours.is_none_or(|v| v <= a.duration_hours)
        }
        "completed" => a.actual_start.is_some() && a.actual_finish.is_some(),
        _ => false,
    };
    !p.activities.is_empty()
        && p.activities.iter().all(|a| {
            a.activity_type == "task_dependent"
                && matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration" | "fixed_units" | "fixed_units_per_time")
                && progress_taken(a)
                && a.constraints.is_empty()
                && a.expected_finish.is_none()
        })
        && p.relationships.iter().all(|r| r.relationship_type == "FS" && r.lag_hours.minutes() == 0)
}

/// Level Resources on a project imported from the standard behaviour: The standard rules (`sam_engine::level_compat`), on the
/// assignments and resources the project's own Schedule types from its retained file
/// (`resource_copy::schedule_projection`). It only reads: the imported document and its retained file are not
/// changed (a Level is a separate scenario, saved by Accept). The admission is Schedule's own. With "Consider
/// assignments in other projects" the other projects' resolved assignments (`closed::resolve`) are fixed demand on the
/// shared resources.
fn preview_compat(
    document: &[u8],
    request: &[u8],
    doc: &ProjectDocument,
    req: &LevelingRequest,
    closed_demand: &[sam_domain::leveling::ClosedProjectDemand],
) -> Result<LevelingReport> {
    crate::require_source_support(doc)?;
    crate::assignments::require_schedule_calculation(doc)?;
    let scheduled = crate::calculate_one(doc, None)?;
    let projected = crate::schedule_projection_for(doc)?;
    let no_extra = std::collections::BTreeMap::new();
    let (input, directory, extra) = match &projected {
        Some(projection) => (&projection.input, projection.directory.as_slice(), &projection.extra),
        None => (&doc.input, doc.resource_directory.as_slice(), &no_extra),
    };
    let scheduled = with_untyped_task_rates(doc, input, scheduled)?;
    let leveled = sam_engine::level_compat(input, &doc.settings, directory, &scheduled, extra, req, closed_demand)?;
    // Run9 (misc9; the 25.12 release od-lv-rc, refused with "Resource Dependent Schedule accepts local documents only"): an imported project is not
    // re-priced here (that needs the local assignment calculation); its calculated export re-prices its own assignment rows as the standard
    // Recalculate Assignment Costs does (xer_export.rs `compat_recalc_after_level`).
    let leveled_costs = if req.recalculate_assignment_costs && doc.source_xer.is_none() { leveled_costs(doc, &leveled.activities)? } else { Vec::new() };
    Ok(LevelingReport {
        kind: "sam_leveling_proposal_v1".into(),
        document_sha256: sam_domain::sha256(document),
        request_sha256: sam_domain::sha256(request),
        engine_source_sha256: sam_engine::source_hash(),
        project_id: doc.input.project.id.clone(),
        data_date: doc.input.project.data_date.clone(),
        scope: sam_domain::leveling::COMPAT_SCOPE.into(),
        read_only: true,
        selected_resource_ids: req.selected_resource_ids.clone(),
        capacity_calendar: req.capacity_calendar,
        within_total_float: req.within_total_float,
        overallocation_percent: req.overallocation_percent.clone(),
        unable_to_level: leveled.unable_to_level,
        overallocated_within_float: leveled.overallocated_within_float,
        closed_project_demand_sha256: (!closed_demand.is_empty())
.then(|| json(&closed_demand).map(|bytes| sam_domain::sha256(&bytes)))
.transpose()?,
        minimum_preserved_float_hours: req.minimum_preserved_float_hours,
        material_assignments_not_leveled: material_assignments(doc)?,
        activities: leveled.activities,
        compat_schedule: Some(leveled.schedule),
        leveled_costs,
    })
}

/// The Schedule `level_compat` reads its assignment rates from, with each remaining Labor or Nonlabor assignment of a Task
/// Dependent activity that Schedule did not type added at the file's remaining Units/Time. levels every
/// such assignment; Schedule types the assignments of Fixed Duration Task Dependent activities only
/// (`resource_copy::review_assignment`), so Level saw none of a Fixed Units or Fixed Units/Time activity's: The 25.12 release
/// fz-s5728419 A2720 (Fixed Units/Time, RES1 1/h) waits behind A2450's RES1 until 9 Feb and A2770 (Fixed Units, RES3 2/h)
/// behind A2120 until 9 Feb ("delayed due to resource leveling"), while SAM booked and delayed neither (9 of the 14 open
/// Task Dependent assignment rows there carried no rate). Only the rates are added; the leveled results are built as before.
fn with_untyped_task_rates(
    doc: &ProjectDocument,
    input: &sam_domain::schedule::ProjectSnapshot,
    mut scheduled: sam_engine::ScheduleOutcome,
) -> Result<sam_engine::ScheduleOutcome> {
    use sam_domain::assignments::{RESULT_FIELD, ResourceCalculation};
    let Some(source) = doc.source_xer.as_ref() else { return Ok(scheduled) };
    let Ok(rows) = sam_exchange::source_leveling::remaining_rates(source, &doc.input.project.id) else { return Ok(scheduled) };
    let open_task_dependent: std::collections::BTreeSet<&str> = input.activities.iter()
.filter(|a| a.activity_type == "task_dependent" && a.status != "completed")
.map(|a| a.id.as_str())
.collect();
    for result in &mut scheduled.activities {
        let id = result.key.activity.as_str();
        if !open_task_dependent.contains(id) {
            continue;
        }
        let mut typed: Vec<ResourceCalculation> = match result.values.get(RESULT_FIELD) {
            Some(text) => serde_json::from_str(text).map_err(|e| e.to_string())?,
            None => Vec::new(),
        };
        let before = typed.len();
        for (_, resource, rate) in rows.iter().filter(|(activity, _, _)| activity.as_str() == id) {
            if typed.iter().any(|row| &row.resource_id == resource) {
                continue;
            }
            typed.push(ResourceCalculation {
                resource_id: resource.clone(),
                planned_units_per_hour: rate.clone(),
                remaining_units_per_hour: rate.clone(),
                start: String::new(),
                finish: String::new(),
                remaining_units_scale: None,
            });
        }
        if typed.len() != before {
            result.values.insert(RESULT_FIELD.into(), serde_json::to_string(&typed).map_err(|e| e.to_string())?);
        }
    }
    Ok(scheduled)
}

/// Level Resources "Recalculate assignment costs after leveling": every assignment priced at its
/// activity's leveled dates, the way Tools > Recalculate Assignment Costs prices the current dates
/// (`cost_recalc::report`, the same admission). A copy of the inputs holds each delayed activity at its leveled
/// start with a Mandatory Start; the document itself is not changed.
fn leveled_costs(
    doc: &ProjectDocument,
    activities: &[sam_domain::leveling::LevelingActivity],
) -> Result<Vec<sam_domain::cost_recalc::RecalculatedAssignment>> {
    let why = |e: String| format!("Recalculate assignment costs after leveling: {e}");
    crate::require_local_assignment_calculation(doc).map_err(why)?;
    let mut input = doc.input.clone();
    for row in activities.iter().filter(|row| row.proposed_start != row.baseline_start) {
        if let Some(activity) = input.activities.iter_mut().find(|a| a.id == row.activity_id) {
            activity.constraints = vec![serde_json::json!({"kind": "sam_mandatory_start_v1", "date": row.proposed_start})];
        }
    }
    sam_engine::recalculate_assignment_costs(&input, &doc.settings, &doc.resource_directory, None).map_err(why)
}

/// The standard Level Resources settings of an imported project (SCHEDOPTIONS, RSRCLEVELLIST and each activity's
/// priority_type), as the request its Level uses when the project holds neither a scenario nor saved Level settings
///. The minimum float counts only within float. Any other ordered
/// list of priority fields numbers the activities as Level Resources' own list does (A23; `calculation` gives its dates and float).
pub(crate) fn compat_source_request(doc: &ProjectDocument, calculation: Option<&CalculatedSchedule>) -> Result<LevelingRequest> {
    use sam_exchange::source_leveling;
    let source = doc.source_xer.as_ref().ok_or("This project has no retained source file")?;
    // A file without its own Level settings levels on the standard defaults: all resources, Activity ID order, scheduled
    // dates preserved.
    let Ok(raw) = source_leveling::read(source, &doc.input.project.id) else {
        return Ok(LevelingRequest {
            kind: sam_domain::leveling::LevelingKind::Serial,
            document_sha256: String::new(),
            priorities: Vec::new(),
            selected_resource_ids: None,
            capacity_calendar: None,
            within_total_float: false,
            overallocation_percent: None,
            closed_projects: None,
            minimum_preserved_float_hours: None,
            preserve_scheduled_dates: Some(true),
            recalculate_assignment_costs: false,
        });
    };
    let within_total_float = raw.within_total_float == "Y";
    let selected_resource_ids = if raw.all_resources {
        None
    } else {
        let encoding = sam_exchange::TextEncoding::parse(&source.encoding)?;
        let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding)?;
        let table = xer.table("RSRC")?;
        let (id, short) = (table.field("rsrc_id")?, table.field("rsrc_short_name")?);
        let names: std::collections::BTreeMap<&str, &str> = table.rows.iter().map(|r| (r[id].as_str(), r[short].as_str())).collect();
        let mut ids = Vec::new();
        for resource in &raw.resource_ids {
            ids.push((*names.get(resource.as_str()).ok_or("A selected resource is not in the retained RSRC table")?).to_owned());
        }
        Some(ids)
    };
    let minimum_preserved_float_hours = raw.minimum_float_hours.as_deref()
.and_then(|hours| sam_domain::costs::decimal(hours).ok())
.and_then(|(value, scale)| u32::try_from(value / 10u128.pow(scale)).ok())
.filter(|hours| within_total_float && *hours > 0);
    let overallocation_percent = sam_domain::costs::decimal(&raw.overallocation_percent).ok()
.filter(|(value, _)| *value > 0).map(|_| raw.overallocation_percent.clone());
    let priorities = if raw.priority_order == source_leveling::ACTIVITY_PRIORITY_ASCENDING {
        // The activities' own Leveling Priority fields (imported from TASK.priority_type, Top 0 to Lowest 4), in Activity ID order.
        let mut rows: Vec<_> = doc.input.activities.iter()
.map(|a| sam_domain::leveling::ActivityPriority { activity_id: a.id.clone(), priority: a.leveling_priority.rank() })
.collect();
        rows.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
        rows
    } else {
        let (rows, _) = crate::leveling_priorities::from_source(&raw.priority_order);
        if rows.is_empty() {
            Vec::new()
        } else {
            let facts = crate::leveling_priorities::facts(doc, calculation, sam_domain::schedule::LevelingPriority::rank);
            let mut numbered = crate::leveling_priorities::in_order(&facts, &rows);
            numbered.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
            numbered
        }
    };
    Ok(LevelingRequest {
        kind: sam_domain::leveling::LevelingKind::Serial,
        document_sha256: String::new(),
        priorities,
        selected_resource_ids,
        capacity_calendar: None,
        within_total_float,
        overallocation_percent,
        closed_projects: None,
        minimum_preserved_float_hours,
        preserve_scheduled_dates: Some(raw.preserve_schedule_dates != "N"),
        recalculate_assignment_costs: false,
    })
}

pub(crate) fn material_assignments(doc: &ProjectDocument) -> Result<Vec<sam_domain::leveling::LevelingMaterial>> {
    let mut material_assignments_not_leveled: Vec<_> = sam_domain::resource_details::read(doc)?
.into_iter()
.filter_map(|record| match record {
            sam_domain::resource_details::Record::MaterialAssignment { activity_id, resource_id, .. } => {
                Some(sam_domain::leveling::LevelingMaterial { activity_id, resource_id })
            }
            _ => None,
        })
.collect();
    material_assignments_not_leveled.sort_by(|a, b| (&a.activity_id, &a.resource_id).cmp(&(&b.activity_id, &b.resource_id)));
    Ok(material_assignments_not_leveled)
}
