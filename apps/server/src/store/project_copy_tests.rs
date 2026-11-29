//! Focused checks for reviewed project copy and guarded project delete on the server (STRUCTURE-015 part 2). They need
//! a disposable PostgreSQL schema that `sam-server migrate` already prepared: set SAM_TEST_DATABASE_URL (loopback
//! only). Without it they pass without running. Written in the build, run in the end-of-build testing (BUILT.md).
use super::{Account, Store, token_digest};
use crate::{authz::Need, error::Failure};
use sam_commands::{
    Session,
    lan::PreviewCommit,
    new_document,
    project_copy::{CopyRequest, DeleteRequest, Options},
};

fn test_store() -> Option<Store> {
    std::env::var("SAM_TEST_DATABASE_URL").ok().map(|url| Store::connect(&url).unwrap())
}

async fn account(store: &Store, tag: &str, admin: bool) -> Account {
    let id = format!("pcd-{tag}");
    let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(9) + 0x7c00);
    let digest = token_digest(&token).unwrap();
    store.provision_account(&id, digest).await.unwrap();
    if admin {
        store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[&id]).await.unwrap();
    }
    store.account(digest).await.unwrap().needing(Need::Authenticated)
}

async fn source(store: &Store, id: &str, members: &[(&Account, &str)]) {
    let session = Session::new(new_document(id, "Source project", "2170-02-05 08:00").unwrap()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
    for (account, profile) in members {
        store.set_profile(id, &account.id, profile).await.unwrap();
    }
}

fn copy_request(source: &str, new_id: &str) -> CopyRequest {
    CopyRequest { source: source.into(), new_id: new_id.into(), new_name: "Copy of source".into(), options: Options::all() }
}

async fn exists(store: &Store, id: &str) -> bool {
    store.pool().get().await.unwrap().query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&id]).await.unwrap().is_some()
}

#[tokio::test]
async fn a_full_access_account_copies_a_project_and_alone_holds_the_copy() {
    let Some(store) = test_store() else { return };
    let pid = std::process::id();
    let (ann, bob) = (account(&store, &format!("ann{pid}"), false).await, account(&store, &format!("bob{pid}"), false).await);
    let src = format!("PCD-SRC-{pid}");
    let new_id = format!("PCD-CPY-{pid}");
    source(&store, &src, &[(&ann, "Editor"), (&bob, "Editor")]).await;
    let request = copy_request(&src, &new_id);
    let preview = store.preview_project_copy(&ann.needing(Need::Project(crate::authz::Privilege::View)), &request).await.unwrap();
    assert!(!exists(&store, &new_id).await, "a Preview stores nothing");
    assert!(preview.lines.iter().any(|l| l.contains("Only this account is granted the copy")));
    let receipt = store.commit_project_copy(&ann.needing(Need::Project(crate::authz::Privilege::View)), PreviewCommit { request: request.clone(), preview_sha256: preview.preview_sha256.clone() }).await.unwrap();
    assert_eq!((receipt.project.as_str(), receipt.revision), (new_id.as_str(), 1));
    let client = store.pool().get().await.unwrap();
    let holders: Vec<String> = client.query("SELECT account_id FROM sam_project_memberships WHERE project_id = $1", &[&new_id]).await.unwrap().iter().map(|r| r.get(0)).collect();
    assert_eq!(holders, vec![ann.id.clone()], "the copier alone is granted the copy");
    let logged: i64 = client.query_one("SELECT count(*) FROM sam_project_copy_log WHERE action = 'copy' AND project_id = $1", &[&new_id]).await.unwrap().get(0);
    assert_eq!(logged, 1);
    // The ID is taken now, so a second copy of the same ID is refused with nothing stored.
    assert!(store.preview_project_copy(&ann.needing(Need::Project(crate::authz::Privilege::View)), &request).await.is_err());
}

#[tokio::test]
async fn a_stale_preview_a_viewer_and_a_stranger_cannot_copy() {
    let Some(store) = test_store() else { return };
    let pid = std::process::id();
    let (ann, viewer, stranger) = (account(&store, &format!("cann{pid}"), false).await, account(&store, &format!("cview{pid}"), false).await, account(&store, &format!("cstr{pid}"), false).await);
    let src = format!("PCD-SRC2-{pid}");
    source(&store, &src, &[(&ann, "Editor"), (&viewer, "Viewer")]).await;
    let door = |a: &Account| a.needing(Need::Project(crate::authz::Privilege::View));
    let request = copy_request(&src, &format!("PCD-CPY2-{pid}"));
    let preview = store.preview_project_copy(&door(&ann), &request).await.unwrap();
    // A viewer lacks every edit privilege, so the whole-project rule refuses it; a stranger finds no project.
    assert!(store.preview_project_copy(&door(&viewer), &request).await.is_err());
    assert!(matches!(store.preview_project_copy(&door(&stranger), &request).await, Err(Failure::NotFound)));
    let mut changed = request.clone();
    changed.options.issues = false;
    let result = store.commit_project_copy(&door(&ann), PreviewCommit { request: changed, preview_sha256: preview.preview_sha256 }).await;
    assert!(matches!(result, Err(Failure::PreviewMismatch)), "a Preview of other settings does not commit");
    assert!(!exists(&store, &request.new_id).await);
}

#[tokio::test]
async fn only_an_administrator_deletes_and_a_lock_refuses_until_released() {
    let Some(store) = test_store() else { return };
    let pid = std::process::id();
    let (ann, root) = (account(&store, &format!("dann{pid}"), false).await, account(&store, &format!("droot{pid}"), true).await);
    let src = format!("PCD-DEL-{pid}");
    source(&store, &src, &[(&ann, "Editor")]).await;
    let request = DeleteRequest { project: src.clone() };
    assert!(matches!(store.preview_project_delete(&ann, &request).await, Err(Failure::AdminRequired)));
    store.take_exclusive(&ann, &src).await.unwrap();
    let locked = store.preview_project_delete(&root, &request).await.unwrap();
    assert!(!locked.refusals.is_empty(), "a held project is refused in the Preview");
    let refused = store.commit_project_delete(&root, PreviewCommit { request: request.clone(), preview_sha256: locked.preview_sha256 }).await;
    assert!(refused.is_err());
    assert!(exists(&store, &src).await, "nothing was deleted");
    store.release_lock(&ann, &src, false).await.unwrap();
    let preview = store.preview_project_delete(&root, &request).await.unwrap();
    assert!(preview.refusals.is_empty());
    let receipt = store.commit_project_delete(&root, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await.unwrap();
    assert_eq!(receipt.revisions_removed, 1);
    assert!(!exists(&store, &src).await);
    let client = store.pool().get().await.unwrap();
    let left: i64 = client.query_one("SELECT (SELECT count(*) FROM sam_project_memberships WHERE project_id = $1) + (SELECT count(*) FROM sam_project_revisions WHERE project_id = $1)", &[&src]).await.unwrap().get(0);
    assert_eq!(left, 0, "grants and history go with the project");
    let logged: i64 = client.query_one("SELECT count(*) FROM sam_project_copy_log WHERE action = 'delete' AND project_id = $1", &[&src]).await.unwrap().get(0);
    assert_eq!(logged, 1, "the delete is recorded after the project is gone");
}
