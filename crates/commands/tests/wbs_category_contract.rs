//! UI-02 part 3: a WBS element's WBS category value (Select WBS Category Value) through the command, the reviewed
//! WBS route, the Admin Categories guard and XER exchange. Written for the end-of-build test run (not compiled or run
//! when written). Nothing here claims behaviour: the PHASE numbers and the copy rule are SAM's (unverified).
use sam_commands::{
    Command, Session, admin_categories,
    lan::ProjectRevision,
    new_document,
    reviewed_families::{self, Family, Owner},
    wbs::{self, Change, Request},
};
use sam_exchange::{
    TextEncoding,
    project_import::{self, ImportContext},
};
use std::collections::BTreeMap;

fn session() -> Session {
    let mut s = Session::new(new_document("WC", "Categories", "2026-03-02 08:00").unwrap()).unwrap();
    for (id, parent) in [("A", "ROOT"), ("A1", "A"), ("B", "ROOT")] {
        s.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
    }
    s.execute(Command::UpsertActivity { previous_id: None, id: "T1".into(), name: "Task".into(), wbs: "A".into(), duration_hours: 8 })
.unwrap();
    s
}

fn set(id: &str, value: Option<&str>) -> Command {
    Command::SetWbsCategory { id: id.into(), value: value.map(str::to_owned) }
}

fn category<'a>(s: &'a Session, id: &str) -> Option<&'a str> {
    s.document().wbs_categories.get(id).map(String::as_str)
}

fn json(s: &Session) -> String {
    serde_json::to_string(s.document()).unwrap()
}

/// One XER table's field names and rows.
fn table(xer: &str, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = xer.lines().skip_while(|l| *l != format!("%T\t{name}"));
    lines.next().expect("table present");
    let fields = lines.next().unwrap().split('\t').skip(1).map(str::to_owned).collect();
    let rows = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).map(str::to_owned).collect()).collect();
    (fields, rows)
}

#[test]
fn select_and_clear_change_one_element_and_undo_restores_each_step() {
    let mut s = session();
    s.execute(set("A", Some("Procurement"))).unwrap();
    assert_eq!(category(&s, "A"), Some("Procurement"));
    let before = json(&s);
    for refused in [
        set("A", Some("Procurement")),
        set("B", None),
        set("NOPE", Some("Startup")),
        set("A", Some(" Startup")),
        set("A", Some("Start\tup")),
        set("A", Some("")),
    ] {
        assert!(s.execute(refused).is_err());
    }
    assert_eq!(json(&s), before, "a refused change writes nothing");
    s.execute(set("A", None)).unwrap();
    assert_eq!(category(&s, "A"), None);
    assert!(s.undo());
    assert_eq!(category(&s, "A"), Some("Procurement"));
    assert!(s.undo());
    assert_eq!(category(&s, "A"), None);
}

#[test]
fn the_reviewed_wbs_route_stages_the_change_and_refuses_a_stale_revision() {
    let base = session();
    let current = ProjectRevision { revision: 4, state: base.state().clone() };
    let request = Request {
        expected_revision: 4,
        schedule: false,
        changes: vec![Change::SetWbsCategory { id: "A".into(), value: Some("Design and Engineering".into()) }],
    };
    let staged = wbs::stage(current.clone(), &request).unwrap();
    assert_eq!(category(&staged, "A"), Some("Design and Engineering"));
    assert!(current.state.document.wbs_categories.is_empty(), "the input revision is unchanged");
    let stale = Request { expected_revision: 3, ..request.clone() };
    assert!(wbs::stage(current.clone(), &stale).err().expect("a stale revision is refused").contains("Revision conflict"));
    let parsed: Request = serde_json::from_str(
        r#"{"expected_revision":4,"changes":[{"command":"set_wbs_category","id":"B","value":"Startup"},{"command":"set_wbs_category","id":"B"}]}"#,
)
.unwrap();
    assert_eq!(category(&wbs::stage(current, &parsed).unwrap(), "B"), None, "set, then cleared in the same request");
}

#[test]
fn the_value_is_owned_by_the_wbs_family() {
    let mut s = session();
    let doc = s.document().clone();
    assert!(reviewed_families::root_inventory(&doc).iter().any(|(name, owner)| *name == "wbs_categories" && matches!(owner, Owner::Family(Family::Wbs))));
    let before = Family::Wbs.projection(&doc);
    s.execute(set("B", Some("Startup"))).unwrap();
    assert_ne!(Family::Wbs.projection(s.document()), before);
    assert!(reviewed_families::families_of(&set("B", None)).contains(Family::Wbs));
}

#[test]
fn the_value_follows_merge_delete_and_branch_copy() {
    let mut s = session();
    for (id, value) in [("A", "Procurement"), ("A1", "Startup"), ("B", "Shutdown")] {
        s.execute(set(id, Some(value))).unwrap();
    }
    s.execute(Command::PasteWbsBranch { source: "A".into(), parent: "B".into(), id: "A2".into(), name: None, activities: false })
.unwrap();
    assert_eq!((category(&s, "A2"), category(&s, "A2.A1")), (Some("Procurement"), Some("Startup")), "each copy keeps its source's value");
    s.execute(Command::MergeWbs { id: "A1".into() }).unwrap();
    assert_eq!(category(&s, "A1"), None, "the merged element's value goes with it");
    s.execute(Command::DeleteWbsBranch { id: "A2".into() }).unwrap();
    s.execute(Command::DeleteWbs { id: "B".into() }).unwrap();
    assert_eq!(s.document().wbs_categories, BTreeMap::from([("A".to_string(), "Procurement".to_string())]));
    sam_domain::wbs_category::validate_categories(s.document()).unwrap();
}

#[test]
fn admin_categories_refuse_removing_a_value_a_wbs_element_uses() {
    let mut s = session();
    s.execute(set("A", Some("Procurement"))).unwrap();
    let usage = admin_categories::usage_from_documents(&[s.document()]);
    assert!(usage.wbs_values.contains("Procurement"));
    let before = sam_domain::categories::Saved::default();
    let mut dictionary = before.dictionary.clone();
    dictionary.wbs_values.retain(|v| v != "Procurement");
    let request = admin_categories::Request { change: sam_domain::categories::Change { expected_revision: 0, dictionary } };
    assert_eq!(admin_categories::refusals(&before, &request, &usage).len(), 1);
}

#[test]
fn xer_writes_phase_and_phase_id_and_reads_them_back() {
    let plain = sam_exchange::project_export::export(session().document(), "2026-03-02", "CAD").unwrap();
    let plain = String::from_utf8(plain.bytes).unwrap();
    assert!(!plain.contains("%T\tPHASE"), "a project without categories writes no PHASE table");
    assert!(!table(&plain, "PROJWBS").0.iter().any(|f| f == "phase_id"), "and keeps PROJWBS's earlier columns");

    let mut s = session();
    s.execute(set("A", Some("Procurement"))).unwrap();
    s.execute(set("A1", Some("Close-Out"))).unwrap();
    let e = sam_exchange::project_export::export(s.document(), "2026-03-02", "CAD").unwrap();
    let text = String::from_utf8(e.bytes.clone()).unwrap();
    let (fields, rows) = table(&text, "PHASE");
    assert_eq!(fields, ["phase_id", "seq_num", "phase_name"]);
    assert_eq!(rows, [["1", "1", "Close-Out"], ["2", "2", "Procurement"]]);
    assert!(text.find("%T\tPHASE").unwrap() < text.find("%T\tPROJECT").unwrap());
    let (wf, wr) = table(&text, "PROJWBS");
    let col = |n: &str| wf.iter().position(|f| f == n).unwrap();
    assert_eq!(col("phase_id") + 1, col("parent_wbs_id"), "phase_id sits after wbs_name, as the standard behaviour writes it");
    let by_code: BTreeMap<_, _> = wr.iter().map(|r| (r[col("wbs_short_name")].clone(), r[col("phase_id")].clone())).collect();
    assert_eq!((by_code["A"].as_str(), by_code["A1"].as_str(), by_code["B"].as_str()), ("2", "1", ""));

    let back = project_import::preview_source(e.bytes, TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap();
    assert_eq!(
        back.document.wbs_categories,
        BTreeMap::from([("A".to_string(), "Procurement".to_string()), ("A1".to_string(), "Close-Out".to_string())])
);
    assert!(!back.report.calculation_blockers.iter().any(|b| b.contains("PHASE")), "{:?}", back.report.calculation_blockers);
}

#[test]
fn a_project_that_keeps_its_compat_file_keeps_the_files_categories() {
    let mut s = session();
    s.execute(set("A", Some("Procurement"))).unwrap();
    let e = sam_exchange::project_export::export(s.document(), "2026-03-02", "CAD").unwrap();
    let preview = project_import::preview_source(e.bytes, TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap();
    assert_eq!(preview.document.wbs_categories.get("A").map(String::as_str), Some("Procurement"));
    let mut imported = Session::new(preview.document.clone()).unwrap();
    // r19: a WBS category edit on an imported project is kept beside its file (the file stays byte for byte) instead of being refused.
    let original = imported.document().source_xer.as_ref().unwrap().bytes.clone();
    imported.execute(set("B", Some("Startup"))).unwrap();
    assert_eq!(imported.document().source_xer.as_ref().unwrap().bytes, original);
    // A project imported before UI-02 holds no categories; writing its file back keeps the file's phase_id.
    let mut older = preview.document.clone();
    older.wbs_categories.clear();
    let out = sam_exchange::source_schedule::export(&older, None).unwrap();
    let text = String::from_utf8(out.bytes).unwrap();
    assert!(text.contains("%T\tPHASE"));
    let (wf, wr) = table(&text, "PROJWBS");
    let col = |n: &str| wf.iter().position(|f| f == n).unwrap();
    let a = wr.iter().find(|r| r[col("wbs_short_name")] == "A").unwrap();
    // r19: since adoptC (b3b2d05d1) a category the document no longer holds is written back as a blank phase_id (a cleared value);
    // the file's PHASE table itself stays.
    assert_eq!(a[col("phase_id")], "");
}

#[test]
fn an_xer_reference_to_a_missing_phase_is_named_and_kept_in_the_source() {
    let mut s = session();
    s.execute(set("A", Some("Procurement"))).unwrap();
    let e = sam_exchange::project_export::export(s.document(), "2026-03-02", "CAD").unwrap();
    let text = String::from_utf8(e.bytes).unwrap();
    // Drop the PHASE table: PROJWBS.phase_id 1 now names nothing.
    let start = text.find("%T\tPHASE").unwrap();
    let end = text.find("%T\tPROJECT").unwrap();
    let cut = format!("{}{}", &text[..start], &text[end..]);
    let preview = project_import::preview_source(cut.into_bytes(), TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap();
    assert!(preview.document.wbs_categories.is_empty());
    assert!(preview.report.notes.iter().any(|n| n.contains("WBS A") && n.contains("PROJWBS.phase_id 1")), "{:?}", preview.report.notes);
}
