use super::*;
use crate::error::Failure;

#[tokio::test]
async fn release_and_retire_require_the_review_and_keep_the_saved_project() {
    use sam_domain::calendars::CalendarType;

    let Some(lab) = Lab::new().await else { return };
    let project = format!("CAL{}x{}", lab.pid, NEXT.fetch_add(1, Ordering::SeqCst));
    let namespace = format!("namespace-{project}");
    let mut doc = new_document(&project, "Retained calendar", "2027-01-04 08:00").unwrap();
    doc.input.calendar.calendar_type = Some(CalendarType::Global);
    let local_id = doc.input.calendar.id.clone();
    let derived = sam_domain::schedule::Calendar {
        id: "DERIVED".into(), calendar_type: Some(CalendarType::Project),
        base_calendar_id: Some(local_id.clone()), ..doc.input.calendar.clone()
    };
    doc.input.additional_calendars.push(derived);
    doc.resource_directory.push(serde_json::from_value(json!({
        "id": "R1", "name": "R1", "resource_type": "labor", "calendar_id": local_id,
    })).unwrap());
    let mut session = Session::new(doc).unwrap();
    run(&mut session, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    let definition = serde_json::to_value(sam_domain::schedule::Calendar {
        id: "GLOBAL".into(), ..session.document().input.calendar.clone()
    }).unwrap();
    lab.store.seed(session.state().clone()).await.unwrap();
    let actor = lab.admin.clone();
    let client = lab.store.pool().get().await.unwrap();
    client.execute("INSERT INTO sam_migration_projects (source_namespace, source_id, project_id) VALUES ($1, 'SOURCE', $2)",
        &[&namespace, &project]).await.unwrap();
    client.execute("INSERT INTO sam_company_objects (source_namespace, kind, source_id, revision, definition)
        VALUES ($1, 'calendar', 'GLOBAL', 1, $2)", &[&namespace, &definition]).await.unwrap();
    client.execute("INSERT INTO sam_company_projections (source_namespace, kind, source_id, project_id, local_id)
        VALUES ($1, 'calendar', 'GLOBAL', $2, $3)", &[&namespace, &project, &local_id]).await.unwrap();

    let release = |rev| serde_json::to_vec(&json!({
        "source_namespace": namespace, "batch_id": "release", "calendar_id": "GLOBAL", "expected_revision": 1,
        "operation": {"kind": "release", "project_id": project, "local_id": local_id, "expected_revision": rev},
    })).unwrap();
    let retire = |rev| serde_json::to_vec(&json!({
        "source_namespace": namespace, "batch_id": "retire", "calendar_id": "GLOBAL", "expected_revision": rev,
        "operation": {"kind": "retire"},
    })).unwrap();
    assert!(lab.store.preview_company_calendar(Some(&actor), &retire(1)).await.is_err());
    let original = lab.store.company_calendars(Some(&actor), &namespace).await.unwrap();
    let company_resource = json!({"id": "COMPANY-R", "name": "R1", "resource_type": "labor", "calendar_id": "GLOBAL"});
    client.execute("INSERT INTO sam_company_objects (source_namespace, kind, source_id, revision, definition)
        VALUES ($1, 'resource', 'COMPANY-R', 1, $2)", &[&namespace, &company_resource]).await.unwrap();
    client.execute("INSERT INTO sam_company_projections (source_namespace, kind, source_id, project_id, local_id)
        VALUES ($1, 'resource', 'COMPANY-R', $2, 'R1')", &[&namespace, &project]).await.unwrap();
    let blocked = lab.store.preview_company_calendar(Some(&actor), &release(1)).await.unwrap_err();
    assert!(blocked.to_string().contains("COMPANY-R"));
    client.execute("DELETE FROM sam_company_projections WHERE source_namespace = $1 AND kind = 'resource'", &[&namespace]).await.unwrap();
    client.execute("DELETE FROM sam_company_objects WHERE source_namespace = $1 AND kind = 'resource'", &[&namespace]).await.unwrap();
    let first = lab.store.preview_company_calendar(Some(&actor), &release(1)).await.unwrap();
    let first_sha = first["preview_sha256"].as_str().unwrap();
    assert_eq!(first["result"]["receipt"]["local_uses"], json!({
        "project_default": true, "activities": ["A"], "resources": ["R1"], "base_of": ["DERIVED"],
    }));
    assert_eq!(lab.store.company_calendars(Some(&actor), &namespace).await.unwrap(), original);
    assert!(matches!(lab.store.commit_company_calendar(Some(&actor), &release(1), &"0".repeat(64)).await,
        Err(Failure::PreviewMismatch)));
    let editor = lab.user(&project, "Editor").await;
    lab.admitted(&editor, &project, "activity-codes", json!({"expected_revision": 1, "changes": [
        {"command": "save_activity_code_definition", "id": "TEST", "name": "Test", "max_length": 8, "replace": false},
    ]})).await;
    assert!(lab.store.commit_company_calendar(Some(&actor), &release(1), first_sha).await.is_err());
    let head = lab.ledger(&project).await;
    let preview = lab.store.preview_company_calendar(Some(&actor), &release(2)).await.unwrap();
    let sha = preview["preview_sha256"].as_str().unwrap();
    client.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&actor.id]).await.unwrap();
    assert!(matches!(lab.store.commit_company_calendar(Some(&actor), &release(2), sha).await, Err(Failure::AdminRequired)));
    client.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&actor.id]).await.unwrap();
    let still_bound = lab.store.company_calendars(Some(&actor), &namespace).await.unwrap();
    assert_eq!(still_bound[0]["revision"], 1);
    assert_eq!(still_bound[0]["targets"][0]["project_id"], project);

    let saved = lab.store.commit_company_calendar(Some(&actor), &release(2), sha).await.unwrap();
    assert_eq!(saved, preview);
    assert_eq!(lab.ledger(&project).await, head);
    let unbound = lab.store.company_calendars(Some(&actor), &namespace).await.unwrap();
    assert_eq!(unbound[0]["targets"], json!([]));
    let preview = lab.store.preview_company_calendar(Some(&actor), &retire(2)).await.unwrap();
    let sha = preview["preview_sha256"].as_str().unwrap();
    let saved = lab.store.commit_company_calendar(Some(&actor), &retire(2), sha).await.unwrap();
    assert_eq!(saved, preview);
    let repeated = lab.store.commit_company_calendar(Some(&actor), &retire(2), sha).await.unwrap();
    assert_eq!(repeated["result"]["repeated"], true);
    assert_eq!(lab.store.company_calendars(Some(&actor), &namespace).await.unwrap(), json!([]));
    let archived = client.query_one("SELECT revision, definition, retired FROM sam_company_objects
        WHERE source_namespace = $1 AND kind = 'calendar' AND source_id = 'GLOBAL'", &[&namespace]).await.unwrap();
    assert_eq!(archived.get::<_, i64>(0), 3);
    assert_eq!(archived.get::<_, Value>(1), definition);
    assert!(archived.get::<_, bool>(2));
    assert_eq!(lab.ledger(&project).await, head);
}

#[tokio::test]
async fn company_code_copy_checks_eps_scope_source_revision_and_both_permissions() {
    let Some(lab) = Lab::new().await else { return };
    let project = lab.project().await;
    let namespace = format!("company-{}", project.id);
    let client = lab.store.pool().get().await.unwrap();
    client.execute("INSERT INTO sam_migration_projects (source_namespace, source_id, project_id) VALUES ($1, 'P', $2)",
        &[&namespace, &project.id]).await.unwrap();
    client.execute("INSERT INTO sam_migration_eps_directories (source_namespace, revision) VALUES ($1, 1)", &[&namespace]).await.unwrap();
    for (id, parent) in [("OWNER", None), ("CHILD", Some("OWNER")), ("OTHER", None)] {
        client.execute("INSERT INTO sam_migration_eps_nodes (source_namespace, source_id, name, parent_source_id) VALUES ($1, $2, $2, $3)",
            &[&namespace, &id, &parent]).await.unwrap();
    }
    client.execute("INSERT INTO sam_migration_eps_placements (source_namespace, project_source_id, eps_source_id) VALUES ($1, 'P', 'OTHER')",
        &[&namespace]).await.unwrap();
    let definition = json!({"kind": "sam_project_activity_code_v1", "id": "TRADE", "name": "Trade", "max_length": 8, "secure": true,
        "values": [
            {"id":"ELEC","name":"Electric","description":"","color":"#336699"},
            {"id":"WIRE","name":"Wire","description":"","parent_id":"ELEC"},
        ]});
    client.execute("INSERT INTO sam_company_objects (source_namespace, kind, source_id, revision, definition, eps_owner_source_id)
        VALUES ($1, 'activity_code', 'TRADE', 1, $2, 'OWNER')", &[&namespace, &definition]).await.unwrap();
    let token = lab.user(&project.id, "Editor").await;
    let actor = lab.store.account(token_digest(&token).unwrap()).await.unwrap();
    client.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&actor.id]).await.unwrap();
    let path = format!("/api/v1/projects/{}/activity-codes", project.id);
    let request = |revision| json!({"expected_revision": 1, "changes": [
        {"command": "copy_company_activity_code", "source": {"namespace": namespace, "expected_revision": revision,
            "scope": {"kind": "eps", "owner_source_id": "OWNER"}, "code": definition}},
    ]});
    let before = lab.ledger(&project.id).await;
    assert_eq!(lab.call(&token, &format!("{path}-preview"), request(1)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    client.execute("UPDATE sam_migration_eps_placements SET eps_source_id = 'CHILD' WHERE source_namespace = $1",
        &[&namespace]).await.unwrap();
    let sha = lab.approve(&token, &project.id, "activity-codes", &request(1)).await;
    client.execute("UPDATE sam_company_objects SET revision = 2 WHERE source_namespace = $1 AND kind = 'activity_code'",
        &[&namespace]).await.unwrap();
    let stale = lab.call(&token, &path, json!({"request": request(1), "preview_sha256": sha})).await;
    assert_eq!(stale.0, StatusCode::UNPROCESSABLE_ENTITY, "{}", stale.1);
    let sha = lab.approve(&token, &project.id, "activity-codes", &request(2)).await;
    let changed = lab.call(&token, &path, json!({"request": request(2), "preview_sha256": "0".repeat(64)})).await;
    assert_eq!(changed.0, StatusCode::CONFLICT);
    client.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&actor.id]).await.unwrap();
    let denied = lab.call(&token, &path, json!({"request": request(2), "preview_sha256": sha})).await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN);
    assert_eq!(lab.ledger(&project.id).await, before);
    lab.store.set_eps_manager(&namespace, &actor.id, true).await.unwrap();
    let directory = lab.store.read_company_activity_codes(&actor, &namespace).await.unwrap();
    assert_eq!(directory.entries[0].definition.id, "TRADE");
    assert!(lab.store.read_company_activity_codes(&actor, "another-namespace").await.is_err());
    let manager_sha = lab.approve(&token, &project.id, "activity-codes", &request(2)).await;
    lab.store.set_eps_manager(&namespace, &actor.id, false).await.unwrap();
    assert_eq!(lab.call(&token, &path, json!({"request":request(2), "preview_sha256":manager_sha})).await.0, StatusCode::FORBIDDEN);
    assert_eq!(lab.ledger(&project.id).await, before);
    client.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&actor.id]).await.unwrap();
    lab.store.set_profile(&project.id, &actor.id, "Viewer").await.unwrap();
    let denied = lab.call(&token, &path, json!({"request": request(2), "preview_sha256": sha})).await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN);
    assert_eq!(lab.ledger(&project.id).await, before);
    lab.store.set_profile(&project.id, &actor.id, "Editor").await.unwrap();
    let saved = lab.call(&token, &path, json!({"request": request(2), "preview_sha256": sha})).await;
    assert_eq!(saved.0, StatusCode::OK, "{}", saved.1);
    assert_eq!(saved.1["state"]["document"]["activity_code_directory"][1], definition);
    assert_eq!(lab.head(&project.id).await, 2);
    let bound: i64 = client.query_one("SELECT count(*) FROM sam_company_projections WHERE source_namespace = $1", &[&namespace]).await.unwrap().get(0);
    assert_eq!(bound, 0);
}
