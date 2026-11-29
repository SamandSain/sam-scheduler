//! Run 7 refusefix: SAM never refuses what the 25.12 release accepts.
//! resource holds no RSRCROLE for its role, a blank proficiency) and the 25.12 release's own export of public file a reference case
//! (quantities written with 12 decimals). Written for the end-of-build testing; not run when written.
use sam_exchange::project_import::{self, GlobalData};
use sam_exchange::TextEncoding;

fn context() -> project_import::ImportContext {
    serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

fn imported(name: &str) -> sam_commands::Session {
    let bytes = std::fs::read(format!("{}/tests/fixtures/refusefix/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let globals = GlobalData::compat_new_database();
    let _scope = project_import::enter_global_data(&globals);
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context()).unwrap();
    sam_commands::Session::new(preview.document).unwrap()
}

/// F9: The standard behaviour writes a quantity from a double with up to 15 significant digits.
#[test]
fn exact_decimals_read_what_compat_writes_and_still_refuse_a_short_ten_place_entry() {
    for ok in ["189.295774647887", "4.73239436619718", "0.172839506172839", "10.0416666666667", "123456789012345678", "0.123456789"] {
        assert!(sam_domain::costs::decimal(ok).is_ok(), "{ok}");
    }
    for refused in ["0.0000000001", "1234567890123456789", "1.1234567890123456789", "1e0", "-1"] {
        assert!(sam_domain::costs::decimal(refused).is_err(), "{refused}");
    }
    // Exact arithmetic on a quantity: 189.295774647887 x 1000 keeps every digit.
    assert_eq!(sam_domain::costs::product("189.295774647887", "1000").unwrap(), "189295.774647887");
}

/// F1 to F4, F9: The standard behaviour imports and schedules the whole file; so must SAM.
#[test]
fn a_compat_file_with_blank_role_rate_dates_unlinked_roles_and_blank_proficiency_schedules() {
    let mut session = imported("capdb-rich-full.xer");
    session.schedule().unwrap_or_else(|e| panic!("Schedule refused CAPDB-RICH-01: {e}"));
    assert!(session.state().calculation.is_some());
}

#[test]
fn a_compat_export_with_twelve_decimal_quantities_schedules() {
    let mut session = imported("xc0168-compat-export.xer");
    session.schedule().unwrap_or_else(|e| panic!("Schedule refused the standard export of xc0168: {e}"));
}

/// F5: Apply Actuals reads the imported dates until the project is scheduled once.
#[test]
fn apply_actuals_on_an_unscheduled_import_uses_the_imported_dates() {
    let session = imported("capdb-rich-full.xer");
    assert!(session.state().calculation.is_none());
    let date = session.document().input.project.data_date.clone();
    let plan = sam_commands::apply_actuals::plan(session.state(), &date)
.unwrap_or_else(|e| panic!("Apply Actuals refused an unscheduled import: {e}"));
    assert_eq!(plan.data_date_before, date);
}

/// F6: the Resources route's report (the Preview of Recalculate Assignment Costs) builds on a retained project.
#[test]
fn the_resources_report_builds_on_an_imported_compat_project() {
    let session = imported("capdb-rich-full.xer");
    sam_commands::resource_network::report(&session).unwrap_or_else(|e| panic!("resource report refused an imported project: {e}"));
}
