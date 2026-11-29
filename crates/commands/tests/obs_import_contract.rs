//! Run with the deferred A2 acceptance checks.
use sam_commands::{Command, Session, obs_import, xer_import_actions};
use sam_domain::{
    obs::{Change, Directory, ImportPolicy, Node},
};
use sam_exchange::{TextEncoding, project_export, project_import};
use sam_storage::Workspace;
use std::{collections::BTreeMap, path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn db() -> PathBuf {
    std::env::temp_dir().join(format!("sam-obs-import-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

fn node(name: &str, parent: Option<&str>) -> Node {
    Node { name: name.into(), parent: parent.map(str::to_owned), ..Default::default() }
}

fn xer_project() -> (project_import::Preview, Vec<u8>) {
    let mut session = Session::new(sam_commands::new_document("OBS-A2", "Manager import", "2026-01-05 08:00").unwrap()).unwrap();
    session.execute(Command::AddWbs { id: "WORK".into(), name: "Work".into(), parent: "ROOT".into() }).unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Activity".into(), wbs: "WORK".into(), duration_hours: 8,
    }).unwrap();
    let mut doc = session.document().clone();
    doc.project_record.get_or_insert_with(Default::default).responsible_managers = BTreeMap::from([
        ("project".into(), "north-lead".into()), ("wbs:WORK".into(), "south-lead".into()),
    ]);
    let directory = Directory {
        nodes: BTreeMap::from([
            ("north".into(), node("North", None)),
            ("north-lead".into(), node("Lead", Some("north"))),
            ("south".into(), node("South", None)),
            ("south-lead".into(), node("Lead", Some("south"))),
        ]),
..Default::default()
    };
    let bytes = project_export::export_with_obs(&doc, "2026-01-06", "CAD", &directory).unwrap().bytes;
    let context = project_import::ImportContext::from_settings(&doc.settings);
    let imported = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context).unwrap();
    (imported, bytes)
}

#[test]
fn same_names_under_different_parents_resolve_and_reopen_together() {
    let path = db();
    let mut store = Workspace::create(&path).unwrap();
    store.apply_obs(&Change {
        upsert: BTreeMap::from([
            ("existing-parent".into(), node("North", None)),
            ("existing-manager".into(), node("Lead", Some("existing-parent"))),
        ]),
..Default::default()
    }).unwrap();
    let before = store.obs().unwrap();
    let (imported, source) = xer_project();
    let members = vec![(0, imported.document)];
    let preview = obs_import::preview(&store, &members).unwrap().unwrap();
    assert!(preview.notes.is_empty());
    assert_eq!(preview.projects[0].managers["project"], "existing-manager");
    assert_eq!(preview.manager_paths[&preview.projects[0].managers["wbs:WORK"]], "South.Lead");
    assert_eq!(preview.additions.len(), 2);
    assert_eq!(store.obs().unwrap(), before);
    assert!(store.list().unwrap().is_empty());

    assert!(obs_import::commit(&mut store, members.clone(), "changed-preview").is_err());
    assert_eq!(store.obs().unwrap(), before);
    assert!(store.list().unwrap().is_empty());

    let receipt = obs_import::commit(&mut store, members.clone(), &preview.preview_sha256).unwrap();
    assert_eq!(receipt.preview_sha256, preview.preview_sha256);
    drop(store);
    let mut reopened = Workspace::open(&path).unwrap();
    let saved = reopened.load("OBS-A2").unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.state.document.source_xer.as_ref().unwrap().bytes, source);
    assert_eq!(saved.state.document.project_record.unwrap().responsible_managers, preview.projects[0].managers);
    let current = reopened.obs().unwrap();
    assert_eq!(current.revision, before.revision + 1);
    assert!(obs_import::commit(&mut reopened, members, &preview.preview_sha256).is_err());
    assert_eq!(reopened.obs().unwrap(), current);
    assert_eq!(reopened.load("OBS-A2").unwrap().revision, 1);
}

#[test]
fn changed_obs_refuses_the_project_and_directory_together() {
    let mut store = Workspace::create(&db()).unwrap();
    let members = vec![(0, xer_project().0.document)];
    let preview = obs_import::preview(&store, &members).unwrap().unwrap();
    let shifted = store.apply_obs(&Change {
        upsert: BTreeMap::from([("new".into(), node("Another root", None))]),
..Default::default()
    }).unwrap();
    assert!(obs_import::commit(&mut store, members, &preview.preview_sha256).is_err());
    assert_eq!(store.obs().unwrap(), shifted);
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn one_xer_approval_binds_the_report_and_manager_assignments() {
    let path = db();
    let mut store = Workspace::create(&path).unwrap();
    let mut existing = Session::new(
        sam_commands::new_document("OBS-A2", "Existing project", "2026-01-05 08:00").unwrap(),
).unwrap();
    existing.save(&mut store).unwrap();

    let (imported, source) = xer_project();
    let choices = BTreeMap::from([("OBS-A2".into(), xer_import_actions::ImportAction::Replace)]);
    let review = xer_import_actions::review(&store, std::slice::from_ref(&imported), &choices).unwrap();
    let obs = review.obs.unwrap();
    assert_eq!(obs.additions.len(), 4);
    assert_eq!(obs.projects[0].managers.len(), 2);

    let mut changed = imported.clone();
    changed.report.notes.push("Changed normalization report".into());
    assert!(xer_import_actions::commit_reviewed_at(&path, vec![changed], &choices, &review.preview_sha256).is_err());
    assert!(xer_import_actions::commit_reviewed_at(&path, vec![imported.clone()], &choices, &obs.preview_sha256).is_err());

    let other = "another planner";
    store.take_project_lock("OBS-A2", sam_storage::locks::LockKind::Exclusive, other).unwrap();
    assert!(xer_import_actions::commit_reviewed_at(&path, vec![imported.clone()], &choices, &review.preview_sha256).is_err());
    assert_eq!(store.history("OBS-A2").unwrap(), [1]);
    assert_eq!(store.obs().unwrap(), Directory::default());
    store.release_project_lock("OBS-A2", other, false).unwrap();

    let outcome = xer_import_actions::commit_reviewed_at(&path, vec![imported.clone()], &choices, &review.preview_sha256).unwrap();
    assert_eq!(outcome.imported[0].revision, 2);
    let saved = store.load("OBS-A2").unwrap();
    assert_eq!(saved.state.document.source_xer.unwrap().bytes, source);
    assert_eq!(saved.state.document.project_record.unwrap().responsible_managers, obs.projects[0].managers);
    let directory = store.obs().unwrap();
    assert_eq!(directory.nodes, obs.additions);
    assert!(xer_import_actions::commit_reviewed_at(&path, vec![imported], &choices, &review.preview_sha256).is_err());
    assert_eq!(store.obs().unwrap(), directory);
    assert_eq!(store.history("OBS-A2").unwrap(), [2, 1]);
}

#[test]
fn the_same_xer_reviews_all_manager_policies_against_a_saved_project() {
    let (incoming, _) = xer_project();
    let choices = BTreeMap::from([("OBS-A2".into(), xer_import_actions::ImportAction::Replace)]);
    for policy in ImportPolicy::ALL {
        let path = db();
        let mut store = Workspace::create(&path).unwrap();
        let mut lead = node("Lead", Some("north"));
        lead.description = "Local description".into();
        let before = store.apply_obs(&Change {
            upsert: BTreeMap::from([
                ("manual".into(), node("Manual", None)),
                ("north".into(), node("North", None)),
                ("lead".into(), lead),
            ]),
..Default::default()
        }).unwrap();
        let mut current = incoming.document.clone();
        current.project_record.get_or_insert_with(Default::default)
.responsible_managers.insert("project".into(), "manual".into());
        Session::new(current).unwrap().save(&mut store).unwrap();
        let review = xer_import_actions::review_with_policy(&store, std::slice::from_ref(&incoming), &choices, policy).unwrap();
        assert_eq!(review.policy, policy);
        let preview = review.obs.as_ref().unwrap();
        assert_eq!(preview.policy, policy);
        let project = &preview.projects[0];
        assert_eq!(project.current_managers["project"], "manual");
        assert_eq!(project.managers["project"], if policy == ImportPolicy::UpdateExisting { "lead" } else { "manual" });
        assert_eq!(preview.additions.len(), if policy == ImportPolicy::DoNotImport { 0 } else { 2 });
        assert_eq!(project.managers.contains_key("wbs:WORK"), policy != ImportPolicy::DoNotImport);
        if policy == ImportPolicy::UpdateExisting {
            assert_eq!(preview.updates["lead"].before.description, "Local description");
            assert_eq!(preview.updates["lead"].after.description, "");
        } else {
            assert!(preview.updates.is_empty());
        }
        assert!(xer_import_actions::commit_reviewed_with_policy(
            &mut store, vec![incoming.clone()], &choices, policy, "wrong",
).is_err());
        let different_policy = if policy == ImportPolicy::KeepExisting {
            ImportPolicy::DoNotImport
        } else {
            ImportPolicy::KeepExisting
        };
        assert!(xer_import_actions::commit_reviewed_with_policy(
            &mut store, vec![incoming.clone()], &choices, different_policy, &review.preview_sha256,
).is_err());
        assert_eq!(store.obs().unwrap(), before);
        assert_eq!(store.load("OBS-A2").unwrap().revision, 1);
        let committed = xer_import_actions::commit_reviewed_with_policy(
            &mut store, vec![incoming.clone()], &choices, policy, &review.preview_sha256,
).unwrap();
        assert_eq!(committed.imported[0].revision, 2);
        drop(store);
        let mut reopened = Workspace::open(&path).unwrap();
        let saved = reopened.load("OBS-A2").unwrap();
        assert_eq!(saved.revision, 2);
        assert_eq!(saved.state.document.project_record.unwrap().responsible_managers, project.managers);
        let after = reopened.obs().unwrap();
        assert_eq!(after.revision, before.revision + i64::from(policy != ImportPolicy::DoNotImport));
        assert!(xer_import_actions::commit_reviewed_with_policy(
            &mut reopened, vec![incoming.clone()], &choices, policy, &review.preview_sha256,
).is_err());
        assert_eq!(reopened.obs().unwrap(), after);
        assert_eq!(reopened.load("OBS-A2").unwrap().revision, 2);
    }
}
