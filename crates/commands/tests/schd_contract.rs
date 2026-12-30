//! A.schd between two workspaces: everything SAM keeps for the project arrives, nothing there is replaced, and what was left out
//! on purpose is not in the file.
use sam_commands::shared_records::{Kind, RecordStore};
use sam_commands::{Session, schd};
use sam_storage::Workspace;
use serde_json::json;
use std::path::Path;

#[path = "../../../test-support/temp_dir.rs"]
mod temp_dir;

fn project(id: &str) -> Session {
    let mut s = Session::new(sam_commands::new_document(id, "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    for a in ["A", "B"] {
        s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": a, "name": a, "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap();
    }
    s.schedule().unwrap();
    s
}

fn records(file: &Path) -> RecordStore {
    let store = RecordStore::local(file);
    let own = store.records("HARBOUR");
    own.write(Kind::HealthMarks, "marks", None, &json!({"version": 1, "project": "HARBOUR", "marks": [{"check": 1}, {"check": 2}]}), None).unwrap();
    own.write(Kind::Submission, "UP01", None, &json!({"version": 1, "project_id": "HARBOUR", "name": "UP01"}), Some(b"ERMHDR")).unwrap();
    let all = store.records("");
    all.write(Kind::TimeImpact, "Crane", None, &json!({"version": 1, "name": "Crane", "report": {"update": {"project_id": "HARBOUR"}}}), None).unwrap();
    all.write(Kind::TimeImpact, "Another job", None, &json!({"version": 1, "name": "Another job", "report": {"update": {"project_id": "OTHER"}}}), None).unwrap();
    store
}

#[test]
fn a_project_moves_with_its_saved_work_and_replaces_nothing() {
    let out = temp_dir::TempDir::new();
    let (from, to) = (out.path().join("from.db"), out.path().join("to.db"));
    let mut s = project("HARBOUR");
    s.save(&mut Workspace::create(&from).unwrap()).unwrap();
    let store = records(&from);
    let s = Session::open(&Workspace::open(&from).unwrap(), "HARBOUR").unwrap();
    let (bytes, counts) = schd::pack(&s, Some(&store), "9.9").unwrap();
    assert_eq!((counts.analyses, counts.submissions, counts.marks), (1, 1, 2), "another project's analysis stays behind");
    assert_eq!(schd::counted(counts).join(", "), "saved analyses: 1, submissions: 1, marked items: 2");
    let path = out.path().join("harbour.schd");
    sam_commands::write_new(&path, &bytes).unwrap();

    // To another computer.
    let file = schd::open_file(&path).unwrap();
    let mut there = file.session(None).unwrap();
    there.save(&mut Workspace::create(&to).unwrap()).unwrap();
    // Somebody there has an analysis of that name already.
    let kept = json!({"version": 1, "name": "Crane", "report": {"update": {"project_id": "MINE"}}});
    RecordStore::local(&to).records("").write(Kind::TimeImpact, "Crane", None, &kept, None).unwrap();
    assert_eq!(file.missing_records(&to, "HARBOUR").unwrap(), 3);
    assert_eq!(file.add_records(&to, "HARBOUR").unwrap(), 3);
    let arrived = RecordStore::local(&to);
    let pack = arrived.records("HARBOUR").read(Kind::Submission, "UP01").unwrap().unwrap();
    assert_eq!(pack.attachment.as_deref(), Some(b"ERMHDR".as_slice()));
    let analyses: Vec<_> = arrived.records("").list(Kind::TimeImpact).unwrap().into_iter().map(|r| (r.name, r.body["report"]["update"]["project_id"].clone())).collect();
    assert_eq!(analyses, [("Crane".to_owned(), json!("MINE")), ("Crane (2)".to_owned(), json!("HARBOUR"))]);
    // The same file again: the project is the same, and nothing is added twice.
    let opened = Session::open(&Workspace::open(&to).unwrap(), "HARBOUR").unwrap();
    assert!(file.same_as(&opened));
    // Another version of SAM wrote the same project in another form: it is still the same one.
    let mut other = file.clone();
    other.project = serde_json::to_vec_pretty(&serde_json::from_slice::<serde_json::Value>(&file.project).unwrap()).unwrap();
    assert!(other.project != file.project && other.same_as(&opened));
    assert_eq!((file.missing_records(&to, "HARBOUR").unwrap(), file.add_records(&to, "HARBOUR").unwrap()), (0, 0));

    // As a new project beside the first: its marks and submissions name it.
    let mut copy = file.session(Some("HARBOUR-1")).unwrap();
    copy.save(&mut Workspace::open(&to).unwrap()).unwrap();
    file.add_records(&to, "HARBOUR-1").unwrap();
    let own = arrived.records("HARBOUR-1");
    assert_eq!(own.read(Kind::HealthMarks, "marks").unwrap().unwrap().body["project"], "HARBOUR-1");
    assert_eq!(own.read(Kind::Submission, "UP01").unwrap().unwrap().body["project_id"], "HARBOUR-1");

    // Left out on purpose: the file holds the project alone.
    let (bare, counts) = schd::pack(&s, None, "9.9").unwrap();
    assert!(counts.none() && schd::open(&bare).unwrap().records.is_empty());
}
