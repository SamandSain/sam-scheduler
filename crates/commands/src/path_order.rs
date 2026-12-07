//! The longest path listed in its logical order: the one rule every list of the path uses (Critical Activities, the
//! Submission Pack's narrative, the critical path test).
//!
//! The path's own activities follow the project's relationships between them, from the first activity to the last. A
//! date alone is not the logic: an activity already started carries its actual start, which would put it ahead of the
//! not-started work that drives it. Where no relationship orders two activities, the one that remains to start earlier
//! goes first (the early start of the last Schedule, not the actual start), then the earlier early finish, then the
//! Activity ID. A loop among the path's activities cannot be ordered by its relationships, so its members fall back to
//! that same date order.
use sam_domain::schedule::Relationship;
use std::collections::{BTreeMap, BTreeSet};

/// One activity of the path as the order reads it.
#[derive(Clone, Debug)]
pub struct PathItem {
    pub id: String,
    /// The early start of the last Schedule ("YYYY-MM-DD HH:MM"); empty when there is none.
    pub remaining_start: String,
    /// The early finish ("YYYY-MM-DD HH:MM"); empty when there is none.
    pub finish: String,
}

/// The positions of `items` in path order.
pub fn order_path(items: &[PathItem], relationships: &[Relationship]) -> Vec<usize> {
    let n = items.len();
    // The date order, which is also the tie-break: rank[i] is item i's place in it.
    let mut by_date: Vec<usize> = (0..n).collect();
    by_date.sort_by(|&a, &b| {
        let (x, y) = (&items[a], &items[b]);
        (x.remaining_start.as_str(), x.finish.as_str(), x.id.as_str()).cmp(&(y.remaining_start.as_str(), y.finish.as_str(), y.id.as_str()))
    });
    let mut rank = vec![0usize; n];
    for (r, &i) in by_date.iter().enumerate() {
        rank[i] = r;
    }
    let index: BTreeMap<&str, usize> = items.iter().enumerate().map(|(i, a)| (a.id.as_str(), i)).collect();
    let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();
    for r in relationships {
        if let (Some(&p), Some(&s)) = (index.get(r.predecessor.as_str()), index.get(r.successor.as_str()))
            && p != s
        {
            edges.insert((p, s));
        }
    }
    let mut successors: Vec<Vec<usize>> = vec![vec![]; n];
    let mut waiting = vec![0usize; n];
    for &(p, s) in &edges {
        successors[p].push(s);
        waiting[s] += 1;
    }
    let mut ready: BTreeSet<usize> = (0..n).filter(|&i| waiting[i] == 0).map(|i| rank[i]).collect();
    let mut placed = vec![false; n];
    let mut next_by_date = 0usize;
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let at = match ready.pop_first() {
            Some(r) => by_date[r],
            None => {
                // Only a loop is left: its earliest member by date goes next, which frees the rest.
                while placed[by_date[next_by_date]] {
                    next_by_date += 1;
                }
                by_date[next_by_date]
            }
        };
        if placed[at] {
            continue;
        }
        placed[at] = true;
        out.push(at);
        for &s in &successors[at] {
            if placed[s] {
                continue;
            }
            waiting[s] = waiting[s].saturating_sub(1);
            if waiting[s] == 0 {
                ready.insert(rank[s]);
            }
        }
    }
    out
}
