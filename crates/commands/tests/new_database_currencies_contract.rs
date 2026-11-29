//! A new workspace is a new database: it holds the standard 17 currencies as its first saved dictionary (xerformat3; the
//! Written without a build; compile it, run it at the end.
use sam_storage::Workspace;

mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }

fn create() -> (test_temp::TempDir, Workspace) {
    let dir = test_temp::TempDir::new();
    let store = Workspace::create(&dir.path().join("new.db")).unwrap();
    (dir, store)
}

#[test]
fn a_new_workspace_saves_reference_seventeen_currencies_with_the_base_first() {
    let (_dir, store) = create();
    let saved = store.currency_dictionary().unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.dictionary.base, "USD");
    assert_eq!(saved.dictionary.currencies.len(), 17);
    assert_eq!(saved.dictionary.currencies[0].id, "USD");
    assert_eq!(saved.dictionary.currencies[0].name, "Dollar");
    let cad = saved.dictionary.get("CAD").unwrap();
    assert_eq!(cad.exchange_rate, "1.10573");
}

#[test]
fn the_database_hands_an_import_its_currencies_with_reference_numbering() {
    let (_dir, store) = create();
    let globals = sam_commands::workspace_global_data(&store).unwrap();
    assert_eq!(globals.currencies.len(), 17);
    let first = &globals.currencies[0];
    assert_eq!((first.short_name.as_str(), first.fields["curr_id"].as_str()), ("USD", "1"));
    let ars = globals.currencies.iter().find(|c| c.short_name == "ARS").unwrap();
    assert_eq!(ars.fields["curr_id"], "10");
    assert_eq!(ars.fields["pos_curr_fmt_type"], "#1.1");
    assert_eq!(ars.fields["neg_curr_fmt_type"], "(#1.1)");
    assert_eq!(ars.fields["base_exch_rate"], "3.077");
}
