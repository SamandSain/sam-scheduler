//! Focused checks for record-level merging of concurrent shared edits. They need a disposable
//! PostgreSQL schema that the tests migrate at startup: set SAM_TEST_DATABASE_URL (loopback only). Without it
//! they pass without running. The project carries a real project state: revision 1 is the base, revision 2 another
//! user's save, and the edit made at revision 1 is merged onto revision 2.
use super::{Account, Store, token_digest};
use crate::{authz::{Need, Privilege}, error::Failure};
use sam_commands::record_merge::{Commit, Request};
use sam_domain::workspace::ProjectState;
use std::collections::BTreeMap;

async fn account(store: &Store, tag: &str) -> Account {
    let id = format!("merge-{tag}");
    let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(5) + 0x3e7e);
    let digest = token_digest(&token).unwrap();
    store.provision_account(&id, digest).await.unwrap();
    store.account(digest).await.unwrap().needing(Need::Project(Privilege::EditActivities))
}

fn project_state(id: &str) -> ProjectState {
    let document = sam_commands::new_document(id, "Record merge", "2116-01-06 08:00").unwrap();
    let mut session = sam_commands::Session::new(document).unwrap();
    for activity in ["A", "B"] {
        let command = serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": activity, "name": activity, "wbs": "ROOT", "duration_hours": 8});
        session.execute(serde_json::from_value(command).unwrap()).unwrap();
    }
    session.state().clone()
}

async fn head_of(client: &deadpool_postgres::Object, project: &str) -> i64 {
    client.query_one("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&project]).await.unwrap().get(0)
}

fn renamed(state: &ProjectState, activity: &str, name: &str) -> ProjectState {
    let mut next = state.clone();
    next.document.activity_names.insert(activity.into(), name.into());
    next
}

#[tokio::test]
async fn an_edit_to_another_record_merges_onto_the_newer_revision_and_a_stale_or_altered_commit_saves_nothing() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let ann = account(&store, &format!("ann{pid}")).await;
    let project = format!("PJ-merge-{pid}");
    let base = project_state(&project);
    let theirs = renamed(&base, "B", "Theirs");
    // The project's head is a deferred foreign key to its revision, so the rows go in one transaction.
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    tx.execute("INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 2)", &[&project]).await.unwrap();
    for (revision, state) in [(1_i64, &base), (2, &theirs)] {
        tx.execute(
            "INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ($1, $2, $3)",
            &[&project, &revision, &serde_json::to_vec(state).unwrap()],
).await.unwrap();
    }
    tx.commit().await.unwrap();
    client.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&project, &ann.id]).await.unwrap();

    let request = Request { base_revision: 1, state: renamed(&base, "A", "Mine"), resolutions: BTreeMap::new() };
    let preview = store.record_merge_preview(&ann, &project, request.clone()).await.unwrap();
    assert_eq!(preview.head_revision, 2);
    assert!(preview.unresolved.is_empty() && preview.changes_project);
    assert_eq!(head_of(&client, &project).await, 2, "a Preview writes nothing");
    let altered = Commit { request: request.clone(), head_revision: 2, preview_sha256: "0".repeat(64) };
    assert!(matches!(store.record_merge_commit(&ann, &project, altered).await, Err(Failure::PreviewMismatch)));
    assert_eq!(head_of(&client, &project).await, 2, "a digest mismatch writes nothing");
    let approved = Commit { request: request.clone(), head_revision: 2, preview_sha256: preview.preview_sha256.clone() };
    let saved = store.record_merge_commit(&ann, &project, approved.clone()).await.unwrap();
    assert_eq!(saved.revision, 3);
    assert_eq!(saved.state.document.activity_names["A"], "Mine");
    assert_eq!(saved.state.document.activity_names["B"], "Theirs");
    assert!(matches!(store.record_merge_commit(&ann, &project, approved).await, Err(Failure::Conflict(3))), "the project moved since the Preview");
    assert_eq!(head_of(&client, &project).await, 3);
}

#[tokio::test]
async fn the_same_record_changed_by_both_needs_a_choice_and_a_viewer_cannot_merge() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let (ann, val) = (account(&store, &format!("cat{pid}")).await, account(&store, &format!("val{pid}")).await);
    let project = format!("PJ-merge2-{pid}");
    let base = project_state(&project);
    // The project's head is a deferred foreign key to its revision, so the rows go in one transaction.
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    tx.execute("INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 2)", &[&project]).await.unwrap();
    for (revision, state) in [(1_i64, base.clone()), (2, renamed(&base, "A", "Theirs"))] {
        tx.execute(
            "INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ($1, $2, $3)",
            &[&project, &revision, &serde_json::to_vec(&state).unwrap()],
).await.unwrap();
    }
    tx.commit().await.unwrap();
    for (who, profile) in [(&ann, "Editor"), (&val, "Viewer")] {
        client.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, $3)", &[&project, &who.id, &profile]).await.unwrap();
    }
    let mut request = Request { base_revision: 1, state: renamed(&base, "A", "Mine"), resolutions: BTreeMap::new() };
    let preview = store.record_merge_preview(&ann, &project, request.clone()).await.unwrap();
    assert_eq!(preview.unresolved.len(), 1);
    let unresolved = Commit { request: request.clone(), head_revision: 2, preview_sha256: preview.preview_sha256.clone() };
    assert!(matches!(store.record_merge_commit(&ann, &project, unresolved).await, Err(Failure::Invalid(_))));
    request.resolutions.insert(preview.unresolved[0].clone(), "mine".into());
    let chosen = store.record_merge_preview(&ann, &project, request.clone()).await.unwrap();
    assert!(chosen.unresolved.is_empty());
    assert!(store.record_merge_preview(&val, &project, request).await.is_err(), "a viewer cannot merge");
}

/// Put `base` at revision 1 and `theirs` at revision 2 under `project`, with `account` as its Editor.
async fn seed_two_revisions(store: &Store, project: &str, account: &Account, base: &ProjectState, theirs: &ProjectState) {
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    tx.execute("INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 2)", &[&project]).await.unwrap();
    for (revision, state) in [(1_i64, base), (2, theirs)] {
        tx.execute(
            "INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ($1, $2, $3)",
            &[&project, &revision, &serde_json::to_vec(state).unwrap()],
).await.unwrap();
    }
    tx.commit().await.unwrap();
    client.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&project, &account.id]).await.unwrap();
}

#[tokio::test]
async fn a_merge_is_calculated_only_for_a_project_set_to_schedule_automatically() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let ann = account(&store, &format!("dee{pid}")).await;
    for (automatic, tag) in [(true, "auto"), (false, "manual")] {
        let project = format!("PJ-merge-{tag}-{pid}");
        let mut base = project_state(&project);
        base.document.settings.automatic_scheduling = automatic;
        let theirs = renamed(&base, "B", "Theirs");
        seed_two_revisions(&store, &project, &ann, &base, &theirs).await;
        let request = Request { base_revision: 1, state: renamed(&base, "A", "Mine"), resolutions: BTreeMap::new() };
        let preview = store.record_merge_preview(&ann, &project, request.clone()).await.unwrap();
        let commit = Commit { request, head_revision: 2, preview_sha256: preview.preview_sha256 };
        let saved = store.record_merge_commit(&ann, &project, commit).await.unwrap();
        assert_eq!(saved.revision, 3);
        assert_eq!(saved.state.document.activity_names["A"], "Mine");
        assert_eq!(saved.state.document.activity_names["B"], "Theirs");
        assert_eq!(saved.state.calculation.is_some(), automatic, "{tag}: the merge calculates exactly when the project schedules automatically");
        assert_eq!(sam_commands::record_merge::schedule_note(&saved.state).is_none(), automatic);
    }
}
