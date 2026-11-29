use sam_commands::{currencies as cur, lan::PreviewCommit};
use sam_domain::currencies::{Change, Currency, Dictionary};
use sam_storage::Workspace;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("sam-cur-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

/// The captured the 22.12 release Currencies rows (CAD base), cap-admin-2.
fn captured() -> Dictionary {
    let rows = [
        ("CAD", "Canadian Dollar", "C$", "1.000000"), ("ARS", "Argentine Peso", "$", "3.077000"),
        ("AUST", "Australian Dollar", "A$", "1.208000"), ("BRL", "Brazilian Real", "R$", "2.014000"),
        ("U.K.", "British Pound", "\u{a3}", "0.501762"), ("CNY", "Chinese Yuan", "Y", "7.694000"),
        ("EUR", "EURO", "\u{20ac}", "0.739088"), ("HKD", "Hong Kong Dollar", "HK$", "7.819670"),
        ("INR", "Indian Rupee", "Rs", "40.670000"), ("JPY", "Japanese Yen", "\u{a5}", "120.167000"),
        ("KRW", "Korean Won", "K", "924.743000"), ("MXN", "Mexican Peso", "N$", "10.793800"),
        ("RUB", "Russian Rouble", "R", "25.808500"), ("SEK", "Swedish Krona", "Sk", "6.805790"),
        ("CHF", "Swiss Franc", "kr", "1.218640"), ("ILS", "Israel Shekel", "NIS", "3.963840"),
    ];
    Dictionary { base: "CAD".into(), currencies: rows.iter().map(|r| Currency::new(r.0, r.1, r.2, r.3)).collect(), units: Vec::new() }
}

fn request(revision: i64, dictionary: Dictionary) -> cur::Request {
    cur::Request { change: Change { expected_revision: revision, dictionary } }
}

#[test]
fn a_new_workspace_reads_reference_seeded_dictionary_at_revision_one() {
    // A new workspace is a new database: it seeds the standard 17 default currencies as its first saved dictionary
    // (xerformat3 d31b9cad, recorded decision), so the first revision is 1, not 0.
    let db = Workspace::create(&path()).unwrap();
    let saved = cur::read(&db).unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.dictionary.base, "USD");
    assert_eq!(saved.dictionary.currencies.len(), 17);
}

#[test]
fn the_captured_sixteen_rows_preview_commit_and_survive_reopening() {
    let file = path();
    let mut db = Workspace::create(&file).unwrap();
    let req = request(1, captured());
    let p = cur::preview(&db, &req).unwrap();
    assert_eq!(cur::read(&db).unwrap().revision, 1, "Preview saves nothing");
    assert!(p.lines.iter().any(|l| l.contains("Base currency changes from USD to CAD")));
    let saved = cur::commit(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }).unwrap();
    assert_eq!(saved.revision, 2);
    assert_eq!(saved.dictionary.currencies.len(), 16);
    drop(db);
    let reopened = Workspace::open(&file).unwrap();
    let read = cur::read(&reopened).unwrap();
    assert_eq!(read, saved);
    assert_eq!(cur::display(&read, "EUR", "1234.5").unwrap(), "\u{20ac}1,234.50");
    assert_eq!(cur::convert(&read, "100", "CAD", "EUR").unwrap(), "73.91");
}

#[test]
fn a_stale_preview_or_a_moved_revision_saves_nothing() {
    let mut db = Workspace::create(&path()).unwrap();
    let req = request(1, captured());
    let p = cur::preview(&db, &req).unwrap();
    let mut other = captured();
    other.currencies[1].exchange_rate = "3.5".into();
    let other_req = request(1, other);
    let other_p = cur::preview(&db, &other_req).unwrap();
    cur::commit(&mut db, PreviewCommit { request: other_req, preview_sha256: other_p.preview_sha256 }).unwrap();
    assert!(cur::commit(&mut db, PreviewCommit { request: req.clone(), preview_sha256: p.preview_sha256 }).is_err());
    let mut bad = captured();
    bad.currencies[0].exchange_rate = "2".into();
    assert!(cur::preview(&db, &request(2, bad)).is_err(), "the base keeps rate 1");
    assert!(cur::preview(&db, &request(2, captured())).is_ok());
    assert_eq!(cur::read(&db).unwrap().revision, 2);
}
