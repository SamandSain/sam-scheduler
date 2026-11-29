//! Focused checks for the shared Admin Categories (ADMINISTRATION-014, part 2). They need a disposable PostgreSQL schema
//! that `sam-server migrate` already prepared: set SAM_TEST_DATABASE_URL (loopback only). Without it they pass without
//! running. They are written to be compiled now and run at the end of the whole build (BUILT.md).
use super::{Account, Store, token_digest};
use crate::error::Failure;
use sam_commands::{admin_categories::Request, lan::PreviewCommit};
use sam_domain::categories::{Change, NotebookTopic, Saved};

/// The Admin Categories are one server-wide set with one revision, so these tests take turns (as authz_tests does for
/// the global security settings); run in parallel, one test's Commit makes the other's Preview stale.
static CATEGORIES_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn test_store() -> Option<Store> {
    std::env::var("SAM_TEST_DATABASE_URL").ok().map(|url| Store::connect(&url).unwrap())
}

async fn account(store: &Store, tag: &str, admin: bool) -> Account {
    let id = format!("cat-{tag}");
    let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(9) + 0xca7);
    let digest = token_digest(&token).unwrap();
    store.provision_account(&id, digest).await.unwrap();
    if admin {
        store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[&id]).await.unwrap();
    }
    store.account(digest).await.unwrap().needing(crate::authz::Need::Authenticated)
}

/// The saved set as the server reads it now, with one more notebook topic.
async fn with_topic(store: &Store, actor: &Account, name: &str) -> (Saved, Request) {
    let saved: Saved = serde_json::from_value(store.read_admin_categories(actor).await.unwrap()).unwrap();
    let mut dictionary = saved.dictionary.clone();
    dictionary.notebook_topics.push(NotebookTopic { name: name.into(), eps: false, project: false, wbs: false, activity: true });
    (saved.clone(), Request { change: Change { expected_revision: saved.revision, dictionary } })
}

#[tokio::test]
async fn only_an_administrator_changes_the_set_and_a_stale_revision_is_refused() {
    let Some(store) = test_store() else { return };
    let _turn = CATEGORIES_TEST.lock().await;
    let pid = std::process::id();
    let (ann, root) = (account(&store, &format!("ann{pid}"), false).await, account(&store, &format!("root{pid}"), true).await);
    let topic = format!("Topic {pid} A");
    let (before, request) = with_topic(&store, &ann, &topic).await;
    assert!(matches!(store.preview_admin_categories(&ann, &request).await, Err(Failure::AdminRequired)));
    let preview = store.preview_admin_categories(&root, &request).await.unwrap();
    assert_eq!(preview["refusals"].as_array().unwrap().len(), 0);
    let commit = PreviewCommit { request: request.clone(), preview_sha256: preview["preview_sha256"].as_str().unwrap().into() };
    assert!(matches!(store.commit_admin_categories(&ann, &commit).await, Err(Failure::AdminRequired)));
    let saved = store.commit_admin_categories(&root, &commit).await.unwrap();
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["after"]["revision"], before.revision + 1);
    // Anyone enabled reads the new set; replaying the same request is a stale revision.
    let read = store.read_admin_categories(&ann).await.unwrap();
    assert!(read["dictionary"]["notebook_topics"].as_array().unwrap().iter().any(|t| t["name"] == topic.as_str()));
    assert!(matches!(store.commit_admin_categories(&root, &commit).await, Err(Failure::CategoriesConflict(r)) if r == before.revision + 1));
}

#[tokio::test]
async fn a_changed_preview_saves_nothing() {
    let Some(store) = test_store() else { return };
    let _turn = CATEGORIES_TEST.lock().await;
    let pid = std::process::id();
    let root = account(&store, &format!("rootb{pid}"), true).await;
    let (_, request) = with_topic(&store, &root, &format!("Topic {pid} B")).await;
    let commit = PreviewCommit { request, preview_sha256: "0".repeat(64) };
    assert!(matches!(store.commit_admin_categories(&root, &commit).await, Err(Failure::PreviewMismatch)));
}

#[tokio::test]
async fn a_notebook_topic_a_stored_project_uses_cannot_be_removed() {
    let Some(store) = test_store() else { return };
    let _turn = CATEGORIES_TEST.lock().await;
    let pid = std::process::id();
    let root = account(&store, &format!("rootc{pid}"), true).await;
    let topic = format!("Topic {pid} C");
    let (_, add) = with_topic(&store, &root, &topic).await;
    let preview = store.preview_admin_categories(&root, &add).await.unwrap();
    store.commit_admin_categories(&root, &PreviewCommit { request: add, preview_sha256: preview["preview_sha256"].as_str().unwrap().into() }).await.unwrap();
    // A stored project whose activity note uses the topic (a minimal state: only the part the guard reads).
    let project = format!("PJ-cat-{pid}");
    let state = serde_json::json!({"document": {"activity_notes": [{"topic": topic, "text": "x"}]}}).to_string().into_bytes();
    // The project's head is a deferred foreign key to its revision, so both rows go in one transaction.
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    tx.execute("INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 1)", &[&project]).await.unwrap();
    tx.execute("INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ($1, 1, $2)", &[&project, &state]).await.unwrap();
    tx.commit().await.unwrap();
    drop(client);
    // Remove the topic again: the Preview names the refusal and the Commit saves nothing.
    let now: Saved = serde_json::from_value(store.read_admin_categories(&root).await.unwrap()).unwrap();
    let mut dictionary = now.dictionary.clone();
    dictionary.notebook_topics.retain(|t| t.name != topic);
    let remove = Request { change: Change { expected_revision: now.revision, dictionary } };
    let preview = store.preview_admin_categories(&root, &remove).await.unwrap();
    assert!(!preview["refusals"].as_array().unwrap().is_empty(), "the Preview names what the guard refuses");
    let commit = PreviewCommit { request: remove, preview_sha256: preview["preview_sha256"].as_str().unwrap().into() };
    assert!(matches!(store.commit_admin_categories(&root, &commit).await, Err(Failure::Invalid(m)) if m.contains("Nothing was saved")));
    let after: Saved = serde_json::from_value(store.read_admin_categories(&root).await.unwrap()).unwrap();
    assert_eq!(after.revision, now.revision, "nothing was saved");
}
