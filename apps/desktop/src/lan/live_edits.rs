//! Editing one shared project together. While the project is live, a change is saved as it is
//! made: the server still previews it and the app still checks that exactly the preview is saved, but nobody is asked to
//! confirm each cell. What makes that safe is Undo, which takes back this person's own changes and leaves everybody else's.
//!
//! Two people saving at the same moment is no error either. A change is a command ("the duration of A2020 is 15 days"), not a
//! copy of the project, so when somebody else was first it is made again on top of theirs (`Change::onto`). In one cell the
//! last change stays. The other kinds of change (resources, costs, codes, WBS) are refused then, as before, and can be merged.
use super::{Reply, is_stale};
use crate::app::App;
use eframe::egui;
use sam_commands::{activity_network::Change, record_merge::{Undo, Undone}};
use sam_lan_client::RequestError;

/// Own saves that can be taken back, newest last.
const STEPS: usize = 100;
/// How often a change is made again on top of somebody else's before the person is told.
const TRIES: u8 = 8;
/// The longest a change waits for a newer version that the server told of, in seconds. The server then decides.
const PATIENCE: f64 = 5.;

#[derive(Default)]
pub(crate) struct Edits {
    undo: Vec<i64>,
    redo: Vec<i64>,
    tries: u8,
    held_since: Option<f64>,
}

pub(super) struct UndoReply {
    redo: bool,
    revision: i64,
    result: Result<Undone, RequestError>,
}

impl App {
    /// Whether changes to the open project are saved as they are made. Without a live connection (an older server, a project
    /// group, a connection that is down) each change is confirmed as before.
    pub(crate) fn saves_at_once(&self) -> bool { self.live.connected() && !self.lan.group_active() }

    /// A change of this person's was saved as `revision`.
    pub(super) fn own_change_saved(&mut self, revision: i64) {
        let edits = &mut self.live.edits;
        edits.undo.push(revision);
        if edits.undo.len() > STEPS { edits.undo.remove(0); }
        edits.redo.clear();
        edits.tries = 0;
    }

    pub(crate) fn can_undo_shared(&self, redo: bool) -> bool {
        let edits = &self.live.edits;
        self.saves_at_once() && self.lan.can_edit() && !(if redo { &edits.redo } else { &edits.undo }).is_empty()
    }

    pub(crate) fn undo_shared(&mut self, redo: bool, ctx: &egui::Context) {
        if !self.can_undo_shared(redo) {
            return self.report(Err(if redo { "There is nothing of yours to redo." } else { "There is nothing of yours to undo." }.into()));
        }
        if let Err(error) = self.require_modal_drafts_saved() { return self.report(Err(error)); }
        let edits = &mut self.live.edits;
        let (Some(revision), Some(remote)) = (if redo { edits.redo.pop() } else { edits.undo.pop() }, self.lan.remote.as_ref()) else { return };
        let (client, id) = (remote.client.clone(), remote.id.clone());
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.undo_own_change(&id, &Undo { revision }));
            Reply::Undo(Box::new(UndoReply { redo, revision, result }))
        }));
        if let Err(error) = started {
            // Something else is on its way to the server; the step can be taken when that is done.
            let edits = &mut self.live.edits;
            if redo { edits.redo.push(revision) } else { edits.undo.push(revision) }
            self.report(Err(error));
        }
    }

    pub(super) fn handle_undo(&mut self, reply: UndoReply) -> Result<String, String> {
        let UndoReply { redo, revision, result } = reply;
        let undone = match result {
            Ok(undone) => undone,
            Err(error) => {
                // Refused for good (that version is no longer kept, or is not theirs): the step is gone. Anything else can be tried again.
                if error.status != Some(422) {
                    let edits = &mut self.live.edits;
                    if redo { edits.redo.push(revision) } else { edits.undo.push(revision) }
                }
                return Err(error.to_string());
            }
        };
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let session = super::session_for(&remote.id, &undone.project, remote.sees_everything())?;
        let (saved, role) = (undone.project.revision, remote.role);
        remote.install(sam_lan_client::OpenedProject { project: undone.project, role });
        self.show_saved_version(Some(session));
        if !undone.changed { return Ok(if redo { "Nothing to redo: others have changed it since." } else { "Nothing to undo: others have changed it since." }.into()); }
        // The step back is itself a change of this person's, so taking that back is Redo.
        let edits = &mut self.live.edits;
        if redo { edits.undo.push(saved) } else { edits.redo.push(saved) }
        let done = if redo { "Your change is back." } else { "Your last change is undone." };
        Ok(match undone.kept {
            0 => done.into(),
            1 => format!("{done} One value was left, because somebody changed it after you."),
            n => format!("{done} {n} values were left, because somebody changed them after you."),
        })
    }

    /// Whether a change of this person's should wait a moment: the server has told of a newer version that this window does
    /// not show yet, and the change belongs on top of that one.
    pub(super) fn waits_for_newer(&mut self, ctx: &egui::Context) -> bool {
        let now = ctx.input(|i| i.time);
        let behind = self.saves_at_once() && self.dialog.is_none() && self.lan.waiting() && self.live.newer_than(self.lan.live_revision());
        if !behind {
            self.live.edits.held_since = None;
            return false;
        }
        let since = *self.live.edits.held_since.get_or_insert(now);
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        now - since < PATIENCE
    }

    /// Somebody saved between this change's preview and its save. Makes the change again on top of theirs; false when that is
    /// not possible and the person has to be told.
    pub(super) fn make_again(&mut self, error: &RequestError, changes: &[Change], follow: &mut Option<crate::review::Follow>) -> bool {
        if !self.saves_at_once() || !is_stale(error) || self.live.edits.tries >= TRIES { return false; }
        self.live.edits.tries += 1;
        if let Some(revision) = error.current_revision { self.live.told_of(revision); }
        if let Some(remote) = self.lan.remote.as_mut() { (remote.network_approval, remote.merge_base) = (None, None); }
        self.lan.queued_change = Some(changes.to_vec());
        self.lan.queued_follow = follow.take();
        true
    }

    /// A reviewed change of a live project is approved at once. Its warnings, if it has any, are still shown first.
    pub(crate) fn approve_at_once(&mut self) -> bool {
        let plain = self.review_staged.as_ref().is_some_and(|staged| staged.shared && staged.preview.progress_warnings().is_empty());
        if !plain || self.dialog.is_some() || !self.saves_at_once() { return false; }
        self.review_staged = None;
        let sent = self.lan.queue_network_commit();
        self.report(sent.map(|()| "Saving\u{2026}".into()));
        true
    }

    /// What to say when this person's change is saved.
    pub(super) fn saved_words(&self, calculated: bool) -> String {
        match (self.saves_at_once(), calculated) {
            (true, true) => "Saved.".into(),
            (true, false) => "Saved. Press F9 to calculate the new dates.".into(),
            (false, true) => "Shared project committed.".into(),
            (false, false) => "Shared project committed. Calculated dates are cleared; run Schedule (F9) to refresh them.".into(),
        }
    }
}
