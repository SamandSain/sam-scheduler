//! Activity critical paths: release 25's View > Activity Critical Path. For a selected not-started or
//! in-progress activity it shows the activities on the most critical path behind it (backward), ahead of it (forward),
//! both (the whole path), or the backward path plus the activities whose resource assignments drive it (resource).
//! Completed and WBS Summary activities are left out. More paths can be added up to 30, one path at a time.
//!
//! the database (Showing activity critical paths): "The criticality of each path is determined according to the latest early
//! finish date of activities (or the latest early start date for start milestones) and then according to the lowest
//! total float. If multiple activities on a path have the same early finish date and equal total float, Activity ID is
//! used as a tie-breaker (in ascending order). The criticality of resource assignments... is determined according to
//! the latest resource assignment early finish date... again the Activity ID is used as a tie-breaker."
//!
//! Decided (SAM's reading where the database gives no step-by-step rule): path 1 follows the driving relationship
//! chain from the selected activity (the saved driving flags; with none saved, the most critical neighbour); path
//! n+1 starts at the most critical activity that is behind (ahead of) the selected activity and not yet on a path, and
//! follows its driving chain until it meets an activity already on a path. A resource driver of an activity is the other
//! activity with a shared resource that finishes latest at or before this one starts (ties by Activity ID).
//! exists yet.
//! Read-only over the saved Schedule result.
use crate::{Result, current};
use sam_domain::{assignments::ResourceAssignment, schedule::Activity, work_time::parse_minutes, workspace::ProjectState};
use std::collections::{BTreeMap, BTreeSet};

/// The standard most paths one view shows.
pub const MAX_PATHS: u32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Show Backward Activity Critical Paths.
    Backward,
    /// Show Resource Critical Paths.
    Resource,
    /// Show Forward Activity Critical Paths.
    Forward,
    /// Show Activity Critical Paths (backward and forward).
    Both,
}

/// One activity of the view and the number of the critical path it is on (1 is the most critical).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub path: u32,
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub activity_id: String,
    pub direction: Direction,
    /// Members ordered by path number, then early finish, then ID.
    pub members: Vec<Member>,
    /// How many paths there are in the direction(s) asked, up to [`MAX_PATHS`].
    pub available: u32,
    /// "current", "stale" or "not_scheduled".
    pub results: &'static str,
}

struct Net<'a> {
    acts: BTreeMap<&'a str, &'a Activity>,
    preds: BTreeMap<&'a str, Vec<&'a str>>,
    succs: BTreeMap<&'a str, Vec<&'a str>>,
    /// activity -> predecessors whose relationship drives it (None when the result holds no driving flags).
    driving: Option<BTreeMap<&'a str, Vec<&'a str>>>,
    finish: BTreeMap<&'a str, String>,
    start: BTreeMap<&'a str, String>,
    float: BTreeMap<&'a str, i64>,
    resources: BTreeMap<&'a str, BTreeSet<String>>,
}

impl<'a> Net<'a> {
    fn eligible(&self, id: &str) -> bool {
        self.acts.get(id).is_some_and(|a| a.status != "completed" && a.activity_type != "wbs_summary")
    }
    /// Sort key: most critical first (latest early finish, lowest float, lowest ID).
    fn rank(&self, id: &'a str) -> (std::cmp::Reverse<&str>, i64, &'a str) {
        (std::cmp::Reverse(self.finish.get(id).map_or("", String::as_str)), self.float.get(id).copied().unwrap_or(i64::MAX), id)
    }
    fn best(&self, ids: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
        ids.into_iter().filter(|i| self.eligible(i)).min_by_key(|i| self.rank(*i))
    }
    /// The next activity back along the driving chain.
    fn driver_back(&self, id: &'a str) -> Option<&'a str> {
        let all = self.preds.get(id)?;
        match &self.driving {
            Some(d) => self.best(d.get(id).into_iter().flatten().copied().filter(|p| all.contains(p))),
            None => self.best(all.iter().copied()),
        }
    }
    /// The next activity ahead along the driving chain.
    fn driven_forward(&self, id: &'a str) -> Option<&'a str> {
        let all = self.succs.get(id)?;
        let candidates = all.iter().copied().filter(|s| match &self.driving {
            Some(d) => d.get(s).is_some_and(|p| p.contains(&id)),
            None => true,
        });
        self.best(candidates)
    }
    fn closure(&self, from: &'a str, forward: bool) -> BTreeSet<&'a str> {
        let edges = if forward { &self.succs } else { &self.preds };
        let mut seen = BTreeSet::new();
        let mut stack = vec![from];
        while let Some(at) = stack.pop() {
            for &n in edges.get(at).into_iter().flatten() {
                if self.eligible(n) && seen.insert(n) { stack.push(n); }
            }
        }
        seen
    }
    /// Up to `count` paths from `from` in one direction: (activity, path number).
    fn paths(&self, from: &'a str, forward: bool, count: u32, taken: &mut BTreeMap<&'a str, u32>) -> u32 {
        let step = |id: &'a str| if forward { self.driven_forward(id) } else { self.driver_back(id) };
        let mut found = 0;
        let mut start = Some(from);
        let pool = self.closure(from, forward);
        while found < count {
            let Some(head) = start else { break };
            found += 1;
            let mut at = Some(head);
            while let Some(id) = at {
                if taken.contains_key(id) && id != from { break; }
                taken.insert(id, found);
                at = step(id).filter(|n| !taken.contains_key(n));
            }
            start = self.best(pool.iter().copied().filter(|p| !taken.contains_key(p)));
        }
        found
    }
}

/// The critical-path view of `activity_id` in the project's saved state, with `count` paths (1 to [`MAX_PATHS`]).
pub fn paths(state: &ProjectState, activity_id: &str, direction: Direction, count: u32) -> Result<Paths> {
    let doc = &state.document;
    let acts: BTreeMap<&str, &Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let selected = acts.get(activity_id).ok_or_else(|| format!("Activity {activity_id} is not in project {}", doc.input.project.id))?;
    if selected.status == "completed" || selected.activity_type == "wbs_summary" {
        return Err("Select a not started or in progress activity to show its critical paths.".into());
    }
    let count = count.clamp(1, MAX_PATHS);
    let calc = state.displayed_calculation();
    let results = match calc {
        None => "not_scheduled",
        Some(c) if current(doc, c)? => "current",
        Some(_) => "stale",
    };
    let values: BTreeMap<&str, &BTreeMap<String, String>> =
        calc.iter().flat_map(|c| c.activities.iter()).map(|a| (a.key.activity.as_str(), &a.values)).collect();
    let value = |id: &str, key: &str| values.get(id).and_then(|v| v.get(key)).filter(|s| !s.is_empty()).cloned();
    let key_of = |s: &str| acts.get_key_value(s).map(|(k, _)| *k);
    let mut net = Net {
        acts: acts.clone(), preds: BTreeMap::new(), succs: BTreeMap::new(), driving: None,
        finish: BTreeMap::new(), start: BTreeMap::new(), float: BTreeMap::new(), resources: BTreeMap::new(),
    };
    for r in &doc.input.relationships {
        if let (Some(p), Some(s)) = (key_of(r.predecessor.as_str()), key_of(r.successor.as_str())) {
            net.preds.entry(s).or_default().push(p);
            net.succs.entry(p).or_default().push(s);
        }
    }
    let key = sam_engine::compat::driving_flag::DRIVING_PREDS_KEY;
    if values.values().any(|v| v.contains_key(key)) {
        let mut d: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (&id, v) in &values {
            if let (Some(text), Some(k)) = (v.get(key), key_of(id)) {
                d.insert(k, sam_engine::compat::driving_flag::driving_predecessors(text).into_iter().filter_map(|p| key_of(p)).collect());
            }
        }
        net.driving = Some(d);
    }
    // An imported project's resource sharing is read from the assignments its file holds (resource_copy::view_document).
    let viewed = crate::resource_copy::view_calculated(doc);
    let viewed_acts: BTreeMap<&str, &sam_domain::schedule::Activity> = viewed.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    for (&id, a) in &acts {
        let start = a.actual_start.clone().or_else(|| value(id, "early_start_date")).unwrap_or_default();
        let finish = a.actual_finish.clone().or_else(|| value(id, "early_end_date")).unwrap_or_default();
        // A start milestone is ranked by its early start (the database).
        net.finish.insert(id, if a.activity_type == "start_milestone" { start.clone() } else { finish });
        net.start.insert(id, start);
        if let Some(f) = value(id, "total_float_hr_cnt").and_then(|f| parse_minutes(&f).ok()) {
            net.float.insert(id, f);
        }
        let held: BTreeSet<String> = viewed_acts.get(id).map_or(&a.resources, |v| &v.resources).iter().filter_map(|v| ResourceAssignment::read(v).ok()).map(|r| r.resource_id).collect();
        if !held.is_empty() { net.resources.insert(id, held); }
    }
    let from = *acts.get_key_value(activity_id).map(|(k, _)| k).unwrap();
    let mut taken: BTreeMap<&str, u32> = BTreeMap::new();
    taken.insert(from, 1);
    let mut available = 0;
    if matches!(direction, Direction::Backward | Direction::Both | Direction::Resource) {
        available = available.max(net.paths(from, false, count, &mut taken));
    }
    if matches!(direction, Direction::Forward | Direction::Both) {
        let mut fwd = BTreeMap::new();
        fwd.insert(from, 1);
        available = available.max(net.paths(from, true, count, &mut fwd));
        for (id, p) in fwd {
            taken.entry(id).or_insert(p);
        }
    }
    if direction == Direction::Resource {
        // Each member's resource driver (and the driver's own backward chain), on the member's path.
        let members: Vec<(&str, u32)> = taken.iter().map(|(k, v)| (*k, *v)).collect();
        for (id, path) in members {
            let Some(mine) = net.resources.get(id) else { continue };
            let my_start = net.start.get(id).map_or("", String::as_str);
            let driver = net.best_resource_driver(id, mine, my_start);
            let mut at = driver;
            while let Some(d) = at {
                if taken.contains_key(d) { break; }
                taken.insert(d, path);
                at = net.driver_back(d).filter(|n| !taken.contains_key(n));
            }
        }
    }
    let mut members: Vec<Member> = taken.into_iter().map(|(id, path)| Member { id: id.into(), path }).collect();
    members.sort_by(|a, b| {
        a.path.cmp(&b.path)
.then_with(|| net.finish.get(a.id.as_str()).cmp(&net.finish.get(b.id.as_str())))
.then_with(|| a.id.cmp(&b.id))
    });
    Ok(Paths { activity_id: activity_id.into(), direction, members, available: available.min(MAX_PATHS), results })
}

impl<'a> Net<'a> {
    /// The other eligible activity sharing a resource with `id` that finishes latest at or before `start`.
    fn best_resource_driver(&self, id: &str, mine: &BTreeSet<String>, start: &str) -> Option<&'a str> {
        self.resources.iter()
.filter(|(other, held)| **other != id && self.eligible(other) && held.iter().any(|r| mine.contains(r)))
.filter(|(other, _)| {
                let f = self.finish.get(**other).map_or("", String::as_str);
                !f.is_empty() && !start.is_empty() && f <= start
            })
.map(|(other, _)| *other)
.min_by_key(|other| self.rank(*other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net<'a>(acts: &'a BTreeMap<&'a str, Activity>, edges: &[(&'a str, &'a str)], finish: &[(&'a str, &str, i64)]) -> Net<'a> {
        let mut n = Net {
            acts: acts.iter().map(|(k, v)| (*k, v)).collect(), preds: BTreeMap::new(), succs: BTreeMap::new(), driving: None,
            finish: BTreeMap::new(), start: BTreeMap::new(), float: BTreeMap::new(), resources: BTreeMap::new(),
        };
        for (p, s) in edges {
            n.preds.entry(s).or_default().push(p);
            n.succs.entry(p).or_default().push(s);
        }
        for (id, f, tf) in finish {
            n.finish.insert(id, (*f).to_string());
            n.float.insert(id, *tf);
        }
        n
    }

    fn activity(id: &str, status: &str) -> Activity {
        serde_json::from_value(serde_json::json!({
            "id": id, "wbs": "ROOT", "type": "task_dependent", "calendar": "std", "duration_hours": 8, "status": status,
            "duration_type": "fixed_duration_and_units", "percent_complete_type": "duration",
            "actual_start": null, "actual_finish": null, "expected_finish": null,
            "constraints": [], "resources": []
        })).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn the_latest_finish_then_lowest_float_then_id_picks_the_driver() {
        let acts: BTreeMap<&str, Activity> = ["A", "B", "C", "D"].into_iter().map(|i| (i, activity(i, "not_started"))).collect();
        let n = net(&acts, &[("A", "D"), ("B", "D"), ("C", "D")],
            &[("A", "2026-01-05 17:00", 0), ("B", "2026-01-06 17:00", 8), ("C", "2026-01-06 17:00", 0)]);
        // B and C finish latest; C has the lower float.
        assert_eq!(n.driver_back("D"), Some("C"));
        // Equal finish and float: the lower ID.
        let n = net(&acts, &[("A", "D"), ("B", "D")], &[("A", "2026-01-05 17:00", 0), ("B", "2026-01-05 17:00", 0)]);
        assert_eq!(n.driver_back("D"), Some("A"));
    }

    #[test]
    fn completed_activities_are_left_out_and_more_paths_add_the_next_branch() {
        let mut acts: BTreeMap<&str, Activity> = ["A", "B", "C", "D"].into_iter().map(|i| (i, activity(i, "not_started"))).collect();
        acts.insert("A", activity("A", "completed"));
        let n = net(&acts, &[("A", "D"), ("B", "D"), ("C", "D")],
            &[("B", "2026-01-06 17:00", 0), ("C", "2026-01-05 17:00", 8)]);
        let mut taken = BTreeMap::from([("D", 1)]);
        assert_eq!(n.paths("D", false, 1, &mut taken), 1);
        assert_eq!(taken, BTreeMap::from([("B", 1), ("D", 1)]));
        let mut taken = BTreeMap::from([("D", 1)]);
        assert_eq!(n.paths("D", false, 2, &mut taken), 2);
        assert_eq!(taken.get("C"), Some(&2));
        assert!(!taken.contains_key("A"), "a completed activity is not on a path");
    }
}
