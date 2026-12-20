//! Focused checks for deliberate offline editing (ADMINISTRATION-019, part 1). They need a disposable PostgreSQL schema
//! that the tests migrate at startup: set SAM_TEST_DATABASE_URL (loopback only). Without it they pass without
//! running. The project here has a placeholder payload, so these cover administrator enablement, eligibility, the
//! status answer and the refusals before a copy is read; taking a real copy, reconnecting with one and the conflict
//! round trip carry a real project state and are for the end-of-build testing (BUILT.md).
use super::{Account, Store, token_digest};
use crate::{error::Failure, offline::SetOffline};
use sam_domain::workspace::ProjectState;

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
    let Some(store) = Store::connect_test_database().await else { return };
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

/// Round 3 H-D: an offline reconnect that merges onto a newer revision calculates a project set to schedule
/// automatically exactly as the online merge commit does, and leaves any other project uncalculated.
#[tokio::test]
async fn a_reconnect_merge_is_calculated_exactly_when_the_project_schedules_automatically() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let (ann, root) = (account(&store, &format!("rca{pid}"), false).await, account(&store, &format!("rcr{pid}"), true).await);
    store.admin_offline_set(&root, set("account", &ann.id, true)).await.unwrap();
    for (automatic, tag) in [(true, "auto"), (false, "manual")] {
        let project = format!("PJ-reconn-{tag}-{pid}");
        let document = sam_commands::new_document(&project, "Reconnect merge", "2116-01-06 08:00").unwrap();
        let mut session = sam_commands::Session::new(document).unwrap();
        for activity in ["A", "B"] {
            let command = serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": activity, "name": activity, "wbs": "ROOT", "duration_hours": 8});
            session.execute(serde_json::from_value(command).unwrap()).unwrap();
        }
        let mut base = session.state().clone();
        base.document.settings.automatic_scheduling = automatic;
        let rename = |activity: &str, name: &str| {
            let mut next = base.clone();
            next.document.activity_names.insert(activity.into(), name.into());
            next
        };
        let (theirs, mine) = (rename("B", "Theirs"), rename("A", "Mine"));
        let mut client = store.pool().get().await.unwrap();
        let tx = client.transaction().await.unwrap();
        tx.execute("INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 1)", &[&project]).await.unwrap();
        tx.execute("INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ($1, 1, $2)", &[&project, &serde_json::to_vec(&base).unwrap()]).await.unwrap();
        tx.commit().await.unwrap();
        client.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&project, &ann.id]).await.unwrap();
        store.admin_offline_set(&root, set("project", &project, true)).await.unwrap();
        store.offline_start(&ann, &project).await.unwrap();
        let tx = client.transaction().await.unwrap();
        tx.execute("INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ($1, 2, $2)", &[&project, &serde_json::to_vec(&theirs).unwrap()]).await.unwrap();
        tx.execute("UPDATE sam_projects SET head_revision = 2 WHERE project_id = $1", &[&project]).await.unwrap();
        tx.commit().await.unwrap();
        let request: crate::offline::Reconnect = serde_json::from_value(serde_json::json!({"base_revision": 1, "state": mine})).unwrap();
        // The route asks for Edit Activities (authz: /offline-reconnect), so the account comes as the route gives it.
        let ann_edit = ann.needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities));
        let answer = store.offline_reconnect(&ann_edit, &project, request).await.unwrap();
        assert_eq!(answer["reconciled"], true, "{tag}: {answer}");
        let saved: Vec<u8> = client.query_one("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &answer["revision"].as_i64().unwrap()]).await.unwrap().get(0);
        let saved: ProjectState = serde_json::from_slice(&saved).unwrap();
        assert_eq!(saved.calculation.is_some(), automatic, "{tag}: a reconnect merge calculates exactly when the project schedules automatically");
    }
}
