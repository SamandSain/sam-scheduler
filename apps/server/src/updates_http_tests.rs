//! Updates over the real routes and a database: who sends, who approves, what stays, and what the emails are told.
use super::*;

const PAGE: &str = "/api/v1/updates";

async fn ask(app: &Router, token: &str, change: Value) -> Result<Value, String> {
    let (status, value) = post(app, PAGE, token, change).await;
    if status == StatusCode::OK { Ok(value["projects"].as_array().unwrap().iter().find(|p| p["id"] == "SITE").unwrap().clone()) } else { assert!(status.is_client_error(), "{status} {value}"); Err(value["message"].as_str().unwrap_or_default().to_owned()) }
}

async fn save(app: &Router, token: &str, revision: i64, hours: i64, schedule: bool) {
    let request = json!({"expected_revision": revision, "schedule": schedule, "changes": [{"command": "upsert_activity_precise", "previous_id": "A1000", "id": "A1000", "name": "Excavate", "wbs": "ROOT", "duration_hours": hours}]});
    let (status, preview) = post(app, "/api/v1/projects/SITE/activity-network-preview", token, request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(post(app, "/api/v1/projects/SITE/activity-network", token, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await.0, StatusCode::OK);
}

#[tokio::test]
async fn an_update_is_sent_looked_at_and_approved_by_somebody_else() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    let mut s = sam_commands::Session::new(sam_commands::new_document("SITE", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Excavate", "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap();
    s.schedule().unwrap();
    store.seed(s.state().clone()).await.unwrap();
    crate::team_access::TEST_ON.scope(true, async {
        crate::team_access::apply(&store).await.unwrap();
        let account = async |name: &str, seat: &str| {
            let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("create", name, 0, Some(seat))).await;
            post(&app, ACCOUNTS, &boss, approval(&preview)).await.1["token"].as_str().unwrap().to_owned()
        };
        let (dana, luis, vera) = (account("dana", "editor").await, account("luis", "editor").await, account("vera", "viewer").await);
        for change in [json!({"do": "add_group", "name": "Toronto", "inside": null}), json!({"do": "person", "account": "dana", "group": "TORONTO", "role": "lead"}), json!({"do": "project", "project": "SITE", "group": "TORONTO"})] {
            assert_eq!(post(&app, "/api/v1/organization", &boss, change).await.0, StatusCode::OK);
        }
        // Luis sends version 2. A version nobody has seen, one that is not scheduled and a viewer's are refused.
        let first = ask(&app, &luis, json!({"do": "send", "project": "SITE", "revision": 2, "note": "As agreed on Monday"})).await.unwrap();
        assert_eq!((first["who"].clone(), first["send"].as_bool(), first["decide"].as_bool()), (json!(["dana"]), Some(true), Some(false)));
        assert_eq!((first["updates"][0]["number"].as_i64(), first["updates"][0]["state"].as_str(), first["updates"][0]["yours"].as_bool(), first["updates"][0]["finish"].as_str()), (Some(1), Some("sent"), Some(true), Some("2027-01-08")));
        assert!(ask(&app, &luis, json!({"do": "send", "project": "SITE", "revision": 1})).await.unwrap_err().contains("Somebody saved"));
        assert!(ask(&app, &vera, json!({"do": "send", "project": "SITE", "revision": 2})).await.is_err());
        assert!(ask(&app, &luis, json!({"do": "approve", "project": "SITE", "number": 1})).await.is_err());
        assert!(ask(&app, &vera, json!({"do": "approve", "project": "SITE", "number": 1})).await.is_err());
        let news = async || call(&app, Method::GET, "/api/v1/admin/update-news", Some(&boss), None).await.1;
        let told = news().await;
        assert_eq!((told[0]["state"].as_str(), told[0]["by"].as_str(), told[0]["to"].clone(), told[0]["note"].as_str(), told.as_array().unwrap().len()), (Some("sent"), Some("luis"), json!(["dana"]), Some("As agreed on Monday"), 1), "{told}");
        assert!(call(&app, Method::GET, "/api/v1/admin/update-news", Some(&dana), None).await.0.is_client_error());

        // Sent back with a reason, which Luis is told; without one it stays.
        assert!(ask(&app, &dana, json!({"do": "return", "project": "SITE", "number": 1, "note": "  "})).await.unwrap_err().contains("what should change"));
        let back = ask(&app, &dana, json!({"do": "return", "project": "SITE", "number": 1, "note": "The crane is missing"})).await.unwrap();
        assert_eq!((back["updates"][0]["state"].as_str(), back["updates"][0]["decided"][0].as_str(), back["updates"][0]["decision"].as_str()), (Some("returned"), Some("dana"), Some("The crane is missing")));
        assert_eq!((news().await[0]["to"].clone(), news().await[0]["state"].as_str().map(str::to_owned)), (json!(["luis"]), Some("returned".into())));
        assert!(ask(&app, &dana, json!({"do": "approve", "project": "SITE", "number": 1})).await.unwrap_err().contains("not waiting"));

        save(&app, &luis, 2, 80, false).await;
        assert!(ask(&app, &luis, json!({"do": "send", "project": "SITE", "revision": 3})).await.unwrap_err().contains("not scheduled"));
        save(&app, &luis, 3, 88, true).await;
        ask(&app, &luis, json!({"do": "send", "project": "SITE", "revision": 4})).await.unwrap();
        // A second one takes the place of the one that waits. Dana approves it; her own she could not.
        ask(&app, &luis, json!({"do": "send", "project": "SITE", "revision": 4, "note": "Again"})).await.unwrap();
        let done = ask(&app, &dana, json!({"do": "approve", "project": "SITE", "number": 3})).await.unwrap();
        assert_eq!(done["updates"].as_array().unwrap().iter().map(|u| (u["number"].as_i64().unwrap(), u["state"].as_str().unwrap())).collect::<Vec<_>>(), [(3, "approved"), (2, "replaced"), (1, "returned")]);
        assert!(ask(&app, &luis, json!({"do": "send", "project": "SITE", "revision": 4})).await.unwrap_err().contains("Nothing was saved"));
        save(&app, &dana, 4, 96, true).await;
        let own = ask(&app, &dana, json!({"do": "send", "project": "SITE", "revision": 5})).await.unwrap();
        assert_eq!((own["updates"][0]["since"].as_i64(), own["updates"][0]["was"].as_str(), own["updates"][0]["finish"].as_str()), (Some(4), Some("2027-01-18"), Some("2027-01-19")));
        assert!(ask(&app, &dana, json!({"do": "approve", "project": "SITE", "number": 4})).await.unwrap_err().contains("Somebody else"));
        assert!(ask(&app, &luis, json!({"do": "withdraw", "project": "SITE", "number": 4})).await.is_err());
        ask(&app, &boss, json!({"do": "approve", "project": "SITE", "number": 4, "note": "Good"})).await.unwrap();
        // The approved version is as it was, whatever is saved after it.
        let (status, version) = call(&app, Method::GET, "/api/v1/projects/SITE/revisions/4?since=2", Some(&vera), None).await;
        assert_eq!(status, StatusCode::OK, "{version}");
        assert_eq!(version["changes"]["finish"], json!(["2027-01-08 17:00", "2027-01-18 17:00"]), "{version}");
    }).await;
    lab.finish().await;
}
