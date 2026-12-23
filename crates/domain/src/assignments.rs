//! Sam-owned exact hour inputs and separately calculated allocation results.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const RESULT_FIELD: &str = "sam_resource_calculation_v1";
pub const LATE_WINDOW_FIELD: &str = "sam_resource_late_windows_v1";
/// A Level of Effort's assignments' Remaining Late Finish where it is the start form of the activity's late finish (r12 late7,
/// `sam_engine::compat` loe_wbs `backward`); absent when the assignments hold the activity's late finish.
pub const LOE_ROW_LATE_FIELD: &str = "sam_loe_row_late_finish_v1";
/// `sam_engine::compat` resource_dependent `annotate`), for the exporter to write where the file has no Planned dates.
pub const PLANNED_FIELD: &str = "sam_resource_planned_v1";

/// The activity's Planned Start and Finish and each assignment's Planned Start; `planned_units_per_hour` (exact) is
/// set only where it differs from the assignment's `ResourceCalculation` one, empty otherwise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePlanned {
    pub start: String,
    pub finish: String,
    pub assignments: Vec<ResourcePlannedRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePlannedRow {
    pub resource_id: String,
    pub start: String,
    pub planned_units_per_hour: String,
    /// The assignment's own Planned Finish (rdalap3: its calendar's last finish at or before the activity's Planned Finish,
    /// the activity's own where its calendar works on from there); empty in values written before it existed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub finish: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceLateWindow {
    pub resource_id: String,
    pub work_hours: u32,
    pub late_start: String,
    pub late_finish: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceCalculation {
    pub resource_id: String,
    /// Exact reduced rational allocation, or original exact decimal fixed rate.
    pub planned_units_per_hour: String,
    pub remaining_units_per_hour: String,
    pub start: String,
    pub finish: String,
    /// Rdqty: a not-started Resource Dependent assignment's remaining and planned units were re-derived
    /// at import as Units/Time times the placed working time over the import window's: the units are scaled by
    /// `[placed minutes, import-window minutes]` (a zero import window gives `[0, 1]`: no units).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_units_scale: Option<[i64; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceAssignment {
    /// Which of the resource's price types prices this assignment, and an optional price of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<AssignmentPricing>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub distribution:Option<crate::resource_distribution::AssignmentDistribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_cost: Option<crate::costs::Money>,
    /// The Planned (Budgeted) Cost held apart from the units and the price (TASKRSRC cost_qty_link_flag N): Global
    /// Change's Planned Cost write (gcspecs, the 25.12 release: Budgeted Cost x 1.1 changed target_cost and remain_cost, left
    /// the units and the price, and unlinked the cost). None: the cost follows the units. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_cost: Option<crate::costs::Money>,
    pub kind: AssignmentKind,
    pub resource_id: String,
    pub planned_units_hours: String,
    pub remaining_units_hours: String,
    /// Explicit work reported by the planner; never derived from estimates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_units_hours: Option<String>,
    /// Explicit scenario input; Task Dependent Schedule still derives allocation rates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_units_per_hour: Option<String>,
    /// This assignment is its activity's primary resource (TASK.rsrc_id).
    /// At most one per activity; see `primary_resource.rs`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub primary: bool,
    /// The standard behaviour "Drive activity dates" (TASKRSRC drive_flag, inferred from the 22.12 help). Only a driving
    /// assignment sets a Resource Dependent activity's dates; a nondriving one is
    /// scheduled inside them. Default true, omitted from saved bytes when true.
    #[serde(default = "driving_default", skip_serializing_if = "is_driving")]
    pub drives_activity: bool,
    /// The assignment's overtime factor (TASKRSRC.ot_factor); copied from the resource by Recalculate Assignment Costs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overtime_factor: Option<String>,
    /// Explicit actual overtime hours (TASKRSRC.act_ot_qty), part of the actual work; priced by the overtime factor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_overtime_units_hours: Option<String>,
    /// ResourceAssignment ActualStartDate and ActualFinishDate), as the progress source records them, YYYY-MM-DD HH:MM.
    /// Kept and written back; Schedule places the remaining work from the activity's progress, as the 25.12 release did with
    /// (SAM's rule, unverified). Older files omit them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_finish: Option<String>,
    /// The standard remaining Units/Time when the standard behaviour holds it apart from the planned one (`fixed_units_per_hour`), as the file
    /// writes it (TASKRSRC remain_qty_per_hr; real-expressway, the 7.0 release: 3,454 of 3,519 rows differ from
    /// target_qty_per_hr, all Not Started). None: the planned rate. Exact decimal text, zero for no remaining work.
    /// Schedule writes it back instead of dividing units by duration. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_units_per_hour: Option<String>,
    /// The assignment's own Planned and Remaining Duration when they differ from its activity's (the standard behaviour keeps an
    /// assignment duration: its units over its Units/Time; real-expressway: 56 assignments end before their
    /// activity). None: the activity's. Schedule starts the assignment with its activity and spans this many working
    /// hours of the activity calendar; its late dates end at the activity's late finish. Older files omit them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_duration_hours: Option<crate::schedule::Hours>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_duration_hours: Option<crate::schedule::Hours>,
    /// A Resource Dependent assignment's lag (TASKRSRC target_lag_drtn_hr_cnt / relag_drtn_hr_cnt), exact decimal
    /// hours text: the assignment starts this much working time after its activity's start and spreads its units
    /// over the rest of the activity's duration.
    /// None: no lag. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_hours: Option<String>,
    /// A Resource Dependent assignment's Planned Start as the XER holds it (TASKRSRC target_start_date, YYYY-MM-DD HH:MM).
    /// 6.5 h at 2.46 an hour at import, before Schedule): it starts at the first working time of the resource's calendar at or
    /// after this date and ends where the activity's remaining duration, counted on the activity's calendar from this date,
    /// ends; its Units/Time is the remaining units over the resource calendar's working hours in that window
    /// (engine compat/resource_dependent.rs `data_date_lengths`). None: the data date takes its place. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_start: Option<String>,
    /// A Resource Dependent assignment's Planned Finish as the XER holds it (TASKRSRC target_end_date, YYYY-MM-DD HH:MM). An
    /// assignment with no remaining units that the file gives one works only its resource calendar's time from its Planned
    /// its lag after the activity's, Planned Finish equal to it, as a point, fz-s4646385 ACT-0044 RES1 Mon 10 May 08:00;
    /// engine `data_date_lengths`). None: the activity's remaining duration from the Planned Start. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_finish: Option<String>,
}

/// Units at the standard precision: The standard behaviour holds an assignment's Units/Time and
/// its duration and writes the units as their product rounded half up to 6 decimal places (0.11111111 x 1,125 h =
/// 124.99999875, written 124.999999; every row checked). Exact decimals; `rate` and `hours` decimal text.
pub fn compat_units(rate: &str, hours: &str) -> Result<String, String> {
    let (a, sa) = unsigned_decimal(rate)?;
    let (b, sb) = unsigned_decimal(hours)?;
    let n = a.checked_mul(b).ok_or("Units/Time times duration exceeds exact arithmetic range")?;
    let scale = sa + sb;
    let units = if scale <= 6 {
        n.checked_mul(10u128.pow(6 - scale)).ok_or("Units exceed exact arithmetic range")?
    } else {
        let divisor = 10u128.checked_pow(scale - 6).ok_or("Units exceed exact arithmetic range")?;
        let (q, r) = (n / divisor, n % divisor);
        if r * 2 >= divisor { q + 1 } else { q }
    };
    let digits = format!("{units:07}");
    let (whole, fraction) = digits.split_at(digits.len() - 6);
    let fraction = fraction.trim_end_matches('0');
    Ok(if fraction.is_empty() { whole.to_owned() } else { format!("{whole}.{fraction}") })
}

/// Unsigned decimal text as (coefficient, decimal places), up to 38 significant digits (a rate keeps 15).
fn unsigned_decimal(text: &str) -> Result<(u128, u32), String> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let fraction = fraction.trim_end_matches('0');
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{text:?} is not an unsigned decimal"));
    }
    let coefficient = format!("{}{fraction}", whole.trim_start_matches('0'));
    let coefficient = coefficient.trim_start_matches('0');
    if coefficient.len() > 38 {
        return Err(format!("{text:?} has more than 38 significant digits"));
    }
    Ok((if coefficient.is_empty() { 0 } else { coefficient.parse().map_err(|_| "Decimal out of range")? }, fraction.len() as u32))
}

/// A remaining Units/Time as SAM keeps it: unsigned decimal text, zero allowed.
pub fn validate_units_per_hour(text: &str) -> Result<(), String> {
    let mut parts = text.split('.');
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if text.len() > 128 || !parts.next().is_some_and(digits) || parts.next().is_some_and(|s| !digits(s)) || parts.next().is_some() {
        return Err("Remaining Units/Time must be an unsigned decimal in units/hour, at most 128 characters".into());
    }
    Ok(())
}

/// An assignment actual date as SAM keeps it: a real date and time written YYYY-MM-DD HH:MM.
fn check_actual_date(label: &str, value: &str) -> Result<(), String> {
    match chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M") {
        Ok(t) if t.format("%Y-%m-%d %H:%M").to_string() == value => Ok(()),
        _ => Err(format!("Assignment {label} {value:?} must be a real date and time written YYYY-MM-DD HH:MM")),
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssignmentKind {
    #[serde(rename = "sam_resource_assignment_v1")]
    LocalHours,
}
/// How an assignment is priced (the standard behaviour: the assignment's Price / Unit type, and a Cost source of Override).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssignmentPricing {
    /// 1 to 5: which price of the resource's rate row at each date prices this assignment.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub price_type: u8,
    /// A price per hour that replaces the resource's rates for this assignment on every date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_price_per_hour: Option<crate::costs::Money>,
    /// Rate Source = Role (TASKRSRC cost_per_qty_source_type ST_Role): the role whose dated prices price this
    /// assignment instead of the resource's. The role's rows are kept in `role_prices` (copied when the source is
    /// set and again whenever the role's prices are saved), so Schedule needs no second lookup. Never with an
    /// override price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_role: Option<String>,
    /// The role's dated price rows at the last copy, oldest first (an effective date, price types 1 to 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub role_prices: Vec<crate::dated_costs::DatedPrice>,
}
fn driving_default() -> bool {
    true
}
fn is_driving(v: &bool) -> bool {
    *v
}
fn one() -> u8 {
    1
}
fn is_one(v: &u8) -> bool {
    *v == 1
}
impl Default for AssignmentPricing {
    fn default() -> Self {
        Self { price_type: 1, override_price_per_hour: None, rate_role: None, role_prices: Vec::new() }
    }
}
impl AssignmentPricing {
    pub fn is_default(&self) -> bool {
        self.price_type == 1 && self.override_price_per_hour.is_none() && self.rate_role.is_none() && self.role_prices.is_empty()
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=crate::dated_costs::PRICE_TYPES).contains(&self.price_type) {
            return Err("Price type must be 1 to 5".into());
        }
        if let Some(price) = &self.override_price_per_hour {
            price.validate()?;
        }
        if self.rate_role.is_some() {
            if self.override_price_per_hour.is_some() {
                return Err("An assignment priced from a role cannot also carry an override price".into());
            }
            if self.role_prices.is_empty() {
                return Err("Rate Source Role needs a role with at least one price row".into());
            }
        } else if !self.role_prices.is_empty() {
            return Err("Role prices belong only to an assignment whose Rate Source is Role".into());
        }
        for row in &self.role_prices {
            row.price_per_hour.validate()?;
        }
        Ok(())
    }
}
impl ResourceAssignment {
    /// A held Planned Cost and the Remaining Cost that goes with it. The 25.12 release kept remaining cost equal to the planned
    /// cost while no cost was actual, and nothing once no units remained. Between,
    /// while the cost is not linked to the units, the remaining cost is what the planned cost has left after the
    /// actual cost (floored at 0): SAM's rule (gcspecs F43-2; the standard rule for progress is not captured), so a
    /// progress entry never leaves the cost unknown. None as the second part: the actual cost is in another currency.
    /// None overall: the cost follows the units.
    pub fn held_costs(&self) -> Option<(crate::costs::Money, Option<crate::costs::Money>)> {
        let planned = self.planned_cost.clone()?;
        let money = |amount: String| crate::costs::Money { currency: planned.currency.clone(), amount };
        let remaining = if zero_hours(&self.remaining_units_hours) {
            Some(money("0".into()))
        } else {
            match &self.actual_cost {
                // Work done with no actual cost recorded: the planned cost is spread over the work, so the part still
                // to do is planned x remaining / (actual + remaining) (rounded half up at 4 decimals, the standard cost
                // places); with no work done the whole planned cost remains.
                None => match self.actual_units_hours.as_deref().filter(|a| !zero_hours(a)) {
                    None => Some(planned.clone()),
                    Some(actual) => proportional(&planned.amount, &self.remaining_units_hours, actual).map(money),
                },
                Some(actual) if actual.currency == planned.currency => {
                    let left = crate::costs::difference(&planned.amount, &actual.amount).ok()?;
                    Some(money(if left.starts_with('-') { "0".into() } else { left }))
                }
                Some(_) => None,
            }
        };
        Some((planned, remaining))
    }
    pub fn recognized(value: &Value) -> bool {
        value.get("kind").and_then(Value::as_str) == Some("sam_resource_assignment_v1")
    }
    pub fn read(value: &Value) -> Result<Self, String> {
        let row: Self = serde_json::from_value(value.clone()).map_err(|_| {
            "Unrecognized or malformed resource assignment; retained without editing".to_string()
        })?;
        row.validate_units()?;
        Ok(row)
    }
    pub fn validate_units(&self) -> Result<(), String> {
        if let Some(plan)=&self.distribution { plan.validate()?; }
        if let Some(pricing) = &self.pricing {
            pricing.validate()?;
        }
        if let Some(cost) = &self.actual_cost {
            cost.validate()?;
        }
        if let Some(cost) = &self.planned_cost {
            cost.validate()?;
        }
        if let Some(rate) = &self.fixed_units_per_hour {
            validate_held_rate(rate)?;
        }
        if let Some(rate) = &self.remaining_units_per_hour {
            validate_units_per_hour(rate)?;
            if self.fixed_units_per_hour.is_none() {
                return Err("A remaining Units/Time is held beside a planned Units/Time".into());
            }
        }
        if let Some(factor) = &self.overtime_factor {
            crate::cost_recalc::validate_factor(factor)?;
        }
        if let Some(start) = &self.actual_start {
            check_actual_date("actual start", start)?;
        }
        if let Some(finish) = &self.actual_finish {
            check_actual_date("actual finish", finish)?;
            let start = self.actual_start.as_deref().ok_or("An assignment actual finish needs its actual start")?;
            if finish.as_str() < start {
                return Err(format!("Assignment actual finish {finish} is before its actual start {start}"));
            }
            if !zero_hours(&self.remaining_units_hours) {
                return Err("A finished assignment (one with an actual finish) has no remaining units".into());
            }
        }
        for (label, text) in [
            ("Planned units", &self.planned_units_hours),
            ("Remaining units", &self.remaining_units_hours),
        ]
.into_iter()
.chain(
            self.actual_units_hours
.as_ref()
.map(|v| ("Actual units", v))
.into_iter()
.chain(self.actual_overtime_units_hours.as_ref().map(|v| ("Actual overtime units", v))),
) {
            let mut parts = text.split('.');
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
            if text.len() > 128
                || !parts.next().is_some_and(digits)
                || parts.next().is_some_and(|s| !digits(s))
                || parts.next().is_some()
            {
                return Err(format!(
                    "{label} must be unsigned decimal hours (for example 12.50), at most 128 characters; no signs, spaces or exponents"
));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssignmentProgress {
    pub resource_id: String,
    pub actual_units_hours: String,
    pub remaining_units_hours: String,
    /// Not Started clears them).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_finish: Option<String>,
}

/// Units % Complete entry (PROGRESS-C, B08): The standard Units % Complete is actual units over at-completion units, so an
/// entered percent of an assignment whose at-completion units are `at_completion` gives actual units
/// `at_completion * percent / 100` and remaining units the rest. Exact decimals; a percent from 0 to 100 with at most
/// 6 decimal places. The progress dialog and Apply Actuals send the results as `AssignmentProgress` hours.
pub fn units_from_percent(at_completion: &str, percent: &str) -> Result<(String, String), String> {
    let (p, ps) = crate::costs::decimal(percent)?;
    if ps > 6 || p > 100 * 10u128.pow(ps) {
        return Err("Units % Complete is a number from 0 to 100 with at most 6 decimal places".into());
    }
    let actual = crate::costs::product(at_completion, &crate::costs::product(percent, "0.01")?)?;
    let remaining = crate::costs::difference(at_completion, &actual)?;
    Ok((actual, remaining))
}

/// Use only after exact decimal validation; no floating-point conversion.
pub fn zero_hours(text: &str) -> bool {
    text.bytes().all(|b| b == b'0' || b == b'.')
}

/// A planned Units/Time an assignment holds: an unsigned decimal, zero included. The standard behaviour holds 0 for an assignment with no
/// units (the 25.12 release wrote target_qty_per_hr 0 on 5,203 TASKRSRC rows of the h2-batch-20261121-a reference case exports, such as
/// pub-xer-splitter-rehab-2), and SAM's own export writes units over duration, 0 for no units. Reading one refused
/// Schedule before ("Fixed rate must be a positive unsigned decimal": 37 files of the public XER corpus, and the 12
/// round trips whose Resource Dependent assignments hold no units; xerformat2,). Schedule places no work at a
/// zero rate (engine compat/resource_dependent.rs `minutes_of`, `assignments_place`). The rate a user types in Fixed Rate
/// keeps `validate_fixed_rate`.
pub fn validate_held_rate(text: &str) -> Result<(), String> {
    let mut parts = text.split('.');
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if text.len() > 128 || !parts.next().is_some_and(digits) || parts.next().is_some_and(|s| !digits(s)) || parts.next().is_some() {
        return Err("Units/Time must be an unsigned decimal in units/hour, at most 128 characters; no signs, spaces or exponents".into());
    }
    Ok(())
}

pub fn validate_fixed_rate(text: &str) -> Result<(), String> {
    let mut parts = text.split('.');
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if text.len() > 128
        || !parts.next().is_some_and(digits)
        || parts.next().is_some_and(|s| !digits(s))
        || parts.next().is_some()
        || !text.bytes().any(|c| matches!(c, b'1'..=b'9'))
    {
        return Err("Fixed rate must be a positive unsigned decimal in hours/hour, at most 128 characters; no signs, spaces or exponents".into());
    }
    Ok(())
}

/// `amount` x `part` / (`part` + `other`) as decimal text rounded half up to 4 places, or None when out of range.
fn proportional(amount: &str, part: &str, other: &str) -> Option<String> {
    let (a, sa) = crate::costs::decimal(amount).ok()?;
    let (p, sp) = crate::costs::decimal(part).ok()?;
    let (o, so) = crate::costs::decimal(other).ok()?;
    let scale = sp.max(so);
    let widen = |v: u128, s: u32| v.checked_mul(10u128.checked_pow(scale - s)?);
    let (p, o) = (widen(p, sp)?, widen(o, so)?);
    let total = p.checked_add(o)?;
    if total == 0 {
        return None;
    }
    // amount = a / 10^sa; result = a * p / total / 10^sa, kept at 4 places.
    let numerator = a.checked_mul(p)?.checked_mul(10u128.pow(4))?;
    let denominator = total.checked_mul(10u128.pow(sa))?;
    let rounded = (numerator.checked_mul(2)?.checked_add(denominator)?) / denominator.checked_mul(2)?;
    let (whole, fraction) = (rounded / 10_000, rounded % 10_000);
    let text = format!("{whole}.{fraction:04}");
    Some(text.trim_end_matches('0').trim_end_matches('.').to_owned())
}

#[cfg(test)]
mod held_cost_tests {
    use super::*;
    fn row(remaining: &str, actual: Option<&str>) -> ResourceAssignment {
        let mut v = serde_json::json!({"kind": "sam_resource_assignment_v1", "resource_id": "R", "planned_units_hours": "8",
            "remaining_units_hours": remaining, "planned_cost": {"currency": "USD", "amount": "1232"}});
        if let Some(a) = actual {
            v["actual_cost"] = serde_json::json!({"currency": "USD", "amount": a});
        }
        ResourceAssignment::read(&v).unwrap()
    }
    #[test]
    fn a_held_cost_keeps_a_remaining_cost_after_progress() {
        let amount = |r: &ResourceAssignment| r.held_costs().unwrap().1.map(|m| m.amount);
        assert_eq!(amount(&row("8", None)).as_deref(), Some("1232"));
        assert_eq!(amount(&row("0", Some("1232"))).as_deref(), Some("0"));
        assert_eq!(amount(&row("3", Some("700"))).as_deref(), Some("532"));
        assert_eq!(amount(&row("3", Some("1500"))).as_deref(), Some("0"));
        // Work done, no actual cost recorded: planned x remaining / (actual + remaining), so at completion stays the plan.
        let mut worked = row("6", None);
        worked.actual_units_hours = Some("2".into());
        assert_eq!(amount(&worked).as_deref(), Some("924"));
    }
}
