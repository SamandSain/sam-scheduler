//! Circular Relationships: the loops that keep a project from being scheduled, each in relationship order, shortest first, with the one
//! relationship to delete. An imported file may hold loops (Schedule stops on them and names the activities); this says how to fix them.
//!
//! - Deleting every suggested relationship leaves no loop: each loop listed is found with the suggestions before it already gone, so two
//!   loops that share the suggested relationship are one row.
//! - The suggestion is the relationship the last dates break the most: the dates were calculated before the loop was closed, so the
//!   relationship that closed it does not fit them. When every relationship fits, it is the one added last.
use sam_domain::{schedule::Relationship, workspace::ProjectState};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The most loops listed; the rest show once these are fixed.
const MOST: usize = 100;
/// The most activities a loop is looked for from, within one tangle of loops: more only makes "shortest" exact in very large ones.
const STARTS: usize = 300;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LoopLink {
    pub predecessor: String,
    pub predecessor_name: String,
    pub successor: String,
    pub successor_name: String,
    /// "FS", "SS", "FF" or "SF".
    pub relationship_type: String,
    pub lag_hours: sam_domain::work_time::SignedHours,
    /// Whether the last dates keep this relationship; none when either activity has no dates.
    pub fits_last_dates: Option<bool>,
}

impl LoopLink {
    /// "A1320 → A1300 SS +16h".
    pub fn words(&self) -> String {
        let lag = match self.lag_hours.minutes() {
            0 => String::new(),
            minutes => format!(" {}{}h", if minutes > 0 { "+" } else { "" }, self.lag_hours),
        };
        format!("{} \u{2192} {} {}{lag}", self.predecessor, self.successor, self.relationship_type)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Loop {
    /// In relationship order: the successor of each is the predecessor of the next, and the last leads back to the first.
    pub links: Vec<LoopLink>,
    /// The link to delete, as its place in `links`.
    pub suggested: usize,
    pub why: String,
}

impl Loop {
    /// "A1300 → A1310 → A1320 → A1300", shortened in the middle when long.
    pub fn in_order(&self, most: usize) -> String {
        let mut ids: Vec<&str> = self.links.iter().map(|l| l.predecessor.as_str()).collect();
        let back = ids.first().copied().unwrap_or_default();
        let hidden = ids.len().saturating_sub(most);
        let tail = if hidden > 0 { ids.split_off(most) } else { vec![] };
        let mut text = ids.join(" \u{2192} ");
        if !tail.is_empty() {
            text.push_str(&format!(" \u{2192} {hidden} more"));
        }
        format!("{text} \u{2192} {back}")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Loops {
    pub project: String,
    pub loops: Vec<Loop>,
    /// More loops than are listed.
    pub more: bool,
}

/// Every loop to fix in the project, shortest first. Reads only.
pub fn find(state: &ProjectState) -> Loops {
    let input = &state.document.input;
    let project = input.project.id.clone();
    let mut out = Loops { project, loops: vec![], more: false };
    let place: BTreeMap<&str, usize> = input.activities.iter().enumerate().map(|(i, a)| (a.id.as_str(), i)).collect();
    let dates = last_dates(state);
    for group in sam_domain::schedule::relationship_loops(input) {
        let inside: BTreeSet<usize> = group.iter().filter_map(|id| place.get(id.as_str()).copied()).collect();
        // The group's own relationships, by their place in the project's list.
        let mut left: BTreeMap<usize, (usize, usize)> = input
.relationships
.iter()
.enumerate()
.filter_map(|(at, r)| Some((at, (*place.get(r.predecessor.as_str())?, *place.get(r.successor.as_str())?))))
.filter(|(_, (a, b))| inside.contains(a) && inside.contains(b))
.collect();
        while let Some(links) = shortest(&mut left) {
            if out.loops.len() == MOST {
                out.more = true;
                break;
            }
            let (suggested, why) = suggest(&links, &input.relationships, &dates);
            left.remove(&links[suggested]);
            out.loops.push(Loop { links: links.iter().map(|&at| link(state, &input.relationships[at], &dates)).collect(), suggested, why });
        }
    }
    out.loops.sort_by(|a, b| a.links.len().cmp(&b.links.len()).then_with(|| a.links[0].predecessor.cmp(&b.links[0].predecessor)));
    out
}

/// The loop a new relationship would make, for the words of its refusal: "A → B → C → A". None when it makes none.
pub fn made_by(input: &sam_domain::schedule::ProjectSnapshot) -> Option<String> {
    let group = sam_domain::schedule::relationship_loops(input).into_iter().next()?;
    let place: BTreeMap<&str, usize> = input.activities.iter().enumerate().map(|(i, a)| (a.id.as_str(), i)).collect();
    let mut left: BTreeMap<usize, (usize, usize)> = input
.relationships
.iter()
.enumerate()
.filter(|(_, r)| group.contains(&r.predecessor) && group.contains(&r.successor))
.filter_map(|(at, r)| Some((at, (*place.get(r.predecessor.as_str())?, *place.get(r.successor.as_str())?))))
.collect();
    let links = shortest(&mut left)?;
    let mut ids: Vec<&str> = links.iter().take(8).map(|&at| input.relationships[at].predecessor.as_str()).collect();
    if links.len() > 8 {
        ids.push("...");
    }
    ids.push(input.relationships[links[0]].predecessor.as_str());
    Some(ids.join(" \u{2192} "))
}

/// The shortest loop of these relationships, in order, starting at its lowest activity. Relationships on no loop are dropped from `left`.
fn shortest(left: &mut BTreeMap<usize, (usize, usize)>) -> Option<Vec<usize>> {
    // An activity with nothing before it, or nothing after it, is on no loop: drop its relationships until none is left like that.
    loop {
        let (from, to): (BTreeSet<usize>, BTreeSet<usize>) = (left.values().map(|e| e.0).collect(), left.values().map(|e| e.1).collect());
        let before = left.len();
        left.retain(|_, (a, b)| to.contains(a) && from.contains(b));
        if left.len() == before {
            break;
        }
    }
    let mut next: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    for (&at, &(a, b)) in left.iter() {
        next.entry(a).or_default().push((b, at));
    }
    let mut best: Option<Vec<usize>> = None;
    for &start in next.keys().take(STARTS) {
        let most = best.as_ref().map_or(usize::MAX, Vec::len);
        // Breadth first from `start` until it comes back round.
        let mut came: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        let mut queue = VecDeque::from([(start, 0usize)]);
        let mut closing = None;
        'search: while let Some((at, steps)) = queue.pop_front() {
            if steps + 1 >= most {
                break;
            }
            for &(to, link) in next.get(&at).into_iter().flatten() {
                if to == start {
                    closing = Some((at, link));
                    break 'search;
                }
                if let std::collections::btree_map::Entry::Vacant(slot) = came.entry(to) {
                    slot.insert((at, link));
                    queue.push_back((to, steps + 1));
                }
            }
        }
        if let Some((mut at, link)) = closing {
            let mut links = vec![link];
            while at != start {
                let (from, link) = came[&at];
                links.push(link);
                at = from;
            }
            links.reverse();
            best = Some(links);
        }
    }
    best
}

/// Each activity's start and finish as the project last showed them: its actual dates, else the last Schedule's or the file's.
fn last_dates(state: &ProjectState) -> BTreeMap<&str, (String, String)> {
    let results: BTreeMap<&str, &BTreeMap<String, String>> =
        state.display_calculation().map(|c| c.activities.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect()).unwrap_or_default();
    state
.document
.input
.activities
.iter()
.filter_map(|a| {
            let value = |key: &str| results.get(a.id.as_str()).and_then(|v| v.get(key)).filter(|v| v.len() >= 16).map(|v| v[..16].to_owned());
            let start = a.actual_start.as_deref().and_then(|d| d.get(..16)).map(str::to_owned).or_else(|| value("early_start_date"))?;
            let finish = a.actual_finish.as_deref().and_then(|d| d.get(..16)).map(str::to_owned).or_else(|| value("early_end_date"))?;
            Some((a.id.as_str(), (start, finish)))
        })
.collect()
}

/// By how many minutes the last dates break the relationship (its lag, in elapsed time, taken off): zero or less when they keep it.
fn broken_by(r: &Relationship, dates: &BTreeMap<&str, (String, String)>) -> Option<i64> {
    let at = |s: &str| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").ok();
    let (before, after) = (dates.get(r.predecessor.as_str())?, dates.get(r.successor.as_str())?);
    let kind = r.relationship_type.as_str();
    let from = at(if kind.starts_with('F') { &before.1 } else { &before.0 })?;
    let to = at(if kind.ends_with('S') { &after.0 } else { &after.1 })?;
    // A lag is working time. Counted as elapsed time it is too short, so a kept relationship is never called broken by it; a lead is
    // counted at its longest, a working week of 40 hours in the week's 168.
    let lag = i64::from(r.lag_hours.minutes());
    let lag = if lag < 0 { lag * 5 } else { lag };
    Some((from - to).num_minutes() + lag)
}

fn suggest(links: &[usize], all: &[Relationship], dates: &BTreeMap<&str, (String, String)>) -> (usize, String) {
    let worst = links.iter().enumerate().filter_map(|(i, &at)| Some((broken_by(&all[at], dates)?, i))).filter(|(by, _)| *by > 0).max_by_key(|(by, i)| (*by, usize::MAX - i));
    if let Some((_, i)) = worst {
        let r = &all[links[i]];
        let others = links.iter().enumerate().filter(|(k, _)| *k != i).all(|(_, &at)| broken_by(&all[at], dates).is_some_and(|by| by <= 0));
        let first = format!("The last dates put {} before {}, against this relationship", r.successor, r.predecessor);
        return (i, if others { format!("{first}. They keep the others, so this is the one that closed the loop.") } else { format!("{first}, more than any other in the loop.") });
    }
    let last = links.iter().enumerate().max_by_key(|(_, at)| **at).map_or(0, |(i, _)| i);
    (last, "The last dates do not show which relationship closed the loop, so this is the one added last.".into())
}

fn link(state: &ProjectState, r: &Relationship, dates: &BTreeMap<&str, (String, String)>) -> LoopLink {
    let name = |id: &str| state.document.activity_names.get(id).cloned().unwrap_or_default();
    LoopLink {
        predecessor: r.predecessor.clone(),
        predecessor_name: name(&r.predecessor),
        successor: r.successor.clone(),
        successor_name: name(&r.successor),
        relationship_type: r.relationship_type.clone(),
        lag_hours: r.lag_hours,
        fits_last_dates: broken_by(r, dates).map(|by| by <= 0),
    }
}
