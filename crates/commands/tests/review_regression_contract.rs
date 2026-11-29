//! end-of-build testing; not run when written. Inputs: refusefix's fixtures.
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

/// F16-3: Apply Actuals before a first Schedule uses the file's dates only for an activity unchanged since the import.
/// A file with early dates of its own: an edited activity's file dates no longer describe it, so it is refused by name.
#[test]
fn apply_actuals_refuses_an_activity_edited_since_the_import_and_names_it() {
    let session = imported("xc0168-compat-export.xer");
    let date = session.document().input.project.data_date.clone();
    // r19: since UPP-6 an In Progress activity is always measured, and this file holds one whose Remaining Duration is not whole hours
    // (A1060), which Apply Actuals names and refuses; what the unedited file must not say is that its dates changed since the import.
    if let Err(error) = sam_commands::apply_actuals::plan(session.state(), &date) {
        assert!(!error.contains("changed since the import"), "{error}");
    }
    let id = session.document().input.activities.iter().find(|a| a.activity_type == "task_dependent" && a.status == "in_progress").unwrap().id.clone();
    // tfR2: a completed activity takes no planned dates from the file, so editing one proves nothing; the edit is on an unfinished one.
    let mut document = session.document().clone();
    let activity = document.input.activities.iter_mut().find(|a| a.id == id).unwrap();
    activity.duration_hours = sam_domain::schedule::Hours::from_whole(activity.duration_hours.whole().unwrap_or(8) + 8);
    // r19: the file holds this In Progress activity with a part-hour Remaining Duration, which Apply Actuals refuses by itself; it is
    // set to whole hours so that the edit is what is refused.
    activity.remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(16));
    let session = sam_commands::Session::new(document).unwrap();
    let later = "2099-01-01 08:00";
    let error = sam_commands::apply_actuals::plan(session.state(), later).expect_err("an edited activity must not take the file's dates");
    assert!(error.contains(&id) && error.contains("Schedule"), "{error}");
}

/// A file with no early dates is progressed on the planned dates the standard behaviour gives it at the import (row 61
/// captures), so an edited activity is read from its own duration and needs no refusal.
#[test]
fn apply_actuals_on_a_file_without_early_dates_takes_an_edited_activity_from_its_own_duration() {
    let session = imported("capdb-rich-full.xer");
    let id = session.document().input.activities.iter().find(|a| a.activity_type == "task_dependent" && a.status != "completed").unwrap().id.clone();
    let mut document = session.document().clone();
    let activity = document.input.activities.iter_mut().find(|a| a.id == id).unwrap();
    activity.duration_hours = sam_domain::schedule::Hours::from_whole(activity.duration_hours.whole().unwrap_or(8) + 8);
    let session = sam_commands::Session::new(document).unwrap();
    assert!(sam_commands::apply_actuals::plan(session.state(), "2099-01-01 08:00").is_ok());
}

/// F16-5: a re-read of a retained source with no database in scope converts money as the import did.
#[test]
fn a_reread_without_a_database_scope_converts_like_the_import() {
    let raw = b"ERMHDR\t19.12\t2026-11-23\tProject\tadmin\tSAM\tdbxDatabaseNoName\tProject Management\tCAD\r\n%T\tCURRTYPE\r\n%F\tcurr_id\tcurr_short_name\tbase_exch_rate\r\n%R\t1\tCAD\t1\r\n%R\t2\tUSD\t0.90438\r\n%E\r\n".to_vec();
    let mut globals = GlobalData::compat_new_database();
    for c in &mut globals.currencies {
        if c.short_name == "CAD" { c.fields.insert("base_exch_rate".into(), "1.10573".into()); }
    }
    let with = {
        let _scope = project_import::enter_global_data(&globals);
        sam_exchange::XerDocument::parse_as_compat_loads_shared(&raw, TextEncoding::Utf8).unwrap()
    };
    let without = sam_exchange::XerDocument::parse_as_compat_loads_shared(&raw, TextEncoding::Utf8).unwrap();
    assert_eq!(with.0.base_currency(), without.0.base_currency());
}
