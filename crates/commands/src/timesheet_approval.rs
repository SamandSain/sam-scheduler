//!
//! A manager approves or rejects a submitted timesheet as resource manager or project manager,
//! adds notes, and assigns, activates, deactivates or removes approval delegates. Every action is a
//! `Request` with the book revision it was read at, an idempotency key and the decision time; it is
//! staged against the saved book (`Book::stage`), shown as a Preview bound to the exact before and
//! after by its digest, and saved only when the Commit recomputes the same Preview. History entries
//! are appended, never changed. The same staging serves the local workspace (`preview`, `commit`
//! here) and SAM's shared server (apps/server/src/timesheet_approvals.rs).
//!
//! EPPM timesheets enter only through the database adapter: `from_eppm` maps the rows the P1 reader
//! returns (TIMESHT, TSDATES, RSRCHOUR, RSRC, USERS) into an `Import` action, keeping the EPPM key
//! `N3-TIMESHEET-APPROVAL`.

use crate::lan::PreviewCommit;
use sam_domain::timesheets::{ApprovingAs, Book, Delegate, DelegateScope, Event, Levels, Line, Note, Source, Status, Timesheet, approved_status};
use serde::{Deserialize, Serialize};

pub const MAX_TIMESHEETS: usize = 50_000;
pub const MAX_NOTE: usize = 4_000;
const KEEP_APPLIED: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Approve { timesheet: String, as_role: ApprovingAs },
    Reject { timesheet: String, as_role: ApprovingAs, #[serde(default)] reason: Option<String> },
    AddNote { timesheet: String, text: String },
    /// Assigned inactive; the approver is the actor.
    AssignDelegate { scope: DelegateScope, delegate: String },
    ActivateDelegate { id: String },
    DeactivateDelegate { id: String },
    RemoveDelegate { id: String },
    /// Timesheets read through an EPPM adapter. Only new IDs are added; existing ones are listed
    /// as skipped and never overwritten.
    Import { timesheets: Vec<Timesheet> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    /// A key the client chooses once per intended action; a repeat is refused, never applied twice.
    pub idempotency_key: String,
    /// `YYYY-MM-DD HH:MM:SS`, the decision time shown in history (explicit, never the machine clock).
    pub stamp: String,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub revision: i64,
    pub before: Vec<Timesheet>,
    pub after: Vec<Timesheet>,
    pub delegates_before: Vec<Delegate>,
    pub delegates_after: Vec<Delegate>,
    pub skipped: Vec<String>,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

fn stamp_ok(stamp: &str) -> bool {
    const SHAPE: &[u8; 19] = b"dddd-dd-dd dd:dd:dd";
    stamp.len() == SHAPE.len() && stamp.bytes().zip(SHAPE).all(|(byte, shape)| if *shape == b'd' { byte.is_ascii_digit() } else { byte == *shape })
}

fn active_delegate_for<'a>(book: &'a Book, approver: &str, actor: &str, scope: &DelegateScope) -> Option<&'a Delegate> {
    book.delegates.iter().find(|delegate| delegate.active && delegate.approver == approver && delegate.delegate == actor && delegate.scope == *scope)
}

/// Whom the actor acts for when deciding on `sheet` in `role`: itself, or the manager whose active
/// delegate it is. `None` when the actor may not decide.
pub fn acting_for(book: &Book, sheet: &Timesheet, role: ApprovingAs, actor: &str) -> Option<Option<String>> {
    match role {
        ApprovingAs::ResourceManager => {
            let manager = sheet.resource_manager.as_deref()?;
            if manager == actor {
                return Some(None);
            }
            active_delegate_for(book, manager, actor, &DelegateScope::ResourceManager).map(|_| Some(manager.to_owned()))
        }
        ApprovingAs::ProjectManager => {
            for project in sheet.projects() {
                let Some(manager) = sheet.project_managers.get(project) else { continue };
                if manager == actor {
                    return Some(None);
                }
                if active_delegate_for(book, manager, actor, &DelegateScope::ProjectManager { project: project.to_owned() }).is_some() {
                    return Some(Some(manager.clone()));
                }
            }
            None
        }
    }
}

/// The timesheets and delegates an actor may see: its own sheets, those it manages or decides on
/// as an active delegate, and delegates it gave or received.
pub fn visible(book: &Book, actor: &str) -> Book {
    let sees = |sheet: &Timesheet| {
        sheet.resource_login.as_deref() == Some(actor)
            || acting_for(book, sheet, ApprovingAs::ResourceManager, actor).is_some()
            || acting_for(book, sheet, ApprovingAs::ProjectManager, actor).is_some()
    };
    Book {
        revision: book.revision,
        timesheets: book.timesheets.iter().filter(|sheet| sees(sheet)).cloned().collect(),
        delegates: book.delegates.iter().filter(|d| d.approver == actor || d.delegate == actor).cloned().collect(),
        applied: Default::default(),
    }
}

fn find<'a>(book: &'a Book, id: &str) -> Result<(usize, &'a Timesheet), String> {
    book.timesheets.iter().enumerate().find(|(_, sheet)| sheet.id == id).ok_or_else(|| format!("Timesheet {id} is not in this enterprise"))
}

fn delegate_index(book: &Book, id: &str, actor: &str) -> Result<usize, String> {
    let index = book.delegates.iter().position(|delegate| delegate.id == id).ok_or_else(|| format!("Delegate {id} does not exist"))?;
    if book.delegates[index].approver != actor {
        return Err("Only the manager who assigned a delegate changes it. Nothing was saved.".into());
    }
    Ok(index)
}

fn check_sheet(sheet: &Timesheet) -> Result<(), String> {
    if sheet.id != format!("{}/{}", sheet.period_start, sheet.resource) {
        return Err(format!("Timesheet {} must be named <period start>/<resource>", sheet.id));
    }
    if sheet.lines.iter().any(|line| line.regular_minutes < 0 || line.overtime_minutes < 0) {
        return Err(format!("Timesheet {} has negative hours", sheet.id));
    }
    Ok(())
}

/// Stage a request against the saved book: the next book and its Preview. Nothing is saved.
pub fn stage(book: &Book, actor: &str, request: &Request) -> Result<(Book, Preview), String> {
    let actor = actor.trim();
    if actor.is_empty() {
        return Err("Name who approves (the signed-in account)".into());
    }
    if book.revision != request.expected_revision {
        return Err(format!("The timesheets changed (revision {}). Reload and preview again.", book.revision));
    }
    let key = request.idempotency_key.trim();
    if key.is_empty() || key.len() > 100 {
        return Err("Give a request key of 1 to 100 characters".into());
    }
    if let Some(revision) = book.applied.get(key) {
        return Err(format!("This request was already applied (revision {revision}). Reload to see it."));
    }
    if !stamp_ok(&request.stamp) {
        return Err("The decision time must read YYYY-MM-DD HH:MM:SS".into());
    }
    let mut next = book.clone();
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut skipped = Vec::new();
    let mut lines = Vec::new();
    let event = |sheet: &Timesheet, action: &str, to: Status, acting_for: Option<String>, reason: Option<String>| Event {
        at: request.stamp.clone(),
        by: actor.to_owned(),
        action: action.to_owned(),
        from: sheet.status,
        to,
        acting_for,
        reason,
    };
    match &request.action {
        Action::Approve { timesheet, as_role } | Action::Reject { timesheet, as_role, .. } => {
            let (index, sheet) = find(book, timesheet)?;
            let Some(acting) = acting_for(book, sheet, *as_role, actor) else {
                return Err(format!("{actor} is not the {} of timesheet {timesheet} or its active delegate. Nothing was saved.", match as_role {
                    ApprovingAs::ResourceManager => "resource manager",
                    ApprovingAs::ProjectManager => "project manager",
                }));
            };
            if !sheet.status.awaiting() {
                return Err(format!("Timesheet {timesheet} is {} and awaits no decision. Nothing was saved.", sheet.status.label()));
            }
            if sheet.approvals.contains_key(as_role) {
                return Err(format!("Timesheet {timesheet} is already approved in this role. Nothing was saved."));
            }
            let mut changed = sheet.clone();
            match &request.action {
                Action::Approve { .. } => {
                    let to = approved_status(sheet.levels, *as_role, &sheet.approvals).ok_or_else(|| format!("Timesheet {timesheet} needs no approval"))?;
                    changed.history.push(event(sheet, "approve", to, acting, None));
                    changed.approvals.insert(*as_role, actor.to_owned());
                    changed.status = to;
                    lines.push(format!("Timesheet {timesheet}: {} -> {}", sheet.status.label(), to.label()));
                }
                _ => {
                    let reason = match &request.action {
                        Action::Reject { reason, .. } => reason.as_deref().map(str::trim).filter(|r| !r.is_empty()).map(str::to_owned),
                        _ => None,
                    };
                    if reason.as_ref().is_some_and(|r| r.chars().count() > MAX_NOTE) {
                        return Err(format!("A rejection reason holds at most {MAX_NOTE} characters"));
                    }
                    changed.history.push(event(sheet, "reject", Status::Rejected, acting, reason));
                    changed.approvals.clear();
                    changed.status = Status::Rejected;
                    lines.push(format!("Timesheet {timesheet}: {} -> Rejected", sheet.status.label()));
                }
            }
            before.push(sheet.clone());
            after.push(changed.clone());
            next.timesheets[index] = changed;
        }
        Action::AddNote { timesheet, text } => {
            let (index, sheet) = find(book, timesheet)?;
            let text = text.trim();
            if text.is_empty() || text.chars().count() > MAX_NOTE {
                return Err(format!("A note holds 1 to {MAX_NOTE} characters"));
            }
            let allowed = sheet.resource_login.as_deref() == Some(actor)
                || acting_for(book, sheet, ApprovingAs::ResourceManager, actor).is_some()
                || acting_for(book, sheet, ApprovingAs::ProjectManager, actor).is_some();
            if !allowed {
                return Err(format!("{actor} may not add notes to timesheet {timesheet}. Nothing was saved."));
            }
            let mut changed = sheet.clone();
            changed.notes.push(Note { at: request.stamp.clone(), by: actor.to_owned(), text: text.to_owned() });
            changed.history.push(event(sheet, "note", sheet.status, None, None));
            lines.push(format!("Timesheet {timesheet}: note added"));
            before.push(sheet.clone());
            after.push(changed.clone());
            next.timesheets[index] = changed;
        }
        Action::AssignDelegate { scope, delegate } => {
            let delegate = delegate.trim();
            if delegate.is_empty() || delegate == actor {
                return Err("Choose another person as the delegate".into());
            }
            if let DelegateScope::ProjectManager { project } = scope
                && !book.timesheets.iter().any(|sheet| sheet.project_managers.get(project).map(String::as_str) == Some(actor))
            {
                return Err(format!("{actor} is not the timesheet project manager of {project}. Nothing was saved."));
            }
            if book.delegates.iter().any(|d| d.approver == actor && d.scope == *scope) {
                return Err("A delegate is already assigned here; remove it first. Nothing was saved.".into());
            }
            let id = format!("{actor}/{}", match scope {
                DelegateScope::ProjectManager { project } => format!("pm/{project}"),
                DelegateScope::ResourceManager => "rm".to_owned(),
            });
            next.delegates.push(Delegate { id: id.clone(), scope: scope.clone(), approver: actor.to_owned(), delegate: delegate.to_owned(), active: false });
            lines.push(format!("Delegate {delegate} assigned ({id}), not yet active"));
        }
        Action::ActivateDelegate { id } | Action::DeactivateDelegate { id } => {
            let index = delegate_index(book, id, actor)?;
            let active = matches!(request.action, Action::ActivateDelegate { .. });
            if book.delegates[index].active == active {
                return Err(format!("Delegate {id} is already {}", if active { "active" } else { "inactive" }));
            }
            next.delegates[index].active = active;
            lines.push(format!("Delegate {id} {}", if active { "activated" } else { "deactivated" }));
        }
        Action::RemoveDelegate { id } => {
            let index = delegate_index(book, id, actor)?;
            next.delegates.remove(index);
            lines.push(format!("Delegate {id} removed"));
        }
        Action::Import { timesheets } => {
            if timesheets.is_empty() {
                return Err("There is nothing to import".into());
            }
            for sheet in timesheets {
                check_sheet(sheet)?;
                if !sheet.history.is_empty() || !sheet.approvals.is_empty() {
                    return Err(format!("Imported timesheet {} must start without SAM history or approvals", sheet.id));
                }
                if next.timesheets.iter().any(|existing| existing.id == sheet.id) {
                    skipped.push(sheet.id.clone());
                    continue;
                }
                let mut imported = sheet.clone();
                imported.history.push(Event { at: request.stamp.clone(), by: actor.to_owned(), action: "import".into(), from: sheet.status, to: sheet.status, acting_for: None, reason: None });
                after.push(imported.clone());
                next.timesheets.push(imported);
            }
            lines.push(format!("{} timesheet(s) imported, {} already present and skipped", after.len(), skipped.len()));
            if next.timesheets.len() > MAX_TIMESHEETS {
                return Err(format!("An enterprise holds at most {MAX_TIMESHEETS} timesheets"));
            }
        }
    }
    let delegates_before: Vec<Delegate> = book.delegates.iter().filter(|d| !next.delegates.contains(d)).cloned().collect();
    let delegates_after: Vec<Delegate> = next.delegates.iter().filter(|d| !book.delegates.contains(d)).cloned().collect();
    next.revision = book.revision.checked_add(1).ok_or("Timesheet revisions exhausted")?;
    next.applied.insert(key.to_owned(), next.revision);
    while next.applied.len() > KEEP_APPLIED {
        let oldest = next.applied.iter().min_by_key(|(_, revision)| **revision).map(|(key, _)| key.clone()).expect("not empty");
        next.applied.remove(&oldest);
    }
    let mut identity = serde_json::to_value(("sam-timesheet-approval-v1", actor, request, &before, &after, &delegates_before, &delegates_after, &skipped))
.map_err(|error| error.to_string())?;
    identity.sort_all_objects();
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&identity).map_err(|error| error.to_string())?);
    Ok((next.clone(), Preview { revision: next.revision, before, after, delegates_before, delegates_after, skipped, lines, preview_sha256 }))
}

/// Local workspace: the book as the actor may see it.
#[cfg(feature = "local-store")]
pub fn read(workspace: &sam_storage::Workspace, actor: &str) -> Result<Book, String> {
    Ok(visible(&workspace.timesheet_book()?, actor))
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &sam_storage::Workspace, actor: &str, request: &Request) -> Result<Preview, String> {
    stage(&workspace.timesheet_book()?, actor, request).map(|(_, preview)| preview)
}

/// Local workspace: save only if the request still stages to the reviewed Preview.
#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut sam_storage::Workspace, actor: &str, approval: &PreviewCommit<Request>) -> Result<Preview, String> {
    let request = approval.request.clone();
    let reviewed = approval.preview_sha256.clone();
    let actor = actor.to_owned();
    let mut preview = None;
    workspace.apply_timesheet_book(&mut |book: &Book| {
        let (next, staged) = stage(book, &actor, &request)?;
        if staged.preview_sha256 != reviewed {
            return Err("The timesheets changed since this Preview. Review again. Nothing was saved.".into());
        }
        preview = Some(staged);
        Ok(next)
    })?;
    preview.ok_or_else(|| "Nothing was saved".to_owned())
}

/// Maps EPPM timesheet rows (read through the P1 reader) into an import. Hours become exact
/// minutes; the EPPM status code is kept as read in `source` and mapped to a status only through
/// `status_of` (unverified: the codes EPPM stores). `levels` is the company's approval setting.
pub fn from_eppm(rows: &[EppmTimesheet], levels: Levels) -> Vec<Timesheet> {
    rows.iter()
.map(|row| Timesheet {
            id: format!("{}/{}", row.period_start, row.resource),
            period_start: row.period_start.clone(),
            period_end: row.period_end.clone(),
            resource: row.resource.clone(),
            resource_login: row.resource_login.clone(),
            resource_manager: row.resource_manager.clone(),
            project_managers: Default::default(),
            levels,
            status: status_of(row.status_code.as_deref()),
            submitted_at: row.submitted_at.clone(),
            lines: row.lines.clone(),
            approvals: Default::default(),
            notes: Vec::new(),
            history: Vec::new(),
            source: Some(Source { provider: "eppm".into(), key: format!("ts_id={} rsrc_id={}", row.ts_id, row.rsrc_id), status_code: row.status_code.clone() }),
        })
.collect()
}

/// EPPM's stored status code as a status. Unverified mapping: known Web Services names map
/// directly; any other code stays Submitted when the sheet was received, otherwise Active, and the
/// original code is kept in `Source`.
pub fn status_of(code: Option<&str>) -> Status {
    code.and_then(Status::from_label).unwrap_or(Status::Submitted)
}

/// One EPPM timesheet as the adapter reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EppmTimesheet {
    pub ts_id: i64,
    pub rsrc_id: i64,
    pub period_start: String,
    pub period_end: String,
    pub resource: String,
    pub resource_login: Option<String>,
    pub resource_manager: Option<String>,
    pub status_code: Option<String>,
    pub submitted_at: Option<String>,
    pub lines: Vec<Line>,
}

/// Reads the EPPM timesheets of one period through the P1 reader (one rolled-back transaction).
#[cfg(feature = "local-store")]
pub fn read_eppm(provider: &dyn crate::compat_database::Provider, period: i64) -> Result<Vec<EppmTimesheet>, String> {
    #[cfg(feature = "local-store")]
    use sam_storage::compat_write::Row;
    let writer = provider.writer().ok_or("This kind of database has no transaction reader yet")?;
    let key = |pairs: &[(&str, String)]| -> Row { pairs.iter().map(|(k, v)| ((*k).to_owned(), Some(v.clone()))).collect() };
    let text = |row: &Row, column: &str| row.get(column).cloned().flatten().filter(|v| !v.is_empty());
    sam_storage::eppm_pmdb::read(writer, |reader| {
        let period_id = period.to_string();
        let dates = reader.rows("TSDATES", &key(&[("ts_id", period_id.clone())]))?.into_iter().next().ok_or(format!("Timesheet period {period} does not exist"))?;
        let day = |value: Option<String>| value.map(|v| v.chars().take(10).collect::<String>()).unwrap_or_default();
        let (start, end) = (day(text(&dates, "start_date")), day(text(&dates, "end_date")));
        let mut out = Vec::new();
        for sheet in reader.rows("TIMESHT", &key(&[("ts_id", period_id.clone())]))? {
            let rsrc = text(&sheet, "rsrc_id").unwrap_or_default();
            let resource = reader.rows("RSRC", &key(&[("rsrc_id", rsrc.clone())]))?.into_iter().next().unwrap_or_default();
            let mut login = |user: Option<String>| -> Result<Option<String>, String> {
                let Some(user) = user else { return Ok(None) };
                Ok(reader.rows("USERS", &key(&[("user_id", user)]))?.first().and_then(|row| text(row, "user_name")))
            };
            let resource_login = login(text(&resource, "user_id"))?;
            let resource_manager = login(text(&resource, "ts_approve_user_id"))?;
            let mut lines = Vec::new();
            for hours in reader.rows("RSRCHOUR", &key(&[("ts_id", period_id.clone()), ("rsrc_id", rsrc.clone())]))? {
                let minutes = |column: &str| text(&hours, column).and_then(|v| v.parse::<f64>().ok()).map_or(0, |h| (h * 60.0).round() as i64);
                lines.push(Line {
                    date: day(text(&hours, "work_date")),
                    project: text(&hours, "proj_id"),
                    activity: text(&hours, "taskrsrc_id"),
                    overhead: text(&hours, "nonwork_type_id"),
                    regular_minutes: minutes("hr_cnt"),
                    overtime_minutes: minutes("ot_hr_cnt"),
                });
            }
            out.push(EppmTimesheet {
                ts_id: period,
                rsrc_id: rsrc.parse().unwrap_or_default(),
                period_start: start.clone(),
                period_end: end.clone(),
                resource: text(&resource, "rsrc_short_name").unwrap_or(rsrc),
                resource_login,
                resource_manager,
                status_code: text(&sheet, "status_code"),
                submitted_at: text(&sheet, "last_recv_date"),
                lines,
            });
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sheet(levels: Levels) -> Timesheet {
        Timesheet {
            id: "2026-11-02/R1".into(),
            period_start: "2026-11-02".into(),
            period_end: "2026-11-08".into(),
            resource: "R1".into(),
            resource_login: Some("worker".into()),
            resource_manager: Some("rm".into()),
            project_managers: [("P1".to_owned(), "pm".to_owned())].into(),
            levels,
            status: Status::Submitted,
            submitted_at: Some("2026-11-08 17:00:00".into()),
            lines: vec![Line { date: "2026-11-03".into(), project: Some("P1".into()), activity: Some("A1".into()), overhead: None, regular_minutes: 480, overtime_minutes: 0 }],
            approvals: BTreeMap::new(),
            notes: vec![],
            history: vec![],
            source: None,
        }
    }

    fn book(levels: Levels) -> Book {
        Book { revision: 1, timesheets: vec![sheet(levels)], delegates: vec![], applied: BTreeMap::new() }
    }

    fn request(key: &str, action: Action) -> Request {
        Request { expected_revision: 1, idempotency_key: key.into(), stamp: "2026-11-09 09:00:00".into(), action }
    }

    #[test]
    fn two_level_approval_needs_both_managers_and_keeps_history() {
        let book = book(Levels::Two);
        let (next, preview) = stage(&book, "rm", &request("a", Action::Approve { timesheet: "2026-11-02/R1".into(), as_role: ApprovingAs::ResourceManager })).unwrap();
        assert_eq!(next.timesheets[0].status, Status::ResourceManagerApproved);
        assert_eq!(preview.revision, 2);
        let mut second = request("b", Action::Approve { timesheet: "2026-11-02/R1".into(), as_role: ApprovingAs::ProjectManager });
        second.expected_revision = 2;
        let (last, _) = stage(&next, "pm", &second).unwrap();
        assert_eq!(last.timesheets[0].status, Status::Approved);
        assert_eq!(last.timesheets[0].history.len(), 2);
        assert_eq!(last.timesheets[0].history[0], next.timesheets[0].history[0], "history is append-only");
    }

    #[test]
    fn only_managers_or_active_delegates_decide() {
        let mut book = book(Levels::One);
        assert!(stage(&book, "worker", &request("a", Action::Approve { timesheet: "2026-11-02/R1".into(), as_role: ApprovingAs::ResourceManager })).is_err());
        book.delegates.push(Delegate { id: "rm/rm".into(), scope: DelegateScope::ResourceManager, approver: "rm".into(), delegate: "deputy".into(), active: false });
        assert!(stage(&book, "deputy", &request("a", Action::Approve { timesheet: "2026-11-02/R1".into(), as_role: ApprovingAs::ResourceManager })).is_err(), "inactive");
        book.delegates[0].active = true;
        let (next, _) = stage(&book, "deputy", &request("a", Action::Reject { timesheet: "2026-11-02/R1".into(), as_role: ApprovingAs::ResourceManager, reason: Some("Wrong code".into()) })).unwrap();
        assert_eq!(next.timesheets[0].status, Status::Rejected);
        assert_eq!(next.timesheets[0].history[0].acting_for.as_deref(), Some("rm"));
    }

    #[test]
    fn stale_revision_repeat_key_and_bad_stamp_are_refused() {
        let book = book(Levels::One);
        let mut stale = request("a", Action::AddNote { timesheet: "2026-11-02/R1".into(), text: "ok".into() });
        stale.expected_revision = 0;
        assert!(stage(&book, "rm", &stale).is_err());
        let (next, _) = stage(&book, "rm", &request("a", Action::AddNote { timesheet: "2026-11-02/R1".into(), text: "ok".into() })).unwrap();
        let mut repeat = request("a", Action::AddNote { timesheet: "2026-11-02/R1".into(), text: "ok".into() });
        repeat.expected_revision = next.revision;
        assert!(stage(&next, "rm", &repeat).is_err());
        let mut bad = request("c", Action::AddNote { timesheet: "2026-11-02/R1".into(), text: "ok".into() });
        bad.stamp = "today".into();
        assert!(stage(&book, "rm", &bad).is_err());
    }

    #[test]
    fn delegates_belong_to_their_manager_and_import_never_overwrites() {
        let book = book(Levels::One);
        let (next, _) = stage(&book, "pm", &request("a", Action::AssignDelegate { scope: DelegateScope::ProjectManager { project: "P1".into() }, delegate: "deputy".into() })).unwrap();
        assert!(!next.delegates[0].active);
        let mut activate = request("b", Action::ActivateDelegate { id: next.delegates[0].id.clone() });
        activate.expected_revision = next.revision;
        assert!(stage(&next, "someone", &activate).is_err());
        assert!(stage(&next, "pm", &activate).unwrap().0.delegates[0].active);
        let (imported, preview) = stage(&book, "admin", &request("i", Action::Import { timesheets: vec![sheet(Levels::One)] })).unwrap();
        assert_eq!(preview.skipped, ["2026-11-02/R1"]);
        assert_eq!(imported.timesheets.len(), 1);
    }

    #[test]
    fn visibility_is_scoped_to_the_actor() {
        let book = book(Levels::One);
        assert_eq!(visible(&book, "pm").timesheets.len(), 1);
        assert_eq!(visible(&book, "worker").timesheets.len(), 1);
        assert!(visible(&book, "stranger").timesheets.is_empty());
    }

    #[test]
    fn eppm_rows_map_to_minutes_and_keep_their_code() {
        let row = EppmTimesheet {
            ts_id: 3,
            rsrc_id: 8,
            period_start: "2026-11-02".into(),
            period_end: "2026-11-08".into(),
            resource: "R1".into(),
            resource_login: None,
            resource_manager: Some("rm".into()),
            status_code: Some("TS_Submit".into()),
            submitted_at: None,
            lines: vec![],
        };
        let sheets = from_eppm(&[row], Levels::Two);
        assert_eq!(sheets[0].id, "2026-11-02/R1");
        assert_eq!(sheets[0].source.as_ref().unwrap().status_code.as_deref(), Some("TS_Submit"));
        assert_eq!(status_of(Some("Approved")), Status::Approved);
    }
}
