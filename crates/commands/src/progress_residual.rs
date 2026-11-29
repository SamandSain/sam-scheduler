//! Suspend and Resume, Expected Finish and Actual Duration entry on the rules (ACTIVITIES-012,
//! PROGRESS-RESIDUAL). SAM's own rules from the 22.12 release's help, not observed in the standard behaviour.
//!
//! One command, `Command::ActivityProgressDetails`, sets the details of one Task Dependent activity.
//! It never changes status or remaining duration (that is `ActivityProgress`); it replaces the saved
//! Suspend Date, Resume Date and Expected Finish with the entered values (blank clears). When an Actual
//! Duration is entered, moves the one actual date that carries it: the Actual Finish of a Finished
//! activity, the Actual Start of an In Progress one, on the activity's own calendar.
use crate::Result;
use sam_domain::{schedule::{Activity, Hours}, workspace::ProjectDocument};

pub const SCOPE: &str = "Task and Resource Dependent activities use Resume Date in scheduling. Suspend Date is recorded in local projects. Actual Duration entry applies to activities without assignments.";

pub fn has_material(doc: &ProjectDocument, id: &str) -> Result<bool> {
    crate::resource_details::holds_material(doc, id)
}

pub fn apply(
    doc: &mut ProjectDocument,
    id: &str,
    suspend_date: Option<&str>,
    resume_date: Option<&str>,
    expected_finish: Option<&str>,
    actual_duration_hours: Option<Hours>,
) -> Result<()> {
    if !crate::uses_compat_rules(doc) {
        return Err("Suspend, Resume, Expected Finish and Actual Duration entry use the source calculation rules; move this project to the source rules first. Nothing was changed.".into());
    }
    // An imported project's Suspend Date is in the model since calc6: the import reads TASK.suspend_date and the
    // export writes it back, so it is edited here as on a local project.
    let data_date = doc.input.project.data_date.clone();
    let index = doc.input.activities.iter().position(|a| a.id == id).ok_or("Unknown activity")?;
    let mut a = doc.input.activities[index].clone();
    // sam_engine::compat::validate_suspend_resume).
    if !matches!(a.activity_type.as_str(), "task_dependent" | "resource_dependent") {
        return Err("These details apply to Task Dependent and Resource Dependent activities only".into());
    }
    if let Some(hours) = actual_duration_hours {
        if !a.resources.is_empty() || has_material(doc, id)? {
            return Err("Enter actual dates with assignment progress when the activity has assignments".into());
        }
        let calendar = doc.input.calendars().find(|c| c.id == a.calendar).ok_or("Unknown activity calendar")?;
        let minutes = i64::from(hours.minutes());
        match a.status.as_str() {
            "completed" => {
                let start = a.actual_start.clone().ok_or("A Finished activity needs an Actual Start")?;
                a.actual_finish = Some(sam_engine::compat::finish_after(calendar, &start, minutes)?);
            }
            "in_progress" => {
                a.actual_start = Some(sam_engine::compat::start_before(calendar, &data_date, minutes)?);
            }
            _ => return Err("A Not Started activity has no Actual Duration".into()),
        }
        sam_engine::validate_progress_for(&a, &data_date, true)?;
    }
    sam_engine::compat::validate_suspend_resume(&a, &data_date, suspend_date, resume_date)?;
    sam_engine::compat::validate_expected_finish_entry(&a, expected_finish)?;
    a.suspend_date = suspend_date.map(str::to_owned);
    a.resume_date = resume_date.map(str::to_owned);
    a.expected_finish = expected_finish.map(str::to_owned);
    doc.input.activities[index] = a;
    Ok(())
}

/// Reconcile saved date inputs after a reviewed status change.
pub(crate) fn reconcile_status(a: &mut Activity, data_date: &str, compat: bool) -> Result<()> {
    sam_engine::compat::clear_resume_unless_in_progress(a);
    if compat && matches!(a.activity_type.as_str(), "task_dependent" | "resource_dependent") {
        if a.status == "completed" {
            a.expected_finish = None;
        }
        sam_engine::compat::validate_suspend_resume(a, data_date, a.suspend_date.as_deref(), a.resume_date.as_deref())?;
        sam_engine::compat::validate_expected_finish_entry(a, a.expected_finish.as_deref())?;
    }
    Ok(())
}

/// The Actual Duration shown for an activity, in working minutes on its own calendar: from the Actual
/// Start to the Actual Finish, or to the Data Date while In Progress; None when it has not started.
pub fn actual_duration_minutes(doc: &ProjectDocument, id: &str) -> Option<i64> {
    let a = doc.input.activities.iter().find(|a| a.id == id)?;
    let start = a.actual_start.as_deref()?;
    let to = match a.status.as_str() {
        "completed" => a.actual_finish.as_deref()?,
        "in_progress" => doc.input.project.data_date.as_str(),
        _ => return None,
    };
    let cal = doc.input.calendars().find(|c| c.id == a.calendar)?;
    sam_engine::compat::actual_duration_minutes(cal, start, to).ok()
}
