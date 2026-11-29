//! The macOS path check (r13-macpath): the desktop's XER import from a Unix path into a fresh workspace in SAM's own
//! application folder, and the settings files (recent projects, print setup, recent workspaces) saving and reloading
//! there. Run only on request with SAM_MAC_CHECK=1 and SAM_MAC_FIXTURE=<a public.xer file>, with HOME pointing at a
//! scratch folder so no real user folder is touched; it does nothing otherwise. Not part of the Windows walkthrough.
use std::path::PathBuf;

fn wanted() -> Option<PathBuf> {
    std::env::var_os("SAM_MAC_CHECK")?;
    std::env::var_os("SAM_MAC_FIXTURE").map(PathBuf::from)
}

#[test]
fn xer_imports_from_a_unix_path_into_a_fresh_workspace_in_the_app_folder() {
    let Some(fixture) = wanted() else { return };
    let folder = sam_storage::platform::local_folder().expect("SAM's local folder");
    println!("local folder: {}", folder.display());
    println!("settings folder: {}", sam_storage::platform::config_folder().expect("settings folder").display());
    let workspace = sam_storage::database_configuration::legacy_workspace().expect("the default workspace path");
    assert!(workspace.starts_with(&folder), "{}", workspace.display());
    std::fs::create_dir_all(workspace.parent().unwrap()).unwrap();
    assert!(!workspace.exists(), "the check wants a fresh workspace");
    let mut store = sam_storage::Workspace::create(&workspace).unwrap();

    // What File > Import > XER > Preview Import does with the typed path, then what Continue stores.
    let path = fixture.display().to_string();
    let previews = sam_commands::preview_workspace_xer_into(
        std::path::Path::new(path.trim()),
        sam_exchange::TextEncoding::parse("windows1252").unwrap(),
        crate::exchange_formats_ui::default_context(),
        &Default::default(),
)
.expect("the preview of the fixture");
    assert!(!previews.is_empty());
    let documents: Vec<_> = previews.iter().map(|p| p.document.clone()).collect();
    let created = sam_commands::import_workspace_projects(&mut store, documents).expect("the import");
    assert_eq!(created.len(), previews.len());
    let listed = store.list().unwrap();
    println!("imported {} project(s): {:?}", listed.len(), listed.iter().map(|p| p.id.clone()).collect::<Vec<_>>());
    assert_eq!(listed.len(), previews.len());
    drop(store);
    // A second open of the same file finds the projects there.
    let reopened = sam_storage::Workspace::open_read_only(&workspace).unwrap();
    assert_eq!(reopened.list().unwrap().len(), previews.len());
}

#[test]
fn recent_projects_print_setup_and_recent_workspaces_save_and_reload() {
    if wanted().is_none() { return; }
    let workspace = std::path::Path::new("/tmp/sam-mac-check/workspace.db");
    crate::recent_projects::save(workspace, &["P1".to_owned(), "P2".to_owned()]);
    assert_eq!(crate::recent_projects::load(workspace), vec!["P1".to_owned(), "P2".to_owned()]);
    crate::print_setup::save_choice(Some("Office Printer"));
    assert_eq!(crate::print_setup::chosen().as_deref(), Some("Office Printer"));
    crate::workspace_admin_ui::remember(workspace);
    assert_eq!(crate::workspace_admin_ui::recent().first().map(|p| p.as_path()), Some(workspace));
    let settings = sam_storage::platform::config_folder().unwrap();
    for name in ["recent-projects.json", "print-setup.txt", "recent-workspaces.txt"] {
        assert!(settings.join(name).is_file(), "{name}");
    }
}
