//! UI-03 part 2 on the shared store: a delete with replacement and a resource merge go through the
//! reviewed resource route's Preview and Commit. A Commit that does not match its Preview, a stale revision and a lost
//! privilege each write nothing; the matching Commit saves exactly one revision. Runs only with SAM_TEST_DATABASE_URL.
use super::*;

fn account(id: &str) -> Value {
    json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":id,"name":id,"description":"","parent_id":null},"replace":false})
}

fn replace(revision: i64, replacement: &str) -> Value {
    json!({"expected_revision": revision, "schedule": false,
        "changes": [{"command":"replace_cost_account","id":"C","replacement":replacement,"resource_ids":[]}]})
}

#[tokio::test]
async fn a_cost_account_replacement_commits_only_its_own_preview_on_the_shared_store() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let editor = lab.user(&project.id, "Editor").await;
    let revision = lab.head(&project.id).await;
    let expense = json!({"command":"save_expense","expense":{"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"Permit","vendor":"",
        "planned_units":"1","price_per_unit":{"currency":"USD","amount":"4.00"},"actual_cost":null,"remaining_cost":null,
        "cost_account":{"kind":"account","id":"C"}},"replace":false});
    lab.admitted(&editor, &project.id, "resource-network",
        json!({"expected_revision": revision, "schedule": false, "changes": [account("C"), account("X"), account("Y"), expense]})).await;
    let revision = lab.head(&project.id).await;
    let path = format!("/api/v1/projects/{}/resource-network", project.id);

    // Without the costs privilege: refused at Preview and at Commit, nothing written.
    let resources_only = lab.profile("UI-03 resources only", &["edit_resources"]).await;
    let refused = lab.user(&project.id, &resources_only).await;
    lab.refused(&refused, &editor, &project.id, "resource-network", replace(revision, "X"), COSTS).await;

    // The resource route's door needs edit_resources (authz route table); the replacement itself needs edit_costs.
    let profile = lab.profile("UI-03 costs", &["edit_resources", "edit_costs"]).await;
    let user = lab.user(&project.id, &profile).await;
    let before = lab.ledger(&project.id).await;
    let sha = lab.approve(&user, &project.id, "resource-network", &replace(revision, "X")).await;
    assert_eq!(before, lab.ledger(&project.id).await, "a Preview wrote something");
    // A Commit whose request differs from the Preview it carries.
    let (status, body) = lab.call(&user, &path, json!({"request": replace(revision, "Y"), "preview_sha256": sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::CONFLICT, Some("preview_mismatch")), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);

    // The matching Commit saves one revision: C is gone and the expense names X.
    let commit = json!({"request": replace(revision, "X"), "preview_sha256": sha});
    let (status, body) = lab.call(&user, &path, commit.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reopened = lab.reopen(&project.id).await;
    assert_eq!(reopened.revision, revision + 1);
    let doc = &reopened.state.document;
    assert!(sam_domain::cost_accounts::recognized_rows(doc).unwrap().iter().all(|a| a.id != "C"));
    assert_eq!(doc.activity_expenses[0]["cost_account"], json!({"kind":"account","id":"X"}));

    // The same Commit again is stale and writes nothing.
    let committed = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&user, &path, commit).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);

    // A privilege lost between Preview and Commit writes nothing.
    let next = json!({"expected_revision": revision + 1, "schedule": false,
        "changes": [{"command":"replace_cost_account","id":"X","replacement":"Y","resource_ids":[]}]});
    let sha = lab.approve(&user, &project.id, "resource-network", &next).await;
    lab.edit_profile(&profile, 1, &[]).await;
    let (status, body) = lab.call(&user, &path, json!({"request": next, "preview_sha256": sha})).await;
    // A profile that can change nothing answers read_only.
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("read_only")), "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);
}

#[tokio::test]
async fn a_resource_merge_needs_both_the_resources_and_the_costs_privileges() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("UI-03 merge resources only", &["edit_resources"]).await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&editor, &project.id, "resource-network", json!({"expected_revision": revision, "schedule": false, "changes": [
        {"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"},
        {"command":"add_resource","id":"K","name":"Crew","resource_type":"labor"}]})).await;
    let revision = lab.head(&project.id).await;
    let merge = json!({"expected_revision": revision, "schedule": false,
        "changes": [{"command":"merge_resource","from_resource_id":"L","to_resource_id":"K"}]});
    lab.refused(&user, &editor, &project.id, "resource-network", merge.clone(), COSTS).await;
    // A merge writes resources, so it also needs see_resources (migration 014).
    let both = lab.profile("UI-03 merge resources and costs", &["edit_resources", "edit_costs", "see_resources"]).await;
    let owner = lab.user(&project.id, &both).await;
    lab.admitted(&owner, &project.id, "resource-network", merge).await;
    let reopened = lab.reopen(&project.id).await;
    assert!(reopened.state.document.resource_directory.iter().all(|r| r.id != "L"));
}
