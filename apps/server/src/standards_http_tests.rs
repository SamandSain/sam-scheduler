//! The calendars of all projects over the real routes and a database: where they differ, and one put in the place of another.
use super::*;

#[tokio::test]
async fn a_company_sees_where_its_calendars_differ_and_puts_the_right_one_in_place() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    let mut name = String::new();
    for (id, off) in [("SITE", vec!["2027-01-06", "2027-01-07"]), ("BRIDGE", vec![])] {
        let mut document = sam_commands::new_document(id, id, "2027-01-04 08:00").unwrap();
        document.input.calendar.exceptions = off.into_iter().map(|day: &str| serde_json::to_value(sam_domain::schedule::DatedCalendarOverride::new(day.into(), vec![])).unwrap()).collect();
        name = document.input.calendar.id.clone();
        let mut s = sam_commands::Session::new(document).unwrap();
        s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "A", "name": "Dig", "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap();
        s.schedule().unwrap();
        store.seed(s.state().clone()).await.unwrap();
    }
    crate::team_access::TEST_ON.scope(true, async {
        crate::team_access::apply(&store).await.unwrap();
        let account = async |name: &str, seat: &str| {
            let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("create", name, 0, Some(seat))).await;
            post(&app, ACCOUNTS, &boss, approval(&preview)).await.1["token"].as_str().unwrap().to_owned()
        };
        let (dana, vera) = (account("dana", "editor").await, account("vera", "viewer").await);
        let kinds = async |token: &str| {
            let (status, value) = call(&app, Method::GET, "/api/v1/standards", Some(token), None).await;
            assert_eq!(status, StatusCode::OK, "{value}");
            let all = value["calendars"].as_array().unwrap().iter().find(|c| c["name"] == name.as_str()).unwrap()["kinds"].as_array().unwrap().clone();
            all.into_iter().filter(|k| k["projects"].as_array().unwrap().iter().any(|p| p["id"] == "SITE" || p["id"] == "BRIDGE")).collect::<Vec<_>>()
        };
        let before = kinds(&dana).await;
        assert_eq!(before.len(), 2, "{before:?}");
        let site = before.iter().find(|k| k["projects"][0]["id"] == "SITE" || k["projects"].as_array().unwrap().iter().any(|p| p["id"] == "SITE")).unwrap();
        assert_eq!((site["off"].clone(), site["week"][0].as_u64()), (json!(["2027-01-06", "2027-01-07"]), Some(480)));
        assert!(kinds(&vera).await.iter().all(|k| k["projects"].as_array().unwrap().iter().all(|p| p["may"] == false)));

        const USE: &str = "/api/v1/projects/BRIDGE/calendar-from";
        let ask = |commit: Value| json!({"calendar": name, "from": "SITE", "revision": 1, "commit": commit});
        let (status, does) = post(&app, USE, &dana, ask(Value::Null)).await;
        assert_eq!(status, StatusCode::OK, "{does}");
        assert_eq!((does["was"].as_str(), does["is"].as_str(), does["saved"].as_bool()), (Some("2027-01-08"), Some("2027-01-12"), Some(false)));
        assert_eq!(kinds(&dana).await.len(), 2, "looking changes nothing");
        assert!(post(&app, USE, &vera, ask(Value::Null)).await.0.is_client_error());
        assert!(post(&app, USE, &dana, ask(json!("00"))).await.0.is_client_error());
        let (status, saved) = post(&app, USE, &dana, ask(does["preview"].clone())).await;
        assert_eq!((status, saved["saved"].as_bool(), saved["revision"].as_i64()), (StatusCode::OK, Some(true), Some(2)), "{saved}");
        let after = kinds(&dana).await;
        assert_eq!((after.len(), after[0]["projects"].as_array().unwrap().len()), (1, 2), "{after:?}");
        assert_eq!(post(&app, USE, &dana, ask(does["preview"].clone())).await.0, StatusCode::CONFLICT, "somebody saved it since");
    }).await;
    lab.finish().await;
}
