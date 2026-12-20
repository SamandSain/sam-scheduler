//! Focused checks for project locks (ADMINISTRATION-004 / -005, part 1). They need a disposable PostgreSQL schema that
//! the tests migrate at startup: set SAM_TEST_DATABASE_URL (loopback only). Without it they pass without running.
//! The project here has a placeholder payload, so these cover exclusive access, release, break, the write gate and
//! status; check-out and check-in carry a real project state and are for the end-of-build testing (BUILT.md).
use super::{Account, Store, token_digest};
use crate::{checkout::require_unlocked, error::Failure};

async fn account(store: &Store, tag: &str, admin: bool) -> Account {
    let id = format!("lock-{tag}");
    let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(7) + 0x6b00);
    let digest = token_digest(&token).unwrap();
    store.provision_account(&id, digest).await.unwrap();
    if admin {
        store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[&id]).await.unwrap();
    }
    store.account(digest).await.unwrap().needing(crate::authz::Need::Authenticated)
}

async fn project_for(store: &Store, project: &str, accounts: &[&Account]) {
    let client = store.pool().get().await.unwrap();
    client.batch_execute(&format!(
        "INSERT INTO sam_projects (project_id, head_revision) VALUES ('{project}', 1);
         INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ('{project}', 1, '{{}}'::bytea);"
)).await.unwrap();
    for account in accounts {
        client.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&project, &account.id]).await.unwrap();
    }
}

async fn assert_restore_preview_locked(store: &Store, project: &str, account: &Account) {
    let need = crate::authz::route_need("/api/v1/projects/{id}/restore-baseline-preview").unwrap();
    let request = sam_commands::lan::BaselineRestoreRequest {
        expected_revision: 1, baseline_id: "BASE".into(), destination_id: "COPY".into(),
    };
    let result = store.prepare_baseline_restore(project, &account.needing(need), &request).await;
    assert!(matches!(result, Err(Failure::ProjectLocked(_))));
}

async fn gate(store: &Store, project: &str, who: &Account) -> Result<(), Failure> {
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    let result = require_unlocked(&tx, project, who).await;
    tx.commit().await.unwrap();
    result
}

#[tokio::test]
async fn exclusive_access_lets_only_its_holder_write_until_it_is_released_or_broken() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let (ann, bob) = (account(&store, &format!("ann{pid}"), false).await, account(&store, &format!("bob{pid}"), false).await);
    let root = account(&store, &format!("root{pid}"), true).await;
    let project = format!("PJ-lock-{pid}");
    project_for(&store, &project, &[&ann, &bob]).await;
    assert!(gate(&store, &project, &bob).await.is_ok(), "free project");
    let taken = store.take_exclusive(&ann, &project).await.unwrap();
    assert_eq!(taken["lock"]["holder"], ann.id);
    assert_restore_preview_locked(&store, &project, &bob).await;
    assert!(gate(&store, &project, &ann).await.is_ok(), "holder writes");
    assert!(matches!(gate(&store, &project, &bob).await, Err(Failure::ProjectLocked(_))), "other refused");
    assert!(matches!(store.take_exclusive(&bob, &project).await, Err(Failure::ProjectLocked(_))));
    assert!(matches!(store.release_lock(&bob, &project, false).await, Err(Failure::ProjectLocked(_))), "not the holder");
    let status = store.lock_status(&bob, &project).await.unwrap();
    assert_eq!(status["lock"]["kind"], "exclusive");
    assert_eq!(status["lock"]["yours"], false);
    assert!(matches!(store.release_lock(&bob, &project, true).await, Err(Failure::AdminRequired)), "break needs an administrator");
    store.release_lock(&root, &project, true).await.unwrap();
    assert!(gate(&store, &project, &bob).await.is_ok(), "broken");
    store.take_exclusive(&bob, &project).await.unwrap();
    store.release_lock(&bob, &project, false).await.unwrap();
    assert!(store.lock_status(&ann, &project).await.unwrap()["lock"].is_null());
}

#[tokio::test]
async fn a_viewer_cannot_take_a_lock_and_a_checked_out_project_refuses_everyone() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let (ann, viewer) = (account(&store, &format!("cann{pid}"), false).await, account(&store, &format!("view{pid}"), false).await);
    let project = format!("PJ-lock2-{pid}");
    project_for(&store, &project, &[&ann]).await;
    store.pool().get().await.unwrap().execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Viewer')", &[&project, &viewer.id]).await.unwrap();
    assert!(store.take_exclusive(&viewer, &project).await.is_err(), "viewer");
    // A real check-out reads the project; here the row is written directly to test the gate.
    store.pool().get().await.unwrap().execute(
        "INSERT INTO sam_project_locks (project_id, kind, holder_account_id, base_revision) VALUES ($1, 'checked_out', $2, 1)", &[&project, &ann.id]).await.unwrap();
    assert_restore_preview_locked(&store, &project, &ann).await;
    assert!(matches!(gate(&store, &project, &ann).await, Err(Failure::ProjectLocked(_))), "holder too");
    assert!(matches!(gate(&store, &project, &viewer).await, Err(Failure::ProjectLocked(_))));
    assert!(matches!(store.take_exclusive(&ann, &project).await, Err(Failure::ProjectLocked(_))), "check in first");
    store.release_lock(&ann, &project, false).await.unwrap();
    assert!(gate(&store, &project, &viewer).await.is_ok());
}

#[tokio::test]
async fn shared_transfers_recheck_approval_and_permissions_before_writing() {
    use crate::authz::{Need, Privilege};
    use sam_commands::{
        Session,
        checkout_transfer::{Baselines, InRequest, OutRequest},
        lan::PreviewCommit,
        new_document,
    };

    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let ann = account(&store, &format!("transfer{pid}"), false).await;
    let project = format!("PJ-transfer-{pid}");
    let session = Session::new(new_document(&project, "Transfer source", "2170-02-05 08:00").unwrap()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
    store.set_profile(&project, &ann.id, "Editor").await.unwrap();

    let request = OutRequest {
        origin: "http://localhost".into(), location: "transfer.json".into(),
        selection: Baselines::Selected(Default::default()),
    };
    let preview = store.preview_checkout(&ann, &project, request.clone()).await.unwrap();
    let generation = preview.review.digest().unwrap();
    let wrong_destination = OutRequest { location: "different.json".into(), ..request.clone() };
    assert!(matches!(store.commit_checkout(&ann, &project, PreviewCommit {
        request: wrong_destination, preview_sha256: generation.clone(),
    }).await, Err(Failure::PreviewMismatch)));
    assert!(store.lock_status(&ann, &project).await.unwrap()["lock"].is_null());

    store.set_profile(&project, &ann.id, "Viewer").await.unwrap();
    assert!(store.commit_checkout(&ann, &project, PreviewCommit {
        request: request.clone(), preview_sha256: generation.clone(),
    }).await.is_err());
    assert!(store.lock_status(&ann, &project).await.unwrap()["lock"].is_null());
    store.set_profile(&project, &ann.id, "Editor").await.unwrap();
    store.commit_checkout(&ann, &project, PreviewCommit {
        request: request.clone(), preview_sha256: generation.clone(),
    }).await.unwrap();

    let mut state = preview.state;
    state.document.name = "Returned edit".into();
    let returned = || InRequest {
        origin: request.origin.clone(), location: request.location.clone(),
        base_revision: 1, generation: Some(generation.clone()),
        selection: request.selection.clone(), state: state.clone(),
    };
    let ann_edit = ann.needing(Need::Project(Privilege::EditActivities));
    let approved = store.preview_checkin(&ann_edit, &project, returned()).await.unwrap().digest().unwrap();
    let mut stale = returned();
    stale.base_revision = 2;
    assert!(matches!(store.commit_checkin(&ann_edit, &project, PreviewCommit {
        request: stale, preview_sha256: approved.clone(),
    }).await, Err(Failure::Conflict(1))));
    let mut changed = returned();
    changed.state.document.name = "Different edit".into();
    assert!(matches!(store.commit_checkin(&ann_edit, &project, PreviewCommit {
        request: changed, preview_sha256: approved.clone(),
    }).await, Err(Failure::PreviewMismatch)));

    store.set_profile(&project, &ann.id, "Viewer").await.unwrap();
    assert!(store.commit_checkin(&ann_edit, &project, PreviewCommit {
        request: returned(), preview_sha256: approved.clone(),
    }).await.is_err());
    let status = store.lock_status(&ann, &project).await.unwrap();
    assert_eq!(status["revision"], 1);
    assert_eq!(status["lock"]["holder"], ann.id);
    store.set_profile(&project, &ann.id, "Editor").await.unwrap();
    let done = store.commit_checkin(&ann_edit, &project, PreviewCommit {
        request: returned(), preview_sha256: approved,
    }).await.unwrap();
    assert_eq!(done["revision"], 2);
    let status = store.lock_status(&ann, &project).await.unwrap();
    assert_eq!(status["revision"], 2);
    assert!(status["lock"].is_null());
    let mut connection = store.pool().get().await.unwrap();
    let tx = connection.transaction().await.unwrap();
    let actual = Store::load_in(&tx, &project, &ann, crate::store::ProjectAccess::FullRead).await.unwrap();
    assert_eq!(actual.project.state.document.name, "Returned edit");
}
