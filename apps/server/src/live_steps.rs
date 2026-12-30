//! Many people in one project.
//!
//! 1. The changes lately saved to a project that several people have open are kept for a while, so an app that is a version behind
//!    asks for them and makes them itself (sam_commands::live_steps) in the place of reading the whole project again.
//! 2. Saves of one project are worked out one after the other. Each needs the project as the one before it left it: worked out side
//!    by side, all but one were refused, after each had taken a copy of the whole project and the time to calculate it. Now a save
//!    that comes too late is told so before anything is read.
//!
//! Kept in memory only. After a restart, or a save by another way, the project is read whole.
use crate::{authz::authorize_project, error::Failure, live::Hub, store::{Account, ProjectAccess, Store}};
use sam_commands::live_steps::{MOST, Step, Steps};
use std::{collections::{HashMap, VecDeque}, sync::{Arc, Mutex, MutexGuard, PoisonError}, time::SystemTime};
use tokio::sync::OwnedMutexGuard;

/// The most room the steps of one project take. A change larger than this (thousands of pasted rows) is not kept.
const ROOM: usize = 256 * 1024;

/// `saved_at` beside the version's number, because a project may be deleted and another one made under its ID.
struct Made { step: Step, size: usize, sha256: String, saved_at: SystemTime }

#[derive(Default)]
pub(crate) struct Kept { made: Mutex<HashMap<String, VecDeque<Made>>>, turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>> }

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> { of.lock().unwrap_or_else(PoisonError::into_inner) }

impl Kept {
    /// Waits until nobody else's save of this project is being worked out.
    pub(crate) async fn turn(&self, project: &str) -> OwnedMutexGuard<()> {
        let turn = lock(&self.turns).entry(project.to_owned()).or_default().clone();
        turn.lock_owned().await
    }

    /// A save made `step`, and the project is stored as the text of this checksum.
    pub(crate) fn keep(&self, live: &Hub, project: &str, step: Step, sha256: String, saved_at: SystemTime) {
        let size = serde_json::to_vec(&step).map_or(usize::MAX, |text| text.len());
        let mut all = lock(&self.made);
        if size > ROOM || !live.shared(project) { all.remove(project); return; }
        let made = all.entry(project.to_owned()).or_default();
        // Somebody saved by a way that leaves no step: what is older leads nowhere.
        if made.back().is_some_and(|last| last.step.to != step.from) { made.clear(); }
        made.push_back(Made { step, size, sha256, saved_at });
        while made.len() > MOST || made.iter().map(|one| one.size).sum::<usize>() > ROOM { made.pop_front(); }
    }

    /// The steps from version `mine` to `head`, when all of them are kept.
    fn since(&self, project: &str, mine: i64, head: i64, saved_at: SystemTime) -> Option<Steps> {
        let all = lock(&self.made);
        let made = all.get(project)?;
        let last = made.back().filter(|last| last.step.to == head && last.saved_at == saved_at)?;
        let first = made.iter().position(|one| one.step.from == mine)?;
        Some(Steps { steps: made.iter().skip(first).map(|one| one.step.clone()).collect(), sha256: last.sha256.clone() })
    }

    /// Lets go of what fewer than two people have open, and of turns nobody waits for.
    pub(crate) fn tidy(&self, live: &Hub) {
        lock(&self.made).retain(|project, _| live.shared(project));
        lock(&self.turns).retain(|_, turn| Arc::strong_count(turn) > 1);
    }
}

impl Store {
    /// The steps since version `mine`, for somebody who sees everything in the project; None: read it whole.
    pub(crate) async fn steps_since(&self, account: &Account, project: &str, mine: i64) -> Result<Option<Steps>, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project, account.privilege_for(ProjectAccess::FullRead)?, false).await?;
        let head = tx.query_opt(
            "SELECT p.head_revision, r.saved_at FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
             WHERE p.project_id = $1 AND p.converted_into IS NULL", &[&project]).await?.ok_or(Failure::NotFound)?;
        tx.commit().await?;
        // A step names the account that made it and may hold anything: not for guests, nor where something is hidden.
        if account.guest.is_some() || !held.visibility().is_full() { return Ok(None); }
        Ok(self.steps.since(project, mine, head.get(0), head.get(1)))
    }

    /// Says at once, before the project is read, that somebody saved since version `expected`.
    pub(crate) async fn still_at(&self, account: &Account, project: &str, expected: i64) -> Result<(), Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project, account.privilege_for(ProjectAccess::Write)?, false).await?;
        let head: i64 = tx.query_opt("SELECT head_revision FROM sam_projects WHERE project_id = $1 AND converted_into IS NULL", &[&project])
.await?.ok_or(Failure::NotFound)?.get(0);
        tx.commit().await?;
        if head == expected { Ok(()) } else { Err(Failure::Conflict(head)) }
    }
}
