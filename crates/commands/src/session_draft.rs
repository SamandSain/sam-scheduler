//! Restoring a desktop draft as an uncommitted Session (ADMINISTRATION-010-SAM-RECOVERY).
//! A child module of the crate root, so it reaches Session's private fields without widening them.
use super::*;

impl Session {
    /// The stored project at `revision` (`stored`) with a draft's uncommitted state laid over it.
    /// The draft goes through the same checks as a stored state; the result is dirty exactly when
    /// the draft differs from the stored state, so a Commit saves it as one new revision and the
    /// stored head and history are untouched until then. Undo and Redo start empty.
    pub fn from_draft(stored: ProjectState, revision: i64, draft: ProjectState) -> Result<Self> {
        let mut session = Self::from_persisted_state(stored, revision)?;
        let checked = Self::from_persisted_state(draft, revision)?;
        session.state = checked.state;
        session.pending_leveling_cleanup = session.pending_leveling_cleanup || checked.pending_leveling_cleanup;
        session.notices.extend(checked.notices);
        session.update_dirty();
        Ok(session)
    }
}
