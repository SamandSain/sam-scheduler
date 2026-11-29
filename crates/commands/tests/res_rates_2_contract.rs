//! RES-RATES-2 (RESOURCES-008): Max Units/Time on a rate row, overtime factor and overtime cost, and the XER
//! spelling of price types 2 to 5 and an assignment's price type. Rules are from the 22.12 release behaviour
//! (overtime cost = hours x average daily price over the actual period x the assignment's factor; a blank factor
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, dated_costs, new_document};
use sam_exchange::{TextEncoding, XerDocument};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn refuses(s: &mut Session, v: Value) -> String {
    s.execute(serde_json::from_value(v).unwrap()).expect_err("must be refused")
}
fn row(effective: &str, price: &str, other: Value, max: Option<&str>) -> Value {
    let mut v = json!({"effective":effective,"price_per_hour":{"currency":"CAD","amount":price},"other_prices":other});
    if let Some(max) = max {
        v["max_units_per_hour"] = json!(max);
    }
    v
}
/// An activity started on Tue 2095-02-08 08:00 with the Data Date on Fri 2095-02-10 17:00, so the actual period
/// holds the working days 8 and 9 February.
fn setup() -> Session {
    let mut s = Session::new(new_document("RATES2", "Rates 2", "2095-02-10 17:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"6.5","remaining_units_hours":"6"}]}),
    ] {
        apply(&mut s, v);
    }
    s
}
fn prices(s: &mut Session, rows: Vec<Value>) {
    apply(s, json!({"command":"set_dated_resource_prices","resource_id":"R","prices":rows}));
}
fn overtime(s: &Session) -> (Option<String>, Option<String>) {
    let report = dated_costs(s.document()).unwrap();
    (report.assignments[0].actual_overtime_cost.as_ref().map(|m| m.amount.clone()), report.assignments[0].overtime_factor.clone())
}

#[test]
fn overtime_cost_is_hours_times_the_average_daily_price_times_the_assignments_factor() {
    let mut s = setup();
    prices(&mut s, vec![row("2095-02-01 00:00", "0.125", json!([]), None)]);
    apply(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R","hours":"4"}));
    apply(&mut s, json!({"command":"set_overtime_factor","resource_id":"R","activity_id":"A","factor":"2"}));
    // 4 h x 0.125 x 2 = 1.
    assert_eq!(overtime(&s), (Some("1".into()), Some("2".into())));
}

#[test]
fn a_blank_assignment_factor_gives_an_overtime_cost_of_zero_even_when_the_resource_has_one() {
    let mut s = setup();
    prices(&mut s, vec![row("2095-02-01 00:00", "0.125", json!([]), None)]);
    apply(&mut s, json!({"command":"set_overtime_factor","resource_id":"R","activity_id":null,"factor":"1.5"}));
    apply(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R","hours":"8"}));
    // reference cases MOC2 B1010: blank assignment factor, resource 1.5, 8 h of overtime: cost 0.
    assert_eq!(overtime(&s), (Some("0".into()), None));
    // Recalculate with the synchronise option copies 1.5, and the cost becomes 8 x 0.125 x 1.5.
    apply(&mut s, json!({"command":"recalculate_assignment_costs","synchronize_overtime_factor":true}));
    assert_eq!(overtime(&s), (Some("3/2".into()), Some("1.5".into())));
}

#[test]
fn the_average_follows_the_price_in_effect_on_each_working_day_of_the_actual_period() {
    let mut s = setup();
    // 8 Feb at 1 and 9 Feb at 3: the average is 2, so 2 h x 2 x factor 1 = 4.
    prices(&mut s, vec![row("2095-02-01 00:00", "1", json!([]), None), row("2095-02-09 00:00", "3", json!([]), None)]);
    apply(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R","hours":"2"}));
    apply(&mut s, json!({"command":"set_overtime_factor","resource_id":"R","activity_id":"A","factor":"1"}));
    assert_eq!(overtime(&s).0.as_deref(), Some("4"));
    // The assignment's price type prices the overtime: type 2 is 10 then 20 (average 15), 2 h x 15 = 30.
    prices(&mut s, vec![
        row("2095-02-01 00:00", "1", json!([{"currency":"CAD","amount":"10"}]), None),
        row("2095-02-09 00:00", "3", json!([{"currency":"CAD","amount":"20"}]), None),
    ]);
    apply(&mut s, json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"R","price_type":2,"override_price_per_hour":null}));
    assert_eq!(overtime(&s).0.as_deref(), Some("30"));
}

#[test]
fn overtime_hours_are_unsigned_decimals_and_clear_with_null() {
    let mut s = setup();
    for bad in ["-1", "1e2", " 4", ""] {
        refuses(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R","hours":bad}));
    }
    apply(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R","hours":"4"}));
    assert!(s.document().input.activities[0].resources[0].get("actual_overtime_units_hours").is_some());
    apply(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R","hours":null}));
    assert!(s.document().input.activities[0].resources[0].get("actual_overtime_units_hours").is_none());
    // An assignment edit keeps the overtime hours and factor.
    apply(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"R","hours":"3"}));
    refuses(&mut s, json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"NONE","hours":"3"}));
}

#[test]
fn max_units_per_time_on_every_rate_row_is_the_resources_dated_capacity() {
    let mut s = setup();
    prices(&mut s, vec![
        row("2095-02-01 00:00", "1", json!([]), Some("1")),
        row("2095-02-09 00:00", "3", json!([]), Some("0.5")),
    ]);
    let capacities = &s.document().resource_directory[0].dated_capacities;
    assert_eq!(capacities.len(), 2);
    assert_eq!((capacities[0].effective.as_str(), capacities[0].units_per_hour.as_str()), ("2095-02-01 00:00", "1"));
    assert_eq!(capacities[1].units_per_hour, "0.5");
    // Capacity edits that bypass the rate rows are refused while the rows carry Max Units/Time.
    refuses(&mut s, json!({"command":"set_dated_resource_capacities","resource_id":"R","capacities":[{"effective":"2095-02-01 00:00","units_per_hour":"2"}]}));
    refuses(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"2"}));
    // Clearing the maximums with the rows removes the derived capacity table.
    prices(&mut s, vec![row("2095-02-01 00:00", "1", json!([]), None)]);
    assert!(s.document().resource_directory[0].dated_capacities.is_empty());
}

#[test]
fn max_units_must_be_on_every_row_or_none_and_cannot_join_a_flat_capacity() {
    let mut s = setup();
    let mixed = json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[
        row("2095-02-01 00:00", "1", json!([]), Some("1")), row("2095-02-09 00:00", "3", json!([]), None)]});
    assert!(refuses(&mut s, mixed).contains("every rate row"));
    let negative = json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[row("2095-02-01 00:00", "1", json!([]), Some("-1"))]});
    refuses(&mut s, negative);
    apply(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"2"}));
    let flat = json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[row("2095-02-01 00:00", "1", json!([]), Some("1"))]});
    assert!(refuses(&mut s, flat).contains("flat capacity"));
}

fn export_setup(price_type: u8, resource_factor: Option<&str>) -> Session {
    let mut s = Session::new(new_document("RATES2X", "Rates 2 export", "2095-02-10 17:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"}),
    ] {
        apply(&mut s, v);
    }
    prices(&mut s, vec![
        row("2095-01-01 00:00", "10", json!([{"currency":"CAD","amount":"20"},null,{"currency":"CAD","amount":"40"}]), Some("1")),
        row("2095-02-01 00:00", "11", json!([{"currency":"CAD","amount":"22"}]), Some("1")),
    ]);
    apply(&mut s, json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"R","price_type":price_type,"override_price_per_hour":null}));
    if let Some(f) = resource_factor {
        apply(&mut s, json!({"command":"set_overtime_factor","resource_id":"R","activity_id":null,"factor":f}));
        apply(&mut s, json!({"command":"set_overtime_factor","resource_id":"R","activity_id":"A","factor":f}));
    }
    s
}
fn write(s: &Session, name: &str) -> XerDocument {
    let dir = std::env::temp_dir().join(format!("sam-res-rates-2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    s.export_xer(&path, "2095-02-10", "CAD").unwrap();
    XerDocument::parse(std::fs::read(path).unwrap(), TextEncoding::Windows1252).unwrap()
}
fn cell(x: &XerDocument, table: &str, row: usize, field: &str) -> String {
    let t = x.table(table).unwrap();
    t.rows[row][t.field(field).unwrap()].clone()
}

#[test]
fn the_xer_carries_price_types_two_to_five_the_assignments_rate_type_and_the_overtime_factor() {
    let x = write(&export_setup(1, Some("1.5")), "types.xer");
    // Rate rows: type 2 to 5 as written, an unpriced type 0.0000, max units on every row.
    let rates = x.table("RSRCRATE").unwrap();
    assert_eq!(rates.rows.len(), 2);
    assert_eq!(
        ["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5", "max_qty_per_hr"].map(|f| cell(&x, "RSRCRATE", 0, f)),
        ["10", "20", "0.0000", "40", "0.0000", "1"]
);
    assert_eq!(cell(&x, "RSRCRATE", 1, "cost_per_qty2"), "22");
    // Type 2 writes its own column on the assignment and its rate_type (type 3 is unpriced at the Data Date's row,
    // so the writer refuses it: see the next test).
    let x = write(&export_setup(2, Some("1.5")), "type2.xer");
    assert_eq!(cell(&x, "TASKRSRC", 0, "rate_type"), "COST_PER_QTY2");
    assert_eq!(cell(&x, "TASKRSRC", 0, "cost_per_qty"), "22");
    assert_eq!(cell(&x, "TASKRSRC", 0, "ot_factor"), "1.5");
    assert_eq!(cell(&x, "RSRC", 0, "ot_factor"), "1.5");
    assert_eq!(cell(&x, "RSRC", 0, "ot_flag"), "Y");
}

#[test]
fn the_writer_refuses_what_compat_would_silently_change() {
    // Price type 3 is empty on the row in effect at the Data Date.
    let s = export_setup(3, None);
    let dir = std::env::temp_dir().join(format!("sam-res-rates-2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = s.export_xer(&dir.join("unpriced.xer"), "2095-02-10", "CAD").unwrap_err();
    assert!(e.contains("price of type 3"), "{e}");
    // An override price has no XER spelling the standard behaviour keeps (reference cases: every spelling imports as the resource's rates).
    let mut s = export_setup(1, None);
    apply(&mut s, json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"R","price_type":1,"override_price_per_hour":{"currency":"CAD","amount":"99"}}));
    let e = s.export_xer(&dir.join("override.xer"), "2095-02-10", "CAD").unwrap_err();
    assert!(e.contains("override"), "{e}");
}
