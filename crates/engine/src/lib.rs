//! Independent, bounded scheduling. No imported result dates, filesystem or clock input.
mod costs;
mod duration_types;
mod dated_costs;
mod cost_recalc;
mod earned_value;
mod earned_value_forecast;
pub use earned_value_forecast::{ForecastRow, TechniqueForecast, forecast as earned_value_forecast};
mod planned_value;
mod schedule_indicators;
pub use planned_value::calculate as baseline_planned_value;
pub use planned_value::wbs_rollup as wbs_planned_value;
pub use schedule_indicators::calculate as schedule_indicators;
mod expense_accrual;
mod finance_periods;
pub use finance_periods::store_period_performance;
pub use dated_costs::calculate as dated_resource_costs;
pub use cost_recalc::recalculate as recalculate_assignment_costs;
pub use dated_costs::calculate_with_dictionary as dated_resource_costs_in;
pub use earned_value::calculate as earned_value;
pub use expense_accrual::{planned_expense_periods, uniform_planned_expense};
mod leveling;
pub use costs::validate as validate_cost_inputs;
pub use costs::attach as attach_costs;
pub use costs::{attach_with_dictionary as attach_costs_in, validate_currencies as validate_cost_currencies};
pub use leveling::{OpenLevelingMember, preview_leveling, preview_open_leveling};
mod calendar;
pub use calendar::{working_hours_between, working_hours_between_each};
mod constraints;
pub mod compat;
mod progress;
mod relationships;
mod resource_deadline;
mod resource_preview;
mod resource_schedule;
mod resource_usage;
mod resource_distribution;
pub mod usage_range;
pub use resource_distribution::{without_distribution,basis as resource_distribution_basis,report as resource_distribution_report,usage_grid,material_usage_grid,curve_preview,curve_profile,curve_percent_per_five,usage_profile};
mod resources;
use calendar::{HORIZON_DAYS, WorkCalendar};
pub use constraints::{
    ConstraintRounding, PrimaryKind, constraint_rounding, finish_on_notice, primary_constraint,
    start_on_notice, start_on_or_after, validate_constraint_date, validate_constraint_edit,
    validate_compat_constraint_edit, ConstraintEntry, ConstraintSpec, constraint_pair,
};
pub use progress::{
    validate_progress, validate_progress_edit, validate_progress_edit_for, validate_progress_for, validate_progress_repair, validate_progress_repair_for,
    validate_progress_sequence, validate_project_progress, validate_project_progress_for,
};
pub use resource_deadline::preview_resource_deadline;
pub use resource_preview::preview_resource_windows;
pub use duration_types::{duration_after_units_edit, compat_rate, remaining_after_duration_edit};
pub use resource_usage::resource_usage;
pub use resources::{
    SCHEDULE_COMPATIBILITY_FIELD,
    calculate_schedule, calculate_schedule_at_group_finish, calculate_schedule_with_detail_assignments, calculate_with_resources,
    assignment_durations, attach_extra_assignments, fixed_duration_assignment_units, own_assignment_duration, units_fit, validate_fixed_duration_assignment, validate_resource_calculation,
    CompatLeveling, level_compat,
};
pub use resources::{LinkedScheduleMember, calculate_linked_schedule, calculate_linked_schedule_with_closed_peers, calculate_linked_schedule_with_member_options, calculate_schedule_with_closed_peers};

pub struct ScheduleOutcome {
    pub activities: Vec<ActivityResult>,
    pub updated_activities: std::collections::BTreeMap<String, sam_domain::schedule::Activity>,
    /// forward-pass finish before late-date and float calculations.
    pub forward_finish: Option<String>,
}
use sam_domain::{
    ActivityResult,
    schedule::{Hours, ProjectSnapshot, ScheduleSettings, SignedHours},
};

pub const PROFILE: &str = compat::PROFILE;

/// Raw inputs can omit the rules identifier. Persisted projects require a
/// reviewed conversion before scheduling, enforced by the document commands.
pub fn profile(_settings: &ScheduleSettings) -> &'static str {
    PROFILE
}
pub fn validate_activity_duration(kind: &str, hours: u32) -> Result<(), String> {
    match kind {
        "task_dependent" if (1..=24 * 3660).contains(&hours) => Ok(()),
        "start_milestone" | "finish_milestone" if hours == 0 => Ok(()),
        // Row 92 (the 25.12 release behaviour,): changes Activity Type among Task Dependent, Resource Dependent, Level of Effort and
        // WBS Summary, so an edit that sets one of the three keeps the activity's hours (a Level of Effort or WBS Summary holds
        // the hours of the activity it was changed from; the standard behaviour calculates its dates itself). Resource Dependent editing keeps its own
        // duration rule in `prepare_activity_type`.
        "level_of_effort" | "wbs_summary" | "resource_dependent" if hours <= 24 * 3660 => Ok(()),
        "level_of_effort" | "wbs_summary" | "resource_dependent" => Err("Duration is limited to 87840 hours".into()),
        "task_dependent" => Err("Task Dependent requires 1..87840 hours".into()),
        "start_milestone" | "finish_milestone" => {
            Err("Milestones require zero duration; enter 0 explicitly".into())
        }
        _ => Err("Unsupported activity type retained; conversion is not supported".into()),
    }
}
/// The native engine schedules whole hours. These refuse a part-hour value
/// before any `whole_hours` conversion; the rules work in minutes.
pub fn validate_duration(kind: &str, hours: Hours) -> Result<(), String> {
    let whole = hours.whole().ok_or_else(|| {
        format!("Duration {hours} h holds part of an hour; SAM's own engine schedules whole hours")
    })?;
    validate_activity_duration(kind, whole)
}
pub fn validate_lag_hours(hours: SignedHours) -> Result<(), String> {
    let whole = hours.whole().ok_or_else(|| {
        format!("Lag {hours} h holds part of an hour; SAM's own engine schedules whole hours")
    })?;
    validate_lag(whole)
}
pub(crate) trait WholeHours {
    type Int;
    /// Whole hours, after `validate_duration`/`validate_lag_hours` has passed.
    fn whole_hours(self) -> i64;
    fn whole_int(self) -> Self::Int;
}
impl WholeHours for Hours {
    type Int = u32;
    fn whole_hours(self) -> i64 {
        i64::from(self.whole_int())
    }
    fn whole_int(self) -> u32 {
        self.minutes() / 60
    }
}
impl WholeHours for SignedHours {
    type Int = i32;
    fn whole_hours(self) -> i64 {
        i64::from(self.whole_int())
    }
    fn whole_int(self) -> i32 {
        self.minutes() / 60
    }
}
pub fn validate_relationship_type(value: &str) -> Result<(), String> {
    compat::validate_relationship_type(value)
}
pub fn validate_lag(hours: i32) -> Result<(), String> {
    if i64::from(hours).abs() > HORIZON_DAYS * 24 {
        return Err("Lag exceeds the +/-87840 hour calculation horizon".into());
    }
    Ok(())
}
/// Validate only the editable weekly pattern, preserving opaque exception records.
pub fn validate_weekly_calendar(calendar: &sam_domain::schedule::Calendar) -> Result<(), String> {
    let mut weekly = calendar.clone();
    weekly.exceptions.clear();
    WorkCalendar::new(&weekly).map(|_| ())
}
/// Validate the complete supported calendar, refusing unknown exception records.
pub fn validate_calendar(calendar: &sam_domain::schedule::Calendar) -> Result<(), String> {
    WorkCalendar::new(calendar).map(|_| ())
}
/// The same date/shift parser used by calculation, for inline draft validation.
pub fn validate_dated_override(
    item: &sam_domain::schedule::DatedCalendarOverride,
) -> Result<(), String> {
    WorkCalendar::parse_override(item).map(|_| ())
}
pub fn source_hash() -> String {
    sam_domain::sha256(
        concat!(
            include_str!("lib.rs"),
            include_str!("calendar.rs"),
            include_str!("relationships.rs"),
            include_str!("progress.rs"),
            include_str!("constraints.rs"),
            include_str!("resources.rs"),
            include_str!("resource_schedule.rs"),
            include_str!("resource_usage.rs"),
            include_str!("resource_distribution.rs"),
            include_str!("../../domain/src/resource_distribution.rs"),
            include_str!("leveling.rs"),
            include_str!("../../domain/src/leveling.rs"),
            include_str!("../../domain/src/resource_usage.rs"),
            include_str!("costs.rs"),
            include_str!("dated_costs.rs"),
            include_str!("earned_value.rs"),
            include_str!("planned_value.rs"),
            include_str!("schedule_indicators.rs"),
            include_str!("compat/mod.rs"),
            include_str!("compat/constraints.rs"),
            include_str!("compat/data_date.rs"),
            include_str!("compat/driving_flag.rs"),
            include_str!("compat/expected_finish.rs"),
            include_str!("compat/external.rs"),
            include_str!("compat/external_links.rs"),
            include_str!("compat/float.rs"),
            include_str!("compat/float_paths.rs"),
            include_str!("compat/level.rs"),
            include_str!("compat/loe_wbs.rs"),
            include_str!("compat/longest_path.rs"),
            include_str!("compat/model.rs"),
            include_str!("compat/options.rs"),
            include_str!("compat/output.rs"),
            include_str!("compat/passes.rs"),
            include_str!("compat/progress.rs"),
            include_str!("compat/resource_dependent.rs"),
            include_str!("compat/setup.rs"),
            include_str!("compat/calendar.rs"),
            include_str!("../../domain/src/schedule_indicators.rs"),
            include_str!("../../domain/src/planned_value.rs"),
            include_str!("expense_accrual.rs"),
            include_str!("../../domain/src/earned_value.rs"),
            include_str!("../../domain/src/dated_costs.rs"),
            include_str!("../../domain/src/costs.rs"),
            include_str!("../../domain/src/expenses.rs"),
            include_str!("resource_preview.rs"),
            include_str!("resource_deadline.rs"),
            include_str!("resource_schedule.rs"),
            include_str!("../../domain/src/resource_deadline.rs"),
            include_str!("../../domain/src/resource_preview.rs"),
            include_str!("../../domain/src/assignments.rs"),
            include_str!("../../domain/src/workspace.rs"),
            include_str!("../../domain/src/schedule.rs"),
            include_str!("../../domain/src/conflicts.rs")
)
.as_bytes(),
)
}
/// Calculate a raw schedule without a resource directory.
pub fn calculate(p: &ProjectSnapshot, s: &ScheduleSettings) -> Result<Vec<ActivityResult>, String> {
    if p.activities.iter().any(|activity| !activity.resources.is_empty()) {
        return Err("Assignments require a resource directory".into());
    }
    Ok(compat::calculate_schedule_with_assignments(p, s, None, false)?.activities)
}

/// Sum internally calculated nonnegative decimal/fraction costs with the existing checked rational engine.
pub fn sum_exact_cost_amounts(values:&[String])->Result<String,String>{
    use resource_usage::Ratio;
    let mut total=Ratio(0,1);
    for value in values {
        let amount=if value.contains('/') {Ratio::parse(value)?}else {
            let (whole,fraction)=value.split_once('.').unwrap_or((value.as_str(),""));
            if whole.is_empty()||!whole.bytes().chain(fraction.bytes()).all(|b|b.is_ascii_digit()){return Err("Invalid exact cost amount".into());}
            let coefficient=format!("{whole}{fraction}").parse::<u128>().map_err(|_|"Exact cost rollup arithmetic range exceeded")?;
            let scale=u32::try_from(fraction.len()).map_err(|_|"Exact cost rollup arithmetic range exceeded")?;
            Ratio::new(coefficient,10u128.checked_pow(scale).ok_or("Exact cost rollup arithmetic range exceeded")?)?
        };
        total=total.add(amount)?;
    }
    Ok(total.text())
}
