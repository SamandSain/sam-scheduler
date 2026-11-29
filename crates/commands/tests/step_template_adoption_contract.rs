//! with its own templates moves them into the workspace's list when it is opened (same name and steps = one template;
//! a conflict keeps a suffix and a note), Apply Template reads that list, and a shared project's window sets the
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{new_document, step_templates, subject_udf as udf, Session};
use sam_storage::Workspace;
use serde_json::{json, Value};

fn template(id: &str, name: &str, steps: &[(&str, u32)]) -> Value {
    let steps: Vec<Value> = steps.iter().enumerate().map(|(i, (n, w))| json!({"id": format!("S{}", i + 1), "name": n, "weight": w})).collect();
    json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":id,"name":name,"steps":steps}}})
}
fn new_project(id: &str, templates: &[Value]) -> Session {
    let mut s = Session::new(new_document(id, id, "2026-11-23 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A100","name":"A100","wbs":"ROOT","duration_hours":8}));
    for t in templates {
        reviewed_seed::run(&mut s, t.clone());
    }
    s
}
fn own(s: &Session) -> Vec<String> {
    step_templates::project_templates(s.document()).unwrap().into_iter().map(|t| t.id).collect()
}
fn listed(w: &Workspace) -> Vec<(String, String, usize)> {
    w.global_dictionaries().unwrap().step_templates.into_iter().map(|t| (t.id, t.name, t.steps.len())).collect()
}
fn strings(rows: &[(&str, &str, usize)]) -> Vec<(String, String, usize)> {
    rows.iter().map(|(a, b, n)| (a.to_string(), b.to_string(), *n)).collect()
}

#[test]
fn opening_moves_a_projects_templates_into_the_workspace_list_once() {
    let temp = test_temp::TempDir::new();
    let mut w = Workspace::create(&temp.path().join("templates.db")).unwrap();
    new_project("P1", &[template("INSP", "Inspection", &[("Inspect", 2), ("Approve", 1)]), template("POUR", "Pour", &[("Form", 1)])]).save(&mut w).unwrap();
    new_project("P2", &[template("INSP2", "Inspection", &[("Inspect", 2), ("Approve", 1)]), template("POUR", "Pour", &[("Form", 1), ("Cast", 3)])]).save(&mut w).unwrap();

    let mut s1 = Session::open(&w, "P1").unwrap();
    let revision = s1.revision();
    let notes = step_templates::adopt(&mut w, &mut s1).unwrap();
    assert_eq!(notes, vec!["Moved 2 step template(s) of project P1 to the workspace's Activity Step Templates (2 added, 0 already there).".to_string()]);
    assert!(own(&s1).is_empty());
    assert!(!s1.dirty() && s1.revision() > revision, "the project is saved without its own templates");
    assert!(!s1.undo(), "the move is not the user's edit: nothing to undo");
    // The saved project holds none, so opening it again moves nothing.
    let mut again = Session::open(&w, "P1").unwrap();
    assert!(own(&again).is_empty());
    assert!(step_templates::adopt(&mut w, &mut again).unwrap().is_empty());

    // P2: the same name and steps join INSP (its own ID does not matter); POUR differs, so it is kept with a suffix.
    let mut s2 = Session::open(&w, "P2").unwrap();
    let notes = step_templates::adopt(&mut w, &mut s2).unwrap();
    assert!(notes.iter().any(|n| n == "Step template POUR (Pour) of project P2 differs from the workspace's template with that ID or name; kept as POUR-2 (Pour (P2))."), "{notes:?}");
    assert_eq!(notes.last().unwrap(), "Moved 2 step template(s) of project P2 to the workspace's Activity Step Templates (1 added, 1 already there).");
    assert_eq!(listed(&w), strings(&[("INSP", "Inspection", 2), ("POUR", "Pour", 1), ("POUR-2", "Pour (P2)", 2)]));
    assert!(own(&s2).is_empty());

    // The project lists the workspace's templates and applies one from there; a reopened session reads them too.
    assert_eq!(s2.step_templates().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), vec!["INSP", "POUR", "POUR-2"]);
    let mut reopened = Session::open(&w, "P2").unwrap();
    reviewed_seed::run(&mut reopened, json!({"command":"edit_activity_details","edit":{"operation":"apply_template","template_id":"POUR-2","activity_id":"A100"}}));
    let steps: Vec<&str> = reopened.document().activity_details.iter().filter(|r| r["kind"] == "sam_weighted_step_v1").map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(steps, vec!["Form", "Cast"]);
    // A session with no workspace knows only the project's own templates.
    let mut alone = Session::new(reopened.document().clone()).unwrap();
    let refused = alone.execute(serde_json::from_value(json!({"command":"edit_activity_details","edit":{"operation":"apply_template","template_id":"INSP","activity_id":"A100"}})).unwrap());
    assert!(refused.unwrap_err().contains("Unknown step template"));
}

#[test]
fn a_template_whose_steps_hold_field_values_stays_with_its_project() {
    let temp = test_temp::TempDir::new();
    let mut w = Workspace::create(&temp.path().join("kept.db")).unwrap();
    let mut s = new_project("P3", &[template("CHK", "Checks", &[("Look", 1)]), template("FREE", "Free", &[("Go", 1)])]);
    s.save(&mut w).unwrap();
    let request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [
        {"command":"save_field","subject":"step_template","id":"NOTE","name":"Note","data_type":"text","replace":false},
        {"command":"set_value","subject":"step_template","subject_id":"CHK/S1","field_id":"NOTE","value":"see drawing","replace":false}
    ]}))
.unwrap();
    let mut staged = udf::stage(sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).unwrap();
    staged.save(&mut w).unwrap();

    let mut opened = Session::open(&w, "P3").unwrap();
    let notes = step_templates::adopt(&mut w, &mut opened).unwrap();
    assert!(notes.iter().any(|n| n.starts_with("Step template CHK (Checks) stays in project P3: its steps hold user-defined field values.")), "{notes:?}");
    assert_eq!(own(&opened), vec!["CHK"]);
    assert_eq!(listed(&w), strings(&[("FREE", "Free", 1)]));
    assert_eq!(opened.step_templates().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), vec!["FREE", "CHK"]);
    // The kept template's field value still names a template the project holds, so the project saves.
    let mut later = Session::open(&w, "P3").unwrap();
    reviewed_seed::run(&mut later, json!({"command":"edit_activity_details","edit":{"operation":"apply_template","template_id":"CHK","activity_id":"A100"}}));
    later.save(&mut w).unwrap();
}

#[test]
fn a_shared_projects_window_sets_its_templates_in_one_edit() {
    let mut s = new_project("P4", &[template("T1", "First", &[("One", 1)]), template("T2", "Second", &[("Two", 2)])]);
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"set_templates","templates":[
        {"id":"T2","name":"Second, renamed","steps":[{"id":"S1","name":"Two","weight":2,"description":"<p>Check</p>"}]},
        {"id":"T3","name":"Third","steps":[{"id":"S1","name":"Three","weight":1}]}
    ]}}));
    let templates = step_templates::project_templates(s.document()).unwrap();
    assert_eq!(templates.iter().map(|t| (t.id.as_str(), t.name.as_str())).collect::<Vec<_>>(), vec![("T2", "Second, renamed"), ("T3", "Third")]);
    assert_eq!(templates[0].steps[0].description, "<p>Check</p>");
    assert!(s.undo(), "one edit for the whole window");
    assert_eq!(own(&s), vec!["T1", "T2"]);
    let twice = reviewed_seed::try_run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"set_templates","templates":[
        {"id":"T9","name":"A","steps":[{"id":"S1","name":"A","weight":1}]},
        {"id":"t9","name":"B","steps":[{"id":"S1","name":"B","weight":1}]}
    ]}}));
    assert!(twice.unwrap_err().contains("share the ID"));
    let empty = reviewed_seed::try_run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"set_templates","templates":[
        {"id":"T5","name":"No steps","steps":[]}
    ]}}));
    assert!(empty.unwrap_err().contains("at least one step"));
}
