//! r19-cli: the everyday planning operations an agent gets as first-class tools (an activity's constraints, progress and
//! calendar; the schedule options; Level Resources), each as a Preview that writes nothing and a Commit of exactly that
//! Preview. Run once at the end of the build.
use sam_agent::{AgentError, Context, Kind, registry};
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

/// Two activities that need the same one-unit resource at the same time, so leveling has something to do.
fn workspace() -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("planning.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(new_document("PL", "Planning", "2102-01-02 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut session, json!({"command": "add_resource", "id": "R", "name": "Crew", "resource_type": "labor"}));
    reviewed_seed::run(&mut session, json!({"command": "assign_resource_calendar", "resource_id": "R", "calendar_id": "STANDARD-5D"}));
    reviewed_seed::run(&mut session, json!({"command": "set_resource_capacity", "resource_id": "R", "units_per_hour": "1"}));
    for (id, hours) in [("A", 8), ("B", 8)] {
        reviewed_seed::run(&mut session, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": hours}));
        reviewed_seed::run(&mut session, json!({"command": "add_resource_assignment", "activity_id": id, "resource_id": "R",
            "planned_units_hours": hours.to_string(), "remaining_units_hours": hours.to_string()}));
    }
    assert_eq!(session.save(&mut store).unwrap(), 1);
    (dir, db.display().to_string())
}

fn call(op: &str, request: Value) -> Result<Value, AgentError> {
    registry().call(&Context::unrestricted(false), op, request)
}

/// Preview, check it wrote nothing, then Commit exactly it; returns the Preview.
fn reviewed(db: &str, op: &str, revision: i64, own: Value) -> Value {
    let mut request = json!({"workspace": db, "project": "PL", "expected_revision": revision});
    request.as_object_mut().unwrap().extend(own.as_object().unwrap().clone());
    let preview = call(&format!("{op}.preview"), request.clone()).unwrap_or_else(|e| panic!("{op}.preview: {e:?}"));
    let listed = call("projects.list", json!({"workspace": db})).unwrap();
    assert_eq!(listed["projects"][0]["revision"], revision, "{op}: a Preview writes nothing");
    let commit = json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]});
    call(&format!("{op}.commit"), commit).unwrap_or_else(|e| panic!("{op}.commit: {e:?}"));
    preview
}

fn revision(db: &str) -> i64 {
    call("projects.list", json!({"workspace": db})).unwrap()["projects"][0]["revision"].as_i64().unwrap()
}

#[test]
fn the_planning_operations_are_registered_as_previews_with_commits_and_descriptions() {
    for name in ["activities.constraints", "activities.progress", "activities.calendar", "scheduling.options_change", "scheduling.level"] {
        let preview = registry().get(&format!("{name}.preview")).unwrap_or_else(|| panic!("{name}.preview is registered"));
        let commit = registry().get(&format!("{name}.commit")).unwrap_or_else(|| panic!("{name}.commit is registered"));
        assert_eq!(preview.kind, Kind::Preview);
        assert_eq!(commit.kind, Kind::Commit);
        assert!(preview.summary.len() > 40, "{name} says what it does");
    }
    let options = registry().get("scheduling.options").expect("scheduling.options is registered");
    assert_eq!(options.kind, Kind::Read);
}

#[test]
fn constraints_progress_and_schedule_options_save_exactly_what_was_previewed() {
    let (_dir, db) = workspace();
    let preview = reviewed(&db, "activities.constraints", 1, json!({"id": "A", "primary": {"kind": "start_on_or_after", "date": "2102-01-05 08:00"}}));
    assert!(!preview["lines"].as_array().unwrap().is_empty());
    let listed = call("activities.list", json!({"workspace": db, "project": "PL", "ids": ["A"]})).unwrap();
    assert_eq!(listed["activities"][0]["constraints"][0]["date"], "2102-01-05 08:00");
    assert_eq!(revision(&db), 2);

    let options = call("scheduling.options", json!({"workspace": db, "project": "PL"})).unwrap();
    assert_ne!(options["options"]["critical_method"], "longest_path");
    reviewed(&db, "scheduling.options_change", 2, json!({"changes": {"critical_method": "longest_path"}}));
    let options = call("scheduling.options", json!({"workspace": db, "project": "PL"})).unwrap();
    assert_eq!(options["options"]["critical_method"], "longest_path");

    let unknown = call("scheduling.options_change.preview", json!({"workspace": db, "project": "PL", "expected_revision": 3, "changes": {"no_such_option": 1}})).unwrap_err();
    assert!(unknown.message.contains("not a schedule option"), "{}", unknown.message);

    // Progress: a started activity needs an actual start on or before the data date, which is the project's start here; its
    // resource assignments' progress can be given with it.
    let progress = reviewed(&db, "activities.progress", 3, json!({"id": "B", "status": "in_progress", "actual_start": "2102-01-02 08:00", "remaining_duration_hours": 6,
        "assignments": [{"resource_id": "R", "actual_units_hours": "2", "remaining_units_hours": "6"}]}));
    // Without the assignments' progress the activity's own progress is still taken, and its assignments follow it (their
    // remaining units follow the Remaining Duration by the duration type); no remaining Units/Time is made beside a planned
    // one that holds none, so the Preview is not refused for it.
    let without = call("activities.progress.preview", json!({"workspace": db, "project": "PL", "expected_revision": 4, "id": "A", "status": "in_progress", "actual_start": "2102-01-02 08:00", "remaining_duration_hours": 4}))
.unwrap_or_else(|e| panic!("an assigned activity's progress without its assignments is previewed: {e:?}"));
    assert!(!without["lines"].as_array().unwrap().is_empty());
    assert!(!progress["lines"].as_array().unwrap().is_empty());
    let listed = call("activities.list", json!({"workspace": db, "project": "PL", "ids": ["B"]})).unwrap();
    assert_eq!(listed["activities"][0]["status"], "in_progress");
}

#[test]
fn a_commit_that_is_not_the_preview_is_refused() {
    let (_dir, db) = workspace();
    let request = json!({"workspace": db, "project": "PL", "expected_revision": 1, "id": "A", "primary": {"kind": "start_on_or_after", "date": "2102-01-05 08:00"}});
    let preview = call("activities.constraints.preview", request.clone()).unwrap();
    let mut other = request.clone();
    other["primary"]["date"] = json!("2102-01-06 08:00");
    let error = call("activities.constraints.commit", json!({"request": other, "fingerprint": preview["fingerprint"], "lines": preview["lines"]})).unwrap_err();
    assert_eq!(error.code, sam_agent::Code::PreviewMismatch);
    assert_eq!(revision(&db), 1, "nothing was written");
}

#[test]
fn level_resources_is_previewed_saved_and_cleared() {
    let (_dir, db) = workspace();
    reviewed(&db, "schedule", 1, json!({}));
    let rev = revision(&db);
    let preview = reviewed(&db, "scheduling.level", rev, json!({}));
    let lines = preview["lines"].as_array().unwrap();
    assert!(lines.iter().any(|line| line["field"] == "Leveled start"), "the lines name the activity that starts later: {lines:?}");
    assert_eq!(revision(&db), rev + 1, "the leveling scenario is a new revision");
    let again = call("scheduling.level.preview", json!({"workspace": db, "project": "PL", "expected_revision": rev + 1, "clear": true})).unwrap();
    assert_eq!(again["lines"][0]["after"], "Removed");
    reviewed(&db, "scheduling.level", rev + 1, json!({"clear": true}));
    let nothing = call("scheduling.level.preview", json!({"workspace": db, "project": "PL", "expected_revision": rev + 2, "clear": true})).unwrap_err();
    assert!(nothing.message.contains("no leveling scenario"), "{}", nothing.message);
}

#[test]
fn refusals_are_worded_for_a_planner_not_the_command_layer() {
    let said = sam_agent::plain_words("Costs accept local documents only; retained source schedule stays unchanged");
    assert_eq!(said, "Costs work only on a project made in SAM. The imported file is unchanged");
    assert_eq!(
        sam_agent::plain_words("Editing local steps on a source-backed project is unavailable"),
        "Editing local steps is not available on a project imported from a file"
);
    let error = AgentError::new(sam_agent::Code::InvalidEdit, "Resource shifts accept native SAM documents only; retained source schedule stays unchanged");
    assert!(!error.message.contains("retained source") && !error.message.contains("native SAM documents"), "{}", error.message);
}
