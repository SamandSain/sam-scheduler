//! The storage provider behind N32's deferred open. One trait, one workspace implementation:
//! `open` returns a project's current head, with notebook and feedback text deferred when asked; `detail` answers one
//! revision-bound object; `hydrate` returns the whole project once it is still at the revision the deferred open
//! showed. The deferral is a PROJECTION of the stored revision (`project_payload::defer`), so no stored byte changes and
//! no migration or backfill is needed: a revision saved before this provider existed opens, defers and hydrates the same
//! way. The shared server and the standalone workspace use the same projection.
use crate::project_payload::{self, Deferral, Payload, Request};
use sam_domain::workspace::ProjectState;
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use std::{path::{Path, PathBuf}, sync::mpsc::{self, Receiver}};

/// What an open returns: the revision, the state (placeholders in place of deferred text) and what was left out.
#[derive(Debug)]
pub struct Opened {
    pub revision: i64,
    pub state: ProjectState,
    /// None: a whole read; nothing was deferred.
    pub large_text: Option<Deferral>,
}

pub trait DetailProvider {
    /// The project's head. With `defer`, notebook and feedback text are replaced by `NOT_LOADED` and listed.
    fn open(&self, project_id: &str, defer: bool) -> Result<Opened, String>;
    /// One object at the revision the open showed; refused when the project has moved.
    fn detail(&self, project_id: &str, request: &Request) -> Result<Payload, String>;
    /// The whole project, only while it is still at `deferral`'s revision. A moved project is refused so a planner
    /// never works on a mixture of two revisions; reopen instead.
    fn hydrate(&self, project_id: &str, deferral: &Deferral) -> Result<Opened, String>;
}

/// The standalone workspace as a provider. Current heads hold the whole revision, so each call reads it whole and the
/// projection makes the open light; a later provider that reads objects by reference replaces this one behind the
/// same trait.
#[cfg(feature = "local-store")]
pub struct WorkspaceProvider<'a>(pub &'a Workspace);

#[cfg(feature = "local-store")]
impl DetailProvider for WorkspaceProvider<'_> {
    fn open(&self, project_id: &str, defer: bool) -> Result<Opened, String> {
        let mut record = self.0.load(project_id)?;
        let large_text = defer.then(|| project_payload::defer(&mut record.state.document, record.revision));
        Ok(Opened { revision: record.revision, state: record.state, large_text })
    }

    fn detail(&self, project_id: &str, request: &Request) -> Result<Payload, String> {
        project_payload::read(self.0, project_id, request)
    }

    fn hydrate(&self, project_id: &str, deferral: &Deferral) -> Result<Opened, String> {
        if deferral.project_id != project_id {
            return Err("That deferred open belongs to a different project.".into());
        }
        let record = self.0.load(project_id)?;
        if record.revision != deferral.revision {
            return Err(format!(
                "Project moved to revision {} since this open (revision {}). Reopen it; nothing was loaded.",
                record.revision, deferral.revision
));
        }
        Ok(Opened { revision: record.revision, state: record.state, large_text: None })
    }
}

/// Background hydration: reads the whole project on its own thread from its own read-only handle, so the window stays
/// responsive. The result arrives on the channel; dropping the receiver abandons it.
#[cfg(feature = "local-store")]
pub fn hydrate_in_background(workspace: &Path, project_id: &str, deferral: Deferral) -> Receiver<Result<Opened, String>> {
    let (tx, rx) = mpsc::channel();
    let (path, id): (PathBuf, String) = (workspace.to_path_buf(), project_id.to_owned());
    let spawned = std::thread::Builder::new().name("sam-hydrate".into()).spawn({
        let tx = tx.clone();
        move || {
            let result = Workspace::open_read_only(&path).and_then(|w| WorkspaceProvider(&w).hydrate(&id, &deferral));
            let _ = tx.send(result);
        }
    });
    if let Err(error) = spawned {
        let _ = tx.send(Err(format!("Could not start the background read: {error}")));
    }
    rx
}
