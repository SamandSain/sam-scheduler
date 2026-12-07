//! Driving paths of a window: the longest path of each update in path order, the activity that introduced the movement,
//! whether the path moved, and the activities near the path.
use super::measure::{CalcView, Measure};
use super::report::{Amount, DrivingActivity, PathActivity};
use sam_domain::workspace::ProjectDocument;
use std::collections::{BTreeMap, BTreeSet};

/// The most near-path activities one window lists (the nearest by total float first).
pub(crate) const NEAR_LIMIT: usize = 500;

/// The activities on the path, in path order: by start, then finish, then ID.
pub(crate) fn ordered(view: &CalcView) -> Vec<String> {
    let mut rows: Vec<(&str, &str, &str)> = view
.acts
.iter()
.filter(|(_, a)| a.on_path)
.map(|(id, a)| (a.start.as_deref().unwrap_or(""), a.finish.as_deref().unwrap_or(""), id.as_str()))
.collect();
    rows.sort();
    rows.into_iter().map(|r| r.2.to_owned()).collect()
}

/// Everything one window's path work reads.
pub(crate) struct Ctx<'a> {
    pub a: &'a ProjectDocument,
    pub b: &'a ProjectDocument,
    pub va: &'a CalcView,
    pub vb: &'a CalcView,
    pub measure: &'a Measure,
    pub to_label: &'a str,
}

impl Ctx<'_> {
    fn name(&self, id: &str) -> String {
        self.b.activity_names.get(id).or_else(|| self.a.activity_names.get(id)).cloned().unwrap_or_default()
    }
    fn finish_a(&self, id: &str) -> Option<&str> {
        self.va.acts.get(id).and_then(|c| c.finish.as_deref())
    }
    fn finish_b(&self, id: &str) -> Option<&str> {
        self.vb.acts.get(id).and_then(|c| c.finish.as_deref())
    }
    /// The activity's own finish movement, when it is in both updates with a finish.
    pub fn moved(&self, id: &str) -> Option<Amount> {
        self.measure.amount(self.finish_a(id)?, self.finish_b(id)?).ok()
    }
    /// What the activity's on-path predecessors moved: the movement it inherited (a delay: the largest; a gain: the
    /// smallest), zero when it has none.
    fn inherited(&self, id: &str, delay: bool) -> i64 {
        let mut best = 0;
        for r in self.b.input.relationships.iter().filter(|r| r.successor == id) {
            if !self.vb.acts.get(&r.predecessor).is_some_and(|c| c.on_path) {
                continue;
            }
            if let Some(m) = self.moved(&r.predecessor) {
                best = if delay { best.max(m.minutes) } else { best.min(m.minutes) };
            }
        }
        best
    }

    fn row(&self, id: &str, on_start: bool, on_end: bool) -> PathActivity {
        let in_a = self.va.acts.contains_key(id);
        let in_b = self.vb.acts.contains_key(id);
        let moved = self.moved(id);
        let why = if !in_a {
            format!("Added in {}", self.to_label)
        } else if !in_b {
            format!("Deleted before {}", self.to_label)
        } else {
            match moved {
                None => "No finish to compare".to_owned(),
                Some(m) if m.minutes == 0 => "Did not move".to_owned(),
                Some(m) => {
                    let inherited = self.inherited(id, m.minutes > 0);
                    let own = m.minutes - inherited;
                    if own == 0 || (m.minutes > 0 && own < 0) || (m.minutes < 0 && own > 0) {
                        format!("Inherited from its predecessor ({:+} d)", self.measure.span(inherited).days)
                    } else if m.minutes > 0 {
                        format!("Its own delay: {:+} d beyond its predecessor's", self.measure.span(own).days)
                    } else {
                        format!("Its own gain: {:+} d beyond its predecessor's", self.measure.span(own).days)
                    }
                }
            }
        };
        PathActivity {
            id: id.to_owned(),
            name: self.name(id),
            on_path_at_start: on_start,
            on_path_at_end: on_end,
            added: !in_a,
            deleted: !in_b,
            finish_at_start: self.finish_a(id).map(str::to_owned),
            finish_at_end: self.finish_b(id).map(str::to_owned),
            moved,
            total_float_at_start: self.va.acts.get(id).and_then(|c| c.total_float).map(|t| self.measure.span(t)),
            total_float_at_end: self.vb.acts.get(id).and_then(|c| c.total_float).map(|t| self.measure.span(t)),
            why,
        }
    }

    pub fn start_rows(&self, path: &[String]) -> Vec<PathActivity> {
        path.iter().map(|id| self.row(id, true, self.vb.acts.get(id).is_some_and(|c| c.on_path))).collect()
    }

    pub fn end_rows(&self, path: &[String]) -> Vec<PathActivity> {
        path.iter().map(|id| self.row(id, self.va.acts.get(id).is_some_and(|c| c.on_path), true)).collect()
    }

    /// The end path's activity whose own finish moved most beyond the movement of its predecessors on the path.
    pub fn driving_activity(&self, end_path: &[String], movement: i64) -> Option<DrivingActivity> {
        if movement == 0 {
            return None;
        }
        let delay = movement > 0;
        let mut best: Option<(i64, &String, Amount, i64)> = None;
        for id in end_path {
            let Some(moved) = self.moved(id) else { continue };
            let inherited = self.inherited(id, delay);
            let introduced = moved.minutes - inherited;
            let better = match &best {
                None => true,
                Some((b, ..)) => if delay { introduced > *b } else { introduced < *b },
            };
            if better && (if delay { introduced > 0 } else { introduced < 0 }) {
                best = Some((introduced, id, moved, inherited));
            }
        }
        best.map(|(introduced, id, moved, inherited)| {
            DrivingActivity {
                id: id.clone(),
                name: self.name(id),
                moved,
                inherited: self.measure.from_minutes(inherited, 0),
                introduced: self.measure.from_minutes(introduced, 0),
            }
        })
    }

    /// Unfinished activities off the end path whose total float is within `days` of it, nearest first.
    pub fn near(&self, days: u32) -> Vec<PathActivity> {
        let limit = i64::from(days) * self.measure.per_day;
        let mut rows: Vec<(i64, &String)> = self
.vb
.acts
.iter()
.filter(|(_, c)| !c.on_path && !c.completed)
.filter_map(|(id, c)| c.total_float.filter(|t| *t > 0 && *t <= limit).map(|t| (t, id)))
.collect();
        rows.sort();
        rows.truncate(NEAR_LIMIT);
        rows.into_iter().map(|(_, id)| self.row(id, self.va.acts.get(id).is_some_and(|c| c.on_path), false)).collect()
    }
}

/// Whether the path moved, and why: the end's path shares no activity before the project finish with the start's, or its
/// first non-shared activity is new in the later update.
pub(crate) fn path_moved(start: &[String], end: &[String], earlier: &ProjectDocument) -> (bool, Option<String>) {
    if end.len() <= 1 {
        return (false, None);
    }
    let before_finish = &end[..end.len() - 1];
    let start_set: BTreeSet<&str> = start.iter().map(String::as_str).collect();
    if !before_finish.iter().any(|id| start_set.contains(id.as_str())) {
        return (true, Some("The later path shares no activity with the earlier path before the project finish.".into()));
    }
    let in_earlier: BTreeMap<&str, ()> = earlier.input.activities.iter().map(|a| (a.id.as_str(), ())).collect();
    if let Some(first) = before_finish.iter().find(|id| !start_set.contains(id.as_str()))
        && !in_earlier.contains_key(first.as_str())
    {
        return (true, Some(format!("The first activity of the later path that the earlier path did not have, {first}, is new.")));
    }
    (false, None)
}
