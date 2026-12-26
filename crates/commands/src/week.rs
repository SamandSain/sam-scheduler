//! What happened in a shared project in one week and what is due in the next, for the Monday email of Sam&Sain Cloud
//! (apps/server/src/week.rs reads the versions, the cloud site writes the email). Costs and resources are never in it, so
//! everybody on a project can be told the same.
use crate::{Result, version_changes::{self, VersionChanges}};
use chrono::{Duration, NaiveDate};
use sam_domain::{privileges::Visibility, workspace::{CalculatedSchedule, ProjectState}};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Names of activities in one list of the email.
pub const MOST_NAMES: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Week {
    /// How many things people changed; a Schedule is none.
    pub changes: usize,
    /// The project finish as it was and as it is, days only, when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_moved: Option<(String, String)>,
    /// The project finish now; none when it is not scheduled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// The activity on the critical path whose duration grew or shrank most, when that goes the way the finish went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<Driver>,
    /// Not started, and starts in the seven days after.
    pub starts: Names,
    /// Not finished, and finishes in the seven days after.
    pub finishes: Names,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Driver {
    pub activity: String,
    pub name: String,
    /// Working days it became longer, or shorter when negative, in tenths: 25 is two and a half.
    pub tenths: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Names { pub first: Vec<String>, pub total: usize }

impl Week {
    /// Whether there is anything to write about.
    pub fn is_quiet(&self) -> bool { self.changes == 0 && self.finish_moved.is_none() && self.starts.total == 0 && self.finishes.total == 0 }
}

fn day(stored: &str) -> Option<NaiveDate> { stored.get(..10)?.parse().ok() }

fn value<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> { values.get(key).map(String::as_str).filter(|text| !text.is_empty()) }

/// The names of activities, the earliest first.
fn names(mut found: Vec<(NaiveDate, &str, String)>) -> Names {
    found.sort();
    Names { total: found.len(), first: found.into_iter().take(MOST_NAMES).map(|(_, _, name)| name).collect() }
}

/// `before` is the last version of the week before (none: the project came this week), `earlier` the last calculation before that
/// had one, and `today` the day the seven days begin.
pub fn week(before: Option<ProjectState>, now: ProjectState, earlier: Option<&CalculatedSchedule>, today: NaiveDate) -> Result<Week> {
    let nobody = Visibility { costs: false, resources: false, ..Visibility::full() };
    let had = before.as_ref().and_then(|state| state.calculation.clone()).or_else(|| earlier.cloned());
    let found = match before { Some(before) => version_changes::between(before, now.clone(), earlier)?.seen_by(&nobody), None => VersionChanges::default() };
    let calculation = now.calculation.as_ref();
    let finish = calculation.and_then(CalculatedSchedule::scheduled_finish).and_then(day);
    let was = had.as_ref().and_then(CalculatedSchedule::scheduled_finish).and_then(day);
    let finish_moved = match (was, finish) { (Some(was), Some(is)) if was != is => Some((was.to_string(), is.to_string())), _ => None };

    let mut week = Week { changes: found.total + found.parts.len(), finish: finish.map(|d| d.to_string()), ..Week::default() };
    let values: BTreeMap<&str, &BTreeMap<String, String>> = calculation.iter().flat_map(|calc| &calc.activities).map(|a| (a.key.activity.as_str(), &a.values)).collect();
    let (mut starts, mut finishes, mut critical) = (Vec::new(), Vec::new(), BTreeMap::new());
    let until = today + Duration::days(6);
    for a in &now.document.input.activities {
        let Some(values) = values.get(a.id.as_str()).filter(|_| a.actual_finish.is_none()) else { continue };
        let name = || now.document.activity_names.get(&a.id).filter(|name| !name.trim().is_empty()).cloned().unwrap_or_else(|| a.id.clone());
        let within = |key: &str| value(values, key).and_then(day).filter(|d| (today..=until).contains(d));
        // A milestone has one date, so it is due once.
        if a.actual_start.is_none() && a.duration_hours.minutes() > 0 && let Some(on) = within("early_start_date") { starts.push((on, a.id.as_str(), name())); }
        if let Some(on) = within("early_end_date") { finishes.push((on, a.id.as_str(), name())); }
        let on_path = ["sam_longest_path_v1", "sam_driving_path_v1", "driving_path_flag"].iter().find_map(|flag| value(values, flag)).map(|flag| flag == "Y");
        if on_path.unwrap_or_else(|| value(values, "total_float_hr_cnt").and_then(|h| h.parse::<f64>().ok()).is_some_and(|h| h <= 0.)) { critical.insert(a.id.as_str(), (name(), a.calendar.as_str())); }
    }
    (week.starts, week.finishes) = (names(starts), names(finishes));

    if let Some((was, is)) = &finish_moved {
        let later = is > was;
        // A row says "120 h". A day is what a day of the activity's calendar holds, and eight hours where no day is like the others.
        let hours = |text: &str| text.strip_suffix(" h").and_then(|h| h.parse::<f64>().ok());
        week.driver = found.rows.iter().filter(|row| matches!(row.what.as_str(), "Original Duration" | "Remaining Duration"))
.filter_map(|row| Some((row, critical.get(row.activity.as_str())?, hours(&row.after)? - hours(&row.before)?)))
.filter(|(_, _, grew)| if later { *grew > 0. } else { *grew < 0. })
.max_by(|a, b| a.2.abs().total_cmp(&b.2.abs()))
.map(|(row, (name, calendar), grew)| {
                let day = crate::time_impact::minutes_per_day(&now.document, Some(calendar)).unwrap_or(480) as f64 / 60.;
                Driver { activity: row.activity.clone(), name: name.clone(), tenths: (grew * 10. / day).round() as i64 }
            });
    }
    week.finish_moved = finish_moved;
    Ok(week)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: Value) { s.execute(serde_json::from_value(command).unwrap()).unwrap(); }
    fn activity(s: &mut Session, id: &str, name: &str, hours: u32) {
        let previous = s.document().input.activities.iter().any(|a| a.id == id).then_some(id);
        run(s, json!({"command": "upsert_activity", "previous_id": previous, "id": id, "name": name, "wbs": "ROOT", "duration_hours": hours}));
    }
    /// Dig (5 days from 4 January), Pour (3), Cure (5) in a row, and Order steel (2) beside them.
    fn project() -> Session {
        let mut s = Session::new(new_document("W", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        for (id, name, hours) in [("A1000", "Dig", 40), ("A1010", "Pour", 24), ("A1020", "Cure", 40), ("A1030", "Order steel", 16)] { activity(&mut s, id, name, hours); }
        for (before, after) in [("A1000", "A1010"), ("A1010", "A1020")] { run(&mut s, json!({"command": "link", "predecessor": before, "successor": after})); }
        s.schedule().unwrap();
        s
    }
    fn on(text: &str) -> NaiveDate { text.parse().unwrap() }

    #[test]
    fn the_week_says_what_moved_the_finish_and_what_is_due() {
        let mut s = project();
        let before = s.state().clone();
        activity(&mut s, "A1010", "Pour", 40);
        // Longer still, and off the critical path: not what moved the finish.
        activity(&mut s, "A1030", "Order steel", 48);
        s.schedule().unwrap();
        let said = week(Some(before.clone()), s.state().clone(), None, on("2027-01-11")).unwrap();
        assert_eq!(said.changes, 2);
        assert_eq!(said.finish_moved, Some(("2027-01-20".into(), "2027-01-22".into())));
        assert_eq!(said.driver, Some(Driver { activity: "A1010".into(), name: "Pour".into(), tenths: 20 }));
        assert_eq!((said.starts.first, said.finishes.first), (vec!["Pour".to_owned()], vec!["Order steel".to_owned(), "Pour".to_owned()]));

        // Edited and not scheduled again: the finish is not known, so nothing is said about it.
        let mut edited = project();
        activity(&mut edited, "A1000", "Dig", 48);
        let said = week(Some(before.clone()), edited.state().clone(), None, on("2027-01-11")).unwrap();
        assert_eq!((said.changes, &said.finish, &said.finish_moved, said.starts.total), (1, &None, &None, 0));

        // Nobody did anything, and nothing is due: there is no email to write.
        let quiet = week(Some(before.clone()), before.clone(), None, on("2027-06-07")).unwrap();
        assert!(quiet.is_quiet() && quiet.finish.as_deref() == Some("2027-01-20"), "{quiet:?}");
        let new = week(None, before, None, on("2027-01-04")).unwrap();
        assert_eq!((new.changes, new.finish_moved.is_none(), new.starts.total), (0, true, 2));
    }

    #[test]
    fn costs_and_resources_are_not_counted() {
        let mut s = project();
        let before = s.state().clone();
        let mut after = before.clone();
        after.document.activity_expenses = vec![json!({"kind": "sam_activity_expense_v1", "id": "X1", "activity_id": "A1000", "name": "Crane", "vendor": "", "planned_units": "1",
            "price_per_unit": {"amount": "5000", "currency": "CAD"}, "actual_cost": {"amount": "0", "currency": "CAD"}, "remaining_cost": {"amount": "5000", "currency": "CAD"}})];
        assert_eq!(week(Some(before.clone()), after, None, on("2027-06-07")).unwrap().changes, 0);
        activity(&mut s, "A1000", "Dig the trench", 40);
        assert_eq!(week(Some(before), s.state().clone(), None, on("2027-06-07")).unwrap().changes, 1);
    }
}
