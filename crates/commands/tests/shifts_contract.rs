//! Resource shifts (STRUCTURE-013): the catalog, a resource's per-period rates, the refusals, the XER SHIFT and
//! SHIFTPER tables and Level Resources reading the limit of the shift period covering each hour.
//! "inferred" in crates/domain/src/shifts.rs are what these tests pin; a difference from the standard behaviour (RSH0, RSH1, RSH2) is
//! fix-round work, not a reason to loosen a test.
#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs"));
}
use sam_commands::{Session, new_document};
use sam_exchange::{TextEncoding, XerDocument, resource_import};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn shift_record(id: &str, starts: Value) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"save","replace":false,"record":{
        "kind":"sam_shift_v1","id":id,"name":format!("Shift {id}"),"period_starts":starts}}})
}
fn rates(sets: &[(&str, [(&str, &str); 2])]) -> Value {
    // (effective, [(max units, price) for the period starting at 0, then the one starting at 12])
    let mut rows = Vec::new();
    for (effective, periods) in sets {
        for (start, (units, price)) in [0u8, 12].iter().zip(periods) {
            rows.push(json!({"effective":effective,"period_start":start,
                "price_per_hour":{"currency":"CAD","amount":price},"max_units_per_hour":units}));
        }
    }
    json!(rows)
}
fn set_shift(shift_id: &str, rows: Value) -> Value {
    json!({"command":"set_resource_shift","resource_id":"R","shift":{"shift_id":shift_id,"rates":rows}})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("SHF-DEV", "Shifts", "2030-01-07 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
    for (id, duration, units) in [("A", 8, "8"), ("B", 4, "4")] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":duration}));
        apply(&mut s, json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":units,"remaining_units_hours":units}));
        // The XER writer needs each assignment's units per hour (TASKRSRC target_qty_per_hr).
        apply(&mut s, json!({"command":"set_assignment_fixed_rate","activity_id":id,"resource_id":"R","units_per_hour":"1"}));
    }
    apply(&mut s, shift_record("S1", json!([0, 12])));
    s
}
fn refused(s: &mut Session, v: Value) -> String {
    let before = json!(s.state());
    let error = s.execute(serde_json::from_value(v).unwrap()).expect_err("must be refused");
    assert_eq!(json!(s.state()), before, "a refused command leaves the state unchanged");
    error
}

#[test]
fn a_shift_is_assigned_with_one_rate_row_per_period_and_survives_undo_redo_and_reopen() {
    let mut s = setup();
    let before = json!(s.state());
    apply(&mut s, set_shift("S1", rates(&[("2030-01-01 00:00", [("1", "10"), ("2", "15")])])));
    let approved = json!(s.state());
    let shift = s.document().resource_directory[0].shift.clone().unwrap();
    assert_eq!(shift.shift_id, "S1");
    assert_eq!(shift.rates.len(), 2);
    assert_eq!(shift.rates[1].period_start, 12);
    assert_eq!(shift.rates[1].max_units_per_hour.as_deref(), Some("2"));
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), approved);
    let reopened = Session::from_persisted_state(s.state().clone(), 7).unwrap();
    assert_eq!(reopened.document().resource_directory[0].shift, Some(shift));
    // Clearing the shift restores a plain resource.
    apply(&mut s, json!({"command":"set_resource_shift","resource_id":"R","shift":null}));
    assert!(s.document().resource_directory[0].shift.is_none());
}

#[test]
fn shift_rates_must_state_every_period_once_at_every_date_in_order() {
    let mut s = setup();
    let one_period = json!([{"effective":"2030-01-01 00:00","period_start":0,
        "price_per_hour":{"currency":"CAD","amount":"10"},"max_units_per_hour":"1"}]);
    assert!(refused(&mut s, set_shift("S1", one_period)).contains("every one of the 2"));
    let wrong_start = json!([
        {"effective":"2030-01-01 00:00","period_start":0,"price_per_hour":{"currency":"CAD","amount":"10"}},
        {"effective":"2030-01-01 00:00","period_start":6,"price_per_hour":{"currency":"CAD","amount":"15"}}]);
    assert!(refused(&mut s, set_shift("S1", wrong_start)).contains("once each, in order"));
    let backwards = rates(&[("2030-06-01 00:00", [("1", "10"), ("2", "15")]), ("2030-01-01 00:00", [("1", "10"), ("2", "15")])]);
    assert!(refused(&mut s, set_shift("S1", backwards)).contains("ascending"));
    let mixed = json!([
        {"effective":"2030-01-01 00:00","period_start":0,"price_per_hour":{"currency":"CAD","amount":"10"},"max_units_per_hour":"1"},
        {"effective":"2030-01-01 00:00","period_start":12,"price_per_hour":{"currency":"CAD","amount":"15"}}]);
    assert!(refused(&mut s, set_shift("S1", mixed)).contains("every shift rate"));
    assert!(refused(&mut s, set_shift("NOPE", rates(&[("2030-01-01 00:00", [("1", "10"), ("2", "15")])]))).contains("not defined"));
}

#[test]
fn a_shifted_resource_keeps_no_prices_or_capacity_of_its_own_and_a_carried_shift_cannot_be_removed() {
    let mut s = setup();
    apply(&mut s, set_shift("S1", rates(&[("2030-01-01 00:00", [("1", "10"), ("2", "15")])])));
    refused(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}));
    refused(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"9"}}));
    let removal = json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"shift:S1"}});
    assert!(refused(&mut s, removal.clone()).contains("carried by resource R"));
    apply(&mut s, json!({"command":"set_resource_shift","resource_id":"R","shift":null}));
    apply(&mut s, removal);
    assert!(sam_domain::shifts::catalog(s.document()).is_empty());
    // A Material resource carries no shift.
    apply(&mut s, json!({"command":"add_resource","id":"M","name":"Sand","resource_type":"material"}));
    let material = json!({"command":"set_resource_shift","resource_id":"M","shift":{"shift_id":"S1","rates":[]}});
    refused(&mut s, material);
}

#[test]
fn the_xer_writer_emits_shift_and_shiftper_and_names_the_period_on_each_rate_row() {
    let mut s = setup();
    apply(&mut s, set_shift("S1", rates(&[
        ("2030-01-01 00:00", [("1", "10"), ("2", "15")]),
        ("2030-06-01 00:00", [("1", "11"), ("2", "16")]),
    ])));
    let bytes = sam_exchange::project_export::export(s.document(), "2030-01-07", "CAD").unwrap().bytes;
    let x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let cell = |table: &str, row: usize, field: &str| {
        let t = x.table(table).unwrap();
        t.rows[row][t.field(field).unwrap()].clone()
    };
    assert_eq!(x.table("SHIFT").unwrap().rows.len(), 1);
    assert_eq!(cell("SHIFT", 0, "shift_name"), "Shift S1");
    let periods = x.table("SHIFTPER").unwrap();
    assert_eq!(periods.rows.len(), 2);
    assert_eq!(cell("SHIFTPER", 0, "shift_start_hr_num"), "0");
    assert_eq!(cell("SHIFTPER", 1, "shift_start_hr_num"), "12");
    assert_eq!(cell("RSRC", 0, "shift_id"), cell("SHIFT", 0, "shift_id"));
    let rate_rows = x.table("RSRCRATE").unwrap();
    assert_eq!(rate_rows.rows.len(), 4, "one RSRCRATE row per period per effective date");
    for row in 0..4 {
        assert_eq!(cell("RSRCRATE", row, "shift_period_id"), cell("SHIFTPER", row % 2, "shift_period_id"));
    }
    assert_eq!(cell("RSRCRATE", 1, "max_qty_per_hr"), "2");
    assert_eq!(cell("RSRCRATE", 3, "cost_per_qty"), "16");
    // The importer's projection reads the same tables and resolves their references without a diagnostic.
    let projection = resource_import::project(&x);
    assert_eq!(projection.shifts.len(), 1);
    assert_eq!(projection.shift_periods.len(), 2);
    assert!(projection.diagnostics.iter().all(|d| !d.table.starts_with("SHIFT") && d.column.as_deref() != Some("shift_period_id")),
        "{:?}", projection.diagnostics);
    // A project without shifts writes neither table.
    let mut plain = Session::new(new_document("PLN", "Plain", "2030-01-07 08:00").unwrap()).unwrap();
    // The writer validates 1 to 10000 activities: one task.
    apply(&mut plain, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    let bytes = sam_exchange::project_export::export(plain.document(), "2030-01-07", "CAD").unwrap().bytes;
    let x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    assert!(x.table("SHIFT").is_err() && x.table("SHIFTPER").is_err());
}

fn level(s: &Session) -> Result<Value, String> {
    let bytes = serde_json::to_vec(s.document()).unwrap();
    let req = json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&bytes),
        "priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1}]});
    sam_commands::preview_leveling(&bytes, &serde_json::to_vec(&req).unwrap()).map(|r| serde_json::to_value(r).unwrap())
}
fn at<'a>(r: &'a Value, id: &str, field: &str) -> &'a str {
    r["activities"].as_array().unwrap().iter().find(|a| a["activity_id"] == id).unwrap()[field].as_str().unwrap()
}

#[test]
fn level_uses_the_limit_of_the_shift_period_covering_each_hour() {
    // One h/h in the morning period and two in the afternoon one: each task (one h/h) fits everywhere, so the
    // first task starts at the Data Date; the second may share the afternoon but not the morning.
    let mut s = setup();
    apply(&mut s, set_shift("S1", rates(&[("2030-01-07 00:00", [("1", "10"), ("2", "15")])])));
    let r = level(&s).unwrap();
    assert_eq!(at(&r, "A", "proposed_start"), "2030-01-07 08:00");
    // Limits of 0.5 and 0.75 are below every task's rate: leveling refuses and names the shift limit.
    let mut low = setup();
    apply(&mut low, set_shift("S1", rates(&[("2030-01-07 00:00", [("0.5", "10"), ("0.75", "15")])])));
    assert!(level(&low).unwrap_err().contains("highest shift period"));
    // Rows without Max Units/Time give leveling nothing to read: no limit is invented.
    let mut blank = setup();
    let none = json!([
        {"effective":"2030-01-07 00:00","period_start":0,"price_per_hour":{"currency":"CAD","amount":"10"}},
        {"effective":"2030-01-07 00:00","period_start":12,"price_per_hour":{"currency":"CAD","amount":"15"}}]);
    apply(&mut blank, set_shift("S1", none));
    assert!(level(&blank).unwrap_err().contains("explicit capacity required"));
}
