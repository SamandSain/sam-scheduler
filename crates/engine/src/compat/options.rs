//! Schedule Options. One entry per option: `parse` reads each option the rules accept, and
//! `validate_scheduling_options` runs each refusal. A bundle that admits an option edits its own entry.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Float {
    Finish,
    Start,
    Smallest,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LagCalendar {
    Predecessor,
    Successor,
    ProjectDefault,
    TwentyFourHour,
}
/// The options the passes read, parsed once.
#[derive(Clone, Copy)]
pub(super) struct Options {
    pub(super) retained: bool,
    pub(super) actual_dates: bool,
    /// Retained Logic from a file with both progress flags set: the forward pass and free float
    /// drop start links into started activities, as Progress Override does
    ///.
    pub(super) override_started_links: bool,
    pub(super) ss_from_early: bool,
    pub(super) float: Float,
    pub(super) lag_calendar: LagCalendar,
    /// Finish Float written as FT_Start or FT_Total, without multiple float paths: an As Late As Possible Resource
    /// Dependent activity's float is also measured from its activity-calendar placement (`float::alap_placement_float`).
    pub(super) alap_float_model: bool,
}

pub(super) fn parse(s: &ScheduleSettings) -> Result<Options> {
    let (retained, actual_dates) = progress_mode(s)?;
    let ss_from_early = start_to_start_lag_from(s)?;
    let float = total_float_method(s)?;
    let lag_calendar = lag_calendar_option(s)?;
    let override_started_links = retained && s.progress_override_flag;
    let alap_float_model = s.float_type_code.is_some() && float == Float::Finish && !s.multiple_float_paths;
    Ok(Options { retained, actual_dates, override_started_links, ss_from_early, float, lag_calendar, alap_float_model })
}

/// (Retained Logic, Actual Dates).
fn progress_mode(s: &ScheduleSettings) -> Result<(bool, bool)> {
    Ok(match s.progress_mode.as_str() {
        "retained_logic" => (true, false),
        "progress_override" => (false, false),
        // Actual Dates has separate link handling in the passes.
        "actual_dates" => (false, true),
        v => return Err(format!("Progressed-activity option {v:?} is not covered by the source rules")),
    })
}

/// True when start-to-start lag counts from the early start.
fn start_to_start_lag_from(s: &ScheduleSettings) -> Result<bool> {
    Ok(match s.start_to_start_lag_from.as_str() {
        "early_start" => true,
        "actual_start" => false,
        v => return Err(format!("Start-to-start lag option {v:?} is not covered")),
    })
}

fn total_float_method(s: &ScheduleSettings) -> Result<Float> {
    Ok(match s.total_float_method.as_str() {
        "finish_float" => Float::Finish,
        "start_float" => Float::Start,
        "smallest_of_start_and_finish" => Float::Smallest,
        v => return Err(format!("Total float option {v:?} is not covered")),
    })
}

fn lag_calendar_option(s: &ScheduleSettings) -> Result<LagCalendar> {
    Ok(match s.lag_calendar.as_str() {
        "predecessor" => LagCalendar::Predecessor,
        "successor" => LagCalendar::Successor,
        "project_default" => LagCalendar::ProjectDefault,
        "twenty_four_hour" => LagCalendar::TwentyFourHour,
        v => return Err(format!("Relationship lag calendar {v:?} is not covered")),
    })
}

/// One refusal per option, run in this order by `validate_scheduling_options`.
const REFUSALS: &[fn(&ScheduleSettings) -> Result<()>] = &[critical_method, multiple_float_paths];

pub(crate) fn validate_scheduling_options(s: &ScheduleSettings) -> Result<()> {
    if let Some(rules) = &s.calculation_rules
        && rules != RULES
    {
        return Err(format!("Calculation rules {rules:?} are not available in this build"));
    }
    if !matches!(s.float_end_date.as_str(), "each_project" | "all_projects") {
        return Err(format!("Unknown float finish scope {:?}", s.float_end_date));
    }
    parse(s)?;
    for refusal in REFUSALS {
        refusal(s)?;
    }
    Ok(())
}

fn critical_method(s: &ScheduleSettings) -> Result<()> {
    match s.critical_method.as_str() {
        "total_float" | "longest_path" => Ok(()),
        other => Err(format!("Unknown critical activity method {other:?}")),
    }
}

fn multiple_float_paths(s: &ScheduleSettings) -> Result<()> {
    if !s.multiple_float_paths {
        return Ok(());
    }
    match &s.float_paths {
        None => Err("Multiple float paths need the float path method, number of paths and ending activity chosen first".into()),
        Some(f) => f.problem().map_or(Ok(()), |p| Err(p.into())),
    }
}
