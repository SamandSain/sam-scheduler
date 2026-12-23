//! Resource Dependent activities on the rules (ACTIVITIES-002 part 1, RD-1).
//!
//! The 22.12 release help ("Activity types": Resource Dependent): the activity's dates come from its
//! assignments, each scheduled on its resource's calendar; the activity spans its driving assignments. This module
//! reads what the passes need: for every driving assignment, the resource calendar and the remaining work in minutes
//! (remaining units over the assignment's Units/Time, else the resource's Max Units/Time, exact). The passes then
//! place each assignment on its own calendar (passes.rs). A nondriving assignment (DURATION-TYPES, RES-13) sets no
//!
//! RD-2: an In Progress activity's assignments work their remaining units from the data date (or resume) on their
//! own calendars; an assignment with no remaining units sets no date; a Completed activity has no remaining work.
//!
//! - Assignment placement (above): a Fixed Units/Time activity, the only Resource Dependent kind SAM's own projects
//!   make. A Mandatory Start starts every driving assignment at the date (the data date at the earliest) on its
//!   resource calendar and a Mandatory Finish finishes each there, regardless of the logic (`forward_windows`,
//!   `mandatory_late_windows`): The standard help sets the early and late start (finish) to the date "regardless of its
//!   effect on network logic"; applying that to each driving assignment is SAM's reading, unverified (no receipt).
//! - Window placement (`window_mode`): a Fixed Units, Fixed Duration and Units or Fixed Duration and Units/Time
//!   activity (they come only from a file through the reviewed resource copy), and any Resource Dependent activity
//!   whose Expected Finish is in use. The activity is placed by its own remaining duration on its own calendar, as a
//!   Task Dependent activity is (Expected Finish and mandatory dates through the same rules), and every assignment
//!   spreads its remaining units over its resource calendar's working time inside that window (the derived
//!   Fixed Units activities on a five-day activity calendar, one six-day resource calendar) exactly so, for example
//!   A1010 in -02: 80 h on the activity calendar, 11 Jan 08:00 to 22 Jan 17:00, Units/Time 80 over the 98 resource
//!   hours inside (speed-lab-20261121, exports/e5). An XER carries no assignment duration or driving flag, so this is
//!   how the standard behaviour reads such an assignment; whether instead fixes the resource hours at import and schedules them on the
//!   resource calendar from the new start (the receipts cannot tell the two apart), how the standard behaviour places Fixed Duration and
//!   Units/Time and Expected Finish on a Resource Dependent activity, and the planned Units/Time of a started one,
//!   are unverified.
//!
//! evidence h2-batch-20261121-a05-ref3-fresh): a Fixed Units activity read from a file is not placed by its own
//! duration. Each driving assignment's work length is its resource calendar's working time between the data date and
//! the data date plus the activity's remaining duration on the activity calendar (`data_date_lengths`; Units/Time is the
//! remaining units over that length), and Schedule places that length on the resource calendar from the first time
//! that is working on both the activity calendar and the resource calendar (`both_start`); the activity spans its
//! assignments and its remaining duration is the activity calendar's working time inside them. This held for all 13
//! assignments of the not-started Fixed Units activities in those receipts and in x12-resource-dependent-02 and -04
//! (rates to 15 digits, every early date), with one or two assignments on unlike calendars, and for a Mandatory Start
//! (A1070 in -01 and -03: early assignment dates). Unverified: reports the activity's own early start at the resource
//! calendar's first working time on that day and its finish that length later (A1070 in -01: 18 Jan 06:00 to 28 Jan
//! 09:00, the assignment 08:00 to 11:00), where SAM reports the assignment span; a Mandatory Start's late dates when
//! the date falls on an activity calendar holiday (-01: The standard behaviour kept 14 Jan 06:00, SAM takes the first common working
//! time); a Mandatory Finish's early dates and an In Progress Fixed Units activity without Expected Finish (both
//! current data date). A Completed Fixed Units activity carrying an Expected Finish was reopened by the standard behaviour (A1080 in -01:
//! In Progress, finish 1 Feb 08:00); SAM keeps it Completed (unverified, not adopted). An Expected Finish in use keeps
//! the window placement (A1110 in -02, A1080 in -03 matched it).
//!
//! bound that ends working time on both the resource calendar and the activity calendar (`both_finish`, the backward
//! mirror of `both_start`); its late start is its length earlier on the resource calendar. What separates this from the
//! resource calendar alone is a bound at the start of an activity calendar day that the crew already works: in -04
//! A1040's late start Mon 18 Jan 08:00 bounds A1030, and the six-day crew works 07:00-08:00, so its own calendar ended
//! A1030's 26 hours at Mon 08:00 (late start Thu 14 Jan 09:00, carried back to A1010 Wed 13 Jan 10:00 and A1000 Tue
//! 12 Jan 10:00); ended them Fri 15 Jan 17:00 (13 Jan 08:00 to 15 Jan 17:00, float 0; A1010 12 Jan 08:00; A1000
//! 11 Jan 08:00). In -02 the chain A1050 (bound Thu 11 Feb 08:00), A1030, A1020, A1010 gave A1000 the same 12 Jan
//! 10:00. Every late finish of a Fixed Units assignment in the E5 receipts already ends work on both calendars, so they
//! fit either rule (-02 A1120: 58 crew hours back from Mon 15 Feb 17:00 start Thu 4 Feb 08:00, the standard
//! rem_late_start_date). A Mandatory Finish's late placement takes the same rule (-02 A1100 fits either). Unverified:
//! snapping to the activity calendar first and then the resource calendar (the receipts give the same dates); a
//! start-side late bound (SS or SF successor) or a forward finish bound (FF or SF predecessor) at a time only the
//! resource calendar works, which keep the resource calendar alone (no receipt binds one there).
//!
//! record; Tue 6 Apr and Wed 14 Apr 2027 are activity calendar holidays the four-day crew works):
//! - An In Progress Fixed Units activity without Expected Finish keeps its assignments' own Units/Time from the file
//!   (`data_date_placement` is for a not-started one only): A1110's crew assignment, 16 units at 1/h, works 16 crew
//!   hours, Mon 29 Mar 08:00 to Tue 30 Mar 15:00, late 15 Apr 10:00 to 19 Apr 17:00, Units/Time 1 as expected. The
//!   data-date length (18 crew hours inside the 16 activity hours from the data date) gave late start 15 Apr 08:00.
//! - A not-started Fixed Units activity's Mandatory Finish (`forward_windows`): the activity is placed backward from the
//!   date by its data-date duration (`data_date_duration`: activity calendar hours from the data date to the end of its
//!   assignments placed from the data date, which the standard behaviour wrote as the remaining duration), and each assignment starts at the
//!   first common working time from there and works its length forward. A1090: 38 crew hours from Mon 29 Mar 08:00 end
//!   Thu 1 Apr 17:00, 32 activity hours; 32 hours back from Mon 5 Apr 17:00 is Wed 31 Mar 08:00; 38 crew hours end Tue
//!   6 Apr 17:00, the standard early dates (an activity holiday, so total float 0); SAM finished it at the date before
//!   (30 Mar 08:00 to 5 Apr 17:00, the standard late dates). The same rule gives -02 A1100's assignment and remaining dates:
//!   16 activity hours back from Mon 1 Feb 17:00 is Fri 29 Jan 08:00, the first common working time Mon 1 Feb 08:00,
//!   18 crew hours end Tue 2 Feb 17:00 (total float -8 as expected). A Mandatory Start keeps E5's placement.
//! - The standard activity early_start_date and early_end_date are not always its remaining dates (restart_date, reend_date),
//!   which follow the assignments and set total float. For all four mandatory activities they are the resource
//!   calendar's next start after the activity-calendar placement and the length after it: -01 A1070 Fri 15 Jan 08:00
//!   gives Mon 18 Jan 06:00 to Thu 28 Jan 09:00; -02 A1100 Fri 29 Jan 08:00 gives Mon 1 Feb 06:00 to Tue 2 Feb 15:00;
//!   -03 A1070 and -04 A1090 start on a common working time, so the two pairs agree. SAM writes both pairs (the crew
//!   Mandatory Finish placement, -02 A1100), and total float follows the assignments' finish (float.rs).
//! - Unverified: the data-date duration with two or more assignments (SAM takes the latest end); a Fixed Duration and
//!   Units/Time activity's Mandatory Finish; the standard planned Units/Time of a started assignment (A1110: The standard behaviour wrote 1.2,
//!   24 planned units over its new planned dates; SAM keeps the file's rate).
//!
//! Not covered here, refused in plain words: an assignment with remaining work and no resource calendar, a driving
//! assignment placed on its resource calendar without a rate (or with a zero rate). Work that is not a whole number of
//! minutes is no longer refused: `minutes_of` keeps the file's rate and rounds the work to the nearest minute
//! (unverified, no receipt holds such a rate on a started or Fixed Units/Time assignment).
use super::*;
use sam_domain::{
    assignments::{
        LATE_WINDOW_FIELD, PLANNED_FIELD, RESULT_FIELD, ResourceAssignment, ResourceCalculation, ResourceLateWindow, ResourcePlanned,
        ResourcePlannedRow,
    },
    schedule::Activity,
    workspace::LocalResource,
};

pub(super) type Window = (Dt, Dt);

/// One assignment, with working minutes and a rate when it drives remaining dates.
pub(super) struct RdRow {
    /// The activity is Fixed Duration (Fixed Duration & Units or Fixed Duration and Units / Time): the row Planned Finish rule skips it.
    pub(super) fixed_duration: bool,
    assignment: ResourceAssignment,
    pub(super) cal: Option<usize>,
    pub(super) work: Option<i64>,
    rate: Option<String>,
    /// The activity is placed by its own duration (`window_mode`); the assignment spreads over that window.
    pub(super) window: bool,
    /// A Fixed Units/Time activity (a lagged zero-unit assignment of one runs from its lag to the activity's finish, and
    /// writes it Units/Time 0 while the import window has working time; a Fixed Duration one stays a point with its rate).
    fixed_rate: bool,
    /// R10 rdunits5: a Fixed Duration and Units/Time activity (DT_FixedDrtn): an In Progress one placed by a window keeps each
    /// assignment's Units/Time and its remaining units follow the window, as a Fixed Units/Time one does.
    fixed_duration_rate: bool,
    /// E5: a Fixed Units driving assignment from a file; its work is the resource calendar's working time inside the
    /// activity's remaining duration from the data date (`data_date_lengths`), placed from `both_start`.
    data_date_length: bool,
    /// The assignment's lag in working minutes on its resource calendar (`ResourceAssignment::lag_hours`): it starts
    /// that long after the activity's start and spreads its units over the rest of the activity's duration.
    lag: i64,
    /// Calc6: an assignment of a Fixed Duration activity placed by its assignments (`window_mode`) starts at the first time
    /// both calendars work and ends its late dates at the last such time (`both_start`, `both_finish`), as the E5 Fixed
    /// Units assignments do (the 25.12 release pub-compat-mcp-typ-rd-lag-ss R1 after D1 ending Wed 4 Mar 17:00: the six-day crew from
    /// 07:00 started Thu 5 Mar 08:00; late end 25 Mar 15:00 against the successor's Thu 26 Mar 08:00).
    common: bool,
    /// Rdqty: the assignment's Units/Time is derived over the import window and its units follow the placement (not a Fixed
    /// Units activity: The 25.12 release a reference case X1 and X2, DT_FixedQty, kept the units and took the Units/Time from the placement).
    import_rate: bool,
}

impl RdRow {
    pub(super) fn lag_minutes(&self) -> i64 {
        self.lag
    }
    /// The assignment's resource (Level Resources books its demand there, level.rs).
    pub(super) fn resource_id(&self) -> &str {
        &self.assignment.resource_id
    }
    /// Run8-lev: the assignment holds no remaining units (Level Resources books nothing for it, level.rs).
    pub(super) fn no_remaining_units(&self) -> bool {
        sam_domain::assignments::zero_hours(&self.assignment.remaining_units_hours)
    }
}

/// A started Fixed Units or Fixed Units/Time activity's non-driving assignment `j` keeps its Units/Time and works its units at that rate
/// (see `own_length`), so it does not set the activity's remaining dates.
fn started_fixed_nondriving(_m: &Model<'_>, a: &Act<'_>, j: usize) -> bool {
    let row = &a.rd[j];
    a.status == Status::InProgress && (row.fixed_rate || !row.import_rate) && !row.assignment.drives_activity && !row.window
}

/// A1110 and -03 A1080), and a Fixed Duration one (Fixed Duration and Units, Fixed Duration and Units/Time) none of whose
/// driving assignments has remaining units at a Units/Time of its own. E5: Fixed Units is placed by its assignments'
/// data-date lengths instead (`data_date_lengths`), Fixed Units/Time by its assignments' own rates.
///
/// Calc6: a Fixed Duration activity whose driving assignments have remaining units at their own Units/Time is
/// placed by those assignments as a Fixed Units/Time one is (RD-1): each works its units at its rate on its resource
/// calendar from the activity's start plus its lag. The 25.12 release pub-compat-mcp-typ-rd-lag-ss and -min R1 (Fixed Duration and
/// Units, two crews on their own calendars at 1 an hour, one with 16 h of lag): assignments 5 Mar 08:00 to 11 Mar 08:00 and
/// (a real-world schedule, In Progress): 140 crew hours on the resource's calendar, 120 h on the activity's. Every other
/// development Fixed Duration activity has its assignments on its own calendar with hours equal to its remaining duration
///, where both
/// placements agree.
pub(super) fn window_mode(a: &Activity, status: Status, use_expected_finish: bool) -> bool {
    let fixed_duration = !matches!(a.duration_type.as_str(), "fixed_units_per_time" | "fixed_units");
    a.activity_type == "resource_dependent"
        && ((fixed_duration && !assignments_place(a) && !(status == Status::NotStarted && lagged_unitless_driver(a)))
            // Expected Finish in use, 16 In Progress and 10 not started: none ends at its Expected Finish; the standard behaviour places it by its
            // assignments (a reference case a reference case: 7 h, 22 Apr 10:00-17:00, where SAM spread it from the data date to the
            // Expected Finish, 216 h; the trace without the Expected Finish gave the standard dates). Tasks already keep their duration
            // (`expected_finish::alap_not_started`).
            // Expected Finish (the 25.12 release fuzz fz-s1433653 A1420, Fixed Units, 0 units, 24 h lag, Expected Finish before its start:
            // early to 2 Dec 08:00; SAM spread it over the Expected Finish and ended it at its start, 25 values).
            || (status != Status::Completed && use_expected_finish && a.expected_finish.is_some() && !alap(a)
                && !(status == Status::NotStarted && lagged_unitless_driver(a)))
            // A not-started activity without a driving assignment that carries remaining units is placed by its own duration
            // too as expected, where SAM refused it before ("needs at least one driving assignment with remaining
            // units: The standard behaviour places those assignments by their import windows, as it does a unitless assignment beside one with units
            // (`rows`, unitless rows), and the activity spans them (`unitless_by_window`).
            || (status == Status::NotStarted && !has_driving_units(a) && !unitless_by_window(a) && !lagged_unitless_driver(a))
            // An In Progress one with no driving assignment at all keeps its remaining duration as a Task does (rdalap2 fix
            // remaining duration, e.g. a reference case a reference case 7 h from Mon 4 May 08:00 to 16:00, a reference case a reference case 48 h; the 9
            // that release takes to 0 and the 4 others have an Expected Finish in use, already placed this way; SAM finished all 56 at
            // their early start).
            || (status == Status::InProgress && !has_driving_rows(a)))
}

/// Nightlev: whether a driving assignment has a lag and no remaining units. A Not Started Fixed Duration activity with one is
/// placed by its assignments, each unitless lagged one a point at the activity's start plus its lag, the activity running to the
/// latest (`rows`, as fz-s1433653 A1120): The 25.12 release fz-s4197739 A1090 (8 h activity, its three assignments left no units by their
/// lags of 8, 8 and 16 h at import): 27 May 11:30 to 31 May 11:30, where its own duration ended it on 28 May; fz-s7720473 A1200.
fn lagged_unitless_driver(a: &Activity) -> bool {
    a.resources.iter().filter_map(|value| ResourceAssignment::read(value).ok()).any(|row| {
        row.drives_activity && sam_domain::assignments::zero_hours(&row.remaining_units_hours)
            && row.lag_hours.as_deref().is_some_and(|lag| !sam_domain::assignments::zero_hours(lag))
    })
}

/// Whether the activity holds an As Late As Possible constraint (`window_mode`).
pub(super) fn alap(a: &Activity) -> bool {
    a.constraints.iter().any(|c| c.get("kind").and_then(|k| k.as_str()) == Some("sam_as_late_as_possible_v1"))
}

/// placed by those assignments' import windows (`rows`: each a unitless row working its crew's hours inside the window from its
/// Planned Start, Units/Time 0, or a point at the first time both calendars work, its lag later, Units/Time kept, when its crew
/// activities: its early finish is its last assignment's finish, and 96 of them place every
/// assignment so; a reference case a reference case (8 h, R8 no units, R9 no units with 13 h of lag on a 24-hour crew): R8 at Thu
/// 08:00, R9 at 21:00, the activity 08:00 to 21:00 (9 h; late R8 Sat, its crew's last finish before the bound,
/// late start there, float 20), where SAM gave it its own 8 h to 16:00 (late start, float 21); a reference case a reference case
/// (R3's Monday window): 18 Apr 08:00-16:00 at Units/Time 0. The kept binary of 261b2b30 differed on 99 of the 102 (1,624
/// values of their own).
fn unitless_by_window(a: &Activity) -> bool {
    matches!(a.duration_type.as_str(), "fixed_units" | "fixed_units_per_time") && has_driving_rows(a)
}

/// Whether the activity has a driving assignment at all (`window_mode`).
fn has_driving_rows(a: &Activity) -> bool {
    a.resources.iter().filter_map(|value| ResourceAssignment::read(value).ok()).any(|row| row.drives_activity)
}

/// Whether a driving assignment has remaining units (calc6, `window_mode`).
pub(super) fn has_driving_units(a: &Activity) -> bool {
    a.resources.iter().filter_map(|value| ResourceAssignment::read(value).ok())
.any(|row| row.drives_activity && !sam_domain::assignments::zero_hours(&row.remaining_units_hours))
}

/// Whether a driving assignment has remaining units at a positive Units/Time of its own (calc6, `window_mode`).
fn assignments_place(a: &Activity) -> bool {
    a.resources.iter().filter_map(|value| ResourceAssignment::read(value).ok()).any(|row| {
        let rate = row.remaining_units_per_hour.as_deref().or(row.fixed_units_per_hour.as_deref());
        row.drives_activity
            && !sam_domain::assignments::zero_hours(&row.remaining_units_hours)
            && rate.is_some_and(|r| crate::resources::wide_decimal(r).is_ok_and(|(n, _)| n > 0))
    })
}

/// E5: whether a Resource Dependent activity's driving assignments take the data-date length (a not-started Fixed
/// Units activity). An In Progress one keeps its assignments' own Units/Time from the file, as a Fixed Units/Time one
/// does.
fn data_date_placement(a: &Activity, status: Status, window: bool) -> bool {
    !window && status == Status::NotStarted && matches!(a.duration_type.as_str(), "fixed_units" | "fixed_units_per_time")
}

/// Remaining units over a rate, in minutes (units and rate read by `resources::wide_decimal`, without money's 9-place
/// limit). The rate is kept as the file gives it (the standard behaviour writes rates such as
/// 1.05263157894737) and the work, computed exactly, is rounded to the nearest minute, half a minute up, and is at least
/// one minute for remaining units. Before, work that was not a whole number of minutes was refused; that refusal is
/// replaced because SAM opens and schedules what the standard behaviour does. The rounding is unverified:
/// none of the 3,973 retained XERs (the 25.12 release behaviourE5 cases skipped) has
/// scheduling a started or Fixed Units/Time Resource Dependent assignment whose rate leaves part of a minute.
fn minutes_of(units: &str, rate: &str) -> Result<i64> {
    let (un, us) = crate::resources::wide_decimal(units)?;
    let (rn, rs) = crate::resources::wide_decimal(rate)?;
    if rn == 0 {
        return Err("A driving assignment needs a positive Units/Time".into());
    }
    let range = "Work exceeds the exact range";
    let num = un.checked_mul(60).and_then(|v| v.checked_mul(10u128.checked_pow(rs)?)).ok_or(range)?;
    let den = rn.checked_mul(10u128.checked_pow(us).ok_or(range)?).ok_or(range)?;
    let twice = num.checked_mul(2).and_then(|v| v.checked_add(den)).ok_or("Work exceeds the exact range")?;
    let rounded = twice / den.checked_mul(2).ok_or("Work exceeds the exact range")?;
    let rounded = if un > 0 { rounded.max(1) } else { rounded };
    let work = i64::try_from(rounded).map_err(|_| "Work exceeds the exact range")?;
    if work > MAX_CALENDAR_DAYS * 1440 {
        return Err(HORIZON_ERROR.into());
    }
    Ok(work)
}

/// Whether two calendars have the same working time (week, shifts and exceptions), whatever their IDs and conversions.
fn same_working_week(a: &sam_domain::schedule::Calendar, b: &sam_domain::schedule::Calendar) -> bool {
    a.working_weekdays == b.working_weekdays
        && a.work_intervals == b.work_intervals
        && a.weekday_intervals == b.weekday_intervals
        && a.exceptions == b.exceptions
}

/// R10 rdns: a Not Started Resource
/// Dependent activity of a Fixed Duration type (Fixed Duration and Units, Fixed Duration and Units/Time, a blank type read as the first)
/// keeps the duration the file gives and the standard behaviour writes each resource's Units/Time as its units over that duration (qty 40, rate 1, 16 h:
/// 16 h, rate 2.5), where the file's rate would have made it 40 h. Applies when a driving assignment's units over its rate are not the
/// remaining duration and every such resource works the activity's own calendar (a crew on another calendar stays placed by its rate:
fn fixed_duration_kept(
    a: &Activity,
    status: Status,
    directory: &[LocalResource],
    project: usize,
    cal_index: &BTreeMap<(usize, &str), usize>,
    calendars: &[sam_domain::schedule::Calendar],
) -> bool {
    if a.activity_type != "resource_dependent" || status != Status::NotStarted
        || matches!(a.duration_type.as_str(), "fixed_units_per_time" | "fixed_units") {
        return false;
    }
    let Some(remaining) = a.remaining_duration_hours.or(Some(a.duration_hours)).map(|h| i64::from(h.minutes())) else { return false };
    if remaining <= 0 {
        return false;
    }
    let mut differs = false;
    for value in &a.resources {
        let Ok(row) = ResourceAssignment::read(value) else { return false };
        if !row.drives_activity || sam_domain::assignments::zero_hours(&row.remaining_units_hours) {
            continue;
        }
        if row.lag_hours.as_deref().is_some_and(|l| !sam_domain::assignments::zero_hours(l)) {
            return false;
        }
        let own = directory.iter().find(|r| r.id == row.resource_id).and_then(|r| r.calendar_id.as_deref());
        // R10 rdunits4 (the 25.12 release a reference case / a reference case / a reference case B1, C4, C5: the crew's calendar is a copy of the activity's under its own
        // ID, and the rate is still units over the 16 h): a crew works the activity's calendar when its working week is the same,
        // whatever its ID. A crew whose week differs keeps the rate placement for Fixed Duration and Units, but a Fixed Duration and
        // Units/Time activity ("fixed_duration", DT_FixedDrtn) still keeps its duration and units there and takes the Units/Time
        // as units over the crew's hours inside the window (a reference case C3 16 units 1 -> 0.864864864864865 = 16 / 18.5 h, C10 24 units
        // 1 -> 1.5 = 24 / 16 h beside a crew holiday, C11 32 units -> 1.72972972972973 = 32 / 18.5 h; rule-eval over the Fixed
        // Duration and Units/Time and blank-type Not Started rows without Expected Finish, constraint or lag: 69 of 69 right, 7
        // fixes, 0 breaks, 59 of 59 with crew calendars unlike the activity's).
        let crew_calendar = own.and_then(|c| cal_index.get(&(project, c))).and_then(|i| calendars.get(*i));
        let activity_calendar = cal_index.get(&(project, a.calendar.as_str())).and_then(|i| calendars.get(*i));
        let _ = (crew_calendar, activity_calendar, same_working_week);
        let unlike = own.is_some_and(|c| c != a.calendar);
        // R10 bisect: the Fixed Duration and Units/Time branch for a crew on an unlike calendar is withdrawn. Measured on b4 -> b5
        // it fixed none of a reference case's cells (C3, C10, C11) and moved 34 new ones, and it zeroed the duration of fixed-duration
        // Resource Dependent activities whose crew calendar differs from the activity's only by holidays (fuzzin fz-s1872545
        // A1200, A1330: 120 h and 40 h -> 0, a week of late dates after them; same in fz-s2555262, fz-s2166324, fz-s7322688).
        if unlike {
            return false;
        }
        let Some(rate) = row.remaining_units_per_hour.as_deref().or(row.fixed_units_per_hour.as_deref()) else { return false };
        match minutes_of(&row.remaining_units_hours, rate) {
            Ok(m) if m != remaining => differs = true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    differs
}

#[allow(clippy::too_many_arguments)]
pub(super) fn rows(
    a: &Activity,
    project: usize,
    kind: Kind,
    status: Status,
    cal_index: &BTreeMap<(usize, &str), usize>,
    directory: &[LocalResource],
    calendars: &[sam_domain::schedule::Calendar],
    use_expected_finish: bool,
) -> Result<Vec<RdRow>> {
    if kind != Kind::ResourceDependent {
        return Ok(Vec::new());
    }
    // the mandatory date); they are no longer refused.
    let window = window_mode(a, status, use_expected_finish) || fixed_duration_kept(a, status, directory, project, cal_index, calendars);
    let by_length = data_date_placement(a, status, window);
    let mut out = Vec::new();
    for value in &a.resources {
        let assignment = ResourceAssignment::read(value)?;
        let resource = directory.iter().find(|r| r.id == assignment.resource_id)
.ok_or_else(|| format!("Resource {} is not in the resource directory", assignment.resource_id))?;
        // A resource without a calendar of its own (typed by ID and type only) works the activity's calendar.
        let cal = resource.calendar_id.as_deref().and_then(|id| cal_index.get(&(project, id))).copied()
.or_else(|| cal_index.get(&(project, a.calendar.as_str())).copied());
        let has_work = status != Status::Completed
            && !sam_domain::assignments::zero_hours(&assignment.remaining_units_hours);
        if has_work && cal.is_none() {
            return Err(format!("Resource {}: a Resource Dependent assignment with remaining work needs its resource calendar", resource.id));
        }
        // The 25.12 release, a reference case, Fixed Units in progress: 64 remaining units at 0.5 an hour beside a
        // planned 2 give 128 h).
        let rate = assignment.remaining_units_per_hour.clone().or_else(|| assignment.fixed_units_per_hour.clone())
.or_else(|| resource.capacity_units_per_hour.clone());
        // E5: a Fixed Units driving assignment's work and Units/Time are set once the calendars exist.
        // Rdqty: a driving assignment with no units but a lag, beside one that
        // has units, keeps its import window too: The standard behaviour gave it the window's working time less the lag (R1 of A1130: the
        // 06:00-18:00 crew's 10 h from 00:00 to 16:00, less 8 h of lag = 2 h, 16:00 to 18:00; the activity ended there) and
        // Units/Time 0, where SAM ended it at its lag with no length.
        // Rdalap: the same without a lag. A unitless assignment beside one with units works its
        // import window from the first time both calendars work (a reference case a reference case: R4 Mon 27 Apr 07:00-10:00 after R6's
        // Fri-Sat window, the activity ending there; a reference case R10 08:00-16:00 beside R9), Units/Time 0; a window its
        // crew does not work leaves it no length at that start, Units/Time kept (a reference case a reference case R11 Wed 24 Feb 08:00,
        // the activity's early start, before R8's 10:00). Corpus, no-constraint activities: 114 of 119 such rows placed as
        // The standard behaviour places them.
        let unitless_beside_units = by_length && assignment.drives_activity && !has_work && status == Status::NotStarted
            && cal.is_some();
        let data_date_length = (by_length && assignment.drives_activity && has_work) || unitless_beside_units;
        let work = if !window && !data_date_length && assignment.drives_activity && has_work {
            let rate = rate.as_deref().ok_or_else(|| {
                format!("Resource {}: a driving assignment needs a Units/Time or the resource's Max Units/Time", resource.id)
            })?;
            Some(minutes_of(&assignment.remaining_units_hours, rate)?)
        } else {
            None
        };
        let lag = match assignment.lag_hours.as_deref() {
            Some(text) => i64::from(sam_domain::schedule::Hours::parse(text)?.minutes()),
            None => 0,
        };
        // A Not Started driving assignment with a lag and no remaining units still spans its lag: it starts and ends the lag
        // after the activity's start, and the activity runs to there (the 25.12 release fuzz fz-s1433653 A1120, Fixed Units/Time, 24 h
        // lag, 0 units: early 18 to 21 Oct 08:00, remaining 24 h; SAM ended it with the other assignment at 10:30, 2.5 h).
        let work = if work.is_none() && lag > 0 && !window && (!data_date_length || unitless_beside_units) && status == Status::NotStarted
            && assignment.drives_activity && !has_work && cal.is_some()
        {
            Some(0)
        } else {
            work
        };
        // Such an assignment starts at the first time both calendars work (calcA, a reference case: a crew working 06:00-18:00 beside
        // a 07:00-17:00 activity, lag 16 h from 07:00 ends 2026-04-14 11:00, not 10:00 from 06:00).
        let lag_only = work == Some(0) && !has_work;
        let common = lag_only || !window && matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration");
        out.push(RdRow { assignment, cal, work, rate, window, fixed_duration: matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration"), fixed_rate: a.duration_type == "fixed_units_per_time", fixed_duration_rate: a.duration_type == "fixed_duration", data_date_length, lag, common, import_rate: a.duration_type != "fixed_units" });
    }
    if !window && status == Status::NotStarted && !out.iter().any(|row| row.work.is_some() || row.data_date_length) {
        return Err("A Resource Dependent activity needs at least one driving assignment with remaining work".into());
    }
    Ok(out)
}

/// E5: sets each Fixed Units driving assignment's work to its resource calendar's working minutes between the data
/// date and the data date plus the activity's remaining duration on the activity calendar, and its Units/Time to the
/// remaining units over that work (the 25.12 release receipts, module notes). Runs once the calendars are built.
pub(super) fn data_date_lengths(acts: &mut [Act<'_>], windows: &[ProjectWindow], cals: &[CompatCalendar]) -> Result<()> {
    for a in acts.iter_mut() {
        if !a.rd.iter().any(|row| row.data_date_length) {
            continue;
        }
        let ac = &cals[a.cal];
        let data_date = windows[a.project].data_date;
        let id = a.id;
        for row in a.rd.iter_mut().filter(|row| row.data_date_length) {
            let rc = &cals[row.cal.ok_or("Missing driving resource calendar")?];
            // Rdrule: the window starts at the
            // assignment's Planned Start (the data date when the file gives none) and ends where the activity's remaining
            // duration, counted on its own calendar from there, ends.
            let from = row.assignment.planned_start.as_deref()
.and_then(|text| Dt::parse_from_str(text, "%Y-%m-%d %H:%M").ok())
.unwrap_or(data_date);
            let window_end = ac.finish(ac.pos(from)? + a.remaining)?;
            let work = rc.pos(window_end)? - rc.pos(from)? - row.lag;
            // own planned dates on its calendar, its lag already inside them (a standard-saved file writes a lagged assignment's
            // Planned Start the lag after the activity's): The 25.12 release fz-s4646385 ACT-0044 RES1, lag 24 h, Planned Start and
            // Finish Mon 10 May 08:00: no length at 08:00, Units/Time kept, where the activity's 36 h from there less the lag
            // gave SAM 8 h to 17:00 and moved the whole network a day. Corpus scan (evidence rdalap2-dev lagwin.py -lag0, every
            // unitless not-started Fixed Units or Units/Time row with a Planned Finish): 41 of 41 rows, against 33 for the
            // remaining-duration window; rows without one (the cpp-cpm-engine corpus) are unchanged.
            let unitless = sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours);
            let work = match row.assignment.planned_finish.as_deref().and_then(|text| Dt::parse_from_str(text, "%Y-%m-%d %H:%M").ok()) {
                Some(finish) if unitless && row.assignment.planned_start.is_some() => (rc.pos(finish.max(from))? - rc.pos(from)?).max(0),
                _ => work,
            };
            // A lag as long as the activity leaves the assignment no work (the 25.12 release, a reference case
            // A1070: 8 h of duration, 16 h of lag, Units/Time kept, no units).
            // The same when the crew works none of the activity's remaining duration from the data date (a data date on a
            // crew day off; hds2-shift-cal-target A1050, the 25.12 release): no units, Units/Time kept, the assignment of no length
            // at the activity's own start.
            // Nightlev: a row the file gives no Planned Start, in a project whose Link Budget and At Completion is
            // off, keeps the file's Units/Time (commands resource_copy holds it as the remaining Units/Time) and works its units at
            // that rate, whatever this window holds: The 25.12 release fuzz captures fz-s4440901, fz-s4231416, fz-s6012603, fz-s9748898,
            // at 0.5, 16 h lag on a 16 h activity: 16 h from 8 Jul 08:00, where the window left no work). With Link Budget on the
            // review already set the rate over this window, which the lines below compute again.
            // Calc r8: a row the file gives a Planned Finish too (a standard-saved file: the activity was scheduled and saved) keeps the
            // file's Units/Time and works its units at it; its import window is not read again. The 25.12 release fuzz (inputs are the standard
            // Planned Finish keeps its rate, 404 of 404, its remaining dates working units / rate on its crew calendar (404 of
            // 404); the public corpus rows with one, 16 of 16; every other corpus row has no Planned
            // Finish and keeps the window rule. fz-s1491565 A1140 RES5LABOR 1.5 an hour, where the window gave 1.36363636363636
            // and ended it two days late (47 activities, about 440 values in 19 fuzz files).
            let saved_plan = row.assignment.planned_finish.is_some() && row.assignment.planned_start.is_some();
            if (saved_plan || (row.assignment.planned_start.is_none() && row.assignment.remaining_units_per_hour.is_some())) && !unitless
                && let Some(rate) = row.rate.clone().filter(|r| crate::resources::wide_decimal(r).is_ok_and(|(n, _)| n > 0))
            {
                row.work = Some(minutes_of(&row.assignment.remaining_units_hours, &rate)?);
                continue;
            }
            if work <= 0 {
                row.work = Some(0);
                continue;
            }
            row.rate = Some(crate::resources::rate_per_minutes(&row.assignment.remaining_units_hours, work)
.map_err(|e| format!("{id}, resource {}: {e}", row.assignment.resource_id))?);
            row.work = Some(work);
        }
    }
    Ok(())
}

/// Nightlev: an In Progress Resource Dependent activity's assignment lag counts from the activity's actual
/// start: what its resource calendar worked between the actual start and the data date has elapsed, and the assignment starts
/// Progress RD assignment with a lag, 23 of 23): fz-s4376650 ACT-0003 RES2, 24 h lag, started Thu 22 Apr 08:00, data date Mon
/// 26 Apr 08:00 (16 h worked): remaining start Tue 27 Apr 08:00 (8 h left), where SAM took the whole 24 h to Thu 29 Apr; 20
/// rows whose lag had elapsed start with their activity. The standard behaviour keeps writing TASKRSRC relag_drtn_hr_cnt as the file holds it.
pub(super) fn started_lags(acts: &mut [Act<'_>], windows: &[ProjectWindow], cals: &[CompatCalendar]) -> Result<()> {
    for a in acts.iter_mut() {
        if a.status != Status::InProgress || a.rd.iter().all(|row| row.lag <= 0) {
            continue;
        }
        let Some(actual) = a.actual_start else { continue };
        let data_date = windows[a.project].data_date;
        if actual >= data_date {
            continue;
        }
        for row in a.rd.iter_mut().filter(|row| row.lag > 0) {
            let Some(c) = row.cal else { continue };
            let rc = &cals[c];
            let worked = (rc.pos(data_date)? - rc.pos(actual)?).max(0);
            row.lag = (row.lag - worked).max(0);
        }
    }
    Ok(())
}

/// Calc6 r9: an In Progress activity's driving assignment with no remaining units, beside one with units, works a window of its
/// crew's time as a not-started one does: the crew's working time from the data date's first activity working time to the end
/// of the activity's remaining duration counted on the activity calendar from there, less the file's lag; where the crew works
/// none of that window it keeps the remaining duration itself. The activity then spans it. The 25.12 release cx25 (evidence run9-calc6
/// ipwin.py, 34 started zero-unit rows beside units): 26 follow the window less the lag, 2 more the fallback, 6 neither
///. a reference case a reference case (data date Fri 16 Oct 08:00, crew from Mon 19
/// Oct 08:00 outside the 13 h window): R12 Mon 19 Oct 08:00 to Tue 20 Oct 13:00 (13 h), the activity's early finish with it
/// where SAM kept the row a point and the activity at the units row's Sat 17 Oct 09:00; a reference case (8 h), a reference case (14 h
/// from Mon 30 Mar 08:00), a reference case (10 h), a reference case (2 h).
pub(super) fn started_zero_windows(acts: &mut [Act<'_>], windows: &[ProjectWindow], cals: &[CompatCalendar]) -> Result<()> {
    for a in acts.iter_mut() {
        if a.status != Status::InProgress || a.remaining <= 0 || a.rd.iter().any(|row| row.window) {
            continue;
        }
        if !a.rd.iter().any(|row| row.work.is_some_and(|w| w > 0)) {
            continue;
        }
        let ac = &cals[a.cal];
        let t0 = ac.next_start(windows[a.project].data_date)?;
        let end = ac.finish(ac.pos(t0)? + a.remaining)?;
        let remaining = a.remaining;
        for row in a.rd.iter_mut() {
            let Some(c) = row.cal else { continue };
            if row.work.is_some() || !row.assignment.drives_activity || row.assignment.actual_finish.is_some()
                || !sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours)
            {
                continue;
            }
            let rc = &cals[c];
            // Rdip: the crew's window counts from the data date itself, not from the activity's first working time after
            // it: a 24-hour crew works the gap too. The 25.12 release cx25 a reference case (data date Sun 5 Jul 17:00, activity from Mon
            // 07:00, units row to Tue 13:00): the zero row 44 h = 5 Jul 17:00 to 7 Jul 13:00, where from Mon 07:00 it was
            // 30 h; a reference case 15 h, a reference case 72.5 h, a reference case 73 h likewise, and the 17 other lag-free started zero rows still match.
            let s = rc.next_start(windows[a.project].data_date)?;
            let avail = if end > s { rc.pos(end)? - rc.pos(s)? } else { 0 };
            // Rdip: the lag still to run, not the file's: what the crew worked from the actual start to the data date
            // has elapsed (`started_lags`). The 25.12 release cx25, all 34 started zero-unit rows beside units: window = crew time
            // from the data date to the activity's end less the lag left (a reference case lag 4 h started 6 days before: 15 h, not
            // 11 h; a reference case / a reference case lag 8 h likewise; a reference case lag 8 h started 1 h before: 13.5 - 7).
            let left = row.lag.max(0);
            let work = if avail > 0 { (avail - left).max(0) } else { remaining };
            if work > 0 {
                row.work = Some(work);
            }
        }
    }
    Ok(())
}

/// E5: the first time at or after `from` that is working time on both the resource calendar and the activity calendar
/// not a resource working day and the resource's Monday starts at 06:00).
///
/// Nightcalc: calendars that share no working time at all (a night 18:00-24:00 activity calendar beside a 08:00-17:00 crew)
/// never meet; SAM searched to the calculation horizon and refused the whole file (the 25.12 release fuzz fz-s3625452 A1310, 205
/// activities, 8,568 values missing). The standard behaviour schedules it: the crew's first working time after the activity calendar's first
/// working time (A1310: SS 16 bound Thu, night calendar 18:00, crew Fri = the standard early start; its
/// assignment one more step on, Sat). Past a year without a common time, that single step is taken.
fn both_start(rc: &CompatCalendar, ac: &CompatCalendar, from: Dt) -> Result<Dt> {
    Ok(both_start_met(rc, ac, from)?.0)
}

/// `both_start`, and whether the two calendars met (false: they share no working time and the steps below were taken).
/// Calc r8: The standard behaviour then places the assignment one more alternation on than the activity's start: the crew's next working time
/// after the activity calendar's next working time after the crew's (fz-s3625452 A1310: from Thu the night
/// calendar's Thu 18:00, the crew's Fri 08:00 = the activity's early start, the night's Fri 18:00, the crew's Sat
/// 08:00 = the assignment's restart, the 25.12 release; SAM placed it Fri). The activity's early dates stay one alternation on
/// (`forward_windows`, its crew span).
fn both_start_met(rc: &CompatCalendar, ac: &CompatCalendar, from: Dt) -> Result<(Dt, bool)> {
    let mut t = from;
    let give_up = from.checked_add_signed(chrono::Duration::days(366)).unwrap_or(from);
    for _ in 0..100_000 {
        let on_resource = rc.next_start(t)?;
        let on_activity = ac.next_start(on_resource)?;
        if on_activity == on_resource {
            return Ok((on_resource, true));
        }
        if on_activity > give_up {
            let first = rc.next_start(ac.next_start(from)?)?;
            return Ok((rc.next_start(ac.next_start(first)?)?, false));
        }
        t = on_activity;
    }
    Err("The resource calendar and the activity calendar share no working time".into())
}

/// A not started Resource Dependent activity of no duration (the standard behaviour writes Original Duration 0 for one whose crew has no units, the
/// corpus round-trip shape) starts at the first time both its crew's calendar and its own work, at or after the logic start:
/// The 25.12 release a reference case, crew Monday to Friday 08:00-17:00 on a 24-hour activity calendar, logic start Wed 22 Apr 17:00 (the
/// data date), early start and finish Thu 23 Apr 08:00 where SAM left Wed 17:00 (a reference case, a Mandatory Start on a crew
/// holiday, starts the crew's next working time the same way). None when the activity has duration, is started, or has no
pub(super) fn zero_duration_start(m: &Model<'_>, a: &Act<'_>, start: Dt) -> Result<Option<Dt>> {
    if a.status != Status::NotStarted || a.remaining != 0 {
        return Ok(None);
    }
    let ac = &m.cals[a.cal];
    for row in a.rd.iter().filter(|row| row.assignment.drives_activity) {
        if let Some(rc_index) = row.cal {
            return both_start(&m.cals[rc_index], ac, start).map(Some);
        }
    }
    // Calc7: the same when no assignment drives the dates (its planned units are 0: the
    // import's `driving_task_ids`) or a driving one has no resource calendar: the earliest such time over the assignments. The 25.12 release
    // fuzz fz-s7322688 A1540 (Fixed Duration and Units, Start On or After Mon 12 Jul 00:00, 24-hour activity calendar, crews
    // Monday-Friday 08:00-17:00): early start and finish 12 Jul 08:00 (every assignment's restart / reend 08:00), SAM 00:00; A1690
    // (Fixed Duration and Units/Time, FS 8 bound Mon 9 Aug 17:00): Tue 10 Aug 08:00, SAM 9 Aug 17:00. Every not-started zero-duration
    // Resource Dependent activity with assignments of the 143 fuzz files (7, evidence run9-calc7 zrd.py): early start = the
    // assignments' restart in 7 of 7; the other 5 SAM already matched.
    let mut earliest: Option<Dt> = None;
    for row in &a.rd {
        if let Some(rc_index) = row.cal {
            let t = both_start(&m.cals[rc_index], ac, start)?;
            earliest = Some(earliest.map_or(t, |u| u.min(t)));
        }
    }
    Ok(earliest)
}

/// RD late dates: the last time at or before `to` that ends working time on both the resource
/// calendar and the activity calendar, the backward mirror of `both_start`. A Fixed Units assignment's late finish is
/// held there: The 25.12 release finished A1030 of x12-resource-dependent-04 at Fri 15 Jan 17:00 against its successor's late
/// start Mon 18 Jan 08:00, where the six-day crew's own calendar ends work at Mon 08:00 (it works 07:00-08:00).
fn both_finish(rc: &CompatCalendar, ac: &CompatCalendar, to: Dt) -> Result<Dt> {
    let mut t = to;
    // Nightcalc: calendars with no common working time take a single step back, as `both_start` does forward.
    let give_up = to.checked_sub_signed(chrono::Duration::days(366)).unwrap_or(to);
    for _ in 0..100_000 {
        let on_resource = rc.prev_finish(t)?;
        let on_activity = ac.prev_finish(on_resource)?;
        if on_activity == on_resource {
            return Ok(on_resource);
        }
        if on_activity < give_up {
            // Calc r8: one more alternation back, as the standard behaviour places the late dates there (fz-s3625452 A1310: Tue 21 Sep 17:00 where
            // a single step gave Wed 22 Sep 17:00; its predecessors' late dates follow).
            let first = rc.prev_finish(ac.prev_finish(to)?)?;
            return rc.prev_finish(ac.prev_finish(first)?);
        }
        t = on_activity;
    }
    Err("The resource calendar and the activity calendar share no working time".into())
}

/// RD-EF: a Resource Dependent activity placed by its Expected Finish (window placement). Each
/// driving assignment works its resource calendar's time from `start` (the activity's early start on its own calendar)
/// to the resource calendar's last working finish at or before the Expected Finish; an assignment of an In Progress
/// activity that already holds an actual finish (the completed activity reopens by its Expected Finish, import rule
/// in exchange project_import.rs) counts from that actual finish instead. Returns each such assignment's resource
/// calendar and length; none when no length is positive (the Expected Finish has passed: the task rule applies).
/// 17:00, four-day crew 06:00-17:00: 120 crew hours, from the data date Mon 11 Jan 08:00 to Mon 1 Feb 08:00, remaining
/// hours, early end Thu 28 Jan 08:00, remaining 96, late 11 Jan 09:00 to 28 Jan 09:00; Fri 29 Jan, a crew day off: the
/// same as Thursday); capture c3 (crew Monday to Thursday 08:00-19:00, Expected Finish Fri 12 Mar 17:00: 40 crew hours
/// from the data date, early end Thu 11 Mar 19:00, remaining 32, late 4 Mar 17:00 to 11 Mar 17:00); In Progress without
/// an assignment actual finish, counted from the data date: a reference case (38 crew hours, late
/// Unverified: an activity start the crew does not work (the assignment then starts at the first common working time,
/// `both_start`, as the E5 placement does), several driving assignments (the activity spans them).
/// resource calendar and shortens it by as much, the end staying at the crew's last finish before the Expected Finish (the standard behaviour
/// 25.12 a reference case a reference case, Mandatory Start Fri 10 Jul 08:00, Expected Finish Sat 25 Jul: R5, 4 h of lag, works Mon 13 Jul
/// 12:00 to Thu 23 Jul 16:00, 175.38 units; SAM started it 08:00 with 187.08). The tuple is (calendar, length, lag, assignment
/// index).
pub(super) fn expected_lengths(m: &Model<'_>, a: &Act<'_>, start: Dt, expect: Dt) -> Result<Vec<(usize, i64, i64, usize)>> {
    let mut out = Vec::new();
    for (j, row) in a.rd.iter().enumerate().filter(|(_, row)| row.assignment.drives_activity) {
        let Some(rc_index) = row.cal else { continue };
        let rc = &m.cals[rc_index];
        let end = rc.prev_finish(expect)?;
        let from = match (a.status, row.assignment.actual_finish.as_deref()) {
            (Status::InProgress, Some(text)) => date(text)?.min(start),
            _ => start,
        };
        let lag = if a.status == Status::NotStarted { row.lag } else { 0 };
        let mut length = rc.pos(end)? - rc.pos(from)? - lag;
        // Thu 19 Mar 14:30, R4 on a Monday-Friday 08:00-16:00 crew with 4 h of lag and 152 units): the lag leaves no working time before the
        // Expected Finish, and the standard behaviour does not drop the assignment or zero its units: it works its import window (`import_window_minutes`,
        // 20 h, units 152 at 7.6) from the lag's end, Mon 23 Mar 10:30 to Wed 25 Mar 14:30, and the activity ends there (remaining 144 h);
        // SAM left it no length and zero units. Same form in a reference case a reference case R1 (22.5 h, rate 1.4222 = 32 / 22.5) and a reference case a reference case
        // A1210 R2 (66 h, 96 units at 1.4545). Only a not-started assignment with a lag and a Planned Start for its window.
        if length <= 0 && lag > 0 && a.status == Status::NotStarted
            && let Some(w) = import_window_minutes(m, a, row)?.filter(|w| *w > 0)
        {
            length = w;
        }
        // hour on a crew calendar that has Wed 15 Jul off, R3 13.5 units): the crew has no working time before the Expected Finish and
        // The standard behaviour does not drop the assignment: it keeps its units and Units/Time and works them from the crew's next working time, Thu 16
        // Jul 07:00 to 15:00 (7 h), and the activity runs to it (remaining 11.5 h, reend 15:00; SAM left R1 a point at 07:00, 0 units).
        // The 25.12 release cx25 + fuzzin + lev-all (evidence run10-trace7 NOTES, every In Progress Resource Dependent row with an Expected
        // Finish and units): 4 rows where SAM wrote 0 units, 4 of 4 kept by the standard behaviour,
        // 0 rows with units zeroed by the standard behaviour.
        if length <= 0 && lag == 0 && a.status == Status::InProgress
            && let Some(rate) = row.assignment.remaining_units_per_hour.clone().or_else(|| row.assignment.fixed_units_per_hour.clone())
            && let Ok(own) = minutes_of(&row.assignment.remaining_units_hours, &rate)
            && own > 0
        {
            length = own;
        }
        if length > 0 {
            out.push((rc_index, length, lag, j));
        }
    }
    Ok(out)
}

/// Gridfix R2: a crew that
/// shares no working time with the activity calendar (a day crew beside a night activity) starts at its own next working time from the
/// start of the assignments that do work the activity calendar, one alternation on, not two: g110 (night activity, a Monday-Thursday
/// 06:00-17:00 crew and a night crew, Expected Finish Fri 14 May 17:00): the day crew Thu 29 Apr 06:00 to Thu 13 May 17:00, the night
/// crew from Wed 28 Apr 18:00; g222 the Monday-Friday crew Tue 4 May 08:00 beside the night crew Mon 3 May 18:00. SAM started it a
/// whole alternation later (Mon 3 May) and ended the activity four days late, which shifted the late dates of the whole file.
/// Alone (no assignment that works the activity calendar) the two-alternation start stays (fz-s3625452 A1310).
pub(super) fn expected_row_start(m: &Model<'_>, a: &Act<'_>, rows: &[(usize, i64, i64, usize)], rc_index: usize, start: Dt) -> Result<Dt> {
    let ac = &m.cals[a.cal];
    let mut meeting_start: Option<Dt> = None;
    for &(other, _, _, _) in rows {
        let (t, met) = both_start_met(&m.cals[other], ac, start)?;
        if met {
            meeting_start = Some(meeting_start.map_or(t, |x| x.min(t)));
        }
    }
    Ok(match (both_start_met(&m.cals[rc_index], ac, start)?, meeting_start) {
        ((_, false), Some(first_met)) => m.cals[rc_index].next_start(first_met)?,
        ((t, _), _) => t,
    })
}

/// RD-EF early dates: each assignment from the first time at or after `start` that both calendars work, its length on
/// its resource calendar; the activity spans them.
pub(super) fn expected_forward(m: &Model<'_>, a: &Act<'_>, rows: &[(usize, i64, i64, usize)], start: Dt) -> Result<Option<Window>> {
    let ac = &m.cals[a.cal];
    let mut span: Option<Window> = None;
    // The activity's start: the earliest first common working time of its assignments.
    let mut first: Option<Dt> = None;
    for &(rc_index, _, _, _) in rows {
        let t = both_start(&m.cals[rc_index], ac, start)?;
        first = Some(first.map_or(t, |u| u.min(t)));
    }
    for &(rc_index, length, lag, _) in rows {
        let rc = &m.cals[rc_index];
        let s = expected_row_start(m, a, rows, rc_index, start)?;
        let lagged = if lag > 0 { rc.next_start(rc.finish(rc.pos(lag_anchor(rc, s, first)?)? + lag)?)? } else { s };
        let f = rc.finish(rc.pos(lagged)? + length)?;
        span = Some(span.map_or((s, f), |(a0, b0)| (a0.min(s), b0.max(f))));
    }
    Ok(span)
}

/// Calc r8: where a lagged assignment of an activity placed by its Expected Finish counts its lag from: its own first common
/// working time `common` when its crew works on the activity's start day, else its crew's next working time from the activity's
/// start (the R21 split): The 25.12 release a reference case / a reference case a reference case (activity from Mon 22 Feb 08:00, R1's crew off that Monday, 4 h
/// lag): R1 Tue 23 Feb 11:00 to Thu 4 Mar 17:30, where SAM counted from Tue 08:00 (12:30) and ran it to Tue 9 Mar; a reference case X1 and
/// X2 (crew working the start day) keep the common time, 12:30; corpus:
/// 46 of 46 rows (5 with the crew off the start day).
fn lag_anchor(rc: &CompatCalendar, common: Dt, activity_start: Option<Dt>) -> Result<Dt> {
    match activity_start {
        Some(t) if !works_on_day(rc, t)? => rc.next_start(t),
        _ => Ok(common),
    }
}

/// its driving assignments could start is placed by those assignments as if it had none: each from the first common
/// working time at or after `start` (its lag later, on its resource calendar), working its import window
/// (`import_window_minutes`). The Expected Finish and a Mandatory Finish beside it are not used. a reference case / a reference case a reference case
/// A1170: Expected Finish and Mandatory Finish Thu 6 Aug 17:30, logic start Mon 10 Aug 14:30, the crew off 10 and 11 Aug:
/// works its 33 h from Wed 12 Aug 08:00 to Wed 19 Aug 09:00 (units kept), where SAM left it at 10 Aug 14:30 with no
/// Expected Finish in use, x<bs): with the Expected Finish placement for the others, 13 of 13 activities SAM matched, 13 of
/// 17 roots, 17 of 20 others. None when the Expected Finish is later, or an assignment has no planned start.
pub(super) fn expected_passed_rows(m: &Model<'_>, a: &Act<'_>, start: Dt, expect: Dt) -> Result<Option<(Vec<Option<Window>>, Window)>> {
    let ac = &m.cals[a.cal];
    let mut windows = vec![None; a.rd.len()];
    let mut span: Option<Window> = None;
    let mut first: Option<Dt> = None;
    for (j, row) in a.rd.iter().enumerate() {
        if !row.assignment.drives_activity || sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours) {
            continue;
        }
        let Some(rc_index) = row.cal else { continue };
        let rc = &m.cals[rc_index];
        let Some(work) = import_window_minutes_dd(m, a, row)? else { return Ok(None) };
        let s = both_start(rc, ac, start)?;
        let lagged = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s)? + row.lag)?)? } else { s };
        let f = if work == 0 { lagged } else { rc.finish(rc.pos(lagged)? + work)? };
        windows[j] = Some((lagged, f));
        first = Some(first.map_or(s, |t| t.min(s)));
        span = Some(span.map_or((s, f), |(a0, b0)| (a0.min(s), b0.max(f))));
    }
    match (first, span) {
        (Some(first), Some(span)) if expect <= first => Ok(Some((windows, span))),
        _ => Ok(None),
    }
}

/// Calc2 r8: an activity placed by `expected_passed_rows` under a finish-side bound (FF, SF predecessor) whose assignments end
/// before it: each such assignment would end at the bound and start its import window earlier; they all start at the
/// earliest of those starts (the first time both calendars work there) and work forward, as the R23 hold of an import-window
/// assignment does. The 25.12 release a reference case / a reference case a reference case (Expected Finish passed, FF 0 from A1040 ending Thu 25 Feb 12:00):
/// R3 (every-day crew, 21 h) Tue 23 Feb 15:00 to Thu 12:00 and R2 (Monday-Thursday crew, 9 h) from the same 15:00 to Wed 24
/// Feb 14:00, units kept, where SAM stretched both to the bound (34.67 and 17.52 units). Returns the moved windows and span.
pub(super) fn expected_passed_hold(m: &Model<'_>, a: &Act<'_>, windows: &[Option<Window>], bound: Dt) -> Result<Option<(Vec<Option<Window>>, Window)>> {
    let ac = &m.cals[a.cal];
    let mut from: Option<Dt> = None;
    for (j, row) in a.rd.iter().enumerate() {
        let (Some((_, f)), Some(rc_index)) = (windows[j], row.cal) else { continue };
        let rc = &m.cals[rc_index];
        let Some(work) = import_window_minutes_dd(m, a, row)?.filter(|w| *w > 0) else { continue };
        let held = rc.finish_after(bound)?;
        if held > f && let Ok(t) = both_start(rc, ac, rc.start(rc.pos(held)? - work - row.lag)?) {
            from = Some(from.map_or(t, |u| u.min(t)));
        }
    }
    // Assignments with no working time in their import windows only: each a point at the first
    // time both calendars work at or after the bound: The 25.12 release a reference case a reference case (Mandatory Finish and Expected Finish Fri 17
    // Apr 00:00, its Saturday window 0 h, FF -16 bound Mon 27 Apr 08:00): Mon 08:00, units 0.
    let Some(from) = from else {
        let mut out = windows.to_vec();
        let mut span: Option<Window> = None;
        for (j, row) in a.rd.iter().enumerate() {
            let (Some((_, f)), Some(rc_index)) = (windows[j], row.cal) else { continue };
            if import_window_minutes_dd(m, a, row)? != Some(0) || row.lag > 0 || f >= bound {
                return Ok(None);
            }
            let t = both_start(&m.cals[rc_index], ac, bound)?;
            out[j] = Some((t, t));
            span = Some(span.map_or((t, t), |(a0, b0)| (a0.min(t), b0.max(t))));
        }
        return Ok(span.map(|span| (out, span)));
    };
    let mut out = windows.to_vec();
    let mut span: Option<Window> = None;
    for (j, row) in a.rd.iter().enumerate() {
        let (Some((s, f)), Some(rc_index)) = (windows[j], row.cal) else { continue };
        let rc = &m.cals[rc_index];
        let mut placed = (s, f);
        if let Some(work) = import_window_minutes_dd(m, a, row)?
            && f < bound
        {
            let s0 = rc.next_start(from)?;
            let lagged = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s0)? + row.lag)?)? } else { s0 };
            if lagged > s {
                let mut f1 = if work == 0 { lagged } else { rc.finish(rc.pos(lagged)? + work)? };
                // The assignment that reaches the bound ends in the bound's own form there (a reference case / a reference case X7: Mon
                // after a Saturday 03:00 bound, not Friday's finish).
                let held = rc.finish_after(bound)?;
                // Trace9: an In Progress activity's rows end at the crew's previous
                // finish (Thu 7 May 16:00), not in the bound's own form (Fri 8 May 08:00). UNCERTAIN: one activity.
                if rc.pos(f1)? == rc.pos(held)? && a.status != Status::InProgress {
                    f1 = held;
                }
                placed = (lagged, f1);
            }
        }
        out[j] = Some(placed);
        let activity_start = if row.lag > 0 { rc.start(rc.pos(placed.0)? - row.lag)? } else { placed.0 };
        span = Some(span.map_or((activity_start, placed.1), |(a0, b0)| (a0.min(activity_start), b0.max(placed.1))));
    }
    Ok(span.map(|span| (out, span)))
}

/// Calc2 r8: the earliest late start of an In Progress activity's started assignments with no remaining units (no actual
/// finish), placed as `annotate` places them (their crew's working time inside the activity's remaining dates, worked back
/// where such an assignment starts its late dates before the assignments with units, the activity's late start is its late
/// start, 16 of 16 (a reference case a reference case: R12 Wed 30 Sep 12:00 beside R11's 13:00; a reference case a reference case, a reference case a reference case,
/// a reference case a reference case, a reference case a reference case, a reference case a reference case), where SAM kept the units' late start.
pub(super) fn spent_late_start(m: &Model<'_>, a: &Act<'_>, remaining: Option<Window>, late_finish: Dt) -> Result<Option<Dt>> {
    let Some((es, ef)) = remaining.filter(|_| a.status == Status::InProgress) else { return Ok(None) };
    let mut out: Option<Dt> = None;
    for row in &a.rd {
        let assignment = &row.assignment;
        if !sam_domain::assignments::zero_hours(&assignment.remaining_units_hours) || assignment.actual_start.is_none()
            || assignment.actual_finish.is_some()
        {
            continue;
        }
        let Some(c) = row.cal else { continue };
        let rc = &m.cals[c];
        let s = rc.next_start(es)?;
        let f = rc.prev_finish(ef)?.max(s);
        let minutes = rc.pos(f)? - rc.pos(s)?;
        let lf = rc.prev_finish(late_finish)?;
        let ls = if minutes == 0 { lf } else { rc.start(rc.pos(lf)? - minutes)? };
        out = Some(out.map_or(ls, |t| t.min(ls)));
    }
    Ok(out)
}

/// for any Resource Dependent activity (`backward_windows`): each ends at the last time both calendars work at or before
/// `finish_cap` and works its import window backward, a start-side bound holding its start; the activity starts the lag
/// earlier. The 25.12 release a reference case a reference case (Mandatory Finish Mon 11 Jan 16:00, Expected Finish passed): the Monday-Thursday
/// crew's 9 h end 11 Jan 16:00 and start Thu 7 Jan 17:00, the standard late start; the activity calendar's 8 h back gave 11 Jan
/// 08:00, and its predecessor A1090 (In Progress, ALAP) moved with it. a reference case: late start Tue 19 Jan 15:30 from the
/// successor's bound Wed 20 Jan 12:00.
pub(super) fn expected_passed_late(m: &Model<'_>, a: &Act<'_>, finish_cap: Dt, start_cap: Option<Dt>) -> Result<(Vec<Option<Window>>, Option<Window>)> {
    let ac = &m.cals[a.cal];
    let mut span: Option<Window> = None;
    let mut assignments = vec![None; a.rd.len()];
    for (j, row) in a.rd.iter().enumerate() {
        if !row.assignment.drives_activity || sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours) {
            continue;
        }
        let Some(rc_index) = row.cal else { continue };
        let rc = &m.cals[rc_index];
        let Some(work) = import_window_minutes_dd(m, a, row)? else { continue };
        // Calc2 r8: a crew off on the activity calendar's last-finish day ends at its own previous finish (the R26 rule of
        // `backward_windows`): The 25.12 release a reference case / a reference case a reference case R2 (Monday-Thursday crew, cap Fri 2 Apr 08:30): Thu 1 Apr
        // 17:30, not the common time 17:00.
        let crew_off = work > 0 && !works_on_day(rc, ac.prev_finish(finish_cap)?)?;
        // Trace9: the row's late finish is its crew's previous finish
        // before the activity calendar's last finish (Mon 11 Jan 16:00 / Fri 29 May 16:00), not the common time. UNCERTAIN: two activities.
        let mut finish = if crew_off || a.status == Status::InProgress { rc.prev_finish(ac.prev_finish(finish_cap)?)? } else { both_finish(rc, ac, finish_cap)? };
        let mut start = if work == 0 { finish } else { rc.start(rc.pos(finish)? - work)? };
        if let Some(bound) = start_cap {
            // Trace5: a bound the activity calendar does not work at, its previous
            // finish on the bound's day, holds the row at that finish (corpus t5scan1b.py, every not-started task row with an SS / SF
            // successor in cx25 + fuzzin + lev-all: the 7 rows where the forms differ are the standard new form, 1 fix, 0 breaks).
            let at = if ac.next_start(bound)? != bound {
                let pf = ac.prev_finish(bound)?;
                if pf != bound && pf.date() == bound.date() { pf } else { bound }
            } else { bound };
            let held = rc.start_before(at)?;
            if held < start {
                start = held;
                finish = rc.finish(rc.pos(start)? + work)?;
            }
        }
        assignments[j] = Some((start, finish));
        let activity_start = if row.lag > 0 { rc.start(rc.pos(start)? - row.lag)? } else { start };
        span = Some(span.map_or((activity_start, finish), |(a0, b0)| (a0.min(activity_start), b0.max(finish))));
    }
    Ok((assignments, span))
}

/// RD-EF late dates: each assignment ends at the last time at or before `finish_cap` that ends work on both calendars
/// (`both_finish`, as a Fixed Units assignment does) and starts its length earlier on its resource calendar; a
/// start-side bound holds its start (unverified, no receipt binds one).
pub(super) fn expected_backward(m: &Model<'_>, a: &Act<'_>, rows: &[(usize, i64, i64, usize)], finish_cap: Dt, start_cap: Option<Dt>) -> Result<Option<Window>> {
    let ac = &m.cals[a.cal];
    let mut span: Option<Window> = None;
    for &(rc_index, length, lag, _) in rows {
        let rc = &m.cals[rc_index];
        // Calc r8: a not-started one ends at its crew's last finish at or before the activity calendar's last finish at or
        // units of not-started activities placed by an Expected Finish, finish-side successors only): 123 of 125 (both_finish
        // 110); a reference case a reference case R4 (cap Fri 24 Jul 17:00, activity calendar to 16:00, Monday-Thursday crew to 17:30): Thu
        // 23 Jul 17:30, SAM 16:00; a reference case (cap Fri 1 May 08:00): Thu 30 Apr 16:00 either way.
        let mut f = if a.status == Status::NotStarted { rc.prev_finish(ac.prev_finish(finish_cap)?)? } else { both_finish(rc, ac, finish_cap)? };
        let mut s = rc.start(rc.pos(f)? - length)?;
        if let Some(bound) = start_cap {
            // 24-hour activity, bound Tue 1 Sep 20:00, activity calendar Mon-Thu 07:00-12:00 / 12:30-17:30): a bound the activity
            // calendar does not work at, with its previous finish on the bound's day, holds the row at that finish (17:30 to Wed
            // 09:30), as `backward_windows` holds a not-started row (`ns_break`); SAM took the crew's own start_before (18:00 to
            // 10:00). A bound before the calendar's opening (the previous finish another day) keeps the crew's form (a reference case a reference case
            // A1270, bound 07:00: release 07:00). Corpus (evidence run10-trace5 t5scan1.py, every not-started Expected Finish task with an
            // SS / SF successor in cx25 + fuzzin + lev-all, the standard successor late dates): 1 row differs between the two forms,
            // this one, and the standard behaviour has the new form: 1 fix, 0 breaks.
            let at = if ac.next_start(bound)? != bound {
                let pf = ac.prev_finish(bound)?;
                if pf != bound && pf.date() == bound.date() { pf } else { bound }
            } else { bound };
            // Trace5 (the 25.12 release a reference case a reference case: In Progress, Expected Finish, SS bound Wed 16 Dec 17:00 = the data date, R1 a
            // Monday-Friday 07:00-17:00 crew, 24-hour activity calendar): an In Progress activity is held at its crew's first working
            // time at the bound as `backward_windows` holds it (`ip_hold`): late start Thu 17 Dec 07:00, SAM 16 Dec 17:00 (the row
            // itself was right). Corpus (evidence run10-trace5 t5scan5.py, In Progress RD activities with an Expected Finish, an SS /
            // SF successor and a crew whose start-before and next-start forms differ): this is the only row the bound holds; the standard behaviour has
            // the next-start form there (1 fix, 0 breaks).
            let held = if a.status == Status::InProgress {
                let first = rc.next_start(bound)?;
                if first != bound && ac.next_start(bound)? != bound && (first.date() == bound.date() || ac.prev_finish(first)? >= bound) {
                    ac.prev_finish(first)?
                } else { first }
            } else { rc.start_before(at)? };
            if held < s {
                s = held;
                f = rc.finish(rc.pos(s)? + length)?;
            }
        }
        // R10 late: a lagged assignment starts its lag after the activity, so the activity's late start is the lag earlier on
        // the crew's calendar, as `expected_mandatory_late` and `backward_windows` count it. The 25.12 release a reference case a reference case (R7,
        // Monday-Thursday 08:00-16:00 crew, 4 h lag, late from Mon 20 Jul 11:15): activity late start Thu 16 Jul 15:15, where SAM
        // kept R6's Mon 20 Jul 07:15; a reference case a reference case (Mon 25 May 12:00 to 08:00, SAM 08:30), a reference case a reference case (Thu 23 Apr
        // 08:00 to Wed 22 Apr 12:00, SAM 13:30).
        let activity_start = if lag > 0 { rc.start(rc.pos(s)? - lag)? } else { s };
        span = Some(span.map_or((activity_start, f), |(a0, b0)| (a0.min(activity_start), b0.max(f))));
    }
    Ok(span)
}

/// Calc r8: the late dates of a not-started activity placed by its Expected Finish whose only constraint is a Mandatory Start
/// (`passes::backward_one`): each driving assignment with remaining units ends at its OWN crew's last finish at or before
/// `finish_cap` (the date plus the early span, or the project's must-finish-by when that is earlier) and works its early length
/// back; the activity spans them, starting each lagged assignment's lag before it on its resource calendar. Its late dates are
/// those assignments' span, not the Mandatory Start's own placement. The 25.12 release a reference case a reference case (Mandatory Start Fri 30 Oct
/// 08:00, early span 56 h to Fri): R5 (Monday-Thursday 07:00-17:30 crew) late Thu 29 Oct 08:30 to Thu,
/// R6 (4 h lag) 12:00 to 16:00, the activity late 29 Oct 08:, float -24, where SAM wrote the Mandatory
/// Start's 30 Oct 08: (-16) and ended R5 at the common time 16:00; a reference case (placement past the
/// such activity): the crew's last finish 51 of 57, the 6 others end at the must-finish-by; the common time 43.
pub(super) fn expected_mandatory_late(m: &Model<'_>, a: &Act<'_>, rows: &[(usize, i64, i64, usize)], finish_cap: Dt) -> Result<(Vec<Option<Window>>, Option<Window>)> {
    let mut windows = vec![None; a.rd.len()];
    let mut span: Option<Window> = None;
    for &(rc_index, length, lag, j) in rows {
        let rc = &m.cals[rc_index];
        let f = rc.prev_finish(finish_cap)?;
        let s = rc.start(rc.pos(f)? - length)?;
        if !sam_domain::assignments::zero_hours(&a.rd[j].assignment.remaining_units_hours) {
            windows[j] = Some((s, f));
        }
        let activity_start = if lag > 0 { rc.start(rc.pos(s)? - lag)? } else { s };
        span = Some(span.map_or((activity_start, f), |(a0, b0)| (a0.min(activity_start), b0.max(f))));
    }
    Ok((windows, span))
}

/// Whether the calendar has working time on `t`'s day.
fn works_on_day(cal: &CompatCalendar, t: Dt) -> Result<bool> {
    let day = t.date().and_hms_opt(0, 0, 0).ok_or("Invalid date")?;
    Ok(cal.pos(day + chrono::Duration::days(1))? > cal.pos(day)?)
}

/// Fixed Units assignments placed from the data date (each from the first common working time, its length on its
/// resource calendar). The standard behaviour wrote it as the activity's remaining duration and placed a Mandatory Finish by it: A1090 in
/// -04, 38 crew hours from Mon 29 Mar 08:00 end Thu 1 Apr 17:00, 32 activity hours; A1100 in -02, 18 crew hours from
/// Wed 20 Jan 08:00 end Thu 21 Jan 17:00, 16 activity hours.
///
/// file gives none, as in the E5 receipts above), and the duration is the activity-calendar working time from the earliest
/// assignment start there (the first common working time) to the latest end, the assignment lag counted from that start.
/// Only assignments with remaining units count. a reference case a reference case: Mandatory Finish Sat 6 Jun 16:00, planned start Tue 2
/// Jun 08:00, the Monday-Friday crew's 15 h end Wed 3 Jun 17:00 (16 activity hours, where the data-date anchor Fri 29 May
/// 17:00 gave 24): starts both crews Fri 5 Jun 08:00. a reference case a reference case: a crew holiday on the planned start Mon 13 Jul
/// leaves 2 crew hours on Tue 14 Jul 07:00-09:00, so 2 activity hours, not the 12 counted from the planned start: The standard behaviour places
/// activities with a single Mandatory Finish and no Expected Finish): 42 of 42 activities' assignment dates, where the
/// data-date anchor gives 26 (8 of 8 roots against 1; none of the 14 activities SAM already matched is lost).
fn data_date_duration(m: &Model<'_>, a: &Act<'_>) -> Result<i64> {
    let ac = &m.cals[a.cal];
    let dd = m.windows[a.project].data_date;
    let mut span: Option<Window> = None;
    for row in a.rd.iter().filter(|row| row.data_date_length) {
        let Some(work) = row.work else { continue };
        if sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours) {
            continue;
        }
        let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        let from = row.assignment.planned_start.as_deref()
.and_then(|text| Dt::parse_from_str(text, "%Y-%m-%d %H:%M").ok())
.unwrap_or(dd);
        let s = both_start(rc, ac, from)?;
        let lagged = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s)? + row.lag)?)? } else { s };
        let f = if work == 0 { lagged } else { rc.finish(rc.pos(lagged)? + work)? };
        span = Some(span.map_or((s, f), |(a0, b0)| (a0.min(s), b0.max(f))));
    }
    Ok(match span {
        Some((start, end)) => (ac.pos(end)? - ac.pos(start)?).max(0),
        None => 0,
    })
}

/// Forward placement of a Fixed Units/Time activity's driving assignments (RD-1): each starts at its resource
/// calendar's next working time after `early_start` and works its remaining minutes; a finish bound holds its finish.
/// Mandatory Finish finishes each at the date, regardless of the logic (a Mandatory Start wins the early dates when both
/// are set, rdalap2); the flag says whether the mandatory date moved the dates the logic gave. Unverified for Fixed Units/Time
/// (no receipt); a Fixed Units activity's Mandatory Finish goes by its data-date duration.
pub(super) fn forward_windows(
    m: &Model<'_>,
    a: &Act<'_>,
    early_start: Dt,
    finish_bound: Option<Dt>,
    s0: Dt,
) -> Result<(Vec<Option<Window>>, Option<Window>, bool)> {
    let ac = &m.cals[a.cal];
    let place = |start: Dt, bound: Option<Dt>, finish_at: Option<Dt>| -> Result<(Vec<Option<Window>>, Option<Window>)> {
        // its data-date duration on the activity calendar (the data date at the earliest); its assignments then start
        // at the first common working time and work their lengths forward, finishing past the date when the crew
        // calendar has fewer hours there (A1090 in -04: Wed 31 Mar 08:00 to Tue 6 Apr 17:00 against Mon 5 Apr 17:00;
        // A1100 in -02: Mon 1 Feb 08:00 to Tue 2 Feb 17:00 against Mon 1 Feb 17:00).
        let by_length_start = match finish_at {
            Some(at) if a.rd.iter().any(|row| row.data_date_length) => {
                let f = ac.prev_finish(at)?;
                let t = ac.start(ac.pos(f)? - data_date_duration(m, a)?)?;
                Some(if ac.pos(t)? < ac.pos(s0)? { ac.next_start(s0)? } else { t })
            }
            _ => None,
        };
        let mut span: Option<Window> = None;
        let mut assignments = vec![None; a.rd.len()];
        // Each assignment's part of the activity's span, and the unworked assignments a finish-side link holds (calc r8).
        let mut contrib: Vec<Option<Window>> = vec![None; a.rd.len()];
        let mut zero_held: Vec<usize> = Vec::new();
        // The not-started unlagged import-window rows a finish-side bound held back (the R23 placement below).
        let mut held_rows: Vec<usize> = Vec::new();
        // The activity's start an unworked lagged assignment held by a finish-side link gives (its point less its lag; calc r8).
        let mut lag_held_from: Option<Dt> = None;
        // An In Progress activity starts at the earliest first common working time of its driving assignments, and every
        // assignment then starts at its own resource calendar's next working time from there: a crew the activity calendar
        // crew's Mon 08:00; a reference case, a reference case; 324 of 673 started assignments agree, 322 before, none worse).
        let mut in_progress_start: Option<Dt> = None;
        if a.status == Status::InProgress {
            for row in a.rd.iter().filter(|row| row.work.is_some() && !row.data_date_length && !row.common) {
                let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let t = both_start(rc, ac, start)?;
                in_progress_start = Some(in_progress_start.map_or(t, |u| u.min(t)));
            }
        }
        // The logic start of an assignment placed from `start` (before its lag), as placed alone.
        let own_start = |row: &RdRow, rc: &CompatCalendar| -> Result<Dt> {
            if row.data_date_length || row.common { both_start(rc, ac, start) }
            else if let (Status::InProgress, Some(t)) = (a.status, in_progress_start) { rc.next_start(t) }
            else if a.status == Status::InProgress { both_start(rc, ac, start) } else { rc.next_start(start) }
        };
        // Nightcalc R21: the earliest of those starts over the activity's assignments (a crew sharing no working time with the
        // activity calendar gives none, as before).
        let first_start = if a.status == Status::NotStarted {
            a.rd.iter().filter(|row| row.work.is_some())
.filter_map(|row| row.cal.and_then(|c| own_start(row, &m.cals[c]).ok()))
.min()
        } else { None };
        let logic_start = |row: &RdRow, rc: &CompatCalendar| -> Result<Dt> {
            // Nightcalc R21: a not-started import-window assignment whose crew does not work on the activity's start day (the
            // activity calendar's) starts at its crew's next working time from the earliest assignment start, not at the
            // day than their activity): crew off on the start day, crew's first time 26 of 27; crew working that day, the
            // common time 4 of 4. a reference case a reference case R2 (Monday-Thursday 07:00 crew on holiday Mon 25 Jan, activity from Sat
            // 23 Jan 08:00): Tue 26 Jan 07:00, SAM 08:00; a reference case a reference case R1 (every-day 06:00 crew on holiday Mon 11 Jan,
            // R3 from 11 Jan 08:00): Tue 12 Jan 06:00. An activity whose only assignment it is, or whose assignments all start
            // later, keeps the common time.
            if row.data_date_length && a.status == Status::NotStarted && !works_on_day(rc, ac.next_start(start)?)? {
                let common = both_start(rc, ac, start)?;
                return Ok(match first_start { Some(t) => rc.next_start(t)?.min(common), None => common });
            }
            own_start(row, rc)
        };
        // Fprdfinal (final fix pass): the activity's start under a finish-side hold is the earliest first common working time
        // of the assignments the bound holds back (their held starts); an assignment held to a start the activity calendar
        // does not work starts at its crew's next working time from there (below).
        // Calc2 r8: an In Progress activity is held by a finish-side bound (FF, SF predecessor) as a whole: when one of its
        // assignments already reaches the bound's working position on its crew calendar, none moves; a held assignment
        //: a reference case a reference case (FF bound Wed 6 May
        // 17:00; R2's crew to 16:00 ends there): R1 keeps Tue 5 May 15:00 to Wed 14:00 and the activity's early finish 16:00,
        // where SAM moved R1 to Wed 08:00-17:00 and ended R2 Thu 08:00; a reference case a reference case R2 Tue 30 Jun 09:00 beside R1 at
        // the bound Wed 1 Jul 11:00; a reference case a reference case (bound Sat 8 Aug 00:00, R2's crew to Fri 11:00); a reference case ZZ-CPP-RDXP X8
        // and X12; a reference case a reference case; a reference case a reference case: 6 of 6 activities with a row at the bound and a shorter one
        // keep the shorter one free, and 9 of 10 held rows at a bound the crew does not work end at its previous finish (the
        // other, fz-s2169792 X 61, at a bound where its crew starts: the bound itself).
        // Calc2 r8: a not-started activity's assignment that is not placed by its data-date length (a Fixed Duration one's
        // common placement; R23 below forms the others) ends at its crew's previous finish too when the activity calendar works
        // at the bound: The 25.12 release fuzz: fz-s5821946 A2290 RES3 (bound Tue): Tue
        // 17:00, where SAM wrote Wed 07:00; A1590, A2590; fz-s3625452 A1840, A2130, A2620; fz-s8666387 A1100: 13 of 13 such
        // Fixed Duration and Units rows; the activity calendar off at the bound keeps the next start (fz-s7720473 A2080,
        // fz-s4440901 A2500).
        let ip_held_form = |rc: &CompatCalendar, bound: Dt, row: &RdRow| -> Result<Dt> {
            let t = rc.finish_after(bound)?;
            if t != bound && (a.status == Status::InProgress
                // Only a common-placed (Fixed Duration) row: a Fixed Units/Time row keeps the next start (a reference case a reference case R9,
                // local measure d4: Mon 1 Feb 09:00 to 14:30 as before).
                || (a.status == Status::NotStarted && row.common && !row.data_date_length && ac.next_start(bound)? == bound))
            {
                rc.prev_finish(bound)
            } else { Ok(t) }
        };
        let mut ip_reached = false;
        if let (Some(bound), None, Status::InProgress) = (bound, finish_at, a.status) {
            for row in &a.rd {
                let Some(work) = row.work.filter(|work| *work > 0) else { continue };
                let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let s = logic_start(row, rc)?;
                let s = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s)? + row.lag)?)? } else { s };
                if rc.pos(s)? + work >= rc.pos(bound)? {
                    ip_reached = true;
                }
            }
        }
        let bound_input = bound;
        // Trace6: a finish-side bound
        // (FF / SF) on a day the activity calendar does not work at all is moved to the activity calendar's next working start before
        // the assignments are held to it: a reference case (SF 0, bound Fri 11 Sep 07:00, a Monday-Thursday activity, Monday-Friday
        // 08:00-17:00 crew, 19 h): The standard behaviour holds the row to the bound's form Mon 14 Sep 07:00 = the crew's Fri 17:00, Wed 14:00 to Fri 17:00 (13.5 h
        // of activity time), SAM held it to the crew's Fri 08:00 form, Tue 14:00 to Thu 17:00 (23 h); a reference case (In Progress, FF 0,
        // bound Fri 12 Mar 10:00, crew Monday-Saturday 08:00-16:00, 26 h): Wed 10 Mar 14:00 to Mon 15 Mar 07:00. Corpus (evidence run10-trace6
        // t6scan3.py: not-started and started Fixed Units/Time rows with one FF / SF predecessor at lag 0 whose bound the activity calendar
        // does not work at, the standard predecessor dates and row lengths): the moved bound gives the standard row start in 5 of 5 where the
        // activity calendar has no work on the bound's day, the old form in
        // none; on a day it works (a bound after the day's work or before its start) 1 fits it and 4 break (a reference case a reference case, a reference case
        // A1340, a reference case, fz-s9040106), so only the whole-day gap moves.
        let bound = match bound {
            Some(b) if finish_at.is_none() && !works_on_day(ac, b)? => Some(ac.finish_after(b)?),
            other => other,
        };
        let bound = bound.filter(|_| !ip_reached);
        // Rdfwd9 (r12): a not-started activity whose lagged unworked assignment already ends past a finish-side bound by the
        // activity's own logic start is not held at all: the point (its start plus the lag on its crew calendar) is the activity's
        // finish, beyond the bound, and the rows with units keep their logic placement. The 25.12 release a reference case a reference case (SF 8 from A1620,
        // bound Sun; R19 an unworked 24 h lag on a Monday-Friday crew: point Tue from the data date Thu 29 Oct
        // 17:00) and a reference case a reference case (SF 0, bound Sat 10 Oct 06:00, point Mon 12 Oct 11:00): the activity starts at the data date and
        // R15 / R18 (16 h) run from it to Fri 09:00, where SAM held them to the bound (starting Sat / Sun, 2 h short). The held cases
        // (a reference case, a reference case, a reference case, a reference case, a reference case, a reference case, a reference case, a reference case: the point
        // from the logic start is before the bound, the standard start later than the data date) are untouched. Corpus (evidence run12-rdfwd9
        // t/scan6.py, 66 not-started RD rows with a lagged unworked row and an FF / SF predecessor): the rule fires on 2, both
        // SAM's differences.
        let bound = match bound {
            Some(b) if a.status == Status::NotStarted && finish_at.is_none() => {
                let mut past = false;
                for row in a.rd.iter().filter(|row| row.work == Some(0) && row.lag > 0 && row.data_date_length) {
                    let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                    let s = logic_start(row, rc)?;
                    let point = rc.next_start(rc.finish(rc.pos(s)? + row.lag)?)?;
                    if rc.pos(point)? > rc.pos(b)? {
                        past = true;
                    }
                }
                if past { None } else { Some(b) }
            }
            other => other,
        };
        // Run9 (fix9, checklist r8 calc3 open item): a not-started Fixed Duration and Units activity (its rows placed by the common
        // calendar placement) whose rows do not all reach a finish-side bound holds only the rows that stay short of it back when none
        // reaches it, as the In Progress rule above: where one row already ends at or past the bound's position on its own crew
        // calendar, a row whose natural finish is short of it keeps its own placement (the 25.12 release fz-s2555262 A3140, Fixed Duration and
        // Units, FF 4.5 bound Tue 4 Jan 2028 15:15: RES1's 40 h from 07:00 end Wed 5 Jan 11:00, past the bound, and RES2's 40 h stay
        // Fri 31 Dec 06:00 to Tue 4 Jan 14:00, where SAM held RES2 to the bound, 06:45 to 15:15, and the activity's 53 h became 52.25).
        let ns_row_reaches = |row: &RdRow| -> Result<bool> {
            let Some(work) = row.work.filter(|work| *work > 0) else { return Ok(false) };
            let (Some(bound), Some(cal)) = (bound, row.cal) else { return Ok(false) };
            let rc = &m.cals[cal];
            let s = logic_start(row, rc)?;
            let s = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s)? + row.lag)?)? } else { s };
            Ok(rc.pos(s)? + work >= rc.pos(bound)?)
        };
        let mut ns_free: Vec<bool> = vec![false; a.rd.len()];
        if a.status == Status::NotStarted && finish_at.is_none() && bound.is_some() {
            let mut reached = Vec::with_capacity(a.rd.len());
            for row in &a.rd {
                reached.push(ns_row_reaches(row)?);
            }
            if reached.iter().any(|r| *r) {
                for (j, row) in a.rd.iter().enumerate() {
                    ns_free[j] = !reached[j] && row.common && !row.data_date_length && !row.window && row.lag == 0
                        && row.work.is_some_and(|work| work > 0);
                }
            }
        }
        let mut held_from: Option<Dt> = None;
        if let (Some(bound), None) = (bound, finish_at) {
            for (j, row) in a.rd.iter().enumerate() {
                let Some(work) = row.work.filter(|work| *work > 0) else { continue };
                if ns_free[j] || (by_length_start.is_some() && row.data_date_length) {
                    continue;
                }
                let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let s = logic_start(row, rc)?;
                let s = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s)? + row.lag)?)? } else { s };
                let held = ip_held_form(rc, bound, row)?;
                // A crew that shares no working time with the activity calendar gives no candidate (no new refusal here).
                if held > rc.finish(rc.pos(s)? + work)?
                    && let Ok(t) = both_start(rc, ac, rc.start(rc.pos(held)? - work)?)
                {
                    held_from = Some(held_from.map_or(t, |u| u.min(t)));
                }
            }
        }
        for (j, row) in a.rd.iter().enumerate() {
            let Some(work) = row.work else { continue };
            let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            let mut s;
            let mut f;
            // The assignment's lag: it starts that long after the activity's (the activity spans from its start).
            let lagged = |s: Dt| -> Result<Dt> { if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s)? + row.lag)?) } else { Ok(s) } };
            let mut activity_start = None;
            let mut crew_span: Option<(Dt, Dt)> = None;
            if let (Some(t), true) = (by_length_start, row.data_date_length) {
                s = both_start(rc, ac, t)?;
                // Rdfwd6: a not-started row whose crew does not
                // work on the activity's start day starts at its crew's next working time from the earliest first common time of the
                // activity's rows, not at the first time both calendars work: The 25.12 release a reference case / a reference case a reference case (Mandatory Finish Mon 25
                // Jan 16:00, R2's crew on holiday that Monday, 07:00 crew on a 08:00 activity calendar): Tue 26 Jan 07:00 to 15:00, SAM 08:00
                // to 16:00. Corpus (evidence run10-rdfwd6 mf1.py, Mandatory Finish not-started RD rows with units and no lag, crew off on
                // The standard start day): 3 of 3 at the crew's next start.
                if a.status == Status::NotStarted && row.lag == 0 && !works_on_day(rc, ac.next_start(t)?)? {
                    let mut first_t: Option<Dt> = None;
                    for other in a.rd.iter().filter(|o| o.work.is_some() && o.data_date_length) {
                        if let Some(oc) = other.cal && let Ok(x) = both_start(&m.cals[oc], ac, t) {
                            first_t = Some(first_t.map_or(x, |u| u.min(x)));
                        }
                    }
                    if let Some(x) = first_t {
                        s = rc.next_start(x)?.min(s);
                    }
                }
                // 08:00): an assignment with a lag starts the lag after the activity's placed start, counted on its resource
                // calendar from there (R1, a Monday-Friday 07:00 crew with 16 h of lag: Tue 28 Jul 13:00 to Thu 30 Jul 16:00;
                // from the first common working time, Mon 27 Jul 08:00, it would start 14:00 and end past the date).
                if row.lag > 0 {
                    activity_start = Some(t);
                    s = rc.next_start(rc.finish(rc.pos(t)? + row.lag)?)?;
                    // with 240 min lag; rows R1 Mon 20 Jul 07:00 and R2 13:00 as expected, the activity's span began at the placed start
                    // Sun 19 Jul 11:00, Mon 20 Jul 07:00): beside an unlagged row with work the activity starts at the earliest of the
                    // unlagged rows' starts and the lagged row's start less its lag on its calendar, not at the placed start before the
                    // lagged and an unlagged row): early start = the earliest unlagged row's start in 17 of 19; the other 2 (a reference case /
                    // a reference case a reference case, unlagged row Tue 26 Jan 07:00, lagged row Mon 12:00, 4 h) start at the lagged row less its lag,
                    // Mon 25 Jan 08:00.
                    // Trace9 (r12, the 25.12 release a reference case a reference case, Mandatory Finish Thu 27 Aug 17:30, activity calendar from 07:00, crews from 08:00:
                    // R1 4 units at 1.6 an hour with 4 h of lag from 13:00, R2 unlagged with 0 units at 08:00): early start Thu 08:00, the lagged
                    // row's start less its lag, SAM 07:00 (the placed start). An unlagged row without units counts as the unlagged row.
                    if a.rd.iter().any(|other| other.lag == 0 && other.work.is_some()) {
                        activity_start = Some(rc.start(rc.pos(s)? - row.lag)?.max(t));
                    }
                }
                f = if work == 0 { s } else { rc.finish(rc.pos(s)? + work)? };
                // The activity's own early dates start at the crew's next working time after the activity-calendar placement,
                if !row.window && row.lag == 0 {
                    let crew_start = rc.next_start(ac.next_start(t)?)?;
                    if crew_start < s {
                        crew_span = Some((crew_start, rc.finish(rc.pos(crew_start)? + work)?));
                    }
                }
            } else if let Some(at) = finish_at {
                f = rc.prev_finish(at)?;
                s = rc.start(rc.pos(f)? - work)?;
                // Not before the data date, as a task's Mandatory Finish.
                if rc.pos(s)? < rc.pos(s0)? {
                    s = rc.next_start(s0)?;
                    f = rc.finish(rc.pos(s)? + work)?;
                }
            } else {
                s = logic_start(row, rc)?;
                // The activity's own early dates (the ones its successors follow) start at the resource calendar's next working time
                // The 25.12 release: a four-day crew, 06:00 to 17:00, after a predecessor ending Thu 25 Mar 17:00: A1060 early Mon 29 Mar 06:00 to
                // Wed 31 Mar 15:00, the finish milestone 15:00; the assignment itself works from 08:00, the first time both calendars work).
                // An In Progress assignment is the same (hds2-shift-cal-not-leveled A1020, the 25.12 release: early start Mon 06:00, the
                // assignment's own restart Mon 08:00).
                // Calc r8: so does a crew sharing no working time with the activity calendar (`both_start_met`): the activity
                // starts one alternation on, its assignment two (fz-s3625452 A1310 early Fri to Tue 7 Dec 17:00,
                // its Fixed Duration and Units row Sat to Wed 8 Dec 17:00).
                let apart = row.common && !row.window && !both_start_met(rc, ac, start)?.1;
                if ((row.data_date_length || a.status == Status::InProgress) && !row.window) || apart {
                    let crew_start = rc.next_start(ac.next_start(start)?)?;
                    if crew_start < s {
                        crew_span = Some((crew_start, rc.finish(rc.pos(crew_start)? + work)?));
                    }
                }
                if row.lag > 0 {
                    activity_start = Some(s);
                    s = lagged(s)?;
                }
                f = if work == 0 { s } else { rc.finish(rc.pos(s)? + work)? };
                if let Some(bound) = bound.filter(|_| !ns_free[j]) {
                    let held = ip_held_form(rc, bound, row)?;
                    if held > f && work == 0 && row.data_date_length && row.lag == 0 {
                        // with no working time in its import window, held by a finish-side link, sits at the first time both
                        // calendars work after the bound: FF from A1190 ending Wed, crew 09:00-17:00, activity
                        // calendar 08:00-16:00: Thu (SAM held it at 16:00).
                        // Calc r8: only when it is the activity's only placed assignment; beside other assignments it sits at
                        // its crew's next working time from the activity's start (below, `zero_held`).
                        s = both_start(rc, ac, bound)?;
                        f = s;
                        zero_held.push(j);
                    } else if held > f {
                        f = held;
                        s = rc.start(rc.pos(f)? - work)?;
                        // Calc6 r9: an unworked lagged assignment held by a finish-side link sits at the first time both calendars
                        // work from the held point when the activity calendar does not work at it, not at the crew's own start
                        // (the 25.12 release a reference case a reference case SF 0 from A1500, bound Wed, crew from 07:00, activity from 08:00:
                        // R15 Wed, SAM 07:00, and the units row's start an hour later with it; a reference case; a reference case a reference case
                        // A1620 Wed 24 Jun 08:00; a reference case a reference case; evidence run9-calc6 lagpoint.py: both_start 8 of 9 held lagged
                        // unworked rows under lag-0 FF / SF links alone, the crew's start 6 of 9).
                        if work == 0 && row.lag > 0 && row.data_date_length && a.status == Status::NotStarted
                            && ac.next_start(held)? != held
                            // Final pass:
                            // only a point in a gap before the next working period moves.
                            && ac.prev_finish(held)? != held
                            && let Ok(t) = both_start(rc, ac, held)
                        {
                            s = t;
                            f = t;
                        }
                        // Calc r8 (C22): a crew start taken from the activity's logic start because the crew shares no working
                        // time with the activity calendar (`apart`, C11) does not survive a hold: the held row places the activity
                        // (fz-s3625452 A1760, FF -16 / SF -2.5 bounds only: c4 started the activity at the data date, Thu 7 Oct
                        // 2027, Fri 4 Feb 2028 18:00).
                        if apart && !row.data_date_length && a.status != Status::InProgress {
                            crew_span = None;
                        }
                        // predecessor) whose start is not a time both calendars work starts at the first such time and works
                        // forward, as the As Late As Possible placement does (`alap_replace_forward`): The 25.12 release a reference case a reference case
                        // A1150, FF 8 from A1090 (bound Wed 2 Sep 11:00), Mon-Sat crew on a Mon-Fri activity: the 21 h held
                        // back start Sat 29 Aug 14:00, Mon 31 Aug 08:00 to Wed 2 Sep 13:00 (SAM 29 Aug 14:00 to 2 Sep
                        // 11:00). Corpus model: of the 58
                        // not-started Fixed Units / Units/Time activities where this moves an assignment, 40 match the expected result with
                        // it and none without; the 263 it does not move are unchanged.
                        // Fprdfinal: it starts at its crew's next working time
                        // from the activity's start (`held_from`: the earliest first common working time of the held
                        // assignments), not from its own held start: The 25.12 release a reference case a reference case, FF 4 bound Wed 14 Oct
                        // 13:30, R2 (Monday-Thursday crew) held Tue 6 Oct 13:30, R1 (24-hour crew, 179.5 h) held Wed 7 Oct
                        // 02:00: runs R1 Tue 6 Oct 13:30 to Wed 14 Oct 01:00 (from its own start, 7 Oct 07:00 to 14 Oct
                        // 18:30 put the activity's finish and the project's late dates 5 h late, 111 values); a reference case a reference case
                        // A1140 R3 (every-day crew off Fri 8 May): Sat 9 May 06:00, the crew's next start from R2's Fri 14:00.
                        // Corpus model: 5 more activities than 73986440's rule
                        //, none lost.
                        // Nightcalc R23: every held assignment starts there, not only one whose held start is not common working
                        // time, and works its length forward (the finish the previous finish at that position): The 25.12 release a reference case /
                        // a reference case a reference case (FF 40 bound Wed 8 Jul 14:00): R1 (every-day crew, 16 h) 7 Jul 10:00 to 8 Jul 14:00
                        // and R2 (Monday-Thursday crew, 9 h) from the same 7 Jul 10:00 to 8 Jul 09:00, the activity's early start
                        // 7 Jul 10:00 (SAM held R2 to 7 Jul 15:00 - 8 Jul 14:00 and kept the unheld crew start 8 Jun 07:00 as the
                        // activity's); a reference case a reference case (bound Mon 1 Feb 16:00, Tuesday-Saturday crew): Sat 30 Jan 12:00 to
                        // 16:00, not to Tue 2 Feb 08:00. Corpus model: 27
                        // activities gained (20 by the finish alone), 2 lost (a reference case / a reference case a reference case, a midnight bound
                        // where the standard behaviour kept the next start Thu 30 Apr 08:00 as the finish).
                        if row.data_date_length && row.lag == 0 && work > 0 && a.status == Status::NotStarted {
                            held_rows.push(j);
                            let held_finish = f;
                            let common = both_start(rc, ac, s)?;
                            s = rc.next_start(held_from.map_or(common, |t| t.min(common)))?;
                            f = rc.finish(rc.pos(s)? + work)?;
                            // R23b: an assignment that keeps its held start keeps the held finish's form (the crew's next start)
                            // when it works the activity calendar itself: The 25.12 release ZZ-CPP-RSRCN / -RSRCR C6-S (bound 13:00 after the
                            // lunch break, crew on the activity calendar): 13:00, C7-S the next morning 08:00. A crew calendar of its
                            // own takes the previous finish (a reference case a reference case, bound Tue: Sat; a reference case
                            // A1320; a reference case; a reference case a reference case, bound 19:00 after the day's work: 16:00). A bound inside the
                            // activity calendar's non-working time kept the next start in h10f's 7ed9ac22 for a reference case / a reference case a reference case
                            // A1360 (Thu 30 Apr 00:00: Thu 08:00) but not for a reference case, a reference case, a reference case (48 values).
                            if rc.pos(f)? == rc.pos(held_finish)? && row.cal == Some(a.cal) {
                                f = held_finish;
                            }
                            crew_span = None;
                            // holiday that Monday, crew from 07:00 on a 08:00 activity calendar): the row sits Tue 9 Mar 08:00 to 12:00
                            // (held, first common time) and the activity's own early dates are the crew's next start after the bound,
                            // 07:00 to 11:00, as the logic placement's crew span. Corpus (evidence run10-rdfwd7 t/scanD.py, not-started
                            // unlagged rows with units under an FF / SF / Mandatory Finish bound on a day the crew is off): the crew's next
                            // start 5 of 5 where it differs from the row's start, none the other form.
                            if !works_on_day(rc, bound)? {
                                let cn = rc.next_start(bound)?;
                                if cn < s && cn.date() == s.date() {
                                    crew_span = Some((cn, rc.finish(rc.pos(cn)? + work)?));
                                }
                            }
                        }
                        // Nightcalc R25: an In Progress activity's held assignment whose held start the activity calendar does not
                        // work starts the same way and works forward: The 25.12 release a reference case / a reference case a reference case (FF 0 from A1190,
                        // every-day crew, 67 h left, Monday-Saturday 08:00-16:00 activity): Sat 5 Dec 08:00 to Tue 8 Dec 03:00,
                        // SAM Fri 4 Dec 18:00 to Mon 7 Dec 13:00. Corpus: 172 of 178 started
                        // assignments under a finish-side predecessor start at a time the activity calendar works.
                        // Calc2 r8: so does a not-started Fixed Duration activity's common-placed assignment (no data-date
                        // length): its held start moves to the first time both calendars work and it works forward. The 25.12 release
                        // fuzz fz-s1433653 A1280 (two-hour-day activity calendar, crew 08:00-17:00, FF 40 bound Wed):
                        // Wed 09:00 to Thu, where SAM held the row to Tue-17:00 (and its 305 follower values
                        // moved with it). Corpus and fuzz: 307 of 309 not-started Fixed Duration
                        // rows start at a time the activity calendar works (the 2 others share no working time with it, C11).
                        if row.common && !row.data_date_length && !row.window && row.lag == 0 && work > 0 && a.status == Status::NotStarted
                            && let Ok(common) = both_start(rc, ac, s)
                            && common != s
                        {
                            s = rc.next_start(held_from.map_or(common, |t| t.min(common)))?;
                            f = rc.finish(rc.pos(s)? + work)?;
                            crew_span = None;
                        }
                        if !row.window && row.lag == 0 && work > 0 && a.status == Status::InProgress {
                            let common = both_start(rc, ac, s)?;
                            // Rdip: every held row of an In Progress activity starts from the activity's start (`held_from`), as the
                            // not-started rule R23 does, not only one whose held start the activity calendar does not work: The 25.12 release a reference case
                            // a reference case (24-hour activity calendar, bound Sat 8 Aug 00:00; R2 to Fri 11:00 held 08:00-11:00, R1 to
                            // Fri 16:00 held 13:00-16:00): both 08:00-11:00, where SAM left R1 13:00-16:00. One file; uncertain (unbuilt).
                            if common != s || held_from.is_some_and(|t| rc.next_start(t.min(common)).is_ok_and(|n| n < s)) {
                                s = rc.next_start(held_from.map_or(common, |t| t.min(common)))?;
                                f = rc.finish(rc.pos(s)? + work)?;
                            }
                            // held 09:00-10:00): a held row's crew span (its start before the hold) no longer describes it; the activity
                            // starts where the held rows do (early start 12 Jan 09:00, SAM kept 11 Jan 07:00).
                            crew_span = None;
                        }
                        // finish bound moved the assignment; the 25.12 release started the activity 16 h earlier, 20 Apr, not at the early start).
                        if row.lag > 0 {
                            let mut st = rc.start(rc.pos(s)? - row.lag)?;
                            // Rdfwd9 (r12): an unworked lagged row's activity start that falls where the activity calendar is not
                            // working (a day off, the gap between two periods, after the day's last period) moves to the activity
                            // calendar's next working time, and the row's point is counted from there: The 25.12 release a reference case a reference case
                            // (SF 8, bound Mon 21 Dec 16:00, a Monday-Friday 07:00 crew with 24 h of lag on a 07:00-12:00 / 12:30-17:30
                            // activity calendar): start Thu 17 Dec 12:30, point Mon 21 Dec 16:30, SAM 12:00 and 16:00; a reference case a reference case
                            // (activity calendar off Tue 7 Apr, the crew's start less its lag Tue 7 Apr 13:00): Wed 8 Apr 06:00 and the point
                            // Mon 13 Apr 11:00, SAM Tue 7 Apr 13:00 and 07:00. A start before the day's first period keeps. The standard
                            // early start is inside a gap in 0 of 2,500 not-started Fixed Units/Time rows (evidence run12-rdfwd9 t/scan2.py)
                            // and none of the 42 held zero-lag rows of the corpus has an early start off the activity calendar's periods.
                            if work == 0 && row.data_date_length && a.status == Status::NotStarted
                                && ac.next_start(st)? != st
                                && !(works_on_day(ac, st)? && ac.next_start(st)?.date() == st.date() && ac.prev_finish(st)?.date() != st.date())
                            {
                                st = ac.next_start(st)?;
                            }
                            activity_start = Some(st);
                            // Calc2 r8: the latest such start of several held lagged rows (each row then reaches the bound; below).
                            if work == 0 && row.data_date_length && a.status == Status::NotStarted {
                                lag_held_from = Some(lag_held_from.map_or(activity_start.unwrap_or(s), |t: Dt| t.max(activity_start.unwrap_or(s))));
                            }
                        }
                    }
                }
            }
            assignments[j] = Some((s, f));
            let (s, f) = crew_span.unwrap_or((activity_start.unwrap_or(s), f));
            contrib[j] = Some((s, f));
        }
        // Calc r8: an assignment with no working time in its import window (no lag) that a finish-side link holds, beside
        // assignments that are placed, sits at its crew's next working time from the activity's start (the others' earliest
        // start), not after the bound: The 25.12 release a reference case / a reference case a reference case (FF 16 from A1160, bound Wed 29 Jul 16:00; R1, an
        // every-day crew, 8 h from 08:00): R2 (Monday-Saturday 08:00-16:00 crew, no hours in its Sunday window) a point at Wed
        // 29 Jul 08:00 and the activity's early finish 16:00, where SAM put R2 at Thu 30 Jul 08:00 and ended the activity
        // activity early start): every one of the 80 not-started such rows beside rows with units sits at its crew's next
        // start from the activity's early start (13 under a finish-side link, 12 of them SAM's differences). The activity's start
        // counts the held point itself where that is earlier (a reference case a reference case R3: Mon 11 Jan 08:00 before the crews' Tue 12 Jan,
        // the activity's early start there; c1 moved it to its crew's Thu 14 Jan 07:00).
        if a.status == Status::NotStarted && !zero_held.is_empty() {
            let others = contrib.iter().enumerate().filter(|(j, _)| !zero_held.contains(j))
.filter_map(|(_, w)| w.map(|(s, _)| s)).min();
            let held_points = zero_held.iter().filter_map(|&j| contrib[j].map(|(s, _)| s)).min();
            if let Some(from) = others.map(|t| held_points.map_or(t, |h| t.min(h))) {
                for &j in &zero_held {
                    let rc = &m.cals[a.rd[j].cal.ok_or("Missing driving resource calendar")?];
                    let s = rc.next_start(from)?;
                    assignments[j] = Some((s, s));
                    contrib[j] = Some((s, s));
                }
            }
        }
        // Calc r8: an unworked assignment with a lag that a finish-side link holds starts the activity its lag before its point,
        // and the assignments with units start there too, at the first time both calendars work, and work forward (ending before
        // the bound), not held back from the bound: The 25.12 release a reference case a reference case (FF 8 from A1450, bound Mon 21 Sep 16:00; R16 no
        // units, 24 h lag, a point at the bound): early start Thu 17 Sep 12:00, R15 (every-day crew, 32 h) Thu 12:00 to Sun 20
        // activity early start): the rows with units at the first common time from it 40 of 40, the activity's start the lagged
        // row's point less its lag 35 of 40 (the other 5 the same position in the previous-finish form); SAM differed on 28 rows.
        // Calc2 r8: with several such rows the activity starts at the latest of their starts (each point less its lag), and every
        // lagged unworked row sits its lag after that start, so each reaches the bound: The 25.12 release fuzz fz-s7720473 A1500 (FF 16 from
        // A1440, bound Wed 9 Jun 00:00; RES5 16 h and RES4 24 h of lag on seven-day crews): early start Mon 7 Jun 08:00 from RES5's
        // Wed 08:00 point, RES4 Fri 11 Jun 08:00, where SAM started it Sat 5 Jun from RES4 and left RES5 at 9 Jun; fz-s1433653
        // link): 5 of 5 start at the latest.
        if let (Some(from), Status::NotStarted) = (lag_held_from, a.status) {
            for (j, row) in a.rd.iter().enumerate() {
                let (Some(0), Some((s, _)), true) = (row.work, assignments[j], row.lag > 0 && row.data_date_length) else { continue };
                let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let point = rc.next_start(rc.finish(rc.pos(from)? + row.lag)?)?;
                if point > s {
                    assignments[j] = Some((point, point));
                    contrib[j] = Some((from, point));
                }
            }
        }
        if let (Some(from), Status::NotStarted) = (lag_held_from, a.status) {
            for (j, row) in a.rd.iter().enumerate() {
                let (Some(work), Some((s, _))) = (row.work, assignments[j]) else { continue };
                if work <= 0 || row.lag != 0 || !row.data_date_length {
                    continue;
                }
                let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let Ok(t) = both_start(rc, ac, from) else { continue };
                if t < s {
                    let f = rc.finish(rc.pos(t)? + work)?;
                    assignments[j] = Some((t, f));
                    contrib[j] = Some((t, f));
                }
            }
        }
        // Rdfwd6: the floor below runs BEFORE the lagged rows with units are placed from the activity's start: The 25.12 release
        // a reference case a reference case R2 (16 h lag, the activity's start the unlagged row's Thu 15 Oct 08:00, floor Fri 16 Oct): Fri 16 Oct 12:00,
        // the lag after the activity's start, where SAM counted it from its own held start less the lag (Wed 14 Oct) and placed R2 a day
        // early. Corpus (evidence run10-rdfwd6 lag1.py, not-started RD activities with a lagged and an unlagged row): the lagged row
        // starts its lag after the standard early start in 245 of 258 cx25 rows (the others: other calendars, fuzz offsets).
        // Rdfwd4: a held
        // lagged row with work beside an unlagged row with work starts the activity no earlier than the activity's finish less its
        // remaining duration on the activity calendar, not at its own start less its lag. a reference case a reference case (FF bound Sat 17 Oct
        // 16:00, 32 h on the 08:00-16:00 calendar: Thu 15 Oct 08:00; the lagged row's start less its lag was Wed 14 Oct) and a reference case
        // a reference case (finish Mon 19 Oct 11:00, 40 h on the 06:00-18:00 calendar: Fri 16 Oct 07:00, an hour before the unlagged
        // 618 not-started RD activities with a lagged row, 185 of them with an unlagged row beside): early start = finish less remaining on the
        // activity calendar in 591 (early start = the lagged row's start less its lag where that differs from it: 0 of 185); only a lagged
        // row alone (no unlagged row) starts at its start less its lag (fz-s9748898 A1560, A1690; unchanged here).
        // Not under a start constraint (a reference case / a reference case a reference case, MANDSTART: The standard 07:00 is before the floor, rdfwd3's off-calendar
        // rule); a reference case a reference case (start Sat 10 Oct 06:00 before the floor Mon 12 Oct 07:00, no constraint) is the one unexplained
        // exception of 53 with the lagged start before the floor (50 start at the floor).
        if a.status == Status::NotStarted && bound.is_some() && finish_at.is_none() && lag_held_from.is_none()
            && a.constraints.is_empty()
            && a.rd.iter().any(|row| row.lag == 0 && row.work.is_some_and(|w| w > 0))
            && let Some(f_all) = contrib.iter().flatten().map(|&(_, f)| f).max()
            && let Ok(pf) = ac.prev_finish(f_all)
            && let Ok(pf_pos) = ac.pos(pf)
            && let Ok(floor) = ac.start(pf_pos - a.remaining)
        {
            for (j, row) in a.rd.iter().enumerate() {
                if row.lag > 0 && row.work.is_some_and(|w| w > 0)
                    && let Some((s, f)) = contrib[j]
                    && s < floor
                    && floor <= f
                {
                    contrib[j] = Some((floor, f));
                }
            }
            // Rdfwd6: the unlagged rows a finish-side bound held then start at their crew's next working time from the
            // activity's start (the earliest start after that floor), not from their own held start: The 25.12 release a reference case a reference case (FF 0
            // bound Mon 19 Oct 11:00; the lagged 24-hour row gives the activity Fri 16 Oct 07:00, R1's 08:00-16:00 crew held from
            // 09:00): R1 Fri 16 Oct 08:00 to Mon 19 Oct 10:00, SAM 09:00 to 11:00. Corpus (evidence run10-rdfwd6 ul1.py, not-started
            // Fixed Units/Time RD activities with a lagged and an unlagged row with units): the unlagged row starts at its crew's next
            // start from the standard early start in 207 of 213 cx25 rows (the 6 others a Mandatory Start or an early start before the rows).
            if a.rd.iter().any(|row| row.lag > 0 && row.work.is_some_and(|w| w > 0))
                && let Some(from) = contrib.iter().zip(&a.rd).filter(|(_, row)| row.work.is_some_and(|w| w > 0))
.filter_map(|(w, _)| w.map(|(s, _)| s)).min()
            {
                for &j in &held_rows {
                    let row = &a.rd[j];
                    let Some(work) = row.work.filter(|w| *w > 0) else { continue };
                    let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                    let t = rc.next_start(from)?;
                    if let Some((s, _)) = assignments[j]
                        && t < s
                    {
                        let f = rc.finish(rc.pos(t)? + work)?;
                        assignments[j] = Some((t, f));
                        contrib[j] = Some((t, f));
                    }
                }
            }
        }
        // Calc2 r8: under a finish-side link a lagged assignment with units starts its lag after the activity's early start (the
        // fuzz: 64 of 64 lagged rows
        // with units start their lag after the activity's early start; a reference case / a reference case a reference case (FF 0 bound Fri 24 Jul
        // 16:00, R1 reaching it from Wed 15 Jul 08:00): R2 (4 h lag) Wed 15 Jul 13:00 to Wed 22 Jul 16:00, where SAM held R2 to the
        // bound (Fri 17 Jul 08:00 to Mon 27 Jul 07:00) and ended the activity there; fz-s1491565 A1270 / A1310 / A1430 / A1460,
        // a reference case a reference case, fz-s9082828 ACT-0003: SAM differed on 8 such rows.
        if let (Some(_), None, Status::NotStarted) = (bound, finish_at, a.status)
            && a.rd.iter().any(|row| row.lag > 0 && row.work.is_some_and(|w| w > 0))
            && let Some(from) = a.rd.iter().zip(&contrib).filter(|(row, _)| row.work.is_some_and(|w| w > 0))
.filter_map(|(_, w)| w.map(|(s, _)| s)).min()
        {
            // Rdfwd6: only the assignment that ends the activity keeps the held finish's form; one that ends before another
            // writes its crew's own finish (the 25.12 release a reference case a reference case R2, bound Mon 21 Sep 18:00, R1 to Wed 23 Sep 09:00: R2 13:00 to
            // 17:00, SAM Tue 22 Sep 08:00). Corpus (evidence run10-rdfwd6 fm1.py, not-started rows with work and a lag): every row that ends
            // in the next-start form ends with its activity (fz-s9504019 A1190, fz-s7720473 A1120, A1500, A2620: 5 of 5), 108 of 119 cx25
            // rows that end at a period end write the crew's finish.
            let latest = assignments.iter().flatten().map(|&(_, f)| f).max();
            for (j, row) in a.rd.iter().enumerate() {
                let Some(work) = row.work.filter(|w| *w > 0 && row.lag > 0) else { continue };
                let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let s = rc.next_start(rc.finish(rc.pos(rc.next_start(from)?)? + row.lag)?)?;
                let mut f = rc.finish(rc.pos(s)? + work)?;
                // An assignment that still ends at its held finish keeps that finish's form (fz-s7720473 A1120, fz-s9504019 A1190:
                // the bound's next morning, Tue 20 Apr 08:00, not Monday 17:00; local measure d4).
                if let Some((_, f0)) = assignments[j]
                    && latest.is_some_and(|l| f0 >= l)
                    && rc.pos(f0)? == rc.pos(f)?
                {
                    f = f0;
                }
                if assignments[j] != Some((s, f)) {
                    assignments[j] = Some((s, f));
                    contrib[j] = Some((from, f));
                }
            }
        }
        // Final pass: calc3 R4 (an unworked lagged row of a Fixed Units/Time activity sits its lag after the rows with units' start) was
        // removed: measured, it moved 70 cells away from and 2 toward it,
        // and never reached a reference case.
        // R10 rdns: an assignment never finishes before it starts; a not-started zero-work row held by a finish-side link ends at its
        // point (the 25.12 release cx25 a reference case a reference case R6, 24 h lag: restart and reend Wed 5 Aug 07:00, SAM reend Tue 4 Aug 17:00, which
        // also ended the activity there: early finish, remaining 100 h against the standard 114 h; a reference case a reference case the same form).
        if a.status == Status::NotStarted {
            for w in assignments.iter_mut().chain(contrib.iter_mut()) {
                if let Some((s, f)) = *w
                    && f < s
                {
                    *w = Some((s, s));
                }
            }
        }
        for (s, f) in contrib.iter().flatten().copied() {
            span = Some(span.map_or((s, f), |(a0, b0)| (a0.min(s), b0.max(f))));
        }
        // R10 rdns: an early finish before the early start is never reported; a zero-work activity ends where it starts. The 25.12 release
        // cx25 a reference case a reference case (zero work after FS from a Thu finish, crew Monday-Thursday 07:00-17:30): early start and finish
        // Mon 18 Jan 07:00, SAM finished it Thu 14 Jan 17:30 (the crew's previous finish).
        if a.status == Status::NotStarted
            && let Some((s0, f0)) = span
            && f0 < s0
        {
            span = Some((s0, s0));
        }
        // Nightcalc R23c: a not-started activity held by a finish-side bound whose assignments end at the bound's position on
        // the activity calendar finishes at the bound's own form (the next morning): The 25.12 release a reference case / a reference case a reference case
        // (FF 0 from A1020 ending Fri 23 Oct 08:00): rows to Thu 22 Oct 16:00 and 17:00, the activity's early finish 23 Oct
        // 08:00. A bound past them leaves the rows' finish.
        // Tue 17:00 on its own calendar, so no row is held): ends the activity at the bound's own form on the activity calendar,
        // Wed 07:00, where SAM ended it at its rows' Tue 17:00. The same R23c form for an In Progress activity whose finish bound a
        // In Progress RD with an FF / SF predecessor): The standard behaviour writes the early finish at a day start of the activity calendar in 8 of 150 (a reference case
        // a reference case, a reference case, a reference case, a reference case / a reference case, a reference case, a reference case, fz-s2169792 X 61); only a reference case
        // A1190 is a measured difference, so the others are not touched by the unchanged conditions (unscored beyond that).
        let r23c_in_progress = a.status == Status::InProgress && ip_reached && finish_at.is_none()
            && bound_input.is_some_and(|b| ac.next_start(b).is_ok_and(|n| n != b));
        if let (Some(bound), None, Some((s0, f0))) = (if r23c_in_progress { bound_input } else { bound }, finish_at, span)
            && (a.status == Status::NotStarted || r23c_in_progress)
        {
            let at = ac.finish_after(bound)?;
            if at > f0 && ac.pos(at)? == ac.pos(f0)? && (r23c_in_progress || a.rd.iter().any(|row| row.data_date_length)) {
                span = Some((s0, at));
                // Calc6 r9: an activity with a single assignment ends that assignment with the activity: The 25.12 release cx25 (evidence
                // run9-calc6 gapef.py, 1,154 not-started RD activities with one assignment and units): the assignment's end is the
                // activity's early finish in all of them (1,081 equal, 70 later), never earlier; with two or more assignments the
                // gap stays in 3 of 790. a reference case a reference case
                // A1490 (FF bound Sun 31 May 12:00, Monday-Friday 08:00-17:00 activity, crew 09:00-17:00): R10 to Mon 1 Jun 08:00,
                // not Fri 29 May 17:00; a reference case Thu 10 Dec 07:00; a reference case Sat 18 Jul 08:00; a reference case Thu 30 Apr 08:00,
                // A1370 Tue 28 Apr 08:00.
                if a.rd.len() == 1
                    && let Some((rs, rf)) = assignments[0]
                    && rf == f0
                {
                    assignments[0] = Some((rs, at));
                }
                // 04:00): the row that ends the activity ends with it in the same form (R3 reend Wed 07:00, SAM Tue 17:00), a shorter row keeps its
                // own end (R2 16:00). Corpus (evidence run10-rdfwd7 t/scanE.py): the activity's early finish is its latest row end in all 20
                // In Progress rows beside an FF / SF bound at a non-working point, so the row that ends the activity ends where it does.
                if r23c_in_progress && a.rd.len() > 1 {
                    for w in assignments.iter_mut() {
                        if let Some((rs, rf)) = *w
                            && rf == f0
                        {
                            *w = Some((rs, at));
                        }
                    }
                }
            }
        }
        // Trace7:
        // ends the activity at the latest end of ALL its rows, the lagged zero-work row's point included, where SAM ended it at the
        // finish-side bound (a reference case a reference case: rows to Sat 1 Aug 11:00, R6 a point Wed 5 Aug 07:00 under the FF bound Tue 4 Aug
        // 17:00: reend Wed 5 Aug 07:00, remaining 114 h, SAM 17:00 and 100 h; a reference case / A1300, a reference case, fz-s1433653 A1700).
        // The standard end is the latest row end in 209 of 215 and SAM already matched 203; the 6 misses are these, and the 5 where the standard behaviour leaves
        // the later point out have 0 to 6 h of activity time between the two ends, the misses 9 to 92 h.
        if a.status == Status::NotStarted
            && let Some((s0, f0)) = span
        {
            let mut end = f0;
            for (j, row) in a.rd.iter().enumerate() {
                if row.work == Some(0) && row.lag > 0
                    && let Some((_, f)) = assignments[j]
                    && f > end
                    && ac.pos(f)? - ac.pos(f0)? > 480
                {
                    end = f;
                }
            }
            if end > f0 {
                span = Some((s0, end));
            }
        }
        Ok((assignments, span))
    };
    let (logic, logic_span) = place(early_start, finish_bound, None)?;
    if a.status != Status::NotStarted {
        return Ok((logic, logic_span, false));
    }
    // Run8-lev: an activity a finish-side link holds back to a start inside its calendar's non-working time (not the
    // previous-finish form: the held assignment's start, less its lag on its crew's calendar, on a day or hour the activity
    // calendar does not work) starts at the activity calendar's next working time, and its assignments then work forward from
    // there as from a logic start (still held where the bound is later), as a Finish On date's held start does (above):
    // The 25.12 release fz-s2169792 62 (Fixed Units, SF 0 from a.59-b starting Mon 2 Aug 08:00; RES1 every-day crew, 160 units at 1, 16 h
    // lag): held RES1 Tue 13 Jul 08:00, less the lag Sun 11 Jul 08:00; early start Mon 12 Jul 08:00, RES1 Wed 14 Jul 08:00 -
    // Mon 2 Aug 17:00 (remaining 128 h), where SAM kept Sun 11 Jul; fz-s7720473 A1500 (FF, lags 16 and 24 h) Mon 7 Jun 08:00, not
    // Sat 5 Jun; fz-s3625452 A1760, fz-s1433653 A1280, fz-s2555262 A3140, fz-s2731398 ACT-0046 / ACT-0156 (Fixed Duration types,
    // FF). Measured differences: every not-started RD activity whose SAM
    // early start the activity calendar does not work, bar A1530 (the Finish On rule), 7 of 8, at its calendar's next start.
    // Only rows placed from the first common working time (Fixed Units import windows, Fixed Duration rows): a Fixed Units/Time
    // activity keeps its crew's held start (the 25.12 release a reference case a reference case, FF 0, Fri 16 Oct 07:00 on its crew before the
    // activity calendar's 08:00; a reference case a reference case: measure M2, 357 cx25 values the wrong way).
    let common_rows = a.rd.iter().any(|row| row.work.is_some() && !row.fixed_rate && (row.data_date_length || row.common));
    // Nor where a crew shares no working time with the activity calendar (calc r8 C11 places those an alternation on: The 25.12 release
    // fz-s3625452 A1310 early start Fri, which the re-placement moved to Sat; measure M2).
    let shares_time = |s: Dt| -> Result<bool> {
        for row in a.rd.iter().filter(|row| row.work.is_some()) {
            let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            if !both_start_met(rc, ac, s)?.1 {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let (logic, logic_span) = match (finish_bound, logic_span) {
        (Some(_), Some((s, _))) if common_rows && ac.next_start(s)? != s && ac.prev_finish(s)? != s && s > early_start
            && shares_time(s)? => {
            let (placed, span) = place(ac.next_start(s)?, finish_bound, None)?;
            if span.is_some() { (placed, span) } else { (logic, logic_span) }
        }
        _ => (logic, logic_span),
    };
    // A Mandatory Start places the early dates at its early date (`mandatory_start_early`) and not before a Start On or
    // After (calcC2: 41 corpus values). A Mandatory Finish stays read as written here: reading it as the Task Dependent
    // rule does (`mandatory_finish_places_early`) moved 119 values closer and 103 away (net 16 worse), so it is left to
    // Calc6 r9: a Mandatory Finish in the secondary slot (a primary constraint of another kind first) does not place the early dates
    // of a Resource Dependent activity: it floors the finish bound like Finish On or After (`forward_bounds`, as for tasks,
    // `Act::mandatory_finish_floors_early`). The 25.12 release cx25 (evidence run9-calc6): 13 not-started RD activities with a secondary
    // Mandatory Finish after MEOB / MSOA, 12 end after the date by their logic and 1 at it, none before; SAM placed each at the
    // date (a reference case a reference case Fri 24 Jul 17:00, Mon 27 Jul 12:00; a reference case / a reference case a reference case Tue 2 Mar, Tue 9 Mar
    // 11:00; a reference case; a reference case).
    // Rdfwd10 (the 25.12 release probe r1-msoa-mandfin-rd, 24 scenarios): a Mandatory Finish after a Start On or After places the early dates
    // exactly as a Mandatory Finish alone does: all 12 scenario pairs with and without the Start On or After are identical
    // (crew windows from the date, not the date as the finish), so the exemption above is for the other primaries only.
    let secondary_mf = a.constraints.iter().position(|(k, _)| *k == constraints::Cstr::MandatoryFinish).is_some_and(|at| at > 0)
        && a.has(constraints::Cstr::MandatoryStart).is_none();
    // The Start On Or After case is placed as a Mandatory Finish alone only where nothing but the Start On Or After and the data date
    // binds the start; where a finish bound reaches past the date the standard behaviour takes the later of the two placements (a reference case R: FF 8 from P ends
    // Mon 8 Mar 16:00 on P's Monday-Thursday calendar, past the date's 12:00 and the placement's 14:00, so the logic stays; a reference case /
    // a reference case / a reference case have the same FF 8 but the placement ends Wed 11:00 and wins; a reference case: FS from A1670 later than the
    // Start On Or After keeps the logic; a reference case: FF 0 from A1530 past the date, the logic).
    let soa_mf = if secondary_mf && a.constraints.first().is_some_and(|(k, _)| *k == constraints::Cstr::StartOnOrAfter)
        && finish_constraint_placed(a)
    {
        let soa = a.has(constraints::Cstr::StartOnOrAfter).flatten();
        match (soa, constraints::mandatory_finish(a)) {
            (Some(soa), Some(c)) if early_start <= soa.max(s0) => Some(c),
            _ => None,
        }
    } else { None };
    let finish_placed = constraints::mandatory_finish(a).filter(|_| !secondary_mf);
    let start_placed = constraints::mandatory_start_early(a);
    // early dates and the Mandatory Finish only the late ones (`mandatory_late_windows`). a reference case / a reference case a reference case:
    // Mandatory Start Thu 25 Feb 08:00, Mandatory Finish Sat 27 Feb 16:00, two Monday-Thursday crews of 39 h and 26 h (4 h
    // lag): early 25 Feb 08:00 / 12:30 to 3 Mar 17:30 / 4 Mar 08:00, past the Mandatory Finish; late both end Thu 25 Feb
    // 17:30. Model (mfscan.py -two -lagact, msA): all 7 such activities' assignment dates (4 roots, 2 followers, 1 SAM
    // already matched), where the Mandatory Finish placement gave 2.
    let (placed, span) = match (start_placed, finish_placed) {
        (None, Some(d)) => place(s0, None, Some(d))?,
        (Some(d), _) => {
            let floor = a.has(constraints::Cstr::StartOnOrAfter).flatten().map_or(s0, |c| c.max(s0));
            place(d.max(floor), None, None)?
        }
        (None, None) if soa_mf.is_some() => {
            // Rdfwd10: see `soa_mf` above; the logic placement is the one with the date as a floor, the Mandatory Finish placement
            // the one a Mandatory Finish alone gets (probe r1-msoa-mandfin-rd: identical with and without the Start On Or After).
            let c = soa_mf.unwrap_or(s0);
            let (placed, span) = place(s0, None, Some(c))?;
            let later = match (span, logic_span) {
                (Some((_, f)), Some((_, g))) => f > g,
                (Some(_), None) => true,
                _ => false,
            };
            if span.is_some() && (finish_bound.is_none_or(|b| b <= c) || later) { (placed, span) } else { (logic, logic_span) }
        }
        (None, None) => {
            // the activity as a Mandatory Finish does, by the duration of its assignments placed from their Planned Starts
            // (`data_date_duration`) back from the date on the activity calendar, but not before the logic start; the
            // assignments then work forward from the first common working time. A logic finish at or after the date stays.
            // CS_MEO, acttss): with the date after the logic finish, 11 of 11 activities (8 roots, both SAM matched kept),
            // against 1; with the date earlier, the logic placement as before.
            let date = a.has(constraints::Cstr::FinishOnOrAfter).flatten().or_else(|| a.has(constraints::Cstr::FinishOn).flatten());
            // Fprdfinal: the logic finish compared with the date is the
            // one before a finish-side link holds the assignments (mfscan.py's logic placement, which the rule came from,
            // places from the start-side links only); the hold applies to the placement after. The 25.12 release a reference case ZZ-CPP-RD1 R
            // (Finish On or After Mon 8 Mar 12:00, FF 8 from P: bound Mon 8 Mar 16:00, Monday-Thursday crew, 38.5 h import
            // window): logic finish Thu 4 Mar 17:00, so the standard behaviour places it Tue 2 Mar 13:00 to Tue 9 Mar 11:00 (remaining 39 h); the
            // held logic finish Mon 8 Mar 17:00 kept the logic placement, Tue 2 Mar 08:00 to Mon 8 Mar 17:00 (14 values each in
            // a reference case and a reference case, Finish On). Until 73986440 a stale crew span hid this.
            let unheld_span = if finish_bound.is_some() && date.is_some() { place(early_start, None, None)?.1 } else { logic_span };
            if let (Some(c), Some((_, logic_finish)), true) = (date, unheld_span, finish_constraint_placed(a)) {
                let target = ac.prev_finish(c)?;
                if logic_finish < target && a.rd.iter().any(|row| row.data_date_length) {
                    let t = ac.start(ac.pos(target)? - data_date_duration(m, a)?)?;
                    let (placed, span) = place(t.max(early_start), finish_bound, None)?;
                    return Ok((placed, span, false));
                }
                // Run8-lev: a Fixed Duration activity placed by its assignments (`common`, no data-date lengths) starts where its
                // assignments held back from the date start it (each ending at the date, the activity its lag earlier), and the
                // assignments then work forward from there as from a logic start (first common working time, lag, work), past
                // the date when their crews have fewer hours there: The 25.12 release fz-s2169792 A1530 (Fixed Duration and Units, Finish
                // On Mon 2 Aug 10:00, Monday-Thursday activity calendar, RES2 Monday-Friday and RES1 every-day crews, 12 units at
                // 0.5 and 24 h lag each): held start Fri 23 Jul 10:00, early Mon 26 Jul 08:00 to Mon 2 Aug 17:00 (RES1 Thu 29 Jul
                // 08:00 - Sat 31 Jul 17:00, RES2 to Mon 2 Aug 17:00), float -6, where SAM kept the held dates (float 0);
                // fz-s6888099 A3040 (Fixed Duration, Finish On or After Wed 2 Jun 17:00): to Thu 3 Jun 07:00. Corpus (evidence
                // where the two differ, 4 the same either way, 1 placed by its logic past the date.
                if logic_finish < target {
                    let held_bound = Some(finish_bound.map_or(c, |b| b.max(c)));
                    if let (_, Some((held_start, _))) = place(early_start, held_bound, None)? {
                        let (placed, span) = place(held_start.max(early_start), finish_bound, None)?;
                        return Ok((placed, span, false));
                    }
                }
            }
            return Ok((logic, logic_span, false));
        }
    };
    Ok((placed, span, span != logic_span))
}

/// driving assignments take their data-date lengths) instead of holding each assignment's finish
/// (`constraints::forward_bounds`).
pub(super) fn finish_constraint_placed(a: &Act<'_>) -> bool {
    // Run8-lev: or a Fixed Duration one placed by its assignments (`common`, see `forward_windows`).
    a.kind == Kind::ResourceDependent && a.status == Status::NotStarted
        && a.rd.iter().any(|row| row.data_date_length || (row.common && !row.window && row.work.is_some_and(|w| w > 0)))
}

/// Late placement of a not-started Fixed Units/Time activity with a mandatory date: each driving assignment
/// starts at the Mandatory Start, or finishes at the Mandatory Finish (the project's must-finish-by when earlier, as
/// for a task), on its resource calendar. None when the activity has no mandatory date. Unverified (no receipt).
pub(super) fn mandatory_late_windows(
    m: &Model<'_>,
    a: &Act<'_>,
    mfb: Option<Dt>,
) -> Result<Option<(Vec<Option<Window>>, Option<Window>)>> {
    if a.status != Status::NotStarted {
        return Ok(None);
    }
    let finish_at = constraints::mandatory_finish(a);
    let start_at = constraints::mandatory_start(a);
    if start_at.is_none() && finish_at.is_none() {
        return Ok(None);
    }
    let mut span: Option<Window> = None;
    let mut assignments = vec![None; a.rd.len()];
    for (j, row) in a.rd.iter().enumerate() {
        let Some(work) = row.work else { continue };
        let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        let (s, f) = match (start_at, finish_at) {
            (_, Some(d)) => {
                let d = mfb.filter(|deadline| *deadline < d).unwrap_or(d);
                // R10 rdlate: a Finish On or Before / Finish On date earlier than the Mandatory Finish caps it, as for a task
                // (`constraints::backward_mandatory`): The 25.12 release a reference case / a reference case a reference case (Mandatory Finish Mon,
                // Finish On or Before Wed): late finish, start, float -60, where SAM
                // ended; a reference case a reference case the same (3 of 3 such RD activities in the corpus).
                let d = a.constraints.iter().filter(|(k, _)| matches!(k, Cstr::FinishOnOrBefore | Cstr::FinishOn))
.filter_map(|(_, c)| *c).fold(d, |m, c| m.min(c));
                // Every assignment to its resource calendar's last working time at or before the date, a Fixed Units one
                // 25.12 corpus a reference case a reference case, Mandatory Finish Sat 6 Jun 16:00: the Monday-Friday crew's late finish is
                // Fri 5 Jun 17:00, past the activity calendar's 16:00). Model (mfscan.py Lrcp): 41 of 42 activities' late
                // assignment dates, against 38 for the last common working time; none SAM matched is lost.
                // Rdfwd10 (the 25.12 release probe r1-msoa-mandfin-rd r02 / r08, Mandatory Finish Mon 10 May 08:00, activity calendar from 08:00,
                // crew Monday-Thursday 07:00-17:30): late finish Thu 6 May 17:30, not Mon 08:00 where the crew is already at work: a
                // date at the opening of a working period of the activity calendar is the finish before it (the previous day's end),
                // and the crew's last finish at or before that is taken.
                let d = if m.cals[a.cal].next_start(d)? == d { m.cals[a.cal].prev_finish(d)? } else { d };
                let f = rc.prev_finish(d)?;
                // Calc r8: an assignment with no work is a point there, not the next start at that position (the 25.12 release a reference case
                // a reference case, Mandatory Finish Tue 26 May 00:00: late Mon 25 May 17:30, SAM Tue 07:00).
                (if work == 0 { f } else { rc.start(rc.pos(f)? - work)? }, f)
            }
            (Some(d), None) => {
                // E5: a Fixed Units assignment from the first common working time (the 25.12 release -03 A1070: Wed 24 Mar 06:00
                // gives 08:00), except on a day the activity calendar does not work: there it starts at the date on its
                // resource calendar (-01 A1070: Thu 14 Jan, an activity calendar holiday the crew works, late start 14 Jan
                // 06:00 to 27 Jan 09:00, float -10; its predecessors' late dates follow, A1030 13 Jan 17:00; the early
                let ac = &m.cals[a.cal];
                let s = if row.data_date_length && works_on_day(ac, d)? { both_start(rc, ac, d)? } else { rc.next_start(d)? };
                // Calc r8: an assignment with no work beside a second constraint that bounds the finish (Finish On or Before,
                // Start On or Before, Finish On) earlier than that point sits at its crew's last finish at or before that date:
                // 27 Dec 00:00: late Fri 25 Dec 11:00, the Monday-Friday crew's Friday 07:00-11:00, where SAM kept Mon 28 Dec
                // 07:00; a reference case a reference case, a reference case a reference case, a reference case a reference case, a reference case a reference case Start On or Before).
                if work == 0 {
                    let bound = a.constraints.iter()
.filter(|(k, _)| matches!(k, Cstr::FinishOnOrBefore | Cstr::StartOnOrBefore | Cstr::FinishOn))
.filter_map(|(_, c)| *c).min();
                    if let Some(c) = bound
                        && let Ok(f) = rc.prev_finish(c)
                        && f < s
                    {
                        assignments[j] = Some((f, f));
                        span = Some(span.map_or((f, f), |(a0, b0)| (a0.min(f), b0.max(f))));
                        continue;
                    }
                }
                (s, rc.finish(rc.pos(s)? + work)?)
            }
            (None, None) => continue,
        };
        assignments[j] = Some((s, f));
        // 07:00-17:30 crew, row late Wed 17 Feb 09:30 to Fri 19 Feb 11:00): a lagged row starts its lag after the activity, so the
        // activity's late start is that start less the lag on the crew's calendar, Mon 15 Feb 13:30 (SAM 16 Feb 08:00, R3's start),
        // as `expected_backward` counts it. Corpus (evidence run10-trace5 t5scan2.py, every not-started RD activity with a Mandatory
        // Finish and a lagged row in cx25 + fuzzin + lev-all, 21 activities): the minimum of the rows' late starts less their lag is
        // The standard activity late start in 21 of 21.
        let activity_start = match finish_at {
            Some(_) if row.lag > 0 => rc.start(rc.pos(s)? - row.lag)?,
            _ => s,
        };
        span = Some(span.map_or((activity_start, f), |(a0, b0)| (a0.min(activity_start), b0.max(f))));
    }
    Ok(Some((assignments, span)))
}

/// Backward placement (RD-1): each driving assignment finishes at its resource calendar's last working time before
/// `finish_cap` and starts its work earlier; a start-side bound holds its start. A Fixed Units assignment read from a
/// file finishes at the last time both calendars work (`both_finish`, the 25.12 release receipts x12-resource-dependent-02
/// and -04); its start-side bound keeps the resource calendar alone (no receipt binds one, unverified).
pub(super) fn backward_windows(
    m: &Model<'_>,
    a: &Act<'_>,
    finish_cap: Dt,
    start_cap: Option<Dt>,
) -> Result<(Vec<Option<Window>>, Option<Window>)> {
    let ac = &m.cals[a.cal];
    let mut assignments = vec![None; a.rd.len()];
    // Calc2 r8: an In Progress activity under a start-side bound (SS, SF successor) is held as a whole, not assignment by
    // assignment: each assignment with work would start at its crew's first working time at the bound, the latest finish
    // they reach is the activity's late finish when it is earlier than the finish cap, and every assignment then ends as at
    // ipsb5.py / ipsb6.py, the standard successor late dates, the bound less the remaining lag as `remaining_lag`): 62 of 62 held
    // activities, rows and late start: a reference case a reference case (SF 0 into a completed task, bound Wed): R3 late to
    // Mon, the activity's late finish, where the cap was the must-finish-by; a reference case a reference case R1 (19 h) Sun 5
    // Jul 06:00 to Mon 6 Jul 13:00 beside R2 held at the bound Wed 1 Jul 14:00, where SAM held R1 at the bound too (to Fri 3
    // Jul 09:00); a reference case a reference case (crew to 23:00, activity calendar to 17:30): late finish Tue 6 Oct 17:30 and R1 back
    // from it (Mon 07:30), not held at 13:00. Calc r8 C17 (no hold at all) moved 230 such cells the wrong way: the 47 rows
    // ipsb.py counted as free were held by the bound less the remaining lag.
    // Calc2 r8: a not-started activity whose assignments all have work and units and no lag (no followers) is held the same way
    // every assignment at one late finish; a reference case / a reference case a reference case R1 (4 h) Tue 11 Aug 13:00 to 17:00 beside R3 held at
    // the bound 08:00, a reference case ZZ-CPP-RD2S S2, ZZ-CPP-RBMO / RBMR M6: 13 where SAM held each assignment at the bound), or when the
    // bound falls in a break of the activity calendar inside a day while the crew works: the hold is then at the activity
    // calendar's previous finish (nsbreak.py: 4 of 4, ZZ-CPP-RBMO / RBMR M2 and M8, crew working through the 12:00-13:00
    // break, bound 12:30 or 12:45: late Tue 12:00 to 14:00, where SAM started at the bound).
    let ns_simple = a.status == Status::NotStarted && !a.rd.is_empty()
        && a.rd.iter().all(|row| row.work.is_none_or(|w| w > 0 && row.lag == 0
            && !sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours)));
    let ns_break = |bound: Dt| -> Result<Option<Dt>> {
        if ac.next_start(bound)? == bound {
            return Ok(None);
        }
        let pf = ac.prev_finish(bound)?;
        Ok((pf != bound && pf.date() == bound.date()).then_some(pf))
    };
    let ns_whole = match start_cap {
        Some(bound) if ns_simple => a.rd.iter().filter(|row| row.work.is_some_and(|w| w > 0)).count() >= 2 || ns_break(bound)?.is_some(),
        _ => false,
    };
    // The held position of a not-started assignment: its crew's start-before form at the bound (or at the break's start).
    let ns_held = |cal: &CompatCalendar, bound: Dt| -> Result<Dt> { cal.start_before(ns_break(bound)?.unwrap_or(bound)) };
    let ip_hold = match (a.status, start_cap) {
        (Status::InProgress, Some(bound)) => {
            let mut reach: Option<Dt> = None;
            for row in &a.rd {
                let Some(work) = row.work.filter(|w| *w > 0) else { continue };
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let x = cal.finish(cal.pos(cal.next_start(bound)?)? + work)?;
                reach = Some(reach.map_or(x, |r| r.max(x)));
            }
            reach.filter(|x| *x < finish_cap).map(|x| (bound, x))
        }
        (Status::NotStarted, Some(bound)) if ns_whole => {
            let mut reach: Option<Dt> = None;
            for row in &a.rd {
                let Some(work) = row.work.filter(|w| *w > 0) else { continue };
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let x = cal.finish(cal.pos(ns_held(cal, bound)?)? + work)?;
                reach = Some(reach.map_or(x, |r| r.max(x)));
            }
            reach.filter(|x| *x < finish_cap).map(|x| (bound, x))
        }
        _ => None,
    };
    let finish_cap = ip_hold.map_or(finish_cap, |(_, x)| x);
    // (`follower`) do not take the bound; they end where the assignments with units end (the activity's late finish) and work
    // their windows back from there. The 25.12 release a reference case a reference case (SS 0 into a Finish On or Before milestone, bound Thu
    // 17:00): R5 (8 units) late to Fri, R6 (no units, 8 h lag) a point at that 15:00, where SAM held R6 at the bound
    // plus its lag (13:00); a reference case R7 (a window at Units/Time 0) Mon-11:00, ending with R6. Corpus model
    //: 138 of 149 such rows under a start bound,
    // against 20 for the bound plus its lag. Without a start bound they keep the finish bound (124 of 126 there, 115 at the late
    // finish of the rows with units).
    let follower = |row: &RdRow| row.data_date_length && a.status == Status::NotStarted
        && (sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours) || row.work == Some(0));
    let units_present = a.rd.iter().any(|row| row.work.is_some_and(|w| w > 0) && !follower(row));
    // Fprdfinal: only a start bound that holds an assignment with units moves the
    // followers to the units' late finish; under a start bound later than all of them the followers end at the finish cap, as
    // with no start bound, and the start bound does not hold them either (a reference case a reference case R1, a reference case a reference case R8,
    // a reference case a reference case R7 at the standard points only so: the targeted run fA of 669e8318 held them at the bound). The 25.12 release
    // a reference case a reference case (SS 8 into A1290, late start Wed 24 Feb 08:00, far after the units row's Fri 29 Jan; FS 0 into A1280, finish
    // cap Wed 3 Feb 17:00): R2 (no units, 8 h lag, Monday-Friday 07:00-17:00 crew) late Thu 28 Jan 16:00 to Wed 3 Feb 17:00
    // and the activity's late finish 17:00, where ending R2 with R1 (16:00) put the activity's late dates and its
    // predecessors' an hour early (A1190 late start 15 h early). Corpus model: 5 rows
    // more than b1320f9b's rule (a reference case R2, a reference case a reference case R2, a reference case a reference case R1, a reference case a reference case R7,
    // a reference case a reference case R2), none lost (the 138 rows under a binding bound keep it).
    // Run8-lev: a not-started Fixed Duration activity's assignment with work (placed by its assignments, `common`, not by its
    // data-date length) ends its late dates at its crew's last finish before the activity calendar's last finish, one step
    // each, as a zero-work point does, not at the last time both calendars work: The 25.12 release fz-s9748898 A1290 (Fixed Duration and
    // Units, crews 08:00-17:00, activity calendar 07:30-15:30, cap Tue 14 Sep 07:45): Mon 13 Sep 17:00, where both_finish gave
    // 15:30 and every predecessor followed it; a reference case ZZ-CPP-DT4 C2 / C3 / C11 Thu 7 Jan 17:30 (cap Fri 17:00, activity calendar
    // successors only): 5 of 5 rows where the two differ end there, and the 182 others agree either way.
    let common_finish = |row: &RdRow, cal: &CompatCalendar, cap: Dt| -> Result<Dt> {
        // Calc6 r9: every not-started assignment with work takes this form, import-window rows too (row.common was the
        // condition): The 25.12 release cx25 (evidence run9-calc6 lfin2.py, not-started RD rows with units, no lag, only FS-0
        // successors, no constraint): where the crew's finish, the common time and the activity-first form differ, 114 of 117
        // rows (the other 3 are held by another bound) end at the crew's previous finish before the activity calendar's
        // previous finish, 0 at the alternating common time (a reference case a reference case: crew 10:00-18:00, activity 07:00-17:00,
        // cap Wed 21 Apr 08:00: Tue 20 Apr 18:00, common time 17:00).
        if a.status == Status::NotStarted && row.work.is_some_and(|w| w > 0) {
            cal.prev_finish(ac.prev_finish(cap)?)
        } else {
            both_finish(cal, ac, cap)
        }
    };
    let start_binds = match start_cap {
        Some(bound) => {
            let mut binds = false;
            for row in a.rd.iter().filter(|row| !follower(row)) {
                let Some(work) = row.work.filter(|work| *work > 0) else { continue };
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let finish = if row.data_date_length || row.common || a.status == Status::InProgress { common_finish(row, cal, finish_cap)? }
                    else { cal.prev_finish(finish_cap)? };
                // Calc r8: by working position, not clock time: a bound at the crew's previous finish (Fri 17:00) before a
                // start at its next start (Mon 07:00) holds nothing (the row stays, below), so the lagged followers keep their
                // own late start: The 25.12 release a reference case a reference case (SS into a finish milestone late Fri 25 Sep 17:00): late start
                // Sun 27 Sep 07:00, R5's point Mon 28 Sep 11:00 less its 16 h lag on its every-day crew, where SAM took it back
                // to the activity calendar's Fri 17:00; a reference case a reference case Sun 3 May 08:00; about 10 activities' late starts.
                // Calc r8 (C21): at the same position the bound still holds when it is earlier by the clock and the row's finish
                // is earlier than the finish cap by the clock (the start bound, not a finish successor, sets the late finish):
                // The 25.12 release a reference case a reference case (finish cap Tue 2 Jun 00:00 from a 24-hour milestone, row late Mon 1 Jun 08:00 to
                // 17:00, SS bound Fri 29 May 17:00): late start Fri 17:00, where C14 took R8's point less its lag (Sun 31 May
                // lagsbls.py, not-started RD activities with an SS successor, a units row and a lagged follower): 27 of 27 in the
                // tied class (9 at the follower's start, 18 at the bound), 117 of 123 overall, the 6 others (a bound clearly
                // earlier than the rows) unchanged.
                let held = cal.start_before(bound)?;
                let start = cal.start(cal.pos(finish)? - work)?;
                let (held_pos, start_pos) = (cal.pos(held)?, cal.pos(start)?);
                binds |= held_pos < start_pos || (held_pos == start_pos && held < start && finish < finish_cap);
            }
            binds
        }
        None => false,
    };
    let followers_at_finish = start_cap.is_some() && units_present;
    // R10 rdlate: a start-side bound (SS, SF successor) holds the
    // ACTIVITY's late start, so a not-started lagged row is held at the bound plus its lag only when the bound binds the activity,
    // that is when no row's implied activity start (its natural late start less its own lag) is already before the bound. Where
    // another row starts before the bound the lagged rows just end at the late finish and work back (a reference case a reference case and
    // ZZ-CPP-SBNA..SBNE A1240: R3 every-day crew from Mon 21 Sep 11:00, SS bound 16:30, R2 lag 4 h: late 10:30 to 17:00, where SAM
    // held it at 10:00 to 16:30). Rows whose lag hold followed: 21 of 21 under a binding bound;
    // under a slack bound: 0 of 8 followed the hold.
    let lag_hold_binds = match start_cap {
        Some(bound) if a.status == Status::NotStarted => {
            let mut earliest: Option<Dt> = None;
            for row in a.rd.iter().filter(|row| !follower(row)) {
                let Some(work) = row.work.filter(|work| *work > 0) else { continue };
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let finish = if row.data_date_length || row.common { common_finish(row, cal, finish_cap)? } else { cal.prev_finish(finish_cap)? };
                let start = cal.start(cal.pos(finish)? - work)?;
                let implied = if row.lag > 0 { cal.start(cal.pos(start)? - row.lag)? } else { start };
                earliest = Some(earliest.map_or(implied, |e| e.min(implied)));
            }
            earliest.is_none_or(|e| e >= bound)
        }
        _ => true,
    };
    // Assignments with work held at the start bound, with the bound (for the previous-finish form below).
    let mut held_rows: Vec<(usize, Dt)> = Vec::new();
    // Nightcalc R22: the earliest finish of a not-started assignment the start bound holds (see below).
    let mut held_finish: Option<Dt> = None;
    for (j, row) in a.rd.iter().enumerate() {
        let Some(work) = row.work else { continue };
        if followers_at_finish && follower(row) {
            continue;
        }
        let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        // finish (Fri before the successor's Sat 16:00; the last common time was 16:00).
        let zero_work = work == 0 && row.data_date_length && a.status == Status::NotStarted;
        // each, not `both_finish`'s common time): The 25.12 release a reference case a reference case (bound Tue 18 Aug 13:00 after the activity's
        // 12:00-13:00 break, crew working through it): 12:00, not the crew's 13:00; a reference case a reference case (24-hour crew, bound
        // Thu 14 May 00:00): Wed 17:00; a reference case still the crew's Fri 17:00 before Sat 16:00. Corpus model (evidence
        // 16 for the crew's alone and 11 for both_finish; the 124 others agree either way.
        // Nightcalc R26: a not-started import-window assignment whose crew does not work on the activity's late-finish day (the
        // activity calendar's) ends at its crew's previous finish, not at the last time both calendars work (the backward
        // activity's late finish): 72 of 72 at the crew's previous finish, 28 of them where the common time differs. a reference case
        // a reference case R1 (crew off Fri 2 Oct, activity late finish 13:00 that day): Thu 1 Oct 17:30, SAM 17:00; a reference case a reference case
        // A1290 R1: Fri 14 Mar 17:00, SAM 16:00.
        // with units whose crew is off on the activity's late-finish day): 48 of 48 at the crew's previous finish, 21 of them
        // where the common time differs (a reference case, crew off Tue 14 Apr: Mon 13 Apr 17:00, the common time 16:00; a reference case
        // A1010). The started rows whose crew works that day keep the common time (s15: the crew's day end there, 56c068aa's
        // reverted R32, moved 474 late values the wrong way).
        let crew_off_at_finish = ((row.data_date_length && a.status == Status::NotStarted)
                || (a.status == Status::InProgress && !row.window && row.lag == 0 && work > 0))
            && !zero_work && !works_on_day(cal, ac.prev_finish(finish_cap)?)?;
        // From the activity calendar's last finish (s14: a cap in its next-start form, Wed 13 May 08:00, kept a 24-hour crew
        // on holiday Tue 12 May at 08:00; a reference case a reference case R2, Tue 12 May 00:00; a reference case a reference case R3 Fri 1 May 11:00).
        let mut finish = if crew_off_at_finish { cal.prev_finish(ac.prev_finish(finish_cap)?)? }
            else if (row.data_date_length || row.common || a.status == Status::InProgress) && !zero_work { common_finish(row, cal, finish_cap)? }
            else if zero_work { cal.prev_finish(ac.prev_finish(finish_cap)?)? }
            else { cal.prev_finish(finish_cap)? };
        let mut start = if work == 0 { finish } else { cal.start(cal.pos(finish)? - work)? };
        // Calc2 r8 (the In Progress hold above): an assignment that starts at its crew's first working time at the bound, when
        // neither its crew nor the activity calendar works at the bound, starts at the activity calendar's last finish before
        // that time if the time is on the bound's day or that finish is not before the bound: The 25.12 release ZZ-CPP-SBNA / SBNC /
        // a reference case a reference case (bound Tue 15 Sep 07:00, crews from 08:00): Mon 14 Sep 17:00 (SBNC's crew ends at 16:00); SBND
        // (crew from 09:00) Tue 09:00; SBNE (24-hour activity calendar) Tue 08:00; ZZ-CPP-RBMO / RBMR M5 (bound 12:30 in the
        // lunch break) 12:00; a reference case (bound Fri 9 Apr 17:00) Fri 17:00; a reference case a reference case (bound Sat 9 Jan
        // 08:00) Mon 11 Jan 07:00.
        if let (Some((bound, _)), true, Status::InProgress) = (ip_hold, work > 0, a.status) {
            let first = cal.next_start(bound)?;
            if first != bound && ac.next_start(bound)? != bound && cal.pos(start)? == cal.pos(first)?
                && (first.date() == bound.date() || ac.prev_finish(first)? >= bound)
            {
                start = ac.prev_finish(first)?;
            }
        }
        // previous finish at a break inside the day the activity calendar shares (ZZ-CPP-RBMO M6 RW Tue 12:00).
        // Each ends at the last time both calendars work at or before the reach (its crew's previous finish when it does not work
        // on the activity calendar's last-finish day): a reference case a reference case R2 (every-day crew, reach Wed 29 Jul 02:00) Tue 28 Jul
        // 17:00 beside R1, as nightcalc R22 found. The assignment that gives the reach keeps the bound's own form where the
        // activity calendar does not work at the bound (fz-s6888099 A1900, fz-s2166324 A1040, fz-s8156372 A1230: Fri 17:00
        // bounds, rows from 17:00, where SAM wrote the next morning); nsact2.py: 37 of 37 held activities, rows' late dates.
        if let (Some((bound, reach)), true, Status::NotStarted) = (ip_hold, work > 0, a.status) {
            let acf = ac.prev_finish(reach)?;
            finish = if works_on_day(cal, acf)? { both_finish(cal, ac, reach)? } else { cal.prev_finish(acf)? };
            start = cal.start(cal.pos(finish)? - work)?;
            let at = ns_break(bound)?.unwrap_or(bound);
            let held = ns_held(cal, bound)?;
            if cal.pos(start)? == cal.pos(held)? {
                let driving = cal.finish(cal.pos(held)? + work)? == reach;
                let next = cal.next_start(held)?;
                start = if held == at && driving && ac.next_start(bound)? != bound { held }
                    else if ac.next_start(bound)? == bound || next.date() != held.date() { next } else { held };
            }
        }
        if let Some(bound) = start_cap.filter(|_| a.status != Status::InProgress && !ns_whole
            && (lag_hold_binds || row.lag == 0 || a.status != Status::NotStarted)) {
            let mut held = cal.start_before(bound)?;
            // assignment with a lag may start that lag after it, counted on its resource calendar as at the forward pass. The standard behaviour
            // 25.12 a reference case a reference case (Start On, SS 16 into A1280, late start bound Tue 2 Jun 15:00): R2, 16 h of lag, late
            // Thu 4 Jun 11:00 to Mon 8 Jun 14:30 beside R1's 2 Jun 15:00 to 8 Jun 14:30, activity late start 2 Jun 15:00, float
            // -35, where SAM started R2 at the bound itself (to 4 Jun 11:00) and the activity 16 h before it (1 Jun 07:30, -51).
            // Corpus model: 22 activities with a lagged row
            // under a start bound placed as the standard behaviour places them (a reference case / a reference case / a reference case-a reference case, a reference case-a reference case,
            // a reference case, a reference case...), none of those the start hold matched lost.
            let lagged = row.lag > 0 && a.status == Status::NotStarted;
            if lagged {
                held = cal.next_start(cal.finish(cal.pos(held)? + row.lag)?)?;
            } else if a.status == Status::NotStarted && work > 0 {
                // not the previous day's (or break's) finish (the exception is below): The 25.12 release a reference case a reference case (SS bound
                // Sat 25 Jul 12:00, Mon-Fri crew): late Mon 27 Jul 08:00 to Tue 28 Jul 14:00, SAM Fri 24 Jul 17:00 to the same
                // finish; a reference case a reference case (bound Fri, Mon-Thu crew) Mon; a reference case (bound 12:00,
                // before the crew's 12:00-13:00 break) 13:00. The finish and float do not change.
                // Fprdfinal: not at a break inside the day that the
                // activity calendar shares (the activity calendar off at the bound, the crew's previous finish and next start on
                // the same day): there the previous finish stays. The 25.12 release probes susp-lag-rb-break rbmo / rbmr (a reference case / a reference case,
                // activity and RW crew 08:00-12:00 / 13:00-17:00, SS bound Tue 15 Dec 12:30, or 12:00 for M7): M1, M6 RW and M7
                // late Tue 12:00 to 15:00, as before bb81be5e (SAM 13:00 since). bb81be5e's cases all keep the next start: the
                // activity calendar works at the bound or the next start is a later day
                // (end of day, weekend). Corpus model:
                // no activity gained or lost there (the model does not place these start-bound-only probes; END-RUN2 does).
                let next = cal.next_start(held)?;
                // Calc2 r8: a bound that is itself the end of the crew's working period (its own previous-finish form), where the
                // activity calendar does not work, stays: The 25.12 release fuzz fz-s4440901 A2540,
                // fz-s8156372 A1110 / A1320 (Tue 17:00 bounds): late start 17:00, where SAM wrote the next morning; 11 of 12
                // assignments held at such a bound start there. Only
                // where every assignment has work and no lag: beside a lagged unworked one the next start stays (a reference case a reference case
                // A1550 R6, local measure d4: Mon 27 Apr 07:00).
                // 03:45, 5x8 activity beside a two-shift crew): a bound earlier than the first working time of its own working day
                // holds the previous finish (Tue 10 Aug 17:00, Tue), not that day's opening (08:00, the crew's 06:00).
                // The next start stays for a bound on a day the crew does not work (weekend, holiday: next.date is another day than
                // the bound's) and for one at a working minute. The 25.12 release a reference case a reference case (Mon 11 Jan 07:00, opening 08:00): Fri 8
                // Jan 17:00 as well; cx25 + fuzzin + lev-all scan10.py / scan9.py: no not-started row held at such a before-opening
                // bound starts at the opening.
                // activity calendar: starts the row at the crew's opening, Tue 29 Sep 08:00): the bound must be before the opening of
                // the ACTIVITY's calendar too; a bound inside the activity
                // calendar's working time keeps the crew's next start.
                let before_open = held.date() < bound.date() && next.date() == bound.date() && cal.next_start(bound)? > bound
                    && ac.next_start(bound)? > bound;
                if ac.next_start(bound)? == bound || (!before_open && next.date() != held.date() && (held != bound || !ns_simple)) {
                    held = next;
                }
            }
            if held < start {
                start = held;
                finish = cal.finish(cal.pos(start)? + work)?;
                // R10 rdns: a not-started import-window row held at a start-side bound ends at the last time both calendars work at or
                // before its forward finish, and starts its length back from there (a start before the bound, as the activity's late
                // finish is on the activity calendar): The 25.12 release cx25 a reference case a reference case (24-hour crew, 32 h, SS 0 bound Thu 18 Jun
                // 12:00, activity calendar Monday-Saturday 08:00-16:00): late Thu 08:00 to Fri 16:00, SAM 12:00 to Fri 20:00; a reference case
                // a reference case (R3 4 h, bound 13:00, activity calendar to 16:00, crew to 17:00): 11:00 to 16:00, SAM 13:00 to 17:00.
                if a.status == Status::NotStarted && work > 0 && row.lag == 0 && row.data_date_length && !follower(row) {
                    let g = both_finish(cal, ac, finish)?;
                    if g < finish && cal.pos(g)? > cal.pos(start)? {
                        finish = g;
                        start = cal.start(cal.pos(g)? - work)?;
                    }
                }
                if !lagged && a.status == Status::NotStarted && work > 0 {
                    held_rows.push((j, bound));
                }
                // Only an assignment without a lag gives that finish (s14: a lagged one's held finish, half an hour early in
                // ZZ-CPP-SBNA..SBNE / a reference case, took the every-day crew R3 with it).
                if a.status == Status::NotStarted && work > 0 && !follower(row) && row.lag == 0 {
                    held_finish = Some(held_finish.map_or(finish, |t| t.min(finish)));
                }
            }
        }
        assignments[j] = Some((start, finish));
    }
    // Trace3: the lag hold above is for a bound that binds
    // the ACTIVITY's late start. When an unlagged assignment the bound held ends up starting BEFORE the bound (R3, a 24-hour crew:
    // held at 16:30, then back from the last common finish Tue 17:00, late Mon 11:00), the activity starts before the bound, the
    // lagged assignments are not held at all and end where the unlagged ones end, at their crew's last finish there (the 25.12 release
    // a reference case / a reference case-a reference case SBNA..SBNE A1240: R2, 4 h lag, 6 h, late Tue 10:30 to 17:00; SAM held it at 10:00 to 16:30 and the
    // R22 re-placement below never fired, the held row ending before the held finish). lag_hold_binds was true because it works
    // from the finish cap (Wed 08:30, a working minute of the activity calendar), not from the held rows' shifted finish.
    // Corpus (evidence run10-trace3 scan1.py, 25.12 cx25 + fuzzin + lev-all, not-started RD activities with a lagged row with work
    // under an SS / SF bound): The standard activity late start is before the bound in these, and its lagged row followed the hold in 0 of 8.
    if a.status == Status::NotStarted && lag_hold_binds && let (Some(bound), Some(lf)) = (start_cap, held_finish) {
        if held_rows.iter().any(|&(j, _)| assignments[j].is_some_and(|(s, _)| s < bound)) {
            for (j, row) in a.rd.iter().enumerate() {
                let Some(work) = row.work.filter(|w| *w > 0) else { continue };
                if row.lag == 0 || follower(row) || !row.data_date_length || assignments[j].is_none() {
                    continue;
                }
                // Mon 15 Jun 09:00 to Fri 19 Jun 11:00, R2 lagged 16 h on a Mon-Thu crew placed at the bound plus its lag, Wed 17 Jun 07:00
                // to Mon 22 Jun 11:00): a lagged row that already ends AFTER the held finish is not pulled back to it (SAM took R2 back
                // to Thu 18 Jun 17:30 and the lag-reach step below then had nothing to extend R3 to). The standard behaviour: both rows end Mon 22 Jun 11:00,
                // R3 works back from it (Thu 18 Jun 09:00), act LS 15 Jun 11:00. a reference case's R2 (ends 16:30, before the held 17:00) is
                // still moved to the held finish.
                // Trace5 (b12 regression a reference case a reference case: R2 an every-day 06:00-18:00 crew, 16 h lag, ends Sun 13 Dec 16:30, past the held
                // finish Thu 10 Dec 17:30; ends it at the held finish, as before this rule): only where the row's end is a working time of
                // the activity calendar; one ending in the activity's
                // days off is pulled back.
                if assignments[j].is_some_and(|(_, f)| f >= lf) && assignments[j].is_some_and(|(_, f)| ac.prev_finish(f).is_ok_and(|p| p == f)) {
                    continue;
                }
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let finish = cal.prev_finish(lf)?;
                assignments[j] = Some((cal.start(cal.pos(finish)? - work)?, finish));
            }
        }
    }
    // Nightcalc R22: under a start-side bound (SS, SF successor) an import-window assignment of a not-started activity whose
    // finish worked forward from the bound is not a time both calendars work ends with the others instead: at the last common
    // a reference case a reference case (SS -16 into A1270, bound Tue 21 Jul 17:00): R1, a Monday-Friday crew of 40 h, held to Wed 22 Jul
    // 08:00 - Tue 28 Jul 17:00; R2, an every-day crew with a 177 h window, late Tue 21 Jul 08:00 to the same 28 Jul 17:00 (SAM
    // ran R2 from the bound to Wed 29 Jul 02:00, the activity's late finish with it). Re-placing every row back from that
    // finish (s13, ccae81c4) moved 170 values the wrong way.
    if let Some(lf) = held_finish {
        for (j, row) in a.rd.iter().enumerate() {
            let (Some(work), Some((_, f))) = (row.work, assignments[j]) else { continue };
            if work == 0 || follower(row) || f <= lf || !row.data_date_length {
                continue;
            }
            // Trace4: the same for a lagged row beside a held unlagged row that starts before the bound (see Q1 above): it keeps its end
            // and the lag-reach step extends the held row to it.
            if row.lag > 0 && a.status == Status::NotStarted && lag_hold_binds && ac.prev_finish(f).is_ok_and(|p| p == f) && start_cap.is_some_and(|bound| held_rows.iter().any(|&(k, _)| assignments[k].is_some_and(|(s, _)| s < bound))) {
                continue;
            }
            let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            if both_finish(cal, ac, f)? == f {
                continue;
            }
            // with 240 min lag, held_finish 17:00): R22 put R2 back from the last time both calendars end at or before 17:00, 16:30,
            // late 10:00-16:30; the standard behaviour has R2 10:30-17:00, its own crew's finish at the held finish (the same six files a reference case /
            // a reference case-a reference case SBNA..SBNE the s14 note above names for the held finish itself). A lagged row ends at its crew's last
            // finish at or before the held finish.
            let finish = if row.lag > 0 { cal.prev_finish(lf)? } else { both_finish(cal, ac, lf)? };
            assignments[j] = Some((cal.start(cal.pos(finish)? - work)?, finish));
        }
    }
    // Nightcalc R31: a not-started activity whose assignments all have no work, under a start-side bound: its late finish is
    // the latest point a lagged assignment reaches from the bound (its lag after the bound on its calendar), taken back to the
    // activity calendar's last finish, and every assignment sits at that finish (each at its crew's last finish there). The standard behaviour
    // 25.12 a reference case / a reference case a reference case (SS 8 into A1550, bound Mon): R9, an every-day crew with 13 h of lag,
    // reaches 22:00, so the late finish is 17:00 (SAM 22:00); R8, a Tuesday-Saturday crew, Sat; a reference case a reference case
    // A1510 (24-hour activity calendar): R11 21:00 with its 21 h lag, R5 Mon 18 May 17:30 (SAM Thu 14 May 17:30 at the bound).
    // Corpus: such an activity's lagged assignments sit at its late finish, 46 of 46
    // under an SS/SF successor.
    // Run8-lev: whether the bound placed those points (their late finish is the bound's reach, not the finish cap); the
    // activity's late start is then the bound itself (span below).
    let mut r31_bound: Option<Dt> = None;
    if !units_present && a.status == Status::NotStarted && let Some(bound) = start_cap {
        let mut reach: Option<Dt> = None;
        for row in a.rd.iter().filter(|row| row.work == Some(0) && row.lag > 0 && row.data_date_length) {
            let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            let held = cal.next_start(cal.finish(cal.pos(cal.start_before(bound)?)? + row.lag)?)?;
            let t = ac.prev_finish(held)?;
            reach = Some(reach.map_or(t, |r| r.max(t)));
        }
        if let Some(reach) = reach {
            let lf = reach.min(ac.prev_finish(finish_cap)?);
            if reach <= ac.prev_finish(finish_cap)? {
                r31_bound = Some(bound);
            }
            for (j, row) in a.rd.iter().enumerate() {
                if row.work != Some(0) || !row.data_date_length {
                    continue;
                }
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let f = cal.prev_finish(lf)?;
                assignments[j] = Some((f, f));
            }
        }
    }
    // Run8-lev: as R35 for a lagged follower, a lagged row WITH work that the start bound holds (its lag after the bound) reaches
    // a later finish than the unlagged rows the bound holds; those then work back from that finish, starting after the bound,
    // instead of sitting at the bound: The 25.12 release fz-s9748898 A2360 (SS 4 into A2430, bound Sat; RES4 8 units at
    // 0.25 with 24 h lag: Thu - Tue, the late finish; RES5 16 units at 0.5, no lag): RES5 late
    // 08:00 -, where SAM held it at Mon - (the activity's late dates the same either way).
    if a.status == Status::NotStarted && start_cap.is_some() && !held_rows.is_empty() {
        let lag_reach = a.rd.iter().zip(&assignments)
.filter(|(row, _)| row.lag > 0 && row.work.is_some_and(|w| w > 0) && !follower(row))
.filter_map(|(_, w)| w.map(|(_, f)| f))
.max();
        if let Some(reach) = lag_reach {
            let mut moved = Vec::new();
            for &(j, _) in &held_rows {
                let row = &a.rd[j];
                let (Some(work), Some((_, f))) = (row.work, assignments[j]) else { continue };
                if f >= reach || work <= 0 {
                    continue;
                }
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let finish = if row.data_date_length || row.common { common_finish(row, cal, reach)? } else { cal.prev_finish(reach)? };
                let start = cal.start(cal.pos(finish)? - work)?;
                if start > assignments[j].map_or(start, |(s, _)| s) {
                    assignments[j] = Some((start, finish));
                    moved.push(j);
                }
            }
            held_rows.retain(|(j, _)| !moved.contains(j));
        }
    }
    if followers_at_finish {
        // The followers end at the latest late finish of the assignments with units (see above), or at the finish cap when the
        // start bound holds none of those (`start_binds`).
        let mut units_finish = if !start_binds { finish_cap } else {
            a.rd.iter().zip(&assignments)
.filter(|(row, _)| row.work.is_some_and(|x| x > 0) && !follower(row))
.filter_map(|(_, w)| w.map(|(_, f)| f))
.max()
.unwrap_or(finish_cap)
        };
        // Nightcalc R35: the bound holds the ACTIVITY's late start, which a lagged follower gives (its point less its lag), so
        // the late finish is the later of the held rows' finish and the point a lagged follower reaches from the bound (taken
        // to the activity calendar's last finish, as R31), and the rows with units then work back from it, starting after
        // the bound: The 25.12 release a reference case a reference case (SS 0 into A1360, bound Mon 27 Jul 14:00): R3, no units, 16 h lag, reaches
        // Wed 29 Jul 14:00; R2 (10 h) late Tue 28 Jul 11:00 to 29 Jul 14:00 and the activity's late start 27 Jul 14:00, where
        // SAM held R2 at the bound (to Tue 16:00). The held finish stays where it is later (a reference case a reference case: R5 to Fri
        // 15:00 beside R6's 13:00 reach).
        if start_binds && let Some(bound) = start_cap {
            let mut reach: Option<Dt> = None;
            for row in a.rd.iter().filter(|row| follower(row) && row.lag > 0) {
                let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                let held = cal.next_start(cal.finish(cal.pos(cal.start_before(bound)?)? + row.lag)?)?;
                // Trace3: a lagged follower with an import window (no
                // units, 29 h on an every-day 06:00-18:00 crew, 16 h lag) holds its window from the point, not only the point: R8
                // late Tue 18 Aug 16:00 to Fri 21 Aug 09:00 (point + 29 h), the activity's late finish; R7 (16 h) back from it Wed
                // 19 Aug 09:00; SAM stopped at the point's own finish (Wed 19 Aug 12:00 from R7 held at the bound). The 25.12 release cx25
                // (evidence run10-trace3 scan2.py, lagged no-units rows with a window under an SS / SF bound, 208 rows): where the
                // bound holds the activity (the standard follower late start at the hold point: a reference case, a reference case a reference case, a reference case
                // a reference case) its late end is the hold point plus the window in 3 of 3 (a reference case a reference case and a reference case a reference case
                // A1300 end there too); the rows where the window's end falls later than the standard late end have a slack bound
                // (`start_binds` false) or end before the units rows' finish.
                let held_end = match row.work.filter(|w| *w > 0) { Some(work) => cal.finish(cal.pos(held)? + work)?, None => held };
                let t = ac.prev_finish(held_end)?;
                reach = Some(reach.map_or(t, |r| r.max(t)));
            }
            if let Some(reach) = reach.map(|r| r.min(ac.prev_finish(finish_cap).unwrap_or(r)))
                && reach > units_finish
            {
                units_finish = reach;
                for (j, row) in a.rd.iter().enumerate() {
                    let Some(work) = row.work.filter(|w| *w > 0) else { continue };
                    if follower(row) {
                        continue;
                    }
                    let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                    let finish = if row.data_date_length || row.common || a.status == Status::InProgress { common_finish(row, cal, reach)? }
                        else { cal.prev_finish(reach)? };
                    assignments[j] = Some((cal.start(cal.pos(finish)? - work)?, finish));
                }
                held_rows.clear();
            }
        }
        for (j, row) in a.rd.iter().enumerate() {
            let Some(work) = row.work else { continue };
            if !follower(row) {
                continue;
            }
            let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            // Trace3: a
            // follower with an import window ends where the rows with units end when its crew works there, not at the last time the
            // activity calendar works too: R1 late to Thu 25 Feb 17:30 (R2 17:30), SAM 16:00; its late start 16:00 follows. The 25.12 release
            // cx25 + fuzzin + lev-all (evidence run10-trace3 scan3.py, windowed no-units rows whose crew's previous finish and the
            // common time differ from the units rows' late finish): 3 of 3 at the crew's previous finish (a reference case, a reference case, a reference case
            // a reference case), none at the common time; the other windowed rows agree either way.
            // Mon-Sat 08:00-16:00 / Mon-Fri 08:00-17:00 activity calendar): the crew form needs units_finish to be a finish a row
            // really ends at (a start bound that holds the rows with units). Under a slack bound (!start_binds) units_finish is the
            // finish cap, often in its next-start form (Thu 9 Apr 08:00), and the crew's previous finish keeps it; the activity
            // calendar's snap back (both_finish) gave the standard Tue 7 Apr 16:00 / Wed 3 Feb 17:00 in both.
            let finish = if work == 0 { cal.prev_finish(ac.prev_finish(units_finish)?)? }
                // crews Mon-Thu to 17:30): under a slack bound the follower ends at its crew's last finish at or before the activity
                // calendar's last finish at or before the cap (Thu 25 Feb 17:30), not at the last time both calendars work (16:00), as
                // `expected_backward` ends a not-started row. Corpus (evidence run10-trace5 t5scan3.py, the 21 no-units rows of
                // cx25 + fuzzin traced through this branch): the two forms agree on 20 and the standard behaviour has the new one on the other.
                else if start_binds { cal.prev_finish(units_finish)? } else { cal.prev_finish(ac.prev_finish(units_finish)?)? };
            let start = if work == 0 { finish } else { cal.start(cal.pos(finish)? - work)? };
            assignments[j] = Some((start, finish));
        }
        // previous-finish form) when it is the activity's earliest, no lagged follower starting the activity before it: The 25.12 release
        // a reference case a reference case (bound Thu; R6's 8 h lag back from Fri 15:00 is Fri 07:00, R5's own start): R5 late
        // Thu to Fri; a reference case a reference case (R6's 12 h back from Wed 16:00 is Tue 16:00, before R5's Wed
        // 08:00): R5 Wed 29 Apr 08:00. Corpus model (latelag.py RE2): against the previous-finish form everywhere, 85 activities
        // gained and none lost; against the crew's first working time everywhere (bb81be5e), 27 gained (a reference case a reference case,
        // a reference case, a reference case...) and none lost.
        let mut earliest_follower: Option<Dt> = None;
        for (j, row) in a.rd.iter().enumerate() {
            let (true, true, Some((s, _))) = (follower(row), row.lag > 0, assignments[j]) else { continue };
            let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            let t = cal.start(cal.pos(s)? - row.lag)?;
            earliest_follower = Some(earliest_follower.map_or(t, |e| e.min(t)));
        }
        if let Some(earliest) = earliest_follower {
            for &(j, bound) in &held_rows {
                let cal = &m.cals[a.rd[j].cal.ok_or("Missing driving resource calendar")?];
                if let Some((start, finish)) = assignments[j]
                    && cal.prev_finish(bound)? == bound
                    && start <= earliest
                {
                    assignments[j] = Some((cal.start_before(bound)?, finish));
                }
            }
        }
    }
    let mut span: Option<Window> = None;
    for (j, row) in a.rd.iter().enumerate() {
        let Some((start, finish)) = assignments[j] else { continue };
        let cal = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        // An assignment with a lag starts that long after its activity: the activity's late start is the lag earlier on
        // 08:00 with 16 h of lag, activity late start Mon 5 Apr 08:00 in the 25.12 release; the early dates already do this).
        // a reference case a reference case: R8's 16 h back from Mon 1 Jun 17:00 on its every-day crew is Sun 13:00; late start Fri 29 May
        // 17:00). Fprdfinal: only under a start bound that holds a row with units (`start_binds`); a follower at the finish
        // cap keeps the plain lag.
        // Run8-lev: a zero-work point the start bound placed (R31 above) gives the bound itself in its own form where its lag
        // lands on the bound's working minute: The 25.12 release fz-s7720473 A2440 (SS 12.25 into A2500, bound Mon 11 Oct 04:45; RES1 lag
        // 24 h, point Wed 13 Oct 17:00): late start Fri 8 Oct 17:00, where the lag back gave Mon 11 Oct 08:00 and its FS -8
        // lev-all and fuzz lists whose late start is not the start form.
        let activity_start = if row.lag > 0 {
            let t = cal.start(cal.pos(start)? - row.lag)?;
            // Only a bound the activity calendar does not work at (A2440's Mon 04:45): a 24-hour activity calendar keeps the start
            // form.
            match r31_bound {
                Some(bound) if row.work == Some(0) && row.data_date_length && ac.next_start(bound)? != bound
                    && cal.pos(t)? == cal.pos(cal.start_before(bound)?)? => ac.start_before(bound)?,
                // earliest row start less its lag, as is, in 377; scan lagls.py): the start-bound form (the activity calendar's
                // previous finish) only where the lag's result is the very working position of the bound. A result before the
                // bound stays as it is (a reference case a reference case: the 37 h lag of an every-day crew back from Fri 29 May 16:00 is Thu 28
                // May 03:00, before the bound Thu 08:00; SAM took it back to Wed 27 May 16:00), and one after it by working time
                // keeps the bound clear.
                // Late4: tried before the follower arm, which took a reference case Z3 (R3 a lagged follower, bound Mon 14 Dec 16:00, lag
                // result Tue 15 Dec 08:00: late start Mon 16:00, SAM 08:00): the arm below returns a working next start as it is.
                // The same position the other way round: a result that is the activity calendar's next start after the bound's
                // previous-finish form keeps the bound's form (a reference case ZZ-CPP-ZBS Z3: SS bound Mon 14 Dec 16:00, lag result Tue 15
                // Dec 08:00: late start Mon 16:00; a reference case a reference case Wed 10 Jun 17:30, not Thu 07:00; the only two such activities
                // of the corpus scan, both held at the bound's form).
                _ if start_cap.is_some_and(|bound| ac.next_start(t).is_ok_and(|n| n == t) && ac.prev_finish(t).is_ok_and(|f| f == bound)) =>
                    start_cap.unwrap_or(t),
                _ if followers_at_finish && start_binds && follower(row) => match start_cap {
                    Some(bound) if t >= bound && ac.pos(t)? == ac.pos(bound)? => ac.start_before(t)?,
                    _ => t,
                },
                _ => t,
            }
        } else { start };
        span = Some(span.map_or((activity_start, finish), |(s0, f0)| (s0.min(activity_start), f0.max(finish))));
    }
    // Calc2 r8: a held In Progress activity whose earliest assignment starts at the bound itself (its crew works there) starts
    // its late dates at the bound in the activity calendar's form: The 25.12 release a reference case a reference case (Monday-Friday activity, R1's
    // Monday-Saturday crew held at Sat 9 May 13:30): late start Fri 8 May 17:00.
    if let (Some((bound, _)), Some((s0, f0)), Status::InProgress) = (ip_hold, span, a.status)
        && s0 == bound
    {
        span = Some((ac.start_before(bound)?, f0));
    }
    // A1210, a reference case a reference case, a reference case a reference case / A1210 and fz-s5821946 A1920 / A2600, all held by two assignments with work, whose late
    // start is their crews' first working time after the bound, as SAM already wrote it): a not-started activity with ONE assignment
    // with work, no lag, under a start bound that is after the activity calendar's hours on the bound's own day, starts at the activity
    // calendar's previous finish there when SAM's start is later, and the assignment works forward from it on its crew calendar (a reference case
    // a reference case: SS bound Tue 28 Apr 21:30, Monday-Thursday activity calendar to 17:30, Monday-Friday crew to 17:00: Tue 17:30 to
    // Thu 13:30; a reference case a reference case: bound Tue 1 Sep 20:00, activity calendar to 17:30, every-day crew to 18:00: Tue 17:30 to Wed
    // 09:30, SAM 18:00 to 10:00). A bound on a non-working day keeps the crew's next start (a reference case a reference case Sat bound, Mon 07:00;
    // fz-s5821946 A2220 bound 00:00, 07:00). Corpus scan (evidence run10-late3 scan5.py, every not-started RD activity with one
    // assignment with work and an SS successor, 35 rows): the form is the standard in the 5 rows where starts at the activity calendar's
    // previous finish and SAM's start is later, and no row that matches today moves (a reference case / a reference case M1 / M3 / M7 and
    // fz-s8156372 A1320 already start there); constraint-free only (fz-s6858233 A1020, Start On or After, keeps its date).
    if a.status == Status::NotStarted && let Some(bound) = start_cap {
        let work_rows: Vec<usize> = a.rd.iter().enumerate()
.filter(|(_, row)| row.work.is_some_and(|w| w > 0)).map(|(j, _)| j).collect();
        if let &[j] = work_rows.as_slice() && a.constraints.is_empty() && a.rd.iter().all(|row| row.lag == 0) && ac.next_start(bound)? != bound {
            let t = ac.start_before(bound)?;
            let cal = &m.cals[a.rd[j].cal.ok_or("Missing driving resource calendar")?];
            // Late4: also on an earlier day when the crew itself works at the bound (the activity calendar is off that
            // day): The 25.12 release fz-s7473332 X 5 (activity calendar 4x10 off Friday, 5x8 crew, SS bound Fri 17 Sep 08:00): late start Thu
            // 16 Sep 17:00, the activity calendar's previous finish, SAM Fri 08:00. A crew that does not work at the bound keeps its
            // next start.
            if let (true, Some((s_row, f_row)), Some((s0, f0)), Some(work)) = (t.date() == bound.date() || cal.next_start(bound)? == bound, assignments[j], span, a.rd[j].work)
                && t < s0 && t < s_row
            {
                let f = cal.finish(cal.pos(t)? + work)?;
                assignments[j] = Some((t, f));
                span = Some((t, if f0 == f_row { f } else { f0 }));
            }
        }
    }
    Ok((assignments, span))
}

/// Rdalap: the As Late As Possible placement of a not-started activity.
/// Each driving assignment ends at the earliest of its finishes: before a finish-origin successor bound in `finish_caps` as the
/// backward pass places it (`both_finish` for a Fixed Units or common-start assignment), and before a converted start-origin
/// bound in `converted` on its resource calendar alone (the 25.12 release kr2: Fri 16:00 on the Monday-Friday crew, although the
/// activity's X calendar closes Friday at 11:00). It then works its window backward; the activity starts the assignment's lag
/// earlier on the resource calendar. No start cap applies. Rows marked in `skip` are left unplaced (`alap_zero_rows`).
pub(super) fn alap_windows(
    m: &Model<'_>,
    a: &Act<'_>,
    finish_caps: &[Dt],
    converted: &[Dt],
    skip: &[bool],
) -> Result<(Vec<Option<Window>>, Option<Window>, Vec<Option<Dt>>)> {
    let ac = &m.cals[a.cal];
    let mut span: Option<Window> = None;
    let mut assignments = vec![None; a.rd.len()];
    // R10 rdfwd: the raw backward point of each row (the earliest bound before it is rounded to the crew's / both calendars'
    // finish), which `alap_replace_forward` needs for a row with no work.
    let mut points: Vec<Option<Dt>> = vec![None; a.rd.len()];
    for (j, row) in a.rd.iter().enumerate() {
        if skip.get(j).copied().unwrap_or(false) {
            continue;
        }
        let Some(work) = row.work else { continue };
        let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        let mut finish: Option<Dt> = None;
        for &cap in finish_caps {
            // Rdfwd10 (the 25.12 release probe r2-alap-rd-soa-succ c1 / c2, Fixed Units/Time, FS into a Start On Or After successor at Mon
            // 3 May 10:00; a reference case, a reference case / A4): a not-started row with work ends at its crew's last finish before the
            // activity calendar's last finish before the cap, the form the late dates take (`common_finish` in
            // `backward_windows`), not at the last time both calendars work. c1 (activity Mon-Fri 08-17, crew every day 10-18):
            // the row ends Sun 2 May 18:00, starts 11:00 and then moves forward to the first time both work, Mon 3 May 10:00 to
            // 17:00 (the standard early dates), where both_finish put it back on Fri 30 Apr 10:00-17:00; c2 (crew Tue-Sat 08-16): Sat 1 May
            // 08:00 forward to Tue 4 May 08:00-16:00.
            let f = if a.status == Status::NotStarted && work > 0 && (row.data_date_length || row.common) { rc.prev_finish(ac.prev_finish(cap)?)? }
                else if row.data_date_length || row.common { both_finish(rc, ac, cap)? } else { rc.prev_finish(cap)? };
            finish = Some(finish.map_or(f, |g| g.min(f)));
        }
        for &cap in converted {
            let f = rc.prev_finish(cap)?;
            finish = Some(finish.map_or(f, |g| g.min(f)));
        }
        let Some(finish) = finish else { continue };
        points[j] = finish_caps.iter().chain(converted.iter()).copied().min();
        let start = if work == 0 { finish } else { rc.start(rc.pos(finish)? - work)? };
        assignments[j] = Some((start, finish));
        let activity_start = if row.lag > 0 { rc.start(rc.pos(start)? - row.lag)? } else { start };
        span = Some(span.map_or((activity_start, finish), |(s0, f0)| (s0.min(activity_start), f0.max(finish))));
    }
    // Sun 25 Oct 00:00): every assignment with units and no lag starts at the activity's start, the earliest of the rows' latest
    // starts (Fri 23 Oct 08:00, R2 which cannot work the weekend), at its crew's first working time from it, and works forward:
    // R1 Fri 08:00 to Sat 00:00, where SAM ended each row at the cap (R1 Sat 08:00 to Sun 00:00, the activity one day long
    // past the standard). a reference case (cap Mon 26 Oct 16:00: R1 00:00-16:00, R2 07:00-16:00) comes out as before. The 25.12 release cx25 + fuzzin +
    // lev-all (evidence run10-trace3 scan7.py, every Not Started ALAP Resource Dependent activity with two or more assignments
    // with units and no lag): 9 of 9 start every such assignment at its crew's first working time from the earliest start; SAM
    // matched 8 and a reference case is the ninth.
    if a.status == Status::NotStarted {
        let live: Vec<usize> = a.rd.iter().enumerate()
.filter(|(j, row)| row.lag == 0 && row.work.is_some_and(|w| w > 0) && assignments[*j].is_some() && !skip.get(*j).copied().unwrap_or(false))
.map(|(j, _)| j)
.collect();
        if live.len() >= 2 {
            let s0 = live.iter().filter_map(|&j| assignments[j].map(|(s, _)| s)).min();
            if let Some(s0) = s0 {
                let mut moved = assignments.clone();
                let mut ok = true;
                for &j in &live {
                    let row = &a.rd[j];
                    let (Some(work), Some(ci)) = (row.work, row.cal) else { ok = false; break };
                    let rc = &m.cals[ci];
                    let Ok(start) = rc.next_start(s0) else { ok = false; break };
                    let Ok(pos) = rc.pos(start) else { ok = false; break };
                    let Ok(finish) = rc.finish(pos + work) else { ok = false; break };
                    moved[j] = Some((start, finish));
                }
                if ok {
                    assignments = moved;
                    span = None;
                    for (j, row) in a.rd.iter().enumerate() {
                        let Some((start, finish)) = assignments[j] else { continue };
                        let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                        let activity_start = if row.lag > 0 { rc.start(rc.pos(start)? - row.lag)? } else { start };
                        span = Some(span.map_or((activity_start, finish), |(s1, f1)| (s1.min(activity_start), f1.max(finish))));
                    }
                }
            }
        }
    }
    Ok((assignments, span, points))
}

/// Rdalap: the unitless assignments placed by their import window beside assignments with units (`rows`,
/// `unitless_beside_units`). In the As Late As Possible placement the assignments with units alone decide and take the move;
/// the unitless ones then start at the first time both calendars work from the activity's new start, their lag later, and
/// partner to 10:00 with it; a reference case a reference case a 4 h lag, the unitless row at the activity start 10:00 before 14:00-18:00;
/// a reference case a reference case not moved, the unitless row kept at its early 08:00). All false when there is none.
/// finish (the 25.12 release fz-s4646385 ACT-0044, ALAP: RES1 no units, 24 h of lag, at Mon 10 May 08:00 = its FS successors' bound;
/// The standard behaviour left the activity where it was, Wed 5 May 08:00, where moving RES3 alone took it a day later and every successor with
/// it). The corpus model (alaptest2.py -zlag) is unchanged at 380 of 411: its unitless rows with a lag never decide.
/// work, a point) follows the move the same way. The 25.12 release probe a reference case ZZ-CPP-ALZ (crew RU, 6 units, import window Sunday,
/// a crew day off): A2's RU at Wed 16 Dec 07:00, the first time both calendars work from the activity's new start 06:00
/// (R1 10:00-18:00 less its 4 h lag); A1 not moved at all (its R1 already ended at the successor's bound from the forward
/// pass), RU kept at its early Mon 14 Dec 11:30, where SAM moved RU to the bound and started the activity at R1's 10:00
///. When every working row is such a row, none follows (the single
/// zero-work rows keep the ordinary placement). Model alaptest3.py -zw: 384 of 411 against 380, none lost.
/// Rdunits7: a not-started activity with two or more assignments with
/// units, one of them lagged (R1 160 units, R2 64 units after a 16 h lag), is not moved by As Late As Possible: The standard behaviour keeps the
/// forward placement (R1 Tue 14 Jan 12:00 - Mon 20 Jan 06:00, R2 Thu 16 Jan 13:00 - Tue 21 Jan 17:00) where SAM moved R1 to
/// Wed 15 Jan 07:00 and ended it Tue 21 Jan 01:00. Scan of the multi-row not-started ALAP activities of cx25 + fuzzin + lev-all:
/// these three files are all of the shape with a lagged units row, and no other multi-row one is lagged.
pub(super) fn lagged_units_rows(a: &Act<'_>) -> bool {
    a.status == Status::NotStarted
        && a.rd.iter().filter(|row| row.work != Some(0)).count() >= 2
        && a.rd.iter().any(|row| row.lag > 0 && row.work != Some(0))
}

pub(super) fn unitless_rows(a: &Act<'_>) -> Vec<bool> {
    let flags: Vec<bool> = a.rd.iter()
.map(|row| row.data_date_length && a.status == Status::NotStarted && row.lag == 0
            && (sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours) || row.work == Some(0)))
.collect();
    if !a.rd.iter().zip(&flags).any(|(row, z)| !*z && row.work.is_some()) {
        return vec![false; flags.len()];
    }
    flags
}

/// part in the As Late As Possible move, its point at the bound holding the activity's start its lag earlier (fz-s4646385
/// ACT-0044), but once the activity moves it sits its lag after the first time both calendars work from the new start, as
/// at the forward pass: The 25.12 release a reference case ZZ-CPP-ALZ A4, RU (2 h lag, Sunday import window): Wed 16 Dec 09:00 = 07:00 + 2 h,
/// where SAM left it at the bound's 17:30. Model alaptest3.py -zw -zwl: 385 of 411, none lost.
fn lagged_zero_row(a: &Act<'_>, row: &RdRow) -> bool {
    row.data_date_length && a.status == Status::NotStarted && row.lag > 0 && row.work == Some(0)
}

/// Rdalap: the activity start of the early placement's assignments with units (each window's start less its lag).
pub(super) fn units_start(m: &Model<'_>, a: &Act<'_>, windows: &[Option<Window>], unitless: &[bool]) -> Result<Option<Dt>> {
    let mut out: Option<Dt> = None;
    for (j, row) in a.rd.iter().enumerate() {
        let (Some((s, _)), false) = (windows.get(j).copied().flatten(), unitless.get(j).copied().unwrap_or(false)) else { continue };
        let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        let t = if row.lag > 0 { rc.start(rc.pos(s)? - row.lag)? } else { s };
        out = Some(out.map_or(t, |u| u.min(t)));
    }
    Ok(out)
}

/// Rdalap: places the unitless rows (`unitless_rows`) and the lagged rows without work (`lagged_zero_row`) from the activity's
/// new As Late As Possible start and returns the activity's span over every row (each row's start less its lag).
pub(super) fn alap_zero_rows(
    m: &Model<'_>,
    a: &Act<'_>,
    mut assignments: Vec<Option<Window>>,
    start: Dt,
    unitless: &[bool],
) -> Result<(Vec<Option<Window>>, Option<Window>)> {
    let ac = &m.cals[a.cal];
    let mut span: Option<Window> = None;
    for (j, row) in a.rd.iter().enumerate() {
        if (unitless.get(j).copied().unwrap_or(false) || (lagged_zero_row(a, row) && assignments[j].is_some()))
            && let Some(work) = row.work
        {
            let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            let from = both_start(rc, ac, start)?;
            let s = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(from)? + row.lag)?)? } else { from };
            let f = if work == 0 { s } else { rc.finish(rc.pos(s)? + work)? };
            assignments[j] = Some((s, f));
            span = Some(span.map_or((from, f), |(s0, f0)| (s0.min(from), f0.max(f))));
            continue;
        }
        if let Some((s, f)) = assignments[j] {
            let t = if row.lag > 0 {
                let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
                rc.start(rc.pos(s)? - row.lag)?
            } else { s };
            span = Some(span.map_or((t, f), |(s0, f0)| (s0.min(t), f0.max(f))));
        }
    }
    Ok((assignments, span))
}

/// Rdqty: an As Late As Possible Fixed Units/Time
/// activity's driving assignments, placed backward from the successors, are placed again forward from their start moved to the
/// first time both calendars work (the Sunday 26 Apr 08:00 the backward pass found for a Mon-Sat activity and a seven-day crew
/// became Mon 27 Apr 08:00, working its 56 h to Fri 1 May 16:00, where the backward window ended Thu 30 Apr 16:00).
pub(super) fn alap_replace_forward(
    m: &Model<'_>,
    a: &Act<'_>,
    assignments: Vec<Option<Window>>,
    span: Option<Window>,
    points: &[Option<Dt>],
) -> Result<(Vec<Option<Window>>, Option<Window>)> {
    // the successors starts (less its lag), and EVERY assignment works forward from the first time both calendars work after
    // a reference case a reference case: R3 back to Tue 14 Apr 11:30 sets the start, R2, its Tuesday off, Wed 15 Apr 07:00 to Tue 21 Apr
    // 12:00, where SAM ended R2 at the successor's 22 Apr 08:00).
    if a.status == Status::InProgress {
        let ac = &m.cals[a.cal];
        let mut from: Option<Dt> = None;
        for (j, row) in a.rd.iter().enumerate() {
            let (Some(_), Some((start, _))) = (row.work, assignments[j]) else { continue };
            let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            let t = if row.lag > 0 { rc.start(rc.pos(start)? - row.lag)? } else { start };
            from = Some(from.map_or(t, |f| f.min(t)));
        }
        let Some(from) = from else { return Ok((assignments, span)) };
        let mut out = assignments;
        let mut placed: Option<Window> = None;
        for (j, row) in a.rd.iter().enumerate() {
            let (Some(work), Some(_)) = (row.work, out[j]) else { continue };
            let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            let s0 = both_start(rc, ac, from)?;
            let s = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(s0)? + row.lag)?)? } else { s0 };
            let f = if work == 0 { s } else { rc.finish(rc.pos(s)? + work)? };
            out[j] = Some((s, f));
            placed = Some(placed.map_or((s0, f), |(p0, p1)| (p0.min(s0), p1.max(f))));
        }
        return Ok((out, placed.or(span)));
    }
    if a.status != Status::NotStarted {
        return Ok((assignments, span));
    }
    let ac = &m.cals[a.cal];
    let mut out = assignments;
    let mut moved = false;
    // with work; a row moved forward starts from the first time both calendars work after THAT start, not after its own
    // backward start (the 25.12 release a reference case a reference case, FS into a finish milestone Mon 20 Jul 10:30: R1 Mon-Fri crew placed back
    // to Tue 14 Jul 16:30, R3's seven-day crew back to Sat 18 Jul 06:30 on a Mon-Fri activity: R3 Tue 14 Jul 16:30 to Fri
    // 17 Jul 08:30, where SAM moved it to Mon 20 Jul 07:00 - Wed 22 Jul 11:00, past the successor, and the project's driving
    // path went blank). A single row starts from its own backward start as before. Model alaptest2.py -sall (P2-Fr -zk2):
    // 380 of 411 not-started RD ALAP activities against 379, none lost.
    let mut from: Option<Dt> = None;
    for (j, row) in a.rd.iter().enumerate() {
        let (Some(work), Some((start, _))) = (row.work, out[j]) else { continue };
        if work == 0 {
            continue;
        }
        let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        let t = if row.lag > 0 { rc.start(rc.pos(start)? - row.lag)? } else { start };
        from = Some(from.map_or(t, |f| f.min(t)));
    }
    let all_zero = a.rd.iter().all(|row| row.work.is_none_or(|w| w == 0));
    for (j, row) in a.rd.iter().enumerate() {
        let (Some(work), Some((start, _)), true, true) = (row.work, out[j], row.data_date_length && !row.window, row.lag == 0) else { continue };
        let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
        // R10 rdfwd: an activity whose every row has no work starts at the crew's next start from its backward POINT `p` (the
        // bound before it is rounded back to a crew finish): on the crew's own day of `p` both calendars must work, so it is the
        // next time both do from `p` (a reference case Tue 29 Dec -> Wed 30, a reference case, a reference case, a reference case: activity
        // calendar off that day; a reference case, a reference case, a reference case: activity calendar opens at 09:00); when the crew's
        // next start is on a LATER day than `p` it stands even where the activity calendar is off then (a reference case: Sat 10
        // Oct, crew Mon-Thu, Mon 12 Oct 08:00; a reference case: SS lag back over the off day to Tue 21 Apr 22:00, crew Wed 22 Apr
        // 08:00). Scored over the 46 single-crew zero-work ALAP RD activities of the corpus with the standard successor dates:
        // 45 right, the other (A1360) right with the lag counted on the activity calendar; evidence run10-rdfwd/run2.py.
        let s = if work == 0 && all_zero {
            match points.get(j).copied().flatten() {
                Some(p) => {
                    let on_crew = rc.next_start(p)?;
                    if on_crew.date() == p.date() { both_start(rc, ac, p)? } else { on_crew }
                }
                None => rc.next_start(start)?,
            }
        } else { both_start(rc, ac, start)? };
        // Only where the backward start is not already a time both calendars work.
        if s == start {
            continue;
        }
        let s = match from {
            Some(f) if work > 0 => both_start(rc, ac, f)?,
            _ => s,
        };
        let f = if work == 0 { s } else { rc.finish(rc.pos(s)? + work)? };
        out[j] = Some((s, f));
        moved = true;
    }
    if !moved {
        return Ok((out, span));
    }
    // bare windows started a reference case ZZ-CPP-ALZ A1 at R1's 10:00 instead of 06:00 once another row moved.
    let mut span: Option<Window> = None;
    for (j, row) in a.rd.iter().enumerate() {
        let Some((s, f)) = out[j] else { continue };
        let t = if row.lag > 0 {
            let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
            rc.start(rc.pos(s)? - row.lag)?
        } else { s };
        span = Some(span.map_or((t, f), |(s0, f0)| (s0.min(t), f0.max(f))));
    }
    Ok((out, span))
}

/// The standard planned Units/Time of an In Progress activity's assignment: its planned units over its resource
/// calendar's working time between the activity's Planned dates as the standard behaviour sets them from the actual start (the
/// next working time of the activity calendar, plus the Planned Duration there; `calendar::started_planned_dates`
/// in the export). Run 7 calcfix2, the 25.12 release development receipts, 2 of 2 started Resource Dependent
/// to Mon 22 Mar 17:00 = 1.05263157894737; -01 A1080 (reopened by its Expected Finish), 24 over 28 from
/// Tue 5 Jan 08:00 to Thu 7 Jan 17:00 = 0.857142857142857, where the file's rate was 1. A Completed
/// activity's, and one whose input carries other Planned dates, are unverified (no receipt).
fn started_planned_rate(m: &Model<'_>, a: &Act<'_>, row: &RdRow) -> Result<Option<String>> {
    // hds-shift-target, -no-shift, -not-leveled and -shift-rates, A1010 completed Mon 1 Mar 08:00 to Tue 2 Mar 17:00 on a five-day
    // 08:00-17:00 calendar, crew on a six-day 07:00-17:00 one: 16 planned units over the crew's 17 h, 0.941176470588235; the
    let completed_elsewhere = a.status == Status::Completed && row.cal.is_some_and(|c| c != a.cal);
    let (true, Some(actual), Some(rc)) = (a.status == Status::InProgress || completed_elsewhere, a.actual_start, row.cal) else {
        return Ok(None);
    };
    let (ac, rc) = (&m.cals[a.cal], &m.cals[rc]);
    let start = ac.next_start(actual)?;
    let finish = ac.add(start, a.original)?;
    let mut minutes = rc.pos(finish)? - rc.pos(start)?;
    // planned units: The 0.87 release5 = 28 over 32 h, SAM 0.5 over 56 h): an In Progress assignment's lag is not worked, so its planned
    // Units/Time is its planned units over the crew's working time of the window after the lag. The 25.12 release fuzz captures (every In
    // Progress Resource Dependent row with a lag and planned units, 12 rows): the window less the lag in 10 of 10 where the rate
    // follows the window (fz-s4376650 A0003 RES2 and RES4 0.181818181818182 = 40 / 220, fz-s6809816 A1020 80 / 60, fz-s4646385
    // RES3 4, fz-s2169792 A1370 RES1 0.25 and X61 1.25, fz-s1190647 A1050, fz-s3015535 A1020 RES2, fz-s7562179 A1050); fz-s6888099
    // A1010 and fz-s5810578 A1030 (an Expected Finish beside) keep another cause.
    if a.status == Status::InProgress {
        // The file's whole lag, not what `started_lags` leaves of it at the data date.
        minutes -= row.assignment.lag_hours.as_deref()
.and_then(|text| sam_domain::schedule::Hours::parse(text).ok())
.map_or(0, |h| i64::from(h.minutes()));
    }
    if minutes <= 0 {
        return Ok(None);
    }
    crate::resources::rate_per_minutes(&row.assignment.planned_units_hours, minutes)
.map(Some)
.map_err(|e| format!("Activity {}, resource {}: {e}", a.id, row.assignment.resource_id))
}

/// Rdqty: the working minutes of the resource calendar in the window the standard behaviour derives an assignment's
/// Units/Time over at import (the same window `data_date_lengths` places: the first time the resource works at or after the
/// assignment's Planned Start to the Planned Start plus the activity's remaining duration on its own calendar, less the lag).
/// None when the file gives no Planned Start (the window then follows the placement). A not-started assignment keeps that
/// Units/Time through Schedule, so its units are the Units/Time over the placed working time.
/// Run8-lev: a not-started activity's NON-driving assignment with a lag that leaves it no working time in its import window
/// (its Planned Start, or the data date, across the activity's remaining duration on the activity calendar, counted on its
/// resource calendar, less the lag), in a project whose Link Budget and At Completion is on (the import holds no remaining
/// Units/Time apart, commands `resource_copy`): The 25.12 release gives it no units, a point at the activity's start plus its lag, and
/// no leveling demand. fz-s7720473 A1240 RES4LABOR (Drive Activity Dates off, lag 24 h on a 4 h activity, 8 units at 2): 0 units
/// at Mon 19 Apr 13:00, the activity left at 16 Apr 13:00 by Level although RES4 is over its 1/h there, where SAM worked the
/// 8 units 13:00-17:00 and delayed the activity to 27 May for them.
pub(super) fn nondriving_lag_fills(m: &Model<'_>, a: &Act<'_>, row: &RdRow) -> Result<bool> {
    // Only a row the file gives no Planned Start (the standard export of fz-s9748898, Link off, holds A2380 RES3's planned point and
    // keeps its 36 remaining units: measure E3, fuzz list).
    if a.status != Status::NotStarted || row.window || row.assignment.drives_activity || row.lag <= 0
        || row.assignment.remaining_units_per_hour.is_some() || row.assignment.planned_start.is_some()
        || sam_domain::assignments::zero_hours(&row.assignment.remaining_units_hours)
    {
        return Ok(false);
    }
    let Some(c) = row.cal else { return Ok(false) };
    let from = m.windows[a.project].data_date;
    let ac = &m.cals[a.cal];
    let rc = &m.cals[c];
    let end = ac.finish(ac.pos(from)? + a.remaining)?;
    Ok(rc.pos(end)? - rc.pos(from)? - row.lag <= 0)
}

fn import_window_minutes(m: &Model<'_>, a: &Act<'_>, row: &RdRow) -> Result<Option<i64>> {
    if row.assignment.planned_start.is_none() {
        return Ok(None);
    }
    import_window_minutes_dd(m, a, row)
}

/// start, 8 h of duration, 24 h lag, a file with no Planned Start): the import window starts at the data date when the file gives
/// no Planned Start, as `data_date_lengths` counts it. Used by the Expected Finish placement that is not used (`expected_passed_*`):
/// SAM left such a row unplaced there (None), so the activity lost its remaining duration (release 24 h = the lag, units zeroed; SAM 0).
/// The rate / units branches of `annotate` keep the plain form (fz-s1547402 A1080 matched its planned units with it).
fn import_window_minutes_dd(m: &Model<'_>, a: &Act<'_>, row: &RdRow) -> Result<Option<i64>> {
    let from = row.assignment.planned_start.as_deref().and_then(|text| Dt::parse_from_str(text, "%Y-%m-%d %H:%M").ok())
.unwrap_or(m.windows[a.project].data_date);
    let ac = &m.cals[a.cal];
    let rc = &m.cals[row.cal.ok_or("Missing driving resource calendar")?];
    let end = ac.finish(ac.pos(from)? + a.remaining)?;
    Ok(Some((rc.pos(end)? - rc.pos(from)? - row.lag).max(0)))
}

/// Each driver has its own dates. A nondriving assignment takes the activity
/// envelope, using the working time on its resource calendar for its rate.
pub(super) fn annotate(m: &Model<'_>, d: &Dates, i: usize, values: &mut BTreeMap<String, String>) -> Result<()> {
    let a = &m.acts[i];
    if a.rd.is_empty() {
        return Ok(());
    }
    let mut allocations = Vec::new();
    let mut late_windows = Vec::new();
    let mut projected = false;
    let mut minute_late = false;
    // Started assignments without remaining units placed below: they do not move the activity's remaining span.
    let mut spent_rows: Vec<usize> = Vec::new();
    for (j, row) in a.rd.iter().enumerate() {
        let assignment = &row.assignment;
        let mut start = String::new();
        let mut finish = String::new();
        let mut remaining_rate = "0".to_owned();
        let mut units_scale: Option<[i64; 2]> = None;
        if a.status != Status::Completed && !sam_domain::assignments::zero_hours(&assignment.remaining_units_hours) {
            let early = d.rd_early.get(&i).and_then(|windows| windows[j]);
            let late = d.rd_late.get(&i).and_then(|windows| windows[j]);
            let (early, late, minutes) = if let Some(work) = row.work {
                remaining_rate = row.rate.clone().ok_or("Missing driving assignment rate")?;
                // An import window with no working time on the resource calendar leaves the assignment no units, its
                // duration; the dates are already the same).
                if row.data_date_length && work == 0 && a.status == Status::NotStarted {
                    units_scale = Some([0, 1]);
                }
                (early.ok_or("Missing driving assignment early dates")?, late.ok_or("Missing driving assignment late dates")?, work)
            } else {
                projected = true;
                let cal = &m.cals[row.cal.ok_or("Missing resource calendar")?];
                let activity_early = d.es[i].zip(d.ef[i]).ok_or("Missing remaining activity dates")?;
                // Nightlev: a Not Started activity's NON-driving assignment (the standard Drive Activity Dates off) with
                // remaining units at a Units/Time of its own, beside the driving assignments that place the activity, works its
                // units at that rate on its resource calendar from the activity's start plus its lag, as a driving one does; it
                // sets no activity date. The 25.12 release fuzz captures: with Link Budget off 29 of 30
                // such assignments keep their rate and that length; fz-s9748898 A1570 RES3 (41.5 units at 2 an hour, 8 h lag,
                // driving RES4 beside it): to (20.75 h) at 2, where SAM spread it over the activity at
                // 0.927. With Link Budget on its rate is the import window's (commands resource_copy `rd_import_window`).
                let nondriving_zero = !d.rd_expected.contains_key(&i) && nondriving_lag_fills(m, a, row)?;
                if nondriving_zero {
                    units_scale = Some([0, 1]);
                }
                // Run8-lev2: a started Fixed Units or
                // Fixed Units/Time activity's non-driving assignment keeps its Units/Time too and works its remaining units at that rate
                // on its resource calendar from the first common working time (RES3 1/h, 40 units: Wed 14 Jul 07:00 to Mon 19 Jul 11:00
                // on its 6x9 week), where SAM spread them over the activity's span at 5/3 an hour.
                let started_fixed = a.status == Status::InProgress && (row.fixed_rate || !row.import_rate);
                let own_length = if (a.status == Status::NotStarted && !row.window || started_fixed) && !assignment.drives_activity && !d.rd_expected.contains_key(&i)
                    && !nondriving_zero
                {
                    row.rate.as_deref().filter(|r| crate::resources::wide_decimal(r).is_ok_and(|(n, _)| n > 0))
.map(|r| minutes_of(&assignment.remaining_units_hours, r)).transpose()?.filter(|w| *w > 0)
                } else {
                    None
                };
                // not-started activity placed by its Expected Finish each assignment works from the first common working time
                // 08:00-16:00 crew ends Wed 30 Dec 16:00 where the activity and its other crew end 17:30; models mfef.py efL and
                // msef.py, which every activity SAM already matched there fits).
                let early = match early {
                    Some(own) => own,
                    // assignments with units on such activities, against 79 for the activity's own window).
                    None if a.status != Status::Completed && d.rd_expected.contains_key(&i) => {
                        let s = match d.rd_expected.get(&i).and_then(|rows| rows.iter().find(|r| r.3 == j).map(|r| (rows, r.0))) {
                            Some((rows, rc_index)) => expected_row_start(m, a, rows, rc_index, activity_early.0)?,
                            None => both_start(cal, &m.cals[a.cal], activity_early.0)?,
                        };
                        // Calc r8: a not-started one's lag from `lag_anchor`.
                        let anchor = if a.status == Status::NotStarted { lag_anchor(cal, s, Some(activity_early.0))? } else { s };
                        let s = if row.lag > 0 { cal.next_start(cal.finish(cal.pos(anchor)? + row.lag)?)? } else { s };
                        // Trace7 (measure trace7-fix, a reference case R3 beside the row `expected_lengths` extended past the Expected
                        // Finish): an In Progress row ends at its own length, not at the activity's later end.
                        let own_end = if a.status == Status::InProgress {
                            d.rd_expected.get(&i).and_then(|rows| rows.iter().find(|r| r.3 == j))
.map(|&(_, length, _, _)| cal.finish(cal.pos(s)? + length)).transpose()?
                        } else {
                            None
                        };
                        let f = cal.prev_finish(activity_early.1)?.max(s);
                        (s, own_end.map_or(f, |o| f.min(o).max(s)))
                    }
                    None if own_length.is_some() => {
                        let s = both_start(cal, &m.cals[a.cal], activity_early.0)?;
                        let s = if row.lag > 0 { cal.next_start(cal.finish(cal.pos(s)? + row.lag)?)? } else { s };
                        (s, cal.finish(cal.pos(s)? + own_length.unwrap_or(0))?)
                    }
                    // Run8-lev (`nondriving_lag_fills`): a point at the activity's start plus its lag.
                    None if nondriving_zero => {
                        let s = both_start(cal, &m.cals[a.cal], activity_early.0)?;
                        let s = cal.next_start(cal.finish(cal.pos(s)? + row.lag)?)?;
                        (s, s)
                    }
                    None => activity_early,
                };
                // Fix round: on a not-started activity placed by its Expected Finish each assignment's late finish is its own
                // every not-started RD activity with an Expected Finish in use: 359 of 359 assignment late finishes, 48 of them
                // before the activity's; a reference case a reference case R1 Wed 30 Dec 16:00, SAM 17:30).
                let late = match late {
                    Some(own) => own,
                    // Run8-lev: the point sits at the activity's late finish (fz-s7720473 A1240 RES4 Tue both).
                    None if nondriving_zero => {
                        let lf = d.lf[i].ok_or("Missing late activity dates")?;
                        (lf, lf)
                    }
                    None if a.status != Status::Completed && d.rd_expected.contains_key(&i) => {
                        // Calc r8: and its late start is that finish less its own remaining working time (the length of its early
                        // row with units on an activity placed by its Expected Finish): 137 of 140 In Progress rows and every one of the
                        // about 340 not-started ones; a reference case a reference case R2 (79 h) late Fri 18 Sep 08:00 to Tue 29 Sep 17:00 beside the
                        // activity's late start Wed 16 Sep 08:00, which SAM wrote on the row (about 60 rows SAM differed on).
                        let (ls, lf) = d.ls[i].zip(d.lf[i]).ok_or("Missing late activity dates")?;
                        let finish = cal.prev_finish(lf)?.max(ls);
                        let length = cal.pos(early.1)? - cal.pos(early.0)?;
                        let start = if length > 0 { cal.start(cal.pos(finish)? - length)? } else { finish };
                        (start, finish)
                    }
                    None => d.ls[i].zip(d.lf[i]).ok_or("Missing late activity dates")?,
                };
                // calendar, RES4 28 units at 2 an hour, RES2 4 units at 0.5): a driving assignment with no lag works its units at
                // its own Units/Time on its crew calendar, past the activity's remaining dates when that is longer: RES4 Thu 23 Dec
                // 08:00 to Fri 24 Dec 15:00 (14 h), late Sun 20 Feb 10:00 to Mon 21 Feb 17:00, where SAM squeezed it into the
                // activity's 8 h window (RES2, 8 h, matches). The 25.12 release cx25 + fuzzin + lev-all (evidence run10-trace3 scan8.py, every
                // In Progress Resource Dependent row with units and no lag, 1,100 rows, every duration type): the row's length is its
                // units over its Units/Time in all of them where and its window differ (A1850 is the only one SAM missed in a Fixed
                // Duration and Units/Time activity; the longer-than-window rows of the other types already match).
                let (early, late) = if a.status == Status::InProgress && row.window && row.fixed_duration_rate && row.lag == 0 && assignment.drives_activity
                    && let Some(rate) = assignment.remaining_units_per_hour.clone().or_else(|| assignment.fixed_units_per_hour.clone())
                    && let Ok(own) = minutes_of(&assignment.remaining_units_hours, &rate)
                    && own > 0
                    && own > cal.pos(early.1)? - cal.pos(early.0)?
                {
                    let finish = cal.finish(cal.pos(early.0)? + own)?;
                    let late_start = cal.start(cal.pos(late.1)? - own)?;
                    ((early.0, finish), (late_start.min(late.0), late.1))
                } else {
                    (early, late)
                };
                let minutes = cal.pos(early.1)? - cal.pos(early.0)?;
                // No working time of its calendar inside the activity's remaining dates: the assignment keeps its own
                // Units/Time instead of Schedule refusing a rate over 0 minutes (24 public corpus files, xercorpus /
                // xerformat3: a reference case, an In Progress Fixed Units/Time activity placed by its Expected Finish).
                remaining_rate = if minutes == 0 {
                    row.rate.clone().unwrap_or_else(|| "0".into())
                } else {
                    crate::resources::rate_per_minutes(&assignment.remaining_units_hours, minutes)
.map_err(|e| format!("Activity {}, resource {}: {e}", a.id, assignment.resource_id))?
                };
                // The non-driving assignment placed by its own length keeps its Units/Time text (above).
                if own_length.is_some() && let Some(rate) = row.rate.clone() {
                    remaining_rate = rate;
                }
                // Rdqty: a not-started assignment's Units/Time is the units over the import
                // window (`import_window_minutes`), kept through Schedule, and its units are that Units/Time over the placed
                // working time. No working time in the import window: no units, the file's Units/Time kept.
                if a.status == Status::NotStarted && row.window && row.import_rate && minutes > 0 && a.has(constraints::Cstr::AsLateAsPossible).is_none() {
                    let imp = import_window_minutes(m, a, row)?;
                    // Run10 gridunits (the 25.12 release grid tg4, 40 of 40 Expected Finish rows; fuzzin fz-s9504019 A1170 R3 / R4 / R5, fz-s7322688
                    // A2140): a Not Started Fixed Duration and Units/Time (DT_FixedDrtn) activity moved by an Expected Finish whose rows carry no
                    // Planned Start takes the import window from the data date (as `data_date_lengths` does): The standard Units/Time is the units over
                    // that window (40 units, 24 h of window after a 16 h lag: 1.6667; 40 units over a 4x10 crew's 18 h: 2.2222) and the units
                    // are that rate over the placed hours (217.78 = 2.2222 x 98; 80 = 1.6667 x 48), where SAM kept the units. rule-eval (cx25 +
                    // fuzzin + lev-all, Not Started rows with an Expected Finish in use and no Planned Start, Fixed Duration and Units/Time only):
                    // remaining Units/Time right on every such row, 4 fixes, 0 breaks (the other duration types stay as they were: 3 breaks).
                    let imp = match imp {
                        None if row.fixed_duration_rate && a.expect_used && a.expect.is_some() => import_window_minutes_dd(m, a, row)?,
                        other => other,
                    };
                    match imp {
                        Some(0) => {
                            units_scale = Some([0, 1]);
                            if let Some(rate) = assignment.remaining_units_per_hour.clone().or_else(|| assignment.fixed_units_per_hour.clone()) {
                                remaining_rate = rate;
                            }
                        }
                        Some(window) => {
                            remaining_rate = crate::resources::rate_per_minutes(&assignment.remaining_units_hours, window)
.map_err(|e| format!("Activity {}, resource {}: {e}", a.id, assignment.resource_id))?;
                            if window != minutes {
                                units_scale = Some([minutes, window]);
                            }
                        }
                        None => {}
                    }
                }
                // efrate.py: 117 of 117 such assignments keep their Units/Time, 74 of them with new units, none keeps the units
                // at a new rate; a reference case a reference case R2: 1 an hour over 51.5 h to the Expected Finish = 51.5 units, SAM kept 27 at
                // 0.524271844660194; a reference case a reference case R1 2 an hour, 160 units, SAM 4 at 0.05).
                // cx25 + fuzzin + lev-all: the remaining Units/Time is the file's on 17 of 17, 3 fixes, 0 breaks; a reference case X6, 16 units
                // at 1 an hour, Expected Finish Fri 11 Dec 17:00: 40 h and 40 units at 1, SAM 16 units over the 40 h, 0.4): the same
                // rule for it, no lag.
                if a.status == Status::InProgress && row.window && (row.fixed_rate || (row.fixed_duration_rate && row.lag == 0)) && minutes > 0
                    && let Some(rate) = assignment.remaining_units_per_hour.clone().or_else(|| assignment.fixed_units_per_hour.clone())
                    && let Ok(own) = minutes_of(&assignment.remaining_units_hours, &rate)
                    && own > 0
                {
                    remaining_rate = rate;
                    units_scale = (own != minutes).then_some([minutes, own]);
                }
                (early, late, minutes)
            };
            start = opt_format(Some(early.0)).unwrap_or_default();
            finish = opt_format(Some(early.1)).unwrap_or_default();
            // Work in minutes has its late window too, its whole hours rounded down in `work_hours` as the Task Dependent
            // windows do (resources.rs): The 25.12 release wrote the late window of a reference case's crew
            if minutes >= 0 {
                late_windows.push(ResourceLateWindow {
                    resource_id: assignment.resource_id.clone(),
                    work_hours: u32::try_from(minutes / 60).map_err(|_| "Late assignment window exceeds the working-time range")?,
                    late_start: opt_format(Some(late.0)).unwrap_or_default(),
                    late_finish: opt_format(Some(late.1)).unwrap_or_default(),
                });
            } else {
                minute_late = true;
            }
        } else if a.status == Status::NotStarted && !assignment.drives_activity && let (Some(t), Some(c)) = (d.es[i], row.cal) {
            // Calc r8: a NON-driving one (Drive Activity Dates off) is a point at its activity's early start plus its lag on its
            // resource calendar, at its crew's next working time, its Units/Time kept; it moves no activity date. The 25.12 release fuzz
            // (every not-started such row, 9 of 9, all left blank by SAM): fz-s1433653 A1180 RES1LABOR (16 h lag, activity from Fri
            // 10 Sep 09:00): Tue 14 Sep 09:00 at 0.5; fz-s9504019 A1200 RES5LABOR; fz-s7322688 A1540 RES3LABOR (no lag) Mon 12 Jul
            // 08:00, the activity's start.
            let rc = &m.cals[c];
            let s = if row.lag > 0 { rc.next_start(rc.finish(rc.pos(t)? + row.lag)?)? } else { rc.next_start(t)? };
            start = opt_format(Some(s)).unwrap_or_default();
            finish = start.clone();
            if let Some(rate) = row.rate.clone() {
                remaining_rate = rate;
            }
        } else if a.status == Status::NotStarted && assignment.drives_activity && (!row.window || row.lag > 0 || a.remaining == 0) {
            // A Not Started driving assignment with no remaining units keeps its Units/Time and sits where its lag ends (its
            // activity's start with none): The 25.12 release fuzz fz-s1433653 A1110 and A1120 (restart = reend = the lag's end, Units/Time
            // An activity placed by its own duration (every assignment without units, `window`) puts each assignment at its
            // activity's start plus its lag on its resource calendar (the 25.12 release fuzz fz-s4197739 A1090: 15 h from Thu 27 May 11:30,
            // lags 16 h and 8 h: restart = reend = Mon 31 May 11:30 and Fri 28 May 12:30, Units/Time 0.5 and 1 kept). Calcres calcA.
            let import_window = if row.window && row.fixed_rate { import_window_minutes(m, a, row)?.filter(|w| *w > 0) } else { None };
            let at = d.rd_early.get(&i).and_then(|windows| windows[j]).or_else(|| match (d.es[i], row.cal) {
                (Some(t), Some(c)) if row.window && row.lag > 0 => {
                    let rc = &m.cals[c];
                    rc.pos(t).and_then(|p| rc.finish(p + row.lag)).and_then(|f| rc.next_start(f)).ok().map(|s| {
                        // Fixed Units/Time: from the lag's end for the import window's working time on the resource calendar
                        // ends at 10:00 where the activity's finish is later); a window with none leaves a point.
                        let end = import_window.and_then(|w| rc.finish(rc.pos(s).ok()? + w).ok()).unwrap_or(s);
                        (s, end)
                    })
                }
                (Some(t), _) => Some((t, t)),
                _ => None,
            });
            if let Some(window) = at {
                start = opt_format(Some(window.0)).unwrap_or_default();
                finish = opt_format(Some(window.1)).unwrap_or_default();
                if let Some(rate) = row.rate.clone() {
                    remaining_rate = rate;
                }
                // Units 0 over an import window with working time are Units/Time 0 in the 25.12 release (Fixed Units/Time, the
                // lagged rows of the corpus cases that write 0); a window with none (the lag as long as the activity) or no Planned
                // Start to open one keeps the file's rate. Measured calcA rm-a23: 36 cells fixed, 0 new on 94 corpus cases.
                if row.window && row.fixed_rate && matches!(import_window_minutes(m, a, row)?, Some(w) if w > 0) {
                    remaining_rate = "0".into();
                }
                // finish bound, or with a start-side bound the late finish of the assignments with units); SAM wrote none. The standard behaviour
                // 25.12 writes them: a reference case a reference case R2 (no units, 16 h lag) Thu 3 Dec 17:00, a reference case a reference case R4 7 Jan
                // corpus files had both late dates blank).
                if let (Some(late), Some(c)) = (d.rd_late.get(&i).and_then(|windows| windows[j]), row.cal) {
                    let minutes = m.cals[c].pos(window.1)? - m.cals[c].pos(window.0)?;
                    if minutes >= 0 {
                        late_windows.push(ResourceLateWindow {
                            resource_id: assignment.resource_id.clone(),
                            work_hours: u32::try_from(minutes / 60).map_err(|_| "Late assignment window exceeds the working-time range")?,
                            late_start: opt_format(Some(late.0)).unwrap_or_default(),
                            late_finish: opt_format(Some(late.1)).unwrap_or_default(),
                        });
                    }
                } else if let (None, Some(lf), Some(c), true) = (d.rd_late.get(&i).and_then(|windows| windows[j]), d.lf[i], row.cal,
                    a.status == Status::NotStarted && row.lag > 0 && row.work.is_none())
                {
                    // Rdfwd9 (r12): a not-started lagged unworked assignment of a window-placed activity (Fixed Duration and Units /
                    // Units/Time; `backward_windows` places no window for it) is a point at the activity's late finish in the 25.12 release:
                    // 72 of 72 not-started zero-unit lagged rows of the fuzz exports (evidence run12-rdfwd9 t/scan7.py); SAM wrote
                    // both late dates blank on 5 (fz-s1433653 A1180...).
                    let minutes = m.cals[c].pos(window.1)? - m.cals[c].pos(window.0)?;
                    if minutes >= 0 {
                        late_windows.push(ResourceLateWindow {
                            resource_id: assignment.resource_id.clone(),
                            work_hours: u32::try_from(minutes / 60).map_err(|_| "Late assignment window exceeds the working-time range")?,
                            late_start: opt_format(Some(lf)).unwrap_or_default(),
                            late_finish: opt_format(Some(lf)).unwrap_or_default(),
                        });
                    }
                }
            }
        } else if a.status == Status::NotStarted && assignment.drives_activity && row.window && row.lag == 0 && a.remaining > 0 && row.fixed_duration
            && let (Some(es), Some(ef), Some(c)) = (d.es[i], d.ef[i], row.cal)
        {
            // lag): The standard behaviour writes the row's restart / reend (and its remaining late dates) as the activity's own span, Mon 7 Dec 08:00 -
            // Tue 8 Dec 17:00, late Thu 7 Jan - Fri 8 Jan; SAM left the row's dates blank (no branch placed a unitless unlagged
            // window row). Corpus (evidence run10-trace5 t5scan7.py, every not-started driving row with no units and no lag in cx25 +
            // fuzzin + lev-all): the 6 Fixed Duration and Units / Units/Time rows SAM left blank (a reference case C8, fz-s7322688 A1460 / A1540
            // / A1690 x2, one more) all have dates equal to the activity's; the one it wrote already (SAM = the standard behaviour) is not changed.
            start = opt_format(Some(es)).unwrap_or_default();
            finish = opt_format(Some(ef)).unwrap_or_default();
            if let (Some(ls), Some(lf)) = (d.ls[i], d.lf[i]) {
                let minutes = m.cals[c].pos(ef)? - m.cals[c].pos(es)?;
                if minutes >= 0 {
                    late_windows.push(ResourceLateWindow {
                        resource_id: assignment.resource_id.clone(),
                        work_hours: u32::try_from(minutes / 60).map_err(|_| "Late assignment window exceeds the working-time range")?,
                        late_start: opt_format(Some(ls)).unwrap_or_default(),
                        late_finish: opt_format(Some(lf)).unwrap_or_default(),
                    });
                }
            }
        } else if row.window && a.status == Status::InProgress && d.rd_expected.contains_key(&i) {
            // RD-EF: an assignment without remaining units on an In Progress activity placed by its Expected Finish takes
            // reend 1 Feb 08:00, late 11 Jan 06:00 to 28 Jan 17:00; a reference case restart 25 Jan
            if let (Some(es), Some(ef), Some(ls), Some(lf), Some(rc)) = (d.es[i], d.ef[i], d.ls[i], d.lf[i], row.cal) {
                let rc = &m.cals[rc];
                let minutes = rc.pos(ef)? - rc.pos(es)?;
                start = opt_format(Some(es)).unwrap_or_default();
                finish = opt_format(Some(ef)).unwrap_or_default();
                if minutes >= 0 {
                    late_windows.push(ResourceLateWindow {
                        resource_id: assignment.resource_id.clone(),
                        work_hours: u32::try_from(minutes / 60).map_err(|_| "Late assignment window exceeds the working-time range")?,
                        late_start: opt_format(Some(ls)).unwrap_or_default(),
                        late_finish: opt_format(Some(lf)).unwrap_or_default(),
                    });
                } else {
                    minute_late = true;
                }
            }
        } else if a.status == Status::InProgress && assignment.actual_start.is_some() && assignment.actual_finish.is_none()
            && row.cal.is_some() && d.lf[i].is_some()
        {
            // Nightcalc: a started assignment with no remaining units on an In Progress activity; placed after the loop, from
            // the activity's remaining dates (`spent_rows` below).
            spent_rows.push(j);
        }
        let planned_rate = if let Some(rate) = started_planned_rate(m, a, row)? {
            Some(rate)
        } else if row.window {
            // Window placement: a not-started activity's planned Units/Time is the derived one (the 25.12 release wrote the
            // same value to target_qty_per_hr and remain_qty_per_hr in receipts -02 and -04); a started one keeps
            // its planned units over its original duration (unverified).
            (a.status == Status::NotStarted && remaining_rate != "0").then(|| remaining_rate.clone())
        } else if assignment.drives_activity {
            row.rate.clone()
        } else {
            None
        };
        allocations.push(ResourceCalculation {
            resource_id: assignment.resource_id.clone(),
            planned_units_per_hour: match planned_rate {
                Some(rate) => rate,
                // No Original Duration to spread over (a Fixed Units/Time activity admitted with 0, resources.rs): the
                // assignment's own Units/Time.
                None if a.original == 0 => row.rate.clone().unwrap_or_else(|| "0".into()),
                None => crate::resources::rate_per_minutes(&assignment.planned_units_hours, a.original)?,
            },
            remaining_units_per_hour: remaining_rate,
            start,
            finish,
            remaining_units_scale: units_scale,
        });
    }
    // The activity's remaining dates are its assignments' span; its early dates may start earlier, at the resource calendar's first
    // working time.
    // An In Progress activity and a common-start (Fixed Duration) one are the same: The 25.12 release hds2-shift-cal-not-leveled A1020 (In
    // Progress) early Mon 06:00, restart Mon 08:00 to Wed 13:00 (the assignment), and A1030 restart 08:00 to 17:00 beside early
    // 06:00 to 15:00 (SAM wrote the early pair as restart and reend). Level3,; unmeasured.
    let mut remaining_span = d.es[i].zip(d.ef[i]);
    // R10 rdns: a lagged not-started activity carrying an Expected Finish the project does not use (and no Mandatory Finish) writes
    // its remaining dates from its assignments too: The 25.12 release cx25 a reference case a reference case, a reference case a reference case, a reference case a reference case /
    // A1290, a reference case (Mandatory Start, crew Monday-Thursday 07:00, activity calendar 08:00, R6 4 h lag): early start Mon 10 Aug
    // 07:00, restart (the unlagged row's start) 08:00, where SAM wrote 07:00. Corpus (evidence run10-rdns scan4.py, flag N, lagged,
    // Expected Finish present, no Mandatory Finish): 5 of 6 early-before-assignments cases restart at the assignments (the sixth,
    // a reference case, a Mandatory Finish, keeps the early start); lagged activities without an Expected Finish keep restart = early.
    // R10 rdfwd2: `a.expect` is only set for a window-placed activity (and then `expect_used` is on too), so the rdns test
    // `a.expect.is_some && !a.expect_used` never held and b2 (f358894b) still wrote the early start (a reference case, a reference case
    // A1280 / A1290, a reference case, a reference case: 5 of 5 right now; scan restart_scan.py, 3,326 not-started RD activities): the Expected Finish
    // is simply held and not used (`a.expected_finish`), no finish-side constraint (Finish On / On or After / On or Before /
    // Mandatory Finish keep the early start: a reference case and a reference case, a reference case, 3 of 3), and the restart is the earliest
    // UNLAGGED row's start only (a lagged row alone keeps the early start: fz-s1433653 A1420, fz-s6888099 A1070, fz-s8330311 A1030).
    let finish_side = [Cstr::FinishOn, Cstr::FinishOnOrAfter, Cstr::FinishOnOrBefore, Cstr::MandatoryFinish].iter().any(|c| a.has(*c).is_some());
    let ef_unused_lagged = a.status == Status::NotStarted && a.expected_finish && !a.expect_used && !finish_side;
    if a.rd.iter().any(|row| (row.data_date_length || row.common || a.status == Status::InProgress) && !row.window)
        && (a.rd.iter().all(|row| row.lag == 0) || ef_unused_lagged)
    {
        // Run8-lev2 (lv-aca1: RES3 non-driving to Mon 19 Jul 11:00, the activity's remaining dates RES1's, 14 Jul 06:00 - 16 Jul 14:00): the
        // driving assignments span a started activity that has any; a non-driving one works its own length beyond it.
        let any_driving = a.rd.iter().any(|row| row.assignment.drives_activity);
        let spanned = || allocations.iter().enumerate()
.filter(|(j, _)| !spent_rows.contains(j) && (!any_driving || !started_fixed_nondriving(m, a, *j)))
.map(|(_, r)| r);
        // Rdip: a started zero-unit driving row that works a window (`started_zero_windows`) is part of the activity's remaining
        // span, as it is of its early span (the 25.12 release cx25 a reference case a reference case: R11 Mon 19 Oct 08:00 to Tue 20 Oct 13:00, the
        // activity's reend Tue 20 Oct 13:00 with its early finish; SAM kept reend at the units row's Sat 17 Oct 09:00; a reference case).
        let window_rows: Vec<(String, String)> = spent_rows.iter()
.filter(|j| a.rd[**j].work.is_some_and(|w| w > 0))
.filter_map(|j| d.rd_early.get(&i).and_then(|w| w[*j]))
.filter_map(|(s, f)| opt_format(Some(s)).zip(opt_format(Some(f))))
.collect();
        let lagged_span = ef_unused_lagged && a.rd.iter().any(|row| row.lag != 0);
        let unlagged_start = || allocations.iter().enumerate()
.filter(|(j, _)| !spent_rows.contains(j) && a.rd[*j].lag == 0 && a.rd[*j].work != Some(0))
.map(|(_, r)| r.start.as_str()).filter(|t| !t.is_empty()).min();
        let starts = if lagged_span { unlagged_start() } else { spanned().map(|r| r.start.as_str()).chain(window_rows.iter().map(|w| w.0.as_str())).filter(|t| !t.is_empty()).min() };
        let finishes = spanned().map(|r| r.finish.as_str()).chain(window_rows.iter().map(|w| w.1.as_str())).filter(|t| !t.is_empty()).max();
        if let (Some(start), Some(finish)) = (starts, finishes) {
            let early = d.es[i].zip(d.ef[i]);
            // Calc r8: a not-started activity whose early finish is the finish-side bound's own form at its assignments' finish
            // position on the activity calendar (`forward_windows`, nightcalc R23c) ends its remaining dates there too: The 25.12 release
            // a reference case / a reference case a reference case (rows to Thu 22 Oct 17:00, early finish Fri 23 Oct 08:00): reend Fri 08:00, as the
            // Planned Finish; ZZ-CPP-RZFG A1070 Thu 10 Dec 08:00 beside its unworked R8 at 07:00.
            let bound_form = match (a.status, early, Dt::parse_from_str(finish, "%Y-%m-%d %H:%M")) {
                (Status::NotStarted | Status::InProgress, Some((_, ef)), Ok(f)) if ef > f && m.cals[a.cal].pos(ef)? == m.cals[a.cal].pos(f)? => opt_format(Some(ef)),
                _ => None,
            };
            let finish = bound_form.as_deref().unwrap_or(finish);
            if early.is_some_and(|(es, ef)| opt_format(Some(es)).as_deref() != Some(start) || opt_format(Some(ef)).as_deref() != Some(finish)) {
                values.insert("restart_date".into(), start.to_owned());
                values.insert("reend_date".into(), finish.to_owned());
                if let (Ok(s), Ok(f)) = (Dt::parse_from_str(start, "%Y-%m-%d %H:%M"), Dt::parse_from_str(finish, "%Y-%m-%d %H:%M")) {
                    remaining_span = Some((s, f));
                }
            }
        }
    }
    // R10 rdfwd3: a not-started activity with a lagged assignment whose early start is not working time on the activity's own calendar
    // (the early start follows the crew's calendar) restarts at the activity calendar's next working time: The 25.12 release cx25 a reference case /
    // a reference case a reference case (early Mon 8 Mar 07:00 on a Mon-Thu 07:00 crew, activity calendar 08:00; restart 08:00, SAM 07:00), a reference case,
    // a reference case, a reference case / A1290, a reference case (08:00 beside early 07:00), a reference case a reference case (early Sat 10 Oct 06:00, restart
    // Mon 12 Oct 07:00, the activity calendar's next start). Corpus (evidence run10-rdfwd3 hyp1.py, all 4,000+ not-started RD activities
    // with a lag): 8 of 8 whose early start is off the activity calendar restart at its next start (rst = early where it is working:
    // 883 of 883 unchanged); the 4 rows the calendar parser cannot read are left alone. 8 fixes, 0 breaks.
    if a.status == Status::NotStarted && a.rd.iter().any(|row| row.lag != 0)
        && let Some((es, ef)) = d.es[i].zip(d.ef[i])
        && let Ok(next) = m.cals[a.cal].next_start(es)
        && next > es && next < ef
    {
        values.insert("restart_date".into(), opt_format(Some(next)).unwrap_or_default());
        values.entry("reend_date".into()).or_insert_with(|| opt_format(Some(ef)).unwrap_or_default());
        remaining_span = Some((next, remaining_span.map_or(ef, |r| r.1)));
    }
    // Nightcalc: a started assignment with no remaining units on an In Progress activity still has remaining and late dates in
    // The 25.12 release: its crew's first working time at or after the activity's remaining start to its crew's last finish at or before
    // the activity's remaining finish (a point at the start when the crew does not work inside), its lag already spent; late,
    // the same working time back from its crew's last finish at or before the activity's late finish. SAM wrote none (fm-58a1:
    // 34 rows / 136 values blank, a reference case a reference case R6 Mon 1 Feb 08:00-16:00, late Thu 11 Mar 08:00-16:00). Corpus model
    //: 29 of 34 rows
    // all four dates, 32 / 31 / 29 / 34 of 34 per date; with the lag counted 13 of 34. They do not move the activity's span.
    for &j in &spent_rows {
        let (Some((es, ef)), Some(lf), Some(c)) = (remaining_span, d.lf[i], a.rd[j].cal) else { continue };
        let rc = &m.cals[c];
        // activity's remaining start (the 25.12 release a reference case a reference case R13, 8 h lag left, activity restart Mon 3 Aug 08:00: restart
        // Tue 4 Aug 08:00, remaining late start from the 5.5 h window, SAM Mon 3 Aug 08:00 and 13.5 h).
        let lag = a.rd[j].lag;
        let s = if lag > 0 && a.rd[j].work.is_some_and(|w| w > 0) { rc.next_start(rc.finish(rc.pos(rc.next_start(es)?)? + lag)?)? } else { rc.next_start(es)? };
        let f = rc.prev_finish(ef)?.max(s);
        let minutes = rc.pos(f)? - rc.pos(s)?;
        let late_finish = rc.prev_finish(lf)?;
        let late_start = if minutes == 0 { late_finish } else { rc.start(rc.pos(late_finish)? - minutes)? };
        allocations[j].start = opt_format(Some(s)).unwrap_or_default();
        allocations[j].finish = opt_format(Some(f)).unwrap_or_default();
        late_windows.push(ResourceLateWindow {
            resource_id: a.rd[j].assignment.resource_id.clone(),
            work_hours: u32::try_from(minutes / 60).map_err(|_| "Late assignment window exceeds the working-time range")?,
            late_start: opt_format(Some(late_start)).unwrap_or_default(),
            late_finish: opt_format(Some(late_finish)).unwrap_or_default(),
        });
    }
    // agree): each assignment's Planned Start is the first time its calendar works at or after the actual start (a Monday to
    // Thursday crew's Mon 06:00 for a Friday 08:00 actual start, 06:00 for a Thursday 06:00 one; an assignment on the activity
    // calendar 08:00), the activity's the earliest of them; the Planned Finish is the actual start plus Planned Duration on the
    // activity calendar moved back to the assignments' last working finish (Mon 12:00 to 11:00 for a crew off 11:00 to 12:00); an
    // assignment's planned Units/Time spreads its planned units over its calendar's working time from its Planned Start to that
    // finish (60 units over 55 h, 1.09090909090909). The exporter writes them where the file has no Planned dates
    // (actual start Mon 18 Jan 06:00, file Planned Start 08:00 on the 06:00 four-tens crew: The standard behaviour keeps 08:00, SAM wrote 06:00
    if a.status == Status::InProgress && a.rd.iter().any(|row| row.cal.is_some_and(|c| c != a.cal))
        && let Some(actual) = a.actual_start
    {
        let ac = &m.cals[a.cal];
        // A1: an assignment whose file Planned Start
        // lies after the actual start keeps it: counts the Planned Duration from that start (Planned 06-19 07:00 to 07-10
        // 17:00 for an actual start of 06-17 07:00), not from the actual start. An assignment starting at or before the actual
        // start counts from the actual start as before (764 corpus activities, where the two are equal).
        let basis = |row: &RdRow| -> Dt {
            row.assignment.planned_start.as_deref()
.and_then(|text| Dt::parse_from_str(text, "%Y-%m-%d %H:%M").ok())
.map_or(actual, |from| from.max(actual))
        };
        // start): a standard-saved file writes a lagged assignment's Planned Start the lag after the activity's (the 25.12 release fz-s3015535
        // A1020, actual start Mon 17 May 08:00, RES2 lag 8 h Planned 16:30, RES3 lag 16 h Planned Wed 19 May 08:00: The standard behaviour kept the
        // activity's Planned 17 May 08:00 to Tue 18 May 17:00, where SAM started it at RES2's 16:30 and ended it 19 May 16:30).
        let activity_basis = a.rd.iter().map(|row| -> Result<Dt> {
            let b = basis(row);
            if row.lag == 0 {
                return Ok(b);
            }
            let rc = &m.cals[row.cal.unwrap_or(a.cal)];
            Ok(rc.start(rc.pos(b)? - row.lag)?.max(actual))
        }).collect::<Result<Vec<_>>>()?.into_iter().min().unwrap_or(actual);
        let on_activity = ac.add(ac.next_start(activity_basis)?, a.original)?;
        let mut finish: Option<Dt> = None;
        for row in &a.rd {
            let f = m.cals[row.cal.unwrap_or(a.cal)].prev_finish(on_activity)?;
            finish = Some(finish.map_or(f, |old| old.max(f)));
        }
        if let Some(computed_finish) = finish {
            // The activity starts each lagged assignment's lag before it (rdalap3, fz-s3015535 A1020 above).
            let mut activity_start: Option<Dt> = None;
            for row in &a.rd {
                let rc = &m.cals[row.cal.unwrap_or(a.cal)];
                let s = rc.next_start(basis(row))?;
                let s = if row.lag > 0 { rc.start(rc.pos(s)? - row.lag)?.max(actual) } else { s };
                activity_start = Some(activity_start.map_or(s, |t| t.min(s)));
            }
            // Planned Duration, the assignments' planned units 0 at their Units/Time, `ResourcePlanned::finish` equal to
            // `start` for the exporter): The 25.12 release a reference case a reference case (actual Sat 11 Apr 08:00, suspended, Planned Start Mon 13
            // Apr 07:00): Planned Finish 07:00, Planned Duration 0, R1 planned units 0 at 3 an hour, where SAM wrote Fri 10 Apr
            // 17:00 and a Planned Duration of -8 h. t9c06: all 40 activities with a negative
            // SAM Planned Duration have the standard 0, start = finish, and every assignment's planned units 0 (41 of 41).
            let clamped = activity_start.is_some_and(|s| computed_finish < s);
            let finish = if clamped { activity_start.unwrap_or(computed_finish) } else { computed_finish };
            let mut rows = Vec::new();
            let mut extended = finish;
            for row in &a.rd {
                let rc = &m.cals[row.cal.unwrap_or(a.cal)];
                let mut start = rc.next_start(basis(row))?;
                // Nightcalc R24: a lagged assignment without planned units whose file Planned Start is not after the actual
                // iplagts.py: 20 of 20; a reference case a reference case R14, actual Sat 8 Aug 00:00, 06:00 crew, 4 h lag: Planned Start
                // 10:00, SAM 06:00; a reference case a reference case R13, actual Tue 19 Jan 06:00, 08:00-16:00 crew, 8 h lag: Wed 20 Jan
                // 08:00). Only the row's own Planned Start moves; the activity's comes from the basis as before.
                // Calc r8: the file's lag, not what `started_lags` leaves of it at the data date (R24 never fired: by then
                // the started row's lag had elapsed, row.lag 0; a reference case R14 stayed at 06:00).
                let file_lag = row.assignment.lag_hours.as_deref()
.and_then(|text| sam_domain::schedule::Hours::parse(text).ok())
.map_or(0, |h| i64::from(h.minutes()));
                // 12 rows: fz-s4376650 A0003 RES2 started Thu 22 Apr 08:00, 24 h lag: row planned start Tue 27 Apr 08:00 and planned
                // Units/Time 28 over 32 h = 0.875, SAM the activity's start and 0.5): the same lagged start for a row WITH planned
                // units; its rate is then its units over the window after the lag (`started_planned_rate`). 10 of 10 where the rate
                // follows the window (fz-s6809816 A1020, fz-s4646385 ACT-0044 RES3, fz-s2169792 A1370 RES1 and X61, fz-s1190647 A1050,
                // fz-s3015535 A1020 RES2, fz-s7562179 A1050, fz-s4376650 RES4), the start of every one of the 12.
                if file_lag > 0 && basis(row) == actual {
                    start = rc.next_start(rc.finish(rc.pos(start)? + file_lag)?)?;
                }
                let (minutes, usual) = (rc.pos(finish)? - rc.pos(start)?, rc.pos(on_activity)? - rc.pos(ac.next_start(activity_basis)?)?);
                let planned_units_per_hour = if minutes > 0 && minutes != usual {
                    crate::resources::rate_per_minutes(&row.assignment.planned_units_hours, minutes)
.map_err(|e| format!("Activity {}, resource {}: {e}", a.id, row.assignment.resource_id))?
                } else {
                    String::new()
                };
                // activity's, or the activity's itself where its calendar works on from there: The 25.12 release a reference case a reference case
                // (activity Planned Finish Mon 4 May 17:00): R1's 08:00-16:00 crew 16:00, R2 17:00, where SAM wrote 17:00 for
                // both; a reference case a reference case (activity Mon 13 Apr 07:00, R1's crew starting then): 07:00, not its Fri 17:00.
                // Corpus model: 163 of 183 started
                // assignments where the two differ, against 75 for the activity's own; the 823 others agree either way.
                // R10 rdfwd2: also where the crew starts working again exactly at the activity's Planned Finish (a day start or the
                // afternoon after a break): The standard behaviour gives the crew's last finish before it, floored at the row's own Planned Start below
                // (a reference case / a reference case a reference case R3 Thu 30 Mar 12:00 not 13:00; a reference case / a reference case a reference case R3 Mon 25 May 16:00 not
                // Tue 08:00; a reference case a reference case R1; fz-s6809816 A1020, fz-s4376650 A0006, fz-s2169792 A1370, fz-s3015535 A1020).
                // Corpus (evidence run10-rdfwd2 re2.py, started rows whose crew works from the activity's Planned Finish): 39 of 42
                // by `prev_finish(finish).max(start)`, 5 fixes, 3 breaks (a reference case R1, a reference case R1 and fz-s5821946 A1510
                // R3 end by their own units, not here); the old keep-at-start rule 37 of 42.
                // Narrowed (rule-eval re2.py, dtype not Fixed Duration, 41 rows: 41 right, 5 fixes, 0 breaks): a Fixed Duration
                // activity keeps the old rule (fz-s5821946 A1510 R3 keeps 13:00), and a row ends no later than its own planned
                // units at the file's rate on its crew calendar from its start (a reference case R1 and a reference case R1: 4 units at 1 an
                // hour, 12:00).
                let fixed_duration = row.fixed_duration;
                // Bisect2: the own-units cap and the crew's earlier finish apply only where the crew works on from the activity's
                // Planned Finish (the 41 scanned rows); applied to every started row the cap ended rows days early (a reference case R1,
                // 56 units at 1 an hour on an every-day crew: SAM 7 Jun 08:30, release 10 Jun 14:30; 11 cx25 files and fz-s8807372).
                let row_finish = if clamped { finish }
                    else if fixed_duration || rc.next_start(finish)? != finish { if rc.next_start(finish)? == finish { finish } else { rc.prev_finish(finish)? } }
                    else {
                        let snapped = rc.prev_finish(finish)?;
                        // Bisect2: mid-shift (the crew's finish before is the activity's own) the old rule holds, and the own-units cap
                        // does not apply: a reference case a reference case R1 (56 units at 1 an hour, every-day crew, activity finish Wed 10 Jun
                        // 14:30): release 10 Jun 14:30, the cap gave 7 Jun 08:30 (the 11 cx25 files and fz-s8807372, s3226553...).
                        if snapped == finish { finish } else {
                        let own = match row.rate.as_deref().map(|rate| minutes_of(&row.assignment.planned_units_hours, rate)) {
                            Some(Ok(mins)) if mins > 0 => Some(rc.finish(rc.pos(start)? + mins)?),
                            _ => None,
                        };
                        own.map_or(snapped, |o| o.min(snapped.max(start)))
                        }
                    };
                // Nightcalc R33: an assignment whose Planned Start lies after that finish ends at its own Planned Start (no
                // planned units, `xer_calculated`), and the activity's Planned Finish is at least every assignment's Planned
                // every assignment's Planned Start 708 of 708, and the 34 whose Planned Finish is a later assignment's Planned
                // Start give that assignment 0 planned units. a reference case a reference case (actual Thu 14 May 00:00, R1 06:00, the
                // Monday-Thursday crew R2 07:00): Planned Finish 07:00, Planned Duration 1 h, where SAM stopped at 06:00 with 0.
                // Trace7 (measure trace7-fix, fz-s3015535 A1020 RES3: 16 h lag on a 16 h plan, a point at its lagged start Wed 19 May 08:00
                // beyond the activity's Planned Finish Tue 18 May 17:00, which the standard behaviour leaves): a lagged row's point beyond the finish does not
                // extend the activity (R33's rows are unlagged crews starting later).
                let lagged_point = file_lag > 0 && row_finish < start;
                let row_finish = row_finish.max(start);
                if !lagged_point {
                    extended = extended.max(row_finish);
                }
                rows.push(ResourcePlannedRow {
                    resource_id: row.assignment.resource_id.clone(),
                    start: opt_format(Some(start)).unwrap_or_default(),
                    planned_units_per_hour,
                    finish: opt_format(Some(row_finish)).unwrap_or_default(),
                });
            }
            let start = opt_format(activity_start).unwrap_or_default();
            let planned = ResourcePlanned { start, finish: opt_format(Some(extended)).unwrap_or_default(), assignments: rows };
            values.insert(PLANNED_FIELD.into(), serde_json::to_string(&planned).map_err(|e| e.to_string())?);
        }
    }
    // A completed Resource Dependent activity without Planned dates in the file, whose assignments work a calendar unlike its
    // own, takes them from its assignments the same way, a lagged assignment starting its lag later on its own calendar
    //: each assignment from
    // its crew's first working time at or after the actual start (A1120, actual Wed 1 Sep 07:00 on a 6x9 activity calendar,
    // crew 08:00), to the actual start plus the Planned Duration on the activity calendar (16 h: Thu 2 Sep 15:00) moved back
    // to the crew's last working finish (A1700: 12:45 on its 7.5 h calendar -> the crew's 12:00), planned Units/Time over
    // that crew time (A1120 16 units over 14 h, 1.14285714285714; A1620 56 over 59 h, 0.949152542372881). A lagged one starts
    // its lag after its crew start on its crew's calendar; where that is not before the unlagged finish it has no planned
    // units and starts and finishes there (A1270 lag 24 h on a 16 h activity: 27 Aug 08:00, 0 units; A1880 lag 16 h, actual
    // 00:00 on a 24 h calendar: 3 Sep 08:00). The activity's Planned Start is its crews' earliest start (A1880 1 Sep 08:00),
    // its Planned Finish the latest assignment finish (A1520 Mon 27 Sep 08:00 from RES1's 16 h lag, Planned Duration 27 h on
    // the activity calendar; A1330 20 Sep 08:00, 24 h).
    if a.status == Status::Completed && a.rd.iter().any(|row| row.cal.is_some_and(|c| c != a.cal))
        && a.rd.iter().all(|row| row.assignment.planned_start.as_deref().is_none_or(|t| t.trim().is_empty()))
        && let Some(actual) = a.actual_start
    {
        let ac = &m.cals[a.cal];
        let on_activity = ac.add(ac.next_start(actual)?, a.original)?;
        let mut unlagged: Option<Dt> = None;
        for row in &a.rd {
            let f = m.cals[row.cal.unwrap_or(a.cal)].prev_finish(on_activity)?;
            unlagged = Some(unlagged.map_or(f, |old| old.max(f)));
        }
        if let Some(base) = unlagged {
            let mut rows = Vec::new();
            let (mut first, mut last): (Option<Dt>, Dt) = (None, base);
            for row in &a.rd {
                let rc = &m.cals[row.cal.unwrap_or(a.cal)];
                let crew = rc.next_start(actual)?;
                first = Some(first.map_or(crew, |t| t.min(crew)));
                let own_finish = if rc.next_start(base)? == base { base } else { rc.prev_finish(base)? };
                let lagged = if row.lag > 0 { rc.start(rc.pos(crew)? + row.lag)? } else { crew };
                let (start, finish, minutes) = if lagged >= own_finish {
                    (lagged, lagged, 0)
                } else {
                    (lagged, own_finish, rc.pos(own_finish)? - rc.pos(lagged)?)
                };
                last = last.max(finish);
                let usual = ac.pos(on_activity)? - ac.pos(ac.next_start(actual)?)?;
                let planned_units_per_hour = if minutes > 0 && minutes != usual {
                    crate::resources::rate_per_minutes(&row.assignment.planned_units_hours, minutes)
.map_err(|e| format!("Activity {}, resource {}: {e}", a.id, row.assignment.resource_id))?
                } else {
                    String::new()
                };
                rows.push(ResourcePlannedRow {
                    resource_id: row.assignment.resource_id.clone(),
                    start: opt_format(Some(start)).unwrap_or_default(),
                    planned_units_per_hour,
                    finish: opt_format(Some(finish)).unwrap_or_default(),
                });
            }
            let planned = ResourcePlanned { start: opt_format(first).unwrap_or_default(), finish: opt_format(Some(last)).unwrap_or_default(), assignments: rows };
            values.insert(PLANNED_FIELD.into(), serde_json::to_string(&planned).map_err(|e| e.to_string())?);
        }
    }
    let file_rates: Vec<(&str, Option<&str>)> = a.rd.iter()
.map(|row| (row.assignment.resource_id.as_str(), row.assignment.remaining_units_per_hour.as_deref().or(row.assignment.fixed_units_per_hour.as_deref())))
.collect();
    crate::duration_types::keep_file_rates(&mut allocations, &file_rates);
    allocations.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
    late_windows.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
    values.insert(RESULT_FIELD.into(), serde_json::to_string(&allocations).map_err(|e| e.to_string())?);
    if !late_windows.is_empty() {
        values.insert(LATE_WINDOW_FIELD.into(), serde_json::to_string(&late_windows).map_err(|e| e.to_string())?);
    }
    let mut notes = Vec::new();
    if a.has(Cstr::AsLateAsPossible).is_some() {
        notes.push("SAM Resource Dependent compatibility: ALAP places driving assignments on their resource calendars against successor bounds.");
    }
    if a.rd.iter().any(|row| row.window) {
        notes.push("SAM Resource Dependent compatibility: placed by its own remaining duration on its calendar, as for an activity whose Expected Finish is in use; each assignment's Units/Time spreads its remaining units over its resource calendar inside that window.");
    } else if a.rd.iter().any(|row| row.data_date_length) {
        notes.push("SAM Resource Dependent compatibility: Fixed Units, as for one read from an XER: each driving assignment works its resource calendar's hours inside the activity's remaining duration from the data date, from the first time both calendars work; the activity spans its assignments.");
    } else if projected {
        notes.push("SAM Resource Dependent compatibility: nondriving allocations use the activity window and their resource calendar.");
    }
    if minute_late {
        notes.push("An assignment whose work span on its resource calendar is negative has an early allocation and activity late dates.");
    }
    if !notes.is_empty() {
        values.entry(crate::SCHEDULE_COMPATIBILITY_FIELD.into())
.and_modify(|note| { note.push(' '); note.push_str(&notes.join(" ")); })
.or_insert_with(|| notes.join(" "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(duration_type: &str, expected_finish: Option<&str>) -> Activity {
        let mut a: Activity = serde_json::from_value(serde_json::json!({
            "id": "A", "wbs": "W", "type": "resource_dependent", "calendar": "C", "duration_hours": 8,
            "status": "not_started", "duration_type": duration_type, "percent_complete_type": "duration",
            "actual_start": null, "actual_finish": null, "constraints": [], "resources": [], "expected_finish": null,
        }))
.expect("activity");
        a.expected_finish = expected_finish.map(str::to_owned);
        a
    }

    /// any Resource Dependent activity; Fixed Units takes the data-date lengths instead.
    #[test]
    fn window_placement_is_every_imported_duration_type_and_an_expected_finish_in_use() {
        // A driving assignment with remaining units at its own Units/Time (calc6: without one a not-started activity is placed
        // by its own duration, whatever its type).
        let crew = serde_json::json!({"kind": "sam_resource_assignment_v1", "resource_id": "R", "planned_units_hours": "40",
            "remaining_units_hours": "40", "fixed_units_per_hour": "1"});
        let staffed = |kind: &str, expected: Option<&str>| {
            let mut a = activity(kind, expected);
            a.resources = vec![crew.clone()];
            a
        };
        for kind in ["fixed_duration_and_units", "fixed_duration"] {
            assert!(window_mode(&activity(kind, None), Status::NotStarted, false), "{kind}");
        }
        assert!(!window_mode(&staffed("fixed_units", None), Status::NotStarted, false));
        assert!(window_mode(&activity("fixed_units", None), Status::NotStarted, false), "no driving units: its own duration");
        assert!(window_mode(&activity("fixed_units_per_time", None), Status::NotStarted, false), "no driving units: its own duration");
        assert!(window_mode(&activity("fixed_units_per_time", None), Status::InProgress, false), "In Progress, no assignment: its own remaining duration (xc0173 A1020)");
        assert!(!window_mode(&staffed("fixed_units_per_time", None), Status::InProgress, false), "In Progress with a driving assignment: placed by it");
        assert!(data_date_placement(&activity("fixed_units", None), Status::NotStarted, false));
        assert!(!data_date_placement(&activity("fixed_units", None), Status::InProgress, false), "an In Progress one keeps its rate");
        assert!(data_date_placement(&activity("fixed_units_per_time", None), Status::NotStarted, false), "Source xc0046: Fixed Units/Time reads as a data-date length too");
        assert!(window_mode(&staffed("fixed_units", Some("2027-02-15 17:00")), Status::NotStarted, true));
        assert!(!window_mode(&staffed("fixed_units_per_time", None), Status::NotStarted, true));
        let expected = staffed("fixed_units_per_time", Some("2027-02-01 17:00"));
        assert!(window_mode(&expected, Status::NotStarted, true));
        assert!(!window_mode(&expected, Status::NotStarted, false), "the option is off");
        assert!(!window_mode(&expected, Status::Completed, true), "a completed activity places nothing");
        let mut task = activity("fixed_units", None);
        task.activity_type = "task_dependent".into();
        assert!(!window_mode(&task, Status::NotStarted, false));
        // Calc6: a Fixed Duration activity whose driving assignment has remaining units at its own Units/Time is placed by it.
        for kind in ["fixed_duration_and_units", "fixed_duration"] {
            let mut placed = staffed(kind, None);
            assert!(!window_mode(&placed, Status::NotStarted, false), "{kind}");
            assert!(!window_mode(&placed, Status::InProgress, true), "{kind}: no Expected Finish");
            placed.expected_finish = Some("2027-02-15 17:00".into());
            assert!(window_mode(&placed, Status::InProgress, true), "{kind}: an Expected Finish in use still places the window");
        }
    }

    /// Exact work stays exact; other work is rounded to the nearest minute (half up, at least one) instead of refused;
    /// a zero rate is still refused.
    #[test]
    fn work_is_minutes_to_the_nearest_minute() {
        assert_eq!(minutes_of("16", "2").unwrap(), 480);
        assert_eq!(minutes_of("8", "1").unwrap(), 480);
        assert_eq!(minutes_of("1", "0.5").unwrap(), 120);
        assert_eq!(minutes_of("1", "7").unwrap(), 9, "8.57 minutes");
        // The standard 15-digit decimal for 20/19 leaves just under 912 and 2280 minutes.
        assert_eq!(minutes_of("16", "1.05263157894737").unwrap(), 912);
        assert_eq!(minutes_of("40", "1.05263157894737").unwrap(), 2280);
        assert_eq!(minutes_of("1", "40").unwrap(), 2, "1.5 minutes rounds up");
        assert_eq!(minutes_of("1", "48").unwrap(), 1, "1.25 minutes");
        assert_eq!(minutes_of("1", "1000").unwrap(), 1, "0.06 minutes is at least one minute");
        assert_eq!(minutes_of("8", "0.0740740740740741").unwrap(), 6480, "The standard 16-place decimal for 2/27");
        assert!(minutes_of("1", "0").is_err());
        assert!(minutes_of("1", "-1").is_err() && minutes_of("1", "1e3").is_err() && minutes_of("1", "1.").is_err());
    }
}

