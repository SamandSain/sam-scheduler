//! Resource shifts (STRUCTURE-013): a named shift of hourly periods, and a resource that carries one with a
//! Max Units/Time and prices per shift period.
//!
//! Source: The 22.12 release help (Resource Shifts, client_help 49097) and the XER tables
//! SHIFT (shift_id, shift_name), SHIFTPER (shift_period_id, shift_id, shift_start_hr_num), RSRC.shift_id and
//! RSRCRATE.shift_period_id. Every rule marked "inferred" below is SAM's reading, not a capture: the end-of-build
//!
//! RSRCRATE.shift_period_id (the period a rate row prices): The 25.12 release imported and exported it as the XER data map
//! periods kept beside a row without one, a blank start_date filled with the import time). The standard Level ignores a
//! shifted resource's rows without a period.
//!
//! The catalog lives in the document as `Record::Shift` (resource_details). A resource names one shift and states
//! one rate row per shift period for each effective date; when it does, those rows are its prices and limits (the
//! resource's own flat or dated prices and capacities stay empty). Leveling reads the limit of the period that
//! covers each hour. Schedule and the cost reports do not price by shift period yet.
use crate::costs::Money;
use crate::workspace::{LocalResource, ProjectDocument, ResourceType};
use serde::{Deserialize, Serialize};

/// Shift periods start on whole hours of the day, so a shift holds at most 24 (inferred: The standard behaviour stores
/// SHIFTPER.shift_start_hr_num as an hour number).
pub const MAX_PERIODS: usize = 24;
/// The most rate rows one resource may hold (the same bound as dated capacities and role rates).
pub const MAX_RATE_ROWS: usize = 4096;
/// The most shifts a document holds.
pub const MAX_SHIFTS: usize = 256;

/// One shift of the catalog: its ID, name and the hour (0 to 23) each period starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shift {
    pub id: String,
    pub name: String,
    /// Strictly ascending start hours. A period runs until the next one starts; the last runs until midnight and,
    /// when the first starts after hour 0, the hours before the first start belong to the last period (the shift
    /// wraps through midnight; inferred).
    pub period_starts: Vec<u8>,
}

impl Shift {
    /// The start hour of the period covering `hour` of the day (0 to 23).
    pub fn period_for_hour(&self, hour: u32) -> Option<u8> {
        period_covering(&self.period_starts, hour)
    }
}

/// The period start covering `hour`: the greatest start at or before it, or the last period when `hour` is before
/// the first start.
pub fn period_covering(starts: &[u8], hour: u32) -> Option<u8> {
    starts.iter().rev().find(|s| u32::from(**s) <= hour).or_else(|| starts.last()).copied()
}

/// One rate row of a shifted resource: one shift period at one effective date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShiftRate {
    /// `YYYY-MM-DD HH:MM`, as in dated prices.
    pub effective: String,
    /// The start hour of the shift period this row prices.
    pub period_start: u8,
    /// Price type 1 (Price / Unit).
    pub price_per_hour: Money,
    /// Price types 2 to 5, in order; null is unpriced. Same currency as price type 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_prices: Vec<Option<Money>>,
    /// Max Units/Time of this period (resource-hours per working hour). Leveling needs it on every row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_units_per_hour: Option<String>,
}

impl ShiftRate {
    /// Price type 1 to 5 of this row; None when that type is unpriced.
    pub fn price_of_type(&self, price_type: u8) -> Option<&Money> {
        match price_type {
            1 => Some(&self.price_per_hour),
            t => self.other_prices.get(usize::from(t).checked_sub(2)?)?.as_ref(),
        }
    }
}

/// SHIFTS-2: the rate row of `shift` in effect at `stamp` (`YYYY-MM-DD HH:MM`) for the period covering `hour` (0 to
/// 23): the latest effective date at or before `stamp`, then the period whose start is the greatest at or before
/// `hour` (the last period when `hour` is before the first start). None before the first effective date. Costs and
/// the resource usage report read a shifted resource's price and Max Units/Time through it, as leveling does.
pub fn rate_at<'a>(shift: &'a ResourceShift, stamp: &str, hour: u32) -> Option<&'a ShiftRate> {
    let effective = shift.rates.iter().map(|r| r.effective.as_str()).filter(|e| *e <= stamp).max()?;
    let rows: Vec<&ShiftRate> = shift.rates.iter().filter(|r| r.effective == effective).collect();
    let starts: Vec<u8> = rows.iter().map(|r| r.period_start).collect();
    let period = period_covering(&starts, hour)?;
    rows.into_iter().find(|r| r.period_start == period)
}

/// SHIFTS-3: the one price of `price_type` that every rate row of a shifted resource states, when all rows (every
/// period at every effective date) state the same amount in their one currency. Such a resource costs the same whatever
/// the hour or the date, so the flat cost report and earned value may read it as a flat price. None when any row is
/// unpriced for that type or two rows differ: those estimates need the hours placed in time (the dated-costs report).
pub fn uniform_price(shift: &ResourceShift, price_type: u8) -> Option<&Money> {
    let first = shift.rates.first()?.price_of_type(price_type)?;
    shift.rates.iter().all(|row| row.price_of_type(price_type).is_some_and(|p| p.amount == first.amount && p.currency == first.currency))
.then_some(first)
}

/// A resource's shift and its rate rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceShift {
    pub shift_id: String,
    /// Ascending by effective date, then by period start; every effective date states every period exactly once
    /// (inferred from keeping one RSRCRATE row per period per date).
    pub rates: Vec<ShiftRate>,
}

fn parse_effective(text: &str) -> Result<chrono::NaiveDateTime, String> {
    chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.ok()
.filter(|at| at.format("%Y-%m-%d %H:%M").to_string() == text)
.ok_or_else(|| "A shift rate's effective time must be YYYY-MM-DD HH:MM".to_owned())
}

/// A catalog shift: a valid ID and name, 1 to 24 strictly ascending start hours each 0 to 23.
pub fn validate_shift(shift: &Shift) -> Result<(), String> {
    crate::expenses::identity_named(&shift.id, "Shift")?;
    if shift.name.trim().is_empty() || shift.name.len() > 256 || shift.name.chars().any(char::is_control) {
        return Err("A shift name takes 1 to 256 bytes without control characters".into());
    }
    if shift.period_starts.is_empty() {
        return Err(format!("Shift {}: add at least one shift period", shift.id));
    }
    if shift.period_starts.len() > MAX_PERIODS {
        return Err(format!("Shift {}: a shift has at most {MAX_PERIODS} periods", shift.id));
    }
    if shift.period_starts.iter().any(|h| *h > 23) {
        return Err(format!("Shift {}: a period starts on an hour from 0 to 23", shift.id));
    }
    if shift.period_starts.windows(2).any(|w| w[0] >= w[1]) {
        return Err(format!("Shift {}: period start hours must be distinct and ascending", shift.id));
    }
    Ok(())
}

/// A resource's shift against the catalog: its type, the shift, the rate rows and their shape.
pub fn validate_resource_shift(resource: &LocalResource, shifts: &[Shift]) -> Result<(), String> {
    let Some(carried) = &resource.shift else { return Ok(()) };
    let id = &resource.id;
    if resource.resource_type == ResourceType::Material {
        return Err(format!("Resource {id}: a shift applies to Labor and Nonlabor resources, not Material"));
    }
    if resource.flat_price_per_hour.is_some() || !resource.dated_prices.is_empty()
        || resource.capacity_units_per_hour.is_some() || !resource.dated_capacities.is_empty()
    {
        return Err(format!(
            "Resource {id}: with a shift, prices and Max Units/Time are stated per shift period; clear the resource's own prices and capacities first"
));
    }
    let shift = shifts.iter().find(|s| s.id == carried.shift_id)
.ok_or_else(|| format!("Resource {id}: shift {} is not defined", carried.shift_id))?;
    let rates = &carried.rates;
    if rates.is_empty() {
        return Err(format!("Resource {id}: a shifted resource needs at least one dated set of period rates"));
    }
    if rates.len() > MAX_RATE_ROWS {
        return Err(format!("Resource {id}: the shift rate table exceeds {MAX_RATE_ROWS} rows; no partial table accepted"));
    }
    let width = shift.period_starts.len();
    if rates.len() % width != 0 {
        return Err(format!("Resource {id}: each effective date states every one of the {width} shift periods once"));
    }
    let currency = &rates[0].price_per_hour.currency;
    let states_units = rates[0].max_units_per_hour.is_some();
    let mut previous: Option<chrono::NaiveDateTime> = None;
    for group in rates.chunks(width) {
        let at = parse_effective(&group[0].effective)?;
        if previous.is_some_and(|before| before >= at) {
            return Err(format!("Resource {id}: shift rates need distinct, ascending effective times"));
        }
        previous = Some(at);
        for (row, start) in group.iter().zip(&shift.period_starts) {
            if row.effective != group[0].effective || row.period_start != *start {
                return Err(format!(
                    "Resource {id}: at {} state shift periods {:?} once each, in order",
                    group[0].effective, shift.period_starts
));
            }
            row.price_per_hour.validate()?;
            if &row.price_per_hour.currency != currency {
                return Err(format!("Resource {id}: shift rates must all use one currency"));
            }
            if row.other_prices.len() > 4 {
                return Err(format!("Resource {id}: a rate holds price types 2 to 5 only"));
            }
            for price in row.other_prices.iter().flatten() {
                price.validate()?;
                if &price.currency != currency {
                    return Err(format!("Resource {id}: shift rates must all use one currency"));
                }
            }
            if row.max_units_per_hour.is_some() != states_units {
                return Err(format!("Resource {id}: either every shift rate states Max Units/Time or none does"));
            }
            if let Some(units) = &row.max_units_per_hour {
                crate::resource_usage::validate_capacity(units)?;
            }
        }
    }
    Ok(())
}

/// The shifts of a document's catalog (lenient: other resource detail kinds are skipped).
pub fn catalog(doc: &ProjectDocument) -> Vec<Shift> {
    doc.resource_details.iter()
.filter(|v| v["kind"] == "sam_shift_v1")
.filter_map(|v| crate::resource_details::read_one(v).ok())
.filter_map(|r| if let crate::resource_details::Record::Shift { id, name, period_starts } = r {
            Some(Shift { id, name, period_starts })
        } else { None })
.collect()
}

/// Catalog and every shifted resource of a document.
pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    let shifts = catalog(doc);
    if shifts.len() > MAX_SHIFTS {
        return Err(format!("A document holds at most {MAX_SHIFTS} shifts"));
    }
    for shift in &shifts {
        validate_shift(shift)?;
    }
    for resource in &doc.resource_directory {
        if resource.shift.is_some() && (doc.source_xer.is_some() || doc.original_source_xer.is_some()) {
            return Err("Resource shifts accept native SAM documents only; retained source schedule stays unchanged".into());
        }
        validate_resource_shift(resource, &shifts)?;
    }
    Ok(())
}

/// Why a shift cannot be removed: a resource still carries it.
pub fn removal_refusal(doc: &ProjectDocument, shift_id: &str) -> Option<String> {
    doc.resource_directory.iter()
.find(|r| r.shift.as_ref().is_some_and(|s| s.shift_id == shift_id))
.map(|r| format!("Shift {shift_id} is carried by resource {}; clear that resource's shift first.", r.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shift(starts: &[u8]) -> Shift {
        Shift { id: "S1".into(), name: "Two shift".into(), period_starts: starts.to_vec() }
    }

    #[test]
    fn period_covers_hours_and_wraps_before_the_first_start() {
        let s = shift(&[6, 14]);
        assert_eq!(s.period_for_hour(5), Some(14), "before the first start belongs to the last period");
        assert_eq!(s.period_for_hour(6), Some(6));
        assert_eq!(s.period_for_hour(13), Some(6));
        assert_eq!(s.period_for_hour(14), Some(14));
        assert_eq!(s.period_for_hour(23), Some(14));
        assert_eq!(shift(&[0, 12]).period_for_hour(0), Some(0));
    }

    #[test]
    fn shift_shape_is_checked() {
        assert!(validate_shift(&shift(&[0, 12])).is_ok());
        assert!(validate_shift(&shift(&[])).unwrap_err().contains("at least one"));
        assert!(validate_shift(&shift(&[12, 0])).unwrap_err().contains("ascending"));
        assert!(validate_shift(&shift(&[0, 0])).unwrap_err().contains("ascending"));
        assert!(validate_shift(&shift(&[24])).unwrap_err().contains("0 to 23"));
        assert!(validate_shift(&shift(&(0..=23).collect::<Vec<u8>>())).is_ok());
        let mut bad = shift(&[0]);
        bad.id = "bad id".into();
        assert!(validate_shift(&bad).is_err());
    }

    fn money(amount: &str) -> Money {
        Money { currency: "USD".into(), amount: amount.into() }
    }

    fn resource(rates: Vec<ShiftRate>) -> LocalResource {
        LocalResource {
            contact: None,
            active: None,
            dated_capacities: vec![], capacity_units_per_hour: None, flat_price_per_hour: None, dated_prices: vec![],
            mspdi_rates: None,
            overtime_factor: None, id: "R1".into(), name: "Crew".into(), resource_type: ResourceType::Labor,
            calendar_id: None, shift: Some(ResourceShift { shift_id: "S1".into(), rates }), parent_id: None, notes: None,
        }
    }

    fn rate(effective: &str, start: u8, price: &str, units: Option<&str>) -> ShiftRate {
        ShiftRate {
            effective: effective.into(), period_start: start, price_per_hour: money(price), other_prices: vec![],
            max_units_per_hour: units.map(str::to_owned),
        }
    }

    #[test]
    fn a_shifted_resource_states_every_period_at_every_date() {
        let s = [shift(&[0, 12])];
        let ok = resource(vec![
            rate("2026-01-01 00:00", 0, "10", Some("1")), rate("2026-01-01 00:00", 12, "15", Some("2")),
            rate("2026-06-01 00:00", 0, "11", Some("1")), rate("2026-06-01 00:00", 12, "16", Some("2")),
        ]);
        assert!(validate_resource_shift(&ok, &s).is_ok());
        let missing = resource(vec![rate("2026-01-01 00:00", 0, "10", Some("1"))]);
        assert!(validate_resource_shift(&missing, &s).unwrap_err().contains("every one of the 2"));
        let swapped = resource(vec![rate("2026-01-01 00:00", 12, "15", None), rate("2026-01-01 00:00", 0, "10", None)]);
        assert!(validate_resource_shift(&swapped, &s).unwrap_err().contains("in order"));
        let descending = resource(vec![
            rate("2026-06-01 00:00", 0, "11", None), rate("2026-06-01 00:00", 12, "16", None),
            rate("2026-01-01 00:00", 0, "10", None), rate("2026-01-01 00:00", 12, "15", None),
        ]);
        assert!(validate_resource_shift(&descending, &s).unwrap_err().contains("ascending"));
        let mixed = resource(vec![rate("2026-01-01 00:00", 0, "10", Some("1")), rate("2026-01-01 00:00", 12, "15", None)]);
        assert!(validate_resource_shift(&mixed, &s).unwrap_err().contains("every shift rate"));
    }

    #[test]
    fn a_shifted_resource_keeps_no_prices_of_its_own_and_is_not_material() {
        let s = [shift(&[0])];
        let mut own = resource(vec![rate("2026-01-01 00:00", 0, "10", None)]);
        own.capacity_units_per_hour = Some("1".into());
        assert!(validate_resource_shift(&own, &s).unwrap_err().contains("clear the resource's own"));
        let mut material = resource(vec![rate("2026-01-01 00:00", 0, "10", None)]);
        material.resource_type = ResourceType::Material;
        assert!(validate_resource_shift(&material, &s).unwrap_err().contains("not Material"));
        let unknown = resource(vec![rate("2026-01-01 00:00", 0, "10", None)]);
        assert!(validate_resource_shift(&unknown, &[]).unwrap_err().contains("not defined"));
    }
}
