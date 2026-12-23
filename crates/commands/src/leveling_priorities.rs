//! The leveling priorities (A23): the ordered list of activity fields, each ascending or descending, that decides which activity
//! gets a resource first. Level Resources' list and the list an imported file holds (SCHEDOPTIONS LevelPriorityList) are the same
//! list and order the activities the same way.
use sam_domain::leveling::ActivityPriority;
use sam_domain::workspace::{CalculatedSchedule, ProjectDocument};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// The activity fields the Leveling priorities list offers (the ones SAM keeps per activity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    LevelingPriority,
    ActivityId,
    ActivityName,
    Start,
    Finish,
    LateStart,
    LateFinish,
    TotalFloat,
    FreeFloat,
    OriginalDuration,
    RemainingDuration,
}

impl Field {
    pub const ALL: [Field; 11] = [
        Field::LevelingPriority, Field::ActivityId, Field::ActivityName, Field::Start, Field::Finish, Field::LateStart, Field::LateFinish,
        Field::TotalFloat, Field::FreeFloat, Field::OriginalDuration, Field::RemainingDuration,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Field::LevelingPriority => "Activity Leveling Priority",
            Field::ActivityId => "Activity ID",
            Field::ActivityName => "Activity Name",
            Field::Start => "Start",
            Field::Finish => "Finish",
            Field::LateStart => "Late Start",
            Field::LateFinish => "Late Finish",
            Field::TotalFloat => "Total Float",
            Field::FreeFloat => "Free Float",
            Field::OriginalDuration => "Original Duration",
            Field::RemainingDuration => "Remaining Duration",
        }
    }

    /// The field an XER names in its priority list.
    fn from_source(name: &str) -> Option<Self> {
        Some(match name {
            "priority_type" => Field::LevelingPriority,
            "task_code" => Field::ActivityId,
            "task_name" => Field::ActivityName,
            "start_date" | "early_start_date" => Field::Start,
            "end_date" | "early_end_date" => Field::Finish,
            "late_start_date" => Field::LateStart,
            "late_end_date" => Field::LateFinish,
            "total_float_hr_cnt" => Field::TotalFloat,
            "free_float_hr_cnt" => Field::FreeFloat,
            "target_drtn_hr_cnt" => Field::OriginalDuration,
            "remain_drtn_hr_cnt" => Field::RemainingDuration,
            _ => return None,
        })
    }
}

/// One row of the Leveling priorities list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PriorityRow {
    pub field: Field,
    pub descending: bool,
}

/// What the priorities sort an activity by. A date or float is empty until the project is scheduled.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub id: String,
    pub name: String,
    /// The Activity Leveling Priority as a rank: a lower one comes first.
    pub rank: i32,
    pub start: String,
    pub finish: String,
    pub late_start: String,
    pub late_finish: String,
    /// Working hours.
    pub float: Option<f64>,
    pub free_float: Option<f64>,
    pub duration: sam_domain::schedule::Hours,
    pub remaining: sam_domain::schedule::Hours,
}

/// Every activity's facts, its dates and float from the schedule result; `rank` reads its Activity Leveling Priority.
pub fn facts(doc: &ProjectDocument, calculation: Option<&CalculatedSchedule>, rank: impl Fn(sam_domain::schedule::LevelingPriority) -> i32) -> Vec<Facts> {
    let results: BTreeMap<&str, &BTreeMap<String, String>> =
        calculation.iter().flat_map(|c| c.activities.iter()).map(|a| (a.key.activity.as_str(), &a.values)).collect();
    doc.input.activities.iter().map(|a| {
        let result = |field: &str| results.get(a.id.as_str()).and_then(|v| v.get(field)).cloned().unwrap_or_default();
        Facts {
            id: a.id.clone(),
            name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(),
            rank: rank(a.leveling_priority),
            start: a.actual_start.clone().unwrap_or_else(|| result("early_start_date")),
            finish: a.actual_finish.clone().unwrap_or_else(|| result("early_end_date")),
            late_start: result("late_start_date"),
            late_finish: result("late_end_date"),
            float: result("total_float_hr_cnt").trim().parse().ok(),
            free_float: result("free_float_hr_cnt").trim().parse().ok(),
            duration: a.duration_hours,
            remaining: a.remaining_duration_hours.unwrap_or(if a.status == "completed" { Default::default() } else { a.duration_hours }),
        }
    }).collect()
}

fn compare(a: &Facts, b: &Facts, row: PriorityRow) -> Ordering {
    let turned = |o: Ordering| if row.descending { o.reverse() } else { o };
    // An activity without a value for the field (no date or float calculated) comes after every one that has it, whichever the order.
    let dated = |x: &str, y: &str| match (x.is_empty(), y.is_empty()) {
        (false, false) => turned(x.cmp(y)),
        (x, y) => x.cmp(&y),
    };
    let number = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(x), Some(y)) => turned(x.partial_cmp(&y).unwrap_or(Ordering::Equal)),
        (x, y) => x.is_none().cmp(&y.is_none()),
    };
    match row.field {
        Field::LevelingPriority => turned(a.rank.cmp(&b.rank)),
        Field::ActivityId => turned(a.id.cmp(&b.id)),
        Field::ActivityName => turned(a.name.cmp(&b.name)),
        Field::Start => dated(&a.start, &b.start),
        Field::Finish => dated(&a.finish, &b.finish),
        Field::LateStart => dated(&a.late_start, &b.late_start),
        Field::LateFinish => dated(&a.late_finish, &b.late_finish),
        Field::TotalFloat => number(a.float, b.float),
        Field::FreeFloat => number(a.free_float, b.free_float),
        Field::OriginalDuration => turned(a.duration.cmp(&b.duration)),
        Field::RemainingDuration => turned(a.remaining.cmp(&b.remaining)),
    }
}

/// One explicit priority per activity in the order the list gives: with no rows each activity keeps its Activity
/// Leveling Priority's rank; otherwise the activities are numbered 1, 2,... in the order the rows sort them, activities the
/// rows do not tell apart sharing a number (they are then leveled by Activity ID).
pub fn in_order(facts: &[Facts], rows: &[PriorityRow]) -> Vec<ActivityPriority> {
    if rows.is_empty() {
        return facts.iter().map(|f| ActivityPriority { activity_id: f.id.clone(), priority: f.rank }).collect();
    }
    let order = |a: &Facts, b: &Facts| rows.iter().map(|r| compare(a, b, *r)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal);
    let mut sorted: Vec<&Facts> = facts.iter().collect();
    sorted.sort_by(|a, b| order(a, b));
    let mut out = Vec::with_capacity(sorted.len());
    let mut number = 0;
    let mut previous: Option<&Facts> = None;
    for f in sorted {
        if previous.is_none_or(|p| order(p, f).is_ne()) {
            number += 1;
        }
        out.push(ActivityPriority { activity_id: f.id.clone(), priority: number });
        previous = Some(f);
    }
    out
}

/// The priority list a file holds: "field,ORDER" entries, each ended by U+007F twice, the order "ASC", "ASC_BY_FIELD/ASC" or the
/// same with DESC. Returns its rows in order and the entries SAM has no such field or order for, as the file writes them.
pub fn from_source(list: &str) -> (Vec<PriorityRow>, Vec<String>) {
    let mut rows: Vec<PriorityRow> = Vec::new();
    let mut unread = Vec::new();
    for entry in list.split('\u{7f}').map(str::trim).filter(|e| !e.is_empty()) {
        let (name, order) = entry.split_once(',').unwrap_or((entry, "ASC"));
        let descending = match order.rsplit('/').next().unwrap_or(order).trim() {
            o if o.starts_with("ASC") => Some(false),
            o if o.starts_with("DESC") => Some(true),
            _ => None,
        };
        match (Field::from_source(name.trim()), descending) {
            (Some(field), Some(descending)) if rows.iter().all(|r| r.field != field) => rows.push(PriorityRow { field, descending }),
            (Some(_), Some(_)) => {}
            _ => unread.push(entry.to_owned()),
        }
    }
    (rows, unread)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: &str, rank: i32, hours: u32) -> Facts {
        Facts { id: id.into(), name: format!("Name {id}"), rank, duration: sam_domain::schedule::Hours::from_whole(hours), ..Facts::default() }
    }
    fn numbers(list: &[Facts], rows: &[PriorityRow]) -> Vec<(String, i32)> {
        let mut got: Vec<(String, i32)> = in_order(list, rows).into_iter().map(|p| (p.activity_id, p.priority)).collect();
        got.sort();
        got
    }

    #[test]
    fn no_leveling_priorities_keep_each_activitys_own_priority() {
        let list = [fact("A", 1, 3), fact("B", -1, 2), fact("C", 0, 1)];
        assert_eq!(numbers(&list, &[]), [("A".into(), 1), ("B".into(), -1), ("C".into(), 0)]);
    }

    #[test]
    fn listed_fields_number_the_activities_in_their_sort_order_and_ties_share_a_number() {
        let list = [fact("A", 0, 3), fact("B", 0, 2), fact("C", -2, 2)];
        let first = PriorityRow { field: Field::LevelingPriority, descending: false };
        assert_eq!(numbers(&list, &[first, PriorityRow { field: Field::OriginalDuration, descending: true }]), [("A".into(), 2), ("B".into(), 3), ("C".into(), 1)]);
        assert_eq!(numbers(&list, &[first]), [("A".into(), 2), ("B".into(), 2), ("C".into(), 1)]);
    }

    #[test]
    fn an_activity_without_the_value_comes_last_in_either_order() {
        let mut list = [fact("A", 0, 1), fact("B", 0, 1), fact("C", 0, 1)];
        (list[0].float, list[1].float) = (Some(16.), Some(8.));
        (list[0].late_start, list[1].late_start) = ("2027-03-02 08:00".into(), "2027-03-01 08:00".into());
        for field in [Field::TotalFloat, Field::LateStart] {
            assert_eq!(numbers(&list, &[PriorityRow { field, descending: false }]), [("A".into(), 2), ("B".into(), 1), ("C".into(), 3)]);
            assert_eq!(numbers(&list, &[PriorityRow { field, descending: true }]), [("A".into(), 1), ("B".into(), 2), ("C".into(), 3)]);
        }
    }

    #[test]
    fn a_files_list_is_read_in_its_order_and_what_sam_does_not_have_is_named() {
        let row = |field, descending| PriorityRow { field, descending };
        assert_eq!(from_source("priority_type,ASC_BY_FIELD/ASC\u{7f}\u{7f}"), (vec![row(Field::LevelingPriority, false)], vec![]));
        assert_eq!(from_source("priority_type,ASC\u{7f}\u{7f}"), (vec![row(Field::LevelingPriority, false)], vec![]));
        assert_eq!(from_source(""), (vec![], vec![]));
        assert_eq!(
            from_source("total_float_hr_cnt,ASC_BY_FIELD/ASC\u{7f}\u{7f}remain_drtn_hr_cnt,DESC_BY_FIELD/DESC\u{7f}\u{7f}user_field_12,ASC\u{7f}\u{7f}total_float_hr_cnt,DESC\u{7f}\u{7f}"),
            (vec![row(Field::TotalFloat, false), row(Field::RemainingDuration, true)], vec!["user_field_12,ASC".to_owned()])
);
    }
}
