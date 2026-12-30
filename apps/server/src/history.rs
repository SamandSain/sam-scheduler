//! Project revision history (read only): the saved versions of a project a member can open, newest first, and what each of
//! them changed. Reading needs View on the project and changes nothing in it; who may not see costs or resources sees the
//! changes without them. Restoring a version saves it as a new one, on top of the others, and needs what a check-in needs:
//! every privilege on the project and full sight of it (version_restore.rs says what comes back).
use crate::{authz::{Privilege, authorize_project}, error::Failure, store::{Account, ProjectAccess, Store, xer_sources}};
use sam_commands::{
    lan::{PreviewCommit, ProjectRevision, REVISION_HISTORY_LIMIT, RevisionChanges, RevisionEntry, RevisionHistory}, version_changes::{self, VersionChanges},
    version_restore::{self, Preview, Request, Restored},
};
use sam_domain::workspace::{CalculatedSchedule, ProjectState};
use tokio_postgres::Transaction;
use tokio::sync::Semaphore;

/// Two versions of a large project fill much of a small server's memory, so one pair is compared at a time.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
/// How far back the last calculated dates are looked for.
const LOOK_BACK: i64 = 50;

/// Of a saved version only its calculation; the rest of it is read over.
#[derive(serde::Deserialize)]
struct Calculated { calculation: Option<CalculatedSchedule> }

impl Store {
    pub(crate) async fn revision_history(&self, account: &Account, project_id: &str) -> Result<RevisionHistory, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project_id, Privilege::View, false).await?;
        let head: i64 = tx.query_one("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&project_id]).await?.get(0);
        // One more than the limit tells whether older versions exist.
        let rows = tx.query(
            "SELECT r.revision, to_char(r.saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), r.editor_account_id, r.via_app,
                    coalesce(nullif(btrim(i.display_name), ''), CASE WHEN g.kind IS NOT NULL THEN i.email END), r.restored_from
             FROM sam_project_revisions r LEFT JOIN sam_account_info i ON i.account_id = r.editor_account_id
             LEFT JOIN sam_guests g ON g.account_id = r.editor_account_id
             WHERE r.project_id = $1 ORDER BY r.revision DESC LIMIT $2",
            &[&project_id, &(REVISION_HISTORY_LIMIT + 1)],
).await?;
        tx.commit().await?;
        let more = rows.len() as i64 > REVISION_HISTORY_LIMIT;
        let revisions = rows.iter().take(REVISION_HISTORY_LIMIT as usize).map(|row| RevisionEntry {
            revision: row.get(0),
            saved_at: row.get::<_, Option<String>>(1).unwrap_or_default(),
            saved_by: row.get(2),
            via_app: row.get(3),
            name: row.get(4),
            restored_from: row.get(5),
        }).collect();
        Ok(RevisionHistory { project_id: project_id.to_owned(), head_revision: head, more, revisions })
    }

    /// A saved version whole, as it was, to look at. Who may read the project may read how it was; what is hidden from somebody in
    /// the project is hidden here too (visibility.rs goes over every answer about a project).
    pub(crate) async fn revision_state(&self, account: &Account, project_id: &str, revision: i64) -> Result<ProjectRevision, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project_id, Privilege::View, false).await?;
        let row = tx.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project_id, &revision])
.await?.ok_or(Failure::NotFound)?;
        let state = xer_sources::read_state(&*tx, row.get(0)).await?;
        if state.document.input.project.id != project_id {
            return Err(Failure::Invalid("This version is from before the project got the ID it has now, so it cannot be opened.".into()));
        }
        // A project linked with others is read whole only by somebody who may read those too, as when it is opened.
        crate::store::require_read_scope(&tx, account, &state, false).await?;
        tx.commit().await?;
        Ok(ProjectRevision { revision, state })
    }

    /// What `revision` changed since the version before it, or since `since`, as `account` may see it.
    pub(crate) async fn revision_changes(&self, account: &Account, project_id: &str, revision: i64, since: Option<i64>) -> Result<RevisionChanges, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let sees = authorize_project(&tx, account, project_id, Privilege::View, false).await?.visibility();
        let before: Option<i64> = tx.query_opt(
            "SELECT (SELECT max(b.revision) FROM sam_project_revisions b WHERE b.project_id = r.project_id AND b.revision < r.revision AND b.revision <= $3)
             FROM sam_project_revisions r WHERE r.project_id = $1 AND r.revision = $2", &[&project_id, &revision, &since.unwrap_or(i64::MAX)],
).await?.ok_or(Failure::NotFound)?.get(0);
        tx.commit().await?;
        drop(client);
        let changes = match before {
            None => None,
            Some(before) => Some(match self.kept_changes(project_id, before, revision).await? {
                Some(kept) => kept,
                None => self.work_out_changes(project_id, before, revision).await?,
            }.seen_by(&sees)),
        };
        Ok(RevisionChanges { project_id: project_id.to_owned(), revision, changes })
    }

    pub(crate) async fn kept_changes(&self, project_id: &str, before: i64, revision: i64) -> Result<Option<VersionChanges>, Failure> {
        let row = self.pool().get().await?.query_opt(
            "SELECT changes FROM sam_revision_changes WHERE project_id = $1 AND revision = $2 AND since = $3 AND format = $4",
            &[&project_id, &revision, &before, &version_changes::FORMAT],
).await?;
        Ok(row.and_then(|row| serde_json::from_value(row.get(0)).ok()))
    }

    /// Compares two saved versions, which never change, and keeps the answer.
    pub(crate) async fn work_out_changes(&self, project_id: &str, before: i64, revision: i64) -> Result<VersionChanges, Failure> {
        let _turn = ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
        // Whoever asked at the same time may have had it worked out while this one waited.
        if let Some(kept) = self.kept_changes(project_id, before, revision).await? { return Ok(kept); }
        let client = self.pool().get().await?;
        let mut states = Vec::with_capacity(2);
        for one in [before, revision] {
            let row = client.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project_id, &one])
.await?.ok_or(Failure::NotFound)?;
            let state: ProjectState = serde_json::from_slice(&xer_sources::materialize(&**client, row.get(0)).await?)?;
            states.push(state);
        }
        let (Some(after), Some(before_state)) = (states.pop(), states.pop()) else { return Err(Failure::NotFound) };
        let earlier = if after.calculation.is_some() && before_state.calculation.is_none() {
            // Quotation marks inside a saved text are written with a backslash, so this is found only where a version has no
            // calculation of its own.
            client.query_opt(
                "SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision < $2 AND revision >= $2 - $3
                 AND position(convert_to('\"calculation\":null', 'UTF8') IN state_payload) = 0 ORDER BY revision DESC LIMIT 1",
                &[&project_id, &before, &LOOK_BACK],
).await?.map(|row| serde_json::from_slice::<Calculated>(row.get(0))).transpose()?.and_then(|found| found.calculation)
        } else { None };
        drop(client);
        let changes = tokio::task::spawn_blocking(move || version_changes::between(before_state, after, earlier.as_ref()))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        // A version deleted meanwhile has no row to keep this for.
        self.pool().get().await?.execute(
            "INSERT INTO sam_revision_changes (project_id, revision, since, format, changes)
             SELECT project_id, revision, $3, $4, $5 FROM sam_project_revisions WHERE project_id = $1 AND revision = $2
             ON CONFLICT (project_id, revision, since) DO UPDATE SET format = excluded.format, changes = excluded.changes",
            &[&project_id, &revision, &before, &version_changes::FORMAT, &serde_json::to_value(&changes)?],
).await?;
        Ok(changes)
    }

    /// What bringing `revision` back would change in the project as it is now. Saves nothing.
    pub(crate) async fn preview_restore(&self, account: &Account, project_id: &str, revision: i64, request: Request) -> Result<Preview, Failure> {
        let _turn = ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let (preview, _) = stage_restore(&tx, account, project_id, revision, request).await?;
        tx.commit().await?;
        Ok(preview)
    }

    /// Saves the previewed version as the next one, when the project is still as it was in the preview.
    pub(crate) async fn commit_restore(&self, account: &Account, project_id: &str, revision: i64, approval: PreviewCommit<Request>) -> Result<Restored, Failure> {
        let _turn = ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let (preview, state) = stage_restore(&tx, account, project_id, revision, approval.request).await?;
        if preview.preview_sha256 != approval.preview_sha256 { return Err(Failure::PreviewMismatch); }
        let saved = Self::save_in(&tx, project_id, account, preview.head_revision, state, true).await?;
        tx.execute("UPDATE sam_project_revisions SET restored_from = $3 WHERE project_id = $1 AND revision = $2", &[&project_id, &saved.revision, &revision]).await?;
        tx.commit().await?;
        Ok(Restored { project_id: project_id.to_owned(), restored_from: revision, revision: saved.revision })
    }
}

async fn stage_restore(tx: &Transaction<'_>, account: &Account, project_id: &str, revision: i64, request: Request) -> Result<(Preview, ProjectState), Failure> {
    let held = authorize_project(tx, account, project_id, Privilege::EditActivities, true).await?;
    crate::checkout::require_whole_project(&held, account)?;
    crate::checkout::require_unlocked(tx, project_id, account).await?;
    let current = Store::load_in(tx, project_id, account, ProjectAccess::FullRead).await?.project;
    if current.revision != request.expected_revision { return Err(Failure::Conflict(current.revision)); }
    let row = tx.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project_id, &revision])
.await?.ok_or(Failure::NotFound)?;
    let old: ProjectState = serde_json::from_slice(&xer_sources::materialize(tx, row.get(0)).await?)?;
    tokio::task::spawn_blocking(move || version_restore::prepare(&current.state, current.revision, old, revision))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)
}

#[cfg(test)]
mod tests {
    use crate::{error::Failure, store::{Account, Store, token_digest}};

    async fn account(store: &Store, tag: &str) -> Account {
        let id = format!("hist-{tag}");
        let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(9) + 0x6c00);
        let digest = token_digest(&token).unwrap();
        store.provision_account(&id, digest).await.unwrap();
        store.account(digest).await.unwrap().needing(crate::authz::Need::Authenticated)
    }

    /// A member reads every saved version newest first and the read writes nothing; someone outside the project is refused.
    #[tokio::test]
    async fn a_member_reads_the_versions_newest_first_and_a_stranger_is_refused() {
        let Some(store) = Store::connect_test_database().await else { return };
        let pid = std::process::id();
        let (viewer, stranger) = (account(&store, &format!("view{pid}")).await, account(&store, &format!("out{pid}")).await);
        let project = format!("PJ-hist-{pid}");
        let client = store.pool().get().await.unwrap();
        client.batch_execute(&format!(
            "INSERT INTO sam_projects (project_id, head_revision) VALUES ('{project}', 2);
             INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ('{project}', 1, '{{}}'::bytea), ('{project}', 2, '{{}}'::bytea);"
)).await.unwrap();
        client.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Viewer')", &[&project, &viewer.id]).await.unwrap();
        let before: i64 = client.query_one("SELECT COUNT(*) FROM sam_project_revisions WHERE project_id = $1", &[&project]).await.unwrap().get(0);
        let history = store.revision_history(&viewer, &project).await.unwrap();
        assert_eq!(history.head_revision, 2);
        assert_eq!(history.revisions.iter().map(|r| r.revision).collect::<Vec<_>>(), [2, 1]);
        assert!(!history.more);
        let after: i64 = client.query_one("SELECT COUNT(*) FROM sam_project_revisions WHERE project_id = $1", &[&project]).await.unwrap().get(0);
        assert_eq!(before, after, "reading the history writes nothing");
        assert!(matches!(store.revision_history(&stranger, &project).await, Err(Failure::NotFound | Failure::Forbidden)));
    }
}
