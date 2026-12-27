//! The answer to opening a project that several people have open live.
//!
//! Every app in a live project reads it again after each change, so one save on a team of five is one save and four reads of
//! the same version. The project is read from the database and written out once for all of them: the first one makes the
//! answer, the others wait for it and get the same bytes, and a save leaves the answer it already made. Who may open the
//! project, and whether this is still its latest version, is asked of the database every time (`Store::still_current`), and
//! what a person may not see is cut out afterwards (visibility.rs), as from any other answer.
//!
//! Only projects that two or more people have open at this moment are kept, and never more than `MOST` in all.
//!
//! Here too: letting go of what was read of the projects' imported files (sam_domain::recent) when nobody has asked the server
//! anything for a while.
use crate::{authz::{self, Held}, error::Failure, live::Hub, store::{Account, ProjectAccess, Store}};
use axum::body::Bytes;
use std::{collections::HashMap, sync::{Arc, Mutex, MutexGuard, PoisonError}, time::{Duration, Instant, SystemTime}};
use tokio::sync::OwnedMutexGuard;

/// The most memory all kept answers take.
const MOST: usize = 32 * 1024 * 1024;
/// After this long without a request, what was read is let go of.
const QUIET: Duration = Duration::from_secs(600);

/// `saved_at` beside the revision's number, because a project may be deleted and another one made under its ID.
pub(crate) struct Answer { pub(crate) revision: i64, pub(crate) saved_at: SystemTime, pub(crate) body: Bytes }
type Slot = Arc<tokio::sync::Mutex<Option<Answer>>>;

#[derive(Default)]
struct Entry { slot: Slot, size: usize }

#[derive(Default)]
pub(crate) struct Answers { entries: Mutex<HashMap<String, Entry>>, asked: Mutex<Option<Instant>> }

/// One project's place. Whoever holds it looks at the answer or makes it; the others wait.
pub(crate) struct Turn { project: String, answer: OwnedMutexGuard<Option<Answer>> }

impl Turn {
    pub(crate) fn answer(&self) -> Option<&Answer> { self.answer.as_ref() }
}

impl Answers {
    fn entries(&self) -> MutexGuard<'_, HashMap<String, Entry>> { self.entries.lock().unwrap_or_else(PoisonError::into_inner) }

    fn slot(&self, live: &Hub, project: &str) -> Option<Slot> {
        live.shared(project).then(|| self.entries().entry(project.to_owned()).or_default().slot.clone())
    }

    /// None for a project that nobody else has open: its answer is not kept.
    pub(crate) async fn turn(&self, live: &Hub, project: &str) -> Option<Turn> {
        let slot = self.slot(live, project)?;
        Some(Turn { project: project.to_owned(), answer: slot.lock_owned().await })
    }

    pub(crate) fn keep(&self, turn: &mut Turn, answer: Answer) {
        let mut entries = self.entries();
        let others: usize = entries.iter().filter(|(project, _)| **project != turn.project).map(|(_, entry)| entry.size).sum();
        let fits = others + answer.body.len() <= MOST;
        if let Some(entry) = entries.get_mut(&turn.project) { entry.size = if fits { answer.body.len() } else { 0 }; }
        *turn.answer = fits.then_some(answer);
    }

    /// The answer a save made. Not worth waiting for: whoever is making one now reads an older version, and the next reader
    /// sees that.
    pub(crate) fn saved(&self, live: &Hub, project: &str, answer: Answer) {
        let Some(answer_now) = self.slot(live, project).and_then(|slot| slot.try_lock_owned().ok()) else { return };
        let mut turn = Turn { project: project.to_owned(), answer: answer_now };
        if turn.answer().is_none_or(|kept| kept.saved_at < answer.saved_at) { self.keep(&mut turn, answer); }
    }

    /// A request came in.
    pub(crate) fn asked(&self) { *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now()); }

    /// Lets go of what fewer than two people have open now, and after a quiet time of the files read.
    pub(crate) fn tidy(&self, live: &Hub) {
        self.entries().retain(|project, _| live.shared(project));
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if asked.is_some_and(|last| last.elapsed() >= QUIET) {
            *asked = None;
            sam_domain::recent::forget();
        }
    }
}

impl Store {
    /// What the account holds on the project, when it may read it and `kept` is still the latest version.
    pub(crate) async fn still_current(&self, project: &str, account: &Account, access: ProjectAccess, kept: &Answer) -> Result<Option<Held>, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authz::authorize_project(&tx, account, project, account.privilege_for(access)?, false).await?;
        let head = tx.query_opt(
            "SELECT p.head_revision, r.saved_at FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
             WHERE p.project_id = $1 AND p.converted_into IS NULL", &[&project]).await?.ok_or(Failure::NotFound)?;
        tx.commit().await?;
        Ok(((head.get::<_, i64>(0), head.get::<_, SystemTime>(1)) == (kept.revision, kept.saved_at)).then_some(held))
    }
}
