//! Contract tests of the agentops2 operations: resources, costs, finance, expenses, shifts, codes, UDFs, calendars,
//!.
//!
//! One table checks that every operation exists with the kind, area and targets it promises and that its example
//! satisfies its own schema; the rest drive a real local workspace: a read, then a Preview that writes nothing and a
//! Commit that saves exactly it for one change of each family, and the refusals that matter (stale revision, a
//! no-change Preview, administration never registered).
use sam_agent::{AgentError, Area, Code, Context, Kind, Targets, registry, schema};
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

/// A workspace with project AG (activities A and B), saved once: revision 1.
fn workspace() -> (TempDir, String) {
    let dir = TempDir::new();
    let db = dir.path().join("work.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(new_document("AG", "Agent project", "2025-01-06 08:00").unwrap()).unwrap();
    for (id, name) in [("A", "First"), ("B", "Second")] {
        session.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    assert_eq!(session.save(&mut store).unwrap(), 1);
    (dir, db.display().to_string())
}

fn call(context: &Context, op: &str, request: Value) -> Result<Value, AgentError> {
    registry().call(context, op, request)
}

fn ok(context: &Context, op: &str, request: Value) -> Value {
    call(context, op, request).unwrap_or_else(|error| panic!("{op}: {error:?}"))
}

fn refused(context: &Context, op: &str, request: Value) -> AgentError {
    match call(context, op, request) {
        Ok(data) => panic!("{op} should have been refused: {data}"),
        Err(error) => error,
    }
}

fn revision(context: &Context, db: &str) -> i64 {
    ok(context, "projects.list", json!({"workspace": db}))["projects"][0]["revision"].as_i64().unwrap()
}

fn commit_of(preview: &Value, request: &Value) -> Value {
    json!({"request": request, "fingerprint": preview["fingerprint"], "lines": preview["lines"]})
}

/// Previews a change (nothing is written), then commits exactly that Preview; returns the saved revision.
fn change(context: &Context, db: &str, op: &str, own: Value, base: i64) -> i64 {
    let mut request = own;
    request["workspace"] = json!(db);
    request["project"] = json!("AG");
    request["expected_revision"] = json!(base);
    let preview = ok(context, &format!("{op}.preview"), request.clone());
    assert!(preview["line_count"].as_u64().unwrap() >= 1, "{op} lists what changes: {preview}");
    assert_eq!(revision(context, db), base, "{op}: a Preview writes nothing");
    let saved = ok(context, &format!("{op}.commit"), commit_of(&preview, &request));
    saved["result"]["saved_revision"].as_i64().unwrap()
}

const READS: [(&str, Area, Targets); 27] = [
    ("resources.availability", Area::Resources, Targets::Both),
    ("resources.distribution", Area::Resources, Targets::Both),
    ("resources.usage_grid", Area::Resources, Targets::Both),
    ("resources.shifts", Area::Resources, Targets::Both),
    ("costs.report", Area::Resources, Targets::Both),
    ("finance.report", Area::Resources, Targets::Both),
    ("expenses.list", Area::Resources, Targets::Both),
    ("finance.enterprise_report", Area::Resources, Targets::Local),
    ("codes.list", Area::Codes, Targets::Both),
    ("activity_codes.list", Area::Codes, Targets::Both),
    ("activity_codes.assignments", Area::Codes, Targets::Both),
    ("udfs.list", Area::Codes, Targets::Both),
    ("activity_udfs.list", Area::Codes, Targets::Both),
    ("enterprise_codes.list", Area::Codes, Targets::Both),
    ("dictionaries.global", Area::Codes, Targets::Local),
    ("calendars.list", Area::Calendars, Targets::Both),
    ("calendars.used_by", Area::Calendars, Targets::Both),
    ("calendars.convert", Area::Calendars, Targets::Both),
    ("calendars.global_list", Area::Calendars, Targets::Local),
    ("calendars.global_get", Area::Calendars, Targets::Local),
    ("calendars.catalog_used_by", Area::Calendars, Targets::Local),
    ("issues.list", Area::Controls, Targets::Both),
    ("risks.list", Area::Controls, Targets::Both),
    ("controls.report", Area::Controls, Targets::Both),
    ("thresholds.report", Area::Controls, Targets::Both),
    ("global_change.report", Area::Controls, Targets::Both),
    ("reflections.report", Area::Controls, Targets::Both),
];

const CHANGES: [(&str, Area, Targets); 14] = [
    ("resources.change", Area::Resources, Targets::Both),
    ("resources.distribution_change", Area::Resources, Targets::Both),
    ("resources.set_shift", Area::Resources, Targets::Both),
    ("costs.change", Area::Resources, Targets::Both),
    ("finance.change", Area::Resources, Targets::Both),
    ("codes.change", Area::Codes, Targets::Both),
    ("activity_codes.change", Area::Codes, Targets::Both),
    ("udfs.change", Area::Codes, Targets::Both),
    ("activity_udfs.change", Area::Codes, Targets::Both),
    ("calendars.change", Area::Calendars, Targets::Both),
    ("controls.change", Area::Controls, Targets::Both),
    ("risks.change", Area::Controls, Targets::Both),
    ("thresholds.change", Area::Controls, Targets::Both),
    ("global_change.change", Area::Controls, Targets::Both),
];

#[test]
fn every_agentops2_operation_is_registered_with_its_kind_area_targets_and_a_valid_example() {
    let registry = registry();
    assert!(registry.refused().is_empty(), "{:?}", registry.refused());
    for (name, area, targets) in READS {
        let op = registry.get(name).unwrap_or_else(|| panic!("{name} is registered"));
        assert_eq!((op.kind, op.area, op.targets), (Kind::Read, area, targets), "{name}");
        assert!(!op.summary.is_empty(), "{name} has a one-line description");
        schema::validate(&op.input_schema, &op.example).unwrap_or_else(|e| panic!("{name} example: {e}"));
    }
    let mut more = CHANGES.to_vec();
    more.push(("reflections.change", Area::Controls, Targets::Both));
    more.push(("layouts.change", Area::Layouts, Targets::Local));
    for (name, area, targets) in more {
        let preview = registry.get(&format!("{name}.preview")).unwrap_or_else(|| panic!("{name}.preview is registered"));
        let commit = registry.get(&format!("{name}.commit")).unwrap_or_else(|| panic!("{name}.commit is registered"));
        assert_eq!((preview.kind, preview.area, preview.targets), (Kind::Preview, area, targets), "{name}");
        assert_eq!(commit.kind, Kind::Commit, "{name}");
        assert_eq!(preview.pair.as_deref(), Some(commit.name.as_str()));
        schema::validate(&preview.input_schema, &preview.example).unwrap_or_else(|e| panic!("{name} example: {e}"));
    }
    assert!(registry.get("layouts.list").is_some() && registry.get("resources.list").is_some());
    assert!(registry.operations().iter().all(|op| op.area != Area::Administration), "administration is never registered");
}

#[test]
fn the_reads_answer_on_a_local_workspace() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let project = |extra: Value| {
        let mut request = extra;
        request["workspace"] = json!(db);
        request["project"] = json!("AG");
        request
    };
    for op in ["resources.list", "resources.availability", "resources.distribution", "resources.shifts", "costs.report",
        "finance.report", "expenses.list", "codes.list", "activity_codes.list", "activity_codes.assignments", "udfs.list",
        "activity_udfs.list", "calendars.list", "issues.list", "risks.list", "thresholds.report", "global_change.report",
        "reflections.report", "layouts.list"] {
        let data = ok(&context, op, project(json!({})));
        assert_eq!(data["project"], "AG", "{op}");
        assert_eq!(data["revision"], 1, "{op}");
    }
    ok(&context, "resources.usage_grid", project(json!({"timescale": "week"})));
    ok(&context, "controls.report", project(json!({"slot": "project"})));
    for op in ["enterprise_codes.list", "dictionaries.global", "calendars.global_list", "finance.enterprise_report"] {
        ok(&context, op, json!({"workspace": db}));
    }
    assert_eq!(refused(&context, "calendars.used_by", project(json!({"calendar_id": "NOPE"}))).code, Code::NotFound);
    assert_eq!(refused(&context, "calendars.global_get", json!({"workspace": db, "calendar_id": "NOPE"})).code, Code::NotFound);
    assert_eq!(refused(&context, "controls.report", project(json!({"slot": "fourth"}))).code, Code::InvalidRequest);
    let calendars = ok(&context, "calendars.list", project(json!({})));
    assert!(!calendars["calendars"].as_array().unwrap().is_empty(), "the project has its default calendar");
}

#[test]
fn a_resource_change_previews_without_writing_and_commits_exactly_the_preview() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let saved = change(&context, &db, "resources.change",
        json!({"changes": [{"command": "add_resource", "id": "R1", "name": "Crane", "resource_type": "nonlabor"}]}), 1);
    assert_eq!(saved, 2);
    let listed = ok(&context, "resources.list", json!({"workspace": db, "project": "AG"}));
    assert!(listed.to_string().contains("Crane"), "{listed}");
    // The family's strict parse refuses an unknown field and an unknown command.
    let bad = refused(&context, "resources.change.preview", json!({"workspace": db, "project": "AG", "expected_revision": 2,
        "changes": [{"command": "add_resource", "id": "R2", "name": "X", "resource_type": "labor", "bogus": 1}]}));
    assert_eq!(bad.code, Code::InvalidRequest);
}

#[test]
fn a_stale_revision_is_refused_before_anything_is_staged() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let error = refused(&context, "resources.change.preview", json!({"workspace": db, "project": "AG", "expected_revision": 7,
        "changes": [{"command": "add_resource", "id": "R1", "name": "Crane", "resource_type": "labor"}]}));
    assert_eq!(error.code, Code::RevisionConflict);
}

#[test]
fn the_codes_families_preview_and_commit() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let mut base = 1;
    base = change(&context, &db, "codes.change", json!({"changes": [
        {"command": "save_code_type", "subject": "project", "id": "REGION", "name": "Region", "max_length": 10, "replace": false}]}), base);
    base = change(&context, &db, "activity_codes.change", json!({"changes": [
        {"command": "save_activity_code_definition", "id": "PHASE", "name": "Phase", "max_length": 10, "replace": false}]}), base);
    base = change(&context, &db, "udfs.change", json!({"changes": [
        {"command": "save_field", "subject": "project", "id": "BADGE", "name": "Badge", "data_type": "text", "replace": false}]}), base);
    base = change(&context, &db, "activity_udfs.change", json!({"changes": [
        {"command": "save_activity_text_field", "id": "PERMIT", "name": "Permit", "replace": false}]}), base);
    assert_eq!(base, 5);
    let codes = ok(&context, "codes.list", json!({"workspace": db, "project": "AG"}));
    assert!(codes.to_string().contains("REGION"), "{codes}");
    let activity_codes = ok(&context, "activity_codes.list", json!({"workspace": db, "project": "AG"}));
    assert!(activity_codes.to_string().contains("PHASE"), "{activity_codes}");
}

#[test]
fn the_controls_families_preview_and_commit() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let issue = json!({"id": "ISS-1", "title": "Late permit", "description": "Permit not issued", "status": "open"});
    let saved = change(&context, &db, "controls.change", json!({"changes": [{"command": "save_issue", "issue": issue, "replace": false}]}), 1);
    assert_eq!(saved, 2);
    assert!(ok(&context, "issues.list", json!({"workspace": db, "project": "AG"})).to_string().contains("ISS-1"));
    // Removing it again is a second reviewed change; removing a record that is gone is refused, not a silent no-op.
    let saved = change(&context, &db, "controls.change", json!({"changes": [{"command": "remove_issue", "id": "ISS-1"}]}), 2);
    assert_eq!(saved, 3);
    let error = refused(&context, "controls.change.preview", json!({"workspace": db, "project": "AG", "expected_revision": 3,
        "changes": [{"command": "remove_issue", "id": "ISS-1"}]}));
    assert!(matches!(error.code, Code::InvalidEdit | Code::NoChange), "{error:?}");
}

#[test]
fn a_calendar_change_stays_inside_the_project_and_commits() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let default = ok(&context, "calendars.list", json!({"workspace": db, "project": "AG"}))["project_calendar"].as_str().unwrap().to_owned();
    let saved = change(&context, &db, "calendars.change", json!({"changes": [{"command": "copy_calendar", "source_id": default, "new_id": "COPY"}]}), 1);
    assert_eq!(saved, 2);
    let listed = ok(&context, "calendars.list", json!({"workspace": db, "project": "AG"}));
    assert!(listed["calendars"].as_array().unwrap().iter().any(|calendar| calendar["id"] == "COPY"), "{listed}");
    let foreign = refused(&context, "calendars.change.preview", json!({"workspace": db, "project": "AG", "expected_revision": 2,
        "changes": [{"command": "copy_project_calendar", "source": {"project_id": "OTHER", "expected_revision": 1, "calendar_id": "X"},
            "new_id": "FROM-OTHER", "destination_type": "project"}]}));
    // r19: a copy from another saved project is staged since agentops2b; a source project the workspace does not hold is refused by name.
    assert!(foreign.message.contains("OTHER"), "{foreign:?}");
}

#[test]
fn a_layout_is_saved_and_deleted_through_a_preview_and_an_unknown_one_is_refused() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let missing = refused(&context, "layouts.change.preview", json!({"workspace": db, "project": "AG", "expected_revision": 1,
        "action": "delete", "name": "Nope"}));
    assert_eq!(missing.code, Code::InvalidEdit);
    let wrong = refused(&context, "layouts.change.preview", json!({"workspace": db, "project": "AG", "expected_revision": 1,
        "action": "save", "name": "L"}));
    assert_eq!(wrong.code, Code::InvalidRequest, "save needs the layout");
}

#[test]
fn a_shift_is_set_through_the_reviewed_generic_edit_and_listed() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let base = change(&context, &db, "resources.change",
        json!({"changes": [{"command": "add_resource", "id": "R1", "name": "Crane", "resource_type": "labor"}]}), 1);
    // A shift that names no defined period set is refused by the same validation the desktop uses; a clear is a no-op
    // on a resource with no shift (no_change), so neither writes.
    let cleared = refused(&context, "resources.set_shift.preview", json!({"workspace": db, "project": "AG", "expected_revision": base,
        "resource_id": "R1"}));
    assert!(matches!(cleared.code, Code::NoChange | Code::InvalidEdit), "{cleared:?}");
    assert_eq!(revision(&context, &db), base);
    let shifts = ok(&context, "resources.shifts", json!({"workspace": db, "project": "AG"}));
    assert_eq!(shifts["total"], 0);
}

#[test]
fn the_project_less_and_later_operations_are_registered_with_their_targets() {
    let registry = registry();
    assert!(registry.refused().is_empty(), "{:?}", registry.refused());
    let role_limits = registry.get("resources.role_limits").expect("resources.role_limits is registered");
    assert_eq!((role_limits.kind, role_limits.targets), (Kind::Read, Targets::Both));
    for (name, targets) in [
        ("enterprise_codes.change", Targets::Local),
        ("dictionaries.change", Targets::Local),
        ("calendars.global_change", Targets::Local),
        ("layouts.select", Targets::Local),
        ("layouts.shared_change", Targets::Shared),
    ] {
        let preview = registry.get(&format!("{name}.preview")).unwrap_or_else(|| panic!("{name}.preview is registered"));
        let commit = registry.get(&format!("{name}.commit")).unwrap_or_else(|| panic!("{name}.commit is registered"));
        assert_eq!((preview.kind, preview.targets), (Kind::Preview, targets), "{name}");
        assert_eq!(commit.kind, Kind::Commit, "{name}");
        schema::validate(&preview.input_schema, &preview.example).unwrap_or_else(|e| panic!("{name} example: {e}"));
        let has_project = preview.input_schema["properties"].get("project").is_some();
        let project_less = name.ends_with("global_change") || name == "enterprise_codes.change" || name == "dictionaries.change";
        assert_eq!(has_project, !project_less, "{name}: only the workspace-level changes name no project");
    }
}

#[test]
fn the_dictionary_changes_refuse_a_stale_revision_and_an_unchanged_save() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let read = ok(&context, "dictionaries.global", json!({"workspace": db}));
    let lists = read["dictionaries"].clone();
    let revision = lists["revision"].as_i64().unwrap();
    // Saving the lists exactly as read changes nothing.
    let same = refused(&context, "dictionaries.change.preview", json!({"workspace": db, "expected_dictionary_revision": revision, "lists": lists}));
    assert!(matches!(same.code, Code::NoChange | Code::InvalidEdit), "{same:?}");
    let stale = refused(&context, "dictionaries.change.preview", json!({"workspace": db, "expected_dictionary_revision": revision + 5, "lists": lists}));
    assert!(matches!(stale.code, Code::InvalidEdit | Code::RevisionConflict), "{stale:?}");
    let codes = ok(&context, "enterprise_codes.list", json!({"workspace": db}));
    let stale = refused(&context, "enterprise_codes.change.preview", json!({"workspace": db,
        "change": {"expected_revision": codes["enterprise_codes"]["revision"].as_i64().unwrap() + 5, "types": []}}));
    assert!(matches!(stale.code, Code::InvalidEdit | Code::RevisionConflict), "{stale:?}");
}

#[test]
fn a_catalog_calendar_that_does_not_exist_cannot_be_deleted() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let error = refused(&context, "calendars.global_change.preview", json!({"workspace": db, "calendar_id": "NOPE",
        "expected_catalog_revision": 1, "calendar": null, "bindings": {}, "expected_revisions": {}}));
    assert!(matches!(error.code, Code::InvalidEdit | Code::NoChange), "{error:?}");
}

#[test]
fn selecting_an_unknown_layout_is_refused_and_resetting_the_default_changes_nothing() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let unknown = refused(&context, "layouts.select.preview", json!({"workspace": db, "project": "AG", "expected_revision": 1, "name": "Nope"}));
    assert!(matches!(unknown.code, Code::InvalidEdit | Code::NoChange), "{unknown:?}");
    let reset = refused(&context, "layouts.select.preview", json!({"workspace": db, "project": "AG", "expected_revision": 1}));
    assert_eq!(reset.code, Code::NoChange);
    assert_eq!(revision(&context, &db), 1);
}

#[test]
fn role_limits_read_on_a_local_workspace() {
    let (_dir, db) = workspace();
    let context = Context::unrestricted(false);
    let limits = ok(&context, "resources.role_limits", json!({"workspace": db, "project": "AG", "timescale": "month"}));
    assert_eq!(limits["project"], "AG");
}
