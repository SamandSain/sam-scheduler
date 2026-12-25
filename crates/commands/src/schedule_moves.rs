//! What a Schedule does to the dates a planner sees: whether the project's finish moves and by how much, and which activities move.
//! The raw values of a Schedule are hundreds of lines; this is what is read first (25 Dec 2026). Compared are the dates that were on
//! the screen, also when an edit had cleared the calculation (`ProjectState::display_calculation`), with the new ones.
use chrono::NaiveDate;
use sam_domain::{work_time::parse_minutes, workspace::{CalculatedSchedule, ProjectState}};
use std::collections::BTreeMap;
// A new activity shows dates before any Schedule has placed it: those are no dates to compare with.
use crate::provisional_dates::MARK;

/// One activity whose finish, start or total float is another one now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub activity: String,
    pub name: String,
    /// "YYYY-MM-DD HH:MM" before and after; empty when there was none.
    pub start: (String, String),
    pub finish: (String, String),
    /// Calendar days the finish moved; 0 when only the start or the float changed.
    pub days: i64,
    /// Total float in hours, as calculated.
    pub float: (String, String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moves {
    /// The project's finish before and after; empty when there was none.
    pub finish: (String, String),
    pub later: usize,
    pub earlier: usize,
    pub now_critical: usize,
    pub no_longer_critical: usize,
    /// The project's Must Finish By date when the new finish is after it.
    pub misses: Option<String>,
    /// The largest move first.
    pub rows: Vec<Moved>,
}

fn day(text: &str) -> Option<NaiveDate> { NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok() }

/// Calendar days from one date to another.
pub fn days_between(before: &str, after: &str) -> i64 { match (day(before), day(after)) { (Some(a), Some(b)) => (b - a).num_days(), _ => 0 } }

fn finish_of(calc: &CalculatedSchedule) -> String {
    calc.scheduled_finish().map(str::to_owned).or_else(|| calc.activities.iter().filter(|a| !a.values.contains_key(MARK)).filter_map(|a| a.values.get("act_end_date").filter(|v| !v.is_empty()).or_else(|| a.values.get("early_end_date"))).max().cloned()).unwrap_or_default()
}

pub fn between(before: &ProjectState, after: &ProjectState) -> Moves {
    let derived = if before.display_calculation().is_none() { crate::file_dates::derive(before) } else { None };
    let (old, Some(new)) = (before.display_calculation().or(derived.as_deref()), after.display_calculation()) else { return Moves::default() };
    let values = |calc: Option<&CalculatedSchedule>| -> BTreeMap<String, BTreeMap<String, String>> { calc.map(|c| c.activities.iter().filter(|r| !r.values.contains_key(MARK)).map(|r| (r.key.activity.clone(), r.values.clone())).collect()).unwrap_or_default() };
    let (was, is) = (values(old), values(Some(new)));
    let doc = &after.document;
    let critical = |v: &BTreeMap<String, String>| if doc.settings.critical_method == "longest_path" { ["sam_longest_path_v1", "sam_driving_path_v1", "driving_path_flag"].iter().find_map(|k| v.get(*k)).is_some_and(|f| f == "Y") }
        else { v.get("total_float_hr_cnt").and_then(|f| parse_minutes(f).ok()).is_some_and(|m| m <= i64::from(doc.settings.critical_threshold_hours) * 60) };
    let mut moves = Moves { finish: (old.map(finish_of).unwrap_or_default(), finish_of(new)), ..Moves::default() };
    let nothing = BTreeMap::new();
    for a in &doc.input.activities {
        let (b, n) = (was.get(&a.id).unwrap_or(&nothing), is.get(&a.id).unwrap_or(&nothing));
        let get = |v: &BTreeMap<String, String>, keys: [&str; 2]| keys.iter().find_map(|k| v.get(*k).filter(|t| !t.is_empty())).cloned().unwrap_or_default();
        let start = (get(b, ["act_start_date", "early_start_date"]), get(n, ["act_start_date", "early_start_date"]));
        let finish = (get(b, ["act_end_date", "early_end_date"]), get(n, ["act_end_date", "early_end_date"]));
        let float = (get(b, ["total_float_hr_cnt", ""]), get(n, ["total_float_hr_cnt", ""]));
        let days = days_between(&finish.0, &finish.1);
        if !b.is_empty() {
            match finish.1.cmp(&finish.0) { std::cmp::Ordering::Greater if !finish.0.is_empty() => moves.later += 1, std::cmp::Ordering::Less if !finish.1.is_empty() => moves.earlier += 1, _ => {} }
            match (critical(b), critical(n)) { (false, true) => moves.now_critical += 1, (true, false) => moves.no_longer_critical += 1, _ => {} }
        }
        let hours = |t: &str| parse_minutes(t).ok();
        if start.0 != start.1 || finish.0 != finish.1 || hours(&float.0) != hours(&float.1) {
            moves.rows.push(Moved { activity: a.id.clone(), name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(), start, finish, days, float });
        }
    }
    moves.rows.sort_by(|a, b| b.days.abs().cmp(&a.days.abs()).then_with(|| a.finish.1.cmp(&b.finish.1)).then_with(|| a.activity.cmp(&b.activity)));
    moves.misses = doc.input.project.must_finish_by.clone().filter(|by| !by.is_empty() && !moves.finish.1.is_empty() && days_between(by, &moves.finish.1) > 0);
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    #[test]
    fn five_more_days_on_the_chain_move_the_finish_and_a_side_activity_stays() {
        let mut s = Session::new(new_document("P", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        let mut run = |s: &mut Session, v: serde_json::Value| s.execute(serde_json::from_value(v).unwrap()).unwrap();
        for (id, hours) in [("A", 40), ("B", 40), ("SIDE", 8)] { run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": hours})); }
        run(&mut s, json!({"command": "link", "predecessor": "A", "successor": "B"}));
        // The first Schedule: nothing was there before, so nothing "moved".
        let first = s.preview_schedule_in_memory(None).unwrap();
        let moves = first.moves().unwrap();
        assert_eq!((moves.finish.0.as_str(), &moves.finish.1[..10], moves.later, moves.now_critical), ("", "2027-01-15", 0, 0));
        s.apply_review_preview(first).unwrap();
        // An edit clears the dates; the comparison is still with what was on the screen.
        run(&mut s, json!({"command": "upsert_activity", "previous_id": "A", "id": "A", "name": "A", "wbs": "ROOT", "duration_hours": 80}));
        let second = s.preview_schedule_in_memory(None).unwrap();
        let moves = second.moves().unwrap();
        assert_eq!((&moves.finish.0[..10], &moves.finish.1[..10], days_between(&moves.finish.0, &moves.finish.1)), ("2027-01-15", "2027-01-22", 7));
        assert_eq!((moves.later, moves.earlier, moves.now_critical, moves.no_longer_critical), (2, 0, 0, 0));
        assert_eq!(moves.rows.iter().map(|r| (r.activity.as_str(), r.days)).collect::<Vec<_>>(), [("A", 7), ("B", 7), ("SIDE", 0)], "the side activity only has more float");
        s.apply_review_preview(second).unwrap();
        // Again: the same dates, and nothing to say.
        let third = s.preview_schedule_in_memory(None).unwrap();
        assert!(third.moves().unwrap().rows.is_empty());
    }
}
