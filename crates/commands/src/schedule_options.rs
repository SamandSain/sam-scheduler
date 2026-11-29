//! Schedule Options saved on their own, without a calculation.
//!
//! Saving options is a reviewed change: it goes through a Preview and an exact Commit. It
//! writes only the options. Every activity, relationship and calendar stays as it is, and
//! the last calculation is kept as the project's displayed results for the options that
//! produced it (`ProjectState.prior_options_schedule_v1`) until the next Schedule. The same
//! state move serves the saved project-group options.
//!
//! The available settings follow the calculation. Saving options preserves the
//! project's existing rules identifier. Conversion has its own reviewed command.
use crate::{Result, json};
use sam_domain::schedule::ScheduleSettings;
use sam_domain::workspace::{PriorScheduleOptions, ProjectState};
use serde_json::Value;

/// The dialog's name for each stored option, in the dialog's order.
pub const LABELS: [(&str, &str); 16] = [
    ("ignore_external_relationships", "Ignore relationships to and from other projects"),
    ("make_open_ended_critical", "Make open-ended activities critical"),
    ("use_expected_finish", "Use Expected Finish Dates"),
    ("automatic_scheduling", "Schedule automatically when a change affects dates"),
    ("level_during_scheduling", "Level resources during scheduling"),
    ("recalculate_assignment_costs", "Recalculate assignment costs after scheduling"),
    ("progress_mode", "When scheduling progressed activities use"),
    ("start_to_start_lag_from", "Calculate start-to-start lag from"),
    ("critical_method", "Define critical activities as"),
    ("critical_threshold_hours", "Total Float threshold"),
    ("float_end_date", "Calculate float based on end date of"),
    ("total_float_method", "Compute Total Float as"),
    ("lag_calendar", "Calendar for scheduling Relationship Lag"),
    ("multiple_float_paths", "Calculate multiple float paths"),
    ("admin_use_assigned_calendar_conversions", "Use assigned calendar conversion factors"),
    ("forecast_start_during_scheduling", "Use forecast start during scheduling"),
];

/// The dialog's name for a stored option, or None for a field the dialog does not show.
pub fn label_of(field: &str) -> Option<&'static str> {
    LABELS.iter().find(|(key, _)| *key == field).map(|(_, label)| *label)
}

/// An option's value in the dialog's words.
pub fn value_words(field: &str, value: &Value) -> String {
    match (field, value) {
        (_, Value::Bool(true)) => "Selected".into(),
        (_, Value::Bool(false)) => "Not selected".into(),
        ("critical_threshold_hours", Value::Number(n)) => format!("{n}h"),
        (_, Value::String(s)) => match (field, s.as_str()) {
            ("progress_mode", "retained_logic") => "Retained Logic".into(),
            ("progress_mode", "progress_override") => "Progress Override".into(),
            ("progress_mode", "actual_dates") => "Actual Dates".into(),
            ("start_to_start_lag_from", "actual_start") => "Actual Start".into(),
            ("start_to_start_lag_from", "early_start") => "Early Start".into(),
            ("critical_method", "total_float") => "Total Float less than or equal to".into(),
            ("critical_method", "longest_path") => "Longest Path".into(),
            ("float_end_date", "each_project") => "Each project's own finish".into(),
            ("float_end_date", "all_projects") => "The latest finish of all projects".into(),
            ("total_float_method", "start_float") => "Start Float".into(),
            ("total_float_method", "finish_float") => "Finish Float".into(),
            ("total_float_method", "smallest_of_start_and_finish") => "Smallest of Start Float and Finish Float".into(),
            ("lag_calendar", "predecessor") => "Predecessor activity calendar".into(),
            ("lag_calendar", "successor") => "Successor activity calendar".into(),
            ("lag_calendar", "project_default") => "Project default calendar".into(),
            ("lag_calendar", "twenty_four_hour") => "24 Hour calendar".into(),
            (_, other) => other.replace('_', " "),
        },
        (_, other) => other.to_string(),
    }
}

/// The identity of a project's options: its default project and its source label belong to the
/// project. Every route that stores options meets this guard, so the label that marks a
/// converted project cannot be edited away. Nothing is changed.
pub fn admit_identity(settings: &ScheduleSettings, saved: &ScheduleSettings, project: &str) -> Result<()> {
    if settings.default_project != project {
        return Err("The default project of the options must be this project. Nothing was saved.".into());
    }
    if settings.compat_release != saved.compat_release {
        return Err("The source release of the options belongs to the project and cannot be changed. Nothing was saved.".into());
    }
    if settings.origin != saved.origin {
        return Err("The source label of the options belongs to the project and cannot be changed. Nothing was saved.".into());
    }
    Ok(())
}

/// Refuse options the project's own rules cannot calculate. Nothing is changed.
pub fn admit(settings: &ScheduleSettings, saved: &ScheduleSettings, project: &str) -> Result<()> {
    admit_identity(settings, saved, project)?;
    if settings.calculation_rules != saved.calculation_rules {
        return Err("Saving Schedule Options does not change how this project is calculated. Nothing was saved.".into());
    }
    let refused = crate::scheduling_options::compat_refused(settings);
    if refused.is_empty() {
        return Ok(());
    }
    Err(format!("These Schedule Options are not supported by this project's scheduling rules: {}. Nothing was saved.", refused.join("; ")))
}

/// The options the Default button gives the project (the same choice the project group's Default
/// makes). The project keeps its identity, calculation rules, critical definition and threshold,
/// automatic scheduling, levelling, assignment-cost recalculation and calendar-conversion options;
/// every other option, the lag calendar included, takes the standard value.
pub fn default_options(saved: &ScheduleSettings, project: &str) -> ScheduleSettings {
    let options = crate::compat_conversion::new_settings(project);
    crate::project_group::options_for(saved, &options)
}

/// Keep the last calculation as the results of the options that produced it. `next` already
/// holds the new options; it takes the calculation and prior result from `before`. A project
/// whose options return to those of its kept results shows those results again.
pub(crate) fn carry_result(before: &ProjectState, next: &mut ProjectState) -> Result<()> {
    next.calculation = before.calculation.clone();
    next.prior_options_schedule_v1 = before.prior_options_schedule_v1.clone();
    if let Some(calculation) = next.calculation.take() {
        next.prior_options_schedule_v1 = Some(Box::new(PriorScheduleOptions {
            settings: before.document.settings.clone(),
            calculation,
        }));
    }
    let selected = json(&next.document.settings)?;
    if let Some(prior) = &next.prior_options_schedule_v1
        && json(&prior.settings)? == selected
    {
        next.calculation = next.prior_options_schedule_v1.take().map(|prior| prior.calculation);
    }
    Ok(())
}
