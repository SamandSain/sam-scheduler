//! (1) the root WBS name need not equal the project name; (2) a project whose amounts are in two currencies exports
//! once the dictionary lists the other currency: its amounts are restated in the base currency.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::currencies::{Currency, Dictionary};
use serde_json::json;

fn project() -> Session {
    let mut s = Session::new(new_document("EXP", "Export lab", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(sam_commands::Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    s
}
fn xer(doc: &sam_domain::workspace::ProjectDocument, currency: &str) -> Result<String, String> {
    sam_exchange::project_export::export(doc, "2025-01-06", currency).map(|e| String::from_utf8_lossy(&e.bytes).to_string())
}

#[test]
fn a_root_wbs_name_that_differs_from_the_project_name_exports() {
    let s = project();
    let mut doc = s.document().clone();
    let root = doc.input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
    doc.wbs_names.insert(root, "A different root name".into());
    assert_ne!(doc.wbs_names.values().next().map(String::as_str), Some(doc.name.as_str()));
    let text = xer(&doc, "USD").expect("The standard behaviour exports it; SAM must not refuse");
    assert!(text.contains("A different root name"));
}

#[test]
fn amounts_in_another_dictionary_currency_are_restated_in_the_base_and_an_unlisted_one_is_refused() {
    let mut s = project();
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}));
    reviewed_seed::run(&mut s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2.5"}}));
    let doc = s.document().clone();
    assert!(xer(&doc, "USD").is_err(), "no dictionary: the CAD price still cannot be written in USD");
    let mut dictionary = Dictionary::default();
    assert!(sam_exchange::currency_convert::restate_in_base(&doc, &dictionary).unwrap_err().contains("does not list"));
    dictionary.currencies.push(Currency::new("CAD", "Canadian Dollar", "$", "1.25"));
    let restated = sam_exchange::currency_convert::restate_in_base(&doc, &dictionary).unwrap();
    let price = restated.resource_directory[0].flat_price_per_hour.as_ref().unwrap();
    assert_eq!((price.currency.as_str(), price.amount.as_str()), ("USD", "2"));
    let text = xer(&restated, "USD").expect("one currency now");
    assert!(text.contains("USD") || text.contains("curr"), "{}", &text[..200]);
}

#[test]
fn a_session_opened_from_a_workspace_exports_other_currency_amounts_in_the_dictionary_base() {
    let mut s = project();
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}));
    reviewed_seed::run(&mut s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"NOK","amount":"2.5"}}));
    let dir = std::env::temp_dir().join(format!("r7exp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut db = sam_storage::Workspace::create(&dir.join("w.db")).unwrap();
    s.save(&mut db).unwrap();
    let opened = Session::open(&db, "EXP").unwrap();
    let refused = opened.export_xer(&dir.join("a.xer"), "2025-01-06", "USD").unwrap_err();
    assert!(refused.contains("does not list"), "{refused}");
    // r19: a new workspace already lists CAD (the standard 17 currencies), so the unlisted one is NOK. List NOK (1.25 NOK per USD) through the reviewed dictionary route, then reopen
    let saved = sam_commands::currencies::read(&db).unwrap();
    let mut dictionary = saved.dictionary.clone();
    dictionary.currencies.push(Currency::new("NOK", "Norwegian Krone", "kr", "1.25"));
    let request: sam_commands::currencies::Request = serde_json::from_value(json!({"change": {"expected_revision": saved.revision, "dictionary": dictionary}})).unwrap();
    let preview = sam_commands::currencies::preview(&db, &request).unwrap();
    sam_commands::currencies::commit(&mut db, sam_commands::lan::PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap();
    let opened = Session::open(&db, "EXP").unwrap();
    let report = opened.export_xer(&dir.join("b.xer"), "2025-01-06", "USD");
    assert!(report.is_ok(), "{report:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
