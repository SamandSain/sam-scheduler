//! Shared saved reports (INTERFACE-020, part 2): the planner's create/replace/delete and revision rules,
//! running a loaded project through a saved definition, and the CSV the `report-export` job writes.
use sam_commands::lan::ProjectRevision;
use sam_commands::shared_reports::{self as sr, Action, Record, Refusal, Request, Write};
use sam_commands::{new_document, Session};
use sam_domain::layouts::{ActivityColumn as C, ActivityGrouping as G, ActivityLayout};
use sam_domain::reports::ReportDefinition;
use serde_json::json;

fn fixture() -> Session {
    let mut d = new_document("SR1", "Shared reports", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, h) in [("A", 8), ("B", 16)] {
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":h})).unwrap()).unwrap();
    }
    s.schedule().unwrap();
    s
}
fn def(title: &str) -> ReportDefinition {
    ReportDefinition::new(title, ActivityLayout { columns: vec![C::Id, C::Name], grouping: G::None, ..Default::default() })
}
fn save(name: &str, expected: i64, d: ReportDefinition) -> Request {
    Request { name: name.into(), expected_revision: expected, action: Action::Save { definition: d } }
}
fn put(book: &mut Vec<Record>, write: Write) {
    match write {
        Write::Put { record } => {
            book.retain(|r| r.name != record.name);
            book.push(record);
        }
        Write::Delete { name, .. } => book.retain(|r| r.name != name),
    }
}

#[test]
fn create_replace_and_delete_follow_the_expected_revision() {
    let s = fixture();
    let doc = s.document();
    let mut book = Vec::new();
    // Creating needs expected revision 0; the first save is revision 1.
    let w = sr::plan(&book, "ann", doc, &save("Open", 0, def("Open work"))).unwrap();
    assert_eq!(sr::receipt(&w).revision, Some(1));
    put(&mut book, w);
    // A second create of the same name is stale, and so is a replace written against an old revision.
    assert!(matches!(sr::plan(&book, "ann", doc, &save("Open", 0, def("X"))), Err(Refusal::Stale { current: 1, .. })));
    assert!(matches!(sr::plan(&book, "ann", doc, &save("Open", 5, def("X"))), Err(Refusal::Stale { current: 1, .. })));
    let w = sr::plan(&book, "bob", doc, &save("Open", 1, def("Open work 2"))).unwrap();
    put(&mut book, w);
    assert_eq!((book[0].revision, book[0].updated_by.as_str()), (2, "bob"));
    // Delete needs the current revision; a missing report is stale with current 0.
    let del = |name: &str, rev| Request { name: name.into(), expected_revision: rev, action: Action::Delete };
    assert!(matches!(sr::plan(&book, "ann", doc, &del("Open", 1)), Err(Refusal::Stale { current: 2, .. })));
    assert!(matches!(sr::plan(&book, "ann", doc, &del("Gone", 1)), Err(Refusal::Stale { current: 0, .. })));
    let w = sr::plan(&book, "ann", doc, &del("Open", 2)).unwrap();
    assert_eq!(sr::receipt(&w).revision, None);
}

#[test]
fn an_invalid_name_or_definition_is_refused_and_the_limit_holds() {
    let s = fixture();
    let doc = s.document();
    assert!(matches!(sr::plan(&[], "ann", doc, &save(" padded", 0, def("T"))), Err(Refusal::Invalid(_))));
    assert!(matches!(sr::plan(&[], "ann", doc, &save("Ok", 0, def(""))), Err(Refusal::Invalid(_))));
    let book: Vec<Record> = (0..sam_domain::reports::MAX_REPORTS)
.map(|i| Record { name: format!("R{i}"), revision: 1, updated_by: "ann".into(), definition: def("T") })
.collect();
    assert!(matches!(sr::plan(&book, "ann", doc, &save("One more", 0, def("T"))), Err(Refusal::Invalid(_))));
    // Replacing at the limit is still allowed.
    assert!(sr::plan(&book, "ann", doc, &save("R3", 1, def("T2"))).is_ok());
}

#[test]
fn a_loaded_project_runs_through_a_saved_definition_and_exports_a_csv_once() {
    let s = fixture();
    let current = || ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let sheet = sr::run_shared(current(), "Open", &def("Open work")).unwrap();
    assert_eq!(sheet.activity_count, 2);
    let dir = std::env::temp_dir().join(format!("sam-shared-reports-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("0001-SR1-Open.csv");
    let out = sr::export_csv(current(), "Open", &def("Open work"), &path).unwrap();
    assert_eq!(out.activities, 2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("\"Activity ID\",") && text.contains("\"Task A\""));
    assert_eq!(out.bytes, text.len());
    // Create-only: a second export to the same file is refused and leaves the first alone.
    assert!(sr::export_csv(current(), "Open", &def("Open work"), &path).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let _ = std::fs::remove_dir_all(&dir);
}
