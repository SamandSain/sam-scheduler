//! Reviewed calendar batches on both persistence paths, using existing Session commands.
use crate::{Command, Session, lan::{ProjectRevision, SchedulePreview}};
use sam_domain::{
    calendars::CalendarType,
    schedule::{Calendar, DatedCalendarOverride, Hours},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, path::Path};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
    #[serde(default)]
    pub schedule: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    AddCalendar { calendar: Calendar },
    CopyCalendar { source_id: String, new_id: String },
    CopyProjectCalendar { source: CopySource, new_id: String, destination_type: CalendarType },
    CalendarUpdate { calendar: Calendar },
    /// The project calendar's week and conversion factors only (ID and exceptions stay); the same edit the generic command makes.
    WeeklyCalendar { working_weekdays: Vec<u32>, work_intervals: Vec<[String; 2]>, hours_per_day: Hours, hours_per_week: Hours, hours_per_month: Hours, hours_per_year: Hours },
    DeleteCalendar { id: String },
    AssignActivityCalendar { activity_id: String, calendar_id: String },
    AssignResourceCalendar {
        resource_id: String,
        #[serde(deserialize_with = "required_calendar_id")]
        calendar_id: Option<String>,
    },
    CalendarConversions {
        calendar_id: String,
        hours_per_day: Hours,
        hours_per_week: Hours,
        hours_per_month: Hours,
        hours_per_year: Hours,
    },
    AssignedCalendarConversions { enabled: bool },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopySource {
    pub project_id: String,
    pub expected_revision: i64,
    pub calendar_id: String,
}

impl Request {
    pub fn copy_source(&self) -> Option<&CopySource> {
        self.changes.iter().find_map(|change| match change {
            Change::CopyProjectCalendar { source, .. } => Some(source),
            _ => None,
        })
    }
}

pub fn copy_definition(
    source: &ProjectRevision,
    pin: &CopySource,
    new_id: &str,
    destination_type: CalendarType,
    keep_project_base: bool,
) -> Result<Calendar, String> {
    let input = &source.state.document.input;
    if input.project.id != pin.project_id || source.revision != pin.expected_revision {
        return Err("Source project revision or identity changed. Preview the copy again.".into());
    }
    let calendar = input.calendar_by_id(&pin.calendar_id).ok_or("Unknown source calendar")?;
    if !matches!(calendar.calendar_type, None | Some(CalendarType::Project)) {
        return Err("Choose a Project calendar as the source.".into());
    }
    let preserve_base = keep_project_base && destination_type != CalendarType::Global;
    let mut copy = if preserve_base { calendar.clone() } else { input.resolved(calendar)? };
    if !preserve_base && calendar.base_calendar_id.is_some() {
        // A resolved base expands each weekday. Keep a uniform resolved week
        // compatible with projects that accept one common set of shifts.
        if let Some(shifts) = copy.weekday_intervals.values().next()
            && copy.weekday_intervals.values().all(|day| day == shifts)
        {
            copy.work_intervals = shifts.clone();
            copy.weekday_intervals.clear();
        }
    }
    if copy.exceptions.iter().any(|value| DatedCalendarOverride::read(value).is_err()) {
        return Err("The source calendar has unrecognized exceptions. No copy was made.".into());
    }
    copy.id = new_id.to_owned();
    copy.calendar_type = Some(destination_type);
    copy.personal = false;
    Ok(copy)
}

#[cfg(feature = "local-store")]
fn stage_workspace(
    store: &sam_storage::Workspace, id: &str, request: &Request,
) -> Result<(Session, Option<ProjectRevision>), String> {
    let current = load_revision(store, id)?;
    let source = request.copy_source().filter(|pin| pin.project_id != id)
.map(|pin| load_revision(store, &pin.project_id).map_err(|e| format!("The source project {} cannot be read from this workspace: {e}", pin.project_id))).transpose()?;
    let session = stage_with_source(current, request, source.as_ref())?;
    Ok((session, source))
}

#[cfg(feature = "local-store")]
fn load_revision(store: &sam_storage::Workspace, id: &str) -> Result<ProjectRevision, String> {
    let record = store.load(id)?;
    Ok(ProjectRevision { revision: record.revision, state: record.state })
}

#[cfg(feature = "local-store")]
pub fn preview_workspace(store: &sam_storage::Workspace, id: &str, request: &Request) -> Result<SchedulePreview, String> {
    let (session, _) = stage_workspace(store, id, request)?;
    let project = ProjectRevision { revision: session.revision(), state: session.state().clone() };
    let preview_sha256 = review_identity(project.revision, &project.state, request)?;
    Ok(SchedulePreview { project, preview_sha256 })
}

#[cfg(feature = "local-store")]
pub fn commit_workspace(
    path: &Path, id: &str, request: &Request, approval: &str,
) -> Result<ProjectRevision, String> {
    let (session, source) = stage_workspace(&sam_storage::Workspace::open_read_only(path)?, id, request)?;
    if approval != review_identity(session.revision(), session.state(), request)? {
        return Err("Calendar preview mismatch. Run Preview again before committing.".into());
    }
    let target = (session.revision(), session.state(), session.dirty());
    let source = source.as_ref().map(|p| (p.revision, &p.state, false));
    let revision = sam_storage::Workspace::open(path)?
.save_project_group(std::iter::once(target).chain(source))?[0];
    Ok(ProjectRevision { revision, state: session.state().clone() })
}

pub fn review_identity(revision: i64, state: &sam_domain::workspace::ProjectState, request: &Request) -> Result<String, String> {
    if request.copy_source().is_none() {
        return crate::lan::preview_identity([(revision, state)]);
    }
    serde_json::to_vec(&("sam-project-calendar-copy-v1", revision, request, state))
.map(|bytes| sam_domain::sha256(&bytes)).map_err(|error| error.to_string())
}

fn required_calendar_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

/// Company catalogue calendars are checked with the common calendar rules (E3).
pub fn validate_catalog_definition(calendar: &Calendar) -> Result<(), String> {
    crate::validation::validate_calendar_edit(calendar)
}

/// Reviewed company-calendar projection: the company preview and commit push one
/// calendar definition into a project. It carries the calendar-definition authority.
pub fn apply_company_projection(session: &mut Session, calendar: Calendar) -> Result<(), String> {
    session.execute_reviewed(Command::CalendarUpdate { calendar })
}

pub fn stage(current: ProjectRevision, request: &Request) -> Result<Session, String> {
    stage_with_source(current, request, None)
}

pub fn stage_with_source(
    current: ProjectRevision, request: &Request, source: Option<&ProjectRevision>,
) -> Result<Session, String> {
    if current.revision != request.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if request.changes.is_empty() {
        return Err("Enter at least one calendar change.".into());
    }
    if request.schedule && !current.state.document.interproject_relationships.is_empty() {
        return Err("Save linked-project calendar inputs without calculation, then use standard Schedule Preview/Commit to capture current peer revisions and permissions.".into());
    }
    let copied = if let [Change::CopyProjectCalendar { source: pin, new_id, destination_type }] = request.changes.as_slice() {
        let same_project = pin.project_id == current.state.document.input.project.id;
        let original = if same_project { &current } else { source.ok_or("Open the saved source project before reviewing the copy.")? };
        Some(copy_definition(original, pin, new_id, *destination_type, same_project)?)
    } else if request.copy_source().is_some() {
        return Err("Review a project calendar copy on its own.".into());
    } else {
        None
    };
    let mut session = Session::from_persisted_state(current.state, current.revision)?;
    if session.dirty() {
        return Err("Save current project state before editing calendars.".into());
    }
    for change in &request.changes {
        let command = match change.clone() {
            Change::AddCalendar { calendar } => Command::AddCalendar { calendar },
            Change::CalendarUpdate { calendar } => Command::CalendarUpdate { calendar },
            Change::WeeklyCalendar { working_weekdays, work_intervals, hours_per_day, hours_per_week, hours_per_month, hours_per_year } =>
                Command::WeeklyCalendar { working_weekdays, work_intervals, hours_per_day, hours_per_week, hours_per_month, hours_per_year },
            Change::DeleteCalendar { id } => Command::DeleteCalendar { id },
            Change::AssignActivityCalendar { activity_id, calendar_id } =>
                Command::AssignActivityCalendar { activity_id, calendar_id },
            Change::AssignResourceCalendar { resource_id, calendar_id } =>
                Command::AssignResourceCalendar { resource_id, calendar_id },
            Change::CopyCalendar { source_id, new_id } => {
                let mut calendar = session.document().input.calendar_by_id(&source_id)
.ok_or("Unknown source calendar")?.clone();
                calendar.id = new_id;
                // Match the existing desktop copy policy; opaque data stays in its source.
                calendar.exceptions.retain(|v| DatedCalendarOverride::read(v).is_ok());
                Command::AddCalendar { calendar }
            }
            Change::CopyProjectCalendar { .. } => Command::AddCalendar {
                calendar: copied.clone().ok_or("Missing reviewed calendar copy")?,
            },
            Change::CalendarConversions { calendar_id, hours_per_day, hours_per_week,
                hours_per_month, hours_per_year } => {
                let mut calendar = session.document().input.calendar_by_id(&calendar_id)
.ok_or("Unknown calendar")?.clone();
                calendar.hours_per_day = hours_per_day;
                calendar.hours_per_week = hours_per_week;
                calendar.hours_per_month = hours_per_month;
                calendar.hours_per_year = hours_per_year;
                Command::CalendarUpdate { calendar }
            }
            Change::AssignedCalendarConversions { enabled } => {
                let mut settings = session.document().settings.clone();
                settings.admin_use_assigned_calendar_conversions = enabled;
                Command::Settings { settings }
            }
        };
        if matches!(&command, Command::AssignResourceCalendar { .. }) {
            // This route reviews the full calendar/binding result. LOCAL scope
            // permits binding only; it never bypasses the earlier RD/type gates.
            session.execute_local_resource_review(command)?;
        } else {
            session.execute_reviewed(command)?;
        }
    }
    // Schedule automatically: conversions-only edits move no dates; every other change can.
    let affects = request.changes.iter().any(|c| !matches!(c, Change::CalendarConversions { .. } | Change::AssignedCalendarConversions { .. }));
    if request.schedule || crate::activity_network::automatic_due(&session, affects) { session.schedule()?; }
    Ok(session)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogRequest {
    pub calendar_id: String,
    pub expected_catalog_revision: i64,
    /// Null deletes a definition; bindings must be explicitly empty.
    #[serde(deserialize_with = "required_calendar")]
    pub calendar: Option<Calendar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<CatalogCopy>,
    pub bindings: BTreeMap<String, String>,
    pub expected_revisions: BTreeMap<String, i64>,
    #[serde(default)]
    pub schedule: bool,
}

fn required_calendar<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Calendar>, D::Error> {
    Option::<Calendar>::deserialize(d)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogCopy {
    pub source: CopySource,
    pub destination_type: CalendarType,
}

pub struct CatalogStage {
    pub calendar: Option<Calendar>,
    pub sessions: Vec<Session>,
    pub preview: serde_json::Value,
    pub preview_sha256: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quantity { Duration, Lag, Units }

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversionRequest {
    pub expected_revision: i64,
    /// Explicit context: callers select the assigned or administrative calendar.
    pub calendar_id: String,
    pub quantity: Quantity,
    pub value: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Conversion {
    pub calendar_id: String,
    pub minutes: i64,
    pub hours: String,
    pub display: BTreeMap<String, String>,
}

pub fn convert(current: &ProjectRevision, request: &ConversionRequest) -> Result<Conversion, String> {
    if current.revision != request.expected_revision { return Err("Calendar conversion revision conflict".into()); }
    let calendar = current.state.document.input.calendar_by_id(&request.calendar_id).ok_or("Unknown conversion calendar")?;
    let text = request.value.trim();
    let (negative, text) = text.strip_prefix('-').map_or((false,text),|v|(true,v));
    if negative && !matches!(request.quantity, Quantity::Lag) { return Err("Duration and units must be non-negative".into()); }
    let minutes = crate::parse_check_duration(text, calendar)? * if negative { -1 } else { 1 };
    let mut display = BTreeMap::new();
    for (unit,factor) in [("min",1i64),("h",60),("d",i64::from(calendar.hours_per_day.minutes())),
        ("w",i64::from(calendar.hours_per_week.minutes())),("mo",i64::from(calendar.hours_per_month.minutes())),
        ("y",i64::from(calendar.hours_per_year.minutes()))] {
        if factor <= 0 { return Err("Conversion factors must be positive".into()); }
        let number = format!("{:.16}",minutes as f64 / factor as f64);
        display.insert(unit.into(),number.trim_end_matches('0').trim_end_matches('.').to_string());
    }
    Ok(Conversion { calendar_id: request.calendar_id.clone(), minutes, hours: sam_domain::work_time::format_minutes(minutes), display })
}

/// A local global definition projects through the same Add/CalendarUpdate
/// commands as the shared company registry. Released bindings retain snapshots;
/// they acquire no hidden inheritance or automatic calculation.
#[cfg(feature = "local-store")]
pub fn stage_catalog(store: &sam_storage::Workspace, request: &CatalogRequest) -> Result<CatalogStage, String> {
    let old = store.global_calendar(&request.calendar_id)?;
    if request.expected_catalog_revision < 0 || old.as_ref().map_or(0, |c| c.revision) != request.expected_catalog_revision {
        return Err("Global calendar revision conflict".into());
    }
    if request.calendar_id.trim().is_empty() { return Err("Enter a global calendar ID".into()); }
    let calendar = if let Some(copy) = &request.copy {
        if request.calendar.is_some() || old.is_some() || !request.bindings.is_empty() || request.schedule
            || copy.destination_type == CalendarType::Project
        {
            return Err("Copy into a new, unbound Global or Resource catalog calendar.".into());
        }
        let source = load_revision(store, &copy.source.project_id)?;
        Some(copy_definition(&source, &copy.source, &request.calendar_id, copy.destination_type, false)?)
    } else {
        request.calendar.clone()
    };
    if calendar.as_ref().is_some_and(|calendar| calendar.calendar_type == Some(CalendarType::Resource))
        && !request.bindings.is_empty()
    {
        return Err("A catalog Resource calendar cannot use Global project bindings.".into());
    }
    let opaque = |calendar: &Calendar| calendar.exceptions.iter()
.filter(|v|DatedCalendarOverride::read(v).is_err()).cloned().collect::<Vec<_>>();
    if let Some(calendar) = &calendar {
        if calendar.id != request.calendar_id { return Err("Global calendar identity cannot change".into()); }
        if let Some(before) = old.as_ref().and_then(|c|c.calendar.as_ref()) {
            if opaque(before) != opaque(calendar) { return Err("Unrecognized global calendar exceptions must remain unchanged".into()); }
        } else if request.bindings.is_empty() && !opaque(calendar).is_empty() {
            return Err("Adopt unrecognized calendar records only from reviewed existing project projections".into());
        }
        let mut known = calendar.clone();
        known.exceptions.retain(|v| DatedCalendarOverride::read(v).is_ok());
        crate::validation::validate_calendar_edit(&known)?;
    } else if !request.bindings.is_empty() || old.as_ref().and_then(|c| c.calendar.as_ref()).is_none() {
        return Err("Delete an existing global calendar only after explicitly releasing its bindings".into());
    } else if old.as_ref().and_then(|c|c.calendar.as_ref()).is_some_and(|c|!opaque(c).is_empty()) {
        return Err("Unrecognized global calendar exceptions cannot be deleted".into());
    }
    let mut required: BTreeSet<_> = request.bindings.keys().cloned().collect();
    if let Some(old) = &old { required.extend(old.bindings.keys().cloned()); }
    if required != request.expected_revisions.keys().cloned().collect() {
        return Err("Review every existing and proposed global-calendar target exactly once".into());
    }
    let mut sessions = Vec::new();
    let mut projects = Vec::new();
    for id in required {
        let record = store.load(&id)?;
        let expected = request.expected_revisions[&id];
        if record.revision != expected { return Err(format!("Project {id}: revision conflict")); }
        if request.schedule && !record.state.document.interproject_relationships.is_empty() {
            return Err(format!("Project {id}: use standard Schedule Preview/Commit for linked-project calculation"));
        }
        let mut session = Session::from_persisted_state(record.state, expected)?;
        if session.dirty() { return Err(format!("Project {id}: save current state before editing global calendars")); }
        if let Some(local_id) = request.bindings.get(&id) {
            let mut calendar = calendar.as_ref().ok_or("Deleted calendar retains bindings")?.clone();
            calendar.id = local_id.clone();
            let command = if session.document().input.calendar_by_id(local_id).is_some() {
                Command::CalendarUpdate { calendar }
            } else { Command::AddCalendar { calendar } };
            session.execute_reviewed(command)?;
            if request.schedule || crate::activity_network::automatic_due(&session, true) { session.schedule()?; }
        }
        projects.push(ProjectRevision { revision: expected, state: session.state().clone() });
        sessions.push(session);
    }
    let mut preview = serde_json::json!({"calendar_id":request.calendar_id,
        "expected_catalog_revision":request.expected_catalog_revision,"calendar":calendar,
        "bindings":request.bindings,"projects":projects,"workspace_schema_after_commit":2,
        "compatibility":"Older clients will refuse this workspace; keep a backup for the prior build."});
    if let Some(copy) = &request.copy {
        preview["copy"] = serde_json::to_value(copy).map_err(|error| error.to_string())?;
    }
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&("sam-global-calendar-review-v1",&preview)).map_err(|e|e.to_string())?);
    Ok(CatalogStage { calendar, sessions, preview, preview_sha256 })
}

#[cfg(feature = "local-store")]
pub fn commit_catalog(
    path: &Path, request: &CatalogRequest, approval: &str,
) -> Result<serde_json::Value, String> {
    let staged = stage_catalog(&sam_storage::Workspace::open_read_only(path)?, request)?;
    if approval != staged.preview_sha256 {
        return Err("Catalog calendar preview mismatch. Review the copy or its targets again.".into());
    }
    let source = request.copy.as_ref().map(|copy| (copy.source.project_id.as_str(), copy.source.expected_revision));
    let (revision, projects) = sam_storage::Workspace::open(path)?.save_global_calendar_pinned(
        &request.calendar_id, request.expected_catalog_revision, staged.calendar.as_ref(), &request.bindings,
        staged.sessions.iter().map(|s| (s.revision(), s.state(), s.dirty())), source,
)?;
    Ok(serde_json::json!({"catalog_revision":revision,"project_revisions":projects,"approved":staged.preview}))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageKind {
    ProjectDefault,
    Activity,
    Resource,
    BaseCalendar,
}

impl UsageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ProjectDefault => "Project default",
            Self::Activity => "Activity",
            Self::Resource => "Resource",
            Self::BaseCalendar => "Base calendar",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Usage {
    pub project_id: String,
    pub kind: UsageKind,
    pub id: String,
}

pub fn used_by(doc: &ProjectDocument, calendar_id: &str) -> Vec<Usage> {
    let input = &doc.input;
    let row = |kind, id: &str| Usage { project_id: input.project.id.clone(), kind, id: id.into() };
    let default = (sam_domain::project_record::default_activity_calendar(doc) == calendar_id).then(|| row(UsageKind::ProjectDefault, &input.project.id));
    let activities = input.activities.iter().filter(|a| a.calendar == calendar_id).map(|a| row(UsageKind::Activity, &a.id));
    let resources = doc.resource_directory.iter().filter(|r| r.calendar_id.as_deref() == Some(calendar_id)).map(|r| row(UsageKind::Resource, &r.id));
    let bases = input.calendars().filter(|c| c.base_calendar_id.as_deref() == Some(calendar_id)).map(|c| row(UsageKind::BaseCalendar, &c.id));
    default.into_iter().chain(activities).chain(resources).chain(bases)
.collect::<BTreeSet<_>>().into_iter().collect()
}

#[cfg(feature = "local-store")]
pub fn catalog_used_by(store: &sam_storage::Workspace, id: &str) -> Result<Vec<Usage>, String> {
    let bindings = store.global_calendar(id)?.filter(|entry| entry.calendar.is_some()).ok_or("Unknown catalog calendar")?.bindings;
    let mut usage = Vec::new();
    for (project_id, calendar_id) in bindings {
        let doc = store.load(&project_id)?.state.document;
        usage.extend(used_by(&doc, &calendar_id));
    }
    Ok(usage)
}
