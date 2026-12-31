//! A whole SAM project from somebody's own computer, added to the server as a new project (Open Project > Copy to Cloud, File > Import, and
//! bring.rs for a whole folder of them). What arrives is SAM's project file (`Session::export_project_bytes`), with baselines, layouts and
//! dates. Whoever may add projects here may bring one in; it is then theirs, as a project they made on the server. An ID that is taken is
//! never replaced, unless the person asked for it: then the file is the project's next version.
use super::{Account, Store, insert_initial_project, migration::BATCH_LOCK, project_copy::admit};
use crate::{admin_preferences, authz::{Privilege, authorize_add_projects, authorize_admin, authorize_project}, checkout, error::Failure, global_security, obs, team_access};
use sam_commands::{Session, import_session_bytes, lan::BroughtIn};
use sam_domain::workspace::ProjectState;
use std::collections::BTreeSet;
use tokio_postgres::Transaction;

/// Who brings something in: the person at the screen, or the job they started, which goes on after they have signed out.
#[derive(Clone, Copy)]
pub(crate) enum By<'a> { Person(&'a Account), Job(&'a str) }

impl By<'_> {
    fn id(&self) -> &str { match self { Self::Person(account) => &account.id, Self::Job(id) => id } }

    async fn may_add(&self, tx: &Transaction<'_>) -> Result<(), Failure> {
        match self {
            Self::Person(account) => authorize_add_projects(tx, account, true).await,
            // The same question as for the person, asked again now: their seat may have changed since they pressed the button.
            Self::Job(id) => {
                let there = tx.query_opt("SELECT 1 FROM sam_accounts WHERE account_id = $1 AND NOT disabled AND deleted_at IS NULL FOR SHARE", &[id]).await?.is_some();
                if there && (is_admin(tx, id).await? || team_access::is_adding_editor(tx, id).await?) { Ok(()) } else { Err(Failure::AdminRequired) }
            }
        }
    }

    /// Whether they may put a file in the place of project `id` at its newest version. `own`: they brought that version themselves and nobody
    /// has worked on the project since.
    async fn may_replace(&self, tx: &Transaction<'_>, id: &str, own: bool) -> Result<(), Failure> {
        match self {
            Self::Person(account) => {
                if !own { authorize_admin(tx, account, true).await?; }
                checkout::require_whole_project(&authorize_project(tx, account, id, Privilege::View, true).await?, account)
            }
            Self::Job(who) => if own || is_admin(tx, who).await? { Ok(()) } else { Err(Failure::AdminRequired) },
        }
    }
}

async fn is_admin(tx: &Transaction<'_>, id: &str) -> Result<bool, Failure> { Ok(tx.query_opt("SELECT 1 FROM sam_admins WHERE account_id = $1", &[&id]).await?.is_some()) }

/// One project on its way in.
pub(crate) struct Piece {
    /// SAM's project file.
    pub bytes: Vec<u8>,
    /// Another ID than its own; only for a project that goes alone.
    pub id: Option<String>,
    /// The version of the project with its ID whose place it takes.
    pub replace: Option<i64>,
    /// The SHA-256 of the file it was read from.
    pub file: Option<String>,
}

/// Who opens a new project beside the person who brought it.
#[derive(Clone, Default)]
pub(crate) enum Opens {
    /// Whoever the rules of the server let in (team_access.rs).
    #[default]
    AsUsual,
    /// Nobody but these.
    Only(Vec<String>),
    /// Everybody on the team, also where the team keeps its projects apart.
    Everybody,
}

fn read(pieces: Vec<Piece>) -> Result<Vec<(ProjectState, Option<i64>, Option<String>)>, String> {
    let mut out = vec![];
    for piece in pieces {
        let mut session: Session = import_session_bytes(&piece.bytes)?;
        if let Some(id) = piece.id.filter(|id| *id != session.document().input.project.id) { session.as_new_project(&id)?; }
        out.push((session.state().clone(), piece.replace, piece.file));
    }
    let ids: BTreeSet<String> = out.iter().map(|p| p.0.document.input.project.id.clone()).collect();
    // Relationships among the projects that come together have both their ends.
    if out.iter().flat_map(|p| &p.0.document.interproject_relationships).any(|link| !ids.contains(&link.predecessor.project) || !ids.contains(&link.successor.project)) {
        return Err("This project has relationships with activities of other projects, which would point to nothing on the server. Remove them first, or copy the project within SAM without its external relationships.".into());
    }
    Ok(out)
}

/// Remembers which file a version came from.
pub(super) async fn came_from(tx: &Transaction<'_>, id: &str, revision: i64, file: Option<&str>) -> Result<(), Failure> {
    if file.is_some() { tx.execute("UPDATE sam_project_revisions SET file_sha256 = $3 WHERE project_id = $1 AND revision = $2", &[&id, &revision, &file]).await?; }
    Ok(())
}

impl Store {
    pub(crate) async fn bring_in(&self, actor: &Account, bytes: Vec<u8>, id: Option<String>, file: Option<String>) -> Result<BroughtIn, Failure> {
        self.bring(By::Person(actor), vec![Piece { bytes, id, replace: None, file }], &Opens::AsUsual).await?.pop().ok_or(Failure::Invariant("Nothing was brought in."))
    }

    /// The file as the next version of the project that has its ID here, for whoever may replace a project from an XER: an
    /// administrator, and whoever brought that project here, as long as nobody has worked on it since. `revision` is the version the
    /// person saw; a newer one is not written over.
    pub(crate) async fn replace_with_file(&self, actor: &Account, bytes: Vec<u8>, revision: i64, file: Option<String>) -> Result<BroughtIn, Failure> {
        self.bring(By::Person(actor), vec![Piece { bytes, id: None, replace: Some(revision), file }], &Opens::AsUsual).await?.pop().ok_or(Failure::Invariant("Nothing was brought in."))
    }

    /// The projects in one step: all of them, or none.
    pub(crate) async fn bring(&self, by: By<'_>, pieces: Vec<Piece>, opens: &Opens) -> Result<Vec<BroughtIn>, Failure> {
        let pieces = tokio::task::spawn_blocking(move || read(pieces)).await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        for (state, ..) in &pieces { admit(state)?; }
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        for lock in [BATCH_LOCK, global_security::LOCK, obs::LOCK, admin_preferences::LOCK] {
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&lock]).await?;
        }
        by.may_add(&tx).await?;
        let who = by.id();
        let mut done = vec![];
        for (state, replace, file) in pieces {
            let id = state.document.input.project.id.clone();
            let (state, revision) = match replace {
                None => {
                    if !insert_initial_project(&tx, &id, &serde_json::to_vec(&state)?).await? { return Err(Failure::ProjectIdTaken(id)); }
                    tx.execute("UPDATE sam_project_revisions SET editor_account_id = $2 WHERE project_id = $1 AND revision = 1", &[&id, &who]).await?;
                    tx.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&id, &who]).await?;
                    if let Opens::Only(others) = opens {
                        tx.execute("INSERT INTO sam_projects_apart (project_id) VALUES ($1)", &[&id]).await?;
                        team_access::open_for(&tx, &id, others).await?;
                    }
                    if let Opens::Everybody = opens { team_access::open_for_all(&tx, &id).await?; }
                    (state, 1)
                }
                Some(seen) => self.next_version(&tx, by, &id, state, seen).await?,
            };
            if let By::Person(account) = by { crate::agents::attribute(&tx, account, &id, revision).await?; }
            came_from(&tx, &id, revision, file.as_deref()).await?;
            global_security::sync(&tx, Some((&id, &state))).await?;
            done.push(BroughtIn { project_id: id, revision, name: state.document.name });
        }
        tx.commit().await?;
        Ok(done)
    }

    async fn next_version(&self, tx: &Transaction<'_>, by: By<'_>, id: &str, file: ProjectState, seen: i64) -> Result<(ProjectState, i64), Failure> {
        let who = by.id();
        let row = tx.query_opt("SELECT p.head_revision, r.state_payload, r.file_sha256 IS NOT NULL AND r.editor_account_id = $2 FROM sam_projects p
            JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
            WHERE p.project_id = $1 FOR UPDATE OF p", &[&id, &who]).await?.ok_or(Failure::NotFound)?;
        by.may_replace(tx, id, row.get::<_, Option<bool>>(2) == Some(true)).await?;
        let head: i64 = row.get(0);
        if head != seen { return Err(Failure::GroupConflict { project: id.to_owned(), revision: head }); }
        checkout::require_no_lock(tx, id).await?;
        let saved: ProjectState = serde_json::from_slice(&super::xer_sources::materialize(tx, row.get(1)).await?)?;
        let state = tokio::task::spawn_blocking(move || -> Result<_, String> {
            let mut session = Session::from_persisted_state(saved, seen)?;
            session.take_newer_file(&file)?;
            let state = session.state().clone();
            // A project that schedules automatically is calculated when it is saved, as every later save is.
            Ok(if state.calculation.is_none() { crate::record_merge::calculated(state, seen) } else { state })
        }).await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        let state = super::marked(state)?;
        admit(&state)?;
        let next = head.checked_add(1).ok_or(Failure::Invariant("Project revisions exhausted."))?;
        tx.execute("UPDATE sam_projects SET head_revision = $2 WHERE project_id = $1", &[&id, &next]).await?;
        super::xer_sources::insert_revision(tx, id, next, &serde_json::to_vec(&state)?, &state, Some(who)).await?;
        Ok((state, next))
    }
}
