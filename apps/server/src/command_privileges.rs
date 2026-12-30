//! Command-level privileges (A5 fix round): what a request WRITES decides the privileges it needs, not the
//! route it arrived on.
//!
//! `authz::route_need` decides which privilege opens a route. Several routes accept commands whose data
//! belongs to another privilege (a global change can assign activity codes, an activity-network request can
//! change the scheduling options, the resource and cost routes carry one command set). This module is the
//! one table that maps every command of every reviewed request to the privileges its writes need. A handler
//! parses the body, asks this table, and hands the answer to the account (`Account::requiring`); the same
//! store functions that run the route check (`load_in` at Preview and at the Commit's staging, `save_in`
//! inside the saving transaction with the grant locked) then require every one of them from the profile read
//! in that transaction. A request that needs a privilege the profile lacks is refused whole, with the missing
//! privilege named, and nothing is written.
//!
//! Every `match` over a command enum below lists every variant (no wildcard), so a command added to a
//! request type fails to compile here until it is given its privileges. COMMAND-PRIVILEGES.md (evidence
//! folder) lists the same table row by row.
use crate::{authz::Privilege, error::Failure};
use sam_commands::{
    activity_network, baseline_network, calendars, controls_network, finance_network, global_change, risk_network, reflections,
    project_record, resource_network, summaries, thresholds, top_down_network, wbs, lan::ScheduleRequest,
};
use sam_domain::{global_change::Field, resource_details};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// The privileges a request needs beyond the one its route names, each with the reason in plain words
/// ("it contains the command assign_baseline"). The first reason found is kept.
pub(crate) type Needs = BTreeMap<Privilege, String>;

fn need(needs: &mut Needs, privilege: Privilege, reason: impl FnOnce() -> String) {
    needs.entry(privilege).or_insert_with(reason);
}

/// The snake_case command name of a change, as the wire carries it.
fn name<T: Serialize>(change: &T) -> String {
    serde_json::to_value(change).ok().and_then(|value| value.get("command").and_then(|c| c.as_str().map(str::to_owned))).unwrap_or_else(|| "a command".into())
}

fn because(command: &str) -> String {
    format!("it contains the command {command}")
}

/// A request that asks for the schedule to be calculated writes calculated dates and results.
fn scheduling(needs: &mut Needs, schedule: bool) {
    if schedule {
        need(needs, Privilege::Schedule, || "it asks for the schedule to be calculated".into());
    }
}

/// POST /activity-network (and its Preview).
pub(crate) fn activity_network(request: &activity_network::Request) -> Needs {
    use Privilege::*;
    use activity_network::Change as C;
    let mut needs = Needs::new();
    scheduling(&mut needs, request.schedule);
    for change in &request.changes {
        let command = || because(&name(change));
        match change {
            C::UpsertActivityPrecise { .. } | C::DeleteActivity { .. } | C::DissolveActivity { .. } | C::EditActivityDetails { .. } | C::SaveNote { .. }
            | C::RemoveNote { .. } | C::SaveStep { .. } | C::RemoveStep { .. } | C::MoveStep { .. } | C::RenumberActivities { .. }
            | C::AddRelationship { .. } | C::SetRelationship { .. } | C::Unlink { .. } | C::UnlinkActivities { .. } | C::AddActivities { .. } | C::AddWbs { .. } | C::AssignActivityCalendar { .. } | C::SetActivityWorkType { .. }
            | C::StartOn { .. } | C::FinishOn { .. } | C::StartOnOrAfter { .. } | C::StartOnOrBefore { .. }
            | C::FinishOnOrAfter { .. } | C::FinishOnOrBefore { .. } | C::MandatoryStart { .. } | C::MandatoryFinish { .. }
            | C::AsLateAsPossible { .. } | C::ActivityProgress { .. } | C::ActivityProgressDetails { .. } | C::RepairActivityProgress { .. } | C::SetActivityConstraints { .. }
            | C::SetActivityPercentComplete { .. } | C::SetActivityAutoComputeActuals { .. } | C::SetActivityLevelingPriority { .. }
            // 0.4: the progress sheet moves the data date first in the same reviewed change; Project Details needs the
            // same privilege here as on /project-record.
            | C::ProjectDetails { .. } | C::GlobalNames { .. } => need(&mut needs, EditActivities, command),
            C::PasteActivities { options, .. } => {
                need(&mut needs, EditActivities, command);
                if options.resources {
                    need(&mut needs, EditResources, || "paste_activities copies resource assignments (the resources option)".into());
                }
                if options.activity_codes || options.assignment_codes {
                    need(&mut needs, EditCodes, || "paste_activities copies activity codes (the codes options)".into());
                }
                if options.expenses {
                    need(&mut needs, EditCosts, || "paste_activities copies expenses (the expenses option)".into());
                }
            }
            C::SaveScheduleOptions { .. } | C::ConvertToCompatRules => need(&mut needs, Schedule, command),
            C::AddResourceAssignment { .. } => need(&mut needs, EditResources, command),
            C::ApplyActuals { .. } | C::UpdateProgress { .. } => {
                need(&mut needs, EditActivities, command);
                need(&mut needs, Schedule, command);
            }
        }
    }
    needs
}

/// Additional grants for writes revealed only by staging, such as cascading an activity ID
/// to its assignments or automatically computing assignment actuals from a status edit.
pub(crate) fn activity_network_result(
    before: &sam_domain::workspace::ProjectDocument,
    after: &sam_domain::workspace::ProjectDocument,
) -> (Needs, Vec<String>) {
    use Privilege::*;
    let mut needs = Needs::new();
    let mut resources = BTreeSet::new();
    let previous: BTreeMap<_, _> = before.input.activities.iter().map(|a| (a.id.as_str(), &a.resources)).collect();
    let next: BTreeMap<_, _> = after.input.activities.iter().map(|a| (a.id.as_str(), &a.resources)).collect();
    for id in previous.keys().chain(next.keys()).copied().collect::<BTreeSet<_>>() {
        let old = previous.get(id).copied().into_iter().flatten();
        let new = next.get(id).copied().into_iter().flatten();
        if !old.clone().eq(new.clone()) {
            for row in old.chain(new) {
                if let Some(resource) = row["resource_id"].as_str() { resources.insert(resource.to_owned()); }
            }
            need(&mut needs, EditResources, || "it changes activity assignments".into());
        }
    }
    if before.resource_details != after.resource_details {
        need(&mut needs, EditResources, || "it changes material or role records".into());
        // Match by the complete row. Directory entries and unselected assignments stay unchanged.
        let by_key = |rows: &[serde_json::Value]| -> BTreeMap<_, _> {
            rows.iter().filter_map(|row| resource_details::read_one(row).ok().map(|record| (record.key(), row.clone()))).collect()
        };
        let old = by_key(&before.resource_details);
        let new = by_key(&after.resource_details);
        for (key, row) in old.iter().chain(new.iter()) {
            if old.get(key) != new.get(key) {
                if let Some(resource) = row["resource_id"].as_str() { resources.insert(resource.to_owned()); }
            }
        }
    }
    if before.activity_code_assignments != after.activity_code_assignments {
        need(&mut needs, EditCodes, || "it changes activity code assignments".into());
    }
    if before.activity_expenses != after.activity_expenses {
        need(&mut needs, EditCosts, || "it changes activity expenses".into());
    }
    (needs, resources.into_iter().collect())
}

/// The commands the resource, availability, distribution, cost and finance routes share.
pub(crate) fn resource_changes(changes: &[resource_network::Change], schedule: bool) -> Needs {
    use Privilege::*;
    use resource_network::Change as C;
    let mut needs = Needs::new();
    scheduling(&mut needs, schedule);
    for change in changes {
        let command = || because(&name(change));
        match change {
            C::AddCalendar { .. } | C::CalendarUpdate { .. } | C::UpsertActivityPrecise { .. } | C::SetActivityWorkType { .. } => {
                need(&mut needs, EditActivities, command)
            }
            C::AssignResourceCalendar { .. } | C::EditResourceDistribution { .. } | C::AddResource { .. } | C::EditResource { .. }
            | C::RenameResource { .. } | C::DeleteResource { .. } | C::SetResourceCapacity { .. } | C::SetDatedResourceCapacities { .. }
            | C::AddResourceAssignment { .. } | C::AssignRole { .. } | C::EditAssignmentWithPreferences { .. } | C::EditResourceAssignment { .. } | C::RemoveResourceAssignment { .. }
            | C::SetAssignmentFixedRate { .. } | C::SetAssignmentDriving { .. } | C::SetPrimaryResource { .. }
            | C::SetResourceParent { .. } | C::SetResourceNotes { .. } | C::SetResourceGeneral { .. } => need(&mut needs, EditResources, command),
            C::EditFinance { .. } | C::SaveExpense { .. } | C::RemoveExpense { .. } | C::SaveExpenseCategory { .. }
            | C::RemoveExpenseCategory { .. } | C::SaveCostAccount { .. } | C::RemoveCostAccount { .. }
            | C::SetResourceCostAccount { .. } | C::SetResourcePrice { .. } | C::SetDatedResourcePrices { .. } | C::SetMspdiResourceRates { .. } | C::SetResourceShift { .. }
            | C::SetAssignmentActualCost { .. } | C::SetAssignmentPricing { .. }
            | C::SetOvertimeFactor { .. } | C::SetAssignmentOvertimeHours { .. } | C::RecalculateAssignmentCosts { .. } => need(&mut needs, EditCosts, command),
            C::AssignedActivityProgress { .. } => {
                need(&mut needs, EditActivities, command);
                need(&mut needs, EditResources, command);
            }
            // UI-03 delete with replacement and merge. A calendar replacement rebinds activities and, when it lists
            // any, resources; a role replacement or a merge also deletes the old record's rates.
            C::ReplaceCalendar { resource_ids, .. } => {
                need(&mut needs, EditActivities, command);
                if !resource_ids.is_empty() {
                    need(&mut needs, EditResources, || "replace_calendar moves resources to the replacement calendar".into());
                }
            }
            C::ReplaceCostAccount { .. } | C::ReplaceFundingSource { .. } => need(&mut needs, EditCosts, command),
            C::ReplaceActivityRole { .. } => need(&mut needs, EditResources, command),
            C::ReplaceRole { .. } | C::MergeResource { .. } => {
                need(&mut needs, EditResources, command);
                need(&mut needs, EditCosts, || because(&name(change)) + " (it deletes the old record's rates)");
            }
            C::EditResourceDetails { edit } => {
                need(&mut needs, EditResources, command);
                let priced = match edit {
                    resource_details::Edit::Save { record, replace } => match record {
                        resource_details::Record::Material { price_per_base_unit, .. } => *replace || price_per_base_unit.is_some(),
                        resource_details::Record::RoleRates { .. }
                        | resource_details::Record::MaterialPrices { .. } => true,
                        resource_details::Record::Shift { .. } | resource_details::Record::Curve { .. } | resource_details::Record::MaterialAssignment { .. }
                        | resource_details::Record::Role { .. } | resource_details::Record::PrimaryRole { .. }
                        | resource_details::Record::Qualification { .. } | resource_details::Record::RoleAssignment { .. }
                        | resource_details::Record::RoleDemand { .. } => false,
                    },
                    resource_details::Edit::Remove { key } => key.starts_with("role-rates:") || key.starts_with("material-prices:") || key.starts_with("material:"),
                    resource_details::Edit::SubstituteRole { .. }
                    | resource_details::Edit::FillRoleDemand { .. }
                    | resource_details::Edit::MaterialProgress { .. } => false,
                };
                if priced {
                    need(&mut needs, EditCosts, || "edit_resource_details writes a price or role rates".into());
                }
            }
            C::ImportResourceDirectory { resources } => {
                need(&mut needs, EditResources, command);
                if resources.iter().any(|r| r.flat_price_per_hour.is_some() || !r.dated_prices.is_empty()) {
                    need(&mut needs, EditCosts, || "import_resource_directory carries resource prices".into());
                }
            }
        }
    }
    needs
}

/// The resource IDs a resource, cost or finance request writes. The grant's resource access roots must hold each of
/// them (store::load_in and save_in, through `Account::touching`).
pub(crate) fn resource_scope(changes: &[resource_network::Change]) -> Vec<String> {
    sam_commands::privilege_checks::touched_resources(changes)
}

/// POST /resource-network, /resource-availability, /resource-distribution, /cost-network (one command set).
pub(crate) fn resource_request(request: &resource_network::Request) -> Needs {
    resource_changes(&request.changes, request.schedule)
}

/// POST /finance-network: the shared commands, a calculation, a baseline capture and the performance edit.
pub(crate) fn finance_request(request: &finance_network::Request) -> Needs {
    let mut needs = resource_changes(&request.changes, request.schedule);
    if request.capture_baseline.is_some() {
        need(&mut needs, Privilege::EditBaselines, || "it captures a baseline".into());
    }
    if request.performance.is_some() {
        need(&mut needs, Privilege::EditCosts, || "it saves or clears performance inputs".into());
    }
    needs
}

/// POST /controls-network.
pub(crate) fn controls_request(request: &controls_network::Request) -> Needs {
    use controls_network::Change as C;
    let mut needs = Needs::new();
    for change in &request.changes {
        match change {
            C::SaveIssue { .. } | C::RemoveIssue { .. } => need(&mut needs, Privilege::EditActivities, || because(&name(change))),
            C::AssignBaseline { .. } => need(&mut needs, Privilege::EditBaselines, || because(&name(change))),
        }
    }
    needs
}

/// POST /project-record. Project Details and the new-item defaults are project-level edits.
pub(crate) fn project_record_request(request: &project_record::Request) -> Needs {
    use project_record::Change as C;
    let mut needs = Needs::new();
    for change in &request.changes {
        match change {
            C::EditProjectRecord { .. } | C::ProjectDetails { .. } | C::SetProjectMustFinishBy { .. } | C::SetActivityNumbering { .. } => {
                need(&mut needs, Privilege::EditActivities, || because(&name(change)))
            }
            // What counts as critical is a schedule setting: the right Schedule Options need on /activity-network.
            C::SetCriticalActivities { .. } => need(&mut needs, Privilege::Schedule, || because(&name(change))),
        }
    }
    needs
}

/// POST /baseline-maintenance. Every baseline change is a baseline write.
pub(crate) fn baseline_request(request: &baseline_network::Request) -> Needs {
    use baseline_network::Change as C;
    let mut needs = Needs::new();
    for change in &request.changes {
        match change {
            C::Capture { .. } | C::Assign { .. } | C::Remove { .. } | C::Copy { .. } | C::Update { .. } | C::Rename { .. }
            | C::ImportFromSource | C::ImportSelected { .. } | C::Details { .. } => {
                need(&mut needs, Privilege::EditBaselines, || because(&name(change)))
            }
        }
    }
    needs
}

/// POST /wbs.
pub(crate) fn wbs_request(request: &wbs::Request) -> Needs {
    use wbs::Change as C;
    let mut needs = Needs::new();
    scheduling(&mut needs, request.schedule);
    for change in &request.changes {
        match change {
            C::AddWbs { .. } | C::EditWbs { .. } | C::DeleteWbs { .. } | C::MoveWbs { .. } | C::PasteWbsBranch { .. }
            | C::MergeWbs { .. } | C::DeleteWbsBranch { .. } | C::SetWbsCategory { .. } | C::SetWbsDetails { .. }
            | C::RenameWbsCode { .. } => need(&mut needs, Privilege::EditActivities, || because(&name(change))),
        }
    }
    needs
}

/// POST /calendars.
pub(crate) fn calendar_request(request: &calendars::Request) -> Needs {
    use calendars::Change as C;
    let mut needs = Needs::new();
    scheduling(&mut needs, request.schedule);
    for change in &request.changes {
        match change {
            C::CopyProjectCalendar { destination_type: sam_domain::calendars::CalendarType::Resource, .. } => {
                need(&mut needs, Privilege::EditResources, || because(&name(change)));
            }
            C::AddCalendar { .. } | C::CopyCalendar { .. } | C::CopyProjectCalendar { .. } | C::CalendarUpdate { .. } | C::DeleteCalendar { .. }
            | C::WeeklyCalendar { .. } | C::AssignActivityCalendar { .. } | C::CalendarConversions { .. } | C::AssignedCalendarConversions { .. } => {
                need(&mut needs, Privilege::EditActivities, || because(&name(change)))
            }
            C::AssignResourceCalendar { .. } => {
                need(&mut needs, Privilege::EditActivities, || because(&name(change)));
                need(&mut needs, Privilege::EditResources, || because(&name(change)));
            }
        }
    }
    needs
}

/// POST /thresholds. Thresholds and the issues a check files are activity-level controls.
pub(crate) fn thresholds_request(request: &thresholds::Request) -> Needs {
    use thresholds::Change as C;
    let mut needs = Needs::new();
    for change in &request.changes {
        match change {
            C::SaveThreshold { .. } | C::RemoveThreshold { .. } | C::CheckThresholds { .. } | C::UndoLatest => {
                need(&mut needs, Privilege::EditActivities, || because(&name(change)))
            }
        }
    }
    needs
}

/// POST /top-down. Weights and saved estimates are activity-level controls; Apply and Apply Saved also write the
/// activities' assignments, which is the resource privilege.
pub(crate) fn top_down_request(request: &top_down_network::Request) -> Needs {
    let mut needs = Needs::new();
    need(&mut needs, Privilege::EditActivities, || because("top_down"));
    if top_down_network::writes_assignments(&request.op) {
        need(&mut needs, Privilege::EditResources, || "top_down applies units to activity assignments".into());
    }
    needs
}

/// POST /risks. The risk register is a project-level control, edited with the activity privilege like issues.
pub(crate) fn risks_request(request: &risk_network::Request) -> Needs {
    use risk_network::Change as C;
    let mut needs = Needs::new();
    for change in &request.changes {
        match change {
            C::SaveRisk { .. } | C::RemoveRisk { .. } | C::SaveRiskMatrix { .. } => {
                need(&mut needs, Privilege::EditActivities, || because(&name(change)))
            }
        }
    }
    needs
}

/// POST /summary.
pub(crate) fn summary_request(request: &summaries::Request) -> Needs {
    use summaries::Change as C;
    let mut needs = Needs::new();
    for change in &request.changes {
        match change {
            C::Summarize { .. } | C::ClearSummary => need(&mut needs, Privilege::EditActivities, || because(&name(change))),
        }
    }
    needs
}

/// POST /udfs, /codes, /activity-codes, /activity-udfs: every command writes codes or user-defined fields.
pub(crate) fn codes_request() -> Needs {
    let mut needs = Needs::new();
    need(&mut needs, Privilege::EditCodes, || "it changes codes or user-defined fields".into());
    needs
}

/// The privilege a reflection edit command (one of `reflections::EDIT_COMMANDS`) needs, by what it writes.
pub(crate) fn reflection_edit_command(command: &str) -> Option<Privilege> {
    match command {
        "upsert_activity" | "upsert_activity_precise" | "upsert_typed_activity" | "delete_activity" | "renumber_activities"
        | "add_wbs" | "edit_wbs" | "delete_wbs" | "save_issue" | "remove_issue" => Some(Privilege::EditActivities),
        // Relationships, progress and constraints (CONTROLS-005 part 1): activities, as the network route needs (testing
        "link" | "add_relationship" | "add_relationship_precise" | "set_relationship" | "set_relationship_precise" | "set_relationship_lag"
        | "unlink" | "activity_progress" | "as_late_as_possible" | "start_on_or_after" | "start_on_or_before" | "start_on"
        | "finish_on_or_after" | "finish_on_or_before" | "finish_on" | "mandatory_start" | "mandatory_finish" => Some(Privilege::EditActivities),
        "add_resource" | "edit_resource" | "delete_resource" => Some(Privilege::EditResources),
        "assign_activity_code" | "clear_activity_code" => Some(Privilege::EditCodes),
        // Code dictionaries and activity fields (UDFs): codes. Calendars: activities, as the calendar routes need.
        "save_activity_code_definition" | "remove_activity_code_definition" | "save_activity_code_value" | "set_activity_code_value_parent"
        | "remove_activity_code_value" | "set_activity_code_value_color"
        | "save_activity_text_field" | "remove_activity_text_field" | "save_activity_indicator_field" | "remove_activity_indicator_field"
        | "save_activity_integer_field" | "remove_activity_integer_field" | "save_activity_number_field" | "remove_activity_number_field"
        | "save_activity_exact_field" | "remove_activity_exact_field"
        | "set_activity_field_text" | "clear_activity_field_text" | "set_activity_field_indicator" | "clear_activity_field_indicator"
        | "set_activity_field_integer" | "clear_activity_field_integer" | "set_activity_field_number" | "clear_activity_field_number"
        | "set_activity_field_exact" | "clear_activity_field_exact" => Some(Privilege::EditCodes),
        "add_calendar" | "calendar_update" | "delete_calendar" | "assign_activity_calendar" => Some(Privilege::EditActivities),
        _ => None,
    }
}

/// POST /reflection. Creating and discarding touch only the reflection's own copy. An edit is checked by the
/// command it replays. A merge or an undo of a merge writes the source for every tracked kind (activities,
/// WBS, resources, code types and values, activity code assignments, activity fields and values, calendars, issues), so it needs all three data privileges.
pub(crate) fn reflection_request(request: &reflections::Request) -> Result<Needs, Failure> {
    use reflections::Change as C;
    let mut needs = Needs::new();
    for change in &request.changes {
        match change {
            C::CreateReflection { .. } | C::DiscardReflection => need(&mut needs, Privilege::EditActivities, || because(&name(change))),
            C::EditReflection { commands } => {
                for raw in commands {
                    let command = raw.get("command").and_then(|c| c.as_str()).unwrap_or_default();
                    match reflection_edit_command(command) {
                        Some(privilege) => need(&mut needs, privilege, || format!("it edits the reflection with the command {command}")),
                        None => {
                            return Err(Failure::Invalid(format!(
                                "{command:?} is not a reflection edit in this profile; a reflection accepts {}", reflections::EDIT_COMMANDS.join(", "))))
                        }
                    }
                }
            }
            C::MergeReflection { .. } | C::UndoMerge => {
                for privilege in [Privilege::EditActivities, Privilege::EditResources, Privilege::EditCodes] {
                    need(&mut needs, privilege, || format!("it contains the command {} (a merge writes every tracked kind)", name(change)));
                }
            }
        }
    }
    Ok(needs)
}

/// The privileges of the fields a rule assigns: activity codes and Text fields are codes; the rest are activity fields.
fn rule_fields(fields: impl IntoIterator<Item = String>, rule: &str, needs: &mut Needs) -> Result<(), Failure> {
    for text in fields {
        match Field::parse(&text).map_err(Failure::Invalid)? {
            Field::ActivityCode(_) | Field::TextField(_) | Field::UdfField(_) => need(needs, Privilege::EditCodes, || format!("global change rule {rule} writes {text}")),
            Field::ActivityId | Field::ActivityName | Field::WbsId | Field::Status | Field::ActivityType | Field::CalendarId
            | Field::OriginalDurationHours | Field::RemainingDurationHours | Field::ActualDurationHours | Field::Date(_) => need(needs, Privilege::EditActivities, || format!("global change rule {rule} writes {text}")),
            // GC-3: assignment units are resource edits; expense fields are cost edits.
            Field::Assignment(f) => {
                need(needs, Privilege::EditResources, || format!("global change rule {rule} writes {text}"));
                if matches!(f, sam_domain::global_change::AssignmentField::PlannedCost) {
                    need(needs, Privilege::EditCosts, || format!("global change rule {rule} writes {text}"));
                }
            }
            Field::Expense(_) => need(needs, Privilege::EditCosts, || format!("global change rule {rule} writes {text}")),
        }
    }
    Ok(())
}

/// POST /global-change. `document` is the project as the same transaction read it: an `apply_rule` or an
/// `undo_application` names a stored rule or application, whose fields decide the privileges. A rule saved earlier
/// in the same body counts as stored.
pub(crate) fn global_change_request(request: &global_change::Request, document: &sam_domain::workspace::ProjectDocument) -> Result<Needs, Failure> {
    use global_change::Change as C;
    let mut needs = Needs::new();
    scheduling(&mut needs, request.schedule);
    let mut stored: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Ok(rules) = global_change::rules(document) {
        for rule in rules {
            stored.insert(rule.id.to_ascii_lowercase(), rule.then.iter().chain(&rule.otherwise).map(|a| a.field.clone()).collect());
        }
    }
    let mut applied_here: Vec<String> = Vec::new();
    for change in &request.changes {
        match change {
            C::SaveRule { rule, .. } => {
                let fields: Vec<String> = rule.then.iter().chain(&rule.otherwise).map(|a| a.field.clone()).collect();
                rule_fields(fields.clone(), &rule.id, &mut needs)?;
                stored.insert(rule.id.to_ascii_lowercase(), fields);
            }
            C::RemoveRule { .. } | C::ClearUndoHistory => {}
            C::ApplyRule { id, .. } => {
                if let Some(fields) = stored.get(&id.to_ascii_lowercase()) {
                    rule_fields(fields.clone(), id, &mut needs)?;
                    applied_here.extend(fields.iter().cloned());
                }
            }
            C::ApplySpecification { rule, .. } => {
                let fields: Vec<String> = rule.then.iter().chain(&rule.otherwise).map(|a| a.field.clone()).collect();
                rule_fields(fields.clone(), &rule.id, &mut needs)?;
                applied_here.extend(fields);
            }
            C::UndoApplication { application } => {
                let mut fields = applied_here.clone();
                if let Ok(history) = global_change::history(document) {
                    if let Some(found) = history.iter().find(|a| a.application == *application) {
                        fields.extend(found.rows.iter().flat_map(|row| row.changes.iter().map(|c| c.field.clone())));
                        for restored in &found.restore {
                            match restored.path.first().and_then(|v| v.as_str()) {
                                Some("activity_code_assignments") | Some("activity_udf_values") => {
                                    need(&mut needs, Privilege::EditCodes, || format!("it undoes global change application {application}, which wrote codes or Text fields"));
                                }
                                Some("activity_expenses") => {
                                    need(&mut needs, Privilege::EditCosts, || format!("it undoes global change application {application}, which wrote expenses"));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                rule_fields(fields, &format!("application {application}"), &mut needs)?;
            }
        }
    }
    Ok(needs)
}

/// POST /schedule and /edit-schedule (and their Previews). A project Schedule always calculates; a duration
/// edit that rides on it changes an activity.
pub(crate) fn schedule_request(request: &ScheduleRequest) -> Needs {
    let mut needs = Needs::new();
    need(&mut needs, Privilege::Schedule, || "it asks for the schedule to be calculated".into());
    if request.edit.is_some() {
        need(&mut needs, Privilege::EditActivities, || "it edits an activity duration".into());
    }
    needs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::Held;
    use sam_commands::{Session, lan::ProjectRevision, new_document};
    use serde_json::{Value, json};

    fn ids(list: &[Privilege]) -> Vec<String> {
        list.iter().map(|p| p.id().to_string()).collect()
    }

    fn calendar() -> Value {
        serde_json::to_value(&new_document("T", "T", "2027-01-04 08:00").unwrap().input.calendar).unwrap()
    }

    /// One row of COMMAND-PRIVILEGES.md: the request's needs equal `expected`; a profile that holds every privilege
    /// except one of them is refused naming that one (for each in turn); a profile that holds view plus exactly the
    /// needs is admitted.
    fn row(label: &str, needs: Needs, expected: &[Privilege]) {
        let mut want: Vec<Privilege> = expected.to_vec();
        want.sort();
        assert_eq!(needs.keys().copied().collect::<Vec<_>>(), want, "{label}: needs");
        let list: Vec<(Privilege, String)> = needs.into_iter().collect();
        let all_but = |missing: Option<Privilege>| {
            Held::from_row("P".into(), ids(&Privilege::ALL.iter().copied().filter(|p| Some(*p) != missing).collect::<Vec<_>>())).unwrap()
        };
        for missing in &want {
            match all_but(Some(*missing)).require_all(&list) {
                Err(Failure::CommandPrivilegeRequired { privilege, because, .. }) => {
                    assert_eq!(privilege, *missing, "{label}");
                    assert!(because.contains(' '), "{label}: a plain reason, got {because:?}");
                }
                other => panic!("{label}: a profile without {} must be refused, got {other:?}", missing.id()),
            }
        }
        assert!(all_but(None).require_all(&list).is_ok(), "{label}: admitted");
        let exact: Vec<Privilege> = std::iter::once(Privilege::View).chain(want.iter().copied()).collect();
        assert!(Held::from_row("Q".into(), ids(&exact)).unwrap().require_all(&list).is_ok(), "{label}: view plus exactly the needs is admitted");
    }

    fn an(changes: Value, schedule: bool) -> Needs {
        activity_network(&serde_json::from_value(json!({"expected_revision": 1, "changes": changes, "schedule": schedule})).unwrap())
    }
    fn rn(changes: Value, schedule: bool) -> Needs {
        resource_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": changes, "schedule": schedule})).unwrap())
    }

    #[test]
    fn activity_network_rows() {
        use Privilege::*;
        let plain = json!([{"command":"upsert_activity_precise","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8,"activity_type":null}]);
        row("activity-network: activity commands", an(plain.clone(), false), &[EditActivities]);
        row("activity-network: global_names (Replace, Spell Check, Global Names)", an(json!([{"command":"global_names","changes":[{"activity_id":"A","old_name":"a","new_name":"b"}]}]), false), &[EditActivities]);
        row("activity-network: delete_activity", an(json!([{"command":"delete_activity","id":"A"}]), false), &[EditActivities]);
        // Indent: the new summary goes with the activities under it, for the same right as on the WBS route.
        row("activity-network: add_wbs", an(json!([{"command":"add_wbs","id":"W","name":"W","parent":"ROOT"}]), false), &[EditActivities]);
        row("activity-network: set_activity_work_type", an(json!([{"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"}]), false), &[EditActivities]);
        row("activity-network: start_on", an(json!([{"command":"start_on","id":"A","date":null}]), false), &[EditActivities]);
        // N19: a constraint description is an activity edit like the constraint it describes.
        row("activity-network: set_activity_constraints with descriptions", an(json!([{"command":"set_activity_constraints","id":"A",
            "primary":{"kind":"start_on_or_after","date":"2027-01-06 08:00","description":"Crane booked"}}]), false), &[EditActivities]);
        row("activity-network: unlink", an(json!([{"command":"unlink","predecessor":"A","successor":"B"}]), false), &[EditActivities]);
        row("activity-network: schedule flag", an(plain, true), &[EditActivities, Schedule]);
        row("activity-network: convert_to_source_rules (E2)", an(json!([{"command":"convert_to_source_rules"}]), false), &[Schedule]);
        row("activity-network: apply_actuals", an(json!([{"command":"apply_actuals","data_date":"2027-01-11 08:00"}]), false), &[EditActivities, Schedule]);
        row("activity-network: update_progress", an(json!([{"command":"update_progress","data_date":"2027-01-11 08:00","activity_ids":["A"]}]), false), &[EditActivities, Schedule]);
        let settings = serde_json::to_value(&new_document("T", "T", "2027-01-04 08:00").unwrap().settings).unwrap();
        row("activity-network: save_schedule_options", an(json!([{"command":"save_schedule_options","settings":settings}]), false), &[Schedule]);
        let paste = |options: Value| an(json!([{"command":"paste_activities","ids":["A"],"cut":false,"wbs":"ROOT","rows":[],"options":options}]), false);
        row("activity-network: paste without options", paste(json!({})), &[EditActivities]);
        row("activity-network: paste with resources", paste(json!({"resources": true})), &[EditActivities, EditResources]);
        row("activity-network: paste with activity codes", paste(json!({"activity_codes": true})), &[EditActivities, EditCodes]);
        row("activity-network: paste with expenses", paste(json!({"expenses": true})), &[EditActivities, EditCosts]);
    }

    #[test]
    fn shared_resource_command_rows() {
        use Privilege::*;
        let account = json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":"CA1","name":"CA1","description":"","parent_id":null},"replace":false});
        row("resource set: save_cost_account (X1)", rn(json!([account.clone()]), false), &[EditCosts]);
        row("resource set: add_resource (X4)", rn(json!([{"command":"add_resource","id":"R9","name":"Nine","resource_type":"labor"}]), false), &[EditResources]);
        row("resource set: rename_resource", rn(json!([{"command":"rename_resource","id":"R1","new_id":"R9"}]), false), &[EditResources]);
        row("resource set: set_resource_price", rn(json!([{"command":"set_resource_price","resource_id":"R1","price":{"currency":"USD","amount":"5"}}]), false), &[EditCosts]);
        row("resource set: set_assignment_fixed_rate", rn(json!([{"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R1","units_per_hour":null}]), false), &[EditResources]);
        row("resource set: set_assignment_overtime_hours", rn(json!([{"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R1","hours":"4"}]), false), &[EditCosts]);
        row("resource set: set_assignment_pricing", rn(json!([{"command":"set_assignment_pricing","activity_id":"A","resource_id":"R1","price_type":2,"override_price_per_hour":null}]), false), &[EditCosts]);
        row("resource set: set_assignment_actual_cost", rn(json!([{"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R1","cost":null}]), false), &[EditCosts]);
        row("resource set: remove_expense", rn(json!([{"command":"remove_expense","id":"E1"}]), false), &[EditCosts]);
        row("resource set: add_calendar", rn(json!([{"command":"add_calendar","calendar":calendar()}]), false), &[EditActivities]);
        row("resource set: set_activity_work_type", rn(json!([{"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration_and_units"}]), false), &[EditActivities]);
        row("resource set: assigned_activity_progress", rn(json!([{"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":null,"actual_finish":null,"remaining_duration_hours":8,"assignments":[]}]), false), &[EditActivities, EditResources]);
        row("resource set: edit_resource_details role", rn(json!([{"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":"ROLE","name":"Role"},"replace":false}}]), false), &[EditResources]);
        row("resource set: edit_resource_details role rates", rn(json!([{"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_role_rates_v1","role_id":"ROLE","rates":[]},"replace":false}}]), false), &[EditResources, EditCosts]);
        row("resource set: edit_resource_details priced material", rn(json!([{"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_material_units_v1","resource_id":"R1","base_unit":"kg","units":[],"price_per_base_unit":{"currency":"USD","amount":"1"}},"replace":false}}]), false), &[EditResources, EditCosts]);
        row("resource set: edit_resource_details unpriced material", rn(json!([{"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_material_units_v1","resource_id":"R1","base_unit":"kg","units":[],"price_per_base_unit":null},"replace":false}}]), false), &[EditResources]);
        row("resource set: remove role rates", rn(json!([{"command":"edit_resource_details","edit":{"operation":"remove","key":"role-rates:ROLE"}}]), false), &[EditResources, EditCosts]);
        let priced = json!({"id":"R2","name":"Two","resource_type":"labor","flat_price_per_hour":{"currency":"USD","amount":"5"}});
        let free = json!({"id":"R2","name":"Two","resource_type":"labor"});
        row("resource set: import with a price", rn(json!([{"command":"import_resource_directory","resources":[priced]}]), false), &[EditResources, EditCosts]);
        row("resource set: import without a price", rn(json!([{"command":"import_resource_directory","resources":[free]}]), false), &[EditResources]);
        // X11: resource notes are a resource edit.
        row("resource set: set_resource_notes", rn(json!([{"command":"set_resource_notes","resource_id":"R","notes":"Night work only"}]), false), &[EditResources]);
        row("resource set: schedule flag", rn(json!([account]), true), &[EditCosts, Schedule]);
        // A body that mixes an allowed and a disallowed command needs both privileges, so it is refused whole.
        row("resource set: mixed body", rn(json!([{"command":"add_resource","id":"R8","name":"Eight","resource_type":"labor"},
            {"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":"CA2","name":"CA2","description":"","parent_id":null},"replace":false}]), false), &[EditResources, EditCosts]);
    }

    #[test]
    fn finance_controls_baseline_wbs_calendar_and_summary_rows() {
        use Privilege::*;
        let finance = |body: Value| {
            let mut base = json!({"expected_revision": 1, "changes": [], "schedule": false, "data_date": null, "capture_baseline": null, "performance": null});
            for (k, v) in body.as_object().unwrap() { base[k] = v.clone(); }
            finance_request(&serde_json::from_value(base).unwrap())
        };
        row("finance: capture_baseline", finance(json!({"capture_baseline": "Frozen"})), &[EditBaselines]);
        row("finance: performance", finance(json!({"performance": {"operation": "clear"}})), &[EditCosts]);
        row("finance: schedule", finance(json!({"schedule": true})), &[Schedule]);
        row("finance: shared command", finance(json!({"changes": [{"command":"add_resource","id":"R9","name":"Nine","resource_type":"labor"}]})), &[EditResources]);
        let controls = |changes: Value| controls_request(&serde_json::from_value(json!({"expected_revision": 1, "comparison_slot": "primary", "changes": changes})).unwrap());
        row("controls: remove_issue", controls(json!([{"command":"remove_issue","id":"I1"}])), &[EditActivities]);
        row("controls: assign_baseline (E3)", controls(json!([{"command":"assign_baseline","slot":"primary","baseline_id":null}])), &[EditBaselines]);
        let baseline = |changes: Value| baseline_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": changes})).unwrap());
        row("baseline-maintenance: capture", baseline(json!([{"command":"capture","name":"B"}])), &[EditBaselines]);
        row("baseline-maintenance: remove", baseline(json!([{"command":"remove","id":"B"}])), &[EditBaselines]);
        let wbs = |changes: Value, schedule: bool| wbs_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": changes, "schedule": schedule})).unwrap());
        let record = |changes: Value| project_record_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": changes})).unwrap());
        let must_finish = json!({"command":"set_project_must_finish_by","date":"2027-06-30 17:00"});
        let critical = json!({"command":"set_critical_activities","method":"longest_path","threshold_hours":0});
        row("project-record: set_project_must_finish_by", record(json!([must_finish])), &[EditActivities]);
        row("project-record: set_activity_numbering", record(json!([{"command":"set_activity_numbering","numbering":{"prefix":"B-","base":"0020","step":"5"}}])), &[EditActivities]);
        row("project-record: set_critical_activities", record(json!([critical])), &[Schedule]);
        row("project-record: mixed", record(json!([critical, must_finish])), &[EditActivities, Schedule]);
        row("wbs: add_wbs", wbs(json!([{"command":"add_wbs","id":"W","name":"W","parent":"ROOT"}]), false), &[EditActivities]);
        row("wbs: rename_wbs_code", wbs(json!([{"command":"rename_wbs_code","id":"W","new_id":"W2"}]), false), &[EditActivities]);
        row("wbs: schedule flag", wbs(json!([{"command":"delete_wbs","id":"W"}]), true), &[EditActivities, Schedule]);
        let cal = |changes: Value, schedule: bool| calendar_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": changes, "schedule": schedule})).unwrap());
        row("calendars: copy_calendar", cal(json!([{"command":"copy_calendar","source_id":"A","new_id":"B"}]), false), &[EditActivities]);
        row("calendars: assign_resource_calendar", cal(json!([{"command":"assign_resource_calendar","resource_id":"R1","calendar_id":null}]), false), &[EditActivities, EditResources]);
        row("calendars: schedule flag", cal(json!([{"command":"delete_calendar","id":"B"}]), true), &[EditActivities, Schedule]);
        let th = thresholds_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": [{"command":"undo_latest"}]})).unwrap());
        row("thresholds: undo_latest", th, &[EditActivities]);
        let rk = risks_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": [{"command":"remove_risk","id":"R1"}]})).unwrap());
        row("risks: remove_risk", rk, &[EditActivities]);
        let sm = summary_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": [{"command":"clear_summary"}]})).unwrap());
        row("summary: clear_summary", sm, &[EditActivities]);
        row("codes families", codes_request(), &[EditCodes]);
    }

    #[test]
    fn schedule_rows() {
        use Privilege::*;
        let plain: ScheduleRequest = serde_json::from_value(json!({"expected_revision": 1})).unwrap();
        row("schedule: calculation only", schedule_request(&plain), &[Schedule]);
        let edit: ScheduleRequest = serde_json::from_value(json!({"expected_revision": 1, "edit": {"activity_id": "A", "duration_hours": 8}})).unwrap();
        row("schedule: duration edit", schedule_request(&edit), &[EditActivities, Schedule]);
    }

    #[test]
    fn reflection_rows() {
        use Privilege::*;
        for name in reflections::EDIT_COMMANDS {
            assert!(reflection_edit_command(name).is_some(), "{name} has a privilege");
        }
        let request = |changes: Value| -> Result<Needs, Failure> {
            reflection_request(&serde_json::from_value(json!({"expected_revision": 1, "changes": changes})).unwrap())
        };
        row("reflection: create", request(json!([{"command":"create_reflection","id":"R","name":"R"}])).unwrap(), &[EditActivities]);
        row("reflection: discard", request(json!([{"command":"discard_reflection"}])).unwrap(), &[EditActivities]);
        row("reflection: edit activity", request(json!([{"command":"edit_reflection","commands":[{"command":"delete_activity","id":"A"}]}])).unwrap(), &[EditActivities]);
        row("reflection: edit resource", request(json!([{"command":"edit_reflection","commands":[{"command":"add_resource","id":"R","name":"R","resource_type":"labor"}]}])).unwrap(), &[EditResources]);
        row("reflection: edit code assignment", request(json!([{"command":"edit_reflection","commands":[{"command":"clear_activity_code","activity_id":"A","code_id":"C"}]}])).unwrap(), &[EditCodes]);
        row("reflection: edit code value", request(json!([{"command":"edit_reflection","commands":[{"command":"remove_activity_code_value","code_id":"C","id":"V"}]}])).unwrap(), &[EditCodes]);
        row("reflection: edit activity field value", request(json!([{"command":"edit_reflection","commands":[{"command":"clear_activity_field_text","activity_id":"A","field_id":"F"}]}])).unwrap(), &[EditCodes]);
        row("reflection: edit calendar", request(json!([{"command":"edit_reflection","commands":[{"command":"delete_calendar","id":"CAL"}]}])).unwrap(), &[EditActivities]);
        row("reflection: merge", request(json!([{"command":"merge_reflection","select":["x"]}])).unwrap(), &[EditActivities, EditResources, EditCodes]);
        row("reflection: undo_merge", request(json!([{"command":"undo_merge"}])).unwrap(), &[EditActivities, EditResources, EditCodes]);
        assert!(request(json!([{"command":"edit_reflection","commands":[{"command":"save_cost_account"}]}])).is_err(), "an unknown reflection edit is refused, not admitted");
    }

    fn project_with_rules() -> ProjectRevision {
        let mut s = Session::new(new_document("GC", "Global", "2027-01-04 08:00").unwrap()).unwrap();
        let run = |s: &mut Session, v: Value| {
            s.allow_direct_family_editing();
            s.execute(serde_json::from_value(v).unwrap()).unwrap();
        };
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
        run(&mut s, json!({"command":"save_activity_code_definition","id":"PHASE","name":"Phase","max_length":10,"replace":false}));
        run(&mut s, json!({"command":"save_activity_code_value","code_id":"PHASE","value":{"id":"BUILD","name":"BUILD","description":""},"replace":false}));
        run(&mut s, json!({"command":"save_global_change","rule":{"id":"CODE","name":"Codes","match_mode":"all","then":[{"field":"activity_code:PHASE","operator":"set","value":"BUILD"}]},"replace":false}));
        run(&mut s, json!({"command":"save_global_change","rule":{"id":"NAME","name":"Names","match_mode":"all","then":[{"field":"activity_name","operator":"append","value":"!"}]},"replace":false}));
        ProjectRevision { revision: 1, state: s.state().clone() }
    }

    #[test]
    fn global_change_rows() {
        use Privilege::*;
        let at = project_with_rules();
        let doc = &at.state.document;
        let request = |changes: Value, schedule: bool| -> global_change::Request {
            serde_json::from_value(json!({"expected_revision": 1, "changes": changes, "schedule": schedule})).unwrap()
        };
        let rule = |fields: Value| json!({"id":"NEW","name":"New","match_mode":"all","then":fields});
        let save = |fields: Value| request(json!([{"command":"save_rule","rule":rule(fields),"replace":false}]), false);
        row("global change: save_rule writing a code (E1)", global_change_request(&save(json!([{"field":"activity_code:PHASE","operator":"set","value":"BUILD"}])), doc).unwrap(), &[EditCodes]);
        row("global change: save_rule writing a Text field", global_change_request(&save(json!([{"field":"text_field:NOTE","operator":"set","value":"x"}])), doc).unwrap(), &[EditCodes]);
        row("global change: save_rule writing an activity field", global_change_request(&save(json!([{"field":"activity_name","operator":"append","value":"!"}])), doc).unwrap(), &[EditActivities]);
        row("global change: apply_rule of a stored code rule", global_change_request(&request(json!([{"command":"apply_rule","id":"code"}]), false), doc).unwrap(), &[EditCodes]);
        row("global change: apply_rule of a stored name rule", global_change_request(&request(json!([{"command":"apply_rule","id":"NAME"}]), false), doc).unwrap(), &[EditActivities]);
        row("global change: save then apply in one body", global_change_request(&request(json!([
            {"command":"save_rule","rule":rule(json!([{"field":"activity_code:PHASE","operator":"set","value":"BUILD"}])),"replace":false},
            {"command":"apply_rule","id":"NEW"}]), false), doc).unwrap(), &[EditCodes]);
        row("global change: remove_rule", global_change_request(&request(json!([{"command":"remove_rule","id":"CODE"}]), false), doc).unwrap(), &[]);
        row("global change: clear_undo_history", global_change_request(&request(json!([{"command":"clear_undo_history"}]), false), doc).unwrap(), &[]);
        row("global change: schedule flag", global_change_request(&request(json!([{"command":"remove_rule","id":"CODE"}]), true), doc).unwrap(), &[Schedule]);
        // An application recorded by a code rule: its undo needs the codes privilege.
        let (staged, _) = global_change::stage(at.clone(), &request(json!([{"command":"apply_rule","id":"CODE"}]), false)).unwrap();
        row("global change: undo_application of a code application", global_change_request(&request(json!([{"command":"undo_application","application":1}]), false), staged.document()).unwrap(), &[EditCodes]);
        let (staged, _) = global_change::stage(at.clone(), &request(json!([{"command":"apply_rule","id":"NAME"}]), false)).unwrap();
        row("global change: undo_application of a name application", global_change_request(&request(json!([{"command":"undo_application","application":1}]), false), staged.document()).unwrap(), &[EditActivities]);
        assert!(global_change_request(&save(json!([{"field":"nonsense","operator":"set","value":"x"}])), doc).is_err(), "a field that cannot be read is refused, not admitted");
    }
}
