//! h2-batch-20261122-pricing-ref3). One labour resource RES1 whose price steps 10 (base), 20 (8 Mar 2027), 30 (15 Mar),
//! 40 (22 Mar), 50 (29 Mar), 60 (5 Apr); every assignment is 1 unit an hour except where the case says. The expected
//! prices are the standard cost over quantity per assignment (two places), read from its exports: import and Schedule
//! (pricing-a x1, pricing-a99 x1 with the file's own price 99, pricing-b x1), Update Progress to 10 Mar (pricing-a x2),
//! Apply Actuals to 24 Mar (x3) and Tools > Recalculate Assignment Costs (pricing-a-recalc x2, also each price at the start).
//! The fixtures are the standard inputs, unedited (the Task Dependent assignment lag of P11 and Q10 and the Resource Dependent P09 and Q09 included).
use sam_commands::{Command, ReviewRoute, Session};
use sam_exchange::{
    TextEncoding,
    project_import::{self, ImportContext},
};
use std::collections::BTreeMap;

const A: &[u8] = include_bytes!("fixtures/pricing/pricing-a.xer");
const A99: &[u8] = include_bytes!("fixtures/pricing/pricing-a99.xer");
const PRICE_TYPES: &[u8] = include_bytes!("fixtures/pricing/cov-rs-price-per-unit-2-5-01.xer");
const UNLINKED: &[u8] = include_bytes!("fixtures/pricing/cov-rs-cost-unlinked-01.xer");
const B: &[u8] = include_bytes!("fixtures/pricing/pricing-b.xer");

fn session(bytes: &[u8]) -> Session {
    let context = ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true };
    let document = project_import::preview_source(bytes.to_vec(), TextEncoding::Windows1252, context).unwrap_or_else(|e| panic!("import: {e}")).document;
    Session::new(document).unwrap()
}

fn scheduled(bytes: &[u8]) -> Session {
    let mut s = session(bytes);
    s.schedule().unwrap_or_else(|e| panic!("schedule: {e}"));
    s
}

fn review(s: &mut Session, command: Command) {
    s.allow_direct_family_editing();
    let ReviewRoute::Review(preview) = s.route_for_review(command).unwrap_or_else(|e| panic!("review: {e}")) else { panic!("not reviewed") };
    s.apply_review_preview(preview).unwrap_or_else(|e| panic!("apply: {e}"));
}

type Row = BTreeMap<String, String>;

/// Per activity code: (target, remaining, actual) price, 0 where the quantity is 0, and the assignment's own price.
fn prices(s: &Session) -> BTreeMap<String, ([f64; 3], f64)> {
    let calc = s.state().calculation.as_ref().expect("a calculation");
    let bytes = sam_exchange::source_schedule::export(s.document(), Some(calc)).unwrap_or_else(|e| panic!("export: {e}")).bytes;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let (mut tasks, mut assignments) = (BTreeMap::new(), Vec::<Row>::new());
    let (mut fields, mut table) = (Vec::<String>::new(), String::new());
    for line in text.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        match cells[0] {
            "%T" => table = cells[1].to_owned(),
            "%F" => fields = cells[1..].iter().map(|c| (*c).to_owned()).collect(),
            "%R" => {
                let row: Row = fields.iter().cloned().zip(cells[1..].iter().map(|c| (*c).to_owned())).collect();
                match table.as_str() {
                    "TASK" => {
                        tasks.insert(row["task_id"].clone(), row["task_code"].clone());
                    }
                    "TASKRSRC" => assignments.push(row),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let number = |row: &Row, key: &str| row.get(key).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
    let price = |cost: f64, qty: f64| if qty == 0.0 { 0.0 } else { (cost / qty * 100.0).round() / 100.0 };
    assignments
.iter()
.map(|r| {
            let found = [
                price(number(r, "target_cost"), number(r, "target_qty")),
                price(number(r, "remain_cost"), number(r, "remain_qty")),
                price(number(r, "act_reg_cost") + number(r, "act_ot_cost"), number(r, "act_reg_qty") + number(r, "act_ot_qty")),
            ];
            (tasks[&r["task_id"]].clone(), (found, number(r, "cost_per_qty")))
        })
.collect()
}

fn expect(found: &BTreeMap<String, ([f64; 3], f64)>, code: &str, target: f64, remaining: f64, actual: f64) {
    let ([t, r, a], _) = found[code];
    assert_eq!((t, r, a), (target, remaining, actual), "{code} target, remaining, actual price");
}

/// Import and Schedule: remaining work is priced from the Data Date (1 Mar) on consecutive working days whatever its
/// constraint or schedule, so every price is 10 except P06 (160 h, 1 to 26 Mar: 25); Schedule changes nothing. The file's
/// own price (99) is ignored. Counter-case: with the data date after the rate changes (pricing-b) the price is the one then in force.
#[test]
fn import_prices_from_the_data_date_and_schedule_changes_no_price() {
    for bytes in [A, A99] {
        let found = prices(&scheduled(bytes));
        for code in ["P01", "P02", "P03", "P04", "P05", "P07", "P08", "P09", "P10", "P11", "P12"] {
            expect(&found, code, 10.0, 10.0, 0.0);
        }
        expect(&found, "P06", 25.0, 25.0, 0.0);
    }
    let found = prices(&scheduled(B));
    // Data date 17 Mar: actual work on its actual dates, remaining work from the data date (3 days at 30, 2 at 40 = 34).
    expect(&found, "Q01", 19.0, 34.0, 19.0);
    expect(&found, "Q02", 25.0, 34.0, 23.33);
    expect(&found, "Q03", 32.0, 32.5, 30.0);
    expect(&found, "Q04", 10.0, 0.0, 10.0);
    expect(&found, "Q05", 20.0, 0.0, 20.0);
    expect(&found, "Q06", 30.0, 0.0, 30.0);
    expect(&found, "Q07", 34.0, 34.0, 0.0);
    // Q08 is constrained to 22 Mar and Q11 to 5 Apr: the constraint is ignored.
    expect(&found, "Q08", 30.0, 30.0, 0.0);
    expect(&found, "Q09", 34.0, 34.0, 0.0);
    expect(&found, "Q10", 36.67, 36.67, 0.0);
    expect(&found, "Q11", 30.0, 30.0, 0.0);
}

/// Update Progress to 10 Mar re-prices the assignments of activities that start on or before that date on their
/// scheduled dates (P02 20, P04 3 days at 20 and 2 at 30 = 24, P06 29, P11 with its lag 23.33); later activities keep the import price.
#[test]
fn update_progress_reprices_only_activities_that_start_by_the_new_data_date() {
    let mut s = scheduled(A);
    review(&mut s, Command::UpdateProgress { data_date: "2027-03-10 08:00".into(), activity_ids: None });
    // Update Progress saves no calculation (the 25.12 release): Schedule it to read the prices (Schedule changes no price).
    s.schedule().unwrap();
    let found = prices(&s);
    for (code, price) in [("P01", 10.0), ("P02", 20.0), ("P04", 24.0), ("P06", 29.0), ("P11", 23.33)] {
        assert_eq!(found[code].0[0], price, "{code} target price");
    }
    for code in ["P03", "P05", "P07", "P08", "P09", "P10", "P12"] {
        expect(&found, code, 10.0, 10.0, 0.0);
    }
}

/// Apply Actuals to 24 Mar re-prices every assignment on its scheduled dates, not-started ones included (P07 60, P08 50, P12
/// 54), and prices the work done on its actual dates (P06 actual 24, remaining 44); it does not write the price.
#[test]
fn apply_actuals_reprices_every_assignment_without_writing_the_price() {
    let mut s = scheduled(A);
    review(&mut s, Command::ApplyActuals { data_date: "2027-03-24 08:00".into() });
    let found = prices(&s);
    expect(&found, "P02", 20.0, 0.0, 20.0);
    expect(&found, "P05", 30.0, 0.0, 30.0);
    expect(&found, "P06", 29.0, 44.0, 24.0);
    expect(&found, "P07", 60.0, 60.0, 0.0);
    expect(&found, "P08", 50.0, 50.0, 0.0);
    expect(&found, "P12", 54.0, 54.0, 0.0);
    assert!(found.values().all(|(_, own)| *own == 10.0), "Apply Actuals leaves each assignment's own price as it was");
}

/// Tools > Recalculate Assignment Costs after Schedule re-prices every assignment on its scheduled dates (the prices
/// Apply Actuals gives) and writes the price in force at the start: P04 20, P06 10, P07 60, P11 20 (its lag moves the start), P12 50.
#[test]
fn recalculate_assignment_costs_reprices_on_the_schedule_and_writes_the_start_price() {
    let mut s = scheduled(A);
    s.allow_direct_family_editing();
    s.execute(Command::RecalculateAssignmentCosts { synchronize_overtime_factor: true }).unwrap_or_else(|e| panic!("recalculate: {e}"));
    let found = prices(&s);
    for (code, price, own) in [("P01", 10.0, 10.0), ("P02", 20.0, 20.0), ("P04", 24.0, 20.0), ("P06", 29.0, 10.0), ("P07", 60.0, 60.0), ("P11", 23.33, 20.0), ("P12", 54.0, 50.0)] {
        expect(&found, code, price, price, 0.0);
        assert_eq!(found[code].1, own, "{code} price at its start");
    }
}

/// An assignment priced on Price / Unit 2 to 5 takes that column of its resource's rate (a reference case,
/// The 25.12 release export h2-batch-20261121-a reference case): A1010 type 2 at 90 (actual 7,200 for 80 units), A1020 type 3 at 110 (3,080
/// for 28 units), A1030 type 4 at 130 (20,800 for 160 units), A1040 type 5 at 150. The resources' first prices are 80, 60, 45.
#[test]
fn an_assignment_on_price_unit_two_to_five_is_priced_from_that_column() {
    let found = prices(&scheduled(PRICE_TYPES));
    expect(&found, "A1010", 90.0, 0.0, 90.0);
    expect(&found, "A1020", 110.0, 110.0, 110.0);
    expect(&found, "A1030", 130.0, 130.0, 0.0);
    expect(&found, "A1040", 150.0, 150.0, 0.0);
}

/// Schedule changes no price, also after Apply Actuals (the 25.12 release: pricing-a x3 after Apply Actuals and Schedule holds the prices
/// Apply Actuals gave). A later Schedule at another Data Date moves the dates and keeps every price; the same project without
/// the Apply Actuals prices from its import's Data Date (counter-case: P07 stays 10, not 60).
#[test]
fn a_later_schedule_keeps_the_prices_apply_actuals_gave() {
    let mut s = scheduled(A);
    review(&mut s, Command::ApplyActuals { data_date: "2027-03-24 08:00".into() });
    let before = prices(&s);
    expect(&before, "P07", 60.0, 60.0, 0.0);
    s.schedule_at("2027-03-26 08:00").unwrap_or_else(|e| panic!("schedule: {e}"));
    assert_eq!(prices(&s), before, "a plain Schedule keeps the prices");
    let found = prices(&scheduled(A));
    expect(&found, "P07", 10.0, 10.0, 0.0);
}

/// A cost not linked to the units: an assignment with no actual work
/// is wholly remaining, its remaining cost the budgeted one (A1050 676 over 8 units, A1080 1,540 over 20); the started A1070 keeps the
/// remaining cost its file holds (512 over 8 units).
#[test]
fn an_unlinked_cost_without_actual_work_is_wholly_remaining() {
    let found = prices(&scheduled(UNLINKED));
    assert_eq!(found["A1050"].0[1], 84.5);
    assert_eq!(found["A1080"].0[1], 77.0);
    assert_eq!(found["A1070"].0[1], 64.0);
}
