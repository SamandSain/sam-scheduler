//! The dates Microsoft Project shows and the ones SAM calculates. Microsoft Project also keeps dates that no link or constraint gives: a
//! task placed by hand (how it starts every new task since 2010), one that leveling moved, one before the project's own start, and the
//! rest of a project under way without a status date. SAM would put those at the data date, so `hold` settles the data date and gives
//! such a task its date as a constraint. `FileDates` sets SAM's result beside the file's, so the import says what is different.
use super::{Calendar, Project, Task, tidy::{label, project_row, some, work_between}};
use chrono::NaiveDateTime;
use std::collections::{BTreeMap, BTreeSet};

fn moment(text: &Option<String>) -> Option<NaiveDateTime> {
    text.as_deref().and_then(at)
}
fn at(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.get(..16)?, "%Y-%m-%d %H:%M").ok()
}
fn leaf(t: &Task) -> bool {
    !t.summary && !project_row(t)
}
fn waiting(t: &Task) -> bool {
    leaf(t) && t.actual_start.is_none() && t.actual_finish.is_none()
}
fn calendar_of<'a>(p: &'a Project, t: &Task) -> Option<&'a Calendar> {
    let own = t.calendar.filter(|c| *c >= 0).unwrap_or(p.default_calendar);
    p.calendars.iter().find(|c| c.uid == own)
}

/// A file SAM wrote, and not that program's with SAM's changes in it.
fn sams(p: &Project) -> bool {
    !p.merged && (!p.settings.is_empty() || p.tasks.iter().any(leaf) && p.tasks.iter().filter(|t| leaf(t)).all(|t| t.sam.is_some()))
}

pub(crate) fn hold(p: &mut Project) {
    // What SAM wrote has its data date and its constraints.
    if sams(p) || !p.tasks.iter().any(|t| t.file_start.is_some()) {
        return;
    }
    milestones(p);
    if p.status.is_none() {
        data_date(p);
    }
    let Some(from) = at(p.status.as_deref().unwrap_or(&p.start)) else { return };
    // Planned backwards, every task is as late as possible there. Forwards the file's dates say the same.
    if p.from_finish {
        p.tasks.iter_mut().filter(|t| waiting(t) && t.constraint == 1 && t.file_start.is_some()).for_each(|t| t.constraint = 0);
    }
    let before: BTreeMap<i64, (Option<NaiveDateTime>, Option<NaiveDateTime>, bool, Option<&Calendar>)> =
        p.tasks.iter().map(|t| (t.uid, (moment(&t.file_start), moment(&t.file_finish), leaf(t) && t.actual_finish.is_none(), calendar_of(p, t)))).collect();
    let (mut by_hand, mut others, mut held) = (Vec::new(), Vec::new(), Vec::new());
    for (k, t) in p.tasks.iter().enumerate().filter(|(_, t)| waiting(t) && t.constraint == 0 && !t.by_resource && t.sam.is_none()) {
        let (Some(begins), Some(ends)) = (moment(&t.file_start), moment(&t.file_finish).or_else(|| moment(&t.file_start))) else { continue };
        let own = calendar_of(p, t);
        // No working time between the two on one of their calendars, beyond the link's lag: the earlier one gives the later its date.
        let gives = |early: Option<NaiveDateTime>, late: NaiveDateTime, lag: i64, other: Option<&Calendar>| early.is_some_and(|early| {
            [own, other].into_iter().flatten().any(|c| work_between(c, early, late).is_some_and(|m| m <= lag))
        });
        // A finished task gives its follower no date in SAM: what is left starts at the data date.
        let linked = t.links.iter().filter_map(|l| before.get(&l.uid).map(|b| (l, b))).any(|(l, (started, finished, open, calendar))| *open && match l.kind {
            0 => gives(*finished, ends, l.lag, *calendar),
            1 => gives(*finished, begins, l.lag, *calendar),
            2 => gives(*started, ends, l.lag, *calendar),
            _ => gives(*started, begins, l.lag, *calendar),
        });
        if linked || gives(Some(from), begins, 0, None) {
            continue;
        }
        held.push(k);
        if t.manual { by_hand.push(label(t)); } else { others.push(label(t)); }
    }
    let kept = held.len();
    for k in held {
        let t = &mut p.tasks[k];
        // Start On or After; a Finish Milestone takes Finish On or After.
        (t.constraint, t.constraint_date) = (if t.at_end { 6 } else { 4 }, t.file_start.clone());
    }
    if !by_hand.is_empty() {
        p.notes.push(format!("Tasks placed by hand in Microsoft Project: {}. They keep their dates as Start On or After, and their links can still push them later: {}.", by_hand.len(), some(&by_hand)));
    }
    if p.from_finish {
        p.notes.push(format!("This project is planned backwards from its finish date. SAM plans forwards from its start date. Tasks that keep their dates from the file as Start On or After: {}.", kept));
    } else if !others.is_empty() {
        p.notes.push(format!("Tasks later in the file than their links and constraints say, for example after leveling: {}. They keep their dates as Start On or After: {}.", others.len(), some(&others)));
    }
}

/// Microsoft Project shows a milestone at the end of the day its last task ends, SAM's Start Milestone at the start of the next. One
/// that stands at the end of a shift is therefore a Finish Milestone, unless a link from or to its start says otherwise.
fn milestones(p: &mut Project) {
    let by_start: BTreeSet<i64> = p.tasks.iter().flat_map(|t| &t.links).filter(|l| l.kind > 1).map(|l| l.uid).collect();
    let at_end: Vec<usize> = p.tasks.iter().enumerate().filter(|(_, t)| leaf(t) && t.milestone && t.constraint <= 1)
.filter(|(_, t)| !by_start.contains(&t.uid) && t.links.iter().all(|l| l.kind < 3)).filter(|(_, t)| {
        let (Some(c), Some(on)) = (calendar_of(p, t), moment(&t.file_start)) else { return false };
        let worked = |a: i64, b: i64| work_between(c, on + chrono::Duration::minutes(a), on + chrono::Duration::minutes(b)).unwrap_or(0) > 0;
        worked(-1, 0) && !worked(0, 1)
    }).map(|(k, _)| k).collect();
    at_end.into_iter().for_each(|k| p.tasks[k].at_end = true);
}

/// No status date: SAM's data date is where the first work not yet done begins in the file, when work is under way or a task lies
/// before the project's own start; else it is the project's start.
fn data_date(p: &mut Project) {
    let under_way = p.tasks.iter().any(|t| leaf(t) && (t.actual_start.is_some() || t.actual_finish.is_some()));
    let first = p.tasks.iter().filter(|t| leaf(t) && t.actual_finish.is_none())
.filter_map(|t| if t.actual_start.is_some() { t.resume.clone() } else { t.file_start.clone() }).min();
    let Some(first) = first.filter(|first| under_way && *first != p.start || *first < p.start) else { return };
    if first < p.start {
        p.notes.push(format!("Work not yet done begins on {first} in the file, before the project's own start of {}. SAM uses that date as the project start and the data date.", p.start));
        p.start.clone_from(&first);
    } else {
        p.notes.push(format!("The file has progress but no status date. SAM uses {first}, where the first work not yet done begins, as the data date."));
    }
    p.status = Some(first);
}

/// The dates in the file, by activity, for `compare`.
#[derive(Clone, Debug, Default)]
pub struct FileDates {
    rows: Vec<Row>,
    /// SAM wrote the file: its dates are SAM's own, and there is nothing to compare.
    sams: bool,
}
#[derive(Clone, Debug)]
struct Row {
    id: String,
    label: String,
    start: String,
    finish: String,
    calendar: Option<std::sync::Arc<Calendar>>,
}
impl Row {
    /// The end of one shift and the start of the next are the same moment of work.
    fn same(&self, a: &str, b: &str) -> bool {
        a.get(..16) == b.get(..16) || at(a).zip(at(b)).zip(self.calendar.as_deref()).is_some_and(|((a, b), c)| (a - b).num_days().abs() < 400 && work_between(c, a, b) == Some(0))
    }
}
/// A task with other dates in SAM than in the file: its start and its finish there and here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apart {
    pub task: String,
    pub file: [String; 2],
    pub sam: [String; 2],
}
impl FileDates {
    pub(crate) fn of(p: &Project) -> Self {
        let calendars: BTreeMap<i64, std::sync::Arc<Calendar>> = p.calendars.iter().map(|c| (c.uid, std::sync::Arc::new(c.clone()))).collect();
        Self { sams: sams(p), rows: p.tasks.iter().filter(|t| leaf(t)).filter_map(|t| Some(Row {
            id: t.id.trim().to_owned(), label: label(t), start: t.file_start.clone()?, finish: t.file_finish.clone()?,
            calendar: calendar_of(p, t).and_then(|c| calendars.get(&c.uid)).cloned(),
        })).collect() }
    }
    /// Each activity with its start and finish in the file.
    pub fn rows(&self) -> impl Iterator<Item = (&str, &str, &str)> { self.rows.iter().map(|row| (row.id.as_str(), row.start.as_str(), row.finish.as_str())) }
    fn compared(&self) -> &[Row] { if self.sams { &[] } else { &self.rows } }
    /// The activities whose start in SAM is another than the file's, with the file's start.
    pub fn other_starts(&self, sam: impl Fn(&str) -> Option<(String, String)>) -> Vec<(String, String)> {
        self.compared().iter().filter_map(|row| {
            let (start, _) = sam(&row.id)?;
            (!row.same(&start, &row.start)).then(|| (row.id.clone(), row.start.clone()))
        }).collect()
    }
    /// Every activity with other dates in SAM than in the file.
    pub fn apart(&self, sam: impl Fn(&str) -> Option<(String, String)>) -> Vec<Apart> {
        self.compared().iter().filter_map(|row| {
            let (start, finish) = sam(&row.id)?;
            let differ = !(row.same(&start, &row.start) && row.same(&finish, &row.finish));
            differ.then(|| Apart { task: row.label.clone(), file: [row.start.clone(), row.finish.clone()], sam: [start, finish] })
        }).collect()
    }
    /// One sentence for the import report from SAM's start and finish of each activity; None when the file has no dates to compare.
    pub fn compare(&self, sam: impl Fn(&str) -> Option<(String, String)>) -> Option<String> {
        let (mut all, mut different, mut last, mut sams_last) = (0, Vec::new(), String::new(), String::new());
        for row in self.compared() {
            let Some((start, finish)) = sam(&row.id) else { continue };
            all += 1;
            if !(row.same(&start, &row.start) && row.same(&finish, &row.finish)) { different.push(row.label.clone()); }
            if row.finish > last { last.clone_from(&row.finish); }
            if finish > sams_last { sams_last = finish; }
        }
        let day = |t: &str| t.get(..10).unwrap_or_default().to_owned();
        match (all, different.len()) {
            (0, _) => None,
            (_, 0) => Some(format!("SAM's dates are the same as in the file for all {all} tasks.")),
            (_, n) => Some(format!("SAM's dates are the same as in the file for {} of {all} tasks. Check the others before you rely on them: {}. The last task finishes on {} in the file and on {} in SAM.",
                all - n, some(&different), day(&last), day(&sams_last))),
        }
    }
}
