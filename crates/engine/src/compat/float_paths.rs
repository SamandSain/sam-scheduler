//! Multiple float paths (FP-1, SCHEDULE-017/018, the project documentation): ranks the paths of a
//! general network by Free Float or Total Float and writes `float_path` and `float_path_order`.
//!
//! Rules (Cloud help, "Multiple Float Paths Overview", docs.database.com/cd/E80480_01/help/en/user/88251.htm,
//! checked against the 25.12 release on the 28 development cases with multiple float paths, coverage and public: all path
//! - Path 1, Free Float, and any path with a chosen ending activity: the chain traced back from the ending activity
//!   (the chosen one, its ancestors only, or automatic: the lowest float of the activities without successors).
//! - Path 1, Total Float, automatic ending: from the relationship with the most critical relationship total float
//!   into unfinished work (not a Level of Effort at equal float, then the later successor), its successor traced back
//!   through its predecessor and forward along the most critical relationship total float to an open end
//!.
//! - Later Free Float paths: at the activity on no path whose relationship free float into an activity on a path (or
//!   into completed work a trace reached) is the least, an activity without successors by its own free float
//!.
//! - Later Total Float paths: at the activity on no path with the least total float.
//! - The trace back follows driving links and links with negative relationship free float, the least first
//!   (pub-xer-parser-test path 3 through A1275 into M1040), at equal float a predecessor before a not-started As Late As
//!   Possible one tied through a finish link, to activities on
//!   no path yet; under Retained Logic it
//!   runs through completed activities where unfinished work lies behind them (a reference case path 1: A1000,
//!   A1010 complete, A1020, A1140). Later Total Float paths extend forward through driving links while the link's
//!   relationship total float is no more than the current activity's total float (a reference case: A1170 does not
//!   the earlier early start.
//! - Ties: Free Float by the activity's free float, the later early finish, the earlier early start, the Activity ID;
//!   Total Float by total float, free float, the later early finish, the later early start (the 25.12 release
//!   a reference case path 1: A1130 before A1090), the Activity ID; the earlier project before the Activity ID.
//! An XER file's ending activity does not survive the import (exchange project_import/float_paths.rs `as_compat_imports`).
use super::*;
use sam_domain::schedule::FLOAT_PATH_TOTAL_FLOAT;
use std::cmp::Reverse;

type Key = (i64, Reverse<Dt>);
/// Float path and order of each activity, None for an activity on no path.
pub(super) type Assigned = Vec<Option<(u32, u32)>>;


pub(super) fn plan(
    m: &Model<'_>, d: &Dates, fin: &float::Finishes,
    settings: &ScheduleSettings, endpoint_project: Option<usize>,
) -> Result<Option<Assigned>> {
    if !settings.multiple_float_paths {
        return Ok(None);
    }
    let settings = settings.float_paths.as_ref().ok_or("Multiple float paths need their settings chosen first")?;
    if let Some(problem) = settings.problem() {
        return Err(problem.into());
    }
    // Linked and group calculations (B07): the paths run over every opened project's activities and the links
    // between them; an activity with a successor in a closed project is not an ending activity.
    let n = m.n();
    let (es, ef) = (&d.es, &d.ef);
    let retained = m.options.retained;
    let eligible = |i: usize| {
        let a = &m.acts[i];
        !matches!(a.kind, Kind::LevelOfEffort | Kind::WbsSummary) && (a.status != Status::Completed || retained)
            && es[i].is_some() && ef[i].is_some()
    };
    let by_total = settings.method == FLOAT_PATH_TOTAL_FLOAT;
    let mut key: Vec<Option<Key>> = vec![None; n];
    let mut floats: Vec<(Option<i64>, Option<i64>)> = vec![(None, None); n];
    for i in (0..n).filter(|&i| eligible(i)) {
        let (total, free) = float::total_and_free(m, d, i, &fin.scheduled_finishes)?;
        floats[i] = (total, free);
        key[i] = if by_total { total } else { free }.zip(ef[i]).map(|(f, e)| (f, Reverse(e)));
    }
    // The activities the paths may use: an explicit ending activity limits them to its ancestors.
    let mut allowed = vec![false; n];
    let endpoint = match settings.endpoint.as_deref() {
        None => None,
        Some(id) => {
            let i = (0..n).find(|&i| m.acts[i].id == id
                && endpoint_project.is_none_or(|project| m.acts[i].project == project))
.ok_or_else(|| format!("Unknown float path ending activity {id:?}"))?;
            if !eligible(i) || m.acts[i].status == Status::Completed {
                return Err(format!("Float path ending activity {id:?} has no dates to rank (completed, Level of Effort or WBS Summary)"));
            }
            Some(i)
        }
    };
    match endpoint {
        None => (0..n).for_each(|i| allowed[i] = eligible(i)),
        Some(end) => {
            let mut stack = vec![end];
            allowed[end] = true;
            while let Some(i) = stack.pop() {
                for &e in &m.preds[i] {
                    let p = m.edges[e].pred;
                    if eligible(p) && !allowed[p] {
                        allowed[p] = true;
                        stack.push(p);
                    }
                }
            }
        }
    }
    let successors = |i: usize| m.succs[i].iter().map(move |&e| m.edges[e].succ).filter(|&s| allowed[s]);
    let terminal = |i: usize| successors(i).next().is_none() && !m.closed.has_successor.contains(&i);
    // The standard tie order between activities (Cloud help, "Multiple Float Paths Overview"): Free Float:
    // the activity's free float, the later early finish, the earlier early start, the Activity ID; Total Float: the
    // activity's total float, its free float, the later early finish, the Activity ID. The later early start before
    // A1090, at equal floats and early finish). The earlier project comes before the Activity ID in a group.
    // The Activity ID comes before the project at equal floats, early finish and start (the 25.12 release fuzz fz-s4113271, Free Float: A1210 of
    let tie = |i: usize| {
        let (total, free) = floats[i];
        let (total, free) = (total.unwrap_or(i64::MAX), free.unwrap_or(i64::MAX));
        let (first, second, es_up, es_down) =
            if by_total { (total, free, None, Reverse(es[i])) } else { (free, 0, es[i], Reverse(None)) };
        (first, second, Reverse(ef[i]), es_up, es_down, m.acts[i].id, m.acts[i].project)
    };
    let lowest = |candidates: Vec<usize>| -> Result<Option<usize>> {
        Ok(candidates.into_iter().filter_map(|i| key[i].map(|k| ((k.0, tie(i)), i))).min().map(|(_, i)| i))
    };
    let mut assigned: Assigned = vec![None; n];
    let limit = if settings.limit_paths { settings.max_paths } else { u32::MAX };
    let mut path = 0u32;
    // Relationship free float of edge e (predecessor to successor): the room the successor's early date, less the
    // remaining lag, leaves the predecessor on its calendar, as `float::total_and_free` counts free float; None for a
    // link the progress options leave without room.
    let relationship_free_float = |e: usize| -> Result<Option<i64>> {
        let edge = &m.edges[e];
        let (pi, si) = (edge.pred, edge.succ);
        let (a, sa) = (&m.acts[pi], &m.acts[si]);
        let actual_dates = m.options.actual_dates;
        if m.loe(si) || es[si].is_none() {
            return Ok(None);
        }
        if !retained && ((!actual_dates && sa.status == Status::InProgress && edge.link.to_start())
            || (a.status == Status::InProgress && edge.link.from_start()))
        {
            return Ok(None);
        }
        if m.options.override_started_links && (sa.status == Status::Completed
            || (sa.status == Status::InProgress && edge.link.to_start())
            || (a.status == Status::InProgress && edge.link.from_start()))
        {
            return Ok(None);
        }
        let (Some(pes), Some(pef)) = (es[pi], ef[pi]) else { return Ok(None) };
        let actual_target = actual_dates && sa.status == Status::InProgress && edge.link.to_start();
        let lag = if actual_target { edge.lag } else { m.remaining_lag(edge, true)? };
        let base = if actual_target { sa.actual_start } else if edge.link.to_start() { es[si] } else { ef[si] };
        let Some(base) = base else { return Ok(None) };
        let cal = &m.cals[a.cal];
        let bound = m.lag_cal(edge).add(base, -lag)?;
        Ok(Some(cal.pos(bound)? - cal.pos(if edge.link.from_start() { pes } else { pef })?))
    };
    // A link the progress options leave without effect on the successor's dates (see `relationship_free_float`).
    let link_ignored = |e: usize| -> bool {
        let edge = &m.edges[e];
        let (a, sa) = (&m.acts[edge.pred], &m.acts[edge.succ]);
        let actual_dates = m.options.actual_dates;
        (!retained && ((!actual_dates && sa.status == Status::InProgress && edge.link.to_start())
            || (a.status == Status::InProgress && edge.link.from_start())))
            || (m.options.override_started_links && (sa.status == Status::Completed
                || (sa.status == Status::InProgress && edge.link.to_start())
                || (a.status == Status::InProgress && edge.link.from_start())))
    };
    // Relationship total float of edge e: the room the successor's late date, less the remaining lag, leaves the
    // predecessor's early date on the predecessor's calendar; None where a date is missing.
    let relationship_total_float = |e: usize| -> Result<Option<i64>> {
        let edge = &m.edges[e];
        let (pi, si) = (edge.pred, edge.succ);
        let base = if edge.link.to_start() { d.ls[si] } else { d.lf[si] };
        let from = if edge.link.from_start() { es[pi] } else { ef[pi] };
        let (Some(base), Some(from)) = (base, from) else { return Ok(None) };
        let bound = m.lag_cal(edge).add(base, -m.remaining_lag(edge, true)?)?;
        let cal = &m.cals[m.acts[pi].cal];
        Ok(Some(cal.pos(bound)? - cal.pos(from)?))
    };
    // Free Float: an activity's least relationship free float into an activity already on a path, or into completed
    // work a path's trace reached and left off the path (`visited`): The 25.12 release a reference case path 10 is A1110,
    // 8 h of relationship free float into the completed A1120 that path 9's trace from A1130 reached.
    let into_paths = |i: usize, assigned: &Assigned, visited: &[bool]| -> Result<Option<Key>> {
        let mut least: Option<i64> = None;
        for &e in &m.succs[i] {
            let s = m.edges[e].succ;
            if allowed[s] && (assigned[s].is_some() || visited[s]) && let Some(f) = relationship_free_float(e)? {
                least = Some(least.map_or(f, |l: i64| l.min(f)));
            }
        }
        Ok(least.zip(ef[i]).map(|(f, e)| (f, Reverse(e))))
    };
    let mut visited = vec![false; n];
    while path < limit {
        // The predecessor of the relationship a Total Float path 1 starts from, traced back after its successor.
        let mut start_pred = None;
        let head = if path == 0 && by_total && endpoint.is_none() {
            // Total Float path 1 starts at the relationship with the most critical relationship total float (the database:
            // "the latest activity relationship that has the most critical Relationship Total Float"; at equal float an
            // activity that is not a Level of Effort; then the later successor and the standard tie order). A Level of Effort
            // successor takes no path, so the path is its predecessor's (the 25.12 release a reference case and -207: path
            let mut best = None;
            for (e, edge) in m.edges.iter().enumerate() {
                let (p, s) = (edge.pred, edge.succ);
                if !allowed[p] || m.acts[s].status == Status::Completed {
                    continue;
                }
                // A link into a Level of Effort counts only where it ties the LOE's dates: the LOE starts at its earliest start link
                // and ends at its latest finish link, so an SS link from a later activity has a relationship total float (here -247 h,
                // A1380 into A1610 beside A1020) that says nothing about criticality (the 25.12 release fuzz fz-s2297324: path 1 runs A1350 to
                // A1620 at -68 h, SAM took the LOE link as the most critical and made A1380 path 1's end; a reference case's LOE
                if m.loe(s) && !m.loe_link_ties(edge, d)? {
                    continue;
                }
                // A not-started As Late As Possible activity sits at its late dates, so a relationship into it says nothing
                // about criticality (the 25.12 release fuzz fz-s4113271: the ALAP finish milestone at -257 h is path 2, path 1 is the zero
                // float chain), and at equal relationship total float an ALAP predecessor ranks after the others (fz-s8807372
                // A2990 and fz-s2731398: path 1 is the long chain into the finish milestone, the ALAP task is path 2).
                let alap = |i: usize| m.acts[i].status == Status::NotStarted && m.acts[i].has(Cstr::AsLateAsPossible).is_some();
                if alap(s) {
                    continue;
                }
                // A link the progress options ignore (a start link into a started successor, or a start link out of a started
                // predecessor, under Progress Override or without Retained Logic; the same links `relationship_free_float` leaves
                if link_ignored(e) {
                    continue;
                }
                let Some(rtf) = relationship_total_float(e)? else { continue };
                let no_path = !allowed[s];
                let rank = (rtf, no_path, alap(p), Reverse(ef[s]), (!no_path).then(|| tie(s)), tie(p));
                if best.as_ref().is_none_or(|(b, _, _)| rank < *b) {
                    best = Some((rank, p, s));
                }
            }
            // An unfinished activity whose successors are all completed (Retained Logic off, so the links into completed work
            // are skipped above) ranks by its own total float and is path 1 alone (the 25.12 release fuzz fz-s8350084: the not-started
            // milestone A1000 at -3,888 h, whose successors are all completed, is path 1 beside A1820 at -455 h; with no successor at all the
            // same: corpus a reference case, an As Late As Possible task at -529.5 h with none, is the standard path 1 alone).
            // An activity whose own total float is more critical than every relationship total float out of it (its late date set by
            // its own constraint, not by a successor) starts path 1 alone too, by at least two days (corpus fit over the 104 float path
            // cases of the batch 2 edge dump: the lowest-float such activity is path 1's head in 15 of 18 single-project files,
            // a reference case at -264 h against -40 h out, a reference case, a reference case, a reference case, fz-s2555262 A1830, fz-s2181903
            // A1000, fz-s7562179 A1060, fz-s9832390 A1380, fz-s2491689 A3660; margins under 24 h were calendar noise: fz-s3625452,
            // fz-s6519153). With no forward extension, as the standard path 1 stops there.
            let mut unexplained = vec![false; n];
            for p in (0..n).filter(|&p| allowed[p] && m.acts[p].status != Status::Completed && key[p].is_some()) {
                let mut least: Option<i64> = None;
                for &e in &m.succs[p] {
                    // A link the progress options ignore sets no late date, so its float says nothing (a reference case and -207:
                    if link_ignored(e) {
                        continue;
                    }
                    if let Some(r) = relationship_total_float(e)? {
                        least = Some(least.map_or(r, |l: i64| l.min(r)));
                    }
                }
                // An activity with a hard late constraint (On, On or Before, Mandatory) has its late date set by that constraint: the margin
                // Before, -21.5 h against -1 h out: path 1 alone, SAM made A1050 -> A1140 at -20 h path 1).
                let hard = [Cstr::StartOn, Cstr::StartOnOrBefore, Cstr::FinishOn, Cstr::FinishOnOrBefore, Cstr::MandatoryStart, Cstr::MandatoryFinish]
.into_iter().any(|c| m.acts[p].has(c).is_some());
                unexplained[p] = least.zip(key[p]).is_some_and(|(r, k)| k.0 + if hard { 60 } else { 2880 } < r);
            }
            for p in (0..n).filter(|&p| allowed[p] && m.acts[p].status != Status::Completed
                && (unexplained[p] || m.succs[p].iter().all(|&e| m.acts[m.edges[e].succ].status == Status::Completed))) {
                if let (Some(k), Some(e)) = (key[p], ef[p]) {
                    let rank = (k.0, true, false, Reverse(Some(e)), None, tie(p));
                    if best.as_ref().is_none_or(|(b, _, _)| rank < *b) {
                        best = Some((rank, p, p));
                    }
                }
            }
            // A1280, which a Mandatory Start places before A1090's finish): The standard path 1 is A1020, A1090 and A1280 is path 4 on its own.
            // A start relationship that does not hold its successor leaves the successor off path 1.
            // predecessor: path 1 is A1170 alone, A1210 off the paths): the Longest Path driving verdict counts beside the plain bound check.
            // Paths8 (r12, the 25.12 release fuzz fz-s9095665: A1000 -> A1030 FF 16 into the In Progress A1030, a Finish On Or Before at -88 h against
            // A1000's -56 h): when the start relationship does not drive, path 1 is the more critical of the two activities alone (A1030),
            // the other one is a later path; a reference case's A1090 (-48 h) against A1280 (-16 h) keeps the predecessor.
            best.map(|(rank, p, s)| if rank.1 { p } else if m.succs[p].iter().any(|&e| m.edges[e].succ == s && m.drives(&m.edges[e], es, ef).unwrap_or(true) && m.longest_drives(&m.edges[e], d).unwrap_or(true)) { start_pred = Some(p); s }
                else if key[s].zip(key[p]).is_some_and(|(ks, kp)| ks.0 < kp.0) { s } else { p })
        } else if path == 0 {
            match endpoint {
                Some(end) => Some(end),
                None => lowest((0..n).filter(|&i| allowed[i] && terminal(i)).collect())?,
            }
        } else if by_total {
            // A later Total Float path starts at the least total float in the standard documented order, without the later
            // early start: held-out-shape report for a reference case: three branch tails tied on
            // total float, free float and early finish that differ in early start take the standard Activity ID order there, as
            // before calc7's path 1 rule. The later early start stays in path 1's choices.
            (0..n).filter(|&i| allowed[i] && assigned[i].is_none() && key[i].is_some())
.min_by_key(|&i| { let t = tie(i); (t.0, t.1, t.2, t.5, t.6) })
        } else {
            let mut best = None;
            // Completed work joins a path only through the trace, never starts one.
            for i in (0..n).filter(|&i| allowed[i] && assigned[i].is_none() && m.acts[i].status != Status::Completed) {
                let k = if terminal(i) { key[i] } else { into_paths(i, &assigned, &visited)? };
                if let Some(k) = k {
                    let rank = (k.0, tie(i));
                    if best.as_ref().is_none_or(|(b, _)| rank < *b) {
                        best = Some((rank, i));
                    }
                }
            }
            best.map(|(_, i)| i)
        };
        let Some(head) = head else { break };
        // Trace back along the relationships with the least relationship free float (the database: "traces a backwards path
        // along relationships using the relationship free float values"): a driving link, or one whose relationship
        // free float is negative, the most negative first (the 25.12 release pub-xer-parser-test path 3 runs from M1040 back
        // path yet.
        let mut chain: Vec<usize> = std::iter::once(head).chain(start_pred).collect();
        loop {
            let at = *chain.last().unwrap_or(&head);
            // A not-started As Late As Possible predecessor tied to this activity through a finish link (FF, SF) comes after
            // In Progress task started by an FS predecessor and finished with three such FF predecessors (later early finish)
            // predecessors ending together, the As Late As Possible one with the earlier early start). Calc8.
            let alap_finish_tie = |edge: &Edge| !edge.link.to_start() && m.acts[edge.pred].status == Status::NotStarted
                && m.acts[edge.pred].has(Cstr::AsLateAsPossible).is_some();
            let mut driving: BTreeMap<usize, (bool, i64, bool)> = BTreeMap::new();
            for &e in &m.preds[at] {
                let edge = &m.edges[e];
                let p = edge.pred;
                if allowed[p] && assigned[p].is_none() && !chain.contains(&p) {
                    // Total Float: a negative relationship free float alone does not take the predecessor along (batch 3 edge dump of
                    // 104 files: 67 of 67 non-completed links with negative relationship free float and no driving flag are on separate
                    // paths, e.g. a reference case FB0 -> SB0 SS 240 at -330 min, a reference case, a reference case, a reference case; Free Float keeps pub-xer-parser-test
                    let negative = if by_total { None } else { relationship_free_float(e)?.filter(|&f| f < 0) };
                    // Total Float: the predecessor joins the path only where this link is what sets its own total float (corpus: of 276
                    // links between consecutive activities of a path, every one between unfinished activities has the relationship
                    // total float equal to the predecessor's total float within 225 min; links off it, such as a Mandatory Start
                    // milestone at 0 h into a task at -4 h, a reference case -> A1590, or A1110 at -124 h into A1480, a reference case, start another
                    let sets_float = !by_total || m.acts[p].status == Status::Completed || m.acts[at].status == Status::Completed || match (floats[p].0, relationship_total_float(e)?) {
                        (Some(tf), Some(rtf)) => (rtf - tf).abs() < 240,
                        _ => true,
                    };
                    let drives = m.drives(edge, es, ef)?;
                    if sets_float && (negative.is_some() || drives) {
                        // a reference case, Free Float: A1380 takes its driving predecessor A1430, 0 h, not the As Late As Possible A1350 at
                        // -12 h, which is path 3 alone; the negative-only links the standard behaviour does follow, a reference case and
                        let f = (!drives, negative.unwrap_or(0), alap_finish_tie(edge));
                        driving.entry(p).and_modify(|v| *v = (*v).min(f)).or_insert(f);
                    }
                }
            }
            // Several: the least relationship free float, then the As Late As Possible finish ties last, then the standard tie order.
            // Free Float: an earlier-early-start-first tie fixed a reference case, a reference case and a reference case but moved 114 cells of pub-xer-parser-test
            // (Free Float, Progress Override, key activity set; every path after 5 shifted by one), so the order stays the standard tie order.
            match driving.into_iter().min_by_key(|&(p, f)| (f, tie(p))) {
                None => break,
                Some((p, _)) => chain.push(p),
            }
        }
        // Completed work stays on the path only where unfinished work lies behind it; the trace still reached it.
        while chain.len() > 1 && chain.last().is_some_and(|&i| m.acts[i].status == Status::Completed) {
            if let Some(i) = chain.pop() {
                visited[i] = true;
            }
        }
        // Total Float: forward from the head through driving links. Path 1 from its starting relationship runs through the
        // successors with the most critical relationship total float to an open end, through completed work where
        // unfinished work lies beyond it (the database: "conduct a forward pass through the successor activities... until it
        // path 2 ACT-133 to 1260, stopping at its SS successor at -660 h; a reference case does not take
        // Path 1 leaves an activity only through a link whose relationship total float is no more than the activity's own total
        // float, as a later path does: a link less critical than its predecessor is not what makes the predecessor critical (batch 3
        // edge dump, 70 driving links out of path 1: all 23 same-path forward steps have relationship total float equal to the
        // predecessor's total float, 33 links with a total float above it, e.g. a reference case at -124 h into A1480 at -87 h, start
        // Path 1 does not leave a negative-float activity through a link with no negative relationship total float (the 25.12 release fuzz
        // fz-s7125793: path 1 ends at A1170 at -465.75 h, A1200 at 0 h starts path 6; corpus a reference case keeps A1170 -> A1200 at -122 -> -119 h).
        let mut forward = vec![];
        let path_one = path == 0 && start_pred.is_some();
        let no_forward = path == 0 && endpoint.is_none() && start_pred.is_none();
        if by_total && !no_forward {
            let tie_forward = |i: usize| {
                let t = tie(i);
                (t.0, t.1, t.2, es[i], Reverse(None::<Dt>), t.5, t.6)
            };
            let mut at = head;
            loop {
                let mut next = vec![];
                for &e in &m.succs[at] {
                    let edge = &m.edges[e];
                    let s = edge.succ;
                    if !(allowed[s] && assigned[s].is_none() && !chain.contains(&s) && !forward.contains(&s)) {
                        continue;
                    }
                    let Some(rtf) = relationship_total_float(e)? else { continue };
                    // A link far more critical than the activity's own float does not carry the path on either (all 259 links between
                    // consecutive activities of the standard Total Float paths in the edge dumps have the relationship total float within
                    // 240 min of the predecessor's, none below it by more; the 25.12 release a reference case: A1190 at -43 h does not take A1200,
                    // Trace8p note: a tolerance of up to a day above the float for In Progress Resource Dependent activities (a reference case a reference case
                    // A1030 -> A1080 12 h, a reference case a reference case -> A1150 21 h continue) was measured and rolled back: it joined heads that release keeps
                    // alone in a reference case a reference case, a reference case a reference case and a reference case a reference case (58 new cells for 4 fixed).
                    let on_float = |k: &Key| rtf <= k.0 && rtf > k.0 - 240;
                    // Path 1 follows a Finish to Finish link between two In Progress activities past the predecessor's own float when
                    // the link's float is still negative: their finish floats come from remaining durations on the finish side, so the
                    // link total float read from the successor's late finish sits above the predecessor's total float (the 25.12 release real-world
                    // pairs and start-side links keep paths5's rule.
                    let in_progress_finish_link = path_one && rtf < 0 && !edge.link.to_start() && !edge.link.from_start()
                        && m.acts[at].status == Status::InProgress && m.acts[s].status == Status::InProgress;
                    let on_float = |k: &Key| (rtf <= k.0 && rtf > k.0 - 240) || in_progress_finish_link;
                    if (if path_one { key[at].as_ref().is_none_or(on_float) } else { key[at].as_ref().is_some_and(on_float) })
                        && m.drives(edge, es, ef)? {
                        next.push((rtf, s));
                    }
                }
                let pick = if path_one {
                    next.into_iter().min_by_key(|&(rtf, s)| (rtf, tie_forward(s)))
                } else {
                    next.into_iter().min_by_key(|&(_, s)| tie_forward(s))
                };
                match pick {
                    None => break,
                    Some((_, s)) => {
                        forward.push(s);
                        at = s;
                    }
                }
            }
            while path_one && forward.last().is_some_and(|&i| m.acts[i].status == Status::Completed) {
                forward.pop();
            }
            // Paths8: a later path
            // ends at its last unfinished activity too where the completed one follows an In Progress one (the only completed tail after an
            // open activity in the 558 exports is fz-s5810578's, after a Not Started milestone through an SF link, which stays).
            // Only a link into the completed activity's start: fz-s7322688 path 57 (A1190 In Progress -> A2110 completed, FF 0) keeps A2110 as order 2.
            while !path_one && forward.last().is_some_and(|&i| m.acts[i].status == Status::Completed)
                && forward.iter().rev().nth(1).or(chain.first()).is_some_and(|&i| m.acts[i].status == Status::InProgress
                    && forward.last().is_some_and(|&l| m.succs[i].iter().any(|&e| m.edges[e].succ == l && m.edges[e].link.to_start())))
            {
                forward.pop();
            }
        }
        path += 1;
        for (order, &i) in chain.iter().rev().chain(forward.iter()).enumerate() {
            assigned[i] = Some((path, order as u32 + 1));
        }
    }
    Ok(Some(assigned))
}

/// Write the saved path and order on each activity of each opened project (an activity on no path keeps them blank).
/// Outcomes come in the model's project order, so an activity is matched by project and ID (B07).
pub(super) fn annotate(m: &Model<'_>, assigned: &Assigned, outcomes: &mut [crate::ScheduleOutcome]) {
    for (project, outcome) in outcomes.iter_mut().enumerate() {
        annotate_member(m, assigned, project, outcome);
    }
}

pub(super) fn annotate_member(m: &Model<'_>, assigned: &Assigned, project: usize, outcome: &mut crate::ScheduleOutcome) {
    let by_key: BTreeMap<_, _> = m.windows[project].activities.clone()
.filter_map(|i| assigned[i].map(|v| (m.acts[i].id, v))).collect();
    for row in &mut outcome.activities {
        if let Some((path, order)) = by_key.get(row.key.activity.as_str()) {
            row.values.insert("float_path".into(), path.to_string());
            row.values.insert("float_path_order".into(), order.to_string());
        }
    }
}
