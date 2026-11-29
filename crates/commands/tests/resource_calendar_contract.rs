#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn choose(id: &str, calendar: Option<&str>) -> Value {
    json!({"command":"assign_resource_calendar","resource_id":id,"calendar_id":calendar})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("RC", "Resource calendars", "2026-11-09 08:00").unwrap())
.unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":10}),
);
    apply(
        &mut s,
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
);
    let mut cal = s.document().input.calendar.clone();
    cal.id = "NIGHT".into();
    cal.working_weekdays = vec![6, 7];
    cal.work_intervals = vec![
        ["18:00".into(), "20:00".into()],
        ["21:00".into(), "23:00".into()],
    ];
    cal.exceptions =
        vec![json!({"kind":"sam_dated_override_v1","date":"2026-11-14","work_intervals":[]})];
    apply(&mut s, json!({"command":"add_calendar","calendar":cal}));
    s
}
fn refused(s: &mut Session, v: Value, text: &str) {
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    let shown = v.to_string();
    let e = s.execute(serde_json::from_value(v).unwrap()).err().unwrap_or_else(|| panic!("accepted, expected {text:?}: {shown}"));
    assert!(e.contains(text), "{e}");
    assert_eq!(json!(s.state()), before);
    assert_eq!(flags, (s.dirty(), s.can_undo(), s.can_redo()));
}
#[test]
fn reference_atomicity_history_noop_and_legacy_edit_preservation() {
    let mut s = setup();
    let before = json!(s.state());
    assert!(
        before["document"]["resource_directory"][0]
.get("calendar_id")
.is_none()
);
    assert!(
        serde_json::from_value::<Command>(
            json!({"command":"assign_resource_calendar","resource_id":"R"})
)
.is_err()
);
    for (id, cal, text) in [
        ("R", "missing", "unknown Calendar"),
        ("R", "", "unknown Calendar"),
        ("absent", "NIGHT", "Unknown Resource"),
    ] {
        refused(&mut s, choose(id, Some(cal)), text);
    }
    apply(&mut s, choose("R", Some("NIGHT")));
    let assigned = json!(s.state());
    apply(&mut s, choose("R", Some("NIGHT")));
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), assigned);
    apply(
        &mut s,
        json!({"command":"edit_resource","id":"R","name":"New name","resource_type":"nonlabor"}),
);
    assert_eq!(
        s.document().resource_directory[0].calendar_id.as_deref(),
        Some("NIGHT")
);
    refused(
        &mut s,
        json!({"command":"edit_resource","id":"R","name":"Material","resource_type":"material"}),
        "clear its calendar",
);
    refused(
        &mut s,
        json!({"command":"delete_calendar","id":"NIGHT"}),
        "assigned to resources",
);
    apply(&mut s, choose("R", None));
    apply(
        &mut s,
        json!({"command":"edit_resource","id":"R","name":"Material","resource_type":"material"}),
);
    refused(&mut s, choose("R", Some("NIGHT")), "Material cannot");
    apply(&mut s, json!({"command":"delete_calendar","id":"NIGHT"}));
}
#[test]
fn invalid_native_references_and_material_rejected_but_legacy_bytes_stable() {
    let s = setup();
    let v = json!(s.document());
    let decoded: sam_domain::workspace::ProjectDocument =
        serde_json::from_value(v.clone()).unwrap();
    assert_eq!(json!(decoded), v);
    for cal in ["MISSING", ""] {
        let mut d = s.document().clone();
        d.resource_directory[0].calendar_id = Some(cal.into());
        assert!(Session::new(d.clone()).is_err());
        assert!(
            sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory)
.is_err()
);
    }
    let mut d = s.document().clone();
    d.resource_directory[0].calendar_id = Some("NIGHT".into());
    d.resource_directory[0].resource_type = sam_domain::workspace::ResourceType::Material;
    assert!(Session::new(d).is_err());
}
#[test]
fn task_dependent_ignores_disjoint_resource_slots_and_invalidates_cache() {
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"0007.5000","remaining_units_hours":"2.50"}),
);
    s.schedule().unwrap();
    let old = s.state().calculation.clone().unwrap();
    apply(&mut s, choose("R", Some("NIGHT")));
    assert!(s.state().calculation.is_none());
    s.schedule().unwrap();
    let new = s.state().calculation.clone().unwrap();
    assert_ne!(new.input_sha256, old.input_sha256);
    assert_eq!(json!(new.activities), json!(old.activities));
    let v = &new.activities[0].values;
    assert_eq!(v["early_start_date"], "2026-11-09 08:00");
    assert_eq!(v["early_end_date"], "2026-11-10 10:00");
    let allocations: Value = serde_json::from_str(&v["sam_resource_calculation_v1"]).unwrap();
    assert_eq!(allocations[0]["planned_units_per_hour"], "3/4");
    assert_eq!(allocations[0]["remaining_units_per_hour"], "1/4");
    let mut cal = s.document().input.additional_calendars[0].clone();
    cal.hours_per_day = sam_domain::schedule::Hours::from_whole(7);
    apply(&mut s, json!({"command":"calendar_update","calendar":cal}));
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state().calculation), json!(Some(new)));
    let mut d = s.document().clone();
    d.input.activities[0].activity_type = "resource_dependent".into();
    // tfR2: a Resource Dependent activity schedules since RD-1 and B05 (activity_choices_contract says the same), so the
    // refusal this line expected predates them.
    assert!(
        sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).is_ok()
);
}
#[test]
fn source_and_opaque_guards_remain_intact() {
    let mut base =
        Session::new(new_document("SOURCE", "Source", "2026-11-09 08:00").unwrap()).unwrap();
    apply(
        &mut base,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
);
    let original = sam_exchange::project_export::export(base.document(), "2026-11-08", "CAD")
.unwrap()
.bytes;
    let d = sam_exchange::project_import::preview(
        original.clone(),
        sam_exchange::TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&base.document().settings),
)
.unwrap()
.document;
    let mut s = Session::new(d).unwrap();
    let id = s.document().input.calendar.id.clone();
    apply(
        &mut s,
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
);
    // CAL-TYPES-1: the imported project's calendar is a project calendar, refused as a resource calendar.
    // retainedit f47112f9: on an imported project the retained-source rule refuses first (only added resource and role
    // assignments are written back), so the calendar-type wording is no longer reached.
    refused(&mut s, choose("R", Some(&id)), "cannot be a resource calendar");
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, original);
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
    assert!(sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").is_err());
    let mut d = s.document().clone();
    d.input.activities[0]
.resources
.push(json!({"opaque":{"calendar":"KEEP","units":"01.20"}}));
    let mut opaque = Session::new(d).unwrap();
    refused(&mut opaque, choose("R", None), "read only");
    let raw = String::from_utf8(original)
.unwrap()
.replace(
            "%E",
            "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\trsrc_id\r\n%R\t1\tR\r\n%E",
)
.into_bytes();
    let mut d = sam_exchange::project_import::preview(
        raw.clone(),
        sam_exchange::TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&base.document().settings),
)
.unwrap()
.document;
    d.resource_directory = s.document().resource_directory.clone();
    let mut blocked = Session::new(d).unwrap();
    // Clearing the calendar of a resource that has none changes nothing, so it is no longer refused (sharedres: the resource
    // records of an imported project are edited in the file's own rows); the retained file stays exactly as it was.
    let _ = blocked.execute(serde_json::from_value(choose("R", None)).unwrap());
    assert_eq!(blocked.document().source_xer.as_ref().unwrap().bytes, raw);
}
#[test]
fn both_activity_and_resource_calendar_users_protect_deletion() {
    let mut s = setup();
    apply(&mut s, choose("R", Some("NIGHT")));
    apply(
        &mut s,
        json!({"command":"assign_activity_calendar","activity_id":"A","calendar_id":"NIGHT"}),
);
    apply(&mut s, choose("R", None));
    refused(
        &mut s,
        json!({"command":"delete_calendar","id":"NIGHT"}),
        "assigned to activities",
);
    let primary = s.document().input.calendar.id.clone();
    apply(
        &mut s,
        json!({"command":"assign_activity_calendar","activity_id":"A","calendar_id":primary}),
);
    apply(&mut s, choose("R", Some("NIGHT")));
    apply(&mut s, json!({"command":"delete_resource","id":"R"}));
    apply(&mut s, json!({"command":"delete_calendar","id":"NIGHT"}));
}
