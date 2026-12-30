//! WBS sibling order and branch copy (STRUCTURE-003 part 1). Written for the end-of-build test run.
use sam_commands::{
    Command, Session, lan::ProjectRevision, new_document,
    wbs::{self, Change, Request},
};
use sam_domain::wbs::Move;

fn session() -> Session {
    let mut s = Session::new(new_document("W", "Works", "2025-01-01 08:00").unwrap()).unwrap();
    for (id, parent) in [("A", "ROOT"), ("A.1", "A"), ("B", "ROOT"), ("C", "ROOT")] {
        s.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
    }
    for (id, wbs) in [("T1", "A"), ("T2", "A"), ("T3", "A.1")] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: wbs.into(), duration_hours: 8 }).unwrap();
    }
    s.execute(Command::Link { predecessor: "T1".into(), successor: "T2".into() }).unwrap();
    s.execute(Command::Link { predecessor: "T2".into(), successor: "T3".into() }).unwrap();
    s
}

fn kids(s: &Session, parent: &str) -> Vec<String> {
    sam_domain::wbs::child_indices(&s.document().input.wbs, parent)
.into_iter()
.map(|i| s.document().input.wbs[i].id.clone())
.collect()
}

#[test]
fn siblings_reorder_and_undo_restores_the_order() {
    let mut s = session();
    assert_eq!(kids(&s, "ROOT"), ["A", "B", "C"]);
    s.execute(Command::MoveWbs { id: "C".into(), direction: Move::First }).unwrap();
    assert_eq!(kids(&s, "ROOT"), ["C", "A", "B"]);
    s.execute(Command::MoveWbs { id: "A".into(), direction: Move::Down }).unwrap();
    assert_eq!(kids(&s, "ROOT"), ["C", "B", "A"]);
    assert_eq!(kids(&s, "A"), ["A.1"]);
    for bad in [("C", Move::Up), ("A", Move::Last), ("ROOT", Move::Down), ("NOPE", Move::Up)] {
        assert!(s.execute(Command::MoveWbs { id: bad.0.into(), direction: bad.1 }).is_err());
    }
    assert!(s.undo());
    assert_eq!(kids(&s, "ROOT"), ["C", "A", "B"]);
}

#[test]
fn order_and_branch_copy_reach_the_shared_preview_path() {
    let base = session();
    let current = ProjectRevision { revision: 1, state: base.state().clone() };
    let request = Request {
        expected_revision: 1,
        schedule: false,
        changes: vec![
            Change::MoveWbs { id: "B".into(), direction: Move::First },
            Change::PasteWbsBranch { source: "A".into(), parent: "ROOT".into(), id: "A2".into(), name: Some("Copy of A".into()), activities: true },
        ],
    };
    let staged = wbs::stage(current.clone(), &request).unwrap();
    assert_eq!(kids(&staged, "ROOT"), ["B", "A", "C", "A2"]);
    assert_eq!(staged.document().wbs_names["A2"], "Copy of A");
    assert_eq!(staged.document().wbs_names["A2.1"], "Name A.1");
    assert_eq!(current.state.document.input.wbs.len(), 5, "the input revision is unchanged");
    let json = r#"{"expected_revision":1,"changes":[{"command":"move_wbs","id":"B","direction":"last"},{"command":"paste_wbs_branch","source":"A","parent":"B","id":"A3"}]}"#;
    let parsed: Request = serde_json::from_str(json).unwrap();
    assert!(wbs::stage(current, &parsed).is_ok());
}

#[test]
fn branch_copy_with_activities_keeps_structure_links_and_one_undo_step() {
    let mut s = session();
    let before = s.document().clone();
    s.execute(Command::PasteWbsBranch { source: "A".into(), parent: "B".into(), id: "A2".into(), name: None, activities: true }).unwrap();
    let d = s.document();
    assert_eq!(kids(&s, "B"), ["A2"]);
    assert_eq!(kids(&s, "A2"), ["A2.1"]);
    assert_eq!(d.wbs_names["A2"], "Name A");
    assert_eq!(d.input.activities.len(), 6);
    let copies: Vec<_> = d.input.activities.iter().filter(|a| a.id != "T1" && a.id != "T2" && a.id != "T3").collect();
    assert_eq!(copies.len(), 3);
    assert_eq!(copies.iter().filter(|a| a.wbs == "A2").count(), 2);
    assert_eq!(copies.iter().filter(|a| a.wbs == "A2.1").count(), 1);
    let copy_ids: Vec<_> = copies.iter().map(|a| a.id.as_str()).collect();
    let among_copies = d.input.relationships.iter().filter(|r| copy_ids.contains(&r.predecessor.as_str()) && copy_ids.contains(&r.successor.as_str())).count();
    assert_eq!(among_copies, 2, "links between copied activities are copied");
    assert!(d.input.relationships.iter().all(|r| copy_ids.contains(&r.predecessor.as_str()) == copy_ids.contains(&r.successor.as_str())), "copies never link to the originals");
    assert!(s.undo());
    assert_eq!(serde_json::to_value(s.document()).unwrap(), serde_json::to_value(&before).unwrap());
}

#[test]
fn branch_copy_without_activities_and_refusals_write_nothing() {
    let mut s = session();
    s.execute(Command::PasteWbsBranch { source: "A".into(), parent: "ROOT".into(), id: "A2".into(), name: None, activities: false }).unwrap();
    assert_eq!(s.document().input.activities.len(), 3);
    let saved = serde_json::to_value(s.document()).unwrap();
    for (source, parent, id) in [("A", "ROOT", "A2"), ("A", "ROOT", "b"), ("A", "NOPE", "A9"), ("NOPE", "ROOT", "A9"), ("A", "ROOT", " ")] {
        let r = s.execute(Command::PasteWbsBranch { source: source.into(), parent: parent.into(), id: id.into(), name: None, activities: true });
        assert!(r.is_err(), "{source} {parent} {id}");
        assert_eq!(serde_json::to_value(s.document()).unwrap(), saved);
    }
}

/// The Activities table and its prints follow the WBS's own order, not the text of the codes: 1, 2, 10. Activities whose IDs are plain
/// numbers follow their numbers, and so do the lists of predecessors.
#[test]
fn the_activity_table_follows_the_order_of_the_wbs_and_of_plain_numbers() {
    let mut s = Session::new(new_document("O", "Order", "2025-01-01 08:00").unwrap()).unwrap();
    for id in ["1", "2", "10"] {
        s.execute(Command::AddWbs { id: id.into(), name: format!("Phase {id}"), parent: "ROOT".into() }).unwrap();
    }
    for (id, wbs) in [("100", "10"), ("9", "2"), ("20", "2"), ("3", "1"), ("12", "1")] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: wbs.into(), duration_hours: 8 }).unwrap();
    }
    for before in ["12", "9", "20", "3"] {
        s.execute(Command::Link { predecessor: before.into(), successor: "100".into() }).unwrap();
    }
    use sam_domain::layouts::{ActivityColumn, ActivityLayout};
    let table = |s: &Session| {
        let layout = ActivityLayout { columns: vec![ActivityColumn::Id, ActivityColumn::Predecessors], ..Default::default() };
        let report = s.activity_report_for_layout(Some(&layout)).unwrap();
        (report.rows.iter().map(|r| r.activity_id.clone()).collect::<Vec<_>>(), report.rows.last().unwrap().cells[1].value.clone().unwrap())
    };
    assert_eq!(table(&s), (["3", "12", "9", "20", "100"].map(String::from).to_vec(), "3, 9, 12, 20".to_owned()));
    // An element moved in the WBS window moves in the table.
    s.execute(Command::MoveWbs { id: "10".into(), direction: Move::First }).unwrap();
    assert_eq!(table(&s).0, ["100", "3", "12", "9", "20"]);
}
