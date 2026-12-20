//! Deliberate marks: items a planner says are right on purpose (a contract date, a supplier's lead time), each with a
//! reason. Kept as one record per project (`health-marks`, body version 1) in the workspace's own database, or on the
//! shared server, and not in the project, so marking never changes the schedule. A mark is not a waiver: a marked item
//! is still counted, and every output shows it as deliberate with the reason. A record saved by a newer SAM is refused,
//! never overwritten.
use super::report::{Mark, MarkSubject};
use crate::Result;
use crate::shared_records::{self as sr, Kind, RecordStore, SharedRecords};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MARKS_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct MarksFile {
    version: u32,
    project: String,
    marks: Vec<Mark>,
}

/// The time now, UTC, labelled: `YYYY-MM-DD HH:MM UTC`. Every time SAM records in a saved record (a mark, a saved analysis,
/// a submission pack, a shared record) is written this way, so the zone is never a guess.
pub fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string()
}

/// The checks an item can be marked on (the 12 that list items) and the kind of subject each takes.
pub fn check_takes_relationships(check: u32) -> Option<bool> {
    match check {
        2..=4 => Some(true),
        1 | 5..=11 | 14 => Some(false),
        _ => None,
    }
}

/// A mark as it would be kept: the reason and the subject checked, the time and the person put on it.
fn build_mark(check: u32, subject: MarkSubject, reason: &str, by: &str) -> Result<Mark> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err("Give the reason it is deliberate: the reviewer reads it beside the item.".into());
    }
    sam_domain::safe_files::refuse_disguising("The reason", reason)?;
    sam_domain::safe_files::refuse_disguising("The name of the person", by)?;
    let relationship = matches!(subject, MarkSubject::Relationship { .. });
    match check_takes_relationships(check) {
        None => return Err(format!("Check {check} lists no items to mark. Items can be marked on checks 1 to 11 and 14.")),
        Some(wants) if wants != relationship => {
            return Err(if wants {
                format!("Check {check} lists relationships: name the predecessor, the successor and the type.")
            } else {
                format!("Check {check} lists activities: name the activity.")
            });
        }
        Some(_) => {}
    }
    Ok(Mark { check, subject, reason: reason.to_owned(), by: by.to_owned(), at: now() })
}

/// The marks with the new one in place of any earlier mark of the same item.
fn with_mark(mut marks: Vec<Mark>, new: &Mark) -> Vec<Mark> {
    marks.retain(|m| !(m.check == new.check && m.subject == new.subject));
    marks.push(new.clone());
    marks.sort_by(|a, b| (a.check, &a.subject).cmp(&(b.check, &b.subject)));
    marks
}

/// Who is marking: the operating system user, as the other records SAM keeps beside a project name them.
pub fn actor() -> String {
    crate::local_actor()
}

/// The marks of a project in a local workspace; none when it has never had one.
pub fn load(workspace_db: &Path, project_id: &str) -> Result<Vec<Mark>> {
    load_in(&RecordStore::local(workspace_db), project_id)
}

/// Mark an item deliberate with a reason in a local workspace, replacing an earlier mark of the same item.
pub fn add(workspace_db: &Path, project_id: &str, check: u32, subject: MarkSubject, reason: &str, by: &str) -> Result<Mark> {
    add_in(&RecordStore::local(workspace_db), project_id, check, subject, reason, by)
}

/// Remove a mark (Remove Mark) in a local workspace. Returns whether there was one.
pub fn remove(workspace_db: &Path, project_id: &str, check: u32, subject: &MarkSubject) -> Result<bool> {
    remove_in(&RecordStore::local(workspace_db), project_id, check, subject)
}

/// Mark an item deliberate, by the operating system user, now (the desktop's OK in Mark as Deliberate).
pub fn mark(workspace: &Path, project_id: &str, check: u32, subject: MarkSubject, reason: &str) -> Result<()> {
    add(workspace, project_id, check, subject, reason, &actor()).map(|_| ())
}

/// Take a mark back (Remove Mark); a mark that is not there is not an error.
pub fn unmark(workspace: &Path, project_id: &str, check: u32, subject: &MarkSubject) -> Result<()> {
    remove(workspace, project_id, check, subject).map(|_| ())
}

// ---- The marks through the records interface (the local workspace's database, or the shared server) ----

/// The project's marks as a shared record: the body is the same JSON as the local file.
fn load_shared(records: &dyn SharedRecords, project_id: &str) -> Result<(Vec<Mark>, Option<i64>)> {
    let Some(stored) = records.read(Kind::HealthMarks, sr::MARKS_NAME)? else { return Ok((vec![], None)) };
    let file: MarksFile = sr::parse_body(Kind::HealthMarks, &stored)?;
    if file.version > MARKS_VERSION {
        return Err(format!(
            "The saved marks were saved by a newer SAM Scheduler (version {}); this one reads version {MARKS_VERSION}. Update SAM Scheduler to open them. Nothing was changed.",
            file.version
));
    }
    if file.project != project_id {
        return Err(format!("The saved marks belong to project {}, not {project_id}.", file.project));
    }
    Ok((file.marks, Some(stored.revision)))
}

fn save_shared(records: &dyn SharedRecords, project_id: &str, marks: &[Mark], expected: Option<i64>) -> Result<()> {
    let file = MarksFile { version: MARKS_VERSION, project: project_id.to_owned(), marks: marks.to_vec() };
    records.write(Kind::HealthMarks, sr::MARKS_NAME, expected, &sr::body_of(&file)?, None).map(|_| ())
}

/// The marks of a project through its store; none when it has never had one.
pub fn load_in(store: &RecordStore, project_id: &str) -> Result<Vec<Mark>> {
    load_shared(store.records(project_id).as_ref(), project_id).map(|(marks, _)| marks)
}

/// How many times a mark change reads again and applies itself on what someone else saved meanwhile.
const MERGE_ATTEMPTS: usize = 3;

/// Change the marks on a shared project: read, apply `change` (which returns whether anything changed), write what was
/// read; when someone else saved in between, read again and apply the same change on their marks (a mark is one item
/// among many, so two people marking different items both keep theirs).
fn change_shared(records: &dyn SharedRecords, project_id: &str, mut change: impl FnMut(Vec<Mark>) -> Option<Vec<Mark>>) -> Result<bool> {
    let mut last = String::new();
    for _ in 0..MERGE_ATTEMPTS {
        let (marks, revision) = load_shared(records, project_id)?;
        let Some(next) = change(marks) else { return Ok(false) };
        match save_shared(records, project_id, &next, revision) {
            Ok(()) => return Ok(true),
            Err(e) if sr::is_stale(&e) => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

/// `add` through a store. A shared project's mark carries the person's name in `by`.
pub fn add_in(store: &RecordStore, project_id: &str, check: u32, subject: MarkSubject, reason: &str, by: &str) -> Result<Mark> {
    let new = build_mark(check, subject, reason, by)?;
    change_shared(store.records(project_id).as_ref(), project_id, |marks| Some(with_mark(marks, &new)))?;
    Ok(new)
}

/// `remove` through a store. Returns whether there was a mark.
pub fn remove_in(store: &RecordStore, project_id: &str, check: u32, subject: &MarkSubject) -> Result<bool> {
    change_shared(store.records(project_id).as_ref(), project_id, |mut marks| {
        let before = marks.len();
        marks.retain(|m| !(m.check == check && &m.subject == subject));
        (marks.len() != before).then_some(marks)
    })
}

/// `mark` through a store, by the person at this computer.
pub fn mark_in(store: &RecordStore, project_id: &str, check: u32, subject: MarkSubject, reason: &str) -> Result<()> {
    add_in(store, project_id, check, subject, reason, &actor()).map(|_| ())
}

/// `unmark` through a store; a mark that is not there is not an error.
pub fn unmark_in(store: &RecordStore, project_id: &str, check: u32, subject: &MarkSubject) -> Result<()> {
    remove_in(store, project_id, check, subject).map(|_| ())
}
