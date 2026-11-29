//! Reviewed activity code and field (UDF) definitions: Preview is read-only, Commit equals the
//! Preview, a stale revision, a changed request and an unavailable removal write nothing, a
//! reopened store reads the same values, and the generic route refuses both families.
use sam_commands::{Command, Session, activity_code_definitions as codes, activity_udf_definitions as udfs, lan::ProjectRevision, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn store() -> Workspace {
    Workspace::create(&std::env::temp_dir().join(format!("actdef-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))).unwrap()
}

/// A project saved in a store and reopened, as every real route sees it (no direct editing).
fn opened(w: &mut Workspace) -> Session {
    let mut s = Session::new(new_document("DEF", "Definitions", "2170-02-05 08:00").unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    s.schedule().unwrap();
    s.save(w).unwrap();
    Session::open(w, "DEF").unwrap()
}

fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

fn code_request(revision: i64, changes: Vec<Value>) -> codes::Request {
    serde_json::from_value(json!({"expected_revision": revision, "changes": changes})).unwrap()
}

fn udf_request(revision: i64, changes: Vec<Value>) -> udfs::Request {
    serde_json::from_value(json!({"expected_revision": revision, "changes": changes})).unwrap()
}

fn define_code(id: &str, name: &str, max: u16, replace: bool) -> Value {
    json!({"command":"save_activity_code_definition","id":id,"name":name,"max_length":max,"replace":replace})
}

fn code_value(code: &str, id: &str, name: &str, replace: bool) -> Value {
    json!({"command":"save_activity_code_value","code_id":code,"value":{"id":id,"name":name,"description":"Side"},"replace":replace})
}

fn bytes(s: &Session) -> Vec<u8> {
    serde_json::to_vec(s.state()).unwrap()
}

/// Commit the exact Preview the way every route does: stage again, compare the identity, save.
fn commit_codes(w: &mut Workspace, s: &Session, request: &codes::Request, approved: &str) -> Result<i64, String> {
    let staged = codes::stage(current(s), request)?;
    let preview = codes::preview(&staged)?;
    if preview.preview_sha256 != approved {
        return Err("Codes preview mismatch".into());
    }
    let mut staged = staged.session;
    staged.save(w).map_err(|e| e.to_string())?;
    Ok(staged.revision())
}

#[test]
fn code_definitions_preview_is_read_only_commit_equals_preview_and_reopens() {
    let mut w = store();
    let s = opened(&mut w);
    let before = bytes(&s);
    let history = w.history("DEF").unwrap();
    let request = code_request(s.revision(), vec![
        define_code("ZONE", "Zone", 12, false),
        code_value("ZONE", "N", "North", false),
        code_value("ZONE", "NE", "North east", false),
        json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"NE","parent_id":"N"}),
    ]);
    let staged = codes::stage(current(&s), &request).unwrap();
    let preview = codes::preview(&staged).unwrap();
    // Preview lists exact before and after values and wrote nothing.
    let report = &preview.definitions_report;
    assert_eq!(report["changes"][0]["code_id"], "ZONE");
    assert_eq!(report["changes"][0]["change"], "added");
    assert_eq!(report["changes"][0]["after"], json!({"id":"ZONE","name":"Zone","max_length":12}));
    assert_eq!(report["changes"][0]["values"].as_array().unwrap().len(), 2);
    assert_eq!(report["changes"][0]["values"][1]["after"]["parent_id"], "N");
    assert_eq!(report["before"], json!([]));
    assert_eq!(bytes(&s), before);
    assert_eq!(w.history("DEF").unwrap(), history);
    // The same request previews to the same identity; Commit saves exactly that state.
    let again = codes::preview(&codes::stage(current(&s), &request).unwrap()).unwrap();
    assert_eq!(again.preview_sha256, preview.preview_sha256);
    let revision = commit_codes(&mut w, &s, &request, &preview.preview_sha256).unwrap();
    assert_eq!(revision, s.revision() + 1);
    // A fresh open reads the same definitions.
    let reopened = Session::open(&w, "DEF").unwrap();
    assert_eq!(serde_json::to_vec(&reopened.document().activity_code_directory).unwrap(), serde_json::to_vec(&preview.project.state.document.activity_code_directory).unwrap());
    assert_eq!(reopened.document().activity_code_directory.len(), 1);
}

#[test]
fn code_definition_refusals_write_nothing() {
    let mut w = store();
    let s = opened(&mut w);
    let request = code_request(s.revision(), vec![define_code("ZONE", "Zone", 8, false), code_value("ZONE", "N", "North", false)]);
    let preview = codes::preview(&codes::stage(current(&s), &request).unwrap()).unwrap();
    // A changed request cannot commit the approved Preview.
    let other = code_request(s.revision(), vec![define_code("ZONE", "Zone", 9, false)]);
    let before = bytes(&s);
    let history = w.history("DEF").unwrap();
    assert!(commit_codes(&mut w, &s, &other, &preview.preview_sha256).unwrap_err().contains("mismatch"));
    // A stale revision refuses.
    let stale = code_request(s.revision() + 3, vec![define_code("ZONE", "Zone", 8, false)]);
    assert!(codes::stage(current(&s), &stale).err().unwrap().contains("Revision conflict"));
    assert_eq!(w.history("DEF").unwrap(), history);
    assert_eq!(bytes(&Session::open(&w, "DEF").unwrap()), before);
    // Save it, then try the removals the ordinary commands always refused.
    commit_codes(&mut w, &s, &request, &preview.preview_sha256).unwrap();
    let mut s = Session::open(&w, "DEF").unwrap();
    // An assigned activity keeps its value: the activity family owns the assignment.
    s.allow_direct_family_editing();
    s.execute(serde_json::from_value(json!({"command":"assign_activity_code","activity_id":"A","code_id":"ZONE","value_id":"N","replace":false})).unwrap()).unwrap();
    s.save(&mut w).unwrap();
    let s = Session::open(&w, "DEF").unwrap();
    let revision = s.revision();
    for (changes, expected) in [
        (vec![json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"N"})], "assignments"),
        (vec![json!({"command":"remove_activity_code_definition","id":"ZONE"})], "values"),
        (vec![define_code("ZONE", "Zone", 8, false)], "explicitly replace"),
        (vec![define_code("CODE", "Zone", 8, false)], "Duplicate"),
        (vec![json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"N","parent_id":"NOPE"})], "unknown parent"),
        (vec![json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"N","parent_id":"N"})], "parent cycle"),
    ] {
        let error = codes::stage(current(&s), &code_request(revision, changes)).err().unwrap();
        assert!(error.contains(expected), "{error}");
    }
    // A later bad change publishes no earlier one: the batch is atomic.
    let error = codes::stage(current(&s), &code_request(revision, vec![define_code("TWO", "Two", 8, false), code_value("MISSING", "X", "X", false)])).err().unwrap();
    assert!(error.contains("Unknown Code ID"), "{error}");
    assert_eq!(Session::open(&w, "DEF").unwrap().revision(), revision);
    // Assignments are untouched by the route.
    assert_eq!(Session::open(&w, "DEF").unwrap().document().activity_code_assignments.len(), 1);
}

#[test]
fn field_definitions_preview_is_read_only_commit_equals_preview_and_reopens() {
    let mut w = store();
    let s = opened(&mut w);
    let before = bytes(&s);
    let request = udf_request(s.revision(), vec![
        json!({"command":"save_activity_text_field","id":"TXT","name":"Memo","replace":false}),
        json!({"command":"save_activity_integer_field","id":"CNT","name":"Count","replace":false}),
    ]);
    let staged = udfs::stage(current(&s), &request).unwrap();
    let preview = udfs::preview(&staged).unwrap();
    let report = &preview.definitions_report;
    assert_eq!(report["changes"].as_array().unwrap().len(), 2);
    assert_eq!(report["changes"][1]["after"], json!({"id":"CNT","name":"Count","data_type":"integer"}));
    assert_eq!(report["before"], json!([]));
    assert_eq!(bytes(&s), before);
    let mut staged = staged.session;
    staged.save(&mut w).unwrap();
    let reopened = Session::open(&w, "DEF").unwrap();
    assert_eq!(reopened.document().activity_udf_definitions, preview.project.state.document.activity_udf_definitions);
    // Rename in place; a type change and a removal with a value are refused with zero writes.
    let mut s = reopened;
    s.allow_direct_family_editing();
    s.execute(serde_json::from_value(json!({"command":"set_activity_field_text","activity_id":"A","field_id":"TXT","text":"hello","replace":false})).unwrap()).unwrap();
    s.save(&mut w).unwrap();
    let s = Session::open(&w, "DEF").unwrap();
    let revision = s.revision();
    for (changes, expected) in [
        (vec![json!({"command":"save_activity_integer_field","id":"TXT","name":"Memo","replace":true})], "types stay fixed"),
        (vec![json!({"command":"remove_activity_text_field","id":"TXT"})], "Clear every value"),
        (vec![json!({"command":"save_activity_text_field","id":"TXT","name":"Memo","replace":false})], "explicitly replace"),
    ] {
        let error = udfs::stage(current(&s), &udf_request(revision, changes)).err().unwrap();
        assert!(error.contains(expected), "{error}");
    }
    let rename = udf_request(revision, vec![json!({"command":"save_activity_text_field","id":"TXT","name":"Notes","replace":true})]);
    let preview = udfs::preview(&udfs::stage(current(&s), &rename).unwrap()).unwrap();
    assert_eq!(preview.definitions_report["changes"][0]["change"], "changed");
    assert_eq!(preview.definitions_report["changes"][0]["values_held"], 1);
    assert!(udfs::stage(current(&s), &udf_request(revision - 1, rename.changes.iter().map(|c| serde_json::to_value(c).unwrap()).collect())).is_err());
    assert_eq!(Session::open(&w, "DEF").unwrap().revision(), revision);
}

#[test]
fn the_generic_route_refuses_both_families_with_zero_writes() {
    let mut w = store();
    let s0 = opened(&mut w);
    // Seed through the reviewed routes.
    let r = code_request(s0.revision(), vec![define_code("ZONE", "Zone", 8, false), code_value("ZONE", "N", "North", false), code_value("ZONE", "S", "South", false)]);
    let mut staged = codes::stage(current(&s0), &r).unwrap().session;
    staged.save(&mut w).unwrap();
    let s1 = Session::open(&w, "DEF").unwrap();
    let r = udf_request(s1.revision(), vec![json!({"command":"save_activity_text_field","id":"TXT","name":"Memo","replace":false})]);
    let mut staged = udfs::stage(current(&s1), &r).unwrap().session;
    staged.save(&mut w).unwrap();
    for generic in [
        define_code("NEW", "New", 8, false),
        define_code("ZONE", "Area", 8, true),
        code_value("ZONE", "E", "East", false),
        json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"S","parent_id":"N"}),
        json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"S"}),
        json!({"command":"save_activity_text_field","id":"TXT","name":"Notes","replace":true}),
        json!({"command":"save_activity_indicator_field","id":"IND","name":"Ind","replace":false}),
        json!({"command":"save_activity_integer_field","id":"INT","name":"Int","replace":false}),
        json!({"command":"save_activity_number_field","id":"NUM","name":"Num","replace":false}),
        json!({"command":"remove_activity_text_field","id":"TXT"}),
    ] {
        let mut s = Session::open(&w, "DEF").unwrap();
        let before = bytes(&s);
        let history = w.history("DEF").unwrap();
        let command: Command = serde_json::from_value(generic.clone()).unwrap();
        let error = s.execute(command).err().unwrap_or_else(|| panic!("generic bypass: {generic}"));
        assert!(error.contains("Preview and Commit"), "{generic}: {error}");
        assert!(error.contains("activity-codes") || error.contains("activity-udfs"), "{error}");
        assert_eq!(bytes(&s), before);
        assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), (false, false, false));
        assert_eq!(w.history("DEF").unwrap(), history);
    }
    // Assignments and values stay with the activity family: still ordinary commands.
    let mut s = Session::open(&w, "DEF").unwrap();
    s.execute(serde_json::from_value(json!({"command":"assign_activity_code","activity_id":"A","code_id":"ZONE","value_id":"N","replace":false})).unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command":"set_activity_field_text","activity_id":"A","field_id":"TXT","text":"x","replace":false})).unwrap()).unwrap();
}

#[test]
fn definition_limits_accept_the_largest_and_refuse_the_first_invalid_case_at_preview() {
    let mut w = store();
    let s = opened(&mut w);
    let rev = s.revision();
    let id40 = "C".repeat(40);
    let name256 = "N".repeat(256);
    // Largest valid.
    let ok = code_request(rev, vec![define_code(&id40, &name256, 255, false), code_value(&id40, &"V".repeat(40), &"x".repeat(255), false)]);
    assert!(codes::preview(&codes::stage(current(&s), &ok).unwrap()).is_ok());
    // First invalid.
    for (change, expected) in [
        (define_code(&"C".repeat(41), "Name", 8, false), "1-40"),
        (define_code("OK", &"N".repeat(257), 8, false), "1..256"),
        (define_code("OK", "Name", 256, false), "1..255"),
        (define_code("OK", "Name", 0, false), "1..255"),
    ] {
        let error = codes::stage(current(&s), &code_request(rev, vec![change])).err().unwrap();
        assert!(error.contains(expected), "{error}");
    }
    let error = codes::stage(current(&s), &code_request(rev, vec![define_code("OK", "Name", 3, false), code_value("OK", "V", "four", false)])).err().unwrap();
    assert!(error.contains("exceeds maximum length"), "{error}");
    let ok = udf_request(rev, vec![json!({"command":"save_activity_text_field","id":"F".repeat(40),"name":"N".repeat(256),"replace":false})]);
    assert!(udfs::preview(&udfs::stage(current(&s), &ok).unwrap()).is_ok());
    for changes in [
        json!({"command":"save_activity_text_field","id":"F".repeat(41),"name":"Name","replace":false}),
        json!({"command":"save_activity_text_field","id":"F","name":"N".repeat(257),"replace":false}),
    ] {
        assert!(udfs::stage(current(&s), &udf_request(rev, vec![changes])).is_err());
    }
}

#[test]
fn company_projection_holds_the_family_authority() {
    let mut w = store();
    let s = opened(&mut w);
    let mut s = Session::from_persisted_state(s.state().clone(), s.revision()).unwrap();
    let code: sam_domain::activity_codes::ActivityCode = serde_json::from_value(json!({
        "kind":"sam_project_activity_code_v1","id":"CO","name":"Company","max_length":8,"values":[{"id":"A","name":"Alpha","description":""}]})).unwrap();
    codes::apply_company_projection(&mut s, code, false).unwrap();
    assert_eq!(s.document().activity_code_directory.len(), 1);
    let field: sam_domain::activity_udf::Definition = serde_json::from_value(json!({"kind":"sam_activity_udf_definition_v1","id":"CF","name":"Company field","data_type":"number"})).unwrap();
    udfs::apply_company_projection(&mut s, field, false).unwrap();
    assert_eq!(s.document().activity_udf_definitions.len(), 1);
}
