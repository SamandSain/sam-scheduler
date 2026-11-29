//! Level Resources on the rules: what the 25.12 release does when a user levels a project, read
//! late dates and floats before this module was written).
//!
//! - Order: activities are leveled one at a time, the next one being the ready activity (every predecessor placed)
//!   with the lowest Activity Leveling Priority rank and then the lowest Activity ID. With no priority list every
//!   rank is equal, so the order is the Activity ID (a reference case: CRANECREW work goes A1020, A1030, A1050,
//!   A1060, A1080, A1090 although A1080 and A1090 start earlier than A1060 on the scheduled dates).
//!   Completed activities go first; In Progress work is leveled like the rest, in the same order, and the Activity ID
//!   is compared without case.
//! - Placement: an activity's start is its release from its predecessors' leveled dates (the ordinary forward-pass
//!   rules, `passes::forward_one`), delayed past every interval where one of its leveled resources would exceed its
//!   Max Units/Time (`RSRCRATE.max_qty_per_hr`, dated by effective date: a reference case runs two crane
//!   activities together from 29 Mar 2027 08:00, when the limit becomes 2). A Task Dependent activity's demand is its
//!   assignments' Units/Time over its remaining working time on the activity calendar; a Resource Dependent one's is
//!   each assignment's window on the resource calendar, which starts at the first time both calendars work
//!. The resource calendar does
//!   not limit a Task Dependent demand (rcal-01 A1030 works a Friday the four-day crew does not).
//! - An assignment whose Units/Time exceeds its resource's highest limit never fits; the standard behaviour leaves the activity at its
//!   release, books it and reports it as one it cannot level (steps-level-recalc-costs A1030, RES3 2/h against 1/h;
//!   a reference case, whose crew rate 1.05263157894737/h exceeds 1/h). Its other assignments
//!   do not delay it either.
//! - Level within total float: an activity that would start after its late start (less "Preserve minimum float")
//!   is left at its release and reported as not leveled;
//!   its demand is still booked. Without within float the standard behaviour ignores the minimum float and the overallocation percent.
//! - RSRC.level_flag does not exclude a resource (a reference case and -02, rd-resource-excluded-01:
//!   WELDERS with level_flag N is leveled like any other resource; the standard export writes N for both resources).
//! - A not-started Resource Dependent activity's Remaining Duration after Level is its activity calendar's working time
//!   across its leveled remaining dates, in both date modes; with no Planned Duration of its own the Planned Duration
//!   follows (a reference case 24 h, leveled Thu 8 Apr 08:00 to Tue 13 Apr 17:00: 32 h; R12
//!   hds-shift-no-shift A1030 16 h, leveled Fri 5 Mar 08:00 to Sat 6 Mar 17:00 on a Monday-to-Friday calendar: 8 h).
//!   It holds for all 64 not-started Resource Dependent activities of the 36 development leveled cases (23 moved)
//!   and the 16 of the four R12 shift cases.
//! - "Preserve scheduled early and late dates" on (the standard default): the early and late dates, floats and the project's
//!   scheduled finish keep the Schedule's values; the leveled dates are the remaining dates (`restart_date`,
//!   `reend_date`), the Planned dates of a not-started activity and its assignments' remaining dates. Off: the
//!   leveled dates are the early dates too, and the late dates come from a backward leveling pass from the leveled
//!   finish (reverse order: the ready activity with the highest rank and Activity ID first; a reference case
//!   A1040 late 30 Mar to 31 Mar 2027, held before WELDERS work A1070 placed late from 1 Apr); total and free float
//!   follow those dates.
//!   determine when the resource can work; the limits for that period are determined from the shift definition"): a
//!   shifted resource's limit at an hour is the Max Units/Time of the shift period covering it (`Limit::at`). Its rate
//!   rows without a shift period are ignored ("Limits defined outside the boundaries of the shift definition are
//!   ignored"; `resource_copy::review_resource`), so a shifted crew with only such rows is not limited (R12
//!   hds-shift-target: levels nothing and reports none it cannot level). An assignment above the limit of a period
//!   its working hours always reach never fits: once only the shift's daily pattern is left (`Setup::shift_quiet`) and
//!   two weeks of it give no fit, the activity stays at its release, is booked and is reported as one cannot level
//!   (R12 hds-shift-shift-rates: 0.94/h crews against 1/h mornings and 0.5/h afternoons, all four left in place and
//!   listed). Whether the standard behaviour would place a short activity that fits inside the higher period is not captured.
//! - Longest Path: traced on the leveled dates from the activities that finish last there and, with preserved dates,
//!   also from those that finish last on the scheduled dates (35 of the 36 cases; in a reference case
//!   flags only one of four tied scheduled finishers, A1060; which tie the standard behaviour keeps is unverified).
//!
//! - Other projects ("Consider assignments in other projects with priority equal/higher than"; the standard behaviour 25.x help: "Assignments
//!   in closed projects are considered"): each other project at or above the priority cutoff books its remaining
//!   assignments on the shared resources first, at their remaining Units/Time over their remaining dates, started ones
//!   included (`closed_demand`); this project's activities are then placed around them, forward and backward. The 22.12 release
//!   evidence scope-map\resource-leveling-followup LPO4 / LPO5: the priority-5 LPBK reserving crew A 1 to 14 Jan 2025
//!   moves A1010 to 15 Jan at cutoff 5 and leaves it at cutoff 4.
//!
//! Not covered by a receipt: the reverse order's use of priorities, the overallocation
//! percent within float, assignments with their own duration or lag, a progressed activity's remaining work booked
//! before unstarted work, another project's started assignments (booked from their remaining dates, unverified), and
//! Level of Effort and WBS Summary activities (never leveled here).
use super::*;
use crate::leveling::Limit;
use crate::resource_usage::Ratio;
use sam_domain::leveling::{ClosedProjectDemand, LevelingActivity, LevelingDelay, LevelingRate, LevelingRequest};
use sam_domain::workspace::{LocalResource, ResourceType};

const ZERO: Ratio = Ratio(0, 1);

/// Half a cent per hour: the most a Units/Time derived from units the file rounds to the cent can differ from the rate
/// file and the standard export; SAM's 18.38 / 12.25 = 1.50041/h beside In Progress A1290's 0.5/h overran RES1's 2/h by 0.0004 and
/// moved A1440 from the standard 18 Aug 11:15 to 24 Sep, with A1460, A1480, A1510 and A1610 to A1680 behind it). Demand above a limit
/// by no more than this fits, and an assignment no more than this above its resource's limit is not one cannot level.
const ROUNDING: Ratio = Ratio(1, 200);

/// Whether `a` exceeds `b` by more than the rounding allowance (`ROUNDING`).
fn over(a: Ratio, b: Ratio) -> Result<bool> {
    Ok(a.excess(b)?.excess(ROUNDING)? != ZERO)
}

/// The leveling of one project: the leveled schedule (assembled the same way as a Schedule's), the report rows
/// and what could not be leveled.
pub(crate) struct Leveled {
    /// Results on the leveled dates: early dates are the leveled ones; late dates and floats are the leveled ones
    /// when scheduled dates are not preserved, the Schedule's otherwise.
    pub(crate) leveled: crate::ScheduleOutcome,
    pub(crate) rows: Vec<LevelingActivity>,
    pub(crate) unable_to_level: Vec<String>,
    pub(crate) overallocated_within_float: Vec<String>,
    /// The leveled project finish (the latest leveled early finish).
    pub(crate) leveled_finish: Option<String>,
    /// Each not-started Resource Dependent activity's Remaining Duration after Level (activity ID, hours): its activity
    /// calendar's working time across its leveled remaining dates, written in both date modes.
    pub(crate) rd_remaining: BTreeMap<String, String>,
}

/// One activity's demand: (resource, Units/Time, working intervals).
type Demand = Vec<(String, Ratio, Vec<(Dt, Dt)>)>;

/// The highest limit in force over a demand's whole window (first start to last end); the all-time peak when it has none.
fn window_peak(limit: &Limit, intervals: &[(Dt, Dt)]) -> Result<Ratio> {
    reach_peak(limit, intervals, Some(Dt::MIN))
}

/// Run8-lev: the highest limit in force from a demand's first start to the latest time the forward pass may still move it
/// to (`until`: its window end moved to the latest start Level within float allows; None: no limit, every later dated
/// rate counts). An assignment above its window's limit that fits a later dated rate inside that reach is delayed there,
/// not left as one cannot level: The 25.12 release fz-s7720473 (within float, RES4 1/h until 15 Jun 2027 then 2/h) A1230, RES4
/// 2/h released Mon 26 Apr, total float 863.5 h: "delayed due to resource leveling" to 19 Jul 06:00; A2110 (2/h) 17 May ->
/// 16 Jun. fz-s1419620 A1200 (1.5/h against 1/h until 30 Mar, total float 0) stays "cannot be leveled": its reach is its
/// own window. fz-s3462880's seven "cannot be leveled" activities exceed every limit from their windows on.
fn reach_peak(limit: &Limit, intervals: &[(Dt, Dt)], until: Option<Dt>) -> Result<Ratio> {
    match (intervals.iter().map(|w| w.0).min(), intervals.iter().map(|w| w.1).max()) {
        (Some(from), Some(to)) => {
            // Run9-lev4 (forward only; the backward pass and `window_peak` pass Some(Dt::MIN)): what the whole window can get is
            // the best, over every start it can still move to, of the LOWEST limit inside that placed window, not the highest limit
            // in force anywhere in it: The 25.12 release fz-s8747395 A1050 (RES2EQUIP 2/h, Finish On or After 11 Oct 17:00, total float 112 h,
            // limit 2/h until 11 Oct 08:00 and 1.5/h from then on): the window 7 - 11 Oct meets 1.5/h on its last day and every later
            // window all of it, so lists it under "cannot be leveled" and leaves it at 7 Oct 08:00 (SAM took the highest limit,
            // 2/h, found a conflict and moved it to 11 Oct 08:00, 13 Oct 17:00; 8 values). A later rise still lets it move there
            // (fz-s7720473 A1230, 1/h until 15 Jun then 2/h), and a window without a change is as before. Shifted limits keep the peak.
            if until != Some(Dt::MIN) && !limit.is_shifted() && limit.at(from) != ZERO {
                let end_reach = until.map_or(Dt::MAX, |u| u.max(to));
                let span = to - from;
                let lowest = |a: Dt, b: Dt| -> Result<Ratio> {
                    let mut low = limit.at(a);
                    for at in limit.changes(a, b) {
                        let v = limit.at(at);
                        if low.excess(v)? != ZERO {
                            low = v;
                        }
                    }
                    Ok(low)
                };
                let mut best = lowest(from, to)?;
                for at in limit.changes(from, Dt::MAX) {
                    if at.checked_add_signed(span).is_none_or(|end| end > end_reach) {
                        break;
                    }
                    let low = lowest(at, at + span)?;
                    if low.excess(best)? != ZERO {
                        best = low;
                    }
                }
                return Ok(best);
            }
            limit.peak_over(from, until.map_or(Dt::MAX, |u| u.max(to)))
        }
        _ => limit.peak(),
    }
}

/// Usage of one resource as a step function: the value at a key holds until the next key.
#[derive(Default)]
struct Ledger(BTreeMap<String, BTreeMap<Dt, Ratio>>);

impl Ledger {
    fn value(steps: &BTreeMap<Dt, Ratio>, t: Dt) -> Ratio {
        steps.range(..=t).next_back().map_or(ZERO, |(_, v)| *v)
    }
    fn book(&mut self, resource: &str, from: Dt, to: Dt, rate: Ratio) -> Result<()> {
        if from >= to || rate == ZERO {
            return Ok(());
        }
        let steps = self.0.entry(resource.to_owned()).or_default();
        for at in [from, to] {
            let v = Self::value(steps, at);
            steps.entry(at).or_insert(v);
        }
        for (_, v) in steps.range_mut(from..to) {
            *v = v.add(rate)?;
        }
        Ok(())
    }
    /// The conflicting pieces of booking `rate` over `[from, to)` against `limit`: each piece where usage plus the rate
    /// exceeds the limit, as (piece start, piece end), in time order.
    fn conflicts(&self, resource: &str, from: Dt, to: Dt, rate: Ratio, limit: &Limit) -> Result<Vec<(Dt, Dt)>> {
        let empty = BTreeMap::new();
        let steps = self.0.get(resource).unwrap_or(&empty);
        let mut cuts: Vec<Dt> = steps.range(from..to).map(|(at, _)| *at).filter(|at| *at > from).collect();
        cuts.extend(limit.changes(from, to));
        cuts.sort_unstable();
        cuts.dedup();
        let mut out = Vec::new();
        let mut start = from;
        for end in cuts.into_iter().chain(std::iter::once(to)) {
            if start < end && over(Self::value(steps, start).add(rate)?, limit.at(start))? {
                out.push((start, end));
            }
            start = end;
        }
        Ok(out)
    }
}

struct Setup<'r> {
    limits: BTreeMap<&'r str, (Limit, Limit)>,
    rates: &'r BTreeMap<String, Vec<(String, Ratio)>>,
    /// Each Task Dependent assignment's own length in working minutes (units over Units/Time), by activity.
    lengths: &'r BTreeMap<String, Vec<(String, i64)>>,
}

impl Setup<'_> {
    /// Activity `i`'s demand on the current dates (`d`): a Task Dependent activity's assignments over its remaining
    /// working time on the activity calendar; a Resource Dependent one's over each assignment window on its resource
    /// calendar (or, without a window, the resource calendar's working time inside the activity's dates).
    fn demand(&self, m: &Model<'_>, d: &Dates, i: usize) -> Result<Demand> {
        self.demand_at(m, i, d.es[i].zip(d.ef[i]), d.rd_early.get(&i), false)
    }

    /// The same on the late dates (the backward pass).
    fn late_demand(&self, m: &Model<'_>, d: &Dates, i: usize) -> Result<Demand> {
        self.demand_at(m, i, d.ls[i].zip(d.lf[i]), d.rd_late.get(&i), true)
    }

    fn demand_at(&self, m: &Model<'_>, i: usize, dates: Option<(Dt, Dt)>, windows: Option<&Vec<Option<resource_dependent::Window>>>, late: bool) -> Result<Demand> {
        let a = &m.acts[i];
        let mut out = Demand::new();
        if a.status == Status::Completed || !matches!(a.kind, Kind::Task | Kind::ResourceDependent) {
            return Ok(out);
        }
        let Some((es, ef)) = dates else { return Ok(out) };
        let rates = self.rates.get(a.id).map(Vec::as_slice).unwrap_or_default();
        if a.kind == Kind::Task {
            let intervals = m.cals[a.cal].intervals(es, ef)?;
            let cal = &m.cals[a.cal];
            for (resource, rate) in rates {
                // Run8-lev2 (the 25.12 release fz-s3462880 A1570, In Progress, RES2 186 units at 2/h = 93 h beside RES1's 147.5 h: the RES2 row's late
                // window is 93 working hours back from the activity's late finish, 30 Sep 08:45 - 12 Oct 11:45, and A1420 (RES2 1.5/h) is
                // leveled late up to 30 Sep 08:45; all 7 rows of lev-all whose own length is shorter than the activity's take their length
                // from its late finish). UNMEASURED: only the backward pass's late windows.
                // Run9-lev4: the forward (early) window too: books an In Progress row shorter than its activity from the activity's start
                // over its own length (fz-s3462880 A1570 RES2 2/h, 93 h of 147.5: early row 29 Jul 07:00 - 10 Aug 10:00 beside the activity's 17 Aug;
                // run9-fix iplen3.py, 25 of 25 short rows start with the activity). The lengths come from the file's own Units/Time
                // (`resources::level_compat`), not from the rate Schedule derived over the activity's duration (which gave every row the
                let own = self.lengths.get(a.id).and_then(|rows| rows.iter().find(|(r, _)| r == resource)).map(|(_, minutes)| *minutes);
                match own {
                    Some(minutes) if minutes > 0 && minutes < cal.pos(ef)? - cal.pos(es)? => {
                        if late {
                            let start = cal.start(cal.pos(ef)? - minutes)?;
                            out.push((resource.clone(), *rate, cal.intervals(start, ef)?));
                        } else {
                            let end = cal.finish(cal.pos(es)? + minutes)?;
                            out.push((resource.clone(), *rate, cal.intervals(es, end)?));
                        }
                    }
                    _ => out.push((resource.clone(), *rate, intervals.clone())),
                }
            }
            return Ok(out);
        }
        for (j, row) in a.rd.iter().enumerate() {
            let Some((_, rate)) = rates.iter().find(|(r, _)| r == row.resource_id()) else { continue };
            let Some(cal) = row.cal else { continue };
            // Run8-lev: a non-driving lagged assignment left no units by its lag has no demand
            // (`resource_dependent::nondriving_lag_fills`, fz-s7720473 A1240 RES4LABOR).
            if resource_dependent::nondriving_lag_fills(m, a, row)? {
                continue;
            }
            // Run8-lev: nor has one with no remaining units, whatever Units/Time it keeps: The 25.12 release fz-s7720473 A1200 (Fixed Duration
            // and Units, 6.5 h; RES4LABOR non-driving, 8 h lag, its 13 units gone at import): RES4 0 units at 2 an hour, a point,
            // and the activity levels at its early start Mon 12 Apr; once Schedule wrote that row's kept Units/Time (calc r8) it
            // booked 2 an hour of RES4 over the activity's whole span and went to Tue 15 Jun, 174 values of that file following.
            if row.no_remaining_units() {
                continue;
            }
            let window = windows.and_then(|w| w.get(j).copied().flatten()).unwrap_or((es, ef));
            out.push((row.resource_id().to_owned(), *rate, m.cals[cal].intervals(window.0, window.1)?));
        }
        Ok(out)
    }

    /// The end of the first piece where `demand` does not fit (`increased`: the overallocation limit), or None.
    fn first_conflict(&self, ledger: &Ledger, demand: &Demand, increased: bool, until: Option<Dt>) -> Result<Option<Dt>> {
        let mut first: Option<Dt> = None;
        for (resource, rate, intervals) in demand {
            let Some((limit, more)) = self.limits.get(resource.as_str()) else { continue };
            let limit = if increased { more } else { limit };
            // An assignment that exceeds every limit it can still reach never fits: it is left where it is.
            if over(*rate, reach_peak(limit, intervals, until)?)? {
                continue;
            }
            for (from, to) in intervals {
                if let Some((_, end)) = ledger.conflicts(resource, *from, *to, *rate, limit)?.first() {
                    first = Some(first.map_or(*end, |f| f.min(*end)));
                    break;
                }
            }
        }
        Ok(first)
    }

    /// Whether one of `demand`'s assignments exceeds its leveled resource's highest limit: it never fits, and reports
    /// the activity as one it cannot level.
    fn exceeds(&self, demand: &Demand, until: Option<Dt>) -> Result<bool> {
        self.exceeds_with(demand, until, false)
    }

    /// `exceeds` against the overallocation limits (`increased`) or the plain ones.
    fn exceeds_with(&self, demand: &Demand, until: Option<Dt>, increased: bool) -> Result<bool> {
        for (resource, rate, intervals) in demand {
            if let Some(limit) = self.limits.get(resource.as_str()).map(|(plain, more)| if increased { more } else { plain })
                && !intervals.is_empty()
                && over(*rate, reach_peak(limit, intervals, until)?)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The start of the last piece where `demand` does not fit, or None (the backward pass).
    fn last_conflict(&self, ledger: &Ledger, demand: &Demand) -> Result<Option<Dt>> {
        let mut last: Option<Dt> = None;
        for (resource, rate, intervals) in demand {
            let Some((limit, _)) = self.limits.get(resource.as_str()) else { continue };
            if over(*rate, window_peak(limit, intervals)?)? {
                continue;
            }
            for (from, to) in intervals.iter().rev() {
                if let Some((start, _)) = ledger.conflicts(resource, *from, *to, *rate, limit)?.last() {
                    last = Some(last.map_or(*start, |l| l.max(*start)));
                    break;
                }
            }
        }
        Ok(last)
    }

    /// Shift limits (S13): the time from which `demand` meets nothing but the limits' own daily pattern, or None when
    /// none of its leveled resources follows a shift. Forward, that is the latest of each demanded resource's last
    /// booking and last effective change; backward, the earliest of its first booking and first effective time (before
    /// which nothing is available). Past it a conflict comes back every day the same, so the search can stop.
    fn shift_quiet(&self, ledger: &Ledger, demand: &Demand, forward: bool) -> Option<Dt> {
        let mut shifted = false;
        let mut quiet: Option<Dt> = None;
        let mut take = |t: Dt| quiet = Some(quiet.map_or(t, |q| if forward { q.max(t) } else { q.min(t) }));
        for (resource, _, _) in demand {
            let Some((limit, _)) = self.limits.get(resource.as_str()) else { continue };
            shifted |= limit.is_shifted();
            if let Some(steps) = ledger.0.get(resource.as_str()) {
                let edge = if forward { steps.keys().next_back() } else { steps.keys().next() };
                if let Some(t) = edge {
                    take(*t);
                }
            }
            if let Some((first, last)) = limit.effective_span() {
                take(if forward { last } else { first });
            }
        }
        if !shifted {
            return None;
        }
        // A shifted resource with no booking and no dated change: any time is past every change.
        Some(quiet.unwrap_or(if forward { Dt::MIN } else { Dt::MAX }))
    }

    fn book(&self, ledger: &mut Ledger, demand: &Demand) -> Result<()> {
        for (resource, rate, intervals) in demand {
            if !self.limits.contains_key(resource.as_str()) {
                continue;
            }
            for (from, to) in intervals {
                ledger.book(resource, *from, *to, *rate)?;
            }
        }
        Ok(())
    }
}

/// Activities the leveler places: everything but Level of Effort and WBS Summary (their dates follow the others).
fn placed_kind(a: &Act<'_>) -> bool {
    !matches!(a.kind, Kind::LevelOfEffort | Kind::WbsSummary)
}

fn hours_between(start: Dt, end: Dt) -> i64 {
    (end - start).num_hours()
}

/// "Consider assignments in other projects with priority equal/higher than" (the standard behaviour 25.x help, Level Resources dialog box:
/// "Mark to include resource assignments in other projects within the range of the leveling priority you specify when
/// each other project's remaining assignment on a shared resource, as fixed demand at its remaining Units/Time over its
/// remaining dates on its own calendar, from the target's data date on (nothing is leveled before it). A started
/// assignment counts with its remaining work like an unstarted one. Peers outside the cutoff carry no assignments. The
/// checks are the closed-project scope's own (`leveling::closed_occupancy`), without its exact units-per-window rule:
/// The standard behaviour stores the remaining Units/Time rounded (16/17 as 0.941176470588235), and books that rate over the window.
fn closed_demand(request: &LevelingRequest, closed: &[ClosedProjectDemand], data_date: Dt) -> Result<Demand> {
    let mut out = Demand::new();
    let Some(scope) = request.closed_projects.as_ref() else {
        if !closed.is_empty() {
            return Err("Closed demand requires an explicit closed-project scope.".into());
        }
        return Ok(out);
    };
    if !(1..=100).contains(&scope.priority_cutoff) || closed.is_empty() || closed.len() != scope.projects.len() {
        return Err("Closed-project leveling requires resolved workspace source demand.".into());
    }
    let parse = |text: &str| Dt::parse_from_str(text, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Closed assignment date {text:?} is not YYYY-MM-DD HH:MM"));
    for (source, peer) in scope.projects.iter().zip(closed) {
        if source.project_id != peer.project_id || !(1..=100).contains(&peer.priority) {
            return Err("Closed-project demand does not match the requested projects.".into());
        }
        if peer.priority > scope.priority_cutoff {
            if !peer.reservations.is_empty() {
                return Err("Closed demand exceeds the requested priority cutoff.".into());
            }
            continue;
        }
        let mut ids = BTreeSet::new();
        if peer.calendars.iter().any(|c| !ids.insert(c.id.as_str())) {
            return Err("Closed-project calendars must have distinct IDs.".into());
        }
        let mut seen = BTreeSet::new();
        for row in &peer.reservations {
            if row.source_assignment_id.is_empty() || !seen.insert(row.source_assignment_id.as_str())
                || !source.resource_ids.values().any(|id| id == &row.resource_id)
            {
                return Err("Closed demand must have distinct assignments for mapped resources.".into());
            }
            let calendar = peer.calendars.iter().find(|c| c.id == row.calendar_id).ok_or("Closed-project calendar is missing.")?;
            if calendar.base_calendar_id.is_some() {
                return Err("Closed-project calendars must be resolved from their base calendar.".into());
            }
            let (start, finish) = (parse(&row.start)?, parse(&row.finish)?);
            let rate = if row.units_per_hour.trim().is_empty() { ZERO } else { Ratio::parse(&row.units_per_hour)? };
            // A zero or blank remaining Units/Time books nothing in the standard behaviour (F18-2): skipped, not refused, even when its
            // window was read as zero length (F21-3).
            if rate == ZERO {
                continue;
            }
            if start >= finish {
                return Err(format!("Closed project {}: assignment {} needs remaining dates that end after they start.", peer.project_id, row.source_assignment_id));
            }
            let from = start.max(data_date);
            if from >= finish {
                continue;
            }
            let origin = from.date() - chrono::Duration::days(14);
            let days = usize::try_from((finish.date() - origin).num_days() + 14)
.map_err(|_| "Closed assignment dates are outside the calculation horizon".to_owned())?;
            let intervals = super::CompatCalendar::new(calendar, origin, days)?.intervals(from, finish)?;
            out.push((row.resource_id.clone(), rate, intervals));
        }
    }
    Ok(out)
}

/// Level writes every Resource Dependent assignment from its crew's first working time at or after the activity's start,
/// not from the first time the activity calendar works too (the 25.12 release hds2-shift-cal-target / -crew-global / -shift-inside:
/// an In Progress A1020 and a not-started A1030 that Level leaves in place, early start Mon 06:00 on an 08:00 activity
/// calendar: assignment Mon 06:00, remaining 18 h, free float 34; SAM kept the Schedule's 08:00, 20 h, 36). A delayed
/// activity starts where both calendars work and is not shifted (R12 hds-shift-no-shift A1030 Fri 08:00;
/// a reference case Mon 08:00, not the crew's 06:00). Applied to an activity left at its release
/// when it is placed, before it is booked, and again after the placement (no change the second time).
fn crew_windows(m: &Model<'_>, ld: &mut Dates, i: usize) -> Result<()> {
    let (a, Some(es)) = (&m.acts[i], ld.es[i]) else { return Ok(()) };
    if a.kind != Kind::ResourceDependent || a.status == Status::Completed {
        return Ok(());
    }
    let Some(windows) = ld.rd_early.get(&i).cloned() else { return Ok(()) };
    let mut shifted = windows.clone();
    for (j, row) in a.rd.iter().enumerate() {
        let (Some((old_start, old_finish)), Some(cal)) = (windows.get(j).copied().flatten(), row.cal) else { continue };
        if row.window || row.lag_minutes() != 0 {
            continue;
        }
        let rc = &m.cals[cal];
        let start = rc.next_start(es)?;
        if start >= old_start {
            continue;
        }
        let length = rc.pos(old_finish)? - rc.pos(old_start)?;
        let finish = if length <= 0 { start } else { rc.finish(rc.pos(start)? + length)? };
        shifted[j] = Some((start, finish));
    }
    ld.rd_early.insert(i, shifted);
    Ok(())
}

/// Shift limits (S13): how far past the time a demand meets only its resources' daily shift pattern
/// (`Setup::shift_quiet`) the search for a placement goes before it stops. Two weeks cover every weekday of a weekly
/// calendar twice; an assignment that fits nowhere in them fits nowhere later.
const SHIFT_SEARCH: chrono::TimeDelta = chrono::TimeDelta::days(14);

/// Level one project on the rules. `rates` holds each activity's assignments with their remaining Units/Time as the
/// Schedule calculated them (resource ID, rate).
pub(crate) fn level(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    rates: &BTreeMap<String, Vec<(String, Ratio)>>,
    lengths: &BTreeMap<String, Vec<(String, i64)>>,
    request: &LevelingRequest,
    assigned_elsewhere: bool,
    closed: &[ClosedProjectDemand],
) -> Result<Leveled> {
    let data_date = Dt::parse_from_str(&p.project.data_date, "%Y-%m-%d %H:%M")
.map_err(|_| "The project's data date is not YYYY-MM-DD HH:MM".to_owned())?;
    let other_projects = closed_demand(request, closed, data_date)?;
    let projects = [p];
    let m = setup::build(&projects, s, None, &[], &[], &[directory])?;
    // The Schedule's dates on the same model.
    let mut cpm = Dates::new(&m);
    passes::forward(&m, &mut cpm)?;
    let fin = float::project_finishes(&m, &cpm, None)?;
    passes::backward(&m, &mut cpm, &fin)?;
    constraints::alap_pass(&m, &mut cpm, &fin.finishes)?;
    loe_wbs::summary_dates(&m, &mut cpm)?;
    // A task whose remaining duration came from its Expected Finish keeps the remaining duration the Schedule gave it when
    // Level moves it: The 25.12 release fz-s5728419 A2720 (Expected Finish 23 Jan, 236 h from 23 Dec) is delayed to 9 Feb 08:00 and
    // ends 9 Mar 12:00, 236 h later ("delayed due to resource leveling"), where the Expected Finish would leave it no
    // duration. Only a move past a conflict uses that model (`moved`); a task Level leaves at its release keeps
    // the Schedule's own placement (fz-s1547402 A1080, Finish On with an Expected Finish, stays at 19 Jan 07:00).
    let mut moved = setup::build(&projects, s, None, &[], &[], &[directory])?;
    let mut kept = Vec::new();
    for (i, a) in m.acts.iter().enumerate() {
        if a.kind != Kind::Task || a.status == Status::Completed || a.expect.is_none() {
            continue;
        }
        if let (Some(es), Some(ef)) = (cpm.es[i], cpm.ef[i]) {
            let cal = &m.cals[a.cal];
            kept.push((i, (cal.pos(ef)? - cal.pos(es)?).max(0)));
        }
    }
    for (i, minutes) in kept {
        moved.acts[i].remaining = minutes;
        moved.acts[i].expect = None;
    }
    let moved = moved;

    // Leveled resources and their limits. Without within float the standard behaviour ignores the overallocation percent.
    let within = request.within_total_float;
    let multiplier = match &request.overallocation_percent {
        Some(percent) if within => {
            let (value, scale) = sam_domain::costs::decimal(percent)
.map_err(|_| "Overallocation must be a nonnegative decimal percentage")?;
            (value > 0).then(|| -> Result<Ratio> {
                Ratio(1, 1).add(Ratio::new(value, 10u128.pow(scale))?.multiply(Ratio(1, 100))?)
            }).transpose()?
        }
        _ => None,
    };
    let selected: Option<BTreeSet<&str>> = request.selected_resource_ids.as_ref().map(|ids| ids.iter().map(String::as_str).collect());
    let mut limits = BTreeMap::new();
    for resource in directory {
        if resource.resource_type == ResourceType::Material || selected.as_ref().is_some_and(|ids| !ids.contains(resource.id.as_str())) {
            continue;
        }
        // A resource without a Max Units/Time is not leveled (unverified).
        let Ok(limit) = Limit::of(resource).map(Limit::open_start) else { continue };
        let more = limit.scaled(multiplier)?;
        limits.insert(resource.id.as_str(), (limit, more));
    }
    let setup = Setup { limits, rates, lengths };

    let ranks: BTreeMap<&str, i32> = request.priorities.iter().map(|r| (r.activity_id.as_str(), r.priority)).collect();
    let default_rank = if ranks.is_empty() { 0 } else { 2 };
    let rank = |i: usize| ranks.get(m.acts[i].id).copied().unwrap_or(default_rank);
    let preserved_float = i64::from(request.minimum_preserved_float_hours.unwrap_or(0)) * 60;

    // Forward: one activity at a time in priority order.
    let n = m.n();
    let mut ld = Dates::new(&m);
    let mut ledger = Ledger::default();
    // The other projects' assignments are fixed: booked before anything of this project is placed.
    setup.book(&mut ledger, &other_projects)?;
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut unable = Vec::new();
    let mut overallocated = Vec::new();
    let mut delays: BTreeMap<usize, (Dt, Dt)> = BTreeMap::new();
    // Activities Level moved past a conflict: their assignments start where both calendars work (`crew_windows` skips them).
    let mut delayed = vec![false; n];
    // Run8-lev: a start link into a started activity that holds nothing in the forward pass (Progress Override, or Retained
    // Logic with both progress flags: `progress::pred_bound`) does not hold its turn either: The 25.12 release fz-s4376650 (Progress
    // Override) levels In Progress 0020 (Low, RES2 0.25, out of sequence behind not-started 0013 and 0019) in its Activity ID turn,
    // 7 May 13:00, before Low 0026 (RES2 1.5), which then goes to 10 May 17:00; SAM waited for 0013 / 0019, booked 0026 first at
    // 10 May 08:30 and pushed 0020 to 10 May 13:00.
    let unbinding = |e: usize| {
        let edge = &m.edges[e];
        let succ = &m.acts[edge.succ];
        edge.link.to_start() && ((!m.options.retained && !m.options.actual_dates && succ.status == Status::InProgress)
            || (m.options.override_started_links && succ.status != Status::NotStarted))
    };
    let ready = |done: &[bool], i: usize| m.preds[i].iter().all(|&e| {
        let j = m.edges[e].pred;
        done[j] || !placed_kind(&m.acts[j]) || unbinding(e)
    });
    // Order: completed activities first (no demand), then every open activity, In Progress or not, by
    // priority rank and Activity ID compared without case. The 25.12 release levels In Progress work too: fz-s3462880 lists seven In
    // Progress activities "delayed due to resource leveling" (A1270, A1290, A1300, A1320, A1490, A1550, A1590), placed after
    // not-started A1160, which keeps its 29 Jul start (SAM booked the started ones first and delayed A1160 to 17 Aug); 22 In
    // Progress activities of 11 lev-all cases are in that list (hds2-shift-cal-no-shift A1030 too). fz-s3955271: not-started
    // a.8-b goes before T/9 (a < T without case), so In Progress A1110 behind it is booked first and holds T/9 to 28 Mar.
    let lower: Vec<String> = m.acts.iter().map(|a| a.id.to_ascii_lowercase()).collect();
    // Completed activities are placed before anything else, on the Schedule's dates, whatever their predecessors: a
    // completed activity behind an In Progress one (out of sequence) held its successors back until that In Progress
    // itself behind In Progress ACT-0114, keeps its 22 Oct start in the standard behaviour; SAM placed it 210th, after the Lowest-priority RES2
    // work that cannot be leveled, and delayed it to 3 Dec).
    for (i, a) in m.acts.iter().enumerate() {
        if a.status == Status::Completed && placed_kind(a) {
            ld.es[i] = cpm.es[i];
            ld.ef[i] = cpm.ef[i];
            ld.rem[i] = cpm.rem[i];
            ld.mandatory_override[i] = cpm.mandatory_override[i];
            if let Some(windows) = cpm.rd_early.get(&i) {
                ld.rd_early.insert(i, windows.clone());
            }
            done[i] = true;
            order.push(i);
        }
    }
    // A not-started activity whose early dates a Mandatory Start or Mandatory Finish places is not leveled: The standard behaviour keeps it on
    // the Schedule's dates, books its demand before anything else is leveled and reports it neither as delayed nor as one it
    // stays 16 Aug 13:45 to 17 Aug 17:00 and is in no leveling list; In Progress A1290, RES3 0.5/h for 221 h, Activity ID far
    // below A1650's, is placed after it, from 18 Aug 07:00, so A1320 and A1340 keep RES1 on 10 and 12 Aug. Booked at its
    // Activity ID turn, SAM put A1290 at 11 Aug 15:00 and moved A1320, A1340 and 25 successors a week. The six such activities
    // of the 56 lev-all cases keep their Schedule dates in the standard behaviour: fz-s2169792 a.59-b, fz-s5511811 A1300 and A1750, fz-s8443607
    // A1600, fz-s9104863 A1010). A Start On activity is leveled in its turn (fz-s1462343 A1240, fz-s5728419 A2510 are listed
    // as ones cannot level), and so is In Progress work (fz-s3462880 A1570, Mandatory Finish not met, books nothing early).
    let mut prebooked = vec![false; n];
    for (i, a) in m.acts.iter().enumerate() {
        if done[i] || a.status != Status::NotStarted || !matches!(a.kind, Kind::Task | Kind::ResourceDependent)
            || (a.has(Cstr::MandatoryStart).is_none() && !a.mandatory_finish_places_early())
        {
            continue;
        }
        let (Some(_), Some(_)) = (cpm.es[i], cpm.ef[i]) else { continue };
        ld.es[i] = cpm.es[i];
        ld.ef[i] = cpm.ef[i];
        ld.rem[i] = cpm.rem[i];
        ld.mandatory_override[i] = cpm.mandatory_override[i];
        if let Some(windows) = cpm.rd_early.get(&i) {
            ld.rd_early.insert(i, windows.clone());
        }
        crew_windows(&m, &mut ld, i)?;
        let demand = setup.demand(&m, &ld, i)?;
        setup.book(&mut ledger, &demand)?;
        // Its successors still wait for its turn in the order (fz-s2169792, measure M1: with a.59-b counted as placed at the
        // start, its SF successor 62, one cannot level, became ready at once and, Activity ID 62 before A1200, was booked
        // ahead of In Progress A1200 and A1300; they and 48, A1560 and A1630 moved 2 to 4 weeks past the standard dates, 36 values).
        prebooked[i] = true;
    }
    // An activity with no demand on a leveled resource is not leveled: it takes its dates from its predecessors as soon as
    // only RES2 leveled: Lowest ACT-0189, RES1 only, keeps its Schedule dates and Top ACT-0192 behind it is placed
    // from its release, when Top ACT-0218 frees RES2, before High ACT-0193 and Low In Progress ACT-0244,
    // which then waits for ACT-0193 until 1 Dec 08:00. SAM held ACT-0189 for its Lowest rank, placed ACT-0192 109th and
    // pushed it to 14 Dec behind ACT-0244. Lowest ACT-0073, with RES2, still waits for its rank: Top ACT-0083 behind it
    // starts when ACT-0244 ends, 9 Dec 17:00 as expected).
    let leveled_demand: Vec<bool> = m.acts.iter().map(|a| matches!(a.kind, Kind::Task | Kind::ResourceDependent)
        && a.status != Status::Completed
        && rates.get(a.id).is_some_and(|rows| rows.iter().any(|(r, rate)| *rate != ZERO && setup.limits.contains_key(r.as_str()))))
.collect();
    loop {
        let next = (0..n)
.filter(|&i| !done[i] && placed_kind(&m.acts[i]) && ready(&done, i))
.min_by_key(|&i| (leveled_demand[i], rank(i), lower[i].as_str(), m.acts[i].id));
        let Some(i) = next else { break };
        done[i] = true;
        order.push(i);
        // A Mandatory activity booked before leveling keeps those dates and that booking.
        if prebooked[i] {
            continue;
        }
        let a = &m.acts[i];
        // Run9-lev4: a not-started As Late As Possible activity keeps the date Schedule's ALAP pass gave it as its release: Level
        // moves it later only for its predecessors or a conflict, never back to its logic date. The 25.12 release lev-all: 7 of the 8
        // not-started ALAP activities level to their scheduled (ALAP) start, with SAM at the logic date in 5 of them (fz-s5375150
        // A1580 1 Dec 08:00, SAM; fz-s3133896 ACT-0023 17 Apr, SAM 23 Mar; fz-s4376650 ACT-0024 4 Jun, SAM 19 May;
        // fz-s4610725 ACT-0004 4 Mar 14:30, SAM 3 Mar 06:00; fz-s8330389 A1740 9 Apr 15:45, SAM 8 Apr); fz-s9748898 A2630 (ALAP
        // early 4 Jan) moves on to 3 Feb behind its predecessors.
        let floor = (a.status == Status::NotStarted && matches!(a.kind, Kind::Task | Kind::ResourceDependent)
            && a.has(Cstr::AsLateAsPossible).is_some()).then(|| cpm.es[i]).flatten();
        passes::forward_one(&m, &mut ld, i, floor)?;
        let release = ld.es[i];
        if a.status != Status::Completed && matches!(a.kind, Kind::Task | Kind::ResourceDependent) {
            let latest = match (within, cpm.ls[i]) {
                (true, Some(ls)) => Some(if preserved_float > 0 { m.cals[a.cal].add(ls, -preserved_float)? } else { ls }),
                _ => None,
            };
            // An activity with an assignment above its resource's limit is not leveled at all: The standard behaviour leaves it at its release
            // (its predecessors' leveled dates), books it and lists it as one it cannot level, without delaying it for its
            // 25 Jan 13:30 although A2450 holds RES1 until 8 Feb; its successor A2870, RES5 1.5/h against 1/h, stays at
            // 1 Feb 13:30 against RES3; both in level.log "cannot be leveled"). SAM delayed both for the fitting assignments.
            // Run8-lev: judged over the reach the activity can still move to (`reach_peak`): within float its window end
            // moved to its latest start, otherwise every later dated rate.
            let released = setup.demand(&m, &ld, i)?;
            let until = latest.map(|l| {
                let from = released.iter().flat_map(|(_, _, w)| w.iter().map(|x| x.0)).min();
                let to = released.iter().flat_map(|(_, _, w)| w.iter().map(|x| x.1)).max();
                match (from, to) {
                    (Some(f), Some(t)) if l > f => t + (l - f),
                    (_, Some(t)) => t,
                    _ => l,
                }
            });
            let mut cannot = setup.exceeds(&released, until)?;
            // Run8-lev: within float with an overallocation percent, an assignment above its resource's limit that fits the
            // increased one is leveled against that limit from the start (and reported as overallocated within float), when the
            // activity has float to move in: The 25.12 release fz-s4376650 0026 (RES2 1.5/h against 1/h, +50%, total float 138.5 h):
            // "delayed due to resource leveling" and "overallocated within float", 10 May 08:30 -> 17:00 where RES2 is free;
            // 0009 (1.5/h, total float -34 h) stays "cannot be leveled". SAM kept 0026 at its release beside 0040's 1/h.
            let mut increased = false;
            if cannot && multiplier.is_some() && latest.zip(release).is_some_and(|(l, r)| l > r) && !setup.exceeds_with(&released, until, true)? {
                cannot = false;
                increased = true;
                overallocated.push(a.id.to_owned());
            }
            if cannot {
                unable.push(a.id.to_owned());
            }
            let mut guard = 0usize;
            let mut stuck: Option<Dt> = None;
            loop {
                if cannot {
                    break;
                }
                guard += 1;
                if guard > 200_000 {
                    return Err(format!("{}: no leveled placement found within the calculation horizon", a.id));
                }
                let demand = setup.demand(&m, &ld, i)?;
                let Some(after) = setup.first_conflict(&ledger, &demand, increased, until)? else { break };
                // Shift limits (S13): past every booking and dated change the conflict is the shift's own daily pattern.
                // When two weeks of it give no fit, the assignment fits nowhere (a period's Max Units/Time is below its
                // Units/Time; the standard help: "The minimum resource availability for every shift must satisfy the minimum
                // demand for the resource so that the resource can be leveled properly"). It stays at its release and
                // is reported as not leveled, like an assignment above every limit (R12 hds-shift-shift-rates).
                if let (Some(quiet), Some(start)) = (setup.shift_quiet(&ledger, &demand, true), ld.es[i])
                    && start >= quiet
                {
                    let since = *stuck.get_or_insert(start);
                    if start - since > SHIFT_SEARCH {
                        if !unable.iter().any(|id| id == a.id) {
                            unable.push(a.id.to_owned());
                        }
                        passes::forward_one(&m, &mut ld, i, floor)?;
                        break;
                    }
                }
                let before_move = ld.es[i];
                passes::forward_one(&moved, &mut ld, i, Some(floor.map_or(after, |f| f.max(after))))?;
                // A date the activity cannot leave (a Mandatory or Start On constraint, an Expected date) does not move to
                // the conflict's end: The standard behaviour leaves such an activity where the Schedule put it and lists it as not leveled
                // (fz-s2169792 a.59-b, Mandatory Start 2 Aug 06:00), never refusing the project.
                if let (Some(was), Some(now)) = (before_move, ld.es[i])
                    && now <= was
                {
                    if multiplier.is_some() && !increased {
                        increased = true;
                        overallocated.push(a.id.to_owned());
                        passes::forward_one(&m, &mut ld, i, floor)?;
                        continue;
                    }
                    if !unable.iter().any(|id| id == a.id) {
                        unable.push(a.id.to_owned());
                    }
                    passes::forward_one(&m, &mut ld, i, floor)?;
                    break;
                }
                if let (Some(limit), Some(start)) = (latest, ld.es[i])
                    && start > limit
                {
                    if multiplier.is_some() && !increased {
                        // Within float, retry the float window once with the overallocation limit (SAM's reading).
                        increased = true;
                        overallocated.push(a.id.to_owned());
                    } else {
                        if !unable.iter().any(|id| id == a.id) {
                            unable.push(a.id.to_owned());
                        }
                        passes::forward_one(&m, &mut ld, i, floor)?;
                        break;
                    }
                    passes::forward_one(&m, &mut ld, i, floor)?;
                }
            }
            if let (Some(base), Some(rel), Some(start)) = (cpm.es[i], release, ld.es[i])
                && start != base
            {
                delays.insert(i, (base, rel.max(base).min(start)));
            }
            delayed[i] = ld.es[i] != release;
        }
        // A1030 waits for In Progress A1020's crew booking to end at 10:00 (A1020's assignment from 06:00); booked from 08:00,
        // as the Schedule placed it, A1020 held the crew to 12:00 and A1030 with its successors started two hours late.
        // Only for an activity left at its release: one moved past a conflict starts where both calendars work (the 25.12 release
        // a reference case, delayed to Mon 3 May 08:00 on its 08:00 activity calendar, not the
        // crew's 06:00; shifting it held the crew from 06:00 and moved A1090 and A1010 two hours early, END-RUN3 +12).
        if !delayed[i] {
            crew_windows(&m, &mut ld, i)?;
        }
        let demand = setup.demand(&m, &ld, i)?;
        setup.book(&mut ledger, &demand)?;
    }
    // Every Resource Dependent assignment from its crew's own start (`crew_windows`; no change where placement did it).
    for i in (0..n).filter(|&i| !delayed[i]) {
        crew_windows(&m, &mut ld, i)?;
    }
    // Run9-lev4: with the scheduled dates not preserved, a completed activity whose predecessor Level moved later takes its early
    // dates from that predecessor's leveled dates (retained logic puts it at the latest bound, as in Schedule), not from the
    // Schedule: The 25.12 release fz-s3342332 (preserve off) completed A1670 (FF 0 from A1630, which Level moved to) and its SS
    // successors A1690 / A1710 (completed): early dates, SAM kept the Schedule's 21 Oct 10:30. The other 341 completed
    // activities of the preserve-off cases keep theirs (no predecessor moved), so only one whose predecessor moved is redone, and
    // only to a later date. Placed activities' dates are untouched.
    if request.preserve_scheduled_dates == Some(false) {
        let mut moved_pred = vec![false; n];
        for j in 0..n {
            moved_pred[j] = m.acts[j].status != Status::Completed && placed_kind(&m.acts[j]) && (ld.es[j] != cpm.es[j] || ld.ef[j] != cpm.ef[j]);
        }
        for &i in &m.order {
            if m.acts[i].status != Status::Completed || !placed_kind(&m.acts[i]) || !m.preds[i].iter().any(|&e| moved_pred[m.edges[e].pred]) {
                continue;
            }
            let keep = (ld.es[i], ld.ef[i]);
            passes::forward_one(&m, &mut ld, i, None)?;
            if (ld.es[i], ld.ef[i]) > keep {
                moved_pred[i] = true;
            } else {
                (ld.es[i], ld.ef[i]) = keep;
            }
        }
    }
    loe_wbs::forward(&m, &mut ld)?;
    let lfin = float::project_finishes(&m, &ld, None)?;

    let preserve = request.preserve_scheduled_dates != Some(false);
    if preserve {
        ld.ls.clone_from(&cpm.ls);
        ld.lf.clone_from(&cpm.lf);
        ld.rd_late = cpm.rd_late.clone();
    } else {
        // Backward: the reverse order, each activity as late as its successors and the resources allow.
        let mut back = Ledger::default();
        setup.book(&mut back, &other_projects)?;
        let mut placed = vec![false; n];
        let ready_back = |placed: &[bool], i: usize| m.succs[i].iter().all(|&e| {
            let j = m.edges[e].succ;
            // (Progress Override only: `progress::backward_successor_bounds` drops those links, Retained Logic keeps them.)
            placed[j] || !placed_kind(&m.acts[j])
                || (m.edges[e].link.to_start() && !m.options.retained && !m.options.actual_dates && m.acts[j].status == Status::InProgress)
        });
        loop {
            let next = (0..n)
.filter(|&i| !placed[i] && placed_kind(&m.acts[i]) && ready_back(&placed, i))
                // As forward (`leveled_demand`): an activity with no demand on a leveled resource takes its late dates as soon as
                // its successors are placed.
                // Run8-lev: In Progress work in the same order as not-started work (the mirror of the forward order since
                // level4 root 7), not after it: The 25.12 release fz-s3342332 (preserve off, RES1 1/h): In Progress A1630 (late -
                // 6 Dec) and A1870 hold RES1 before not-started A1570 (160 h at 1/h, lowest ID) is placed, so A1570's late
                // dates go back to 17 Aug - 15 Sep before A1660; SAM placed A1570 first at its successor's - 9 Dec.
.max_by_key(|&i| (!leveled_demand[i], m.acts[i].status != Status::Completed, rank(i), lower[i].as_str(), m.acts[i].id));
            let Some(i) = next else { break };
            placed[i] = true;
            passes::backward_one(&m, &mut ld, &lfin.late_bounds, i, None)?;
            // Run8-lev: In Progress work is leveled backward too, as forward (level4 root 7): The 25.12 release fz-s3462880 (preserve off)
            // In Progress A1290 (221 h, RES1 0.5 + RES3 0.5) late 17 Jun - 15 Jul, behind the later work that holds both crews;
            // SAM kept its successor's 10 Sep - 9 Oct.
            if m.acts[i].status != Status::Completed && matches!(m.acts[i].kind, Kind::Task | Kind::ResourceDependent) {
                // An activity cannot level is not leveled backward either: it keeps the late dates its successors give
                // (the 25.12 release fz-s3462880 level.log: the seven "cannot be leveled" activities are the seven "cannot be leveled
                let cannot = setup.exceeds(&setup.late_demand(&m, &ld, i)?, Some(Dt::MIN))?;
                let mut guard = 0usize;
                let mut stuck: Option<Dt> = None;
                loop {
                    if cannot {
                        break;
                    }
                    guard += 1;
                    if guard > 200_000 {
                        return Err(format!("{}: no leveled late placement found within the calculation horizon", m.acts[i].id));
                    }
                    let demand = setup.late_demand(&m, &ld, i)?;
                    let Some(before) = setup.last_conflict(&back, &demand)? else { break };
                    // Shift limits (S13), as forward: before every booking and the first effective time only the
                    // shift's pattern (or nothing available) is left; two weeks without a fit keep the late dates
                    // the successors give.
                    if let (Some(quiet), Some(finish)) = (setup.shift_quiet(&back, &demand, false), ld.lf[i])
                        && finish <= quiet
                    {
                        let since = *stuck.get_or_insert(finish);
                        if since - finish > SHIFT_SEARCH {
                            passes::backward_one(&m, &mut ld, &lfin.late_bounds, i, None)?;
                            break;
                        }
                    }
                    let before_move = ld.lf[i];
                    passes::backward_one(&m, &mut ld, &lfin.late_bounds, i, Some(before))?;
                    // A late date pinned by a constraint stays (as forward).
                    if let (Some(was), Some(now)) = (before_move, ld.lf[i])
                        && now >= was
                    {
                        passes::backward_one(&m, &mut ld, &lfin.late_bounds, i, None)?;
                        break;
                    }
                }
            }
            // Run8-lev3: with preserved dates off, a not-started Resource Dependent
            // activity whose only constraint is a Start On or After takes its late start from that date when the logic puts it
            // earlier, its late finish the date plus its leveled early span: The 25.12 release fz-s5703016 ACT-0243 (Start On or After
            // 9 Dec 08:00, RES1 not leveled): late 9 Dec 08:00 - 22 Dec 17:00, float 0, where the logic bound is 9 -
            // (float -176); the 94 late values of that file follow from it. Task activities with the constraint keep their
            // logic dates (same file: -40 h, 312 h) and so do the preserve-on cases (fz-s5375150 T/24, fz-s7720473 A1510).
            // End pass r8: ACT-0243 also carries a Finish On or Before (secondary constraint), so the Start On or After is
            // the PRIMARY constraint (the standard behaviour takes the late finish from a primary Finish On or Before: ACT-0211 / 0254), any secondary one must be Finish On or Before.
            let sooa = {
                let c = m.acts[i].constraints.as_slice();
                match c.first().filter(|(k, _)| matches!(k, Cstr::StartOnOrAfter)) {
                    Some((_, Some(d))) if c.iter().all(|(k, _)| matches!(k, Cstr::StartOnOrAfter | Cstr::FinishOnOrBefore)) => Some(*d),
                    _ => None,
                }
            };
            if let (Kind::ResourceDependent, Status::NotStarted, Some(date)) = (m.acts[i].kind, m.acts[i].status, sooa)
                && let (Some(es), Some(ef), Some(ls)) = (ld.es[i], ld.ef[i], ld.ls[i])
            {
                let cal = &m.cals[m.acts[i].cal];
                let start = cal.next_start(date)?;
                if ls < start {
                    let span = (cal.pos(ef)? - cal.pos(es)?).max(0);
                    let finish = cal.add(start, span)?;
                    ld.ls[i] = Some(start);
                    ld.lf[i] = Some(finish);
                    if let Some(windows) = ld.rd_late.get(&i).cloned() {
                        let mut moved = windows.clone();
                        for (j, row) in m.acts[i].rd.iter().enumerate() {
                            let (Some((old_start, old_finish)), Some(rc)) = (windows.get(j).copied().flatten(), row.cal) else { continue };
                            let rc = &m.cals[rc];
                            let at = rc.next_start(start)?;
                            let length = rc.pos(old_finish)? - rc.pos(old_start)?;
                            moved[j] = Some((at, if length <= 0 { at } else { rc.finish(rc.pos(at)? + length)? }));
                        }
                        ld.rd_late.insert(i, moved);
                    }
                }
            }
            let demand = setup.late_demand(&m, &ld, i)?;
            setup.book(&mut back, &demand)?;
        }
        loe_wbs::backward(&m, &mut ld, &lfin.late_bounds)?;
    }
    loe_wbs::summary_dates(&m, &mut ld)?;

    // Longest Path on the leveled dates; with preserved dates also from the scheduled finishers.
    let longest = s.critical_method == "longest_path";
    let mut plan = longest_path::plan(&m, longest, None, &[], &[], assigned_elsewhere);
    let seeds: Vec<usize> = if preserve {
        (0..n).filter(|&i| cpm.ef[i].is_some() && cpm.ef[i] == Some(fin.finishes[m.acts[i].project]) && !m.loe(i)
            && m.acts[i].kind != Kind::WbsSummary).collect()
    } else {
        Vec::new()
    };
    longest_path::trace_seeded(&m, &ld, &lfin.finishes, &mut plan, &seeds)?;
    driving_flag::trace(&m, &mut plan);
    let leveled = output::assemble(&m, &ld, &lfin, &plan, None)?.remove(0);

    // A not-started Resource Dependent activity's Remaining Duration: the activity calendar's working time across the
    // remaining dates written for it (its assignments' span, else its leveled early dates).
    let by_id: BTreeMap<&str, &ActivityResult> = leveled.activities.iter().map(|r| (r.key.activity.as_str(), r)).collect();
    let mut rd_remaining = BTreeMap::new();
    for a in m.acts.iter().filter(|a| a.kind == Kind::ResourceDependent
        && (a.status == Status::NotStarted || a.status == Status::InProgress && a.rd.iter().all(|row| row.lag_minutes() == 0))) {
        let Some(values) = by_id.get(a.id).map(|r| &r.values) else { continue };
        let date = |own: &str, early: &str| {
            let text = |key: &str| values.get(key).filter(|t| !t.is_empty());
            text(own).or_else(|| text(early)).and_then(|t| Dt::parse_from_str(t, "%Y-%m-%d %H:%M").ok())
        };
        if let (Some(start), Some(finish)) = (date("restart_date", "early_start_date"), date("reend_date", "early_end_date")) {
            let cal = &m.cals[a.cal];
            rd_remaining.insert(a.id.to_owned(), output::hours((cal.pos(finish)? - cal.pos(start)?).max(0)));
        }
    }

    let text = |t: Option<Dt>| opt_format(t).unwrap_or_default();
    let mut rows = Vec::new();
    for (placement, &i) in order.iter().enumerate() {
        let a = &m.acts[i];
        let cal = &m.cals[a.cal];
        let float = |es: Option<Dt>, ef: Option<Dt>, ls: Option<Dt>, lf: Option<Dt>| -> Result<Option<i64>> {
            Ok(match (es, ef, ls, lf) {
                (Some(es), Some(ef), Some(ls), Some(lf)) => {
                    let (start, finish) = (cal.pos(ls)? - cal.pos(es)?, cal.pos(lf)? - cal.pos(ef)?);
                    Some(match m.options.float {
                        Float::Start => start,
                        Float::Finish => finish,
                        Float::Smallest => start.min(finish),
                    } / 60)
                }
                _ => None,
            })
        };
        let resources = setup.rates.get(a.id).cloned().unwrap_or_default();
        rows.push(LevelingActivity {
            activity_id: a.id.to_owned(),
            priority: rank(i),
            placement_order: placement + 1,
            baseline_start: text(cpm.es[i]),
            baseline_finish: text(cpm.ef[i]),
            proposed_start: text(ld.es[i]),
            proposed_finish: text(ld.ef[i]),
            delay_elapsed_hours: match (cpm.es[i], ld.es[i]) {
                (Some(base), Some(start)) => hours_between(base, start),
                _ => 0,
            },
            delay: delays.get(&i).and_then(|(base, release)| {
                let start = ld.es[i]?;
                Some(LevelingDelay {
                    predecessor_elapsed_hours: hours_between(*base, *release),
                    resource_elapsed_hours: hours_between(*release, start),
                })
            }),
            curve_spread_resource_ids: Vec::new(),
            remaining_rates: resources.iter().map(|(r, rate)| LevelingRate { resource_id: r.clone(), units_per_hour: rate.text() }).collect(),
            late_start: opt_format(ld.ls[i]),
            late_finish: opt_format(ld.lf[i]),
            total_float_hours: float(cpm.es[i], cpm.ef[i], cpm.ls[i], cpm.lf[i])?,
            leveled_total_float_hours: float(ld.es[i], ld.ef[i], ld.ls[i], ld.lf[i])?,
        });
    }
    rows.sort_by(|x, y| x.activity_id.cmp(&y.activity_id));
    unable.sort();
    overallocated.sort();
    Ok(Leveled {
        leveled,
        rows,
        unable_to_level: unable,
        overallocated_within_float: overallocated,
        leveled_finish: lfin.finishes.first().map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
        rd_remaining,
    })
}
