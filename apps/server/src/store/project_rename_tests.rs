//! A new Project ID on the shared server. Set SAM_TEST_DATABASE_URL to a disposable
//! loopback database. The tests migrate it at startup and skip if the variable is absent.
use super::{Account, Store, token_digest};
use crate::{authz::{Need, Privilege}, error::Failure};
use sam_commands::{Session, lan::PreviewCommit, new_document, project_rename::Request};

async fn account(store: &Store, tag: &str) -> Account {
    let id = format!("ren-{tag}");
    let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(11) + 0x7d00);
    let digest = token_digest(&token).unwrap();
    store.provision_account(&id, digest).await.unwrap();
    store.account(digest).await.unwrap().needing(Need::Authenticated)
}

async fn project(store: &Store, id: &str, members: &[(&Account, &str)]) {
    let session = Session::new(new_document(id, "Rename source", "2170-02-05 08:00").unwrap()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
    for (account, profile) in members {
        store.set_profile(id, &account.id, profile).await.unwrap();
    }
}

fn editor(account: &Account) -> Account {
    account.needing(Need::Project(Privilege::EditActivities))
}

async fn rows_naming(store: &Store, id: &str) -> i64 {
    let client = store.pool().get().await.unwrap();
    let mut total = 0;
    for table in ["sam_projects", "sam_project_revisions", "sam_project_memberships", "sam_project_locks", "sam_layouts", "sam_reports"] {
        let n: i64 = client.query_one(&format!("SELECT count(*) FROM {table} WHERE project_id = $1"), &[&id]).await.unwrap().get(0);
        total += n;
    }
    total
}

#[tokio::test]
async fn a_new_project_id_moves_the_head_history_and_grants_in_one_commit() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let ann = account(&store, &format!("ann{pid}")).await;
    let (old, new) = (format!("REN-OLD-{pid}"), format!("REN NEW/{pid}"));
    project(&store, &old, &[(&ann, "Editor")]).await;
    let request = Request { expected_revision: 1, new_id: new.clone() };
    let preview = store.preview_project_rename(&editor(&ann), &old, &request).await.unwrap();
    assert_eq!(preview.renamed.state.document.input.project.id, new);
    assert_eq!(rows_naming(&store, &new).await, 0, "a Preview stores nothing");
    let receipt = store.commit_project_rename(&editor(&ann), &old, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await.unwrap();
    assert_eq!((receipt.previous_id.as_str(), receipt.project.as_str(), receipt.revision), (old.as_str(), new.as_str(), 2));
    assert_eq!(rows_naming(&store, &old).await, 0, "nothing names the old ID");
    let client = store.pool().get().await.unwrap();
    let revisions: Vec<i64> = client.query("SELECT revision FROM sam_project_revisions WHERE project_id = $1 ORDER BY revision", &[&new]).await.unwrap()
.iter().map(|r| r.get(0)).collect();
    assert_eq!(revisions, vec![1, 2], "the history moved with the project and the rename is its next revision");
    let first: Vec<u8> = client.query_one("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = 1", &[&new]).await.unwrap().get(0);
    let first: sam_domain::workspace::ProjectState = serde_json::from_slice(&first).unwrap();
    assert_eq!(first.document.input.project.id, old, "revision 1 keeps the bytes it was saved with");
    let loaded = store.load(&new, &editor(&ann), super::ProjectAccess::Write).await.unwrap();
    assert_eq!(loaded.project.revision, 2);
    assert_eq!(loaded.project.state.document.settings.default_project, new);
    assert!(matches!(store.load(&old, &editor(&ann), super::ProjectAccess::Write).await, Err(Failure::NotFound)));
}

#[tokio::test]
async fn a_taken_id_another_users_lock_and_a_stale_preview_change_nothing() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let (ann, bob) = (account(&store, &format!("lann{pid}")).await, account(&store, &format!("lbob{pid}")).await);
    let (old, other) = (format!("REN-A-{pid}"), format!("REN-B-{pid}"));
    project(&store, &old, &[(&ann, "Editor"), (&bob, "Editor")]).await;
    project(&store, &other, &[(&ann, "Editor")]).await;
    // A Project ID names one project, ignoring letter case.
    let taken = Request { expected_revision: 1, new_id: other.to_lowercase() };
    assert!(matches!(store.preview_project_rename(&editor(&ann), &old, &taken).await, Err(Failure::Invalid(m)) if m.contains("already used")));
    // Another user's exclusive access blocks it (the standard behaviour "Exclusive": others read only).
    store.take_exclusive(&bob, &old).await.unwrap();
    let request = Request { expected_revision: 1, new_id: format!("REN-C-{pid}") };
    assert!(matches!(store.preview_project_rename(&editor(&ann), &old, &request).await, Err(Failure::ProjectLocked(_))));
    store.release_lock(&bob, &old, false).await.unwrap();
    let preview = store.preview_project_rename(&editor(&ann), &old, &request).await.unwrap();
    // A different new ID than the one previewed does not commit.
    let changed = Request { new_id: format!("REN-D-{pid}"), ..request.clone() };
    let result = store.commit_project_rename(&editor(&ann), &old, PreviewCommit { request: changed, preview_sha256: preview.preview_sha256.clone() }).await;
    assert!(matches!(result, Err(Failure::PreviewMismatch)));
    assert!(rows_naming(&store, &old).await > 0, "nothing moved");
    // A viewer cannot change the ID.
    let viewer = account(&store, &format!("lview{pid}")).await;
    store.set_profile(&old, &viewer.id, "Viewer").await.unwrap();
    assert!(store.preview_project_rename(&editor(&viewer), &old, &request).await.is_err());
}

#[tokio::test]
async fn startup_repairs_old_project_ids_once_and_keeps_the_original_revision() {
    let Some(store) = Store::connect_test_database().await else { return };
    let old = format!("legacy-{}/..", std::process::id());
    let taken = old.replace("/..", "/_..");
    let new = format!("{taken}-2");
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    for id in [&old, &taken] {
        let doc = new_document("SOURCE", "Older backup", "2026-04-01 08:00").unwrap();
        let mut state = Session::new(doc).unwrap().state().clone();
        state.document.input.project.id = id.clone();
        state.document.settings.default_project = id.clone();
        tx.execute("INSERT INTO sam_projects(project_id, head_revision) VALUES($1, 1)", &[id]).await.unwrap();
        super::xer_sources::insert_revision(&tx, id, 1, &serde_json::to_vec(&state).unwrap(), &state, None).await.unwrap();
    }
    let messages = super::project_rename::repair_ids(&tx).await.unwrap();
    assert!(messages.iter().any(|line| line.contains(&old) && line.contains(&new)));
    assert!(super::project_rename::repair_ids(&tx).await.unwrap().is_empty());
    let history = tx.query("SELECT state_payload FROM sam_project_revisions WHERE project_id=$1 ORDER BY revision", &[&new]).await.unwrap();
    assert_eq!(history.len(), 2);
    for (row, id) in history.iter().zip([&old, &new]) {
        let state: sam_domain::workspace::ProjectState = serde_json::from_slice(row.get(0)).unwrap();
        assert_eq!(&state.document.input.project.id, id);
    }
    assert!(tx.query_opt("SELECT 1 FROM sam_account_audit WHERE action='project_id_repair' AND position($1 in summary)>0", &[&new]).await.unwrap().is_some());
    tx.rollback().await.unwrap();
}
