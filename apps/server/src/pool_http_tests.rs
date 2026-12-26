//! The pool over the real routes and a database: one crane on two projects, and who may not see it.
use super::*;

#[tokio::test]
async fn one_crane_that_two_projects_need_is_seen_by_whoever_may_see_resources() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    for (id, name, crane) in [("SITE", "Harbour Street", "Tower crane 2"), ("BRIDGE", "Riverside Footbridge", "tower crane 2 ")] {
        let mut s = sam_commands::Session::new(sam_commands::new_document(id, name, "2100-01-04 08:00").unwrap()).unwrap();
        for command in [json!({"command": "add_resource", "id": "CR", "name": crane, "resource_type": "nonlabor"}), json!({"command": "upsert_activity", "previous_id": null, "id": "A", "name": "Lift", "wbs": "ROOT", "duration_hours": 40}),
            json!({"command": "add_resource_assignment", "activity_id": "A", "resource_id": "CR", "planned_units_hours": "40", "remaining_units_hours": "40"})] { crate::write_safety_tests::reviewed_seed::run(&mut s, command); }
        s.schedule().unwrap();
        store.seed(s.state().clone()).await.unwrap();
    }
    crate::team_access::TEST_ON.scope(true, async {
        crate::team_access::apply(&store).await.unwrap();
        let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("create", "dana", 0, Some("editor"))).await;
        let dana = post(&app, ACCOUNTS, &boss, approval(&preview)).await.1["token"].as_str().unwrap().to_owned();
        let ask = async || call(&app, Method::GET, "/api/v1/pool?today=2100-01-06", Some(&dana), None).await;
        let (status, pool) = ask().await;
        assert_eq!(status, StatusCode::OK, "{pool}");
        assert_eq!((pool["weeks"][0].as_str(), pool["weeks"].as_array().unwrap().len(), pool["hidden"].as_i64(), pool["more"].as_bool()), (Some("2100-01-04"), 16, Some(0), Some(false)));
        let crane = &pool["resources"][0];
        assert_eq!((crane["thing"].as_bool(), crane["projects"].as_array().unwrap().iter().map(|p| p["hours"][0].as_u64().unwrap()).collect::<Vec<_>>()), (Some(true), vec![400, 400]), "{pool}");
        let client = store.pool().get().await.unwrap();
        assert_eq!(client.query_one("SELECT count(*) FROM sam_project_kept", &[]).await.unwrap().get::<_, i64>(0), 3);
        // Somebody who sees no resources in one of them sees only the other's.
        client.execute("INSERT INTO sam_security_profiles (profile_name, builtin, privileges) VALUES ('Looks only', false, ARRAY['view'])", &[]).await.unwrap();
        client.execute("UPDATE sam_project_memberships SET profile = 'Looks only', granted_by_obs = NULL WHERE account_id = 'dana' AND project_id = 'BRIDGE'", &[]).await.unwrap();
        let (_, pool) = ask().await;
        assert_eq!((pool["hidden"].as_i64(), pool["resources"][0]["projects"].as_array().unwrap().len()), (Some(1), 1), "{pool}");
        assert!(!pool.to_string().contains("Riverside"));
    }).await;
    lab.finish().await;
}
