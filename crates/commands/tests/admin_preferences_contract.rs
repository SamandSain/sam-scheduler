use sam_commands::{admin_preferences as prefs, lan::PreviewCommit};
use sam_domain::admin_preferences::{Change, Industry, Preferences, Settings, Site, Weekday};
use sam_storage::Workspace;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("sam-prefs-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}
fn request(revision: i64, f: impl FnOnce(&mut Settings)) -> prefs::Request {
    let mut settings = Settings::default();
    f(&mut settings);
    prefs::Request { change: Change { expected_revision: revision, settings } }
}

#[test]
fn a_new_workspace_reads_the_built_in_defaults_at_revision_zero() {
    let db = Workspace::create(&path()).unwrap();
    assert_eq!(prefs::read(&db).unwrap(), Preferences::default());
}

#[test]
fn preview_then_commit_saves_and_survives_reopening() {
    let file = path();
    let mut db = Workspace::create(&file).unwrap();
    let req = request(0, |s| {
        s.general.first_day_of_week = Weekday::Monday;
        s.industry = Industry::Utilities;
        s.exception_sites.push(Site { site: "intranet.example".into(), enabled: true });
    });
    let p = prefs::preview(&db, &req).unwrap();
    assert_eq!(prefs::read(&db).unwrap().revision, 0, "Preview saves nothing");
    assert!(p.lines.iter().any(|l| l.contains("First day of week")));
    let saved = prefs::commit(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }).unwrap();
    assert_eq!(saved.revision, 1);
    drop(db);
    let reopened = Workspace::open(&file).unwrap();
    let read = prefs::read(&reopened).unwrap();
    assert_eq!(read, saved);
    assert_eq!(read.settings.industry, Industry::Utilities);
}

#[test]
fn commit_refuses_a_changed_preview_and_a_stale_revision() {
    let mut db = Workspace::create(&path()).unwrap();
    let req = request(0, |s| s.general.default_duration_days = 7);
    let p = prefs::preview(&db, &req).unwrap();
    let wrong = prefs::commit(&mut db, PreviewCommit { request: req.clone(), preview_sha256: "0".repeat(64) });
    assert!(wrong.unwrap_err().contains("changed since this Preview"));
    prefs::commit(&mut db, PreviewCommit { request: req.clone(), preview_sha256: p.preview_sha256.clone() }).unwrap();
    let stale = prefs::commit(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 });
    assert!(stale.unwrap_err().contains("revision conflict"));
    assert_eq!(prefs::read(&db).unwrap().settings.general.default_duration_days, 7);
}

#[test]
fn an_invalid_setting_saves_nothing() {
    let mut db = Workspace::create(&path()).unwrap();
    let bad = request(0, |s| s.time_periods.hours_per_day_tenths = 0);
    assert!(prefs::preview(&db, &bad).unwrap_err().contains("Nothing was saved"));
    assert!(db.apply_admin_preferences(bad.change).is_err());
    assert_eq!(prefs::read(&db).unwrap().revision, 0);
}
