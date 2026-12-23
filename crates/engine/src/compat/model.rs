//! The shared model every pass reads (`Model`), the date arrays the passes fill (`Dates`) and the
//! small types they share. A feature adds its own types in its own file.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Task,
    StartMilestone,
    FinishMilestone,
    LevelOfEffort,
    /// Spans the activities under its WBS node (N20 A1240).
    WbsSummary,
    /// Dates from its driving assignments, each on its resource calendar (RD-1).
    ResourceDependent,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    NotStarted,
    InProgress,
    Completed,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Link {
    Fs,
    Ss,
    Ff,
    Sf,
}
impl Link {
    pub(super) fn parse(value: &str) -> Result<Self> {
        match value {
            "FS" => Ok(Self::Fs),
            "SS" => Ok(Self::Ss),
            "FF" => Ok(Self::Ff),
            "SF" => Ok(Self::Sf),
            // Say what is supported and that the unfamiliar type is kept, as the retired engine did
            //.
            v => Err(format!("Relationship type {v:?} is not covered by the source rules. Supported relationship types: FS, SS, FF, SF; original type retained")),
        }
    }

    /// The predecessor's start (SS, SF) or finish (FS, FF) drives the link.
    pub(super) fn from_start(self) -> bool {
        matches!(self, Self::Ss | Self::Sf)
    }
    /// The successor's start (FS, SS) or finish (FF, SF) is driven.
    pub(super) fn to_start(self) -> bool {
        matches!(self, Self::Fs | Self::Ss)
    }
}
pub(super) struct Act<'a> {
    pub(super) id: &'a str,
    pub(super) project: usize,
    pub(super) kind: Kind,
    pub(super) status: Status,
    pub(super) cal: usize,
    pub(super) remaining: i64,
    pub(super) original: i64,
    pub(super) actual_start: Option<Dt>,
    pub(super) actual_finish: Option<Dt>,
    pub(super) constraints: Vec<(Cstr, Option<Dt>)>,
    pub(super) expected_finish: bool,
    /// Calc C: the project uses Expected Finish Dates and this not-completed activity holds one (any activity type).
    pub(super) expect_used: bool,
    /// A not-started milestone's Expected Finish with Use Expected Finish Dates on: it floors the early date like Start / Finish
    /// option have an early date at or after it).
    pub(super) milestone_floor: Option<Dt>,
    /// The expected finish a task's remaining duration is taken from, when the
    /// project uses expected finish dates and the task is not completed.
    pub(super) expect: Option<Dt>,
    pub(super) resume: Option<Dt>,
    /// Calc6: the Suspend Date of an In Progress activity still suspended at the data date (no Resume Date, or one after the
    /// data date). An SS or SF lag from it has elapsed only while it worked (progress.rs `remaining_lag`).
    pub(super) suspended: Option<Dt>,
    /// The Suspend Date of an In Progress activity whether or not it has resumed by the data date (calcP, taskfloat cause 2).
    pub(super) suspend_at: Option<Dt>,
    /// The Suspend and Resume Dates of a Completed activity: an SS lag from it has elapsed only while it
    /// worked, the rest counting from its Resume Date (progress.rs `remaining_lag`, `pred_bound`).
    pub(super) done_suspend: Option<(Dt, Dt)>,
    /// External early start and late finish (links to other projects).
    pub(super) external_start: Option<Dt>,
    pub(super) external_finish: Option<Dt>,
    /// A Resource Dependent activity's driving assignments (resource_dependent.rs); empty otherwise.
    pub(super) rd: Vec<resource_dependent::RdRow>,
    /// A WBS Summary that is Completed on input with Auto Compute Actuals on (what Apply Actuals leaves when it completes one at its planned
    /// dates, the 25.12 release): while a member is unfinished it keeps that progress, so the summary derivation and its completeness check leave it
    /// alone. A Level of Effort needs no flag: a Completed one is already left as it is. Narrowed from every Completed Auto Compute LOE / WBS (S-3).
    pub(super) forced_complete: bool,
}
impl Act<'_> {
    /// Whether a not-started Mandatory Finish places the early dates (calcC, the 25.12 release public corpus: it does not beside an
    /// Expected Finish in use, in the secondary constraint slot, or beside a Mandatory Start, which places them; the
    /// date then only bounds the late finish).
    pub(super) fn mandatory_finish_places_early(&self) -> bool {
        let at = self.constraints.iter().position(|(k, _)| *k == Cstr::MandatoryFinish);
        (at == Some(0) && !self.expect_used && self.has(Cstr::MandatoryStart).is_none())
    }
    /// A Mandatory Finish in the secondary slot (no Mandatory Start, no Expected Finish in use) holds the early finish like a
    /// not-started tasks with MEOB or Start On or After as primary: every early finish after the date came from logic,
    /// every one at it from the date; late finish = the date, or the earlier Finish On or Before).
    pub(super) fn mandatory_finish_floors_early(&self) -> bool {
        self.has(Cstr::MandatoryFinish).is_some() && !self.mandatory_finish_places_early()
            && !self.expect_used && self.has(Cstr::MandatoryStart).is_none()
    }
    pub(super) fn has(&self, c: Cstr) -> Option<Option<Dt>> {
        self.constraints.iter().find(|(k, _)| *k == c).map(|(_, d)| *d)
    }
    /// A not-started Finish Milestone with a Mandatory Start constraint: The 25.12 release and 22.12 write it back
    /// Finish Milestones with a Mandatory Finish, On, or On or After/Before constraint stay Not Started).
    pub(super) fn voided(&self) -> bool {
        self.status == Status::NotStarted
            && ((self.kind == Kind::FinishMilestone && self.has(Cstr::MandatoryStart).is_some())
                // The mirror case, a Start Milestone with a Mandatory Finish: The 25.12 release cx25 a reference case ZZ-CPP-H3S-MO S3 comes back
                // Complete with no early / late dates and no float, Planned Finish = Planned Start (the only such
                // Not Started Start Milestone in cx25 + fuzzin + lev-all). tlw6.
                || (self.kind == Kind::StartMilestone && self.has(Cstr::MandatoryFinish).is_some()))
    }
}
pub(super) struct Edge {
    pub(super) pred: usize,
    pub(super) succ: usize,
    pub(super) link: Link,
    pub(super) lag: i64,
    // None uses the continuous 24-hour calendar.
    pub(super) lag_calendar: Option<usize>,
}

pub(super) struct ProjectWindow {
    pub(super) data_date: Dt,
    pub(super) start: Dt,
    pub(super) deadline: Option<Dt>,
    pub(super) default_calendar: usize,
    pub(super) activities: std::ops::Range<usize>,
}
pub(super) fn date(value: &str) -> Result<Dt> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Invalid date {value:?}; use YYYY-MM-DD HH:MM"))
}
pub(super) fn opt(value: &Option<String>) -> Result<Option<Dt>> {
    value.as_deref().map(date).transpose()
}
pub(super) fn kind(value: &str) -> Result<Kind> {
    Ok(match value {
        "task_dependent" => Kind::Task,
        "start_milestone" => Kind::StartMilestone,
        "finish_milestone" => Kind::FinishMilestone,
        "level_of_effort" => Kind::LevelOfEffort,
        "wbs_summary" => Kind::WbsSummary,
        "resource_dependent" => Kind::ResourceDependent,
        v => return Err(format!("Activity type {v:?} is not covered by the source rules")),
    })
}
pub(super) fn status(value: &str) -> Result<Status> {
    Ok(match value {
        "not_started" => Status::NotStarted,
        "in_progress" => Status::InProgress,
        "completed" => Status::Completed,
        v => return Err(format!("Activity status {v:?} is not covered by the source rules")),
    })
}
pub(super) const MAX_CALENDAR_DAYS: i64 = 80_000;
pub(super) const HORIZON_ERROR: &str = "Schedule exceeds the 200-year calculation horizon";

/// Everything the passes read, built once by `setup::build`.
pub(super) struct Model<'a> {
    pub(super) projects: &'a [&'a ProjectSnapshot],
    pub(super) s: &'a ScheduleSettings,
    pub(super) options: Options,
    pub(super) inputs: Vec<(usize, &'a Activity)>,
    pub(super) windows: Vec<ProjectWindow>,
    pub(super) acts: Vec<Act<'a>>,
    pub(super) cals: Vec<CompatCalendar>,
    pub(super) day24: CompatCalendar,
    pub(super) edges: Vec<Edge>,
    pub(super) preds: Vec<Vec<usize>>,
    pub(super) succs: Vec<Vec<usize>>,
    pub(super) order: Vec<usize>,
    pub(super) summary_members: BTreeMap<usize, Vec<usize>>,
    pub(super) planned_summaries: BTreeSet<usize>,
    pub(super) summary_started: Vec<bool>,
    pub(super) completed_on_input: Vec<bool>,
    pub(super) closed: external::Closed,
    /// Activities with a WBS Summary successor. The link binds neither pass, but the
    /// predecessor is not open-ended.
    pub(super) summary_successor: BTreeSet<usize>,
}

impl Model<'_> {
    pub(super) fn n(&self) -> usize {
        self.acts.len()
    }
    pub(super) fn loe(&self, i: usize) -> bool {
        self.acts[i].kind == Kind::LevelOfEffort
    }
    pub(super) fn lag_cal(&self, e: &Edge) -> &CompatCalendar {
        e.lag_calendar.map_or(&self.day24, |i| &self.cals[i])
    }
}

/// Early and late dates and remaining work as the passes set them.
pub(super) struct Dates {
    pub(super) es: Vec<Option<Dt>>,
    pub(super) ef: Vec<Option<Dt>>,
    pub(super) ls: Vec<Option<Dt>>,
    pub(super) lf: Vec<Option<Dt>>,
    /// Remaining work as scheduled (it differs from the input only where an
    /// expected finish sets it).
    pub(super) rem: Vec<i64>,
    /// Longest Path needs to know whether Mandatory placement replaced the
    /// ordinary forward result. A date tie leaves the original drivers intact.
    pub(super) mandatory_override: Vec<bool>,
    pub(super) rd_early: BTreeMap<usize, Vec<Option<resource_dependent::Window>>>,
    pub(super) rd_late: BTreeMap<usize, Vec<Option<resource_dependent::Window>>>,
    /// RD-EF: a Resource Dependent activity placed by its Expected Finish, each driving assignment's resource calendar
    /// and its work length there (`resource_dependent::expected_lengths`); the backward pass places the late dates by it.
    /// The tuple is (calendar, length, lag, assignment index).
    pub(super) rd_expected: BTreeMap<usize, Vec<(usize, i64, i64, usize)>>,
    /// r12 late7: a Level of Effort whose assignments' Remaining Late Finish is the start form of its late finish (`loe_wbs::backward`).
    pub(super) loe_row_late: BTreeMap<usize, Dt>,
}

impl Dates {
    pub(super) fn new(m: &Model<'_>) -> Self {
        let n = m.n();
        Dates {
            es: vec![None; n],
            ef: vec![None; n],
            ls: vec![None; n],
            lf: vec![None; n],
            rem: m.acts.iter().map(|a| a.remaining).collect(),
            mandatory_override: vec![false; n],
            rd_early: BTreeMap::new(),
            rd_late: BTreeMap::new(),
            rd_expected: BTreeMap::new(),
            loe_row_late: BTreeMap::new(),
        }
    }
}
