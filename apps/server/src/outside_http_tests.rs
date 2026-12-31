use super::*;

async fn open(app: &Router, path: &str) -> (StatusCode, String, axum::http::HeaderMap) {
    let response = app.clone().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, String::from_utf8(to_bytes(response.into_body(), 8 << 20).await.unwrap().to_vec()).unwrap(), headers)
}

#[tokio::test]
async fn an_owner_and_a_spreadsheet_see_dates_and_nothing_else_until_the_link_is_taken_back() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    let mut s = sam_commands::Session::new(sam_commands::new_document("SITE", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    for command in [json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Excavate", "wbs": "ROOT", "duration_hours": 40}), json!({"command": "upsert_typed_activity", "previous_id": null, "id": "M1", "name": "Roof closed", "wbs": "ROOT", "duration_hours": 0, "activity_type": "finish_milestone"}),
        json!({"command": "link", "predecessor": "A1000", "successor": "M1"})] { s.execute(serde_json::from_value(command).unwrap()).unwrap(); }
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
        const LINK: &str = "/api/v1/projects/SITE/owner-link";
        assert!(post(&app, LINK, &vera, json!({"do": "make", "approved_only": false})).await.0.is_client_error(), "only somebody who may change the schedule");
        let (status, made) = post(&app, LINK, &dana, json!({"do": "make", "approved_only": false})).await;
        assert_eq!(status, StatusCode::OK, "{made}");
        let token = made["token"].as_str().unwrap().to_owned();
        let (status, html, headers) = open(&app, &format!("/o/{token}")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap().starts_with("default-src 'none'") && !html.contains("SAM_NONCE") && !html.contains("Harbour"));
        // Its last line leads to SAM, and tells nobody which page the reader came from.
        assert!(html.contains("rel=\"noopener noreferrer\"") && html.contains("Made in SAM</a>"));
        let show = async || open(&app, &format!("/o/{token}/show")).await;
        let (status, text, _) = show().await;
        let seen: Value = serde_json::from_str(&text).unwrap();
        assert_eq!((status, seen["project"].as_str(), seen["finish"].as_str(), seen["milestones"].clone()), (StatusCode::OK, Some("Harbour Street"), Some("2027-01-08"), json!([{"id": "M1", "name": "Roof closed", "date": "2027-01-08", "done": false}])), "{text}");
        assert!(!text.contains("CRANE") && !text.contains("987654"));

        // Twenty people open it while another project is worked out: they wait, and the connections stay free for whoever works here.
        let turn = crate::company_home::ONE_AT_A_TIME.acquire().await.unwrap();
        let many: Vec<_> = (0..20).map(|_| { let (app, path) = (app.clone(), format!("/o/{token}/show")); tokio::spawn(async move { open(&app, &path).await.0 }) }).collect();
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let pool = store.pool().status();
        assert!(pool.size - pool.available <= 2, "{pool:?}");
        assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(&dana), None).await.0, StatusCode::OK);
        drop(turn);
        for one in many { assert_eq!(one.await.unwrap(), StatusCode::OK); }

        // Only what was approved: nothing before the first approval, then that version, on the same link.
        let (_, again) = post(&app, LINK, &dana, json!({"do": "make", "approved_only": true})).await;
        assert_eq!((again["token"].as_str(), again["approved_only"].as_bool()), (Some(token.as_str()), Some(true)));
        let (status, text, _) = show().await;
        assert!(status.is_client_error() && text.contains("next approved update"), "{text}");
        for change in [json!({"do": "send", "project": "SITE", "revision": 1}), json!({"do": "approve", "project": "SITE", "number": 1})] {
            let who = if change["do"] == "send" { &dana } else { &boss };
            // The administrator opens it like the rest of the team.
            let (status, value) = post(&app, "/api/v1/updates", who, change).await;
            assert_eq!(status, StatusCode::OK, "{value}");
        }
        assert!(show().await.1.contains("\"update\":1"));
        assert_eq!(post(&app, LINK, &dana, json!({"do": "stop"})).await.1["token"], Value::Null);
        assert_eq!(show().await.0, StatusCode::NOT_FOUND);

        // Tables for a spreadsheet, with the maker's projects.
        const TABLES: &str = "/api/v1/table-link";
        assert_eq!(call(&app, Method::GET, TABLES, Some(&vera), None).await.1, json!({}));
        let token = post(&app, TABLES, &vera, json!({"do": "make"})).await.1["token"].as_str().unwrap().to_owned();
        let table = async |name: &str| open(&app, &format!("/n/{token}/{name}")).await;
        let (status, projects, headers) = table("projects.csv").await;
        assert_eq!((status, headers[header::CONTENT_TYPE].to_str().unwrap()), (StatusCode::OK, "text/csv; charset=utf-8"));
        assert!(projects.starts_with("\u{feff}Project ID,Project,Data date,Finish,") && projects.contains("SITE,") && projects.contains(",2027-01-04,2027-01-08,,2,0,0,"), "{projects}");
        assert!(table("milestones.csv").await.1.contains("SITE,Harbour Street,M1,Roof closed,2027-01-08,No"));
        assert!(table("finish.csv").await.1.contains(",2027-01-08\r\n"));
        let activities = table("activities.csv").await.1;
        assert!(activities.contains("SITE,Harbour Street,A1000,Excavate,ROOT,Task,Not started,2027-01-04,2027-01-08,0,5,0,Yes") && !activities.contains("CRANE"), "{activities}");
        assert_eq!(table("costs.csv").await.0, StatusCode::NOT_FOUND);
        // It follows its maker: a project taken from them, and an account that is switched off.
        let client = store.pool().get().await.unwrap();
        client.execute("DELETE FROM sam_project_memberships WHERE account_id = 'vera' AND project_id = 'SITE'", &[]).await.unwrap();
        assert!(!table("projects.csv").await.1.contains("SITE"));
        client.execute("UPDATE sam_accounts SET disabled = true WHERE account_id = 'vera'", &[]).await.unwrap();
        assert_eq!(table("projects.csv").await.0, StatusCode::NOT_FOUND);
        for bad in ["/o/none/show", "/n/none/projects.csv"] { assert_eq!(open(&app, bad).await.0, StatusCode::NOT_FOUND); }
    }).await;
    lab.finish().await;
}
