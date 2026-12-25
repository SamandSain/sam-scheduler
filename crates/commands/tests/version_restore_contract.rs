//! Bringing an earlier version back, and the lines of a history.
use sam_commands::{Session, lan::{RevisionEntry, RevisionHistory, history_lines}, new_document, version_restore::prepare};
use serde_json::json;

fn project(names: &[&str]) -> Session {
    let mut s = Session::new(new_document("HIST", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
    for (n, name) in names.iter().enumerate() {
        s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": format!("A{n}"), "name": name, "wbs": "ROOT", "duration_hours": 16})).unwrap()).unwrap();
    }
    s
}

#[test]
fn an_earlier_version_comes_back_without_its_dates_and_says_what_changes() {
    let mut old = project(&["Dig", "Pour"]);
    old.schedule().unwrap();
    let now = project(&["Dig the trench", "Pour", "Cure"]);
    let (preview, state) = prepare(now.state(), 7, old.state().clone(), 3).unwrap();
    assert_eq!((preview.revision, preview.head_revision, preview.kept.len()), (3, 7, 0));
    let rows: Vec<_> = preview.changes.rows.iter().map(|r| (r.activity.as_str(), r.what.as_str(), r.before.as_str(), r.after.as_str())).collect();
    assert_eq!(rows, [("A0", "Activity Name", "Dig the trench", "Dig"), ("A2", "Deleted", "", "")]);
    assert!(state.calculation.is_none(), "the next Schedule gives the dates");
    assert_eq!(state.document.input.activities.len(), 2);
    // The same request gives the same code; another latest version gives another one.
    assert_eq!(prepare(now.state(), 7, old.state().clone(), 3).unwrap().0.preview_sha256, preview.preview_sha256);
    assert_ne!(prepare(now.state(), 8, old.state().clone(), 3).unwrap().0.preview_sha256, preview.preview_sha256);
    assert!(prepare(now.state(), 7, now.state().clone(), 6).unwrap_err().contains("same as the project is now"));
}

#[test]
fn codes_of_today_stay_and_are_named() {
    let old = project(&["Dig"]);
    let mut now = project(&["Dig the trench"]).state().clone();
    now.document.structure_codes = vec![json!({"kind": "anything"})];
    let (preview, state) = prepare(&now, 2, old.state().clone(), 1).unwrap();
    assert_eq!(preview.kept, ["Project, WBS and resource codes"]);
    assert_eq!(state.document.structure_codes, now.document.structure_codes);
    assert_eq!(preview.changes.rows.len(), 1, "{:?}", preview.changes);
    // The rules a project is calculated with change only by its own review, so a version from before that stays where it is.
    now.document.settings.origin = "another".into();
    assert!(prepare(&now, 2, old.state().clone(), 1).unwrap_err().contains("calculation rules"));
}

#[test]
fn changes_that_one_person_makes_close_together_are_one_line() {
    let entry = |revision: i64, at: &str, by: &str, app: Option<&str>, restored_from: Option<i64>| RevisionEntry {
        revision, saved_at: format!("2027-01-05 {at}"), saved_by: Some(by.into()), via_app: app.map(Into::into), name: None, restored_from };
    let mut history = RevisionHistory { project_id: "HIST".into(), head_revision: 9, more: false, revisions: vec![
        entry(9, "10:40", "dana", None, None), entry(8, "10:30", "dana", None, Some(2)), entry(7, "10:29", "dana", None, None), entry(6, "10:15", "dana", None, None),
        entry(5, "10:01", "dana", None, None), entry(4, "10:00", "dana", Some("Claude"), None), entry(3, "09:59", "luis", None, None), entry(2, "09:20", "luis", None, None), entry(1, "09:19", "luis", None, None)] };
    let lines = |history: &RevisionHistory| history_lines(history).iter().map(|line| (line.since, line.last.revision, line.versions)).collect::<Vec<_>>();
    // 8 brought a version back; 4 is an app's; 3 is much later than 2; 1 is where the project begins.
    assert_eq!(lines(&history), [(Some(8), 9, 1), (Some(7), 8, 1), (Some(4), 7, 3), (Some(3), 4, 1), (Some(2), 3, 1), (Some(1), 2, 1), (None, 1, 1)]);
    // When older versions are not listed, the last one read still knows what comes before it.
    history.more = true;
    history.revisions.truncate(3);
    assert_eq!(lines(&history), [(Some(8), 9, 1), (Some(7), 8, 1), (Some(6), 7, 1)]);
}
