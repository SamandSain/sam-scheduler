//! ADM-CURRENCY-DESK (ADMINISTRATION-015 part 4): the dictionary-aware entry points the desktop now calls.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, Session, currencies as cur, lan::PreviewCommit, new_document};
use sam_domain::{
    costs::Money,
    currencies::{Change, Currency, Dictionary, Unit},
    resource_details::{Edit, Record},
};
use serde_json::json;

fn dictionary(units: Vec<Unit>) -> Dictionary {
    Dictionary {
        base: "CAD".into(),
        currencies: vec![Currency::new("CAD", "Canadian Dollar", "C$", "1"), Currency::new("EUR", "EURO", "E", "0.5")],
        units,
    }
}
fn session() -> Session {
    let mut s = Session::new(new_document("DESK", "Desk", "2095-02-10 17:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"M","name":"Sand","resource_type":"material"}));
    s
}
fn material(unit: &str, price: Option<Money>) -> Command {
    Command::EditResourceDetails { edit: Edit::Save {
        record: Record::Material { resource_id: "M".into(), base_unit: unit.into(), units: vec![], price_per_base_unit: price },
        replace: false,
    } }
}

#[test]
fn a_material_edit_through_execute_with_dictionary_is_refused_for_an_unknown_currency_or_unit_and_stages_nothing() {
    let mut s = session();
    let before = json!(s.state());
    let listed = dictionary(vec![Unit { abbreviation: "m3".into(), name: "Cubic metre".into() }]);
    let e = s.execute_with_dictionary(material("m3", Some(Money { currency: "GBP".into(), amount: "4".into() })), &listed).unwrap_err();
    assert!(e.contains("GBP"), "{e}");
    let e = s.execute_with_dictionary(material("kg", None), &listed).unwrap_err();
    assert!(e.contains("kg"), "{e}");
    assert_eq!(json!(s.state()), before);
    // A listed unit and currency pass the dictionary checks; the edit itself is reviewed data, so the plain route
    // then asks for Preview and Commit.
    if let Err(e) = s.execute_with_dictionary(material("M3", Some(Money { currency: "EUR".into(), amount: "4".into() })), &listed) {
        assert!(e.contains("Preview and Commit"), "{e}");
    }
}

#[test]
fn commit_in_workspace_saves_a_dictionary_change_when_no_saved_project_uses_the_removed_currency() {
    let dir = std::env::temp_dir().join(format!("sam-currency-desk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut db = sam_storage::Workspace::create(&dir.join("w.sqlite")).unwrap();
    let base = cur::read(&db).unwrap();
    let request = cur::Request { change: Change { expected_revision: base.revision, dictionary: dictionary(vec![]) } };
    let preview = cur::preview(&db, &request).unwrap();
    let saved = cur::commit_in_workspace(&mut db, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap();
    assert_eq!(saved.dictionary, dictionary(vec![]));
    assert_eq!(saved.revision, base.revision + 1);
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}
