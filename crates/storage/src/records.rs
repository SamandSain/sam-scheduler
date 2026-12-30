//! A workspace is its database (r34, audit findings 1, 2 and 9). The records of the 0.4 features (Schedule Health's
//! deliberate marks, saved Time Impact and Window Analyses, submission records with the copy of each submitted schedule,
//! the pack settings) live in this workspace's own database, one row per record, so a backup, a copy or a restore
//! carries them and two workspace files never share them. Also here: the workspace's permanent random ID, which names
//! its backups and tells its own backups from another workspace's, and a small notes table (`workspace_meta`).
//!
//! The rules that decide a write (what a name may be, how large a body is, when a write is stale) are not here: the
//! caller decides inside the one transaction `record_change` opens, so a read, the decision and the write cannot be
//! separated by another writer.
use super::{RECORDS_SCHEMA, Workspace, error};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sam_domain::sha256;
use std::path::Path;

/// The SQL of schema 7: the records, and the notes about the workspace itself.
pub(crate) const RECORDS_SQL: &str = "\
CREATE TABLE IF NOT EXISTS workspace_meta(key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) STRICT; \
CREATE TABLE IF NOT EXISTS records(\
 project TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision > 0), \
 updated_by TEXT NOT NULL, updated_at TEXT NOT NULL, body TEXT NOT NULL, attachment BLOB, \
 PRIMARY KEY(project, kind, name)) STRICT;";

/// The meta key of the workspace's permanent ID.
pub const META_WORKSPACE_ID: &str = "workspace_id";
/// The meta key that says the records of projects renamed by an older SAM were given their project's new ID.
pub const META_RENAMED_RECORDS: &str = "renamed_records_followed";
/// The meta key that says the old side folders were brought in (its value is the plain-words note of what was done).
pub const META_SIDE_FOLDERS: &str = "side_folders_imported";

/// One stored record.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordRow {
    pub project: String,
    pub kind: String,
    pub name: String,
    pub revision: i64,
    pub updated_by: String,
    pub updated_at: String,
    /// The JSON text of the body.
    pub body: String,
    /// The size of the attached file, 0 when there is none.
    pub attachment_bytes: u64,
    /// The attached file; filled by `record_read`, never by `records_list`.
    pub attachment: Option<Vec<u8>>,
}

/// What is stored now for a record about to be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordMeta {
    pub revision: i64,
    pub updated_by: String,
    pub updated_at: String,
}

/// The new row of a write.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordNew {
    pub revision: i64,
    pub updated_by: String,
    pub updated_at: String,
    pub body: String,
    pub attachment: Option<Vec<u8>>,
}

/// What the caller decided, given what is stored now.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordDecision {
    Put(RecordNew),
    Delete,
}

/// How many records a workspace holds and a digest of all of them (keys, revisions, bodies and attached files).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordsFingerprint {
    pub count: u64,
    pub digest: String,
}

fn has_table(connection: &Connection, table: &str) -> Result<bool, String> {
    connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)", [table], |r| r.get(0))
.map_err(error)
}

fn meta_get_in(connection: &Connection, key: &str) -> Result<Option<String>, String> {
    if !has_table(connection, "workspace_meta")? {
        return Ok(None);
    }
    connection.query_row("SELECT value FROM workspace_meta WHERE key=?1", [key], |r| r.get(0)).optional().map_err(error)
}

fn row_of(r: &rusqlite::Row<'_>, with_attachment: bool) -> rusqlite::Result<RecordRow> {
    let (attachment, size): (Option<Vec<u8>>, Option<i64>) = if with_attachment {
        let bytes: Option<Vec<u8>> = r.get(7)?;
        let size = bytes.as_ref().map(|b| b.len() as i64);
        (bytes, size)
    } else {
        (None, r.get(7)?)
    };
    Ok(RecordRow {
        project: r.get(0)?,
        kind: r.get(1)?,
        name: r.get(2)?,
        revision: r.get(3)?,
        updated_by: r.get(4)?,
        updated_at: r.get(5)?,
        body: r.get(6)?,
        attachment_bytes: size.unwrap_or(0).max(0) as u64,
        attachment,
    })
}

/// The fingerprint of the records in a connection (zero records when the workspace has no records table yet).
fn fingerprint_in(connection: &Connection) -> Result<RecordsFingerprint, String> {
    if !has_table(connection, "records")? {
        return Ok(RecordsFingerprint { count: 0, digest: sha256(b"") });
    }
    let mut statement = connection
.prepare("SELECT project, kind, name, revision, body, attachment FROM records ORDER BY project, kind, name")
.map_err(error)?;
    let mut rows = statement.query([]).map_err(error)?;
    let (mut count, mut text) = (0u64, String::new());
    while let Some(r) = rows.next().map_err(error)? {
        let attachment: Option<Vec<u8>> = r.get(5).map_err(error)?;
        let attachment_digest = attachment.as_deref().map_or_else(String::new, sha256);
        let (project, kind, name, revision, body): (String, String, String, i64, String) =
            (r.get(0).map_err(error)?, r.get(1).map_err(error)?, r.get(2).map_err(error)?, r.get(3).map_err(error)?, r.get(4).map_err(error)?);
        text.push_str(&format!("{}|{}|{}|{revision}|{}|{attachment_digest}\n", project.len(), kind, name.len(), sha256(body.as_bytes())));
        text.push_str(&project);
        text.push_str(&name);
        text.push('\n');
        count += 1;
    }
    Ok(RecordsFingerprint { count, digest: sha256(text.as_bytes()) })
}

/// The records of a project follow its new ID: the marks, submissions and pack settings are kept under it, and the marks and
/// submissions name it inside as well (their readers leave out a record that names another project). A record the new ID already
/// has stays as it is.
pub(crate) fn follow_project(connection: &Connection, old: &str, new: &str) -> Result<usize, String> {
    if !has_table(connection, "records")? {
        return Ok(0);
    }
    connection
.execute(
            "UPDATE OR IGNORE records SET project=?2, body=CASE kind WHEN 'health-marks' THEN json_set(body,'$.project',?2) \
             WHEN 'submission' THEN json_set(body,'$.project_id',?2) ELSE body END WHERE project=?1",
            params![old, new],
)
.map_err(error)
}

fn new_workspace_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "SAM could not make a secure random workspace ID.".to_owned())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Open a finished database file (a backup) to read it, writing nothing beside it: read only and immutable, so SQLite
/// makes no -wal, -shm or -journal file even for a backup an older SAM left in write-ahead journal mode.
fn open_finished_file(path: &Path) -> rusqlite::Result<Connection> {
    // A relative path (a backup folder given as `bk`) must be made absolute first: `file:/bk/...` would name the root of
    // the current drive, the file would not open and its ID would read as missing.
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut text = absolute.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_owned(); // the extended-length prefix is not part of a file URI
    }
    if !text.starts_with('/') {
        text.insert(0, '/'); // file:/D:/... on Windows
    }
    let mut uri = String::from("file:");
    for c in text.chars() {
        match c {
            '%' => uri.push_str("%25"),
            ' ' => uri.push_str("%20"),
            '?' => uri.push_str("%3f"),
            '#' => uri.push_str("%23"),
            other => uri.push(other),
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    Connection::open_with_flags(uri, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI)
}

/// The ID a backup file carries, read without changing the file; none when it was made before workspaces had IDs or the
/// file cannot be read as a workspace.
pub fn workspace_id_of_file(path: &Path) -> Option<String> {
    let connection = open_finished_file(path).ok()?;
    meta_get_in(&connection, META_WORKSPACE_ID).ok().flatten()
}

impl Workspace {
    /// Open for the small, frequent reads and writes of records (marks, saved analyses, submissions) without the whole
    /// file's integrity check a normal open runs; every other rule of `open` stays (application ID, schema range).
    pub fn open_for_records(path: &Path) -> Result<Self, String> {
        Self::open_mode_with(path, false, true)
    }

    fn records_transaction(&self) -> Result<Transaction<'_>, String> {
        let tx = Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate).map_err(error)?;
        Self::ensure_schema_in(&tx, RECORDS_SCHEMA)?;
        Ok(tx)
    }

    /// Until 0.5.3 a new Project ID left the project's records under the old one. Once a workspace, they are given the ID the
    /// project has now, unless another project uses the old ID again. Returns how many moved.
    pub fn bring_records_of_renamed_projects(&self) -> Result<usize, String> {
        if meta_get_in(&self.connection, META_RENAMED_RECORDS)?.is_some() || !has_table(&self.connection, "records")? || !has_table(&self.connection, "project_id_changes")? {
            return Ok(0);
        }
        let tx = self.records_transaction()?;
        let renamed: Vec<(String, String)> = tx
.prepare("SELECT former_id, project_id FROM project_id_changes WHERE former_id NOT IN (SELECT project_id FROM projects) ORDER BY revision DESC")
.and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
.map_err(error)?;
        let mut moved = 0;
        for (old, new) in renamed {
            moved += follow_project(&tx, &old, &new)?;
        }
        tx.execute("INSERT OR IGNORE INTO workspace_meta(key,value) VALUES (?1,?2)", params![META_RENAMED_RECORDS, moved.to_string()]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(moved)
    }

    /// The IDs a project had before (none when it was never given a new one).
    pub fn former_project_ids(&self, project: &str) -> Result<Vec<String>, String> {
        if !has_table(&self.connection, "project_id_changes")? {
            return Ok(vec![]);
        }
        let mut statement = self.connection.prepare("SELECT DISTINCT former_id FROM project_id_changes WHERE project_id=?1").map_err(error)?;
        let rows = statement.query_map([project], |r| r.get(0)).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    /// A note about the workspace itself; none when it has never been written.
    pub fn meta_get(&self, key: &str) -> Result<Option<String>, String> {
        meta_get_in(&self.connection, key)
    }

    /// Write a note about the workspace itself.
    pub fn meta_set(&self, key: &str, value: &str) -> Result<(), String> {
        let tx = self.records_transaction()?;
        tx.execute("INSERT INTO workspace_meta(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value]).map_err(error)?;
        tx.commit().map_err(error)
    }

    /// The workspace's permanent random ID; made the first time it is asked for and never changed after. A backup made
    /// by `backup` carries it, so a restored copy is the same workspace.
    pub fn workspace_id(&self) -> Result<String, String> {
        if let Some(id) = meta_get_in(&self.connection, META_WORKSPACE_ID)? {
            return Ok(id);
        }
        let tx = self.records_transaction()?;
        tx.execute("INSERT OR IGNORE INTO workspace_meta(key,value) VALUES (?1,?2)", params![META_WORKSPACE_ID, new_workspace_id()?]).map_err(error)?;
        let id: String = tx.query_row("SELECT value FROM workspace_meta WHERE key=?1", [META_WORKSPACE_ID], |r| r.get(0)).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(id)
    }

    /// Give this workspace a new permanent ID, for a copy that lives on as a workspace of its own (a backup that is kept
    /// and opened as a separate workspace, a duplicate made for another person). Without it the copy and the original share
    /// an ID and one would rotate away the other's backups. A workspace with no ID yet is left alone: it makes its own
    /// random ID the first time one is needed, so nothing is written (and its schema is not raised). Never call this on a
    /// workspace that continues in place (a restore over itself keeps its ID). Returns whether an ID was replaced.
    pub fn give_new_identity(&self) -> Result<bool, String> {
        if meta_get_in(&self.connection, META_WORKSPACE_ID)?.is_none() {
            return Ok(false);
        }
        self.meta_set(META_WORKSPACE_ID, &new_workspace_id()?)?;
        Ok(true)
    }

    /// A verified copy of the whole workspace to a new file that is a workspace of its own: `backup`, then a new ID in the
    /// copy. The original is not changed.
    pub fn copy_to_new_workspace(&self, path: &Path) -> Result<(), String> {
        self.backup(path)?;
        let copy = Workspace::open(path).map_err(|e| format!("The copy was made at {} but could not be opened to give it its own ID: {e}", path.display()))?;
        copy.give_new_identity().map(|_| ())
    }

    /// The ID if the workspace already has one; never writes (a read only workspace and an older one give none).
    pub fn workspace_id_if_any(&self) -> Result<Option<String>, String> {
        meta_get_in(&self.connection, META_WORKSPACE_ID)
    }

    /// The records of one kind of a project (or of the whole workspace: project `""`), by name, without their attached files.
    pub fn records_list(&self, project: &str, kind: &str) -> Result<Vec<RecordRow>, String> {
        if !has_table(&self.connection, "records")? {
            return Ok(vec![]);
        }
        let mut statement = self
.connection
.prepare("SELECT project, kind, name, revision, updated_by, updated_at, body, length(attachment) FROM records WHERE project=?1 AND kind=?2 ORDER BY name")
.map_err(error)?;
        let rows = statement.query_map(params![project, kind], |r| row_of(r, false)).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    /// One record with its attached file; none when there is not one.
    pub fn record_read(&self, project: &str, kind: &str, name: &str) -> Result<Option<RecordRow>, String> {
        if !has_table(&self.connection, "records")? {
            return Ok(None);
        }
        self.connection
.query_row(
                "SELECT project, kind, name, revision, updated_by, updated_at, body, attachment FROM records WHERE project=?1 AND kind=?2 AND name=?3",
                params![project, kind, name],
                |r| row_of(r, true),
)
.optional()
.map_err(error)
    }

    /// How many records of any kind a project (or `""`, the whole workspace) holds.
    pub fn records_count(&self, project: &str) -> Result<u64, String> {
        if !has_table(&self.connection, "records")? {
            return Ok(0);
        }
        let n: i64 = self.connection.query_row("SELECT count(*) FROM records WHERE project=?1", [project], |r| r.get(0)).map_err(error)?;
        Ok(n.max(0) as u64)
    }

    /// Change one record in one transaction. `decide` is given what is stored now (none when there is no such record) and
    /// returns the new row or a delete, or refuses in plain words; nothing is written when it refuses. Returns the row
    /// as stored (none after a delete).
    pub fn record_change(
        &self, project: &str, kind: &str, name: &str, decide: impl FnOnce(Option<&RecordMeta>) -> Result<RecordDecision, String>,
) -> Result<Option<RecordRow>, String> {
        let tx = self.records_transaction()?;
        let current: Option<RecordMeta> = tx
.query_row(
                "SELECT revision, updated_by, updated_at FROM records WHERE project=?1 AND kind=?2 AND name=?3",
                params![project, kind, name],
                |r| Ok(RecordMeta { revision: r.get(0)?, updated_by: r.get(1)?, updated_at: r.get(2)? }),
)
.optional()
.map_err(error)?;
        let stored = match decide(current.as_ref())? {
            RecordDecision::Put(new) => {
                tx.execute(
                    "INSERT INTO records(project,kind,name,revision,updated_by,updated_at,body,attachment) VALUES (?1,?2,?3,?4,?5,?6,?7,?8) \
                     ON CONFLICT(project,kind,name) DO UPDATE SET revision=excluded.revision, updated_by=excluded.updated_by, \
                     updated_at=excluded.updated_at, body=excluded.body, attachment=excluded.attachment",
                    params![project, kind, name, new.revision, new.updated_by, new.updated_at, new.body, new.attachment],
)
.map_err(error)?;
                Some(RecordRow {
                    project: project.to_owned(),
                    kind: kind.to_owned(),
                    name: name.to_owned(),
                    revision: new.revision,
                    updated_by: new.updated_by,
                    updated_at: new.updated_at,
                    body: new.body,
                    attachment_bytes: new.attachment.as_ref().map_or(0, |a| a.len() as u64),
                    attachment: None,
                })
            }
            RecordDecision::Delete => {
                tx.execute("DELETE FROM records WHERE project=?1 AND kind=?2 AND name=?3", params![project, kind, name]).map_err(error)?;
                None
            }
        };
        tx.commit().map_err(error)?;
        Ok(stored)
    }

    /// Bring a project's records from a backup into this workspace: each one the backup holds that this workspace does not
    /// already hold under the same kind and name. A record already here is never replaced. Returns how many were brought in.
    /// Used by "restore one project from a backup", so a restored project comes back with its marks, submissions and settings.
    pub fn restore_records_of(&self, backup: &Path, project: &str) -> Result<usize, String> {
        let source = open_finished_file(backup).map_err(error)?;
        if !has_table(&source, "records")? {
            return Ok(0);
        }
        let mut statement = source
.prepare("SELECT project, kind, name, revision, updated_by, updated_at, body, attachment FROM records WHERE project=?1")
.map_err(error)?;
        let rows = statement.query_map([project], |r| row_of(r, true)).map_err(error)?.collect::<Result<Vec<_>, _>>().map_err(error)?;
        if rows.is_empty() {
            return Ok(0);
        }
        let tx = self.records_transaction()?;
        let mut brought = 0;
        for r in rows {
            brought += tx
.execute(
                    "INSERT OR IGNORE INTO records(project,kind,name,revision,updated_by,updated_at,body,attachment) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![r.project, r.kind, r.name, r.revision, r.updated_by, r.updated_at, r.body, r.attachment],
)
.map_err(error)?;
        }
        tx.commit().map_err(error)?;
        Ok(brought)
    }

    /// The count and digest of every record of this workspace.
    pub fn records_fingerprint(&self) -> Result<RecordsFingerprint, String> {
        fingerprint_in(&self.connection)
    }

    /// The count and digest of every record of a database file (a backup), read without changing it.
    pub fn records_fingerprint_of_file(path: &Path) -> Result<RecordsFingerprint, String> {
        let connection = open_finished_file(path).map_err(error)?;
        fingerprint_in(&connection)
    }

    /// Compare the records of a finished backup with this workspace's. Part of "Backup verified".
    pub(crate) fn verify_records_copied(&self, destination: &Connection) -> Result<(), String> {
        let source = fingerprint_in(&self.connection)?;
        let copy = fingerprint_in(destination)?;
        if source != copy {
            return Err(format!(
                "Backup check failed: the workspace holds {} saved records (submissions, analyses, marks and settings) and the backup holds {}, or their content differs. The backup is not complete; choose a new file name and try again.",
                source.count, copy.count
));
        }
        Ok(())
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sam-identity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A copy SAM makes as a workspace of its own gets a new ID and leaves the original's alone; a plain backup (the same
    /// workspace continuing, as a restore in place is) keeps the ID.
    #[test]
    fn a_copy_gets_its_own_id_and_a_backup_keeps_it() {
        let d = dir("copy");
        let original = Workspace::create(&d.join("a.sam")).unwrap();
        let id = original.workspace_id().unwrap();
        original.backup(&d.join("same.sam")).unwrap();
        assert_eq!(workspace_id_of_file(&d.join("same.sam")), Some(id.clone()));
        original.copy_to_new_workspace(&d.join("other.sam")).unwrap();
        let other = workspace_id_of_file(&d.join("other.sam")).unwrap();
        assert_ne!(other, id);
        assert_eq!(original.workspace_id().unwrap(), id);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A workspace with no ID yet is not written by `give_new_identity` (its schema stays), and the first record written on
    /// a schema 1 workspace works: the write raises the schema itself.
    #[test]
    fn the_first_record_on_a_schema_1_workspace_raises_the_schema_by_itself() {
        let d = dir("first-record");
        let ws = Workspace::create(&d.join("a.sam")).unwrap();
        assert_eq!(ws.schema_status().unwrap().version, 1);
        assert!(!ws.give_new_identity().unwrap());
        assert_eq!(ws.schema_status().unwrap().version, 1);
        ws.record_change("", "note", "first", |_| Ok(RecordDecision::Put(RecordNew { revision: 1, updated_by: "t".into(), updated_at: "2027-01-01".into(), body: "{}".into(), attachment: None }))).unwrap();
        assert_eq!(ws.schema_status().unwrap().version, RECORDS_SCHEMA);
        assert_eq!(ws.records_count("").unwrap(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
