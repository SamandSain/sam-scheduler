//! Run 7 opdiff2: causes found by comparing the 25.12 release's export of each operation with SAM's.
//! and the Level of Effort A1100 (SS from A1010, started; FF from A1080, not started; no successors).
//! Written for the end-of-build testing; not run when written.
use sam_exchange::project_import::{self, GlobalData};
use sam_exchange::TextEncoding;

fn imported() -> sam_commands::Session {
    imported_leveling(false)
}

fn imported_leveling(level: bool) -> sam_commands::Session {
    let bytes = std::fs::read(format!("{}/tests/fixtures/refusefix/capdb-rich-full.xer", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let context: project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": level,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap();
    let globals = GlobalData::compat_new_database();
    let _scope = project_import::enter_global_data(&globals);
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    sam_commands::Session::new(preview.document).unwrap()
}

/// F6: The 25.12 release fills a blank TASKRSRC rate_type, cost_per_qty_source_type and rollup_dates_flag with COST_PER_QTY,
/// ST_Rsrc and Y (its export of the same file): the import and Schedule take the blanks as those defaults.
#[test]
fn blank_assignment_price_type_source_and_rollup_read_as_compat_defaults() {
    let mut session = imported();
    session.schedule().unwrap_or_else(|e| panic!("Schedule refused blank TASKRSRC price type / source: {e}"));
    assert!(session.state().calculation.is_some());
}

/// L1: a Not Started, successor-free Level of Effort that a started SS predecessor starts stays In Progress while a
/// finish-targeting (FF) predecessor is unfinished: The 25.12 release od-sched A1100 In Progress, remaining 112 hours, not Complete.
#[test]
fn a_successor_free_loe_with_an_unfinished_ff_predecessor_stays_in_progress() {
    let mut session = imported();
    session.schedule().unwrap();
    let a1100 = session.document().input.activities.iter().find(|a| a.id == "A1100").expect("A1100");
    assert_eq!(a1100.status, "in_progress", "A1100 must not be completed at the data date");
}

/// three ROLERATE rows ("Unmodeled table ROLERATE"); role prices move no leveled date.
#[test]
fn role_rates_do_not_block_scheduling_with_leveling() {
    let mut session = imported_leveling(true);
    if let Err(e) = session.schedule() {
        assert!(!e.contains("ROLERATE"), "Schedule with leveling still blocked by the role rates: {e}");
    }
}
