//! Focused checks for deliberate offline editing (ADMINISTRATION-019, part 1). They need a disposable PostgreSQL schema
//! that `sam-server migrate` already prepared: set SAM_TEST_DATABASE_URL (loopback only). Without it they pass without
//! running. The project here has a placeholder payload, so these cover administrator enablement, eligibility, the
//! status answer and the refusals before a copy is read; taking a real copy, reconnecting with one and the conflict
//! round trip carry a real project state and are for the end-of-build testing (BUILT.md).
use super::{Account, Store, token_digest};
use crate::{error::Failure, offline::SetOffline};

fn test_store() -> Option<Store> {
    std::env::var("SAM_TEST_DATABASE_URL").ok().map(|url| Store::connect(&url).unwrap())
}

async fn account(store: &Store, tag: &str, admin: bool) -> Account {
    let id = format!("off-{tag}");
    let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(9) + 0x0ff1);
    let digest = token_digest(&token).unwrap();
    store.provision_account(&id, digest).await.unwrap();
    if admin {
        store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[&id]).await.unwrap();
    }
    store.account(digest).await.unwrap().needing(crate::authz::Need::Authenticated)
}

fn set(kind: &str, id: &str, enabled: bool) -> SetOffline {
    serde_json::from_value(serde_json::json!({"kind": kind, "id": id, "enabled": enabled})).unwrap()
}

#[tokio::test]
async fn only_an_enabled_account_on_an_enabled_project_may_take_a_copy() {
    let Some(store) = test_store() else { return };
    let pid = std::process::id();
    let (ann, root) = (account(&store, &format!("ann{pid}"), false).await, account(&store, &format!("root{pid}"), true).await);
    let project = format!("PJ-off-{pid}");
    let client = store.pool().get().await.unwrap();
    client.batch_execute(&format!(
        "INSERT INTO sam_projects (project_id, head_revision) VALUES ('{project}', 1);
         INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ('{project}', 1, '{{}}'::bytea);"
)).await.unwrap();
    client.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&project, &ann.id]).await.unwrap();

    let status = store.offline_status(&ann, &project).await.unwrap();
    assert_eq!(status["can_work_offline"], false);
    assert!(matches!(store.offline_start(&ann, &project).await, Err(Failure::Invalid(_))), "project not enabled");
    assert!(matches!(store.admin_offline_set(&ann, set("project", &project, true)).await, Err(Failure::AdminRequired)));
    store.admin_offline_set(&root, set("project", &project, true)).await.unwrap();
    assert!(matches!(store.offline_start(&ann, &project).await, Err(Failure::Invalid(_))), "account not enabled");
    let listing = store.admin_offline_set(&root, set("account", &ann.id, true)).await.unwrap();
    assert!(listing["accounts"].as_array().unwrap().iter().any(|id| *id == ann.id));
    let status = store.offline_status(&ann, &project).await.unwrap();
    assert_eq!(status["can_work_offline"], true);
    assert!(status["operations"].as_array().unwrap().iter().any(|op| op["id"] == "project-lock" && op["available_offline"] == false));
    assert!(matches!(store.admin_offline_set(&root, set("sandwich", &project, true)).await, Err(Failure::Invalid(_))));
    store.admin_offline_set(&root, set("account", &ann.id, false)).await.unwrap();
    assert_eq!(store.offline_status(&ann, &project).await.unwrap()["can_work_offline"], false, "disabling takes effect at once");
    assert!(store.admin_offline_list(&ann).await.is_err(), "the listing is for administrators");
}
