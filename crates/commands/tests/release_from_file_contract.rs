//! A project carries the release of the file it was imported from, with no environment variable and no override set
//!: an XER's ERMHDR stamp (an XML's schema
//! namespace is tested in crates/exchange/tests/xml_import_contract.rs) becomes `ScheduleSettings::compat_release`, `Session::source_release` reads it, and the release-gated export rule
//! (milestone estimated weight) follows it.
use sam_commands::Session;
use sam_domain::compat_version::{P22_12, P25_12, Release, RELEASE_ENV};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
    source_schedule,
};

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn xer_session(stamp: &str) -> Session {
    let input = include_bytes!("fixtures/xer-compat-layout/dd-mixed-calendars-02.input.xer");
    let text = String::from_utf8_lossy(input).replacen("ERMHDR\t22.12", &format!("ERMHDR\t{stamp}"), 1);
    // The fixture is Windows-1252 text; its bytes outside ASCII survive lossy decoding only when absent, so keep the original bytes.
    let mut bytes = input.to_vec();
    let head_len = "ERMHDR\t22.12".len();
    let mut patched = format!("ERMHDR\t{stamp}").into_bytes();
    patched.extend_from_slice(&bytes.split_off(head_len));
    let preview = project_import::preview_source(patched, TextEncoding::Windows1252, context()).unwrap();
    Session::new(preview.document).unwrap()
}

fn milestone_weights(session: &mut Session) -> Vec<String> {
    session.schedule().unwrap();
    let calc = session.state().calculation.as_ref().unwrap();
    let out = source_schedule::export(session.document(), Some(calc)).unwrap();
    let xer = XerDocument::parse(out.bytes, TextEncoding::Windows1252).unwrap();
    let t = xer.table("TASK").unwrap();
    let (kind, weight) = (t.field("task_type").unwrap(), t.field("est_wt").unwrap());
    t.rows.iter().filter(|r| matches!(r[kind].as_str(), "TT_Mile" | "TT_FinMile")).map(|r| r[weight].clone()).collect()
}

#[test]
fn an_imported_project_carries_its_files_release_and_follows_its_rules() {
    assert!(std::env::var(RELEASE_ENV).is_err(), "run with SAM_COMPAT_RELEASE unset");
    sam_domain::compat_version::set_release_override(None);

    let mut old = xer_session("22.12");
    let mut new = xer_session("25.12");
    assert_eq!(old.document().settings.compat_release.as_deref(), Some("22.12"));
    assert_eq!(new.document().settings.compat_release.as_deref(), Some("25.12"));
    assert_eq!(old.source_release(), Some(P22_12));
    assert_eq!(new.source_release(), Some(P25_12));
    assert_eq!(milestone_weights(&mut old), ["1", "1"], "a 22.12 project keeps the input's milestone weight");
    assert_eq!(milestone_weights(&mut new), ["0", "0"], "a 25.12 project writes 0");

    // An older file's release is carried too.
    assert_eq!(xer_session("8.2").document().settings.release(), Some(Release::new(8, 2)));
}
