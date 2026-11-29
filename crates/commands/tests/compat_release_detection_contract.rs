//! A connected database names its release from its schema.
//!
//! Two kinds of database are read here:
//! - SQLite files built from the signatures of the two REAL databases (22.12.0.45756 and 25.12.0.54843,
//!   crates/storage/src/eppm_pmdb/professional-signatures.tsv): they stand in for a database when the real ones are absent.
//!   guest through a staged probe op and checked by SHA-256): both must be detected as the release they came from.
use rusqlite::Connection;
use sam_commands::compat_database::{self, Sqlite};
use sam_domain::compat_version::{Basis, Proof};
use sam_storage::{connection_settings::Settings, eppm_pmdb};
use std::path::{Path, PathBuf};

fn database(release: &str, name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sam-release-{name}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let connection = Connection::open(&path).unwrap();
    let mut tables: std::collections::BTreeMap<String, Vec<String>> = eppm_pmdb::catalogue()
.iter()
.filter(|e| e.in_professional)
.map(|e| (e.name.to_owned(), vec!["sam_id integer".to_owned()]))
.collect();
    for (kind, table, column) in eppm_pmdb::signatures() {
        if (kind == "in-25.12-only") != (release == "25.12") && column.is_empty() {
            tables.remove(table);
        }
        if (kind == "in-25.12-only") == (release == "25.12") {
            let columns = tables.entry(table.to_owned()).or_insert_with(|| vec!["sam_id integer".to_owned()]);
            if !column.is_empty() {
                columns.push(format!("{column} text"));
            }
        }
    }
    for (name, columns) in tables {
        connection.execute_batch(&format!("CREATE TABLE {name}({})", columns.join(", "))).unwrap();
    }
    path
}

fn detect_file(path: &Path) -> eppm_pmdb::ReleaseDetection {
    compat_database::release(&Sqlite { path, settings: Settings::default() }).unwrap()
}

#[test]
fn a_22_12_and_a_25_12_professional_schema_get_their_own_release_and_rules() {
    let path = database("22.12", "old");
    let old = detect_file(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(old.release.as_deref(), Some("22.12"), "{}", old.status);
    assert_eq!(old.profile.basis, Basis::P22_12);
    assert_eq!(old.profile.proof, Proof::Run);
    let path = database("25.12", "new");
    let new = detect_file(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(new.release.as_deref(), Some("25.12"), "{}", new.status);
    assert_eq!(new.profile.basis, Basis::P25_12);
    assert_eq!(new.candidates, ["25.12"]);
}

#[test]
fn a_column_a_later_release_added_is_known_by_its_marker() {
    assert_eq!(eppm_pmdb::added_in("CHGTASK", "last_approved_date"), Some("23.4"));
    assert_eq!(eppm_pmdb::added_in("PROJECT", "checkout_module"), Some("25.4"));
    assert_eq!(eppm_pmdb::added_in("PROJECT", "proj_id"), None);
}

/// The two real databases copied out of the clone (SHA-256 checked at copy time), when this machine has them.
#[test]
#[ignore = "needs reference exports that are not shipped in this repository"]
fn the_real_22_12_and_25_12_databases_are_detected_as_themselves() {
    let dir = PathBuf::from(r"compat-reference/databases");
    let (old, new) = (dir.join("SAM-COMPAT-22.db"), dir.join("SAM-COMPAT-25.db"));
    if !old.exists() || !new.exists() {
        return;
    }
    // SQLite opens a database beside its WAL; read disposable copies so the evidence stays as copied.
    let work = std::env::temp_dir().join(format!("sam-real-release-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    for name in ["SAM-COMPAT-22.db", "SAM-COMPAT-25.db", "SAM-COMPAT-25.db-wal"] {
        let from = dir.join(name);
        if from.exists() {
            std::fs::copy(&from, work.join(name)).unwrap();
        }
    }
    let a = detect_file(&work.join("SAM-COMPAT-22.db"));
    let b = detect_file(&work.join("SAM-COMPAT-25.db"));
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(a.release.as_deref(), Some("22.12"), "{}", a.status);
    assert_eq!(a.profile.basis, Basis::P22_12);
    assert_eq!(b.release.as_deref(), Some("25.12"), "{}", b.status);
    assert_eq!(b.profile.basis, Basis::P25_12);
}
