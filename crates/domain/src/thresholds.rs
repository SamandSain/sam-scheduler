//! SAM project thresholds and the provenance of the issues a threshold check generates.
//! This is SAM's own bounded profile, not a threshold format. Generated issues are
//! ordinary project issues; these records only describe how and when they were made.
use crate::project_issues::IssuePriority;
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub const THRESHOLD_KIND: &str = "sam_threshold_v1";
pub const CHECK_KIND: &str = "sam_threshold_check_v1";
pub const REMOVAL_KIND: &str = "sam_threshold_removal_v1";
pub const GENERATED_KIND: &str = "sam_threshold_issue_v1";
pub const MAX_THRESHOLDS: usize = 100;
/// Durable history keeps the newest checks and removals; only the newest can be undone.
pub const MAX_HISTORY: usize = 10;
/// One check creates at most this many issues; narrow the WBS, window or bounds otherwise.
pub const MAX_GENERATED_PER_CHECK: usize = 200;
/// Bounds are signed hours at minute precision, at most this many hours either way.
pub const MAX_BOUND_HOURS: i64 = 100_000;
pub const SCOPE: &str = "SAM thresholds: activity-level or WBS-element-level checks over one WBS subtree and an optional window on current dates, with inclusive lower and upper bounds. Schedule parameters: total float, free float, start variance and finish variance, in hours (minute precision) or days of the activity calendar. Cost parameters read the saved performance inputs and the baseline they name: accounting variance, cost variance, schedule variance, variance at completion, cost % of planned and the cost, schedule and variance indexes. Variances are primary baseline minus current, so a negative value is late. Each violation becomes an ordinary project issue with exact provenance; a threshold may name a Tracking layout and a responsible user. A re-check skips an activity that still has an issue from the same threshold. Duration % of Original is actual duration (working time from Actual Start to Actual Finish or the data date, on the activity calendar) divided by original duration, times 100. Detail WBS evaluates the monitored WBS element and each descendant as one element of its own over the activities beneath it (float and variances take the lowest, durations and costs are summed) and generates one issue per violating element, with no activity link. compatibility unverified.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parameter {
    TotalFloatHours, FreeFloatHours, StartVarianceHours, FinishVarianceHours,
    TotalFloatDays, FreeFloatDays, StartVarianceDays, FinishVarianceDays,
    DurationPercentOfOriginal,
    AccountingVariance, CostVariance, ScheduleVariance, VarianceAtCompletion, CostPercentOfPlanned,
    CostPerformanceIndex, CostVarianceIndex, SchedulePerformanceIndex, ScheduleVarianceIndex,
}

/// How a parameter's value and bounds are written: hours at minute precision, or decimals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit { Hours, Days, Money, Percent, Ratio }

impl Unit {
    /// Most decimal places a bound may carry. Hours use minute precision instead.
    pub fn places(self) -> usize {
        match self { Self::Hours => 0, Self::Days | Self::Money | Self::Percent => 2, Self::Ratio => 4 }
    }
    pub fn name(self) -> &'static str {
        match self { Self::Hours => "hours", Self::Days => "days", Self::Money => "money", Self::Percent => "percent", Self::Ratio => "ratio" }
    }
}

const PARAMETERS: [(Parameter, &str, &str); 18] = [
    (Parameter::TotalFloatHours, "total_float_hours", "Total float"),
    (Parameter::FreeFloatHours, "free_float_hours", "Free float"),
    (Parameter::StartVarianceHours, "start_variance_hours", "Start variance"),
    (Parameter::FinishVarianceHours, "finish_variance_hours", "Finish variance"),
    (Parameter::TotalFloatDays, "total_float_days", "Total float"),
    (Parameter::FreeFloatDays, "free_float_days", "Free float"),
    (Parameter::StartVarianceDays, "start_variance_days", "Start variance"),
    (Parameter::FinishVarianceDays, "finish_variance_days", "Finish variance"),
    (Parameter::DurationPercentOfOriginal, "duration_percent_of_original", "Duration % of Original"),
    (Parameter::AccountingVariance, "accounting_variance", "Accounting variance"),
    (Parameter::CostVariance, "cost_variance", "Cost variance"),
    (Parameter::ScheduleVariance, "schedule_variance", "Schedule variance"),
    (Parameter::VarianceAtCompletion, "variance_at_completion", "Variance at completion"),
    (Parameter::CostPercentOfPlanned, "cost_percent_of_planned", "Cost % of planned"),
    (Parameter::CostPerformanceIndex, "cost_performance_index", "Cost performance index"),
    (Parameter::CostVarianceIndex, "cost_variance_index", "Cost variance index"),
    (Parameter::SchedulePerformanceIndex, "schedule_performance_index", "Schedule performance index"),
    (Parameter::ScheduleVarianceIndex, "schedule_variance_index", "Schedule variance index"),
];

impl Parameter {
    pub fn parse(text: &str) -> Result<Self, String> {
        PARAMETERS.iter().find(|(_, name, _)| *name == text).map(|(p, _, _)| *p).ok_or_else(|| format!(
            "Unsupported threshold parameter {:?}; SAM checks {}",
            text.chars().take(64).collect::<String>(),
            PARAMETERS.iter().map(|(_, n, _)| *n).collect::<Vec<_>>().join(", ")
))
    }
    pub fn name(self) -> &'static str { PARAMETERS.iter().find(|(p, _, _)| *p == self).map(|(_, n, _)| *n).unwrap_or_default() }
    pub fn label(self) -> &'static str { PARAMETERS.iter().find(|(p, _, _)| *p == self).map(|(_, _, l)| *l).unwrap_or_default() }
    pub fn unit(self) -> Unit {
        match self {
            Self::TotalFloatHours | Self::FreeFloatHours | Self::StartVarianceHours | Self::FinishVarianceHours => Unit::Hours,
            Self::TotalFloatDays | Self::FreeFloatDays | Self::StartVarianceDays | Self::FinishVarianceDays => Unit::Days,
            Self::AccountingVariance | Self::CostVariance | Self::ScheduleVariance | Self::VarianceAtCompletion => Unit::Money,
            Self::CostPercentOfPlanned | Self::DurationPercentOfOriginal => Unit::Percent,
            _ => Unit::Ratio,
        }
    }
    pub fn needs_baseline(self) -> bool {
        matches!(self, Self::StartVarianceHours | Self::FinishVarianceHours | Self::StartVarianceDays | Self::FinishVarianceDays)
    }
    /// Cost parameters read the saved performance inputs and the baseline they name.
    pub fn needs_cost(self) -> bool { matches!(self.unit(), Unit::Money | Unit::Percent | Unit::Ratio) && self != Self::DurationPercentOfOriginal }
    /// Duration % of Original reads the activity's actual and original durations.
    pub fn needs_duration(self) -> bool { self == Self::DurationPercentOfOriginal }
}

/// An exact value: a reduced fraction with a positive denominator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frac { pub n: i128, pub d: i128 }

impl Frac {
    pub fn new(n: i128, d: i128) -> Option<Self> {
        if d == 0 { return None; }
        let (mut a, mut b) = (n.checked_abs()?, d.checked_abs()?);
        while b != 0 { (a, b) = (b, a % b); }
        let g = a.max(1);
        let sign = if d < 0 { -1 } else { 1 };
        Some(Self { n: n / g * sign, d: d.abs() / g })
    }
    pub fn compare(self, other: Self) -> Option<std::cmp::Ordering> {
        Some(self.n.checked_mul(other.d)?.cmp(&other.n.checked_mul(self.d)?))
    }
    pub fn plus(self, other: Self) -> Option<Self> {
        Self::new(self.n.checked_mul(other.d)?.checked_add(other.n.checked_mul(self.d)?)?, self.d.checked_mul(other.d)?)
    }
    pub fn minus(self, other: Self) -> Option<Self> {
        Self::new(self.n.checked_mul(other.d)?.checked_sub(other.n.checked_mul(self.d)?)?, self.d.checked_mul(other.d)?)
    }
    pub fn over(self, other: Self) -> Option<Self> {
        Self::new(self.n.checked_mul(other.d)?, self.d.checked_mul(other.n)?)
    }
    pub fn times(self, k: i128) -> Option<Self> { Self::new(self.n.checked_mul(k)?, self.d) }
    /// An engine amount: an integer or numerator/denominator, either optionally negative.
    pub fn parse_exact(text: &str) -> Option<Self> {
        let (n, d) = text.split_once('/').unwrap_or((text, "1"));
        Self::new(n.parse().ok()?, d.parse().ok()?)
    }
    /// Canonical signed decimal with at most `places` places: no plus, no leading zeros, no
    /// trailing zeros, no "-0", at most twelve whole digits.
    pub fn parse_decimal(text: &str, places: usize) -> Option<Self> {
        let (negative, body) = match text.strip_prefix('-') { Some(rest) => (true, rest), None => (false, text) };
        let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
        let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty() || whole.len() > 12 || !digits(whole) || !digits(fraction) || fraction.len() > places
            || (whole.len() > 1 && whole.starts_with('0')) || fraction.ends_with('0') || (body.contains('.') && fraction.is_empty()) {
            return None;
        }
        let scale = 10i128.pow(fraction.len() as u32);
        let tail: i128 = if fraction.is_empty() { 0 } else { fraction.parse().ok()? };
        let magnitude = whole.parse::<i128>().ok()?.checked_mul(scale)?.checked_add(tail)?;
        if negative && magnitude == 0 { return None; }
        Self::new(if negative { -magnitude } else { magnitude }, scale)
    }
    /// Rounded half away from zero to `places`, trailing zeros removed.
    pub fn decimal(self, places: u32) -> String {
        let scale = 10i128.pow(places);
        let scaled = self.n.saturating_mul(scale);
        let half = self.d / 2;
        let q = if scaled >= 0 { scaled.saturating_add(half) / self.d } else { -((-scaled).saturating_add(half) / self.d) };
        let sign = if q < 0 { "-" } else { "" };
        let q = q.abs();
        let text = if places == 0 {
            q.to_string()
        } else {
            let fraction = format!("{:0width$}", q % scale, width = places as usize);
            format!("{}.{fraction}", q / scale).trim_end_matches('0').trim_end_matches('.').to_string()
        };
        if text == "0" { text } else { format!("{sign}{text}") }
    }
    /// The exact value for provenance: an integer, or a reduced numerator/denominator.
    pub fn exact(self) -> String { if self.d == 1 { self.n.to_string() } else { format!("{}/{}", self.n, self.d) } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detail { Activity, Wbs }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status { Enabled, Disabled }

/// Optional monitor window on current dates. An activity is reviewed unless its
/// current start is after `to` or its current finish is before `from`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

pub fn date(text: &str) -> Result<chrono::NaiveDateTime, String> {
    let bad = || format!("Window dates use YYYY-MM-DD HH:MM, got {:?}", text.chars().take(32).collect::<String>());
    let parsed = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").map_err(|_| bad())?;
    if parsed.format("%Y-%m-%d %H:%M").to_string() != text {
        return Err(bad());
    }
    Ok(parsed)
}

/// The dates a window expression counts from (ISSUES-THRESH-3): the current date (day precision), the data date,
/// the project's planned start and its finish (Must Finish By, or else the latest current finish).
#[derive(Clone, Copy, Debug)]
pub struct Anchors {
    pub current: chrono::NaiveDateTime,
    pub data_date: chrono::NaiveDateTime,
    pub project_start: chrono::NaiveDateTime,
    pub project_finish: Option<chrono::NaiveDateTime>,
}

/// A window bound written as a date expression: `CD`, `DD`, `PS` or `PF`, optionally followed by `+` or `-`, a
/// whole number up to 9999 and a unit `d`, `w`, `m` or `y` (for example `DD-2w`, `PS + 1m`). Returns the anchor,
/// the signed count and the unit. None for anything else (a fixed date is checked by `date`).
fn expression(text: &str) -> Option<(&'static str, i64, char)> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let upper = compact.to_ascii_uppercase();
    let anchor = ["CD", "DD", "PS", "PF"].into_iter().find(|a| upper.starts_with(a))?;
    let rest = &compact[2..];
    if rest.is_empty() {
        return Some((anchor, 0, 'd'));
    }
    let (sign, body) = match rest.chars().next()? {
        '+' => (1, &rest[1..]),
        '-' => (-1, &rest[1..]),
        _ => return None,
    };
    let unit = body.chars().last()?.to_ascii_lowercase();
    let digits = &body[..body.len() - 1];
    if !"dwmy".contains(unit) || digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((anchor, sign * digits.parse::<i64>().ok()?, unit))
}

/// Check one window bound: a fixed `YYYY-MM-DD HH:MM` date or a date expression.
pub fn window_bound(text: &str) -> Result<(), String> {
    if expression(text).is_some() {
        return Ok(());
    }
    date(text).map(|_| ()).map_err(|_| format!("Window bounds use YYYY-MM-DD HH:MM or a date expression such as DD, DD-2w, PS+1m or CD+10d (anchors CD, DD, PS, PF; units d, w, m, y), got {:?}", text.chars().take(32).collect::<String>()))
}

/// The date a window bound stands for on the given anchors.
pub fn resolve_bound(text: &str, anchors: &Anchors) -> Result<chrono::NaiveDateTime, String> {
    let Some((anchor, count, unit)) = expression(text) else { return date(text) };
    let base = match anchor {
        "CD" => anchors.current,
        "DD" => anchors.data_date,
        "PS" => anchors.project_start,
        _ => anchors.project_finish.ok_or("PF needs a project finish: set Must Finish By or Schedule the project")?,
    };
    let out_of_range = || format!("{text} is out of the supported date range");
    let shifted = match unit {
        'd' => base.checked_add_signed(chrono::TimeDelta::days(count)),
        'w' => base.checked_add_signed(chrono::TimeDelta::days(count * 7)),
        _ => {
            let months = if unit == 'y' { count * 12 } else { count };
            let span = chrono::Months::new(months.unsigned_abs() as u32);
            if months >= 0 { base.checked_add_months(span) } else { base.checked_sub_months(span) }
        }
    };
    shifted.ok_or_else(out_of_range)
}

impl Window {
    pub fn validate(&self) -> Result<(), String> {
        for bound in [&self.from, &self.to].into_iter().flatten() {
            window_bound(bound)?;
        }
        let fixed = |b: &Option<String>| b.as_deref().filter(|t| expression(t).is_none()).map(date).transpose();
        match (&self.from, &self.to) {
            (None, None) => Err("A monitor window needs a from date, a to date or both; omit the window for no limit".into()),
            _ => match (fixed(&self.from)?, fixed(&self.to)?) {
                (Some(a), Some(b)) if a > b => Err("Monitor window from date is after its to date".into()),
                _ => Ok(()),
            },
        }
    }
    /// The window with every expression replaced by its date on these anchors (ISSUES-THRESH-3); refuses a from
    /// date after the to date once both are known.
    pub fn resolve(&self, anchors: &Anchors) -> Result<Window, String> {
        let show = |d: chrono::NaiveDateTime| d.format("%Y-%m-%d %H:%M").to_string();
        let from = self.from.as_deref().map(|t| resolve_bound(t, anchors)).transpose()?;
        let to = self.to.as_deref().map(|t| resolve_bound(t, anchors)).transpose()?;
        if let (Some(a), Some(b)) = (from, to) {
            if a > b {
                return Err(format!("The monitor window resolves to {} through {}; its from date is after its to date", show(a), show(b)));
            }
        }
        Ok(Window { from: from.map(show), to: to.map(show) })
    }
    /// True when the activity lies outside the window. Missing dates are the caller's concern.
    pub fn excludes(&self, start: chrono::NaiveDateTime, finish: chrono::NaiveDateTime) -> Result<bool, String> {
        let from = self.from.as_deref().map(date).transpose()?;
        let to = self.to.as_deref().map(date).transpose()?;
        Ok(to.is_some_and(|to| start > to) || from.is_some_and(|from| finish < from))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Threshold {
    pub id: String,
    pub parameter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lower: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upper: Option<String>,
    pub detail: Detail,
    pub wbs_id: String,
    pub status: Status,
    #[serde(default, skip_serializing_if = "normal")]
    pub priority: IssuePriority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_resource_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    /// A saved Tracking layout (Tools > Tracking Layouts) to open the threshold's issues in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracking_layout: Option<String>,
    /// The SAM user answerable for the threshold's issues: a user name on a shared server, any
    /// name when standalone. SAM does not use OBS managers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responsible_user: Option<String>,
}

fn normal(p: &IssuePriority) -> bool { *p == IssuePriority::Normal }

/// Signed hours text as exact minutes, within the admitted range.
pub fn bound(text: &str) -> Result<i64, String> {
    let bad = || format!("Threshold bounds are signed hours with at most minute precision, got {:?}", text.chars().take(32).collect::<String>());
    let minutes = crate::work_time::parse_minutes(text).map_err(|_| bad())?;
    if crate::work_time::format_minutes(minutes) != text {
        return Err(bad());
    }
    if minutes.abs() > MAX_BOUND_HOURS * 60 {
        return Err(format!("Threshold bounds are limited to {MAX_BOUND_HOURS} hours either way"));
    }
    Ok(minutes)
}

impl Threshold {
    pub fn validate(&self) -> Result<Parameter, String> {
        crate::expenses::identity(&self.id).map_err(|_| "Threshold IDs require 1-40 ASCII letters, digits, dots, underscores or hyphens".to_string())?;
        let parameter = Parameter::parse(&self.parameter)?;
        if self.wbs_id.is_empty() || self.wbs_id.len() > 128 || self.wbs_id.chars().any(char::is_control) {
            return Err("Threshold WBS must be a WBS ID".into());
        }
        if let Some(owner) = &self.owner_resource_id {
            crate::expenses::identity(owner).map_err(|_| "Threshold owner must be a resource ID".to_string())?;
        }
        for (label, text) in [("Tracking layout", &self.tracking_layout), ("Responsible user", &self.responsible_user)] {
            if let Some(text) = text {
                if text.trim().is_empty() || text.chars().count() > 100 || text.chars().any(char::is_control) || text.trim() != text {
                    return Err(format!("{label} must be 1-100 characters without control characters or surrounding spaces"));
                }
            }
        }
        let (lower, upper) = self.bounds(parameter)?;
        match (lower, upper) {
            (None, None) => return Err("A threshold needs a lower bound, an upper bound or both".into()),
            (Some(l), Some(u)) if l.compare(u) != Some(std::cmp::Ordering::Less) => return Err("A threshold's lower bound must be below its upper bound".into()),
            _ => {}
        }
        if let Some(window) = &self.window {
            window.validate()?;
        }
        Ok(parameter)
    }
    /// The bounds as exact values in the parameter's unit: hours at minute precision, or
    /// canonical decimals (two places, four for ratios, at most twelve whole digits).
    pub fn bounds(&self, parameter: Parameter) -> Result<(Option<Frac>, Option<Frac>), String> {
        let unit = parameter.unit();
        let one = |text: &str| -> Result<Frac, String> {
            if unit == Unit::Hours {
                return Frac::new(i128::from(bound(text)?), 60).ok_or_else(|| "Threshold bound out of range".to_string());
            }
            Frac::parse_decimal(text, unit.places()).ok_or_else(|| format!(
                "Threshold bounds for {} are canonical signed decimals with at most {} places and twelve whole digits, got {:?}",
                parameter.label(), unit.places(), text.chars().take(32).collect::<String>()
))
        };
        Ok((self.lower.as_deref().map(one).transpose()?, self.upper.as_deref().map(one).transpose()?))
    }
    /// Inclusive test of an hours value in minutes: at or below the lower bound, or at or above the upper bound.
    pub fn violated(&self, minutes: i64) -> Result<bool, String> {
        let value = Frac::new(i128::from(minutes), 60).ok_or("Threshold value out of range")?;
        self.violated_value(&value)
    }
    /// The same test for an exact value in the parameter's own unit.
    pub fn violated_value(&self, value: &Frac) -> Result<bool, String> {
        let (lower, upper) = self.bounds(Parameter::parse(&self.parameter)?)?;
        let order = |bound: Frac| value.compare(bound).ok_or_else(|| "Threshold value out of range".to_string());
        let low = match lower { Some(l) => order(l)? != std::cmp::Ordering::Greater, None => false };
        let high = match upper { Some(u) => order(u)? != std::cmp::Ordering::Less, None => false };
        Ok(low || high)
    }
}

/// One evaluated threshold within a check, with its outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evaluated {
    pub threshold_id: String,
    pub threshold_sha256: String,
    pub status: Status,
    pub activities_in_scope: usize,
    pub outside_window: usize,
    pub without_value: usize,
    pub within_bounds: usize,
    pub generated: Vec<String>,
    pub already_reported: Vec<Reported>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reported {
    /// Empty for a WBS-level threshold, which names `wbs_id` instead.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub activity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_id: Option<String>,
    pub issue_id: String,
}

/// A durable record of one check run: what was evaluated, against which saved state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub sequence: u64,
    pub source_revision: i64,
    pub data_date: String,
    pub calculation_input_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_override: Option<Window>,
    pub thresholds: Vec<Evaluated>,
}

/// A removed record, kept exactly so Undo restores it. The position is an ordering hint only;
/// records are restored by their IDs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Positioned { pub position: usize, pub record: Value }

/// A durable record of one threshold removal: the threshold and its provenance records
/// (`records`) and its generated issues (`issues`), all exactly as they were, except that
/// the Activity IDs they hold follow later renumbers, cut moves and ID edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Removal {
    pub sequence: u64,
    pub threshold_id: String,
    pub records: Vec<Positioned>,
    pub issues: Vec<Positioned>,
    /// Set when an activity named by the held provenance or held issue links is deleted.
    /// Undo of this removal then refuses for good, even after another activity is given
    /// the same ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_activity: Option<String>,
}

impl Removal {
    /// Visit every Activity ID the held records name: each held provenance record's
    /// activity and each held issue's activity links.
    fn each_activity_id(&mut self, f: &mut impl FnMut(&mut Value)) {
        for held in &mut self.records {
            if kind(&held.record) == Some(GENERATED_KIND) {
                if let Some(id) = held.record.get_mut("activity_id") {
                    f(id);
                }
            }
        }
        for held in &mut self.issues {
            if let Some(Value::Array(ids)) = held.record.get_mut("activity_ids") {
                ids.iter_mut().for_each(&mut *f);
            }
        }
    }

    pub fn names_activity(&self, activity: &str) -> bool {
        let mut found = false;
        self.clone().each_activity_id(&mut |id| found |= id.as_str() == Some(activity));
        found
    }
}

/// Provenance of one generated issue. The issue itself is an ordinary project issue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generated {
    pub check: u64,
    pub issue_id: String,
    /// SHA-256 of the issue record as generated, without its activity link; undo refuses
    /// once the issue changes.
    pub issue_sha256: String,
    pub threshold_id: String,
    pub threshold_sha256: String,
    pub parameter: String,
    /// The activity the issue was generated for. It follows renumber and cut moves. Empty when
    /// the threshold's detail is WBS: the issue then has no activity link and `wbs_id` is set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub activity_id: String,
    /// The WBS element a WBS-level threshold generated the issue for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_id: Option<String>,
    /// The value in the parameter's unit: hours (minute text) for hour parameters; otherwise an
    /// exact integer or numerator/denominator in days, money, percent or ratio.
    pub value_hours: String,
    /// `days`, `money`, `percent` or `ratio`; absent for hour parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lower: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upper: Option<String>,
    pub source_revision: i64,
    pub data_date: String,
    pub calculation_input_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_finish: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
}

impl Generated {
    /// True while the issue still carries exactly the link it was generated with: its one
    /// activity, or none for a WBS-level issue.
    pub fn links_unchanged(&self, issue: &Value) -> bool {
        if self.wbs_id.is_some() {
            issue.get("activity_ids").is_none()
        } else {
            issue.get("activity_ids") == Some(&Value::Array(vec![Value::String(self.activity_id.clone())]))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record { Threshold(Threshold), Check(Check), Removal(Removal), Generated(Generated) }

impl Record {
    pub fn sequence(&self) -> Option<u64> {
        match self {
            Self::Check(c) => Some(c.sequence),
            Self::Removal(r) => Some(r.sequence),
            _ => None,
        }
    }
}

fn kind(value: &Value) -> Option<&str> { value.get("kind").and_then(Value::as_str) }

pub fn recognized(value: &Value) -> bool { matches!(kind(value), Some(THRESHOLD_KIND | CHECK_KIND | REMOVAL_KIND | GENERATED_KIND)) }

pub fn read_record(value: &Value) -> Result<Record, String> {
    let mut object = value.as_object().cloned().ok_or("Unrecognized threshold record; original retained")?;
    let kind = object.remove("kind").and_then(|v| v.as_str().map(str::to_owned));
    let body = Value::Object(object);
    match kind.as_deref() {
        Some(THRESHOLD_KIND) => serde_json::from_value(body).map(Record::Threshold).map_err(|_| "Malformed threshold; original retained".into()),
        Some(CHECK_KIND) => serde_json::from_value(body).map(Record::Check).map_err(|_| "Malformed threshold check record; original retained".into()),
        Some(REMOVAL_KIND) => serde_json::from_value(body).map(Record::Removal).map_err(|_| "Malformed threshold removal record; original retained".into()),
        Some(GENERATED_KIND) => serde_json::from_value(body).map(Record::Generated).map_err(|_| "Malformed threshold issue record; original retained".into()),
        _ => Err("Unrecognized threshold record; original retained".into()),
    }
}

pub fn write_record(record: &Record) -> Result<Value, String> {
    let (mut value, kind) = match record {
        Record::Threshold(t) => { t.validate()?; (serde_json::to_value(t).map_err(|e| e.to_string())?, THRESHOLD_KIND) }
        Record::Check(c) => (serde_json::to_value(c).map_err(|e| e.to_string())?, CHECK_KIND),
        Record::Removal(r) => (serde_json::to_value(r).map_err(|e| e.to_string())?, REMOVAL_KIND),
        Record::Generated(g) => (serde_json::to_value(g).map_err(|e| e.to_string())?, GENERATED_KIND),
    };
    value.as_object_mut().ok_or("Could not encode threshold record")?.insert("kind".into(), kind.into());
    Ok(value)
}

pub fn threshold_sha256(t: &Threshold) -> Result<String, String> {
    Ok(crate::sha256(&serde_json::to_vec(&write_record(&Record::Threshold(t.clone()))?).map_err(|e| e.to_string())?))
}

/// SHA-256 of an issue record without its activity link, which renumber and cut may move.
pub fn issue_sha256(record: &Value) -> Result<String, String> {
    let mut object = record.as_object().cloned().ok_or("Malformed issue record; original retained")?;
    object.remove("activity_ids");
    Ok(crate::sha256(&serde_json::to_vec(&Value::Object(object)).map_err(|e| e.to_string())?))
}

fn known_issue_ids(doc: &ProjectDocument) -> BTreeSet<String> {
    doc.project_issues
.iter()
.filter(|r| kind(r) == Some(crate::project_issues::RECORD_KIND))
.filter_map(|r| r.get("id").and_then(Value::as_str).map(str::to_owned))
.collect()
}

fn validate_records(doc: &ProjectDocument, records: &[Record]) -> Result<(), String> {
    let (mut ids, mut exact, mut history, mut generated) = (BTreeSet::new(), BTreeSet::new(), Vec::new(), BTreeSet::new());
    let issues = known_issue_ids(doc);
    for record in records {
        if let Record::Threshold(t) = record {
            t.validate()?;
            if !ids.insert(t.id.to_ascii_lowercase()) {
                return Err("Duplicate threshold ID (ignoring case)".into());
            }
            exact.insert(t.id.clone());
            if !doc.input.wbs.iter().any(|w| w.id == t.wbs_id) {
                return Err(format!("Threshold {} names unknown WBS {}", t.id, t.wbs_id));
            }
            if t.owner_resource_id.as_ref().is_some_and(|id| !doc.resource_directory.iter().any(|r| &r.id == id)) {
                return Err(format!("Threshold {} owner must reference a saved project resource", t.id));
            }
        }
    }
    if ids.len() > MAX_THRESHOLDS {
        return Err(format!("A project keeps at most {MAX_THRESHOLDS} thresholds"));
    }
    for record in records {
        match record {
            Record::Threshold(_) => {}
            Record::Check(c) => {
                if c.sequence == 0 { return Err("Malformed threshold check record; original retained".into()); }
                history.push(c.sequence);
            }
            Record::Removal(r) => {
                let threshold = r.records.iter().filter(|p| matches!(read_record(&p.record), Ok(Record::Threshold(t)) if t.id == r.threshold_id)).count();
                let provenance = r.records.iter().filter(|p| matches!(read_record(&p.record), Ok(Record::Generated(g)) if g.threshold_id == r.threshold_id)).count();
                if r.sequence == 0 || threshold != 1 || threshold + provenance != r.records.len() || provenance != r.issues.len()
                    || r.deleted_activity.as_deref().is_some_and(str::is_empty)
                    || r.issues.iter().any(|p| p.record.get("kind").and_then(Value::as_str) != Some(crate::project_issues::RECORD_KIND))
                {
                    return Err("Malformed threshold removal record; original retained".into());
                }
                history.push(r.sequence);
            }
            Record::Generated(g) => {
                if g.check == 0 || !generated.insert(g.issue_id.to_ascii_lowercase()) {
                    return Err("Malformed threshold issue record; original retained".into());
                }
                if !issues.contains(&g.issue_id) {
                    return Err(format!("Threshold issue provenance names missing issue {}", g.issue_id));
                }
                if !exact.contains(&g.threshold_id) {
                    return Err(format!("Threshold issue provenance names missing threshold {}", g.threshold_id));
                }
                match &g.wbs_id {
                    Some(wbs) => {
                        if !g.activity_id.is_empty() || !doc.input.wbs.iter().any(|w| &w.id == wbs) {
                            return Err(format!("Threshold issue provenance names missing WBS {wbs}"));
                        }
                    }
                    None => {
                        if !doc.input.activities.iter().any(|a| a.id == g.activity_id) {
                            return Err(format!("Threshold issue provenance names missing activity {}", g.activity_id));
                        }
                    }
                }
            }
        }
    }
    if history.len() > MAX_HISTORY || history.windows(2).any(|w| w[0] >= w[1]) {
        return Err(format!("Threshold history records must be unique, ordered and at most {MAX_HISTORY}"));
    }
    Ok(())
}

/// Known records must be valid and their references must exist; unknown records stay
/// as retained opaque input.
pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    if doc.thresholds.is_empty() {
        return Ok(());
    }
    let known = doc.thresholds.iter().filter(|v| recognized(v)).map(read_record).collect::<Result<Vec<_>, _>>()?;
    validate_records(doc, &known)
}

/// Editing requires every record to be understood by this build.
pub fn edit_document(doc: &ProjectDocument) -> Result<Vec<Record>, String> {
    validate_document(doc)?;
    doc.thresholds.iter().map(read_record).collect()
}

/// Next history sequence: above every check, removal and provenance number ever kept.
pub fn next_sequence(records: &[Record]) -> u64 {
    records.iter().filter_map(|r| match r {
        Record::Generated(g) => Some(g.check),
        other => other.sequence(),
    }).max().unwrap_or(0) + 1
}

/// Keep at most MAX_HISTORY history records, dropping the oldest. Provenance stays.
pub fn prune_history(doc: &mut ProjectDocument) {
    loop {
        let history: Vec<usize> = doc.thresholds.iter().enumerate()
.filter(|(_, v)| matches!(kind(v), Some(CHECK_KIND | REMOVAL_KIND)))
.map(|(i, _)| i)
.collect();
        if history.len() <= MAX_HISTORY {
            return;
        }
        doc.thresholds.remove(history[0]);
    }
}

/// A single activity delete or Activity ID change refuses while live provenance names the
/// activity, or while an unrecognized threshold record exists. Records held for Undo of a
/// removal never refuse: they follow ID changes and a delete invalidates them.
pub fn require_unreferenced(doc: &ProjectDocument, activity: &str) -> Result<(), String> {
    for value in &doc.thresholds {
        match read_record(value) {
            Err(_) => return Err("Activities cannot be deleted or renamed while unrecognized threshold records exist; threshold data remains unchanged".into()),
            Ok(Record::Generated(g)) if g.activity_id == activity => {
                return Err(format!("Activity {activity} has threshold issue {}; remove that issue first", g.issue_id));
            }
            Ok(_) => {}
        }
    }
    Ok(())
}

/// Rewrite each record with `edit`; only records it changes are re-encoded, so every other
/// stored value stays byte-identical. Unrecognized records refuse before anything changes,
/// because the activities they name cannot be followed.
fn edit_records(doc: &mut ProjectDocument, refusal: &str, mut edit: impl FnMut(&mut Record)) -> Result<(), String> {
    if doc.thresholds.iter().any(|value| read_record(value).is_err()) {
        return Err(refusal.into());
    }
    for value in &mut doc.thresholds {
        let mut record = read_record(value)?;
        let before = record.clone();
        edit(&mut record);
        if record != before {
            *value = write_record(&record)?;
        }
    }
    Ok(())
}

/// Carry every Activity ID the threshold records hold with activities whose IDs change
/// (renumber, cut moves and single ID edits), all at once so swaps never collide: live
/// provenance, the provenance and issue links held in removal records, and the activities
/// a check listed as already reported.
pub fn remap_activity_ids(doc: &mut ProjectDocument, moved: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    let rename = |id: &mut String| {
        if let Some(new) = moved.get(id.as_str()) {
            *id = new.clone();
        }
    };
    edit_records(doc, "Activity IDs cannot change while unrecognized threshold records exist; threshold data remains unchanged", |record| match record {
        Record::Generated(g) => rename(&mut g.activity_id),
        Record::Removal(r) => r.each_activity_id(&mut |id| {
            if let Some(new) = id.as_str().and_then(|old| moved.get(old)) {
                *id = Value::String(new.clone());
            }
        }),
        Record::Check(c) => c.thresholds.iter_mut().flat_map(|t| &mut t.already_reported).for_each(|r| rename(&mut r.activity_id)),
        Record::Threshold(_) => {}
    })
}

/// A deleted activity is never restored by Undo, even onto a later activity given its ID:
/// each removal record whose held provenance or issue links name it is marked, and Undo of
/// that removal then refuses.
pub fn forget_deleted_activity(doc: &mut ProjectDocument, activity: &str) -> Result<(), String> {
    edit_records(doc, "Activities cannot be deleted while unrecognized threshold records exist; threshold data remains unchanged", |record| {
        if let Record::Removal(r) = record {
            if r.deleted_activity.is_none() && r.names_activity(activity) {
                r.deleted_activity = Some(activity.to_owned());
            }
        }
    })
}

pub const ADMISSION_REFUSED: &str = "Thresholds, threshold history and generated-issue provenance enter a project only through the reviewed thresholds workflow; this import, seed or baseline restore carries them, so nothing was written";
pub const RECOVERY_REFUSED: &str = "Recovery would change thresholds, threshold history or generated-issue provenance; use the reviewed thresholds workflow. Nothing was changed";

/// Import, server seed and baseline restore create a project from outside the reviewed
/// thresholds workflow, so they refuse any incoming threshold record.
pub fn require_reviewed_admission(doc: &ProjectDocument) -> Result<(), String> {
    if doc.thresholds.is_empty() { Ok(()) } else { Err(ADMISSION_REFUSED.into()) }
}

/// Revision recovery proceeds only when it leaves the threshold records exactly as the
/// current head holds them. `current` is None when the head cannot be verified, and then
/// only a revision without threshold records can be recovered.
pub fn require_unchanged_by_recovery(current: Option<&[Value]>, incoming: &ProjectDocument) -> Result<(), String> {
    let unchanged = match current {
        Some(head) => head == incoming.thresholds.as_slice(),
        None => incoming.thresholds.is_empty(),
    };
    if unchanged { Ok(()) } else { Err(RECOVERY_REFUSED.into()) }
}

/// Drop the provenance of a removed issue, so the issue path stays the only issue store.
pub fn forget_issue(doc: &mut ProjectDocument, issue_id: &str) {
    doc.thresholds.retain(|value| !matches!(read_record(value), Ok(Record::Generated(g)) if g.issue_id.eq_ignore_ascii_case(issue_id)));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn threshold() -> Threshold {
        Threshold { id: "T1".into(), parameter: "total_float_hours".into(), lower: Some("-8".into()), upper: Some("40".into()), detail: Detail::Activity, wbs_id: "ROOT".into(), status: Status::Enabled, priority: IssuePriority::High, owner_resource_id: None, window: None, tracking_layout: None, responsible_user: None }
    }
    #[test]
    fn decimal_units_exact_values_and_canonical_bounds() {
        let money = Threshold { parameter: "cost_variance".into(), lower: Some("-1500.5".into()), upper: Some("200".into()), ..threshold() };
        assert_eq!(money.validate(), Ok(Parameter::CostVariance));
        // -1500.5 is -3001/2: at the lower bound is a violation, just above it is not.
        assert!(money.violated_value(&Frac::new(-3001, 2).unwrap()).unwrap());
        assert!(!money.violated_value(&Frac::new(-3000, 2).unwrap()).unwrap());
        assert!(money.violated_value(&Frac::new(200, 1).unwrap()).unwrap());
        assert!(!money.violated_value(&Frac::new(0, 1).unwrap()).unwrap());
        let ratio = Threshold { parameter: "cost_performance_index".into(), lower: Some("1".into()), upper: None, ..threshold() };
        assert!(ratio.violated_value(&Frac::new(9, 10).unwrap()).unwrap() && ratio.violated_value(&Frac::new(1, 1).unwrap()).unwrap() && !ratio.violated_value(&Frac::new(11, 10).unwrap()).unwrap());
        for bad in ["1.00", "01", "+1", "-0", "1.", ".5", "1.00001", "1e3", "1234567890123", ""] {
            assert!(Threshold { lower: Some(bad.into()), upper: None, ..ratio.clone() }.validate().is_err(), "{bad:?}");
        }
        let days = Threshold { parameter: "total_float_days".into(), lower: Some("-1.25".into()), upper: Some("3".into()), ..threshold() };
        assert!(days.validate().is_ok() && Threshold { lower: Some("-1.255".into()), ..days.clone() }.validate().is_err());
        assert_eq!(Frac::new(-2, 3).unwrap().decimal(2), "-0.67");
        assert_eq!(Frac::new(1, 1).unwrap().decimal(2), "1");
        assert_eq!(Frac::new(7, 2).unwrap().exact(), "7/2");
        assert_eq!(Frac::parse_exact("-6/4").unwrap().exact(), "-3/2");
        assert!(Frac::parse_exact("1/0").is_none());
        for bad in ["", " Review", "a\tb"] {
            assert!(Threshold { tracking_layout: Some(bad.into()), ..threshold() }.validate().is_err());
            assert!(Threshold { responsible_user: Some(bad.into()), ..threshold() }.validate().is_err());
        }
        assert!(Threshold { tracking_layout: Some("Weekly".into()), responsible_user: Some("pm.lead".into()), ..threshold() }.validate().is_ok());
    }
    #[test]
    fn bounds_parameters_windows_and_inclusive_test() {
        let t = threshold();
        assert_eq!(t.validate(), Ok(Parameter::TotalFloatHours));
        assert!(t.violated(-480).unwrap() && t.violated(2400).unwrap() && !t.violated(-479).unwrap() && !t.violated(2399).unwrap());
        for (lower, upper) in [(None, None), (Some("8"), Some("8")), (Some("9"), Some("8")), (Some("100000.5"), None), (Some("0.333"), None), (Some("8.0"), None), (Some("+1"), None)] {
            let bad = Threshold { lower: lower.map(Into::into), upper: upper.map(Into::into), ..threshold() };
            assert!(bad.validate().is_err(), "{lower:?} {upper:?}");
        }
        assert!(Threshold { lower: Some("-100000".into()), upper: Some("100000".into()), ..threshold() }.validate().is_ok());
        assert!(Threshold { parameter: "cost_varience".into(), ..threshold() }.validate().unwrap_err().contains("Unsupported threshold parameter"));
        assert!(Threshold { detail: Detail::Wbs, ..threshold() }.validate().is_ok());
        let window = |from: Option<&str>, to: Option<&str>| Window { from: from.map(Into::into), to: to.map(Into::into) };
        assert!(window(None, None).validate().is_err() && window(Some("2025-01-07 08:00"), Some("2025-01-06 08:00")).validate().is_err());
        assert!(window(Some("2025-1-06 08:00"), None).validate().is_err());
        let w = window(Some("2025-01-06 08:00"), Some("2025-01-08 17:00"));
        let d = |s| date(s).unwrap();
        assert!(!w.excludes(d("2025-01-08 17:00"), d("2025-01-09 17:00")).unwrap() && w.excludes(d("2025-01-08 17:01"), d("2025-01-09 17:00")).unwrap());
        assert!(!w.excludes(d("2025-01-01 08:00"), d("2025-01-06 08:00")).unwrap() && w.excludes(d("2025-01-01 08:00"), d("2025-01-06 07:59")).unwrap());
        let duration = Threshold { parameter: "duration_percent_of_original".into(), lower: Some("50".into()), upper: Some("120.5".into()), ..threshold() };
        assert_eq!(duration.validate(), Ok(Parameter::DurationPercentOfOriginal));
        assert!(!Parameter::DurationPercentOfOriginal.needs_cost() && Parameter::DurationPercentOfOriginal.needs_duration());
        assert!(duration.violated_value(&Frac::new(241, 2).unwrap()).unwrap());
        assert!(!duration.violated_value(&Frac::new(100, 1).unwrap()).unwrap());
        assert_eq!(Frac::new(1, 3).unwrap().plus(Frac::new(1, 6).unwrap()), Frac::new(1, 2));
        let mut value = write_record(&Record::Threshold(t)).unwrap();
        value["future"] = true.into();
        assert!(read_record(&value).is_err());
    }
}
