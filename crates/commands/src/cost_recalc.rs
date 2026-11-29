//! Tools > Recalculate Assignment Costs and the overtime factor (SCHEDULE-007).
//!
//! From the retained 22.12 release behaviour: Recalculate re-prices assignments from the price rows and the
//! assignment's current dates, and with "Synchronize Overtime Factor" checked copies each resource's overtime
//! factor to its assignments, overwriting the assignment's own. Sam prices every assignment on demand, so
//! the only stored value Recalculate changes is the overtime factor. An explicit actual cost is never touched.
use crate::{Result, costs::require_edit};
use sam_domain::{
    assignments::ResourceAssignment,
    cost_recalc::{self, RecalculationReport, validate_factor},
    currencies::Dictionary,
    workspace::ProjectDocument,
};
use std::collections::BTreeMap;

/// Set or clear an overtime factor: the resource's when `activity_id` is None, otherwise that activity's
/// assignment of the resource.
pub fn set_overtime_factor(
    doc: &mut ProjectDocument,
    resource_id: &str,
    activity_id: Option<&str>,
    factor: Option<String>,
) -> Result<()> {
    require_edit(doc)?;
    if let Some(f) = &factor {
        validate_factor(f)?;
    }
    let Some(activity_id) = activity_id else {
        let r = doc
.resource_directory
.iter_mut()
.find(|r| r.id == resource_id)
.ok_or("Unknown Resource ID")?;
        r.overtime_factor = factor;
        return Ok(());
    };
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    let v = a
.resources
.iter_mut()
.find(|v| ResourceAssignment::recognized(v) && v.get("resource_id").and_then(serde_json::Value::as_str) == Some(resource_id))
.ok_or("Resource is not assigned to this activity")?;
    let obj = v.as_object_mut().ok_or("Malformed assignment")?;
    match factor {
        Some(f) => {
            obj.insert("overtime_factor".into(), serde_json::Value::String(f));
        }
        None => {
            obj.remove("overtime_factor");
        }
    }
    Ok(())
}

/// Set or clear the actual overtime hours of an assignment (act_ot_qty). The value is checked as unsigned decimal
/// hours; the overtime cost is calculated from it by the dated cost report.
pub fn set_overtime_hours(
    doc: &mut ProjectDocument,
    activity_id: &str,
    resource_id: &str,
    hours: Option<String>,
) -> Result<()> {
    require_edit(doc)?;
    crate::require_assignment_edit(doc, activity_id)?;
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    let v = a
.resources
.iter_mut()
.find(|v| ResourceAssignment::recognized(v) && v.get("resource_id").and_then(serde_json::Value::as_str) == Some(resource_id))
.ok_or("Resource is not assigned to this activity")?;
    let mut updated = v.clone();
    let obj = updated.as_object_mut().ok_or("Malformed assignment")?;
    match hours {
        Some(h) => {
            obj.insert("actual_overtime_units_hours".into(), serde_json::Value::String(h));
        }
        None => {
            obj.remove("actual_overtime_units_hours");
        }
    }
    ResourceAssignment::read(&updated)?;
    *v = updated;
    Ok(())
}

/// Tools > Recalculate Assignment Costs. With `synchronize_overtime_factor` every local assignment of a
/// resource that has an overtime factor takes that factor (overwriting its own); a resource without one leaves
/// its assignments as they are. Returns how many assignments changed. Actual costs and units are never touched.
pub fn recalculate(doc: &mut ProjectDocument, synchronize_overtime_factor: bool) -> Result<usize> {
    require_edit(doc)?;
    if !synchronize_overtime_factor {
        return Ok(0);
    }
    let factors: BTreeMap<String, String> = doc
.resource_directory
.iter()
.filter_map(|r| r.overtime_factor.clone().map(|f| (r.id.clone(), f)))
.collect();
    let mut changed = 0;
    for a in &mut doc.input.activities {
        for v in &mut a.resources {
            if !ResourceAssignment::recognized(v) {
                continue;
            }
            let Some(factor) = v.get("resource_id").and_then(serde_json::Value::as_str).and_then(|id| factors.get(id)) else {
                continue;
            };
            if v.get("overtime_factor").and_then(serde_json::Value::as_str) != Some(factor.as_str()) {
                v.as_object_mut()
.ok_or("Malformed assignment")?
.insert("overtime_factor".into(), serde_json::Value::String(factor.clone()));
                changed += 1;
            }
        }
    }
    Ok(changed)
}

/// What Recalculate Assignment Costs shows: every local assignment priced at its current dates.
pub fn report(doc: &ProjectDocument, dictionary: Option<&Dictionary>) -> Result<RecalculationReport> {
    crate::validate(doc)?;
    require_edit(doc)?;
    crate::require_local_assignment_calculation(doc)?;
    Ok(RecalculationReport {
        kind: cost_recalc::KIND.into(),
        data_date: doc.input.project.data_date.clone(),
        scope: cost_recalc::SCOPE.into(),
        assignments: sam_engine::recalculate_assignment_costs(&doc.input, &doc.settings, &doc.resource_directory, dictionary)?,
    })
}
