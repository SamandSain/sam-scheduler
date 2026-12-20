//! A privilege bounds what a request writes, not only which route it enters (A5 fix round, impl-39b).
//!
//! These drive the real router (middleware, door check, handler, transaction) in process against a
//! disposable PostgreSQL schema that the tests migrate at startup: set SAM_TEST_DATABASE_URL
//! (loopback only). Without it they pass without running. Each case builds a profile that holds `view` plus
//! exactly the privilege its route names, sends the commands of another privilege through that route and
//! expects a refusal that names the missing privilege with nothing written (the revision ledger of the
//! project is identical before and after). The same body then succeeds for a profile that also holds the
//! named privilege.
use super::{Account, Store, token_digest};
use crate::{api::router, profiles::ProfileRequest};
use axum::{Router, body::{Body, to_bytes}, http::{Request, StatusCode}};
use sam_commands::{Session, lan::PreviewCommit, new_document};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use tower::ServiceExt;

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Lab {
    store: Store,
    app: Router,
    admin: Account,
    pid: u32,
}

/// The fixture project's baseline ID is needed by the baseline-assignment case.
struct Fixture {
    id: String,
    baseline: String,
}

fn run(session: &mut Session, value: Value) {
    session.allow_direct_family_editing();
    session.execute(serde_json::from_value(value).unwrap()).unwrap();
}

/// A scheduled native project with an activity code, a Text field and a captured baseline.
fn state(id: &str) -> (sam_domain::workspace::ProjectState, String) {
    let mut s = Session::new(new_document(id, "Command privileges", "2027-01-04 08:00").unwrap()).unwrap();
    for (activity, hours) in [("A", 40), ("B", 24), ("C", 16), ("D", 8)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":activity,"wbs":"ROOT","duration_hours":hours}));
    }
    run(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
    run(&mut s, json!({"command":"link","predecessor":"B","successor":"C"}));
    run(&mut s, json!({"command":"link","predecessor":"C","successor":"D"}));
    run(&mut s, json!({"command":"save_activity_code_definition","id":"PHASE","name":"Phase","max_length":10,"replace":false}));
    for value in ["DESIGN", "BUILD"] {
        run(&mut s, json!({"command":"save_activity_code_value","code_id":"PHASE","value":{"id":value,"name":value,"description":""},"replace":false}));
    }
    run(&mut s, json!({"command":"save_activity_text_field","id":"NOTE","name":"Note","replace":false}));
    s.schedule().unwrap();
    // A baseline is captured from a saved (not edited) project.
    let mut s = Session::from_persisted_state(s.state().clone(), 1).unwrap();
    let baseline = s.capture_baseline("Frozen").unwrap();
    (s.state().clone(), baseline)
}

impl Lab {
    async fn new() -> Option<Self> {
        let store = Store::connect_test_database().await?;
        let pid = std::process::id();
        let admin_id = format!("cpa-{pid}-{}", NEXT.fetch_add(1, Ordering::SeqCst));
        let (_, digest) = Self::token_for(pid);
        store.provision_account(&admin_id, digest).await.unwrap();
        store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&admin_id]).await.unwrap();
        let admin = store.account(digest).await.unwrap();
        Some(Self { app: router(store.clone()), store, admin, pid })
    }

    fn token_for(pid: u32) -> (String, [u8; 32]) {
        let n = NEXT.fetch_add(1, Ordering::SeqCst) as u128;
        let token = format!("{:064x}", (0x5cu128 << 100) | ((pid as u128) << 40) | n);
        let digest = token_digest(&token).unwrap();
        (token, digest)
    }

    /// A profile holding `view` plus `privileges`, created by the administrator through Preview and Commit.
    async fn profile(&self, tag: &str, privileges: &[&str]) -> String {
        let name = format!("{tag} {} {}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let mut all = vec!["view"];
        all.extend_from_slice(privileges);
        let request: ProfileRequest = serde_json::from_value(json!({"action":"create","profile_name":name,"expected_revision":0,"privileges":all})).unwrap();
        let preview = self.store.preview_profile(&self.admin, &request).await.unwrap();
        let sha = preview["preview_sha256"].as_str().unwrap().to_string();
        self.store.commit_profile(&self.admin, &PreviewCommit { request, preview_sha256: sha }).await.unwrap();
        name
    }

    async fn edit_profile(&self, name: &str, revision: i64, privileges: &[&str]) {
        let mut all = vec!["view"];
        all.extend_from_slice(privileges);
        let request: ProfileRequest = serde_json::from_value(json!({"action":"edit","profile_name":name,"expected_revision":revision,"privileges":all})).unwrap();
        let preview = self.store.preview_profile(&self.admin, &request).await.unwrap();
        let sha = preview["preview_sha256"].as_str().unwrap().to_string();
        self.store.commit_profile(&self.admin, &PreviewCommit { request, preview_sha256: sha }).await.unwrap();
    }

    async fn project(&self) -> Fixture {
        let id = format!("CP{}x{}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let (state, baseline) = state(&id);
        self.store.seed(state).await.unwrap();
        Fixture { id, baseline }
    }

    /// A saved legacy project (Sam's own rules, before E2's conversion), as databases saved before E3 still hold:
    /// no native provenance and the default settings without calculation rules (as api.rs's E2 test seeds).
    async fn legacy_project(&self) -> String {
        let id = format!("CPL{}x{}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let mut document = new_document(&id, "Legacy rules", "2027-01-04 08:00").unwrap();
        document.native_compat = None;
        document.settings = sam_commands::default_settings(&id);
        let mut s = Session::new(document).unwrap();
        for (activity, hours) in [("A", 40), ("B", 24)] {
            run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":activity,"wbs":"ROOT","duration_hours":hours}));
        }
        run(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
        self.store.seed(s.state().clone()).await.unwrap();
        id
    }

    /// The saved project as the administrator reopens it. A SAM administrator has no implicit project access
    /// (authz::authorize_project needs a grant), so it reads through a Viewer grant of its own.
    async fn reopen(&self, project: &str) -> sam_commands::lan::ProjectRevision {
        self.store.set_profile(project, &self.admin.id, "Viewer").await.unwrap();
        self.store.load(project, &self.admin, super::ProjectAccess::FullRead).await.unwrap().project
    }

    /// A new account holding `profile` on the project; returns its token.
    async fn user(&self, project: &str, profile: &str) -> String {
        let id = format!("cpu-{}-{}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let (token, digest) = Self::token_for(self.pid);
        self.store.provision_account(&id, digest).await.unwrap();
        self.store.set_profile(project, &id, profile).await.unwrap();
        token
    }

    async fn call(&self, token: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder().method("POST").uri(path)
.header("authorization", format!("Bearer {token}")).header("content-type", "application/json")
.body(Body::from(serde_json::to_vec(&body).unwrap())).unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// Everything that a write would change: the head revision and every stored revision payload.
    async fn ledger(&self, project: &str) -> String {
        let client = self.store.pool().get().await.unwrap();
        let head: i64 = client.query_one("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&project]).await.unwrap().get(0);
        let digest: String = client.query_one(
            "SELECT coalesce(md5(string_agg(revision::text || encode(state_payload, 'hex'), '|' ORDER BY revision)), '') FROM sam_project_revisions WHERE project_id = $1",
            &[&project]).await.unwrap().get(0);
        format!("{head}:{digest}")
    }

    async fn head(&self, project: &str) -> i64 {
        self.ledger(project).await.split(':').next().unwrap().parse().unwrap()
    }

    /// Get the approval code with an account that may preview this request.
    async fn approve(&self, token: &str, project: &str, route: &str, request: &Value) -> String {
        let (status, body) = self.call(token, &format!("/api/v1/projects/{project}/{route}-preview"), request.clone()).await;
        assert_eq!(status, StatusCode::OK, "Preview of {route}: {body}");
        match body.get("preview_sha256") {
            Some(sha) => sha.as_str().unwrap().to_string(),
            None => body.as_str().expect("a preview identity").to_string(),
        }
    }

    /// The account is refused at Preview and at Commit with the privilege named, and nothing is written.
    async fn refused(&self, token: &str, editor: &str, project: &str, route: &str, request: Value, named: &str) {
        let sha = self.approve(editor, project, route, &request).await;
        let before = self.ledger(project).await;
        let path = format!("/api/v1/projects/{project}/{route}");
        if std::env::var("SAM_GAP_PROBE").is_ok() {
            // Gap proof mode (run on a build without the command-level check): report what the account can do, assert nothing.
            let head = self.head(project).await;
            let (preview, _) = self.call(token, &format!("{path}-preview"), request.clone()).await;
            let (commit, body) = self.call(token, &path, json!({"request": request, "preview_sha256": sha})).await;
            println!("GAP-PROBE route={route} preview={preview} commit={commit} revision {head}->{} {}", self.head(project).await,
                body["message"].as_str().unwrap_or(""));
            return;
        }
        let (status, body) = self.call(token, &format!("{path}-preview"), request.clone()).await;
        assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("privilege_required")), "Preview of {route}: {body}");
        assert!(body["message"].as_str().unwrap().contains(named), "Preview of {route} must name {named}: {body}");
        let (status, body) = self.call(token, &path, json!({"request": request, "preview_sha256": sha})).await;
        assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("privilege_required")), "Commit of {route}: {body}");
        assert!(body["message"].as_str().unwrap().contains(named), "Commit of {route} must name {named}: {body}");
        assert_eq!(before, self.ledger(project).await, "a refused {route} request wrote something");
    }

    /// The account previews and commits the same request: the revision moves by one.
    async fn admitted(&self, token: &str, project: &str, route: &str, request: Value) {
        let path = format!("/api/v1/projects/{project}/{route}");
        let before = self.head(project).await;
        let (status, body) = self.call(token, &format!("{path}-preview"), request.clone()).await;
        assert_eq!(status, StatusCode::OK, "Preview of {route}: {body}");
        let sha = body.get("preview_sha256").and_then(Value::as_str).map(str::to_string).or_else(|| body.as_str().map(str::to_string)).unwrap();
        let (status, body) = self.call(token, &path, json!({"request": request, "preview_sha256": sha})).await;
        assert_eq!(status, StatusCode::OK, "Commit of {route}: {body}");
        assert_eq!(self.head(project).await, before + 1, "{route} must save one revision");
    }
}


impl Lab {
    /// A project, an Editor (to approve Previews) and one account holding `view` plus `privileges`.
    async fn case(&self, tag: &str, privileges: &[&str]) -> (Fixture, String, String) {
        let project = self.project().await;
        let editor = self.user(&project.id, "Editor").await;
        let profile = self.profile(tag, privileges).await;
        let user = self.user(&project.id, &profile).await;
        (project, editor, user)
    }
}

fn global_change_codes(revision: i64) -> Value {
    json!({"expected_revision": revision, "changes": [
        {"command":"save_rule","rule":{"id":"RULE-E1","name":"Phase build","match_mode":"all",
            "then":[{"field":"activity_code:PHASE","operator":"set","value":"BUILD"},{"field":"text_field:NOTE","operator":"set","value":"checked"}]},"replace":false},
        {"command":"apply_rule","id":"RULE-E1"}]})
}

fn global_change_name_only(revision: i64) -> Value {
    json!({"expected_revision": revision, "changes": [
        {"command":"save_rule","rule":{"id":"RULE-N1","name":"Rename","match_mode":"all","then":[{"field":"activity_name","operator":"append","value":" (revised)"}]},"replace":false},
        {"command":"apply_rule","id":"RULE-N1"}]})
}

fn upsert(revision: i64, schedule: bool) -> Value {
    json!({"expected_revision": revision, "schedule": schedule, "changes": [
        {"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Alpha","wbs":"ROOT","duration_hours":40,"activity_type":null}]})
}

const CODES: &str = "edit codes and user-defined fields";
const SCHEDULE: &str = "schedule the project";
const BASELINES: &str = "edit baselines";
const COSTS: &str = "edit costs and finance";
const RESOURCES: &str = "edit resources, availability and assignments";
const ACTIVITIES: &str = "edit activities, relationships, WBS and calendars";

// E1: view plus edit_activities committed an activity code and a Text value through /global-change.
#[tokio::test]
async fn e1_a_global_change_needs_the_privilege_of_every_field_it_writes() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("E1 activities only", &["edit_activities"]).await;
    let revision = lab.head(&project.id).await;
    lab.refused(&user, &editor, &project.id, "global-change", global_change_codes(revision), CODES).await;
    // A rule that writes only activity fields stays with the privilege that names activities.
    lab.admitted(&user, &project.id, "global-change", global_change_name_only(revision)).await;
    // The same body succeeds for a profile that also holds edit_codes.
    let with_codes = lab.profile("E1 activities and codes", &["edit_activities", "edit_codes"]).await;
    let coder = lab.user(&project.id, &with_codes).await;
    let revision = lab.head(&project.id).await;
    lab.admitted(&coder, &project.id, "global-change", global_change_codes(revision)).await;
}

// The Commit is decided inside the saving transaction: a profile narrowed after Preview is refused with nothing written.
#[tokio::test]
async fn e1_a_profile_narrowed_between_preview_and_commit_is_refused_at_commit() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let name = lab.profile("E1 narrowed", &["edit_activities", "edit_codes"]).await;
    let user = lab.user(&project.id, &name).await;
    let revision = lab.head(&project.id).await;
    let request = global_change_codes(revision);
    let path = format!("/api/v1/projects/{}/global-change", project.id);
    let (status, body) = lab.call(&user, &format!("{path}-preview"), request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sha = body["preview_sha256"].as_str().unwrap().to_string();
    lab.edit_profile(&name, 1, &["edit_activities"]).await;
    let before = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&user, &path, json!({"request": request, "preview_sha256": sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("privilege_required")), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);
}

// E2: view plus edit_activities changed the scheduling options and recalculated through /activity-network.
#[tokio::test]
async fn e2_converting_to_the_compat_rules_needs_the_schedule_privilege() {
    let Some(lab) = Lab::new().await else { return };
    // Since E3 a new project already uses the rules, so only a saved legacy project can convert.
    let project = lab.legacy_project().await;
    let editor = lab.user(&project, "Editor").await;
    let user = lab.user(&project, &lab.profile("E2 activities only", &["edit_activities"]).await).await;
    let revision = lab.head(&project).await;
    let convert = json!({"expected_revision": revision, "changes": [{"command":"convert_to_source_rules"}], "schedule": false});
    lab.refused(&user, &editor, &project, "activity-network", convert, SCHEDULE).await;
    let planner_profile = lab.profile("E2 activities and schedule", &["edit_activities", "schedule"]).await;
    let planner = lab.user(&project, &planner_profile).await;
    let convert = json!({"expected_revision": revision, "changes": [{"command":"convert_to_source_rules"}], "schedule": false});
    lab.admitted(&planner, &project, "activity-network", convert).await;
}

// A request that asks for the schedule to be calculated is a schedule request, whichever route carries it.
#[tokio::test]
async fn e2_asking_an_edit_to_calculate_the_schedule_needs_the_schedule_privilege() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("E2 flag activities only", &["edit_activities"]).await;
    let revision = lab.head(&project.id).await;
    lab.refused(&user, &editor, &project.id, "activity-network", upsert(revision, true), SCHEDULE).await;
    // Without the schedule request the same edit stays with edit_activities.
    lab.admitted(&user, &project.id, "activity-network", upsert(revision, false)).await;
}

// E3: view plus edit_activities assigned a baseline through /controls-network.
#[tokio::test]
async fn e3_assigning_a_baseline_needs_the_baseline_privilege() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("E3 activities only", &["edit_activities"]).await;
    let revision = lab.head(&project.id).await;
    let assign = json!({"expected_revision": revision, "comparison_slot": "primary",
        "changes": [{"command":"assign_baseline","slot":"primary","baseline_id": project.baseline}]});
    lab.refused(&user, &editor, &project.id, "controls-network", assign.clone(), BASELINES).await;
    // An issue change stays with edit_activities: it is not refused for a privilege.
    let issue_only = json!({"expected_revision": revision, "comparison_slot": "primary", "changes": [{"command":"remove_issue","id":"NO-SUCH"}]});
    let (status, body) = lab.call(&user, &format!("/api/v1/projects/{}/controls-network-preview", project.id), issue_only).await;
    assert_ne!(status, StatusCode::FORBIDDEN, "{body}");
    let baselines = lab.profile("E3 activities and baselines", &["edit_activities", "edit_baselines"]).await;
    let keeper = lab.user(&project.id, &baselines).await;
    lab.admitted(&keeper, &project.id, "controls-network", assign).await;
}

#[tokio::test]
async fn baseline_assignment_reopens_only_after_matching_authorized_commit() {
    use sam_domain::baselines::BaselineSlot;

    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let profile = lab.profile("DD-01 assignment", &["edit_baselines", "edit_activities"]).await;
    let user = lab.user(&project.id, &profile).await;
    let revision = lab.head(&project.id).await;
    let path = format!("/api/v1/projects/{}/baseline-maintenance", project.id);
    let assign = |slot| json!({"expected_revision": revision, "changes": [
        {"command": "assign", "slot": slot, "selection": {"source": "snapshot", "id": project.baseline}}
    ]});
    let request = assign("primary");
    let before = lab.ledger(&project.id).await;
    let sha = lab.approve(&user, &project.id, "baseline-maintenance", &request).await;
    assert_eq!(before, lab.ledger(&project.id).await);
    let (status, body) = lab.call(&user, &path, json!({"request": assign("secondary"), "preview_sha256": sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::CONFLICT, Some("preview_mismatch")), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);
    let approved = json!({"request": request, "preview_sha256": sha});
    let (status, body) = lab.call(&user, &path, approved.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reopened = lab.reopen(&project.id).await;
    assert_eq!(reopened.revision, revision + 1);
    let reopened = Session::from_persisted_state(reopened.state, reopened.revision).unwrap();
    let report = reopened.baseline_fields(BaselineSlot::Primary, None).unwrap();
    assert_eq!(report.baseline_id.as_deref(), Some(project.baseline.as_str()));
    let committed = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&user, &path, approved).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);

    let clear = json!({"expected_revision": revision + 1, "changes": [
        {"command": "assign", "slot": "primary", "selection": {"source": "current"}}
    ]});
    let sha = lab.approve(&user, &project.id, "baseline-maintenance", &clear).await;
    assert_eq!(committed, lab.ledger(&project.id).await);
    lab.edit_profile(&profile, 1, &["edit_activities"]).await;
    let (status, body) = lab.call(&user, &path, json!({"request": clear, "preview_sha256": sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("privilege_required")), "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);
}

fn cost_account(id: &str) -> Value {
    json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":id,"name":id,"description":"","parent_id":null},"replace":false})
}

// X1: view plus edit_resources wrote a cost account through /resource-network.
#[tokio::test]
async fn x1_a_cost_account_through_the_resource_route_needs_the_costs_privilege() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("X1 resources only", &["edit_resources"]).await;
    let revision = lab.head(&project.id).await;
    let request = json!({"expected_revision": revision, "changes": [cost_account("CA1")], "schedule": false});
    lab.refused(&user, &editor, &project.id, "resource-network", request.clone(), COSTS).await;
    let both = lab.profile("X1 resources and costs", &["edit_resources", "edit_costs"]).await;
    let owner = lab.user(&project.id, &both).await;
    lab.admitted(&owner, &project.id, "resource-network", request).await;
}

// X4: view plus edit_costs added a resource through /cost-network.
#[tokio::test]
async fn x4_a_resource_through_the_cost_route_needs_the_resources_privilege() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("X4 costs only", &["edit_costs"]).await;
    let revision = lab.head(&project.id).await;
    let request = json!({"expected_revision": revision, "changes": [{"command":"add_resource","id":"R9","name":"Nine","resource_type":"labor"}], "schedule": false});
    lab.refused(&user, &editor, &project.id, "cost-network", request.clone(), RESOURCES).await;
    // Since migration 014 a profile sees resources only with see_resources (every profile before it gained it).
    let both = lab.profile("X4 costs and resources", &["edit_costs", "edit_resources", "see_resources"]).await;
    let owner = lab.user(&project.id, &both).await;
    lab.admitted(&owner, &project.id, "cost-network", request).await;
}

// A body that mixes an allowed command and a disallowed one writes nothing.
#[tokio::test]
async fn a_body_that_mixes_an_allowed_and_a_disallowed_command_writes_nothing() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("Mixed resources only", &["edit_resources"]).await;
    let revision = lab.head(&project.id).await;
    let mixed = json!({"expected_revision": revision, "schedule": false, "changes": [
        {"command":"add_resource","id":"R8","name":"Eight","resource_type":"labor"}, cost_account("CA2")]});
    lab.refused(&user, &editor, &project.id, "resource-network", mixed, COSTS).await;
    // Each command alone: the allowed one also needs see_resources (migration 014), and its refusal names that item.
    let allowed = json!({"expected_revision": revision, "schedule": false, "changes": [{"command":"add_resource","id":"R8","name":"Eight","resource_type":"labor"}]});
    let before = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&user, &format!("/api/v1/projects/{}/resource-network-preview", project.id), allowed.clone()).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("privilege_required")), "{body}");
    assert!(body["message"].as_str().unwrap().contains("see resources") && body["message"].as_str().unwrap().contains("R8"), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);
    let seeing = lab.profile("Mixed resources seen", &["edit_resources", "see_resources"]).await;
    let seer = lab.user(&project.id, &seeing).await;
    lab.admitted(&seer, &project.id, "resource-network", allowed).await;
}

// The Schedule route also carries an activity duration edit.
#[tokio::test]
async fn a_duration_edit_through_the_schedule_route_needs_edit_activities() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("Schedule only", &["schedule"]).await;
    let revision = lab.head(&project.id).await;
    let duration_edit = json!({"expected_revision": revision, "edit": {"activity_id": "A", "duration_hours": 48}});
    lab.refused(&user, &editor, &project.id, "schedule", duration_edit.clone(), ACTIVITIES).await;
    // Scheduling alone is allowed. The fixture is already scheduled, so this must leave every revision intact.
    let before = lab.ledger(&project.id).await;
    let request = json!({"expected_revision": revision});
    let sha = lab.approve(&user, &project.id, "schedule", &request).await;
    let (status, body) = lab.call(&user, &format!("/api/v1/projects/{}/schedule", project.id),
        json!({"request": request, "preview_sha256": sha})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["revision"], revision);
    assert_eq!(lab.ledger(&project.id).await, before);
    let both = lab.profile("Schedule and activities", &["schedule", "edit_activities"]).await;
    let owner = lab.user(&project.id, &both).await;
    lab.admitted(&owner, &project.id, "schedule", duration_edit).await;
    let saved = lab.reopen(&project.id).await;
    let activity = saved.state.document.input.activities.iter().find(|a| a.id == "A").unwrap();
    assert_eq!(activity.duration_hours.minutes(), 48 * 60);
}

// The legacy edit-schedule route edits a duration and calculates the schedule.
#[tokio::test]
async fn the_legacy_edit_schedule_route_needs_the_schedule_privilege() {
    let Some(lab) = Lab::new().await else { return };
    let (project, editor, user) = lab.case("Legacy activities only", &["edit_activities"]).await;
    let revision = lab.head(&project.id).await;
    let legacy = json!({"expected_revision": revision, "activity_id": "A", "duration_hours": 48});
    lab.refused(&user, &editor, &project.id, "edit-schedule", legacy, SCHEDULE).await;
    let both = lab.profile("Legacy activities and schedule", &["edit_activities", "schedule"]).await;
    let owner = lab.user(&project.id, &both).await;
    lab.admitted(&owner, &project.id, "edit-schedule", json!({"expected_revision": revision, "activity_id": "A", "duration_hours": 56})).await;
}

mod access;
mod replacement;

#[tokio::test]
async fn dd02_finance_inputs_reopen_only_after_matching_authorized_commit() {
    use sam_commands::baseline_fields::{Cell, Subject, field_by_id};
    use sam_domain::baselines::BaselineSlot;

    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let profile = lab.profile("DD-02 finance", &["edit_costs"]).await;
    let user = lab.user(&project.id, &profile).await;
    let revision = lab.head(&project.id).await;
    let path = format!("/api/v1/projects/{}/finance-network", project.id);
    let request = |factor| json!({
        "expected_revision": revision,
        "changes":[
            {"command":"edit_finance","edit":{"operation":"save","replace":false,"record":{
                "kind":"sam_wbs_ev_technique_v1","wbs_id":"ROOT","technique":{"kind":"fifty_fifty"},
                "etc":{"kind":"fixed","hundredths":factor}
            }}},
            {"command":"edit_finance","edit":{"operation":"save","replace":false,"record":{
                "kind":"sam_independent_etc_v1","scope":{"kind":"project"},"labor_hours":"7.5",
                "cost":{"currency":"USD","amount":"250"}
            }}}
        ],
        "performance":{"operation":"save","baseline_id":project.baseline,"performance":[],"replace":false}
    });
    let approved_request = request(125);
    let before = lab.ledger(&project.id).await;
    let sha = lab.approve(&user, &project.id, "finance-network", &approved_request).await;
    assert_eq!(before, lab.ledger(&project.id).await);
    let (status, body) = lab.call(&user, &path, json!({"request":request(150),"preview_sha256":sha})).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::CONFLICT, Some("preview_mismatch")), "{body}");
    assert_eq!(before, lab.ledger(&project.id).await);

    let commit = json!({"request":approved_request,"preview_sha256":sha});
    let (status, body) = lab.call(&user, &path, commit.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reopened = lab.reopen(&project.id).await;
    assert_eq!(reopened.revision, revision + 1);
    let session = Session::from_persisted_state(reopened.state, reopened.revision).unwrap();
    let saved_input = session.state().performance_inputs.as_ref().unwrap();
    assert_eq!(saved_input.request.performance[0].percent.as_deref(), Some("0"));
    let report = session.baseline_fields(BaselineSlot::Project, None).unwrap();
    let row = report.rows.iter().find(|r| r.subject == Subject::Project).unwrap();
    assert!(matches!(
        row.cell(field_by_id("dd02.independent_etc_total_cost").unwrap()),
        Some(Cell::Money(money)) if money.currency == "USD" && money.amount == "250"
));

    let committed = lab.ledger(&project.id).await;
    let (status, body) = lab.call(&user, &path, commit).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);

    let clear = json!({"expected_revision":revision + 1,"performance":{"operation":"clear"}});
    let sha = lab.approve(&user, &project.id, "finance-network", &clear).await;
    assert_eq!(committed, lab.ledger(&project.id).await);
    lab.edit_profile(&profile, 1, &[]).await;
    let (status, body) = lab.call(&user, &path, json!({"request":clear,"preview_sha256":sha})).await;
    // A profile that can change nothing answers read_only.
    assert_eq!((status, body["error"].as_str()), (StatusCode::FORBIDDEN, Some("read_only")), "{body}");
    assert_eq!(committed, lab.ledger(&project.id).await);
}
mod company_workflows;
