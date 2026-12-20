//! Durable desktop drafts (ADMINISTRATION-010-SAM-RECOVERY, desktop half). SAM's own behaviour.
//! The open project's uncommitted work is kept in a draft file beside the workspace (see
//! sam-storage drafts) while the project is dirty, and offered back on the next open. A draft is
//! never a revision: only Commit Changes saves. A draft made on an older head than the stored one
//! is set aside, not applied, so it cannot overwrite a later save.
use crate::app::App;
use sam_commands::Session;
use sam_storage::drafts::{self, Fit, StandaloneDraft};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// What the desktop has written, so a draft is removed when its work is committed or discarded.
#[derive(Default)]
pub(crate) struct Keeper {
    last_time: Option<f64>,
    standalone: BTreeSet<String>,
    shared: Option<(String, String)>,
    /// The change stamp each standalone draft was last written at, so an unchanged project is not written again.
    written: std::collections::BTreeMap<String, u64>,
    /// Draft writes running on a worker thread (a large project took seconds to write on the window's own thread).
    writing: Vec<std::thread::JoinHandle<(String, u64, Result<(), String>)>>,
}

const INTERVAL_SECONDS: f64 = 2.0;

/// Move an unusable draft aside (never deleted) and return where it went.
pub(crate) fn set_aside(path: &Path) -> Result<PathBuf, String> {
    let mut target = path.with_extension("json.set-aside");
    let mut n = 1;
    while target.exists() {
        target = path.with_extension(format!("json.set-aside{n}"));
        n += 1;
    }
    std::fs::rename(path, &target).map_err(|error| format!("The saved draft could not be set aside: {error}"))?;
    Ok(target)
}

fn kept_text(path: &Path) -> String {
    set_aside(path).map(|p| format!(" It was kept at {}.", p.display())).unwrap_or_else(|error| format!(" {error}"))
}

/// After a standalone project opens: lay a saved draft over it when it started from the stored
/// head, otherwise set it aside and say so. The result is uncommitted either way.
pub(crate) fn recover_standalone(workspace: &Path, session: Session) -> (Session, Option<String>) {
    let id = session.document().input.project.id.clone();
    let saved = match drafts::read_standalone(workspace, &id) {
        Ok(Some(saved)) => saved,
        Ok(None) => return (session, None),
        Err(error) => return (session, Some(error)),
    };
    let path = drafts::standalone_path(workspace, &id);
    let head = session.revision();
    match drafts::fit(saved.base_revision, Some(head)) {
        Fit::Current => match Session::from_draft(session.state().clone(), head, saved.state) {
            Ok(recovered) => (
                recovered,
                Some("Recovered your uncommitted changes from the saved draft. Commit Changes (F10) saves them.".to_owned()),
),
            Err(error) => {
                let kept = kept_text(&path);
                (session, Some(format!("The saved draft was not applied: {error}.{kept}")))
            }
        },
        Fit::Stale { head } => {
            let kept = kept_text(&path);
            (
                session,
                Some(format!(
                    "Your unsaved changes were made on an older saved version (version {}) than the one now stored (version {head}), so they were not applied.{kept}",
                    saved.base_revision
)),
)
        }
        Fit::ProjectGone => (session, None),
    }
}

impl App {
    /// Called every frame. Writes a draft for each dirty stored project and for the pending shared
    /// edit at most every two seconds, and removes a draft once its work is clean.
    pub(crate) fn persist_drafts(&mut self, now: f64) {
        if self.drafts.last_time.is_some_and(|t| now - t < INTERVAL_SECONDS) || self.lan.busy() {
            return;
        }
        // Writes in flight finish first: nothing is removed or rewritten under them.
        let mut failure = None;
        if !self.drafts.writing.is_empty() {
            if !self.drafts.writing.iter().all(|w| w.is_finished()) {
                return;
            }
            for done in std::mem::take(&mut self.drafts.writing) {
                match done.join() {
                    Ok((id, stamp, Ok(()))) => { self.drafts.written.insert(id, stamp); }
                    Ok((_, _, Err(error))) => failure = Some(error),
                    Err(_) => failure = Some("A draft could not be written.".to_owned()),
                }
            }
        }
        self.drafts.last_time = Some(now);
        let workspace = self.workspace_path.clone();
        let mut live = BTreeSet::new();
        if !self.lan.active() {
            for session in self.session.iter().chain(self.open_projects.other.values()) {
                if !session.dirty() || session.revision() == 0 {
                    continue;
                }
                let id = session.document().input.project.id.clone();
                let stamp = session.change_stamp();
                if self.drafts.written.get(&id) == Some(&stamp) {
                    live.insert(id);
                    continue;
                }
                let draft = StandaloneDraft {
                    project_id: id.clone(),
                    base_revision: session.revision(),
                    state: session.state().clone(),
                };
                let to = workspace.clone();
                #[cfg(not(target_arch = "wasm32"))]
                self.drafts.writing.push(std::thread::spawn(move || {
                    let result = drafts::write_standalone(&to, &draft);
                    (draft.project_id.clone(), stamp, result)
                }));
                // The browser starts no thread: the draft is written here and its result read at once.
                #[cfg(target_arch = "wasm32")]
                match drafts::write_standalone(&to, &draft) {
                    Ok(()) => { self.drafts.written.insert(draft.project_id.clone(), stamp); }
                    Err(error) => failure = Some(error),
                }
                live.insert(id);
            }
        }
        for gone in self.drafts.standalone.difference(&live).cloned().collect::<Vec<_>>() {
            let _ = drafts::remove_standalone(&workspace, &gone);
            self.drafts.written.remove(&gone);
        }
        self.drafts.standalone = live;
        let shared = self.shared_draft_snapshot();
        let key = shared.as_ref().map(|d| (d.origin.clone(), d.project_id.clone()));
        if let Some(draft) = &shared
            && let Err(error) = drafts::write_shared_duration(&workspace, draft)
        {
            failure = Some(error);
        }
        if let Some(previous) = self.drafts.shared.take()
            && key.as_ref() != Some(&previous)
        {
            let _ = drafts::remove_shared_duration(&workspace, &previous.0, &previous.1);
        }
        self.drafts.shared = key;
        if let Some(error) = failure {
            self.message = error;
            self.failure = true;
        }
    }
}
