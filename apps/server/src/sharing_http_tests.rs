//! Sharing one project over the real routes and a database: who gets in, what they see, and how it ends.
use super::*;
use sam_domain::sharing::{Changed, Opened, Role, Sharing};

const SHARING: &str = "/api/v1/projects/H1/sharing";

async fn sharing(app: &Router, token: &str) -> Sharing {
    let (status, value) = call(app, Method::GET, SHARING, Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    serde_json::from_value(value).unwrap()
}

async fn share(app: &Router, token: &str, change: Value) -> Result<Changed, String> {
    let (status, value) = post(app, SHARING, token, change).await;
    if status == StatusCode::OK { Ok(serde_json::from_value(value).unwrap()) } else { Err(value["message"].as_str().unwrap().to_owned()) }
}

async fn member(app: &Router, admin: &str, name: &str, seat: &str) -> String {
    let (_, preview) = post(app, "/api/v1/admin/accounts-preview", admin, account_with("create", name, 0, Some(seat))).await;
    let (status, made) = post(app, ACCOUNTS, admin, approval(&preview)).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    made["token"].as_str().unwrap().to_string()
}

/// Signs a guest or a member in as cloud_sign_in.rs does once it has checked the pass.
async fn guest(store: &Store, email: &str, may_edit: bool, link: Option<&str>) -> Result<String, String> {
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    let who = crate::sharing::Known { email, name: Some("Dana Reid") };
    let (id, revision) = crate::sharing::guest_signs_in(&tx, &who, may_edit, link).await.map_err(|e| e.to_string())?;
    let session = issue_session(&tx, &id, revision, "test").await.unwrap();
    tx.commit().await.unwrap();
    Ok(session.token)
}

async fn harbour(store: &Store) {
    let mut session = sam_commands::Session::new(sam_commands::new_document("H1", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    let command = json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Dig", "wbs": "ROOT", "duration_hours": 8});
    session.execute(serde_json::from_value(command).unwrap()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
}

async fn rename(app: &Router, token: &str, name: &str) -> (StatusCode, Value) {
    let (_, project) = call(app, Method::GET, "/api/v1/projects/H1", Some(token), None).await;
    let request = json!({"expected_revision": project["revision"], "schedule": false, "changes": [{"command": "upsert_activity_precise", "previous_id": "A1000", "id": "A1000", "name": name, "wbs": "ROOT", "duration_hours": 8, "activity_type": null}]});
    let (status, preview) = post(app, "/api/v1/projects/H1/activity-network-preview", token, request.clone()).await;
    if status != StatusCode::OK { return (status, preview); }
    post(app, "/api/v1/projects/H1/activity-network", token, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await
}

/// Everybody on a project can ask what a version changed, and is told as much of it as they may see.
#[tokio::test]
async fn what_a_version_changed_is_told_to_each_person_as_they_may_see_it() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c5".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    store.set_profile("H1", "operator", "Editor").await.unwrap();
    let stranger = member(&app, &boss, "eve", "editor").await;
    let version = |token: String, project: &str, revision: i64| { let (app, path) = (app.clone(), format!("/api/v1/projects/{project}/revisions/{revision}")); async move { call(&app, Method::GET, &path, Some(&token), None).await } };
    crate::sharing::TEST_OUTSIDE.scope(true, async {
        share(&app, &boss, json!({"add": {"who": "dana@example.com", "role": "editor"}})).await.unwrap();
        let dana = guest(&store, "dana@example.com", true, None).await.unwrap();
        assert_eq!(rename(&app, &dana, "Dig deeper").await.0, StatusCode::OK);
        // A version with an expense, saved by somebody who sees the costs.
        let client = store.pool().get().await.unwrap();
        let mut state: Value = serde_json::from_slice(client.query_one("SELECT state_payload FROM sam_project_revisions WHERE revision = 2", &[]).await.unwrap().get(0)).unwrap();
        state["document"]["activity_expenses"] = json!([{"kind": "sam_activity_expense_v1", "id": "X1", "activity_id": "A1000", "name": "Crane", "vendor": "", "planned_units": "1", "price_per_unit": {"currency": "CAD", "amount": "777"}, "actual_cost": null, "remaining_cost": null}]);
        state["document"]["input"]["activities"][0]["duration_hours"] = json!(24);
        client.execute("INSERT INTO sam_project_revisions (project_id, revision, state_payload, editor_account_id) VALUES ('H1', 3, $1, 'operator')", &[&serde_json::to_vec(&state).unwrap()]).await.unwrap();
        client.execute("UPDATE sam_projects SET head_revision = 3 WHERE project_id = 'H1'", &[]).await.unwrap();

        let (status, first) = version(boss.clone(), "H1", 1).await;
        assert_eq!((status, &first), (StatusCode::OK, &json!({"project_id": "H1", "revision": 1, "changes": null})));
        let (status, named) = version(boss.clone(), "H1", 2).await;
        assert_eq!(status, StatusCode::OK, "{named}");
        assert_eq!(named["changes"]["rows"], json!([{"activity": "A1000", "name": "Dig deeper", "what": "Activity Name", "before": "Dig", "after": "Dig deeper"}]));
        // Dana edits without seeing costs: the list of versions, and what each changed, without them.
        let (status, list) = call(&app, Method::GET, "/api/v1/projects/H1/revisions", Some(&dana), None).await;
        assert_eq!((status, list["revisions"][1]["saved_by"].as_str()), (StatusCode::OK, Some("dana.guest")), "{list}");
        let whole = version(boss.clone(), "H1", 3).await.1;
        assert!(whole["changes"]["total"] == 2 && whole.to_string().contains("777"), "{whole}");
        let part = version(dana.clone(), "H1", 3).await.1;
        assert!(part["changes"]["total"] == 1 && part["changes"]["rows"][0]["what"] == "Original Duration" && !part.to_string().contains("777") && !part.to_string().contains("Expenses"), "{part}");
        // A version whole, to look at: as it was, and without the costs for somebody who does not see them.
        let state = |token: String, revision: i64| { let (app, path) = (app.clone(), format!("/api/v1/projects/H1/revisions/{revision}/state")); async move { call(&app, Method::GET, &path, Some(&token), None).await } };
        let (status, was) = state(boss.clone(), 1).await;
        assert_eq!((status, was["revision"].as_i64(), was["state"]["document"]["activity_names"]["A1000"].as_str()), (StatusCode::OK, Some(1), Some("Dig")), "{was}");
        assert!(state(boss.clone(), 3).await.1.to_string().contains("777"));
        let (status, part) = state(dana.clone(), 3).await;
        assert!(status == StatusCode::OK && part["revision"] == 3 && !part.to_string().contains("777"), "{part}");
        assert_eq!((state(stranger.clone(), 2).await.0, state(boss.clone(), 9).await.0), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
        // Whoever only opened the link, somebody who is not on the project, and a version there is not.
        let token = share(&app, &boss, json!({"link": {"role": "viewer"}})).await.unwrap().sharing.token.unwrap();
        let visitor = call(&app, Method::POST, "/api/v1/session/link", None, Some(json!({"token": token}))).await.1["token"].as_str().unwrap().to_owned();
        assert!(!version(visitor.clone(), "H1", 2).await.0.is_success() && !state(visitor, 2).await.0.is_success());
        assert_eq!(version(stranger.clone(), "H1", 2).await.0, StatusCode::NOT_FOUND);
        assert_eq!(version(boss.clone(), "H1", 9).await.0, StatusCode::NOT_FOUND);

        // It is worked out once, and again after its rows have changed shape.
        let kept = || async { store.pool().get().await.unwrap().query_one("SELECT count(*), coalesce(min(format), 0), min(project_id) FROM sam_revision_changes", &[]).await.unwrap() };
        assert_eq!((kept().await.get::<_, i64>(0), kept().await.get::<_, i32>(1)), (2, sam_commands::version_changes::FORMAT));
        client.execute("UPDATE sam_revision_changes SET changes = jsonb_set(changes, '{moved}', '41')", &[]).await.unwrap();
        assert_eq!(version(boss.clone(), "H1", 2).await.1["changes"]["moved"], 41);
        client.execute("UPDATE sam_revision_changes SET format = 0", &[]).await.unwrap();
        assert_eq!(version(boss.clone(), "H1", 2).await.1, named);
        // It follows the project to another ID, and goes with it.
        let request = json!({"expected_revision": 3, "new_id": "H2"});
        let (status, preview) = post(&app, "/api/v1/projects/H1/rename-preview", &boss, request.clone()).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let (status, renamed) = post(&app, "/api/v1/projects/H1/rename", &boss, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await;
        assert_eq!(status, StatusCode::OK, "{renamed}");
        assert_eq!((kept().await.get::<_, i64>(0), kept().await.get::<_, String>(2)), (2, "H2".into()));
        assert_eq!(version(boss.clone(), "H2", 2).await.1["changes"], named["changes"]);
        // A version from before the new ID says why it does not open.
        let (status, said) = call(&app, Method::GET, "/api/v1/projects/H2/revisions/2/state", Some(&boss), None).await;
        assert!(status.is_client_error() && said.to_string().contains("before the project got the ID"), "{status} {said}");
        let row = version(boss.clone(), "H2", 4).await.1["changes"]["rows"][0].clone();
        assert_eq!((row["what"].as_str(), row["before"].as_str(), row["after"].as_str()), (Some("Project ID"), Some("H1"), Some("H2")), "{row}");
        let (_, preview) = post(&app, "/api/v1/projects/H2/delete-preview", &boss, json!({"project": "H2"})).await;
        let (status, deleted) = post(&app, "/api/v1/projects/H2/delete", &boss, json!({"request": {"project": "H2"}, "preview_sha256": preview["preview_sha256"]})).await;
        assert_eq!(status, StatusCode::OK, "{deleted}");
        assert_eq!(kept().await.get::<_, i64>(0), 0);
    }).await;
    lab.finish().await;
}

/// Bringing an earlier version back saves it as a new one, for people who may change every part of the project.
#[tokio::test]
async fn an_earlier_version_comes_back_as_a_new_one() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c6".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    store.set_profile("H1", "operator", "Editor").await.unwrap();
    for name in ["Dig deeper", "Dig deeper still"] { assert_eq!(rename(&app, &boss, name).await.0, StatusCode::OK); }
    let ask = |token: String, revision: i64, expected: i64| { let app = app.clone(); async move { post(&app, &format!("/api/v1/projects/H1/revisions/{revision}/restore-preview"), &token, json!({"expected_revision": expected})).await } };
    let (status, preview) = ask(boss.clone(), 1, 3).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!((preview["head_revision"].as_i64(), &preview["changes"]["rows"][0]["before"], &preview["changes"]["rows"][0]["after"]), (Some(3), &json!("Dig deeper still"), &json!("Dig")));
    // A viewer reads the history and brings nothing back. Neither does anybody from a version that is not the latest any more.
    let viewer = member(&app, &boss, "vera", "viewer").await;
    store.set_profile("H1", "vera", "Viewer").await.unwrap();
    assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1/revisions", Some(&viewer), None).await.0, StatusCode::OK);
    assert!(!ask(viewer, 1, 3).await.0.is_success());
    assert_eq!(ask(boss.clone(), 1, 2).await.0, StatusCode::CONFLICT);
    assert_eq!(ask(boss.clone(), 9, 3).await.0, StatusCode::NOT_FOUND);
    assert!(!ask(boss.clone(), 3, 3).await.0.is_success(), "the latest version is already there");
    let head = || async { store.pool().get().await.unwrap().query_one("SELECT head_revision FROM sam_projects WHERE project_id = 'H1'", &[]).await.unwrap().get::<_, i64>(0) };
    assert_eq!(head().await, 3, "a preview saves nothing");

    let approve = |code: Value| json!({"request": {"expected_revision": 3}, "preview_sha256": code});
    assert!(!post(&app, "/api/v1/projects/H1/revisions/2/restore", &boss, approve(preview["preview_sha256"].clone())).await.0.is_success(), "another version than the one shown");
    let (status, done) = post(&app, "/api/v1/projects/H1/revisions/1/restore", &boss, approve(preview["preview_sha256"].clone())).await;
    assert_eq!((status, &done), (StatusCode::OK, &json!({"project_id": "H1", "restored_from": 1, "revision": 4})));
    let project = call(&app, Method::GET, "/api/v1/projects/H1", Some(&boss), None).await.1;
    assert!(project.to_string().contains("\"Dig\"") && !project.to_string().contains("Dig deeper"), "{project}");
    let list = call(&app, Method::GET, "/api/v1/projects/H1/revisions", Some(&boss), None).await.1;
    assert_eq!((list["revisions"][0]["restored_from"].as_i64(), list["revisions"].as_array().map(Vec::len)), (Some(1), Some(4)), "nothing is lost: {list}");
    // Changes over several versions are told as one: from the first name to the last.
    let row = call(&app, Method::GET, "/api/v1/projects/H1/revisions/3?since=1", Some(&boss), None).await.1["changes"]["rows"][0].clone();
    assert_eq!((row["before"].as_str(), row["after"].as_str()), (Some("Dig"), Some("Dig deeper still")), "{row}");
    lab.finish().await;
}

/// Open Project > Copy to Cloud: the whole project arrives as a new one, and the list says who changed it last and who has it open.
#[tokio::test]
async fn a_project_from_somebody_s_own_computer_becomes_a_new_one() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c7".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    store.set_profile("H1", "operator", "Editor").await.unwrap();
    let mut local = sam_commands::Session::new(sam_commands::new_document("H1", "Harbour Street at home", "2027-01-04 08:00").unwrap()).unwrap();
    local.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "B1", "name": "Pave", "wbs": "ROOT", "duration_hours": 16})).unwrap()).unwrap();
    let file: Value = serde_json::from_slice(&local.export_project_bytes().unwrap()).unwrap();
    // The ID is taken: nothing is replaced, and the answer says so in words.
    let (status, taken) = post(&app, "/api/v1/new-project-file", &boss, file.clone()).await;
    assert_eq!((status, taken["error"].as_str()), (StatusCode::CONFLICT, Some("project_id_taken")), "{taken}");
    assert!(taken["message"].as_str().unwrap().contains("Choose another ID. Nothing was copied."), "{taken}");
    let (status, done) = post(&app, "/api/v1/new-project-file?id=H1-HOME", &boss, file.clone()).await;
    assert_eq!((status, &done), (StatusCode::OK, &json!({"project_id": "H1-HOME", "revision": 1, "name": "Harbour Street at home"})));
    let project = call(&app, Method::GET, "/api/v1/projects/H1-HOME", Some(&boss), None).await.1;
    assert!(project.to_string().contains("Pave"), "{project}");
    // Somebody who may not add projects, and a file that is none.
    let viewer = member(&app, &boss, "vera", "viewer").await;
    assert!(!post(&app, "/api/v1/new-project-file?id=H1-V", &viewer, file).await.0.is_success());
    assert!(!post(&app, "/api/v1/new-project-file?id=H1-X", &boss, json!({"anything": 1})).await.0.is_success());

    // The list is the same when it is worked out and when it was kept, and follows the next version.
    let list = || async { call(&app, Method::GET, "/api/v1/projects", Some(&boss), None).await.1["projects"].clone() };
    let first = list().await;
    let line = |list: &Value, id: &str| list.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone();
    assert_eq!((line(&first, "H1-HOME")["name"].as_str(), line(&first, "H1-HOME")["saved"][1].as_str()), (Some("Harbour Street at home"), Some("operator")), "{first}");
    let kept = store.pool().get().await.unwrap().query_one("SELECT count(*) FROM sam_project_listing", &[]).await.unwrap().get::<_, i64>(0);
    assert_eq!((kept, list().await), (2, first.clone()));
    store.pool().get().await.unwrap().execute("UPDATE sam_project_listing SET line = '{}'", &[]).await.unwrap();
    assert_eq!(list().await, first, "a line that cannot be read is worked out again");
    assert_eq!(rename(&app, &boss, "Dig deeper").await.0, StatusCode::OK);
    assert_eq!(line(&list().await, "H1")["revision"], 2);
    lab.finish().await;
}

/// File > Import of a newer Microsoft Project plan, Replace Project: the file is the next version of the project with its ID, for an
/// administrator, and never over a version the person has not seen.
#[tokio::test]
async fn a_newer_file_becomes_the_next_version_of_its_project() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c8".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    store.set_profile("H1", "operator", "Editor").await.unwrap();
    let mut newer = sam_commands::Session::new(sam_commands::new_document("H1", "Harbour Street in February", "2027-02-01 08:00").unwrap()).unwrap();
    newer.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "B1", "name": "Pave", "wbs": "ROOT", "duration_hours": 16})).unwrap()).unwrap();
    let file: Value = serde_json::from_slice(&newer.export_project_bytes().unwrap()).unwrap();
    let head = || async { store.pool().get().await.unwrap().query_one("SELECT head_revision FROM sam_projects WHERE project_id = 'H1'", &[]).await.unwrap().get::<_, i64>(0) };
    // Not over a version the person did not see, not by somebody who only edits, and only where there is such a project.
    let (status, stale) = post(&app, "/api/v1/new-project-file?replace=7", &boss, file.clone()).await;
    assert_eq!((status, stale["current_revision"].as_i64()), (StatusCode::CONFLICT, Some(1)), "{stale}");
    let editor = member(&app, &boss, "edda", "editor").await;
    store.set_profile("H1", "edda", "Editor").await.unwrap();
    assert!(!post(&app, "/api/v1/new-project-file?replace=1", &editor, file.clone()).await.0.is_success());
    let mut other = file.clone();
    other["input"]["project"]["id"] = json!("H9");
    assert!(!post(&app, "/api/v1/new-project-file?replace=1", &boss, other).await.0.is_success());
    assert_eq!(head().await, 1, "nothing was saved");

    let (status, done) = post(&app, "/api/v1/new-project-file?replace=1", &boss, file.clone()).await;
    assert_eq!((status, &done), (StatusCode::OK, &json!({"project_id": "H1", "revision": 2, "name": "Harbour Street in February"})));
    let project = call(&app, Method::GET, "/api/v1/projects/H1", Some(&boss), None).await.1;
    assert!(project.to_string().contains("Pave") && !project.to_string().contains("\"Dig\""), "{project}");
    // The version before is there, and the editor still has the project.
    let list = call(&app, Method::GET, "/api/v1/projects/H1/revisions", Some(&boss), None).await.1;
    assert_eq!(list["revisions"].as_array().map(Vec::len), Some(2), "{list}");
    assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&editor), None).await.0, StatusCode::OK);
    assert!(!post(&app, "/api/v1/new-project-file?replace=1", &boss, file).await.0.is_success(), "version 1 is not the newest any more");
    lab.finish().await;
}

/// Bringing the files of a folder a second time: the list says which file each project came from and whether anybody has worked on it since.
/// Whoever brought a project may bring its newer file, until somebody works on it; from then on only an administrator puts a file in its place.
#[tokio::test]
async fn whoever_brought_a_project_brings_its_newer_file_until_somebody_works_on_it() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c9".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    let edda = member(&app, &boss, "edda", "editor").await;
    let state = |hours: u32| -> Value {
        let mut session = sam_commands::Session::new(sam_commands::new_document("H1", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        session.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Dig", "wbs": "ROOT", "duration_hours": hours})).unwrap()).unwrap();
        serde_json::from_slice(&session.export_project_bytes().unwrap()).unwrap()
    };
    let (january, february, march) = ("1".repeat(64), "2".repeat(64), "3".repeat(64));
    let line = |token: String| { let app = app.clone(); async move { let p = call(&app, Method::GET, "/api/v1/projects", Some(&token), None).await.1["projects"][0].clone(); (p["revision"].as_i64(), p["file"].as_str().map(str::to_owned), p["untouched"].as_bool().unwrap_or(false)) } };
    // Where editors bring projects in, as in SAM Cloud.
    crate::team_access::TEST_ADD.scope(true, async {
        assert!(!post(&app, "/api/v1/new-project-file?file=january", &edda, state(8)).await.0.is_success(), "that is no SHA-256");
        let (status, done) = post(&app, &format!("/api/v1/new-project-file?file={january}"), &edda, state(8)).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        assert_eq!(line(edda.clone()).await, (Some(1), Some(january), true));
        let (status, done) = post(&app, &format!("/api/v1/new-project-file?replace=1&file={february}"), &edda, state(16)).await;
        assert_eq!((status, done["revision"].as_i64()), (StatusCode::OK, Some(2)), "{done}");
        assert_eq!(line(edda.clone()).await, (Some(2), Some(february.clone()), true));
        // Somebody works on it: the file stays known, and the project is no longer as it came.
        assert_eq!(rename(&app, &edda, "Dig deeper").await.0, StatusCode::OK);
        assert_eq!(line(edda.clone()).await, (Some(3), Some(february), false));
        assert!(!post(&app, &format!("/api/v1/new-project-file?replace=3&file={march}"), &edda, state(24)).await.0.is_success());
        assert_eq!(line(edda.clone()).await.0, Some(3), "nothing was saved");
        store.set_profile("H1", "operator", "Editor").await.unwrap();
        assert_eq!(post(&app, &format!("/api/v1/new-project-file?replace=3&file={march}"), &boss, state(24)).await.0, StatusCode::OK);
        assert_eq!(line(boss.clone()).await, (Some(4), Some(march), true));
    }).await;
    lab.finish().await;
}

/// A project with a baseline of another one opens only for people who have both, and the Share window says so.
#[tokio::test]
async fn sharing_a_project_that_holds_data_of_another_one_says_so() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c4".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    let other = sam_commands::Session::new(sam_commands::new_document("H9", "Quay", "2027-01-04 08:00").unwrap()).unwrap();
    store.seed(other.state().clone()).await.unwrap();
    let content = sam_domain::baselines::BaselineContent { kind: sam_domain::baselines::BaselineKind::Snapshot, name: "Tender".into(), source_revision: 1, document: other.state().document.clone(), calculation: None, leveled: None };
    let mut capsule = sam_domain::baselines::Baseline::capture(&content).unwrap();
    capsule.inherited_from = Some("H9".into());
    let mut state = sam_commands::Session::new(sam_commands::new_document("H1", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap().state().clone();
    state.baselines.insert(capsule.id(), capsule);
    store.seed(state).await.unwrap();
    for id in ["H1", "H9"] { store.set_profile(id, "operator", "Editor").await.unwrap(); }
    crate::sharing::TEST_OUTSIDE.scope(true, async {
        let refused = share(&app, &boss, json!({"link": {"role": "viewer"}})).await.unwrap_err();
        assert!(refused.contains("This project also holds data of H9, and a link opens one project only."), "{refused}");
        let done = share(&app, &boss, json!({"add": {"who": "dana@example.com", "role": "viewer"}})).await.unwrap();
        assert!(done.message.ends_with("It also holds data of H9. Share that with them too, or this project does not open for them."), "{}", done.message);
        let dana = guest(&store, "dana@example.com", false, None).await.unwrap();
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&dana), None).await.0, StatusCode::NOT_FOUND);
        let (status, answer) = post(&app, "/api/v1/projects/H9/sharing", &boss, json!({"add": {"who": "dana@example.com", "role": "viewer"}})).await;
        assert_eq!((status, answer["message"].as_str()), (StatusCode::OK, Some("Dana Reid can look at this project now.")), "{answer}");
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&dana), None).await.0, StatusCode::OK);
    }).await;
    lab.finish().await;
}

#[tokio::test]
async fn a_project_is_shared_with_a_person_outside_the_team() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c1".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    let ann = member(&app, &boss, "ann", "editor").await;
    let vera = member(&app, &boss, "vera", "viewer").await;
    // ann made it, so it is hers.
    store.set_profile("H1", "ann", "Editor").await.unwrap();
    store.pool().get().await.unwrap().execute("UPDATE sam_project_revisions SET editor_account_id = 'ann'", &[]).await.unwrap();

    crate::sharing::TEST_OUTSIDE.scope(true, async {
        let first = sharing(&app, &ann).await;
        assert!(first.can_share && first.can_decide && first.outside && first.link.is_none() && !first.show_costs, "{first:?}");
        assert!(first.people.len() == 1 && first.people[0].owner && first.people[0].you && first.people[0].role == Role::Editor);

        // Somebody on the team, by account name; a viewer seat cannot be made an editor here either.
        assert!(share(&app, &ann, json!({"add": {"who": "Vera", "role": "editor"}})).await.unwrap_err().contains("viewer place on your team"));
        let done = share(&app, &ann, json!({"add": {"who": "Vera", "role": "commenter"}})).await.unwrap();
        assert_eq!(done.message, "vera can look at and comment on this project now.");
        let hers = sharing(&app, &vera).await;
        assert!(!hers.can_share && hers.people.iter().all(|p| p.owner || p.you) && hers.people.iter().any(|p| p.you && p.role == Role::Commenter && !p.guest), "{hers:?}");
        assert!(share(&app, &vera, json!({"add": {"who": "x@example.com", "role": "viewer"}})).await.unwrap_err().contains("Only the owner"));

        // Somebody outside: nothing before, one project after, and only that.
        assert!(guest(&store, "dana@example.com", true, None).await.unwrap_err().contains("Nothing on this server is shared with dana@example.com"));
        let done = share(&app, &ann, json!({"add": {"who": " Dana@Example.com ", "role": "editor"}})).await.unwrap();
        let dana_there = done.sharing.people.iter().find(|p| p.guest).unwrap();
        assert_eq!((dana_there.account.as_str(), dana_there.email.as_deref(), dana_there.waits_to_edit), ("dana.guest", Some("dana@example.com"), true));
        assert!(share(&app, &ann, json!({"add": {"who": "dana@example.com", "role": "viewer"}})).await.unwrap_err().contains("already"));
        assert!(share(&app, &ann, json!({"add": {"who": "ann", "role": "viewer"}})).await.unwrap_err().contains("already"));
        assert!(share(&app, &ann, json!({"add": {"who": "nobody here", "role": "viewer"}})).await.unwrap_err().contains("nobody called"));

        // Without a plan of their own dana comments; with one dana edits, and does not see costs.
        let dana = guest(&store, "dana@example.com", false, None).await.unwrap();
        assert_eq!(rename(&app, &dana, "Dig deeper").await.0, StatusCode::FORBIDDEN);
        let dana = guest(&store, "dana@example.com", true, None).await.unwrap();
        let (_, list) = call(&app, Method::GET, "/api/v1/projects", Some(&dana), None).await;
        assert_eq!(list["projects"].as_array().unwrap().len(), 1);
        assert_eq!(list["projects"][0]["shared_by"], "ann");
        let (status, saved) = rename(&app, &dana, "Dig deeper").await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        for path in ["/api/v1/obs", "/api/v1/enterprise-codes", ACCOUNTS, "/api/v1/projects/H1/issue-notify-members"] {
            let (status, refused) = call(&app, Method::GET, path, Some(&dana), None).await;
            assert!(!status.is_success(), "{path}: {refused}");
        }
        let profile = |store: &Store| { let store = store.clone(); async move {
            store.pool().get().await.unwrap().query_one("SELECT profile FROM sam_project_memberships WHERE account_id = 'dana.guest'", &[]).await.unwrap().get::<_, String>(0)
        }};
        assert_eq!(profile(&store).await, "Editor, costs hidden");
        // What dana cannot change without seeing the costs is said in words about the project, not about a profile.
        let request = json!({"expected_revision": saved["revision"], "changes": []});
        let (status, refused) = post(&app, "/api/v1/projects/H1/resource-network-preview", &dana, request).await;
        assert_eq!((status, refused["error"].as_str()), (StatusCode::FORBIDDEN, Some("privilege_required")));
        assert!(refused["message"].as_str().unwrap().starts_with("You edit this project without seeing its costs"), "{refused}");
        // Dana takes back a change of their own, without seeing everything.
        let (status, undone) = post(&app, "/api/v1/projects/H1/undo", &dana, json!({"revision": saved["revision"]})).await;
        assert_eq!((status, undone["changed"].as_bool()), (StatusCode::OK, Some(true)), "{undone}");
        rename(&app, &dana, "Dig again").await;
        assert_eq!(share(&app, &dana, json!({"costs": {"shown": true}})).await.unwrap_err(), "Only the owner of this project and administrators can share it.");
        share(&app, &ann, json!({"costs": {"shown": true}})).await.unwrap();
        assert_eq!(profile(&store).await, "Editor");
        share(&app, &ann, json!({"costs": {"shown": false}})).await.unwrap();
        let (status, _) = post(&app, "/api/v1/projects/H1/undo", &dana, json!({"revision": 4})).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        assert!(share(&app, &dana, json!({"add": {"who": "luis@example.com", "role": "viewer"}})).await.is_err());
        share(&app, &ann, json!({"editors_share": {"on": true}})).await.unwrap();
        assert!(share(&app, &dana, json!({"add": {"who": "vera", "role": "viewer"}})).await.unwrap_err().contains("already"), "an account name is exact");
        share(&app, &dana, json!({"add": {"who": "luis@example.com", "role": "viewer"}})).await.unwrap();
        assert!(share(&app, &dana, json!({"costs": {"shown": true}})).await.unwrap_err().contains("decide this"));
        assert!(share(&app, &dana, json!({"remove": {"account": "ann"}})).await.unwrap_err().contains("owner"));
        assert!(share(&app, &dana, json!({"role": {"account": "dana.guest", "role": "viewer"}})).await.unwrap_err().contains("your own access"));

        // The company's own windows show guests as such and leave their roles to this one.
        let (_, accounts) = call(&app, Method::GET, ACCOUNTS, Some(&boss), None).await;
        assert!(accounts.as_array().unwrap().iter().any(|a| a["account_id"] == "dana.guest" && a["guest"] == true));
        let (status, refused) = post(&app, "/api/v1/admin/accounts-preview", &boss, role("grant", "dana.guest", 1, "H1", Some("editor"))).await;
        assert!(status == StatusCode::UNPROCESSABLE_ENTITY && refused.to_string().contains("guest"), "{refused}");
        let (_, seats) = call(&app, Method::GET, "/api/v1/admin/seats", Some(&boss), None).await;
        assert_eq!(seats["viewers"], 1, "guests take no place: {seats}");
        let (_, told) = call(&app, Method::GET, "/api/v1/admin/shares", Some(&boss), None).await;
        assert_eq!(told.as_array().unwrap().len(), 2);
        assert_eq!((told[0]["email"].as_str(), told[0]["name"].as_str(), told[0]["shared_by"].as_str()), (Some("dana@example.com"), Some("Harbour Street"), Some("ann")));

        // It ends at once, on a sign-in that is still open.
        share(&app, &ann, json!({"remove": {"account": "dana.guest"}})).await.unwrap();
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&dana), None).await.0, StatusCode::NOT_FOUND);
        assert!(guest(&store, "dana@example.com", true, None).await.is_err());
    }).await;
    // The same words on a server that keeps to its own team.
    crate::sharing::TEST_OUTSIDE.scope(false, async {
        assert!(share(&app, &ann, json!({"add": {"who": "eve@example.com", "role": "viewer"}})).await.unwrap_err().contains("only with its own team"));
        assert!(guest(&store, "luis@example.com", false, None).await.unwrap_err().contains("its own team"));
    }).await;
    lab.finish().await;
}

#[tokio::test]
async fn a_link_opens_one_project_until_it_is_closed() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c2".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    store.set_profile("H1", "operator", "Editor").await.unwrap();
    let ann = member(&app, &boss, "ann", "editor").await;
    let vera = member(&app, &boss, "vera", "viewer").await;
    let open = |token: String| { let app = app.clone(); async move { call(&app, Method::POST, "/api/v1/session/link", None, Some(json!({"token": token}))).await } };
    crate::sharing::TEST_OUTSIDE.scope(true, async {
        assert_eq!(open("0".repeat(64)).await.0, StatusCode::NOT_FOUND);
        let done = share(&app, &boss, json!({"link": {"role": "commenter"}})).await.unwrap();
        let token = done.sharing.token.clone().unwrap();
        assert_eq!(done.message, "Anyone with the link can look at this project, and comment on it when they sign in.");
        assert!(done.sharing.people.iter().all(|p| !p.account.starts_with("link-")), "the link itself is nobody: {:?}", done.sharing.people);

        // Without signing in: looks, and nothing else.
        let (status, session) = open(token.clone()).await;
        assert_eq!((status, session["project"].as_str()), (StatusCode::OK, Some("H1")), "{session}");
        let visitor = session["token"].as_str().unwrap().to_owned();
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&visitor), None).await.0, StatusCode::OK);
        assert!(!rename(&app, &visitor, "x").await.0.is_success());
        assert!(!post(&app, "/api/v1/projects/H1/discussion", &visitor, json!({"activity_id": "A1000", "body": "hello"})).await.0.is_success());
        assert!(sharing(&app, &visitor).await.people.is_empty(), "nor who is on the team");
        let agents = Request::get("/api/v1/agents").header("host", "127.0.0.1").header("authorization", format!("Bearer {visitor}")).body(Body::empty()).unwrap();
        assert!(app.clone().oneshot(agents).await.unwrap().status().is_client_error(), "nor an app of their own");
        // Two visitors are told apart in the live view, and know nobody's account name.
        let watch = |token: String| { let app = app.clone(); async move {
            let request = Request::get("/api/v1/projects/H1/live").header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap();
            app.oneshot(request).await.unwrap().into_body()
        }};
        use http_body_util::BodyExt;
        let mut boss_sees = watch(boss.clone()).await;
        let _first = watch(visitor.clone()).await;
        let mut second = watch(visitor.clone()).await;
        let line = |bytes: axum::body::Bytes| -> Value { serde_json::from_str(std::str::from_utf8(&bytes).unwrap().strip_prefix("data: ").unwrap().trim()).unwrap() };
        let seen = line(second.frame().await.unwrap().unwrap().into_data().unwrap());
        let people: Vec<(String, String)> = seen["here"]["people"].as_array().unwrap().iter().map(|p| (p["name"].as_str().unwrap().into(), p["account"].as_str().unwrap().into())).collect();
        assert_eq!(people.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["operator", "Guest", "Guest 2"]);
        assert_eq!(people[0].1, "", "{people:?}");
        boss_sees.frame().await.unwrap().unwrap();

        // Signed in: the link's role by name, for the team and for others; a role somebody has already is not lowered.
        let follow = |who: String, token: String| { let app = app.clone(); async move { post(&app, "/api/v1/links/open", &who, json!({"token": token})).await } };
        let opened: Opened = serde_json::from_value(follow(ann.clone(), token.clone()).await.1).unwrap();
        assert_eq!((opened.project.as_str(), opened.role), ("H1", Role::Commenter));
        assert_eq!(serde_json::from_value::<Opened>(follow(boss.clone(), token.clone()).await.1).unwrap().role, Role::Editor);
        assert!(!follow(visitor.clone(), token.clone()).await.0.is_success());
        let dana = guest(&store, "dana@example.com", true, Some(&token)).await.unwrap();
        assert!(sharing(&app, &boss).await.people.iter().any(|p| p.guest && p.by_link && p.role == Role::Commenter && p.name == "Dana Reid"));
        // The link lets people edit now: those who came by it with it, as far as their place allows.
        assert_eq!(share(&app, &boss, json!({"link": {"role": "editor"}})).await.unwrap().sharing.token.as_ref(), Some(&token), "it stays the same link");
        assert_eq!(rename(&app, &dana, "Dig in").await.0, StatusCode::OK);
        assert_eq!(serde_json::from_value::<Opened>(follow(vera.clone(), token.clone()).await.1).unwrap().role, Role::Commenter, "a viewer place comments");
        // Somebody given a role by name keeps it when the link closes.
        share(&app, &boss, json!({"role": {"account": "ann", "role": "viewer"}})).await.unwrap();

        let closed = share(&app, &boss, json!({"link": {"role": null}})).await.unwrap().sharing;
        assert!(closed.link.is_none() && closed.token.is_none());
        assert_eq!(closed.people.iter().map(|p| p.account.as_str()).collect::<Vec<_>>(), ["ann", "operator"]);
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&visitor), None).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&dana), None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(open(token.clone()).await.0, StatusCode::NOT_FOUND);
        let again = share(&app, &boss, json!({"link": {"role": "viewer"}})).await.unwrap().sharing.token.unwrap();
        assert_ne!(again, token, "a link that was closed never works again");
    }).await;
    crate::sharing::TEST_OUTSIDE.scope(false, async {
        let token = sharing(&app, &boss).await.token.unwrap();
        assert!(open(token.clone()).await.1.to_string().contains("Sign in to open this link"), "a server for its own team");
        assert_eq!(post(&app, "/api/v1/links/open", &vera, json!({"token": token})).await.0, StatusCode::OK);
    }).await;
    // A guest who joins the team keeps their projects under their own account.
    crate::sharing::TEST_OUTSIDE.scope(true, async {
        share(&app, &boss, json!({"add": {"who": "luis@example.com", "role": "editor"}})).await.unwrap();
        member(&app, &boss, "luis", "editor").await;
        let mut client = store.pool().get().await.unwrap();
        let tx = client.transaction().await.unwrap();
        crate::sharing::member_signs_in(&tx, "luis", &crate::sharing::Known { email: "Luis@example.com", name: Some("Luis Ortega") }).await.unwrap();
        tx.commit().await.unwrap();
        let people = sharing(&app, &boss).await.people;
        let luis: Vec<_> = people.iter().filter(|p| p.email.as_deref() == Some("luis@example.com")).collect();
        assert!(luis.len() == 1 && luis[0].account == "luis" && !luis[0].guest && luis[0].role == Role::Editor, "{people:?}");
        // The project and everything shared go together.
        let (_, preview) = post(&app, "/api/v1/projects/H1/delete-preview", &boss, json!({"project": "H1"})).await;
        let (status, deleted) = post(&app, "/api/v1/projects/H1/delete", &boss, json!({"request": {"project": "H1"}, "preview_sha256": preview["preview_sha256"]})).await;
        assert_eq!(status, StatusCode::OK, "{deleted}");
        let left: i64 = client.query_one("SELECT (SELECT count(*) FROM sam_project_shares) + (SELECT count(*) FROM sam_project_sharing)", &[]).await.unwrap().get(0);
        assert_eq!(left, 0);
    }).await;
    lab.finish().await;
}

/// A live project saves a change with one request. It says the same as the Preview and the Commit of that change do.
#[tokio::test]
async fn a_change_saved_at_once_is_checked_like_a_reviewed_one() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c3".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    store.set_profile("H1", "operator", "Editor").await.unwrap();
    let vera = member(&app, &boss, "vera", "viewer").await;
    store.set_profile("H1", "vera", "Viewer").await.unwrap();
    let request = |revision: i64, id: &str, name: &str| json!({"expected_revision": revision, "changes": [{"command": "upsert_activity_precise", "previous_id": "A1000", "id": id, "name": name, "wbs": "ROOT", "duration_hours": 16, "activity_type": null}]});
    let now = "/api/v1/projects/H1/activity-network-now";
    let (_, preview) = post(&app, "/api/v1/projects/H1/activity-network-preview", &boss, request(1, "A1000", "Dig in")).await;
    let (status, saved) = post(&app, now, &boss, request(1, "A1000", "Dig in")).await;
    assert_eq!((status, saved["revision"].as_i64()), (StatusCode::OK, Some(2)), "{saved}");
    assert_eq!(saved["state"], preview["project"]["state"], "what would have been shown for review is what is saved");
    assert_eq!(call(&app, Method::GET, "/api/v1/projects/H1", Some(&boss), None).await.1, saved);
    let (status, stale) = post(&app, now, &boss, request(1, "A1000", "Dig out")).await;
    assert_eq!((status, stale["current_revision"].as_i64()), (StatusCode::CONFLICT, Some(2)));
    assert_eq!(post(&app, now, &vera, request(2, "A1000", "Dig out")).await.0, StatusCode::FORBIDDEN);
    // The company's own rule for the length of an ID still holds for a new one.
    let (status, long) = post(&app, now, &boss, request(2, &"A".repeat(121), "Dig out")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{long}");
    let head = call(&app, Method::GET, "/api/v1/projects/H1", Some(&boss), None).await.1;
    assert_eq!(head["revision"], 2, "nothing of the refused ones was saved");
    // Rows pasted from a table: one change, one version, with the dates they get.
    let rows = |revision: i64, before: &str| json!({"expected_revision": revision, "schedule": true, "changes": [{"command": "add_activities", "wbs": "ROOT", "rows": [
        {"id": "P1", "name": "Pour", "duration_hours": 8, "predecessors": [{"id": before}]},
        {"id": "P2", "name": "Handed over", "duration_hours": 0, "activity_type": "finish_milestone", "predecessors": [{"id": "P1", "relationship_type": "FS", "lag_hours": 8}]}]}]});
    assert_eq!(post(&app, now, &vera, rows(2, "A1000")).await.0, StatusCode::FORBIDDEN);
    let (status, refused) = post(&app, now, &boss, rows(2, "NOBODY")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let (status, saved) = post(&app, now, &boss, rows(2, "A1000")).await;
    assert_eq!((status, saved["revision"].as_i64()), (StatusCode::OK, Some(3)), "{saved}");
    let state: sam_domain::workspace::ProjectState = serde_json::from_value(saved["state"].clone()).unwrap();
    assert!(state.document.input.activities.iter().any(|a| a.id == "P2") && state.document.input.relationships.len() >= 2);
    assert!(state.calculation.unwrap().activities.iter().any(|a| a.key.activity == "P2" && a.values.contains_key("early_start_date")));
    lab.finish().await;
}

/// People who have a project open together are answered from one copy of it (open_answers.rs). It is always what a server that
/// keeps nothing answers, for each of them, and only as long as they may open the project.
#[tokio::test]
async fn an_open_project_is_read_once_for_everybody_in_it() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    // The same database, and nobody ever has a project open here: every answer is read from the database.
    let plain = crate::api::router(lab.store());
    let boss = "c4".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    harbour(&store).await;
    store.set_profile("H1", "operator", "Editor").await.unwrap();
    let vera = member(&app, &boss, "vera", "viewer").await;
    store.set_profile("H1", "vera", "Viewer").await.unwrap();
    let kept = || async { store.answers.turn(&store.live, "H1").await.and_then(|turn| turn.answer().map(|answer| answer.revision)) };
    let project = "/api/v1/projects/H1";
    let everybody_sees_the_same = |step: &'static str| { let (app, plain, tokens) = (app.clone(), plain.clone(), [boss.clone(), vera.clone()]); async move {
        for token in tokens {
            let first = call(&app, Method::GET, project, Some(&token), None).await;
            assert_eq!(first.0, StatusCode::OK, "{step}: {}", first.1);
            for again in [&plain, &app] { assert_eq!(call(again, Method::GET, project, Some(&token), None).await, first, "{step}"); }
        }
    } };
    let open = |token: String| { let app = app.clone(); async move {
        app.oneshot(Request::get("/api/v1/projects/H1/live").header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap()).await.unwrap()
    } };
    let alone = open(boss.clone()).await;
    everybody_sees_the_same("one person").await;
    assert!(store.answers.turn(&store.live, "H1").await.is_none(), "nothing is kept for one person");
    let second = open(vera.clone()).await;
    assert_eq!(kept().await, None);
    everybody_sees_the_same("two people").await;
    assert_eq!(kept().await, Some(1));
    let request = |revision: i64, name: &str, hours: i64, schedule: bool| json!({"expected_revision": revision, "schedule": schedule, "changes": [
        {"command": "upsert_activity_precise", "previous_id": "A1000", "id": "A1000", "name": name, "wbs": "ROOT", "duration_hours": hours, "activity_type": null}]});
    // Each kind of save leaves its own answer: with new dates, without dates, and a new name that keeps none.
    for (revision, name, hours, schedule) in [(1, "Dig", 16, true), (2, "Dig", 24, false), (3, "Dig in", 24, true), (4, "Dig out", 24, false)] {
        let (status, saved) = post(&app, "/api/v1/projects/H1/activity-network-now", &boss, request(revision, name, hours, schedule)).await;
        assert_eq!((status, saved["revision"].as_i64()), (StatusCode::OK, Some(revision + 1)), "{saved}");
        assert_eq!(saved["state"]["calculation"].is_object(), schedule || revision == 4, "{saved}");
        everybody_sees_the_same("after a save").await;
        assert_eq!(kept().await, Some(revision + 1));
    }
    // Saved by another way in, so this server has not seen it: the old answer is not given again.
    let (status, saved) = post(&plain, "/api/v1/projects/H1/activity-network-now", &boss, request(5, "Dig on", 8, true)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(kept().await, Some(5));
    everybody_sees_the_same("saved elsewhere").await;
    assert_eq!(kept().await, Some(6));
    // Another project under the same ID and with as many versions is another project.
    store.pool().get().await.unwrap().execute("UPDATE sam_project_revisions SET saved_at = saved_at + interval '1 microsecond', state_payload = convert_to(replace(convert_from(state_payload, 'UTF8'), 'Dig on', 'Fill in'), 'UTF8') WHERE revision = 6", &[]).await.unwrap();
    assert!(call(&app, Method::GET, project, Some(&boss), None).await.1.to_string().contains("Fill in"));
    everybody_sees_the_same("another project").await;
    // Whoever loses the project does not get the kept answer either.
    store.pool().get().await.unwrap().execute("DELETE FROM sam_project_memberships WHERE account_id = 'vera'", &[]).await.unwrap();
    assert_eq!(call(&app, Method::GET, project, Some(&vera), None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::GET, project, None, None).await.0, StatusCode::UNAUTHORIZED);
    drop((alone, second));
    assert!(store.answers.turn(&store.live, "H1").await.is_none(), "and it is gone when they leave");
    lab.finish().await;
}
