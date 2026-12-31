//! Read-only snapshots of a standalone SQLite file.

use crate::connection_settings::Settings;
use rusqlite::{
    Connection, OpenFlags, Transaction, TransactionBehavior, config::DbConfig, types::ValueRef,
};
pub use crate::compat_source::{ReadScope, Snapshot, Table};
use crate::compat_source::{CellEncoding, MAX_VALUE_BYTES, Mapping, SIGNATURE, count_cell, count_hex_cell, COUNTED, counted_sql, mappings, mappings_for, project_of};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
    time::Duration,
};

const PROFILE: &str = "compat-professional-22.12-sqlite-columns";
/// CREATE TABLE statements for the core mapped tables with only their required columns. Contract
/// tests use it to build a small standard-shaped file the provider accepts. Nothing in SAM runs it.
#[doc(hidden)]
pub fn minimal_core_schema_sql() -> String {
    mappings()
.filter(|mapping| !mapping.required.is_empty())
.map(|mapping| {
            let columns = mapping.required.split_whitespace().collect::<Vec<_>>().join(",");
            format!("CREATE TABLE {} ({columns},delete_date,delete_session_id);", mapping.name)
        })
.collect::<Vec<_>>()
.join("
")
}

/// Each call uses a single read transaction. This supports copies, live rollback journals and WAL
/// files. A WAL file's -shm index is opened read-only (SQLite's readonly_shm), so the database
/// and both sidecars are left byte-for-byte unchanged. SQLite would create a missing -shm (and a
/// missing -wal) beside the file, so a WAL-mode file without its -shm is read from a private
/// temporary copy of the database and its -wal instead; nothing is created beside the expected result file.
/// (An exclusive locking mode is not used: it needs a write lock, which a read-only handle cannot
pub fn read(path: &Path, settings: &Settings, scope: ReadScope) -> Result<Snapshot, String> {
    if !path.is_file() {
        return Err("Choose an existing enterprise SQLite file".into());
    }
    let mut header = [0; 20];
    File::open(path)
.and_then(|mut file| file.read_exact(&mut header))
.map_err(|error| format!("Unable to read the enterprise SQLite header: {error}"))?;
    if &header[..16] != b"SQLite format 3\0" {
        return Err("The selected file has no SQLite header".into());
    }
    // Header bytes 18 and 19 (file format write and read versions) are 2 in WAL mode.
    let wal_mode = header[18] == 2 || header[19] == 2;
    if wal_mode && !sidecar(path, "-shm").exists() {
        let copy = PrivateCopy::of(path)?;
        let connection = Connection::open_with_flags(&copy.database, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(db_error)?;
        return read_from(connection, settings, scope);
    }
    // Deliberately omit SQLITE_OPEN_CREATE. The URI is built here with every path byte outside
    // a small safe set percent-encoded, so no part of the chosen path can add URI parameters.
    let connection = Connection::open_with_flags(
        read_only_uri(path)?,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
)
.map_err(db_error)?;
    read_from(connection, settings, scope)
}

fn sidecar(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// A WAL-mode database and its -wal copied into a new private folder, removed when dropped.
struct PrivateCopy {
    folder: std::path::PathBuf,
    database: std::path::PathBuf,
}
impl PrivateCopy {
    fn of(path: &Path) -> Result<Self, String> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let folder = std::env::temp_dir().join(format!("sam-compat-sqlite-read-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&folder).map_err(|error| format!("Unable to make a private copy of the enterprise SQLite file: {error}"))?;
        let copy = Self { database: folder.join("compat.sqlite"), folder };
        let failed = |error: std::io::Error| format!("Unable to make a private copy of the enterprise SQLite file: {error}");
        std::fs::copy(path, &copy.database).map_err(failed)?;
        let wal = sidecar(path, "-wal");
        if wal.exists() {
            std::fs::copy(&wal, sidecar(&copy.database, "-wal")).map_err(failed)?;
        }
        Ok(copy)
    }
}
impl Drop for PrivateCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn read_from(mut connection: Connection, settings: &Settings, scope: ReadScope) -> Result<Snapshot, String> {
    connection
.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
.map_err(db_error)?;
    let seconds = settings
.read_timeout_seconds
.map_or(5, std::num::NonZeroU32::get);
    if seconds > i32::MAX as u32 / 1000 {
        return Err("Enterprise SQLite read timeout exceeds SQLite's millisecond range".into());
    }
    connection
.busy_timeout(Duration::from_secs(u64::from(seconds)))
.map_err(db_error)?;
    connection.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;",
).map_err(db_error)?;
    let transaction = connection
.transaction_with_behavior(TransactionBehavior::Deferred)
.map_err(db_error)?;
    let snapshot = read_snapshot(&transaction, scope)?;
    transaction.rollback().map_err(db_error)?;
    Ok(snapshot)
}

/// `file:` URI for a read-only open with a read-only WAL index. The path is made absolute and every
/// byte except ASCII letters, digits, `-._~/` and a drive colon is percent-encoded.
fn read_only_uri(path: &Path) -> Result<String, String> {
    let absolute = std::path::absolute(path).map_err(|error| format!("Unable to resolve the enterprise SQLite path: {error}"))?;
    let text = absolute.to_str().ok_or("The enterprise SQLite path is not valid Unicode")?.replace('\\', "/");
    let drive = text.as_bytes().get(1) == Some(&b':') && text.as_bytes()[0].is_ascii_alphabetic();
    let mut encoded = String::with_capacity(text.len() + 16);
    for (index, byte) in text.bytes().enumerate() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) || (drive && index == 1) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    // An absolute path starts with "/" (Unix, or "//server/share") or a drive ("D:/"); either way
    // the authority stays empty.
    let slash = if encoded.starts_with('/') { "" } else { "/" };
    Ok(format!("file://{slash}{encoded}?mode=ro&readonly_shm=1"))
}

fn db_error(error: rusqlite::Error) -> String {
    format!("Enterprise SQLite read failed: {error}")
}

fn column_list(tx: &Transaction<'_>, name: &str) -> Result<BTreeSet<String>, String> {
    let mut statement = tx
.prepare("SELECT lower(name) FROM pragma_table_xinfo(?1, 'main') WHERE hidden=0")
.map_err(db_error)?;
    statement
.query_map([name], |row| row.get(0))
.map_err(db_error)?
.collect::<Result<_, _>>()
.map_err(db_error)
}

fn read_snapshot(tx: &Transaction<'_>, scope: ReadScope) -> Result<Snapshot, String> {
    let mut statement = tx.prepare(
        "SELECT upper(name), type FROM pragma_table_list WHERE schema='main' AND lower(name) NOT GLOB 'sqlite_*'",
).map_err(db_error)?;
    let inventory = statement
.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
.map_err(db_error)?
.collect::<Result<BTreeMap<_, _>, _>>()
.map_err(db_error)?;
    let mut columns = BTreeMap::new();
    for &(name, required) in SIGNATURE {
        validate_columns(tx, &inventory, name, required, &mut columns)?;
    }
    for mapping in mappings_for(scope) {
        validate_columns(tx, &inventory, mapping.name, mapping.required, &mut columns)?;
        if let Some(scope) = mapping.business() {
            for &(name, _) in scope.dependencies() {
                if !columns.contains_key(name) {
                    validate_columns(tx, &inventory, name, "", &mut columns)?;
                }
            }
        }
    }
    let supported = |mapping: &Mapping| {
        mapping.scope_columns_available(|table, fields| {
            columns.get(table).is_some_and(|available| {
                fields.split_whitespace().all(|field| available.contains(field))
            })
        })
    };
    let description =
        serde_json::to_vec(&(&inventory, &columns)).map_err(|error| error.to_string())?;
    let mut snapshot = Snapshot {
        schema_profile: PROFILE,
        schema_sha256: sam_domain::sha256(&description),
        unmapped_tables: inventory
.keys()
.filter(|name| {
                !mappings_for(scope).any(|mapping| {
                    mapping.name == name.as_str() && supported(mapping)
                })
            })
.cloned()
.collect(),
        unread_columns: BTreeMap::new(),
        tables: vec![],
        read_note: None,
    };
    let mut remaining = MAX_VALUE_BYTES;
    for mapping in mappings_for(scope) {
        if !supported(mapping) {
            continue;
        }
        let available = &columns[mapping.name];
        let fields = mapping.source_fields(available, scope);
        let unread: Vec<_> = available
.iter()
.filter(|col| !fields.contains(col))
.cloned()
.collect();
        if !unread.is_empty() {
            snapshot.unread_columns.insert(mapping.name, unread);
        }
        if !mapping.reads(scope) {
            continue;
        }
        let mut table = Table::new(mapping.name, fields);
        read_rows(tx, mapping, scope, &mut remaining, &mut table)?;
        snapshot.tables.push(table);
    }
    if matches!(scope, ReadScope::Catalog) {
        for (name, fields) in COUNTED {
            let sql = counted_sql(name, |table| format!("main.{table}"), |column| format!("CAST({column} AS TEXT)"), |table| if columns.get(table).is_some_and(|c| c.contains("delete_session_id")) { "delete_session_id IS NULL" } else { "1=1" });
            let mut table = Table::new(name, fields.iter().map(|f| (*f).to_owned()).collect());
            let mut statement = tx.prepare(&sql).map_err(db_error)?;
            table.rows = statement.query_map([], |row| Ok(vec![row.get(0)?, row.get(1)?])).map_err(db_error)?.collect::<Result<_, _>>().map_err(db_error)?;
            snapshot.tables.push(table);
        }
    }
    Ok(snapshot)
}

fn validate_columns(
    tx: &Transaction<'_>,
    inventory: &BTreeMap<String, String>,
    name: &'static str,
    required: &str,
    columns: &mut BTreeMap<&'static str, BTreeSet<String>>,
) -> Result<(), String> {
    let absent = |field| format!("Unsupported enterprise SQLite schema: missing {field}");
    if inventory.get(name).is_none_or(|kind| kind != "table") {
        return if required.is_empty() {
            Ok(())
        } else {
            Err(absent(name))
        };
    }
    let available = column_list(tx, name)?;
    if let Some(field) = required
.split_whitespace()
.find(|column| !available.contains(*column))
    {
        return Err(absent(&format!("{name}.{field}")));
    }
    columns.insert(name, available);
    Ok(())
}

fn read_rows(
    tx: &Transaction<'_>,
    mapping: &Mapping,
    scope: ReadScope,
    remaining: &mut usize,
    table: &mut Table,
) -> Result<(), String> {
    let project_id = project_of(scope);
    // A file is written of text: what is no text is kept as its bytes, and left out there.
    let as_bytes = mapping.business().is_some() || matches!(scope, ReadScope::File(_));
    const CALENDAR_FILTER: &str = "clndr_id IN (
            WITH RECURSIVE wanted(id) AS (
                SELECT clndr_id FROM main.CALENDAR WHERE proj_id IS NULL OR proj_id=?1
                UNION SELECT clndr_id FROM main.PROJECT WHERE proj_id=?1
                UNION SELECT clndr_id FROM main.TASK WHERE proj_id=?1
                UNION SELECT clndr_id FROM main.RSRC WHERE clndr_id IS NOT NULL
                UNION SELECT c.base_clndr_id FROM main.CALENDAR c JOIN wanted w ON c.clndr_id=w.id
                    WHERE c.base_clndr_id IS NOT NULL
) SELECT id FROM wanted)";
    let filter = mapping.filter(project_id, "?1", |name| format!("main.{name}"), CALENDAR_FILTER);
    // Source column names discovered in metadata are always quoted as identifiers.
    let quoted_fields = table.fields.iter()
.map(|field| format!("\"{}\"", field.replace('"', "\"\"")))
.collect::<Vec<_>>().join(",");
    let mut statement = tx
.prepare(&format!(
            "SELECT {quoted_fields} FROM main.{} AS compat_row WHERE {filter} ORDER BY {}",
            mapping.name,
            mapping
.order
.split_whitespace()
.collect::<Vec<_>>()
.join(","),
))
.map_err(|error| format!("{}: {}", mapping.name, db_error(error)))?;
    let mut rows = if let Some(id) = mapping.project_parameter(project_id) {
        statement.query([id]).map_err(db_error)?
    } else {
        statement.query([]).map_err(db_error)?
    };
    let business = mapping.business().is_some();
    let budget_error = "Enterprise SQLite snapshot exceeds the 64 MiB value budget";
    while let Some(row) = rows.next().map_err(db_error)? {
        let mut cells = Vec::with_capacity(table.fields.len());
        for i in 0..table.fields.len() {
            let field = &table.fields[i];
            let value = match row.get_ref(i).map_err(db_error)? {
                ValueRef::Null => None,
                ValueRef::Integer(value) => Some(value.to_string()),
                ValueRef::Real(value) if value.is_finite() => Some(value.to_string()),
                ValueRef::Real(value) if business => Some(value.to_string()),
                // Notes and the like are text in a column of bytes.
                ValueRef::Blob(bytes) if !business && std::str::from_utf8(bytes).is_ok() => Some(read_text(bytes, mapping.name, field, *remaining)?),
                ValueRef::Blob(bytes) if as_bytes => {
                    let encoded = table.encode(i, bytes, CellEncoding::Binary, *remaining).ok_or(budget_error)?;
                    count_hex_cell(remaining);
                    Some(encoded)
                }
                ValueRef::Text(bytes) if as_bytes && std::str::from_utf8(bytes).is_err() => {
                    let encoded = table.encode(i, bytes, CellEncoding::SqliteNonUtf8Text, *remaining).ok_or(budget_error)?;
                    count_hex_cell(remaining);
                    Some(encoded)
                }
                ValueRef::Text(bytes) => Some(read_text(bytes, mapping.name, field, *remaining)?),
                _ => {
                    return Err(format!(
                        "{}.{field}: unsupported SQLite storage type",
                        mapping.name
));
                }
            };
            count_cell(&value, remaining).ok_or(budget_error)?;
            cells.push(value);
        }
        table.rows.push(cells);
    }
    Ok(())
}

fn read_text(bytes: &[u8], table: &str, field: &str, remaining: usize) -> Result<String, String> {
    if bytes.len() > remaining {
        return Err("Enterprise SQLite snapshot exceeds the 64 MiB value budget".into());
    }
    std::str::from_utf8(bytes)
.map(str::to_owned)
.map_err(|_| format!("{table}.{field}: unsupported SQLite text encoding"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat_source::MAPPINGS;
    use std::{fs, path::PathBuf};

    fn fixture(name: &str) -> (PathBuf, Connection) {
        let path =
            std::env::temp_dir().join(format!("sam-compat-db-{name}-{}.sqlite", std::process::id()));
        let handle = File::create_new(&path).unwrap();
        drop(handle);
        (path.clone(), Connection::open(&path).unwrap())
    }

    fn schema(connection: &Connection) {
        connection
.execute_batch(
                "CREATE TABLE NEXTKEY(key_name, key_seq_num);
             CREATE TABLE SETTINGS(namespace, setting_name, setting_value);
             CREATE TABLE PRIVATE_TABLE(private_value);
             INSERT INTO PRIVATE_TABLE VALUES ('not read');",
)
.unwrap();
        for mapping in MAPPINGS
.iter()
.filter(|mapping| !mapping.required.is_empty())
        {
            let columns = mapping
.required
.split_whitespace()
.collect::<Vec<_>>()
.join(",");
            connection
.execute_batch(&format!(
                    "CREATE TABLE {} ({columns},delete_date,delete_session_id);",
                    mapping.name,
))
.unwrap();
        }
    }

    #[test]
    fn postgres_or_other_sqlite_shapes_and_missing_files_are_refused() {
        let (path, connection) = fixture("foreign");
        connection
.execute_batch("CREATE TABLE fake(proj_id); CREATE VIEW PROJECT AS SELECT * FROM fake;")
.unwrap();
        drop(connection);
        let before = fs::read(&path).unwrap();
        let error = read(&path, &Settings::default(), ReadScope::Inspect)
.err()
.unwrap();
        assert!(error.contains("Unsupported enterprise SQLite schema"));
        assert_eq!(before, fs::read(&path).unwrap());
        fs::remove_file(&path).unwrap();
        assert!(read(&path, &Settings::default(), ReadScope::Inspect).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn snapshot_scopes_rows_and_preserves_source_bytes() {
        let (path, connection) = fixture("scoped");
        schema(&connection);
        connection.execute_batch(
            "INSERT INTO PROJECT (proj_id,proj_short_name,project_flag) VALUES (1,'JOB','Y'),(2,'PEER','Y');
             INSERT INTO TASK (proj_id,task_id,task_code) VALUES (1,31,'A'),(2,32,'B'),(2,33,'C');
             INSERT INTO TASKPRED (proj_id,pred_proj_id,task_pred_id,pred_task_id,task_id) VALUES (1,2,9,32,31);
             INSERT INTO UDFVALUE (udf_type_id,fk_id,proj_id,udf_text,udf_number) VALUES (5,31,1,'line'||char(10)||'two',12.125);",
).unwrap();
        drop(connection);
        let original = fs::read(&path).unwrap();
        let settings = Settings::default();
        let inspection = read(&path, &settings, ReadScope::Inspect).unwrap();
        assert!(inspection.tables.is_empty());
        assert!(
            inspection
.unmapped_tables
.iter()
.any(|table| table == "PRIVATE_TABLE")
);
        let catalog = read(&path, &settings, ReadScope::Catalog).unwrap();
        assert_eq!(
            catalog.tables.iter().map(|t| t.name).collect::<Vec<_>>(),
            ["PROJECT", "PROJWBS", "TASKCOUNT", "TASKTIES"]
);
        // The list says how many activities each project has, and which projects a relationship ties to each other.
        let counted = |name: &str| {
            let table = catalog.tables.iter().find(|table| table.name == name).unwrap();
            let mut rows: Vec<Vec<String>> = table.rows.iter().map(|row| row.iter().map(|cell| cell.clone().unwrap_or_default()).collect()).collect();
            rows.sort();
            rows
        };
        assert_eq!(counted("TASKCOUNT"), [["1", "1"], ["2", "2"]]);
        assert_eq!(counted("TASKTIES"), [["1", "2"]]);
        let snapshot = read(&path, &settings, ReadScope::Project(1)).unwrap();
        assert_eq!(snapshot.schema_sha256, inspection.schema_sha256);
        let tasks = snapshot
.tables
.iter()
.find(|table| table.name == "TASK")
.unwrap();
        let id = tasks
.fields
.iter()
.position(|column| *column == "task_id")
.unwrap();
        assert_eq!(
            tasks
.rows
.iter()
.map(|row| row[id].as_deref())
.collect::<Vec<_>>(),
            [Some("31"), Some("32")]
);
        let udf = snapshot
.tables
.iter()
.find(|table| table.name == "UDFVALUE")
.unwrap();
        let get = |name| {
            udf.rows[0][udf
.fields
.iter()
.position(|column| *column == name)
.unwrap()]
.as_deref()
        };
        assert_eq!(get("udf_text"), Some("line\ntwo"));
        assert_eq!(get("udf_number"), Some("12.125"));
        assert_eq!(get("udf_date"), None);
        assert_eq!(original, fs::read(&path).unwrap());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_wal_read_leaves_the_database_and_sidecars_unchanged() {
        let (path, connection) = fixture("wal");
        schema(&connection);
        connection
.pragma_update(None, "journal_mode", "WAL")
.unwrap();
        connection
.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
.unwrap();
        connection
.execute_batch("INSERT INTO PROJECT (proj_id,project_flag) VALUES (1,'Y');")
.unwrap();
        drop(connection);
        let sidecar = |suffix| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        let paths = [path.clone(), sidecar("-wal"), sidecar("-shm")];
        let retained: Vec<_> = paths.iter().map(|path| fs::read(path).ok()).collect();
        assert!(retained[1].is_some());
        let catalog = read(&path, &Settings::default(), ReadScope::Catalog).unwrap();
        assert_eq!(catalog.tables[0].rows.len(), 1);
        for (path, before) in paths.iter().zip(retained) {
            assert_eq!(fs::read(path).ok(), before);
            if path.exists() {
                fs::remove_file(path).unwrap();
            }
        }
    }

    fn wal_fixture(name: &str) -> (PathBuf, Connection, [PathBuf; 3]) {
        let (path, connection) = fixture(name);
        schema(&connection);
        connection.pragma_update(None, "journal_mode", "WAL").unwrap();
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true).unwrap();
        connection.execute_batch("INSERT INTO PROJECT (proj_id,project_flag) VALUES (1,'Y');").unwrap();
        let sidecar = |suffix: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        let paths = [path.clone(), sidecar("-wal"), sidecar("-shm")];
        (path, connection, paths)
    }

    #[test]
    fn a_wal_file_without_its_index_is_left_unchanged() {
        let (path, connection, paths) = wal_fixture("wal-noshm");
        drop(connection);
        fs::remove_file(&paths[2]).unwrap();
        let retained: Vec<_> = paths.iter().map(|path| fs::read(path).ok()).collect();
        // Read from a private copy: the WAL's committed row is seen and no -shm is created.
        let catalog = read(&path, &Settings::default(), ReadScope::Catalog).unwrap();
        assert_eq!(catalog.tables[0].rows.len(), 1);
        for (path, before) in paths.iter().zip(retained) {
            assert_eq!(fs::read(path).ok(), before, "{}", path.display());
            if path.exists() {
                fs::remove_file(path).unwrap();
            }
        }
    }

    #[test]
    fn a_cleanly_closed_wal_file_is_read_without_creating_sidecars() {
        let (path, connection) = fixture("wal-clean");
        schema(&connection);
        connection.pragma_update(None, "journal_mode", "WAL").unwrap();
        connection.execute_batch("INSERT INTO PROJECT (proj_id,project_flag) VALUES (1,'Y');").unwrap();
        drop(connection); // the last close checkpoints and removes -wal and -shm
        let sidecars = [sidecar(&path, "-wal"), sidecar(&path, "-shm")];
        assert!(sidecars.iter().all(|p| !p.exists()));
        let before = fs::read(&path).unwrap();
        assert_eq!(before[18], 2, "the file is in WAL mode");
        let catalog = read(&path, &Settings::default(), ReadScope::Catalog).unwrap();
        assert_eq!(catalog.tables[0].rows.len(), 1);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(sidecars.iter().all(|p| !p.exists()), "no sidecar is created beside the source file");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_wal_file_is_read_while_its_writer_keeps_it_open() {
        let (path, connection, paths) = wal_fixture("wal-live");
        connection.execute_batch("INSERT INTO PROJECT (proj_id,project_flag) VALUES (2,'Y');").unwrap();
        let catalog = read(&path, &Settings::default(), ReadScope::Catalog).unwrap();
        assert_eq!(catalog.tables[0].rows.len(), 2);
        // The writer is not blocked by the read.
        connection.execute_batch("INSERT INTO PROJECT (proj_id,project_flag) VALUES (3,'Y');").unwrap();
        drop(connection);
        for path in paths {
            if path.exists() {
                fs::remove_file(path).unwrap();
            }
        }
    }

    #[test]
    fn the_read_only_uri_encodes_every_character_that_could_add_parameters() {
        let uri = read_only_uri(Path::new("/compat data/x?mode=rwc#a%b&c.db")).unwrap();
        let path_part = uri.strip_suffix("?mode=ro&readonly_shm=1").unwrap();
        assert!(!path_part.contains(['?', '#', '&', ' ']), "{uri}");
        assert!(path_part.contains("%3Fmode%3Drwc%23a%25b%26c.db"), "{uri}");
        assert!(path_part.starts_with("file:///"), "{uri}");
    }
}
