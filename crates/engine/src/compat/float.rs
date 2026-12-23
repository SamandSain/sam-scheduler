//! Project finish scope, the late bound each project's backward pass starts from, Total Float
//! (Finish, Start, Smallest) and Free Float, and the open-ended activities option.
use super::*;

/// Latest early finishes and the finish the backward pass is capped at.
pub(super) struct Finishes {
    pub(super) finishes: Vec<Dt>,
    pub(super) scheduled_finishes: Vec<Dt>,
    pub(super) late_bounds: Vec<Dt>,
}

pub(super) fn project_finishes(m: &Model<'_>, d: &Dates, group_finish: Option<Dt>) -> Result<Finishes> {
    let Model { windows, projects, s, .. } = m;
    let ef = &d.ef;
    let loe = |i: usize| m.loe(i);
    let finishes: Vec<_> = windows.iter().map(|window| {
        window.activities.clone()
.filter(|i| !loe(*i))
.filter_map(|i| ef[i])
.max()
.unwrap_or(window.start)
    }).collect();
    if group_finish.is_some_and(|finish| finishes.iter().any(|own| finish < *own)) {
        return Err("The latest group finish precedes this project's forward-pass finish".into());
    }
    let group_finish = if projects.len() > 1 && s.float_end_date == "all_projects" {
        finishes.iter().copied().max()
    } else {
        group_finish
    };
    let scheduled_finishes: Vec<_> = finishes.iter().map(|own| group_finish.unwrap_or(*own)).collect();
    let late_bounds: Vec<_> = windows.iter().zip(&scheduled_finishes)
.map(|(window, finish)| window.deadline.unwrap_or(*finish))
.collect();
    Ok(Finishes { finishes, scheduled_finishes, late_bounds })
}

/// Backward pass: with Make Open-Ended Activities Critical, an activity with no successor is capped at its early finish.
pub(super) fn open_ended_bound(m: &Model<'_>, i: usize, ef: &[Option<Dt>], bf: &mut Vec<Dt>) {
    // LOE relationships do not drive the ordinary backward pass, but they
    // still make their predecessor non-terminal for the open-end option.
    // A WBS Summary successor does the same.
    if m.s.make_open_ended_critical && m.succs[i].is_empty() && !m.closed.has_successor.contains(&i)
        && !m.summary_successor.contains(&i)
    {
        bf.extend(ef[i]);
    }
}

/// Total float and free float of activity `i`, in minutes (None when the activity has no dates).
pub(super) fn total_and_free(
    m: &Model<'_>,
    d: &Dates,
    i: usize,
    scheduled_finishes: &[Dt],
) -> Result<(Option<i64>, Option<i64>)> {
    let Model { acts, cals, succs, edges, options, summary_started, s, .. } = m;
    let Options { retained, actual_dates, float, .. } = *options;
    let (es, ef, ls, lf) = (&d.es, &d.ef, &d.ls, &d.lf);
    let a = &acts[i];
    let cal = &cals[a.cal];
    let ctx = |e: String| format!("{}: {e}", a.id);
    let loe = |i: usize| m.loe(i);
    let lag_cal = |e: &Edge| m.lag_cal(e);
    let remaining_lag = |e: &Edge, backward: bool| m.remaining_lag(e, backward);
    let (mut total, mut free) = (None, None);
    if let (Status::NotStarted | Status::InProgress, Some(e_s), Some(e_f), Some(l_s), Some(l_f)) =
        (a.status, es[i], ef[i], ls[i], lf[i])
    {
        let (pes, pef, pls, plf) = (cal.pos(e_s)?, cal.pos(e_f)?, cal.pos(l_s)?, cal.pos(l_f)?);
        // The option decides for every kind (Level of Effort: a reference case
        // A1020, start float 83 where finish float is 0; q1 L, the smaller;
        // WBS Summary: a reference case S1190, a reference case S1280). Under Actual Dates a
        // started activity's float under the smallest option is its finish
        // float (a reference case, a reference case and S1340, where start float
        // is far below). Progress Override also uses finish float for a
        // started LOE or WBS summary.
        // A Resource Dependent activity whose early dates start at the crew's first working time (the E5 crew span,
        // resource_dependent.rs) takes its finish float from its assignments' finish, its remaining dates (the 25.12 release
        // total float -10; a reference case: late finish and early end 31 Mar 15:00, assignment
        let assignments_finish = if a.kind == Kind::ResourceDependent {
            d.rd_early.get(&i).and_then(|w| w.iter().flatten().map(|&(_, f)| f).max()).filter(|f| *f > e_f)
        } else {
            None
        };
        let pef_float = match assignments_finish {
            Some(f) => cal.pos(f)?,
            None => pef,
        };
        let (start_float, finish_float) = (pls - pes, plf - pef_float);
        // A WBS Summary is started when one of its activities has started, whatever its input status
        // cases take their finish float and q4-wbs-actualdates S1320, In Progress on input with no
        // activity started, takes the smaller, -90 h of start float where finish float is 231.5 h).
        let started = if a.kind == Kind::WbsSummary { summary_started[i] } else { a.status == Status::InProgress };
        // Nightcalc: a started Resource Dependent activity under Progress Override takes its finish float too, as a Level of
        // float project whose start and finish floats differ): Progress Override Resource Dependent with the start float
        // smaller, finish float 9 of 9 (a reference case ZZ-CPP-RA3 U and a reference case FC7 U 166 h where SAM wrote the start float 154;
        // a reference case a reference case, a reference case a reference case); with the finish float smaller 4 of 4 either way; Retained Logic keeps the
        // smaller (56 of 59).
        let float_total = match float {
            Float::Finish => finish_float,
            Float::Start => start_float,
            Float::Smallest if started
                && (actual_dates || (!retained && matches!(a.kind, Kind::LevelOfEffort | Kind::WbsSummary | Kind::ResourceDependent))) => finish_float,
            Float::Smallest => finish_float.min(start_float),
        };
        // Floatval (r12): see `alap_placement_float`; the larger of it and the float from the shown dates.
        let float_total = if options.alap_float_model && a.kind == Kind::ResourceDependent && a.status == Status::NotStarted
            && a.has(constraints::Cstr::AsLateAsPossible).is_some()
        {
            alap_placement_float(m, d, i, cal, pls, plf)?.map_or(float_total, |placed| placed.max(float_total))
        } else {
            float_total
        };
        if a.kind == Kind::LevelOfEffort {
            total = Some(float_total);
            free = Some(0);
        } else {
            total = Some(float_total);
            let mut room = vec![];
            for &e in &succs[i] {
                let edge = &edges[e];
                let si = edge.succ;
                if loe(si) || es[si].is_none() {
                    continue;
                }
                // Progress Override: in-progress successors ignore logic, and a
                // started predecessor's start no longer holds back successors.
                if !retained
                    && ((!actual_dates && acts[si].status == Status::InProgress && edge.link.to_start())
                        || (a.status == Status::InProgress && edge.link.from_start()))
                {
                    continue;
                }
                // Both progress flags: free float is Progress Override's, where a completed
                // gentrial1-02 A1030 875.5 h past an FF -24 into completed A1240, A1050 680 h;
                // gentrial1-04 A1060 75 h, A1110 0 h; gentrial1-09 A1010 160 h).
                if m.options.override_started_links
                    && (acts[si].status == Status::Completed
                        || (acts[si].status == Status::InProgress && edge.link.to_start())
                        || (a.status == Status::InProgress && edge.link.from_start()))
                {
                    continue;
                }
                // The remaining lag as the backward pass counts it: an SS/SF
                // lag from a started predecessor has its elapsed part taken
                // off even with the early-start option off (seen: Q14 A1150).
                let actual_target = actual_dates && acts[si].status == Status::InProgress && edge.link.to_start();
                // A suspended predecessor's start-side lag counts as the forward pass counts it, less only the hours it worked
                // ACT-113 (suspended, SS 20 into ACT-114, which resumes 20 h after 1030's restart); counted as
                // elapsed since the actual start it would leave 20 h.
                // Nightcalc: one that was suspended and has resumed by the data date likewise (`suspend_at`, as the forward pass
                // counts it into a not-started successor): The 25.12 release a reference case / a reference case P2 (24 h worked before its suspension, SS 48
                // into S2 at 12-10 08:00): free float 0, SAM 8 from the lag counted as elapsed since the actual start.
                // Into a not-started successor only, as `remaining_lag` counts it (h2f: a reference case a reference case, resumed, SF 16 into
                // the In Progress A1110: release 49 h, 33 h with the forward count).
                let backward = !((a.suspended.is_some() || (a.suspend_at.is_some() && acts[si].status == Status::NotStarted))
                    && edge.link.from_start());
                let lag = if actual_target { edge.lag } else { remaining_lag(edge, backward).map_err(ctx)? };
                // Nightcalc: into a not-started Resource Dependent successor whose assignments start after its early start (the
                // crew-span early start, resource_dependent.rs), the room runs to its remaining start, the assignments' first
                // start gives the standard free float in 21 more, the early start in none, 39 either way (a reference case ZZ-CPP-HLA P1, FS -16
                // into Q1 early Mon 17 Aug, assignments from Tue 18 Aug 08:00: 3 h, SAM 1 h; a reference case / a reference case 7 h, SAM 0).
                // Only where every assignment starts without a lag (the exported remaining start, resource_dependent.rs `annotate`):
                // a lagged assignment's later start is not the activity's (h3f: a reference case / A1020 /
                // A1030 free float 0, 16 h with the lagged start; fz-s7720473, fz-s6888099).
                // Floatval (r12): a successor In Progress as well, on both sides: the assignments' start for a start-side link
                // and their finish for a finish-side one (a Resource Dependent successor's early finish ends at the activity
                // not-started Task Dependent predecessor with one successor, a Resource Dependent one, lag 0, no constraint, where
                // the assignments' date differs from the early date): The standard free float is the assignments' date in 9 of 9, the
                // early date in 3 of 9 where both agree (a reference case ZZ-CPP-RDU2 PF / PR / PS / QF / QR / QS / QX: FF into NF 88 h,
                // SAM 87; into Active UF 109 h, SAM 96).
                let rd_succ = acts[si].kind == Kind::ResourceDependent
                    && matches!(acts[si].status, Status::NotStarted | Status::InProgress)
                    && acts[si].rd.iter().all(|row| row.lag_minutes() == 0);
                let remaining_start = (edge.link.to_start() && rd_succ)
.then(|| d.rd_early.get(&si).and_then(|w| w.iter().flatten().map(|&(s, _)| s).min()))
.flatten()
.filter(|r| es[si].is_some_and(|e| *r > e));
                let remaining_finish = (!edge.link.to_start() && rd_succ)
.then(|| d.rd_early.get(&si).and_then(|w| w.iter().flatten().map(|&(_, f)| f).max()))
.flatten()
.filter(|r| ef[si].is_some_and(|e| *r > e));
                let base = if actual_target { acts[si].actual_start } else if let Some(r) = remaining_start { Some(r) }
                    else if edge.link.to_start() { es[si] } else if let Some(r) = remaining_finish { Some(r) } else { ef[si] };
                let b = lag_cal(edge).add(base.ok_or("Missing successor date")?, -lag).map_err(ctx)?;
                // Nightcalc: a Resource Dependent activity's finish-side room runs from its assignments' finish, as its finish
                // remaining finish is after their early finish): 19 more, none lost, 45 either way (a reference case / a reference case E1-S 9 h,
                // SAM 17; a reference case ZZ-CPP-RDU2 NS / NF / NR / NX 7 h, SAM 8; a reference case / a reference case 0, SAM 7).
                room.push(cal.pos(b)? - if edge.link.from_start() { pes } else { pef_float });
            }
            external::float_room(m, i, cal, pef, &mut room)?;
            if room.is_empty() {
                room.push(cal.pos(scheduled_finishes[a.project])? - pef_float);
            }
            let mut f = room.into_iter().min().unwrap_or(0).max(0);
            if expected_finish::zero_free_float(s, a) {
                f = 0;
            }
            if constraints::zero_free_float(a, es[i]) {
                f = 0;
            }
            free = Some(f);
        }
    }
    Ok((total, free))
}

/// Finish float of a not-started As Late As Possible Resource Dependent activity measured from its activity-calendar
/// ALAP placement: the start is the earliest Start-to-Start successor's early start less the lag (snapped to the
/// activity calendar's next working start on that same day), the finish that start plus the remaining duration on the
/// activity calendar. 25.12 corpus (evidence run12-floatval alapmodel7.py, FT_Start / FT_Total projects without
/// multiple float paths, remaining work, assignments starting at the early start): the reference float is the larger of this and
/// the float from the shown dates in a reference case / A1580, a reference case / A1630 / A1650, a reference case / A1450, a reference case,
/// a reference case, a reference case, a reference case, a reference case, a reference case / A1530 and a reference case (7 fixed, none broken; a reference case,
/// whose bound lies on a Sunday, and a reference case, whose assignment starts after the early start, stay as the shown
/// dates give them, as the reference does). With FT_FF or multiple float paths it uses the shown dates.
fn alap_placement_float(m: &Model<'_>, d: &Dates, i: usize, cal: &CompatCalendar, pls: i64, plf: i64) -> Result<Option<i64>> {
    let (Some(e_s), Some(e_f)) = (d.es[i], d.ef[i]) else { return Ok(None) };
    let starts_at_es = d.rd_early.get(&i).is_some_and(|w| w.iter().flatten().map(|&(s, _)| s).min() == Some(e_s));
    if !starts_at_es || e_f <= e_s || d.rem[i] <= 0 {
        return Ok(None);
    }
    let mut bound: Option<Dt> = None;
    for &e in &m.succs[i] {
        let edge = &m.edges[e];
        let si = edge.succ;
        if edge.link != Link::Ss || m.loe(si) {
            continue;
        }
        let Some(start) = d.es[si] else { continue };
        let b = m.lag_cal(edge).add(start, -edge.lag).map_err(|e| format!("{}: {e}", m.acts[i].id))?;
        bound = Some(bound.map_or(b, |x| x.min(b)));
    }
    let Some(b) = bound else { return Ok(None) };
    let placed = cal.next_start(b).map_err(|e| format!("{}: {e}", m.acts[i].id))?;
    if placed.date() != b.date() {
        return Ok(None);
    }
    let ef = cal.finish(cal.pos(placed)? + d.rem[i]).map_err(|e| format!("{}: {e}", m.acts[i].id))?;
    // Latefloat (r12, probe floatval: FT_Total and FT_Start are the same Total Float option for these rows): the larger of
    // the placement's start float and finish float (the shown-dates finish float is the caller's other candidate).
    // a reference case F 155 (placement = shown start; finish float 153), a reference case -45 (-47), a reference case 12.25 (shown start 12.5,
    // finish 8); 16 other rows as before; a placement later than the late start falls to the
    // shown finish float through the caller's larger-of.
    Ok(Some((pls - cal.pos(placed)?).max(plf - cal.pos(ef)?)))
}
