//! A calculated XER export right after Schedule: the preview served from the stored export base and the one built from
//! the project carry the same approval code, so an export committed with the printed code never reports "changed"
//! whichever of the two served it; both run the date and currency checks.
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::TextEncoding;
use sam_storage::Workspace;
use std::path::PathBuf;

#[test]
fn the_stored_base_and_a_fresh_build_give_one_approval_code_every_time() {
    let dir = std::env::temp_dir().join(format!("sam-export-base-agree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = std::fs::read(
        [env!("CARGO_MANIFEST_DIR"), "..", "exchange", "tests", "fixtures", "xer-versions", "xv-roles2", "v2512.xer"]
.iter()
.collect::<PathBuf>(),
)
.unwrap();
    let file = dir.join("input.xer");
    std::fs::write(&file, bytes).unwrap();
    let context: sam_exchange::project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context).unwrap();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).unwrap();
    let id = previews[0].document.input.project.id.clone();
    let obs = store.obs().unwrap();
    let mut scheduled = Session::open(&store, &id).unwrap();
    scheduled.schedule().unwrap();
    scheduled.save_with_export_base(&mut store, Some(&obs)).unwrap();
    let session = Session::open(&store, &id).unwrap();

    for round in 0..12 {
        let out = dir.join(format!("out-{round}.xer"));
        let fresh = session.preview_xer_export(&out, "2026-11-22", "USD", Some(&obs), Mode::Calculated).unwrap();
        let base = store.export_base(&id).unwrap().expect("Schedule stored an export base");
        let (served, base_bytes) = sam_commands::xer_export::export_from_base(base, &out, "2026-11-22", "USD", Mode::Calculated, None, Some(&obs))
.unwrap()
.expect("the base applies");
        assert_eq!(served.approval_sha256, fresh.approval_sha256, "round {round}: base and fresh build differ");
        assert_eq!(served.report.warnings, fresh.report.warnings);
        // Commit from the project with the code the base printed, as a script does.
        session.commit_xer_export(&out, "2026-11-22", "USD", Some(&obs), Mode::Calculated, &served.approval_sha256).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), base_bytes, "round {round}: the two sources write different bytes");
    }

    // Both sources refuse a date or currency that is not a real choice.
    let out = dir.join("bad.xer");
    let base = store.export_base(&id).unwrap().unwrap();
    assert!(sam_commands::xer_export::export_from_base(base, &out, "tomorrow XX", "USD", Mode::Calculated, None, Some(&obs)).is_err());
    assert!(session.preview_xer_export(&out, "tomorrow XX", "USD", Some(&obs), Mode::Calculated).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
