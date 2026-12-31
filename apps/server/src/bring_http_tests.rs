//! Bring your projects over the real routes and a database: the files of a folder, the list with its finishes, the choice, and the work that
//! goes on when nobody is signed in any more.
use super::*;

async fn member(app: &Router, admin: &str, name: &str, seat: &str) -> String {
    let (_, preview) = post(app, "/api/v1/admin/accounts-preview", admin, account_with("create", name, 0, Some(seat))).await;
    let (status, made) = post(app, ACCOUNTS, admin, approval(&preview)).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    made["token"].as_str().unwrap().to_string()
}

async fn send(app: &Router, token: &str, bring: &Value, name: &str, changed: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
    let name: String = name.bytes().map(|b| format!("%{b:02X}")).collect();
    let request = Request::builder().method(Method::POST).uri(format!("/api/v1/bring/{}/file?name={name}&changed={changed}", bring["id"]))
.header("authorization", format!("Bearer {token}")).header("content-type", "application/octet-stream").body(Body::from(bytes)).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (status, serde_json::from_slice(&to_bytes(response.into_body(), 8 << 20).await.unwrap()).unwrap_or(Value::Null))
}

/// A spreadsheet with headings SAM does not know: the person says what they hold, and nobody in the company is asked again.
#[tokio::test]
async fn a_spreadsheet_waits_until_somebody_says_its_columns() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "d2".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    crate::team_access::TEST_ON.scope(true, crate::team_access::TEST_ADD.scope(true, async {
        let (edda, ann) = (member(&app, &boss, "edda", "editor").await, member(&app, &boss, "ann", "editor").await);
        let yard = b"Box,What,Hours for it,Waits for\n7,Clear the site,16,\n8,Lay the base,24,7\n".to_vec();
        let (_, bring) = post(&app, "/api/v1/bring", &edda, json!({})).await;
        let path = |rest: &str| format!("/api/v1/bring/{}{rest}", bring["id"]);
        for (name, bytes) in [("yard.csv", yard.clone()), ("yard again.csv", yard.clone()), ("bridge.schd", state("BRIDGE", "Bridge", "2027-03-01", 40))] { assert_eq!(send(&app, &edda, &bring, name, "2027-02-01", bytes).await.0, StatusCode::OK); }
        assert_eq!(post(&app, &path("/read"), &edda, json!({})).await.0, StatusCode::OK);
        all_done(&store).await;
        let look = |token: String| { let app = app.clone(); async move { call(&app, Method::GET, "/api/v1/bring", Some(&token), None).await.1 } };
        let list = look(edda.clone()).await;
        assert_eq!((list["state"].as_str(), list["projects"].as_array().unwrap().len()), (Some("choosing"), 1), "{list}");
        assert_eq!(list["left_out"], json!([{"file": "yard.csv", "why": "SAM does not know what its columns hold.", "sheet": 1}, {"file": "yard again.csv", "why": "SAM does not know what its columns hold.", "sheet": 2}]));
        let ask = format!("{}?file=1&name=yard.csv", path("/columns"));
        assert_eq!(call(&app, Method::GET, &ask, Some(&ann), None).await.0, StatusCode::NOT_FOUND, "it is edda's");
        let (status, shown) = call(&app, Method::GET, &ask, Some(&edda), None).await;
        assert_eq!((status, shown["sheets"][0]["rows"].as_i64(), &shown["sheets"][0]["first"][1][1], &shown["said"]), (StatusCode::OK, Some(3), &json!("Clear the site"), &Value::Null), "{shown}");
        let mut columns = shown["sheets"][0]["columns"].clone();
        columns["kinds"] = json!(["number", "unused", "duration", "predecessors"]);
        assert!(!post(&app, &path("/columns"), &edda, json!({"file": 1, "name": "yard.csv", "columns": columns})).await.0.is_success(), "no names");
        columns["kinds"] = json!(["number", "name", "duration", "predecessors"]);
        columns["unit"] = json!("hours");
        let (status, said) = post(&app, &path("/columns"), &edda, json!({"file": 1, "name": "yard.csv", "columns": columns})).await;
        assert_eq!(status, StatusCode::OK, "{said}");
        all_done(&store).await;
        // Both sheets are projects now, the bridge is listed once, and the page can show what was said.
        let list = look(edda.clone()).await;
        assert_eq!((list["state"].as_str(), list["projects"].as_array().unwrap().len(), &list["left_out"]), (Some("choosing"), 3, &json!([])), "{list}");
        let row = |file: &str| list["projects"].as_array().unwrap().iter().find(|p| p["file"] == file).unwrap().clone();
        let one = row("yard.csv");
        assert_eq!((one["activities"].as_i64(), one["relationships"].as_i64(), one["sheet"].as_bool(), one["file_no"].as_i64()), (Some(2), Some(1), Some(true), Some(1)), "{one}");
        assert_eq!(call(&app, Method::GET, &ask, Some(&edda), None).await.1["said"]["unit"], json!("hours"));
        assert_eq!(post(&app, &path("/go"), &edda, json!({"projects": [one["place"]], "who": "me"})).await.0, StatusCode::OK);
        all_done(&store).await;
        assert_eq!(look(edda.clone()).await["projects"].as_array().unwrap().iter().filter(|p| p["state"] == "there").count(), 1);
        // Ann brings the next one, and is not asked.
        let (_, hers) = post(&app, "/api/v1/bring", &ann, json!({})).await;
        assert_eq!(send(&app, &ann, &hers, "yard may.csv", "2027-05-01", yard).await.0, StatusCode::OK);
        assert_eq!(post(&app, &format!("/api/v1/bring/{}/read", hers["id"]), &ann, json!({})).await.0, StatusCode::OK);
        all_done(&store).await;
        let list = look(ann.clone()).await;
        assert_eq!((list["projects"].as_array().unwrap().len(), &list["left_out"]), (1, &json!([])), "{list}");
    })).await;
    lab.finish().await;
}

async fn all_done(store: &Store) { while crate::bring::step(store).await.unwrap() {} }

fn state(id: &str, name: &str, day: &str, hours: u32) -> Vec<u8> {
    let mut s = sam_commands::Session::new(sam_commands::new_document(id, name, &format!("{day} 08:00")).unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Dig", "wbs": "ROOT", "duration_hours": hours})).unwrap()).unwrap();
    s.schedule().unwrap();
    sam_commands::schd::pack(&s, None, "0.0.0").unwrap().0
}

#[tokio::test]
async fn a_folder_comes_in_and_goes_on_without_the_page() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "d1".repeat(32);
    bootstrap(&store, "operator", &boss, true).await;
    crate::team_access::TEST_ON.scope(true, crate::team_access::TEST_ADD.scope(true, async {
        let (edda, vera, ann) = (member(&app, &boss, "edda", "editor").await, member(&app, &boss, "vera", "viewer").await, member(&app, &boss, "ann", "editor").await);
        assert_eq!(post(&app, "/api/v1/bring", &vera, json!({})).await.0, StatusCode::FORBIDDEN, "a viewer brings nothing");
        let (status, bring) = post(&app, "/api/v1/bring", &edda, json!({})).await;
        assert_eq!(status, StatusCode::OK, "{bring}");
        let path = |rest: &str| format!("/api/v1/bring/{}{rest}", bring["id"]);
        // Two states of one bridge, a road in a file with a strange name, and what is no schedule.
        for (name, changed, bytes) in [("Jobs/bridge march.schd", "2027-03-01", state("BRIDGE", "Bridge", "2027-03-01", 40)), ("Jobs/bridge february.schd", "2027-02-01", state("BRIDGE", "Bridge", "2027-02-01", 24)), ("Jobs/road", "2027-02-01", state("ROAD", "Road", "2027-02-01", 16))] {
            let (status, said) = send(&app, &edda, &bring, name, changed, bytes).await;
            assert_eq!((status, &said["schedule"]), (StatusCode::OK, &json!(true)), "{said}");
        }
        assert_eq!(send(&app, &edda, &bring, "Jobs/letter.docx", "2027-02-01", b"a letter".to_vec()).await.1["schedule"], json!(false));
        assert_eq!(send(&app, &ann, &bring, "hers.schd", "2027-02-01", vec![1]).await.0, StatusCode::NOT_FOUND, "it is edda's");
        assert!(!post(&app, &path("/go"), &edda, json!({"projects": [0], "who": "me"})).await.0.is_success(), "nothing is read yet");
        assert_eq!(post(&app, &path("/read"), &edda, json!({})).await.0, StatusCode::OK);
        all_done(&store).await;
        let look = |token: String| { let app = app.clone(); async move { call(&app, Method::GET, "/api/v1/bring", Some(&token), None).await.1 } };
        let list = look(edda.clone()).await;
        assert_eq!((list["state"].as_str(), list["files"].as_i64(), list["looked_at"].as_i64()), (Some("choosing"), Some(4), Some(4)), "{list}");
        assert_eq!(list["left_out"], json!([{"file": "Jobs/letter.docx", "why": "It is not a schedule SAM reads."}]));
        let row = |list: &Value, file: &str| list["projects"].as_array().unwrap().iter().find(|p| p["file"] == file).unwrap().clone();
        let (march, february, road) = (row(&list, "Jobs/bridge march.schd"), row(&list, "Jobs/bridge february.schd"), row(&list, "Jobs/road"));
        assert_eq!((march["advice"].as_str(), february["advice"].as_str(), road["advice"].as_str()), (Some("new"), Some("older"), Some("new")), "{list}");
        assert_eq!((march["finish_there"].as_str(), march["finish_here"].as_str(), march["others"].as_i64(), march["activities"].as_i64()), (Some("2027-03-05"), Some("2027-03-05"), Some(0), Some(1)), "{march}");
        assert_eq!(look(ann.clone()).await, Value::Null, "nobody else sees it");

        // Only for herself at first. The page is closed and she is signed out: the server does it all the same.
        let (status, said) = post(&app, &path("/go"), &edda, json!({"projects": [march["place"], road["place"]], "who": "me"})).await;
        assert_eq!(status, StatusCode::OK, "{said}");
        // `step` asks for no signed-in person.
        all_done(&store).await;
        let client = store.pool().get().await.unwrap();
        let there = client.query("SELECT state, project_id, revision, note FROM sam_bring_projects WHERE project_id IS NOT NULL OR state = 'refused' ORDER BY project_id", &[]).await.unwrap();
        assert_eq!(there.iter().map(|r| (r.get::<_, String>(0), r.get::<_, Option<String>>(1), r.get::<_, Option<i64>>(2), r.get::<_, Option<String>>(3))).collect::<Vec<_>>(),
            [("there".into(), Some("BRIDGE".into()), Some(1), None), ("there".into(), Some("ROAD".into()), Some(1), None)]);
        assert_eq!(client.query_one("SELECT count(*) FROM sam_bring_files WHERE bytes IS NOT NULL", &[]).await.unwrap().get::<_, i64>(0), 0, "the files are gone");
        let open = |who: &str| { let (client, who) = (&client, who.to_owned()); async move { client.query("SELECT project_id FROM sam_project_memberships WHERE account_id = $1 ORDER BY 1", &[&who]).await.unwrap().iter().map(|r| r.get::<_, String>(0)).collect::<Vec<_>>() } };
        assert_eq!((open("edda").await, open("ann").await, open("vera").await), (vec!["BRIDGE".to_owned(), "ROAD".into()], vec![], vec![]));

        // Afterwards she lets the others in: first the one who only looks, then everybody. Nobody else can do that for her.
        assert_eq!(post(&app, &path("/access"), &ann, json!({"who": "everybody"})).await.0, StatusCode::NOT_FOUND, "it is edda's");
        assert_eq!(post(&app, &path("/access"), &edda, json!({"who": ["vera"]})).await, (StatusCode::OK, json!({"projects": 2})));
        assert_eq!((open("ann").await, open("vera").await, look(edda.clone()).await["who"].clone()), (vec![], vec!["BRIDGE".to_owned(), "ROAD".into()], json!(["vera"])));
        assert!(!post(&app, &path("/access"), &edda, json!({"who": "me"})).await.0.is_success());
        assert_eq!(post(&app, &path("/access"), &edda, json!({"who": "everybody"})).await.0, StatusCode::OK);
        assert_eq!((open("ann").await, look(edda.clone()).await["who"].clone()), (vec!["BRIDGE".to_owned(), "ROAD".into()], json!("everybody")));
        assert_eq!(client.query_one("SELECT profile FROM sam_project_memberships WHERE project_id = 'ROAD' AND account_id = 'vera'", &[]).await.unwrap().get::<_, String>(0), "Viewer");

        // Ann brings the folder too: the bridge from a newer file. It is not hers, so it is left as it is and offered as a copy.
        let (_, hers) = post(&app, "/api/v1/bring", &ann, json!({})).await;
        for (name, bytes) in [("bridge april.schd", state("BRIDGE", "Bridge", "2027-04-01", 48)), ("tunnel.schd", state("TUNNEL", "Tunnel", "2027-04-01", 8))] { assert_eq!(send(&app, &ann, &hers, name, "2027-04-01", bytes).await.0, StatusCode::OK); }
        let path = |rest: &str| format!("/api/v1/bring/{}{rest}", hers["id"]);
        assert_eq!(post(&app, &path("/read"), &ann, json!({})).await.0, StatusCode::OK);
        all_done(&store).await;
        let list = look(ann.clone()).await;
        let (bridge, tunnel) = (row(&list, "bridge april.schd"), row(&list, "tunnel.schd"));
        assert_eq!((bridge["advice"].as_str(), tunnel["advice"].as_str()), (Some("both"), Some("new")), "{list}");
        assert!(!post(&app, &path("/go"), &ann, json!({"projects": [bridge["place"]], "who": "everybody"})).await.0.is_success(), "not in its place");
        assert_eq!(post(&app, &path("/go"), &ann, json!({"projects": [tunnel["place"]], "copies": [bridge["place"]], "who": ["vera"]})).await.0, StatusCode::OK);
        all_done(&store).await;
        let list = look(ann.clone()).await;
        assert_eq!((list["state"].as_str(), row(&list, "bridge april.schd")["on_server"].as_str(), row(&list, "tunnel.schd")["on_server"].as_str()), (Some("done"), Some("BRIDGE-1"), Some("TUNNEL")), "{list}");
        assert_eq!((open("ann").await, open("vera").await), (vec!["BRIDGE".to_owned(), "BRIDGE-1".into(), "ROAD".into(), "TUNNEL".into()], vec!["BRIDGE".to_owned(), "BRIDGE-1".into(), "ROAD".into(), "TUNNEL".into()]));
        assert_eq!(client.query_one("SELECT profile FROM sam_project_memberships WHERE project_id = 'TUNNEL' AND account_id = 'vera'", &[]).await.unwrap().get::<_, String>(0), "Viewer");
    })).await;
    lab.finish().await;
}
