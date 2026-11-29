//! N32 provider: a deferred open names every withheld note, a detail read is pinned to the revision, hydration
//! returns the whole project only at the deferred revision, and the stored project is never changed by any of it.
#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{project_payload::{Object, NOT_LOADED, Request, VERSION}, project_provider::{DetailProvider, WorkspaceProvider, hydrate_in_background}};
use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::json;

fn stored(dir: &std::path::Path) -> (std::path::PathBuf, Workspace) {
    let path = dir.join("workspace.db");
    let mut workspace = Workspace::create(&path).unwrap();
    let mut s = Session::new(new_document("PRV", "Provider", "2025-01-06 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    reviewed_seed::run(&mut s, json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"TOPIC","topic":"Topic","text":"A long note"}}));
    s.save(&mut workspace).unwrap();
    (path, workspace)
}

#[test]
fn a_deferred_open_hydrates_only_at_its_revision_and_changes_nothing_stored() {
    let temp = test_temp::TempDir::new();
    let (path, workspace) = stored(temp.path());
    let provider = WorkspaceProvider(&workspace);
    let before = workspace.load("PRV").unwrap();
    let deferred = provider.open("PRV", true).unwrap();
    let whole = provider.open("PRV", false).unwrap();
    assert!(whole.large_text.is_none());
    let deferral = deferred.large_text.expect("a deferral");
    assert_eq!(deferral.revision, before.revision);
    assert!(deferral.objects.iter().all(|d| matches!(d.object, Object::Notebook { .. } | Object::ResourceFeedback { .. })));
    // The detail read is bound to the revision.
    let stale = Request { version: VERSION, expected_revision: before.revision + 1, object: Object::Calendar { id: "none".into() } };
    assert!(provider.detail("PRV", &stale).is_err());
    // Hydration at the same revision returns the whole project, in the foreground and in the background.
    assert!(provider.hydrate("PRV", &deferral).unwrap().large_text.is_none());
    let background = hydrate_in_background(&path, "PRV", deferral.clone()).recv().unwrap().unwrap();
    assert_eq!(background.revision, before.revision);
    // Another project's deferral, or a moved project, is refused.
    let mut other = deferral.clone();
    other.project_id = "OTHER".into();
    assert!(provider.hydrate("PRV", &other).is_err());
    let mut moved = deferral;
    moved.revision += 1;
    assert!(provider.hydrate("PRV", &moved).unwrap_err().contains("moved"));
    // Nothing stored changed, and no placeholder reached the stored project.
    let after = workspace.load("PRV").unwrap();
    assert_eq!(after.revision, before.revision);
    assert!(!serde_json::to_string(&after.state).unwrap().contains(NOT_LOADED));
}
