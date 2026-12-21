//! Project revision history (read only): the saved versions of a project a member can open, newest first. Reading
//! needs View on the project and writes nothing; restoring a version is a separate, reviewed change.
use crate::{authz::{Privilege, authorize_project}, error::Failure, store::{Account, Store}};
use sam_commands::lan::{REVISION_HISTORY_LIMIT, RevisionEntry, RevisionHistory};

impl Store {
    pub(crate) async fn revision_history(&self, account: &Account, project_id: &str) -> Result<RevisionHistory, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project_id, Privilege::View, false).await?;
        if !held.visibility().is_full() {
            return Err(Failure::Forbidden);
        }
        let head: i64 = tx.query_one("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&project_id]).await?.get(0);
        // One more than the limit tells whether older versions exist.
        let rows = tx.query(
            "SELECT revision, to_char(saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), editor_account_id, via_app
             FROM sam_project_revisions WHERE project_id = $1 ORDER BY revision DESC LIMIT $2",
            &[&project_id, &(REVISION_HISTORY_LIMIT + 1)],
).await?;
        tx.commit().await?;
        let more = rows.len() as i64 > REVISION_HISTORY_LIMIT;
        let revisions = rows.iter().take(REVISION_HISTORY_LIMIT as usize).map(|row| RevisionEntry {
            revision: row.get(0),
            saved_at: row.get::<_, Option<String>>(1).unwrap_or_default(),
            saved_by: row.get(2),
            via_app: row.get(3),
        }).collect();
        Ok(RevisionHistory { project_id: project_id.to_owned(), head_revision: head, more, revisions })
    }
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
