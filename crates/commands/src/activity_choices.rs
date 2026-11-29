//! Explicit input pair changes with checked prerequisites.
use crate::{Result, require_resource_directory_edit};
use sam_domain::workspace::ProjectDocument;

pub const REVIEW_REQUIRED: &str = "Activity/duration type changes require Preview and Commit: use workspace preview-resources / commit-resources (or lan preview-resources / commit-resources)";

/// Compare existing supported pairs at the common Session publication boundary.
/// Creation/deletion and milestone workflows keep their separate admission rules.
pub(crate) fn require_review(before: &ProjectDocument, after: &ProjectDocument) -> Result<()> {
    if pair_changed(before, after) { return Err(REVIEW_REQUIRED.into()); }
    Ok(())
}

pub(crate) fn pair_changed(before: &ProjectDocument, after: &ProjectDocument) -> bool {
    let next: std::collections::BTreeMap<_, _> = after.input.activities.iter()
.map(|a| (a.id.as_str(), a)).collect();
    for old in &before.input.activities {
        if let Some(new) = next.get(old.id.as_str()) {
            // A change to or from Level of Effort or WBS Summary is a plain Activity Type edit (row 92): it holds no rates to preview.
            let plain = |t: &str| matches!(t, "level_of_effort" | "wbs_summary");
            if !plain(&old.activity_type) && !plain(&new.activity_type)
                && supported(&old.activity_type, &old.duration_type)
                && supported(&new.activity_type, &new.duration_type)
                && (old.activity_type != new.activity_type || old.duration_type != new.duration_type)
            {
                return true;
            }
        }
    }
    false
}

/// Whether SAM's rules accept this activity type and duration type together (the pairs `set_work_type` takes).
pub fn supported_work_type(kind: &str, duration: &str) -> bool {
    supported(kind, duration)
}

/// The standard General tab pairs either work type with any of its four Duration Types (the 25.12 release exports hold Task Dependent and
/// Resource Dependent activities of every one: DT_FixedDUR2, DT_FixedQty, DT_FixedDrtn, DT_FixedRate), and SAM's
/// rules schedule them all (engine resources.rs `validate_resource_calculation`).
fn supported(kind: &str, duration: &str) -> bool {
    // Row 92 (the 25.12 release behaviour,): Task Dependent, Resource Dependent, Level of Effort and WBS Summary change among
    // each other with the Duration Type kept, whichever of the four it is.
    matches!(kind, "task_dependent" | "resource_dependent" | "level_of_effort" | "wbs_summary")
        && matches!(duration, "fixed_duration_and_units" | "fixed_units" | "fixed_duration" | "fixed_units_per_time")
}

pub fn set_work_type(
    doc: &mut ProjectDocument,
    activity_id: &str,
    activity_type: String,
    duration_type: String,
) -> Result<()> {
    if !supported(&activity_type, &duration_type) {
        return Err("Choose Task Dependent or Resource Dependent with Fixed Duration and Units, Fixed Units, Fixed Duration and Units/Time or Fixed Units/Time".into());
    }
    work_type_availability(doc, activity_id)?;
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.unwrap();
    // A Task Dependent activity made Fixed Duration and Units/Time keeps each assignment's Units/Time: one it holds, else
    // assignment with no saved rate, "Set an explicit fixed units/time rate for every assignment").
    if activity_type == "task_dependent" && duration_type == "fixed_duration" {
        let minutes = a.duration_hours.minutes();
        let mut rows = Vec::with_capacity(a.resources.len());
        for value in &a.resources {
            let row = sam_domain::assignments::ResourceAssignment::read(value)?;
            let mut updated = value.clone();
            if row.fixed_units_per_hour.is_none() && sam_domain::assignments::ResourceAssignment::recognized(value) {
                updated["fixed_units_per_hour"] = units_per_time(&row.planned_units_hours, minutes)?.into();
            }
            rows.push(updated);
        }
        a.resources = rows;
    }
    a.activity_type = activity_type;
    a.duration_type = duration_type;
    Ok(())
}

/// Units over `minutes` of Original Duration, per hour: exact when that ends within 18 places, else to the 15
/// significant digits the standard behaviour holds (engine `units_fit` reads it back within them).
fn units_per_time(units: &str, minutes: u32) -> Result<String> {
    const RANGE: &str = "Units exceed exact arithmetic range";
    if minutes == 0 {
        return Err("An activity with no Original Duration has no Units/Time; give it a duration first".into());
    }
    let (n, scale) = sam_domain::costs::decimal(units)?;
    let num = n.checked_mul(60).ok_or(RANGE)?;
    let den = 10u128.checked_pow(scale).and_then(|p| p.checked_mul(u128::from(minutes))).ok_or(RANGE)?;
    let text = |value: u128, places: u32| -> String {
        if places == 0 {
            return value.to_string();
        }
        let digits = format!("{value:0width$}", width = places as usize + 1);
        let (whole, part) = digits.split_at(digits.len() - places as usize);
        let part = part.trim_end_matches('0');
        if part.is_empty() { whole.to_owned() } else { format!("{whole}.{part}") }
    };
    for places in 0..=18u32 {
        let scaled = num.checked_mul(10u128.pow(places)).ok_or(RANGE)?;
        if scaled % den == 0 {
            return Ok(text(scaled / den, places));
        }
    }
    let mut places = 0u32;
    loop {
        let scaled = num.checked_mul(10u128.checked_pow(places).ok_or(RANGE)?).ok_or(RANGE)?;
        if scaled / den >= 100_000_000_000_000 || places >= 30 {
            let doubled = scaled.checked_mul(2).and_then(|v| v.checked_add(den)).ok_or(RANGE)?;
            return Ok(text(doubled / den.checked_mul(2).ok_or(RANGE)?, places));
        }
        places += 1;
    }
}

/// Read-only admission for explicit work type changes. The mutation rechecks this guard.
pub fn work_type_availability(doc: &ProjectDocument, activity_id: &str) -> Result<()> {
    require_resource_directory_edit(doc)?;
    let a = doc
.input
.activities
.iter()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    // A milestone, Level of Effort or WBS Summary activity changes type through Activity Type (the table cell and the
    // activity form), not this Task / Resource Dependent work type pair.
    if !supported(&a.activity_type, &a.duration_type) {
        return Err("Original activity/duration pair is unsupported; nothing was converted".into());
    }
    // changes Activity Type and Duration Type with relationships, progress, constraints and a project Must Finish By
    // integration activities 001, 002, 010 and work_type_inputs were refused "requires an isolated activity"). SAM's own
    // rules (a project not yet converted) still schedule whole hours only.
    if doc.settings.calculation_rules.is_none() {
        sam_engine::validate_duration("task_dependent", a.duration_hours)?;
    }
    Ok(())
}
