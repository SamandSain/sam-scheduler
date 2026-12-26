//! How many hours a project still needs each of its people and machines, week by week, for the view over all projects of a company
//! (apps/server/src/pool.rs). Hours only: no rates and no costs.
use crate::Result;
use chrono::{Datelike, NaiveDate, TimeDelta};
use sam_domain::{usage_grid::{Request, Timescale}, workspace::{ProjectState, ResourceType}};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Raised when `Need` says something else, so that what a server kept is worked out again.
pub const FORMAT: i32 = 1;
/// The weeks looked ahead from the data date.
const WEEKS: i64 = 78;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Need {
    pub name: String,
    /// A machine or another thing, not people.
    pub thing: bool,
    /// The tenths of an hour there are of it in a week; none when the project does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// The Monday of each week it is needed in, and the tenths of an hour.
    pub weeks: BTreeMap<String, u32>,
}

/// "3" or "7/3", in tenths.
fn tenths(text: &str) -> Option<u64> {
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    let (n, d): (u128, u128) = (n.parse().ok()?, d.parse().ok()?);
    u64::try_from((n * 20 + d) / (d * 2).max(1)).ok()
}

pub fn monday(day: NaiveDate) -> NaiveDate { day - TimeDelta::days(i64::from(day.weekday().num_days_from_monday())) }

pub fn needs(state: &ProjectState) -> Result<Vec<Need>> {
    let shown = crate::resource_copy::view_document(&state.document);
    let doc = shown.as_ref();
    if doc.resource_directory.is_empty() { return Ok(Vec::new()); }
    let until = doc.input.project.data_date.get(..10).and_then(|day| day.parse::<NaiveDate>().ok()).map(|day| (day + TimeDelta::weeks(WEEKS)).to_string());
    let grid = crate::usage_grid::report(&state.document, &Request { to: until, ..Request::new(Timescale::Week) })?;
    Ok(grid.rows.iter().filter(|row| row.activity_id.is_none()).filter_map(|row| {
        let resource = doc.resource_directory.iter().find(|r| r.id == row.resource_id && r.resource_type != ResourceType::Material)?;
        let weeks: BTreeMap<String, u32> = grid.buckets.iter().zip(&row.remaining_units_hours).filter_map(|(bucket, hours)| {
            let hours = u32::try_from(tenths(hours)?).ok().filter(|h| *h > 0)?;
            Some((monday(bucket.start.parse().ok()?).to_string(), hours))
        }).collect();
        // Limits that change over time are taken at their highest: what is said to be too much is too much.
        let units = resource.capacity_units_per_hour.iter().chain(resource.dated_capacities.iter().map(|c| &c.units_per_hour)).filter_map(|u| tenths(u)).max();
        let calendar = resource.calendar_id.as_deref().and_then(|id| doc.input.calendar_by_id(id)).unwrap_or(&doc.input.calendar);
        let limit = units.and_then(|u| u32::try_from(u * calendar.hours_per_week.minutes() as u64 / 60).ok());
        (!weeks.is_empty()).then(|| Need { name: resource.name.trim().chars().take(120).collect(), thing: resource.resource_type == ResourceType::Nonlabor, limit, weeks })
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;
    #[allow(dead_code)]
    mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }

    #[test]
    fn a_crane_is_needed_in_the_weeks_its_work_is_in() {
        let mut s = Session::new(new_document("P", "Harbour Street", "2100-01-06 08:00").unwrap()).unwrap();
        assert_eq!(needs(s.state()).unwrap(), []);
        let run = |s: &mut Session, v: serde_json::Value| reviewed_seed::run(s, v);
        run(&mut s, json!({"command": "add_resource", "id": "CR", "name": "Tower crane 2", "resource_type": "nonlabor"}));
        run(&mut s, json!({"command": "add_resource", "id": "IDLE", "name": "Nobody asks", "resource_type": "labor"}));
        run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": "A", "name": "Lift steel", "wbs": "ROOT", "duration_hours": 40}));
        run(&mut s, json!({"command": "add_resource_assignment", "activity_id": "A", "resource_id": "CR", "planned_units_hours": "40", "remaining_units_hours": "40"}));
        s.schedule().unwrap();
        // From Wednesday on: three days in the first week and two in the next.
        let found = needs(s.state()).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].name.as_str(), found[0].thing, found[0].weeks.clone()), ("Tower crane 2", true, BTreeMap::from([("2100-01-04".to_owned(), 240), ("2100-01-11".to_owned(), 160)])));
        assert_eq!((tenths("7/3"), tenths("12"), tenths("x")), (Some(23), Some(120), None));
    }
}
