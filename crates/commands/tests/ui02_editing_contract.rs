//! UI-02 editing dialogs: Merge or Delete WBS, several relationships from Assign
//! Predecessors/Successors and one step template on several activities. Written for the
//! end-of-build test run; SAM rules only, no parity is claimed.
use sam_commands::{
    Command, Session,
    editing_batches::NewRelationship,
    lan::ProjectRevision,
    new_document,
    wbs::{self, Change, Request},
};
use sam_domain::activity_details::{Edit, Record, TemplateStep};

fn session() -> Session {
    let mut s = Session::new(new_document("W", "Works", "2025-01-01 08:00").unwrap()).unwrap();
    for (id, parent) in [("A", "ROOT"), ("A.1", "A"), ("A.2", "A"), ("B", "ROOT"), ("C", "ROOT"), ("C.1", "C")] {
        s.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
    }
    for (id, wbs) in [("T1", "A"), ("T2", "A.1"), ("T3", "B")] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: wbs.into(), duration_hours: 8 }).unwrap();
    }
    s
}

fn json(s: &Session) -> serde_json::Value {
    serde_json::to_value(s.document()).unwrap()
}

fn kids(s: &Session, parent: &str) -> Vec<String> {
    sam_domain::wbs::child_indices(&s.document().input.wbs, parent).into_iter().map(|i| s.document().input.wbs[i].id.clone()).collect()
}

#[test]
fn merge_keeps_order_and_activities_and_undo_restores_everything() {
    let mut s = session();
    let before = json(&s);
    s.execute(Command::MergeWbs { id: "A".into() }).unwrap();
    assert_eq!(kids(&s, "ROOT"), ["A.1", "A.2", "B", "C"]);
    let wbs_of = |s: &Session, id: &str| s.document().input.activities.iter().find(|a| a.id == id).unwrap().wbs.clone();
    assert_eq!((wbs_of(&s, "T1"), wbs_of(&s, "T2")), ("ROOT".to_string(), "A.1".to_string()));
    assert!(s.undo());
    assert_eq!(json(&s), before);
}

#[test]
fn branch_delete_and_refusals_write_nothing() {
    let mut s = session();
    let before = json(&s);
    for bad in [Command::DeleteWbsBranch { id: "A".into() }, Command::DeleteWbsBranch { id: "ROOT".into() }, Command::MergeWbs { id: "ROOT".into() }, Command::MergeWbs { id: "NOPE".into() }] {
        assert!(s.execute(bad).is_err());
        assert_eq!(json(&s), before);
    }
    s.execute(Command::DeleteWbsBranch { id: "C".into() }).unwrap();
    assert_eq!(kids(&s, "ROOT"), ["A", "B"]);
    assert!(s.undo());
    assert_eq!(json(&s), before);
}

#[test]
fn shared_wbs_route_stages_merge_and_refuses_a_stale_revision() {
    let base = session();
    let current = ProjectRevision { revision: 3, state: base.state().clone() };
    let request = Request { expected_revision: 3, schedule: false, changes: vec![Change::MergeWbs { id: "A".into() }, Change::DeleteWbsBranch { id: "C".into() }] };
    let staged = wbs::stage(current.clone(), &request).unwrap();
    assert_eq!(kids(&staged, "ROOT"), ["A.1", "A.2", "B"]);
    assert!(current.state.document.input.wbs.iter().any(|w| w.id == "A"), "the input revision is unchanged");
    let stale = Request { expected_revision: 2, ..request.clone() };
    assert!(wbs::stage(current.clone(), &stale).err().is_some_and(|e| e.contains("Revision conflict")));
    let parsed: Request = serde_json::from_str(r#"{"expected_revision":3,"changes":[{"command":"merge_wbs","id":"A"},{"command":"delete_wbs_branch","id":"C"}]}"#).unwrap();
    assert!(wbs::stage(current, &parsed).is_ok());
}

fn link(p: &str, s: &str, kind: &str, lag: i32) -> NewRelationship {
    NewRelationship { predecessor: p.into(), successor: s.into(), relationship_type: kind.into(), lag_hours: lag }
}

#[test]
fn several_predecessors_are_one_undo_step_and_a_bad_one_adds_none() {
    let mut s = session();
    let before = json(&s);
    s.execute(Command::AddRelationships { links: vec![link("T1", "T3", "FS", 0), link("T2", "T3", "SS", -4)] }).unwrap();
    let r = &s.document().input.relationships;
    assert_eq!(r.len(), 2);
    assert!(r.iter().any(|r| r.predecessor == "T2" && r.relationship_type == "SS"));
    assert!(s.undo());
    assert_eq!(json(&s), before);
    for bad in [vec![link("T1", "T3", "FS", 0), link("T3", "T3", "FS", 0)], vec![link("T1", "T3", "XX", 0)], vec![link("T1", "T3", "FS", 0), link("T1", "T3", "FS", 8)]] {
        assert!(s.execute(Command::AddRelationships { links: bad }).is_err());
        assert_eq!(json(&s), before);
    }
}

#[test]
fn one_template_reaches_several_activities_in_one_edit() {
    let mut s = session();
    let template = Record::Template { id: "INSP".into(), name: "Inspection".into(), steps: vec![TemplateStep { id: "S1".into(), name: "Inspect".into(), weight: 2, description: String::new() }] };
    s.execute(Command::EditActivityDetails { edit: Edit::Save { record: template, replace: false } }).unwrap();
    let before = json(&s);
    let assign = |ids: &[&str]| Command::EditActivityDetails { edit: Edit::ApplyTemplateToActivities { template_id: "INSP".into(), activity_ids: ids.iter().map(|i| i.to_string()).collect() } };
    s.execute(assign(&["T1", "T2"])).unwrap();
    let steps = sam_domain::activity_details::editable(s.document()).unwrap().into_iter().filter(|r| matches!(r, Record::Step { .. })).count();
    assert_eq!(steps, 2);
    let applied = json(&s);
    for bad in [&["T1", "T3"][..], &["T3", "NOPE"], &["T3", "T3"], &[]] {
        assert!(s.execute(assign(bad)).is_err(), "{bad:?}");
        assert_eq!(json(&s), applied);
    }
    assert!(s.undo());
    assert_eq!(json(&s), before);
}
