//! Progressed activities: Retained Logic, Progress Override and Actual Dates, the lag still to elapse
//! after the data date, and the date a link holds its successor to.
use super::*;

impl Model<'_> {
    /// Lag still to elapse after the data date. Started links count work time
    /// already passed since the actual start (SS/SF) or actual finish (FS/FF).
    pub(super) fn remaining_lag(&self, e: &Edge, backward: bool) -> Result<i64> {
        let Model { acts, windows, options, .. } = self;
        let Options { retained, actual_dates, ss_from_early, .. } = *options;
        let lag_cal = |e: &Edge| self.lag_cal(e);
        let (pa, sa) = (&acts[e.pred], &acts[e.succ]);
        // Actual Dates keeps the full start-origin lag between started
        // activities.
        if actual_dates && pa.status == Status::InProgress && sa.status == Status::InProgress
            && e.link.from_start()
        {
            return Ok(e.lag);
        }
        // A completed successor takes SS/SF lag as the backward pass does, from
        // the early start, even with the early-start option off (Q15 A1030).
        let from_early = ss_from_early || backward || sa.status == Status::Completed;
        if e.lag <= 0 {
            // Nothing is left of a lag of zero or less once its start has passed:
            // a completed predecessor, or SS/SF from a started one where the
            // remaining-lag rule applies (N18: SS -8 from in-progress A1100).
            let passed = pa.status == Status::Completed
                || (e.link.from_start() && pa.status != Status::NotStarted && from_early);
            return Ok(if passed { 0 } else { e.lag });
        }
        let both_done = pa.status == Status::Completed && sa.status == Status::Completed;
        let cal = lag_cal(e);
        let dd = windows[pa.project].data_date;
        let elapsed = |from: Option<Dt>| -> Result<i64> {
            let from = from.ok_or("Started activity lacks its actual date")?;
            Ok((cal.pos(dd)? - cal.pos(from)?).max(0))
        };
        if e.link.from_start() {
            if both_done && !backward {
                return Ok(0);
            }
            // Calc6: a suspended predecessor's start-side lag elapses only while it worked, from its actual start
            // with an added SS 40 from A1050, In Progress since 2027-01-07 08:00, suspended 01-08 17:00 after 16 working hours,
            // restarting 01-18 08:00): the In Progress successor A1100 restarted 24 h later, 01-21 08:00 (not 01-25 08:00 for
            // the whole lag, not 01-20 08:00 for a lag elapsed since the actual start). With the lag measured from the Actual
            // Start it is unverified and keeps the earlier rule. The forward pass only: the backward pass keeps the lag elapsed
            // which resumed 20 h after 1030's restart 2024-10-29 07:00, while 1030's late start equals 1040's, 11-11 07:00).
            // calcP: into a not-started successor the same holds for a predecessor that has
            // resumed, and with lags counting from the Actual Start (with lags from the early start the corpus disagrees: a reference case, a reference case and a reference case got worse,
            // so those keep the calc6 rule). The 25.12 release public corpus a reference case: dd
            // 2026-12-09 08:00, lags from Actual Start, P2 actual start 11-30, suspended 12-02 17:00 after 24 working hours,
            // resumed 12-07: SS 48 into the not-started S2 leaves 24 h from the resume, S2 at 12-10 08:00 (not the data date
            // 12-09); P1 suspended 12-03 after 32 h, resuming 12-14 after the data date: 16 h from the data date, S1 12-11 08:00.
            // A completed predecessor that was suspended and resumed before it finished: the lag has elapsed only while it worked
            // (the 25.12 release public corpus a reference case and a reference case S8: P8 actual start 11-30, suspended 12-01 17:00 after 16 h, resumed 12-07,
            // finished 12-08, SS 48 into the not-started S8: 32 h left from the resume, S8 at 12-11 08:00, with lags from the
            if let (Some((suspend, _)), Status::Completed, Status::NotStarted, false) = (pa.done_suspend, pa.status, sa.status, backward)
                && retained // Retained Logic only: both public cases use it; Progress Override is unverified (review2 S-2)
                && let Some(start) = pa.actual_start
                && suspend > start
            {
                let worked = (cal.pos(suspend)? - cal.pos(start)?).max(0);
                return Ok((e.lag - worked).max(0));
            }
            if let (Some(suspend), Status::InProgress, Status::NotStarted, false, false) = (pa.suspend_at, pa.status, sa.status, backward, ss_from_early) {
                let start = pa.actual_start.ok_or("Started activity lacks its actual date")?;
                if suspend > start {
                    let worked = (cal.pos(suspend)? - cal.pos(start)?).max(0);
                    return Ok((e.lag - worked).max(0));
                }
            }
            if let (Some(suspend), Status::InProgress, true, false) = (pa.suspended, pa.status, ss_from_early, backward) {
                let start = pa.actual_start.ok_or("Started activity lacks its actual date")?;
                let worked = (cal.pos(suspend)? - cal.pos(start)?).max(0);
                return Ok((e.lag - worked).max(0));
            }
            // With lags from the early start, a predecessor suspended and resumed by the data date has worked only part of the lag:
            // its time between the Suspend and Resume Dates does not count, and what is left runs from the data date (the 25.12 release a reference case
            // S2: P2 actual start 11-30, suspended 12-02 17:00 after 24 h, resumed 12-07, data date 12-09, SS 48: 8 h left after the
            // doubt: calcP's wider try on this flag made a reference case and a reference case worse.
            if let (Some(suspend), Status::InProgress, Status::NotStarted, true, false, true) =
                (pa.suspend_at, pa.status, sa.status, ss_from_early, backward, e.link.to_start())
                && pa.suspended.is_none()
                && let Some(start) = pa.actual_start
                && suspend > start
            {
                let resume = pa.resume.unwrap_or(dd).min(dd);
                let worked = (cal.pos(suspend)? - cal.pos(start)?).max(0) + (cal.pos(dd)? - cal.pos(resume)?).max(0);
                return Ok((e.lag - worked).max(0));
            }
            if pa.status != Status::NotStarted && from_early {
                return Ok((e.lag - elapsed(pa.actual_start)?).max(0));
            }
        } else if pa.status == Status::Completed {
            if both_done && !backward {
                return Ok(0);
            }
            return Ok((e.lag - elapsed(pa.actual_finish)?).max(0));
        }
        Ok(e.lag)
    }

    /// The date a predecessor link holds its successor to, or None when the link
    /// does not bind. Under Progress Override a completed predecessor has no
    /// dates and binds from the data date by its remaining lag (seen: Q02 A1040,
    /// FF 16), and an in-progress successor keeps only its finish links, FF and
    /// SF (seen: Q02 A1060). A start link from a completed predecessor with lag
    /// still left is dropped like the others (seen: q8 D).
    pub(super) fn pred_bound(&self, edge: &Edge, es: &[Option<Dt>], ef: &[Option<Dt>]) -> Result<Option<Dt>> {
        let Model { acts, cals, windows, options, .. } = self;
        let Options { retained, actual_dates, ss_from_early, .. } = *options;
        let loe = |i: usize| self.loe(i);
        let lag_cal = |e: &Edge| self.lag_cal(e);
        let remaining_lag = |e: &Edge, backward: bool| self.remaining_lag(e, backward);
        let pi = edge.pred;
        let dd = windows[acts[pi].project].data_date;
        let done = acts[pi].status == Status::Completed;
        if loe(pi) {
            return Ok(None);
        }
        if !retained && !actual_dates && acts[edge.succ].status == Status::InProgress && edge.link.to_start() {
            return Ok(None);
        }
        // Calc7: under Actual Dates a completed predecessor in ANOTHER project holds its
        // successor from its own actual date plus the lag, not from its project's data date. The 25.12 release fuzz (evidence
        // run9-calc7 ipedges.py, the 32 linked-project files): fz-s2804824 A1020 (In Progress, FS 16 from completed A1120 of the
        // project with the later data date 05-08, actual finish 04-23 17:00; TASKPRED aref 04-27 17:00 = 16 h on the Monday-
        // Friday calendar): restart 04-28 08:00, SAM 05-10 08:00 (that project's data date); fz-s1705563 FS 0 (aref = actual
        // finish 09-13 17:00, ES 09-14 08:00, SAM 10-04), fz-s9461005 SS 0 (aref = actual start 10-08, ES 10-08 08:00, SAM 11-01),
        // fz-s8220203 SS 0 / SS 16 (ES 06-08 06:00, SAM 07-06). The 5 such edges beside a later predecessor data date all differ,
        // the 12 beside an earlier one (the bound is under the successor's own data date) do not move. Within one project the
        // remaining-lag rule below is unchanged (actual dates never lie after the data date there).
        if actual_dates && done && acts[pi].project != acts[edge.succ].project {
            let held = if edge.link.from_start() { acts[pi].actual_start } else { acts[pi].actual_finish };
            if let Some(t) = held {
                return Ok(Some(lag_cal(edge).add(t, edge.lag)?));
            }
        }
        // Both progress flags: a start link into a started activity holds
        // nothing, in progress or completed (gentrial1-04 A1150, FS0 after in-progress A1120,
        // starts at the data date 2026-08-19 08:00; completed A1090 after in-progress A1070,
        // FS -24, sits at the data date, not 09:30).
        if options.override_started_links && acts[edge.succ].status != Status::NotStarted && edge.link.to_start() {
            return Ok(None);
        }
        let mut base = if !retained && done {
            Some(dd)
        } else if edge.link.from_start() {
            es[pi]
        } else {
            ef[pi]
        };
        if base.is_none() {
            return Ok(None);
        }
        let succ_done = acts[edge.succ].status == Status::Completed;
        // A start link with a positive lag between two completed activities holds nothing when lags count from actual starts
        // (the 25.12 release reffuzz fz-s1191833, ss_from=N: completed 0005 with SS 40 from completed 0003, whose retained early start is
        // 2027-08-24 17:00, stays at the data date 2027-08-23 08:00; with SS 0 the link still carries the early start, as in
        // SS only: an SF with a positive lag between two completed activities still holds its
        // successor (the 25.12 release fz-s5511811, ss_from=N: completed A1150, SF 12.25 from completed A1070, early dates 14 Jul 14:00
        // like every completed activity of the chain, not the data date 06:00; SAM's 06:00 moved In Progress A1540 and A1680
        // to 06:00 from the standard 14:30 and 110 values with them).
        // Nightcalc: with any lag, also SS 0 and negative ones (the 25.12 release fuzz fz-s1191833 ACT-0094: SS 0 from completed 0047,
        // retained 25 Aug 06:00, early 24 Aug 22:00 from its other links; ACT-0125 SS -2.5, ACT-0146 SS -2.5 and SS 0: at the
        // data date 23 Aug 08:00; a reference case's SS 0 sits at the data date either way).
        // Into a not-started successor the same (corl3.py, successors whose only link is that SS, retained date past the data
        // date: at the data date 2 of 2, fz-s1191833 ACT-0120 SS 8, a reference case ZZ-CPP-H6S-PS P2S SS 0 (SAM 13 Mar); an SF there
        // holds at the retained date, 3 of 3).
        // A suspended and resumed completed predecessor keeps its lag left.
        // Only for a predecessor that started by the data date (h8f: fz-s2494391 A1030, SS 8 from completed A1060 whose actual
        // dates lie after the data date, sits at A1060's retained 17 Mar 10:30 in the standard behaviour; dropping it moved the project finish).
        // The successor's data date: across projects (fz-s2494391: A1060's project has 17 Mar, A1030's 21 Jan).
        let succ_dd = windows[acts[edge.succ].project].data_date;
        let started_by_dd = acts[pi].actual_start.is_some_and(|s| s <= dd.min(succ_dd));
        if done && !ss_from_early && edge.link == Link::Ss
            && ((succ_done && edge.lag > 0)
                || (started_by_dd && (succ_done || (acts[edge.succ].status == Status::NotStarted && acts[pi].done_suspend.is_none()))))
        {
            return Ok(None);
        }
        // Actual Dates keeps the predecessor's actual start for SF, for SS
        // into an in-progress successor, and for an already-elapsed SS into a
        // not-started successor (q6-sf25, q6-ch25, q8-backlag-succact).
        if actual_dates && acts[pi].status == Status::InProgress
            && acts[edge.succ].status != Status::Completed && edge.link.from_start()
            && (!edge.link.to_start() || acts[edge.succ].status == Status::InProgress || (acts[edge.succ].status == Status::NotStarted
                && remaining_lag(edge, false)? == 0))
        {
            base = acts[pi].actual_start;
        } else if ss_from_early && acts[pi].status == Status::InProgress
            && acts[edge.succ].status == Status::NotStarted && edge.link == Link::Ss
            && ((actual_dates && remaining_lag(edge, false)? > 0) || (!retained && !actual_dates))
        {
            // The unelapsed portion starts at the data date, not at a later remaining-work start of the predecessor. Progress
            // since 2027-03-09 06:00 and resuming 04-05 06:00 on its four-day calendar, starts A1030 at the data date 2027-04-02
            // 08:00, not 04-05 08:00).
            base = Some(dd);
        } else if ss_from_early && acts[pi].status == Status::InProgress && acts[edge.succ].status == Status::NotStarted
            && edge.link == Link::Sf && !retained && !actual_dates
        {
            // Nightcalc: SF into a not-started successor under Progress Override counts from the data date too, not from a
            // predecessor's remaining start held past it (the 25.12 release: a reference case ZZ-CPP-H3S-PE P5B, SF 0 from P5A resuming Mon 16 Mar
            // 08:00: early Fri 13 Mar 17:00 at the data date, SAM 16 Mar; a reference case a reference case / A1280, a reference case; corpus and
            // fuzz: 5 such successors finish before the held start's bound, none at it). The Retained Logic rule below stays
            //.
            base = Some(dd);
        } else if ss_from_early && acts[pi].status == Status::InProgress && acts[edge.succ].status == Status::InProgress
            && !edge.link.to_start() && edge.link.from_start() && !retained && !actual_dates
        {
            // SF from an In Progress predecessor into an In Progress successor under Progress Override counts from the data date,
            // like the SS rule above (the 25.12 release public corpus a reference case, suspended and resuming 2026-11-17 after the data date
            base = Some(dd);
        }
        // An SF from a started predecessor whose remaining work is held past
        // the data date uses that delayed early start.
        // Not into an In Progress successor under Progress Override (the 25.12 release public corpus a reference case: A1030, suspended and resuming
        // 2026-11-17 after the data date 11-09, SF 8 into the In Progress A1050, which stays at the data date, early finish 11-09
        let po_started_succ = !retained && !actual_dates && acts[edge.succ].status == Status::InProgress;
        let delayed_sf = !edge.link.to_start() && !succ_done && !po_started_succ && acts[pi].status == Status::InProgress
            && match es[pi] {
                Some(t) => cals[acts[pi].cal].pos(t)? > cals[acts[pi].cal].pos(dd)?,
                None => false,
            };
        // A completed predecessor under Retained Logic keeps its retained early date for a not-started successor also when
        // lags count from actual starts (the 25.12 release a reference case: A1120 complete, SF 0 into the not
        // started A1130, early finish 2027-05-20 08:00 as with lags from early starts); into a started successor its
        // actual start stays (f-lp1-noloe q5-gss-start: completed A1040 SS 0 into the in-progress A1200 does not drive;
        // corl.py: SF 0 from a completed predecessor whose retained early start is past the data date holds the In Progress
        // successor's finish in 13 of 13, a reference case ZZ-CPP-H6S-PS P8S early 12 Mar 08:00-17:00 at P8C's 12 Mar 17:00, SAM 11 Mar;
        // a reference case, a reference case, a reference case / A1170, a reference case). Only SF 0: with a lag the In Progress successor stays
        // at its remaining start.
        let retained_date = retained && done && (acts[edge.succ].status == Status::NotStarted
            || (edge.link == Link::Sf && edge.lag == 0 && acts[edge.succ].status == Status::InProgress));
        if edge.link.from_start() && acts[pi].status != Status::NotStarted && !ss_from_early && !delayed_sf && !retained_date {
            if !succ_done {
                base = acts[pi].actual_start;
            } else if acts[pi].status == Status::InProgress {
                // Into a completed successor the base is where the remaining
                // work starts as a plain time: the data date or resume date,
                // not the next work time after it (seen: R12 A1060 at the
                // data date 00:00, not its predecessors' 08:00; Q15 A1030 at
                // A1010's resume date).
                // Calc4 r8: an SS link (lags counted from actual starts) into a completed successor holds it at the data date
                // itself, whatever the predecessor's remaining start (resume date or the next work time after a non-working data
                // predecessor): with lags from actual starts (sched_lag_early_start_flag N) 11 of 11 sit at the data date (a reference case
                // a reference case: Sunday 2020-01-12 08:00, SAM 01-13 07:00; a reference case SS 4 Sunday 11-22 08:00; a reference case resume
                // 02-17 but 02-05 00:00), with lags from early starts (flag Y) 47 of 51 follow the predecessor's early start (the
                // `ss_from_early` guard above). SF keeps the rule below.
                if edge.link == Link::Ss {
                    base = Some(dd);
                } else {
                let plain = acts[pi].resume.map_or(dd, |r| r.max(dd));
                // Only when that start is on the same day: across a non-working gap the completed successor takes the
                // remaining work's start (the 25.12 release a reference case: In Progress A1090 on a Mon-Thu calendar, data date Saturday
                // doubt: written from one corpus case, R12 and Q15 are the same-day cases that keep the plain time.
                if Some(cals[acts[pi].cal].next_start(plain)?) == es[pi] && es[pi].is_some_and(|t| t.date() == plain.date()) {
                    base = Some(plain);
                }
                }
            }
        }
        // The lag left after a suspension counts from the resume date when it has passed, else from the data date (taskfloat
        // cause 2; see `remaining_lag`). SS only: an SF keeps the predecessor's delayed early start, the Resume Date after the
        // data date (the 25.12 release a reference case S5: P5 suspended 12-03 after 32 h, resuming 12-14, SF 48: S5 finishes 12-15 17:00 = 12-14
        if !ss_from_early && acts[pi].status == Status::InProgress && acts[edge.succ].status == Status::NotStarted && edge.link.from_start() && edge.link.to_start()
            && edge.lag > 0 && acts[pi].suspend_at.is_some_and(|s| acts[pi].actual_start.is_some_and(|a| s > a))
        {
            base = Some(acts[pi].resume.filter(|r| *r <= dd).unwrap_or(dd));
        }
        // The same predecessor with lags from the early start: the lag left runs from the data date.
        if ss_from_early && acts[pi].status == Status::InProgress && acts[edge.succ].status == Status::NotStarted && edge.link == Link::Ss
            && edge.lag > 0 && acts[pi].suspended.is_none()
            && acts[pi].suspend_at.is_some_and(|s| acts[pi].actual_start.is_some_and(|a| s > a))
        {
            base = Some(dd);
        }
        // A completed predecessor suspended and resumed before it finished: the lag left counts from its Resume Date (see
        if retained && acts[pi].status == Status::Completed && acts[edge.succ].status == Status::NotStarted && edge.link.from_start() && edge.lag > 0
            && let Some((suspend, resume)) = acts[pi].done_suspend
            && acts[pi].actual_start.is_some_and(|a| suspend > a)
        {
            base = Some(resume);
        }
        let mut lag = remaining_lag(edge, false)?;
        // Nightcalc: from the retained date of a completed predecessor, with lags counted from actual starts, an SS / SF lag has
        // already run since that actual start: what is left of it counts (usually nothing). The 25.12 release fuzz fz-s1191833
        // (ss_from=N): start milestones ACT-0018 (SF 40 from completed 0008, retained 23 Aug 08:00) at 23 Aug 08:00, SAM 30 Aug;
        // ACT-0101 (SF 8, retained 24 Aug 22:00) at 25 Aug 08:00; 8 such milestone links and 5 tasks (a reference case, SS 24 from
        // completed A1000: 3 Sep 08:00 at the retained date) start before the retained date plus the whole lag, none needs it.
        if retained_date && !ss_from_early && edge.link.from_start() && edge.lag > 0 && done && acts[pi].done_suspend.is_none()
            && let Some(start) = acts[pi].actual_start
        {
            let cal = lag_cal(edge);
            let elapsed = (cal.pos(dd)? - cal.pos(start)?).max(0);
            lag = (edge.lag - elapsed).max(0);
        }
        let base = base.ok_or("Missing predecessor date")?;
        Ok(Some(lag_cal(edge).add(base, lag)?))
    }
}

/// Forward pass: an in-progress activity cannot start before its resume date.
pub(super) fn forward_resume(a: &Act<'_>, bs: &mut Vec<Dt>) {
    bs.extend(a.resume);
}

/// Forward pass: the bounds the predecessor links put on an activity.
pub(super) fn forward_link_bounds(
    m: &Model<'_>,
    i: usize,
    es: &[Option<Dt>],
    ef: &[Option<Dt>],
    bs: &mut Vec<Dt>,
    bf: &mut Vec<Dt>,
    ff_bounds: &mut Vec<Dt>,
) -> Result<()> {
    let Model { acts, preds, edges, .. } = m;
    let ctx = |e: String| format!("{}: {e}", acts[i].id);
    for &e in &preds[i] {
        let edge = &edges[e];
        if let Some(b) = m.pred_bound(edge, es, ef).map_err(ctx)? {
            if edge.link.to_start() { bs.push(b) } else {
                bf.push(b);
                if !edge.link.from_start() { ff_bounds.push(b); }
            }
        }
    }
    Ok(())
}

/// Backward pass: the caps the successor links put on an activity.
pub(super) fn backward_successor_bounds(
    m: &Model<'_>,
    i: usize,
    ls: &[Option<Dt>],
    lf: &[Option<Dt>],
    bs: &mut Vec<Dt>,
    bf: &mut Vec<Dt>,
) -> Result<()> {
    let Model { acts, succs, edges, options, .. } = m;
    let Options { retained, actual_dates, .. } = *options;
    let a = &acts[i];
    let ctx = |e: String| format!("{}: {e}", a.id);
    let loe = |i: usize| m.loe(i);
    let lag_cal = |e: &Edge| m.lag_cal(e);
    let remaining_lag = |e: &Edge, backward: bool| m.remaining_lag(e, backward);
    for &e in &succs[i] {
        let edge = &edges[e];
        let si = edge.succ;
        if loe(si) {
            continue;
        }
        // Progress Override: the mirror of the forward rule (seen: Q10 A1100,
        // whose FS links into in-progress A1140 and A1170 do not bind it).
        if !retained && !actual_dates && acts[si].status == Status::InProgress && edge.link.to_start() {
            continue;
        }
        // R10 late2 (the 25.12 release fuzz, Actual Dates, evidence run10-late2 fsnn.py: every not-started / In Progress predecessor of a
        // Finished successor with a Finish On or Start On date of its own): the Finished successor's actual date does not bound
        // it, its late dates stay at the constraint and its other successors. fz-s5703016 ACT-0205 (Task Dependent... Finish On
        // Fri, FS 16 into Finished ACT-0210, actual start 10 Aug 08:00): late finish Thu, where SAM
        // took the actual start less the lag (5 Aug 17:00) and 45 days of chain behind it moved; fz-s1190647 A1030 (Start On)
        // late finish 12 Apr, after its Finished successor's actual start 16 Mar. 2 of 2 such activities; the 15 others
        // with a Finished FS / SS successor and no such constraint keep the bound (13 at it or before it).
        if actual_dates && acts[si].status == Status::Completed && a.status != Status::Completed
            && a.has(constraints::Cstr::FinishOn).is_some()
        {
            // Bisect2: Finish On only. A Start On holder keeps the bound (fz-s8000728 A1020, In Progress, Start On, Finished SS 4
            // successor: late finish at the successor's bound, SAM 5 days later with the skip; fz-s1190647 A1030 matched without it).
            continue;
        }
        let base = if actual_dates && acts[si].status == Status::Completed {
            if edge.link.to_start() { acts[si].actual_start } else { acts[si].actual_finish }
        } else if actual_dates && acts[si].status == Status::InProgress && edge.link.to_start() {
            acts[si].actual_start
        } else if edge.link.to_start() { ls[si] } else { lf[si] };
        let Some(base) = base else { continue };
        // Under Actual Dates an In Progress activity's SS and SF successor links keep their whole lag in the backward pass (SF:
        // late start 12.25 h before its late finish on the lag calendar; under Retained Logic the elapsed lag is used, -rl).
        let lag = if actual_dates && (acts[si].status == Status::Completed || (acts[si].status == Status::InProgress && edge.link.to_start())
            || (a.status == Status::InProgress && acts[si].status == Status::NotStarted && edge.link.from_start())) {
            edge.lag
        } else { remaining_lag(edge, true).map_err(ctx)? };
        let b = lag_cal(edge).add(base, -lag).map_err(ctx)?;
        if edge.link.from_start() { bs.push(b) } else { bf.push(b) }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// PROGRESS-RESIDUAL (ACTIVITIES-012): Suspend and Resume, Expected Finish entry, Actual Duration.
// Entry checks and calendar arithmetic only; the calculation above already reads `resume_date` and
// `expected_finish`. SAM's own rules from the 22.12 release's help, not observed in the standard behaviour (BUILT.md lists
// what the end testing must confirm).
// ---------------------------------------------------------------------------------------------

/// Check the suspend and resume dates of an In Progress Task or Resource Dependent activity. The 25.12 release keeps both on a
/// activities in its exports, e.g. a reference case); SAM refused them.
pub fn validate_suspend_resume(a: &Activity, data_date: &str, suspend: Option<&str>, resume: Option<&str>) -> Result<()> {
    if suspend.is_none() && resume.is_none() {
        return Ok(());
    }
    if !matches!(a.activity_type.as_str(), "task_dependent" | "resource_dependent") {
        return Err("Suspend and Resume apply to Task Dependent and Resource Dependent activities only".into());
    }
    if a.status != "in_progress" {
        return Err("Suspend and Resume apply to an activity that is In Progress; a Not Started or Finished activity has none".into());
    }
    let start = date(a.actual_start.as_deref().ok_or("A started activity needs an Actual Start")?)?;
    let dd = date(data_date)?;
    let suspend = suspend.map(date).transpose()?;
    let resume = resume.map(date).transpose()?;
    // A suspended activity may have no Resume Date yet: The standard behaviour keeps one (the 25.12 release development case dd-suspension-02 A1050,
    // date as any In Progress activity's.
    if let Some(s) = suspend {
        if s < start {
            return Err("Suspend Date must not be before the Actual Start".into());
        }
        if s > dd {
            return Err("Suspend Date must not be after the Data Date".into());
        }
    }
    if let Some(r) = resume {
        if r <= start {
            return Err("Resume Date must be after the Actual Start".into());
        }
        if suspend.is_some_and(|s| r <= s) {
            return Err("Resume Date must be after the Suspend Date".into());
        }
    }
    Ok(())
}

/// Expected Finish entry: Task or Resource Dependent activities that are not Finished; never before the Actual Start.
pub fn validate_expected_finish_entry(a: &Activity, expected: Option<&str>) -> Result<()> {
    let Some(text) = expected else { return Ok(()) };
    if !matches!(a.activity_type.as_str(), "task_dependent" | "resource_dependent") {
        return Err("Expected Finish applies to Task Dependent and Resource Dependent activities only; milestones, Level of Effort and WBS Summary activities take their dates from other rules".into());
    }
    if a.status == "completed" {
        return Err("A Finished activity has no Expected Finish: it already has an Actual Finish".into());
    }
    let x = date(text)?;
    if let Some(start) = a.actual_start.as_deref() {
        if x < date(start)? {
            return Err("Expected Finish must not be before the Actual Start".into());
        }
    }
    Ok(())
}

/// Working minutes on `calendar` from `from` to `to` ("YYYY-MM-DD HH:MM"), the Actual Duration of an
/// activity started at `from` and measured to `to` (its Actual Finish, or the Data Date while it runs).
pub fn actual_duration_minutes(calendar: &sam_domain::schedule::Calendar, from: &str, to: &str) -> Result<i64> {
    let (a, b) = (date(from)?, date(to)?);
    if b < a {
        return Err("Actual Duration is measured forward from the Actual Start".into());
    }
    let days = usize::try_from((b - a).num_days()).map_err(|_| "Duration out of range")? + 40;
    if days > 80_000 {
        return Err("Duration exceeds the calculation horizon".into());
    }
    let cal = CompatCalendar::new(calendar, a.date() - chrono::Duration::days(7), days + 7)?;
    Ok(cal.pos(b)? - cal.pos(a)?)
}

/// Reset hook: progress that is not In Progress keeps neither suspend nor resume dates.
pub fn clear_resume_unless_in_progress(a: &mut Activity) {
    if a.status != "in_progress" {
        a.suspend_date = None;
        a.resume_date = None;
    }
}
