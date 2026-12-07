//! Deliberate marks: items a planner says are right on purpose (a contract date, a supplier's lead time), each with a
//! reason. Kept in `<workspace folder>\schedule-health\<project id>.json` (version 1), beside the workspace and not in
//! the project, so marking never changes the schedule. A mark is not a waiver: a marked item is still counted, and
//! every output shows it as deliberate with the reason. A file saved by a newer SAM is refused, never overwritten.
use super::report::{Mark, MarkSubject};
use crate::Result;
use crate::shared_records::{self as sr, Kind, RecordStore, SharedRecords};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "schedule-health";
pub const MARKS_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct MarksFile {
    version: u32,
    project: String,
    marks: Vec<Mark>,
}

/// The folder the marks of every project of the workspace are kept in, beside the workspace file.
pub fn folder(workspace_db: &Path) -> PathBuf {
    workspace_db.parent().map(Path::to_path_buf).unwrap_or_default().join(FOLDER)
}

/// The file of one project's marks (the project ID made safe for a file name).
pub fn path_for(workspace_db: &Path, project_id: &str) -> PathBuf {
    path_in_folder(&workspace_db.parent().map(Path::to_path_buf).unwrap_or_default(), project_id)
}

/// The same file from the workspace's folder: the one rule every reader of the marks uses (Schedule Reports' Open Ends
/// read it here, so a project ID with a space finds its marks).
pub fn path_in_folder(workspace_folder: &Path, project_id: &str) -> PathBuf {
    let safe: String = project_id.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
    workspace_folder.join(FOLDER).join(format!("{safe}.json"))
}

/// The time now, UTC, `YYYY-MM-DD HH:MM`.
pub fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M").to_string()
}

fn read_file(path: &Path, project_id: &str) -> Result<Vec<Mark>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}: this is not a Schedule Health marks file ({e}).", path.display()))?;
    let version = value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0);
    if version > u64::from(MARKS_VERSION) {
        return Err(format!(
            "{}: this marks file was saved by a newer SAM Scheduler (version {version}); this one reads version {MARKS_VERSION}. Update SAM Scheduler to open it. The file was not changed.",
            path.display()
));
    }
    let file: MarksFile = serde_json::from_value(value).map_err(|e| format!("{}: this is not a Schedule Health marks file ({e}).", path.display()))?;
    if file.project != project_id {
        return Err(format!("{}: these marks belong to project {}, not {project_id}.", path.display(), file.project));
    }
    Ok(file.marks)
}

/// The marks of a project; none when it has never had one. A marks file from a newer SAM is refused in plain words.
pub fn load(workspace_db: &Path, project_id: &str) -> Result<Vec<Mark>> {
    read_file(&path_for(workspace_db, project_id), project_id)
}

fn save(workspace_db: &Path, project_id: &str, marks: &[Mark]) -> Result<()> {
    let path = path_for(workspace_db, project_id);
    // Refuse before writing when the file already there is newer or foreign.
    read_file(&path, project_id)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let file = MarksFile { version: MARKS_VERSION, project: project_id.to_owned(), marks: marks.to_vec() };
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    // Written whole beside the target and renamed into place, so an interrupted save never leaves half a file.
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, &bytes).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("{}: {e}", path.display())
    })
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

/// Mark an item deliberate with a reason, replacing an earlier mark of the same item. Writes only the marks file.
pub fn add(workspace_db: &Path, project_id: &str, check: u32, subject: MarkSubject, reason: &str, by: &str) -> Result<Mark> {
    let new = build_mark(check, subject, reason, by)?;
    let marks = with_mark(load(workspace_db, project_id)?, &new);
    save(workspace_db, project_id, &marks)?;
    Ok(new)
}

/// Remove a mark (Remove Mark). Returns whether there was one.
pub fn remove(workspace_db: &Path, project_id: &str, check: u32, subject: &MarkSubject) -> Result<bool> {
    let mut marks = load(workspace_db, project_id)?;
    let before = marks.len();
    marks.retain(|m| !(m.check == check && &m.subject == subject));
    if marks.len() == before {
        return Ok(false);
    }
    save(workspace_db, project_id, &marks)?;
    Ok(true)
}

/// Who is marking: the operating system user, as the other records SAM keeps beside a project name them.
pub fn actor() -> String {
    sam_storage::locks::local_actor()
}

/// Mark an item deliberate, by the operating system user, now (the desktop's OK in Mark as Deliberate).
pub fn mark(workspace: &Path, project_id: &str, check: u32, subject: MarkSubject, reason: &str) -> Result<()> {
    add(workspace, project_id, check, subject, reason, &actor()).map(|_| ())
}

/// Take a mark back (Remove Mark); a mark that is not there is not an error.
pub fn unmark(workspace: &Path, project_id: &str, check: u32, subject: &MarkSubject) -> Result<()> {
    remove(workspace, project_id, check, subject).map(|_| ())
}

// ---- The same marks through the records interface (a local workspace's file, or the shared server) ----

/// The project's marks as a shared record: the body is the same JSON as the local file.
fn load_shared(records: &dyn SharedRecords, project_id: &str) -> Result<(Vec<Mark>, Option<i64>)> {
    let Some(stored) = records.read(Kind::HealthMarks, sr::MARKS_NAME)? else { return Ok((vec![], None)) };
    let file: MarksFile = sr::parse_body(Kind::HealthMarks, &stored)?;
    if file.version > MARKS_VERSION {
        return Err(format!(
            "The shared marks were saved by a newer SAM Scheduler (version {}); this one reads version {MARKS_VERSION}. Update SAM Scheduler to open them. Nothing was changed.",
            file.version
));
    }
    if file.project != project_id {
        return Err(format!("The shared marks belong to project {}, not {project_id}.", file.project));
    }
    Ok((file.marks, Some(stored.revision)))
}

fn save_shared(records: &dyn SharedRecords, project_id: &str, marks: &[Mark], expected: Option<i64>) -> Result<()> {
    let file = MarksFile { version: MARKS_VERSION, project: project_id.to_owned(), marks: marks.to_vec() };
    records.write(Kind::HealthMarks, sr::MARKS_NAME, expected, &sr::body_of(&file)?, None).map(|_| ())
}

/// The marks of a project through its store; none when it has never had one.
pub fn load_in(store: &RecordStore, project_id: &str) -> Result<Vec<Mark>> {
    match store {
        RecordStore::Local(workspace) => load(workspace, project_id),
        RecordStore::Shared(records) => load_shared(records.as_ref(), project_id).map(|(marks, _)| marks),
    }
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
    match store {
        RecordStore::Local(workspace) => add(workspace, project_id, check, subject, reason, by),
        RecordStore::Shared(records) => {
            let new = build_mark(check, subject, reason, by)?;
            change_shared(records.as_ref(), project_id, |marks| Some(with_mark(marks, &new)))?;
            Ok(new)
        }
    }
}

/// `remove` through a store. Returns whether there was a mark.
pub fn remove_in(store: &RecordStore, project_id: &str, check: u32, subject: &MarkSubject) -> Result<bool> {
    match store {
        RecordStore::Local(workspace) => remove(workspace, project_id, check, subject),
        RecordStore::Shared(records) => change_shared(records.as_ref(), project_id, |mut marks| {
            let before = marks.len();
            marks.retain(|m| !(m.check == check && &m.subject == subject));
            (marks.len() != before).then_some(marks)
        }),
    }
}

/// `mark` through a store, by the person at this computer.
pub fn mark_in(store: &RecordStore, project_id: &str, check: u32, subject: MarkSubject, reason: &str) -> Result<()> {
    add_in(store, project_id, check, subject, reason, &actor()).map(|_| ())
}

/// `unmark` through a store; a mark that is not there is not an error.
pub fn unmark_in(store: &RecordStore, project_id: &str, check: u32, subject: &MarkSubject) -> Result<()> {
    remove_in(store, project_id, check, subject).map(|_| ())
}
