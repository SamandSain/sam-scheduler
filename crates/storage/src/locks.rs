//! SAM's own project lock rules (ADMINISTRATION-004 Exclusive project access and ADMINISTRATION-005 Check-in and
//! check-out, part 1). SAM specification, not parity: The standard lock records and timing are not retained evidence.
//!
//! One project has at most one lock. It is one of two kinds:
//! - Exclusive: the holder keeps working through the normal commit routes; every other account may open the
//!   project and read it, but its commits are refused while the lock stands.
//! - Checked out: the holder took a copy of the project to work on away from the server. Nobody commits the
//!   project through the normal routes (the holder included); the holder's check-in is the one write, and it is
//!   accepted only while the project is still at the revision it was checked out at.
//!
//! The lock never expires by itself (SAM invents no timeout). The holder releases it, or a server administrator
//! breaks it. These rules are pure: the shared PostgreSQL server (apps/server checkout.rs) and the standalone SQLite
//! workspace below both apply them, so the two modes answer the same way. The standalone table is the file's own
//! record of who holds a project; the caller names the holder.
use super::{Workspace, error};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockKind {
    Exclusive,
    CheckedOut,
}

impl LockKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Exclusive => "exclusive",
            Self::CheckedOut => "checked_out",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "exclusive" => Some(Self::Exclusive),
            "checked_out" => Some(Self::CheckedOut),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    pub project_id: String,
    pub kind: LockKind,
    pub holder: String,
    /// The project's head revision when the lock was taken. For a check-out this is the revision the copy was made from.
    pub base_revision: i64,
}

/// Why a lock action was refused. Nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Another account holds the project (or, for a check-out, any account holds it).
    HeldBy { holder: String, kind: LockKind },
    /// The holder asked for exclusive access to a project it has checked out: check it in or release it first.
    CheckedOutByYou,
    /// Release or check-in on a project nobody holds.
    NotHeld,
    /// Only the holder may check in or release (`action` is the word for what was asked: "check in" or "release").
    NotHolder { holder: String, action: &'static str },
    /// Check-in on a project that is only held exclusively (nothing was checked out).
    NotCheckedOut,
    /// The project is not at the revision it was checked out at.
    Stale { base_revision: i64, head: i64 },
}

impl Refusal {
    pub fn message(&self) -> String {
        match self {
            Self::HeldBy { holder, kind: LockKind::Exclusive } => format!(
                "The project is open exclusively by {holder}. You can read it, but it cannot be changed until {holder} releases it."),
            Self::HeldBy { holder, kind: LockKind::CheckedOut } => format!(
                "The project is checked out by {holder}. It cannot be changed here until it is checked in or the check-out is released."),
            Self::CheckedOutByYou => "You have this project checked out. Check it in or release the check-out before taking exclusive access.".into(),
            Self::NotHeld => "Nobody holds this project, so there is nothing to release or check in.".into(),
            Self::NotHolder { holder, action } if *action == "release" => format!(
                "{holder} holds this project, so only {holder} or a SAM administrator can release it. Ask {holder} to release it, or ask an administrator."),
            Self::NotHolder { holder, action } => format!("Only {holder}, who holds this project, can {action} it."),
            Self::NotCheckedOut => "This project is held exclusively, not checked out, so it has nothing to check in. Release it instead.".into(),
            Self::Stale { base_revision, head } => format!(
                "The project was checked out at revision {base_revision} but is now at revision {head}, so the check-in is refused. Nothing was changed."),
        }
    }
}

/// Take exclusive access or check the project out. `head` is the project's head revision now.
/// The same holder asking again for what it already holds gets the same lock back (nothing moves).
/// A holder with exclusive access may check out: the lock becomes a check-out at `head`.
pub fn acquire(existing: Option<&Lock>, project_id: &str, kind: LockKind, holder: &str, head: i64) -> Result<Lock, Refusal> {
    match existing {
        None => Ok(Lock { project_id: project_id.into(), kind, holder: holder.into(), base_revision: head }),
        Some(lock) if lock.holder != holder => Err(Refusal::HeldBy { holder: lock.holder.clone(), kind: lock.kind }),
        Some(lock) => match (lock.kind, kind) {
            (LockKind::Exclusive, LockKind::Exclusive) | (LockKind::CheckedOut, LockKind::CheckedOut) => Ok(lock.clone()),
            (LockKind::Exclusive, LockKind::CheckedOut) => Ok(Lock { kind, base_revision: head, ..lock.clone() }),
            (LockKind::CheckedOut, LockKind::Exclusive) => Err(Refusal::CheckedOutByYou),
        },
    }
}

/// May `actor` commit the project through a normal route? Exclusive access lets only its holder write; a check-out
/// lets nobody write there (the holder's check-in is the one write).
pub fn write_gate(existing: Option<&Lock>, actor: &str) -> Result<(), Refusal> {
    match existing {
        None => Ok(()),
        Some(lock) if lock.kind == LockKind::Exclusive && lock.holder == actor => Ok(()),
        Some(lock) => Err(Refusal::HeldBy { holder: lock.holder.clone(), kind: lock.kind }),
    }
}

/// The holder, or a server administrator, lets go. For a check-out this abandons the copy: the project stays as the
/// server holds it and the checked-out copy's changes are never accepted.
pub fn release(existing: Option<&Lock>, actor: &str, administrator: bool) -> Result<Lock, Refusal> {
    let lock = existing.ok_or(Refusal::NotHeld)?;
    if lock.holder != actor && !administrator {
        return Err(Refusal::NotHolder { holder: lock.holder.clone(), action: "release" });
    }
    Ok(lock.clone())
}

/// May `actor` check in now? Only the holder of a check-out, and only while the head is still the checked-out revision.
pub fn check_in(existing: Option<&Lock>, actor: &str, head: i64) -> Result<Lock, Refusal> {
    let lock = existing.ok_or(Refusal::NotHeld)?;
    if lock.holder != actor {
        return Err(Refusal::NotHolder { holder: lock.holder.clone(), action: "check in" });
    }
    if lock.kind != LockKind::CheckedOut {
        return Err(Refusal::NotCheckedOut);
    }
    if lock.base_revision != head {
        return Err(Refusal::Stale { base_revision: lock.base_revision, head });
    }
    Ok(lock.clone())
}

pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS project_locks (
    project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(project_id),
    kind TEXT NOT NULL CHECK (kind IN ('exclusive','checked_out')),
    holder TEXT NOT NULL CHECK (holder <> ''),
    base_revision INTEGER NOT NULL CHECK (base_revision > 0)
) STRICT;";

pub(super) fn read(connection: &rusqlite::Connection, project_id: &str) -> Result<Option<Lock>, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='project_locks')", [], |row| row.get(0),
).map_err(error)?;
    if !exists {
        return Ok(None);
    }
    let row: Option<(String, String, i64)> = connection.query_row(
        "SELECT kind, holder, base_revision FROM project_locks WHERE project_id=?1", params![project_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
).optional().map_err(error)?;
    row.map(|(kind, holder, base_revision)| {
        let kind = LockKind::parse(&kind).ok_or("A stored project lock has an unknown kind.")?;
        Ok(Lock { project_id: project_id.into(), kind, holder, base_revision })
    }).transpose()
}

/// Who this process is when it touches a standalone workspace: SAM_ACTOR when set, else the operating system user.
/// A standalone file has no accounts, so the lock holder is this name (a SAM-only rule; the standard behaviour has no equivalent).
pub fn local_actor() -> String {
    for key in ["SAM_ACTOR", "USERNAME", "USER"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                return value.to_owned();
            }
        }
    }
    "local-user".to_owned()
}

/// The save-time gate of a standalone workspace: inside the saving transaction, refuse a commit of a locked project
/// unless this process's actor holds an exclusive lock on it.
pub(crate) fn require_writable_in(connection: &rusqlite::Connection, project_id: &str) -> Result<(), String> {
    write_gate(read(connection, project_id)?.as_ref(), &local_actor()).map_err(|refusal| refusal.message())
}

impl Workspace {
    /// The lock on a stored project, or none. The table is created on the first lock, so older files open unchanged.
    pub fn project_lock(&self, project_id: &str) -> Result<Option<Lock>, String> {
        read(&self.connection, project_id)
    }

    /// Refuse when `actor` may not commit the project (held by someone else, or checked out). Call before a save.
    pub fn require_project_writable(&self, project_id: &str, actor: &str) -> Result<(), String> {
        write_gate(read(&self.connection, project_id)?.as_ref(), actor).map_err(|refusal| refusal.message())
    }

    pub fn require_local_project_writable(&self, project_id: &str) -> Result<(), String> {
        require_writable_in(&self.connection, project_id)
    }

    /// Take exclusive access or check the stored project out, in one immediate transaction.
    pub fn take_project_lock(&mut self, project_id: &str, kind: LockKind, holder: &str) -> Result<Lock, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        Self::require_active_project(&tx, project_id)?;
        let head: i64 = tx.query_row("SELECT revision FROM projects WHERE project_id=?1", params![project_id], |row| row.get(0))
.optional().map_err(error)?.ok_or("The project is not stored in this workspace.")?;
        let lock = acquire(read(&tx, project_id)?.as_ref(), project_id, kind, holder, head).map_err(|refusal| refusal.message())?;
        tx.execute_batch(TABLE).map_err(error)?;
        tx.execute(
            "INSERT INTO project_locks(project_id, kind, holder, base_revision) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(project_id) DO UPDATE SET kind=excluded.kind, base_revision=excluded.base_revision",
            params![project_id, lock.kind.id(), lock.holder, lock.base_revision],
).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(lock)
    }

    /// Let go of the lock (the holder, or `administrator` true for a break). Returns the lock that was removed.
    pub fn release_project_lock(&mut self, project_id: &str, actor: &str, administrator: bool) -> Result<Lock, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let lock = release(read(&tx, project_id)?.as_ref(), actor, administrator).map_err(|refusal| refusal.message())?;
        tx.execute("DELETE FROM project_locks WHERE project_id=?1", params![project_id]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(lock)
    }

    #[cfg(test)]
    pub(crate) fn check_in_project(&mut self, expected: i64, state: &sam_domain::workspace::ProjectState, actor: &str) -> Result<i64, String> {
        let stage = self.preview_check_in(
            expected, state.clone(), actor, String::new(),
)?;
        self.commit_check_in(&stage.review().clone(), stage, actor)
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(kind: LockKind, holder: &str, base: i64) -> Lock {
        Lock { project_id: "P".into(), kind, holder: holder.into(), base_revision: base }
    }

    #[test]
    fn a_free_project_can_be_taken_either_way_at_its_head() {
        let taken = acquire(None, "P", LockKind::Exclusive, "ann", 4).unwrap();
        assert_eq!(taken, lock(LockKind::Exclusive, "ann", 4));
        assert_eq!(acquire(None, "P", LockKind::CheckedOut, "ann", 4).unwrap().kind, LockKind::CheckedOut);
    }

    #[test]
    fn another_account_cannot_take_or_check_out_a_held_project() {
        for held in [LockKind::Exclusive, LockKind::CheckedOut] {
            let existing = lock(held, "ann", 4);
            for want in [LockKind::Exclusive, LockKind::CheckedOut] {
                assert_eq!(acquire(Some(&existing), "P", want, "bob", 4), Err(Refusal::HeldBy { holder: "ann".into(), kind: held }));
            }
        }
    }

    #[test]
    fn the_holder_asking_again_changes_nothing_and_exclusive_can_become_a_check_out() {
        let exclusive = lock(LockKind::Exclusive, "ann", 4);
        assert_eq!(acquire(Some(&exclusive), "P", LockKind::Exclusive, "ann", 4), Ok(exclusive.clone()));
        let out = acquire(Some(&exclusive), "P", LockKind::CheckedOut, "ann", 4).unwrap();
        assert_eq!((out.kind, out.base_revision), (LockKind::CheckedOut, 4));
        assert_eq!(acquire(Some(&out), "P", LockKind::CheckedOut, "ann", 9), Ok(out.clone()));
        assert_eq!(acquire(Some(&out), "P", LockKind::Exclusive, "ann", 4), Err(Refusal::CheckedOutByYou));
    }

    #[test]
    fn exclusive_access_lets_only_its_holder_write_and_a_check_out_lets_nobody() {
        assert!(write_gate(None, "bob").is_ok());
        let exclusive = lock(LockKind::Exclusive, "ann", 4);
        assert!(write_gate(Some(&exclusive), "ann").is_ok());
        assert!(matches!(write_gate(Some(&exclusive), "bob"), Err(Refusal::HeldBy { .. })));
        let out = lock(LockKind::CheckedOut, "ann", 4);
        assert!(matches!(write_gate(Some(&out), "ann"), Err(Refusal::HeldBy { kind: LockKind::CheckedOut, .. })));
        assert!(matches!(write_gate(Some(&out), "bob"), Err(Refusal::HeldBy { .. })));
    }

    #[test]
    fn only_the_holder_or_an_administrator_releases() {
        let existing = lock(LockKind::CheckedOut, "ann", 4);
        assert_eq!(release(Some(&existing), "bob", false), Err(Refusal::NotHolder { holder: "ann".into(), action: "release" }));
        let said = release(Some(&existing), "bob", false).unwrap_err().message();
        assert!(said.contains("ann holds this project") && said.contains("release") && !said.contains("check it in"), "{said}");
        assert!(release(Some(&existing), "ann", false).is_ok());
        assert!(release(Some(&existing), "root", true).is_ok());
        assert_eq!(release(None, "ann", true), Err(Refusal::NotHeld));
    }

    #[test]
    fn check_in_needs_the_holders_check_out_at_the_same_revision() {
        let out = lock(LockKind::CheckedOut, "ann", 4);
        assert!(check_in(Some(&out), "ann", 4).is_ok());
        assert_eq!(check_in(Some(&out), "bob", 4), Err(Refusal::NotHolder { holder: "ann".into(), action: "check in" }));
        assert_eq!(check_in(Some(&out), "ann", 5), Err(Refusal::Stale { base_revision: 4, head: 5 }));
        assert_eq!(check_in(Some(&lock(LockKind::Exclusive, "ann", 4)), "ann", 4), Err(Refusal::NotCheckedOut));
        assert_eq!(check_in(None, "ann", 4), Err(Refusal::NotHeld));
    }

    #[test]
    fn every_refusal_says_what_to_do() {
        let all = [
            Refusal::HeldBy { holder: "ann".into(), kind: LockKind::Exclusive },
            Refusal::HeldBy { holder: "ann".into(), kind: LockKind::CheckedOut },
            Refusal::CheckedOutByYou, Refusal::NotHeld, Refusal::NotHolder { holder: "ann".into(), action: "check in" }, Refusal::NotHolder { holder: "ann".into(), action: "release" },
            Refusal::NotCheckedOut,
            Refusal::Stale { base_revision: 1, head: 2 },
        ];
        assert!(all.iter().all(|refusal| refusal.message().ends_with('.')));
    }

    #[test]
    fn a_standalone_file_keeps_locks_gates_saves_and_checks_in_atomically() {
        let mut workspace = Workspace::create(&crate::tests::path("locks")).unwrap();
        let state = crate::tests::sample();
        let id = state.document.input.project.id.clone();
        workspace.save(0, &state).unwrap();
        assert!(workspace.project_lock(&id).unwrap().is_none());
        workspace.take_project_lock(&id, LockKind::Exclusive, "ann").unwrap();
        assert!(workspace.require_project_writable(&id, "ann").is_ok());
        assert!(workspace.require_project_writable(&id, "bob").is_err());
        assert!(workspace.take_project_lock(&id, LockKind::CheckedOut, "bob").is_err());
        assert!(workspace.release_project_lock(&id, "bob", false).is_err());
        let out = workspace.take_project_lock(&id, LockKind::CheckedOut, "ann").unwrap();
        assert_eq!((out.kind, out.base_revision), (LockKind::CheckedOut, 1));
        assert!(workspace.require_project_writable(&id, "ann").is_err());
        let mut edited = state.clone();
        edited.document.name = "Returned edit".into();
        assert!(workspace.check_in_project(1, &edited, "bob").is_err());
        assert_eq!(workspace.load(&id).unwrap().revision, 1);
        assert_eq!(workspace.check_in_project(1, &edited, "ann").unwrap(), 2);
        assert_eq!(workspace.load(&id).unwrap().state.document.name, edited.document.name);
        assert!(workspace.project_lock(&id).unwrap().is_none());
        workspace.take_project_lock(&id, LockKind::CheckedOut, "ann").unwrap();
        workspace.release_project_lock(&id, "root", true).unwrap();
        assert!(workspace.project_lock(&id).unwrap().is_none());
        assert_eq!(workspace.load(&id).unwrap().revision, 2);
    }
    #[test]
    fn unchanged_check_in_releases_the_lock_without_a_duplicate_revision() {
        let mut workspace = Workspace::create(&crate::tests::path("unchanged-check-in")).unwrap();
        let state = crate::tests::sample();
        let id = &state.document.input.project.id;
        workspace.save(0, &state).unwrap();
        workspace.take_project_lock(id, LockKind::CheckedOut, "ann").unwrap();
        assert_eq!(workspace.check_in_project(1, &state, "ann").unwrap(), 1);
        assert!(workspace.project_lock(id).unwrap().is_none());
        assert_eq!(workspace.load(id).unwrap().revision, 1);
    }

    #[test]
    fn a_standalone_save_is_refused_unless_this_process_holds_exclusive_access() {
        let mut workspace = Workspace::create(&crate::tests::path("locks-save-gate")).unwrap();
        let state = crate::tests::sample();
        let id = state.document.input.project.id.clone();
        workspace.save(0, &state).unwrap();
        let me = local_actor();
        workspace.take_project_lock(&id, LockKind::Exclusive, "someone-else-entirely").unwrap();
        let refused = workspace.save(1, &state).unwrap_err();
        assert!(refused.contains("someone-else-entirely"), "{refused}");
        workspace.release_project_lock(&id, "x", true).unwrap();
        workspace.take_project_lock(&id, LockKind::CheckedOut, &me).unwrap();
        assert!(workspace.save(1, &state).is_err(), "a check-out lets nobody commit through the normal save");
        workspace.release_project_lock(&id, &me, false).unwrap();
        workspace.take_project_lock(&id, LockKind::Exclusive, &me).unwrap();
        assert_eq!(workspace.save(1, &state).unwrap(), 2, "the exclusive holder keeps saving");
        workspace.release_project_lock(&id, &me, false).unwrap();
        assert_eq!(workspace.save(2, &state).unwrap(), 3);
    }
    #[test]
    fn every_project_write_route_refuses_while_another_account_holds_the_project() {
        let mut workspace = Workspace::create(&crate::tests::path("locks-every-route")).unwrap();
        let state = crate::tests::sample();
        let id = state.document.input.project.id.clone();
        workspace.save(0, &state).unwrap();
        workspace.take_project_lock(&id, LockKind::Exclusive, "someone-else-entirely").unwrap();
        let group = workspace.save_project_group([(1, &state, true)]).unwrap_err();
        assert!(group.contains("someone-else-entirely"), "{group}");
        let delete = workspace.delete_project(&id, 1).unwrap_err();
        assert!(delete.contains("someone-else-entirely"), "{delete}");
        assert_eq!(workspace.load(&id).unwrap().revision, 1, "nothing changed while the lock stood");
        workspace.release_project_lock(&id, "x", true).unwrap();
        assert_eq!(workspace.save_project_group([(1, &state, true)]).unwrap(), vec![2], "allowed once released");
    }

    #[test]
    fn a_lock_taken_between_preview_and_commit_is_caught_at_commit() {
        let mut workspace = Workspace::create(&crate::tests::path("locks-preview-commit")).unwrap();
        let state = crate::tests::sample();
        let id = state.document.input.project.id.clone();
        workspace.save(0, &state).unwrap();
        let settings = sam_domain::check_schedule::Settings::default();
        let approval = workspace.preview_check_schedule_settings(&id, 1, None, &settings).unwrap();
        workspace.take_project_lock(&id, LockKind::Exclusive, "someone-else-entirely").unwrap();
        let refused = workspace.commit_check_schedule_settings(&id, 1, None, &settings, &approval).unwrap_err();
        assert!(refused.contains("someone-else-entirely"), "{refused}");
        workspace.release_project_lock(&id, "x", true).unwrap();
        workspace.commit_check_schedule_settings(&id, 1, None, &settings, &approval).unwrap();
    }
}
