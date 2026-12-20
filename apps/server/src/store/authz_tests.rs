//! Focused checks for the central authorization function (A5). They need a disposable PostgreSQL
//! schema that the tests migrate at startup: set SAM_TEST_DATABASE_URL (loopback only).
//! Without it they pass without running.
use super::{Account, Store, token_digest};
use crate::error::Failure;

static GLOBAL_SECURITY_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn exec(store: &Store, sql: &str, args: &[&(dyn tokio_postgres::types::ToSql + Sync)]) {
    store.pool().get().await.unwrap().execute(sql, args).await.unwrap();
}

async fn new_account(store: &Store, tag: &str, admin: bool) -> Account {
    let id = format!("authz-{tag}");
    let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(9) + 0x5a00);
    let digest = token_digest(&token).unwrap();
    store.provision_account(&id, digest).await.unwrap();
    if admin {
        exec(store, "INSERT INTO sam_admins (account_id) VALUES ($1)", &[&id]).await;
    }
    store.account(digest).await.unwrap()
}

async fn disabled_account(tag: &str, admin: bool) -> (Store, Account) {
    let store = Store::connect_test_database().await.unwrap();
    let account = new_account(&store, &format!("{tag}{}", std::process::id()), admin).await;
    (store, account)
}

async fn disable(store: &Store, account: &Account) {
    // Authentication already passed (`account` exists); the account is now disabled.
    exec(store, "UPDATE sam_accounts SET disabled = true WHERE account_id = $1", &[&account.id]).await;
}

// Gap 3 of the A5 audit, one test per route family: the catalog, the EPS namespace list and the jobs
// routes did not refuse a disabled account inside their transaction (the catalog and the namespace list
// answered an empty list; the jobs administrator check ignored `disabled`).
#[tokio::test]
async fn a_disabled_account_is_refused_on_the_project_catalog() {
    if std::env::var("SAM_TEST_DATABASE_URL").is_err() { return }
    let (store, account) = disabled_account("dc", false).await;
    assert!(store.project_catalog(&account).await.is_ok(), "enabled");
    disable(&store, &account).await;
    assert!(matches!(store.project_catalog(&account).await, Err(Failure::Unauthorized)), "catalog");
}

#[tokio::test]
async fn a_disabled_account_is_refused_on_the_eps_namespace_list() {
    if std::env::var("SAM_TEST_DATABASE_URL").is_err() { return }
    let (store, account) = disabled_account("dn", false).await;
    assert!(store.managed_eps_namespaces(&account).await.is_ok(), "enabled");
    disable(&store, &account).await;
    assert!(matches!(store.managed_eps_namespaces(&account).await, Err(Failure::Unauthorized)), "namespaces");
}

#[tokio::test]
async fn a_disabled_administrator_is_refused_on_the_jobs_routes() {
    if std::env::var("SAM_TEST_DATABASE_URL").is_err() { return }
    let (store, account) = disabled_account("dj", true).await;
    assert!(store.list_jobs(&account).await.is_ok(), "enabled");
    disable(&store, &account).await;
    assert!(matches!(store.list_jobs(&account).await, Err(Failure::AdminRequired)), "jobs list");
    assert!(matches!(store.run_job_now(&account, "no-such-job").await, Err(Failure::AdminRequired)), "job run");
}

#[tokio::test]
async fn compat_import_checks_obs_privilege_and_keeps_obs_and_project_atomic() {
    let _global_security = GLOBAL_SECURITY_TEST.lock().await;
    use sam_commands::{Command, Session, obs_import::FileRequest};
    use sam_domain::{
        global_security::{Change as SecurityChange, GlobalProfile, UserObs},
        obs::{Change as ObsChange, Directory, ImportPolicy, Node},
    };
    use std::collections::{BTreeMap, BTreeSet};

    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("refia{pid}"), true).await;
    let mut editor = new_account(&store, &format!("refie{pid}"), false).await;
    editor.global = Some("edit_obs");
    let reader = new_account(&store, &format!("refir{pid}"), false).await;
    let parent = format!("compat-import-{pid}");
    let project = format!("RUN7-N5-{pid}");
    let obs = store.read_obs(&admin).await.unwrap();
    store.commit_obs(&admin, &ObsChange {
        expected_revision: obs["revision"].as_i64().unwrap(),
        upsert: BTreeMap::from([(parent.clone(), Node { name: parent.clone(), ..Default::default() })]),
..Default::default()
    }).await.unwrap();
    let security = store.read_global_security(&admin).await.unwrap();
    let profile = format!("Import OBS {pid}");
    let change = SecurityChange {
        expected_revision: security["settings"]["revision"].as_i64().unwrap(),
        profiles: BTreeMap::from([(profile.clone(), GlobalProfile {
            superuser: false, privileges: BTreeSet::from(["edit_obs".into()]),
        })]),
        accounts: BTreeMap::from([(editor.id.clone(), Some(profile))]),
        add_user_obs: vec![UserObs { account: reader.id.clone(), obs: parent.clone(), profile: "Viewer".into() }],
..Default::default()
    };
    let hash = store.preview_global_security(&admin, &change).await.unwrap()["preview_sha256"].as_str().unwrap().to_owned();
    store.commit_global_security(&admin, &PreviewCommit { request: change, preview_sha256: hash }).await.unwrap();

    let mut document = sam_commands::new_document(&project, "Reviewed import", "2026-01-05 08:00").unwrap();
    document.project_record.get_or_insert_with(Default::default).responsible_managers.insert("project".into(), "source-lead".into());
    let mut session = Session::new(document).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    let dir = Directory {
        nodes: BTreeMap::from([
            ("source-parent".into(), Node { name: parent.clone(), ..Default::default() }),
            ("source-lead".into(), Node { name: "Lead".into(), parent: Some("source-parent".into()), description: "Incoming".into(), seq: 1 }),
        ]),
..Default::default()
    };
    let path = std::env::temp_dir().join(format!("compat-reviewed-{pid}.xer"));
    session.export_xer_with_obs(&path, "2026-01-06", "CAD", Some(&dir)).unwrap();
    let source = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let mut request: FileRequest = serde_json::from_value(json!({
        "source":{"format":"xer","bytes":source,"encoding":"windows1252","policy":ImportPolicy::UpdateExisting},
        "context":{"automatic_scheduling":false,"level_during_scheduling":false,
            "recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true}
    })).unwrap();
    let preview = store.preview_project_import(&admin, &request).await.unwrap();
    assert!(preview.access_changes.iter().any(|change| change.account == reader.id &&
        change.after.as_ref().is_some_and(|grant| grant.obs.as_ref() == Some(&parent))));
    let before = store.read_obs(&admin).await.unwrap();
    let wrong = PreviewCommit { request: request.clone(), preview_sha256: "0".repeat(64) };
    assert!(matches!(store.commit_project_import(&admin, &wrong).await, Err(Failure::PreviewMismatch)));
    assert_eq!(store.read_obs(&admin).await.unwrap(), before);
    assert!(!store.project_catalog(&admin).await.unwrap().projects.iter().any(|p| p.id == project));
    let correct = PreviewCommit { request: request.clone(), preview_sha256: preview.preview_sha256.clone() };
    let saved = store.commit_project_import(&admin, &correct).await.unwrap();
    assert_eq!(saved.preview_sha256, preview.preview_sha256);
    assert!(store.project_catalog(&reader).await.unwrap().projects.iter().any(|p| p.id == project && p.revision == 1));

    exec(&store, "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1,$2,'Editor')",
        &[&project, &editor.id]).await;
    request.expected_revisions.insert(project.clone(), 1);
    let editor_preview = store.preview_project_import(&editor, &request).await.unwrap();
    let admin_preview = store.preview_project_import(&admin, &request).await.unwrap();
    // A lock on the replaced project refuses the Preview too, read without locking (its transaction is read-only).
    exec(&store, "INSERT INTO sam_project_locks (project_id, kind, holder_account_id, base_revision) VALUES ($1, 'exclusive', $2, 1)",
        &[&project, &admin.id]).await;
    assert!(matches!(store.preview_project_import(&admin, &request).await, Err(Failure::ProjectLocked(_))));
    exec(&store, "DELETE FROM sam_project_locks WHERE project_id = $1", &[&project]).await;
    let security = store.read_global_security(&admin).await.unwrap();
    let change = SecurityChange {
        expected_revision: security["settings"]["revision"].as_i64().unwrap(),
        accounts: BTreeMap::from([(editor.id.clone(), None)]),
..Default::default()
    };
    let hash = store.preview_global_security(&admin, &change).await.unwrap()["preview_sha256"].as_str().unwrap().to_owned();
    store.commit_global_security(&admin, &PreviewCommit { request: change, preview_sha256: hash }).await.unwrap();
    let before = store.read_obs(&admin).await.unwrap();
    let denied = PreviewCommit { request: request.clone(), preview_sha256: editor_preview.preview_sha256 };
    assert!(matches!(store.commit_project_import(&editor, &denied).await, Err(Failure::AdminRequired)));
    assert_eq!(store.read_obs(&admin).await.unwrap(), before);
    assert!(store.project_catalog(&reader).await.unwrap().projects.iter().any(|p| p.id == project && p.revision == 1));
    let fresh = store.preview_project_import(&admin, &request).await.unwrap();
    assert_ne!(fresh.preview_sha256, admin_preview.preview_sha256);
    let replacement = PreviewCommit { request, preview_sha256: fresh.preview_sha256 };
    store.commit_project_import(&admin, &replacement).await.unwrap();
    let stale = PreviewCommit { preview_sha256: admin_preview.preview_sha256, request: replacement.request };
    assert!(matches!(store.commit_project_import(&admin, &stale).await, Err(Failure::GroupConflict { revision: 2, .. })));
    assert_eq!(store.read_obs(&admin).await.unwrap(), before);
    assert!(store.project_catalog(&reader).await.unwrap().projects.iter().any(|p| p.id == project && p.revision == 2));
}

/// r35-B (extends `compat_import_checks_obs_privilege_and_keeps_obs_and_project_atomic`, same helpers): a project ID the
/// server already stores is refused as before, and with `new_copies` it is added as a new project ID-1, then ID-2.
#[tokio::test]
async fn compat_import_of_a_stored_id_adds_a_copy_when_asked() {
    let _global_security = GLOBAL_SECURITY_TEST.lock().await;
    use sam_commands::{Command, Session, obs_import::FileRequest};
    use std::collections::BTreeMap;

    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("cpya{pid}"), true).await;
    let project = format!("R35B-{pid}");
    let mut session = Session::new(sam_commands::new_document(&project, "Update", "2026-01-05 08:00").unwrap()).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    let path = std::env::temp_dir().join(format!("r35b-copy-{pid}.xer"));
    session.export_xer_with_obs(&path, "2026-01-06", "CAD", None).unwrap();
    let source = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let context = serde_json::json!({"automatic_scheduling":false,"level_during_scheduling":false,
        "recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true});
    let request = |copies: &[&str]| -> FileRequest {
        let mut value = serde_json::json!({"source":{"format":"xer","bytes":source,"encoding":"windows1252","policy":"keep_existing"},"context":context});
        if !copies.is_empty() {
            value["new_copies"] = serde_json::json!(copies);
        }
        serde_json::from_value(value).unwrap()
    };
    let commit = |request: FileRequest| {
        let store = &store;
        let admin = &admin;
        async move {
            let preview = store.preview_project_import(admin, &request).await?;
            store.commit_project_import(admin, &PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await
        }
    };
    commit(request(&[])).await.unwrap();
    // The stored ID with no copy asked for is refused, as before.
    assert!(matches!(commit(request(&[])).await, Err(Failure::Invalid(_))));
    let first = commit(request(&[&project])).await.unwrap();
    assert!(first.import.projects.iter().any(|p| p.project == format!("{project}-1")), "{:?}", first.import.notes);
    assert!(first.import.notes.iter().any(|n| n.contains(&format!("new project {project}-1"))));
    let second = commit(request(&[&project])).await.unwrap();
    assert!(second.import.projects.iter().any(|p| p.project == format!("{project}-2")));
    let ids: BTreeMap<String, i64> = store.project_catalog(&admin).await.unwrap().projects.into_iter().map(|p| (p.id, p.revision)).collect();
    for id in [project.clone(), format!("{project}-1"), format!("{project}-2")] {
        assert_eq!(ids.get(&id), Some(&1), "{id} is stored at revision 1");
    }
}

/// r36-A: one file of two projects the server already stores, in one request: the first is replaced (`expected_revisions`)
/// and the second added as a copy (`new_copies`). The first gets revision 2, the second stays at revision 1 and its copy
/// appears as ID-1, all in one commit.
#[tokio::test]
async fn compat_import_can_replace_one_stored_project_and_copy_another_in_one_request() {
    let _global_security = GLOBAL_SECURITY_TEST.lock().await;
    use sam_commands::{Command, Session, obs_import::FileRequest};
    use std::collections::BTreeMap;

    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("mixa{pid}"), true).await;
    let (first, second) = (format!("R36A1-{pid}"), format!("R36A2-{pid}"));
    let mut parts = Vec::new();
    for id in [&first, &second] {
        let mut session = Session::new(sam_commands::new_document(id, "Update", "2026-01-05 08:00").unwrap()).unwrap();
        session.execute(Command::UpsertActivity {
            previous_id: None, id: "A1000".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8,
        }).unwrap();
        let path = std::env::temp_dir().join(format!("r36a-mix-{id}.xer"));
        session.export_xer_with_obs(&path, "2026-01-06", "CAD", None).unwrap();
        parts.push((id.clone(), std::fs::read(&path).unwrap()));
        std::fs::remove_file(path).unwrap();
    }
    let source = sam_commands::obs_import::join_xer_files(&parts).unwrap();
    let context = serde_json::json!({"automatic_scheduling":false,"level_during_scheduling":false,
        "recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true});
    let request = |revisions: BTreeMap<String, i64>, copies: &[&str]| -> FileRequest {
        let mut value = serde_json::json!({"source":{"format":"xer","bytes":source,"encoding":"windows1252","policy":"keep_existing"},"context":context});
        if !revisions.is_empty() {
            value["expected_revisions"] = serde_json::json!(revisions);
        }
        if !copies.is_empty() {
            value["new_copies"] = serde_json::json!(copies);
        }
        serde_json::from_value(value).unwrap()
    };
    let commit = |request: FileRequest| {
        let store = &store;
        let admin = &admin;
        async move {
            let preview = store.preview_project_import(admin, &request).await?;
            store.commit_project_import(admin, &PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await
        }
    };
    commit(request(BTreeMap::new(), &[])).await.unwrap();
    let mixed = commit(request(BTreeMap::from([(first.clone(), 1)]), &[&second])).await.unwrap();
    assert!(mixed.import.projects.iter().any(|p| p.project == format!("{second}-1") && p.expected_revision == 0), "{:?}", mixed.import.notes);
    assert!(mixed.import.projects.iter().any(|p| p.project == first && p.expected_revision == 1));
    let ids: BTreeMap<String, i64> = store.project_catalog(&admin).await.unwrap().projects.into_iter().map(|p| (p.id, p.revision)).collect();
    assert_eq!(ids.get(&first), Some(&2), "the replaced project has a new revision");
    assert_eq!(ids.get(&second), Some(&1), "the copied project's stored one is unchanged");
    assert_eq!(ids.get(&format!("{second}-1")), Some(&1), "its copy is a new project");
    assert!(!ids.contains_key(&format!("{first}-1")), "the replaced project got no copy");
}

#[tokio::test]
async fn xlsx_and_template_privileges_are_independent_and_rechecked_at_commit() {
    use crate::{authz::{Need, route_global}, store::ProjectAccess};
    use sam_commands::{
        Command, Session,
        exchange_templates::{Change, Definition, ExcelTemplate, Family, Key, Request, Scope},
        obs_import::{FileRequest, FileSource},
    };
    use sam_domain::global_security::{
        Change as SecurityChange, EDIT_EXCEL_TEMPLATES, EDIT_LEGACY_TEMPLATES,
        EDIT_PROJECT_TEMPLATES, GlobalProfile, IMPORT_XLSX,
    };
    use std::collections::BTreeMap;

    let Some(store) = Store::connect_test_database().await else { return };
    let _global_security = GLOBAL_SECURITY_TEST.lock().await;
    let pid = std::process::id();
    let admin = new_account(&store, &format!("xladmin{pid}"), true).await;
    let importer = new_account(&store, &format!("xlreader{pid}"), false).await;
    let excel = new_account(&store, &format!("xleditor{pid}"), false).await;
    let other = new_account(&store, &format!("xlother{pid}"), false).await;
    let legacy = new_account(&store, &format!("xllegacy{pid}"), false).await;
    let revision = store.read_global_security(&admin).await.unwrap()["settings"]["revision"].as_i64().unwrap();
    let change = SecurityChange {
        expected_revision: revision,
        profiles: [
            (IMPORT_XLSX, &importer),
            (EDIT_EXCEL_TEMPLATES, &excel),
            (EDIT_PROJECT_TEMPLATES, &other),
            (EDIT_LEGACY_TEMPLATES, &legacy),
        ].into_iter().map(|(privilege, account)| (account.id.clone(), GlobalProfile {
            superuser: false, privileges: [privilege.to_owned()].into_iter().collect(),
        })).collect(),
        accounts: [&importer, &excel, &other, &legacy].into_iter()
.map(|account| (account.id.clone(), Some(account.id.clone()))).collect(),
..Default::default()
    };
    let reviewed = store.preview_global_security(&admin, &change).await.unwrap();
    let hash = reviewed["preview_sha256"].as_str().unwrap().to_owned();
    let wrong = PreviewCommit { request: change.clone(), preview_sha256: "0".repeat(64) };
    assert!(matches!(store.commit_global_security(&admin, &wrong).await, Err(Failure::PreviewMismatch)));
    let apply = PreviewCommit { request: change, preview_sha256: hash };
    let saved = store.commit_global_security(&admin, &apply).await.unwrap();
    assert_eq!(saved["settings"], reviewed["settings"]);
    assert_eq!(store.read_global_security(&admin).await.unwrap()["settings"], saved["settings"]);
    assert!(store.commit_global_security(&admin, &apply).await.is_err());

    let revision = store.read_exchange_templates(&excel).await.unwrap().revision;
    let definition = |name| Definition::Excel(ExcelTemplate::parse(
        &serde_json::to_vec(&json!({
            "profile": "sam-xlsx-template-v1", "name": name,
            "sheets": [{"table": "TASK", "columns": [{"field": "task_id", "required": true}]}]
        })).unwrap(),
).unwrap());
    let excel_key = Key { family: Family::Excel, scope: Scope::Personal, name: format!("Work list {pid}") };
    let excel_request = Request { expected_revision: revision, change: Change::Create {
        key: excel_key.clone(), definition: definition("Activity List"),
    }};
    let msp_request = Request { expected_revision: revision, change: Change::Create {
        key: Key { family: Family::Microsoft, scope: Scope::Shared, name: format!("Microsoft {pid}") },
        definition: Definition::Microsoft(Default::default()),
    }};
    let reference_request = Request { expected_revision: revision, change: Change::Create {
        key: Key { family: Family::Compat, scope: Scope::Shared, name: format!("The standard {pid}") },
        definition: Definition::Compat(Default::default()),
    }};
    assert!(matches!(store.preview_exchange_template(&importer, &excel_request).await, Err(Failure::GlobalPrivilegeRequired(_))));
    assert!(matches!(store.preview_exchange_template(&other, &excel_request).await, Err(Failure::GlobalPrivilegeRequired(_))));
    assert!(matches!(store.preview_exchange_template(&excel, &msp_request).await, Err(Failure::GlobalPrivilegeRequired(_))));
    for request in [&excel_request, &msp_request, &reference_request] {
        assert!(store.preview_exchange_template(&legacy, request).await.is_ok());
    }
    assert!(store.preview_exchange_template(&other, &msp_request).await.is_ok());
    assert!(store.preview_exchange_template(&other, &reference_request).await.is_ok());
    let template_preview = store.preview_exchange_template(&excel, &excel_request).await.unwrap();
    let wrong = PreviewCommit { request: excel_request.clone(), preview_sha256: "0".repeat(64) };
    assert!(matches!(store.commit_exchange_template(&excel, &wrong).await, Err(Failure::PreviewMismatch)));
    assert_eq!(store.read_exchange_templates(&excel).await.unwrap().revision, revision);
    let approval = PreviewCommit { request: excel_request, preview_sha256: template_preview.preview_sha256 };
    let template_saved = store.commit_exchange_template(&excel, &approval).await.unwrap();
    assert_eq!(template_saved.preview_sha256, approval.preview_sha256);
    assert!(store.commit_exchange_template(&excel, &approval).await.is_err());
    let reopened = store.read_exchange_templates(&excel).await.unwrap();
    assert!(reopened.entries.iter().any(|entry| entry.key == excel_key));
    assert!(!store.read_exchange_templates(&other).await.unwrap().entries.iter().any(|entry| entry.key == excel_key));
    let shared_key = Key { scope: Scope::Shared, ..excel_key.clone() };
    let copy = Request { expected_revision: reopened.revision, change: Change::Copy {
        from: excel_key.clone(), key: shared_key.clone(),
    }};
    let copy_preview = store.preview_exchange_template(&excel, &copy).await.unwrap();
    let copied = store.commit_exchange_template(&excel, &PreviewCommit {
        request: copy, preview_sha256: copy_preview.preview_sha256,
    }).await.unwrap();
    assert!(store.read_exchange_templates(&importer).await.unwrap().entries.iter().any(|entry| entry.key == shared_key));
    let edit = Request { expected_revision: copied.revision, change: Change::Edit {
        key: shared_key.clone(), definition: definition("Activity Keys"),
    }};
    let edit_preview = store.preview_exchange_template(&excel, &edit).await.unwrap();
    let updated = store.commit_exchange_template(&excel, &PreviewCommit {
        request: edit, preview_sha256: edit_preview.preview_sha256,
    }).await.unwrap();
    let remove = Request { expected_revision: updated.revision, change: Change::Delete { key: shared_key.clone() } };
    let preview = store.preview_exchange_template(&excel, &remove).await.unwrap();
    let removed = store.commit_exchange_template(&excel, &PreviewCommit {
        request: remove, preview_sha256: preview.preview_sha256,
    }).await.unwrap();
    let copy = Request { expected_revision: removed.revision, change: Change::Copy { from: excel_key, key: shared_key } };
    let copy_preview = store.preview_exchange_template(&excel, &copy).await.unwrap();

    let id = format!("XLSX{pid}");
    let document = sam_commands::new_document(&id, "Workbook", "2030-01-07 08:00").unwrap();
    let mut session = Session::new(document).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "A100".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    let fixture = std::env::temp_dir().join(format!("sam-xlsx-grant-{pid}.xlsx"));
    session.export_xlsx(&fixture, "2030-01-08", "CAD").unwrap();
    let bytes = std::fs::read(&fixture).unwrap();
    std::fs::remove_file(&fixture).unwrap();
    let request: FileRequest = serde_json::from_value(json!({
        "source":{"format":"xlsx","bytes":bytes},
        "context":{"automatic_scheduling":false,"level_during_scheduling":false,
            "recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true}
    })).unwrap();
    assert!(matches!(request.source, FileSource::Xlsx { .. }));
    assert!(matches!(store.preview_project_import(&excel, &request).await, Err(Failure::GlobalPrivilegeRequired(_))));
    let workbook_preview = store.preview_project_import(&importer, &request).await.unwrap();
    let wrong = PreviewCommit { request: request.clone(), preview_sha256: "0".repeat(64) };
    assert!(matches!(store.commit_project_import(&importer, &wrong).await, Err(Failure::PreviewMismatch)));
    assert!(!store.project_catalog(&importer).await.unwrap().projects.iter().any(|project| project.id == id));
    let workbook_approval = PreviewCommit { request: request.clone(), preview_sha256: workbook_preview.preview_sha256 };
    assert_eq!(store.commit_project_import(&importer, &workbook_approval).await.unwrap().preview_sha256, workbook_approval.preview_sha256);
    let reopened = store.load(&id, &importer, ProjectAccess::FullRead).await.unwrap().project;
    assert_eq!(reopened.revision, 1);
    assert_eq!(reopened.state.document.input.activities[0].id, "A100");
    assert!(store.preview_project_import(&importer, &request).await.is_err());

    let target = format!("WB{pid}");
    let document = sam_commands::new_document(&target, "WBS Import", "2030-01-07 08:00").unwrap();
    let session = Session::new(document.clone()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
    store.set_profile(&target, &importer.id, "Viewer").await.unwrap();
    let mut wbs_actor = importer.needing(Need::Project(Privilege::EditActivities));
    wbs_actor.global = route_global("/api/v1/projects/{id}/wbs-xlsx");
    assert!(matches!(store.load(&target, &wbs_actor, ProjectAccess::Write).await, Err(Failure::PrivilegeRequired { .. })));
    store.set_profile(&target, &importer.id, "Editor").await.unwrap();
    let saved_wbs = store.load(&target, &wbs_actor, ProjectAccess::Write).await.unwrap().project;
    let mut workbook = document;
    workbook.input.wbs.push(sam_domain::schedule::Wbs { id: "C".into(), parent: Some("ROOT".into()) });
    // Every WBS node has exactly one name (validation.rs); a node without one is not a valid document.
    workbook.wbs_names.insert("C".into(), "Civil".into());
    Session::new(workbook).unwrap().export_wbs_xlsx(&fixture).unwrap();
    let workbook = std::fs::read(&fixture).unwrap();
    std::fs::remove_file(&fixture).unwrap();
    let request = sam_commands::wbs_xlsx::Request { expected_revision: saved_wbs.revision, workbook };
    let (staged, _) = sam_commands::wbs_xlsx::stage(saved_wbs, &request).unwrap();

    let revision = store.read_global_security(&admin).await.unwrap()["settings"]["revision"].as_i64().unwrap();
    let revoke = SecurityChange { expected_revision: revision, accounts: BTreeMap::from([
        (excel.id.clone(), None), (importer.id.clone(), None),
    ]), ..Default::default() };
    let hash = store.preview_global_security(&admin, &revoke).await.unwrap()["preview_sha256"].as_str().unwrap().to_owned();
    store.commit_global_security(&admin, &PreviewCommit { request: revoke, preview_sha256: hash }).await.unwrap();
    let approval = PreviewCommit { request: copy, preview_sha256: copy_preview.preview_sha256 };
    assert!(matches!(store.commit_exchange_template(&excel, &approval).await, Err(Failure::GlobalPrivilegeRequired(_))));
    assert_eq!(store.read_exchange_templates(&excel).await.unwrap().revision, removed.revision);
    assert!(matches!(store.commit_project_import(&importer, &workbook_approval).await, Err(Failure::GlobalPrivilegeRequired(_))));
    assert_eq!(store.load(&id, &importer, ProjectAccess::FullRead).await.unwrap().project.revision, 1);
    assert!(matches!(store.save_checked(&target, &wbs_actor, staged.revision(), staged.state().clone(), true).await,
        Err(Failure::GlobalPrivilegeRequired(_))));
    assert_eq!(store.load(&target, &importer, ProjectAccess::FullRead).await.unwrap().project.revision, 1);
}

// ---- security profiles (A5) ----
use crate::authz::{Privilege, authorize_project};
use crate::profiles::ProfileRequest;
use sam_commands::lan::PreviewCommit;
use serde_json::{Value, json};

#[tokio::test]
async fn cpp_template_commit_refuses_revoked_manager_and_mismatched_approval() {
    use sam_domain::cpp::{Change, Edit, Field, Mapping, Template};
    let Some(store) = Store::connect_test_database().await else { return };
    let manager = new_account(&store, &format!("cx{}", std::process::id()), true).await;
    let before = store.cpp_templates(&manager).await.unwrap();
    let mut template = Template::draft("2026-11-16".into());
    template.name = format!("CPP Permission {}", std::process::id());
    template.parsid = "PARSID".into();
    template.fields.insert(Field::Cam, Mapping::Constant { value: "Doe Jane".into() });
    let request = Change { expected_revision: before.revision, edit: Edit::Create { template } };
    let preview = store.preview_cpp_templates(&manager, &request).await.unwrap();
    let wrong = PreviewCommit { request: request.clone(), preview_sha256: "wrong".into() };
    assert!(matches!(store.commit_cpp_templates(&manager, &wrong).await, Err(Failure::PreviewMismatch)));
    assert_eq!(store.cpp_templates(&manager).await.unwrap(), before);
    exec(&store, "DELETE FROM sam_admins WHERE account_id = $1", &[&manager.id]).await;
    let approval = PreviewCommit { request, preview_sha256: preview.preview_sha256 };
    assert!(matches!(store.commit_cpp_templates(&manager, &approval).await, Err(Failure::AdminRequired)));
    assert_eq!(store.cpp_templates(&manager).await.unwrap(), before);
}

async fn project_with(store: &Store, project: &str, account: &str, profile: &str) {
    store.pool().get().await.unwrap().batch_execute(&format!(
        "BEGIN; INSERT INTO sam_projects (project_id, head_revision) VALUES ('{project}', 1);
         INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ('{project}', 1, '{{}}'::bytea);
         INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ('{project}', '{account}', '{profile}'); COMMIT;"
)).await.unwrap();
}

#[tokio::test]
async fn reviewed_baseline_updates_conversion_and_reports_recheck_permissions() {
    use crate::{authz::Need, store::ProjectAccess};
    use sam_commands::{Session, baseline_conversion as conversion, baseline_network as network, shared_reports as reports};
    use sam_domain::{layouts::ActivityLayout, reports::ReportDefinition};
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let mut actor = new_account(&store, &format!("base{pid}"), false).await;
    actor.need = Need::Project(Privilege::EditBaselines);
    let owner = format!("R7-BL-O-{pid}");
    let source_a = format!("R7-BL-A-{pid}");
    let source_b = format!("R7-BL-B-{pid}");
    let grant = "INSERT INTO sam_project_memberships(project_id,account_id,profile) VALUES($1,$2,'Editor')";
    for id in [&owner, &source_a, &source_b] {
        let s = Session::new(sam_commands::new_document(id, id, "2036-03-03 08:00").unwrap()).unwrap();
        store.seed(s.state().clone()).await.unwrap();
        exec(&store, grant, &[id, &actor.id]).await;
    }
    let initial = store.load(&owner, &actor, ProjectAccess::FullRead).await.unwrap().project;
    let capture = network::Request { expected_revision: 1, changes: vec![network::Change::Capture { name: "Frozen".into() }] };
    let captured = network::preview(initial, &capture).unwrap().0;
    let id = captured.baseline_report.captured_id.clone().unwrap();
    let committed = store.commit_baseline_maintenance(&owner, &actor, PreviewCommit {
        request: capture, preview_sha256: captured.preview_sha256,
    }).await.unwrap();
    let update = network::Request { expected_revision: 2, changes: vec![network::Change::Update { id, options: None }] };
    let preview = network::preview(committed, &update).unwrap().0;
    let approval = PreviewCommit { request: update, preview_sha256: preview.preview_sha256 };
    let wrong = PreviewCommit { request: approval.request.clone(), preview_sha256: "wrong".into() };
    assert!(matches!(store.commit_baseline_maintenance(&owner, &actor, wrong).await, Err(Failure::PreviewMismatch)));
    let change_role = "UPDATE sam_project_memberships SET profile=$3 WHERE project_id=$1 AND account_id=$2";
    exec(&store, change_role, &[&owner, &actor.id, &"Viewer"]).await;
    assert!(store.commit_baseline_maintenance(&owner, &actor, approval.clone()).await.is_err());
    exec(&store, change_role, &[&owner, &actor.id, &"Editor"]).await;
    assert_eq!(store.load(&owner, &actor, ProjectAccess::FullRead).await.unwrap().project.revision, 2);
    let saved = store.commit_baseline_maintenance(&owner, &actor, approval.clone()).await.unwrap();
    assert_eq!(serde_json::to_value(&saved.state).unwrap(), serde_json::to_value(&preview.project.state).unwrap());
    assert!(matches!(store.commit_baseline_maintenance(&owner, &actor, approval).await, Err(Failure::Conflict(3))));
    let request = conversion::Request {
        expected_revision: 3,
        sources: std::collections::BTreeMap::from([(source_a.clone(), 1), (source_b.clone(), 1)]),
    };
    let reviewed = store.preview_baseline_conversion(&owner, &actor, request.clone()).await.unwrap();
    let approval = PreviewCommit { request, preview_sha256: reviewed.preview_sha256 };
    exec(&store, change_role, &[&source_b, &actor.id, &"Viewer"]).await;
    assert!(store.commit_baseline_conversion(&owner, &actor, approval.clone()).await.is_err());
    exec(&store, change_role, &[&source_b, &actor.id, &"Editor"]).await;
    assert_eq!(store.load(&owner, &actor, ProjectAccess::FullRead).await.unwrap().project.revision, 3);
    assert!(store.load(&source_a, &actor, ProjectAccess::FullRead).await.is_ok());
    let saved = store.commit_baseline_conversion(&owner, &actor, approval).await.unwrap();
    assert_eq!(saved.state.baselines.len(), 3);
    assert!(store.load(&source_a, &actor, ProjectAccess::FullRead).await.is_err());
    let history = store.pool().get().await.unwrap().query_one(
        "SELECT count(*) FROM sam_project_revisions WHERE project_id=$1", &[&source_a],
).await.unwrap().get::<_, i64>(0);
    assert_eq!(history, 1);

    actor.need = Need::Project(Privilege::EditLayouts);
    let mut definition = ReportDefinition::new("Frozen report", ActivityLayout::default());
    definition.header = "Baseline {bl_project.name}".into();
    let request = reports::Request { name: "Frozen".into(), expected_revision: 0, action: reports::Action::Save { definition } };
    let review = store.reports_preview(&owner, &actor, request.clone()).await.unwrap();
    assert!(matches!(store.save_report_review(&owner, &actor, request.clone(), Some("bad")).await, Err(Failure::PreviewMismatch)));
    exec(&store, change_role, &[&owner, &actor.id, &"Viewer"]).await;
    assert!(store.save_report_review(&owner, &actor, request.clone(), Some(&review.preview_sha256)).await.is_err());
    assert!(store.reports_list(&owner, &actor).await.unwrap().records.is_empty());
    exec(&store, change_role, &[&owner, &actor.id, &"Editor"]).await;
    let receipt = store.save_report_review(&owner, &actor, request.clone(), Some(&review.preview_sha256)).await.unwrap();
    assert_eq!(receipt, review.receipt);
    assert!(store.save_report_review(&owner, &actor, request, Some(&review.preview_sha256)).await.is_err());
    assert_eq!(store.reports_list(&owner, &actor).await.unwrap().records.len(), 1);
}

fn profile_request(action: &str, name: &str, revision: i64, privileges: Option<&[&str]>) -> ProfileRequest {
    serde_json::from_value(json!({"action": action, "profile_name": name, "expected_revision": revision,
        "privileges": privileges.map(|p| p.to_vec())})).unwrap()
}

async fn commit(store: &Store, actor: &Account, request: ProfileRequest) -> Result<Value, Failure> {
    let preview = store.preview_profile(actor, &request).await?;
    let sha = preview["preview_sha256"].as_str().unwrap().to_string();
    store.commit_profile(actor, &PreviewCommit { request, preview_sha256: sha }).await
}

async fn authorize(store: &Store, account: &Account, project: &str, privilege: Privilege, lock: bool) -> Result<crate::authz::Held, Failure> {
    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    let held = authorize_project(&tx, account, project, privilege, lock).await;
    tx.commit().await.unwrap();
    held
}

/// The built-in rows and the one named profile, as text. Other tests create their own profiles at the same time.
async fn profile_rows(store: &Store, name: &str) -> String {
    let client = store.pool().get().await.unwrap();
    client.query_one("SELECT coalesce(string_agg(p::text, '|' ORDER BY profile_name), '') FROM sam_security_profiles p WHERE builtin OR profile_name = $1", &[&name]).await.unwrap().get(0)
}

#[tokio::test]
async fn every_privilege_is_enforced_by_the_central_function_for_a_profile_that_lacks_it_and_one_that_holds_it() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("pa{pid}"), true).await;
    for privilege in Privilege::ALL.into_iter().filter(|p| *p != Privilege::View) {
        let tag = privilege.id().replace('_', "");
        let holds = format!("holds {tag} {pid}");
        let lacks = format!("lacks {tag} {pid}");
        let only: Vec<&str> = vec!["view", privilege.id()];
        let others: Vec<&str> = Privilege::ALL.iter().filter(|p| **p != privilege).map(|p| p.id()).collect();
        commit(&store, &admin, profile_request("create", &holds, 0, Some(&only))).await.unwrap();
        commit(&store, &admin, profile_request("create", &lacks, 0, Some(&others))).await.unwrap();
        let a_holds = new_account(&store, &format!("h{tag}{pid}"), false).await;
        let a_lacks = new_account(&store, &format!("l{tag}{pid}"), false).await;
        let project = format!("PJ-{tag}-{pid}");
        project_with(&store, &project, &a_holds.id, &holds).await;
        exec(&store, "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, $3)", &[&project, &a_lacks.id, &lacks]).await;
        let held = authorize(&store, &a_holds, &project, privilege, true).await.unwrap();
        assert_eq!(held.profile, holds);
        // Holding exactly view plus this privilege grants no other write privilege.
        for other in Privilege::ALL.into_iter().filter(|o| *o != privilege && *o != Privilege::View) {
            assert!(matches!(authorize(&store, &a_holds, &project, other, false).await, Err(Failure::PrivilegeRequired { privilege: p, .. }) if p == other),
                "{} must not grant {}", privilege.id(), other.id());
        }
        match authorize(&store, &a_lacks, &project, privilege, true).await {
            Err(Failure::PrivilegeRequired { privilege: p, view_only: false, profile }) => { assert_eq!(p, privilege); assert_eq!(profile, lacks); }
            other => panic!("{}: expected a refusal naming the privilege, got {:?}", privilege.id(), other.err()),
        }
        assert!(authorize(&store, &a_lacks, &project, Privilege::View, false).await.is_ok());
    }
}

#[tokio::test]
async fn the_built_in_profiles_carry_their_expected_roles_and_cannot_be_changed_or_deleted() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("bi{pid}"), true).await;
    let viewer = new_account(&store, &format!("bv{pid}"), false).await;
    let editor = new_account(&store, &format!("be{pid}"), false).await;
    let project = format!("PJ-builtin-{pid}");
    project_with(&store, &project, &viewer.id, "Viewer").await;
    exec(&store, "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&project, &editor.id]).await;
    for privilege in Privilege::ALL {
        let expect_viewer = privilege == Privilege::View;
        assert_eq!(authorize(&store, &viewer, &project, privilege, false).await.is_ok(), expect_viewer, "Viewer {}", privilege.id());
        assert!(authorize(&store, &editor, &project, privilege, false).await.is_ok(), "Editor {}", privilege.id());
    }
    let viewer_error = authorize(&store, &viewer, &project, Privilege::EditActivities, false).await.err().unwrap().to_string();
    assert!(viewer_error.starts_with("This account has read-only access") && viewer_error.contains("edit activities"), "{viewer_error}");
    let before = profile_rows(&store, "").await;
    for (action, privileges) in [("edit", Some(&["view", "schedule"][..])), ("delete", None)] {
        for name in ["Viewer", "Editor", "Project Superuser"] {
            let refused = store.preview_profile(&admin, &profile_request(action, name, 1, privileges)).await.err().expect("built-in refused");
            assert!(refused.to_string().contains("built-in"), "{refused}");
            let committed = store.commit_profile(&admin, &PreviewCommit { request: profile_request(action, name, 1, privileges), preview_sha256: "0".repeat(64) }).await;
            assert!(committed.is_err());
        }
    }
    assert_eq!(before, profile_rows(&store, "").await, "the built-in rows are unchanged");
}

#[tokio::test]
async fn profile_operations_write_nothing_on_a_stale_revision_a_mismatch_a_lost_administrator_a_profile_in_use_and_a_built_in() {
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("po{pid}"), true).await;
    let admin2 = new_account(&store, &format!("pt{pid}"), true).await;
    let plain = new_account(&store, &format!("pn{pid}"), false).await;
    let name = format!("Ops {pid}");
    // Not an administrator: refused, nothing written.
    let before = profile_rows(&store, &name).await;
    let create = profile_request("create", &name, 0, Some(&["view", "edit_costs"]));
    assert!(matches!(store.preview_profile(&plain, &create).await.err(), Some(Failure::AdminRequired)));
    assert_eq!(before, profile_rows(&store, &name).await);
    // Create, then a stale expected revision on edit.
    let created = commit(&store, &admin, create.clone()).await.unwrap();
    assert_eq!(created["after"]["revision"], 1);
    assert!(store.preview_profile(&admin, &create).await.is_err(), "the name is taken");
    let stale = profile_request("edit", &name, 7, Some(&["view", "edit_costs", "edit_codes"]));
    assert!(matches!(store.preview_profile(&admin, &stale).await.err(), Some(Failure::ProfileConflict(1))));
    // The profile changes between Preview and Commit: the Commit is refused and writes nothing.
    let edit = profile_request("edit", &name, 1, Some(&["view", "edit_costs", "edit_codes"]));
    let preview = store.preview_profile(&admin, &edit).await.unwrap();
    commit(&store, &admin2, profile_request("edit", &name, 1, Some(&["view", "edit_costs", "edit_resources"]))).await.unwrap();
    let mid = profile_rows(&store, &name).await;
    let late = store.commit_profile(&admin, &PreviewCommit { request: edit.clone(), preview_sha256: preview["preview_sha256"].as_str().unwrap().into() }).await;
    assert!(matches!(late.err(), Some(Failure::ProfileConflict(2))), "a stale revision is refused at Commit");
    assert_eq!(mid, profile_rows(&store, &name).await);
    // A wrong digest.
    let edit2 = profile_request("edit", &name, 2, Some(&["view", "edit_codes"]));
    assert!(matches!(store.commit_profile(&admin, &PreviewCommit { request: edit2.clone(), preview_sha256: "0".repeat(64) }).await.err(), Some(Failure::PreviewMismatch)));
    assert_eq!(mid, profile_rows(&store, &name).await);
    // The acting administrator loses the flag between Preview and Commit.
    let preview2 = store.preview_profile(&admin, &edit2).await.unwrap();
    exec(&store, "DELETE FROM sam_admins WHERE account_id = $1", &[&admin.id]).await;
    let lost = store.commit_profile(&admin, &PreviewCommit { request: edit2, preview_sha256: preview2["preview_sha256"].as_str().unwrap().into() }).await;
    assert!(matches!(lost.err(), Some(Failure::AdminRequired)));
    assert_eq!(mid, profile_rows(&store, &name).await);
    // A profile in use cannot be deleted; an edit reaches the grant at the next check; unused, it can be deleted.
    let user = new_account(&store, &format!("pu{pid}"), false).await;
    let project = format!("PJ-ops-{pid}");
    project_with(&store, &project, &user.id, &name).await;
    let refused = store.preview_profile(&admin2, &profile_request("delete", &name, 2, None)).await.err().expect("in use");
    assert!(refused.to_string().contains("in use by 1 project grant"), "{refused}");
    assert_eq!(mid, profile_rows(&store, &name).await);
    assert!(authorize(&store, &user, &project, Privilege::EditResources, false).await.is_ok());
    commit(&store, &admin2, profile_request("edit", &name, 2, Some(&["view", "edit_codes"]))).await.unwrap();
    assert!(matches!(authorize(&store, &user, &project, Privilege::EditResources, false).await.err(), Some(Failure::PrivilegeRequired { .. })));
    exec(&store, "DELETE FROM sam_project_memberships WHERE project_id = $1", &[&project]).await;
    let deleted = commit(&store, &admin2, profile_request("delete", &name, 3, None)).await.unwrap();
    assert_eq!(deleted["saved"], true);
    assert!(store.pool().get().await.unwrap().query_opt("SELECT 1 FROM sam_security_profiles WHERE profile_name = $1", &[&name]).await.unwrap().is_none());
}

// same sign-in and membership checks as a full read, and a changed head or a body altered in the database is never served.
#[tokio::test]
async fn the_export_base_serves_only_its_own_head_to_a_member() {
    use crate::store::ProjectAccess;
    use sam_commands::{Session, xer_export::NewExportBase};
    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let actor = new_account(&store, &format!("xb{pid}"), false).await;
    let stranger = new_account(&store, &format!("xs{pid}"), false).await;
    let id = format!("R7-XB-{pid}");
    let s = Session::new(sam_commands::new_document(&id, &id, "2036-03-03 08:00").unwrap()).unwrap();
    store.seed(s.state().clone()).await.unwrap();
    exec(&store, "INSERT INTO sam_project_memberships(project_id,account_id,profile) VALUES($1,$2,'Editor')", &[&id, &actor.id]).await;
    let base = |text: &str| NewExportBase {
        mode: "calculated".into(), version: "25.12".into(), obs_sha256: "o".into(), engine_sha256: "e".into(),
        state_digest: "d".into(), report: "{}".into(), bytes: text.as_bytes().to_vec(),
    };
    assert!(store.load_export_base(&id, &actor).await.unwrap().is_none(), "none before one is stored");
    assert!(!store.store_export_base(&id, 7, base("stale")).await.unwrap(), "a base for another revision is refused");
    assert!(store.store_export_base(&id, 1, base("one")).await.unwrap());
    let served = store.load_export_base(&id, &actor).await.unwrap().unwrap();
    assert_eq!((served.revision, served.bytes.as_slice()), (1, b"one".as_slice()));
    let wire = sam_commands::xer_export::encode_base_wire(&served).unwrap();
    assert_eq!(sam_commands::xer_export::decode_base_wire(&wire).unwrap().bytes, b"one");
    let mut altered = wire.clone();
    *altered.last_mut().unwrap() ^= 1;
    assert!(sam_commands::xer_export::decode_base_wire(&altered).is_err(), "an altered body is refused by the client");
    assert!(store.load_export_base(&id, &stranger).await.is_err() || store.load_export_base(&id, &stranger).await.unwrap().is_none(),
        "a non-member is not served");
    // A save moves the head: the old base is no longer served. A save always comes in on a route that needs a write
    // privilege (Account::write_privilege refuses any other), so the save is made as the schedule-edit route makes it.
    let head = store.load(&id, &actor, ProjectAccess::FullRead).await.unwrap().project;
    let writer = actor.needing(crate::authz::Need::Project(Privilege::EditActivities));
    store.save(&id, &writer, head.revision, head.state).await.unwrap();
    assert!(store.load_export_base(&id, &actor).await.unwrap().is_none(), "stale after a save");
    assert!(store.store_export_base(&id, 2, base("two")).await.unwrap());
    assert_eq!(store.load_export_base(&id, &actor).await.unwrap().unwrap().bytes, b"two");
}

/// print a different `preview_sha256` that the Commit refused with preview_mismatch.
#[tokio::test]
async fn a_shared_import_preview_prints_one_approval_code_and_the_inner_one_commits() {
    let _global_security = GLOBAL_SECURITY_TEST.lock().await;
    use sam_commands::{Command, Session, obs_import::FileRequest};

    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("onea{pid}"), true).await;
    let project = format!("RUN8FF1-{pid}");
    let mut session = Session::new(sam_commands::new_document(&project, "One code", "2026-01-05 08:00").unwrap()).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    let path = std::env::temp_dir().join(format!("run8ff1-{pid}.xer"));
    session.export_xer_with_obs(&path, "2026-01-06", "CAD", None).unwrap();
    let source = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let context = serde_json::json!({"automatic_scheduling":false,"level_during_scheduling":false,
        "recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true});
    let request: FileRequest = serde_json::from_value(serde_json::json!({
        "source":{"format":"xer","bytes":source,"encoding":"windows1252","policy":"keep_existing"},"context":context})).unwrap();
    let preview = store.preview_project_import(&admin, &request).await.unwrap();
    assert_eq!(preview.import.preview_sha256, preview.preview_sha256, "the Preview prints two different codes");
    let inner = preview.import.preview_sha256.clone();
    store.commit_project_import(&admin, &PreviewCommit { request, preview_sha256: inner }).await.unwrap();
}

/// something. The built-in Viewer holds four items (view and the three see_ items), which the old "more than one" check
/// counted as an editor.
#[tokio::test]
async fn the_project_list_marks_a_viewer_as_not_an_editor() {
    let _global_security = GLOBAL_SECURITY_TEST.lock().await;
    use sam_commands::{Command, Session, obs_import::FileRequest};

    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("eg{pid}a"), true).await;
    let viewer = new_account(&store, &format!("eg{pid}v"), false).await;
    let editor = new_account(&store, &format!("eg{pid}e"), false).await;
    let project = format!("RUN8FF3-{pid}");
    let mut session = Session::new(sam_commands::new_document(&project, "Editor grant", "2026-01-05 08:00").unwrap()).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    let path = std::env::temp_dir().join(format!("run8ff3-{pid}.xer"));
    session.export_xer_with_obs(&path, "2026-01-06", "CAD", None).unwrap();
    let source = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let context = serde_json::json!({"automatic_scheduling":false,"level_during_scheduling":false,
        "recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true});
    let request: FileRequest = serde_json::from_value(serde_json::json!({
        "source":{"format":"xer","bytes":source,"encoding":"windows1252","policy":"keep_existing"},"context":context})).unwrap();
    let preview = store.preview_project_import(&admin, &request).await.unwrap();
    store.commit_project_import(&admin, &PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await.unwrap();
    exec(&store, "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Viewer')", &[&project, &viewer.id]).await;
    exec(&store, "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&project, &editor.id]).await;
    for (who, want, why) in [(&viewer, Some(false), "a Viewer is not an editor"), (&editor, Some(true), "an Editor is")] {
        let grant = store.project_catalog(who).await.unwrap().projects.into_iter().find(|p| p.id == project).map(|p| p.editor_grant);
        assert_eq!(grant, want, "{why}");
    }
}

/// Round 2 R3 finding 4: a project imported with "schedule automatically" on has its calculation at revision 1, as every
/// later save has it.
#[tokio::test]
async fn an_imported_project_set_to_schedule_automatically_is_calculated_at_revision_one() {
    let _global_security = GLOBAL_SECURITY_TEST.lock().await;
    use sam_commands::{Command, Session, obs_import::FileRequest};

    let Some(store) = Store::connect_test_database().await else { return };
    let pid = std::process::id();
    let admin = new_account(&store, &format!("r2auto{pid}"), true).await;
    let project = format!("R2AUTO-{pid}");
    let mut session = Session::new(sam_commands::new_document(&project, "Auto", "2026-01-05 08:00").unwrap()).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    let path = std::env::temp_dir().join(format!("r2auto-{pid}.xer"));
    session.export_xer_with_obs(&path, "2026-01-06", "CAD", None).unwrap();
    let source = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let context = serde_json::json!({"automatic_scheduling":true,"level_during_scheduling":false,
        "recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true});
    let request: FileRequest = serde_json::from_value(serde_json::json!({
        "source":{"format":"xer","bytes":source,"encoding":"windows1252","policy":"keep_existing"},"context":context})).unwrap();
    let preview = store.preview_project_import(&admin, &request).await.unwrap();
    store.commit_project_import(&admin, &PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await.unwrap();
    let saved = store.load(&project, &admin, super::ProjectAccess::FullRead).await.unwrap().project;
    assert_eq!(saved.revision, 1);
    assert!(saved.state.document.settings.automatic_scheduling);
    assert!(saved.state.calculation.is_some(), "the first revision of an automatic project carries its calculation");
}
