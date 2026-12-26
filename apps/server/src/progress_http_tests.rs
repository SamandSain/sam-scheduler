//! Progress by phone over the real routes and a database: who may ask, what the link shows, and what comes back.
use super::*;
use sam_commands::{lan::ProgressLinks, progress_sheet::phone::Sent};

const LINKS: &str = "/api/v1/projects/SITE/progress-links";

async fn links(app: &Router, token: &str) -> Result<ProgressLinks, StatusCode> {
    let (status, value) = call(app, Method::GET, LINKS, Some(token), None).await;
    if status == StatusCode::OK { Ok(serde_json::from_value(value).unwrap()) } else { Err(status) }
}

async fn change(app: &Router, token: &str, what: Value) -> Result<ProgressLinks, String> {
    let (status, value) = post(app, LINKS, token, what).await;
    if status == StatusCode::OK { Ok(serde_json::from_value(value).unwrap()) } else { Err(value["message"].as_str().unwrap_or_default().to_owned()) }
}

/// Without any sign-in, as a phone asks.
async fn phone(app: &Router, method: Method, path: &str, body: Option<Value>) -> (StatusCode, String, axum::http::HeaderMap) {
    let request = Request::builder().method(method).uri(path).header(header::CONTENT_TYPE, "application/json").body(body.map_or_else(Body::empty, |b| Body::from(b.to_string()))).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, String::from_utf8(to_bytes(response.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap(), headers)
}

#[tokio::test]
async fn the_site_answers_with_a_link_and_a_planner_takes_it() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    let mut s = sam_commands::Session::new(sam_commands::new_document("SITE", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name) in [("A1000", "Excavate foundations"), ("A1010", "Form footings")] {
        s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": name, "wbs": "ROOT", "duration_hours": 24})).unwrap()).unwrap();
    }
    s.schedule().unwrap();
    let mut state = s.state().clone();
    state.document.activity_expenses = vec![json!({"kind": "sam_activity_expense_v1", "id": "X1", "activity_id": "A1000", "name": "SECRET CRANE", "vendor": "", "planned_units": "1",
        "price_per_unit": {"amount": "987654", "currency": "CAD"}, "actual_cost": {"amount": "0", "currency": "CAD"}, "remaining_cost": {"amount": "987654", "currency": "CAD"}})];
    store.seed(state).await.unwrap();
    crate::team_access::TEST_ON.scope(true, async {
        crate::team_access::apply(&store).await.unwrap();
        let account = async |name: &str, seat: &str| {
            let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("create", name, 0, Some(seat))).await;
            post(&app, ACCOUNTS, &boss, approval(&preview)).await.1["token"].as_str().unwrap().to_owned()
        };
        let (dana, vera) = (account("dana", "editor").await, account("vera", "viewer").await);
        let all = json!({"kind": "all_unfinished"});
        let ask = |person: &str| json!({"ask": {"person": person, "activities": all.clone()}});

        // Only somebody who may change the schedule asks, and names whom.
        assert_eq!(links(&app, &vera).await.unwrap_err(), StatusCode::FORBIDDEN);
        assert!(change(&app, &vera, ask("Marco")).await.is_err() && change(&app, &dana, ask("  ")).await.is_err());
        let made = change(&app, &dana, ask("Marco")).await.unwrap();
        let link = made.links[0].clone();
        assert_eq!((made.made, link.activities, link.answers, link.taken), (Some(1), 2, 0, false));
        let token = link.token.unwrap();

        // The page is the same for every link and loads nothing from elsewhere; the list has names and days, no money.
        let (status, html, headers) = phone(&app, Method::GET, &format!("/p/{token}"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("How much is left?") && !html.contains("Harbour") && !html.contains("SAM_NONCE") && !html.contains("SAM_WORDS"));
        let policy = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(policy.starts_with("default-src 'none'") && policy.contains("connect-src 'self'") && !policy.contains("unsafe"), "{policy}");
        let (status, text, headers) = phone(&app, Method::GET, &format!("/p/{token}/list"), None).await;
        assert_eq!((status, headers["x-robots-tag"].to_str().unwrap()), (StatusCode::OK, "noindex"));
        assert!(text.contains("Excavate foundations") && text.contains("\"person\":\"Marco\"") && !text.contains("SECRET") && !text.contains("987654") && !text.contains("OTHER"), "{text}");

        // Answers are kept and change nothing in the project.
        let send = async |body: Value| phone(&app, Method::POST, &format!("/p/{token}"), Some(body)).await;
        let tapped = json!([{"activity": "A1000", "started": "2027-01-04", "finished": "2027-01-06"}, {"activity": "A1010", "started": "2027-01-07", "left": 1.5, "note": "Ties are late"}]);
        assert_eq!(send(json!({"answers": tapped})).await.0, StatusCode::NO_CONTENT);
        for bad in [json!({"answers": []}), json!({"answers": [{"activity": "B9", "started": "2027-01-04"}]}), json!({"answers": tapped, "project": "OTHER"}), json!([1])] { assert_eq!(send(bad.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{bad}"); }
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/SITE", Some(&dana), None).await.1["revision"], json!(1), "nothing changed");
        let now = links(&app, &dana).await.unwrap().links[0].clone();
        assert!(now.answered.is_some() && now.answers == 2 && !now.taken);
        let (status, sent) = call(&app, Method::GET, &format!("{LINKS}/1"), Some(&dana), None).await;
        assert_eq!(status, StatusCode::OK, "{sent}");
        let sent: Sent = serde_json::from_value(sent).unwrap();
        assert_eq!((sent.from.as_str(), sent.answers.len(), sent.answers[1].left), ("Marco", 2, Some(1.5)));
        assert_eq!(call(&app, Method::GET, &format!("{LINKS}/1"), Some(&vera), None).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, Method::GET, "/api/v1/projects/OTHER/progress-links/1", Some(&boss), None).await.0, StatusCode::UNPROCESSABLE_ENTITY, "asked under another project");

        // Until a planner takes them, the phone shows them again; then it begins anew, with the same link.
        assert!(phone(&app, Method::GET, &format!("/p/{token}/list"), None).await.1.contains("Ties are late"));
        assert!(change(&app, &dana, json!({"taken": {"id": 1}})).await.unwrap().links[0].taken);
        // What was taken is not asked again: one is done, the other has started.
        let (_, text, _) = phone(&app, Method::GET, &format!("/p/{token}/list"), None).await;
        assert!(!text.contains("Ties are late") && !text.contains("Excavate foundations") && text.contains("\"started\":\"2027-01-07\"") && text.contains("\"left\":1.5"), "{text}");
        assert_eq!(send(json!({"answers": [{"activity": "A1010", "finished": "2027-01-08", "started": "2027-01-07"}]})).await.0, StatusCode::NO_CONTENT);
        assert!(!links(&app, &dana).await.unwrap().links[0].taken, "new answers wait again");
        // A page that was open all the while still sends what it has.
        assert_eq!(send(json!({"answers": tapped})).await.0, StatusCode::NO_CONTENT);
        assert_eq!(send(json!({"answers": [{"activity": "A1010", "finished": "2027-01-08"}]})).await.0, StatusCode::NO_CONTENT);
        change(&app, &dana, json!({"taken": {"id": 1}})).await.unwrap();
        assert!(phone(&app, Method::GET, &format!("/p/{token}/list"), None).await.1.contains("\"tasks\":[]"), "everything is done");

        // Stopped, ended, or never there: the same answer, and nobody learns which.
        change(&app, &dana, json!({"stop": {"id": 1}})).await.unwrap();
        change(&app, &dana, ask("Rita")).await.unwrap();
        let late = links(&app, &dana).await.unwrap().links[0].token.clone().unwrap();
        store.pool().get().await.unwrap().execute("UPDATE sam_progress_links SET ends_at = statement_timestamp() - interval '1 minute' WHERE person = 'Rita'", &[]).await.unwrap();
        let answers: Vec<String> = futures_answers(&app, &[&token, &late, &"ab".repeat(32), "short", &"AB".repeat(32)]).await;
        assert!(answers.iter().all(|a| a == &answers[0] && a.starts_with("404")), "{answers:?}");
        // Somebody who tries links one after the other is stopped, and the planner's own calls go on.
        let mut last = StatusCode::OK;
        for _ in 0..240 { last = phone(&app, Method::GET, "/p/none/list", None).await.0; }
        assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(links(&app, &dana).await.unwrap().links.iter().map(|l| (l.person.as_str(), l.token.is_some())).collect::<Vec<_>>(), [("Rita", false), ("Marco", false)], "what was answered stays to be looked at");
    }).await;
    lab.finish().await;
}

async fn futures_answers(app: &Router, tokens: &[&str]) -> Vec<String> {
    let mut all = Vec::new();
    for token in tokens { let (status, text, _) = phone(app, Method::GET, &format!("/p/{token}/list"), None).await; all.push(format!("{} {text}", status.as_u16())); }
    all
}
