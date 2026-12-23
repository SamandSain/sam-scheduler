//! Level of Effort and WBS Summary activities: which activities a summary spans, the progress
//! gives a Level of Effort when it schedules, their own forward and backward loops, the summary
//! dates, and the activity updates they save.
use super::*;

/// The activities each WBS Summary spans, and each in-progress Level of Effort's input start.
pub(super) fn membership(
    projects: &[&ProjectSnapshot],
    inputs: &[(usize, &Activity)],
    windows: &[ProjectWindow],
    acts: &[Act<'_>],
) -> Result<(BTreeMap<usize, Vec<usize>>, BTreeMap<usize, Dt>)> {
    // Membership is independent of the progress transitions below. A summary spans the activities
    // (other than WBS Summaries) in its WBS element and every element below it, in activity order.
    // The WBS is acyclic here (setup::validate_wbs), so the elements below are found by walking down
    // from the summary's element once, instead of walking up from every activity of the project for
    // each summary.
    let children: Vec<BTreeMap<&str, Vec<&str>>> = projects.iter().map(|p| {
        let mut children = BTreeMap::<&str, Vec<&str>>::new();
        for w in &p.wbs {
            if let Some(parent) = w.parent.as_deref() {
                children.entry(parent).or_default().push(w.id.as_str());
            }
        }
        children
    }).collect();
    let by_wbs: Vec<BTreeMap<&str, Vec<usize>>> = windows.iter().map(|window| {
        let mut by_wbs = BTreeMap::<&str, Vec<usize>>::new();
        for j in window.activities.clone().filter(|j| acts[*j].kind != Kind::WbsSummary) {
            by_wbs.entry(inputs[j].1.wbs.as_str()).or_default().push(j);
        }
        by_wbs
    }).collect();
    let mut spans = BTreeMap::<(usize, &str), Vec<usize>>::new();
    let mut summary_members = BTreeMap::new();
    // A WBS Summary's own constraints are dropped in setup.
    for (i, &(project, a)) in inputs.iter().enumerate().filter(|(i, _)| acts[*i].kind == Kind::WbsSummary) {
        let members = spans.entry((project, a.wbs.as_str())).or_insert_with(|| {
            let mut members = Vec::new();
            let mut stack = vec![a.wbs.as_str()];
            let mut seen = BTreeSet::new();
            while let Some(node) = stack.pop() {
                if !seen.insert(node) {
                    continue;
                }
                members.extend(by_wbs[project].get(node).into_iter().flatten().copied());
                stack.extend(children[project].get(node).into_iter().flatten().copied());
            }
            members.sort_unstable();
            members
        });
        summary_members.insert(i, members.clone());
    }
    let original_loe_starts: BTreeMap<_, _> = acts.iter().enumerate()
.filter(|(_, a)| a.kind == Kind::LevelOfEffort && a.status == Status::InProgress)
.filter_map(|(i, a)| a.actual_start.map(|start| (i, start)))
.collect();
    Ok((summary_members, original_loe_starts))
}

pub(super) fn possible_summaries(
    acts: &[Act<'_>],
    summary_members: &BTreeMap<usize, Vec<usize>>,
    original_loe_starts: &BTreeMap<usize, Dt>,
) -> BTreeSet<usize> {
    summary_members.iter().filter_map(|(&i, members)| {
        members.iter().all(|&j| acts[j].kind != Kind::LevelOfEffort || original_loe_starts.contains_key(&j))
.then_some(i)
    }).collect()
}

/// Original duration can extend past a member's latest scheduled start.
/// Bound that extra span on each eligible member's own calendar.
pub(super) fn planned_days(
    acts: &[Act<'_>],
    eligible: &BTreeSet<usize>,
    summary_members: &BTreeMap<usize, Vec<usize>>,
    weekly_work: &[i64],
) -> i64 {
    eligible.iter().flat_map(|i| &summary_members[i]).filter_map(|&j| {
        let member = &acts[j];
        let minutes_per_week = weekly_work[member.cal];
        (minutes_per_week > 0).then(|| ((member.original + minutes_per_week - 1) / minutes_per_week) * 14)
    }).max().unwrap_or(0)
}

/// The progress the standard behaviour gives each Level of Effort from its links when it schedules.
#[allow(clippy::too_many_arguments)]
pub(super) fn progress_transitions(
    acts: &mut [Act<'_>],
    windows: &[ProjectWindow],
    preds: &[Vec<usize>],
    succs: &[Vec<usize>],
    edges: &[Edge],
    cals: &[CompatCalendar],
    day24: &CompatCalendar,
    ff_finish_mode: bool,
) -> Result<()> {
    let n = acts.len();
    let lag_cal = |e: &Edge| e.lag_calendar.map_or(day24, |i| &cals[i]);
    // The standard behaviour sets a Level of Effort's progress from its links when it schedules:
    // started at the earliest time a predecessor's actual dates meet a start
    // link (SS from its actual start, FS from its actual finish, plus the lag),
    // or, subject to successor progress, at the data date when it has no predecessors; once started, finished
    // at the data date when it has no successors. Seen: P15 A1230 (SS, not
    // started before), A1240 (SS, its own actual start replaced) and A1250
    // (FS); Q15 A1160 (FS, 16 h lag); P19 A1190; q1 L; no predecessors: P06
    // A1120; no successors: P10 LOE1 and P06 A1120. Left not started while no
    // predecessor has started: P19 A1170 and A1180, N20 A1220. Completed
    // activities keep their recorded actual dates on a subsequent schedule.
    let mut loe_progress = vec![];
    let mut loe_reset = vec![];
    for i in 0..n {
        let a = &acts[i];
        if a.kind != Kind::LevelOfEffort || a.status == Status::Completed {
            continue;
        }
        let dd = windows[a.project].data_date;
        // An LOE whose every successor link is Finish to Start with no lag into a started activity is completed at Schedule
        // (the 25.12 release). Its actual start is the start its predecessors' actual dates give it (`predecessor_start`), as for
        // any started LOE, and only without one the recorded start; its actual finish is the earliest successor's actual
        // start, never before that start (a zero-length LOE at its start). Corpus and fuzz exports, every such In Progress
        // LOE: fz-s5151161 000013 (recorded 8 Mar 06:00; FS +8 h from A1020 finished 8 Mar 22:30, successor A1090 started
        // 2 Mar: release 9 Mar 14:00 to 9 Mar 14:00, where SAM kept 8 Mar 06:00 and finished it on 2 Mar, which the XER export
        // refused, 252 values missing), a reference case (recorded 07:00, SS from A1040 started 00:00: release 00:00), fz-s5703016
        // ACT-0281 (FS from a task finished 11 Oct 17:00: release 11 Oct 17:00 to 18 Oct 06:00), fz-s1748349 A1230,
        // fz-s7562179 A1950 / A1960 (earliest of the links), fz-s2494391 and fz-s5255498 (SS -4 h, finish clamped to the
        // start), a reference case, a reference case, fz-s8590375, fz-s5728419 A2970, fz-s7793574, fz-s4269390, fz-s5821946,
        // fz-s1191833 ACT-0296, fz-s8747395 (start = recorded), fz-s5511811 A1810 (SF predecessor only: recorded start).
        // A Not Started one that its predecessors start on or before the data date is completed the same way: a reference case
        // (SS from a task started 16 Dec 07:00, successor started 8 Jan: release 16 Dec 07:00 to 8 Jan 07:00), a reference case
        // (SS +4 h, clamped), a reference case (SS +16 h), fz-s4231416 A3140 (earliest of FS +8 h and SS). The Not Started
        // shape whose links are all FS with no lag from completed activities is lifted before the model is built
        // (compat mod `loe_completed_by_started_successors`, latest of their finishes) and arrives here completed. Before
        // the In Progress shape was lifted there too, keeping the recorded start.
        let fs_started_successors = !succs[i].is_empty() && succs[i].iter().all(|&e| {
            let edge = &edges[e];
            let s = &acts[edge.succ];
            edge.link == Link::Fs && edge.lag == 0 && s.status != Status::NotStarted && s.actual_start.is_some()
        });
        if fs_started_successors && a.status != Status::Completed {
            // A start after the data date is no actual start (as for a Not Started LOE below): the recorded one stands.
            let raw_derived = if preds[i].is_empty() { None } else { predecessor_start(acts, i, preds, edges, cals, day24)? };
            let derived = raw_derived.filter(|t| *t <= dd);
            // fz-s7016018 A1060, SS from a Not Started milestone, FS successor completed: Active, remaining 0, early dates at the
            // milestone's); the two completed ones with a Not Started link beside it have a started SS one.
            let unstarted_links = raw_derived.is_none() && preds[i].iter().any(|&e| edges[e].link.to_start());
            let begun = match a.status {
                Status::InProgress if unstarted_links => None,
                Status::InProgress => derived.or(a.actual_start),
                _ => derived,
            };
            if let Some(begun) = begun {
                let first = succs[i].iter().filter_map(|&e| acts[edges[e].succ].actual_start).min().unwrap_or(begun);
                loe_progress.push((i, Status::Completed, begun, Some(first.max(begun))));
                continue;
            }
        }
        // receipts): in progress, it keeps its recorded actual start (7 of 7: a reference case base,
        // drop-ff and drop-sf and their re-exports, a reference case-rx A1120); not started, it starts
        // at an SS successor's actual start or an SF successor's actual finish, less the lag
        //, and it stays
        // unstarted while every started successor is an FF one (a reference case, a reference case
        // and its re-export, a reference case). The successor-free shape below (P06 A1120, P10
        // LOE1) and other mixes keep the data-date rule.
        if preds[i].is_empty() && !succs[i].is_empty() {
            if a.status == Status::InProgress && a.actual_start.is_some() {
                continue;
            }
            if a.status == Status::NotStarted {
                let mut from_successors: Option<Dt> = None;
                for &e in &succs[i] {
                    let edge = &edges[e];
                    let s = &acts[edge.succ];
                    let base = match edge.link {
                        Link::Ss if s.status != Status::NotStarted => s.actual_start,
                        Link::Sf if s.status == Status::Completed => s.actual_finish,
                        _ => None,
                    };
                    if let Some(b) = base {
                        let t = lag_cal(edge).add(b, -edge.lag).map_err(|e| format!("{}: {e}", a.id))?;
                        from_successors = Some(from_successors.map_or(t, |old: Dt| old.min(t)));
                    }
                }
                if let Some(start) = from_successors {
                    loe_progress.push((i, Status::InProgress, start, None));
                    continue;
                }
                let mut started = succs[i].iter().filter(|e| acts[edges[**e].succ].status == Status::InProgress).peekable();
                if started.peek().is_some() && started.all(|e| edges[*e].link == Link::Ff) {
                    continue;
                }
            }
        }
        // An unstarted root LOE remains unstarted while its successors are
        // unstarted or complete and at least one has not started.
        if a.status == Status::NotStarted && preds[i].is_empty()
            && succs[i].iter().any(|e| acts[edges[*e].succ].status == Status::NotStarted)
            && !succs[i].iter().any(|e| acts[edges[*e].succ].status == Status::InProgress)
        {
            continue;
        }
        let start = if preds[i].is_empty() { Some(dd) } else { predecessor_start(acts, i, preds, edges, cals, day24)? };
        let pred_derived = if preds[i].is_empty() { None } else { start };
        // An LOE loses its recorded start when its start links have no
        // predecessor actual and none of its successors have started (a reference case
        // A1370: an FS link from an unfinished task, no successor). One with
        // successors whose start links are all SS keeps its recorded start and
        // stays in progress: The 25.12 release kept A1180's on 31 of 31 coverage
        // reads as Not Started, an FF link to a Not Started finish milestone;
        // a reference case 2027-03-01 08:00). An SS-only LOE without
        // successors still loses it (unverified).
        let ss_only = preds[i].iter().filter(|e| edges[**e].link.to_start()).all(|e| edges[*e].link == Link::Ss);
        // In Progress LOE whose only predecessor (FS) is unfinished and whose only successor (FF) is complete: Not Started, at
        // the predecessor's finish with no duration, late finish at the successor's actual finish.
        if a.status == Status::InProgress && start.is_none()
            && preds[i].iter().any(|e| edges[*e].link.to_start())
            // Run10 tlw3 (batch 5): an In Progress FF successor does not keep it open when every start link is Finish to Start from an
            // activity that has not finished (the 25.12 release fuzz, true inputs: fz-s3748767 A1060 and fz-s3870559 A1060, FS from a started
            // task, FF into an In Progress one: Not Started, remaining 0, at the predecessor's finish; the other In Progress LOEs without
            // a derivable start have SS links, or FS ones from completed activities that give one).
            && (succs[i].iter().all(|e| acts[edges[*e].succ].status != Status::InProgress)
                || preds[i].iter().filter(|e| edges[**e].link.to_start()).all(|e| edges[*e].link == Link::Fs))
            && (succs[i].is_empty() || !ss_only)
            // A completed Start to Finish successor finished only because the LOE had started (the finish waits on the
            // LOE's start): the LOE keeps its start and the successor bounds its late start (the 22.12 release receipt a reference case
            // A1140, compat_loe_completed_sf_successor_contract: late start 2026-06-24 21:45, with or without the other
            // start links). The reset above is the hds-loe-openpred shape, whose completed successor is an FF one.
            && !succs[i].iter().any(|e| edges[*e].link == Link::Sf && acts[edges[*e].succ].status == Status::Completed)
        {
            loe_reset.push(i);
            continue;
        }
        // A Not Started LOE whose links would start it after the Data Date stays Not Started: an actual start cannot lie in the
        // future (the 25.12 release a reference case a reference case: FS +4 h from A1050 finished at the Data Date 2026-04-23 00:00, the standard behaviour left it
        // Not Started; a reference case a reference case: FS +8 h from a milestone finished 2026-10-26 06:00, 14:00 after the Data Date 08:00,
        // Not Started with early start 14:00). calcA's no-working-time rule above covers only the first of the two.
        if a.status == Status::NotStarted && start.is_some_and(|t| t > dd) {
            continue;
        }
        // An In Progress LOE's actual start is derived from the activities linked to it, not what was typed on it: The 25.12 release
        // accepted a typed Actual Start on a Level of Effort and Tools > Schedule overrode it back to the linked
        // activities' span. Where no predecessor gives a start, the earliest
        // actual start of its started SS successors stands in, the same derivation a not-started LOE gets;
        // the entered date is the last resort (what itself wrote on the receipts where nothing links a start, e.g.
        // a reference case). Which other links give the standard start is not captured.
        let linked_start = if a.status == Status::InProgress {
            succs[i].iter().map(|&e| (&edges[e], &acts[edges[e].succ]))
.filter(|(edge, x)| edge.link == Link::Ss && x.status != Status::NotStarted)
.filter_map(|(_, x)| x.actual_start).min()
        } else {
            None
        };
        // A Level of Effort whose only predecessors are Start to Finish links from started activities and whose FF successors are all
        // finished (the others start-origin links into Not Started ones) is completed at Schedule though no link gives it a start: The standard behaviour
        // 25.12 fuzz, true inputs: In Progress, its recorded start to the
        // latest finish of the successors (fz-s8664598 A1190: 31 Jul 08:00 to 1 Aug 10:00; with its SF predecessor completed the
        // `receipt_shape` below already did so, fz-s5511811 A1820); Not Started, the data date as both (fz-s4704897 X 200,
        // fz-s5511811 A1790). With an SF predecessor not started, or an FF successor not finished, it stays as it is (11 of 11).
        // task, its only successor an SF link into a Completed one, actual finish Thu 20 Jan 00:00): completes it with both actual
        // dates at that successor's actual finish (less the lag), the recorded start dropped; SAM left it Active with a remaining
        // restart. Corpus (evidence run10-trace5 t5scan9.py, every LOE not Complete whose successors are all SF links into Completed
        // activities, cx25 + fuzzin + lev-all): 9 rows, 8 with SS predecessors that stay Active (not this shape), this one the only SF-only
        // one and Completed in the standard behaviour: 1 fix, 0 breaks.
        if a.status == Status::InProgress && start.is_none() && linked_start.is_none() && !preds[i].is_empty() && !succs[i].is_empty()
            && preds[i].iter().all(|&e| edges[e].link == Link::Sf && acts[edges[e].pred].status != Status::NotStarted)
            && succs[i].iter().all(|&e| edges[e].link == Link::Sf && acts[edges[e].succ].status == Status::Completed && acts[edges[e].succ].actual_finish.is_some())
        {
            let mut done: Option<Dt> = None;
            for &e in &succs[i] {
                let edge = &edges[e];
                if let Some(b) = acts[edge.succ].actual_finish {
                    let t = lag_cal(edge).add(b, -edge.lag).map_err(|e| format!("{}: {e}", a.id))?;
                    done = Some(done.map_or(t, |old| old.max(t)));
                }
            }
            if let Some(t) = done.filter(|t| *t <= dd) {
                loe_progress.push((i, Status::Completed, t, Some(t)));
                continue;
            }
        }
        if start.is_none() && linked_start.is_none() && !preds[i].is_empty()
            && preds[i].iter().all(|&e| edges[e].link == Link::Sf && acts[edges[e].pred].status != Status::NotStarted)
            && matches!(a.status, Status::InProgress | Status::NotStarted)
            && succs[i].iter().any(|&e| edges[e].link == Link::Ff)
            && succs[i].iter().all(|&e| {
                let edge = &edges[e];
                if edge.link == Link::Ff { acts[edge.succ].status == Status::Completed }
                else { edge.link.from_start() && acts[edge.succ].status == Status::NotStarted }
            })
        {
            let begun = if a.status == Status::InProgress { a.actual_start } else { Some(dd) };
            if let Some(begun) = begun {
                let mut finish = begun;
                if a.status == Status::InProgress {
                    for &e in succs[i].iter().filter(|&&e| edges[e].link == Link::Ff) {
                        let edge = &edges[e];
                        if let Some(b) = acts[edge.succ].actual_finish {
                            finish = finish.max(lag_cal(edge).add(b, -edge.lag).map_err(|e| format!("{}: {e}", a.id))?);
                        }
                    }
                }
                if finish <= dd {
                    loe_progress.push((i, Status::Completed, begun, Some(finish)));
                    continue;
                }
            }
        }
        let Some(start) = start.or(linked_start).or(a.actual_start.filter(|_| a.status != Status::NotStarted)) else {
            continue;
        };
        // A started, successor-free LOE completes at the data date only when
        // that instant is inside its own working time. At the end of a shift
        // it remains active until a working instant (q5-pfs, q5-gss).
        let unfinished_fs = a.status == Status::InProgress && a.actual_start.is_some()
            && preds[i].iter().any(|e| edges[*e].link == Link::Fs);
        let unfinished_finish_pred = preds[i].iter().any(|e| {
            let edge = &edges[*e];
            !edge.link.to_start() && acts[edge.pred].status != Status::Completed
        });
        let finish_open_loe = if succs[i].is_empty() && a.status == Status::InProgress && a.actual_start.is_some() {
            !unfinished_finish_pred && cals[a.cal].next_start(dd).map_err(|e| format!("{}: {e}", a.id))? == dd
        } else if succs[i].is_empty() && a.status == Status::NotStarted {
            // opdiff2: a Not Started successor-free LOE that its start links
            // start (SS from a started task) stays In Progress while a finish-targeting predecessor (FF from A1080) is
            // unfinished, remaining to that finish; SAM completed it at the data date. Same check as the In Progress case.
            !unfinished_finish_pred
        } else {
            !unfinished_fs
        };
        let completed_root_successors = a.status == Status::NotStarted && preds[i].is_empty() && !succs[i].is_empty()
            && succs[i].iter().all(|e| acts[edges[*e].succ].status == Status::Completed);
        // only receipt). The 22.12 release and 25.12, a reference case under Retained Logic: In Progress with its own
        // actual start, its one predecessor (SS) completed, its FF successor A1180 finished 2026-10-06 16:30,
        // its SF successor A1150 not started; finished it at 10-06 16:30. It is the only development LOE
        // finished and a not-started one (a reference case-rx A1210,
        // a reference case). Every other shape stays open (no receipt): Progress Override, Actual Dates and both
        // progress flags; an FS successor (no development LOE has a finished FS successor); a predecessor not
        // completed; a start-origin successor already started; a finish on or after the data date. Before the
        // narrowing, one held-out activity was finished by SAM where the standard behaviour leaves it open.
        let all_finished = |links: &[usize]| links.iter().all(|&e| acts[edges[e].succ].status == Status::Completed);
        let ff_links: Vec<usize> = succs[i].iter().copied().filter(|&e| edges[e].link == Link::Ff).collect();
        // since 2027-03-01 08:00 after its completed FS predecessor (finished Fri 5 Mar 17:00) with its only FF successor finished
        // Thu 4 Mar 17:00: completed it, actual start and finish Fri 5 Mar 17:00 (data date Mon 8 Mar 08:00).
        let receipt_shape = ff_finish_mode
            && a.status == Status::InProgress && a.actual_start.is_some()
            && !preds[i].is_empty() && preds[i].iter().all(|&e| acts[edges[e].pred].status == Status::Completed)
            && !ff_links.is_empty() && all_finished(&ff_links)
            && succs[i].iter().all(|&e| {
                let edge = &edges[e];
                edge.link == Link::Ff || (edge.link.from_start() && acts[edge.succ].status == Status::NotStarted)
            });
        // The same finish under Progress Override and the other modes: The 25.12 release completed every started
        // LOE (and a Not Started one) whose start links give it a start on or before the data date and whose finish links are
        // all FF into finished activities, the others being start-origin links into Not Started ones: leveling-corpus
        // fz-s5151161 A1130 (SS -4 h from a completed task, FF successor finished: 1 Mar 18:30 to the successor's finish),
        // fz-s3133896, fz-s5728419 A2930, fz-s5976273 A1170 (Progress Override), fz-s5703016 and fz-s7793574 A1290 (Not
        // Started). Kept open: fz-s2555262 A3430 (its SS link comes from a Not Started task, so no start is derived).
        let derived_shape = !receipt_shape
            && matches!(a.status, Status::InProgress | Status::NotStarted)
            && pred_derived.is_some_and(|t| t <= dd)
            && !ff_links.is_empty() && all_finished(&ff_links)
            && succs[i].iter().all(|&e| {
                let edge = &edges[e];
                edge.link == Link::Ff || (edge.link.from_start() && acts[edge.succ].status == Status::NotStarted)
            });
        if receipt_shape || derived_shape {
            let mut finish = start;
            for &e in &ff_links {
                let edge = &edges[e];
                if let Some(b) = acts[edge.succ].actual_finish {
                    finish = finish.max(lag_cal(edge).add(b, -edge.lag).map_err(|e| format!("{}: {e}", a.id))?);
                }
            }
            if finish < dd {
                loe_progress.push((i, Status::Completed, start, Some(finish)));
                continue;
            }
        }
        if (succs[i].is_empty() && finish_open_loe) || completed_root_successors {
            if dd < start {
                return Err(format!("{}: Level of Effort actual finish would precede actual start", a.id));
            }
            // A successor-free LOE with completed finish-targeting predecessors (FF, SF) is finished by the latest of their
            // with an FF predecessor finished 2027-03-12 17:00 against data date 03-15 10:00; gentrial1-02 A1140 SF
            // predecessor finished 09-24 16:30 against data date 09-26; without such a predecessor, the data date: the
            let mut finish_at = dd;
            if !succs[i].is_empty() {
                // completed_root_successors keeps the data date
            } else {
                let mut latest: Option<Dt> = None;
                for &e in preds[i].iter().filter(|e| !edges[**e].link.to_start()) {
                    let edge = &edges[e];
                    if let Some(f) = acts[edge.pred].actual_finish.filter(|_| acts[edge.pred].status == Status::Completed) {
                        let t = lag_cal(edge).add(f, edge.lag).map_err(|e| format!("{}: {e}", a.id))?;
                        latest = Some(latest.map_or(t, |old: Dt| old.max(t)));
                    }
                }
                if let Some(t) = latest {
                    finish_at = t.min(dd).max(start);
                }
            }
            loe_progress.push((i, Status::Completed, start, Some(finish_at)));
        } else {
            loe_progress.push((i, Status::InProgress, start, None));
        }
    }
    for i in loe_reset {
        acts[i].status = Status::NotStarted;
        acts[i].actual_start = None;
        acts[i].actual_finish = None;
    }
    for (i, status, start, finish) in loe_progress {
        let a = &mut acts[i];
        a.status = status;
        a.actual_start = Some(start);
        a.actual_finish = finish;
        if status == Status::Completed {
            a.remaining = 0;
        }
    }
    Ok(())
}

/// inputs, every Not Started LOE whose only links are SS with a negative lag from Not Started activities, negss.py): the LOE starts at
/// the predecessor's early start plus the lag when that is before the Data Date (fz-s1408263 000007: predecessor early start = data
/// date 09-20 08:00, SS -4 h, In Progress from 04:00; fz-s1547402 A1160), and stays Not Started when it is not (fz-s3133896,
/// fz-s2804824, fz-s6888099 x2, fz-s5208742: predecessors start days after the Data Date; SS with no lag from a Not Started activity never
/// starts one). Returns (activity index, actual start) for `setup::build_with`.
pub(super) fn post_forward_starts(m: &Model<'_>, d: &Dates) -> Result<Vec<(usize, Dt)>> {
    let mut out = vec![];
    for i in 0..m.n() {
        let a = &m.acts[i];
        if a.kind != Kind::LevelOfEffort || a.status != Status::NotStarted || m.preds[i].is_empty() {
            continue;
        }
        let dd = m.windows[a.project].data_date;
        let mut start: Option<Dt> = None;
        let mut all = true;
        for &e in &m.preds[i] {
            let edge = &m.edges[e];
            let p = &m.acts[edge.pred];
            let t = match (edge.link, d.es[edge.pred]) {
                (Link::Ss, Some(es)) if edge.lag < 0 && p.status == Status::NotStarted => m.lag_cal(edge).add(es, edge.lag).map_err(|e| format!("{}: {e}", a.id))?,
                _ => {
                    all = false;
                    break;
                }
            };
            if t >= dd {
                all = false;
                break;
            }
            start = Some(start.map_or(t, |s: Dt| s.min(t)));
        }
        if let (true, Some(start)) = (all, start) {
            out.push((i, start));
        }
    }
    Ok(out)
}

/// The start a Level of Effort's predecessors' actual dates give it: the earliest of an SS link from a started
/// predecessor's actual start and an FS link from a completed predecessor's actual finish, each plus its lag on the
/// link's lag calendar; `None` when no link gives one. Shared by every LOE progress rule in `progress_transitions`.
fn predecessor_start(
    acts: &[Act<'_>],
    i: usize,
    preds: &[Vec<usize>],
    edges: &[Edge],
    cals: &[CompatCalendar],
    day24: &CompatCalendar,
) -> Result<Option<Dt>> {
    let a = &acts[i];
    let mut start: Option<Dt> = None;
    for &e in &preds[i] {
        let edge = &edges[e];
        let p = &acts[edge.pred];
        let base = match edge.link {
            Link::Ss if p.status != Status::NotStarted => p.actual_start,
            Link::Fs if p.status == Status::Completed => p.actual_finish,
            _ => None,
        };
        if let Some(b) = base {
            let lag_cal = edge.lag_calendar.map_or(day24, |c| &cals[c]);
            let t = lag_cal.add(b, edge.lag).map_err(|e| format!("{}: {e}", a.id))?;
            // (The rule that a Not Started LOE is not started by a lagged FS link whose start is no working time of its own calendar
            // data-date rule in `progress_transitions`; the 25.12 release a reference case a reference case, FS 16 h from A1040 finished before the Data Date:
            // started Sat, a time its Monday-Friday calendar does not work.)
            start = Some(start.map_or(t, |s: Dt| s.min(t)));
        }
    }
    Ok(start)
}

/// After the transitions: which summaries still need their planned envelope, and which have started.
pub(super) fn finish_transitions(
    acts: &[Act<'_>],
    summary_members: &BTreeMap<usize, Vec<usize>>,
    original_loe_starts: &BTreeMap<usize, Dt>,
    possible_summaries: BTreeSet<usize>,
) -> Result<(BTreeSet<usize>, Vec<bool>)> {
    let n = acts.len();
    // A summary only needs its planned envelope if each LOE member is
    // still active at its original start after this schedule's changes.
    let planned_summaries: BTreeSet<usize> = possible_summaries.into_iter().filter(|i| {
        summary_members[i].iter().all(|&j| {
            let member = &acts[j];
            member.kind != Kind::LevelOfEffort || (member.status == Status::InProgress
                && original_loe_starts.get(&j).is_some_and(|start| Some(*start) == member.actual_start))
        })
    }).collect();
    // Remaining dates and float depend on progress after the transitions.
    let mut summary_started = vec![false; n];
    for (&i, members) in summary_members {
        summary_started[i] = members.iter().any(|j| acts[*j].status != Status::NotStarted);
        let has_unfinished = members.iter().any(|j| acts[*j].status != Status::Completed);
        // Over completed activities only, marks the summary complete
        // with no dates or floats (q12).
        if acts[i].status == Status::Completed && !(acts[i].forced_complete && !members.is_empty()) && (has_unfinished || members.is_empty()) {
            return Err(format!(
                "{}: WBS Summary that is complete over unfinished or no activities; no reference schedule of one like it has been checked",
                acts[i].id
));
        }
    }
    Ok((planned_summaries, summary_started))
}

/// The successor event that can anchor one end of a Level of Effort span,
/// mapped through the relationship lag back onto the LOE's side.
/// Thu, successor's early finish and crews' last finish 18:00, its remaining duration counted on its own calendar from its
/// early start 16:00): the anchor above is the latest of the three, 18:00, so the LOE did not tie its successor; flags the LOE
/// Y. The same successor finish by duration alone, the tie test's second anchor. Corpus scan (evidence run10-trace4 sc4.py, every FF
/// link from a not-started or active LOE into a not-started Resource Dependent activity, 81 links, reference): where the LOE ends at
/// the duration anchor and not at the early finish (10 links) the LOE is flagged exactly when the successor is: a reference case, a reference case
/// A1370, a reference case, a reference case, a reference case Y with a flagged successor, the five others
/// N with an unflagged one.
pub(super) fn successor_duration_anchor(m: &Model<'_>, d: &Dates, edge: &Edge) -> Result<Option<Dt>> {
    let successor = &m.acts[edge.succ];
    if m.loe(edge.succ) || edge.link.to_start() || successor.kind != Kind::ResourceDependent || successor.status != Status::NotStarted {
        return Ok(None);
    }
    let Some(es) = d.es[edge.succ] else { return Ok(None) };
    let sc = &m.cals[successor.cal];
    let finish = sc.finish(sc.pos(es)? + d.rem[edge.succ])?;
    Ok(Some(m.lag_cal(edge).add(finish, -edge.lag)?))
}

pub(super) fn successor_anchor(m: &Model<'_>, d: &Dates, edge: &Edge) -> Result<Option<Dt>> {
    let successor = &m.acts[edge.succ];
    if m.loe(edge.succ) || (edge.link.from_start() && edge.link != Link::Ss) {
        return Ok(None);
    }
    let base = if edge.link == Link::Fs && successor.status == Status::InProgress {
        d.es[edge.succ].and(successor.actual_start)
    } else if edge.link.to_start() {
        d.es[edge.succ]
    } else if successor.kind == Kind::ResourceDependent && successor.status == Status::NotStarted
        && let (Some(es), Some(ef)) = (d.es[edge.succ], d.ef[edge.succ])
    {
        // successor's finish, for the Level of Effort, is its remaining duration counted on its own activity calendar from
        // its early start, not its crews' last finish. a reference case a reference case, FF into A1150 (a 24-hour crew Wed 7 Oct 00:00 to
        // 04:00, 4 h remaining on a Mon-Thu 07:00 calendar): the LOE ends 07:00 + 4 h = 11:00, where SAM ended it at the crew's
        // 04:00 (Tue 17:30 on the LOE calendar); a reference case a reference case, FF into A1270 (crews 12 Oct 07:00 to 14 Oct 16:30,
        // 24 h): 14 Oct 17:00, not 16:30.
        // Fix round (rdalap2, e-caaa28ee measurement): the later of that and the successor's early finish. The duration alone
        // ended a reference case a reference case at 24 Dec 17:00 where ends it at A1280's early finish 25 Dec 11:00 (it was right
        // before); corpus scan of every LOE with FF 0 into a not-started RD activity (evidence rdalap2-dev loeff.py, the standard
        // successor dates): the later of the two, as a finish on the LOE calendar, 75 of 81; the early finish alone 71, the
        // duration alone 56. With the successor's assignments' last finish as a third anchor, 77 of 81 (a reference case: crew
        // R2 ends 14 Oct 17:30, the LOE at its calendar's 17:00 as expected; fz-s9040106 ACT-0006 1 Sep 16:00); none of the 75 lost.
        let sc = &m.cals[successor.cal];
        let crews = d.rd_early.get(&edge.succ).and_then(|w| w.iter().flatten().map(|(_, f)| *f).max());
        Some(sc.finish(sc.pos(es)? + d.rem[edge.succ])?.max(ef).max(crews.unwrap_or(ef)))
    } else {
        d.es[edge.succ].and(d.ef[edge.succ])
    };
    base.map(|t| m.lag_cal(edge).add(t, -edge.lag)).transpose()
}

/// Level of effort: spans its predecessors to its successors (forward pass).
pub(super) fn forward(m: &Model<'_>, d: &mut Dates) -> Result<()> {
    let Model { acts, cals, windows, preds, succs, edges, order, options, completed_on_input, .. } = m;
    let Options { retained, .. } = *options;
    let pred_bound = |edge: &Edge, es: &[Option<Dt>], ef: &[Option<Dt>]| m.pred_bound(edge, es, ef);
    // Level of effort: spans its predecessors to its successors.
    for &i in order {
        let a = &acts[i];
        if a.kind != Kind::LevelOfEffort {
            continue;
        }
        let cal = &cals[a.cal];
        let ctx = |e: String| format!("{}: {e}", a.id);
        let window = &windows[a.project];
        let (dd, s0) = (window.data_date, window.start);
        let start = match a.status {
            Status::Completed => {
                // On the first Retained Logic pass the standard behaviour shows the data date
                // for this completion. The same A1310 case leaves early
                // dates blank under Progress Override and Actual Dates. It does
                // calcfix2: a reference case, finished 2026-10-06 16:30 by its FF
                // successor, early dates 10-22 07:00).
                if retained && !completed_on_input[i] && a.actual_finish.is_some() {
                    d.es[i] = Some(dd);
                    d.ef[i] = Some(dd);
                }
                continue;
            }
            Status::InProgress => cal.next_start(dd).map_err(ctx)?,
            Status::NotStarted => {
                let mut p = cal.pos(s0)?;
                // Multiple start predecessors use the earliest bound.
                let mut predecessor_start: Option<i64> = None;
                for &e in &preds[i] {
                    // A predecessor targeting finish does not set early start
                    //.
                    if !edges[e].link.to_start() { continue; }
                    // A completed FS predecessor bounds a Not Started LOE at its ACTUAL finish plus the lag, not at the
                    // early finish Retained Logic gives it (the data date): The 25.12 release a reference case a reference case, FS +4 h from
                    // A1050 finished 2026-04-23 00:00 on a 24-hour lag calendar: 04:00, so early start 08:00 (SAM's 12:00
                    // came from the data date's 08:00 plus 4 h).
                    let completed_finish = (edges[e].link == Link::Fs && acts[edges[e].pred].status == Status::Completed)
.then(|| acts[edges[e].pred].actual_finish).flatten()
.map(|f| m.lag_cal(&edges[e]).add(f, edges[e].lag)).transpose().map_err(ctx)?;
                    // An SS link from a Not Started Resource Dependent predecessor whose crews start after its early start counts
                    // from its restart (the earliest crew start), not from the early start: The 25.12 release cx25 a reference case ZZ-CPP-HLX E5, SS 4 h
                    // from K5 (early Mon 17 Aug 08:00 on a calendar off that day, restart Tue 18 Aug 08:00): early start 12:00, SAM
                    // 10:00. The 3 corpus LOEs with such a predecessor all agree. tlw6.
                    // Trace5: not when a crew row of the
                    // predecessor carries a lag. The row's start then includes the lag (restart = early start + 16 / 24 h) and counts
                    // the SS link from the activity's early start (SAM moved the LOE 2-3 days late: early 12 Mar for the standard 10 Mar, 14 May
                    // for 11 May).
                    let rd_restart = if edges[e].link == Link::Ss && acts[edges[e].pred].status == Status::NotStarted && !m.loe(edges[e].pred)
                        && acts[edges[e].pred].rd.iter().all(|row| row.lag_minutes() <= 0) {
                        d.rd_early.get(&edges[e].pred)
.and_then(|w| w.iter().flatten().map(|&(s, _)| s).min())
.filter(|s| d.es[edges[e].pred].is_some_and(|es| *s > es))
                    } else { None };
                    let bound_at = match (completed_finish, rd_restart) {
                        (Some(t), _) => Some(t),
                        (None, Some(restart)) => {
                            let mut es2 = d.es.clone();
                            es2[edges[e].pred] = Some(restart);
                            pred_bound(&edges[e], &es2, &d.ef).map_err(ctx)?
                        }
                        (None, None) => pred_bound(&edges[e], &d.es, &d.ef).map_err(ctx)?,
                    };
                    if let Some(b) = bound_at {
                        let bound = cal.pos(b)?;
                        predecessor_start = Some(predecessor_start.map_or(bound, |old| old.min(bound)));
                    }
                }
                if let Some(bound) = predecessor_start { p = p.max(bound); }
                // An SS successor can establish the LOE's early start.
                for &e in &succs[i] {
                    let edge = &edges[e];
                    if edge.link == Link::Ss && let Some(b) = successor_anchor(m, d, edge).map_err(ctx)? {
                        p = p.max(cal.pos(b)?);
                    }
                }
                // An SF successor's early finish anchors the start of a Not Started LOE with no start-targeting predecessor
                // early start and finish 03-23 08:00, where SAM took the project start 02-08 10:30).
                if predecessor_start.is_none() {
                    for &e in &succs[i] {
                        let edge = &edges[e];
                        let succ = &acts[edge.succ];
                        if edge.link == Link::Sf && !m.loe(edge.succ) && succ.status == Status::NotStarted && let Some(f) = d.ef[edge.succ] {
                            let b = m.lag_cal(edge).add(f, -edge.lag).map_err(ctx)?;
                            p = p.max(cal.pos(b)?);
                        }
                    }
                }
                cal.start(p).map_err(ctx)?
            }
        };
        let mut p = cal.pos(start)?;
        let mut finish_link = false;
        // An In Progress LOE takes its finish from its unfinished FF and SF predecessors too, whatever start links or
        // successors it has (the later of those and its successors' anchor): The 19.12 release ended ACT-132 of a real-world schedule
        // -ff-pred (SS from an In Progress task, SF from a task starting Mon 5 Apr, an FS successor driven to 9 Mar by
        let open_with_only_finish_links = a.status == Status::InProgress;
        if a.status == Status::NotStarted || open_with_only_finish_links {
            for &e in &preds[i] {
                let edge = &edges[e];
                // Grid probe tl5 (the 25.12 release, Not Started LOE, Complete predecessor FF +4 h on a 5x8 calendar, finished Tue 17:00): the LOE
                // finishes at the predecessor's ACTUAL finish plus the lag on the lag calendar (Wed 12:00, start at the Data Date 08:00);
                // FF 0 / -4 and SF links leave it at the Data Date. Only a Not Started LOE.
                if a.status == Status::NotStarted && edge.link == Link::Ff && acts[edge.pred].status == Status::Completed
                    && let Some(f) = acts[edge.pred].actual_finish
                {
                    let bound = m.lag_cal(edge).add(f, edge.lag).map_err(ctx)?;
                    if cal.pos(bound)? > p {
                        p = cal.pos(bound)?;
                        finish_link = true;
                    }
                    continue;
                }
                // Unfinished FF and SF predecessors can bound early finish.
                if edge.link.to_start() || acts[edge.pred].status == Status::Completed { continue; }
                if let Some(bound) = pred_bound(edge, &d.es, &d.ef).map_err(ctx)? {
                    p = p.max(cal.pos(bound)?);
                    finish_link = true;
                }
            }
        }
        for &e in &succs[i] {
            let edge = &edges[e];
            if !edge.link.from_start() && !m.loe(edge.succ) && d.es[edge.succ].is_some() {
                let b = successor_anchor(m, d, edge).map_err(ctx)?.ok_or("Missing successor date")?;
                finish_link = true;
                p = p.max(cal.pos(b)?);
            }
        }
        d.es[i] = Some(start);
        d.ef[i] = Some(if finish_link && p > cal.pos(start)? { cal.finish(p).map_err(ctx)? } else { start });
    }
    Ok(())
}

/// Level of effort (backward pass): late finish from the successors, late start from the predecessors.
pub(super) fn backward(m: &Model<'_>, d: &mut Dates, late_bounds: &[Dt]) -> Result<()> {
    let Model { acts, cals, preds, succs, edges, order, options, .. } = m;
    let Options { retained, actual_dates, .. } = *options;
    let Dates { ls, lf, loe_row_late, .. } = d;
    let loe = |i: usize| m.loe(i);
    let lag_cal = |e: &Edge| m.lag_cal(e);
    for &i in order {
        let a = &acts[i];
        if a.kind != Kind::LevelOfEffort || a.status == Status::Completed {
            continue;
        }
        let cal = &cals[a.cal];
        let ctx = |e: String| format!("{}: {e}", a.id);
        let late_bound = late_bounds[a.project];
        let mut finish = vec![];
        // r12 late7: whether each bound is a start-form one (an FS successor's late start less the lag, an SF predecessor's late
        // start plus the lag), the form the standard behaviour writes on the assignment's Remaining Late Finish (below).
        let mut start_form: Vec<bool> = vec![];
        // The LOE's finish follows the latest finish-origin successor bound;
        // start-origin successors do not set it.
        for &e in &succs[i] {
            let edge = &edges[e];
            let si = edge.succ;
            let completed_ff = a.status == Status::NotStarted && edge.link == Link::Ff
                && acts[si].status == Status::Completed;
            let completed_fs = edge.link == Link::Fs && acts[si].status == Status::Completed;
            // Progress Override drops FS links to started successors. R10 late: not for a Not Started LOE, which keeps
            // Not Started LOEs of that shape: a reference case a reference case, FS 0 into A1290 started Tue 21 Apr 07:00, late dates Tue 21 Apr
            // 07:00, SAM 12 May; fz-s8664598 A1200, a Saturday-Sunday LOE before A1180 started Fri 30 Jul 06:00, late dates Sun 25
            // Jul 17:00, the calendar's last finish before it, SAM 15 Aug).
            if edge.link.from_start() || loe(si) || (!completed_ff && !completed_fs && ls[si].is_none())
                || (!retained && !actual_dates && edge.link.to_start() && acts[si].status == Status::InProgress
                    && a.status != Status::NotStarted)
            {
                continue;
            }
            let base = if completed_fs {
                acts[si].actual_start
            } else if completed_ff {
                acts[si].actual_finish
            } else if edge.link.to_start() && acts[si].status == Status::InProgress {
                acts[si].actual_start
            } else if edge.link.to_start() { ls[si] } else { lf[si] };
            let b = lag_cal(edge).add(base.ok_or("Missing successor date")?, -edge.lag).map_err(ctx)?;
            finish.push(cal.pos(b)?);
            start_form.push(edge.link.to_start());
        }
        // Finish-targeting predecessors can establish late finish.
        for &e in &preds[i] {
            let edge = &edges[e];
            if edge.link.to_start() { continue; }
            let predecessor = &acts[edge.pred];
            let base = if edge.link == Link::Sf && predecessor.status != Status::NotStarted {
                predecessor.actual_start
            } else if edge.link == Link::Ff && predecessor.status == Status::Completed {
                predecessor.actual_finish
            } else if edge.link.from_start() { ls[edge.pred] } else { lf[edge.pred] };
            if let Some(base) = base {
                finish.push(cal.pos(lag_cal(edge).add(base, edge.lag).map_err(ctx)?)?);
                start_form.push(edge.link.from_start());
            }
        }
        if finish.is_empty() {
            finish.push(cal.pos(late_bound)?);
            start_form.push(false);
        }
        // A successor bound can extend past the project finish (for example
        // an FF link with negative lag). The LOE cannot finish later than the
        // project's late bound, rounded on the LOE's own calendar.
        let top = finish.iter().copied().max().unwrap_or_default();
        let finish_pos = top.min(cal.pos(late_bound)?);
        let late_finish = cal.finish(finish_pos).map_err(ctx)?;
        // r12 late7 (the 25.12 release fuzz true inputs, the 13 Not Started / In Progress LOE assignments with a Remaining Late Finish: every
        // one beside a finish-origin successor holds the LOE's late finish; the three whose latest bound is an FS successor's late
        // start at the end of a working period hold the calendar's next start instead: fz-s3625452 A2720 Mon 14 Feb 22:30 -> Tue 15 Feb
        // 06:00, fz-s9082828 ACT-0011 Mon 18 Jan 17:00 -> Tue 08:00, fz-s6888099 A1080 Mon 11 Oct 17:00 -> Tue 08:00; FS at a working
        // minute (fz-s2081212, fz-s6642500 A1120) and FF successors (fz-s9432389 A1050 17:00) keep the finish). The row's form is
        // recorded when it differs; the exporter writes it, the activity's late finish otherwise (xer_calculated assignment_rows).
        if top <= cal.pos(late_bound)?
            && finish.iter().zip(&start_form).filter(|(f, _)| **f == top).all(|(_, s)| *s)
            && let Ok(row) = cal.start(finish_pos)
            && row != late_finish
        {
            loe_row_late.insert(i, row);
        }
        let mut start = vec![];
        let mut ignored_actual_ss = false;
        // The earliest bound a Not Started start-targeting predecessor gives (late start plus lag for an SS link,
        // late finish plus lag for an FS link): see the Actual Dates rule below.
        let mut not_started_start_bound: Option<i64> = None;
        let completed_finish_predecessor = preds[i].iter().any(|e| {
            let edge = &edges[*e];
            !edge.link.from_start() && acts[edge.pred].status == Status::Completed
        });
        let completed_sf_successor = actual_dates && succs[i].iter().any(|e| {
            let edge = &edges[*e];
            edge.link == Link::Sf && acts[edge.succ].status == Status::Completed && !loe(edge.succ)
        });
        for &e in &preds[i] {
            let edge = &edges[e];
            let pi = edge.pred;
            if actual_dates && !completed_finish_predecessor && !completed_sf_successor && a.status == Status::InProgress && edge.link == Link::Ss
                && acts[pi].status == Status::InProgress
            {
                ignored_actual_ss = true;
                continue;
            }
            // Only start-targeting links can bind late start. Progress Override
            // drops start links whose predecessor has already started.
            if !edge.link.to_start()
                || (!retained && !actual_dates && edge.link.from_start() && acts[pi].status != Status::NotStarted)
            {
                continue;
            }
            // Actual Dates can use a completed predecessor's actual finish
            // when it has no late date.
            let completed_finish_milestone = a.status == Status::InProgress
                && acts[pi].kind == Kind::FinishMilestone
                && acts[pi].status == Status::Completed;
            let Some(base) = (if completed_sf_successor && edge.link == Link::Ss && acts[pi].status == Status::InProgress {
                    acts[pi].actual_start
                } else if completed_finish_milestone {
                    if edge.link.from_start() { acts[pi].actual_start } else { acts[pi].actual_finish }
                } else if a.status == Status::NotStarted && edge.link == Link::Fs && acts[pi].status == Status::Completed
                    && !matches!(acts[pi].kind, Kind::StartMilestone | Kind::FinishMilestone) {
                    // A Not Started LOE after a completed FS predecessor cannot start before that predecessor's actual
                    // finish plus the lag: its late start is that bound when it comes before the late finish (the 25.12 release
                    // a reference case a reference case: FS +4 h from A1050 finished 2026-04-23 00:00, late start 08:00 = early start,
                    // late finish 04-25 16:00; SAM gave the late finish). Not for a milestone predecessor: a reference case a reference case,
                    // FS +8 h from a completed milestone, keeps late start = late finish 11-12 15:00).
                    acts[pi].actual_finish
                } else if edge.link.from_start() { ls[pi].or(acts[pi].actual_start) }
                else if actual_dates { lf[pi].or(acts[pi].actual_finish) } else { lf[pi] }) else {
                continue;
            };
            let bound = cal.pos(lag_cal(edge).add(base, edge.lag).map_err(ctx)?)?;
            start.push(bound);
            if acts[pi].status == Status::NotStarted {
                not_started_start_bound = Some(not_started_start_bound.map_or(bound, |old: i64| old.min(bound)));
            }
        }
        // Start-to-start successors can also bound the LOE's late start
        //.
        for &e in &succs[i] {
            let edge = &edges[e];
            let si = edge.succ;
            // A completed SF successor supplies its actual finish, adjusted
            // by lag, under Retained Logic or Progress Override. Actual Dates
            // ignores this successor bound (questions9 sf variants).
            if a.status == Status::InProgress && edge.link == Link::Sf
                && acts[si].status == Status::Completed && !loe(si)
            {
                if !actual_dates && let Some(base) = acts[si].actual_finish {
                    start.push(cal.pos(lag_cal(edge).add(base, -edge.lag).map_err(ctx)?)?);
                }
                continue;
            }
            // Progress Override: an open SF successor bounds an In Progress LOE's late start by its late finish less the lag
            // finishing late Mon 22 Mar 17:00, late start Fri 19 Mar 08:00; under Retained Logic and Actual Dates the same
            if !retained && !actual_dates && a.status == Status::InProgress && edge.link == Link::Sf
                && acts[si].status != Status::Completed && !loe(si)
            {
                if let Some(base) = lf[si] {
                    start.push(cal.pos(lag_cal(edge).add(base, -edge.lag).map_err(ctx)?)?);
                }
                continue;
            }
            if !edge.link.from_start() || !edge.link.to_start() || loe(si) { continue; }
            let base = if acts[si].status != Status::NotStarted
            { acts[si].actual_start } else { ls[si] };
            if let Some(base) = base {
                start.push(cal.pos(lag_cal(edge).add(base, -edge.lag).map_err(ctx)?)?);
            }
        }
        let mut late_start = if start.is_empty() {
            if ignored_actual_ss { cal.next_start(a.actual_start.unwrap_or(late_finish)).map_err(ctx)? } else { late_finish }
        } else {
            start.push(cal.pos(late_finish)?);
            cal.start(start.into_iter().min().unwrap_or_default()).map_err(ctx)?
        };
        // A completed start milestone passes its late event to the LOE; a
        // task or finish milestone instead anchors the open LOE at actual start.
        // in-progress LOEs of that shape in the 22.12 release development receipts, among them
        // a reference case at 2026-06-29 08:30 and gentrial1-07 A1100 at 2026-10-21 08:45 with
        // FS successors).
        // -l1-ss-succ: A1050 after a completed FS 2.5 h predecessor, FF successors only, late start = its actual start Thu 11
        // Calc r8: only an FS predecessor that has started (or finished) anchors it; one whose FS predecessors are all Not
        // Started 13 of 13 such LOEs off their actual start, 12 of them SAM's differences; a reference case a reference case late start Thu 11
        // Feb 08:00 from its SS predecessor A1020's, SAM its actual start Mon 18 Jan 07:00; a reference case a reference case its late finish
        // under Progress Override; with a started or finished FS predecessor 36 of 40 at the actual start).
        // R10 late2: a Not Started SF successor does not stop the anchoring either (the 25.12 release fuzz fz-s4511025 A3500, Progress
        // Override: In Progress LOE, actual start Tue 29 Jun 00:00, completed FS 0 predecessor A2010, SF 0 into Not Started A2820:
        // late start Tue 29 Jun 08:00, its actual start's next start, where SAM took the SF successor's late finish,; the
        // only Active LOE of the corpus, lev-all and fuzz lists with an FS started predecessor and an SS / SF successor).
        if succs[i].iter().all(|e| !edges[*e].link.from_start()
                || (edges[*e].link == Link::Sf && acts[edges[*e].succ].status == Status::NotStarted && !loe(edges[*e].succ)))
            && a.status == Status::InProgress
            && preds[i].iter().any(|e| edges[*e].link == Link::Fs && acts[edges[*e].pred].kind != Kind::StartMilestone
                && acts[edges[*e].pred].status != Status::NotStarted)
        {
            let sole_completed_start_milestone = preds[i].len() == 1 && {
                let edge = &edges[preds[i][0]];
                edge.link == Link::Fs && acts[edge.pred].kind == Kind::StartMilestone
                    && acts[edge.pred].status == Status::Completed
            };
            if !sole_completed_start_milestone && let Some(t) = a.actual_start {
                late_start = cal.next_start(t).map_err(ctx)?;
                // R10 late2: a Finished FS predecessor that finished after the LOE's actual start holds it at its own actual finish
                // plus the lag, in the calendar's next start: The 25.12 release fuzz fz-s5728419 A2980 (Progress Override, actual start Tue
                // 28 Sep 08:00, FS 0 from A1620 finished Thu): late start Fri, SAM 28 Sep; fz-s4113271
                // A1200 (Retained Logic, actual start 6 May 07:00, FS predecessor finished 20 May 17:00): 21 May 07:00, SAM 6 May.
                // The 44 other Active LOEs with a Finished FS predecessor (evidence run10-late2 loefs.py) have it finished before
                // their actual start, so the anchor stays.
                for &e in &preds[i] {
                    let edge = &edges[e];
                    if edge.link == Link::Fs && acts[edge.pred].status == Status::Completed
                        && !matches!(acts[edge.pred].kind, Kind::StartMilestone | Kind::FinishMilestone)
                        && let Some(af) = acts[edge.pred].actual_finish
                    {
                        let held = cal.next_start(lag_cal(edge).add(af, edge.lag).map_err(ctx)?).map_err(ctx)?;
                        if cal.pos(held)? > cal.pos(late_start)? {
                            late_start = held;
                        }
                    }
                }
            }
        }
        // A finish-origin predecessor floors a started LOE at its actual start
        // (Q15 A1160); start-origin predecessors do not (q13 L).
        if (!actual_dates || completed_finish_predecessor) && let (Status::InProgress, Some(t)) = (a.status, a.actual_start) && preds[i].iter().any(|e| !edges[*e].link.from_start()) {
            let t = cal.next_start(t).map_err(ctx)?;
            // R10 late2: not when the actual start lies after the late finish (the LOE started past its late dates): The 25.12 release a reference case
            // a reference case (Retained Logic, every-day LOE, actual start Thu 14 May 08:00, late finish Mon 11 May 17:00, SS 0 from
            // A1060 finished, its late start Sun 10 May 17:30): late start 10 May 17:30, where SAM floored it at the actual start and
            // the clamp took it to the late finish. The 4 other Active LOEs of the corpus, lev-all and fuzz lists started after their
            // late finish have no start bound under it (late start = late finish; evidence run10-late2 loeclamp.py).
            if cal.pos(t)? > cal.pos(late_start)? && cal.pos(t)? <= cal.pos(late_finish)? {
                late_start = t;
            }
        }
        // Actual Dates: an In Progress LOE with a start-targeting predecessor (FS or SS) takes its actual
        // start, on the next working time of its calendar, as its late start, whatever its successors and
        // them a reference case, actual start Sun 27 Jun 09:30, late start Mon 28 Jun 08:30 with an FS
        // predecessor, an SS predecessor and two FF successors; the four LOEs whose only predecessor is
        // Its Not Started start-targeting predecessors can still hold it earlier: the bound they give (late start
        // plus lag for SS, late finish plus lag for FS) wins when it is before the actual start, in the 22.12 release and
        // 25.12 alike (the cap22 recapture of the probes, 13 LOEs identical in both versions: q7-loels-base
        // A1250 actual start 2026-10-27 07:00, late start 10-05 09:30 from its SS 0.5 h predecessor A1080;
        // -lag-zero 10-05 09:00; -wait-fs 10-07 14:00 from an FS 0.5 h link; q8-g18l-actual A1040 actual start
        // 10-15 17:00, late start 09-24 11:30 from its SS predecessor A1030; while -drop-wait, whose only
        // predecessor is an SS one already started, keeps the actual start 10-27 07:00). The 48 development LOEs
        // have no Not Started start predecessor earlier than their actual start (gentrial1-07 A1200: its Not Started
        // SS predecessor's bound 03-10 is later than the actual start 01-09), so they keep the actual start.
        // This replaces covfix7's 22.12 gate (`release_override`), which the probes do not support.
        if actual_dates && a.status == Status::InProgress && preds[i].iter().any(|e| edges[*e].link.to_start())
            && let Some(t) = a.actual_start
        {
            late_start = cal.next_start(t).map_err(ctx)?;
            if let Some(bound) = not_started_start_bound {
                let held = cal.start(bound).map_err(ctx)?;
                if bound < cal.pos(late_start)? {
                    late_start = held;
                }
            }
        }
        if late_start > late_finish {
            late_start = late_finish;
        }
        ls[i] = Some(late_start);
        lf[i] = Some(late_finish);
    }
    Ok(())
}

/// WBS Summary: the earliest early and late start and the latest early and
/// late finish of its WBS node's activities that have them (seen: N20
/// A1240, Q15 A1170 and A1180).
pub(super) fn summary_dates(m: &Model<'_>, d: &mut Dates) -> Result<()> {
    let Model { acts, cals, windows, summary_members, .. } = m;
    let Dates { es, ef, ls, lf, .. } = d;
    for (i, members) in summary_members {
        if members.is_empty() {
            // An empty summary uses its next working start.
            let a = &acts[*i];
            let t = cals[a.cal].next_start(windows[a.project].data_date)?;
            (es[*i], ef[*i], ls[*i], lf[*i]) = (Some(t), Some(t), Some(t), Some(t));
            continue;
        }
        let unfinished = members.iter().copied().filter(|j| acts[*j].status != Status::Completed);
        if unfinished.clone().next().is_none() {
            continue;
        }
        let pick = |dates: &[Option<Dt>], latest: bool| {
            let it = unfinished.clone().filter_map(|j| dates[j]);
            if latest { it.max() } else { it.min() }
        };
        es[*i] = pick(&es, false);
        ef[*i] = pick(&ef, true);
        ls[*i] = pick(&ls, false);
        lf[*i] = pick(&lf, true);
        if es[*i].is_none() || ls[*i].is_none() {
            return Err(format!(
                "{}: WBS Summary over activities without dates; no reference schedule of one like it has been checked",
                acts[*i].id
));
        }
    }
    Ok(())
}

/// The saved update of a Level of Effort whose status or dates the schedule changed.
pub(super) fn loe_update(
    a: &Act<'_>,
    original: &Activity,
    remaining: i64,
    outcome: &mut crate::ScheduleOutcome,
) -> Result<()> {
    let ctx = |e: String| format!("{}: {e}", a.id);
    let mut updated = original.clone();
    updated.status = match a.status {
        Status::NotStarted => "not_started",
        Status::InProgress => "in_progress",
        Status::Completed => "completed",
    }.into();
    updated.actual_start = opt_format(a.actual_start);
    updated.actual_finish = opt_format(a.actual_finish);
    if a.status != Status::InProgress {
        updated.suspend_date = None;
        updated.resume_date = None;
    }
    // Completed at this Schedule: 100% Physical, as the standard behaviour writes it and as the lifted shape in compat mod
    // (`loe_completed_by_started_successors`) has always carried it.
    if a.status == Status::Completed && original.status != "completed" {
        updated.physical_percent_complete = Some("100".into());
    }
    let remaining = sam_domain::schedule::Hours::from_minutes(u32::try_from(remaining)
.map_err(|_| ctx("Level of Effort remaining duration is out of range".into()))?);
    if original.status == "in_progress" && a.status == Status::NotStarted {
        updated.duration_hours = remaining;
    }
    updated.remaining_duration_hours = (a.status != Status::NotStarted
        || remaining != updated.duration_hours).then_some(remaining);
    if updated.status != original.status
        || updated.actual_start != original.actual_start
        || updated.actual_finish != original.actual_finish
        || updated.suspend_date != original.suspend_date
        || updated.resume_date != original.resume_date
        || updated.duration_hours != original.duration_hours
        || updated.remaining_duration_hours != original.remaining_duration_hours
    {
        outcome.updated_activities.insert(updated.id.clone(), updated);
    }
    Ok(())
}

/// The saved update of a WBS Summary whose duration the schedule changed.
pub(super) fn summary_update(
    m: &Model<'_>,
    d: &Dates,
    i: usize,
    members: &[usize],
    remaining: i64,
    outcome: &mut crate::ScheduleOutcome,
) -> Result<()> {
    let Model { acts, cals, inputs, planned_summaries, .. } = m;
    let es = &d.es;
    let a = &acts[i];
    // Completed by Apply Actuals at its planned dates (Auto Compute Actuals): its status and actual dates stay as entered.
    // Only while a member is still unfinished: with every member done the derivation below gives the same Completed (S-3).
    if a.forced_complete && members.iter().any(|j| acts[*j].status != Status::Completed) {
        return Ok(());
    }
    let cal = &cals[a.cal];
    let ctx = |e: String| format!("{}: {e}", a.id);
    let original = inputs[i].1;
    let mut updated = original.clone();
    if members.is_empty() {
        updated.duration_hours = sam_domain::schedule::Hours::ZERO;
    } else if planned_summaries.contains(&i) {
        // The planned envelope includes completed non-LOE members.
        // For a still-active LOE with an unchanged start, the standard behaviour also
        // adds original duration on the member calendar.
        let mut planned_start: Option<Dt> = None;
        let mut planned_finish: Option<Dt> = None;
        for &j in members {
            let member = &acts[j];
            let member_calendar = &cals[member.cal];
            let mut start = member.actual_start.or(es[j]).ok_or_else(|| {
                ctx(format!("Missing planned start for WBS member {}", member.id))
            })?;
            // A task's actual start can precede its planned start
            // on the member calendar (GEN5-21 A1020).
            if member.original > 0 {
                start = member_calendar.next_start(start).map_err(ctx)?;
            }
            let finish = member_calendar.add(start, member.original).map_err(ctx)?;
            planned_start = Some(planned_start.map_or(start, |old| old.min(start)));
            planned_finish = Some(planned_finish.map_or(finish, |old| old.max(finish)));
        }
        if let (Some(start), Some(finish)) = (planned_start, planned_finish) {
            updated.duration_hours = sam_domain::schedule::Hours::from_minutes(
                u32::try_from(cal.pos(finish)? - cal.pos(start)?)
.map_err(|_| ctx("WBS Summary original duration is out of range".into()))?,
);
        }
    }
    // summaries with members in the 22.12 release development receipts): Not Started until one
    // has started, Completed once all are, with the earliest member actual start and, when
    // complete, the latest member actual finish (q4-wbs-base S1320: input in progress from
    // 2026-01-12 08:00 over unstarted members, Not Started without an actual start).
    let mut status = a.status;
    if !members.is_empty() {
        let all_done = members.iter().all(|j| acts[*j].status == Status::Completed);
        let any_started = members.iter().any(|j| acts[*j].status != Status::NotStarted);
        status = if all_done { Status::Completed } else if any_started { Status::InProgress } else { Status::NotStarted };
        updated.status = match status {
            Status::NotStarted => "not_started",
            Status::InProgress => "in_progress",
            Status::Completed => "completed",
        }.into();
        updated.actual_start = opt_format(members.iter().filter_map(|j| acts[*j].actual_start).min());
        updated.actual_finish = if all_done {
            opt_format(members.iter().filter_map(|j| acts[*j].actual_finish).max())
        } else {
            None
        };
    }
    // The remaining envelope is based on the unfinished members'
    // calculated dates. Its duration is independent of the plan.
    let remaining = sam_domain::schedule::Hours::from_minutes(
        u32::try_from(remaining)
.map_err(|_| ctx("WBS Summary remaining duration is out of range".into()))?,
);
    updated.remaining_duration_hours = (status != Status::NotStarted
        || remaining != updated.duration_hours).then_some(remaining);
    if updated.duration_hours != original.duration_hours
        || updated.remaining_duration_hours != original.remaining_duration_hours
        || updated.status != original.status
        || updated.actual_start != original.actual_start
        || updated.actual_finish != original.actual_finish
    {
        outcome.updated_activities.insert(updated.id.clone(), updated);
    }
    Ok(())
}
