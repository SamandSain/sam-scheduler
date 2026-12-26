//! The company's home over the real routes and a database: who sees which projects, how a finish moved, and which site may ask.
use super::*;

async fn home(app: &Router, token: &str) -> Value {
    for _ in 0..20 {
        let (status, value) = call(app, Method::GET, "/api/v1/home", Some(token), None).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        if value["more"] == json!(false) { return value; }
    }
    panic!("the home was never finished");
}

fn found_in(home: &Value) -> Value { home["projects"].as_array().unwrap().iter().find(|p| p["id"] == "SITE").unwrap()["found"].clone() }

async fn save(app: &Router, token: &str, revision: i64, changes: Value, schedule: bool) {
    let request = json!({"expected_revision": revision, "schedule": schedule, "changes": changes});
    let (status, preview) = post(app, "/api/v1/projects/SITE/activity-network-preview", token, request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let (status, saved) = post(app, "/api/v1/projects/SITE/activity-network", token, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
}

#[tokio::test]
async fn a_director_sees_every_project_they_may_open_and_how_its_finish_moved() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    let mut s = sam_commands::Session::new(sam_commands::new_document("SITE", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name) in [("A1000", "Excavate foundations"), ("A1010", "Form footings")] { s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": name, "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap(); }
    s.execute(serde_json::from_value(json!({"command": "link", "predecessor": "A1000", "successor": "A1010"})).unwrap()).unwrap();
    s.schedule().unwrap();
    store.seed(s.state().clone()).await.unwrap();
    crate::team_access::TEST_ON.scope(true, async {
        crate::team_access::apply(&store).await.unwrap();
        let account = async |name: &str, seat: &str| {
            let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("create", name, 0, Some(seat))).await;
            post(&app, ACCOUNTS, &boss, approval(&preview)).await.1["token"].as_str().unwrap().to_owned()
        };
        let (dana, vera) = (account("dana", "editor").await, account("vera", "viewer").await);
        // The version of five weeks ago; then ten more days on the first activity, scheduled, and an edit that is not scheduled yet.
        let client = store.pool().get().await.unwrap();
        client.execute("UPDATE sam_project_revisions SET saved_at = statement_timestamp() - interval '35 days' WHERE project_id = 'SITE'", &[]).await.unwrap();
        save(&app, &dana, 1, json!([{"command": "upsert_activity_precise", "previous_id": "A1000", "id": "A1000", "name": "Excavate foundations", "wbs": "ROOT", "duration_hours": 120}]), true).await;
        save(&app, &dana, 2, json!([{"command": "upsert_activity_precise", "previous_id": "A1010", "id": "A1010", "name": "Form and tie footings", "wbs": "ROOT", "duration_hours": 48}]), false).await;

        let seen = home(&app, &vera).await;
        let site = seen["projects"].as_array().unwrap().iter().find(|p| p["id"] == "SITE").unwrap().clone();
        assert_eq!((site["name"].as_str(), site["revision"].as_i64(), site["edit"].as_bool()), (Some("Harbour Street"), Some(3), Some(false)));
        // Not scheduled since the last edit: the finish is the last one everybody knew.
        assert_eq!((site["facts"]["finish"].as_str(), site["moved"].as_i64()), (Some("2027-01-29"), Some(14)), "{site}");
        assert_eq!(site["weeks"].as_array().unwrap().iter().map(|w| w["finish"].as_str().unwrap()).collect::<Vec<_>>(), ["2027-01-15", "2027-01-29"]);
        assert_eq!(site["facts"]["activities"], json!(2));
        assert!(seen.to_string().find("cost").is_none());
        // Kept: a second look works nothing out, and a kept line of an older kind is worked out again.
        let kept: i64 = client.query_one("SELECT count(*) FROM sam_project_facts WHERE project_id = 'SITE'", &[]).await.unwrap().get(0);
        assert_eq!(kept, 2);
        client.execute("UPDATE sam_project_facts SET facts = jsonb_set(facts, '{finish}', '\"2031-01-01\"')", &[]).await.unwrap();
        assert!(home(&app, &vera).await.to_string().contains("2031-01-01"));
        client.execute("UPDATE sam_project_facts SET format = 0", &[]).await.unwrap();
        assert!(!home(&app, &vera).await.to_string().contains("2031-01-01"));

        let (status, trend) = call(&app, Method::GET, "/api/v1/projects/SITE/trend", Some(&vera), None).await;
        assert_eq!(status, StatusCode::OK, "{trend}");
        assert_eq!(trend["steps"].as_array().unwrap().iter().map(|s| (s["revision"].as_i64().unwrap(), s["finish"].as_str().unwrap())).collect::<Vec<_>>(), [(1, "2027-01-15"), (2, "2027-01-29")]);
        assert_eq!((trend["steps"][1]["by"].as_str(), trend["versions"].as_i64()), (Some("dana"), Some(3)));

        // Somebody without the project sees nothing of it, by neither way.
        client.execute("DELETE FROM sam_project_memberships WHERE account_id = 'vera' AND project_id = 'SITE'", &[]).await.unwrap();
        let without = home(&app, &vera).await;
        assert!(!without.to_string().contains("Harbour"), "{without}");
        assert!(call(&app, Method::GET, "/api/v1/projects/SITE/trend", Some(&vera), None).await.0.is_client_error());
        assert_eq!(call(&app, Method::GET, "/api/v1/home", None, None).await.0, StatusCode::UNAUTHORIZED);
    }).await;
    lab.finish().await;
}

/// A link taken away is on the home at once and in the next night's answer, for whoever did it and whoever leads the group.
#[tokio::test]
async fn a_director_and_the_night_hear_of_a_broken_link() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    let mut s = sam_commands::Session::new(sam_commands::new_document("SITE", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    for id in ["A1000", "A1010", "A1020", "A1030"] { s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": format!("Work {id}"), "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap(); }
    for (a, b) in [("A1000", "A1010"), ("A1010", "A1020"), ("A1020", "A1030")] { s.execute(serde_json::from_value(json!({"command": "link", "predecessor": a, "successor": b})).unwrap()).unwrap(); }
    s.schedule().unwrap();
    store.seed(s.state().clone()).await.unwrap();
    crate::team_access::TEST_ON.scope(true, async {
        crate::team_access::apply(&store).await.unwrap();
        let account = async |name: &str| {
            let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("create", name, 0, Some("editor"))).await;
            post(&app, ACCOUNTS, &boss, approval(&preview)).await.1["token"].as_str().unwrap().to_owned()
        };
        let (dana, _grace, _other) = (account("dana").await, account("grace").await, account("other").await);
        for change in [json!({"do": "add_group", "name": "Buildings", "inside": null}), json!({"do": "add_group", "name": "Toronto", "inside": "BUILDINGS"}), json!({"do": "person", "account": "grace", "group": "BUILDINGS", "role": "lead"}), json!({"do": "project", "project": "SITE", "group": "TORONTO"})] {
            let (status, value) = post(&app, "/api/v1/organization", &boss, change).await;
            assert_eq!(status, StatusCode::OK, "{value}");
        }
        let client = store.pool().get().await.unwrap();
        client.execute("UPDATE sam_project_revisions SET saved_at = statement_timestamp() - interval '40 days'", &[]).await.unwrap();
        assert_eq!(found_in(&home(&app, &dana).await), json!([]));
        save(&app, &dana, 2, json!([{"command": "unlink", "predecessor": "A1010", "successor": "A1020"}]), true).await;
        let found = json!([{"check": "logic", "number": 1, "total": 2, "items": [{"id": "A1010", "name": "Work A1010"}, {"id": "A1020", "name": "Work A1020"}]}]);
        assert_eq!(found_in(&home(&app, &dana).await), found);

        client.execute("UPDATE sam_project_revisions SET saved_at = statement_timestamp() - interval '1 day' WHERE revision = 3", &[]).await.unwrap();
        let today: String = client.query_one("SELECT to_char(statement_timestamp() AT TIME ZONE 'America/Toronto', 'YYYY-MM-DD')", &[]).await.unwrap().get(0);
        let night = async |token: &str| call(&app, Method::GET, &format!("/api/v1/admin/night?today={today}&zone=America/Toronto"), Some(token), None).await;
        let (status, told) = night(&boss).await;
        assert_eq!(status, StatusCode::OK, "{told}");
        assert_eq!((told[0]["name"].as_str(), &told[0]["by"], &told[0]["found"]), (Some("Harbour Street"), &json!(["dana"]), &found), "{told}");
        assert_eq!(told[0]["people"].as_array().unwrap().iter().map(|p| p["account"].as_str().unwrap()).collect::<Vec<_>>(), ["dana", "grace"]);
        assert!(night(&dana).await.0.is_client_error(), "only the service account that runs the server asks");
        // Marked as deliberate in Schedule Health: not a fault, on neither side.
        let mark = |activity: &str| json!({"check": 1, "subject": {"kind": "activity", "activity": activity}, "reason": "Meant", "by": "dana", "at": "2027-01-04 08:00"});
        client.execute("INSERT INTO sam_shared_records (project_id, kind, name, revision, updated_by, body) VALUES ('SITE', 'health-marks', 'marks', 1, 'dana', $1)", &[&json!({"version": 1, "project": "SITE", "marks": [mark("A1010"), mark("A1020")]})]).await.unwrap();
        assert_eq!(found_in(&home(&app, &dana).await), json!([]));
        assert_eq!(night(&boss).await.1, json!([]));
    }).await;
    lab.finish().await;
}

/// Only the cloud's own site may ask from another address, and only for these answers.
#[tokio::test]
async fn only_the_cloud_site_may_ask_from_outside() {
    let inner = Router::new().fallback(|| async { "answer" });
    let app = |site: Option<&str>| { let site = site.map(str::to_owned); inner.clone().layer(axum::middleware::from_fn(move |request, next| crate::company_home::from_the_site(site.clone(), request, next))) };
    let ask = async |site: Option<&str>, method: Method, path: &str, origin: &str| {
        let response = app(site).oneshot(Request::builder().method(method).uri(path).header(header::ORIGIN, origin).body(Body::empty()).unwrap()).await.unwrap();
        (response.status(), response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).map(|v| v.to_str().unwrap().to_owned()))
    };
    const SITE: &str = "https://cloud.example";
    for path in ["/api/v1/home", "/api/v1/now", "/api/v1/updates", "/api/v1/organization", "/api/v1/projects/SITE/trend", "/api/v1/projects/SITE/revisions/4", "/api/v1/session/cloud-login"] {
        assert_eq!(ask(Some(SITE), Method::OPTIONS, path, SITE).await, (StatusCode::NO_CONTENT, Some(SITE.into())), "{path}");
        assert_eq!(ask(Some(SITE), Method::GET, path, SITE).await.1.as_deref(), Some(SITE), "{path}");
        for (site, origin) in [(Some(SITE), "https://evil.example"), (Some(SITE), "https://cloud.example.evil.example"), (Some(SITE), "null"), (None, SITE)] { assert_eq!(ask(site, Method::GET, path, origin).await.1, None, "{path} {origin}"); }
    }
    for path in ["/api/v1/projects", "/api/v1/projects/SITE", "/api/v1/projects/a/b/trend", "/api/v1/projects/SITE/revisions", "/api/v1/projects/SITE/revisions/4/restore", "/api/v1/admin/accounts", "/api/v1/homes"] { assert_eq!(ask(Some(SITE), Method::GET, path, SITE).await.1, None, "{path}"); }
}
