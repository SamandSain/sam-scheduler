//! Longest Path membership: the guard that admits a network,
//! the trace of driving links, and the values saved on each activity.
use super::*;

/// Membership value written when Longest Path is selected on a network outside
/// the bounded Longest Path profile.
pub const LONGEST_NOT_CALCULATED: &str = "not_calculated";
/// The Longest Path flag (TASK.driving_path_flag, Y or N) saved on every activity of a project whose critical
/// activities are defined by Total Float: The 25.12 release writes the flag whatever defines critical (every
/// activity of the 14 Total Float coverage development cases whose inputs carry none; on the public Total Float files
/// it rewrote the inputs' flags, as pub-mpxj-percent-complete-8-4's N to Y). SAM traces it as for a Longest Path
/// request and saves it only where that trace is admitted; elsewhere the file's flag stays.
pub const DRIVING_PATH_FLAG_KEY: &str = "sam_driving_path_v1";
pub const LONGEST_NOT_CALCULATED_REASON: &str = "Longest Path membership is not calculated for this schedule: it is outside what SAM has checked. Dates and float are calculated normally; no activity is marked critical by Longest Path.";
thread_local! {
    static LONGEST_PROBE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Test and qualification harness only: while `f` runs on this thread, a Longest Path
/// calculation outside the admitted profile also saves its traced membership as
/// `sam_longest_path_probe_v1` on every activity. The saved `sam_longest_path_v1` and the
/// dates and float are never changed by it.
#[doc(hidden)]
pub fn with_longest_probe<R>(f: impl FnOnce() -> R) -> R {
    let was = LONGEST_PROBE.with(|p| p.replace(true));
    let r = f();
    LONGEST_PROBE.with(|p| p.set(was));
    r
}

/// What was asked for and how it resolved; the trace fills `member`.
pub(super) struct Plan {
    pub(super) requested: bool,
    pub(super) reason: Option<&'static str>,
    pub(super) outside_profile: bool,
    pub(super) probe: bool,
    special_network: bool,
    pub(super) member: Vec<bool>,
    /// Per activity, its driving predecessors (driving_flag.rs); empty until traced.
    pub(super) driving: Vec<String>,
    pub(super) driving_edges: Vec<bool>,
    /// A group Schedule at the latest finish of all opened projects (B04): the path ends there.
    pub(super) group_finish: Option<Dt>,
    /// Why a Longest Path request on this network would not be calculated (`reason` when requested).
    flag_reason: Option<&'static str>,
    /// Without a request: the traced membership for the saved flag (`DRIVING_PATH_FLAG_KEY`), when admitted.
    pub(super) flag_member: Option<Vec<bool>>,
}

pub(super) fn plan(
    m: &Model<'_>,
    requested: bool,
    group_finish: Option<Dt>,
    interproject_relationships: &[InterprojectRelationship],
    closed_links: &[ClosedProjectLink],
    _assigned_elsewhere: bool,
) -> Plan {
    let special_network = m.acts.iter().any(|a| {
        a.kind == Kind::LevelOfEffort
            || constraints::mandatory_start(a).is_some()
            || constraints::mandatory_finish(a).is_some()
    });
    // Level of Effort or Mandatory constraints beside two open projects joined by relationships stay calculated: The 25.12 release wrote
    // the Longest Path flag on every activity of the cross-linked fuzz file fz-s7125793 (Level of Effort and a Mandatory
    // Finish; 38 flags SAM left blank; reffuzz R1, one file). Group Schedule at the latest finish and links to closed projects
    // have no answer beside them, so those stay not calculated (review F26-3).
    let _ = interproject_relationships;
    let mixed_scope = group_finish.is_some() || !closed_links.is_empty();
    let flag_reason = (special_network && mixed_scope).then_some(
        "Longest Path membership is not calculated for this combination of Level of Effort or Mandatory constraints with group or external scheduling.",
);
        // External Early Start and Late Finish dates beside Level of Effort or Mandatory constraints no longer keep it from
        // being traced: The 25.12 release wrote the Longest Path flag on every activity of the public corpus files a reference case, a reference case, a reference case
        // and a reference case. Calc8c.
        // Hour, Material and Resource Dependent assignments no longer keep membership from being
        // traced beside Level of Effort or Mandatory constraints: The 25.12 release marks the path there and
        // with no other development value changed.
        // A Resume Date no longer keeps it from being traced either: The 19.12 release marked the path in a real-world schedules
    let reason = flag_reason.filter(|_| requested);
    Plan {
        requested,
        reason,
        outside_profile: reason.is_some(),
        probe: false,
        special_network,
        member: vec![],
        driving: vec![],
        driving_edges: vec![],
        group_finish,
        flag_reason,
        flag_member: None,
    }
}

impl Model<'_> {
    /// Apply the Longest Path endpoint rules on top of the ordinary bound check.
    pub(super) fn longest_drives(&self, edge: &Edge, d: &Dates) -> Result<bool> {
        self.longest_drives_with(edge, d, true)
    }

    /// `longest_drives` without the flag rule that takes every unfinished direct predecessor of a Not Started Level of Effort:
    /// whether a link into the LOE ties its dates, which the float path head choice reads (the 25.12 release fz-s2297324 A1380, fz-s1491565).
    pub(super) fn loe_link_ties(&self, edge: &Edge, d: &Dates) -> Result<bool> {
        self.longest_drives_with(edge, d, false)
    }

    fn longest_drives_with(&self, edge: &Edge, d: &Dates, all_unfinished: bool) -> Result<bool> {
        let successor = &self.acts[edge.succ];
        if d.mandatory_override[edge.succ] {
            return Ok(false);
        }
        // A not-started start milestone with a Mandatory Start takes no driving predecessor, even when its date equals the
        // logic's: The 25.12 release hds-drv-mand-cstr-at-logic, A1020 Mandatory Start Mon 8 Mar 08:00 right after A1010 ends Fri 17:00,
        // A1010 and A1000 off the path (the same with the date later than the logic, hds-drv-mand-target, which the override
        if successor.kind == Kind::StartMilestone && successor.status == Status::NotStarted
            && constraints::mandatory_start(successor).is_some()
        {
            return Ok(false);
        }
        // A not-started activity with a Mandatory Finish takes no driving predecessor either, even when its date equals or
        // Only where the constraint date is later than the logic's early finish: an equal date keeps its drivers (a reference case,
        // A1180, a reference case and four more files, flags SAM lost in batch 1 with the rule unqualified).
        // every Not Started Mandatory Finish: primary slot, date earlier than the early finish, 20 of 20 flagged ones with no
        // flagged predecessor, the equal date 18 of 19;
        // a Mandatory Finish in the secondary slot beside another constraint keeps its drivers at an earlier or equal date: a reference case
        // A1330, a reference case, a reference case, a reference case, a reference case, a reference case and a reference case / A1280 all flagged with
        // flagged predecessors).
        let primary_mandatory_finish = matches!(successor.constraints.first(), Some((Cstr::MandatoryFinish, _)));
        if successor.status == Status::NotStarted
            && primary_mandatory_finish
        {
            return Ok(false);
        }
        if successor.status == Status::NotStarted
            && let (Some(date), Some(finish)) = (constraints::mandatory_finish(successor), d.ef[edge.succ])
            && date > finish
        {
            return Ok(false);
        }
        if successor.status == Status::InProgress
            && (constraints::mandatory_start(successor).is_some()
                || constraints::mandatory_finish(successor).is_some())
            && edge.link.to_start()
        {
            return Ok(false);
        }
        // Under Actual Dates a Level of Effort link with a completed end and a started successor continues the standard path by the
        // actual-date test (`holds_actual`) like any other started activity: The 25.12 release fz-s8590375 flagged A1010 -> A1020 ->
        // A1090 (completed LOE, SS) -> A1030 (FS into the started activity, all at 2027-09-20 08:00); SAM stopped at the LOE.
        // Calc8c, reffuzz R1.
        if self.options.actual_dates && (self.loe(edge.succ) || self.loe(edge.pred))
            && (self.acts[edge.pred].status == Status::Completed || successor.status == Status::Completed)
            && successor.status != Status::NotStarted
            && (edge.link.to_start() || successor.status == Status::Completed)
            && self.holds_actual(edge, d)?
        {
            return Ok(true);
        }
        if self.loe(edge.succ) {
            return self.drives_loe(edge, d, all_unfinished);
        }
        if self.loe(edge.pred) {
            return self.loe_ties_successor(edge, d);
        }
        // Under Progress Override a completed predecessor does not continue the standard path: no
        // completed activity is on it in any development receipt with that option, exact ties
        // included.
        if !self.options.retained && !self.options.actual_dates && self.acts[edge.pred].status == Status::Completed {
            return Ok(false);
        }
        // Under Actual Dates an unfinished FS predecessor of a started activity continues the standard
        // path whatever its dates: 56 of 56 such links on development receipts whose ends are not
        // Mandatory. A predecessor
        // placed by its Mandatory date stays off.
        // five more development cases, A1000 read as Not Started by ahead of the completed A1010: both on the standard path).
        // Calc r8: only within one project: a link from another project opened with it drives by its dates (the 25.12 release fuzz
        // fz-s2836024, Actual Dates: FZ-S2836024 A1410, not started, FS into the In Progress FZ-S28360241 A1010 restarting months
        // later: A1410 and its 13 predecessors off the path, where SAM, scheduling the link since C3, flagged them).
        if self.options.actual_dates && edge.link == Link::Fs
            && self.acts[edge.pred].project == successor.project
            && self.acts[edge.pred].status != Status::Completed && !d.mandatory_override[edge.pred]
            && ((successor.status == Status::InProgress && d.es[edge.succ].is_some()) || successor.status == Status::Completed)
        {
            return Ok(true);
        }
        // Under Actual Dates a link into a started activity continues the standard path when the date it holds
        // the successor to is not before the successor's actual date in working time: a tie or an
        // out-of-sequence link drives, a link with working time to spare does not (`holds_actual`).
        // a Level of Effort or a Mandatory constraint; the 25.12 release makes no such distinction.
        if self.options.actual_dates && successor.status != Status::NotStarted
            && (edge.link.to_start() || successor.status == Status::Completed)
            && self.holds_actual(edge, d)?
        {
            return Ok(true);
        }
        if self.drives(edge, &d.es, &d.ef)? {
            return Ok(true);
        }
        // R12 drive: with the Start-to-Start lag measured from the Actual Start (Retained Logic), a Not Started predecessor's SS link into
        // an In Progress successor is tested against the successor's actual start, not its remaining start: it holds the successor when
        // the bound is at or past that start. The 25.12 release a reference case a reference case (SS +4 into A1130, remaining start 9 days after A1120's,
        // actual start before it: Y); the only SS Not Started -> In Progress link of a flagged successor in a lag-from-actual file.
        // With the lag from Early Start the corpus keeps the remaining-start test.
        if edge.link == Link::Ss && successor.status == Status::InProgress && self.options.retained && !self.options.actual_dates
            && !self.options.ss_from_early && self.acts[edge.pred].status == Status::NotStarted && !self.loe(edge.pred)
            && let (Some(bound), Some(target)) = (self.pred_bound(edge, &d.es, &d.ef)?, successor.actual_start)
            && self.cals[successor.cal].pos(bound)? >= self.cals[successor.cal].pos(target)?
        {
            return Ok(true);
        }
        // R12 drive: a finish link (FF, SF) into a Not Started Resource Dependent successor whose finish lies before the bound holds it
        // (the activity reports its crews' earlier finish): The 25.12 release a reference case a reference case FF 0 into A1200 (crew ends 21 May 00:00, the
        // bound 21 May 15:30, Y). Corpus: of the 15 FF links into a flagged Not Started Resource Dependent activity with the bound
        // within 30 h before it or later, the only one past the finish is Y; ties are Y, 1 h to 28 h short N.
        if !edge.link.to_start() && successor.kind == Kind::ResourceDependent && successor.status == Status::NotStarted
            && !self.loe(edge.pred) && self.acts[edge.pred].status == Status::NotStarted
            && let (Some(bound), Some(target)) = (self.pred_bound(edge, &d.es, &d.ef)?, d.ef[edge.succ])
            && self.cals[successor.cal].pos(bound)? > self.cals[successor.cal].pos(target)?
        {
            return Ok(true);
        }
        // R12 drive: a Not Started As Late As Possible predecessor whose link bound is at or past the date the link holds the
        // (Resource Dependent ALAP, es 08:00, SS 0 into In Progress S2 with remaining start 02:00), a reference case a reference case (FF 16
        // into a finish milestone 12 h before the bound; SAM N, Y). Every ALAP Not Started predecessor in the 558 exports whose
        // bound is past a flagged successor's date is flagged Y (a reference case / A1360, a reference case, a reference case, a reference case,
        // a reference case, a reference case, a reference case F and 8 more) except a reference case a reference case, whose successor is a Mandatory Finish (the
        // `mandatory_override` rule above keeps it off). A bound before the date stays off.
        if !self.loe(edge.pred) && self.acts[edge.pred].status == Status::NotStarted
            && self.acts[edge.pred].has(Cstr::AsLateAsPossible).is_some()
            && successor.status != Status::Completed
        {
            let on_start = match successor.kind {
                Kind::FinishMilestone => false,
                Kind::StartMilestone => true,
                _ => edge.link.to_start(),
            };
            let target = if on_start { d.es[edge.succ] } else { d.ef[edge.succ] };
            if let (Some(bound), Some(target)) = (self.pred_bound(edge, &d.es, &d.ef)?, target) {
                let cal = &self.cals[successor.cal];
                return Ok(cal.pos(bound)? >= cal.pos(target)?);
            }
        }
        Ok(false)
    }

    /// An unstarted As Late As Possible activity ending after the open finish seeds the saved flag unless it is held off the
    /// path by its successors: it has successors, and each is either Completed or linked with its bound before the date the
    /// successor, SS 0 into the In Progress S, 195.5 h of slack) and a reference case a reference case (its only successor Completed) are N;
    /// the other 27 (no successors, or some link tied or out of sequence, or a Level of Effort successor) are Y.
    fn alap_seed_held_off(&self, i: usize, d: &Dates) -> Result<bool> {
        let mut any = false;
        for &e in &self.succs[i] {
            let edge = &self.edges[e];
            let s = &self.acts[edge.succ];
            if s.status == Status::Completed {
                any = true;
                continue;
            }
            if self.loe(edge.succ) || d.mandatory_override[edge.succ] {
                return Ok(false);
            }
            let on_start = match s.kind {
                Kind::FinishMilestone => false,
                Kind::StartMilestone => true,
                _ => edge.link.to_start(),
            };
            let target = if on_start { d.es[edge.succ] } else { d.ef[edge.succ] };
            let (Some(bound), Some(target)) = (self.pred_bound(edge, &d.es, &d.ef)?, target) else { return Ok(false) };
            let cal = &self.cals[s.cal];
            if cal.pos(bound)? >= cal.pos(target)? {
                return Ok(false);
            }
            any = true;
        }
        Ok(any)
    }

    /// Actual Dates, a link into a started activity (a start link, or any link into a completed one):
    /// the predecessor's actual date (start for SS and SF, finish for FS and FF; its early date when it
    /// has none, unless a Mandatory date placed it) plus the whole lag on the lag calendar, against the
    /// successor's actual start (start links) or actual finish (finish links). It holds when no working
    /// calcfix2, the 348 the 25.12 release development cases under Actual Dates, links into path members:
    /// the predecessor is on the standard path for 199 of 199 links that hold, 85 of them in networks without
    /// Level of Effort or Mandatory constraints; of 173 links with working time to spare, 151 leave
    /// it off and the other 22 reach it through another link that holds, as A1000 FS 4 into A1020
    /// actual finish Fri 19 Feb 17:00; the noloe variant of a reference case FS 4 into in-progress
    /// A1020, Mon 10 May 12:00 against 07:00; a reference case SS 0 into A1190, 07:30 against its
    /// calendar's 08:30 start.)
    fn holds_actual(&self, edge: &Edge, d: &Dates) -> Result<bool> {
        let (p, s) = (&self.acts[edge.pred], &self.acts[edge.succ]);
        let actual = if edge.link.from_start() { p.actual_start } else { p.actual_finish };
        // A predecessor without that actual date and with a Mandatory constraint stays off, whether or
        // not the date moved it (10 of 10 such links in the same cases, e.g. a reference case, Mandatory
        // Finish, SS into in-progress A1070, on the standard path only in the nomand variant).
        let mandatory = d.mandatory_override[edge.pred]
            || constraints::mandatory_start(p).is_some() || constraints::mandatory_finish(p).is_some();
        let base = match actual {
            Some(t) => Some(t),
            None if mandatory => None,
            None => if edge.link.from_start() { d.es[edge.pred] } else { d.ef[edge.pred] },
        };
        let target = if edge.link.to_start() { s.actual_start } else { s.actual_finish };
        let (Some(base), Some(target)) = (base, target) else { return Ok(false) };
        let bound = self.lag_cal(edge).add(base, edge.lag)?;
        let cal = &self.cals[s.cal];
        Ok(cal.pos(bound)? >= cal.pos(target)?)
    }

    /// Ordinary relationship bound check, also used by multiple float paths.
    pub(super) fn drives(&self, edge: &Edge, es: &[Option<Dt>], ef: &[Option<Dt>]) -> Result<bool> {
        let Model { acts, cals, options, .. } = self;
        let Options { retained, .. } = *options;
        let lag_cal = |e: &Edge| self.lag_cal(e);
        let remaining_lag = |e: &Edge, backward: bool| self.remaining_lag(e, backward);
        let pred_bound = |edge: &Edge, es: &[Option<Dt>], ef: &[Option<Dt>]| self.pred_bound(edge, es, ef);
        let i = edge.succ;
        let ctx = |e: String| format!("{}: {e}", acts[i].id);
        let Some(bound) = pred_bound(edge, es, ef).map_err(ctx)? else { return Ok(false) };
        let pa = &acts[edge.pred];
        // Outside Retained Logic a completed predecessor holds its successor by its recorded actual
        // date once its lag has elapsed. While part of the lag remains at the data date, the
        // counted the elapsed part twice.
        let bound = if pa.status == Status::Completed && !retained {
            let actual = if edge.link.from_start() { pa.actual_start } else { pa.actual_finish };
            let lag = remaining_lag(edge, false).map_err(ctx)?;
            match actual {
                Some(_) if lag > 0 => bound,
                Some(base) => lag_cal(edge).add(base, lag).map_err(ctx)?,
                None => return Ok(false),
            }
        } else { bound };
        // Under Retained Logic a completed activity sits at its latest bound as a plain civil time
        // (passes::forward), so a link holding it there drives at that time, not at the next
        // re-exports of a reference case and a reference case; no other development value changed).
        if retained && acts[i].status == Status::Completed {
            // Calc6: with the SS lag measured from the Actual Start, an SS link between two completed activities
            // holds the successor from the predecessor's actual start, not from where the completed predecessor sits, so it
            // does not drive the successor at the data date. The 25.12 release f-lp1-nomand a reference case and a reference case: A1070 on the path,
            // its only predecessor A1040 (SS 0, both completed) not (and still not with A1040's LOE link removed or its finish
            if edge.link == Link::Ss && pa.status == Status::Completed && !self.options.ss_from_early {
                let Some(actual) = pa.actual_start else { return Ok(false) };
                return Ok(es[i] == Some(lag_cal(edge).add(actual, edge.lag).map_err(ctx)?));
            }
            return Ok(es[i] == Some(bound));
        }
        let cal = &cals[acts[i].cal];
        let on_start = match acts[i].kind {
            Kind::FinishMilestone => false,
            Kind::StartMilestone => true,
            _ => edge.link.to_start(),
        };
        Ok(if on_start {
            es[i] == Some(cal.next_start(bound)?)
        } else {
            // A task with no remaining work that a finish link holds sits at the start of the next work (passes.rs): the link
            // still drives it (the 25.12 release hds-zdff-started: A1010 FF 0 into the In Progress, zero-remaining A1020 at Mon 07:00
            ef[i] == Some(cal.finish_after(bound)?)
                // A finish milestone held by a finish-side link from a predecessor that ends the working day sits at the next working
                // start, and the link still drives it (the 25.12 release fuzz fz-s5375150: A1580 ends Fri 17:00, FS 0 into the finish milestone
                || (acts[i].kind == Kind::FinishMilestone && ef[i] == Some(cal.next_start(bound)?))
                || (acts[i].kind == Kind::Task && es[i] == ef[i] && ef[i] == Some(cal.next_start(bound)?))
                // moved to end Fri 3 Dec 17:00, its Finish Milestone successor at Mon 6 Dec 08:00, the next start of that finish):
                // flags the activity Y. A Finish Milestone sitting at the next start of an As Late As Possible predecessor's finish is
                // start of its finish, ALAP predecessor): fz-s5375150 A1580 and one more fuzz file flagged Y, none of the 4 cx25 ones
                // flagged Y (their milestones may be off the path: the edge test only matters for a milestone on it).
                || (acts[i].kind == Kind::FinishMilestone && pa.has(Cstr::AsLateAsPossible).is_some()
                    && es[i] == ef[i] && ef[i] == Some(cal.next_start(bound)?))
        })
    }
    /// These links share a calculated endpoint with the LOE. The successor
    /// anchors the span, so this does not change the ordinary forward pass.
    fn loe_ties_successor(&self, edge: &Edge, d: &Dates) -> Result<bool> {
        let (p, s) = (&self.acts[edge.pred], &self.acts[edge.succ]);
        if p.status == Status::Completed || s.status == Status::Completed
            || (s.status == Status::InProgress && edge.link == Link::Fs && !self.options.actual_dates)
            || (edge.link == Link::Ss && p.status != Status::NotStarted)
        {
            return Ok(false);
        }
        let endpoint = if edge.link.from_start() { d.es[edge.pred] } else { d.ef[edge.pred] };
        let (Some(endpoint), Some(anchor)) = (endpoint, loe_wbs::successor_anchor(self, d, edge)?)
            else { return Ok(false) };
        // Under Progress Override the tie is on the clock: an LOE ending at its own calendar's
        // day end does not tie a successor finishing later that day on another calendar
        // (a reference case and its re-export, q4-wbs-control: A1140 and A1170 FF to A1180, 10:00
        // against 16:00; exact ties stay drivers: a reference case, a reference case).
        if !self.options.retained && !self.options.actual_dates {
            // A1350 -> A1340, a reference case -> A1160, a reference case -> A1160 (Sat 16:00 against Mon 08:00), a reference case -> A1200 (12:30
            // against 11:30): flags the LOE). The tie is measured on the successor's calendar as under Retained Logic: an endpoint in
            // the gap before the successor's date, or past it, holds it; an endpoint earlier in working time (a reference case, 10:00 against
            // 16:00) still does not.
            let cal = &self.cals[s.cal];
            return Ok(endpoint == anchor || loe_wbs::successor_duration_anchor(self, d, edge)? == Some(endpoint)
                || cal.pos(endpoint)? >= cal.pos(anchor)?);
        }
        // An LOE whose endpoint is past the date its successor takes drives it too, as an
        // LOE links into the 25.12 release development path members are driving, e.g. a reference case (In
        // Progress, finish 2026-08-05 09:30 held by A1120) FS 0 into A1080 starting 07-29 07:00 under
        // Retained Logic; endpoints before the successor's date leave it off unless another link
        // reaches it.
        // The tie is measured on the successor's calendar, as `drives` measures every other link: an LOE whose own
        // calendar stops working between its end and the successor's date (a seasonal shutdown) ends earlier on the clock
        // from In Progress LOEs under Retained Logic: the LOE and the completed work behind it off the path). An exact tie
        let cal = &self.cals[s.cal];
        Ok(cal.pos(endpoint)? >= cal.pos(anchor)?)
    }

    fn drives_loe(&self, edge: &Edge, d: &Dates, all_unfinished: bool) -> Result<bool> {
        let (p, s) = (&self.acts[edge.pred], &self.acts[edge.succ]);
        if self.loe(edge.pred) {
            return Ok(false);
        }
        // A Not Started Level of Effort on the path takes every unfinished direct predecessor, whatever the link type, lag or
        // one, among them SS links from later activities at 76 to 506 h of float: a reference case / A1390 / A1290, a reference case, a reference case
        // A1340, a reference case / A1390, a reference case, a reference case); a started LOE keeps its own rules below.
        if all_unfinished && s.status == Status::NotStarted && p.status != Status::Completed {
            return Ok(true);
        }
        // Under Actual Dates every predecessor of a started LOE continues the standard path, whatever its
        // link type, status or dates (a reference case/fs-to-ff and their re-exports, a reference case,
        // gentrial1-08 A1030 and A1190; dropping the link takes the predecessor out: a reference case).
        if self.options.actual_dates && s.status == Status::InProgress && d.es[edge.succ].is_some() {
            // R12 drive2 (probe 6 d4-actual-*, Task and RD, lag from actual and from early start): a Completed Start-to-Start
            // predecessor of an Active LOE drives it (8 of 8), a Completed Start-to-Finish one does not (8 of 8). Corpus, Actual
            // Dates: fz-s9256919 A1010 -> A1050 SF (N); no other Completed SF link into an Active LOE.
            if p.status == Status::Completed && edge.link == Link::Sf {
                return Ok(false);
            }
            return Ok(true);
        }
        if s.status != Status::NotStarted && edge.link.to_start() {
            // R12 drive (paths6 / paths7 / trace8p roots, group 3 / 12 / 13): an SS link into a started Level of Effort drives only
            // under Retained Logic with the lag measured from the Early Start. Corpus, SS into an Active LOE with the predecessor
            // flagged only through it (or Completed): Y in all 8 Retained Logic + Early Start files (a reference case, a reference case /
            // A1100 / A1060, a reference case, a reference case, a reference case, a reference case, a reference case); N in all 10 others: Progress Override (a reference case,
            // a reference case, a reference case, a reference case, a reference case, a reference case, a reference case, a reference case) and Retained Logic with the lag from the
            // Actual Start.
            if edge.link == Link::Ss && !self.options.actual_dates && (!self.options.retained || !self.options.ss_from_early) {
                return Ok(false);
            }
            if s.status == Status::Completed && edge.link != Link::Fs {
                return Ok(false);
            }
            if p.status == Status::Completed && !self.options.retained && !self.options.actual_dates {
                return Ok(false);
            }
            let source = if edge.link.from_start() { p.actual_start } else { p.actual_finish };
            let Some(source) = source else { return Ok(false) };
            let bound = self.lag_cal(edge).add(source, edge.lag)?;
            if Some(bound) == s.actual_start && d.es[edge.succ].is_some() {
                return Ok(true);
            }
            // Under Actual Dates a completed FS predecessor can instead
            // establish the span's late start; its early dates are blank.
            if self.options.actual_dates && edge.link == Link::Fs && p.status == Status::Completed
                && let Some(late_start) = d.ls[edge.succ]
            {
                let cal = &self.cals[s.cal];
                return Ok(cal.pos(bound)? == cal.pos(late_start)?);
            }
            return Ok(false);
        }
        if s.status == Status::Completed
            || (!edge.link.to_start() && (p.status == Status::Completed
                || (s.status == Status::InProgress
                    && (!self.succs[edge.succ].is_empty()
                        || self.preds[edge.succ].iter().any(|&e| self.edges[e].link.to_start())))))
        {
            return Ok(false);
        }
        // A Not Started LOE after a completed FS task predecessor starts at that predecessor's actual finish plus the lag
        // (`loe_wbs::forward`): the link drives it when that bound is where the LOE starts (the 25.12 release a reference case a reference case into
        // A1170, FS +4 h, finished 2026-04-23 00:00, LOE early start 08:00).
        if self.loe(edge.succ) && s.status == Status::NotStarted && edge.link == Link::Fs && p.status == Status::Completed
            && !matches!(p.kind, Kind::StartMilestone | Kind::FinishMilestone)
            && let (Some(finish), Some(start)) = (p.actual_finish, d.es[edge.succ])
        {
            let bound = self.lag_cal(edge).add(finish, edge.lag)?;
            let cal = &self.cals[s.cal];
            return Ok(cal.pos(start)? == cal.pos(bound)?);
        }
        // Level of Effort that starts at the milestone's date plus the lag: the milestone is off the path, as is every completed
        // milestone into an LOE in the corpus where the LOE has no other flagged predecessor; the completed task before an LOE
        // stays on it, the rule above).
        if self.loe(edge.succ) && s.status == Status::NotStarted && p.status == Status::Completed
            && matches!(p.kind, Kind::StartMilestone | Kind::FinishMilestone)
        {
            return Ok(false);
        }
        let endpoint = if edge.link.to_start() { d.es[edge.succ] } else { d.ef[edge.succ] };
        let (Some(endpoint), Some(bound)) =
            (endpoint, self.pred_bound(edge, &d.es, &d.ef)?)
        else { return Ok(false) };
        let cal = &self.cals[s.cal];
        Ok(cal.pos(endpoint)? == cal.pos(bound)?)
    }

}

/// Start at every latest early finish, then trace every driving predecessor.
/// Work-boundary normalization is on the successor calendar, not float or ID
/// order. Late constraints and the critical threshold do not select seeds.
/// `finishes` are the forward-pass project finishes, before As Late As Possible placement.
pub(super) fn trace(m: &Model<'_>, d: &Dates, finishes: &[Dt], plan: &mut Plan) -> Result<()> {
    trace_seeded(m, d, finishes, plan, &[])
}

/// `trace` with more activities seeding the path: Level Resources with "Preserve scheduled early and late
/// dates" on also starts it from the activities that finish the project on the scheduled (unleveled) dates
/// (level.rs). Without a Longest Path request the saved flag (`DRIVING_PATH_FLAG_KEY`) is traced the same way:
/// of 34 leveled lev-all cases SAM left blank, all where Level traced only for a request).
pub(super) fn trace_seeded(m: &Model<'_>, d: &Dates, finishes: &[Dt], plan: &mut Plan, extra_seeds: &[usize]) -> Result<()> {
    if !plan.requested {
        plan.member = vec![false; m.n()];
        // The flag alone (`DRIVING_PATH_FLAG_KEY`): the same trace as a request, on a copy, never a refusal. A network
        // the request would not admit, or a trace that fails, saves no flag.
        let mut flag = Plan {
            requested: true,
            // R12 drive: the saved flag is traced even beside group or external scheduling with Level of Effort or Mandatory
            // constraints (a Longest Path request keeps its refusal): The 25.12 release writes the flag on every activity of the 19
            // multi-project fuzz files that hold such a mix (fuzzin: fz-s2955969, fz-s5478432, fz-s9832390, fz-s1705563,
            // fz-s3625452, fz-s5810578, fz-s4440901 and 12 more; about 700 flags SAM left blank, every one a difference).
            reason: None,
            outside_profile: false,
            probe: false,
            special_network: plan.special_network,
            member: vec![],
            driving: vec![],
            driving_edges: vec![],
            group_finish: plan.group_finish,
            flag_reason: plan.flag_reason,
            flag_member: None,
        };
        if !flag.outside_profile {
            let traced = trace_members(m, d, finishes, &mut flag, extra_seeds, true);
            if traced.is_ok() && !flag.outside_profile {
                plan.flag_member = Some(flag.member);
            }
        }
        return Ok(());
    }
    trace_members(m, d, finishes, plan, extra_seeds, false)
}

/// The membership trace of a requested plan (`trace_seeded`).
/// `flag_only`: the saved flag of a project that did not request Longest Path (`DRIVING_PATH_FLAG_KEY`).
fn trace_members(m: &Model<'_>, d: &Dates, finishes: &[Dt], plan: &mut Plan, extra_seeds: &[usize], flag_only: bool) -> Result<()> {
    let Model { acts, windows, preds, edges, order, .. } = m;
    let n = m.n();
    let (es, ef) = (&d.es, &d.ef);
    plan.member = vec![false; n];
    if !plan.requested {
        return Ok(());
    }
    let probing = LONGEST_PROBE.with(std::cell::Cell::get);
    if plan.outside_profile && !probing {
        return Ok(());
    }
    plan.driving_edges = edges.iter().map(|edge| m.longest_drives(edge, d)).collect::<Result<_>>()?;

    // Unstarted As Late As Possible work seeds only where it finishes at the forward-pass finish:
    // placed after it, it does not (q7-alap-link-ss, q8-alapss); at it, it does (a reference case and
    // its WBS Summary S1290, while A1280 finishing earlier is off the path).
    // placed to end Mon 22 Apr 12:00, past the forward finish 19 Apr 17:00, off the path; the path from the forward finish
    // A1020, A1060, A1100... flagged; corpus: 1 of 1 such Task Dependent ones; In Progress Resource Dependent ones split 4 Y /
    // 2 N and keep seeding).
    let ordinary_seed = |i: usize| !m.loe(i) && acts[i].status != Status::Completed
        && !((acts[i].status == Status::NotStarted || (acts[i].status == Status::InProgress && acts[i].kind == Kind::Task))
            && acts[i].constraints.iter().any(|(k, _)| *k == Cstr::AsLateAsPossible)
            && ef[i] != Some(finishes[acts[i].project]));
    let completed_loe_seed = |i: usize| m.loe(i)
        && acts[i].status == Status::Completed
        && !m.completed_on_input[i]
        && ef[i].is_some();
    let mut open_finish: Vec<Option<Dt>> = windows.iter().map(|w| w.activities.clone()
.filter(|&i| ordinary_seed(i) && acts[i].kind != Kind::WbsSummary).filter_map(|i| ef[i]).max()).collect();
    // With Opened Projects float scope (MOM5) or a group finish, the latest
    // early finish of the set supplies the common seed date.
    if m.projects.len() > 1 && m.s.float_end_date == "all_projects" {
        let latest = open_finish.iter().copied().flatten().max();
        open_finish.fill(latest);
    }
    if let Some(finish) = plan.group_finish {
        open_finish.fill(Some(finish));
    }
    // Nightcalc: the saved flag has the 25.12 release's answer for it (below), so only a Longest Path request is still refused.
    // Calc r8: and only under the 22.12 release's rules: The 25.12 release answers the request the same way as the saved flag (below).
    let release_22 = sam_domain::compat_version::Profile::for_project(m.s.release()).release == Some(sam_domain::compat_version::P22_12);
    if !flag_only && release_22 && plan.special_network && acts.iter().enumerate().any(|(i, a)| {
        a.kind == Kind::WbsSummary && ef[i] > open_finish[a.project]
            && m.summary_members.get(&i).is_some_and(|members| members.iter().any(|&j| {
                ef[j] == ef[i] && acts[j].status == Status::NotStarted
                    && acts[j].has(Cstr::AsLateAsPossible).is_some()
            }))
    }) {
        plan.reason.get_or_insert("Longest Path membership is not calculated for this WBS Summary whose finish is held by late-placed work.");
    }
    let mut loe_finish = vec![false; n];
    for i in 0..n {
        plan.member[i] = ef[i].is_some() && if completed_loe_seed(i) {
            if let Some(end) = open_finish[acts[i].project] {
                if Some(end) <= ef[i] {
                    plan.reason.get_or_insert("Longest Path membership is not calculated where a Level of Effort completes on the same run as a competing open finish.");
                }
                false
            } else {
                true
            }
        } else {
            // An In Progress Level of Effort that ends at the open finish starts the path too: The 25.12 release flags it in 5 of 5
            // situation; the 3 of 3 such development LOEs the 25.12 release flags, f-lp1-x2 a reference case-0/-1 and compat-gen7.a reference case;
            let open_loe = m.loe(i) && acts[i].status != Status::Completed;
            // R12 drive (paths7 item 2): a Not Started finish milestone with positive total float whose predecessor is an In Progress
            // Resource Dependent activity is no seed. Corpus: a reference case / a reference case a reference case (TF 104 h, FS predecessor A1090 In
            // Progress Resource Dependent ending at the same instant) are N; of the 540 such milestones flags 538, among them
            // the 15 other positive-TF ones (none has an In Progress Resource Dependent predecessor) and the 4 files with one at
            // TF <= 0.
            let rd_held_milestone = acts[i].kind == Kind::FinishMilestone && acts[i].status == Status::NotStarted
                && matches!((d.lf[i], ef[i]), (Some(lf), Some(f)) if lf > f)
                && preds[i].iter().any(|&e| {
                    let p = &acts[edges[e].pred];
                    p.kind == Kind::ResourceDependent && p.status == Status::InProgress && ef[edges[e].pred] == ef[i]
                });
            (ordinary_seed(i) || open_loe) && ef[i] == open_finish[acts[i].project] && !rd_held_milestone
        };
        loe_finish[i] = plan.member[i] && m.loe(i);
    }
    // Where two or more In Progress Resource Dependent activities tie at the open finish and one of them has its remaining
    // early start at the data date, those at the data date seed the Longest Path alone: the other tied ones (their start
    // set by a relationship) and the finish milestone are no seeds, and the trace runs backwards from the seeds only. Rests
    // on 2 development cases, the 25.12 release: a reference case (A1040 at the data date Y; A1080, started by an FS from
    // completed A1070, and the finish milestone A1090, all at 2027-04-29 17:00, N) and a reference case (A1030 Y;
    // A1070, set by FF 0 from A1030, and A1090 at 2027-03-23 17:00, N). One such activity tied only with the milestone seeds
    // -no-expected A1020 and A1040: both Y), as do tied In Progress Task Dependent activities at the data date (5
    // coverage cases). Calc8, with calc6's narrowing.
    for w in windows.iter() {
        let in_progress_rd = |i: usize| plan.member[i] && acts[i].kind == Kind::ResourceDependent
            && acts[i].status == Status::InProgress;
        let at_data_date = |i: usize| in_progress_rd(i) && es[i] == Some(w.data_date);
        // An In Progress Task Dependent seed at the data date acts as the Resource Dependent one does (hds2 R17
        // a reference case, the 25.12 release: A1030 Task Dependent at the data date Y, the tied relationship-started
        // Resource Dependent A1070 and the milestone A1090 N).
        let seed_at_data_date = |i: usize| plan.member[i] && acts[i].status == Status::InProgress
            && matches!(acts[i].kind, Kind::ResourceDependent | Kind::Task) && es[i] == Some(w.data_date);
        if w.activities.clone().any(|i| in_progress_rd(i) && !at_data_date(i)) && w.activities.clone().any(seed_at_data_date) {
            // Only what the two cases show goes: the In Progress Resource Dependent activities not at the data date and the
            // finish milestone. A Task Dependent, Level of Effort or other seed stays (review 15 F15-1: no case drops them).
            let dropped: Vec<usize> = w.activities.clone()
.filter(|&i| plan.member[i] && ((in_progress_rd(i) && !at_data_date(i)) || acts[i].kind == Kind::FinishMilestone))
.collect();
            for i in dropped {
                plan.member[i] = false;
                loe_finish[i] = false;
            }
        }
    }
    for &i in extra_seeds {
        if ordinary_seed(i) && ef[i].is_some() {
            plan.member[i] = true;
        }
    }
    // R12 drive (trace8p note e): flags a WBS Summary when a flagged member ends at the summary's finish (its members' latest
    // early finish, the value the summary writes) and that finish is the open finish: 143 of 149 such summaries Y, the 57 off the
    // finish N. The seed test above reads the model's pre-summary finish, which differs for fz-s5728419 A3000 (model 4 Mar, written
    // 26 Feb), so the summary is also taken from its members.
    for (&i, members) in &m.summary_members {
        let a = &acts[i];
        if a.kind != Kind::WbsSummary || a.status == Status::Completed || plan.member[i] { continue; }
        let finish = members.iter().filter_map(|&j| ef[j]).max();
        if finish.is_some() && finish == open_finish[a.project]
            && members.iter().any(|&j| plan.member[j] && ef[j] == finish)
        {
            plan.member[i] = true;
        }
    }
    // Nightcalc: in the saved flag (no Longest Path request) the 25.12 release also starts the path at unstarted As Late As Possible work
    // placed past the open finish: corpus, 30 of 32 such activities flagged (17 Resource
    // Dependent, 13 Task Dependent), a reference case / a reference case / a reference case / a reference case F (Resource Dependent ALAP ending 12 Apr past the 1 Apr
    // finish: Y, SAM N), a reference case a reference case, a reference case / a reference case a reference case, a reference case a reference case; the WBS Summary whose finish
    // that work holds stays off the path (A1250, A1410, A1250: N) while the one at the open finish is on it (A1260). The
    // requested Longest Path keeps the earlier rule (the 22.12 release q7-alap-link-ss, q8-alapss).
    // Calc r8: only in a file of 22.12 release itself; the 25.12 release seeds the requested path there too: fuzz projects with Longest Path
    // requested, 2 of 3 such activities flagged: fz-s5208742 A1480
    // (ALAP to Wed 31 Mar 08:30 past the open finish 25 Mar 08:30: Y, its WBS Summary T/56 N, the one at the finish 57 Y;
    // SAM refused the whole trace, 58 flags "not_calculated"), fz-s3112223 A3220. The 270 the 22.12 release receipts are stamped 22.12.
    if flag_only || !release_22 {
        for i in 0..n {
            let a = &acts[i];
            if a.status == Status::NotStarted && !m.loe(i) && a.kind != Kind::WbsSummary
                && a.constraints.iter().any(|(k, _)| *k == Cstr::AsLateAsPossible)
                && ef[i].is_some_and(|f| open_finish[a.project].is_some_and(|end| f > end))
                && !m.alap_seed_held_off(i, d)?
            {
                plan.member[i] = true;
            }
        }
    }
    for &i in order.iter().rev() {
        if !plan.member[i] { continue; }
        let activity = &acts[i];
        if activity.status == Status::NotStarted && d.mandatory_override[i]
            && let Some(date) = constraints::mandatory_start(activity)
            && date > windows[activity.project].start
            && es[i].is_some_and(|start| date < start)
            && ef[i] != open_finish[activity.project]
            // R12 drive: The 25.12 release keeps such an activity on the path when its link to a member successor ties (the successor
            // starts where the link holds it). Corpus, Not Started Mandatory Start activities with a flagged successor: 13 of 13
            // that tie are Y (a reference case / A1530, a reference case / A1280 / A1160, a reference case / a reference case, a reference case, a reference case
            // A1160, a reference case, a reference case, a reference case, a reference case M4), the 160 N have no tying link; the 22.12 receipts a reference case
            // A1220 and a reference case (tie, N) keep the clearing.
            && (release_22 || !(preds_of_member_succ_tie(m, plan, i)))
        {
            // An interior Mandatory Start placed outside working time is left out and
            // the disagreement on upstream continuation that made this a refusal was the
            // Actual Dates FS rule in `longest_drives`.
            plan.member[i] = false;
            continue;
        }
        for &e in &preds[i] {
            let edge = &edges[e];
            // longer a refusal; the trace matched the expected result on a reference case, its re-export, a reference case,
            // a reference case and q4-wbs-control.
            if !plan.driving_edges[e] || (m.loe(i) && !loe_finish[i] && !edge.link.to_start()) {
                continue;
            }
            plan.member[edge.pred] = true;
            loe_finish[edge.pred] |= m.loe(edge.pred) && !edge.link.from_start();
        }
    }
    plan.outside_profile = plan.reason.is_some();
    plan.probe = plan.outside_profile && probing;
    Ok(())
}

/// The Longest Path flag saved on activity `i` of a project that did not request Longest Path (`DRIVING_PATH_FLAG_KEY`).
pub(super) fn annotate_flag(plan: &Plan, i: usize, values: &mut BTreeMap<String, String>) {
    if let Some(member) = &plan.flag_member {
        values.insert(DRIVING_PATH_FLAG_KEY.into(), if member[i] { "Y" } else { "N" }.into());
    }
}

/// The values a Longest Path request saves on activity `i`.
pub(super) fn annotate(plan: &Plan, i: usize, values: &mut BTreeMap<String, String>) {
    let (longest_requested, longest_outside_profile) = (plan.requested, plan.outside_profile);
    let (longest_reason, probe, longest) = (plan.reason, plan.probe, &plan.member);
    if longest_outside_profile {
        values.insert("sam_longest_path_v1".into(), LONGEST_NOT_CALCULATED.into());
        values.insert("sam_longest_path_reason_v1".into(), longest_reason.map_or(LONGEST_NOT_CALCULATED_REASON, |r| r).into());
        if probe {
            values.insert("sam_longest_path_probe_v1".into(), if longest[i] { "Y" } else { "N" }.into());
        }
    } else if longest_requested {
        values.insert("sam_longest_path_v1".into(), if longest[i] { "Y" } else { "N" }.into());
    }
}

/// An activity has a driving link (the forward bound is where the successor sits) to a successor already on the path.
fn preds_of_member_succ_tie(m: &Model<'_>, plan: &Plan, i: usize) -> bool {
    m.succs[i].iter().any(|&e| plan.driving_edges[e] && plan.member[m.edges[e].succ])
}
