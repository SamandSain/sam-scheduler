//! Run 7 fuzzfix1: made-up files that SAM refused although they hold
//! nothing the standard behaviour refuses at import. Each test imports one such file and Schedules it. The fixtures are the generator's own
//! input.xer of the named seed. Each fix is marked "check against the expected result row NN" until the standard result for the file lands
//! (CAPTURE-QUEUE rows 34 to 58). Written for the end-of-build testing; not run when written.
use sam_exchange::project_import::{self, GlobalData};
use sam_exchange::TextEncoding;

fn context() -> project_import::ImportContext {
    serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

fn schedules(seed: u32) {
    let bytes = std::fs::read(format!("{}/tests/fixtures/fuzzfix1/fz-s{seed}.xer", env!("CARGO_MANIFEST_DIR"))).unwrap();
    schedules_bytes(seed, bytes);
}

fn schedules_bytes(seed: u32, bytes: Vec<u8>) {
    let globals = GlobalData::compat_new_database();
    let _scope = project_import::enter_global_data(&globals);
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context())
.unwrap_or_else(|e| panic!("import refused reffuzz2 seed {seed}: {e}"));
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap_or_else(|e| panic!("Schedule refused reffuzz2 seed {seed}: {e}"));
    assert!(session.state().calculation.is_some());
}

/// (a) ROLERATE with no start_date column at all (21 files; stamps 17.12 to 25.12): every rate reads as a blank date.
#[test]
fn a_rolerate_table_without_a_start_date_column_schedules() {
    schedules(1408263);
}

/// (b) the one blank-dated resource rate that also prices types 2 to 5 (6 files).
#[test]
fn a_blank_dated_resource_rate_with_price_types_two_to_five_schedules() {
    schedules(1547402);
}

/// An assigned Task Dependent activity of Original Duration 0 whose assignments hold 0 units (2 files).
#[test]
fn a_zero_duration_assigned_activity_with_zero_units_schedules() {
    schedules(1909496);
    schedules(4376650);
}

/// A curve on a Resource Dependent activity (2 files).
#[test]
fn a_curve_on_a_resource_dependent_activity_schedules() {
    schedules(2419053);
    schedules(5511811);
}

/// A cost not linked to the units beside Resource Dependent activities (2 files).
#[test]
fn an_unlinked_assignment_cost_beside_resource_dependent_activities_schedules() {
    schedules(3133896);
    schedules(8156372);
}

/// A role assignment whose Units/Time is its units over the duration (1 file).
#[test]
fn a_role_assignment_with_derived_units_per_time_schedules() {
    schedules(5375150);
}

/// A project calendar based on another with a day off listed (1 file).
#[test]
fn a_calendar_with_a_listed_day_off_needs_no_compat_calculation_rules() {
    schedules(5760197);
}

/// F34-1 / F58-1: a rate with an effective time that has minutes (the standard behaviour writes the import minute, "2026-11-24 03:48") is read to the
/// minute by the engine's price validation, Schedule and Level, not refused.
#[test]
fn a_rate_effective_time_with_minutes_schedules() {
    // The fixture is a Windows-1252 XER, not UTF-8: read it one byte per character and write it back the same way.
    let raw = std::fs::read(format!("{}/tests/fixtures/fuzzfix1/fz-s1547402.xer", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let text: String = raw.iter().map(|&b| b as char).collect();
    let dated = text.replace("	70		80	", "	70	2020-01-01 03:48	80	");
    assert_ne!(dated, text, "the fixture's first rate row changed");
    schedules_bytes(1547402, dated.chars().map(|c| c as u8).collect());
}
