//! Access items, resource access roots and secure codes (ADMINISTRATION-002 part 2, SAM-only).
//!
//! Same lab as the command-privilege tests (set SAM_TEST_DATABASE_URL to run them; without it they pass without
//! running). Written at build time and compiled; they run at the end-of-build testing.
use super::*;
use crate::accounts::AccountRequest;

const SECURE: &str = "assign, edit or remove the values of secure code types";

impl Lab {
    /// An administrator's Preview and Commit of one account request.
    async fn account_request(&self, request: Value) {
        let request: AccountRequest = serde_json::from_value(request).unwrap();
        let preview = self.store.preview_account(&self.admin, &request).await.unwrap();
        let sha = preview["preview_sha256"].as_str().unwrap().to_string();
        self.store.commit_account(&self.admin, &PreviewCommit { request, preview_sha256: sha }).await.unwrap();
    }

    /// The ID and revision of the account behind a token.
    async fn account_of(&self, token: &str) -> (String, i64) {
        let account = self.store.account(token_digest(token).unwrap()).await.unwrap();
        let revision: i64 = self.store.pool().get().await.unwrap()
.query_one("SELECT revision FROM sam_accounts WHERE account_id = $1", &[&account.id]).await.unwrap().get(0);
        (account.id, revision)
    }

    async fn read(&self, token: &str, project: &str) -> Value {
        let request = Request::builder().method("GET").uri(format!("/api/v1/projects/{project}"))
.header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
    }
}

fn codes(revision: i64, changes: Value) -> Value {
    json!({"expected_revision": revision, "changes": changes})
}

// Secure code types: a profile with edit_codes but not edit_secure_codes cannot change one, at Preview or at Commit.
#[tokio::test]
async fn a_secure_code_type_needs_the_secure_item() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("Codes without secure", &["edit_codes"]).await;
    let revision = lab.head(&project.id).await;
    // The built-in Editor holds edit_secure_codes: it makes the type secure.
    lab.admitted(&editor, &project.id, "codes", codes(revision, json!([
        {"command": "save_code_type", "subject": "resource", "id": "SEC", "name": "Secure", "max_length": 8, "replace": false, "secure": true}]))).await;
    let revision = lab.head(&project.id).await;
    let value = json!([{"command": "save_code_value", "subject": "resource", "code_id": "SEC",
        "value": {"id": "V1", "name": "One", "description": ""}, "replace": false}]);
    lab.refused(&user, &editor, &project.id, "codes", codes(revision, value.clone()), SECURE).await;
    // An ordinary code type stays with edit_codes.
    lab.admitted(&user, &project.id, "codes", codes(revision, json!([
        {"command": "save_code_type", "subject": "resource", "id": "PLAIN", "name": "Plain", "max_length": 8, "replace": false}]))).await;
    // A profile that holds the item may change the secure type.
    let with = lab.profile("Codes with secure", &["edit_codes", "edit_secure_codes"]).await;
    let secure_user = lab.user(&project.id, &with).await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&secure_user, &project.id, "codes", codes(revision, value)).await;
}

// Secure activity code types (CODES-DICT): the same item guards the activity-codes route, at Preview and at Commit.
#[tokio::test]
async fn a_secure_activity_code_type_needs_the_secure_item() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("Activity codes without secure", &["edit_codes"]).await;
    let revision = lab.head(&project.id).await;
    // Creating a type needs only edit_codes; marking it secure needs the item, which the built-in Editor holds.
    lab.admitted(&user, &project.id, "activity-codes", codes(revision, json!([
        {"command": "save_activity_code_definition", "id": "SEC", "name": "Secure", "max_length": 8, "replace": false}]))).await;
    let revision = lab.head(&project.id).await;
    let mark = json!([{"command": "set_activity_code_secure", "id": "SEC", "secure": true}]);
    lab.refused(&user, &editor, &project.id, "activity-codes", codes(revision, mark.clone()), SECURE).await;
    lab.admitted(&editor, &project.id, "activity-codes", codes(revision, mark)).await;
    let revision = lab.head(&project.id).await;
    let value = json!([{"command": "save_activity_code_value", "code_id": "SEC",
        "value": {"id": "V1", "name": "One", "description": ""}, "replace": false}]);
    lab.refused(&user, &editor, &project.id, "activity-codes", codes(revision, value.clone()), SECURE).await;
    // A plain type stays with edit_codes.
    lab.admitted(&user, &project.id, "activity-codes", codes(revision, json!([
        {"command": "save_activity_code_definition", "id": "PLAIN", "name": "Plain", "max_length": 8, "replace": false}]))).await;
    let with = lab.profile("Activity codes with secure", &["edit_codes", "edit_secure_codes"]).await;
    let secure_user = lab.user(&project.id, &with).await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&secure_user, &project.id, "activity-codes", codes(revision, value)).await;
}

// CODES-DICT-2: a global change that assigns a value of a secure activity code type needs the item, at Preview and at
// Commit; the same rule on a plain type stays with edit_codes.
#[tokio::test]
async fn a_global_change_on_a_secure_activity_code_type_needs_the_secure_item() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("Global change without secure", &["edit_activities", "edit_codes"]).await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&editor, &project.id, "activity-codes", codes(revision, json!([
        {"command": "save_activity_code_definition", "id": "SEC", "name": "Secure", "max_length": 8, "replace": false},
        {"command": "save_activity_code_value", "code_id": "SEC", "value": {"id": "V1", "name": "One", "description": ""}, "replace": false},
        {"command": "save_activity_code_definition", "id": "PLAIN", "name": "Plain", "max_length": 8, "replace": false},
        {"command": "save_activity_code_value", "code_id": "PLAIN", "value": {"id": "P1", "name": "One", "description": ""}, "replace": false},
        {"command": "set_activity_code_secure", "id": "SEC", "secure": true}]))).await;
    let rule = |id: &str, code: &str, value: &str, revision: i64| codes(revision, json!([
        {"command": "save_rule", "rule": {"id": id, "name": id, "match_mode": "all",
            "then": [{"field": format!("activity_code:{code}"), "operator": "set", "value": value}]}, "replace": false},
        {"command": "apply_rule", "id": id}]));
    let revision = lab.head(&project.id).await;
    lab.refused(&user, &editor, &project.id, "global-change", rule("G-SEC", "SEC", "V1", revision), SECURE).await;
    lab.admitted(&user, &project.id, "global-change", rule("G-PLAIN", "PLAIN", "P1", revision)).await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&editor, &project.id, "global-change", rule("G-SEC", "SEC", "V1", revision)).await;
}

// CODES-DICT-2: the company activity code dictionaries are an administrator's reviewed Preview and Commit; a changed
// Preview, a stale type revision and a non-administrator write nothing.
#[tokio::test]
async fn the_company_activity_code_dictionary_is_reviewed_and_administrator_only() {
    use sam_commands::company_activity_codes::{Request as CompanyRequest, Scope};
    let Some(lab) = Lab::new().await else { return };
    let namespace = format!("company-{}-{}", lab.pid, NEXT.fetch_add(1, Ordering::SeqCst));
    let definition = |id: &str, name: &str| serde_json::from_value::<Value>(json!({
        "kind": "sam_project_activity_code_v1", "id": id, "name": name, "max_length": 8, "values": []})).unwrap();
    let save = |id: &str, name: &str, revision: i64| -> CompanyRequest {
        serde_json::from_value(json!({"namespace": namespace, "changes": [
            {"command": "save_type", "scope": {"kind": "global"}, "expected_revision": revision, "definition": definition(id, name)}]})).unwrap()
    };
    let request = save("TRADE", "Trade", 0);
    let preview = lab.store.preview_company_activity_codes(&lab.admin, &request).await.unwrap();
    assert_eq!(preview.after.entries.len(), 1);
    assert!(lab.store.read_company_activity_codes(&lab.admin, &namespace).await.unwrap().entries.is_empty(), "Preview writes nothing");
    let project = lab.project().await;
    let user = lab.user(&project.id, "Editor").await;
    let (account, _) = lab.account_of(&user).await;
    let actor = lab.store.account(token_digest(&user).unwrap()).await.unwrap();
    assert_eq!(actor.id, account);
    assert!(lab.store.preview_company_activity_codes(&actor, &request).await.is_err(), "a non-administrator is refused");
    let wrong = PreviewCommit { request: request.clone(), preview_sha256: "0".repeat(64) };
    assert!(lab.store.commit_company_activity_codes(&lab.admin, &wrong).await.is_err());
    let saved = lab.store.commit_company_activity_codes(&lab.admin, &PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await.unwrap();
    assert_eq!(saved.after.entries[0].scope, Scope::Global);
    let read = lab.store.read_company_activity_codes(&lab.admin, &namespace).await.unwrap();
    assert_eq!((read.entries.len(), read.entries[0].revision), (1, 1));
    // A stale revision refuses.
    assert!(lab.store.preview_company_activity_codes(&lab.admin, &save("TRADE", "Trades", 0)).await.is_err());
    let preview = lab.store.preview_company_activity_codes(&lab.admin, &save("TRADE", "Trades", 1)).await.unwrap();
    assert_eq!(preview.after.entries[0].revision, 2);
}

// refuse any other signed-in account before its body is read. A malformed body tells the two apart: refused at the
// door it is 403; admitted, the handler rejects the body itself (422).
#[tokio::test]
async fn the_company_activity_code_routes_refuse_other_accounts_at_the_door() {
    let Some(lab) = Lab::new().await else { return };
    let namespace = format!("door-{}-{}", lab.pid, NEXT.fetch_add(1, Ordering::SeqCst));
    let project = lab.project().await;
    let plain = lab.user(&project.id, "Editor").await;
    let (plain_id, _) = lab.account_of(&plain).await;
    let malformed = json!({"not": "a request"});
    for path in ["/api/v1/admin/company-activity-codes-preview", "/api/v1/admin/company-activity-codes"] {
        let (status, body) = lab.call(&plain, path, malformed.clone()).await;
        assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("eps_management_required")), "{path}: {body}");
    }
    let read = Request::builder().method("GET").uri(format!("/api/v1/admin/company-activity-codes?namespace={namespace}"))
.header("authorization", format!("Bearer {plain}")).body(Body::empty()).unwrap();
    assert_eq!(lab.app.clone().oneshot(read).await.unwrap().status(), StatusCode::FORBIDDEN, "read");
    // An EPS manager passes the door; the handler then judges the body.
    lab.store.pool().get().await.unwrap().execute("INSERT INTO sam_migration_eps_directories (source_namespace, revision) VALUES ($1, 1)",
        &[&namespace]).await.unwrap();
    lab.store.set_eps_manager(&namespace, &plain_id, true).await.unwrap();
    let (status, body) = lab.call(&plain, "/api/v1/admin/company-activity-codes-preview", malformed.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "an EPS manager is admitted: {body}");
    // A Global type stays an administrator's change even for that manager.
    let global = json!({"namespace": namespace, "changes": [{"command": "save_type", "scope": {"kind": "global"},
        "expected_revision": 0, "definition": {"kind": "sam_project_activity_code_v1", "id": "TRADE", "name": "Trade",
        "max_length": 8, "values": []}}]});
    let (status, body) = lab.call(&plain, "/api/v1/admin/company-activity-codes-preview", global.clone()).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("administrator_required")), "{body}");
    lab.store.set_eps_manager(&namespace, &plain_id, false).await.unwrap();
    assert_eq!(lab.call(&plain, "/api/v1/admin/company-activity-codes-preview", malformed.clone()).await.0, StatusCode::FORBIDDEN);
    // An administrator passes the door and may preview a Global type.
    lab.store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&plain_id]).await.unwrap();
    let (status, body) = lab.call(&plain, "/api/v1/admin/company-activity-codes-preview", global).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

// Resource access roots: a request that writes a resource outside the roots is refused with nothing written, and a read shows only the roots.
#[tokio::test]
async fn resource_roots_bound_writes_and_reads() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let owner = lab.user(&project.id, "Editor").await;
    let revision = lab.head(&project.id).await;
    let add = |revision: i64| json!({"expected_revision": revision, "changes": [
        {"command": "add_resource", "id": "R1", "name": "Ann", "resource_type": "labor"},
        {"command": "add_resource", "id": "R2", "name": "Bob", "resource_type": "labor"}]});
    lab.admitted(&owner, &project.id, "resource-network", add(revision)).await;

    let limited = lab.user(&project.id, "Editor").await;
    let (account, account_revision) = lab.account_of(&limited).await;
    lab.account_request(json!({"action": "set-resource-roots", "account_id": account, "expected_revision": account_revision,
        "project_id": project.id, "resource_roots": ["R1"]})).await;

    let revision = lab.head(&project.id).await;
    let before = lab.ledger(&project.id).await;
    let price = |id: &str| json!({"expected_revision": revision, "changes": [
        {"command": "set_resource_price", "resource_id": id, "price": {"amount": "10.00", "currency": "USD"}}]});
    let path = format!("/api/v1/projects/{}/resource-network", project.id);
    let (status, body) = lab.call(&limited, &format!("{path}-preview"), price("R2")).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("resource_access")), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);
    lab.admitted(&limited, &project.id, "resource-network", price("R1")).await;

    let seen = lab.read(&limited, &project.id).await.to_string();
    assert!(seen.contains("\"R1\"") && !seen.contains("\"R2\""), "a limited reader sees only its roots: {seen}");
}

#[tokio::test]
async fn activity_cut_requires_the_grant_and_resource_root_for_carried_assignments() {
    let Some(lab) = Lab::new().await else { return };
    let (project, owner, activity_editor) = lab.case("Activity editor", &["edit_activities"]).await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&owner, &project.id, "resource-network", json!({"expected_revision": revision, "changes": [
        {"command": "add_resource", "id": "R1", "name": "Ann", "resource_type": "labor"},
        {"command": "add_resource", "id": "R2", "name": "Bob", "resource_type": "labor"},
        {"command": "add_resource_assignment", "activity_id": "A", "resource_id": "R2", "planned_units_hours": "12", "remaining_units_hours": "12"}
    ]})).await;
    let revision = lab.head(&project.id).await;
    let request = json!({"expected_revision": revision, "changes": [
        {"command":"paste_activities","ids":["A"],"cut":true,"wbs":"ROOT","rows":[{"original":"A","proposed":"A2"}],"options":{}}
    ]});
    let path = format!("/api/v1/projects/{}/activity-network", project.id);
    let sha = lab.approve(&owner, &project.id, "activity-network", &request).await;
    let before = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&activity_editor, &format!("{path}-preview"), request.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = lab.call(&owner, &path, json!({"request":request,"preview_sha256":"00".repeat(32)})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::CONFLICT, Some("preview_mismatch")));
    let limited = lab.user(&project.id, "Editor").await;
    let allowed_sha = lab.approve(&limited, &project.id, "activity-network", &request).await;
    let (account, account_revision) = lab.account_of(&limited).await;
    lab.account_request(json!({"action":"set-resource-roots","account_id":account,"expected_revision":account_revision,
        "project_id":project.id,"resource_roots":["R1"]})).await;
    let (status, body) = lab.call(&limited, &path, json!({"request":request,"preview_sha256":allowed_sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("resource_access")));
    assert_eq!(before, lab.ledger(&project.id).await);
    let (status, body) = lab.call(&owner, &path, json!({"request":request,"preview_sha256":sha})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let saved = lab.read(&owner, &project.id).await;
    assert!(saved.to_string().contains("\"A2\"") && saved.to_string().contains("\"R2\""));
    let after = lab.ledger(&project.id).await;
    let (status, _) = lab.call(&owner, &path, json!({"request":request,"preview_sha256":sha})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(after, lab.ledger(&project.id).await);
}

// Without see_costs a read, and a Preview, carry no price or cost; with it they do.
#[tokio::test]
async fn without_see_costs_a_read_and_a_preview_hold_no_price() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let owner = lab.user(&project.id, "Editor").await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&owner, &project.id, "resource-network", json!({"expected_revision": revision, "changes": [
        {"command": "add_resource", "id": "R1", "name": "Ann", "resource_type": "labor"},
        {"command": "set_resource_price", "resource_id": "R1", "price": {"amount": "10.00", "currency": "USD"}}]})).await;
    assert!(lab.read(&owner, &project.id).await.to_string().contains("flat_price_per_hour"));

    let blind = lab.profile("No costs", &["edit_resources", "see_resources"]).await;
    let reader = lab.user(&project.id, &blind).await;
    let text = lab.read(&reader, &project.id).await.to_string();
    assert!(text.contains("\"R1\"") && !text.contains("flat_price_per_hour") && !text.contains("10.00"), "{text}");
    let revision = lab.head(&project.id).await;
    let (status, body) = lab.call(&reader, &format!("/api/v1/projects/{}/resource-network-preview", project.id),
        json!({"expected_revision": revision, "changes": [{"command": "edit_resource", "id": "R1", "name": "Ann B", "resource_type": "labor"}]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.to_string().contains("flat_price_per_hour"), "a Preview is redacted like a read: {body}");
}

#[tokio::test]
async fn dd03_budget_and_period_posting_require_current_review_and_cost_access() {
    use sam_commands::baseline_fields::{Cell, Subject, field_by_id};
    use sam_domain::baselines::BaselineSlot;

    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let profile = lab.profile("DD-03 finance", &["edit_costs", "see_costs"]).await;
    let editor = lab.user(&project.id, &profile).await;
    let reader = lab.user(&project.id, &lab.profile("DD-03 no costs", &[]).await).await;
    let revision = lab.head(&project.id).await;
    let path = format!("/api/v1/projects/{}/finance-network", project.id);
    let request = |original| json!({
        "expected_revision": revision,
        "changes": [
            {"command":"edit_finance","edit":{"operation":"save","replace":false,"record":{
                "kind":"sam_budget_v1","scope":{"kind":"project"},
                "original":{"currency":"USD","amount":original},"current":null
            }}},
            {"command":"edit_finance","edit":{"operation":"save","replace":false,"record":{
                "kind":"sam_financial_calendar_v1","id":"FY","name":"Finance"
            }}},
            {"command":"edit_finance","edit":{"operation":"save","replace":false,"record":{
                "kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY",
                "name":"First","start":"2027-01-01","end":"2027-01-03"
            }}},
            {"command":"edit_finance","edit":{"operation":"store_period","period_id":"P1","replace":false}}
        ],
    });
    let before = lab.ledger(&project.id).await;
    let sha = lab.approve(&editor, &project.id, "finance-network", &request("123")).await;
    assert_eq!(before, lab.ledger(&project.id).await);
    let (status, body) = lab.call(&editor, &path, json!({"request":request("124"),"preview_sha256":sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::CONFLICT, Some("preview_mismatch")), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);
    let commit = json!({"request":request("123"),"preview_sha256":sha});
    let (status, body) = lab.call(&editor, &path, commit.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let reopened = lab.reopen(&project.id).await;
    assert_eq!(reopened.revision, revision + 1);
    let session = Session::from_persisted_state(reopened.state, reopened.revision).unwrap();
    let field = field_by_id("dd03.proposed_budget").unwrap();
    let report = session.baseline_fields(BaselineSlot::Project, None).unwrap();
    let row = report.rows.iter().find(|row| row.subject == Subject::Project).unwrap();
    assert!(matches!(row.cell(field), Some(Cell::Money(money)) if money.currency == "USD" && money.amount == "123"));
    let held = sam_commands::finance_network::finance_report(&session).unwrap();
    assert_eq!(held.stored_periods.len(), 1);
    assert!(lab.read(&editor, &project.id).await.to_string().contains("sam_period_performance_v1"));
    let restricted = lab.read(&reader, &project.id).await.to_string();
    assert!(!restricted.contains("sam_budget_v1") && !restricted.contains("sam_period_performance_v1"));

    let committed = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&editor, &path, commit).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);
    let remove = json!({"expected_revision":revision+1,"changes":[{"command":"edit_finance",
        "edit":{"operation":"remove","key":"performance:P1"}}]});
    let sha = lab.approve(&editor, &project.id, "finance-network", &remove).await;
    lab.edit_profile(&profile, 1, &[]).await;
    let (status, body) = lab.call(&editor, &path, json!({"request":remove,"preview_sha256":sha})).await;
    // A profile that can change nothing answers read_only.
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("read_only")), "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);
}


#[tokio::test]
async fn dd04_project_dates_follow_the_reviewed_record_route() {
    use sam_commands::{
        baseline_fields::{Cell, Subject, field_by_id},
        project_record::Details,
    };
    use sam_domain::baselines::BaselineSlot;

    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let profile = lab.profile("DD-04 project dates", &["edit_activities"]).await;
    let editor = lab.user(&project.id, &profile).await;
    let current = lab.reopen(&project.id).await;
    let revision = current.revision;
    let details = Details::of(&current.state.document);
    let request = |revision, start: &str, forecast: &str| {
        let mut details = details.clone();
        details.planned_start = start.into();
        details.record.forecast_start = Some(forecast.into());
        json!({"expected_revision":revision,"changes":[{"command":"edit_project_record","details":details}]})
    };
    let path = format!("/api/v1/projects/{}/project-record", project.id);
    let start = "2027-02-01 08:00";
    let forecast = "2027-03-01 08:00";
    let prepared = request(revision, start, forecast);
    let before = lab.ledger(&project.id).await;
    let sha = lab.approve(&editor, &project.id, "project-record", &prepared).await;
    assert_eq!(before, lab.ledger(&project.id).await);

    let changed = request(revision, start, "2027-04-01 08:00");
    let (status, body) = lab.call(&editor, &path, json!({"request":changed,"preview_sha256":sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::CONFLICT, Some("preview_mismatch")), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);

    let approved = json!({"request":prepared,"preview_sha256":sha});
    let (status, body) = lab.call(&editor, &path, approved.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reopened = lab.reopen(&project.id).await;
    assert_eq!(reopened.revision, revision + 1);
    let session = Session::from_persisted_state(reopened.state, reopened.revision).unwrap();
    let report = session.baseline_fields(BaselineSlot::Project, None).unwrap();
    let row = report.rows.iter().find(|row| row.subject == Subject::Project).unwrap();
    for (id, expected) in [("dd04.project_planned_start", start), ("dd04.project_forecast_start", forecast)] {
        assert!(matches!(row.cell(field_by_id(id).unwrap()), Some(Cell::DateTime(value)) if value == expected));
    }

    let committed = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&editor, &path, approved).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);

    let pending = request(reopened.revision, start, "2027-05-03 08:00");
    let sha = lab.approve(&editor, &project.id, "project-record", &pending).await;
    lab.edit_profile(&profile, 1, &[]).await;
    let (status, body) = lab.call(&editor, &path, json!({"request":pending,"preview_sha256":sha})).await;
    // A profile that can change nothing answers read_only.
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("read_only")), "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);
}

impl Lab {
    async fn read_json(&self, token: &str, path: &str) -> (StatusCode, Value) {
        let request = Request::builder().uri(path).header("authorization", format!("Bearer {token}"))
.body(Body::empty()).unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn grant_token(&self, token: &str, project: &str, profile: &str) {
        let account = self.store.account(token_digest(token).unwrap()).await.unwrap();
        self.store.set_profile(project, &account.id, profile).await.unwrap();
    }
}

#[tokio::test]
async fn selected_global_change_refuses_a_changed_selection_stale_revision_and_lost_grant() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await.id;
    let editor = lab.user(&project, "Editor").await;
    let revision = lab.head(&project).await;
    let mut save = global_change_name_only(revision);
    save["changes"].as_array_mut().unwrap().pop();
    lab.admitted(&editor, &project, "global-change", save).await;

    let before = lab.ledger(&project).await;
    let path = format!("/api/v1/projects/{project}/global-change");
    let subset = |activity: &str| json!({"expected_revision":revision+1,"changes":[
        {"command":"apply_rule","id":"RULE-N1","included_rows":[{"project_id":project,"activity_id":activity}]}
    ]});
    let request = subset("A");
    let (status, preview) = lab.call(&editor, &format!("{path}-preview"), request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let sha = &preview["preview_sha256"];
    let submit = |request: &Value| json!({"request":request,"preview_sha256":sha});
    let (status, _) = lab.call(&editor, &path, submit(&subset("B"))).await;
    assert!(status.is_client_error());
    assert_eq!(lab.ledger(&project).await, before);

    lab.grant_token(&editor, &project, "Viewer").await;
    let (status, _) = lab.call(&editor, &path, submit(&request)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(lab.ledger(&project).await, before);

    lab.grant_token(&editor, &project, "Editor").await;
    let (status, committed) = lab.call(&editor, &path, submit(&request)).await;
    assert_eq!(status, StatusCode::OK, "{committed}");
    assert_eq!(committed["state"], preview["project"]["state"]);
    let (status, reopened) = lab.read_json(&editor, &format!("/api/v1/projects/{project}")).await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    // The open-project read answers the revision and state at its top level.
    assert_eq!(reopened["state"], committed["state"]);
    let after = lab.ledger(&project).await;
    let (status, _) = lab.call(&editor, &path, submit(&request)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(lab.ledger(&project).await, after);
}

#[tokio::test]
async fn selected_saved_specification_pins_scope_rule_and_revision() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await.id;
    let editor = lab.user(&project, "Editor").await;
    let revision = lab.head(&project).await;
    let mut rule = global_change_name_only(revision)["changes"][0]["rule"].clone();
    let catalog_path = "/api/v1/planner-profiles";
    let save_rule = |rule: &Value, expected_revision: i64| json!({
        "scope":"current_user", "expected_revision":expected_revision,
        "change":{"command":"save_rules","rules":[rule],"replace":expected_revision != 0},
    });
    let save = save_rule(&rule, 0);
    let (status, preview) = lab.call(&editor, "/api/v1/planner-profiles-preview", save.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let (status, saved) = lab.call(&editor, catalog_path, json!({
        "request":save,"preview_sha256":preview["preview_sha256"],
    })).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let catalog_revision = saved["after"]["revision"].as_i64().unwrap();

    let path = format!("/api/v1/projects/{project}/global-change");
    let preview_path = format!("{path}-preview");
    let apply = |rule: &Value, expected_revision: i64| json!({
        "expected_revision":revision,"changes":[{"command":"apply_specification","rule":rule,
            "specification":{"selection":{"scope":"current_user","name":rule["id"]},"expected_revision":expected_revision},
            "included_rows":[{"project_id":project,"activity_id":"A"}]}],
    });
    let request = apply(&rule, catalog_revision);
    let (status, preview) = lab.call(&editor, &preview_path, request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let operation = &preview["global_change_report"]["operations"][0];
    assert_eq!(operation["specification"], request["changes"][0]["specification"]);
    assert_eq!(operation["rows"][0]["project_id"], project);
    assert_eq!(operation["rows"][0]["wbs_code"], "ROOT");
    assert_eq!(operation["rows"].as_array().unwrap().len(), 1);
    assert_eq!(operation["excluded_rows"], 3);

    let before = lab.ledger(&project).await;
    let mut wrong_scope = request.clone();
    wrong_scope["changes"][0]["specification"]["selection"]["scope"] = json!("everyone");
    assert_eq!(lab.call(&editor, &preview_path, wrong_scope).await.0, StatusCode::CONFLICT);
    rule["then"][0]["value"] = json!(" (updated specification)");
    assert_eq!(lab.call(&editor, &preview_path, apply(&rule, catalog_revision)).await.0, StatusCode::CONFLICT);
    let save = save_rule(&rule, catalog_revision);
    let (status, catalog_preview) = lab.call(&editor, "/api/v1/planner-profiles-preview", save.clone()).await;
    assert_eq!(status, StatusCode::OK, "{catalog_preview}");
    let (status, saved) = lab.call(&editor, catalog_path, json!({
        "request":save,"preview_sha256":catalog_preview["preview_sha256"],
    })).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, body) = lab.call(&editor, &path, json!({
        "request":request,"preview_sha256":preview["preview_sha256"],
    })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(lab.ledger(&project).await, before);

    let current = apply(&rule, saved["after"]["revision"].as_i64().unwrap());
    let (status, preview) = lab.call(&editor, &preview_path, current.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let (status, committed) = lab.call(&editor, &path, json!({
        "request":current,"preview_sha256":preview["preview_sha256"],
    })).await;
    assert_eq!(status, StatusCode::OK, "{committed}");
    assert_eq!(committed["state"], preview["project"]["state"]);
}

#[tokio::test]
async fn reviewed_calendar_copy_rechecks_destination_authority_and_source_grant() {
    let Some(lab) = Lab::new().await else { return };
    let source = lab.project().await.id;
    let target = lab.project().await.id;
    let editor = lab.user(&target, "Editor").await;
    lab.grant_token(&editor, &source, "Viewer").await;

    let source_revision = lab.head(&source).await;
    let target_revision = lab.head(&target).await;
    let path = format!("/api/v1/projects/{target}/calendars");
    let request = json!({"expected_revision":target_revision,"changes":[{
        "command":"copy_project_calendar","source":{"project_id":source,"expected_revision":source_revision,"calendar_id":"STANDARD-5D"},
        "new_id":"COPIED","destination_type":"project"
    }]});
    let (status, preview) = lab.call(&editor, &format!("{path}-preview"), request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let approved = json!({"request":request,"preview_sha256":preview["preview_sha256"]});
    let before = lab.ledger(&target).await;
    let original = lab.ledger(&source).await;
    let (status, _) = lab.call(&editor, &path, json!({"request":request,"preview_sha256":"0".repeat(64)})).await;
    assert!(status.is_client_error());
    assert_eq!(lab.ledger(&target).await, before);

    let account = lab.store.account(token_digest(&editor).unwrap()).await.unwrap();
    lab.store.pool().get().await.unwrap().execute(
        "DELETE FROM sam_project_memberships WHERE project_id = $1 AND account_id = $2", &[&source, &account.id],
).await.unwrap();
    let (status, _) = lab.call(&editor, &path, approved.clone()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(lab.ledger(&target).await, before);
    assert_eq!(lab.ledger(&source).await, original);

    lab.grant_token(&editor, &source, "Viewer").await;
    lab.grant_token(&editor, &target, "Viewer").await;
    let (status, _) = lab.call(&editor, &path, approved.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(lab.ledger(&target).await, before);

    lab.grant_token(&editor, &target, "Editor").await;
    let (status, saved) = lab.call(&editor, &path, approved.clone()).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["state"], preview["project"]["state"]);
    assert_eq!(lab.ledger(&source).await, original);
    let (status, reopened) = lab.read_json(&editor, &format!("/api/v1/projects/{target}")).await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    // The open-project read answers the revision and state at its top level.
    assert_eq!(reopened["state"], saved["state"]);
    let after = lab.ledger(&target).await;
    let (status, _) = lab.call(&editor, &path, approved).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(lab.ledger(&target).await, after);
}

#[tokio::test]
async fn company_calendar_copy_checks_approval_and_admin_grant_and_reopens_both_types() {
    let Some(lab) = Lab::new().await else { return };
    let source = lab.project().await.id;
    let admin = lab.user(&source, "Viewer").await;
    let account = lab.store.account(token_digest(&admin).unwrap()).await.unwrap();
    let client = lab.store.pool().get().await.unwrap();
    client.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&account.id]).await.unwrap();
    let original = lab.ledger(&source).await;
    let namespace = source.clone();
    let revision = lab.head(&source).await;
    let path = "/api/v1/admin/company-calendars";
    for kind in ["global", "resource"] {
        let request = json!({"source_namespace":namespace,"batch_id":kind,"expected_revision":0,"projects":[],
            "copy":{"calendar_id":kind,"destination_type":kind,
                "source":{"project_id":source,"calendar_id":"STANDARD-5D","expected_revision":revision}}});
        let (status, preview) = lab.call(&admin, &format!("{path}-preview"), request.clone()).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let sha = &preview["preview_sha256"];
        let projected = &preview["result"]["receipt"]["copied_calendar"];

        let (status, _) = lab.call(&admin, path, json!({"request":request,"approval":"0".repeat(64)})).await;
        assert!(status.is_client_error());
        let approved = json!({"request":request,"approval":sha});
        client.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&account.id]).await.unwrap();
        let (status, _) = lab.call(&admin, path, approved.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let count: i64 = client.query_one(
            "SELECT count(*) FROM sam_company_objects WHERE source_namespace = $1 AND source_id = $2",
            &[&namespace, &kind],
).await.unwrap().get(0);
        assert_eq!(count, 0);

        client.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&account.id]).await.unwrap();
        let (status, saved) = lab.call(&admin, path, approved).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["result"]["receipt"]["copied_calendar"], *projected);
        assert_eq!(projected["calendar_type"], kind);
        let (status, list) = lab.read_json(&admin, &format!("{path}?namespace={namespace}")).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert!(list.as_array().unwrap().iter().any(|row| row["calendar"] == *projected));
        assert_eq!(lab.ledger(&source).await, original);
    }
}

#[tokio::test]
async fn used_by_reads_default_only_and_explicit_usage_without_revealing_another_project() {
    use sam_domain::{calendars::CalendarType, project_record::ProjectRecord};
    let Some(lab) = Lab::new().await else { return };
    let namespace = format!("CAL{}x{}", lab.pid, NEXT.fetch_add(1, Ordering::SeqCst));
    let client = lab.store.pool().get().await.unwrap();
    let mut ids = Vec::new();
    let mut calendar = new_document("CAL", "Calendar", "2027-01-04 08:00").unwrap().input.calendar;
    calendar.id = "SHARED-CALENDAR".into();
    calendar.calendar_type = Some(CalendarType::Global);
    for (suffix, activity) in [("D", false), ("B", true), ("H", true)] {
        let id = format!("{namespace}{suffix}");
        let mut doc = new_document(&id, &id, "2027-01-04 08:00").unwrap();
        doc.input.additional_calendars.push(calendar.clone());
        let mut record = ProjectRecord::default();
        record.defaults.calendar_id = Some(calendar.id.clone());
        doc.project_record = Some(record);
        let mut session = Session::new(doc).unwrap();
        if activity {
            run(&mut session, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
            run(&mut session, json!({"command":"assign_activity_calendar","activity_id":"A","calendar_id":calendar.id}));
        }
        lab.store.seed(session.state().clone()).await.unwrap();
        client.execute(
            "INSERT INTO sam_migration_projects (source_namespace, source_id, project_id) VALUES ($1, $2, $2)",
            &[&namespace, &id],
).await.unwrap();
        ids.push(id);
    }
    let projects = ids.iter().map(|id| json!({"project_id":id,"local_id":calendar.id,"expected_revision":1})).collect::<Vec<_>>();
    let request = json!({"source_namespace":namespace,"batch_id":"bind","expected_revision":0,"projects":projects,
        "object":{"kind":"calendar","definition":calendar}});
    let bytes = serde_json::to_vec(&request).unwrap();
    lab.store.apply_company_object(&bytes).await.unwrap();

    let reader = lab.user(&ids[0], "Viewer").await;
    lab.grant_token(&reader, &ids[1], "Viewer").await;
    let mut ledgers = Vec::new();
    for id in &ids { ledgers.push(lab.ledger(id).await); }
    let (status, rows) = lab.read_json(&reader, &format!(
        "/api/v1/company-calendar-used-by?namespace={namespace}&calendar_id={}", calendar.id,
)).await;
    assert_eq!(status, StatusCode::OK, "{rows}");
    let mut rows = rows.as_array().unwrap().clone();
    rows.sort_by_key(|v| (v["project_id"].as_str().unwrap().to_owned(), v["kind"].as_str().unwrap().to_owned()));
    assert_eq!(rows, [
        json!({"project_id":ids[1],"kind":"activity","id":"A"}),
        json!({"project_id":ids[1],"kind":"project_default","id":ids[1]}),
        json!({"project_id":ids[0],"kind":"project_default","id":ids[0]}),
    ]);
    let (status, project) = lab.read_json(&reader, &format!(
        "/api/v1/projects/{}/calendar-used-by?calendar_id={}", ids[0], calendar.id,
)).await;
    assert_eq!(status, StatusCode::OK, "{project}");
    assert_eq!(project[0]["kind"], "project_default");
    let (status, primary) = lab.read_json(&reader, &format!(
        "/api/v1/projects/{}/calendar-used-by?calendar_id=STANDARD-5D", ids[0],
)).await;
    assert_eq!(status, StatusCode::OK, "{primary}");
    assert_eq!(primary, json!([]));
    for (id, previous) in ids.iter().zip(ledgers) { assert_eq!(lab.ledger(id).await, previous); }
}

#[tokio::test]
async fn dd05_to_dd07_fields_follow_reviewed_resource_summary_risk_and_threshold_writes() {
    use sam_commands::baseline_fields::{Cell, IssueOrigin, Subject, field_by_id};
    use sam_domain::baselines::BaselineSlot;

    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let id = &project.id;
    let routes = [
        ("summary", "edit_activities"),
        ("risks", "edit_activities"),
        ("thresholds", "edit_activities"),
        ("resource-network", "edit_resources"),
    ];
    for (route, privilege) in routes {
        let revision = lab.head(id).await;
        // A resource write also needs see_resources (migration 014 gave it to every earlier profile).
        let held: Vec<&str> = if route == "resource-network" { vec![privilege, "see_resources"] } else { vec![privilege] };
        let profile = lab.profile(route, &held).await;
        let editor = lab.user(id, &profile).await;
        let request = |alternative| {
            let changes = match route {
                "resource-network" => json!([{"command":"add_resource","id":"R5",
                    "name":if alternative { "Other" } else { "Crew" },"resource_type":"labor"}]),
                "summary" => {
                    json!([{"command":"summarize","period":if alternative { "week" } else { "totals" }}])
                }
                "risks" => json!([{"command":"save_risk","replace":false,"risk":{"id":"R7",
                    "name":"Permit","description":"","status":"open","probability":if alternative { "Low" } else { "High" },
                    "schedule_impact":"Very High","activity_ids":["A"]}}]),
                "thresholds" => {
                    json!([{"command":"save_threshold","replace":false,"threshold":{"id":"T7",
                    "parameter":"total_float_hours","lower":if alternative { "2" } else { "1" },
                    "detail":"wbs","wbs_id":"ROOT","status":"enabled"}},{"command":"check_thresholds"}])
                }
                _ => unreachable!(),
            };
            json!({"expected_revision":revision,"changes":changes})
        };
        let path = format!("/api/v1/projects/{id}/{route}");
        let before = lab.ledger(id).await;
        let prepared = request(false);
        let sha = lab.approve(&editor, id, route, &prepared).await;
        assert_eq!(before, lab.ledger(id).await);
        let (status, body) = lab
.call(
                &editor,
                &path,
                json!({"request":request(true),"preview_sha256":sha}),
)
.await;
        assert_eq!(
            (status, body["error"].as_str()),
            (StatusCode::CONFLICT, Some("preview_mismatch")),
            "{route}: {body}"
);
        assert_eq!(before, lab.ledger(id).await);

        lab.edit_profile(&profile, 1, &[]).await;
        let approved = json!({"request":prepared,"preview_sha256":sha});
        let (status, body) = lab.call(&editor, &path, approved.clone()).await;
        // A profile that can change nothing answers read_only.
        assert_eq!(
            (status, body["error"].as_str()),
            (StatusCode::FORBIDDEN, Some("read_only")),
            "{route}: {body}"
);
        assert_eq!(before, lab.ledger(id).await);

        let authorized_profile = lab.profile(route, &held).await;
        let authorized = lab.user(id, &authorized_profile).await;
        let (status, body) = lab.call(&authorized, &path, approved.clone()).await;
        assert_eq!(status, StatusCode::OK, "{route}: {body}");
        let committed = lab.ledger(id).await;
        assert_eq!(lab.head(id).await, revision + 1);
        let (status, body) = lab.call(&authorized, &path, approved).await;
        assert_eq!(status, StatusCode::CONFLICT, "{route}: {body}");
        assert_eq!(committed, lab.ledger(id).await);
    }

    let stored = lab.reopen(id).await;
    let session = Session::from_persisted_state(stored.state, stored.revision).unwrap();
    let report = session
.baseline_fields(BaselineSlot::Project, None)
.unwrap();
    let find = |subject| report.rows.iter().find(|r| r.subject == subject).unwrap();
    let field = |id| field_by_id(id).unwrap();
    assert!(
        matches!(find(Subject::Resource).cell(field("dd05.resource_id_name")),
        Some(Cell::Text(value)) if value == "R5 - Crew")
);
    assert!(
        matches!(find(Subject::Risk).cell(field("dd07.pre_response_score_text")),
        Some(Cell::Text(value)) if value == "High")
);
    let issue = find(Subject::Issue);
    assert!(matches!(issue.cell(field("dd07.issue_applies_to")),
        Some(Cell::TextList(values)) if values == &["WBS ROOT"]));
    assert!(matches!(&issue.issue_origin,
        Some(IssueOrigin::Threshold { threshold_id, check: 1 }) if threshold_id == "T7"));
    assert_eq!(
        sam_commands::summaries::report(&session).unwrap()["stored"]["values"]["project"]["activities"]
            ["total"],
        4
);
    let project = find(Subject::Project);
    let total = field("dd06.total_activities");
    assert!(matches!(project.cell(total), Some(Cell::Integer(4))));
    assert_eq!(project.count_members(total).unwrap().count(), 4);
}

#[tokio::test]
async fn dd09_dd12_review_and_reopen_activity_details_with_zero_writes_on_refusal() {
    let Some(lab) = Lab::new().await else { return };
    let (project, _, editor) = lab.case("DD-09 and DD-12", &["edit_activities"]).await;
    let revision = lab.head(&project.id).await;
    let route = "activity-network";
    let path = format!("/api/v1/projects/{}/{route}", project.id);
    let request = |percent: &str| json!({"expected_revision":revision,"changes":[
        {"command":"upsert_activity_precise","previous_id":null,"id":"DETAIL-A","name":"Detail","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"},
        {"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{
            "kind":"sam_weighted_step_v1","activity_id":"DETAIL-A","id":"CHECK","name":"Check","weight":3,"completed":false,"percent_complete":percent}}},
        {"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{
            "kind":"sam_work_product_v1","id":"DD-DOC","name":"Plan","description":"","location":"","media_type":"application/pdf",
            "author":"Design team","reference_number":"R-1"}}}
    ]});
    let sha = lab.approve(&editor, &project.id, route, &request("25")).await;
    let before = lab.ledger(&project.id).await;
    let (status, _) = lab.call(&editor, &path, json!({"request":request("50"),"preview_sha256":sha})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(lab.ledger(&project.id).await, before);

    let (account, _) = lab.account_of(&editor).await;
    lab.store.set_profile(&project.id, &account, "Viewer").await.unwrap();
    let (status, _) = lab.call(&editor, &path, json!({"request":request("25"),"preview_sha256":sha})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(lab.ledger(&project.id).await, before);
    lab.store.set_profile(&project.id, &account, "Editor").await.unwrap();
    let (status, body) = lab.call(&editor, &path, json!({"request":request("25"),"preview_sha256":sha})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reopened = lab.read(&editor, &project.id).await;
    let details = reopened["state"]["document"]["activity_details"].as_array().unwrap();
    assert!(details.iter().any(|row| row["id"] == "CHECK" && row["percent_complete"] == "25"));
    assert!(details.iter().any(|row| row["id"] == "DD-DOC" && row["reference_number"] == "R-1"));
    let saved = lab.ledger(&project.id).await;
    let (status, _) = lab.call(&editor, &path, json!({"request":request("25"),"preview_sha256":sha})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(lab.ledger(&project.id).await, saved);
}

#[tokio::test]
async fn dd11_admin_metadata_uses_the_alias_without_changing_audit_identity() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let editor = lab.user(&project.id, "Editor").await;
    let actor = lab.store.account(token_digest(&editor).unwrap()).await.unwrap();
    assert!(matches!(lab.store.list_accounts(&actor).await, Err(crate::error::Failure::AdminRequired)));
    let client = lab.store.pool().get().await.unwrap();
    client.execute("INSERT INTO sam_account_info (account_id, display_name) VALUES ($1, 'Friendly name')", &[&actor.id]).await.unwrap();
    let (_, revision) = lab.account_of(&editor).await;
    lab.account_request(json!({"action":"disable","account_id":actor.id,"expected_revision":revision})).await;
    let views = lab.store.list_accounts(&lab.admin).await.unwrap();
    let view = views.as_array().unwrap().iter().find(|row| row["account_id"] == actor.id).unwrap();
    let fields = view["detail_fields"].as_array().unwrap();
    assert_eq!(fields[0]["fields"]["dd11.personal_name"]["value"], "Friendly name");
    assert_eq!(fields[1]["fields"]["dd11.project_security_profile"]["value"], "Editor");
    assert!(view.get("token_digest_prefix").is_none());
    assert!(view.get("password_hash").is_none());
    assert!(view.get("salt").is_none());
    assert!(view.get("session_token").is_none());
    let audit = lab.store.account_audit(&lab.admin, Some(&actor.id), None).await.unwrap();
    assert!(audit.to_string().contains(&actor.id));
    assert!(!audit.to_string().contains("Friendly name"));
}
