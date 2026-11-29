//! CAL-TYPES-1 acceptance: calendar types (Global/Project/Resource) and base-calendar inheritance.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, Session, new_document};
use sam_domain::calendars::CalendarType;
use serde_json::json;

fn session() -> Session {
    let mut doc = new_document("CT", "Calendar types", "2026-11-09 08:00").unwrap();
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    let mut s = Session::new(doc).unwrap();
    s.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    s
}
fn cal(s: &Session, id: &str, kind: Option<CalendarType>, base: Option<&str>) -> sam_domain::schedule::Calendar {
    let mut c = s.document().input.calendar.clone();
    c.id = id.into();
    c.calendar_type = kind;
    c.base_calendar_id = base.map(Into::into);
    c
}

#[test]
fn types_restrict_who_may_select_a_calendar() {
    let mut s = session();
    s.execute(Command::AddCalendar { calendar: cal(&s, "RES", Some(CalendarType::Resource), None) }).unwrap();
    s.execute(Command::AddCalendar { calendar: cal(&s, "PRJ", Some(CalendarType::Project), None) }).unwrap();
    s.execute(Command::AddCalendar { calendar: cal(&s, "GLB", Some(CalendarType::Global), None) }).unwrap();
    assert!(s.execute(Command::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "RES".into() }).is_err());
    s.execute(Command::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "PRJ".into() }).unwrap();
    s.execute(Command::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "GLB".into() }).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"RES"}));
    assert_eq!(s.document().resource_directory[0].calendar_id.as_deref(), Some("RES"));
}

#[test]
fn base_must_be_a_global_calendar_and_blocks_deletion() {
    let mut s = session();
    s.execute(Command::AddCalendar { calendar: cal(&s, "GLB", Some(CalendarType::Global), None) }).unwrap();
    s.execute(Command::AddCalendar { calendar: cal(&s, "PRJ", Some(CalendarType::Project), None) }).unwrap();
    assert!(s.execute(Command::AddCalendar { calendar: cal(&s, "X", Some(CalendarType::Project), Some("PRJ")) }).is_err());
    assert!(s.execute(Command::AddCalendar { calendar: cal(&s, "X", Some(CalendarType::Project), Some("NOPE")) }).is_err());
    assert!(s.execute(Command::AddCalendar { calendar: cal(&s, "X", None, Some("GLB")) }).is_err());
    assert!(s.execute(Command::AddCalendar { calendar: cal(&s, "X", Some(CalendarType::Global), Some("GLB")) }).is_err());
    s.execute(Command::AddCalendar { calendar: cal(&s, "KID", Some(CalendarType::Project), Some("GLB")) }).unwrap();
    assert!(s.execute(Command::DeleteCalendar { id: "GLB".into() }).is_err());
    s.execute(Command::DeleteCalendar { id: "KID".into() }).unwrap();
    s.execute(Command::DeleteCalendar { id: "GLB".into() }).unwrap();
}

#[test]
fn based_calendar_inherits_unset_weekdays_and_dated_exceptions() {
    let mut s = session();
    let mut glb = cal(&s, "GLB", Some(CalendarType::Global), None);
    glb.exceptions = vec![serde_json::to_value(sam_domain::schedule::DatedCalendarOverride::new("2026-11-10".into(), vec![])).unwrap()];
    s.execute(Command::AddCalendar { calendar: glb }).unwrap();
    let mut kid = cal(&s, "KID", Some(CalendarType::Project), Some("GLB"));
    kid.working_weekdays = vec![6];
    kid.work_intervals = vec![["09:00".into(), "13:00".into()]];
    s.execute(Command::AddCalendar { calendar: kid }).unwrap();
    let input = &s.document().input;
    let r = input.resolved(input.calendar_by_id("KID").unwrap()).unwrap();
    assert_eq!(r.working_weekdays, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(r.weekday_intervals[&6], vec![["09:00".to_string(), "13:00".to_string()]]);
    assert_eq!(r.weekday_intervals[&1].len(), 2);
    assert_eq!(r.exceptions.len(), 1);
    assert!(r.base_calendar_id.is_none());
}
