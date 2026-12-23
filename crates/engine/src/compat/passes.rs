//! The forward and backward passes. Each loop calls the feature's hook at the point the rules need it:
//! `progress` (links and resume), `external`, `constraints`, `expected_finish`, `float` and `loe_wbs`.
//! A feature bundle edits its hook's file, not this loop.
use super::*;

pub(super) fn forward(m: &Model<'_>, d: &mut Dates) -> Result<()> {
    // Forward pass (LOE activities never drive their successors; WBS
    // summaries take their dates from their WBS at the end).
    for &i in &m.order {
        forward_one(m, d, i, None)?;
    }
    loe_wbs::forward(m, d)
}

/// One activity's forward placement from its predecessors' current dates. `extra_start` is one more
/// start bound: Level Resources (level.rs) delays an activity to where its resources are free with it.
pub(super) fn forward_one(m: &Model<'_>, d: &mut Dates, i: usize, extra_start: Option<Dt>) -> Result<()> {
    let Model { acts, cals, windows, options, .. } = m;
    let Options { retained, .. } = *options;
    {
        let a = &acts[i];
        if matches!(a.kind, Kind::LevelOfEffort | Kind::WbsSummary) || a.voided() {
            return Ok(());
        }
        let cal = &cals[a.cal];
        let ctx = |e: String| format!("{}: {e}", a.id);
        let window = &windows[a.project];
        let (dd, s0) = (window.data_date, window.start);
        let mut dur = a.remaining;
        let mut bs = vec![if a.status == Status::NotStarted { s0 } else { dd }];
        let mut bf = vec![];
        let mut ff_bounds = vec![];
        progress::forward_resume(a, &mut bs);
        external::forward_start_bounds(m, i, &mut bs);
        constraints::forward_bounds(a, cal, &mut bs, &mut bf)?;
        // Calc4 r8: the start bound before the links (data date, resume, constraints), see `finish_linked` below.
        let bs_before_links = bs.iter().copied().max();
        progress::forward_link_bounds(m, i, &d.es, &d.ef, &mut bs, &mut bf, &mut ff_bounds)?;
        bs.extend(extra_start);
        let all = || bs.iter().chain(&bf).copied().max().unwrap_or(dd);
        let mut rd_mandatory = false;
        // Rdalap: an Expected Finish placement from a Mandatory Start (below) is the mandatory placement itself.
        let mut rd_ef_placed = false;
        let (start, finish) = match (a.status, a.kind) {
            (Status::Completed, _) if retained => (Some(all()), Some(all())),
            (Status::Completed, _) => (None, None),
            (_, Kind::FinishMilestone) => {
                let t = cal.finish_after(all()).map_err(ctx)?;
                (Some(t), Some(t))
            }
            (_, Kind::StartMilestone) => {
                let t = cal.next_start(all()).map_err(ctx)?;
                (Some(t), Some(t))
            }
            (_, Kind::ResourceDependent) => {
                // RD-1: each driving assignment starts at its resource calendar's next working time and works its
                // remaining minutes there; a finish-side link holds its finish. The activity spans them all.
                let early_start = bs.iter().copied().max().unwrap_or(dd);
                let finish_bound = bf.iter().copied().max();
                let (assignments, span, overridden) =
                    resource_dependent::forward_windows(m, a, early_start, finish_bound, s0).map_err(ctx)?;
                rd_mandatory = overridden;
                d.rd_early.insert(i, assignments);
                // An In Progress activity whose assignments have no remaining units finishes at its early start.
                let (start, finish) = match span {
                    Some(v) => v,
                    None => {
                        let t = match resource_dependent::zero_duration_start(m, a, early_start).map_err(ctx)? {
                            Some(t) => t,
                            None => cal.next_start(early_start).map_err(ctx)?,
                        };
                        (t, t)
                    }
                };
                // Remaining duration is the activity calendar's working time inside the span.
                //.
                let own = assignments_span(&a.rd, &d.rd_early[&i]);
                let (own_start, own_finish) = own.filter(|_| a.rd.iter().all(|row| row.lag_minutes() == 0)).unwrap_or((start, finish));
                dur = (cal.pos(own_finish)? - cal.pos(own_start)?).max(0);
                (Some(start), Some(finish))
            }
            _ => {
                let early_start = bs.iter().copied().max().unwrap_or(dd);
                // Rdalap: a not-started Resource Dependent activity placed by its Expected Finish that
                // has a Mandatory Start works its assignments from the Mandatory Start, whatever its logic: each from the first
                // time both calendars work to its crew's last finish before the Expected Finish, and the activity's early dates
                // span them (a reference case a reference case: Mandatory Start Fri, two Monday-Thursday crews, Expected Finish
                // Sat: early Mon to Thu, remaining 46.5 h; SAM placed the Expected Finish
                // window from the logic start Tue and then moved it whole to the Mandatory Start,: traced with
                // corpus activities of this shape as the standard behaviour does (msef.py -act -after; SAM matched none); the others start right and
                // end where ends a crew past the Expected Finish.
                let rd_ef_mandatory = (a.status == Status::NotStarted && !a.rd.is_empty() && a.expect.is_some())
.then(|| constraints::mandatory_start_early(a))
.flatten()
.map(|ms| ms.max(a.has(constraints::Cstr::StartOnOrAfter).flatten().map_or(s0, |c| c.max(s0))))
                    // An Expected Finish before the Mandatory Start is not used.
.filter(|from| a.expect.is_some_and(|x| x > *from));
                let mut start = cal.next_start(rd_ef_mandatory.unwrap_or(early_start)).map_err(ctx)?;
                let dd_start = cal.next_start(dd).map_err(ctx)?;
                expected_finish::remaining_from_expected(a, cal, start, dd_start, &mut dur)?;
                // Calc4 r8: an In Progress task whose Expected Finish has passed keeps its remaining duration when a finish-side
                // link (FF or SF predecessor that is not a Level of Effort) ties its finish and no link moves its start past the
                // Expected Finish in use and before the remaining start): 12 of 14 with such a link keep the input remaining
                // (a reference case a reference case: Expected Finish 14 Dec, data date Wed 16 Dec 08:00, 27 h kept, early finish Mon 21 Dec 15:30;
                // a reference case / A1250, a reference case / a reference case SF, a reference case, a reference case, a reference case / A1230, a reference case,
                // a reference case, a reference case, a reference case, a reference case), against 0 of 44 without one (they leave 0). The two
                // that still leave 0: a reference case (the FF predecessor is a Level of Effort) and a reference case (an FS predecessor
                // moves its start past the data date).
                if a.status == Status::InProgress && a.kind == Kind::Task && a.expect.is_some() && dur == 0 && a.remaining > 0 {
                    let finish_linked = m.preds[i].iter().any(|&e| {
                        let ed = &m.edges[e];
                        !ed.link.to_start()
                            // End pass r8: an FF ties at any lag and predecessor status (a reference case FF 4 h from a completed one, A1250 FF 24 h from
                            // a not started one, a reference case); an SF only with lag 0 or less from a predecessor that is not completed (a reference case
                            // A1050 SF 0 from a not started one; hds-ef-past-c-notstarted / -target SF 8 h and hds-ef-past-sf-lag0 SF 0 from a
                            // completed one: The standard behaviour leaves 0).
                            && (!matches!(ed.link, Link::Sf) || (ed.lag <= 0 && acts[ed.pred].status != Status::Completed))
                            && !matches!(acts[ed.pred].kind, Kind::LevelOfEffort | Kind::WbsSummary)
                    });
                    if finish_linked && bs_before_links.is_none_or(|b| early_start <= b) {
                        dur = a.remaining;
                    }
                }
                let mut finish = if dur > 0 { cal.finish(cal.pos(start)? + dur)? } else { start };
                // assignments place the activity by their import windows (`resource_dependent::expected_passed_rows`).
                d.rd_early.remove(&i);
                let mut rd_rows_placed = false;
                // Calc2 r8: with a Mandatory Start, an Expected Finish at or before it is not used either: the assignments work
                // their import windows from the Mandatory Start (the first time both calendars work there), whatever the logic.
                // earlier Expected Finish): a reference case a reference case (Mandatory Start Mon 6 Jul 07:00, Expected Finish Thu 2 Jul 17:30):
                // R1 8 h and R2 7.5 h from 6 Jul 07:00, late 24 Jun 09:00 to 17:30 from the must-finish-by, where SAM left the
                // activity a point at 07:00 and its late finish at the Expected Finish; a reference case a reference case, a reference case a reference case,
                // a reference case a reference case (crew from 08:00): 6 of 7 activities with units start at the Mandatory Start; a reference case /
                // a reference case a reference case (an FF -8 predecessor) a day later, unexplained.
                let ms_passed = (a.status == Status::NotStarted && a.expect_used && !a.rd.is_empty())
.then(|| constraints::mandatory_start_early(a))
.flatten()
.filter(|ms| a.expect.is_some_and(|x| x <= *ms));
                // Trace9 (r12, the 25.12 release a reference case a reference case, In Progress, Expected Finish Thu 7 May 17:00 before the FF 0 bound Fri 8 May
                // 08:00, rows R1 29 h and R2 29 h left): starts both Mon 4 May 11:00 (remaining 35 h, rows 29 / 14.5 units), SAM
                // stretched the rows to the Expected Finish from the data date (79 h, 63 / 34.5 units). An In Progress one with a
                // finish-side bound past its Expected Finish is held like the Not Started ones. UNCERTAIN: one activity.
                let ip_bound_past_expect = a.status == Status::InProgress && a.expect_used && !a.rd.is_empty()
                    && a.expect.is_some_and(|x| bf.iter().copied().max().is_some_and(|bound| bound > x));
                if (a.status == Status::NotStarted || ip_bound_past_expect) && a.expect_used && rd_ef_mandatory.is_none() && !a.rd.is_empty()
                    && (constraints::mandatory_start_early(a).is_none() || ms_passed.is_some())
                    && let Some(x) = a.expect
                    // Calc2 r8: so is an Expected Finish before a finish-side bound (FF, SF predecessor): the assignments work their
                    // efbound.py): 6 of 6 such not-started activities (a reference case / a reference case a reference case, Expected Finish Fri 5 Feb 17:00,
                    // FF bound Thu 25 Feb 12:00; a reference case / a reference case X7; a reference case a reference case; a reference case a reference case).
                    && let Some((rows, (s, f))) = resource_dependent::expected_passed_rows(m, a, ms_passed.unwrap_or(start),
                        if ms_passed.is_none() && bf.iter().copied().max().is_some_and(|bound| bound > x) { x.min(start) } else { x }).map_err(ctx)?
                {
                    // Calc2 r8: a finish-side bound past the assignments holds them (`expected_passed_hold`).
                    let (rows, (s, f)) = match bf.iter().copied().max().filter(|bound| *bound > f && ms_passed.is_none()) {
                        Some(bound) => resource_dependent::expected_passed_hold(m, a, &rows, bound).map_err(ctx)?.unwrap_or((rows, (s, f))),
                        None => (rows, (s, f)),
                    };
                    (start, finish) = (s, f);
                    dur = (cal.pos(f)? - cal.pos(s)?).max(0);
                    d.rd_early.insert(i, rows);
                    rd_rows_placed = true;
                    if ms_passed.is_some() {
                        rd_ef_placed = true;
                    }
                }
                // RD-EF: a Resource Dependent activity placed by its Expected Finish works each driving assignment's
                // resource-calendar time up to the Expected Finish from the first time both calendars work; its remaining
                // duration is the activity calendar's working time to the assignments' end (resource_dependent::
                // 19:00, remaining 32 h, not 40 h).
                d.rd_expected.remove(&i);
                if let Some(x) = a.expect.filter(|_| !a.rd.is_empty() && dur > 0 && !rd_rows_placed) {
                    let rows = resource_dependent::expected_lengths(m, a, start, x).map_err(ctx)?;
                    if let Some((s, f)) = resource_dependent::expected_forward(m, a, &rows, start).map_err(ctx)? {
                        // an Expected Finish in use: early start = the earliest assignment's
                        // restart for 249 of 252; a reference case a reference case (In Progress, data date Fri 12 Jun, its crew off 12 and 15
                        // Jun): Tue 16 Jun 07:00, remaining 50 h, where SAM started it Mon 15 Jun 07:00 (60 h; 42 such
                        // activities differed in t9c06).
                        start = s;
                        if rd_ef_mandatory.is_some() {
                            rd_ef_placed = true;
                        }
                        dur = (cal.pos(f)? - cal.pos(start)?).max(0);
                        finish = f;
                        d.rd_expected.insert(i, rows);
                    }
                }
                // An In Progress task whose Expected Finish has passed (no remaining duration left from it) finishes at its
                // Retained Logic): A1030 in progress, Expected Finish Thu 11 Mar 17:00 before the data date Mon 15 Mar 08:00, SF
                // 8 from the not-started A1020 (bound 03-15 17:00): early dates 03-15 08:00, remaining 0; -target, -no-sf,
                let expected_passed = a.status == Status::InProgress && a.expect.is_some() && dur == 0;
                if !rd_ef_placed && !rd_rows_placed && !expected_passed && let Some(bound) = bf.iter().copied().max() {
                    let f = cal.finish_after(bound).map_err(ctx)?;
                    if (cal.pos(f)?, f) > (cal.pos(finish)?, finish) {
                        let mut restored = dur;
                        expected_finish::restore_original_on_driving_ff(a, &ff_bounds, bound, &mut restored);
                        // Nightcalc R27: a driving SF link restores it too while the Expected Finish still leaves remaining work from
                        // the start: The 25.12 release a reference case / a reference case X6 (Expected Finish Wed, SF 72 h from the standard behaviour, bound Mon
                        // 07:00): 8 h, to (SAM kept the 27.5 h from the data date and started it
                        // 13:00). Corpus: the not-started tasks with an SF predecessor that release gives
                        // their original duration; one whose Expected Finish has passed from
                        // its start keeps 0, so a duration of 0 is not restored.
                        if dur > 0 && a.status == Status::NotStarted && a.expect.is_some() && !ff_bounds.contains(&bound) {
                            restored = a.original;
                        }
                        // Rdip: so does an In Progress task with an Expected Finish still ahead when an SF link drives its finish
                        // past it: its input remaining duration, started back from the bound (as the FF case, `restore_original_on_driving_ff`).
                        // starting Sat): remaining 13 h, Thu to Mon, where SAM stretched it to 84 h from
                        // the data date. Two files, one activity.
                        if dur > 0 && a.status == Status::InProgress && a.kind == Kind::Task && a.rd.is_empty() && a.expect.is_some()
                            && !ff_bounds.contains(&bound)
                        {
                            restored = a.remaining;
                        }
                        let s = if restored > 0 { cal.start(cal.pos(f)? - restored)? } else { f };
                        // a reference case: the expected finish placement stays when the restored one would start
                        // before the start-side bound.
                        if !expected_finish::keeps_expected_placement(a, dur, restored, cal.pos(s)?, cal.pos(start)?) {
                            (start, finish, dur) = (s, f, restored);
                            // A task with no remaining work held by a finish link sits at the start of the next work: The 19.12 release
                            // 17:00) at 03-23 07:00; the 25.12 release does the same for a not-started zero-duration task
                            // day 07:00; -lunch: 13:00 after a 12:00 bound; mid-period bounds are already working times,
                            // hds-zdff-neg-lag, and a finish milestone keeps the end of the period, hds-zdff-finmile). Calc6.
                            if matches!(a.status, Status::InProgress | Status::NotStarted) && dur == 0 {
                                start = cal.next_start(f).map_err(ctx)?;
                                finish = start;
                            }
                        }
                    }
                }
                (Some(start), Some(finish))
            }
        };
        // A Mandatory Start with an Expected Finish works from the mandatory start to the expected finish (calcC, the 25.12 release
        // a reference case N4: 8 h).
        if a.kind != Kind::ResourceDependent && a.status == Status::NotStarted && a.rd.is_empty() && let Some(x) = a.expect
            && let Some(ms) = constraints::mandatory_start_early(a)
        {
            let floor = a.has(constraints::Cstr::StartOnOrAfter).flatten().map_or(s0, |c| c.max(s0));
            let t = cal.next_start(ms.max(floor)).map_err(ctx)?;
            dur = (cal.pos(x)? - cal.pos(t)?).max(0);
        }
        let placed = if a.kind == Kind::ResourceDependent || rd_ef_placed {
            (start, finish)
        } else {
            match constraints::forward_mandatory(a, cal, s0, dur, start, finish)? {
                constraints::Placed::Early(t) => (Some(t), Some(t)),
                constraints::Placed::Dates(start, finish) => (start, finish),
            }
        };
        d.mandatory_override[i] = if a.kind == Kind::ResourceDependent { rd_mandatory } else { rd_ef_placed || placed != (start, finish) };
        (d.es[i], d.ef[i]) = placed;
        d.rem[i] = dur;
    }
    Ok(())
}

fn assignments_span(rows: &[resource_dependent::RdRow], windows: &[Option<resource_dependent::Window>]) -> Option<(Dt, Dt)> {
    let _ = rows;
    windows.iter().flatten().fold(None, |span, &(s, f)| Some(span.map_or((s, f), |(a, b): (Dt, Dt)| (a.min(s), b.max(f)))))
}

pub(super) fn backward(m: &Model<'_>, d: &mut Dates, fin: &float::Finishes) -> Result<()> {
    // Backward pass. Every activity's late finish is capped at the project's.
    for &i in m.order.iter().rev() {
        backward_one(m, d, &fin.late_bounds, i, None)?;
    }
    loe_wbs::backward(m, d, &fin.late_bounds)
}

/// One activity's backward placement from its successors' current late dates. `extra_finish` is one more
/// finish bound: Level Resources with "Preserve scheduled early and late dates" off places the late dates
/// backward where the resources are free (level.rs).
pub(super) fn backward_one(m: &Model<'_>, d: &mut Dates, late_bounds: &[Dt], i: usize, extra_finish: Option<Dt>) -> Result<()> {
    let Model { acts, cals, windows, options, .. } = m;
    let Options { retained, .. } = *options;
    {
        let a = &acts[i];
        if matches!(a.kind, Kind::LevelOfEffort | Kind::WbsSummary) || a.voided() {
            return Ok(());
        }
        let cal = &cals[a.cal];
        let ctx = |e: String| format!("{}: {e}", a.id);
        let late_bound = late_bounds[a.project];
        let mfb = windows[a.project].deadline;
        let dur = d.rem[i];
        // Calc r8: a not-started activity placed by its Expected Finish whose only constraint is a Mandatory Start.
        let mandatory_start_expected = a.kind != Kind::ResourceDependent && a.status == Status::NotStarted
            && d.rd_expected.contains_key(&i)
            && matches!(a.constraints.as_slice(), [(constraints::Cstr::MandatoryStart, Some(_))])
            && d.es[i].is_some() && d.ef[i].is_some();
        let mut bf = vec![late_bound];
        let mut bs = vec![];
        progress::backward_successor_bounds(m, i, &d.ls, &d.lf, &mut bs, &mut bf)?;
        external::backward_closed_windows(m, i, &mut bf);
        let start_link_bound = bs.iter().copied().min();
        let finish_link_bound = bf.iter().skip(1).copied().min();
        float::open_ended_bound(m, i, &d.ef, &mut bf);
        external::backward_late_finish_cap(a, &mut bf);
        bf.extend(extra_finish);
        // Run8-lev: a not-started Resource Dependent activity's start constraints are held as finish bounds, the date plus its
        // early span on its own calendar (`constraints::backward_bounds`).
        let rd_span = match (a.kind, a.status, d.es[i], d.ef[i]) {
            (Kind::ResourceDependent, Status::NotStarted, Some(es), Some(ef)) => Some((cal.pos(ef)? - cal.pos(es)?).max(0)),
            _ => None,
        };
        constraints::backward_bounds(a, cal, dur, rd_span, &mut bs, &mut bf)?;
        let all = || bf.iter().chain(&bs).copied().min().unwrap_or(late_bound);
        // Run8-lev: a completed Resource Dependent activity's start-side bounds (SS, SF successors) hold its assignments' starts,
        // so they reach its late date its longest assignment lag later, in clock hours: The 25.12 release under Retained Logic,
        // fz-s9748898 A1580 (RES3 lag 8 h, SS 0 into A1640, bound Tue 28 Sep 08:16): late 28 Sep 16:16; A1270 / A1360 / A1040
        // (lag 24 h) a day after their SS / SF bound (A1360 Sat 9 Oct 14:00 beside its weekday calendars); fz-s5511811 A1370
        // the one left (fz-s5511811 A1160) fits neither rule.
        // (`a.rd`, not the kind: a completed Fixed Duration RD activity is placed as a Task, `window_mode`; fz-s9748898 A1580,
        // fz-s5511811 A1490, measure E3.)
        let completed_lag = if !a.rd.is_empty() && a.status == Status::Completed {
            a.rd.iter().map(|row| row.lag_minutes()).max().unwrap_or(0).max(0)
        } else { 0 };
        let completed_late = || -> Dt {
            if completed_lag == 0 {
                return all();
            }
            let held = bs.iter().map(|t| *t + chrono::Duration::minutes(completed_lag));
            bf.iter().copied().chain(held).min().unwrap_or(late_bound)
        };
        let mut rows_late_from_ms: Option<Dt> = None;
        let mut ms_start: Option<Dt> = None;
        let (start, finish) = match (a.status, a.kind) {
            (Status::Completed, _) if retained => (Some(completed_late()), Some(completed_late())),
            (Status::Completed, _) => (None, None),
            (_, Kind::FinishMilestone) => {
                let t = cal.prev_finish(all()).map_err(ctx)?;
                (Some(t), Some(t))
            }
            (_, Kind::StartMilestone) => {
                let t = cal.start_before(all()).map_err(ctx)?;
                (Some(t), Some(t))
            }
            (_, Kind::ResourceDependent) => {
                // RD-1: each driving assignment finishes at its resource calendar's last working time before the late
                // finish and starts its remaining minutes earlier; a start-side link holds its start.
                let late_finish = bf.iter().copied().min().unwrap_or(late_bound);
                let start_bound = bs.iter().copied().min();
                // Rdalap: a not-started activity whose only constraint is a Mandatory Start ends its late
                // dates at the date plus its early duration on its own calendar, whatever its successors, and each driving
                // assignment works its window backward from there (cpp-cpm-engine probe lc2: a Mon-Sat activity, crew Mon-Thu
                // 07:00-17:30 and Fri 07:00-11:00 with Wed 10 Mar off, Mandatory Start Wed 08:00, early Thu 07:00 to Fri 11:00 = 11 h:
                // late finish Thu 11 Mar 11:00, late start Tue 9 Mar 07:00, float -21, where the dates started at the Mandatory
                // Start; also mm1, mm2, mt1, mw1). A Python model matches 99 of 121 such activities in the corpus and none that
                // SAM already matched is lost. Two constraints keep the rule below.
                let mandatory_start_finish = match (a.status, a.constraints.as_slice(), d.es[i], d.ef[i]) {
                    (Status::NotStarted, [(constraints::Cstr::MandatoryStart, Some(date))], Some(es), Some(ef)) => {
                        let span = (cal.pos(ef)? - cal.pos(es)?).max(0);
                        // Finish By date, none with a late finish after it, 10 at it): the project's must-finish-by date caps
                        // the date's placement, whatever the successors (a reference case / a reference case a reference case: Mandatory Start Mon 7 Dec
                        // 07:00, Must Finish By Fri 4 Dec 17:00: late finish Fri 4 Dec 17:00, float -40, where SAM ended at 10 Dec
                        // 16:00; a reference case a reference case / A1550 / A1580 the same, A1550 at the crew's Fri 28 Aug 11:00).
                        let finish = cal.add(*date, span).map_err(ctx)?;
                        Some((mfb.filter(|deadline| *deadline < finish).unwrap_or(finish), None))
                    }
                    // Calc r8: the same beside a second constraint that bounds the finish (Finish On or Before, Finish On: the
                    // a reference case (Mandatory Start Wed 7 Oct 08:00, Finish On or Before Sat 10 Oct 16:00, early span 11 h): late
                    // Tue 6 Oct 07:00 to Thu 8 Oct 11:00, where SAM placed the assignment from the Mandatory Start; a reference case a reference case
                    // A1550 (Fri 15 Jan 11:00), a reference case a reference case, a reference case a reference case; zero-duration ones end at the earlier
                    // date (a reference case a reference case: Finish On or Before Sun 11 Oct 18:00, the crew's Fri 9 Oct 11:00; a reference case a reference case
                    // A1610 Start On or Before Tue 15 Dec 06:00: Mon 14 Dec 17:30).
                    (Status::NotStarted, [(k1, Some(d1)), (k2, Some(d2))], Some(es), Some(ef))
                        if (*k1 == constraints::Cstr::MandatoryStart || *k2 == constraints::Cstr::MandatoryStart)
                            && matches!(if *k1 == constraints::Cstr::MandatoryStart { k2 } else { k1 },
                                constraints::Cstr::FinishOnOrBefore | constraints::Cstr::FinishOn | constraints::Cstr::StartOnOrBefore) =>
                    {
                        let (ms, (other, date)) = if *k1 == constraints::Cstr::MandatoryStart { (*d1, (*k2, *d2)) } else { (*d2, (*k1, *d1)) };
                        let span = (cal.pos(ef)? - cal.pos(es)?).max(0);
                        let finish = cal.add(ms, span).map_err(ctx)?;
                        if other == constraints::Cstr::StartOnOrBefore {
                            // 08:00 on a day the crew is off and the activity calendar works, so the early start is the crew's own
                            // form (Tue 07:00, the row 08:00); Start On or Before Wed 23 Dec / 3 Mar 08:00): The standard late start is the
                            // crew's first start of that day, Wed 07:00 to 11:00, where SAM held the row at 08:00 to 12:00. The three
                            // probe twins with the crew working on the Mandatory Start day keep 08:00 in both.
                            // Corpus (evidence run10-trace3 scan4.py, the 25.12 release cx25 + fuzzin + lev-all, not-started RD activities with
                            // a Mandatory Start and a Start On or Before): the crew off on the Mandatory Start day and the date a working
                            // minute of the activity calendar: these two only (a reference case, a reference case, a reference case have dates
                            // outside the activity calendar and keep their rule); a one-assignment activity only.
                            let date = match a.rd.as_slice() {
                                [row] if cal.next_start(date).map_err(ctx)? == date && cal.next_start(ms).map_err(ctx)?.date() == ms.date() => {
                                    let rc = &m.cals[row.cal.ok_or_else(|| "Missing driving resource calendar".to_string()).map_err(ctx)?];
                                    let crew_off = rc.next_start(ms).map_err(ctx)?.date() != ms.date();
                                    let day_start = date.date().and_hms_opt(0, 0, 0).unwrap_or(date);
                                    match rc.next_start(day_start) {
                                        Ok(first) if crew_off && first < date && first.date() == date.date() => first,
                                        _ => date,
                                    }
                                }
                                _ => date,
                            };
                            Some((mfb.filter(|deadline| *deadline < finish).unwrap_or(finish), Some(date)))
                        } else {
                            Some((mfb.filter(|deadline| *deadline < finish.min(date)).unwrap_or(finish.min(date)), None))
                        }
                    }
                    _ => None,
                };
                let (assignments, span) = match mandatory_start_finish {
                    Some((finish, start_cap)) => resource_dependent::backward_windows(m, a, finish, start_cap).map_err(ctx)?,
                    None => match resource_dependent::mandatory_late_windows(m, a, mfb).map_err(ctx)? {
                        Some(placed) => placed,
                        None => resource_dependent::backward_windows(m, a, late_finish, start_bound).map_err(ctx)?,
                    },
                };
                d.rd_late.insert(i, assignments);
                let (mut start, finish) = match span {
                    Some(v) => v,
                    None => {
                        let t = cal.prev_finish(late_finish).map_err(ctx)?;
                        (t, t)
                    }
                };
                // Calc2 r8: a started assignment with no remaining units that starts its late dates earlier starts the activity's.
                if let Some(t) = resource_dependent::spent_late_start(m, a, d.es[i].zip(d.ef[i]), finish).map_err(ctx)?
                    && t < start
                {
                    start = t;
                }
                (Some(start), Some(finish))
            }
            // late dates from them too (`resource_dependent::expected_passed_late`).
            // Trace9: an In Progress one placed by the same route (its finish bound past its Expected
            // Finish, `ip_bound_past_expect` above) takes its late dates from it too, the rows ending at the crew's previous finish.
            _ if a.kind == Kind::Task && (a.status == Status::NotStarted || (a.status == Status::InProgress && a.expect.is_some()))
                && !a.rd.is_empty() && d.rd_early.contains_key(&i) => {
                let mut late_finish = bf.iter().copied().min().unwrap_or(late_bound);
                let mut start_bound = bs.iter().copied().min();
                // R10 rdlate (the 25.12 release a reference case a reference case: Mandatory Start Tue 28 Jul 07:00 as the only constraint, Expected Finish
                // already passed, R1 Monday-Saturday crew with Mon 27 Jul off, 24 h): the late finish is the Mandatory Start plus the
                // remaining duration (Thu 30 Jul 15:00, as `backward_mandatory` gives), the assignment works back from it on its own
                // calendar (late Sat 25 Jul 15:00 to 30 Jul 15:00), and the activity's late start is that start where it is before
                // the Mandatory Start's own placement; SAM wrote the Mandatory Start and ended the row at the successor's bound.
                if let [(constraints::Cstr::MandatoryStart, Some(date))] = a.constraints.as_slice() && dur > 0 {
                    let t = cal.next_start(*date).map_err(ctx)?;
                    let mut f = cal.finish(cal.pos(t)? + dur).map_err(ctx)?;
                    if let Some(deadline) = mfb.filter(|deadline| *deadline < f) {
                        f = cal.prev_finish(deadline).map_err(ctx)?;
                    }
                    late_finish = f;
                    start_bound = None;
                    ms_start = Some(t);
                }
                let (assignments, span) = resource_dependent::expected_passed_late(m, a, late_finish, start_bound).map_err(ctx)?;
                d.rd_late.insert(i, assignments);
                match span {
                    Some((start, finish)) if ms_start.is_some() => {
                        rows_late_from_ms = ms_start.filter(|t| start < *t).map(|_| start);
                        (Some(start), Some(finish))
                    }
                    Some((start, finish)) => (Some(start), Some(finish)),
                    None => {
                        let t = cal.prev_finish(late_finish).map_err(ctx)?;
                        (Some(t), Some(t))
                    }
                }
            }
            // RD-EF: each driving assignment ends at the last time both calendars work before the late finish and starts
            // the finish milestone's Fri 29 Jan 17:00; a reference case late start Tue 26 Jan 07:30).
            _ if d.rd_expected.contains_key(&i) => {
                let late_finish = bf.iter().copied().min().unwrap_or(late_bound);
                let start_bound = bs.iter().copied().min();
                // Rdalap: with a Mandatory Start as its only constraint the late dates end at the date plus the early span, as
                // for the assignment placement above (a reference case a reference case: Fri + 46.5 h = Mon; the
                // crews' late starts Mon and Tue, float -37).
                let (late_finish, start_bound) = match (a.status, a.constraints.as_slice(), d.es[i], d.ef[i]) {
                    (Status::NotStarted, [(constraints::Cstr::MandatoryStart, Some(date))], Some(es), Some(ef)) => {
                        let span = (cal.pos(ef)? - cal.pos(es)?).max(0);
                        (cal.add(*date, span).map_err(ctx)?, None)
                    }
                    _ => (late_finish, start_bound),
                };
                // Calc r8: there each assignment ends at its own crew's last finish, the project's must-finish-by capping the
                // date's placement, and the activity's late dates are the assignments' span (`expected_mandatory_late`).
                if mandatory_start_expected {
                    let cap = mfb.filter(|deadline| *deadline < late_finish).unwrap_or(late_finish);
                    let (windows, span) = resource_dependent::expected_mandatory_late(m, a, &d.rd_expected[&i], cap).map_err(ctx)?;
                    d.rd_late.insert(i, windows);
                    if let Some((start, finish)) = span {
                        d.ls[i] = Some(start);
                        d.lf[i] = Some(finish);
                        return Ok(());
                    }
                }
                match resource_dependent::expected_backward(m, a, &d.rd_expected[&i], late_finish, start_bound).map_err(ctx)? {
                    Some((start, finish)) => (Some(start), Some(finish)),
                    None => {
                        let t = cal.prev_finish(late_finish).map_err(ctx)?;
                        (Some(t), Some(t))
                    }
                }
            }
            _ => {
                let late_finish = bf.iter().copied().min().unwrap_or(late_bound);
                let mut finish = cal.prev_finish(late_finish).map_err(ctx)?;
                let mut start = if dur > 0 { cal.start(cal.pos(finish)? - dur)? } else { finish };
                if let Some(bound) = bs.iter().copied().min() {
                    // Zero remaining work takes the finish-side boundary at
                    // a calendar break.
                    let t = if dur == 0 { cal.prev_finish(bound) } else { cal.start_before(bound) }.map_err(ctx)?;
                    let start_position = cal.pos(start)?;
                    let bound_position = cal.pos(t)?;
                    // GEN5-03 A1010: when both links cap the same working
                    // minute, the finish link keeps the working start. A
                    // strictly earlier start bound still drives (A1030).
                    // Calc6: a start bound from an SS successor with a negative lag (an end-of-day time) wins the
                    // minute, late start Thu 11 Mar 17:00, also with the two TASKPRED rows swapped.
                    let both_links_cap_one_minute = a.status == Status::NotStarted
                        && dur > 0
                        && start_link_bound == Some(bound)
                        && finish_link_bound == Some(late_finish)
                        && bound_position == start_position;
                    // The lunch tie below holds with Retained Logic off too (a reference case is Progress Override, retained N: the tie never
                    // applied there and L10X stayed at 12:00, release 13:00; the whole tie needs no retained flag for an unstarted
                    let lunch_tie = both_links_cap_one_minute && negative_ss_bound(m, d, i, bound)? && t.date() == start.date() && start > t;
                    let tied_link_bounds = lunch_tie || (retained && both_links_cap_one_minute
                        // A negative-SS bound that is a period end before a break inside the same day (a lunch) loses the tie to the
                        // finish link's working start after the break (the 25.12 release a reference case L10X: SS -4 bound 12:00 and a finish link capping
                        // the same working minute, late start 13:00; L1X, L4X and L11X without a finish link keep 12:00; an end-of-day
                        && (!negative_ss_bound(m, d, i, bound)? || (t.date() == start.date() && start > t)));
                    if (bound_position, t) < (start_position, start) && !tied_link_bounds {
                        start = t;
                        finish = if dur > 0 { cal.finish(cal.pos(t)? + dur)? } else { t };
                    }
                }
                (Some(start), Some(finish))
            }
        };
        let (start, finish) = if a.kind == Kind::ResourceDependent {
            (start, finish)
        } else {
            constraints::backward_mandatory(a, cal, mfb, dur, start, finish)?
        };
        // R10 rdlate: the assignments' earlier late start (Expected Finish arm above) stands over the Mandatory Start's.
        let start = rows_late_from_ms.or(start);
        d.ls[i] = start;
        d.lf[i] = finish;
    }
    Ok(())
}

/// Whether `bound`, a start bound of activity `i`'s backward pass, comes from an SS successor link with a negative lag (calc6,
/// the tie rule in `backward_one`).
fn negative_ss_bound(m: &Model<'_>, d: &Dates, i: usize, bound: Dt) -> Result<bool> {
    for &e in &m.succs[i] {
        let edge = &m.edges[e];
        if edge.link != Link::Ss || edge.lag >= 0 || m.loe(edge.succ) {
            continue;
        }
        let Some(base) = d.ls[edge.succ] else { continue };
        let lag = m.remaining_lag(edge, true)?;
        if m.lag_cal(edge).add(base, -lag)? == bound {
            return Ok(true);
        }
    }
    Ok(false)
}
