//! The Schedule Options registry: one entry per stored option, one file per entry.
//!
//! An entry holds everything the commands crate says about one option, so a bundle that gives an
//! option its calculation edits its own file and no other:
//! - its admission for a project made in Sam that uses the rules (`admits`, with the verified
//!   rows that qualify the values, `rows`);
//! - its refusal for a project already on the rules (`compat_refuses`, see `schedule_options::admit`);
//! - its hook after a Schedule is staged and the log lines (notices) the hook adds (`post_schedule`).
//!
//! `ENTRIES` lists the sixteen options in the dialog's order. The order is part of the output
//! (a refusal names the options in it), so no entry moves. the project documentation says how an
//! option's entry is changed and which bundle owns which entry.
use sam_domain::schedule::ScheduleSettings;
use sam_domain::workspace::ProjectState;
use serde_json::Value;

mod admin_use_assigned_calendar_conversions;
mod automatic_scheduling;
mod critical_method;
mod critical_threshold_hours;
mod float_end_date;
mod forecast_start_during_scheduling;
mod ignore_external_relationships;
mod lag_calendar;
mod level_during_scheduling;
mod make_open_ended_critical;
mod multiple_float_paths;
mod progress_mode;
mod recalculate_assignment_costs;
mod start_to_start_lag_from;
mod total_float_method;
mod use_expected_finish;

/// What a converted project may hold for one option.
pub(crate) enum Admits {
    /// Exactly these true/false values.
    Bools(&'static [bool]),
    /// Exactly these words.
    Words(&'static [&'static str]),
    /// A whole number of hours, zero or more.
    HoursFromZero,
}

impl Admits {
    /// Whether a converted project may hold `value`. Since B33 no option is admitted only as the project
    /// holds it, so the stored value is not consulted.
    pub(crate) fn allows(&self, value: &Value) -> bool {
        match self {
            Admits::Bools(list) => value.as_bool().is_some_and(|b| list.contains(&b)),
            Admits::Words(list) => value.as_str().is_some_and(|w| list.contains(&w)),
            Admits::HoursFromZero => value.as_i64().is_some_and(|h| h >= 0),
        }
    }
}

/// named in that option's file.
pub(crate) mod rows {
    pub(crate) const SINGLE_PROJECT: &str = "SCHEDULE-001-SINGLE-PROJECT";
    pub(crate) const LONGEST_PATH: &str = "SCHEDULE-LONGEST-PATH-HEADLESS";
    // CRITICALITY qualifies its values on retained projects with a 40-hour threshold and
    // synthetic edges (the open-ended, threshold and Start Float values), not on a project made in Sam.
    pub(crate) const CRITICALITY: &str = "SCHEDULE-TOTAL-FLOAT-CRITICALITY-HEADLESS";
}

/// What a post-Schedule hook sees: the state before the Schedule was staged and the state it staged.
pub(crate) struct Staged<'a> {
    pub before: &'a ProjectState,
    pub after: &'a ProjectState,
}

/// One option's registry entry.
pub(crate) struct Entry {
    pub field: &'static str,
    pub admits: Admits,
    pub rows: &'static [&'static str],
    /// True when a project already on the rules cannot save this value of the option.
    pub compat_refuses: Option<fn(&ScheduleSettings) -> bool>,
    /// Log lines (notices) after a Schedule is staged.
    pub post_schedule: Option<fn(&Staged<'_>) -> Vec<String>>,
}

impl Entry {
    pub(crate) const fn new(field: &'static str, admits: Admits, rows: &'static [&'static str]) -> Self {
        Entry { field, admits, rows, compat_refuses: None, post_schedule: None }
    }
    pub(crate) const fn compat_refuses(mut self, refuses: fn(&ScheduleSettings) -> bool) -> Self {
        self.compat_refuses = Some(refuses);
        self
    }
    pub(crate) const fn post_schedule(mut self, hook: fn(&Staged<'_>) -> Vec<String>) -> Self {
        self.post_schedule = Some(hook);
        self
    }
}

/// The options in the dialog's order (`schedule_options::LABELS`).
pub(crate) const ENTRIES: [Entry; 16] = [
    ignore_external_relationships::ENTRY,
    make_open_ended_critical::ENTRY,
    use_expected_finish::ENTRY,
    automatic_scheduling::ENTRY,
    level_during_scheduling::ENTRY,
    recalculate_assignment_costs::ENTRY,
    progress_mode::ENTRY,
    start_to_start_lag_from::ENTRY,
    critical_method::ENTRY,
    critical_threshold_hours::ENTRY,
    float_end_date::ENTRY,
    total_float_method::ENTRY,
    lag_calendar::ENTRY,
    multiple_float_paths::ENTRY,
    admin_use_assigned_calendar_conversions::ENTRY,
    forecast_start_during_scheduling::ENTRY,
];

/// The order in which a project already on the rules names the options it cannot save.
const COMPAT_REFUSAL_ORDER: [&str; 7] = [
    "multiple_float_paths",
    "critical_method",
    "progress_mode",
    "start_to_start_lag_from",
    "total_float_method",
    "lag_calendar",
    "float_end_date",
];

/// The entry for a stored option.
pub(crate) fn entry(field: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.field == field)
}

/// The options a project already on the rules cannot save, in the dialog's words.
pub(crate) fn compat_refused(settings: &ScheduleSettings) -> Vec<&'static str> {
    COMPAT_REFUSAL_ORDER
.iter()
.filter_map(|field| entry(field).filter(|e| e.compat_refuses.is_some_and(|refuses| refuses(settings))))
.map(|e| crate::schedule_options::label_of(e.field).unwrap_or(e.field))
.collect()
}

/// The log lines every option's hook adds after a Schedule is staged, in the entries' order.
pub(crate) fn post_schedule_notices(before: &ProjectState, after: &ProjectState) -> Vec<String> {
    let staged = Staged { before, after };
    ENTRIES.iter().filter_map(|e| e.post_schedule).flat_map(|hook| hook(&staged)).collect()
}
