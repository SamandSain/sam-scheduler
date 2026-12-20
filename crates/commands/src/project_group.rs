//! Schedule and commit the open project set, with a selected options source.
use super::{Result, Session, json};
use sam_exchange::source_group;
use sam_domain::{
    schedule::ScheduleSettings,
    workspace::{ClosedProjectLink, InterprojectRelationship, LinkedScheduleContext, LinkedSchedulePeer, ProjectDocument, ProjectState},
};
use sam_engine::{LinkedScheduleMember, ScheduleOutcome, calculate_linked_schedule_with_member_options};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub projects: Vec<ExpectedProject>,
    pub options_from: String,
    pub data_date: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionsRequest {
    pub projects: Vec<ExpectedProject>,
    pub options_from: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    pub projects: Vec<ExpectedProject>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedOptions {
    Selected,
    Default,
}

/// Shared options-only save: the same members and options source as a group Schedule, and whether
/// the source's own options or the standard defaults are published. Nothing is calculated.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SharedOptionsRequest {
    pub projects: Vec<ExpectedProject>,
    pub options_from: String,
    pub choice: SavedOptions,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedProject {
    pub id: String,
    pub revision: i64,
}

#[derive(Deserialize, Serialize)]
pub struct SavedProject {
    pub id: String,
    pub revision: i64,
    pub data_date: String,
}

#[cfg(feature = "local-store")]
pub fn schedule_saved(store: &mut Workspace, request: Request) -> Result<Vec<SavedProject>> {
    let mut sessions = open_expected(store, request.projects)?;
    let mut members: Vec<_> = sessions.iter_mut().collect();
    schedule(&mut members, &request.options_from, request.data_date.as_deref())?;
    commit(store, &mut members)
}

#[cfg(feature = "local-store")]
pub fn preview_saved_options(store: &Workspace, request: OptionsRequest, choice: SavedOptions) -> Result<OptionsPreview> {
    let mut sessions = open_expected(store, request.projects)?;
    preview_options(&sessions.iter_mut().collect::<Vec<_>>(), &request.options_from, choice)
}

#[cfg(feature = "local-store")]
pub fn persist_saved_options(store: &mut Workspace, request: OptionsRequest, choice: SavedOptions, preview_sha256: &str) -> Result<Vec<SavedProject>> {
    let mut sessions = open_expected(store, request.projects)?;
    let mut members: Vec<_> = sessions.iter_mut().collect();
    persist_options(store, &mut members, &request.options_from, choice, preview_sha256)
}

#[cfg(feature = "local-store")]
pub(crate) fn open_expected_projects(store: &Workspace, projects: Vec<ExpectedProject>) -> Result<Vec<Session>> {
    open_expected(store, projects)
}

#[cfg(feature = "local-store")]
fn open_expected(store: &Workspace, projects: Vec<ExpectedProject>) -> Result<Vec<Session>> {
    let ids: Vec<_> = projects.iter().map(|project| project.id.as_str()).collect();
    let records = store.load_project_group(&ids)?;
    let mut sessions = Vec::with_capacity(projects.len());
    for (member, record) in projects.into_iter().zip(records) {
        let session = Session::from_persisted_state(record.state, record.revision)
.map_err(|error| format!("Project {}: {error}", member.id))?;
        if session.revision() != member.revision {
            return Err(format!(
                "Project {}: expected revision {}, stored revision {}",
                member.id, member.revision, session.revision()
));
        }
        sessions.push(session);
    }
    Ok(sessions)
}

#[cfg(feature = "local-store")]
pub fn export_xer_saved(store: &Workspace, request: ExportRequest, path: &Path) -> Result<source_group::Report> {
    let (preview, bytes) = stage_xer_saved(store, request, path)?;
    crate::xer_export::publish(path, &bytes)?;
    Ok(preview.report)
}

#[derive(Debug, serde::Serialize)]
pub struct ExportPreview {
    pub approval_sha256: String,
    pub report: source_group::Report,
}

#[cfg(feature = "local-store")]
pub fn preview_xer_saved(store: &Workspace, request: ExportRequest, path: &Path) -> Result<ExportPreview> {
    stage_xer_saved(store, request, path).map(|(preview, _)| preview)
}

#[cfg(feature = "local-store")]
pub fn commit_xer_saved(store: &Workspace, request: ExportRequest, path: &Path, approved: &str) -> Result<source_group::Report> {
    let (preview, bytes) = stage_xer_saved(store, request, path)?;
    if preview.approval_sha256 != approved {
        return Err("The group XER preview changed. Review it again before saving the XER.".into());
    }
    crate::xer_export::publish(path, &bytes)?;
    Ok(preview.report)
}

/// File > Export > XER of several projects: The standard behaviour writes any set of projects to one XER,
/// scheduled or not, together or apart, linked or not, and refuses none. The members of one retained packet whose
/// saved calculations are the group's own go back into that packet (`retained_group`, the captured route); any other
/// set is written as each project's own export joined into one file (`joined_group`). The Preview is tied to every
/// member's saved revision: a member saved since refuses the Commit with nothing written.
#[cfg(feature = "local-store")]
fn stage_xer_saved(store: &Workspace, request: ExportRequest, path: &Path) -> Result<(ExportPreview, Vec<u8>)> {
    crate::xer_export::require_new_destination(path)?;
    let requested = json(&request)?;
    let sessions = open_expected(store, request.projects.clone())?;
    if sessions.is_empty() {
        return Err("Select at least one project to export.".into());
    }
    let ids: BTreeSet<&str> = sessions.iter().map(|session| session.document().input.project.id.as_str()).collect();
    if ids.len() != sessions.len() {
        return Err("A project appears twice in the group export".into());
    }
    let export = match retained_group(&sessions) {
        Ok(mut export) => {
            for session in &sessions {
                let project = &session.document().input.project.id;
                if session.state().accepted_leveling.is_some() {
                    export.report.warnings.push(format!("{project}.accepted_leveling: saved Level dates, allocations and placement order are omitted."));
                }
            }
            export
        }
        Err(_) => joined_group(store, &request.projects)?,
    };
    let approval_sha256 = sam_domain::sha256(&json(&("sam-group-xer-export-v1", requested, path, &export.report))?);
    Ok((ExportPreview { approval_sha256, report: export.report }, export.bytes))
}

/// The retained-packet route: the group's calculated dates written into the one packet every member came from.
/// Refuses (and the export takes the joined route) for any other set.
fn retained_group(sessions: &[Session]) -> Result<source_group::Export> {
    if sessions.len() < 2 {
        return Err("Open at least two linked projects before exporting a group".into());
    }
    let inputs: BTreeMap<_, _> = sessions.iter().map(|session| {
        let doc = session.document();
        Ok((doc.input.project.id.as_str(), calculated_inputs(session)?))
    }).collect::<Result<_>>()?;
    let first = &sessions[0];
    let first_calc = first.state().calculation.as_ref().ok_or("Schedule and commit the entire linked group before exporting")?;
    let members = match first_calc.linked_schedule_v1.as_ref() {
        Some(first_context) => linked_members(sessions, &inputs, first_calc, first_context)?,
        None => unlinked_members(sessions, first_calc)?,
    };
    source_group::export(&members)
}

/// The joined route: each member exactly as File > Export > XER writes it alone (its calculated dates when its saved
/// calculation is current, its inputs otherwise; an imported project from its retained file), in one XER with the
/// shared dictionaries once and the relationships between the members (`sam_exchange::xer_join`). The file is dated
/// today and priced in the workspace's base currency, as the standard behaviour writes an export.
#[cfg(feature = "local-store")]
fn joined_group(store: &Workspace, projects: &[ExpectedProject]) -> Result<source_group::Export> {
    use crate::xer_export::Mode;
    let date = chrono::Utc::now().date_naive().format("%Y-%m-%d").to_string();
    let currency = store.currency_dictionary().ok().map(|saved| saved.dictionary.base)
.filter(|code| code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()))
.unwrap_or_else(|| "USD".into());
    let obs = store.obs().ok();
    let mut parts = Vec::with_capacity(projects.len());
    let mut links = Vec::new();
    let mut warnings = Vec::new();
    for project in projects {
        let session = Session::open(store, &project.id)?;
        if session.revision() != project.revision {
            return Err(format!("Project {}: expected revision {}, stored revision {}", project.id, project.revision, session.revision()));
        }
        let doc = session.document();
        let calculated = match &session.state().calculation {
            Some(calc) => crate::current(doc, calc)?,
            None => false,
        };
        if !calculated && session.state().calculation.is_some() {
            warnings.push(format!("{}: its saved calculation is not current, so the XER carries its inputs. Schedule it to export calculated dates.", project.id));
        }
        let mode = if calculated { Mode::Calculated } else { Mode::Inputs };
        let (export, _) = session.staged_export(&date, &currency, obs.as_ref(), mode, sam_exchange::xer_version::DEFAULT)?;
        warnings.extend(export.report.warnings.iter().map(|warning| format!("{}: {warning}", project.id)));
        links.extend(doc.interproject_relationships.iter().cloned());
        parts.push((project.id.clone(), export.bytes, sam_exchange::TextEncoding::parse(export.report.encoding)?));
    }
    let joined = sam_exchange::xer_join::join(
        &parts.iter().map(|(project, bytes, encoding)| sam_exchange::xer_join::Part { project, bytes, encoding: *encoding }).collect::<Vec<_>>(),
        &links,
)?;
    warnings.extend(joined.warnings);
    let sha256 = sam_domain::sha256(&joined.bytes);
    Ok(source_group::Export {
        report: source_group::Report {
            projects: joined.projects,
            activities: joined.activities,
            relationships: joined.relationships,
            modified_cells: 0,
            source_sha256: String::new(),
            sha256,
            warnings,
        },
        bytes: joined.bytes,
    })
}

/// The inputs a member's saved calculation ran on: a linked group's peers record each member's inputs as the group
/// calculated them, before Schedule applied its updated activities (the transition) and, for an imported project with
/// Resource Dependent activities, with the assignments typed from its retained file. A committed member holds the
/// updated activities, so the group export compares its peers against the member as it was before that transition
/// (fuzzfix2: a good group commit with progress or forecast updates made every export refuse with "another member's
/// current inputs differ").
fn calculated_inputs(session: &Session) -> Result<Vec<u8>> {
    let doc = session.document();
    let transition = session.state().calculation.as_ref().and_then(|c| c.transition_v1.as_ref());
    if transition.is_none() && !crate::assignments::retained_resource_dependent(doc) {
        return json(&(&doc.input, &doc.resource_directory));
    }
    let mut before = doc.clone();
    if let Some(transition) = transition {
        for activity in &mut before.input.activities {
            if let Some(prior) = transition.before_activities.get(&activity.id) {
                *activity = prior.clone();
            }
        }
    }
    match crate::linked_member_projection(&before)? {
        Some(p) => json(&(&p.input, &p.directory)),
        None => json(&(&before.input, &before.resource_directory)),
    }
}

/// Project: DS, OP, CR and HBTF-2, which the 25.12 release opens, schedules together and exports as one XER).
/// The group Schedule calculates each project on its own with the options source's Schedule Options
/// (and, for the latest finish of all projects, the group's finishes), so the saved calculations are
/// one group's when each is current, none holds a relationship to another project, and they share the
/// options and the finishes.
fn unlinked_members<'s>(sessions: &'s [Session], first_calc: &sam_domain::workspace::CalculatedSchedule) -> Result<Vec<source_group::Member<'s>>> {
    let ids: BTreeSet<_> = sessions.iter().map(|session| session.document().input.project.id.clone()).collect();
    let first = sessions[0].document();
    sessions.iter().map(|session| {
        let document = session.document();
        let id = &document.input.project.id;
        let calculation = session.state().calculation.as_ref()
.ok_or("Schedule and commit the entire group before exporting")?;
        if !document.interproject_relationships.is_empty()
            || calculation.linked_schedule_v1.is_some()
            || calculation.closed_links_v1.is_some()
        {
            return Err("Schedule and commit the entire linked group before exporting".into());
        }
        if calculation.open_project_finishes_v1 != first_calc.open_project_finishes_v1
            || calculation.open_project_finishes_v1.as_ref().is_some_and(|finishes| finishes.keys().cloned().collect::<BTreeSet<_>>() != ids)
            || json(&member_options_for(&document.settings, &first.settings))? != json(&document.settings)?
        {
            return Err("Saved group calculations came from different schedules. Schedule and commit the whole group again.".into());
        }
        if !crate::current(document, calculation)? {
            return Err(format!("Project {id}: the calculation is stale. Schedule and commit the whole group again before exporting."));
        }
        Ok(source_group::Member { document, calculation })
    }).collect()
}

fn linked_members<'s>(
    sessions: &'s [Session],
    inputs: &BTreeMap<&str, Vec<u8>>,
    first_calc: &sam_domain::workspace::CalculatedSchedule,
    first_context: &LinkedScheduleContext,
) -> Result<Vec<source_group::Member<'s>>> {
    let first = &sessions[0];
    sessions.iter().map(|session| {
        let document = session.document();
        let calculation = session.state().calculation.as_ref()
.ok_or("Schedule and commit the entire linked group before exporting")?;
        let context = calculation.linked_schedule_v1.as_ref()
.ok_or("Schedule and commit the entire linked group before exporting")?;
        if context.relationships != first_context.relationships
            || calculation.open_project_finishes_v1 != first_calc.open_project_finishes_v1
            || json(&options_for(&document.settings, &first.document().settings))? != json(&document.settings)?
        {
            return Err("Saved group calculations came from different schedules. Schedule and commit the whole group again.".into());
        }
        let id = &document.input.project.id;
        let mut peers = BTreeSet::new();
        for peer in &context.peers {
            let peer_id = peer.input.project.id.as_str();
            if peer_id == id || !peers.insert(peer_id)
                || inputs.get(peer_id) != Some(&json(&(&peer.input, &peer.resource_directory))?)
            {
                return Err(format!("Project {id}: another member's current inputs differ from the saved group. Schedule and commit the whole group again."));
            }
        }
        if peers.len() + 1 != sessions.len() {
            return Err("Export requires all projects included in the saved group calculation".into());
        }
        Ok(source_group::Member { document, calculation })
    }).collect()
}

/// Stage every calculation before changing any open session, then add the group's Data Date line
/// to each member's log (DATADATE, SCH-24: logs the projects scheduled and their earliest Data Date).
pub fn schedule(members: &mut [&mut Session], source: &str, common_date: Option<&str>) -> Result<()> {
    schedule_with(members, source, common_date, false)
}

/// The group Schedule of a reviewed route (LEV-3A-2): the same calculation, but a group whose members
/// hold resource hours is admitted when the options source has Level resources during scheduling on.
/// Only a staged Preview (`group_schedule_review`) or a shared group Preview/Commit calls this; it
/// stages every member or none, and the result reaches storage only through the approved Commit.
pub fn schedule_reviewed(members: &mut [&mut Session], source: &str, common_date: Option<&str>) -> Result<()> {
    schedule_with(members, source, common_date, true)
}

/// Shown instead of the generic resource review refusal when the group has leveling selected but
/// the caller is the direct (unreviewed) route.
pub const GROUP_LEVELING_REVIEW_REQUIRED: &str = "Group Schedule with assignments or Resource Dependent activities requires Preview and Commit. Use Group Schedule in the desktop, workspace preview-group-schedule / commit-group-schedule, or shared Group Schedule.";

fn schedule_with(members: &mut [&mut Session], source: &str, common_date: Option<&str>, reviewed: bool) -> Result<()> {
    let forecasts = members.iter().filter(|s| sam_domain::project_record::effective(s.document()).forecast_start.is_some()).count();
    schedule_members(members, source, common_date, reviewed)?;
    let dates = members.iter().map(|s| s.document().input.project.data_date.clone()).collect::<Vec<_>>();
    let dates = sam_engine::compat::data_date::group_dates(dates.iter().map(String::as_str))?;
    let forecast_used = forecasts > 0 && members.iter().any(|s| s.document().settings.forecast_start_during_scheduling);
    let line = if forecast_used {
        format!("Scheduled {} projects. Earliest Data Date: {} (applied Forecast Start in {forecasts} projects).", dates.projects, dates.earliest)
    } else {
        sam_engine::compat::data_date::group_log_line(&dates, common_date.is_some())
    };
    for session in members.iter_mut() {
        session.notices.push(line.clone());
    }
    // A member whose own option is off is leveled when the options source's is on (LEV-3A). Its own
    // post-Schedule hook says nothing then, so give it the group line here.
    for session in members.iter_mut() {
        if !session.document().settings.level_during_scheduling
            && let Some(scenario) = session.state().accepted_leveling.as_ref()
            && scenario.proposal.open_group.is_some()
        {
            let notice = crate::leveling::schedule_notice(scenario);
            session.notices.push(format!("{notice} Level resources during scheduling is off in this project; the group follows the options source {source}."));
        }
    }
    Ok(())
}

fn schedule_members(members: &mut [&mut Session], source: &str, common_date: Option<&str>, reviewed: bool) -> Result<()> {
    validate_members(members)?;
    for session in members.iter() {
        crate::compat_conversion::require_scheduling(session.document())?;
    }
    let source_options = members.iter()
.map(|session| session.document())
.find(|document| document.input.project.id == source)
.map(|document| document.settings.clone())
.ok_or("The scheduling options source must be an open project")?;
    if !reviewed && members.iter().any(|s| crate::resource_local_review::contains_hours(s.document())
        || crate::resource_schedule_review::contains_rd(s.document()))
    {
        return Err(GROUP_LEVELING_REVIEW_REQUIRED.into());
    }
    if members.iter().any(|session| !session.document().interproject_relationships.is_empty())
        || ranks_group_float_paths(members, &source_options)
    {
        return schedule_linked(members, common_date, &source_options);
    }
    let use_group_finish = source_options.float_end_date == "all_projects";
    // Level resources during scheduling follows the options source project (LEV-3A): the group is
    // leveled together after every member is calculated, over shared resource capacity.
    let level_group = source_options.level_during_scheduling;
    if level_group && use_group_finish {
        return Err("Level resources during scheduling does not cover a latest-finish-of-all-projects Schedule. Clear the option, or level the group from Tools > Level Resources. Nothing was scheduled.".into());
    }
    let mut finishes = BTreeMap::new();
    let mut results = Vec::with_capacity(members.len());
    for session in members.iter() {
        let document = session.document();
        let date = common_date.unwrap_or(&document.input.project.data_date);
        let settings = member_options_for(&document.settings, &source_options);
        let (result, forward_finish) = session.calculate_schedule_state(date, Some(settings), None, true)
.map_err(|error| format!("Project {}: {error}", document.input.project.id))?;
        if use_group_finish {
            let finish = forward_finish.ok_or_else(|| format!(
                "Project {}: latest finish across open projects requires the original scheduling profile",
                document.input.project.id,
))?;
            finishes.insert(document.input.project.id.clone(), finish);
        }
        results.push(result);
    }
    if use_group_finish {
        // Start again from each session's original working state. The first
        // pass may have produced activity transitions as well as a finish.
        for (session, result) in members.iter().zip(&mut results) {
            let document = &result.document;
            let id = document.input.project.id.as_str();
            let (updated, _) = session.calculate_schedule_state(
                &document.input.project.data_date,
                Some(document.settings.clone()),
                Some(&finishes),
                true,
).map_err(|error| format!("Project {id}: {error}"))?;
            *result = updated;
        }
    }
    if level_group {
        let revisions: Vec<i64> = members.iter().map(|session| session.revision()).collect();
        crate::leveling_group::schedule_scenarios(source, &revisions, &mut results)?;
    }
    for (session, result) in members.iter_mut().zip(results) {
        session.stage_schedule_state(result);
    }
    Ok(())
}

/// Calc3: ranks multiple float paths once over the whole open group, whether or not the projects are linked (the 25.12 release
/// a reference case, 12 unlinked projects with the first project's 10 paths: paths 1 to 10 run through the four projects of lowest float
/// only, `a reference case` 1, 2, 7, `a reference case` 3, 4, 6, `a reference case` 5, 9, 10, `a reference case` 8, none in the other eight; SAM numbered 1 to 10 in each
/// project). An unlinked group that calculates them is scheduled as one graph, so the paths share one ranking.
fn ranks_group_float_paths(members: &[&mut Session], source: &ScheduleSettings) -> bool {
    source.multiple_float_paths && members.iter().all(|session| {
        let settings = options_for(&session.document().settings, source);
        settings.calculation_rules.as_deref() == Some(sam_engine::compat::RULES)
            && matches!(settings.critical_method.as_str(), "total_float" | "longest_path") && !settings.level_during_scheduling
    })
}

fn link_key(link: &InterprojectRelationship) -> (&str, &str) {
    (&link.successor.project, &link.source_id)
}

fn linked_relationships(members: &[&mut Session]) -> Result<Vec<InterprojectRelationship>> {
    let ids: BTreeSet<_> = members.iter().map(|session| session.document().input.project.id.as_str()).collect();
    let mut links = BTreeMap::new();
    for session in members {
        for link in &session.document().interproject_relationships {
            // A link to a project outside the group is that member's closed-peer link (B03,
            // closed_project::group_links), not a link of the group's graph.
            if [&link.predecessor, &link.successor].iter().any(|endpoint| !ids.contains(endpoint.project.as_str())) {
                continue;
            }
            let (prior, count) = links.entry(link_key(link)).or_insert((link, 0));
            if *prior != link {
                return Err(format!("Both endpoint projects must retain the same interproject relationship {}", link.source_id));
            }
            *count += 1;
        }
    }
    links.into_values().map(|(link, count)| {
        if count != 2 {
            return Err(format!("Both endpoint projects must retain interproject relationship {}", link.source_id));
        }
        Ok(link.clone())
    }).collect()
}

fn linked_outcomes<'a>(
    mut members: Vec<LinkedScheduleMember<'a>>,
    settings: &ScheduleSettings,
    links: &[InterprojectRelationship],
    closed: &[ClosedProjectLink],
    member_options: Option<&BTreeMap<&str, &ScheduleSettings>>,
) -> Result<BTreeMap<&'a str, ScheduleOutcome>> {
    members.sort_by_key(|member| member.input.project.id.as_str());
    let outcomes = calculate_linked_schedule_with_member_options(&members, settings, links, closed, member_options)?;
    Ok(members.into_iter().map(|member| member.input.project.id.as_str()).zip(outcomes).collect())
}

fn linked_finishes(
    outcomes: &BTreeMap<&str, ScheduleOutcome>,
    settings: &ScheduleSettings,
) -> Result<Option<BTreeMap<String, String>>> {
    if settings.float_end_date != "all_projects" {
        return Ok(None);
    }
    outcomes.iter().map(|(&id, outcome)| {
        let finish = outcome.forward_finish.clone().ok_or("Missing linked project finish")?;
        Ok((id.to_owned(), finish))
    }).collect::<Result<_>>().map(Some)
}

fn schedule_linked(
    members: &mut [&mut Session],
    common_date: Option<&str>,
    options: &ScheduleSettings,
) -> Result<()> {
    let links = linked_relationships(members)?;
    // SCHED-GROUP-2 (B03): links of members to projects outside the group are closed-peer links,
    // calculated with the group on the same graph; every member keeps the whole group's list.
    let open: BTreeSet<String> = members.iter().map(|session| session.document().input.project.id.clone()).collect();
    let mut closed = Vec::new();
    for session in members.iter() {
        closed.extend(crate::closed_project::group_links(session.document(), &open, options.ignore_external_relationships)
.map_err(|error| format!("Project {}: {error}", session.document().input.project.id))?);
    }
    let states: Vec<_> = members.iter().map(|session| {
        let document = session.document();
        let id = &document.input.project.id;
        let date = common_date.unwrap_or(&document.input.project.data_date);
        let settings = options_for(&document.settings, options);
        if settings.calculation_rules.as_deref() != Some(sam_engine::compat::RULES)
            || !matches!(settings.critical_method.as_str(), "total_float" | "longest_path") || settings.level_during_scheduling
        {
            return Err(format!("Project {id}: linked scheduling requires the source rules with leveling off"));
        }
        session.prepare_schedule_state(date, Some(settings), true)
.map_err(|error| format!("Project {id}: {error}"))
    }).collect::<Result<_>>()?;
    let projections = states.iter().map(|state| crate::linked_member_projection(&state.document)).collect::<Result<Vec<_>>>()?;
    let inputs: Vec<_> = states.iter().zip(&projections).map(|(state, projection)| match projection {
        Some(p) => LinkedScheduleMember { input: &p.input, resources: &p.directory },
        None => LinkedScheduleMember { input: &state.document.input, resources: &state.document.resource_directory },
    }).collect();
    let member_options = states.iter().map(|state| {
        let doc = &state.document;
        (doc.input.project.id.as_str(), &doc.settings)
    }).collect();
    let outcomes = linked_outcomes(inputs, options, &links, &closed, Some(&member_options))?;
    let finishes = linked_finishes(&outcomes, options)?;
    let mut outcomes: BTreeMap<_, _> = outcomes.into_iter().map(|(id, outcome)| (id.to_owned(), outcome)).collect();
    let mut peers: Vec<_> = states.iter().zip(&projections).map(|(state, projection)| match projection {
        Some(p) => LinkedSchedulePeer { input: p.input.clone(), resource_directory: p.directory.clone() },
        None => LinkedSchedulePeer {
            input: state.document.input.clone(),
            resource_directory: state.document.resource_directory.clone(),
        },
    }).collect();
    peers.sort_by(|a, b| a.input.project.id.cmp(&b.input.project.id));
    let mut results = Vec::with_capacity(states.len());
    for ((session, state), projection) in members.iter().zip(states).zip(&projections) {
        let id = &state.document.input.project.id;
        let mut outcome = outcomes.remove(id).ok_or("Missing linked project calculation")?;
        if let Some(projection) = projection {
            crate::finish_projected_outcome(&state.document, projection, &mut outcome)?;
        }
        let context = LinkedScheduleContext {
            peers: peers.iter().filter(|peer| peer.input.project.id != *id).cloned().collect(),
            relationships: links.clone(),
            member_options_v1: true,
        };
        let closed_links = (!closed.is_empty()).then(|| closed.clone());
        let (next, _) = session.finish_schedule_state(state, outcome, finishes.clone(), Some(context), closed_links, false)?;
        results.push(next);
    }
    for (session, result) in members.iter_mut().zip(results) {
        session.stage_schedule_state(result);
    }
    Ok(())
}

pub(super) fn replay_linked_schedule(
    doc: &ProjectDocument,
    linked: &LinkedScheduleContext,
    finishes: Option<&BTreeMap<String, String>>,
    closed: Option<&[ClosedProjectLink]>,
) -> Result<ScheduleOutcome> {
    let id = doc.input.project.id.as_str();
    let closed = closed.unwrap_or(&[]);
    let touches = |link: &&InterprojectRelationship| link.predecessor.project == id || link.successor.project == id;
    // This member's relationships are its links in the group's graph and its own closed-peer links (B03).
    let incident = linked.relationships.iter().chain(closed.iter().map(|c| &c.relationship)).filter(touches);
    let actual: BTreeMap<_, _> = incident.map(|link| (link_key(link), link)).collect();
    let retained: BTreeMap<_, _> = doc.interproject_relationships.iter().map(|link| (link_key(link), link)).collect();
    // A group scheduled as one graph for its shared float path ranking has no links (`ranks_group_float_paths`): it has peers.
    if actual != retained || (linked.relationships.is_empty() && closed.is_empty() && linked.peers.is_empty()) {
        return Err("Saved linked relationships do not match retained project endpoints".into());
    }
    for link in closed.iter().filter(|c| touches(&&c.relationship)) {
        crate::closed_project::check_group_link(doc, link)?;
    }
    let projection = crate::linked_member_projection(doc)?;
    let own = match &projection {
        Some(p) => LinkedScheduleMember { input: &p.input, resources: &p.directory },
        None => LinkedScheduleMember { input: &doc.input, resources: &doc.resource_directory },
    };
    let members = std::iter::once(own)
.chain(linked.peers.iter().map(|peer| LinkedScheduleMember { input: &peer.input, resources: &peer.resource_directory }))
.collect();
    let member_options = BTreeMap::from([(id, &doc.settings)]);
    let mut outcomes = linked_outcomes(members, &doc.settings, &linked.relationships, closed,
        linked.member_options_v1.then_some(&member_options))?;
    if linked_finishes(&outcomes, &doc.settings)?.as_ref() != finishes {
        return Err("Saved linked project finishes do not match the forward pass".into());
    }
    let mut outcome = outcomes.remove(id).ok_or("Missing linked project calculation")?;
    if let Some(projection) = &projection {
        crate::finish_projected_outcome(doc, projection, &mut outcome)?;
    }
    Ok(outcome)
}

/// Compare the options selected for the group, independently of project identity.
pub fn options_conflict(members: &[&Session], source: &str) -> Result<bool> {
    let source_options = members.iter()
.map(|session| session.document())
.find(|document| document.input.project.id == source)
.map(|document| &document.settings)
.ok_or("The scheduling options source must be an open project")?;
    for session in members {
        let options = &session.document().settings;
        if json(options)? != json(&options_for(options, source_options))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The options a member of an unlinked group is scheduled with. The group follows the options source
/// (the 25.12 release logs "Use scheduling options from DS"), except the options that release reads from each
/// projects' options differ: applying
/// every project's own options raised the differing values from 9,818 to 25,951, in every file, so
/// the group does not take them all from the projects. Per project: the start-to-start lag origin
/// (Retained Logic, Use Expected Finish, the relationship lag calendar and the open-ended
/// critical option each made the projects that differ from the source worse: a least-squares fit
/// of the change per project over 146 projects, and single-difference projects a reference case and a reference case
/// for the lag calendar). Total float type and outer-dependency handling did not move the values
/// and stay with the source until a field-by-field measurement says otherwise (list104.json and
///
/// least-squares fit above came from the run that changed every field at once; changing that one field alone
/// (the first project's sched_lag_early_start_flag written into every project's row, SAM caaa28ee, the same 13
/// files against the 25.12 release, evidence rdalap2-dev pp-sslag*.txt) gives fewer differing values in 5 files and the
/// same in 8, none worse: a reference case 781 -> 515, a reference case 1,848 -> 1,709, a reference case 504 -> 448, a reference case 652 -> 634,
/// a reference case 207 -> 200. Receipt: a reference case a reference case (own flag Y, the source a reference case's N), In Progress with SS 0
/// from the In Progress A1040 restarting 08:00: The standard behaviour keeps it at the data date 00:00 in the group file, and at 08:00
/// in the project's own file a reference case. The function stays so a field the standard behaviour does read per project can return here.
pub(crate) fn member_options_for(project: &ScheduleSettings, source: &ScheduleSettings) -> ScheduleSettings {
    options_for(project, source)
}

pub(crate) fn options_for(project: &ScheduleSettings, source: &ScheduleSettings) -> ScheduleSettings {
    // Project identity, criticality fields on the PROJECT row and the local
    // calculation context belong to the target rather than SCHEDOPTIONS.
    ScheduleSettings {
        default_project: project.default_project.clone(),
        critical_method: project.critical_method.clone(),
        critical_threshold_hours: project.critical_threshold_hours,
        origin: project.origin.clone(),
        calculation_rules: project.calculation_rules.clone(),
        compat_release: project.compat_release.clone(),
        automatic_scheduling: project.automatic_scheduling,
        level_during_scheduling: project.level_during_scheduling,
        recalculate_assignment_costs: project.recalculate_assignment_costs,
        admin_use_assigned_calendar_conversions: project.admin_use_assigned_calendar_conversions,
        // The ending activity names an activity of one project, so it stays the target's own.
        float_paths: source.float_paths.clone().map(|f| sam_domain::schedule::FloatPathSettings {
            endpoint: project.float_paths.as_ref().and_then(|p| p.endpoint.clone()),
..f
        }),
..source.clone()
    }
}

fn validate_members(members: &[&mut Session]) -> Result<()> {
    if members.len() < 2 {
        return Err("Open at least two projects to work with a project group".into());
    }
    let mut ids = BTreeSet::new();
    for session in members {
        let id = &session.document().input.project.id;
        if !ids.insert(id) {
            return Err(format!("Project {id} appears twice in the open group"));
        }
    }
    Ok(())
}

fn selected_settings(members: &[&mut Session], source: &str, choice: SavedOptions) -> Result<ScheduleSettings> {
    validate_members(members)?;
    let source = members.iter().find(|member| member.document().input.project.id == source)
.ok_or("The scheduling options source must be an open project")?;
    Ok(match choice {
        SavedOptions::Selected => source.document().settings.clone(),
        SavedOptions::Default => super::schedule_options::default_options(&source.document().settings, &source.document().input.project.id),
    })
}

/// Shared groups: the options-only state of every member, from the group's saved heads (clean
/// sessions), with whether each changed. The server publishes them in one transaction; a member
/// whose options already agree is kept as it is. Results are carried exactly as in `persist_options`.
pub fn stage_options(
    members: &[&mut Session],
    source: &str,
    choice: SavedOptions,
) -> Result<Vec<(ProjectState, bool)>> {
    let settings = selected_settings(members, source, choice)?;
    members.iter().map(|member| {
        let id = &member.document().input.project.id;
        if member.dirty() {
            return Err(format!("Project {id}: save the working changes before changing saved options."));
        }
        Ok(match options_only(member.state(), &settings)? {
            Some(next) => (next, true),
            None => (member.state().clone(), false),
        })
    }).collect()
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OptionsPreview {
    pub preview_sha256: String,
    pub lines: Vec<crate::group_schedule_review::GroupReviewLine>,
}

pub fn review_options(
    members: &[&mut Session], source: &str, choice: SavedOptions, staged: &[(ProjectState, bool)],
) -> Result<OptionsPreview> {
    let after = crate::lan::preview_identity(members.iter().zip(staged).map(|(s, (state, _))| (s.revision(), state)))?;
    let before = crate::lan::preview_identity(members.iter().map(|s| (s.revision(), s.state())))?;
    let mut lines = Vec::new();
    for (member, (state, changed)) in members.iter().zip(staged) {
        if !changed { continue; }
        let mut next = member.staging_copy();
        next.replace(state.clone());
        let (changes, _) = member.review_lines(&next)?;
        let project = &state.document.input.project.id;
        lines.extend(changes.into_iter().map(|change| crate::group_schedule_review::GroupReviewLine {
            project: project.clone(), subject: change.subject, field: change.field,
            before: change.before, after: change.after,
        }));
    }
    Ok(OptionsPreview { preview_sha256: sam_domain::sha256(&json(&("group-options-v1", source, choice, before, after))?), lines })
}

pub fn preview_options(members: &[&mut Session], source: &str, choice: SavedOptions) -> Result<OptionsPreview> {
    let staged = stage_options(members, source, choice)?;
    review_options(members, source, choice, &staged)
}

#[cfg(feature = "local-store")]
fn stage_local_options(
    store: &Workspace, members: &[&mut Session], source: &str, choice: SavedOptions,
) -> Result<(OptionsPreview, Vec<(ProjectState, bool)>, Vec<Option<ProjectState>>)> {
    let settings = selected_settings(members, source, choice)?;
    let expected = members.iter().map(|member| ExpectedProject {
        id: member.document().input.project.id.clone(), revision: member.revision(),
    }).collect();
    let mut stored = open_expected(store, expected)?;
    let saved: Vec<_> = stored.iter_mut().collect();
    let updates = saved.iter().map(|member| {
        Ok(match options_only(member.state(), &settings)? {
            Some(next) => (next, true),
            None => (member.state().clone(), false),
        })
    }).collect::<Result<Vec<_>>>()?;
    let mut preview = review_options(&saved, source, choice, &updates)?;
    let working = members.iter().map(|member| options_only(member.state(), &settings)).collect::<Result<Vec<_>>>()?;
    if members.iter().any(|member| member.dirty()) {
        // Bind any staged draft to the approval, but write only the option change over the stored heads.
        let drafts = crate::lan::preview_identity(members.iter().map(|s| (s.revision(), s.state())))?;
        let resulting = crate::lan::preview_identity(members.iter().zip(&working)
.map(|(session, after)| (session.revision(), after.as_ref().unwrap_or(session.state()))))?;
        preview.preview_sha256 = sam_domain::sha256(&json(&(preview.preview_sha256, drafts, resulting))?);
    }
    Ok((preview, updates, working))
}

#[cfg(feature = "local-store")]
pub fn preview_local_options(
    store: &Workspace, members: &[&mut Session], source: &str, choice: SavedOptions,
) -> Result<OptionsPreview> {
    Ok(stage_local_options(store, members, source, choice)?.0)
}

/// Publish the option change from the stored revisions. Apply it separately
/// to the open copies so other staged edits stay uncommitted.
#[cfg(feature = "local-store")]
pub fn persist_options(
    store: &mut Workspace,
    members: &mut [&mut Session],
    source: &str,
    choice: SavedOptions,
    preview_sha256: &str,
) -> Result<Vec<SavedProject>> {
    let (review, updates, working) = stage_local_options(store, members, source, choice)?;
    if review.preview_sha256 != preview_sha256 {
        return Err("The group options differ from the Preview. Preview the options again; nothing was saved.".into());
    }
    let bytes = updates.iter().map(|(state, changed)| changed.then(|| json(state)).transpose())
.collect::<Result<Vec<_>>>()?;
    let revisions = store.save_project_group(members.iter().zip(&updates).map(|(member, update)| {
        (member.revision(), &update.0, update.1)
    }))?;
    let mut result = Vec::with_capacity(members.len());
    for (((member, draft), bytes), revision) in members.iter_mut().zip(working).zip(bytes).zip(revisions) {
        if let Some(draft) = draft {
            member.replace(draft);
        }
        if let Some(bytes) = bytes {
            member.revision = revision;
            member.saved_bytes = std::sync::Arc::new(bytes);
            member.update_dirty();
        }
        let project = &member.document().input.project;
        result.push(SavedProject { id: project.id.clone(), revision, data_date: project.data_date.clone() });
    }
    Ok(result)
}

fn options_only(state: &ProjectState, source: &ScheduleSettings) -> Result<Option<ProjectState>> {
    let options = options_for(&state.document.settings, source);
    let selected = json(&options)?;
    if json(&state.document.settings)? == selected {
        return Ok(None);
    }
    super::schedule_options::admit(&options, &state.document.settings, &state.document.input.project.id)?;
    let mut next = state.clone();
    next.document.settings = options;
    super::schedule_options::carry_result(state, &mut next)?;
    next.accepted_leveling = None;
    super::validate(&next.document)?;
    Ok(Some(next))
}

/// Keep every in-memory draft on failure, including a conflict in a clean member.
#[cfg(feature = "local-store")]
pub fn commit(store: &mut Workspace, members: &mut [&mut Session]) -> Result<Vec<SavedProject>> {
    let payloads = members.iter().map(|session| {
        session.dirty().then(|| json(session.state())).transpose()
    }).collect::<Result<Vec<_>>>()?;
    let revisions = store.save_project_group(members.iter().map(|session| {
        (session.revision(), session.state(), session.dirty())
    }))?;
    let mut saved = Vec::with_capacity(members.len());
    for ((session, bytes), revision) in members.iter_mut().zip(payloads).zip(revisions) {
        if let Some(bytes) = bytes {
            session.mark_saved(revision, bytes);
        }
        let project = &session.document().input.project;
        saved.push(SavedProject { id: project.id.clone(), revision, data_date: project.data_date.clone() });
    }
    Ok(saved)
}

// ---- Default project of an open project group (STRUCTURE-018, SAM's own rule) ----
//
// SAM pins every project's `ScheduleSettings.default_project` to its own ID, and that stays. The
// group's default project is a choice made while projects are open together; it is not saved in a
// project. It names the project whose Schedule Options the group Schedule dialog starts from, and
// the project that owns the group's defaults. It is not a claim: The standard stored default project
// (the database help 22.12, "Working with multiple projects" and 49096) is read as the same idea, and
// The standard per-window behaviour is not copied.

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultRequest {
    pub projects: Vec<ExpectedProject>,
    pub default_project: String,
}

/// One member's ownership as the group sees it under a chosen default project.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct MemberDefaults {
    pub id: String,
    pub data_date: String,
    pub is_default: bool,
    /// The member's own Schedule Options already equal those the default project would give it.
    pub options_match_default: bool,
    /// Edits stay in the member that owns the row; the default project never takes another member's edits.
    pub edits_owned_by: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct DefaultReport {
    pub default_project: String,
    pub members: Vec<MemberDefaults>,
}

/// The group's default after the open set changes: the previous default while it is still open,
/// otherwise the first open project (in open order). `open` lists the open project IDs.
pub fn default_after_change(open: &[&str], previous: Option<&str>) -> Option<String> {
    previous.filter(|p| open.contains(p)).or_else(|| open.first().copied()).map(str::to_owned)
}

/// Check a requested default: the group must have two open projects and the default must be one.
pub fn set_default_project(open: &[&str], requested: &str) -> Result<String> {
    if open.len() < 2 {
        return Err("Open at least two projects to set a default project".into());
    }
    if !open.contains(&requested) {
        return Err(format!("Default project {requested} is not an open project"));
    }
    Ok(requested.to_owned())
}

/// Who owns what under `default`: options compared to what the default project would give each member.
pub fn default_report(members: &[&Session], default: &str) -> Result<DefaultReport> {
    let ids: Vec<_> = members.iter().map(|s| s.document().input.project.id.as_str()).collect();
    set_default_project(&ids, default)?;
    let source = members.iter().map(|s| s.document())
.find(|d| d.input.project.id == default)
.map(|d| &d.settings)
.ok_or("The default project must be an open project")?;
    let rows = members.iter().map(|session| {
        let document = session.document();
        let id = document.input.project.id.clone();
        Ok(MemberDefaults {
            is_default: id == default,
            options_match_default: json(&document.settings)? == json(&options_for(&document.settings, source))?,
            data_date: document.input.project.data_date.clone(),
            edits_owned_by: id.clone(),
            id,
        })
    }).collect::<Result<Vec<_>>>()?;
    Ok(DefaultReport { default_project: default.to_owned(), members: rows })
}

/// Saved-group form for the command line: open the expected revisions, report ownership. Nothing is saved.
#[cfg(feature = "local-store")]
pub fn default_report_saved(store: &Workspace, request: DefaultRequest) -> Result<DefaultReport> {
    let sessions = open_expected(store, request.projects)?;
    let members: Vec<_> = sessions.iter().collect();
    default_report(&members, &request.default_project)
}

#[cfg(test)]
mod member_options_tests {
    use super::*;

    fn settings(id: &str) -> ScheduleSettings {
        crate::compat_conversion::new_settings(id)
    }

    #[test]
    fn a_member_follows_the_source_for_the_start_to_start_lag_origin_and_the_rest() {
        let mut own = settings("B");
        own.start_to_start_lag_from = "early_start".into();
        own.progress_mode = "progress_override".into();
        let mut source = settings("A");
        source.start_to_start_lag_from = "actual_start".into();
        source.progress_mode = "retained_logic".into();
        source.float_end_date = "all_projects".into();
        let chosen = member_options_for(&own, &source);
        // The 25.12 release a reference case a reference case: the source's lag origin, not the member's own.
        assert_eq!(chosen.start_to_start_lag_from, "actual_start");
        assert_eq!(chosen.progress_mode, "retained_logic");
        assert_eq!(chosen.float_end_date, "all_projects");
        assert_eq!(chosen.default_project, "B");
    }

    #[test]
    fn choosing_the_options_twice_gives_the_same_options_so_a_reopened_group_still_matches() {
        let mut own = settings("B");
        own.start_to_start_lag_from = "early_start".into();
        let mut source = settings("A");
        source.start_to_start_lag_from = "actual_start".into();
        let once = member_options_for(&own, &source);
        assert_eq!(member_options_for(&once, &source), once);
    }
}
