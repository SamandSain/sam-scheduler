//! Typed reviewed-family authority at the common Session publication point.
//!
//! A reviewed family owns a complete projection of the project document (whole
//! collections or values, never a field allow-list). A generic route may not change
//! an owned projection unless the change was staged by that family's reviewed route
//! carrying that family's authority. Resource and cost families keep their own
//! earlier authority in `resource_local_review`; this registry adds the other
//! reviewed families and classifies every document root.
use crate::Command;
use sam_domain::workspace::ProjectDocument;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    NetworkRelationships,
    ActivityName,
    Wbs,
    CalendarDefinitions,
    FinanceFunding,
    ActivityCodeDefinitions,
    ActivityUdfDefinitions,
    Notes,
    Steps,
    GlobalChangeRules,
    ActivityDetails,
    ProjectIssues,
    ActivityProgress,
    ScheduleOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Generic routes refuse a change to the owned projection.
    Enforced,
    /// Declared and probed, but still open. The reason names what must happen first.
    Deferred(&'static str),
}

impl Family {
    pub const ALL: [Family; 14] = [
        Family::NetworkRelationships, Family::ActivityName, Family::Wbs, Family::CalendarDefinitions,
        Family::FinanceFunding, Family::ActivityCodeDefinitions, Family::ActivityUdfDefinitions,
        Family::Notes, Family::Steps, Family::GlobalChangeRules, Family::ActivityDetails, Family::ProjectIssues,
        Family::ActivityProgress, Family::ScheduleOptions,
    ];
    fn bit(self) -> u32 {
        1 << Self::ALL.iter().position(|f| *f == self).unwrap()
    }
    pub fn label(self) -> &'static str {
        match self {
            Family::NetworkRelationships => "network-relationships",
            Family::ActivityName => "activity-name",
            Family::Wbs => "wbs",
            Family::CalendarDefinitions => "calendar-definitions",
            Family::FinanceFunding => "finance",
            Family::ActivityCodeDefinitions => "activity-codes",
            Family::ActivityUdfDefinitions => "activity-udfs",
            Family::Notes => "notes",
            Family::Steps => "steps",
            Family::GlobalChangeRules => "global-change-rules",
            Family::ActivityDetails => "activity-details",
            Family::ProjectIssues => "issues",
            Family::ActivityProgress => "activity-progress",
            Family::ScheduleOptions => "schedule-options",
        }
    }
    /// Exhaustive: a new family must choose Enforced or name why it is still open.
    pub fn status(self) -> Status {
        match self {
            Family::Wbs | Family::CalendarDefinitions | Family::FinanceFunding | Family::GlobalChangeRules
            | Family::ActivityCodeDefinitions | Family::ActivityUdfDefinitions => Status::Enforced,
            Family::NetworkRelationships | Family::ActivityName | Family::Notes | Family::Steps
            | Family::ActivityDetails | Family::ProjectIssues | Family::ActivityProgress | Family::ScheduleOptions => Status::Enforced,
        }
    }
    pub fn route(self) -> &'static str {
        match self {
            Family::Wbs => "preview-wbs / commit-wbs (a project name change is a Project Details change: preview-project-record / commit-project-record)",
            Family::CalendarDefinitions => "preview-calendars / commit-calendars",
            Family::FinanceFunding => "preview-finance / commit-finance (or preview-resources / commit-resources)",
            Family::GlobalChangeRules => "preview-global-change / commit-global-change",
            Family::NetworkRelationships | Family::ActivityName | Family::Notes | Family::Steps | Family::ActivityDetails => "preview-network / commit-network",
            Family::ActivityCodeDefinitions => "preview-activity-codes / commit-activity-codes",
            Family::ActivityUdfDefinitions => "preview-activity-udfs / commit-activity-udfs",
            Family::ProjectIssues => "preview-controls / commit-controls (or the explicit save-issue / remove-issue commands)",
            Family::ActivityProgress => "preview-network / commit-network (or preview-resources / commit-resources for an activity with assignments)",
            Family::ScheduleOptions => "preview-network / commit-network with a save_schedule_options change (Schedule Options without a calculation), or preview-schedule / commit-schedule with --options (Schedule with options)",
        }
    }
    /// The complete owned projection. Whole collections and values only.
    pub fn projection(self, doc: &ProjectDocument) -> Value {
        match self {
            Family::NetworkRelationships => json!([doc.input.relationships, doc.interproject_relationships]),
            Family::ActivityName => json!(doc.activity_names),
            Family::Wbs => json!([doc.input.wbs, doc.wbs_names, doc.wbs_categories, doc.wbs_details]),
            Family::CalendarDefinitions => json!([doc.input.calendar, doc.input.additional_calendars]),
            Family::FinanceFunding => json!(doc.finance),
            Family::ActivityCodeDefinitions => json!(doc.activity_code_directory),
            Family::ActivityUdfDefinitions => json!(doc.activity_udf_definitions),
            Family::Notes => json!(doc.activity_notes),
            Family::Steps => json!(doc.activity_steps),
            Family::GlobalChangeRules => json!(doc.global_changes),
            Family::ActivityDetails => json!(doc.activity_details),
            Family::ProjectIssues => json!(doc.project_issues),
            Family::ScheduleOptions => json!(doc.settings),
            // Only activities that carry progress: a plain not-started activity adds nothing, so
            // creating one is not a progress edit, while a reset, a delete or an ID change is.
            Family::ActivityProgress => json!(doc.input.activities.iter()
.filter(|a| a.status != "not_started" || a.actual_start.is_some() || a.actual_finish.is_some() || a.remaining_duration_hours.is_some())
.map(|a| json!([a.id, a.status, a.actual_start, a.actual_finish, a.remaining_duration_hours]))
.collect::<Vec<_>>()),
        }
    }
    pub fn review_required(self) -> String {
        format!("{} changes require their reviewed Preview and Commit: use {}. Nothing was written", self.label(), self.route())
    }
}

/// Token of the shared-layouts reviewed family. Its data is not a
/// root of the project document: layouts shared with other users live in the server's own layout
/// store, so the family has no `Family` variant, no projection and no document root. Only the
/// reviewed route (`shared_layouts::plan` through Preview and Commit) writes a layout shared with
/// a project; a user's own layout keeps the expected-revision save. The token is bound into every
/// Preview identity, so a Preview of another family never commits as a layout change.
pub const SHARED_LAYOUTS_FAMILY: &str = "shared-layouts";

/// The set of families whose authority a reviewed stage holds for one command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FamilySet(u32);
impl FamilySet {
    pub const NONE: FamilySet = FamilySet(0);
    pub fn of(families: &[Family]) -> Self {
        FamilySet(families.iter().fold(0, |m, f| m | f.bit()))
    }
    pub fn contains(self, f: Family) -> bool {
        self.0 & f.bit() != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    #[cfg(test)]
    fn contains_bit(self, bit: u32) -> bool {
        self.0 & bit != 0
    }
    pub fn union(self, other: FamilySet) -> FamilySet {
        FamilySet(self.0 | other.0)
    }
}

/// The families a command edits. Reviewed stages execute commands only through
/// wrappers that grant exactly this set; a generic route grants nothing.
pub fn families_of(command: &Command) -> FamilySet {
    match command {
        // A branch pasted with its activities copies their names, relationships and other activity-keyed records
        //.
        Command::PasteWbsBranch { activities: true, .. } => FamilySet::of(&[Family::Wbs]).union(ACTIVITY_KEYED),
        Command::AddWbs { .. } | Command::EditWbs { .. } | Command::DeleteWbs { .. } | Command::MoveWbs { .. } | Command::PasteWbsBranch { .. }
        | Command::MergeWbs { .. } | Command::DeleteWbsBranch { .. } | Command::SetWbsCategory { .. }
        | Command::SetWbsDetails { .. } => FamilySet::of(&[Family::Wbs]),
        // Global names rename WBS names and activity names in one reviewed Preview.
        Command::GlobalNames { .. } => FamilySet::of(&[Family::Wbs, Family::ActivityName]),
        // Project Details: a new project name also names the project's root WBS (SAM keeps the project as the WBS
        // root as expected), so the form carries the WBS family; a form that keeps the name changes no WBS and
        // stays a direct edit. Without it the desktop's Review step and the project-record route refused a rename.
        Command::EditProjectRecord { .. } => FamilySet::of(&[Family::Wbs]),
        // A rename carries every record that names the WBS element or the resource (renames.rs): budgets and
        // techniques, issues, work products and documents keep pointing at it.
        Command::RenameWbsCode { .. } => FamilySet::of(&[Family::Wbs, Family::FinanceFunding, Family::ProjectIssues, Family::ActivityDetails]),
        Command::RenameResource { .. } => FamilySet::of(&[Family::ProjectIssues, Family::ActivityDetails]),
        // A new Project ID names the project's root WBS when that is coded with the ID, and the Schedule Options'
        // default project (project_rename.rs).
        Command::RenameProject { .. } => FamilySet::of(&[Family::Wbs, Family::ScheduleOptions]),
        // The project name is the root WBS node's name, which Project Details writes with it: a rename is a WBS change
        // and is reviewed.
        Command::ProjectDetails { .. } => FamilySet::of(&[Family::Wbs]),
        Command::AddCalendar { .. } | Command::CalendarUpdate { .. } | Command::WeeklyCalendar { .. } | Command::DeleteCalendar { .. } => FamilySet::of(&[Family::CalendarDefinitions]),
        // Delete with replacement (UI-03): the calendar list and the funding records are reviewed families.
        Command::ReplaceCalendar { .. } => FamilySet::of(&[Family::CalendarDefinitions]),
        Command::EditFinance { .. } | Command::ReplaceFundingSource { .. } => FamilySet::of(&[Family::FinanceFunding]),
        Command::SaveGlobalChange { .. } | Command::RemoveGlobalChange { .. } | Command::ClearGlobalChangeHistory => FamilySet::of(&[Family::GlobalChangeRules]),
        // Applying or undoing a rule rewrites what the standard Global Change modifies: activity names and IDs (and the
        // relationships that name them), progress fields (durations, status, percent) and, on the resource route,
        // assignment costs and role links. The apply is itself the reviewed route (Preview, then Commit), so it holds
        // the authority of every family it can touch.
        Command::ApplyGlobalChange { .. } | Command::ApplyGlobalChangeSpecification { .. } | Command::UndoGlobalChange { .. } => FamilySet::of(&[Family::GlobalChangeRules, Family::ActivityName, Family::ActivityProgress, Family::NetworkRelationships]),
        Command::Link { .. } | Command::AddRelationship { .. } | Command::AddRelationships { .. } | Command::AddRelationshipPrecise { .. } | Command::SetRelationship { .. }
        | Command::SetRelationshipPrecise { .. } | Command::SetRelationshipLag { .. } | Command::Unlink { .. }
        | Command::UnlinkActivities { .. } => FamilySet::of(&[Family::NetworkRelationships]),
        Command::UpsertActivity { .. } | Command::UpsertTypedActivity { .. } | Command::UpsertActivityPrecise { .. } => FamilySet::of(&[Family::ActivityName]),
        Command::AddActivities { .. } => FamilySet::of(&[Family::ActivityName, Family::NetworkRelationships, Family::ActivityDetails]),
        Command::SaveNote { .. } | Command::RemoveNote { .. } => FamilySet::of(&[Family::Notes]),
        Command::SaveStep { .. } | Command::RemoveStep { .. } | Command::MoveStep { .. } => FamilySet::of(&[Family::Steps]),
        Command::EditActivityDetails { .. } => FamilySet::of(&[Family::ActivityDetails]),
        // N19: a constraint edit keeps, sets or removes its slots' descriptions (activity detail records) in the same
        // reviewed step; a generic route still refuses any change to them.
        Command::SetActivityConstraints { .. } | Command::AsLateAsPossible { .. } | Command::StartOn { .. }
        | Command::FinishOn { .. } | Command::StartOnOrAfter { .. } | Command::StartOnOrBefore { .. }
        | Command::FinishOnOrAfter { .. } | Command::FinishOnOrBefore { .. } | Command::MandatoryStart { .. }
        | Command::MandatoryFinish { .. } => FamilySet::of(&[Family::ActivityDetails]),
        // Threshold checks and their undo write and remove generated issues.
        Command::SaveIssue { .. } | Command::RemoveIssue { .. } | Command::RemoveThreshold { .. } | Command::CheckThresholds { .. }
        | Command::ApplyThresholdCheck { .. } | Command::UndoThresholds => FamilySet::of(&[Family::ProjectIssues]),
        Command::SaveActivityCodeDefinition { .. } | Command::SaveActivityCodeDirectoryEntry { .. }
        | Command::CopyCompanyActivityCode { .. } | Command::RemoveActivityCodeDefinition { .. }
        | Command::SaveActivityCodeValue { .. } | Command::SetActivityCodeValueParent { .. } | Command::RemoveActivityCodeValue { .. }
        | Command::MoveActivityCodeValue { .. } | Command::SetActivityCodeValueColor { .. } | Command::SetActivityCodeSecure { .. } => {
            FamilySet::of(&[Family::ActivityCodeDefinitions])
        }
        Command::AssignActivityCodeValue { workspace_code: Some(_), .. } => FamilySet::of(&[Family::ActivityCodeDefinitions]),
        Command::SaveActivityTextField { .. } | Command::RemoveActivityTextField { .. }
        | Command::SaveActivityIndicatorField { .. } | Command::RemoveActivityIndicatorField { .. }
        | Command::SaveActivityIntegerField { .. } | Command::RemoveActivityIntegerField { .. }
        | Command::SaveActivityNumberField { .. } | Command::RemoveActivityNumberField { .. }
        | Command::SaveActivityExactField { .. } | Command::RemoveActivityExactField { .. } => FamilySet::of(&[Family::ActivityUdfDefinitions]),
        // Status, actual dates and remaining duration (and the assignment hours that go with them).
        Command::ActivityProgress { .. } | Command::ActivityProgressDetails { .. } | Command::SetActivityPercentComplete { .. } | Command::SetActivityAutoComputeActuals { .. } | Command::SetActivityLevelingPriority { .. } | Command::RepairActivityProgress { .. } | Command::AssignedActivityProgress { .. } | Command::ApplyActuals { .. } | Command::UpdateProgress { .. } => {
            FamilySet::of(&[Family::ActivityProgress])
        }
        // Schedule Options, saved on their own or staged with a Schedule.
        Command::Settings { .. } | Command::SaveScheduleOptions { .. } | Command::SetCriticalActivities { .. } | Command::ConvertToCompatRules => FamilySet::of(&[Family::ScheduleOptions]),
        _ => FamilySet::NONE,
    }
}

/// True for the commands that edit activity progress. The desktop always shows these in Review
/// Changes, even though its own working copy may otherwise edit directly.
pub fn is_progress_edit(command: &Command) -> bool {
    families_of(command).contains(Family::ActivityProgress)
}

/// True for the command that saves Schedule Options on their own. The desktop always shows it
/// in Review Changes first, like a progress edit.
pub fn is_options_save(command: &Command) -> bool {
    matches!(command, Command::SaveScheduleOptions { .. })
}

/// Activity-identity edits (rename, delete, renumber, cut-paste) make an enforced family
/// follow the identity in the same step: global-change undo records name activities. The
/// command cannot author that family's content, so these commands carry the cascade.
pub const IDENTITY_CASCADE: FamilySet = FamilySet(1 << 9); // Family::GlobalChangeRules

/// Everything keyed by Activity ID. An Activity ID edit, delete, renumber or paste carries
/// these with it, but only inside a reviewed stage (the activity-network, reflection and
/// global-change routes and the desktop's Review Changes step); a generic route holds none.
pub const ACTIVITY_KEYED: FamilySet = FamilySet(
    (1 << 0) | (1 << 1) | (1 << 7) | (1 << 8) | (1 << 10) | (1 << 11) | (1 << 12),
); // NetworkRelationships, ActivityName, Notes, Steps, ActivityDetails, ProjectIssues, ActivityProgress

pub fn cascades_of(command: &Command) -> FamilySet {
    match command {
        Command::UpsertActivity { previous_id: Some(old), id, .. } | Command::UpsertTypedActivity { previous_id: Some(old), id, .. }
        | Command::UpsertActivityPrecise { previous_id: Some(old), id, .. } if old != id => IDENTITY_CASCADE,
        Command::DeleteActivity { .. } | Command::DissolveActivity { .. } | Command::RenumberActivities { .. } | Command::PasteActivities { .. } => IDENTITY_CASCADE,
        // A new activity adds its own name; that is creation, not a name edit.
        Command::UpsertActivity { previous_id: None, .. } | Command::UpsertTypedActivity { previous_id: None, .. }
        | Command::UpsertActivityPrecise { previous_id: None, .. } => FamilySet::of(&[Family::ActivityName]),
        _ => FamilySet::NONE,
    }
}

/// True for the commands that move or remove an Activity ID.
pub fn is_identity_edit(command: &Command) -> bool {
    matches!(command, Command::DeleteActivity { .. } | Command::DissolveActivity { .. } | Command::RenumberActivities { .. } | Command::PasteActivities { .. })
        || matches!(command,
            Command::UpsertActivity { previous_id: Some(old), id, .. } | Command::UpsertTypedActivity { previous_id: Some(old), id, .. }
            | Command::UpsertActivityPrecise { previous_id: Some(old), id, .. } if old != id)
}

/// The commands the desktop stages through the activity-network authority (they carry the
/// activity-keyed families with the identity edit).
pub fn is_activity_family_command(command: &Command) -> bool {
    is_identity_edit(command) || families_of(command).contains(Family::NetworkRelationships)
        || families_of(command).contains(Family::ActivityName)
}

/// Refuse a change to any enforced family's projection that the caller does not hold.
pub fn require(before: &ProjectDocument, after: &ProjectDocument, authority: FamilySet) -> Result<(), String> {
    for family in Family::ALL {
        if family.status() == Status::Enforced && !authority.contains(family)
            && family.projection(before) != family.projection(after) {
            return Err(family.review_required());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// Owned by the earlier resource and cost authority in `resource_local_review`.
    Resource,
    Family(Family),
    /// Not owned by a reviewed family; the reason names the route that governs it.
    Unowned(&'static str),
}

/// Every document root and every project-input root, classified. Exhaustive patterns
/// without `..`: a new typed field fails to compile until it is classified here.
pub fn root_inventory(doc: &ProjectDocument) -> Vec<(&'static str, Owner)> {
    let ProjectDocument {
        native_compat: _,
        global_changes: _, thresholds: _, finance: _, resource_cost_accounts: _, resource_details: _,
        activity_planned_finishes: _, activity_numbering: _, activity_udf_definitions: _, activity_udf_values: _,
        activity_code_assignments: _, activity_code_directory: _, structure_codes: _, subject_udfs: _,
        cost_accounts: _, expense_categories: _, activity_expenses: _, activity_steps: _, activity_notes: _,
        activity_details: _, project_issues: _, project_risks: _, top_down: _, project_record: _, resource_directory: _, schema_version: _, name: _, input,
        interproject_relationships: _, settings: _, activity_names: _, wbs_names: _, wbs_categories: _, wbs_details: _, activity_source_codes: _, wbs_source_codes: _, adopted_families: _, source_project_ids: _,
        source_xer: _, original_source_xer: _, activity_guids: _, assignment_pricing: _,
    } = doc;
    let sam_domain::schedule::ProjectSnapshot {
        case_id: _, origin: _, project: _, calendar: _, additional_calendars: _, wbs: _, activities: _, relationships: _,
    } = input;
    use Family::*;
    use Owner::{Family as F, Resource as R, Unowned as U};
    vec![
        ("native_rules", U("native creation and reviewed conversion provenance")),
        ("global_changes", F(GlobalChangeRules)),
        ("thresholds", U("dedicated command-only authority in thresholds::stage")),
        ("finance", F(FinanceFunding)),
        ("resource_cost_accounts", R),
        ("resource_details", R),
        ("activity_planned_finishes", U("state map beside the document; Check Schedule and Schedule routes")),
        ("assignment_pricing", U("pricing events set by Apply Actuals and Recalculate Assignment Costs; no reviewed family")),
        ("activity_guids", U("source identity from import follows reviewed Activity ID changes")),
        ("activity_numbering", U("project numbering metadata edited with the activity")),
        ("activity_udf_definitions", F(ActivityUdfDefinitions)),
        ("activity_udf_values", U("values follow Activity ID and are owned with the activity family")),
        ("activity_code_assignments", U("assignments follow Activity ID and are owned with the activity family")),
        ("activity_code_directory", F(ActivityCodeDefinitions)),
        ("structure_codes", U("dedicated command-only authority in structure_codes::stage")),
        ("subject_udfs", U("dedicated command-only authority in subject_udf::stage")),
        ("cost_accounts", R),
        ("expense_categories", R),
        ("activity_expenses", R),
        ("activity_steps", F(Steps)),
        ("activity_notes", F(Notes)),
        ("activity_details", F(ActivityDetails)),
        ("project_issues", F(ProjectIssues)),
        ("top_down", U("explicit local command TopDown (domain::top_down::Op); no reviewed family")),
        ("project_risks", U("explicit local commands SaveRisk, RemoveRisk and SaveRiskMatrix; no reviewed family yet")),
        ("project_record", U("dedicated command-only authority in project_record::stage (status, priority, fiscal start, new-item defaults)")),
        ("resource_directory", R),
        ("schema_version", U("format constant")),
        ("name", U("project name; the root WBS edit and project settings change it")),
        ("input.case_id", U("format identity")),
        ("input.origin", U("format identity")),
        ("input.project", U("project dates; Schedule and settings routes")),
        ("input.calendar", F(CalendarDefinitions)),
        ("input.additional_calendars", F(CalendarDefinitions)),
        ("input.wbs", F(Wbs)),
        ("input.activities", U("activity rows; per-field families are classified individually and resources are Resource")),
        ("input.activities (progress)", F(ActivityProgress)),
        ("input.relationships", F(NetworkRelationships)),
        ("interproject_relationships", F(NetworkRelationships)),
        ("settings", F(ScheduleOptions)),
        ("activity_names", F(ActivityName)),
        ("wbs_names", F(Wbs)),
        ("wbs_categories", F(Wbs)),
        ("wbs_details", F(Wbs)),
        ("activity_source_codes", U("source provenance carried by ID edits")),
        ("wbs_source_codes", U("source provenance carried by WBS Code renames (renames.rs)")),
        ("adopted_families", U("record of the families typed from the retained file (adopt.rs); typing is not an edit of them")),
        ("source_project_ids", U("source provenance carried by Project ID renames (project_rename.rs)")),
        ("source_xer", U("retained exchange source; create-only admission and import")),
        ("original_source_xer", U("retained exchange source; create-only admission and import")),
    ]
}

#[cfg(test)]
mod family_set_width {
    use super::*;

    /// The set keeps one bit per family and has room for more than sixteen of them.
    #[test]
    fn a_family_set_holds_bits_beyond_the_sixteenth() {
        let high = FamilySet(1 << 20);
        let low = FamilySet::of(&[Family::Wbs]);
        let both = high.union(low);
        assert!(both.contains_bit(1 << 20) && both.contains(Family::Wbs));
        assert!(!low.contains_bit(1 << 20) && !high.is_empty());
        assert_eq!(std::mem::size_of::<FamilySet>(), 4);
        // Every family still has its own distinct bit.
        let all = FamilySet::of(&Family::ALL);
        assert_eq!(all.0.count_ones() as usize, Family::ALL.len());
    }
}
