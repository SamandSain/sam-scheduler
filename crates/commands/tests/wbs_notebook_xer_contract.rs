//! the project record (`ProjectOptions::wbs_notebook`, keyed "wbs:<code>"), written by the new-project XER writer as
//! WBSMEMO rows on the element (MEMOTYPE wbs_flag Y) and read back from WBSMEMO on import; a WBS code rename carries
//! them. Written with the work; run once at the end of the whole build.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::project_options::{wbs_notebook_key, NotebookTopic};
use serde_json::json;

fn table(text: &str, name: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let mut fields: Vec<String> = Vec::new();
    let mut inside = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        match cells.first().copied() {
            Some("%T") => inside = cells.get(1) == Some(&name),
            Some("%F") if inside => fields = cells[1..].iter().map(|s| s.to_string()).collect(),
            Some("%R") if inside => out.push(fields.iter().cloned().zip(cells[1..].iter().map(|s| s.to_string())).collect()),
            _ => {}
        }
    }
    out
}

fn project_with_a_wbs_notebook() -> sam_domain::workspace::ProjectDocument {
    let mut s = Session::new(new_document("WBN", "WBS notebook", "2025-01-06 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"add_wbs","id":"W1","name":"Phase 1","parent":"ROOT"}));
    s.execute(sam_commands::Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Work".into(), wbs: "W1".into(), duration_hours: 8 }).unwrap();
    let mut doc = s.document().clone();
    let mut record = doc.project_record.clone().unwrap_or_default();
    record.options.wbs_notebook.insert(wbs_notebook_key("W1"), vec![
        NotebookTopic { topic: "Scope".into(), html: sam_domain::rich_text::from_plain("Scope agreed with the client") },
    ]);
    doc.project_record = Some(record);
    doc
}

#[test]
fn a_wbs_notebook_is_written_as_wbsmemo_on_its_element_and_read_back() {
    let doc = project_with_a_wbs_notebook();
    Session::new(doc.clone()).expect("the document with a WBS notebook is valid");
    let bytes = sam_exchange::project_export::export(&doc, "2025-01-06", "USD").expect("written").bytes;
    let text = String::from_utf8(bytes.clone()).unwrap();
    let wbs = table(&text, "PROJWBS");
    let w1 = wbs.iter().find(|w| w["wbs_short_name"] == "W1").expect("PROJWBS W1");
    let memos = table(&text, "WBSMEMO");
    assert_eq!(memos.len(), 1);
    assert_eq!(memos[0]["wbs_id"], w1["wbs_id"], "the topic sits on W1, not on the root");
    let types = table(&text, "MEMOTYPE");
    let scope = types.iter().find(|t| t["memo_type"] == "Scope").expect("MEMOTYPE Scope");
    assert_eq!((scope["wbs_flag"].as_str(), scope["proj_flag"].as_str()), ("Y", "N"));
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let back = sam_exchange::project_import::preview(bytes, sam_exchange::TextEncoding::Windows1252, context).unwrap().document;
    let options = sam_domain::project_record::effective(&back).options;
    let topics = options.wbs_notebook.get(&wbs_notebook_key("W1")).expect("W1's notebook read back");
    assert_eq!(topics[0].topic, "Scope");
    assert_eq!(sam_domain::rich_text::to_plain(&topics[0].html), "Scope agreed with the client");
    assert!(options.notebook.is_empty(), "the project's own notebook is not filled from W1's");
}

#[test]
fn a_wbs_notebook_follows_a_wbs_code_rename_and_bad_keys_are_refused() {
    let mut doc = project_with_a_wbs_notebook();
    let mut s = Session::new(doc.clone()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"rename_wbs_code","id":"W1","new_id":"W1A"}));
    let options = sam_domain::project_record::effective(s.document()).options;
    assert!(options.wbs_notebook.contains_key(&wbs_notebook_key("W1A")), "{:?}", options.wbs_notebook.keys().collect::<Vec<_>>());
    assert!(!options.wbs_notebook.contains_key(&wbs_notebook_key("W1")));
    let mut record = doc.project_record.take().unwrap();
    record.options.wbs_notebook.insert("W1".into(), vec![NotebookTopic { topic: "X".into(), html: String::new() }]);
    assert!(record.options.validate().is_err(), "a key that is not wbs:<code>");
}
