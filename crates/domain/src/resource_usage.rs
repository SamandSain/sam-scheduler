//! Independent project-local future demand. No leveling or historical distribution.
use serde::{Deserialize, Serialize};
pub const SCOPE: &str = "Current project Labor/Nonlabor only, remaining work on independently calculated whole-hour early dates. Active intervals only; explicit flat or dated h/h capacity on the resource calendar. No idle availability, historical distribution, dated-limit leveling or native compatibility. Missing capacity/calendar or work before the first dated limit is unknown.";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatedCapacity {
    pub effective: String,
    pub units_per_hour: String,
}
pub fn validate_dated_capacities(r: &crate::workspace::LocalResource) -> Result<(), String> {
    use chrono::Datelike;
    if r.dated_capacities.is_empty() { return Ok(()); }
    if r.resource_type == crate::workspace::ResourceType::Material || r.capacity_units_per_hour.is_some() {
        return Err("Dated capacities require Labor/Nonlabor and no flat capacity; explicitly clear the old capacity mode first".into());
    }
    if r.dated_capacities.len() > 4096 { return Err("Dated capacity table exceeds 4096 entries; no partial table accepted".into()); }
    let mut previous = None;
    for row in &r.dated_capacities {
        let at = chrono::NaiveDateTime::parse_from_str(&row.effective, "%Y-%m-%d %H:%M")
.map_err(|_| "Capacity effective date must use YYYY-MM-DD HH:MM in years 1900..2200")?;
        if at.format("%Y-%m-%d %H:%M").to_string() != row.effective || !(1900..=2200).contains(&at.year()) {
            return Err("Capacity effective date must use YYYY-MM-DD HH:MM in years 1900..2200".into());
        }
        if previous.is_some_and(|p| p >= at) { return Err("Dated capacities must have strictly increasing unique effective dates".into()); }
        validate_capacity(&row.units_per_hour)?;
        previous=Some(at);
    }
    Ok(())
}
pub fn validate_document(doc: &crate::workspace::ProjectDocument) -> Result<(), String> {
    for r in &doc.resource_directory {
        validate_dated_capacities(r)?;
        if !r.dated_capacities.is_empty() && doc.source_xer.is_some() {
            return Err("Dated capacities accept local documents only; retained source schedule stays unchanged".into());
        }
    }
    Ok(())
}
pub fn validate_capacity(text: &str) -> Result<(), String> {
    crate::costs::decimal(text).map(|_| ()).map_err(|_| "Capacity must be unsigned decimal h/h (zero allowed), with at most 18 coefficient digits and 9 fractional places after trailing zeros".into())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceUsageReport {
    pub kind: String,
    pub document_sha256: String,
    pub engine_source_sha256: String,
    pub project_id: String,
    pub data_date: String,
    pub scope: String,
    pub resources: Vec<ResourceUsage>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceUsage {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dated_capacities: Vec<DatedCapacity>,
    pub resource_id: String,
    pub capacity_units_per_hour: Option<String>,
    pub calendar_id: Option<String>,
    pub note: String,
    pub remaining_units_hours: String,
    pub overload_units_hours: Option<String>,
    pub intervals: Vec<UsageInterval>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageInterval {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_effective: Option<String>,
    pub start: String,
    pub finish: String,
    pub activity_ids: Vec<String>,
    pub demand_units_per_hour: String,
    pub capacity_units_per_hour: Option<String>,
    pub overload_units_per_hour: Option<String>,
}
