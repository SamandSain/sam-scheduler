//! The organization over the real routes and a database: access follows a person's group, who may change what, and what stays.
use super::*;

const PAGE: &str = "/api/v1/organization";

async fn ask(app: &Router, token: &str, change: Value) -> Result<Value, String> {
    let (status, value) = post(app, PAGE, token, change).await;
    if status == StatusCode::OK { Ok(value) } else { assert!(status.is_client_error(), "{status} {value}"); Err(value["message"].as_str().unwrap_or_default().to_owned()) }
}

async fn projects(app: &Router, token: &str) -> Vec<String> {
    let (status, value) = call(app, Method::GET, "/api/v1/projects", Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["projects"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_owned()).collect()
}

fn group<'a>(page: &'a Value, name: &str) -> &'a Value { page["groups"].as_array().unwrap().iter().find(|g| g["name"] == name).unwrap_or_else(|| panic!("no {name} in {page}")) }

#[tokio::test]
async fn somebody_in_a_group_has_its_projects_and_loses_them_when_moved() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "f9".repeat(32);
    seat_admin(&store, &boss, "OTHER").await;
    for (id, name) in [("SITE", "Harbour Street"), ("BRIDGE", "Riverside Footbridge")] {
        let mut s = sam_commands::Session::new(sam_commands::new_document(id, name, "2027-01-04 08:00").unwrap()).unwrap();
        s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Excavate foundations", "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap();
        s.schedule().unwrap();
        store.seed(s.state().clone()).await.unwrap();
    }
    crate::team_access::TEST_ADD.scope(true, async {
        let account = async |name: &str, seat: &str| {
            let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("create", name, 0, Some(seat))).await;
            post(&app, ACCOUNTS, &boss, approval(&preview)).await.1["token"].as_str().unwrap().to_owned()
        };
        let (dana, luis, vera) = (account("dana", "editor").await, account("luis", "editor").await, account("vera", "viewer").await);
        assert!(projects(&app, &luis).await.is_empty());

        // The tree. Two groups of one name in one place are refused, and only an administrator starts a new one at the top.
        ask(&app, &boss, json!({"do": "add_group", "name": "Buildings", "inside": null})).await.unwrap();
        for name in ["Toronto office", "Ottawa office"] { ask(&app, &boss, json!({"do": "add_group", "name": name, "inside": "BUILDINGS"})).await.unwrap(); }
        assert!(ask(&app, &boss, json!({"do": "add_group", "name": "toronto  Office", "inside": "BUILDINGS"})).await.unwrap_err().contains("already"));
        assert!(ask(&app, &boss, json!({"do": "move_group", "group": "BUILDINGS", "inside": "TORONTO-OFFICE"})).await.unwrap_err().contains("inside itself"));
        assert!(ask(&app, &dana, json!({"do": "add_group", "name": "Water", "inside": null})).await.is_err());

        // People and projects.
        ask(&app, &boss, json!({"do": "person", "account": "dana", "group": "BUILDINGS", "role": "lead"})).await.unwrap();
        ask(&app, &boss, json!({"do": "person", "account": "luis", "group": "TORONTO-OFFICE", "role": "planner", "costs": false})).await.unwrap();
        ask(&app, &boss, json!({"do": "person", "account": "vera", "group": "TORONTO-OFFICE", "role": "viewer", "costs": true})).await.unwrap();
        assert!(ask(&app, &boss, json!({"do": "person", "account": "vera", "group": "TORONTO-OFFICE", "role": "planner", "costs": true})).await.unwrap_err().contains("only looks"));
        ask(&app, &boss, json!({"do": "project", "project": "SITE", "group": "TORONTO-OFFICE"})).await.unwrap();
        let page = ask(&app, &boss, json!({"do": "project", "project": "BRIDGE", "group": "OTTAWA-OFFICE"})).await.unwrap();
        assert_eq!((group(&page, "Toronto office")["projects"].as_i64(), group(&page, "Ottawa office")["projects"].as_i64()), (Some(1), Some(1)));
        assert_eq!((projects(&app, &luis).await, projects(&app, &vera).await), (vec!["SITE".to_owned()], vec!["SITE".to_owned()]));
        assert_eq!(projects(&app, &dana).await, ["BRIDGE", "SITE"], "a lead opens the groups inside theirs");
        // The schedule itself is as it was: a new version, still calculated, that somebody can open and save.
        let (_, open) = call(&app, Method::GET, "/api/v1/projects/SITE", Some(&luis), None).await;
        assert_eq!(open["revision"], json!(2), "{open}");
        assert!(open["state"]["calculation"].is_object(), "{open}");
        // The home says where a project is.
        let (_, seen) = call(&app, Method::GET, "/api/v1/home", Some(&luis), None).await;
        assert_eq!(seen["projects"][0]["group"], json!(["Buildings", "Toronto office"]), "{seen}");

        // Whoever leads the group above moves somebody: the new projects are there and the old ones are gone.
        ask(&app, &dana, json!({"do": "move_person", "account": "luis", "from": "TORONTO-OFFICE", "to": "OTTAWA-OFFICE"})).await.unwrap();
        assert_eq!(projects(&app, &luis).await, ["BRIDGE"]);
        for refused in [json!({"do": "person", "account": "luis", "group": "BUILDINGS", "role": "lead"}), json!({"do": "remove_person", "account": "dana", "group": "BUILDINGS"}), json!({"do": "rename_group", "group": "BUILDINGS", "name": "Mine"}), json!({"do": "remove_group", "group": "BUILDINGS"})] {
            assert!(ask(&app, &dana, refused.clone()).await.is_err(), "{refused}");
        }
        ask(&app, &dana, json!({"do": "person", "account": "luis", "group": "OTTAWA-OFFICE", "role": "lead"})).await.unwrap();
        ask(&app, &dana, json!({"do": "person", "account": "luis", "group": "OTTAWA-OFFICE", "role": "planner", "costs": true})).await.unwrap();

        // Somebody who leads nothing sees their own group, where it is, and nobody else's people or projects.
        let (_, page) = call(&app, Method::GET, PAGE, Some(&luis), None).await;
        assert_eq!(page["groups"].as_array().unwrap().iter().map(|g| (g["name"].as_str().unwrap(), g["people"].as_array().unwrap().len(), g["yours"].as_bool().unwrap())).collect::<Vec<_>>(), [("Buildings", 0, false), ("Ottawa office", 1, false)]);
        assert!(!page.to_string().contains("vera") && !page.to_string().contains("Harbour"), "{page}");
        for refused in [json!({"do": "person", "account": "vera", "group": "OTTAWA-OFFICE", "role": "viewer"}), json!({"do": "project", "project": "BRIDGE", "group": "TORONTO-OFFICE"}), json!({"do": "project", "project": "BRIDGE", "group": null}), json!({"do": "add_group", "name": "Team", "inside": "OTTAWA-OFFICE"})] {
            assert!(ask(&app, &luis, refused.clone()).await.is_err(), "{refused}");
        }

        // A project they make is in their group, and stays behind with it.
        let made = json!({"id": "NEW", "name": "Depot", "planned_start": "2027-02-01 08:00", "confirmed_start": "2027-02-01 08:00", "rate_type": 1});
        let (status, preview) = post(&app, "/api/v1/new-project-preview", &luis, made.clone()).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let (status, receipt) = post(&app, "/api/v1/new-project", &luis, json!({"request": made, "preview_sha256": preview["preview_sha256"]})).await;
        assert_eq!(status, StatusCode::OK, "{receipt}");
        assert_eq!(projects(&app, &luis).await, ["BRIDGE", "NEW"]);
        // An account that becomes one that only looks keeps its group.
        let revision = store.pool().get().await.unwrap().query_one("SELECT revision FROM sam_accounts WHERE account_id = 'luis'", &[]).await.unwrap().get(0);
        let (status, preview) = post(&app, "/api/v1/admin/accounts-preview", &boss, account_with("set-seat", "luis", revision, Some("viewer"))).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        assert_eq!(post(&app, ACCOUNTS, &boss, approval(&preview)).await.0, StatusCode::OK);
        let (_, page) = call(&app, Method::GET, PAGE, Some(&boss), None).await;
        assert_eq!(group(&page, "Ottawa office")["people"][0], json!({"account": "luis", "role": "viewer", "costs": true, "profile": "Viewer who comments"}));
        let page = ask(&app, &dana, json!({"do": "remove_person", "account": "luis", "group": "OTTAWA-OFFICE"})).await.unwrap();
        assert!(projects(&app, &luis).await.is_empty(), "{page}");

        // A group goes only when nothing would be lost with it.
        assert!(ask(&app, &boss, json!({"do": "remove_group", "group": "BUILDINGS"})).await.unwrap_err().contains("groups inside"));
        assert!(ask(&app, &dana, json!({"do": "remove_group", "group": "OTTAWA-OFFICE"})).await.unwrap_err().contains("2 projects are in this group"));
        for project in ["BRIDGE", "NEW"] { ask(&app, &dana, json!({"do": "project", "project": project, "group": "TORONTO-OFFICE"})).await.unwrap(); }
        let page = ask(&app, &dana, json!({"do": "remove_group", "group": "OTTAWA-OFFICE"})).await.unwrap();
        assert_eq!(page["groups"].as_array().unwrap().len(), 2);
        assert_eq!(projects(&app, &vera).await, ["BRIDGE", "NEW", "SITE"]);
        assert_eq!(call(&app, Method::GET, PAGE, None, None).await.0, StatusCode::UNAUTHORIZED);
    }).await;
    lab.finish().await;
}
