//! Deleting a financial period, the default financial period calendar, and the stored-period export like the 25.12 release
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, finance_network, new_document};
use sam_domain::finance_periods::{DELETE_CONFIRM, DELETE_STORED_REFUSAL, GAPS};
use serde_json::{Value, json};

fn run(s: &mut Session, c: Value) {
    reviewed_seed::run(s, c);
}
fn try_run(s: &mut Session, c: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, c)
}
fn save(record: Value) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}})
}
fn remove(key: &str) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"remove","key":key}})
}
fn session() -> Session {
    let mut s = Session::new(new_document("PERF", "Perf", "2025-01-06 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Activity","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        save(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Periods"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PA","calendar_id":"FY","name":"Dec","start":"2024-12-01","end":"2024-12-31"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PB","calendar_id":"FY","name":"Early Jan","start":"2025-01-01","end":"2025-01-05"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PC","calendar_id":"FY","name":"Rest of Jan","start":"2025-01-06","end":"2025-01-31"})),
    ] {
        run(&mut s, c);
    }
    s
}

#[test]
fn deleting_a_period_with_stored_performance_gives_reference_words_and_unstored_periods_delete() {
    let mut s = session();
    run(&mut s, json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"L","actual_units_hours":"3","remaining_units_hours":"5"}]}));
    run(&mut s, json!({"command":"edit_finance","edit":{"operation":"store_period","period_id":"PB","replace":false}}));
    let err = try_run(&mut s, remove("period:PB")).unwrap_err();
    assert_eq!(err, DELETE_STORED_REFUSAL);
    // An unstored period deletes (asks first: DELETE_CONFIRM is the question the dialog and the CLI Preview show).
    assert!(DELETE_CONFIRM.starts_with("Are you sure you want to delete the selected financial period(s)?"));
    run(&mut s, remove("period:PA"));
}

#[test]
fn a_gap_between_periods_is_reported_and_kept() {
    let mut s = session();
    assert!(finance_network::finance_report(&s).unwrap().notices.is_empty());
    run(&mut s, save(json!({"kind":"sam_financial_period_v1","id":"PD","calendar_id":"FY","name":"Mar","start":"2025-03-01","end":"2025-03-31"})));
    assert_eq!(finance_network::finance_report(&s).unwrap().notices, [GAPS]);
    // Delete the middle one of three contiguous periods: the gap stays and the warning shows.
    let mut s = session();
    run(&mut s, remove("period:PB"));
    assert_eq!(finance_network::finance_report(&s).unwrap().notices, [GAPS]);
}

#[test]
fn only_one_calendar_is_the_default_and_the_export_writes_the_default_flag() {
    let mut s = session();
    run(&mut s, json!({"command":"edit_finance","edit":{"operation":"save","replace":true,"record":{"kind":"sam_financial_calendar_v1","id":"FY","name":"Periods","default":true}}}));
    run(&mut s, save(json!({"kind":"sam_financial_calendar_v1","id":"F2","name":"Second","default":true})));
    let records = sam_domain::finance::read(s.document()).unwrap();
    let defaults: Vec<_> = records
.iter()
.filter_map(|r| match r { sam_domain::finance::Record::Calendar { id, default: true, .. } => Some(id.as_str()), _ => None })
.collect();
    assert_eq!(defaults, ["F2"], "making a calendar the default clears the other");
    // A project that stored nothing writes the default calendar only.
    let bytes = sam_exchange::project_export::export(s.document(), "2025-01-06", "CAD").unwrap().bytes;
    let x = sam_exchange::XerDocument::parse(bytes, sam_exchange::TextEncoding::Windows1252).unwrap();
    assert_eq!(x.table("FINTMPL").unwrap().rows, [["7001", "Second", "Y"]]);
}

#[test]
fn a_new_project_takes_the_enterprise_default_calendar() {
    use sam_domain::finance_dictionary::{Change, Dictionary, EnterpriseCalendar, EnterprisePeriod};
    let dir = std::env::temp_dir().join(format!("sam-period-default-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("workspace.db");
    let _ = std::fs::remove_file(&path);
    let mut store = sam_storage::Workspace::create(&path).unwrap();
    Session::new(new_document("NEWP", "New", "2025-01-06 08:00").unwrap()).unwrap().save(&mut store).unwrap();
    let calendar = |id: &str, default: bool| EnterpriseCalendar {
        id: id.into(), name: format!("Calendar {id}"), default,
        periods: vec![EnterprisePeriod { id: format!("{id}-1"), name: "Week 1".into(), start: "2025-01-05".into(), end: "2025-01-11".into() }],
    };
    store.apply_finance_dictionary(Change { expected_revision: 0, dictionary: Dictionary { period_calendars: vec![calendar("C1", false), calendar("C2", true)], ..Dictionary::default() } }).unwrap();
    assert!(sam_commands::finance_dictionary::seed_default_calendar(&path, "NEWP").unwrap());
    let s = Session::open(&sam_storage::Workspace::open(&path).unwrap(), "NEWP").unwrap();
    let records = sam_domain::finance::read(s.document()).unwrap();
    assert!(records.iter().any(|r| matches!(r, sam_domain::finance::Record::Calendar { id, default: true, .. } if id == "C2")));
    assert!(records.iter().any(|r| matches!(r, sam_domain::finance::Record::Period { id, .. } if id == "C2-1")));
    assert!(!sam_commands::finance_dictionary::seed_default_calendar(&path, "NEWP").unwrap(), "a project that has a calendar keeps it");
}
