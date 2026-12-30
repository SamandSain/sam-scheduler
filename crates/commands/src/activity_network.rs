//! Strict, atomic activity-network editing shared by SQLite and Axum.
use crate::{Command, Session, lan::ProjectRevision};
use sam_domain::schedule::{Hours, SignedHours};
use serde::{Deserialize, Serialize};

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
    UpsertActivityPrecise { previous_id: Option<String>, id: String, name: String, wbs: String,
        duration_hours: Hours, activity_type: Option<String> },
    DeleteActivity { id: String },
    DissolveActivity { id: String, retain_lag: bool },
    EditActivityDetails { edit: sam_domain::activity_details::Edit },
    SaveNote { note: sam_domain::activity_notebook::ActivityNote, replace: bool },
    RemoveNote { activity_id: String, topic_id: String },
    SaveStep { step: sam_domain::activity_steps::ActivityStep, replace: bool },
    RemoveStep { activity_id: String, id: String },
    MoveStep { activity_id: String, id: String, up: bool },
    PasteActivities { ids: Vec<String>, cut: bool, wbs: String, rows: Vec<crate::RenumberRow>, options: crate::CopyOptions },
    RenumberActivities { rows: Vec<crate::RenumberRow> },

    AddRelationship { predecessor: String, successor: String, #[serde(default = "crate::default_relationship_type")] relationship_type: String, lag_hours: SignedHours },
    SetRelationship { predecessor: String, successor: String, relationship_type: String, lag_hours: SignedHours },
    Unlink { predecessor: String, successor: String },
    UnlinkActivities { activities: Vec<sam_domain::ActivityKey> },
    /// Rows pasted from a table: new activities with what comes before them. Servers from 0.5 take it.
    AddActivities { wbs: String, rows: Vec<crate::editing_batches::NewActivity> },
    /// The summary Indent makes, in one change with the activities that go under it (outline.rs). Servers from 0.5.5 take it; a
    /// WBS element on its own goes to the WBS route.
    AddWbs { id: String, name: String, parent: String },
    AssignActivityCalendar { activity_id: String, calendar_id: String },
    /// Activity Type and Duration Type from the activity's window, with its other fields. Servers from 0.5.5 take it here; on its
    /// own it goes to the resource route.
    SetActivityWorkType { activity_id: String, activity_type: String, duration_type: String },
    AddResourceAssignment { activity_id: String, resource_id: String, planned_units_hours: String, remaining_units_hours: String },
    StartOn { id: String, date: Option<String> },
    FinishOn { id: String, date: Option<String> },
    StartOnOrAfter { id: String, date: Option<String> },
    StartOnOrBefore { id: String, date: Option<String> },
    FinishOnOrAfter { id: String, date: Option<String> },
    FinishOnOrBefore { id: String, date: Option<String> },
    MandatoryStart { id: String, date: Option<String> },
    MandatoryFinish { id: String, date: Option<String> },
    AsLateAsPossible { id: String, enabled: bool },
    SetActivityConstraints { id: String, #[serde(default)] primary: Option<crate::ConstraintInput>, #[serde(default)] secondary: Option<crate::ConstraintInput> },
    ActivityProgress { id: String, status: String, actual_start: Option<String>, actual_finish: Option<String>, remaining_duration_hours: Hours },
    ActivityProgressDetails { id: String, #[serde(default)] suspend_date: Option<String>, #[serde(default)] resume_date: Option<String>, #[serde(default)] expected_finish: Option<String>, #[serde(default)] actual_duration_hours: Option<Hours> },
    RepairActivityProgress { id: String, status: String, actual_start: Option<String>, actual_finish: Option<String>, remaining_duration_hours: Hours },
    /// Percent Complete Type and Physical % Complete of one activity (B34).
    /// Auto Compute Actuals of one activity (B09 follow-up).
    SetActivityAutoComputeActuals { id: String, enabled: bool },
    /// Activity Leveling Priority of one activity.
    SetActivityLevelingPriority { id: String, priority: sam_domain::schedule::LevelingPriority },
    SetActivityPercentComplete { id: String, percent_complete_type: String, #[serde(default)] physical_percent_complete: Option<String> },
    /// Schedule Options saved on their own: no calculation, the last results are kept.
    SaveScheduleOptions { settings: sam_domain::schedule::ScheduleSettings },
    /// Move a native project to the rules: the options that change and every recalculated value.
    #[serde(rename = "convert_to_source_rules")]
    ConvertToCompatRules,
    /// Tools > Apply Actuals: planned work up to a new Data Date becomes progress, then Schedule.
    ApplyActuals { data_date: String },
    /// The project record's name, planned start and data date (the progress sheet moves the data date before its actuals).
    ProjectDetails { name: String, planned_start: String, data_date: String },
    /// Tools > Update Progress: Apply Actuals limited to the selected activities (all when absent).
    UpdateProgress { data_date: String, #[serde(default)] activity_ids: Option<Vec<String>> },
    /// Edit > Replace, Edit > Spell Check and Global Names: new activity names, each checked against the name it replaces.
    GlobalNames { changes: Vec<crate::GlobalNameChange> },
}

impl Change {
    /// This change, made on `old`, as it belongs on `new`, a later version somebody else saved. The kinds that carry a whole row
    /// keep what this person changed and take the rest from `new`, so a new duration does not bring an old name back. The other
    /// kinds name one thing each and are the same on any version.
    pub fn onto(self, old: &sam_domain::workspace::ProjectDocument, new: &sam_domain::workspace::ProjectDocument) -> Self {
        fn keep<T: PartialEq + Clone>(mine: T, old: &T, new: &T) -> T { if mine == *old { new.clone() } else { mine } }
        match self {
            Self::UpsertActivityPrecise { previous_id: Some(before), id, name, wbs, duration_hours, activity_type } => {
                let row = |doc: &sam_domain::workspace::ProjectDocument| {
                    let activity = doc.input.activities.iter().find(|a| a.id == before)?;
                    Some((doc.activity_names.get(&before).cloned().unwrap_or_default(), activity.wbs.clone(), activity.duration_hours, activity.activity_type.clone()))
                };
                let (Some(old), Some(new)) = (row(old), row(new)) else {
                    return Self::UpsertActivityPrecise { previous_id: Some(before), id, name, wbs, duration_hours, activity_type };
                };
                Self::UpsertActivityPrecise {
                    name: keep(name, &old.0, &new.0), wbs: keep(wbs, &old.1, &new.1), duration_hours: keep(duration_hours, &old.2, &new.2),
                    activity_type: activity_type.map(|kind| keep(kind, &old.3, &new.3)), previous_id: Some(before), id,
                }
            }
            Self::ProjectDetails { name, planned_start, data_date } => Self::ProjectDetails {
                name: keep(name, &old.name, &new.name),
                planned_start: keep(planned_start, &old.input.project.planned_start, &new.input.project.planned_start),
                data_date: keep(data_date, &old.input.project.data_date, &new.input.project.data_date),
            },
            other => other,
        }
    }
}

impl From<Change> for Command {
    fn from(change: Change) -> Self {
        match change {
            Change::UpsertActivityPrecise { previous_id, id, name, wbs, duration_hours, activity_type } =>
                Self::UpsertActivityPrecise { previous_id, id, name, wbs, duration_hours, activity_type },
            Change::DeleteActivity { id } => Self::DeleteActivity { id },
            Change::DissolveActivity { id, retain_lag } => Self::DissolveActivity { id, retain_lag },
            Change::EditActivityDetails { edit } => Self::EditActivityDetails { edit },
            Change::SaveNote { note, replace } => Self::SaveNote { note, replace },
            Change::RemoveNote { activity_id, topic_id } => Self::RemoveNote { activity_id, topic_id },
            Change::SaveStep { step, replace } => Self::SaveStep { step, replace },
            Change::RemoveStep { activity_id, id } => Self::RemoveStep { activity_id, id },
            Change::MoveStep { activity_id, id, up } => Self::MoveStep { activity_id, id, up },
            Change::PasteActivities { ids, cut, wbs, rows, options } => Self::PasteActivities { ids, cut, wbs, rows, options },
            Change::RenumberActivities { rows } => Self::RenumberActivities { rows },

            Change::AddRelationship { predecessor, successor, relationship_type, lag_hours } =>
                Self::AddRelationshipPrecise { predecessor, successor, relationship_type, lag_hours },
            Change::SetRelationship { predecessor, successor, relationship_type, lag_hours } =>
                Self::SetRelationshipPrecise { predecessor, successor, relationship_type, lag_hours },
            Change::Unlink { predecessor, successor } => Self::Unlink { predecessor, successor },
            Change::UnlinkActivities { activities } => Self::UnlinkActivities { activities },
            Change::AddActivities { wbs, rows } => Self::AddActivities { wbs, rows },
            Change::AddWbs { id, name, parent } => Self::AddWbs { id, name, parent },
            Change::AssignActivityCalendar { activity_id, calendar_id } => Self::AssignActivityCalendar { activity_id, calendar_id },
            Change::SetActivityWorkType { activity_id, activity_type, duration_type } => Self::SetActivityWorkType { activity_id, activity_type, duration_type },
            Change::AddResourceAssignment { activity_id, resource_id, planned_units_hours, remaining_units_hours } =>
                Self::AddResourceAssignment { activity_id, resource_id, planned_units_hours, remaining_units_hours },
            Change::StartOn { id, date } => Self::StartOn { id, date },
            Change::FinishOn { id, date } => Self::FinishOn { id, date },
            Change::StartOnOrAfter { id, date } => Self::StartOnOrAfter { id, date },
            Change::StartOnOrBefore { id, date } => Self::StartOnOrBefore { id, date },
            Change::FinishOnOrAfter { id, date } => Self::FinishOnOrAfter { id, date },
            Change::FinishOnOrBefore { id, date } => Self::FinishOnOrBefore { id, date },
            Change::MandatoryStart { id, date } => Self::MandatoryStart { id, date },
            Change::MandatoryFinish { id, date } => Self::MandatoryFinish { id, date },
            Change::AsLateAsPossible { id, enabled } => Self::AsLateAsPossible { id, enabled },
            Change::SetActivityConstraints { id, primary, secondary } => Self::SetActivityConstraints { id, primary, secondary },
            Change::ActivityProgress { id, status, actual_start, actual_finish, remaining_duration_hours } =>
                Self::ActivityProgress { id, status, actual_start, actual_finish, remaining_duration_hours },
            Change::ActivityProgressDetails { id, suspend_date, resume_date, expected_finish, actual_duration_hours } =>
                Self::ActivityProgressDetails { id, suspend_date, resume_date, expected_finish, actual_duration_hours },
            Change::RepairActivityProgress { id, status, actual_start, actual_finish, remaining_duration_hours } =>
                Self::RepairActivityProgress { id, status, actual_start, actual_finish, remaining_duration_hours },
            Change::SetActivityAutoComputeActuals { id, enabled } => Self::SetActivityAutoComputeActuals { id, enabled },
            Change::SetActivityLevelingPriority { id, priority } => Self::SetActivityLevelingPriority { id, priority },
            Change::SetActivityPercentComplete { id, percent_complete_type, physical_percent_complete } =>
                Self::SetActivityPercentComplete { id, percent_complete_type, physical_percent_complete },
            Change::SaveScheduleOptions { settings } => Self::SaveScheduleOptions { settings },
            Change::ConvertToCompatRules => Self::ConvertToCompatRules,
            Change::ProjectDetails { name, planned_start, data_date } => Self::ProjectDetails { name, planned_start, data_date },
            Change::ApplyActuals { data_date } => Self::ApplyActuals { data_date },
            Change::UpdateProgress { data_date, activity_ids } => Self::UpdateProgress { data_date, activity_ids },
            Change::GlobalNames { changes } => Self::GlobalNames { changes },
        }
    }
}

pub fn stage(current: ProjectRevision, request: &Request) -> Result<Session, String> {
    if current.revision != request.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if request.changes.is_empty() { return Err("Enter at least one activity-network change.".into()); }
    let mut session = Session::from_persisted_state(current.state, current.revision)?;
    if matches!(request.changes.as_slice(), [Change::ConvertToCompatRules]) && !request.schedule {
        session.convert_to_compat_rules()?;
        return Ok(session);
    }
    if session.dirty() { return Err("Save current project state before editing the activity network.".into()); }
    // Closed/linked inputs require peer capture. This endpoint must not schedule
    // against an incomplete project snapshot or bypass the group save contract.
    let unlink_only = matches!(request.changes.as_slice(), [Change::UnlinkActivities { .. }]);
    let options_only = matches!(request.changes.as_slice(), [Change::SaveScheduleOptions { .. }]);
    if !unlink_only && request.changes.iter().any(|change| matches!(change, Change::UnlinkActivities { .. })) {
        return Err("Unlink Activities is reviewed as its own change.".into());
    }
    if !session.document().interproject_relationships.is_empty() && (!(unlink_only || options_only) || request.schedule) {
        return Err("Activity-network editing of linked projects requires a reviewed group workflow.".into());
    }
    // Saved options stand alone: they never travel with other edits or with a calculation.
    if request.changes.iter().any(|change| matches!(change, Change::SaveScheduleOptions { .. }))
        && (request.changes.len() != 1 || request.schedule) {
        return Err("Schedule Options are saved on their own, without other changes and without scheduling. Use Schedule to calculate with them. Nothing was saved.".into());
    }
    if request.changes.iter().any(|change| matches!(change, Change::ConvertToCompatRules)) {
        return Err("Moving a project to the source rules is its own review, without other changes or a separate Schedule. Nothing was saved.".into());
    }
    if let Some(Change::ApplyActuals { data_date }) = request.changes.iter().find(|c| matches!(c, Change::ApplyActuals { .. })) {
        if request.changes.len() != 1 || request.schedule {
            return Err("Apply Actuals is its own change, without other changes and without a separate Schedule: it schedules itself. Nothing was saved.".into());
        }
        session.apply_actuals(data_date)?;
        return Ok(session);
    }
    if let Some(Change::UpdateProgress { data_date, activity_ids }) = request.changes.iter().find(|c| matches!(c, Change::UpdateProgress { .. })) {
        if request.changes.len() != 1 || request.schedule {
            return Err("Update Progress is its own change, without other changes and without a separate Schedule: it schedules itself. Nothing was saved.".into());
        }
        session.update_progress(data_date, activity_ids.as_deref())?;
        return Ok(session);
    }
    if let Some(Change::GlobalNames { changes }) = request.changes.iter().find(|c| matches!(c, Change::GlobalNames { .. })) {
        if request.changes.len() != 1 || request.schedule {
            return Err("New activity names are their own change, without other changes and without a Schedule. Nothing was saved.".into());
        }
        // The same checked Preview and apply as a local project: each old name must still be the stored one.
        let preview = session.preview_global_names(changes.clone())?;
        session.apply_global_names_preview(preview)?;
        return Ok(session);
    }
    for change in &request.changes { session.execute_resource_review(change.clone().into(), false)?; }
    if unlink_only && !session.dirty() {
        return Ok(session);
    }
    // Schedule automatically (AUTO-1): while the option is selected, an edit that can move dates
    // is followed by a Schedule in the same staged Preview. Nothing is committed here.
    let automatic = automatic_due(&session, request.changes.iter().any(affects_dates));
    if automatic && !session.document().interproject_relationships.is_empty() {
        return Err("Automatic scheduling of linked projects requires a reviewed group workflow.".into());
    }
    if request.schedule || automatic { session.schedule()?; }
    Ok(session)
}

/// Schedule automatically: true when the option is selected and the edits can move dates.
/// Shared by the activity, resource, calendar, WBS and global-change routes (AUTO-2).
pub fn automatic_due(session: &Session, affects: bool) -> bool {
    affects && session.document().settings.automatic_scheduling
}

/// Whether a change can move dates: decided once by `change_affects_dates` (the same list the desktop route uses).
pub fn affects_dates(change: &Change) -> bool {
    change_affects_dates(change)
}

/// Whether an edit can move dates (duration, relationship, constraint, calendar, assignment, progress, activity
/// existence): the edits after which "Schedule automatically when a change affects dates" runs a Schedule. Notes,
/// steps, details, codes, fields, finance, reports and the like change no date input.
pub fn command_affects_dates(command: &Command) -> bool {
    matches!(
        command,
        Command::PasteActivities { .. } | Command::AddActivities { .. } | Command::UpsertActivity { .. } | Command::UpsertActivityPrecise { .. }
            | Command::UpsertTypedActivity { .. } | Command::DeleteActivity { .. } | Command::DissolveActivity { .. }
            | Command::ActivityProgress { .. } | Command::SetActivityPercentComplete { .. }
            | Command::AssignedActivityProgress { .. } | Command::ActivityProgressDetails { .. }
            | Command::RepairActivityProgress { .. } | Command::SetActivityWorkType { .. }
            | Command::AsLateAsPossible { .. } | Command::FinishOnOrBefore { .. } | Command::StartOnOrBefore { .. }
            | Command::FinishOn { .. } | Command::StartOn { .. } | Command::MandatoryFinish { .. }
            | Command::MandatoryStart { .. } | Command::FinishOnOrAfter { .. } | Command::StartOnOrAfter { .. }
            | Command::SetActivityConstraints { .. }
            | Command::Link { .. } | Command::AddRelationship { .. } | Command::AddRelationships { .. }
            | Command::SetRelationship { .. } | Command::AddRelationshipPrecise { .. }
            | Command::SetRelationshipPrecise { .. } | Command::SetRelationshipLag { .. } | Command::Unlink { .. }
            | Command::UnlinkActivities { .. }
            | Command::WeeklyCalendar { .. } | Command::CalendarUpdate { .. } | Command::DeleteCalendar { .. }
            | Command::AssignActivityCalendar { .. } | Command::ReplaceCalendar { .. } | Command::AssignResourceCalendar { .. }
            | Command::AddResourceAssignment { .. } | Command::EditResourceAssignment { .. }
            | Command::RemoveResourceAssignment { .. } | Command::EditAssignmentWithPreferences { .. }
            | Command::SetAssignmentDriving { .. } | Command::SetResourceShift { .. } | Command::SetProjectMustFinishBy { .. }
            | Command::MergeResource { .. } | Command::DeleteResource { .. }
            | Command::SetResourceCapacity { .. } | Command::SetDatedResourceCapacities { .. } | Command::EditResource { .. }
            | Command::EditResourceDetails { .. } | Command::AssignRole { .. }
)
}

/// The one place a route asks whether a change can move dates, for a change of any route's own Change enum (activity,
/// resource, calendar, WBS...): it is read as the command of the same name and answered by `command_affects_dates`.
/// A change that is not a command is treated as date-moving, so a missed kind schedules once too often, never too
/// seldom.
pub fn change_affects_dates<C: serde::Serialize>(change: &C) -> bool {
    serde_json::to_value(change)
.ok()
.and_then(|v| serde_json::from_value::<Command>(v).ok())
.is_none_or(|command| command_affects_dates(&command))
}
