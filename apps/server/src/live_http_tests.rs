//! Live projects over the real routes and a database: signing in, a save, and access that is taken away.
use super::*;
use http_body_util::BodyExt;
use sam_domain::live::{Event, Place};

struct Watching(axum::body::Body);
impl Watching {
    /// The next line that is not a heartbeat, or None when the server ended the connection.
    async fn next(&mut self) -> Option<Event> {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(5), self.0.frame()).await.expect("a line within 5 seconds")?;
        let text = String::from_utf8(frame.unwrap().into_data().unwrap().to_vec()).unwrap();
        Some(serde_json::from_str(text.strip_prefix("data: ").unwrap().trim()).unwrap())
    }
}

async fn watch(app: &Router, token: &str, project: &str) -> Result<Watching, StatusCode> {
    let request = axum::http::Request::get(format!("/api/v1/projects/{project}/live")).header("authorization", format!("Bearer {token}")).body(axum::body::Body::empty()).unwrap();
    let response = tower::ServiceExt::oneshot(app.clone(), request).await.unwrap();
    if response.status() != StatusCode::OK { return Err(response.status()); }
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    Ok(Watching(response.into_body()))
}

/// The answer to a move has no body, so it is not read with `call`.
async fn move_to(app: &Router, token: &str, id: u64, place: &Place) -> StatusCode {
    let request = axum::http::Request::post("/api/v1/projects/L1/live").header("authorization", format!("Bearer {token}")).header("content-type", "application/json")
.body(axum::body::Body::from(json!({"id": id, "place": place}).to_string())).unwrap();
    let response = tower::ServiceExt::oneshot(app.clone(), request).await.unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    response.status()
}

#[tokio::test]
async fn two_people_see_each_other_a_save_and_the_end_of_access() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "a7".repeat(32);
    bootstrap(&store, "operator", &token, true).await;
    let mut project = sam_commands::Session::new(sam_commands::new_document("L1", "Live", "2027-01-04 08:00").unwrap()).unwrap();
    project.allow_direct_family_editing();
    project.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Steel", "wbs": "ROOT", "duration_hours": 8})).unwrap()).unwrap();
    store.seed(project.state().clone()).await.unwrap();
    // An administrator opens no project by that alone: this one gets the Editor role like anybody else.
    let (_, accounts) = call(&app, Method::GET, ACCOUNTS, Some(&token), None).await;
    let revision = accounts.as_array().unwrap().iter().find(|a| a["account_id"] == "operator").unwrap()["revision"].as_i64().unwrap();
    assert_eq!(watch(&app, &token, "L1").await.err(), Some(StatusCode::NOT_FOUND));
    change(&app, &token, role("grant", "operator", revision, "L1", Some("editor"))).await;
    let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &token, account_with("create", "vera", 0, Some("viewer"))).await;
    let (_, made) = post(&app, ACCOUNTS, &token, approval(&preview)).await;
    let vera = made["token"].as_str().unwrap().to_string();
    assert_eq!(watch(&app, &vera, "L1").await.err(), Some(StatusCode::NOT_FOUND), "no role, no live view, and no hint that it exists");
    assert_eq!(watch(&app, &"00".repeat(32), "L1").await.err(), Some(StatusCode::UNAUTHORIZED));
    change(&app, &token, role("grant", "vera", 1, "L1", Some("viewer"))).await;

    let mut boss_sees = watch(&app, &token, "L1").await.unwrap();
    let Some(Event::Here { you: boss, revision, .. }) = boss_sees.next().await else { panic!() };
    let mut vera_sees = watch(&app, &vera, "L1").await.unwrap();
    let Some(Event::Here { you, people, .. }) = vera_sees.next().await else { panic!() };
    assert_eq!(people.len(), 2);
    assert!(people.iter().any(|p| p.id == you && !p.can_edit) && people.iter().any(|p| p.id == boss && p.can_edit));
    assert!(matches!(boss_sees.next().await, Some(Event::Here { people, .. }) if people.len() == 2));

    let at = Place { page: "activities".into(), activity: Some("A1000".into()), ..Default::default() };
    assert_eq!(move_to(&app, &token, boss, &at).await, StatusCode::NO_CONTENT);
    assert_eq!(vera_sees.next().await, Some(Event::Moved { id: boss, place: at.clone() }));
    assert_eq!(move_to(&app, &vera, boss, &at).await, StatusCode::NOT_FOUND, "vera cannot move the boss");

    // A save through an ordinary route is told without that route knowing of live projects.
    let request = json!({"expected_revision": revision, "edit": null, "data_date": "2027-01-11 08:00"});
    let (status, preview) = post(&app, "/api/v1/projects/L1/schedule-preview", &token, request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let (status, saved) = post(&app, "/api/v1/projects/L1/schedule", &token, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    // The company's home says the same of every project at once (right_now.rs): who is where, and what was saved today.
    let (status, now) = call(&app, Method::GET, "/api/v1/now?zone=America/Toronto", Some(&vera), None).await;
    assert_eq!(status, StatusCode::OK, "{now}");
    assert_eq!(now["people"].as_array().unwrap().iter().find(|p| p["name"] == "operator").unwrap(), &json!({"project": "L1", "name": "operator", "edit": true, "page": "activities", "activity": "A1000"}));
    assert_eq!((now["today"][0]["name"].as_str(), now["today"][0]["from"].as_i64(), now["today"][0]["to"].as_i64()), (Some("operator"), Some(revision), Some(revision + 1)), "{now}");
    assert_eq!(call(&app, Method::GET, "/api/v1/now?zone=Nowhere", Some(&vera), None).await.0, StatusCode::UNPROCESSABLE_ENTITY);

    for sees in [&mut boss_sees, &mut vera_sees] {
        let Some(Event::Changed(change)) = sees.next().await else { panic!() };
        assert_eq!(change.revision, revision + 1);
        assert!(change.account.is_some());
    }

    // The boss takes that change back; vera, who did not make it and may not edit, cannot.
    let undo = "/api/v1/projects/L1/undo";
    let (status, refused) = post(&app, undo, &vera, json!({"revision": revision + 1})).await;
    assert_ne!(status, StatusCode::OK, "{refused}");
    let (status, undone) = post(&app, undo, &token, json!({"revision": revision + 1})).await;
    assert_eq!((status, undone["changed"].as_bool(), undone["kept"].as_u64()), (StatusCode::OK, Some(true), Some(0)), "{undone}");
    assert_eq!(undone["project"]["revision"], revision + 2);
    let (status, _) = post(&app, undo, &token, json!({"revision": revision})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "the first version is nobody's change");
    for sees in [&mut boss_sees, &mut vera_sees] { assert!(matches!(sees.next().await, Some(Event::Changed(change)) if change.revision == revision + 2)); }

    // A comment and a new owner are told at once too; who wrote it knows already.
    let (status, posted) = post(&app, "/api/v1/projects/L1/discussion", &token, json!({"activity_id": "A1000", "body": "The steel is late."})).await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert!(matches!(vera_sees.next().await, Some(Event::Talked(talk)) if talk.activity == "A1000" && talk.name.as_deref() == Some("operator") && !talk.you));
    assert!(matches!(boss_sees.next().await, Some(Event::Talked(talk)) if talk.you));
    let (status, owned) = post(&app, "/api/v1/projects/L1/activity-owner", &token, json!({"activity_id": "A1000", "owner": "operator", "expected_owner": null})).await;
    assert_eq!(status, StatusCode::OK, "{owned}");
    for sees in [&mut vera_sees, &mut boss_sees] { assert!(matches!(sees.next().await, Some(Event::Talked(talk)) if talk.name.is_none())); }

    // The role is taken away while the project is open.
    change(&app, &token, role("remove-grant", "vera", 2, "L1", None)).await;
    store.live_access().await.unwrap();
    assert!(matches!(vera_sees.next().await, Some(Event::Ended { .. })));
    assert_eq!(vera_sees.next().await, None);
    assert!(matches!(boss_sees.next().await, Some(Event::Here { people, .. }) if people.len() == 1));
    drop(boss_sees);
    assert!(!store.live.busy(), "a closed connection leaves the project");
    lab.finish().await;
}
