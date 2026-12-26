//! What the home page of a company says about one version of a project (apps/server/src/company_home.rs): when it finishes, how far
//! it is, and which of the standard checks fail. Dates, counts and the checks' own names only, so everybody who may open the project
//! may read them; no costs, no resources.
use crate::schedule_health::{self, report::State};
use sam_domain::{work_time::parse_minutes, workspace::{CalculatedSchedule, ProjectState}};
use serde::{Deserialize, Serialize};

/// Raised when `Facts` say something else, so that what a server kept is worked out again.
pub const FORMAT: i32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// "YYYY-MM-DD"; none when this version is not scheduled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    pub data_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub must_finish: Option<String>,
    pub activities: usize,
    pub started: usize,
    pub finished: usize,
    /// Not finished, and on the critical path.
    pub critical: usize,
    /// The checks that could be counted, and the names of those that fail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Checks>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks { pub counted: usize, pub failing: Vec<String> }

/// The checks somebody wants to hear of as soon as one more thing fails them, long before the whole check does: loose ends, negative
/// lags, hard constraints, activities later than they may be, and dates on the wrong side of the data date.
const BROKEN: [&str; 5] = ["logic", "negative_lags", "hard_constraints", "negative_float", "invalid_progress"];
/// The things named for one check; the others are only counted.
const MOST_NAMED: usize = 40;

/// What newly fails one check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// The check's ID and its number, which a deliberate mark names.
    pub check: String,
    pub number: u32,
    pub items: Vec<Item>,
    pub total: usize,
}

/// An activity, or a relationship from it `to` another.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

fn items(check: &schedule_health::report::Check) -> Vec<Item> {
    let short = |name: &str| name.chars().take(120).collect::<String>();
    check.activities.iter().map(|a| Item { id: a.id.clone(), name: short(&a.name), to: None })
.chain(check.relationships.iter().map(|r| Item { id: r.predecessor.clone(), name: short(&r.predecessor_name), to: Some(r.successor.clone()) })).collect()
}

/// What fails in `now` and did not in `before`, an earlier version of the same project. A check that could not be counted in one of
/// the two says nothing: without a calculation half of them cannot, and nothing broke by that.
pub fn broken(before: &ProjectState, now: &ProjectState) -> crate::Result<Vec<Found>> {
    let (before, now) = (schedule_health::run_state(before, None, &[])?, schedule_health::run_state(now, None, &[])?);
    Ok(now.checks.iter().filter(|c| BROKEN.contains(&c.id.as_str()) && c.state != State::NotCounted).filter_map(|c| {
        let was = before.checks.iter().find(|b| b.id == c.id && b.state != State::NotCounted)?;
        let known: std::collections::BTreeSet<(String, Option<String>)> = items(was).into_iter().map(|i| (i.id, i.to)).collect();
        let mut new: Vec<Item> = items(c).into_iter().filter(|i| !known.contains(&(i.id.clone(), i.to.clone()))).collect();
        new.sort();
        let total = new.len();
        new.truncate(MOST_NAMED);
        (total > 0).then(|| Found { check: c.id.clone(), number: c.number, items: new, total })
    }).collect())
}

fn day(text: &str) -> Option<String> { text.get(..10).map(str::to_owned) }

/// The project finish of a calculation, as a day.
pub fn finish(calculation: &CalculatedSchedule) -> Option<String> { calculation.scheduled_finish().and_then(day) }

pub fn of(state: &ProjectState) -> Facts {
    let doc = &state.document;
    let critical = state.calculation.as_ref().map_or(0, |calc| {
        let open: std::collections::BTreeSet<&str> = doc.input.activities.iter().filter(|a| a.actual_finish.is_none()).map(|a| a.id.as_str()).collect();
        let limit = i64::from(doc.settings.critical_threshold_hours) * 60;
        calc.activities.iter().filter(|a| open.contains(a.key.activity.as_str())).filter(|a| if doc.settings.critical_method == "longest_path" {
            ["sam_longest_path_v1", "sam_driving_path_v1", "driving_path_flag"].iter().find_map(|k| a.values.get(*k)).is_some_and(|f| f == "Y")
        } else { a.values.get("total_float_hr_cnt").and_then(|f| parse_minutes(f).ok()).is_some_and(|m| m <= limit) }).count()
    });
    // Before the first Schedule most checks have nothing to count, and a new project is not a bad one.
    let checks = state.calculation.as_ref().and_then(|_| schedule_health::run_state(state, None, &[]).ok()).map(|report| Checks {
        counted: report.checks.iter().filter(|c| c.state != State::NotCounted).count(),
        failing: report.checks.iter().filter(|c| c.state == State::Fail).map(|c| c.name.clone()).collect(),
    });
    Facts {
        finish: state.calculation.as_ref().and_then(finish), data_date: day(&doc.input.project.data_date).unwrap_or_default(), must_finish: doc.input.project.must_finish_by.as_deref().and_then(day),
        activities: doc.input.activities.len(), started: doc.input.activities.iter().filter(|a| a.actual_start.is_some()).count(), finished: doc.input.activities.iter().filter(|a| a.actual_finish.is_some()).count(),
        critical, checks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    #[test]
    fn a_version_says_when_it_finishes_how_far_it_is_and_what_fails() {
        let mut s = Session::new(new_document("P", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        let run = |s: &mut Session, v: serde_json::Value| s.execute(serde_json::from_value(v).unwrap()).unwrap();
        for (id, hours) in [("A", 40), ("B", 40), ("LOOSE", 8)] { run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": hours})); }
        run(&mut s, json!({"command": "link", "predecessor": "A", "successor": "B"}));
        let new = of(s.state());
        assert_eq!((new.finish, new.activities, new.checks), (None, 3, None), "not scheduled: nothing is held against it");
        s.schedule().unwrap();
        let facts = of(s.state());
        assert_eq!((facts.finish.as_deref(), facts.data_date.as_str(), facts.activities, facts.started, facts.finished, facts.critical), (Some("2027-01-15"), "2027-01-04", 3, 0, 0, 2));
        let checks = facts.checks.clone().unwrap();
        assert!(checks.counted > 5 && checks.failing.iter().any(|name| name == "Logic"), "{checks:?}");
        assert_eq!(serde_json::from_value::<Facts>(serde_json::to_value(&facts).unwrap()).unwrap(), facts);
    }

    #[test]
    fn a_link_that_is_gone_is_found_with_the_activities_it_left_loose() {
        let mut s = Session::new(new_document("P", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        let run = |s: &mut Session, v: serde_json::Value| s.execute(serde_json::from_value(v).unwrap()).unwrap();
        for id in ["A", "B", "C", "D"] { run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": format!("Work {id}"), "wbs": "ROOT", "duration_hours": 40})); }
        for (a, b) in [("A", "B"), ("B", "C"), ("C", "D")] { run(&mut s, json!({"command": "link", "predecessor": a, "successor": b})); }
        s.schedule().unwrap();
        let before = s.state().clone();
        assert_eq!(broken(&before, &before).unwrap(), []);
        run(&mut s, json!({"command": "unlink", "predecessor": "B", "successor": "C"}));
        // Said at once, before anybody presses Schedule; A and D were loose ends already.
        let found = broken(&before, s.state()).unwrap();
        assert_eq!(found.iter().map(|f| (f.check.as_str(), f.number, f.total, f.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>())).collect::<Vec<_>>(), [("logic", 1, 2, vec!["B", "C"])], "{found:?}");
        assert_eq!(found[0].items[0].name, "Work B");
        s.schedule().unwrap();
        assert_eq!(broken(&before, s.state()).unwrap()[0].total, 2);
        run(&mut s, json!({"command": "link", "predecessor": "B", "successor": "C"}));
        assert_eq!(broken(&before, s.state()).unwrap(), []);
    }
}
