use sam_commands::user_preferences as prefs;
use sam_domain::user_preferences::{Change, DateOrder, Preferences, Settings, TimeUnit};
use sam_storage::Workspace;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("sam-user-prefs-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}
fn change(revision: i64, f: impl FnOnce(&mut Settings)) -> Change {
    let mut settings = Settings::default();
    f(&mut settings);
    Change { expected_revision: revision, settings }
}

#[test]
fn a_new_workspace_reads_the_defaults_at_revision_zero() {
    let db = Workspace::create(&path()).unwrap();
    assert_eq!(prefs::read(&db).unwrap(), Preferences::default());
}

#[test]
fn a_save_survives_reopening_and_reports_what_changed() {
    let file = path();
    let mut db = Workspace::create(&file).unwrap();
    let saved = prefs::save(&mut db, &change(0, |s| {
        s.time_units.unit = TimeUnit::Day;
        s.time_units.decimal_places = 2;
        s.dates.order = DateOrder::MonthDayYear;
    })).unwrap();
    assert_eq!(saved.preferences.revision, 1);
    // choice changes the Units Format only: its Unit (Hour to Day), its Decimals and the date order are 3 lines (tfR2).
    assert_eq!(saved.lines.len(), 3);
    drop(db);
    let reopened = Workspace::open(&file).unwrap();
    assert_eq!(prefs::read(&reopened).unwrap(), saved.preferences);
}

#[test]
fn a_stale_revision_an_invalid_value_and_a_no_change_save_nothing() {
    let mut db = Workspace::create(&path()).unwrap();
    prefs::save(&mut db, &change(0, |s| s.currency.decimal_places = 3)).unwrap();
    assert!(prefs::save(&mut db, &change(0, |s| s.currency.decimal_places = 1)).unwrap_err().contains("revision 1"));
    assert!(prefs::save(&mut db, &change(1, |s| s.time_units.decimal_places = 9)).is_err());
    let same = prefs::read(&db).unwrap().settings;
    assert!(prefs::save(&mut db, &Change { expected_revision: 1, settings: same }).unwrap_err().contains("Nothing changed"));
    assert_eq!(prefs::read(&db).unwrap().revision, 1);
}

#[test]
fn user_preferences_do_not_touch_admin_preferences() {
    let mut db = Workspace::create(&path()).unwrap();
    prefs::save(&mut db, &change(0, |s| s.time_units.unit = TimeUnit::Week)).unwrap();
    assert_eq!(db.admin_preferences().unwrap().revision, 0);
}

#[test]
fn the_assistance_warning_saves_only_the_approved_settings_and_reopens() {
    use sam_commands::lan::PreviewCommit;
    let file = path();
    let mut db = Workspace::create(&file).unwrap();
    let request = change(0, |settings| settings.assistance.warn_out_of_sequence = true);
    assert!(prefs::save(&mut db, &request).is_err());
    let shown = prefs::preview(&db, &request).unwrap();
    assert!(shown.lines[0].contains("Warn about out-of-sequence activities"));
    let wrong = PreviewCommit { request: request.clone(), preview_sha256: "wrong".into() };
    assert!(prefs::commit(&mut db, &wrong).is_err());
    assert_eq!(prefs::read(&db).unwrap(), Preferences::default());
    let approved = PreviewCommit { request, preview_sha256: shown.preview_sha256 };
    assert_eq!(prefs::commit(&mut db, &approved).unwrap().preferences, shown.preferences);
    assert!(prefs::commit(&mut db, &approved).unwrap_err().contains("revision 1"));
    drop(db);
    let mut reopened = Workspace::open(&file).unwrap();
    assert_eq!(prefs::read(&reopened).unwrap(), shown.preferences);
    let disable = change(1, |settings| settings.assistance.warn_out_of_sequence = false);
    let shown = prefs::preview(&reopened, &disable).unwrap();
    assert!(!prefs::commit(&mut reopened, &PreviewCommit { request: disable, preview_sha256: shown.preview_sha256 })
.unwrap().preferences.settings.assistance.warn_out_of_sequence);
}

#[test]
fn role_limit_source_and_large_text_options_use_one_review_and_preserve_legacy_defaults() {
    use sam_commands::lan::PreviewCommit;
    use sam_domain::user_preferences::RoleLimitSource;
    let file = path();
    let mut db = Workspace::create(&file).unwrap();
    let defaults = prefs::read(&db).unwrap();
    let legacy = serde_json::to_value(&defaults).unwrap();
    assert!(legacy["settings"].get("role_limit_source").is_none());
    assert!(legacy["settings"]["application"].get("defer_large_text").is_none());
    let request = change(0, |settings| {
        settings.role_limit_source = RoleLimitSource::ActivePrimaryResources;
        settings.application.defer_large_text = true;
    });
    assert!(prefs::save(&mut db, &request).is_err());
    let preview = prefs::preview(&db, &request).unwrap();
    assert_eq!(preview.lines.len(), 2);
    let mismatch = PreviewCommit { request: request.clone(), preview_sha256: "wrong".into() };
    assert!(prefs::commit(&mut db, &mismatch).is_err());
    assert_eq!(prefs::read(&db).unwrap(), defaults);
    let approved = PreviewCommit { request, preview_sha256: preview.preview_sha256 };
    assert_eq!(prefs::commit(&mut db, &approved).unwrap().preferences, preview.preferences);
    assert!(prefs::commit(&mut db, &approved).is_err());
    drop(db);
    assert_eq!(prefs::read(&Workspace::open(&file).unwrap()).unwrap(), preview.preferences);
}
