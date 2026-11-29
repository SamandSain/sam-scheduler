//! Delete with a replacement, and merge. A calendar, cost account, funding source or role
//! that is in use is deleted only after every reference that `in_use` lists moves to a replacement the user picks; a
//! resource is merged into another resource the same way; one activity's role is swapped for another role. Each is
//! one command, so a change is one undo step and one saved revision, and it is staged only through the reviewed
//! resource route (`resource_network::Change`), on the desktop's Review Changes and on the server's Preview and
//! Commit. A plan function lists the references first; the command recomputes the same plan, refuses when the
//! resources it touches differ from the ones it was shown with, and refuses rather than guesses whenever a rule is
//! not settled (children, a record under another reviewed authority, two rows that would have to be combined).
//!
//! The dialogs (Calendars in Use and Select Replacement Calendar, Cost Account in Use and Select Replacement Cost
//! Account, Funding Source in Use and Select Replacement Funding Source, Role in Use and Select Replacement Role,
//! Merge selected resource with its parent, Replace selected role(s) with) are from the standard help, to be confirmed
//! by the interface inventory.
use crate::{
    Command, Result,
    in_use::{self, Use, UseKind},
};
use sam_domain::{
    calendars::CalendarType,
    cost_accounts::AccountAssignment,
    finance::Record as Finance,
    resource_details::{self, Edit, Record},
    workspace::ProjectDocument,
};
use serde_json::Value;
use std::collections::BTreeSet;

/// What one replacement or merge will do, for the dialog and for the command's own check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Every reference that moves to the replacement, in the order the dialog lists it.
    pub moves: Vec<Use>,
    /// Records that are deleted with the item instead of moving (for example its own rates).
    pub removed: Vec<Use>,
    /// Delete without replacement only: records that stay but lose their reference to the deleted item (for example an
    /// expense that loses its cost account).
    pub cleared: Vec<Use>,
    /// The resources whose records change. The command carries this list and refuses if it no longer matches, so a
    /// shared server's resource access check sees every resource the change writes.
    pub resource_ids: Vec<String>,
}

impl Plan {
    /// One line per moved or removed record, moved first.
    pub fn lines(&self) -> Vec<String> {
        let moved = self.moves.iter().map(|u| format!("Moves: {}", u.line()));
        let cleared = self.cleared.iter().map(|u| format!("Loses its reference: {}", u.line()));
        let removed = self.removed.iter().map(|u| format!("Deleted with it: {}", u.line()));
        moved.chain(cleared).chain(removed).collect()
    }
}

/// The commands this module stages. The desktop always shows them in Review Changes first.
pub fn is_replacement(command: &Command) -> bool {
    matches!(
        command,
        Command::ReplaceCalendar { .. }
            | Command::ReplaceCostAccount { .. }
            | Command::ReplaceFundingSource { .. }
            | Command::ReplaceRole { .. }
            | Command::ReplaceActivityRole { .. }
            | Command::MergeResource { .. }
)
}

fn sorted(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    ids.into_iter().collect::<BTreeSet<_>>().into_iter().collect()
}

fn require_same_resources(plan: &Plan, shown: &[String]) -> Result<()> {
    if sorted(shown.iter().cloned()) != plan.resource_ids {
        return Err(format!(
            "The resources this change affects are no longer the ones it was shown with (now: {}). Review it again; nothing was changed.",
            if plan.resource_ids.is_empty() { "none".to_string() } else { plan.resource_ids.join(", ") }
));
    }
    Ok(())
}

fn different(id: &str, replacement: &str, what: &str) -> Result<()> {
    if id == replacement {
        return Err(format!("Choose a different {what} as the replacement; nothing was changed."));
    }
    Ok(())
}

// ---------------------------------------------------------------- calendar

/// Delete calendar `id` and move its activities, resources, calendars based on it and the project's default for new
/// activities to `replacement` (Select Replacement Calendar). The project's own default calendar is not deleted here.
pub fn calendar(doc: &ProjectDocument, id: &str, replacement: &str) -> Result<Plan> {
    different(id, replacement, "calendar")?;
    if doc.input.calendar.id == id {
        return Err("This is the project's default calendar. Make another calendar the default first; nothing was changed.".into());
    }
    let old = doc.input.calendar_by_id(id).ok_or("Unknown Calendar ID")?;
    let new = doc.input.calendar_by_id(replacement).ok_or("Unknown replacement calendar")?;
    if old.exceptions.iter().any(|v| sam_domain::schedule::DatedCalendarOverride::read(v).is_err()) {
        return Err("Unrecognized calendar exceptions cannot be deleted".into());
    }
    let moves = in_use::calendar(doc, id);
    for u in &moves {
        match u.kind {
            UseKind::Activity if new.calendar_type == Some(CalendarType::Resource) => {
                return Err(format!("{replacement} is a Resource calendar and cannot serve activities; choose another replacement."));
            }
            UseKind::Resource if new.calendar_type == Some(CalendarType::Project) => {
                return Err(format!("{replacement} is a Project calendar and cannot serve resources; choose another replacement."));
            }
            UseKind::BasedOn if u.id == replacement => {
                return Err(format!("{replacement} is based on {id}; choose a replacement that is not."));
            }
            UseKind::BasedOn if new.calendar_type != Some(CalendarType::Global) || new.base_calendar_id.is_some() => {
                return Err(format!("Calendars are based on {id}; only a Global calendar without a base of its own can take its place."));
            }
            _ => {}
        }
    }
    let resource_ids = sorted(moves.iter().filter(|u| u.kind == UseKind::Resource).map(|u| u.id.clone()));
    Ok(Plan { moves, resource_ids, ..Plan::default() })
}

/// Link to Default Global Calendar (Calendars in Use, UI-03; gap audit item 12): the replacement the standard behaviour offers in one
/// click. For a project imported from it is the retained source's default Global calendar, when the project holds
/// it as a Global calendar; SAM's own projects have none. Offered only for a source (`has_compat_source`): a Microsoft
/// decision,). The choice only selects the replacement: `calendar` and the reviewed `ReplaceCalendar` route
/// apply as for any other. Unverified against the expected result.
pub fn default_global_calendar(doc: &ProjectDocument) -> Option<String> {
    let source = doc.source_xer.as_ref().filter(|_| doc.has_compat_source())?;
    let id = sam_exchange::source_details::default_global_calendar(source).ok().flatten()?;
    doc.input.calendar_by_id(&id).filter(|c| c.calendar_type == Some(CalendarType::Global)).map(|c| c.id.clone())
}

/// Delete calendar `id` with no replacement (UI-03). The standard behaviour allows it only for a calendar nothing uses: one in use is
/// refused with the Calendars in Use list, because every activity, resource, based-on calendar and default must name
/// a calendar. Nothing is written here; the delete itself is `Command::DeleteCalendar`, which checks the same rules.
pub fn calendar_without_replacement(doc: &ProjectDocument, id: &str) -> Result<Plan> {
    if doc.input.calendar.id == id {
        return Err("This is the project's default calendar. Make another calendar the default first; nothing was changed.".into());
    }
    doc.input.calendar_by_id(id).ok_or("Unknown Calendar ID")?;
    let uses = in_use::calendar(doc, id);
    if !uses.is_empty() {
        return Err(format!("{id} is in use ({}). Choose a replacement calendar; nothing was changed.", in_use::summary(&uses)));
    }
    Ok(Plan::default())
}

pub(crate) fn replace_calendar(doc: &mut ProjectDocument, id: &str, replacement: &str, resource_ids: &[String]) -> Result<()> {
    let plan = calendar(doc, id, replacement)?;
    require_same_resources(&plan, resource_ids)?;
    for a in doc.input.activities.iter_mut().filter(|a| a.calendar == id) {
        a.calendar = replacement.to_string();
    }
    for r in doc.resource_directory.iter_mut().filter(|r| r.calendar_id.as_deref() == Some(id)) {
        r.calendar_id = Some(replacement.to_string());
    }
    for c in std::iter::once(&mut doc.input.calendar).chain(doc.input.additional_calendars.iter_mut()) {
        if c.base_calendar_id.as_deref() == Some(id) {
            c.base_calendar_id = Some(replacement.to_string());
        }
    }
    if let Some(record) = doc.project_record.as_mut()
        && record.defaults.calendar_id.as_deref() == Some(id)
    {
        record.defaults.calendar_id = Some(replacement.to_string());
    }
    // The existing delete runs its own checks again on the reassigned document.
    crate::change(doc, Command::DeleteCalendar { id: id.to_string() })
}

// ---------------------------------------------------------------- cost account

/// Delete cost account `id` and move its expenses, resource assignment links and the project's default for new
/// expenses to `replacement` (Select Replacement Cost Account). An account with child accounts is refused.
pub fn cost_account(doc: &ProjectDocument, id: &str, replacement: &str) -> Result<Plan> {
    different(id, replacement, "cost account")?;
    let rows = sam_domain::cost_accounts::recognized_rows(doc)?;
    if !rows.iter().any(|r| r.id == id) {
        return Err("Unknown Cost Account ID".into());
    }
    if !rows.iter().any(|r| r.id == replacement) {
        return Err("Unknown replacement cost account".into());
    }
    let moves = in_use::cost_account(doc, id)?;
    let children: Vec<_> = moves.iter().filter(|u| u.kind == UseKind::Child).map(|u| u.id.as_str()).collect();
    if !children.is_empty() {
        return Err(format!("{id} has child accounts ({}); move or delete them first. Nothing was changed.", children.join(", ")));
    }
    let resource_ids = sorted(
        sam_domain::resource_cost_accounts::read(doc)?.into_iter().filter(|l| l.account_id == id).map(|l| l.resource_id),
);
    Ok(Plan { moves, resource_ids, ..Plan::default() })
}

/// Delete cost account `id` with no replacement (UI-03): its expenses become unassigned, its resource assignment links
/// are dropped and the project's default for new expenses is cleared. An account with child accounts is refused.
pub fn cost_account_without_replacement(doc: &ProjectDocument, id: &str) -> Result<Plan> {
    let rows = sam_domain::cost_accounts::recognized_rows(doc)?;
    if !rows.iter().any(|r| r.id == id) {
        return Err("Unknown Cost Account ID".into());
    }
    let uses = in_use::cost_account(doc, id)?;
    let children: Vec<_> = uses.iter().filter(|u| u.kind == UseKind::Child).map(|u| u.id.as_str()).collect();
    if !children.is_empty() {
        return Err(format!("{id} has child accounts ({}); move or delete them first. Nothing was changed.", children.join(", ")));
    }
    let resource_ids = sorted(
        sam_domain::resource_cost_accounts::read(doc)?.into_iter().filter(|l| l.account_id == id).map(|l| l.resource_id),
);
    let (links, cleared): (Vec<_>, Vec<_>) = uses.into_iter().partition(|u| u.kind == UseKind::Assignment);
    Ok(Plan { cleared, removed: links, resource_ids, ..Plan::default() })
}

pub(crate) fn replace_cost_account(doc: &mut ProjectDocument, id: &str, replacement: Option<&str>, resource_ids: &[String]) -> Result<()> {
    crate::expenses::require_edit(doc)?;
    let Some(replacement) = replacement else {
        let plan = cost_account_without_replacement(doc, id)?;
        require_same_resources(&plan, resource_ids)?;
        let unassigned = serde_json::to_value(AccountAssignment::Unassigned).map_err(crate::error)?;
        let expenses = sam_domain::expenses::recognized_rows(doc)?;
        for (row, value) in expenses.iter().zip(doc.activity_expenses.iter_mut()) {
            if matches!(&row.cost_account, Some(AccountAssignment::Account { id: a }) if a == id) {
                value["cost_account"] = unassigned.clone();
            }
        }
        doc.resource_cost_accounts.retain(|v| v["account_id"] != id);
        if let Some(record) = doc.project_record.as_mut()
            && record.defaults.cost_account_id.as_deref() == Some(id)
        {
            record.defaults.cost_account_id = None;
        }
        return crate::cost_accounts::remove(doc, id);
    };
    let plan = cost_account(doc, id, replacement)?;
    require_same_resources(&plan, resource_ids)?;
    let account = serde_json::to_value(AccountAssignment::Account { id: replacement.to_string() }).map_err(crate::error)?;
    // Only the account field of each matching row changes; every other stored value stays as it was.
    let expenses = sam_domain::expenses::recognized_rows(doc)?;
    for (row, value) in expenses.iter().zip(doc.activity_expenses.iter_mut()) {
        if matches!(&row.cost_account, Some(AccountAssignment::Account { id: a }) if a == id) {
            value["cost_account"] = account.clone();
        }
    }
    for link in doc.resource_cost_accounts.iter_mut().filter(|v| v["account_id"] == id) {
        link["account_id"] = Value::String(replacement.to_string());
    }
    if let Some(record) = doc.project_record.as_mut()
        && record.defaults.cost_account_id.as_deref() == Some(id)
    {
        record.defaults.cost_account_id = Some(replacement.to_string());
    }
    crate::cost_accounts::remove(doc, id)
}

// ---------------------------------------------------------------- funding source

/// Delete project funding source `id` and move its funding row to `replacement` (Select Replacement Funding Source).
/// A source with child sources is refused, and so is a replacement that already has its own funding row: combining
/// two amounts (perhaps in two currencies, each with a share) is a rule the standard help leaves open.
pub fn funding_source(doc: &ProjectDocument, id: &str, replacement: &str) -> Result<Plan> {
    different(id, replacement, "funding source")?;
    let rows = sam_domain::finance::read(doc)?;
    let source = |key: &str| rows.iter().any(|r| matches!(r, Finance::Source { id, .. } if id == key));
    if !source(id) {
        return Err("Unknown funding source".into());
    }
    if !source(replacement) {
        return Err("Unknown replacement funding source".into());
    }
    let moves = in_use::finance_record(&rows, &format!("source:{id}"));
    let children: Vec<_> = moves.iter().filter(|u| u.kind == UseKind::Child).map(|u| u.id.as_str()).collect();
    if !children.is_empty() {
        return Err(format!("{id} has child sources ({}); move or delete them first. Nothing was changed.", children.join(", ")));
    }
    let funds = |key: &str| rows.iter().any(|r| matches!(r, Finance::Funding { source_id, .. } if source_id == key));
    if funds(id) && funds(replacement) {
        return Err(format!("{replacement} already funds this project. Combine the two funding amounts yourself, then delete {id}; nothing was changed."));
    }
    Ok(Plan { moves, ..Plan::default() })
}

/// Delete project funding source `id` with no replacement (UI-03): the source and its funding row go; a source with
/// child sources is refused.
pub fn funding_source_without_replacement(doc: &ProjectDocument, id: &str) -> Result<Plan> {
    let rows = sam_domain::finance::read(doc)?;
    if !rows.iter().any(|r| matches!(r, Finance::Source { id: s, .. } if s == id)) {
        return Err("Unknown funding source".into());
    }
    let uses = in_use::finance_record(&rows, &format!("source:{id}"));
    let children: Vec<_> = uses.iter().filter(|u| u.kind == UseKind::Child).map(|u| u.id.as_str()).collect();
    if !children.is_empty() {
        return Err(format!("{id} has child sources ({}); move or delete them first. Nothing was changed.", children.join(", ")));
    }
    Ok(Plan { removed: uses, ..Plan::default() })
}

pub(crate) fn replace_funding_source(doc: &mut ProjectDocument, id: &str, replacement: Option<&str>) -> Result<()> {
    crate::costs::require_edit(doc)?;
    sam_domain::finance::validate(doc)?;
    let Some(replacement) = replacement else {
        funding_source_without_replacement(doc, id)?;
        let mut rows = sam_domain::finance::read(doc)?;
        rows.retain(|r| !matches!(r, Finance::Source { id: s, .. } if s == id) && !matches!(r, Finance::Funding { source_id, .. } if source_id == id));
        doc.finance = rows.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(crate::error)?;
        return sam_domain::finance::validate(doc);
    };
    funding_source(doc, id, replacement)?;
    let mut rows = sam_domain::finance::read(doc)?;
    for row in rows.iter_mut() {
        if let Finance::Funding { source_id, .. } = row
            && source_id == id
        {
            *source_id = replacement.to_string();
        }
    }
    rows.retain(|r| !matches!(r, Finance::Source { id: s, .. } if s == id));
    doc.finance = rows.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(crate::error)?;
    sam_domain::finance::validate(doc)
}

// ---------------------------------------------------------------- role

/// Delete role `id` and move its qualifications, primary-role marks, activity links and demands to `replacement`
/// (Select Replacement Role). A resource that already holds the replacement keeps its own proficiency and loses the
/// old qualification. The role's own dated rates are deleted with it. A role with child roles or role code values is
/// refused, and so is an activity that already has the replacement role (two rows would have to be combined).
pub fn role(doc: &ProjectDocument, id: &str, replacement: &str) -> Result<Plan> {
    different(id, replacement, "role")?;
    let rows = resource_details::editable(doc)?;
    let is_role = |key: &str| rows.iter().any(|r| matches!(r, Record::Role { id, .. } if id == key));
    if !is_role(id) {
        return Err("Unknown role".into());
    }
    if !is_role(replacement) {
        return Err("Unknown replacement role".into());
    }
    let children: Vec<_> = rows
.iter()
.filter_map(|r| match r {
            Record::Role { id: child, parent_id: Some(p), .. } if p == id => Some(child.as_str()),
            _ => None,
        })
.collect();
    if !children.is_empty() {
        return Err(format!("{id} has child roles ({}); move or delete them first. Nothing was changed.", children.join(", ")));
    }
    sam_domain::structure_codes::require_role_unreferenced(doc, id)?;
    let holds = |resource: &str, role: &str| {
        rows.iter().any(|r| matches!(r, Record::Qualification { resource_id, role_id, .. } if resource_id == resource && role_id == role))
    };
    let (mut plan, mut resources) = (Plan::default(), BTreeSet::new());
    for r in &rows {
        match r {
            Record::Qualification { resource_id, role_id, .. } if role_id == id => {
                resources.insert(resource_id.clone());
                if holds(resource_id, replacement) {
                    plan.removed.push(Use::new(UseKind::Qualification, resource_id, format!("already holds {replacement}; keeps that proficiency")));
                } else {
                    plan.moves.push(Use::new(UseKind::Qualification, resource_id, ""));
                }
            }
            Record::PrimaryRole { resource_id, role_id } if role_id == id => {
                resources.insert(resource_id.clone());
                plan.moves.push(Use::new(UseKind::PrimaryRole, resource_id, ""));
            }
            Record::RoleAssignment { activity_id, role_id, resource_id, .. } if role_id == id => {
                if rows.iter().any(|o| matches!(o, Record::RoleAssignment { activity_id: a, role_id: l, .. } if a == activity_id && l == replacement)) {
                    return Err(format!("Activity {activity_id} already has {replacement} filled; remove one of the two first. Nothing was changed."));
                }
                resources.insert(resource_id.clone());
                plan.moves.push(Use::new(UseKind::RoleLink, activity_id, format!("resource {resource_id}")));
            }
            Record::RoleDemand { activity_id, role_id, planned_hours, .. } if role_id == id => {
                if rows.iter().any(|o| matches!(o, Record::RoleDemand { activity_id: a, role_id: l, .. } if a == activity_id && l == replacement)) {
                    return Err(format!("Activity {activity_id} already requests {replacement}; remove one of the two first. Nothing was changed."));
                }
                plan.moves.push(Use::new(UseKind::RoleDemand, activity_id, format!("{planned_hours} h")));
            }
            Record::RoleRates { role_id, rates } if role_id == id => {
                plan.removed.push(Use::new(UseKind::RoleRates, id, format!("{} dated rate(s)", rates.len())));
            }
            _ => {}
        }
    }
    plan.resource_ids = resources.into_iter().collect();
    Ok(plan)
}

fn write_details(doc: &mut ProjectDocument, rows: &[Record]) -> Result<()> {
    doc.resource_details = rows.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(crate::error)?;
    resource_details::validate(doc)
}

/// Delete role `id` with no replacement (UI-03): its qualifications, primary-role marks, activity links, demands and
/// dated rates are deleted with it. A role with child roles or role code values is refused.
pub fn role_without_replacement(doc: &ProjectDocument, id: &str) -> Result<Plan> {
    let rows = resource_details::editable(doc)?;
    if !rows.iter().any(|r| matches!(r, Record::Role { id: r, .. } if r == id)) {
        return Err("Unknown role".into());
    }
    let children: Vec<_> = rows
.iter()
.filter_map(|r| match r {
            Record::Role { id: child, parent_id: Some(p), .. } if p == id => Some(child.as_str()),
            _ => None,
        })
.collect();
    if !children.is_empty() {
        return Err(format!("{id} has child roles ({}); move or delete them first. Nothing was changed.", children.join(", ")));
    }
    sam_domain::structure_codes::require_role_unreferenced(doc, id)?;
    let (mut plan, mut resources) = (Plan::default(), BTreeSet::new());
    for r in &rows {
        match r {
            Record::Qualification { resource_id, role_id, .. } if role_id == id => {
                resources.insert(resource_id.clone());
                plan.removed.push(Use::new(UseKind::Qualification, resource_id, ""));
            }
            Record::PrimaryRole { resource_id, role_id } if role_id == id => {
                resources.insert(resource_id.clone());
                plan.removed.push(Use::new(UseKind::PrimaryRole, resource_id, ""));
            }
            Record::RoleAssignment { activity_id, role_id, resource_id, .. } if role_id == id => {
                resources.insert(resource_id.clone());
                plan.removed.push(Use::new(UseKind::RoleLink, activity_id, format!("resource {resource_id}")));
            }
            Record::RoleDemand { activity_id, role_id, planned_hours, .. } if role_id == id => {
                plan.removed.push(Use::new(UseKind::RoleDemand, activity_id, format!("{planned_hours} h")));
            }
            Record::RoleRates { role_id, rates } if role_id == id => {
                plan.removed.push(Use::new(UseKind::RoleRates, id, format!("{} dated rate(s)", rates.len())));
            }
            _ => {}
        }
    }
    plan.resource_ids = resources.into_iter().collect();
    Ok(plan)
}

pub(crate) fn replace_role(doc: &mut ProjectDocument, id: &str, replacement: Option<&str>, resource_ids: &[String]) -> Result<()> {
    let Some(replacement) = replacement else {
        let plan = role_without_replacement(doc, id)?;
        require_same_resources(&plan, resource_ids)?;
        let mut rows = resource_details::editable(doc)?;
        rows.retain(|r| match r {
            Record::Qualification { role_id, .. } | Record::PrimaryRole { role_id, .. } | Record::RoleAssignment { role_id, .. }
            | Record::RoleDemand { role_id, .. } | Record::RoleRates { role_id, .. } => role_id != id,
            _ => true,
        });
        write_details(doc, &rows)?;
        return crate::resource_details::apply(doc, Edit::Remove { key: format!("role:{id}") });
    };
    let plan = role(doc, id, replacement)?;
    require_same_resources(&plan, resource_ids)?;
    let mut rows = resource_details::editable(doc)?;
    let holders: BTreeSet<String> = rows
.iter()
.filter_map(|r| match r {
            Record::Qualification { resource_id, role_id, .. } if role_id == replacement => Some(resource_id.clone()),
            _ => None,
        })
.collect();
    rows.retain(|r| match r {
        Record::Qualification { resource_id, role_id, .. } => !(role_id == id && holders.contains(resource_id)),
        Record::RoleRates { role_id, .. } => role_id != id,
        _ => true,
    });
    for r in rows.iter_mut() {
        match r {
            Record::Qualification { role_id, .. }
            | Record::PrimaryRole { role_id, .. }
            | Record::RoleAssignment { role_id, .. }
            | Record::RoleDemand { role_id, .. }
                if role_id == id =>
            {
                *role_id = replacement.to_string();
            }
            _ => {}
        }
    }
    write_details(doc, &rows)?;
    // The existing remove runs its own refusals again: no child, link, demand, qualification or rate may remain.
    crate::resource_details::apply(doc, Edit::Remove { key: format!("role:{id}") })
}

/// Swap role `role_id` for `replacement` on one activity, both its demand and its filled link
/// (Replace selected role(s) with). A filled link needs a resource that holds the replacement role.
pub fn activity_role(doc: &ProjectDocument, activity_id: &str, role_id: &str, replacement: &str) -> Result<Plan> {
    different(role_id, replacement, "role")?;
    let rows = resource_details::editable(doc)?;
    if !rows.iter().any(|r| matches!(r, Record::Role { id, .. } if id == replacement)) {
        return Err("Unknown replacement role".into());
    }
    let (mut plan, mut resources) = (Plan::default(), BTreeSet::new());
    for r in &rows {
        match r {
            Record::RoleDemand { activity_id: a, role_id: l, planned_hours, .. } if a == activity_id && l == role_id => {
                if rows.iter().any(|o| matches!(o, Record::RoleDemand { activity_id: a, role_id: l, .. } if a == activity_id && l == replacement)) {
                    return Err(format!("Activity {activity_id} already requests {replacement}; nothing was changed."));
                }
                plan.moves.push(Use::new(UseKind::RoleDemand, activity_id, format!("{planned_hours} h")));
            }
            Record::RoleAssignment { activity_id: a, role_id: l, resource_id, .. } if a == activity_id && l == role_id => {
                if rows.iter().any(|o| matches!(o, Record::RoleAssignment { activity_id: a, role_id: l, .. } if a == activity_id && l == replacement)) {
                    return Err(format!("Activity {activity_id} already has {replacement} filled; nothing was changed."));
                }
                if !rows.iter().any(|o| matches!(o, Record::Qualification { resource_id: p, role_id: l, .. } if p == resource_id && l == replacement)) {
                    return Err(format!("{resource_id} fills {role_id} on {activity_id} but does not hold {replacement}. Add that role to the resource first; nothing was changed."));
                }
                resources.insert(resource_id.clone());
                plan.moves.push(Use::new(UseKind::RoleLink, activity_id, format!("resource {resource_id}")));
            }
            _ => {}
        }
    }
    if plan.moves.is_empty() {
        return Err(format!("Activity {activity_id} has no request or filled link for {role_id}."));
    }
    plan.resource_ids = resources.into_iter().collect();
    Ok(plan)
}

pub(crate) fn replace_activity_role(
    doc: &mut ProjectDocument,
    activity_id: &str,
    role_id: &str,
    replacement: &str,
    resource_ids: &[String],
) -> Result<()> {
    let plan = activity_role(doc, activity_id, role_id, replacement)?;
    require_same_resources(&plan, resource_ids)?;
    crate::require_assignment_edit(doc, activity_id)?;
    let mut rows = resource_details::editable(doc)?;
    for r in rows.iter_mut() {
        match r {
            Record::RoleDemand { activity_id: a, role_id: l, .. } | Record::RoleAssignment { activity_id: a, role_id: l, .. }
                if a == activity_id && l == role_id =>
            {
                *l = replacement.to_string();
            }
            _ => {}
        }
    }
    write_details(doc, &rows)
}

// ---------------------------------------------------------------- resource

/// True when a stored value anywhere below `value` names resource `id` in a field whose name ends in `resource_id`.
fn names_resource(value: &Value, id: &str) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(k, v)| (k.ends_with("resource_id") && v == id) || names_resource(v, id)),
        Value::Array(rows) => rows.iter().any(|v| names_resource(v, id)),
        _ => false,
    }
}

/// Merge resource `from` into `to` and delete `from` (Merge selected resource with its parent; Select Replacement
/// Resource). Its activity assignments (with their hours, prices, curve and primary mark), cost account links,
/// qualifications and role links move to `to`. `to` keeps its own prices, capacity, shift, calendar and primary role;
/// `from`'s are deleted with it. Refused: a different resource type, child resources, material records, an activity
/// that has both resources, and any value held under another reviewed authority (resource, assignment and field
/// codes, issues, risks, thresholds, top-down estimates). Those are listed so they can be cleared first.
pub fn resource(doc: &ProjectDocument, from: &str, to: &str) -> Result<Plan> {
    different(from, to, "resource")?;
    let old = doc.resource_directory.iter().find(|r| r.id == from).ok_or("Unknown Resource ID")?;
    let new = doc.resource_directory.iter().find(|r| r.id == to).ok_or("Unknown replacement resource")?;
    if old.resource_type != new.resource_type {
        return Err(format!(
            "{from} is {} and {to} is {}; a resource merges only into one of the same type. Nothing was changed.",
            old.resource_type.label(),
            new.resource_type.label()
));
    }
    if let Some(child) = doc.resource_directory.iter().find(|r| r.parent_id.as_deref() == Some(from)) {
        return Err(format!("Resource {} sits under {from}; move it to another parent first. Nothing was changed.", child.id));
    }
    sam_domain::structure_codes::require_resource_unreferenced(doc, from)?;
    sam_domain::subject_udf::require_resource_unreferenced(doc, from)?;
    let suffix = format!("/{from}");
    if !doc.structure_codes.is_empty()
        && sam_domain::structure_codes::Codes::read(doc)?
.assignments
.iter()
.any(|row| row.subject == sam_domain::structure_codes::Subject::Assignment && row.subject_id.ends_with(&suffix))
    {
        return Err(format!("Assignments of {from} hold assignment code values. Clear them through the reviewed codes workflow first; nothing was changed."));
    }
    if !doc.subject_udfs.is_empty()
        && sam_domain::subject_udf::Fields::read(doc)?
.values
.iter()
.any(|row| row.subject == sam_domain::subject_udf::Subject::Assignment && row.subject_id.ends_with(&suffix))
    {
        return Err(format!("Assignments of {from} hold field values. Clear them through the reviewed fields workflow first; nothing was changed."));
    }
    let owners: Vec<&str> = [
        ("issues", &doc.project_issues),
        ("risks", &doc.project_risks),
        ("thresholds", &doc.thresholds),
        ("top-down estimates", &doc.top_down),
    ]
.into_iter()
.filter(|(_, rows)| rows.iter().any(|v| names_resource(v, from)))
.map(|(name, _)| name)
.collect();
    if !owners.is_empty() {
        return Err(format!("{from} is named in {}. Change those to another resource first; nothing was changed.", owners.join(", ")));
    }
    let mut plan = Plan { resource_ids: sorted([from.to_string(), to.to_string()]), ..Plan::default() };
    for a in &doc.input.activities {
        let mut has = (false, false);
        for v in &a.resources {
            let named = v.get("resource_id").and_then(Value::as_str);
            if named == Some(from) {
                sam_domain::assignments::ResourceAssignment::read(v)
.map_err(|_| format!("Activity {}: an assignment of {from} cannot be read, so it cannot be moved. Nothing was changed.", a.id))?;
                has.0 = true;
            }
            has.1 |= named == Some(to);
        }
        match has {
            (true, true) => {
                return Err(format!("Activity {} has both {from} and {to}; remove one of the two assignments first. Nothing was changed.", a.id));
            }
            (true, false) => plan.moves.push(Use::new(UseKind::Assignment, &a.id, "")),
            _ => {}
        }
    }
    for l in sam_domain::resource_cost_accounts::read(doc)?.into_iter().filter(|l| l.resource_id == from) {
        plan.moves.push(Use::new(UseKind::Assignment, "", format!("cost account {} link on activity {}", l.account_id, l.activity_id)));
    }
    if !doc.resource_details.is_empty() {
        let rows = resource_details::editable(doc)?;
        let holds = |role: &str| rows.iter().any(|r| matches!(r, Record::Qualification { resource_id, role_id, .. } if resource_id == to && role_id == role));
        for r in &rows {
            match r {
                Record::Material { resource_id, .. } | Record::MaterialPrices { resource_id, .. } | Record::MaterialAssignment { resource_id, .. }
                    if resource_id == from =>
                {
                    return Err(format!("{from} has material units, prices or quantities; material resources are not merged. Nothing was changed."));
                }
                Record::Qualification { resource_id, role_id, .. } if resource_id == from => {
                    if holds(role_id) {
                        plan.removed.push(Use::new(UseKind::Qualification, role_id, format!("{to} already holds it; keeps its own proficiency")));
                    } else {
                        plan.moves.push(Use::new(UseKind::Qualification, role_id, ""));
                    }
                }
                Record::PrimaryRole { resource_id, role_id } if resource_id == from => {
                    plan.removed.push(Use::new(UseKind::PrimaryRole, role_id, format!("{to} keeps its own primary role")));
                }
                Record::RoleAssignment { resource_id, activity_id, role_id, .. } if resource_id == from => {
                    plan.moves.push(Use::new(UseKind::RoleLink, activity_id, format!("role {role_id}")));
                }
                _ => {}
            }
        }
    }
    let own: Vec<&str> = [
        ("price", old.flat_price_per_hour.is_some()),
        ("dated prices", !old.dated_prices.is_empty()),
        ("capacity", old.capacity_units_per_hour.is_some() || !old.dated_capacities.is_empty()),
        ("overtime factor", old.overtime_factor.is_some()),
        ("shift", old.shift.is_some()),
        ("calendar", old.calendar_id.is_some()),
    ]
.into_iter()
.filter_map(|(name, set)| set.then_some(name))
.collect();
    if !own.is_empty() {
        plan.removed.push(Use::new(UseKind::OwnRates, from, format!("{}; {to} keeps its own", own.join(", "))));
    }
    Ok(plan)
}

pub(crate) fn merge_resource(doc: &mut ProjectDocument, from: &str, to: &str) -> Result<()> {
    crate::require_resource_directory_edit(doc)?;
    let plan = resource(doc, from, to)?;
    // The same per-activity rules as any assignment edit (supported activity types, no manual hour-by-hour plan).
    for u in plan.moves.iter().filter(|u| u.kind == UseKind::Assignment && !u.id.is_empty()) {
        crate::require_assignment_edit(doc, &u.id)?;
    }
    // Read (and check) the role records before the assignments move: a role link checks that its activity holds
    // the linked resource, which is true before the move and again after it, never half way.
    let details = if doc.resource_details.is_empty() { None } else { Some(resource_details::editable(doc)?) };
    for a in doc.input.activities.iter_mut() {
        for v in a.resources.iter_mut().filter(|v| v.get("resource_id").and_then(Value::as_str) == Some(from)) {
            v["resource_id"] = Value::String(to.to_string());
        }
    }
    for link in doc.resource_cost_accounts.iter_mut().filter(|v| v["resource_id"] == from) {
        link["resource_id"] = Value::String(to.to_string());
    }
    if let Some(mut rows) = details {
        let held: BTreeSet<String> = rows
.iter()
.filter_map(|r| match r {
                Record::Qualification { resource_id, role_id, .. } if resource_id == to => Some(role_id.clone()),
                _ => None,
            })
.collect();
        rows.retain(|r| match r {
            Record::Qualification { resource_id, role_id, .. } => !(resource_id == from && held.contains(role_id)),
            Record::PrimaryRole { resource_id, .. } => resource_id != from,
            _ => true,
        });
        for r in rows.iter_mut() {
            match r {
                Record::Qualification { resource_id, .. } | Record::RoleAssignment { resource_id, .. } if resource_id == from => {
                    *resource_id = to.to_string();
                }
                _ => {}
            }
        }
        write_details(doc, &rows)?;
    }
    // The existing delete runs its own refusals again: nothing may still name the merged resource.
    crate::change(doc, Command::DeleteResource { id: from.to_string() })
}
