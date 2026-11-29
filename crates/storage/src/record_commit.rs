//! Interrupted save of a workspace-wide record. SAM's own
//! behaviour; the standard interrupted-save behaviour was not compared. Each record is one digest-checked row
//! (`only_row = 1`) saved in one immediate transaction through the same commit step and failure points
//! as the project save (`finish_commit`). When that step does not report success, the stored row's
//! digest says plainly whether the approved record is stored or the old one is unchanged.
use super::{Workspace, error};
use rusqlite::{Connection, OptionalExtension};

/// A workspace-wide record: its table and the name a sentence uses.
#[derive(Clone, Copy, Debug)]
pub(super) struct Record {
    pub(super) table: &'static str,
    pub(super) name: &'static str,
}

pub(super) const EPS: Record = Record { table: "eps_directory", name: "the EPS directory" };
pub(super) const CURRENCIES: Record = Record { table: "currency_dictionary", name: "the currency dictionary" };
pub(super) const ENTERPRISE_CODES: Record = Record { table: "enterprise_code_dictionary", name: "the enterprise code dictionary" };
pub(super) const CPP_TEMPLATES: Record = Record { table: "cpp_templates", name: "the CPP template library" };
pub(super) const FINANCE: Record = Record { table: "finance_dictionary", name: "the funding dictionary" };
pub(super) const CATEGORIES: Record = Record { table: "admin_categories", name: "the Admin Categories" };
pub(super) const ADMIN_PREFERENCES: Record = Record { table: "admin_preferences", name: "the Admin Preferences" };
pub(super) const OBS: Record = Record { table: "enterprise_obs", name: "the OBS" };
pub(super) const TIMESHEETS: Record = Record { table: "timesheet_approvals", name: "the timesheet approvals" };

/// The stored row's digest; `None` when the record was never saved (its table or row is absent).
pub(super) fn stored_digest(connection: &Connection, record: Record) -> Result<Option<String>, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)", [record.table], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(None);
    }
    connection
.query_row(&format!("SELECT sha256 FROM {} WHERE only_row=1", record.table), [], |row| row.get(0))
.optional()
.map_err(error)
}

/// One plain sentence for a commit step that did not report success. `before` and `after` are the
/// stored digests read inside the transaction before and after the write, so `after` is exactly what
/// the commit would store. When the two are equal nothing was written, and the record is unchanged
/// either way.
pub(super) fn record_sentence(
    name: &str, cause: &str, before: Option<&str>, after: Option<&str>, stored: Result<Option<String>, String>,
) -> String {
    if before == after {
        return format!("Nothing to save: {name} already held this version, so nothing was written ({cause}).");
    }
    match stored {
        Ok(digest) if digest.as_deref() == after => format!(
            "Saved: your change to {name} is stored, but the save's confirmation failed ({cause}). Nothing more is needed; do not send the same change again (it would be refused, because the revision moved)."
),
        Ok(digest) if digest.as_deref() == before => format!(
            "Not saved: nothing in {name} changed ({cause}). To try again, review the change again and commit that."
),
        Ok(_) => format!(
            "Not confirmed: the save of {name} did not report success ({cause}), and it now holds a version that is neither the one before the save nor the approved one. Open it again and check it before trying again."
),
        Err(read) => format!(
            "Not confirmed: the save of {name} did not report success ({cause}), and the stored version could not be read back ({read}). Open the workspace again and check it before trying again."
),
    }
}

impl Workspace {
    /// Turns a record commit that did not report success into one plain statement of what is stored.
    pub(super) fn confirmed_record(
        &self, committed: Result<(), String>, record: Record, before: Option<&str>, after: Option<&str>,
) -> Result<(), String> {
        let Err(cause) = committed else { return Ok(()) };
        let stored = stored_digest(&self.connection, record);
        Err(record_sentence(record.name, cause.trim_end_matches('.'), before, after, stored))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_says_saved_only_when_the_stored_digest_is_the_approved_one() {
        let saved = record_sentence("the OBS", "disk full", Some("a"), Some("b"), Ok(Some("b".into())));
        assert!(saved.starts_with("Saved: your change to the OBS is stored"), "{saved}");
        let unchanged = record_sentence("the OBS", "disk full", Some("a"), Some("b"), Ok(Some("a".into())));
        assert!(unchanged.starts_with("Not saved: nothing in the OBS changed (disk full)"), "{unchanged}");
        let never = record_sentence("the OBS", "disk full", None, Some("b"), Ok(None));
        assert!(never.starts_with("Not saved:"), "a record never saved stays absent: {never}");
        let other = record_sentence("the OBS", "disk full", Some("a"), Some("b"), Ok(Some("c".into())));
        assert!(other.starts_with("Not confirmed:") && other.contains("neither the one before the save nor the approved one"), "{other}");
        let unread = record_sentence("the OBS", "disk full", Some("a"), Some("b"), Err("locked".into()));
        assert!(unread.starts_with("Not confirmed:") && unread.contains("could not be read back (locked)"), "{unread}");
        let no_change = record_sentence("the OBS", "disk full", Some("a"), Some("a"), Ok(Some("a".into())));
        assert!(no_change.starts_with("Nothing to save:"), "{no_change}");
    }

    #[test]
    fn stored_digest_reads_absent_tables_and_rows_as_never_saved() {
        let connection = Connection::open_in_memory().unwrap();
        assert_eq!(stored_digest(&connection, OBS).unwrap(), None);
        connection.execute_batch("CREATE TABLE enterprise_obs (only_row INTEGER PRIMARY KEY CHECK (only_row=1), payload TEXT NOT NULL, sha256 TEXT NOT NULL) STRICT;").unwrap();
        assert_eq!(stored_digest(&connection, OBS).unwrap(), None);
        connection.execute("INSERT INTO enterprise_obs VALUES (1, '{}', 'd1')", []).unwrap();
        assert_eq!(stored_digest(&connection, OBS).unwrap().as_deref(), Some("d1"));
    }

    #[test]
    fn a_reported_success_passes_through_unchanged() {
        let db = std::env::temp_dir().join(format!("sam-record-commit-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let workspace = Workspace::create(&db).unwrap();
        // A new workspace already holds the standard 17 currencies as its saved dictionary, so the digest before the write is that one.
        let before = stored_digest(&workspace.connection, CURRENCIES).unwrap();
        assert_eq!(workspace.confirmed_record(Ok(()), CURRENCIES, before.as_deref(), Some("x")), Ok(()));
        let refused = workspace.confirmed_record(Err("Injected fault.".into()), CURRENCIES, before.as_deref(), Some("x")).unwrap_err();
        assert!(refused.starts_with("Not saved: nothing in the currency dictionary changed (Injected fault)"), "{refused}");
        drop(workspace);
        let _ = std::fs::remove_file(&db);
    }
}

/// Fault points on a record save (test-only build: `--features fault-injection`). A failure before
/// COMMIT leaves the stored row byte for byte as before and says "not saved"; a failure after COMMIT
/// leaves the approved row and says "saved". A fresh connection reads the same row.
#[cfg(all(test, feature = "fault-injection"))]
mod fault_tests {
    use super::super::fault::{Mode, arm, disarm};
    use super::*;
    use sam_domain::categories::Change;

    fn stored_row(path: &std::path::Path) -> Option<(String, String)> {
        let connection = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        connection.query_row("SELECT payload, sha256 FROM admin_categories WHERE only_row=1", [], |r| Ok((r.get(0)?, r.get(1)?))).optional().unwrap()
    }

    #[test]
    fn record_save_leaves_exactly_the_old_or_the_approved_row() {
        for (point, lands) in [("sqlite:before-commit", false), ("sqlite:after-commit", true)] {
            let db = std::env::temp_dir().join(format!("sam-record-fault-{}-{}.sqlite", std::process::id(), point.replace(':', "-")));
            let _ = std::fs::remove_file(&db);
            let mut workspace = Workspace::create(&db).unwrap();
            let mut first = workspace.admin_categories().unwrap().dictionary;
            first.baseline_types.push("Fault first".into());
            workspace.apply_admin_categories(Change { expected_revision: 0, dictionary: first }).unwrap();
            let before = stored_row(&db);
            let mut second = workspace.admin_categories().unwrap().dictionary;
            second.baseline_types.push("Fault second".into());
            arm(point, Mode::Error);
            let refused = workspace.apply_admin_categories(Change { expected_revision: 1, dictionary: second }).unwrap_err();
            disarm();
            drop(workspace);
            let after = stored_row(&db);
            let fresh = Workspace::open(&db).unwrap();
            if lands {
                assert!(refused.starts_with("Saved: your change to the Admin Categories is stored"), "{point}: {refused}");
                assert_eq!(fresh.admin_categories().unwrap().revision, 2, "{point}");
                assert_ne!(after, before);
            } else {
                assert!(refused.starts_with("Not saved: nothing in the Admin Categories changed"), "{point}: {refused}");
                assert_eq!(after, before, "{point}: the stored row is byte for byte the row before the save");
                assert_eq!(fresh.admin_categories().unwrap().revision, 1, "{point}");
            }
            drop(fresh);
            let _ = std::fs::remove_file(&db);
        }
    }
}
