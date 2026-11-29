//! UI-05: Update Baseline with chosen data types (the one reviewed `update` command), Add New Baseline
//! from another project and Baselines to Import. SAM's own specification from the standard help, to be confirmed by the
#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs"));
}

use sam_commands::{Session, baseline_network as network, baseline_update::Options, lan::ProjectRevision, new_document};
use sam_domain::{baselines::BaselineSlot, schedule::Hours, workspace::ProjectDocument};
use serde_json::{Value, json};

fn task(s: &mut Session, id: &str, hours: u32) {
    reviewed_seed::run(s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": hours}));
}

/// A saved project OPT with activities A (8 h) and B (16 h).
fn project() -> Session {
    let mut s = Session::new(new_document("OPT", "Options", "2036-03-03 08:00").unwrap()).unwrap();
    task(&mut s, "A", 8);
    task(&mut s, "B", 16);
    Session::from_persisted_state(s.state().clone(), 1).unwrap()
}

/// The project after the baseline: A is 24 h and renamed, B is gone and C is new.
fn changed(base: &ProjectDocument) -> ProjectDocument {
    let mut current = base.clone();
    let c = {
        let mut c = current.input.activities.iter().find(|a| a.id == "A").unwrap().clone();
        c.id = "C".into();
        c
    };
    current.input.activities.retain(|a| a.id != "B");
    current.input.relationships.retain(|r| r.predecessor != "B" && r.successor != "B");
    current.activity_names.remove("B");
    current.input.activities.iter_mut().find(|a| a.id == "A").unwrap().duration_hours = Hours::from_whole(24);
    current.activity_names.insert("A".into(), "Changed".into());
    current.input.activities.push(c);
    current.activity_names.insert("C".into(), "C".into());
    current
}

/// Options that choose the given activity actions and, of the data types, only dates.
fn only(update: bool, add: bool, delete: bool, dates: bool) -> Value {
    let mut o = Options { add_new: add, delete_missing: delete, update_existing: update, ..Options::default() };
    for (_, on) in o.data_types_mut() {
        *on = false;
    }
    o.dates = dates;
    serde_json::to_value(o).unwrap()
}

fn ids(doc: &ProjectDocument) -> Vec<&str> {
    doc.input.activities.iter().map(|a| a.id.as_str()).collect()
}

fn preview(p: ProjectRevision, changes: Value) -> Result<network::Preview, String> {
    let r = serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes})).unwrap();
    network::preview(p, &r).map(|p| p.0)
}

/// Snapshot "Base" assigned to Primary and saved at revision 2, then the project changed and saved at revision 3.
fn with_base() -> (ProjectRevision, String) {
    let s = project();
    let mut p = preview(ProjectRevision { revision: 1, state: s.state().clone() }, json!([
        {"command": "capture", "name": "Base"},
        {"command": "assign", "slot": "primary", "selection": {"source": "captured"}}])).unwrap().project;
    let id = p.state.baselines.keys().next().unwrap().clone();
    p.state.document = changed(&p.state.document);
    p.revision = 3;
    (p, id)
}

fn scoped(options: &Value) -> Value {
    let mut o = options.clone();
    o["scope"] = json!({"scope": "all"});
    o["relationships"] = json!(false);
    o["assignments"] = json!(false);
    o
}

#[test]
fn dates_only_update_changes_matched_durations_and_keeps_everything_else() {
    let (p, id) = with_base();
    let options = scoped(&only(true, false, false, true));
    let done = preview(p.clone(), json!([{"command": "update", "id": id, "options": options}])).unwrap();
    let new_id = done.baseline_report.replaced[0].to.clone();
    assert_ne!(new_id, id);
    let content = done.project.state.baselines[&new_id].read(&new_id, "OPT").unwrap();
    assert_eq!(content.name, "Base");
    assert_eq!(ids(&content.document), ["A", "B"], "no activity added or removed");
    let a = content.document.input.activities.iter().find(|a| a.id == "A").unwrap();
    assert_eq!(a.duration_hours, Hours::from_whole(24));
    assert_eq!(content.document.activity_names["A"], "A", "the name is general data, not chosen");
    assert_eq!(done.project.state.baseline_assignments[&BaselineSlot::Primary], new_id);
    // A stale revision writes nothing.
    let r = serde_json::from_value(json!({"expected_revision": 2, "changes": [{"command": "update", "id": id, "options": options}]})).unwrap();
    assert!(network::preview(p.clone(), &r).err().unwrap().contains("Revision conflict"));
    // Update must come first in a batch.
    let e = preview(p, json!([
        {"command": "assign", "slot": "secondary", "selection": {"source": "current"}},
        {"command": "update", "id": id, "options": options}])).err().unwrap();
    assert!(e.contains("first change"), "{e}");
}

#[test]
fn add_and_remove_follow_the_activity_choices_only() {
    let (p, id) = with_base();
    let options = scoped(&only(false, true, true, false));
    let done = preview(p, json!([{"command": "update", "id": id, "options": options}])).unwrap();
    let new_id = &done.baseline_report.replaced[0].to;
    let content = done.project.state.baselines[new_id].read(new_id, "OPT").unwrap();
    assert_eq!(ids(&content.document), ["A", "C"]);
    assert_eq!(content.document.input.activities[0].duration_hours, Hours::from_whole(8), "existing activities are not updated");
    assert!(!content.document.activity_names.contains_key("B"));
    assert!(content.document.input.relationships.iter().all(|r| r.predecessor != "B" && r.successor != "B"));
}

#[test]
fn default_options_take_every_data_type() {
    let (p, id) = with_base();
    let options = serde_json::to_value(Options::default()).unwrap();
    let done = preview(p, json!([{"command": "update", "id": id, "options": options}])).unwrap();
    let new_id = &done.baseline_report.replaced[0].to;
    let content = done.project.state.baselines[new_id].read(new_id, "OPT").unwrap();
    assert_eq!(ids(&content.document), ["A", "C"]);
    assert_eq!(content.document.activity_names["A"], "Changed");
    // A request written before the data types existed still reads as every type chosen.
    let old: Options = serde_json::from_value(json!({"scope": {"scope": "all"}, "add_new": true, "delete_missing": true,
        "update_existing": true, "relationships": true, "assignments": true})).unwrap();
    assert!(old.general && old.dates && old.constraints && old.wbs && old.codes && old.udfs && old.notebooks && old.steps && old.expenses);
}

#[test]
fn nothing_chosen_is_refused() {
    let (p, id) = with_base();
    let none = scoped(&only(false, false, false, false));
    let e = preview(p.clone(), json!([{"command": "update", "id": id, "options": none}])).err().unwrap();
    assert!(e.contains("Choose at least one"), "{e}");
    let no_types = scoped(&only(true, false, false, false));
    let e = preview(p, json!([{"command": "update", "id": id, "options": no_types}])).err().unwrap();
    assert!(e.contains("data type"), "{e}");
}

#[test]
fn another_project_becomes_a_baseline_under_this_project_and_stays_as_it_was() {
    let mut s = project();
    let mut other_session = Session::new(new_document("OTHER", "Other", "2036-03-03 08:00").unwrap()).unwrap();
    task(&mut other_session, "X", 8);
    let other = other_session.document().clone();
    let before = serde_json::to_string(&other).unwrap();
    let id = s.add_baseline_from_project("From other", &other).unwrap();
    let content = s.state().baselines[&id].read(&id, "OPT").unwrap();
    assert_eq!(content.document.input.project.id, "OPT");
    assert_eq!(ids(&content.document), ["X"]);
    assert!(content.calculation.is_none());
    assert_eq!(serde_json::to_string(&other).unwrap(), before, "the other project is left as it was");
    assert!(s.dirty(), "staged for Commit");
    // The same name, the project itself and unsaved changes are refused.
    let mut saved = Session::from_persisted_state(s.state().clone(), 2).unwrap();
    assert!(saved.add_baseline_from_project("From other", &other).unwrap_err().contains("already exists"));
    let own = saved.document().clone();
    assert!(saved.add_baseline_from_project("Self", &own).unwrap_err().contains("different project"));
    assert!(s.add_baseline_from_project("Again", &other).unwrap_err().contains("Commit current changes"));
}

#[test]
fn chosen_source_import_is_refused_without_a_retained_source_or_choice() {
    let mut s = project();
    assert!(s.source_baselines().is_err());
    assert!(s.import_baselines_from_source_named(Some(&["Any".to_string()])).is_err());
    let p = ProjectRevision { revision: 1, state: s.state().clone() };
    assert!(preview(p, json!([{"command": "import_selected", "names": ["Any"]}])).is_err());
}
