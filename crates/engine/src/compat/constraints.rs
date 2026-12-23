//! Date constraints: Start On, Start On or After/Before, Finish On, Finish On or After/Before,
//! Mandatory Start and Finish, and As Late As Possible. Each hook acts at the point `passes` calls it.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cstr {
    StartOn,
    StartOnOrAfter,
    StartOnOrBefore,
    FinishOn,
    FinishOnOrAfter,
    FinishOnOrBefore,
    MandatoryStart,
    MandatoryFinish,
    AsLateAsPossible,
}
/// One record, recognized by the same shape rule as every constraint edit
/// (`crate::constraints::record_shape`): a record with an unknown kind or extra fields is opaque,
/// kept on the activity and refused here. Its date is read to the minute as expected.
pub(super) fn constraint(value: &serde_json::Value) -> Result<(Cstr, Option<Dt>)> {
    use crate::constraints::PrimaryKind as K;
    let (kind, when) = crate::constraints::record_shape(value)?;
    let kind = match kind {
        K::StartOn => Cstr::StartOn,
        K::StartOnOrAfter => Cstr::StartOnOrAfter,
        K::StartOnOrBefore => Cstr::StartOnOrBefore,
        K::FinishOn => Cstr::FinishOn,
        K::FinishOnOrAfter => Cstr::FinishOnOrAfter,
        K::FinishOnOrBefore => Cstr::FinishOnOrBefore,
        K::MandatoryStart => Cstr::MandatoryStart,
        K::MandatoryFinish => Cstr::MandatoryFinish,
        K::AsLateAsPossible => return Ok((Cstr::AsLateAsPossible, None)),
    };
    let when = when.ok_or("Constraint Date must be a string")?;
    Ok((kind, Some(date(when)?)))
}
/// How the rules read a Constraint Date that is not a working time for the end it bounds, on a not-started
/// activity: the early date (`forward_bounds`, `forward_mandatory`) and the late date (`backward_bounds`,
/// `backward_mandatory`) the passes take before relationships and the data date act. `early` is None for a late
/// bound only (Start On or Before, Finish On or Before), `late` for an early bound only. The two always share one
/// working position, so the reading alone gives no float.
pub struct ConstraintPlacement {
    pub start: bool,
    pub early: Option<String>,
    pub late: Option<String>,
}
impl ConstraintPlacement {
    pub fn format_with(&self, display: impl Fn(&str) -> String) -> String {
        let end = if self.start { "start" } else { "finish" };
        let read = match (&self.early, &self.late) {
            (Some(e), Some(l)) if e != l => {
                format!("{} for the early {end} and {} for the late {end}, with no working time between them", display(e), display(l))
            }
            (Some(t), _) | (None, Some(t)) => display(t),
            (None, None) => String::new(),
        };
        format!("Constraint Date is not a working {end}. SAM reads it as {read}.")
    }
}

/// The reading of one dated constraint on `activity` (its type and duration choose the side rules), or None when
/// the Constraint Date is already a working time for the end it bounds. The constraint dialog, the Status panel and
/// the CLI show this, so what they say is what Schedule does.
pub fn constraint_placement(
    calendar: &sam_domain::schedule::Calendar,
    value: &str,
    kind: crate::constraints::PrimaryKind,
    activity: &Activity,
) -> Result<Option<ConstraintPlacement>> {
    use crate::constraints::PrimaryKind as K;
    if !kind.takes_date() {
        return Ok(None);
    }
    let d = date(value)?;
    let origin = d.date().checked_sub_signed(chrono::Duration::days(370)).ok_or(HORIZON_ERROR)?;
    let cal = CompatCalendar::new(calendar, origin, 741)?;
    let shape = model::kind(&activity.activity_type).unwrap_or(Kind::Task);
    let milestone = matches!(shape, Kind::StartMilestone | Kind::FinishMilestone);
    let zero = milestone || activity.duration_hours.minutes() == 0;
    let text = |t: Dt| t.format("%Y-%m-%d %H:%M").to_string();
    let (start, early, late) = if kind.is_start() {
        let early = match kind {
            K::StartOnOrBefore => None,
            _ => Some(cal.next_start(d)?),
        };
        let late = match kind {
            K::StartOnOrAfter => None,
            // Start On caps zero work at the preceding finish; a start milestone
            // keeps the date's working start.
            K::StartOn if zero && shape != Kind::StartMilestone => Some(cal.prev_finish(d)?),
            // Start On with work, Mandatory Start, and Start On or Before at a nonworking boundary: the next working
            // start.
            _ => Some(cal.next_start(d)?),
        };
        (true, early, late)
    } else {
        let early = match kind {
            K::FinishOnOrBefore => None,
            // A zero-duration task at a mandatory finish takes the start side of the boundary (a reference case).
            K::MandatoryFinish if zero && shape == Kind::Task => Some(cal.next_start(d)?),
            K::MandatoryFinish => Some(cal.prev_finish(d)?),
            // A task's nonworking finish bound takes the prior working finish; a
            // finish milestone holds the earliest time not before it that can end work.
            _ if shape == Kind::FinishMilestone => Some(cal.finish_after(d)?),
            _ => Some(cal.prev_finish(d)?),
        };
        let late = match kind {
            K::FinishOnOrAfter => None,
            _ => Some(cal.prev_finish(d)?),
        };
        (false, early, late)
    };
    if early.is_none_or(|t| t == d) && late.is_none_or(|t| t == d) {
        return Ok(None);
    }
    Ok(Some(ConstraintPlacement { start, early: early.map(text), late: late.map(text) }))
}

/// What `forward_mandatory` decided for one activity.
pub(super) enum Placed {
    /// A zero-duration task at a mandatory finish: early start and finish are this one date.
    Early(Dt),
    /// The early start and finish after any mandatory placement.
    Dates(Option<Dt>, Option<Dt>),
}

/// Only dated constraints can provide an independent placement.
pub(super) fn mandatory_start(a: &Act<'_>) -> Option<Dt> {
    a.has(Cstr::MandatoryStart).flatten()
}

/// The date the forward pass starts a Mandatory Start at. A secondary Mandatory Start (the 25.12 release holds two, a reference case
/// A1330: early start at the secondary's date, late start at the primary's) takes the early start.
pub(super) fn mandatory_start_early(a: &Act<'_>) -> Option<Dt> {
    // Two Mandatory Starts: the early start is the later date, the late start the earlier one (calcC2, the 25.12 release a reference case N3 12-09 /
    // 12-11: early 12-11; N4 12-09 / 12-08: early 12-09, late 12-08; a reference case, a reference case agree). A Mandatory Start in the
    // secondary slot beside another kind of constraint does not place the early dates: it floors them and caps the late start
    // (`secondary_mandatory_start`).
    if secondary_mandatory_start(a).is_some() {
        return None;
    }
    a.constraints.iter().filter(|(k, _)| *k == Cstr::MandatoryStart).filter_map(|(_, d)| *d).max()
}

/// (Start On or After, Mandatory Start) a reference case and a reference case, (Finish On or After, Mandatory Start) a reference case keep the
/// logic's early start when it is later than the Mandatory Start's date (04-12 against 04-10 and 04-08; 2027-01-08 against
/// 12-28), and the late start is the date or an earlier logic late start. calcC2.
pub(super) fn secondary_mandatory_start(a: &Act<'_>) -> Option<Dt> {
    match (a.constraints.first(), a.constraints.get(1)) {
        (Some((first, _)), Some((Cstr::MandatoryStart, d))) if *first != Cstr::MandatoryStart => *d,
        _ => None,
    }
}

pub(super) fn mandatory_finish(a: &Act<'_>) -> Option<Dt> {
    a.has(Cstr::MandatoryFinish).flatten()
}

/// Forward pass: start and finish bounds from the constraints of a not-started activity.
pub(super) fn forward_bounds(a: &Act<'_>, cal: &CompatCalendar, bs: &mut Vec<Dt>, bf: &mut Vec<Dt>) -> Result<()> {
    let ctx = |e: String| format!("{}: {e}", a.id);
    if a.status == Status::NotStarted {
        // A milestone's Expected Finish (option on) floors its early date; a finish constraint no longer places the finish
        //.
        if let Some(e) = a.milestone_floor {
            if a.kind == Kind::StartMilestone { bs.push(e) } else { bf.push(e) }
        }
        for (k, d) in &a.constraints {
            match k {
                // A secondary Mandatory Start only floors the early start (`secondary_mandatory_start`).
                Cstr::MandatoryStart if secondary_mandatory_start(a).is_some() && a.kind != Kind::FinishMilestone => bs.extend(*d),
                // not-started finish milestone with a Start On whose logic is earlier keeps the logic (5 of 5: a reference case a reference case
                // early 28 Aug 13:00 against Start On 3 Sep 07:00, SAM 3 Sep; a reference case, a reference case F2, a reference case N10).
                Cstr::StartOn if a.kind != Kind::FinishMilestone => bs.extend(*d),
                // A finish milestone ignores Start On or After.
                Cstr::StartOnOrAfter if a.kind != Kind::FinishMilestone => bs.extend(*d),
                // A task whose remaining duration comes from its Expected Finish keeps that finish against a Finish
                // On or Finish On or After date (the 25.12 release: pub-compat-mcp-flt-type-start/-finish/-min X1, Finish On or
                // After 2026-03-16 17:00, Expected Finish 03-12 17:00: early finish 03-12 17:00, 72 h total float;
                Cstr::FinishOn | Cstr::FinishOnOrAfter if a.kind == Kind::Task && a.expect.is_some() => {}
                // A start milestone has no finish to hold (seen: q7 E).
                Cstr::FinishOn | Cstr::FinishOnOrAfter if a.kind == Kind::Task => {
                    // Nonworking constraint dates use the prior working
                    // finish.
                    if let Some(d) = d { bf.push(cal.prev_finish(*d).map_err(ctx)?); }
                }
                Cstr::FinishOn | Cstr::FinishOnOrAfter if a.milestone_floor.is_some() => {}
                Cstr::FinishOn | Cstr::FinishOnOrAfter if resource_dependent::finish_constraint_placed(a) => {}
                Cstr::FinishOn | Cstr::FinishOnOrAfter if a.kind != Kind::StartMilestone => bf.extend(*d),
                // A secondary Mandatory Finish floors the early finish like Finish On or After (calcC, `Act::
                // mandatory_finish_floors_early`).
                Cstr::MandatoryFinish if a.mandatory_finish_floors_early() && a.kind == Kind::Task => {
                    if let Some(d) = d { bf.push(cal.prev_finish(*d).map_err(ctx)?); }
                }
                Cstr::MandatoryFinish if a.mandatory_finish_floors_early() && a.kind != Kind::StartMilestone => bf.extend(*d),
                _ => {}
            }
        }
    }
    Ok(())
}

/// Forward pass: a mandatory date overrides the logic.
pub(super) fn forward_mandatory(
    a: &Act<'_>,
    cal: &CompatCalendar,
    s0: Dt,
    dur: i64,
    start: Option<Dt>,
    finish: Option<Dt>,
) -> Result<Placed> {
    let ctx = |e: String| format!("{}: {e}", a.id);
    let (mut start, mut finish) = (start, finish);
    if a.status == Status::NotStarted {
        // A mandatory date overrides the logic but not the data date: a
        // Mandatory Start before it starts at it (seen: R04 A1130, three
        // days before the data date, -24 h of float). The same floor for
        // a Mandatory Finish is inferred.
        if let Some(d) = mandatory_start_early(a) {
            // A Start On or After date later than the mandatory one holds the start.
            let floor = a.has(Cstr::StartOnOrAfter).flatten().map_or(s0, |c| c.max(s0));
            // Calc4 r8: a start milestone's Expected Finish (option on) later than its Mandatory Start holds it: the milestone sits at
            // start milestones with a Mandatory Start before their Expected Finish): a reference case a reference case (Mandatory Start Fri 28 Aug
            // 08:00, Expected Finish Sat 29 Aug 16:00, Mon-Sat 08:00-16:00): Mon 31 Aug 08:00, SAM 28 Aug; a reference case, a reference case,
            // a reference case, a reference case. An Expected Finish before the Mandatory Start changes nothing (30 of 30).
            let ef_floor = if a.kind == Kind::StartMilestone { a.milestone_floor } else { None };
            let t = cal.next_start(d.max(floor).max(ef_floor.unwrap_or(d))).map_err(ctx)?;
            start = Some(t);
            finish = Some(if dur > 0 { cal.finish(cal.pos(t)? + dur)? } else { t });
            // A Mandatory Finish beside the Mandatory Start holds the early finish like a Finish On or After date (calcC, the standard behaviour
            // 25.12 corpus: a reference case, a reference case, a reference case, a reference case, a reference case, a reference case: the early
            // finish is the Mandatory Finish and the start follows, where the start's finish is earlier; a reference case,
            // a reference case, a reference case keep the start's finish when it is later).
            // A Finish On or After date beside the Mandatory Start lifts the early finish the same way and the start follows
            // (calcC2, the 25.12 release a reference case N7: Mandatory Start 12-09, Finish On or After 12-14 17:00, 24 h: early 12-10 08:00 to
            // 12-14 17:00; a reference case M4 and M9 with a Mandatory Finish).
            if a.kind == Kind::Task && dur > 0 && !a.expect_used {
                for (k, c) in &a.constraints {
                    if let (Cstr::FinishOnOrAfter, Some(c)) = (k, c) {
                        let f = cal.prev_finish(*c).map_err(ctx)?;
                        if cal.pos(f)? > cal.pos(finish.unwrap())? {
                            finish = Some(f);
                            start = Some(cal.start(cal.pos(f)? - dur)?);
                        }
                    }
                }
            }
            if let Some(mf) = mandatory_finish(a).filter(|_| !a.expect_used && a.kind == Kind::Task && dur > 0) {
                let f = cal.prev_finish(mf).map_err(ctx)?;
                if cal.pos(f)? > cal.pos(finish.unwrap())? {
                    finish = Some(f);
                    start = Some(cal.start(cal.pos(f)? - dur)?);
                }
            }
        }
        if let Some(d) = mandatory_finish(a).filter(|_| a.mandatory_finish_places_early()) {
            // A zero-duration task at a mandatory finish uses the start
            // side of a work boundary for its early dates (a reference case).
            if dur == 0 && a.kind == Kind::Task {
                let t = cal.next_start(d.max(s0)).map_err(ctx)?;
                return Ok(Placed::Early(t));
            }
            let t = cal.prev_finish(d).map_err(ctx)?;
            let mut s = if dur > 0 { cal.start(cal.pos(t)? - dur)? } else { t };
            let mut f = t;
            // A finish milestone before the data date moves forward even
            // when both times share one work position.
            if cal.pos(s)? < cal.pos(s0)? || (a.kind == Kind::FinishMilestone && s < s0) {
                s = if a.kind == Kind::FinishMilestone { cal.finish_after(s0) } else { cal.next_start(s0) }.map_err(ctx)?;
                f = if dur > 0 { cal.finish(cal.pos(s)? + dur)? } else { s };
            }
            start = Some(s);
            finish = Some(f);
        }
    }
    Ok(Placed::Dates(start, finish))
}

/// Backward pass: finish and start caps from the constraints of an unfinished activity.
pub(super) fn backward_bounds(
    a: &Act<'_>,
    cal: &CompatCalendar,
    dur: i64,
    rd_span: Option<i64>,
    bs: &mut Vec<Dt>,
    bf: &mut Vec<Dt>,
) -> Result<()> {
    let ctx = |e: String| format!("{}: {e}", a.id);
    // Nightcalc: an In Progress activity that also holds a Mandatory Start or Finish has no finish constraint on its late
    // Mandatory Finish or Start beside a Finish On or Before / Finish On, the late finish passes the date in 26 and is earlier
    // only where the logic is (9); ZZ-CPP-KB2..KB5 U (Finish On or Before 5 Mar + Mandatory Finish 8 Mar, In Progress): late
    // finish 29 Mar 09:30 from the logic, SAM 5 Mar 17:00. Alone the Finish On or Before holds (32 of 32 at the date or earlier).
    // R10 late2 (the 25.12 release cx25 a reference case ZZ-CPP-H1S-C K10, In Progress, Start On or Before Wed 4 Mar 08:00 (before its actual start) +
    // Finish On or Before Tue 24 Mar 17:00): late finish Tue 14 Apr 17:00 from the logic, float 184, the Finish On or Before not
    // applied, SAM held it at 24 Mar (float 64). The only In Progress activity of the corpus, lev-all and fuzz lists with that pair
    // (evidence run10-late2 pair.py); a Start On or Before is treated like the mandatory dates here.
    let mandatory_beside = a.status == Status::InProgress
        && (a.has(Cstr::MandatoryFinish).is_some() || a.has(Cstr::MandatoryStart).is_some() || a.has(Cstr::StartOnOrBefore).is_some());
    if a.status != Status::Completed {
        for (k, d) in &a.constraints {
            match k {
                Cstr::FinishOn | Cstr::FinishOnOrBefore if mandatory_beside => {}
                // Start On does not cap a finish milestone's late date
                //.
                Cstr::StartOn if a.status == Status::NotStarted && a.kind != Kind::FinishMilestone => {
                    if let Some(d) = d {
                        // Zero duration uses the preceding finish at a
                        // work boundary. A start
                        // milestone keeps the date's working start: The 19.12 release wrote late
                        // start and finish 2025-12-01 07:00 for a Start On 07:00 start
                        let zero_side = dur == 0 && a.kind != Kind::StartMilestone;
                        let t = if zero_side { cal.prev_finish(*d) } else { cal.next_start(*d) }.map_err(ctx)?;
                        // Run8-lev: a not-started Resource Dependent activity holds the date as a finish bound, the date plus
                        // its early span on its own calendar (`rd_span`), as for Start On or Before below: The 25.12 release fz-s7720473
                        // A1820 (Start On Mon 7 Jun 08:00, 40 h on a 7-day calendar): late finish Fri 11 Jun 17:00 = the date
                        // plus 40 h, late start Wed 9 Jun 08:00, after the date; fz-s2799420 A1210 the same (late start 2 days
                        // after the date); fz-s3625452 A2460 (with a Finish On or Before) late start 08:30 after the 06:00 date.
                        // lists ends at or before that finish.
                        match rd_span { Some(span) if span > 0 => bf.push(cal.add(t, span).map_err(ctx)?), _ => bs.push(t) }
                    }
                }
                // A finish milestone ignores Start On or Before.
                Cstr::StartOnOrBefore if a.status == Status::NotStarted && a.kind != Kind::FinishMilestone => {
                    // At a nonworking boundary the standard behaviour uses the next working
                    // start.
                    // Run8-lev: a not-started Resource Dependent activity's date becomes a finish bound, the date plus its
                    // early span on the activity calendar (`rd_span`, the Mandatory Start rule's span in passes.rs); its
                    // assignments then work back from there on their crews' calendars. The 25.12 release fz-s5375150 A1310 (Start On or
                    // Before Mon 11 Oct 08:00, 23.25 h on 5x8, crew 32 h on its own calendar): late finish Wed 13 Oct 16:15 = the
                    // date plus 23.25 h, late start Sat 9 Oct 07:15 on the crew's calendar, before the date (SAM held the start
                    // at the date, late finish Thu 14 Oct 17:00); fz-s7720473 A2700 (date Fri plus 24 h: Tue
                    // 17:00, not binding): late Sat 27 - Mon from its successor, past the date on its 7-day crew;
                    // fz-s1872545 A1200 (Fixed Duration and Units/Time, 120 h, early span 124 h on its calendar beside the crew's
                    // 12 Oct holiday): late finish Tue 26 Oct 12:00 = 5 Oct 08:00 plus 124 h, not plus the 120 h Remaining
                    // coverage and 475 lists ends at or before that finish.
                    if let Some(d) = d {
                        let t = cal.next_start(*d).map_err(ctx)?;
                        match rd_span { Some(span) if span > 0 => bf.push(cal.add(t, span).map_err(ctx)?), _ => bs.push(t) }
                    }
                }
                // A secondary Mandatory Start caps the late start (`secondary_mandatory_start`).
                Cstr::MandatoryStart if secondary_mandatory_start(a).is_some() && a.status == Status::NotStarted && a.kind != Kind::FinishMilestone => {
                    if let Some(d) = d { bs.push(cal.next_start(*d).map_err(ctx)?); }
                }
                // Not on a start milestone (seen: Q11 A1130, Finish On or Before ignored).
                Cstr::FinishOn | Cstr::FinishOnOrBefore if a.kind != Kind::StartMilestone => bf.extend(*d),
                // A Mandatory Finish that does not place the early dates (beside an Expected Finish in use, as the
                // a reference case N8, a reference case). Beside a Mandatory Start the override in `backward_mandatory` sets it.
                Cstr::MandatoryFinish if a.status == Status::NotStarted
                    && !a.mandatory_finish_places_early() && a.has(Cstr::MandatoryStart).is_none() =>
                {
                    bf.extend(*d)
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Backward pass: a mandatory date overrides the logic (and the project deadline `mfb` can anchor it).
pub(super) fn backward_mandatory(
    a: &Act<'_>,
    cal: &CompatCalendar,
    mfb: Option<Dt>,
    dur: i64,
    start: Option<Dt>,
    finish: Option<Dt>,
) -> Result<(Option<Dt>, Option<Dt>)> {
    let ctx = |e: String| format!("{}: {e}", a.id);
    let (mut start, mut finish) = (start, finish);
    if a.status == Status::NotStarted {
        if let Some(d) = a.constraints.iter().filter(|(k, _)| *k == Cstr::MandatoryStart).filter_map(|(_, d)| *d).min()
.filter(|_| secondary_mandatory_start(a).is_none())
        {
            // A must-finish time at the same work position selects the
            // preceding boundary for a start milestone.
            let previous_boundary = a.kind == Kind::StartMilestone && match mfb {
                Some(m) if m < d => cal.pos(m)? == cal.pos(d)?,
                _ => false,
            };
            let t = if previous_boundary { cal.prev_finish(d) } else { cal.next_start(d) }.map_err(ctx)?;
            let t = if a.kind == Kind::Task && dur == 0 { cal.prev_finish(t).map_err(ctx)? } else { t };
            // When the mandatory placement finishes after the project deadline,
            // anchors late dates to that deadline rather than to an
            // earlier successor bound (questions5 t19, regression case).
            let mandatory_finish = if dur > 0 { cal.finish(cal.pos(t)? + dur)? } else { t };
            if a.kind == Kind::Task && dur > 0 && mfb.is_some_and(|deadline| deadline < mandatory_finish) {
                let end = cal.prev_finish(mfb.unwrap()).map_err(ctx)?;
                finish = Some(end);
                start = Some(cal.start(cal.pos(end)? - dur)?);
            } else {
                start = Some(t);
                finish = Some(mandatory_finish);
            }
        }
        if let Some(Some(d)) = a.has(Cstr::MandatoryFinish)
.filter(|_| a.mandatory_finish_places_early() || a.has(Cstr::MandatoryStart).is_some())
        {
            // A Mandatory Finish after the project's must-finish-by takes its late finish
            // from the deadline. A Finish On or Before date earlier
            // than it caps it too.
            let d = mfb.filter(|deadline| *deadline < d).unwrap_or(d);
            let d = a.constraints.iter().filter(|(k, _)| matches!(k, Cstr::FinishOnOrBefore | Cstr::FinishOn))
.filter_map(|(_, c)| *c).fold(d, |m, c| m.min(c));
            let t = cal.prev_finish(d).map_err(ctx)?;
            let mf_start = if dur > 0 { cal.start(cal.pos(t)? - dur)? } else { t };
            // Nightcalc: beside a Mandatory Start on a Task Dependent activity the earlier of the two placements holds the late
            // with Mandatory Start + Mandatory Finish): the earlier placement 29 of 33, the Mandatory Finish's 15 (a reference case,
            // a reference case the Mandatory Finish's; 14 the Mandatory Start's, its Mandatory Finish later than its start allows).
            let ms_earlier = a.kind == Kind::Task && a.has(Cstr::MandatoryStart).is_some() && secondary_mandatory_start(a).is_none()
                && start.zip(finish).is_some_and(|(s, _)| (cal.pos(s).unwrap_or(i64::MAX), s) < (cal.pos(mf_start).unwrap_or(i64::MAX), mf_start));
            if !ms_earlier {
                finish = Some(t);
                start = Some(mf_start);
            }
        }
        // (ms2.py, not-started Task Dependent Mandatory Start + Start On or Before): its date 19 of 24 where it is earlier, the
        // Mandatory Start's in none of those (a reference case a reference case: Mandatory Start 11-17, Start On or Before 11-15: late start
        // 11-15 00:00, total float -48; SAM 11-17 and 0).
        if a.kind == Kind::Task && dur > 0 && a.has(Cstr::MandatoryStart).is_some() && secondary_mandatory_start(a).is_none()
            && let (Some(Some(sob)), Some(s)) = (a.has(Cstr::StartOnOrBefore), start)
        {
            let s2 = cal.next_start(sob).map_err(ctx)?;
            if (cal.pos(s2)?, s2) < (cal.pos(s)?, s) {
                start = Some(s2);
                finish = Some(cal.finish(cal.pos(s2)? + dur)?);
            }
        }
    }
    Ok((start, finish))
}

/// Free float: a mandatory date leaves none.
pub(super) fn zero_free_float(a: &Act<'_>, early_start: Option<Dt>) -> bool {
    // A mandatory date leaves no free float (seen: Q16 A1130, whose
    // successor would give 156 h; Q05 A1060 and Q08 A1120 agree).
    // A Mandatory Start in the secondary slot only floors the early start (`secondary_mandatory_start`): once the logic's
    // (floatval, every not-started activity with a secondary Mandatory Start): a reference case (131 h), a reference case (244 h),
    // a reference case (284 h) start after the date and keep their room; a reference case and a reference case M10 start at the date: 0.
    let floor_only = secondary_mandatory_start(a).is_some_and(|date| early_start.is_some_and(|es| es != date));
    a.status == Status::NotStarted
        && ((a.has(Cstr::MandatoryStart).is_some() && !floor_only)
            || (a.has(Cstr::MandatoryFinish).is_some() && a.mandatory_finish_places_early()))
}

/// As Late As Possible: early dates move up to the successors' early dates.
pub(super) fn alap_pass(m: &Model<'_>, d: &mut Dates, finishes: &[Dt]) -> Result<()> {
    let Model { acts, cals, succs, edges, order, options, .. } = m;
    let Options { retained, actual_dates, .. } = *options;
    let Dates { es, ef, lf, rem, rd_early, .. } = d;
    let loe = |i: usize| m.loe(i);
    let lag_cal = |e: &Edge| m.lag_cal(e);
    let remaining_lag = |e: &Edge, backward: bool| m.remaining_lag(e, backward);
    // Calc7: the projects joined by interproject relationships end together for an ALAP
    // activity that has nothing to hold it (`group_finish` below).
    let mut linked: Vec<Vec<usize>> = vec![vec![]; finishes.len()];
    for e in edges {
        let (p, q) = (acts[e.pred].project, acts[e.succ].project);
        if p != q {
            linked[p].push(q);
            linked[q].push(p);
        }
    }
    let group_finish = |project: usize| -> Dt {
        let mut seen = vec![false; finishes.len()];
        let mut stack = vec![project];
        seen[project] = true;
        let mut latest = finishes[project];
        while let Some(p) = stack.pop() {
            latest = latest.max(finishes[p]);
            for &q in &linked[p] {
                if !seen[q] {
                    seen[q] = true;
                    stack.push(q);
                }
            }
        }
        latest
    };
    // As Late As Possible: early dates move up to the successors' early dates,
    // including for an already-started task.
    for &i in order.iter().rev() {
        let a = &acts[i];
        if a.status == Status::Completed
            || matches!(a.kind, Kind::LevelOfEffort | Kind::WbsSummary)
            || a.has(Cstr::AsLateAsPossible).is_none()
        {
            continue;
        }
        let (Some(cur_start), Some(cur_lf)) = (es[i], lf[i]) else { continue };
        let cal = &cals[a.cal];
        let ctx = |e: String| format!("{}: {e}", a.id);
        let dur = rem[i];
        // Progress Override drops start links into already-started successors.
        // If no other successor binds, ALAP uses the early project finish,
        // not the must-finish-by date.
        let ignored_started = |edge: &Edge| acts[edge.succ].status == Status::InProgress
            && ((!retained && !actual_dates && edge.link.to_start())
                || (actual_dates && a.status == Status::NotStarted && edge.link == Link::Fs));
        let has_ignored = succs[i].iter().any(|e| ignored_started(&edges[*e]));
        let has_binding = succs[i].iter().any(|e| {
            let edge = &edges[*e];
            !ignored_started(edge) && !loe(edge.succ) && es[edge.succ].is_some()
        });
        // Under Actual Dates an unstarted ALAP has no forward move when its
        // only successors are already-started FS links (questions8 alap).
        if actual_dates && has_ignored && !has_binding { continue; }
        // A finish-origin successor sets the ALAP forward bound from its
        // early event; a separate late deadline must not cap that move.
        // Under Retained Logic a completed successor sits at its latest bound and holds the move the same way: The 19.12 release moved
        // 2024-05-27 17:00, past its late finish (real-world S7; no development case has an ALAP activity with a completed
        let retained_only = retained && !actual_dates && !m.options.override_started_links;
        // An In Progress ALAP task with negative float under Retained Logic is placed from its Not Started finish-origin successors
        // FS / FF successor whose bound lies past its late finish: ends it at that bound in 19 of 21 Resource Dependent and
        // 11 of 13 Task Dependent ones (a reference case a reference case, FS -16 into A1230: Tue 22 Sep 09:30 - Wed 23 Sep 09:30, total
        // float -86.5, where SAM's forward placement had positive float and it was capped at its late finish 8 Sep); with the
        // bound before the late finish it ends there anyway (9 + 28). Evidence rdalap2-dev, the In Progress ALAP scan.
        let negative_float = a.status == Status::InProgress;
        let finish_successor = (a.status == Status::NotStarted || actual_dates || negative_float)
            && succs[i].iter().any(|e| {
                let edge = &edges[*e];
                !edge.link.from_start() && !ignored_started(edge) && !loe(edge.succ)
                    && (acts[edge.succ].status != Status::Completed || (retained_only && a.status == Status::NotStarted))
                    && (a.status == Status::NotStarted || acts[edge.succ].status == Status::NotStarted)
                    && es[edge.succ].is_some()
            });
        // A start-origin successor can also place ALAP beyond the late
        // deadline, just like a finish-origin successor (q7-alap-link-ss).
        let start_successor = a.status == Status::NotStarted && succs[i].iter().any(|e| {
            let edge = &edges[*e];
            edge.link.from_start() && !ignored_started(edge) && !loe(edge.succ)
                && acts[edge.succ].status != Status::Completed && es[edge.succ].is_some()
        });
        // Without any successor, ALAP moves by its free float: up to its project's forward-pass finish, not to a later late
        // finish set by other projects or the group (the 25.12 release pub-compat-viewer-hotel-project HBTF-2 ATWTPR000, a Finish
        // Milestone ending its project at 2014-07-23 16:00 beside a group finish at 17:00: early dates kept at 16:00, total
        // The bound is the project's forward finish even when the activity's late finish is earlier (negative float): The 25.12 release
        // moved ALAP A1280 of corpus a reference case (late finish 29 Oct, project finish) to end at the project finish, and
        // Calc7: with no successor the bound is the finish of the projects linked to this one, not its own alone: The 25.12 release fuzz
        // fz-s4113271 ACT-0008 (Finish Milestone ALAP, no successor, in a project whose successor project ends 06-17 09:00,
        // linked by 3 interproject relationships; its own project ends 05-13 17:00): early 06-17 09:00, total float -257, SAM
        // 05-13 17:00. Unlinked projects keep their own finish (pub-compat-viewer-hotel-project: no relationship between the
        // projects of that file), so does every file of one project.
        let free_float_bound = if succs[i].is_empty() { group_finish(a.project) } else { cur_lf };
        // Calc7: a not-started Task Dependent / milestone ALAP activity whose successors are
        // all completed, with no Retained Logic, has no successor to hold it: The standard behaviour moves it to its project's forward finish like
        // one without successors (a start milestone to the next start after it). The 25.12 release fuzz (evidence run9-calc7 alapscan.py:
        // the 2 files of this shape, Actual Dates): fz-s4440901 A1680 (start milestone, FS 40 / FS 24 into completed A1800 /
        // A1820, project finish 10-20 17:00): early 10-21 06:00, total float -838, SAM 06-22 08:00 (the data date: the late
        // finish 05-27 cannot hold it); fz-s4646385 ACT-0001 (7 completed FS successors, project finish 06-08 12:00): 06-08
        // 13:00, SAM 04-26 10:30. Resource Dependent ones already match, Retained Logic keeps the
        // completed successor's date.
        let completed_only = !retained && a.status == Status::NotStarted && a.kind != Kind::ResourceDependent
            && !succs[i].is_empty() && succs[i].iter().all(|e| acts[edges[*e].succ].status == Status::Completed);
        let mut bf = if completed_only { vec![group_finish(a.project)] }
            else if finish_successor || start_successor { vec![] }
            else { vec![if has_ignored && !has_binding { finishes[a.project] } else { free_float_bound }] };
        let mut bs = vec![];
        for &e in &succs[i] {
            let edge = &edges[e];
            let si = edge.succ;
            if completed_only || ignored_started(edge) || loe(si) || es[si].is_none() {
                continue;
            }
            // Under Actual Dates an elapsed SS originates at the actual
            // start, so it does not constrain the remaining ALAP move.
            if actual_dates && a.status == Status::InProgress && edge.link == Link::Ss
                && remaining_lag(edge, false).map_err(ctx)? == 0
            {
                continue;
            }
            // In Actual Dates, an already-started successor has reached its
            // start event; its remaining-work early date is a different event.
            let base = if edge.link.to_start() && actual_dates && acts[si].status == Status::InProgress {
                acts[si].actual_start
            } else if edge.link.to_start() { es[si] } else { ef[si] };
            // Nightcalc: a started ALAP activity's SS / SF lag has its elapsed part taken off (the working time from its actual
            // In Progress ALAP Task Dependent activity with an SS / SF successor): the remaining lag gives the standard early start in 29
            // more, the full lag in none, 9 either way (a reference case ZZ-CPP-H6S-AN A3X, SF 56 h, 56 h worked since its actual start:
            // early start Mon 23 Mar 08:00 at its successor's finish, SAM Thu 12 Mar; A5X SF 80 h: Wed 18 Mar 08:00).
            let lag = if a.status == Status::InProgress && edge.link.from_start() { remaining_lag(edge, true).map_err(ctx)? } else { edge.lag };
            let b = lag_cal(edge).add(base.ok_or("Missing successor date")?, -lag).map_err(ctx)?;
            if edge.link.from_start() { bs.push(b) } else { bf.push(b) }
        }
        // Rdalap: a not-started Resource Dependent
        // ALAP activity does not hold its start at a start-origin successor's bound (SS, SF). The standard behaviour turns that bound into a finish
        // bound, the bound plus the activity's current duration on its own calendar, and each driving assignment ends at its
        // resource calendar's last working time before it and works its window backward. A placement is kept only when it
        // starts later than the current one, and is then done once more with the duration of the new placement (two passes).
        // Receipts: sk1 (Mon-Thu crew, SS 4 h from a Friday 07:00 start: Thu 09:00-16:00, not Thu 13:00 to Mon 12:00), qb4 /
        // qb6 / qb5 (bound Tue 13:00 / 14:00 / 15:00: Tue 10:00-16:00 twice, then Tue 15:00 to Wed 13:00), rb2 (second pass
        // to Wed 10 Mar 13:00 - Thu 16:00, past the successor's start), kr2 (Fri 08:00-16:00 on the crew, after the X
        // calendar's 11:00 close), rc2 / qc1 (past the late finish), rb5 (SF), lg1-lg6 (assignment lags). A Python model of
        // the rule matches 346 of 411 not-started RD
        // Unitless assignments beside ones with units (`resource_dependent::unitless_rows`) do not take part in the move: the
        // rows with units decide it from their own early start and duration, and the unitless rows follow the new start (the
        // Python model then matches 379 of the 411 activities).
        if a.kind == Kind::ResourceDependent && a.status == Status::NotStarted {
            if bs.is_empty() && resource_dependent::lagged_units_rows(a) {
                continue;
            }
            let unitless = resource_dependent::unitless_rows(a);
            let mixed = unitless.iter().any(|z| *z);
            let units_early = match (mixed, rd_early.get(&i)) {
                (true, Some(windows)) => resource_dependent::units_start(m, a, windows, &unitless).map_err(ctx)?,
                _ => None,
            };
            let mut placed_start = units_early.unwrap_or(cur_start);
            let early_finish = if mixed {
                rd_early.get(&i).and_then(|w| w.iter().zip(&unitless).filter(|(_, z)| !**z).filter_map(|(w, _)| w.map(|(_, f)| f)).max())
            } else { ef[i] };
            // Rdunits7: a mixed activity whose whole early finish (a unitless row on a calendar that is
            // off over the weekend, here Mon 14 Dec 08:00) already reaches every finish bound has no free float: The standard behaviour keeps its forward
            // placement and the stretched duration (22 h, the units row Sat 12:00-18:00, the zero row Mon 08:00), where SAM judged
            // only the rows with units, found them 24 h short of the bound and moved the whole activity to Sunday (10 h). Scan of
            // the 47 not-started mixed ALAP activities of cx25 + fuzzin + lev-all: the 2 whose units rows end before the activity's
            // finish are this case.
            if mixed && bs.is_empty() && !bf.is_empty()
                && let (Some(whole), Some(units)) = (ef[i], early_finish)
                && units < whole
                && bf.iter().all(|&c| whole >= c)
            {
                continue;
            }
            let mut span_minutes = match early_finish { Some(f) => (cal.pos(f)? - cal.pos(placed_start)?).max(0), None => dur };
            let finish_caps = if bf.is_empty() && bs.is_empty() { vec![cur_lf] } else { bf.clone() };
            for _pass in 0..2 {
                let converted = bs.iter().map(|&b| cal.add(b, span_minutes)).collect::<Result<Vec<_>>>().map_err(ctx)?;
                let (assignments, span, points) = resource_dependent::alap_windows(m, a, &finish_caps, &converted, &unitless).map_err(ctx)?;
                let (assignments, span) = if span.is_some() { resource_dependent::alap_replace_forward(m, a, assignments, span, &points).map_err(ctx)? } else { (assignments, span) };
                let Some((start, finish)) = span else { break };
                if start <= placed_start {
                    break;
                }
                let (assignments, whole) = resource_dependent::alap_zero_rows(m, a, assignments, start, &unitless).map_err(ctx)?;
                let whole = whole.or(span);
                let (whole_start, whole_finish) = whole.unwrap_or((start, finish));
                es[i] = Some(whole_start);
                ef[i] = Some(whole_finish);
                rem[i] = (cal.pos(whole_finish)? - cal.pos(whole_start)?).max(0);
                rd_early.insert(i, assignments);
                placed_start = start;
                span_minutes = (cal.pos(finish)? - cal.pos(start)?).max(0);
            }
            continue;
        }
        if a.kind == Kind::ResourceDependent {
            let finish_cap = bf.iter().copied().min().unwrap_or(cur_lf);
            let start_cap = bs.iter().copied().min();
            let (assignments, span) = resource_dependent::backward_windows(m, a, finish_cap, start_cap).map_err(ctx)?;
            let (assignments, span) = if span.is_some() { resource_dependent::alap_replace_forward(m, a, assignments, span, &[]).map_err(ctx)? } else { (assignments, span) };
            if let Some((start, finish)) = span
                && start > cur_start
            {
                es[i] = Some(start);
                ef[i] = Some(finish);
                rem[i] = (cal.pos(finish)? - cal.pos(start)?).max(0);
                rd_early.insert(i, assignments);
            }
            continue;
        }
        let start_only = bf.is_empty() && !bs.is_empty();
        let mut finish = cal.prev_finish(bf.iter().copied().min().unwrap_or(cur_lf)).map_err(ctx)?;
        let mut start = if dur > 0 { cal.start(cal.pos(finish)? - dur)? } else { finish };
        if let Some(bound) = bs.iter().copied().min() {
            let t = cal.start_before(bound).map_err(ctx)?;
            // Nightcalc: a started one placed by its start bound starts at the next working time (the 25.12 release a reference caseX, SF 0 into
            // a successor ending Fri 20 Mar 17:00: early start Mon 23 Mar 08:00, SAM Fri 17:00; the same in a reference case, a reference case-74).
            let t = if start_only || (a.status == Status::InProgress && dur > 0) { cal.next_start(t).map_err(ctx)? } else { t };
            if start_only || (cal.pos(t)?, t) < (cal.pos(start)?, start) {
                start = t;
                finish = if dur > 0 { cal.finish(cal.pos(t)? + dur)? } else { t };
            }
        }
        // A start milestone takes the start side too: The 19.12 release placed an As Late As Possible start milestone at its
        if dur == 0 && matches!(a.kind, Kind::Task | Kind::StartMilestone) {
            start = cal.next_start(start).map_err(ctx)?;
            finish = start;
        }
        if cal.pos(start)? > cal.pos(cur_start)? {
            es[i] = Some(start);
            ef[i] = Some(finish);
        }
    }
    Ok(())
}
