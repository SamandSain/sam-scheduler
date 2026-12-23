//! What a Microsoft Project file may hold that SAM keeps in another form, or not at all: inactive tasks, links and assignments on
//! summary tasks, lags in elapsed time or percent, links and assignments that point at nothing. Settled between reading and
//! building, so one such item never refuses the whole file: what SAM can keep comes in, and the report names what was changed or
//! left out. A file SAM wrote holds none of them, so it comes back unchanged.
use super::{Calendar, LagKind, Link, Project, Task};
use chrono::{Datelike, Duration, NaiveDateTime, Timelike};
use std::collections::{BTreeMap, BTreeSet};

/// One link on a summary task becomes at most this many links between the tasks inside; a larger one is left out.
const MOST_LINKS: usize = 400;

pub(crate) fn tidy(p: &mut Project) {
    names(p);
    calendars(p);
    inactive(p);
    missing(p);
    assignments(p);
    elapsed(p);
    own_shifts(p);
    lags(p);
    summary_links(p);
    constraints(p);
    under_way(p);
    split(p);
}

/// Up to five of `items`, then how many more.
fn some(items: &[String]) -> String {
    let shown = items.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    if items.len() > 5 { format!("{shown} and {} more", items.len() - 5) } else { shown }
}
fn label(t: &Task) -> String {
    if t.name.trim().is_empty() { t.id.clone() } else { format!("{} {}", t.id, t.name.trim()) }
}
fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
fn project_row(t: &Task) -> bool {
    t.uid == 0 || t.outline_level == 0
}

fn names(p: &mut Project) {
    let one_line = |text: &mut String| {
        if text.contains(['\t', '\r', '\n']) {
            *text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    };
    let mut blank = Vec::new();
    for t in &mut p.tasks {
        one_line(&mut t.name);
        if t.name.trim().is_empty() && !project_row(t) {
            t.name = format!("Task {}", t.id.trim());
            blank.push(t.id.clone());
        }
    }
    p.resources.iter_mut().for_each(|r| one_line(&mut r.name));
    p.calendars.iter_mut().for_each(|c| one_line(&mut c.name));
    one_line(&mut p.name);
    if !blank.is_empty() {
        p.notes.push(format!("{} no name and took {} number as the name: {}.", if blank.len() == 1 { "1 task had".to_owned() } else { format!("{} tasks had", blank.len()) },
            if blank.len() == 1 { "its" } else { "their" }, some(&blank)));
    }
}

fn calendars(p: &mut Project) {
    let known: BTreeSet<i64> = p.calendars.iter().map(|c| c.uid).collect();
    if let Some(first) = p.calendars.first().map(|c| c.uid).filter(|_| !known.contains(&p.default_calendar)) {
        p.notes.push("The file does not hold the calendar the project names; its first base calendar is used.".into());
        p.default_calendar = first;
    }
    for c in &mut p.resource_calendars {
        if c.base.is_some_and(|b| !known.contains(&b)) {
            c.base = Some(p.default_calendar);
        }
    }
    let of_resources: BTreeSet<i64> = p.resource_calendars.iter().map(|c| c.uid).collect();
    for r in &mut p.resources {
        // A material works no hours, so a calendar on one says nothing (Microsoft Project writes them all the same).
        r.calendar = r.calendar.filter(|c| r.kind != 0 && (known.contains(c) || of_resources.contains(c)));
    }
    let mut lost = Vec::new();
    for t in &mut p.tasks {
        if t.calendar.is_some_and(|c| c >= 0 && !known.contains(&c)) {
            t.calendar = None;
            lost.push(label(t));
        }
    }
    if !lost.is_empty() {
        p.notes.push(format!("The file does not hold the calendar of {}: {}. They use the project's calendar.", plural(lost.len(), "task", "tasks"), some(&lost)));
    }
}

/// Inactive tasks take no part in the Microsoft Project schedule, so they are left out with their links. A summary task stays
/// while a task under it does.
fn inactive(p: &mut Project) {
    let keep: Vec<bool> = (0..p.tasks.len()).map(|i| {
        let t = &p.tasks[i];
        !t.inactive || project_row(t) || p.tasks[i + 1..].iter().take_while(|c| c.outline_level > t.outline_level).any(|c| !c.inactive)
    }).collect();
    let gone: Vec<String> = p.tasks.iter().zip(&keep).filter(|(_, keep)| !**keep).map(|(t, _)| label(t)).collect();
    if gone.is_empty() {
        return;
    }
    let uids: BTreeSet<i64> = p.tasks.iter().zip(&keep).filter(|(_, keep)| !**keep).map(|(t, _)| t.uid).collect();
    let mut after: BTreeSet<String> = BTreeSet::new();
    let mut kept = keep.iter();
    p.tasks.retain(|_| *kept.next().unwrap_or(&true));
    for t in &mut p.tasks {
        let before = t.links.len();
        t.links.retain(|l| !uids.contains(&l.uid));
        if t.links.len() < before {
            after.insert(label(t));
        }
    }
    p.assignments.retain(|a| !uids.contains(&a.task_uid));
    let after: Vec<String> = after.into_iter().collect();
    p.notes.push(format!("{} left out with {} links: {}.{}", if gone.len() == 1 { "1 inactive task was".to_owned() } else { format!("{} inactive tasks were", gone.len()) },
        if gone.len() == 1 { "its" } else { "their" }, some(&gone),
        if after.is_empty() { String::new() } else { format!(" Check the start of what followed: {}.", some(&after)) }));
}

/// Links from a task the file does not hold, from the project summary task, or from the task itself.
fn missing(p: &mut Project) {
    let known: BTreeSet<i64> = p.tasks.iter().filter(|t| !project_row(t)).map(|t| t.uid).collect();
    let mut lost = Vec::new();
    for t in &mut p.tasks {
        let row = project_row(t);
        let before = t.links.len();
        let uid = t.uid;
        t.links.retain(|l| !row && l.uid != uid && known.contains(&l.uid));
        if t.links.len() < before {
            lost.push(label(t));
        }
    }
    if !lost.is_empty() {
        p.notes.push(format!("Links to the project summary, to the task itself or to a task that is not in the file were left out, on {}: {}.", plural(lost.len(), "task", "tasks"), some(&lost)));
    }
}

/// A task whose duration is elapsed time runs around the clock: it takes a 24-hour calendar, the file's own when it has one. (Its
/// hours used to count as working hours, so an elapsed week, 168 h, came out as 21 working days.)
fn elapsed(p: &mut Project) {
    if !p.tasks.iter().any(|t| t.elapsed && !t.summary && !t.milestone && t.duration > 0) {
        return;
    }
    let all_day = |c: &Calendar| c.holidays.is_empty() && c.special.is_empty() && c.days.iter().all(|d| matches!(d.as_slice(), [(a, b)] if a == "00:00" && b == "24:00"));
    let around = p.calendars.iter().find(|c| all_day(c)).map(|c| c.uid).unwrap_or_else(|| {
        let uid = p.calendars.iter().map(|c| c.uid).chain(p.resource_calendars.iter().map(|c| c.uid)).max().unwrap_or(0) + 1;
        p.calendars.push(Calendar { uid, name: "24 Hours (elapsed durations)".into(), days: std::array::from_fn(|_| vec![("00:00".into(), "24:00".into())]),
            holidays: vec![], special: vec![], exceptions: vec![] });
        uid
    });
    let mut names = Vec::new();
    let mut uids = BTreeSet::new();
    for t in p.tasks.iter_mut().filter(|t| t.elapsed && !t.summary && !t.milestone && t.duration > 0) {
        t.calendar = Some(around);
        uids.insert(t.uid);
        names.push(label(t));
    }
    let lagged: Vec<String> = p.tasks.iter().filter(|t| t.links.iter().any(|l| l.lag != 0 && l.lag_kind == LagKind::Work && uids.contains(&l.uid))).map(label).collect();
    p.notes.push(format!("{} a duration in elapsed time (calendar days) and use a 24-hour calendar: {}.{}", if names.len() == 1 { "1 task has".to_owned() } else { format!("{} tasks have", names.len()) }, some(&names),
        if lagged.is_empty() { String::new() } else { format!(" SAM counts the lags after them on that calendar too: check the links into {}.", some(&lagged)) }));
}

fn minute_of(text: &str) -> Option<i64> {
    let (h, m) = text.split_once(':')?;
    Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
}
/// The working minutes of `calendar` from `from` to `to`; negative when `to` is earlier. None beyond a century.
pub(crate) fn work_between(calendar: &Calendar, from: NaiveDateTime, to: NaiveDateTime) -> Option<i64> {
    if to < from {
        return work_between(calendar, to, from).map(|m| -m);
    }
    if (to - from).num_days() > 36_525 {
        return None;
    }
    let mut total = 0;
    let mut day = from.date();
    while day <= to.date() {
        let shifts = calendar.special.iter().rev().find(|(d, _)| *d == day).map(|(_, s)| s.as_slice())
.unwrap_or_else(|| if calendar.holidays.contains(&day) { &[] } else { &calendar.days[day.weekday().num_days_from_sunday() as usize] });
        let clock = |at: NaiveDateTime| i64::from(at.hour()) * 60 + i64::from(at.minute());
        let (lo, hi) = (if day == from.date() { clock(from) } else { 0 }, if day == to.date() { clock(to) } else { 1440 });
        total += shifts.iter().filter_map(|(a, b)| Some((minute_of(b)?.min(hi) - minute_of(a)?.max(lo)).max(0))).sum::<i64>();
        day = day.succ_opt()?;
    }
    Some(total)
}

/// Lags in elapsed time (calendar days) and in percent of the predecessor, as the working time SAM's links hold. An elapsed lag is
/// the working time, on the predecessor's calendar, between the predecessor's date in the file and that date plus the lag, so the
/// link holds the same date as in the file.
fn lags(p: &mut Project) {
    struct Before { duration: i64, calendar: Option<usize>, start: Option<NaiveDateTime>, finish: Option<NaiveDateTime> }
    let read = |text: &Option<String>| text.as_deref().and_then(|t| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").ok());
    let calendar_at = |uid: i64| p.calendars.iter().position(|c| c.uid == uid);
    let tasks: BTreeMap<i64, Before> = p.tasks.iter().map(|t| (t.uid, Before {
        duration: if t.milestone { 0 } else { t.duration },
        calendar: t.calendar.filter(|c| *c >= 0).and_then(calendar_at).or_else(|| calendar_at(p.default_calendar)),
        start: read(&t.actual_start).or_else(|| read(&t.file_start)),
        finish: read(&t.actual_finish).or_else(|| read(&t.file_finish)),
    })).collect();
    let week = p.minutes_per_week.max(1);
    let (mut elapsed, mut percent, mut scaled) = (Vec::new(), Vec::new(), Vec::new());
    for t in &mut p.tasks {
        let name = label(t);
        for l in t.links.iter_mut().filter(|l| l.lag_kind != LagKind::Work) {
            let Some(before) = tasks.get(&l.uid) else { continue };
            let kind = std::mem::take(&mut l.lag_kind);
            if matches!(kind, LagKind::Percent | LagKind::ElapsedPercent) {
                l.lag = (before.duration as f64 * l.lag as f64 / 100.).round() as i64;
                percent.push(name.clone());
            }
            if matches!(kind, LagKind::Elapsed | LagKind::ElapsedPercent) && l.lag != 0 {
                // Finish-to-start and finish-to-finish links count from the predecessor's finish, the others from its start.
                let anchor = if matches!(l.kind, 0 | 1) { before.finish } else { before.start };
                let worked = anchor.zip(before.calendar).and_then(|(at, c)| work_between(&p.calendars[c], at, at.checked_add_signed(Duration::minutes(l.lag))?));
                match worked {
                    Some(minutes) => l.lag = minutes,
                    None => {
                        l.lag = (l.lag as f64 * week as f64 / 10_080.).round() as i64;
                        scaled.push(name.clone());
                    }
                }
                elapsed.push(name.clone());
            }
        }
    }
    if !elapsed.is_empty() {
        p.notes.push(format!("{} a lag in elapsed time (calendar days): the links into {}. SAM counts a lag in working time, so each became the working time up to the same date. Check them if the work before them moves.",
            if elapsed.len() == 1 { "1 link has".to_owned() } else { format!("{} links have", elapsed.len()) }, some(&elapsed)));
    }
    if !scaled.is_empty() {
        p.notes.push(format!("The file holds no date to count {} of those lags from, so a share of the working week was used: {}.", scaled.len(), some(&scaled)));
    }
    if !percent.is_empty() {
        p.notes.push(format!("{} a lag in percent of the task before: the links into {}. Each became that share of the task's duration in hours.",
            if percent.len() == 1 { "1 link has".to_owned() } else { format!("{} links have", percent.len()) }, some(&percent)));
    }
}

/// SAM's WBS levels carry no links, so a link on a summary task goes to the tasks inside it: into those that start it, out of those
/// that end it (out of its earliest one for a link from its start).
fn summary_links(p: &mut Project) {
    let summaries: BTreeSet<i64> = p.tasks.iter().filter(|t| t.summary && !project_row(t)).map(|t| t.uid).collect();
    if !p.tasks.iter().any(|t| t.links.iter().any(|l| summaries.contains(&t.uid) || summaries.contains(&l.uid))) {
        return;
    }
    // The tasks inside each summary task, at any depth.
    let inside: BTreeMap<i64, Vec<usize>> = p.tasks.iter().enumerate().filter(|(_, t)| summaries.contains(&t.uid)).map(|(i, s)| {
        (s.uid, (i + 1..p.tasks.len()).take_while(|k| p.tasks[*k].outline_level > s.outline_level).filter(|k| !p.tasks[*k].summary).collect())
    }).collect();
    let uids = |rows: &[usize]| rows.iter().map(|k| p.tasks[*k].uid).collect::<BTreeSet<i64>>();
    let or_all = |some: Vec<usize>, all: &[usize]| if some.is_empty() { all.to_vec() } else { some };
    // Nothing inside holds their start back.
    let first = |rows: &[usize]| {
        let own = uids(rows);
        or_all(rows.iter().copied().filter(|k| !p.tasks[*k].links.iter().any(|l| own.contains(&l.uid) && matches!(l.kind, 1 | 3) && l.lag >= 0)).collect(), rows)
    };
    // Nothing inside follows their finish.
    let last = |rows: &[usize]| {
        let followed: BTreeSet<i64> = rows.iter().flat_map(|k| p.tasks[*k].links.iter()).filter(|l| matches!(l.kind, 0 | 1) && l.lag >= 0).map(|l| l.uid).collect();
        or_all(rows.iter().copied().filter(|k| !followed.contains(&p.tasks[*k].uid)).collect(), rows)
    };
    let earliest = |rows: &[usize]| rows.iter().copied().filter(|k| p.tasks[*k].file_start.is_some()).min_by_key(|k| p.tasks[*k].file_start.clone()).or_else(|| first(rows).first().copied()).into_iter().collect::<Vec<_>>();
    let mut added: BTreeMap<usize, Vec<Link>> = BTreeMap::new();
    let (mut moved, mut left) = (Vec::new(), Vec::new());
    for (i, t) in p.tasks.iter().enumerate() {
        for l in &t.links {
            let (into, out_of) = (inside.get(&t.uid), inside.get(&l.uid));
            if into.is_none() && out_of.is_none() {
                continue;
            }
            let to = match into { Some(rows) if matches!(l.kind, 1 | 3) => first(rows), Some(rows) => last(rows), None => vec![i] };
            let from: Vec<i64> = match out_of {
                Some(rows) => if matches!(l.kind, 0 | 1) { last(rows) } else { earliest(rows) }.iter().map(|k| p.tasks[*k].uid).collect(),
                None => vec![l.uid],
            };
            // A summary task linked with a task inside itself says nothing SAM can use.
            let nested = to.iter().any(|k| from.contains(&p.tasks[*k].uid));
            if to.is_empty() || from.is_empty() || nested || to.len() * from.len() > MOST_LINKS {
                left.push(label(t));
                continue;
            }
            moved.push(label(t));
            for k in to {
                let rows = added.entry(k).or_default();
                for uid in &from {
                    if !rows.iter().any(|r| r.uid == *uid && r.kind == l.kind) {
                        rows.push(Link { uid: *uid, ..l.clone() });
                    }
                }
            }
        }
    }
    for t in &mut p.tasks {
        if summaries.contains(&t.uid) {
            t.links.clear();
        } else {
            t.links.retain(|l| !summaries.contains(&l.uid));
        }
    }
    for (k, links) in added {
        for l in links {
            if !p.tasks[k].links.iter().any(|r| r.uid == l.uid && r.kind == l.kind) {
                p.tasks[k].links.push(l);
            }
        }
    }
    if !moved.is_empty() {
        p.notes.push(format!("{} on a summary task and moved to the tasks inside it, because SAM's WBS levels carry no links: the links into {}.",
            if moved.len() == 1 { "1 link was".to_owned() } else { format!("{} links were", moved.len()) }, some(&moved)));
    }
    if !left.is_empty() {
        p.notes.push(format!("{} on a summary task could not be moved to the tasks inside it and left out: the links into {}. Add the logic by hand.",
            if left.len() == 1 { "1 link".to_owned() } else { format!("{} links", left.len()) }, some(&left)));
    }
}

/// A constraint without its date, or of a type Microsoft Project does not define, holds nothing. A task under way without an actual
/// start takes the start the file shows.
fn constraints(p: &mut Project) {
    let (mut undated, mut started) = (Vec::new(), Vec::new());
    for t in p.tasks.iter_mut().filter(|t| !t.summary && !(t.uid == 0 || t.outline_level == 0)) {
        if t.constraint > 7 || t.constraint >= 2 && t.constraint_date.is_none() {
            t.constraint = 0;
            undated.push(label(t));
        }
        if t.percent > 0 && t.actual_start.is_none() && t.actual_finish.is_none() && t.file_start.is_some() {
            t.actual_start.clone_from(&t.file_start);
            started.push(label(t));
        }
    }
    if !undated.is_empty() {
        p.notes.push(format!("{} no usable date and left out: {}.", if undated.len() == 1 { "1 constraint had".to_owned() } else { format!("{} constraints had", undated.len()) }, some(&undated)));
    }
    if !started.is_empty() {
        p.notes.push(format!("{} progress but no actual start, so the start in the file was used: {}.", if started.len() == 1 { "1 task has".to_owned() } else { format!("{} tasks have", started.len()) }, some(&started)));
    }
}

/// The remaining work of a task under way starts where Microsoft Project takes it up again: SAM starts it at the data date, and a
/// Microsoft Project file seldom has one of its own (a status date), so it would start again at the project start.
fn under_way(p: &mut Project) {
    for t in p.tasks.iter_mut() {
        let holds = t.actual_start.is_some() && t.actual_finish.is_none() && t.percent > 0 && t.percent < 100 && !t.milestone;
        t.resume = t.resume.take().filter(|r| holds && t.actual_start.as_ref().is_some_and(|s| r > s));
    }
}

/// Tasks whose work stops and starts again in Microsoft Project: the working time between their dates is longer than their
/// duration. SAM keeps a task's work in one piece, so the report names them.
fn split(p: &mut Project) {
    let read = |text: &Option<String>| text.as_deref().and_then(|t| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").ok());
    let names: Vec<String> = p.tasks.iter().filter(|t| !t.summary && !project_row(t) && !t.milestone && !t.by_resource && t.duration > 0 && t.percent == 0 && t.sam.is_none())
.filter(|t| {
            let calendar = p.calendars.iter().find(|c| c.uid == t.calendar.filter(|c| *c >= 0).unwrap_or(p.default_calendar));
            calendar.zip(read(&t.file_start).zip(read(&t.file_finish))).and_then(|(c, (from, to))| work_between(c, from, to)).is_some_and(|worked| worked > t.duration + 1)
        })
.map(label).collect();
    if !names.is_empty() {
        p.notes.push(format!("{} split in the file: work stops and starts again. SAM keeps a task's work in one piece, so {} earlier: {}.",
            if names.len() == 1 { "1 task is".to_owned() } else { format!("{} tasks are", names.len()) }, if names.len() == 1 { "it finishes" } else { "they finish" }, some(&names)));
    }
}

/// The calendar a resource works: its base calendar with the days and dates it sets itself. None when the file gives it none.
fn worked(p: &Project, calendar: Option<i64>) -> Option<Calendar> {
    let uid = calendar?;
    let base = |uid: i64| p.calendars.iter().find(|c| c.uid == uid);
    if let Some(c) = base(uid) {
        return Some(c.clone());
    }
    let own = p.resource_calendars.iter().find(|c| c.uid == uid)?;
    let from = own.base.and_then(base).or_else(|| base(p.default_calendar))?;
    let set: BTreeSet<chrono::NaiveDate> = own.holidays.iter().copied().chain(own.special.iter().map(|(d, _)| *d)).collect();
    Some(Calendar {
        uid,
        name: own.name.clone(),
        days: std::array::from_fn(|n| own.days[n].clone().unwrap_or_else(|| from.days[n].clone())),
        holidays: from.holidays.iter().filter(|d| !set.contains(d)).chain(&own.holidays).copied().collect(),
        special: from.special.iter().filter(|(d, _)| !set.contains(d)).chain(&own.special).cloned().collect(),
        exceptions: from.exceptions.iter().chain(&own.exceptions).cloned().collect(),
    })
}

/// A task without a calendar of its own is worked on its resources' calendars in Microsoft Project. When they all keep the same
/// working times and those are not the project's, the task takes that calendar; when they differ from each other, it comes in as
/// Resource Dependent, so each resource works its own.
fn own_shifts(p: &mut Project) {
    let same = |a: &Calendar, b: &Calendar| a.days == b.days && a.holidays == b.holidays && a.special == b.special;
    let Some(project) = p.calendars.iter().find(|c| c.uid == p.default_calendar).cloned() else { return };
    let crews: BTreeMap<i64, Calendar> = p.resources.iter().filter(|r| r.kind == 1).map(|r| {
        let mut c = worked(p, r.calendar).unwrap_or_else(|| project.clone());
        if c.name.trim().is_empty() || c.name.starts_with("Calendar ") {
            c.name.clone_from(&r.name);
        }
        (r.uid, c)
    }).collect();
    let mut of_task: BTreeMap<i64, Vec<&Calendar>> = BTreeMap::new();
    for a in p.assignments.iter().filter(|a| a.work > 0) {
        if let Some(c) = crews.get(&a.resource_uid) {
            of_task.entry(a.task_uid).or_default().push(c);
        }
    }
    let mut next = p.calendars.iter().map(|c| c.uid).chain(p.resource_calendars.iter().map(|c| c.uid)).max().unwrap_or(0) + 1;
    let mut added: Vec<Calendar> = Vec::new();
    let (mut placed, mut mixed) = (Vec::new(), Vec::new());
    for t in p.tasks.iter_mut().filter(|t| t.sam.is_none() && !t.milestone && !t.summary && t.duration > 0 && t.calendar.is_none_or(|c| c < 0)) {
        let Some(used) = of_task.get(&t.uid) else { continue };
        let first = used[0];
        if used.iter().any(|c| !same(c, first)) {
            t.by_resource = true;
            mixed.push(label(t));
        } else if !same(first, &project) {
            let known = p.calendars.iter().chain(&added).find(|c| same(c, first)).map(|c| c.uid);
            t.calendar = Some(known.unwrap_or_else(|| {
                added.push(Calendar { uid: next, ..first.clone() });
                next += 1;
                next - 1
            }));
            placed.push(label(t));
        }
    }
    p.calendars.extend(added);
    if !placed.is_empty() {
        p.notes.push(format!("{} worked on the calendar of {} resources, as in Microsoft Project, and took that calendar: {}.",
            if placed.len() == 1 { "1 task is".to_owned() } else { format!("{} tasks are", placed.len()) }, if placed.len() == 1 { "its" } else { "their" }, some(&placed)));
    }
    if !mixed.is_empty() {
        p.notes.push(format!("{} worked by resources on different calendars and came in as Resource Dependent, so each resource works its own: {}.",
            if mixed.len() == 1 { "1 task is".to_owned() } else { format!("{} tasks are", mixed.len()) }, some(&mixed)));
    }
}

/// Assignments on summary tasks (a WBS level keeps no resources) and to a task or resource the file does not hold are left out;
/// a resource assigned to one task more than once is one assignment with all the work.
fn assignments(p: &mut Project) {
    if p.assignments.is_empty() {
        return;
    }
    let summaries: BTreeSet<i64> = p.tasks.iter().filter(|t| t.summary || t.uid == 0 || t.outline_level == 0).map(|t| t.uid).collect();
    let tasks: BTreeMap<i64, String> = p.tasks.iter().map(|t| (t.uid, label(t))).collect();
    let resources: BTreeSet<i64> = p.resources.iter().map(|r| r.uid).collect();
    let (mut on_summary, mut nowhere, mut joined) = (Vec::new(), 0, Vec::new());
    let mut kept: Vec<super::Assignment> = Vec::with_capacity(p.assignments.len());
    let mut place: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for a in std::mem::take(&mut p.assignments) {
        let Some(name) = tasks.get(&a.task_uid).filter(|_| resources.contains(&a.resource_uid)) else {
            nowhere += 1;
            continue;
        };
        if summaries.contains(&a.task_uid) {
            on_summary.push(name.clone());
            continue;
        }
        if let Some(&at) = place.get(&(a.task_uid, a.resource_uid)) {
            let first = &mut kept[at];
            let left = |x: &super::Assignment| x.remaining.unwrap_or_else(|| x.work - x.actual.unwrap_or(0)).max(0);
            first.remaining = Some(left(first) + left(&a));
            first.actual = Some(first.actual.unwrap_or(0) + a.actual.unwrap_or(0));
            first.work += a.work;
            let number = |v: &Option<String>| v.as_deref().and_then(|v| v.trim().parse::<f64>().ok());
            if let (Some(x), Some(y)) = (number(&first.units), number(&a.units)) {
                first.units = Some(format!("{}", x + y));
            }
            if let (Some(x), Some(y)) = (number(&first.actual_cost), number(&a.actual_cost)) {
                first.actual_cost = Some(format!("{}", x + y));
            }
            joined.push(name.clone());
            continue;
        }
        place.insert((a.task_uid, a.resource_uid), kept.len());
        kept.push(a);
    }
    p.assignments = kept;
    if !on_summary.is_empty() {
        p.notes.push(format!("{} on a summary task and left out, because SAM's WBS levels carry no resources: {}. Assign the work to the tasks inside.",
            if on_summary.len() == 1 { "1 assignment is".to_owned() } else { format!("{} assignments are", on_summary.len()) }, some(&on_summary)));
    }
    if nowhere > 0 {
        p.notes.push(format!("{} a task or resource that was not imported and left out.", if nowhere == 1 { "1 assignment names".to_owned() } else { format!("{nowhere} assignments name") }));
    }
    if !joined.is_empty() {
        p.notes.push(format!("A resource assigned to one task more than once became one assignment with all the work: {}.", some(&joined)));
    }
}
