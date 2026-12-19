//! Assignment recalculation and replacement preferences (RES-16; INTERFACE-019 part 2).
//!
//! Source: The 22.12 release help, "Select calculation options for resource and role
//! assignments" (User Preferences > Calculations). Three choices:
//! - Resource Assignments: when an assignment is added to or removed from an activity, Preserve the Units, Duration
//!   and Units/Time of the existing assignments, or Recalculate them from the activity Duration Type.
//! - Assignment Staffing, replacing a resource: use the Units/Time and overtime factor of the current assignment,
//!   of the new resource, or be asked each time.
//! - Assignment Staffing, resource and role on one assignment: use the resource's or the role's price/unit, or be
//!   asked each time.
//!
//! The recalculation formulas below are **inferred from the help text, not observed in the standard behaviour** (the end-of-build
//! Units/Time (`fixed_units_per_hour`); the activity holds the Duration. Everything is exact decimal arithmetic:
//! a result that is not an exact decimal is refused, never rounded.
//!
//! The preference choices travel in the request (the client reads the signed-in user's saved Calculations), so the
//! command is deterministic on a shared project and in the standalone workspace alike. A "Prompt" choice is
//! answered by the request's `choice`; without one the request is refused with the question.
use crate::{Result, assignments, require_assignment_edit};
use sam_domain::{
    assignments::ResourceAssignment,
    duration_types::DurationType,
    user_preferences::{AssignmentRecalc, PriceSource, ReplaceBasis},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};

/// One reviewed edit that honours the user's Calculations preferences.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// Add an assignment, then treat the activity's existing assignments as `resource_assignments` says.
    Add {
        activity_id: String,
        resource_id: String,
        planned_units_hours: String,
        resource_assignments: AssignmentRecalc,
    },
    /// Remove an assignment, then treat the remaining assignments as `resource_assignments` says.
    Remove {
        activity_id: String,
        resource_id: String,
        resource_assignments: AssignmentRecalc,
    },
    /// Replace the resource on an assignment. `basis` is the user's saved choice; `choice` answers a Prompt.
    Replace {
        activity_id: String,
        from_resource_id: String,
        to_resource_id: String,
        basis: ReplaceBasis,
        #[serde(default)]
        choice: Option<ReplaceBasis>,
        resource_assignments: AssignmentRecalc,
    },
}

/// Which price/unit prices an assignment that holds both a resource and a role. SAM stores no role-priced
/// assignment (role rates have no pricing path in Schedule), so only `Resource` can be applied today; the answer is
/// still resolved so a Prompt is asked and a Role choice is reported plainly rather than silently ignored.
pub fn resolve_price_source(saved: PriceSource, choice: Option<PriceSource>) -> Result<PriceSource> {
    match (saved, choice) {
        (PriceSource::Prompt, Some(PriceSource::Resource)) => Ok(PriceSource::Resource),
        (PriceSource::Prompt, Some(PriceSource::Role)) => Ok(PriceSource::Role),
        (PriceSource::Prompt, _) => Err("Preferences say to ask: choose the price/unit of the resource or of the role.".into()),
        (fixed, _) => Ok(fixed),
    }
}

/// The Units/Time and overtime factor basis for a replacement: the saved choice, or the answer to a Prompt.
pub fn resolve_replace_basis(saved: ReplaceBasis, choice: Option<ReplaceBasis>) -> Result<ReplaceBasis> {
    match (saved, choice) {
        (ReplaceBasis::Prompt, Some(c @ (ReplaceBasis::Current | ReplaceBasis::NewResource))) => Ok(c),
        (ReplaceBasis::Prompt, _) => Err("Preferences say to ask: choose the Units/Time and overtime factor of the current assignment or of the new resource.".into()),
        (fixed, _) => Ok(fixed),
    }
}

// ---------------------------------------------------------------- exact decimals

/// An unsigned decimal text as `numerator / 10^scale`.
fn parse(text: &str) -> Result<(u128, u128)> {
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || !whole.bytes().chain(frac.bytes()).all(|c| c.is_ascii_digit()) || frac.len() > 20 {
        return Err(format!("\"{text}\" is not an unsigned decimal"));
    }
    let digits = format!("{whole}{frac}");
    let n = digits.parse::<u128>().map_err(|_| "Units exceed exact arithmetic range".to_string())?;
    Ok((n, 10u128.pow(frac.len() as u32)))
}

fn gcd(a: u128, b: u128) -> u128 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// `num / den` as a decimal text, or None when it is not an exact decimal (or is zero).
fn decimal_of(num: u128, den: u128) -> Option<String> {
    if num == 0 || den == 0 { return None; }
    let g = gcd(num, den);
    let (mut n, mut d) = (num / g, den / g);
    let (mut twos, mut fives) = (0u32, 0u32);
    while d % 2 == 0 { d /= 2; twos += 1; }
    while d % 5 == 0 { d /= 5; fives += 1; }
    if d != 1 { return None; }
    let places = twos.max(fives);
    // n / (2^twos 5^fives) = n * 2^(places-twos) * 5^(places-fives) / 10^places
    n = n.checked_mul(2u128.checked_pow(places - twos)?)?.checked_mul(5u128.checked_pow(places - fives)?)?;
    let mut digits = n.to_string();
    if places == 0 { return Some(digits); }
    let places = places as usize;
    while digits.len() <= places { digits.insert(0, '0'); }
    let cut = digits.len() - places;
    let (w, f) = digits.split_at(cut);
    let f = f.trim_end_matches('0');
    Some(if f.is_empty() { w.to_string() } else { format!("{w}.{f}") })
}

/// Units / Duration as an exact Units/Time text.
fn rate_of(units: &str, duration: u32) -> Result<Option<String>> {
    let (n, s) = parse(units)?;
    let den = s.checked_mul(u128::from(duration)).ok_or("Units exceed exact arithmetic range")?;
    Ok(decimal_of(n, den))
}

/// Units/Time x Duration as an exact Units text.
fn units_of(rate: &str, duration: u32) -> Result<Option<String>> {
    let (n, s) = parse(rate)?;
    let num = n.checked_mul(u128::from(duration)).ok_or("Units exceed exact arithmetic range")?;
    Ok(decimal_of(num, s))
}

// ---------------------------------------------------------------- recalculation

/// Recalculate every assignment of the activity except `skip` from the activity Duration Type, when `mode` asks for
/// it. Returns plain-words lines naming each changed value.
///
/// Units-fixed types (Fixed Units; Fixed Duration & Units): Units stay; an assignment that holds an explicit
/// Units/Time gets Units / Duration. Units/Time-fixed types (Fixed Units/Time; Fixed Duration & Units/Time): the
/// assignment's Units/Time stays (its stored one, else Units / Duration) and Units become Units/Time x Duration.
/// A result that is not an exact decimal is refused. Only a Not Started activity is recalculated, like every other
/// local assignment input edit.
pub fn recalculate_existing(
    doc: &mut ProjectDocument,
    activity_id: &str,
    skip: Option<&str>,
    mode: AssignmentRecalc,
) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    if mode == AssignmentRecalc::Preserve {
        return Ok(lines);
    }
    let a = doc.input.activities.iter_mut().find(|a| a.id == activity_id).ok_or("Unknown activity")?;
    let kind = DurationType::parse(&a.duration_type).ok_or("The activity has no recognized Duration Type")?;
    if a.status != "not_started" {
        return Err("Recalculating existing assignments needs a Not Started activity; use Edit progress for started work".into());
    }
    let duration = a.duration_hours.whole().ok_or("Duration holds part of an hour; recalculation needs whole hours")?;
    if duration == 0 {
        return Ok(lines);
    }
    let units_fixed = kind.fixed().contains(&sam_domain::duration_types::Quantity::Units);
    for index in 0..a.resources.len() {
        let Ok(mut row) = ResourceAssignment::read(&a.resources[index]) else { continue };
        if skip == Some(row.resource_id.as_str()) { continue; }
        let before = row.clone();
        if units_fixed {
            if row.fixed_units_per_hour.is_some() {
                let rate = rate_of(&row.planned_units_hours, duration)?.ok_or_else(|| format!(
                    "{}: Units {} over Duration {duration} h is not an exact Units/Time; SAM never rounds it", row.resource_id, row.planned_units_hours))?;
                row.fixed_units_per_hour = Some(rate);
            }
        } else {
            let rate = match &row.fixed_units_per_hour {
                Some(r) => r.clone(),
                None => rate_of(&row.planned_units_hours, duration)?.ok_or_else(|| format!(
                    "{}: Units {} over Duration {duration} h is not an exact Units/Time; SAM never rounds it", row.resource_id, row.planned_units_hours))?,
            };
            let units = units_of(&rate, duration)?.ok_or_else(|| format!(
                "{}: Units/Time {rate} x Duration {duration} h is not an exact Units value; SAM never rounds it", row.resource_id))?;
            row.planned_units_hours = units.clone();
            row.remaining_units_hours = units;
        }
        if row == before { continue; }
        row.validate_units()?;
        if a.duration_type == "fixed_duration" && row.fixed_units_per_hour.is_some() {
            sam_engine::validate_fixed_duration_assignment(a, &row)?;
        }
        if row.planned_units_hours != before.planned_units_hours {
            lines.push(format!("{} on {activity_id}: Units {} becomes {}.", row.resource_id, before.planned_units_hours, row.planned_units_hours));
        }
        if row.fixed_units_per_hour != before.fixed_units_per_hour {
            lines.push(format!("{} on {activity_id}: Units/Time {} becomes {}.",
                row.resource_id,
                before.fixed_units_per_hour.as_deref().unwrap_or("(none)"),
                row.fixed_units_per_hour.as_deref().unwrap_or("(none)")));
        }
        let mut value = serde_json::to_value(&row).map_err(|e| e.to_string())?;
        // Keep any fields this build does not model out of the way of the typed row: copy them back.
        if let (Some(old), Some(new)) = (a.resources[index].as_object(), value.as_object_mut()) {
            for (k, v) in old {
                if !new.contains_key(k) && !matches!(k.as_str(), "fixed_units_per_hour") { new.insert(k.clone(), v.clone()); }
            }
        }
        a.resources[index] = value;
    }
    Ok(lines)
}

// ---------------------------------------------------------------- the three edits

/// Run one edit. Returns the plain-words lines of what it changed beyond the edit itself.
pub fn apply(doc: &mut ProjectDocument, edit: Edit) -> Result<Vec<String>> {
    match edit {
        Edit::Add { activity_id, resource_id, planned_units_hours, resource_assignments } => {
            assignments::upsert(doc, &activity_id, resource_id.clone(), planned_units_hours.clone(), planned_units_hours, false)?;
            recalculate_existing(doc, &activity_id, Some(&resource_id), resource_assignments)
        }
        Edit::Remove { activity_id, resource_id, resource_assignments } => {
            require_assignment_edit(doc, &activity_id)?;
            let a = doc.input.activities.iter_mut().find(|a| a.id == activity_id).ok_or("Unknown activity")?;
            let index = a
.resources
.iter()
.position(|v| ResourceAssignment::read(v).is_ok_and(|r| r.resource_id == resource_id))
.ok_or("Resource is not assigned to this activity")?;
            a.resources.remove(index);
            recalculate_existing(doc, &activity_id, None, resource_assignments)
        }
        Edit::Replace { activity_id, from_resource_id, to_resource_id, basis, choice, resource_assignments } => {
            let basis = resolve_replace_basis(basis, choice)?;
            replace(doc, &activity_id, &from_resource_id, &to_resource_id, basis)?;
            let mut lines = vec![format!("{from_resource_id} replaced by {to_resource_id} on {activity_id}; {}.", basis.words())];
            lines.extend(recalculate_existing(doc, &activity_id, None, resource_assignments)?);
            Ok(lines)
        }
    }
}

fn replace(doc: &mut ProjectDocument, activity_id: &str, from: &str, to: &str, basis: ReplaceBasis) -> Result<()> {
    if from == to {
        return Err("Select a different replacement resource".into());
    }
    require_assignment_edit(doc, activity_id)?;
    if doc.input.activities.iter().any(|a| a.id == activity_id && a.status != "not_started") {
        return Err("Replacing a resource on started work needs Edit progress; replacement needs a Not Started activity".into());
    }
    let new = doc.resource_directory.iter().find(|r| r.id == to).ok_or("Unknown replacement resource")?.clone();
    if new.resource_type == sam_domain::workspace::ResourceType::Material {
        return Err("A Material resource takes quantities, not hours: add it with Add Material Assignment, not Replace".into());
    }
    // r30-replace: values held for this one assignment under another reviewed authority are named, not lost.
    let suffix = format!("/{from}");
    let key = format!("{activity_id}{suffix}");
    if !doc.structure_codes.is_empty()
        && sam_domain::structure_codes::Codes::read(doc)?.assignments.iter().any(|row| {
            row.subject == sam_domain::structure_codes::Subject::Assignment && row.subject_id == key
        })
    {
        return Err(format!("The assignment of {from} holds assignment code values. Clear them in Assignment Codes first, then replace the resource."));
    }
    if !doc.subject_udfs.is_empty()
        && sam_domain::subject_udf::Fields::read(doc)?.values.iter().any(|row| {
            row.subject == sam_domain::subject_udf::Subject::Assignment && row.subject_id == key
        })
    {
        return Err(format!("The assignment of {from} holds user-defined field values. Clear them first, then replace the resource."));
    }
    if sam_domain::resource_details::read(doc)?.iter().any(|r| matches!(r,
        sam_domain::resource_details::Record::RoleAssignment { activity_id: a, resource_id, .. } if a == activity_id && resource_id == from)) {
        return Err("This resource serves a role link on the activity; substitute the role instead of replacing the resource".into());
    }
    let a = doc.input.activities.iter_mut().find(|a| a.id == activity_id).ok_or("Unknown activity")?;
    if a.resources.iter().any(|v| v["resource_id"] == to) {
        return Err("The replacement resource is already assigned; implicit assignment merging is refused".into());
    }
    let index = a
.resources
.iter()
.position(|v| ResourceAssignment::read(v).is_ok_and(|r| r.resource_id == from))
.ok_or("Resource is not assigned to this activity")?;
    let mut row = ResourceAssignment::read(&a.resources[index])?;
    row.resource_id = to.to_string();
    if basis == ReplaceBasis::NewResource {
        // The new resource's overtime factor always replaces the assignment's (none clears it). Its Units/Time is its
        // capacity; an unknown capacity leaves the assignment's own Units/Time (unknown stays unknown).
        row.overtime_factor = new.overtime_factor.clone();
        if let Some(rate) = &new.capacity_units_per_hour {
            row.fixed_units_per_hour = Some(rate.clone());
        }
    }
    row.validate_units()?;
    if a.duration_type == "fixed_duration" && row.fixed_units_per_hour.is_some() {
        sam_engine::validate_fixed_duration_assignment(a, &row)?;
    }
    let mut value = serde_json::to_value(&row).map_err(|e| e.to_string())?;
    if let (Some(old), Some(new)) = (a.resources[index].as_object(), value.as_object_mut()) {
        for (k, v) in old {
            if !new.contains_key(k) && !matches!(k.as_str(), "fixed_units_per_hour" | "overtime_factor") { new.insert(k.clone(), v.clone()); }
        }
    }
    a.resources[index] = value;
    // The assignment's cost account link follows the assignment to the new resource.
    for link in doc.resource_cost_accounts.iter_mut() {
        if link["activity_id"] == activity_id && link["resource_id"] == from {
            link["resource_id"] = to.into();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_decimals_never_round() {
        assert_eq!(rate_of("16", 8).unwrap().as_deref(), Some("2"));
        assert_eq!(rate_of("4", 8).unwrap().as_deref(), Some("0.5"));
        assert_eq!(rate_of("1", 3).unwrap(), None);
        assert_eq!(units_of("0.25", 8).unwrap().as_deref(), Some("2"));
        assert_eq!(units_of("1.5", 3).unwrap().as_deref(), Some("4.5"));
        assert_eq!(rate_of("0", 8).unwrap(), None);
    }

    #[test]
    fn a_prompt_needs_an_answer_and_a_fixed_choice_ignores_one() {
        assert!(resolve_replace_basis(ReplaceBasis::Prompt, None).is_err());
        assert!(resolve_replace_basis(ReplaceBasis::Prompt, Some(ReplaceBasis::Prompt)).is_err());
        assert_eq!(resolve_replace_basis(ReplaceBasis::Prompt, Some(ReplaceBasis::NewResource)).unwrap(), ReplaceBasis::NewResource);
        assert_eq!(resolve_replace_basis(ReplaceBasis::Current, Some(ReplaceBasis::NewResource)).unwrap(), ReplaceBasis::Current);
        assert!(resolve_price_source(PriceSource::Prompt, None).is_err());
        assert_eq!(resolve_price_source(PriceSource::Prompt, Some(PriceSource::Role)).unwrap(), PriceSource::Role);
        assert_eq!(resolve_price_source(PriceSource::Role, None).unwrap(), PriceSource::Role);
    }
}
