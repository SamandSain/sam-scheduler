//! Tool, not a check: writes the small workspace file the core-write gate reads, with Admin Preferences that
//! turn core writes on and mark ONE database as a test database. Run by hand:
//!   SQLPROOF_FINGERPRINT=<64 lower-case hex from SAM's database fingerprint> SQLPROOF_NAME="PPM2512_SAMTEST" \
//!   SQLPROOF_OUT=<path of the new workspace.db> cargo test -p sam-commands --test sqlproof_workspace_tool -- --ignored
use sam_domain::admin_preferences::{Change, CompatCoreWrites, TestDatabase};
use sam_storage::Workspace;

#[test]
#[ignore = "a tool: needs SQLPROOF_FINGERPRINT, SQLPROOF_NAME and SQLPROOF_OUT"]
fn write_the_workspace_that_marks_one_test_database() {
    let fingerprint = std::env::var("SQLPROOF_FINGERPRINT").expect("SQLPROOF_FINGERPRINT");
    let name = std::env::var("SQLPROOF_NAME").expect("SQLPROOF_NAME");
    let out = std::env::var("SQLPROOF_OUT").expect("SQLPROOF_OUT");
    let _ = std::fs::remove_file(&out);
    let mut store = Workspace::create(std::path::Path::new(&out)).unwrap();
    let current = store.admin_preferences().unwrap();
    let mut settings = current.settings.clone();
    settings.compat_core_writes = CompatCoreWrites { enabled: true, test_databases: vec![TestDatabase { name, fingerprint }] };
    store
.apply_admin_preferences(Change { expected_revision: current.revision, settings })
.unwrap();
    let back = store.admin_preferences().unwrap();
    assert!(back.settings.compat_core_writes.enabled && back.settings.compat_core_writes.test_databases.len() == 1);
}
