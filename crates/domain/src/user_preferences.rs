//! Per-user preferences (INTERFACE-019 part 1, STRUCTURE-014): the display settings the standard behaviour keeps under
//! Edit > User Preferences, here the Time Units, Dates and Currency groups. They change only how a stored
//! value is shown; every calculation and every stored value stays exact. One revisioned record per user:
//! standalone SAM keeps one (the one local user), the shared server one per account. Revision 0 is the
//! built-in defaults and is never stored. SAM stands alone: nothing here reads or writes or the database.
//!
//! Defaults: Hour, no decimals, label on, which is how SAM already shows a duration ("8h"), so a workspace
//! that never opens the dialog looks as before. The controls follow the 22.12 release help for User
//! Preferences (documented, not captured); decimal bounds are SAM bounds.
use crate::admin_preferences::TimePeriods;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimeUnit { Minute, Hour, Day, Week, Month, Year }

impl TimeUnit {
    pub const ALL: [TimeUnit; 6] = [Self::Minute, Self::Hour, Self::Day, Self::Week, Self::Month, Self::Year];
    pub fn word(self) -> &'static str {
        match self { Self::Minute => "Minute", Self::Hour => "Hour", Self::Day => "Day", Self::Week => "Week", Self::Month => "Month", Self::Year => "Year" }
    }
    fn index(self) -> usize { Self::ALL.iter().position(|u| *u == self).unwrap_or(1) }
    /// The next smaller unit, the standard Sub-unit (Day's is Hour); a minute has none.
    pub fn smaller(self) -> Option<TimeUnit> {
        self.index().checked_sub(1).map(|i| Self::ALL[i])
    }
    /// Day durations).
    pub fn plural(self) -> &'static str {
        match self { Self::Minute => "Minutes", Self::Hour => "Hours", Self::Day => "Days", Self::Week => "Weeks", Self::Month => "Months", Self::Year => "Years" }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DateOrder { DayMonthYear, MonthDayYear, YearMonthDay }

/// User Preferences > Time Units > Units/Time Format: units per time shown as a percentage (50%) or as
/// units/duration (4h/d, the standard default and what a record saved before this choice reads as).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnitsPerTime {
    Percentage,
    #[default]
    UnitsPerDuration,
}

impl UnitsPerTime {
    fn is_default(value: &Self) -> bool {
        *value == Self::default()
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Percentage => "Show as a percentage (50%)",
            Self::UnitsPerDuration => "Show as units/duration (4h/d)",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NegativeStyle { Minus, Parentheses }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TimeUnits {
    /// The unit durations, lags and units per time are shown in.
    pub unit: TimeUnit,
    /// Digits after the decimal point, 0 to 4 (SAM bound).
    pub decimal_places: u32,
    /// Show the unit's abbreviation (Admin Preferences > Time Periods) after the number.
    pub show_label: bool,
    /// increment", disabled while the label is not shown): whole units, then the rest in the next smaller unit, as the
    /// help's "3d6h". Absent in earlier records: off, so they show as before; stored only when on.
    #[serde(default, skip_serializing_if = "is_off")]
    pub sub_unit: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dates {
    pub order: DateOrder,
    /// Month names (Nov) instead of month numbers.
    pub month_names: bool,
    /// 2 or 4.
    pub year_digits: u32,
    pub leading_zeros: bool,
    /// One of `-`, `/`, `.`, space.
    pub separator: String,
    pub clock_24_hour: bool,
    /// Show the minutes in a time (08:30) or the hour alone (08).
    pub show_minutes: bool,
    /// Show times with dates (User Preferences > Dates > Time: 12 hour or 24 hour); off is the standard "Do not show
    /// time", which also hides the Hour field of the date popup. Absent in records saved before it existed: on.
    #[serde(default = "time_shown", skip_serializing_if = "is_time_shown")]
    pub show_time: bool,
    /// The calendar dates are shown and typed in. Absent in records saved before it existed: as the language has it.
    #[serde(default, skip_serializing_if = "DateCalendar::is_by_language")]
    pub calendar: DateCalendar,
}

/// A calendar SAM shows dates in. Projects and files hold Gregorian dates either way.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DateCalendar {
    /// Nothing chosen: the Persian calendar when SAM speaks Persian, else the Gregorian one ([`Dates::shown_in`]).
    #[default]
    Language,
    Gregorian,
    Persian,
}
impl DateCalendar {
    /// The calendar people who read `language` (its code) use.
    pub fn of(language: &str) -> Self { if language == "fa" { Self::Persian } else { Self::Gregorian } }
    pub fn is_by_language(&self) -> bool { *self == Self::Language }
    pub fn label(self) -> &'static str {
        match self { Self::Language | Self::Gregorian => "Gregorian (27-Dec-26)", Self::Persian => "Persian (1405/10/06)" }
    }
}
/// Where people write the year first, what stands between the numbers of a date: 2027/03/01 in Japanese and Chinese, 2027-03-01 in
/// Korean. SAM's sentences and reports have it from sam_lang, the same.
fn year_first(language: &str) -> Option<&'static str> {
    match language { "ja" | "zh-CN" => Some("/"), "ko" => Some("-"), _ => None }
}
impl Dates {
    /// These choices as they are shown while SAM speaks `language` (its code): a calendar nobody chose is the language's own, and so is
    /// the way its dates are written while that is untouched too.
    pub fn shown_in(&self, language: &str) -> Self {
        let mut shown = self.clone();
        if !self.calendar.is_by_language() { return shown; }
        shown.calendar = DateCalendar::Gregorian;
        let untouched = self.order == DateOrder::DayMonthYear && self.month_names && self.year_digits == 2 && self.separator == "-";
        match DateCalendar::of(language) {
            calendar if untouched => {
                shown.choose_calendar(calendar);
                if let Some(between) = year_first(language) {
                    (shown.order, shown.month_names, shown.year_digits, shown.separator) = (DateOrder::YearMonthDay, false, 4, between.into());
                }
            }
            calendar => shown.calendar = calendar,
        }
        shown
    }
    /// What is kept of a choice made while SAM speaks `language`: a calendar that is the language's own counts as nobody's choice, as long
    /// as the dates are shown the same that way ("01-Mar-27" chosen in Japanese would come back as 2027/03/01).
    pub fn kept_from(self, language: &str) -> Self {
        let free = Self { calendar: DateCalendar::Language, ..self.clone() };
        if free.shown_in(language) == self { free } else { self }
    }
    /// Choosing a calendar also sets how its dates are usually written: 1405/10/06, and SAM's 27-Dec-26. All of it can be changed after.
    pub fn choose_calendar(&mut self, calendar: DateCalendar) {
        if self.calendar == calendar { return; }
        self.calendar = calendar;
        let persian = calendar == DateCalendar::Persian;
        (self.order, self.month_names, self.year_digits) = if persian { (DateOrder::YearMonthDay, false, 4) } else { (DateOrder::DayMonthYear, true, 2) };
        self.separator = if persian { "/" } else { "-" }.into();
        self.leading_zeros = true;
    }
}

fn time_shown() -> bool {
    true
}

fn is_time_shown(shown: &bool) -> bool {
    *shown
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Currency {
    pub show_symbol: bool,
    /// Digits after the decimal point, 0 to 4 (SAM bound).
    pub decimal_places: u32,
    pub group_thousands: bool,
    /// Decimal comma (grouping then uses a period) instead of a decimal point.
    pub decimal_comma: bool,
    pub negative: NegativeStyle,
}

/// The financial-period range shown in the Finance dialog (INTERFACE-019 part 3, MAIN-18): a period is listed
/// when it overlaps the range. A blank end is open. SAM's own display setting: stored periods and calculations
/// never change, and a period outside the range stays in the project.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FinancialPeriods {
    /// First date shown, YYYY-MM-DD, or blank for no lower bound.
    #[serde(default)]
    pub from: String,
    /// Last date shown, YYYY-MM-DD, or blank for no upper bound.
    #[serde(default)]
    pub to: String,
}

fn civil_date(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !text.bytes().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) {
        return false;
    }
    let (y, m, d) = (text[..4].parse::<i32>().unwrap_or(0), text[5..7].parse::<u32>().unwrap_or(0), text[8..].parse::<u32>().unwrap_or(0));
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m { 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31, 4 | 6 | 9 | 11 => 30, 2 => if leap { 29 } else { 28 }, _ => return false };
    (1900..=2200).contains(&y) && (1..=days).contains(&d)
}

impl FinancialPeriods {
    pub fn validate(&self) -> Result<(), String> {
        for (label, v) in [("From", &self.from), ("To", &self.to)] {
            if !v.is_empty() && !civil_date(v) {
                return Err(format!("Financial Periods: {label} must be a real date as YYYY-MM-DD, or blank."));
            }
        }
        if !self.from.is_empty() && !self.to.is_empty() && self.from > self.to {
            return Err("Financial Periods: From must not be after To.".into());
        }
        Ok(())
    }

    /// Whether a period whose inclusive dates are `start` to `end` (YYYY-MM-DD) is inside the range. A period whose
    /// dates cannot be compared is shown, never hidden.
    pub fn shows(&self, start: &str, end: &str) -> bool {
        if !civil_date(start) || !civil_date(end) { return true; }
        (self.from.is_empty() || end >= self.from.as_str()) && (self.to.is_empty() || start <= self.to.as_str())
    }

    pub fn is_open(&self) -> bool { self.from.is_empty() && self.to.is_empty() }

    pub fn words(&self) -> String {
        match (self.from.is_empty(), self.to.is_empty()) {
            (true, true) => "all periods".into(),
            (false, true) => format!("periods ending on or after {}", self.from),
            (true, false) => format!("periods starting on or before {}", self.to),
            (false, false) => format!("periods overlapping {} to {}", self.from, self.to),
        }
    }
}
/// The Assistance group (ACTIVITIES-017): whether Add Activity opens the New Activity wizard.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Assistance {
    /// wizard again, choose Edit, User Preferences, Assistance tab"): Add opens the New Activity wizard. A user with no
    /// saved choice (no record, or a record saved before this group or field) reads on; a saved record keeps the
    /// value it stored, so a stored off stays off. Always written, so every saved record holds the user's choice.
    #[serde(default = "on")]
    pub use_new_activity_wizard: bool,
    #[serde(default, skip_serializing_if = "is_off")]
    pub warn_out_of_sequence: bool,
}

impl Default for Assistance {
    fn default() -> Self { Assistance { use_new_activity_wizard: true, warn_out_of_sequence: false } }
}

fn is_off(value: &bool) -> bool { !*value }

/// The Application group (ACTIVITIES-018): how Edit > Dissolve treats the lags of the links it replaces, and (UI-01,
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Application {
    /// On: a reconnecting link carries the sum of the two lags it replaces. Off (the default): its lag is zero.
    #[serde(default)]
    pub retain_lag_on_dissolve: bool,
    /// N33 Large text data fields (the 25.10 release name; 25.6 "load large data on demand"): on, a shared server opens this
    /// account's projects with notebook and feedback text deferred (N32, `project_payload::defer`). No effect on a
    /// standalone workspace. The standard label, default, settings location and stored form are unverified (25.12 receipt).
    #[serde(default, skip_serializing_if = "is_off")]
    pub defer_large_text: bool,
    /// The 25.12 release Startup Filters > Load the following data on demand > Resource and role summaries. A
    /// stored choice only: SAM computes summaries when asked either way. Off by default; stored only when on.
    #[serde(default, skip_serializing_if = "is_off")]
    pub defer_resource_summaries: bool,
    /// The 25.12 release Startup Filters > Restrict Projects and Tracking views to summary data. A stored choice
    /// only. Off by default; stored only when on.
    #[serde(default, skip_serializing_if = "is_off")]
    pub restrict_to_summary_data: bool,
    /// On (the default, and what a record saved before this field reads as): the Welcome window opens at startup.
    /// Stored only when off, so earlier records keep their bytes. From the standard help ("Show the Welcome Dialog at
    /// Startup"), to be confirmed by the interface inventory.
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub show_welcome: bool,
    /// The standard Application Startup Window.
    /// SAM shows it when the first project of a session opens, where the standard behaviour shows it with the projects it reopens.
    #[serde(default, skip_serializing_if = "StartupWindow::is_default")]
    pub startup_window: StartupWindow,
    /// Grouping and Sorting > Labels on grouping bands: Show ID/Code (on by default; stored only when off).
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub band_ids: bool,
    /// Grouping and Sorting > Labels on grouping bands: Show Name/Description (on by default; stored only when off).
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub band_names: bool,
    /// Codes > Specify how to display code values: off is the standard Code Value (the default), on its Description.
    #[serde(default, skip_serializing_if = "is_off")]
    pub code_descriptions: bool,
    /// state), on is "View all data (No Filter)". Order: Resources, Roles, OBS, Activity Codes, Cost Accounts. Kept.
    #[serde(default, skip_serializing_if = "is_no_filter")]
    pub view_all: [bool; 5],
}

fn is_no_filter(value: &[bool; 5]) -> bool { !value.iter().any(|v| *v) }

/// The data types of the Startup Filters rows, in the standard order.
pub const STARTUP_FILTER_ROWS: [&str; 5] = ["Resources", "Roles", "OBS", "Activity Codes", "Cost Accounts"];

/// User Preferences > Application > Application Startup Window: the window shown each time the module opens. The
/// list is the 25.12 release's in its order.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartupWindow {
    None,
    #[default]
    Activities,
    ProjectIssues,
    ProjectThresholds,
    Projects,
    Reports,
    ResourceAssignments,
    Resources,
    Risks,
    Tracking,
    Wbs,
    WpsDocs,
}

impl StartupWindow {
    pub const ALL: [StartupWindow; 12] = [
        Self::None, Self::Activities, Self::ProjectIssues, Self::ProjectThresholds, Self::Projects, Self::Reports,
        Self::ResourceAssignments, Self::Resources, Self::Risks, Self::Tracking, Self::Wbs, Self::WpsDocs,
    ];
    fn is_default(value: &Self) -> bool {
        *value == Self::default()
    }
    /// The standard words.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "<None>",
            Self::Activities => "Activities",
            Self::ProjectIssues => "Project Issues",
            Self::ProjectThresholds => "Project Thresholds",
            Self::Projects => "Projects",
            Self::Reports => "Reports",
            Self::ResourceAssignments => "Resource Assignments",
            Self::Resources => "Resources",
            Self::Risks => "Risks",
            Self::Tracking => "Tracking",
            Self::Wbs => "WBS",
            Self::WpsDocs => "WPs & Docs",
        }
    }
}

/// User Preferences > Resource Analysis > All Projects: which projects remaining values include.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisProjects {
    /// "All closed projects (except what-if projects)", the standard default.
    #[default]
    AllClosed,
    /// "All closed projects with a leveling priority" equal to or higher than `leveling_priority`.
    ClosedWithPriority,
    /// "Opened projects only".
    OpenedOnly,
}

/// User Preferences > Resource Analysis > Time-Distributed Data: the dates remaining values are spread on.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RemainingDates {
    #[default]
    RemainingEarly,
    Forecast,
}

/// User Preferences > Resource Analysis > Interval for time-distributed resource calculations (the standard list: Hour,
/// Day, Week, Month; Day by default).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisInterval {
    Hour,
    #[default]
    Day,
    Week,
    Month,
}

impl AnalysisInterval {
    pub const ALL: [AnalysisInterval; 4] = [Self::Hour, Self::Day, Self::Week, Self::Month];
    pub fn word(self) -> &'static str {
        match self { Self::Hour => "Hour", Self::Day => "Day", Self::Week => "Week", Self::Month => "Month" }
    }
}

/// User Preferences > Resource Analysis, beside the role limit source SAM already kept. Absent in
/// earlier records: The standard defaults (all closed projects except what-if, priority 1, remaining early dates, Day). The standard
/// Exclude inactive resources is the role limit source (RoleLimitSource::ActivePrimaryResources).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceAnalysis {
    #[serde(default)]
    pub projects: AnalysisProjects,
    /// 1 (highest) to 100, used with `ClosedWithPriority`.
    #[serde(default = "first_priority")]
    pub leveling_priority: u32,
    #[serde(default)]
    pub remaining_dates: RemainingDates,
    #[serde(default)]
    pub interval: AnalysisInterval,
}

fn first_priority() -> u32 { 1 }

impl Default for ResourceAnalysis {
    fn default() -> Self {
        Self { projects: AnalysisProjects::default(), leveling_priority: 1, remaining_dates: RemainingDates::default(), interval: AnalysisInterval::default() }
    }
}

impl ResourceAnalysis {
    fn is_default(value: &Self) -> bool {
        *value == Self::default()
    }
}

/// Role Profile Options: how a usage profile of a role is
/// opened and drawn. SAM's own set of choices, kept per user and changed only through Preview and Commit; the role limit
/// itself still follows `Settings::role_limit_source`. Absent in earlier records: the defaults below.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RoleProfileOptions {
    /// Draw the role's limit as a line over the bars.
    #[serde(default = "on")]
    pub show_limit: bool,
    /// Mark the buckets whose demand is above the limit.
    #[serde(default = "on")]
    pub mark_over_limit: bool,
    /// Draw the running total as a line.
    #[serde(default)]
    pub show_cumulative: bool,
    /// Units the profile opens with.
    #[serde(default = "first_measure")]
    pub measure: crate::usage_profile::Measure,
    /// Timescale the profile opens with.
    #[serde(default = "first_scale")]
    pub timescale: crate::usage_grid::Timescale,
}

fn first_measure() -> crate::usage_profile::Measure { crate::usage_profile::Measure::Remaining }
fn first_scale() -> crate::usage_grid::Timescale { crate::usage_grid::Timescale::Week }

impl Default for RoleProfileOptions {
    fn default() -> Self {
        Self { show_limit: true, mark_over_limit: true, show_cumulative: false, measure: first_measure(), timescale: first_scale() }
    }
}

impl RoleProfileOptions {
    fn is_default(value: &Self) -> bool {
        *value == Self::default()
    }

    /// The same options in plain words, for the review lines.
    pub fn words(&self) -> String {
        let yes = |b: bool| if b { "on" } else { "off" };
        format!("limit line {}, over-limit marks {}, running total {}, {} units by {}",
            yes(self.show_limit), yes(self.mark_over_limit), yes(self.show_cumulative), self.measure.name(), self.timescale.name())
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoleLimitSource {
    #[default]
    Dictionary,
    /// so a record that chose it keeps its meaning.
    ActivePrimaryResources,
    /// The calculated primary resources' limit counting inactive resources too, the standard "Exclude inactive resources" off
    ///.
    AllPrimaryResources,
}

impl RoleLimitSource {
    fn is_default(value: &Self) -> bool {
        *value == Self::default()
    }

    pub fn label(self) -> &'static str {
        match self {
            // The standard words.
            Self::Dictionary => "Custom role limit",
            Self::ActivePrimaryResources => "Calculated primary resources' limit, excluding inactive resources",
            Self::AllPrimaryResources => "Calculated primary resources' limit",
        }
    }

    /// Whether the limit is calculated from the roles' primary resources (either "Exclude inactive resources" state).
    pub fn calculated(self) -> bool {
        self != Self::Dictionary
    }
}

impl Default for Application {
    fn default() -> Self {
        Self {
            retain_lag_on_dissolve: false, defer_large_text: false, defer_resource_summaries: false, restrict_to_summary_data: false, show_welcome: true,
            startup_window: StartupWindow::default(), band_ids: true, band_names: true, code_descriptions: false,
            view_all: [false; 5],
        }
    }
}

fn on() -> bool { true }
fn is_on(value: &bool) -> bool { *value }

/// What happens to the existing assignments of an activity when a resource or role is added to it or removed
/// from it (User Preferences > Calculations > Resource Assignments).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentRecalc {
    /// Units, Duration and Units/Time of the existing assignments stay as they are (SAM's behaviour before this group).
    #[default]
    Preserve,
    /// The existing assignments are recalculated from the activity Duration Type.
    Recalculate,
}

/// Which assignment's Units/Time and overtime factor a replacement resource takes (Assignment Staffing).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReplaceBasis {
    /// The replaced assignment's own (SAM's behaviour before this group).
    Current,
    /// The new resource's.
    NewResource,
    #[default]
    Prompt,
}

/// Which price/unit prices an assignment that has both a resource and a role (Assignment Staffing).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PriceSource {
    Resource,
    Role,
    /// Ask each time: the request must carry the choice. The 25.12 release's default.
    #[default]
    Prompt,
}

/// The Calculations group (RES-16): The 22.12 release "Select calculation options for resource and role assignments".
/// Defaults are the 25.12 release's. A record saved with a
/// choice keeps it; a record saved before this group reads the defaults. SAM reads the two staffing choices only to
/// show and store them (a replacement or a shared assignment names its basis in its own request), so the defaults
/// change no calculation.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Calculations {
    #[serde(default)]
    pub resource_assignments: AssignmentRecalc,
    #[serde(default)]
    pub replace_resource: ReplaceBasis,
    #[serde(default)]
    pub price_per_unit: PriceSource,
}

impl AssignmentRecalc {
    pub fn words(self) -> &'static str {
        match self {
            Self::Preserve => "Preserve the Units, Duration, and Units/Time for existing assignments",
            Self::Recalculate => "Recalculate the Units, Duration, and Units/Time for existing assignments based on the activity Duration Type",
        }
    }
}
/// The 25.12 release's words.
impl ReplaceBasis {
    pub fn words(self) -> &'static str {
        match self {
            Self::NewResource => "Always use the new resource's Units per Time and Overtime factor",
            Self::Current => "Always use current assignment's Units per Time and Overtime factor",
            Self::Prompt => "Ask me to select each time I assign",
        }
    }
}
impl PriceSource {
    pub fn words(self) -> &'static str {
        match self {
            Self::Resource => "Always use resource's Price per Unit",
            Self::Role => "Always use role's Price per Unit",
            Self::Prompt => "Ask me to select each time I assign",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The standard Units Format (User Preferences > Time Units): how units are shown. Before the 25.12 release's separate Duration
    /// Format it served durations too, and still does when `duration_format` is absent.
    pub time_units: TimeUnits,
    /// The 25.12 release's Duration Format, kept apart from the Units Format. Absent in
    /// every record saved before the split: durations then keep following `time_units`, so an existing record reads
    /// and shows exactly as before (the migration is this default). Stored only once chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_format: Option<TimeUnits>,
    /// The standard Units/Time Format; absent in earlier records: units/duration.
    #[serde(default, skip_serializing_if = "UnitsPerTime::is_default")]
    pub units_per_time: UnitsPerTime,
    pub dates: Dates,
    pub currency: Currency,
    /// Absent in a record saved before INTERFACE-019 part 3: the range is then open.
    #[serde(default)]
    pub financial_periods: FinancialPeriods,
    /// Absent in preferences saved before this group existed: read as the defaults.
    #[serde(default)]
    pub application: Application,
    /// Absent in preferences saved before this group existed: read as the standard defaults.
    #[serde(default)]
    pub assistance: Assistance,
    /// Absent in preferences saved before RES-16: read as the defaults.
    #[serde(default)]
    pub calculations: Calculations,
    #[serde(default, skip_serializing_if = "crate::baselines::MatchMode::is_default")]
    pub baseline_match: crate::baselines::MatchMode,
    #[serde(default, skip_serializing_if = "RoleLimitSource::is_default")]
    pub role_limit_source: RoleLimitSource,
    /// The standard other Resource Analysis choices; absent: The standard defaults.
    #[serde(default, skip_serializing_if = "ResourceAnalysis::is_default")]
    pub resource_analysis: ResourceAnalysis,
    /// Role Profile Options; absent: the defaults.
    #[serde(default, skip_serializing_if = "RoleProfileOptions::is_default")]
    pub role_profile: RoleProfileOptions,
    /// The standard User Preferences > E-Mail tab: settings only, kept with the other preferences. Nothing here sends
    /// mail; absent: e-mail off.
    #[serde(default, skip_serializing_if = "EmailPrefs::is_default")]
    pub email: EmailPrefs,
}

/// The E-Mail tab's choices: the same fields as the shared server's E-Mail Settings (crate::mail_settings), without a
/// password (SAM keeps secrets out of the preference document; the server's E-Mail Settings window holds the write-only
/// password). Reading and writing these never connects to a mail server.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EmailPrefs {
    pub protocol: crate::mail_settings::Protocol,
    pub sender: String,
    pub smtp_host: String,
    pub port: u32,
    pub security: crate::mail_settings::Security,
    pub username: String,
}

impl Default for EmailPrefs {
    fn default() -> Self {
        let d = crate::mail_settings::Settings::default();
        EmailPrefs { protocol: d.protocol, sender: d.sender, smtp_host: d.smtp_host, port: d.port, security: d.security, username: d.username }
    }
}

impl EmailPrefs {
    pub fn is_default(&self) -> bool { *self == Self::default() }
    fn as_mail(&self) -> crate::mail_settings::Settings {
        crate::mail_settings::Settings {
            protocol: self.protocol, sender: self.sender.clone(), smtp_host: self.smtp_host.clone(),
            port: self.port, security: self.security, username: self.username.clone(),
        }
    }
    pub fn validate(&self) -> Result<(), String> { self.as_mail().validate() }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub revision: i64,
    pub settings: Settings,
}

/// A reviewed save: the revision the user last saw and the complete new settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub settings: Settings,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // User Preferences > Time Units), and with both labels off: the same capture's Samples read "41" and "10"
            // "126.00". New users and workspaces with no saved record read this; a saved record
            // keeps what it stored (a record without `duration_format` still follows `time_units`).
            time_units: TimeUnits { unit: TimeUnit::Hour, decimal_places: 0, show_label: false, sub_unit: false },
            duration_format: Some(OWN_DURATIONS),
            units_per_time: UnitsPerTime::default(),
            dates: Dates {
                // The standard factory date look, dd-Mon-yy with Do not show time (4-digit year off; time off): The 25.12 release
                // standalone database made from the standard template.
                order: DateOrder::DayMonthYear, month_names: true, year_digits: 2, leading_zeros: true,
                separator: "-".into(), clock_24_hour: true, show_minutes: true, show_time: false, calendar: DateCalendar::Language
            },
            currency: Currency {
                show_symbol: true, decimal_places: 2, group_thousands: true, decimal_comma: false, negative: NegativeStyle::Minus,
            },
            financial_periods: FinancialPeriods::default(),
            application: Application::default(),
            assistance: Assistance::default(),
            calculations: Calculations::default(),
            baseline_match: Default::default(),
            role_limit_source: RoleLimitSource::default(),
            resource_analysis: ResourceAnalysis::default(),
            role_profile: RoleProfileOptions::default(),
            email: EmailPrefs::default(),
        }
    }
}

impl Default for Preferences {
    fn default() -> Self { Preferences { revision: 0, settings: Settings::default() } }
}

/// How SAM shows durations until a person chooses another format.
pub const OWN_DURATIONS: TimeUnits = TimeUnits { unit: TimeUnit::Day, decimal_places: 0, show_label: false, sub_unit: false };

pub const SEPARATORS: [&str; 4] = ["-", "/", ".", " "];

impl Settings {
    /// The format durations, lags and floats are shown and typed in: The 25.12 release's Duration Format, else (a record
    /// saved before the split) the one Time Units format.
    pub fn durations(&self) -> &TimeUnits {
        self.duration_format.as_ref().unwrap_or(&self.time_units)
    }

    pub fn requires_review(&self, next: &Self) -> bool {
        self.assistance.warn_out_of_sequence != next.assistance.warn_out_of_sequence
            || self.baseline_match != next.baseline_match
            || self.role_limit_source != next.role_limit_source
            || self.role_profile != next.role_profile
            || self.application.defer_large_text != next.application.defer_large_text
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.time_units.decimal_places > 4 || self.durations().decimal_places > 4 {
            return Err("Time Units: digits after the decimal point must be between 0 and 4.".into());
        }
        if !matches!(self.dates.year_digits, 2 | 4) {
            return Err("Dates: the year must have 2 or 4 digits.".into());
        }
        if !SEPARATORS.contains(&self.dates.separator.as_str()) {
            return Err("Dates: the separator must be -, /, . or a space.".into());
        }
        if self.currency.decimal_places > 4 {
            return Err("Currency: digits after the decimal point must be between 0 and 4.".into());
        }
        self.financial_periods.validate()?;
        self.email.validate()?;
        if !(1..=100).contains(&self.resource_analysis.leveling_priority) {
            return Err("Resource Analysis: the leveling priority must be between 1 and 100.".into());
        }
        Ok(())
    }

    /// Plain-words lines naming each setting that differs from `before`.
    pub fn lines_against(&self, before: &Settings) -> Vec<String> {
        let mut lines = Vec::new();
        let mut note = |label: &str, old: String, new: String| {
            if old != new { lines.push(format!("{label}: \"{old}\" becomes \"{new}\".")); }
        };
        let yes = |b: bool| if b { "on" } else { "off" }.to_string();
        let (a, b) = (&before.time_units, &self.time_units);
        note("Time Units > Units Format > Unit", a.unit.word().into(), b.unit.word().into());
        note("Time Units > Units Format > Decimals", a.decimal_places.to_string(), b.decimal_places.to_string());
        note("Time Units > Units Format > Show Unit label", yes(a.show_label), yes(b.show_label));
        note("Time Units > Units Format > Sub-unit", yes(a.sub_unit), yes(b.sub_unit));
        let (a, b) = (before.durations(), self.durations());
        note("Time Units > Duration Format > Unit", a.unit.word().into(), b.unit.word().into());
        note("Time Units > Duration Format > Decimals", a.decimal_places.to_string(), b.decimal_places.to_string());
        note("Time Units > Duration Format > Show Duration label", yes(a.show_label), yes(b.show_label));
        note("Time Units > Duration Format > Sub-unit", yes(a.sub_unit), yes(b.sub_unit));
        note("Time Units > Units/Time Format", before.units_per_time.label().into(), self.units_per_time.label().into());
        let (a, b) = (&before.dates, &self.dates);
        note("Dates > Order", format!("{:?}", a.order), format!("{:?}", b.order));
        note("Dates > Month names", yes(a.month_names), yes(b.month_names));
        note("Dates > Year digits", a.year_digits.to_string(), b.year_digits.to_string());
        note("Dates > Leading zeros", yes(a.leading_zeros), yes(b.leading_zeros));
        note("Dates > Separator", a.separator.clone(), b.separator.clone());
        note("Dates > 24-hour clock", yes(a.clock_24_hour), yes(b.clock_24_hour));
        note("Dates > Show time", yes(a.show_time), yes(b.show_time));
        note("Dates > Show minutes", yes(a.show_minutes), yes(b.show_minutes));
        let (a, b) = (&before.currency, &self.currency);
        note("Currency > Show symbol", yes(a.show_symbol), yes(b.show_symbol));
        note("Currency > Digits after decimal", a.decimal_places.to_string(), b.decimal_places.to_string());
        note("Currency > Group thousands", yes(a.group_thousands), yes(b.group_thousands));
        note("Currency > Decimal comma", yes(a.decimal_comma), yes(b.decimal_comma));
        note("Currency > Negative amounts", format!("{:?}", a.negative), format!("{:?}", b.negative));
        let (a, b) = (&before.financial_periods, &self.financial_periods);
        note("Financial Periods > From", a.from.clone(), b.from.clone());
        note("Financial Periods > To", a.to.clone(), b.to.clone());
        note("Calculations > Dissolving Activities > Retain Lag", yes(before.application.retain_lag_on_dissolve), yes(self.application.retain_lag_on_dissolve));
        note("Application > Large text data fields on demand", yes(before.application.defer_large_text), yes(self.application.defer_large_text));
        note("Startup Filters > Resource and role summaries on demand", yes(before.application.defer_resource_summaries), yes(self.application.defer_resource_summaries));
        note("Startup Filters > Restrict Projects and Tracking views to summary data", yes(before.application.restrict_to_summary_data), yes(self.application.restrict_to_summary_data));
        let (a, b) = (&before.application, &self.application);
        note("Application > Application Startup Window", a.startup_window.label().into(), b.startup_window.label().into());
        note("Application > Show the Welcome dialog at startup", yes(a.show_welcome), yes(b.show_welcome));
        note("Application > Grouping and Sorting > Show ID/Code", yes(a.band_ids), yes(b.band_ids));
        note("Application > Grouping and Sorting > Show Name/Description", yes(a.band_names), yes(b.band_names));
        let code = |d: bool| if d { "Description" } else { "Code Value" }.to_string();
        note("Application > Codes", code(a.code_descriptions), code(b.code_descriptions));
        for (i, row) in STARTUP_FILTER_ROWS.iter().enumerate() {
            let word = |v: bool| if v { "View all data (No Filter)" } else { "Current project data only" }.to_string();
            note(&format!("Startup Filters > {row}"), word(a.view_all[i]), word(b.view_all[i]));
        }
        note("Resource Analysis > Role limits", before.role_limit_source.label().into(), self.role_limit_source.label().into());
        let (a, b) = (&before.resource_analysis, &self.resource_analysis);
        let projects = |r: &ResourceAnalysis| match r.projects {
            AnalysisProjects::AllClosed => "All closed projects (except what-if projects)".to_string(),
            AnalysisProjects::ClosedWithPriority => format!("All closed projects with a leveling priority equal/higher than {}", r.leveling_priority),
            AnalysisProjects::OpenedOnly => "Opened projects only".to_string(),
        };
        note("Resource Analysis > All Projects", projects(a), projects(b));
        let dates = |d: RemainingDates| if d == RemainingDates::Forecast { "Forecast dates" } else { "Remaining Early dates" }.to_string();
        note("Resource Analysis > Time-Distributed Data", dates(a.remaining_dates), dates(b.remaining_dates));
        note("Resource Analysis > Interval for time-distributed resource calculations", a.interval.word().into(), b.interval.word().into());
        note("Assistance > Use New Activity Wizard", yes(before.assistance.use_new_activity_wizard), yes(self.assistance.use_new_activity_wizard));
        note("Assistance > Warn about out-of-sequence activities", yes(before.assistance.warn_out_of_sequence), yes(self.assistance.warn_out_of_sequence));
        let (a, b) = (&before.calculations, &self.calculations);
        note("Calculations > Resource assignments", a.resource_assignments.words().into(), b.resource_assignments.words().into());
        note("Calculations > Assigning a resource to an existing activity assignment", a.replace_resource.words().into(), b.replace_resource.words().into());
        note("Calculations > A resource and role sharing an activity assignment", a.price_per_unit.words().into(), b.price_per_unit.words().into());
        note("Role Profile Options", before.role_profile.words(), self.role_profile.words());
        note("Calculations > Match baseline activities by", before.baseline_match.label().into(), self.baseline_match.label().into());
        lines.extend(self.email.as_mail().lines_against(&before.email.as_mail()));
        lines
    }
}

impl Preferences {
    /// What a Change would do. A Change that matches what is saved is not an error here: it previews with no
    /// lines and the saved preferences, and the save (`approved`) still refuses it, so no revision is ever added for it.
    pub fn preview(&self, change: &Change) -> Result<Preview, String> {
        if change.expected_revision == self.revision && change.settings.validate().is_ok() && change.settings.lines_against(&self.settings).is_empty() {
            let lines: Vec<String> = Vec::new();
            let bytes = serde_json::to_vec(&("sam-user-preferences-v1", self, self, &lines)).map_err(|error| error.to_string())?;
            return Ok(Preview { preferences: self.clone(), lines, next: Some("Nothing changes in User Preferences. There is nothing to save and nothing to approve. Nothing was saved.".into()), preview_sha256: crate::sha256(&bytes) });
        }
        self.staged(change)
    }

    fn staged(&self, change: &Change) -> Result<Preview, String> {
        let (preferences, lines) = self.apply(change)?;
        let bytes = serde_json::to_vec(&("sam-user-preferences-v1", self, &preferences, &lines))
.map_err(|error| error.to_string())?;
        Ok(Preview { preferences, lines, next: None, preview_sha256: crate::sha256(&bytes) })
    }

    /// Legacy saves may update display choices. The assistance warning requires a bound review.
    pub fn approved(&self, change: &Change, approval: Option<&str>) -> Result<Preview, String> {
        let preview = self.staged(change)?;
        match approval {
            Some(hash) if hash == preview.preview_sha256 => Ok(preview),
            Some(_) => Err("User Preferences preview mismatch. Nothing was saved.".into()),
            None if self.settings.baseline_match != change.settings.baseline_match => {
                Err("Changing baseline matching requires Preview and Commit. Nothing was saved.".into())
            }
            None if self.settings.assistance.warn_out_of_sequence != change.settings.assistance.warn_out_of_sequence => {
                Err("Changing the out-of-sequence warning requires Preview and Commit. Nothing was saved.".into())
            }
            None if self.settings.requires_review(&change.settings) => {
                Err("This User Preferences change requires Preview and Commit. Nothing was saved.".into())
            }
            None => Ok(preview),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 { return Err("The preferences revision must not be negative.".into()); }
        self.settings.validate()
    }

    /// The preferences after a Change: refused when the revision moved, the settings are invalid or nothing changes.
    /// Returns the new record and the plain-words lines.
    pub fn apply(&self, change: &Change) -> Result<(Preferences, Vec<String>), String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "Your preferences changed (now revision {}). Read them again. Nothing was saved.", self.revision));
        }
        change.settings.validate().map_err(|e| format!("{e} Nothing was saved."))?;
        let lines = change.settings.lines_against(&self.settings);
        if lines.is_empty() {
            return Err("Nothing changed. Nothing was saved.".into());
        }
        Ok((Preferences { revision: self.revision + 1, settings: change.settings.clone() }, lines))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    pub preferences: Preferences,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

/// Minutes in each time unit and the label of each, in `TimeUnit::ALL` order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitScale {
    pub minutes: [i64; 6],
    pub labels: [String; 6],
}

impl UnitScale {
    /// The conversion factors saved in Admin Preferences > Time Periods (tenths of an hour) and their abbreviations.
    pub fn from_admin(t: &TimePeriods) -> Self {
        UnitScale {
            minutes: [
                1, 60, i64::from(t.hours_per_day_tenths) * 6, i64::from(t.hours_per_week_tenths) * 6,
                i64::from(t.hours_per_month_tenths) * 6, i64::from(t.hours_per_year_tenths) * 6,
            ],
            labels: [
                t.minutes_abbreviation.clone(), t.hours_abbreviation.clone(), t.days_abbreviation.clone(),
                t.weeks_abbreviation.clone(), t.months_abbreviation.clone(), t.years_abbreviation.clone(),
            ],
        }
    }
    pub fn day_minutes(&self) -> Option<i64> {
        self.minutes.get(TimeUnit::Day.index()).copied()
    }
    /// The factors of one calendar (minutes in a day, week, month and year) with the administrative labels.
    pub fn with_calendar(&self, day: i64, week: i64, month: i64, year: i64) -> Self {
        let mut next = self.clone();
        next.minutes = [1, 60, day, week, month, year];
        next
    }
}

/// A duration in minutes shown in the user's unit, exactly (integer arithmetic, half rounded up in size).
pub fn format_duration(minutes: i64, scale: &UnitScale, units: &TimeUnits) -> Result<String, String> {
    format_minutes_ratio(i128::from(minutes), 1, scale, units)
}

/// `a / b` rounded half up, for `a >= 0` and `b > 0`.
fn round_half_up(a: i128, b: i128) -> i128 {
    (a * 2 + b) / (2 * b)
}

/// `scaled / 10^places` as text with exactly `places` decimals.
fn fixed(scaled: i128, places: u32) -> String {
    let power = 10i128.pow(places);
    let mut text = (scaled / power).to_string();
    if places > 0 {
        text.push('.');
        text.push_str(&format!("{:0width$}", scaled % power, width = places as usize));
    }
    text
}

/// An exact quantity of `num / den` minutes in the user's unit: decimals rounded half up in size, the label when
/// chosen, and with the standard Sub-unit (label shown) whole units then the rest in the next smaller unit ("3d6h"; a zero
/// rest is left out, and less than one whole unit shows the rest alone).
fn format_minutes_ratio(num: i128, den: i128, scale: &UnitScale, units: &TimeUnits) -> Result<String, String> {
    let index = units.unit.index();
    let factor = i128::from(scale.minutes[index]);
    if factor <= 0 || den <= 0 { return Err("A time unit's conversion factor must be positive.".into()); }
    let places = units.decimal_places.min(4);
    let power = 10i128.pow(places);
    let size = num.checked_abs().ok_or("The value is too large to show.")?;
    let sign = |zero: bool| if num < 0 && !zero { "-" } else { "" };
    if units.sub_unit && units.show_label && index > 0 {
        let small = index - 1;
        let small_factor = i128::from(scale.minutes[small]);
        if small_factor <= 0 { return Err("A time unit's conversion factor must be positive.".into()); }
        // The whole value in the sub-unit's decimals, so a rest that rounds up to a whole unit carries into it.
        let total = round_half_up(size.checked_mul(power).ok_or("The value is too large to show.")?, den * small_factor);
        let whole = total * small_factor / (factor * power);
        let rest = round_half_up(total * small_factor - whole * factor * power, small_factor);
        let (big, little) = (&scale.labels[index], &scale.labels[small]);
        let body = match (whole, rest) {
            (0, 0) => format!("0{big}"),
            (0, r) => format!("{}{little}", fixed(r, places)),
            (w, 0) => format!("{w}{big}"),
            (w, r) => format!("{w}{big}{}{little}", fixed(r, places)),
        };
        return Ok(format!("{}{body}", sign(whole == 0 && rest == 0)));
    }
    let scaled = round_half_up(size.checked_mul(power).ok_or("The value is too large to show.")?, den * factor);
    let mut text = format!("{}{}", sign(scaled == 0), fixed(scaled, places));
    if units.show_label { text.push_str(&scale.labels[index]); }
    Ok(text)
}

/// Exact hours text, as SAM stores assignment units ("12.500", "0018.2500", or a reduced fraction "25/32"), read as
/// `num / den` hours.
fn hours_ratio(text: &str) -> Result<(i128, i128), String> {
    let t = text.trim();
    let bad = || format!("\"{t}\" is not an exact number of hours.");
    let (negative, body) = t.strip_prefix('-').map_or((false, t), |rest| (true, rest));
    let (num, den) = if let Some((n, d)) = body.split_once('/') {
        let n: i128 = n.trim().parse().map_err(|_| bad())?;
        let d: i128 = d.trim().parse().map_err(|_| bad())?;
        if d <= 0 || n < 0 { return Err(bad()); }
        (n, d)
    } else {
        let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if (whole.is_empty() && fraction.is_empty()) || !digits(whole) || !digits(fraction) || whole.len() + fraction.len() > 30 {
            return Err(bad());
        }
        let n: i128 = format!("{whole}{fraction}").parse().map_err(|_| bad())?;
        (n, 10i128.pow(fraction.len() as u32))
    };
    Ok((if negative { -num } else { num }, den))
}

/// Assignment units (exact decimal hours, as stored) shown in the standard Units Format (User Preferences > Time Units),
/// exactly: "15.2500" is "15h" with the standard 0 decimals, "15.25h" with 2, "1.91d" in days of 8 hours.
pub fn format_units(hours: &str, scale: &UnitScale, units: &TimeUnits) -> Result<String, String> {
    let (num, den) = hours_ratio(hours)?;
    format_minutes_ratio(num.checked_mul(60).ok_or("The value is too large to show.")?, den, scale, units)
}

/// Assignment units as an editor shows them: in the Units Format's unit with its label and every digit, so they read
/// back exactly; hours when the unit cannot hold them exactly (a 7.5-hour day and 1h).
pub fn units_for_edit(hours: &str, scale: &UnitScale, units: &TimeUnits) -> Result<String, String> {
    let (num, den) = hours_ratio(hours)?;
    let index = units.unit.index();
    let label = |i: usize| scale.labels[i].clone();
    let exact = |num: i128, den: i128| -> Option<String> { exact_decimal(num, den) };
    let minutes_per_unit = i128::from(scale.minutes[index]);
    if minutes_per_unit > 0
        && let Some(text) = exact(num * 60, den * minutes_per_unit)
    {
        return Ok(format!("{text}{}", label(index)));
    }
    let text = exact(num, den).ok_or_else(|| format!("\"{hours}\" is not an exact number of hours."))?;
    Ok(format!("{text}{}", label(1)))
}

/// `num / den` as the shortest exact decimal, or None when it does not end.
fn exact_decimal(num: i128, den: i128) -> Option<String> {
    fn gcd(a: i128, b: i128) -> i128 { if b == 0 { a.abs() } else { gcd(b, a % b) } }
    if den <= 0 { return None; }
    let g = gcd(num, den).max(1);
    let (n, d) = (num / g, den / g);
    // A reduced fraction ends as a decimal exactly when its denominator has no prime factor but 2 and 5.
    let (mut rest, mut twos, mut fives) = (d, 0u32, 0u32);
    while rest % 2 == 0 { rest /= 2; twos += 1; }
    while rest % 5 == 0 { rest /= 5; fives += 1; }
    if rest != 1 { return None; }
    let places = twos.max(fives);
    let n = n.checked_mul(10i128.checked_pow(places)? / d)?;
    let negative = n < 0;
    let text = fixed(n.abs(), places);
    let text = if places > 0 { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text };
    Some(if negative { format!("-{text}") } else { text })
}

/// Typed assignment units read as the standard behaviour reads a units cell: a number, then optionally a time unit; with no unit the Units
/// Format's own unit applies, so with Hour chosen "18.25" is 18.25 hours and "2d" two days of the administrative
/// hours per day. The result is exact decimal hours text as SAM stores units; a value typed in hours (or bare, with
/// Hour chosen) keeps the digits as typed. Negative units, and a value that is no exact number of hours (7 minutes),
/// are refused.
pub fn parse_units(text: &str, scale: &UnitScale, units: &TimeUnits) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Enter units, such as 8h or 1d.".into());
    }
    if trimmed.starts_with('-') {
        return Err("Units cannot be negative.".into());
    }
    let body = trimmed.strip_prefix('+').map_or(trimmed, str::trim_start);
    let split = body.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(body.len());
    let (number, unit_text) = (&body[..split], body[split..].trim());
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if number.is_empty() || (whole.is_empty() && fraction.is_empty()) || fraction.contains('.') || whole.len() + fraction.len() > 30 {
        return Err(format!("\"{trimmed}\" is not units: type a number, then a unit such as h or d."));
    }
    let index = match unit_text {
        "" => units.unit.index(),
        unit => unit_index(unit, scale).ok_or_else(|| format!("\"{unit}\" is not a time unit. Use {}.", unit_words(scale)))?,
    };
    if index == 1 {
        return Ok(if whole.is_empty() { format!("0{number}") } else { number.to_owned() });
    }
    let factor = i128::from(scale.minutes[index]);
    if factor <= 0 {
        return Err("A time unit's conversion factor must be positive.".into());
    }
    let digits: i128 = format!("{whole}{fraction}").parse().map_err(|_| format!("\"{trimmed}\" has too many digits."))?;
    let den = 60 * 10i128.pow(fraction.len() as u32);
    exact_decimal(digits.checked_mul(factor).ok_or("The units are too large.")?, den)
.ok_or_else(|| format!("\"{trimmed}\" is not an exact number of hours; type it in hours."))
}

/// An assignment's units per time (exact hours per hour, as SAM calculates them: "25/32", "0.5") in the standard Units/Time
/// Format: a percentage ("50%") or units per duration in the Units Format's unit over the Duration Format's
/// ("4h/d"), with the Units Format's decimals.
pub fn format_units_per_time(rate: &str, style: UnitsPerTime, scale: &UnitScale, units: &TimeUnits, durations: &TimeUnits) -> Result<String, String> {
    let (num, den) = hours_ratio(rate)?;
    let places = units.decimal_places.min(4);
    let power = 10i128.pow(places);
    let sign = if num < 0 { "-" } else { "" };
    let size = num.checked_abs().ok_or("The value is too large to show.")?;
    match style {
        UnitsPerTime::Percentage => {
            let scaled = round_half_up(size * 100 * power, den);
            Ok(format!("{sign}{}%", fixed(scaled, places)))
        }
        UnitsPerTime::UnitsPerDuration => {
            let (u, d) = (units.unit.index(), durations.unit.index());
            let (per_unit, per_duration) = (i128::from(scale.minutes[u]), i128::from(scale.minutes[d]));
            if per_unit <= 0 || per_duration <= 0 { return Err("A time unit's conversion factor must be positive.".into()); }
            let scaled = round_half_up(size * per_duration * power, den * per_unit);
            Ok(format!("{sign}{}{}/{}", fixed(scaled, places), scale.labels[u], scale.labels[d]))
        }
    }
}

/// A typed duration read back to minutes, as the standard behaviour reads a duration cell (help, "Time Units"
/// preferences and duration entry; documented, not captured): a number, optionally with decimals, then
/// optionally a time unit. With no unit the user's own unit applies, so with Day chosen "5" is five days. A unit
/// is the abbreviation from Admin Preferences > Time Periods (matched exactly first, then ignoring letter case
/// when that is unambiguous) or the English word ("5 days", "2 weeks", "40 hours", "1.5 months", "30 min").
/// Each unit's size comes from `scale`, so a calendar's own hours per day apply when the caller passes that
/// calendar's scale. The result rounds half up to the minute (SAM keeps durations to the minute). Negative
/// values are refused; lags use [`parse_signed_duration`].
pub fn parse_duration(text: &str, scale: &UnitScale, units: &TimeUnits) -> Result<i64, String> {
    let minutes = parse_signed_duration(text, scale, units)?;
    if minutes < 0 || text.trim_start().starts_with('-') {
        return Err("A duration cannot be negative.".into());
    }
    Ok(minutes)
}

/// As [`parse_duration`], with an optional leading sign (a relationship lag such as "-2d").
pub fn parse_signed_duration(text: &str, scale: &UnitScale, units: &TimeUnits) -> Result<i64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Enter a duration, such as 5d or 40h.".into());
    }
    let (negative, body) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, trimmed.strip_prefix('+').map_or(trimmed, str::trim_start)),
    };
    let split = body.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(body.len());
    let (number, unit_text) = (&body[..split], body[split..].trim());
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if number.is_empty() || (whole.is_empty() && fraction.is_empty()) || fraction.contains('.') {
        return Err(format!("\"{trimmed}\" is not a duration: type a number, then a unit such as d or h."));
    }
    if whole.len() + fraction.len() > 18 {
        return Err("The duration has too many digits.".into());
    }
    let index = match unit_text {
        "" => units.unit.index(),
        unit => unit_index(unit, scale)
.ok_or_else(|| format!("\"{unit}\" is not a time unit. Use {}.", unit_words(scale)))?,
    };
    let factor = i128::from(scale.minutes[index]);
    if factor <= 0 {
        return Err("A time unit's conversion factor must be positive.".into());
    }
    let digits: i128 = format!("{whole}{fraction}").parse().unwrap_or(0);
    let power = 10i128.pow(fraction.len() as u32);
    // SAM keeps durations to the minute (A1, 36b649df): an hour or minute value finer than a minute is refused, while
    // a day, week, month or year value rounds to the minute as expected.
    if index <= 1 && (digits * factor) % power != 0 {
        let unit = if index == 1 { "hours" } else { "minutes" };
        return Err(format!("Expected {unit} with at most a minute's precision, got \"{trimmed}\""));
    }
    let minutes = (digits * factor * 2 + power) / (2 * power);
    let minutes = i64::try_from(minutes).map_err(|_| "The duration is too large.".to_string())?;
    Ok(if negative { -minutes } else { minutes })
}

/// The unit a typed abbreviation or word names: the Admin abbreviation exactly, then the abbreviation ignoring
/// case when only one unit matches that way, then the English words.
fn unit_index(unit: &str, scale: &UnitScale) -> Option<usize> {
    if let Some(i) = scale.labels.iter().position(|l| !l.is_empty() && l == unit) {
        return Some(i);
    }
    let folded: Vec<usize> = (0..6).filter(|i| !scale.labels[*i].is_empty() && scale.labels[*i].eq_ignore_ascii_case(unit)).collect();
    if folded.len() == 1 {
        return Some(folded[0]);
    }
    let word = unit.to_ascii_lowercase();
    let words: [&[&str]; 6] = [
        &["min", "mins", "minute", "minutes"],
        &["hr", "hrs", "hour", "hours"],
        &["day", "days"],
        &["wk", "wks", "week", "weeks"],
        &["mo", "mon", "month", "months"],
        &["yr", "yrs", "year", "years"],
    ];
    words.iter().position(|names| names.contains(&word.as_str()))
}

fn unit_words(scale: &UnitScale) -> String {
    let labels: Vec<&str> = scale.labels.iter().map(String::as_str).filter(|l| !l.is_empty()).collect();
    format!("{} (or minutes, hours, days, weeks, months, years)", labels.join(", "))
}

/// Civil date and time fields; the caller supplies them (SAM never reads the machine clock for display).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateParts { pub year: i32, pub month: u32, pub day: u32, pub hour: u32, pub minute: u32 }

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn format_date(parts: DateParts, dates: &Dates, with_time: bool) -> Result<String, String> {
    if !(1..=12).contains(&parts.month) || !(1..=31).contains(&parts.day) || parts.hour > 23 || parts.minute > 59 || parts.year < 0 {
        return Err("The date or time is out of range.".into());
    }
    // The same day in the Persian calendar: its own year, month and day, and its months' names.
    let persian = (dates.calendar == DateCalendar::Persian).then(|| chrono::NaiveDate::from_ymd_opt(parts.year, parts.month, parts.day).and_then(crate::persian::of)).flatten();
    let (parts, names) = match persian {
        Some((year, month, day)) => (DateParts { year, month, day, ..parts }, &crate::persian::SHORT),
        None => (parts, &MONTHS),
    };
    let pad = |n: u32| if dates.leading_zeros { format!("{n:02}") } else { n.to_string() };
    let year = if dates.year_digits == 2 { format!("{:02}", parts.year % 100) } else { format!("{:04}", parts.year) };
    let month = if dates.month_names { names[parts.month as usize - 1].to_string() } else { pad(parts.month) };
    let day = pad(parts.day);
    let pieces = match dates.order {
        DateOrder::DayMonthYear => [day, month, year],
        DateOrder::MonthDayYear => [month, day, year],
        DateOrder::YearMonthDay => [year, month, day],
    };
    let mut text = pieces.join(&dates.separator);
    if with_time && dates.show_time {
        let (hour, suffix) = if dates.clock_24_hour {
            (parts.hour, "")
        } else {
            (if parts.hour % 12 == 0 { 12 } else { parts.hour % 12 }, if parts.hour < 12 { " AM" } else { " PM" })
        };
        text.push(' ');
        text.push_str(&pad(hour));
        if dates.show_minutes { text.push_str(&format!(":{:02}", parts.minute)); }
        text.push_str(suffix);
    }
    Ok(text)
}

/// An exact decimal string (`-1234.5`) shown in the user's currency format. The value is never converted to a
/// float; extra digits round half away from zero. `symbol` comes from the currency dictionary.
pub fn format_amount(value: &str, symbol: &str, currency: &Currency) -> Result<String, String> {
    let (negative, body) = value.strip_prefix('-').map_or((false, value), |v| (true, v));
    let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) || (body.contains('.') && fraction.is_empty()) {
        return Err(format!("\"{value}\" is not an exact decimal amount."));
    }
    let places = currency.decimal_places.min(4) as usize;
    let mut all: Vec<u8> = whole.bytes().map(|b| b - b'0').collect();
    let mut frac: Vec<u8> = fraction.bytes().map(|b| b - b'0').collect();
    let round_up = frac.get(places).is_some_and(|d| *d >= 5);
    frac.truncate(places);
    while frac.len() < places { frac.push(0); }
    all.extend(&frac);
    if round_up {
        let mut i = all.len();
        loop {
            if i == 0 { all.insert(0, 1); break; }
            i -= 1;
            if all[i] == 9 { all[i] = 0 } else { all[i] += 1; break; }
        }
    }
    let split = all.len() - places;
    let mut whole_digits: Vec<char> = all[..split].iter().map(|d| char::from(b'0' + d)).collect();
    while whole_digits.len() > 1 && whole_digits[0] == '0' { whole_digits.remove(0); }
    let (point, group) = if currency.decimal_comma { (',', '.') } else { ('.', ',') };
    let mut text = String::new();
    for (i, c) in whole_digits.iter().enumerate() {
        if currency.group_thousands && i > 0 && (whole_digits.len() - i) % 3 == 0 { text.push(group); }
        text.push(*c);
    }
    if places > 0 {
        text.push(point);
        text.extend(all[split..].iter().map(|d| char::from(b'0' + d)));
    }
    if currency.show_symbol { text.insert_str(0, symbol); }
    let zero = all.iter().all(|d| *d == 0);
    Ok(match (negative && !zero, currency.negative) {
        (false, _) => text,
        (true, NegativeStyle::Minus) => format!("-{text}"),
        (true, NegativeStyle::Parentheses) => format!("({text})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale() -> UnitScale { UnitScale::from_admin(&crate::admin_preferences::Settings::default().time_periods) }

    #[test]
    fn email_tab_settings_are_kept_with_the_preferences_and_old_records_read_off() {
        let d = Settings::default();
        assert_eq!(d.email.protocol, crate::mail_settings::Protocol::None);
        let mut value = serde_json::to_value(&d).unwrap();
        assert!(value.get("email").is_none(), "default e-mail settings are not written");
        let old: Settings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(old.email, EmailPrefs::default());
        value["email"] = serde_json::json!({"protocol": "smtp", "sender": "a@example.com", "smtp_host": "mail.example.com",
            "port": 465, "security": "tls", "username": "a"});
        let kept: Settings = serde_json::from_value(value).unwrap();
        assert!(kept.validate().is_ok());
        assert_eq!(serde_json::to_value(&kept).unwrap()["email"]["port"], 465);
        let mut bad = kept.clone();
        bad.email.sender = "nobody".into();
        assert!(bad.validate().is_err());
        assert!(kept.lines_against(&d).iter().any(|l| l.starts_with("E-Mail > SMTP host")));
    }

    #[test]
    fn assignment_staffing_defaults_ask_like_compat_and_keep_a_saved_choice() {
        // No saved choice: The 25.12 release's defaults: Preserve, and ask for both staffing choices.
        let c = Settings::default().calculations;
        assert_eq!((c.resource_assignments, c.replace_resource, c.price_per_unit), (AssignmentRecalc::Preserve, ReplaceBasis::Prompt, PriceSource::Prompt));
        assert_eq!(ReplaceBasis::Prompt.words(), "Ask me to select each time I assign");
        assert_eq!(PriceSource::Role.words(), "Always use role's Price per Unit");
        // A record saved before the group reads the defaults; a saved choice stays, and saves as it was.
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("calculations");
        let old: Settings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(old.calculations.replace_resource, ReplaceBasis::Prompt);
        value["calculations"] = serde_json::json!({"replace_resource": "current", "price_per_unit": "resource"});
        let kept: Settings = serde_json::from_value(value).unwrap();
        assert_eq!((kept.calculations.replace_resource, kept.calculations.price_per_unit), (ReplaceBasis::Current, PriceSource::Resource));
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written["calculations"]["replace_resource"], "current");
        assert_eq!(written["calculations"]["price_per_unit"], "resource");
        // Retain Lag now sits on the Calculations tab; its stored place is unchanged.
        let mut lag = Settings::default();
        lag.application.retain_lag_on_dissolve = true;
        assert!(serde_json::to_value(&lag).unwrap()["application"]["retain_lag_on_dissolve"].as_bool().unwrap());
    }

    #[test]
    fn assistance_wizard_preference_defaults_on_like_compat_and_keeps_a_saved_choice() {
        // No saved choice: The standard default, on.
        assert!(Settings::default().assistance.use_new_activity_wizard);
        assert!(Preferences::default().settings.assistance.use_new_activity_wizard);
        // A record saved before the Assistance group, and one with the group but without the field, read on.
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("assistance");
        let old: Settings = serde_json::from_value(value.clone()).unwrap();
        assert!(old.assistance.use_new_activity_wizard);
        value["assistance"] = serde_json::json!({});
        let partial: Settings = serde_json::from_value(value.clone()).unwrap();
        assert!(partial.assistance.use_new_activity_wizard);
        // A saved off (an explicit choice, or a record written while SAM's default was off) stays off, and saves off.
        value["assistance"] = serde_json::json!({"use_new_activity_wizard": false});
        let kept: Settings = serde_json::from_value(value.clone()).unwrap();
        assert!(!kept.assistance.use_new_activity_wizard);
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written["assistance"], serde_json::json!({"use_new_activity_wizard": false}));
        let back: Settings = serde_json::from_value(written).unwrap();
        assert_eq!(back, kept);
        // The default is written out too, so a saved record always holds the choice.
        assert_eq!(serde_json::to_value(Settings::default()).unwrap()["assistance"], serde_json::json!({"use_new_activity_wizard": true}));
        assert!(kept.lines_against(&Settings::default()).iter().any(|l| l.contains("Use New Activity Wizard")));
    }

    #[test]
    fn a_calendar_nobody_chose_goes_with_the_language() {
        let dates = Settings::default().dates;
        assert_eq!(dates.shown_in("de"), Dates { calendar: DateCalendar::Gregorian, ..dates.clone() });
        let persian = dates.shown_in("fa");
        assert_eq!((persian.calendar, persian.order, persian.separator.as_str(), persian.year_digits), (DateCalendar::Persian, DateOrder::YearMonthDay, "/", 4));
        // What is stored stays as it was before there was a choice; a choice is kept in every language, and so is a way of writing dates.
        assert!(!serde_json::to_string(&dates).unwrap().contains("calendar"));
        let mut chosen = persian.clone();
        chosen.choose_calendar(DateCalendar::Gregorian);
        assert_eq!(chosen.shown_in("fa"), chosen);
        // Japanese, Chinese and Korean have the year first, in the Gregorian calendar; whoever chooses SAM's way there keeps it.
        for (code, between) in [("ja", "/"), ("zh-CN", "/"), ("ko", "-")] {
            let shown = dates.shown_in(code);
            assert_eq!((shown.calendar, shown.order, shown.month_names, shown.year_digits, shown.separator.as_str()), (DateCalendar::Gregorian, DateOrder::YearMonthDay, false, 4, between), "{code}");
            assert!(shown.clone().kept_from(code).calendar.is_by_language() && shown.clone().kept_from(code).shown_in(code) == shown);
            let sams = Dates { calendar: DateCalendar::Gregorian, ..dates.clone() };
            assert_eq!(sams.clone().kept_from(code).shown_in(code), sams);
        }
        assert!(dates.shown_in("de").kept_from("de").calendar.is_by_language());
        let own = Dates { separator: ".".into(), ..dates };
        assert_eq!((own.shown_in("fa").calendar, own.shown_in("fa").separator.as_str()), (DateCalendar::Persian, "."));
    }

    #[test]
    fn defaults_show_a_duration_as_sam_always_has() {
        let units = Settings::default().time_units;
        assert_eq!(format_duration(480, &scale(), &units).unwrap(), "8");
        assert_eq!(format_duration(0, &scale(), &units).unwrap(), "0");
    }

    #[test]
    fn duration_is_exact_in_every_unit_and_rounds_half_up() {
        let mut units = TimeUnits { unit: TimeUnit::Day, decimal_places: 2, show_label: true, sub_unit: false };
        // 8 h/day: 500 minutes is 1.0416.. days.
        assert_eq!(format_duration(500, &scale(), &units).unwrap(), "1.04d");
        units.decimal_places = 0;
        assert_eq!(format_duration(240, &scale(), &units).unwrap(), "1d");
        assert_eq!(format_duration(239, &scale(), &units).unwrap(), "0d");
        units.unit = TimeUnit::Week;
        units.show_label = false;
        assert_eq!(format_duration(2400, &scale(), &units).unwrap(), "1");
        units.unit = TimeUnit::Minute;
        assert_eq!(format_duration(-90, &scale(), &units).unwrap(), "-90");
        units.unit = TimeUnit::Year;
        units.decimal_places = 4;
        assert_eq!(format_duration(120_000, &scale(), &units).unwrap(), "1.0000");
        assert_eq!(format_duration(-1, &scale(), &units).unwrap(), "0.0000");
    }

    #[test]
    fn a_typed_duration_reads_in_compat_units_and_the_users_own_unit() {
        let mut units = Settings::default().time_units;
        let s = scale();
        // No unit: the user's unit (Hour by default, Day when chosen).
        assert_eq!(parse_duration("40", &s, &units).unwrap(), 2400);
        units.unit = TimeUnit::Day;
        assert_eq!(parse_duration("5", &s, &units).unwrap(), 5 * 480);
        // Abbreviations from Admin Time Periods, words, decimals and spaces.
        assert_eq!(parse_duration("5d", &s, &units).unwrap(), 2400);
        assert_eq!(parse_duration("40h", &s, &units).unwrap(), 2400);
        assert_eq!(parse_duration("1w", &s, &units).unwrap(), 2400);
        assert_eq!(parse_duration("1.5d", &s, &units).unwrap(), 720);
        assert_eq!(parse_duration(" 2 weeks ", &s, &units).unwrap(), 4800);
        assert_eq!(parse_duration("30 min", &s, &units).unwrap(), 30);
        assert_eq!(parse_duration(".5h", &s, &units).unwrap(), 30);
        // Zero is a duration (a milestone).
        assert_eq!(parse_duration("1m", &s, &units).unwrap(), s.minutes[4]);
        assert_eq!(parse_duration("2D", &s, &units).unwrap(), 960);
        // Hours and minutes finer than a minute are refused (A1); a day value rounds to the minute, half up.
        assert_eq!(parse_duration("0.0125h", &s, &units).unwrap_err(), "Expected hours with at most a minute's precision, got \"0.0125h\"");
        assert!(parse_signed_duration("1.001h", &s, &units).is_err());
        assert_eq!(parse_duration("0.0021d", &s, &units).unwrap(), 1);
        assert_eq!(parse_duration("1.33d", &s, &units).unwrap(), 638);
        assert_eq!(parse_duration("0", &s, &units).unwrap(), 0);
        // Refusals: empty, negative, two points, unknown unit, no number.
        for bad in ["", "-1d", "1.2.3d", "5 fortnights", "d", "."] {
            assert!(parse_duration(bad, &s, &units).is_err(), "{bad}");
        }
        assert_eq!(parse_signed_duration("-2d", &s, &units).unwrap(), -960);
        assert_eq!(parse_signed_duration("+4h", &s, &units).unwrap(), 240);
        // A calendar's own hours per day size a day.
        let seven = s.with_calendar(420, 2100, 9000, 100_000);
        assert_eq!(parse_duration("2d", &seven, &units).unwrap(), 840);
        // What format_duration shows reads back to the same minutes when it is exact.
        units.decimal_places = 2;
        let shown = format_duration(720, &s, &units).unwrap();
        assert_eq!(parse_duration(&shown, &s, &units).unwrap(), 720);
    }

    #[test]
    fn a_calendars_own_factors_replace_the_administrative_ones() {
        let units = TimeUnits { unit: TimeUnit::Day, decimal_places: 1, show_label: true, sub_unit: false };
        let seven = scale().with_calendar(420, 2100, 9000, 100_000);
        assert_eq!(format_duration(840, &seven, &units).unwrap(), "2.0d");
        let broken = scale().with_calendar(0, 1, 1, 1);
        assert!(format_duration(1, &broken, &units).is_err());
    }

    #[test]
    fn dates_follow_order_names_year_zeros_separator_and_clock() {
        let parts = DateParts { year: 2026, month: 11, day: 9, hour: 8, minute: 5 };
        let mut dates = Settings::default().dates;
        // The standard factory look, dd-Mon-yy with Do not show time; 24 hour shows the time; 4-digit year gives dd-Mon-yyyy.
        assert_eq!(format_date(parts, &dates, true).unwrap(), "09-Nov-26");
        dates.show_time = true;
        assert_eq!(format_date(parts, &dates, true).unwrap(), "09-Nov-26 08:05");
        dates.year_digits = 4;
        assert_eq!(format_date(parts, &dates, true).unwrap(), "09-Nov-2026 08:05");
        // Records saved before "Do not show time" existed keep showing their times, and a shown time is not written.
        let old: Dates = serde_json::from_str(r#"{"order":"day_month_year","month_names":true,"year_digits":4,"leading_zeros":true,"separator":"-","clock_24_hour":true,"show_minutes":true}"#).unwrap();
        assert!(old.show_time);
        assert!(!serde_json::to_string(&old).unwrap().contains("show_time"));
        dates.month_names = false;
        dates.order = DateOrder::MonthDayYear;
        dates.separator = "/".into();
        dates.year_digits = 2;
        dates.leading_zeros = false;
        dates.clock_24_hour = false;
        assert_eq!(format_date(parts, &dates, true).unwrap(), "11/9/26 8:05 AM");
        dates.order = DateOrder::YearMonthDay;
        dates.show_minutes = false;
        let noon = DateParts { hour: 0, ..parts };
        assert_eq!(format_date(noon, &dates, true).unwrap(), "26/11/9 12 AM");
        assert_eq!(format_date(noon, &dates, false).unwrap(), "26/11/9");
        assert!(format_date(DateParts { month: 13, ..parts }, &dates, false).is_err());
    }

    #[test]
    fn amounts_are_exact_grouped_and_rounded_without_floats() {
        let mut c = Settings::default().currency;
        assert_eq!(format_amount("1234567.895", "$", &c).unwrap(), "$1,234,567.90");
        assert_eq!(format_amount("999.999", "$", &c).unwrap(), "$1,000.00");
        assert_eq!(format_amount("0.004", "$", &c).unwrap(), "$0.00");
        assert_eq!(format_amount("-0.004", "$", &c).unwrap(), "$0.00");
        assert_eq!(format_amount("-12.5", "$", &c).unwrap(), "-$12.50");
        c.negative = NegativeStyle::Parentheses;
        c.decimal_comma = true;
        c.show_symbol = false;
        assert_eq!(format_amount("-1234.5", "$", &c).unwrap(), "(1.234,50)");
        c.decimal_places = 0;
        c.group_thousands = false;
        assert_eq!(format_amount("1234.5", "$", &c).unwrap(), "1235");
        assert!(format_amount("1e5", "$", &c).is_err());
        assert!(format_amount("1.", "$", &c).is_err());
        assert_eq!(
            format_amount("123456789012345678901234567890.5", "", &Currency { decimal_places: 1, group_thousands: false, ..c }).unwrap(),
            "123456789012345678901234567890,5", "decimal comma is still on from above"
);
    }

    /// Round 7 (X-C): a Preview of what is already saved is an answer with no lines, never an error; the save still refuses it.
    #[test]
    fn a_preview_of_the_saved_preferences_has_no_lines_and_the_save_still_refuses() {
        let saved = Preferences::default();
        let same = Change { expected_revision: saved.revision, settings: saved.settings.clone() };
        let preview = saved.preview(&same).unwrap();
        assert!(preview.lines.is_empty() && preview.preferences == saved);
        assert!(preview.next.as_deref().unwrap().contains("nothing to save"));
        assert!(saved.approved(&same, Some(&preview.preview_sha256)).unwrap_err().contains("Nothing changed"));
    }

    #[test]
    fn a_change_needs_the_current_revision_valid_settings_and_a_difference() {
        let saved = Preferences::default();
        let mut next = Settings::default();
        assert!(saved.apply(&Change { expected_revision: 0, settings: next.clone() }).unwrap_err().contains("Nothing changed"));
        next.time_units.unit = TimeUnit::Day;
        let (after, lines) = saved.apply(&Change { expected_revision: 0, settings: next.clone() }).unwrap();
        assert_eq!(after.revision, 1);
        // names only the Units Format.
        assert_eq!(lines, vec!["Time Units > Units Format > Unit: \"Hour\" becomes \"Day\".".to_string()]);
        assert!(after.apply(&Change { expected_revision: 0, settings: Settings::default() }).unwrap_err().contains("revision 1"));
        next.dates.separator = "x".into();
        assert!(saved.apply(&Change { expected_revision: 0, settings: next.clone() }).unwrap_err().contains("separator"));
        next.dates.separator = "-".into();
        next.time_units.decimal_places = 5;
        assert!(saved.apply(&Change { expected_revision: 0, settings: next.clone() }).is_err());
        next.time_units.decimal_places = 0;
        next.dates.year_digits = 3;
        assert!(next.validate().is_err());
    }

    #[test]
    fn new_users_open_with_reference_units_hour_and_duration_day() {
        // sub-unit), labels off; durations follow the Duration Format, units the
        // Units Format.
        let d = Settings::default();
        assert_eq!(d.time_units, TimeUnits { unit: TimeUnit::Hour, decimal_places: 0, show_label: false, sub_unit: false });
        assert_eq!(d.durations(), &TimeUnits { unit: TimeUnit::Day, decimal_places: 0, show_label: false, sub_unit: false });
        assert_eq!(Preferences::default().settings, d);
        // A stored record keeps its own preferences: one without a Duration Format still follows its Units Format.
        let old = r#"{"revision":2,"settings":{"time_units":{"unit":"hour","decimal_places":1,"show_label":true},"dates":{"order":"day_month_year","month_names":true,"year_digits":2,"leading_zeros":true,"separator":"-","clock_24_hour":true,"show_minutes":true},"currency":{"show_symbol":true,"decimal_places":2,"group_thousands":true,"decimal_comma":false,"negative":"minus"}}}"#;
        let read: Preferences = serde_json::from_str(old).unwrap();
        assert_eq!(read.settings.durations().unit, TimeUnit::Hour);
        assert_eq!(read.settings.durations().decimal_places, 1);
    }

    #[test]
    fn a_record_saved_before_the_duration_format_reads_and_shows_as_before() {
        // durations follow that format, and writing it back adds neither field.
        let old = r#"{"revision":3,"settings":{"time_units":{"unit":"day","decimal_places":1,"show_label":true},"dates":{"order":"day_month_year","month_names":true,"year_digits":2,"leading_zeros":true,"separator":"-","clock_24_hour":true,"show_minutes":true},"currency":{"show_symbol":true,"decimal_places":2,"group_thousands":true,"decimal_comma":false,"negative":"minus"}}}"#;
        let read: Preferences = serde_json::from_str(old).unwrap();
        assert_eq!(read.settings.duration_format, None);
        assert_eq!(read.settings.durations(), &read.settings.time_units);
        assert_eq!(read.settings.units_per_time, UnitsPerTime::UnitsPerDuration);
        let rewritten = serde_json::to_value(&read).unwrap();
        assert!(rewritten["settings"].get("duration_format").is_none() && rewritten["settings"].get("units_per_time").is_none(),
            "an unchanged record gains no Duration Format: {rewritten}");
        // The 25.12 release's separate Duration Format, once chosen, is stored and used for durations only.
        let mut next = read.settings.clone();
        next.duration_format = Some(TimeUnits { unit: TimeUnit::Hour, decimal_places: 0, show_label: true, sub_unit: false });
        next.units_per_time = UnitsPerTime::Percentage;
        let (after, lines) = read.apply(&Change { expected_revision: 3, settings: next }).unwrap();
        assert_eq!(after.settings.time_units.unit, TimeUnit::Day, "the Units Format stays");
        assert_eq!(after.settings.durations().unit, TimeUnit::Hour);
        assert!(lines.contains(&"Time Units > Duration Format > Unit: \"Day\" becomes \"Hour\".".to_string()), "{lines:?}");
        assert!(lines.contains(&"Time Units > Units/Time Format: \"Show as units/duration (4h/d)\" becomes \"Show as a percentage (50%)\".".to_string()), "{lines:?}");
        let written = serde_json::to_value(&after).unwrap();
        assert_eq!(written["settings"]["duration_format"]["unit"], "hour");
        assert_eq!(written["settings"]["units_per_time"], "percentage");
        let reread: Preferences = serde_json::from_value(written).unwrap();
        assert_eq!(reread, after);
    }

    #[test]
    fn units_show_and_read_in_compat_units_exactly() {
        let s = scale();
        let mut units = Settings::default().time_units;
        assert_eq!(format_units("15.2500", &s, &units).unwrap(), "15", "The standard 0 decimals, no label");
        units.show_label = true;
        units.decimal_places = 2;
        assert_eq!(format_units("15.2500", &s, &units).unwrap(), "15.25h");
        assert_eq!(format_units("25/32", &s, &units).unwrap(), "0.78h");
        units.unit = TimeUnit::Day;
        assert_eq!(format_units("12", &s, &units).unwrap(), "1.50d");
        units.show_label = false;
        assert_eq!(format_units("12", &s, &units).unwrap(), "1.50");
        // Editors show every digit with the unit, so the value reads back unchanged.
        units.show_label = true;
        assert_eq!(units_for_edit("15.2500", &s, &units).unwrap(), "1.90625d");
        assert_eq!(parse_units("1.90625d", &s, &units).unwrap(), "15.25");
        assert_eq!(parse_units("2", &s, &units).unwrap(), "16", "a bare number is in the Units Format's unit");
        let hours = Settings::default().time_units;
        assert_eq!(parse_units("0018.2500", &s, &hours).unwrap(), "0018.2500", "hours keep their typed digits");
        assert_eq!(parse_units("6.125h", &s, &units).unwrap(), "6.125");
        assert_eq!(parse_units(".5", &s, &hours).unwrap(), "0.5");
        assert_eq!(parse_units("30 min", &s, &hours).unwrap(), "0.5");
        assert!(parse_units("7 min", &s, &hours).is_err(), "7 minutes is no exact decimal of hours");
        for bad in ["", "-1", "1.2.3", "5 fortnights", "h"] {
            assert!(parse_units(bad, &s, &hours).is_err(), "{bad}");
        }
        let seven_and_a_half = s.with_calendar(450, 2250, 9000, 100_000);
        assert_eq!(units_for_edit("1", &seven_and_a_half, &units).unwrap(), "1h", "no exact days: hours");
    }

    #[test]
    fn the_sub_unit_writes_whole_units_then_the_rest_as_reference_help_shows() {
        let s = scale();
        let mut units = TimeUnits { unit: TimeUnit::Day, decimal_places: 0, show_label: true, sub_unit: true };
        // The standard help (Time Periods tab): 30h at 8 hours a day shows 3d6h.
        assert_eq!(format_duration(30 * 60, &s, &units).unwrap(), "3d6h");
        assert_eq!(format_duration(24 * 60, &s, &units).unwrap(), "3d");
        assert_eq!(format_duration(4 * 60, &s, &units).unwrap(), "4h");
        assert_eq!(format_duration(0, &s, &units).unwrap(), "0d");
        assert_eq!(format_duration(479, &s, &units).unwrap(), "1d", "a rest that rounds to a whole day carries");
        units.unit = TimeUnit::Hour;
        // The standard default minute abbreviation is "n" (Admin Preferences > Time Periods).
        assert_eq!(format_units("41.5", &s, &units).unwrap(), "41h30n");
        // Without the label the box is off (the standard behaviour greys it), and an earlier record has no sub-unit.
        units.show_label = false;
        assert_eq!(format_units("41.5", &s, &units).unwrap(), "42");
        let old: TimeUnits = serde_json::from_str(r#"{"unit":"day","decimal_places":1,"show_label":true}"#).unwrap();
        assert!(!old.sub_unit);
        assert!(!serde_json::to_string(&old).unwrap().contains("sub_unit"));
        assert_eq!(TimeUnit::Day.smaller(), Some(TimeUnit::Hour));
        assert_eq!(TimeUnit::Hour.smaller().map(TimeUnit::plural), Some("Minutes"));
    }

    #[test]
    fn units_per_time_follow_reference_units_time_format() {
        let s = scale();
        let units = Settings::default().time_units;
        let days = TimeUnits { unit: TimeUnit::Day, decimal_places: 0, show_label: true, sub_unit: false };
        assert_eq!(format_units_per_time("0.5", UnitsPerTime::UnitsPerDuration, &s, &units, &days).unwrap(), "4h/d");
        assert_eq!(format_units_per_time("1/2", UnitsPerTime::Percentage, &s, &units, &days).unwrap(), "50%");
        assert_eq!(format_units_per_time("25/32", UnitsPerTime::UnitsPerDuration, &s, &units, &days).unwrap(), "6h/d");
    }

    #[test]
    fn application_and_resource_analysis_choices_read_compat_defaults_from_older_records() {
        let old: Settings = serde_json::from_value(serde_json::to_value(Settings::default()).unwrap()).unwrap();
        assert_eq!(old.application.startup_window, StartupWindow::Activities);
        assert!(old.application.band_ids && old.application.band_names && !old.application.code_descriptions);
        assert_eq!(old.resource_analysis, ResourceAnalysis::default());
        let written = serde_json::to_value(Settings::default()).unwrap();
        assert!(written.get("resource_analysis").is_none() && written["application"].get("startup_window").is_none());
        let mut next = Settings::default();
        next.application.startup_window = StartupWindow::Projects;
        next.resource_analysis.projects = AnalysisProjects::ClosedWithPriority;
        next.resource_analysis.leveling_priority = 10;
        let lines = next.lines_against(&Settings::default());
        assert!(lines.contains(&"Application > Application Startup Window: \"Activities\" becomes \"Projects\".".to_string()), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("equal/higher than 10")), "{lines:?}");
        next.resource_analysis.leveling_priority = 0;
        assert!(next.validate().is_err());
        let back: Settings = serde_json::from_str(&serde_json::to_string(&Settings { resource_analysis: ResourceAnalysis { leveling_priority: 5, ..Default::default() }, ..Settings::default() }).unwrap()).unwrap();
        assert_eq!(back.resource_analysis.leveling_priority, 5);
    }

    #[test]
    fn unknown_fields_are_refused() {
        let mut value = serde_json::to_value(Preferences::default()).unwrap();
        value["settings"]["time_units"]["extra"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Preferences>(value).is_err());
    }

    #[test]
    fn financial_period_range_overlaps_validates_and_reads_old_records() {
        let r = FinancialPeriods { from: "2026-02-01".into(), to: "2026-03-31".into() };
        assert!(r.validate().is_ok());
        assert!(r.shows("2026-01-15", "2026-02-01"), "an end on the first day overlaps");
        assert!(!r.shows("2026-01-01", "2026-01-31"));
        assert!(r.shows("2026-03-31", "2026-04-30"));
        assert!(!r.shows("2026-04-01", "2026-04-30"));
        assert!(r.shows("not a date", "2026-04-30"), "an unreadable period is shown, not hidden");
        assert!(FinancialPeriods::default().shows("2000-01-01", "2000-01-31") && FinancialPeriods::default().is_open());
        for (from, to) in [("2026-13-01", ""), ("2026-02-30", ""), ("", "x"), ("2026-05-01", "2026-04-01")] {
            assert!(FinancialPeriods { from: from.into(), to: to.into() }.validate().is_err(), "{from} {to}");
        }
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("financial_periods");
        let read: Settings = serde_json::from_value(old).unwrap();
        assert!(read.financial_periods.is_open());
        let mut changed = Settings::default();
        changed.financial_periods = r;
        assert_eq!(changed.lines_against(&Settings::default()).len(), 2);
    }
}
