//! A relationship's own dates after Schedule, the standard TASKPRED `aref` (the successor start the link gives, its
//! early date) and `arls` (the predecessor date the link allows, its late date). Saved on the successor as
//! `sam_domain::relationship_dates::RESULT_FIELD` and written by the calculated XER export.
//!
//! dates against its TASKPRED values; 47,556 of 47,558 aref and 47,554 of 47,558 arls values):
//!
//! Early (aref): the predecessor's start (SS, SF) or finish (FS, FF) plus the lag on the lag calendar; a
//! link into the successor's finish (FF, SF) then goes back the successor's remaining duration on its own
//! calendar, so the value is always a successor start. Which predecessor date and how much lag:
//! - Actual Dates: the predecessor's actual date for that end where it has one, else its early date; the
//!   2027-02-19 10:00). 6,697 of 6,697.
//! - Retained Logic and Progress Override: the early date and the lag still to elapse after the data date
//!   (`Model::remaining_lag`, counted from the actual start for SS and SF as the backward pass counts it;
//!   dd-mixed-currency-02: A1020 finished 2027-02-08 17:00, FS 16 h, data date 2027-02-09 08:00,
//!   2027-02-10 17:00). The data date instead, with that lag, for a completed predecessor under Progress
//!   Override, for an SS or SF link from an in-progress predecessor under Progress Override (a reference case ->
//!   A1130 SF: the data date 2026-01-13 00:00 less A1130's 120 h is 2025-12-23 06:00, not 08:00 from the
//!   early start) and for an SS link from an in-progress predecessor whose lag counts from the actual start
//!.
//! - None under Progress Override, or Retained Logic with both progress flags set, into a completed successor
//!   or through a start link (FS, SS) into an in-progress one; none from a predecessor without that date.
//!
//! Late (arls): the successor's late start (FS, SS) or late finish (FF, SF) less the lag (the whole lag under
//! Actual Dates, else what is left to elapse, as the backward pass counts it); a link from the predecessor's
//! start (SS, SF) then goes back the predecessor's remaining duration on its own calendar
//! (dd-mixed-calendars-01: A1040 -> A1090 SS 0, A1090 late start 2027-02-23 08:00 less A1040's 56 h on its
//! 4x10 calendar is 2027-02-11 13:00). None into a completed successor under Actual Dates or Progress
//! Override.
//!
//! A link to or from a WBS Summary has neither (the standard behaviour writes both blank; such links are not edges here, and the
//! export blanks them). A link between two projects is not saved (no export has one: unverified).
//! Unverified remainders in the development exports: Resource Dependent predecessors with Mandatory dates
//!; completed predecessor and successor with a positive lag in
//! suspension cases (dd-suspension-03, a reference case, pub-xer-splitter-rehab-2: 4 of
//! 3,240 such late values).
use super::*;
use sam_domain::relationship_dates::RelationshipDates;

/// Each activity's saved list: the relationships into it inside its own project, sorted so the result does
/// not depend on the order the relationships were read in.
pub(super) fn per_successor(m: &Model<'_>, d: &Dates) -> Vec<Vec<RelationshipDates>> {
    let mut out = vec![Vec::new(); m.n()];
    for edge in &m.edges {
        let (p, s) = (&m.acts[edge.pred], &m.acts[edge.succ]);
        if p.project != s.project {
            continue;
        }
        // A date the calendars cannot place leaves the link without an entry (the export keeps its cells).
        let (Ok(early), Ok(late)) = (early(m, d, edge), late(m, d, edge)) else { continue };
        out[edge.succ].push(RelationshipDates {
            predecessor: p.id.to_owned(),
            relationship_type: match edge.link {
                Link::Fs => "FS",
                Link::Ss => "SS",
                Link::Ff => "FF",
                Link::Sf => "SF",
            }
.into(),
            lag_minutes: edge.lag,
            early: opt_format(early).unwrap_or_default(),
            late: opt_format(late).unwrap_or_default(),
        });
    }
    for list in &mut out {
        list.sort();
    }
    out
}

fn progress_override(m: &Model<'_>) -> bool {
    !m.options.retained && !m.options.actual_dates
}

fn early(m: &Model<'_>, d: &Dates, edge: &Edge) -> Result<Option<Dt>> {
    let Options { actual_dates, override_started_links, ss_from_early, .. } = m.options;
    let (p, s) = (&m.acts[edge.pred], &m.acts[edge.succ]);
    let overridden = progress_override(m);
    if (overridden || override_started_links)
        && (s.status == Status::Completed || (s.status == Status::InProgress && edge.link.to_start()))
    {
        return Ok(None);
    }
    let early_date = if edge.link.from_start() { d.es[edge.pred] } else { d.ef[edge.pred] };
    let (base, lag) = if actual_dates {
        let actual = if edge.link.from_start() { p.actual_start } else { p.actual_finish };
        (actual.or(early_date), edge.lag)
    } else {
        let from_data_date = (overridden && p.status == Status::Completed)
            || (p.status == Status::InProgress && edge.link.from_start() && overridden)
            || (edge.link == Link::Ss && p.status == Status::InProgress && !ss_from_early);
        let base = if from_data_date { Some(m.windows[p.project].data_date) } else { early_date };
        (base, m.remaining_lag(edge, edge.link.from_start())?)
    };
    let Some(base) = base else { return Ok(None) };
    let mut date = m.lag_cal(edge).add(base, lag)?;
    if !edge.link.to_start() {
        date = m.cals[s.cal].add(date, -output::exported_remaining(m, d, edge.succ)?)?;
    }
    Ok(Some(date))
}

fn late(m: &Model<'_>, d: &Dates, edge: &Edge) -> Result<Option<Dt>> {
    let actual_dates = m.options.actual_dates;
    let (p, s) = (&m.acts[edge.pred], &m.acts[edge.succ]);
    if (actual_dates || progress_override(m)) && s.status == Status::Completed {
        return Ok(None);
    }
    let Some(base) = (if edge.link.to_start() { d.ls[edge.succ] } else { d.lf[edge.succ] }) else { return Ok(None) };
    let lag = if actual_dates { edge.lag } else { m.remaining_lag(edge, true)? };
    let mut date = m.lag_cal(edge).add(base, -lag)?;
    if edge.link.from_start() {
        date = m.cals[p.cal].add(date, -output::exported_remaining(m, d, edge.pred)?)?;
    }
    Ok(Some(date))
}
