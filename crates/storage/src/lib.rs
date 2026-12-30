//! Transactional local workspaces. Every committed revision remains recoverable.
#[cfg(feature = "fault-injection")]
pub mod fault;
pub mod export_base;
pub mod records;
#[cfg(feature = "fault-injection")]
macro_rules! fault_point { ($point:expr) => { fault::hit($point) }; }
#[cfg(not(feature = "fault-injection"))]
macro_rules! fault_point { ($point:expr) => { Ok::<(), String>(()) }; }
mod eps;
/// A new Project ID: the stored project re-keyed in one transaction, with the ID each earlier revision
/// was saved under recorded beside the history.
mod project_rename;
pub use project_rename::{ProjectRename, RenameFacts};
mod record_commit;
mod portfolios;
mod stored_images;
mod global_layouts;
mod global_dictionaries;
mod external_applications;
mod obs;
mod admin_preferences;
mod timesheet_approvals;
pub mod compat_sqlite;
pub mod compat_business;
pub mod compat_source;
pub mod compat_sql_server;
pub mod compat_write;
pub mod compat_write_dialects;
mod user_preferences;
mod cpp_templates;
mod categories;
mod currencies;
mod enterprise_codes;
mod finance_dictionary;
mod calendars;
pub mod project_copy;
mod new_project;
mod planner_profiles;
pub mod drafts;
pub mod checkout_copy;
pub mod checkout_transfer;
pub mod connection_settings;
/// Database Configuration: database aliases, standalone database creation and login.
pub mod database_configuration;
/// SAM's own folders and "open with the system" for Windows and macOS alike.
pub mod platform;
/// Signing in to a database: The integration API checks the user.
/// Enable SQL Logging: the statements the SQL Server and the database readers and writers send.
pub mod sql_log;
pub mod locks;
pub mod offline;
pub mod admin;
pub mod auto_backup;
pub mod crash_report;
pub mod run_log;
pub mod compat_admin;
pub mod eppm_pmdb;
pub use calendars::GlobalCalendar;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params};
use sam_domain::{sha256, workspace::ProjectState};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const APP_ID: i32 = 1_396_788_563; // SAMS
const SCHEMA: i32 = 1;
const GLOBAL_CALENDAR_SCHEMA: i32 = 2;
const XER_SOURCE_SCHEMA: i32 = 3;
const XER_SOURCE_LIMIT_SCHEMA: i32 = 4;
/// The first save of a deflated history row moves a workspace to this schema, so an older build refuses the
/// workspace as one made by a newer SAM instead of reading a packed row as damage.
const PACKED_HISTORY_SCHEMA: i32 = 5;
/// The stored export base: created by the first Schedule save that stores one.
const EXPORT_BASE_SCHEMA: i32 = 6;
/// Records of the 0.4 features and the workspace's permanent ID, kept in the workspace's own database (r34): the first
/// write of one moves a workspace to this schema, so an older build refuses it instead of opening a workspace whose
/// records it cannot see.
const RECORDS_SCHEMA: i32 = 7;
const MAX_PAYLOAD: usize = 16 * 1024 * 1024;
use sam_domain::{
    workspace::{MAX_PROJECT_DATA_BYTES, MAX_PROJECT_DATA_MIB, MAX_PROJECT_JSON_BYTES, MAX_XER_SOURCE_BYTES},
    workspace_sources::{Slots, attachments},
};

#[derive(Clone, Debug)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub revision: i64,
}
pub struct Record {
    pub revision: i64,
    pub state: ProjectState,
}
/// What is stored for a project after a save that may not have finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveStatus {
    pub project: String,
    pub before_revision: i64,
    pub head_revision: i64,
    pub history_contiguous: bool,
    /// Whether the stored head is exactly the approved Preview's state; `None` when no approved
    /// state was given, so the stored head cannot be tied to the caller's own change.
    pub head_is_approved: Option<bool>,
}
/// The digest that identifies a project state: the same text digest a save stores.
static WROTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this process committed any write to a workspace it opened for writing: the command line says
/// "Nothing was saved" after a failure only when this is false.
pub fn wrote_in_this_process() -> bool {
    WROTE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn state_digest(state: &ProjectState) -> Result<String, String> {
    serde_json::to_string(state).map(|payload| sha256(payload.as_bytes())).map_err(error)
}
/// The approved state's digest from what the user holds: the 64-hex digest itself, or the saved
/// output of the approved Preview (a JSON file with the staged state at project.state).
pub fn approved_state_digest(given: &str) -> Result<String, String> {
    if given.len() == 64 && given.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(given.to_ascii_lowercase());
    }
    let text = std::fs::read_to_string(given).map_err(|e| format!("The approved state must be a 64-character digest or the saved Preview file ({given}: {e})."))?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{given} is not a saved Preview: {e}"))?;
    let state = value.pointer("/project/state").ok_or_else(|| format!("{given} has no project state; save the Preview output of the approved change."))?;
    let state: ProjectState = serde_json::from_value(state.clone()).map_err(|e| format!("{given}: the Preview's project state could not be read: {e}"))?;
    state_digest(&state)
}
impl SaveStatus {
    /// One plain sentence: saved or not, and what to do next. "Saved" is said only when the stored
    /// head is the approved Preview's own state; revision numbers alone never decide it.
    pub fn sentence(&self) -> String {
        let history = if self.history_contiguous { "" } else { " The revision history has a gap; do not save until it is repaired from a backup." };
        save_sentence(&self.project, self.before_revision, self.head_revision, self.head_is_approved) + history
    }
}
/// The shared wording (the lan client carries the same text for the shared server).
fn save_sentence(project: &str, before: i64, head: i64, approved: Option<bool>) -> String {
    if head < before {
        return format!("{project} is at revision {head}, older than the revision {before} you saved from. Reopen it before saving.");
    }
    match (approved, head == before) {
        (Some(true), false) => format!("Saved: your change is stored. {project} moved from revision {before} to revision {head}. Do not send the old approval again; run a fresh Preview if more changes are needed."),
        (Some(true), true) => format!("Not saved: {project} is still at revision {head}, and it already holds the approved state, so nothing needed to change."),
        (_, true) => format!("Not saved: {project} is still at revision {head}, as it was before the save. Run a fresh Preview and commit that. While nothing else has changed, sending the same approval again would also commit, because it still matches."),
        (Some(false), false) => format!("Not saved: your change is not stored. Another change was saved since your Preview: {project} moved from revision {before} to revision {head}{}. Open it and check its history. Sending the old approval again is refused with nothing written; to make your change, run a fresh Preview.", if head > before + 1 { ", more than one save since your Preview" } else { "" }),
        (None, false) => format!("Not confirmed: {project} moved from revision {before} to revision {head}{}. That may be your save or another person's save, and the revision numbers cannot tell which. Check again with the approved state's digest (or the saved Preview file) to learn whether your change is stored, or open its history. Sending the old approval again is refused with nothing written.", if head > before + 1 { ", more than one save since your Preview" } else { "" }),
    }
}
pub struct Workspace {
    connection: Connection,
    path: PathBuf,
    /// The integrity check of a workspace opened with `open_read_only_deferred`, still running on its own thread.
    integrity: std::sync::Mutex<Option<std::thread::JoinHandle<Result<(), String>>>>,
}
fn error(e: impl std::fmt::Display) -> String {
    sam_domain::file_messages::library_words(&e.to_string())
}
/// A workspace that cannot be opened: the file, what is wrong with it, and what to do.
fn open_failure(path: &Path, e: &rusqlite::Error) -> String {
    sam_domain::file_messages::workspace_not_opened(path, &e.to_string())
}
/// Remove a temporary workspace file and any journal files SQLite left beside it.
fn remove_with_sidecars(path: &Path) {
    let _ = std::fs::remove_file(path);
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut side = path.as_os_str().to_owned();
        side.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(side));
    }
}
fn integrity(payload: &str, digest: &str) -> Result<(), String> {
    integrity_bounded(payload, digest, MAX_PAYLOAD)
}
fn integrity_bounded(payload: &str, digest: &str, limit: usize) -> Result<(), String> {
    if payload.len() > limit || sha256(payload.as_bytes()) != digest {
        return Err(
            "Stored project failed its integrity check; use a known-good backup or revision".into(),
);
    }
    Ok(())
}
fn materialize_payload(connection: &Connection, payload: String, digest: &str) -> Result<String, String> {
    // Legacy rows (including old byte arrays) already hold the original text.
    if integrity_bounded(&payload, digest, MAX_PROJECT_JSON_BYTES).is_ok() {
        return Ok(payload);
    }
    if payload.len() > MAX_PROJECT_DATA_BYTES + 4 {
        return Err("Stored project failed its integrity check; use a known-good backup or revision".into());
    }
    let slots = Slots::inspect(&payload)?;
    if slots.detached_digests().next().is_none() {
        integrity_bounded(&payload, digest, MAX_PROJECT_JSON_BYTES)?;
    }
    let payload = slots.materialize(|source| {
        connection.query_row(
            "SELECT bytes FROM xer_sources WHERE sha256=?1 AND length(bytes)<=?2",
            params![source, MAX_XER_SOURCE_BYTES as i64], |r| r.get::<_, Vec<u8>>(0),
).map_err(|e| format!("Could not read retained XER {source}: {e}"))
    })?;
    integrity_bounded(&payload, digest, MAX_PROJECT_JSON_BYTES)?;
    Ok(payload)
}

/// History rows of large projects are stored deflated: a save writes the project twice (the head row and
/// the revision's history row), and the second copy was half of the bytes a Schedule of a big project made the disk
/// take. A history payload at or over `HISTORY_DEFLATE_MIN` bytes is kept as `sam-z1:` and the base64 of its deflated
/// bytes; its digest column is still the digest of the original text, which every reader checks after unpacking. The
/// head row is never packed. A build from before this change reads such a row as damaged, not as another project.
const HISTORY_DEFLATE_PREFIX: &str = "sam-z1:";
const HISTORY_DEFLATE_MIN: usize = 1 << 20;

fn pack_history(payload: &str) -> std::borrow::Cow<'_, str> {
    if payload.len() < HISTORY_DEFLATE_MIN {
        return std::borrow::Cow::Borrowed(payload);
    }
    use base64::Engine;
    let deflated = miniz_oxide::deflate::compress_to_vec(payload.as_bytes(), 1);
    std::borrow::Cow::Owned(format!("{HISTORY_DEFLATE_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(deflated)))
}

fn unpack_history(payload: String) -> Result<String, String> {
    let Some(packed) = payload.strip_prefix(HISTORY_DEFLATE_PREFIX) else { return Ok(payload) };
    use base64::Engine;
    let deflated = base64::engine::general_purpose::STANDARD.decode(packed)
.map_err(|_| "Stored revision failed its integrity check; use a known-good backup or revision")?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&deflated, MAX_PROJECT_DATA_BYTES * 2 + (64 << 20))
.map_err(|_| "Stored revision failed its integrity check; use a known-good backup or revision")?;
    String::from_utf8(bytes).map_err(|_| "Stored revision failed its integrity check; use a known-good backup or revision".to_owned())
}

fn decode(connection: &Connection, payload: String, digest: String, id: &str) -> Result<ProjectState, String> {
    let payload = materialize_payload(connection, payload, &digest)?;
    decode_state(&payload, id)
}

fn decode_state(payload: &str, id: &str) -> Result<ProjectState, String> {
    let state: ProjectState = sam_domain::strict_json::parse_bounded(payload.as_bytes(), MAX_PROJECT_JSON_BYTES)?;
    if payload.len().saturating_sub(state.document.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES {
        return Err("Stored project exceeds its payload size limit".into());
    }
    sam_domain::baselines::validate(&state)?;
    state.activity_layouts.validate()?;
    sam_domain::earned_value::validate_saved(&state)?;
    state.validate_leveling_options()?;
    sam_domain::expenses::validate(&state.document)?;
    sam_domain::activity_steps::validate_document(&state.document)?;
    sam_domain::activity_details::validate(&state.document)?;
    sam_domain::resource_details::validate(&state.document)?;
    sam_domain::resource_usage::validate_document(&state.document)?;
    sam_domain::resource_cost_accounts::validate(&state.document)?;
    sam_domain::finance::validate(&state.document)?;
    sam_domain::global_change::validate_document(&state.document)?;
    sam_domain::thresholds::validate_document(&state.document)?;
    sam_domain::summaries::validate_state(&state.summaries)?; sam_domain::reflections::validate_state(&state.reflections)?;
    sam_domain::activity_codes::validate_document(&state.document)?;
    sam_domain::structure_codes::validate_document(&state.document)?;
    sam_domain::subject_udf::validate_document(&state.document)?;
    sam_domain::activity_udf::validate_document(&state.document)?;
    sam_domain::activity_notebook::validate_document(&state.document)?;
    sam_domain::project_issues::validate_document(&state.document)?;
    sam_domain::risk::validate_document(&state.document)?;
    sam_domain::project_record::validate_document(&state.document)?;
    sam_domain::wbs_category::validate_categories(&state.document)?;
    sam_domain::wbs_details::validate(&state.document)?;
    if state.document.schema_version != 1 || state.document.input.project.id != id {
        return Err("Stored project identity or document version is invalid".into());
    }
    Ok(state)
}
/// Builders hold a shared lock. A killed process releases it immediately,
/// even if its last heartbeat was only a fraction of a second ago.
fn remove_stale_build_markers(workspace: &Path) {
    let Some(name) = workspace.file_name().and_then(|n| n.to_str()) else { return };
    let parent = match workspace.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let prefix = format!("{name}.base-");
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        let Some(tag) = file.strip_prefix(&prefix).and_then(|s| s.strip_suffix(".building")) else { continue };
        if tag.len() != 16 || !tag.bytes().all(|b| b.is_ascii_hexdigit())
            || !entry.file_type().is_ok_and(|ty| ty.is_file())
        {
            continue;
        }
        let path = entry.path();
        if let Ok(marker) = std::fs::OpenOptions::new().read(true).write(true).open(&path)
            && marker.try_lock().is_ok()
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

impl Workspace {
    /// Create only. A failed initialization never replaces another file.
    pub fn create(path: &Path) -> Result<Self, String> {
        sam_domain::safe_files::check_output_path(path)?;
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(sam_domain::file_messages::cannot_create(path, &std::io::Error::from(std::io::ErrorKind::AlreadyExists)));
        }
        // The new workspace is made under a temporary name beside it and given its own name only when it holds its
        // tables, so a program stopped half way leaves no half-made workspace under the final name.
        let (staged, file) = sam_domain::safe_files::create_staged(path)?;
        drop(file);
        let made = (|| -> Result<(), String> {
            let mut connection =
                Connection::open_with_flags(&staged, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| open_failure(path, &e))?;
            let tx = connection
.transaction_with_behavior(TransactionBehavior::Exclusive)
.map_err(error)?;
            tx.execute_batch(include_str!("../migrations/001.sql"))
.map_err(error)?;
            tx.commit().map_err(error)?;
            drop(connection);
            Ok(())
        })();
        if let Err(reason) = made {
            remove_with_sidecars(&staged);
            return Err(reason);
        }
        sam_domain::safe_files::publish_staged(&staged, path)?;
        let mut workspace = Self::open(path)?;
        // A new database holds the standard default global data, here its 17 currencies (xerformat3): the first saved dictionary.
        // Workspaces made before this keep the built-in dictionary until someone saves one.
        workspace.apply_currency_dictionary(sam_domain::currencies::Change {
            expected_revision: 0,
            dictionary: sam_domain::currencies::Dictionary::new_compat_database(),
        })?;
        Ok(workspace)
    }
    /// Never initializes an existing foreign or newer database.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_mode(path, false)
    }
    /// Validate and read a backup without changing its journal mode or creating it.
    pub fn open_read_only(path: &Path) -> Result<Self, String> {
        Self::open_mode(path, true)
    }
    /// `open_read_only` with the integrity check (`PRAGMA quick_check`) running on its own thread while the caller reads
    ///: `load` waits for it before it returns a project, `require_integrity` waits for it on demand, and a
    /// failed check is refused with the same message as an ordinary open. Nothing is skipped.
    pub fn open_read_only_deferred(path: &Path) -> Result<Self, String> {
        let mut workspace = Self::open_mode_with(path, true, true)?;
        let check_path = path.to_path_buf();
        let handle = std::thread::Builder::new().stack_size(4 << 20).spawn(move || Self::integrity_check(&check_path)).ok();
        match handle {
            Some(handle) => *workspace.integrity.get_mut().map_err(|_| "The integrity check could not be recorded.".to_owned())? = Some(handle),
            None => Self::integrity_check(path)?,
        }
        Ok(workspace)
    }

    fn integrity_check(path: &Path) -> Result<(), String> {
        let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(error)?;
        let check: String = connection.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(error)?;
        if check != "ok" {
            return Err(format!("Workspace integrity check failed: {check}"));
        }
        Ok(())
    }

    /// Waits for the integrity check of a workspace opened with `open_read_only_deferred` (a no-op for any other).
    pub fn require_integrity(&self) -> Result<(), String> {
        let handle = self.integrity.lock().map_err(|_| "The integrity check could not be read.".to_owned())?.take();
        match handle {
            Some(handle) => handle.join().unwrap_or_else(|_| Err("The workspace integrity check failed to finish.".to_owned())),
            None => Ok(()),
        }
    }

    fn open_mode(path: &Path, read_only: bool) -> Result<Self, String> {
        Self::open_mode_with(path, read_only, false)
    }
    fn open_mode_with(path: &Path, read_only: bool, defer_check: bool) -> Result<Self, String> {
        let flags = if read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        };
        let mut connection = Connection::open_with_flags(path, flags).map_err(|e| open_failure(path, &e))?;
        if !read_only {
            // Round 5: a command that fails after it saved must not say "Nothing was saved"; every committed write of a
            // writable workspace is noted for the whole process (`wrote_in_this_process`).
            let _ = connection.commit_hook(Some(|| {
                WROTE.store(true, std::sync::atomic::Ordering::Relaxed);
                false
            }));
        }
        let app: i32 = connection
.query_row("PRAGMA application_id", [], |r| r.get(0))
.map_err(|e| open_failure(path, &e))?;
        let version: i32 = connection
.query_row("PRAGMA user_version", [], |r| r.get(0))
.map_err(|e| open_failure(path, &e))?;
        if app != APP_ID || !(SCHEMA..=RECORDS_SCHEMA).contains(&version) {
            return Err(format!(
                "This is not a supported SAM workspace (application {app}, schema {version}). File left unchanged."
));
        }
        if !defer_check {
            let check: String = connection
.query_row("PRAGMA quick_check", [], |r| r.get(0))
.map_err(|e| open_failure(path, &e))?;
            if check != "ok" {
                return Err(format!("Workspace integrity check failed: {check}"));
            }
        }
        connection
.busy_timeout(Duration::from_millis(500))
.map_err(error)?;
        if !read_only {
            connection
.execute_batch(
                    "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
)
.map_err(error)?;
        }
        // temporary files of backups, imports and exports were never cleaned): the markers of this workspace, and the
        // temporary files of SAM's own naming in its folder and in its automatic backups folder.
        remove_stale_build_markers(path);
        if !read_only {
            let folder = match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
                _ => PathBuf::from("."),
            };
            sam_domain::safe_files::remove_stale_leftovers(&folder);
            sam_domain::safe_files::remove_stale_leftovers(&folder.join("backups").join("automatic"));
        }
        let mut workspace = Self {
            connection,
            path: path.to_path_buf(),
            integrity: std::sync::Mutex::new(None),
        };
        if !read_only {
            workspace.repair_project_ids()?;
        }
        Ok(workspace)
    }
    fn workspace_identity(&self) -> Result<String, String> {
        self.path.canonicalize().map_err(error)?.into_os_string().into_string()
.map_err(|_| "The workspace path must be valid Unicode.".into())
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Project-specific report preferences are separate from project revisions:
    /// saving them must not commit unrelated staged edits.
    pub fn check_schedule_settings(&self, project: &str) -> Result<Option<(sam_domain::check_schedule::Settings, String)>, String> {
        Self::read_check_schedule_settings(&self.connection, project)
    }

    fn read_check_schedule_settings(conn: &Connection, project: &str) -> Result<Option<(sam_domain::check_schedule::Settings, String)>, String> {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='check_schedule_settings')", [], |r| r.get(0)
).map_err(error)?;
        if !exists { return Ok(None); }
        let row: Option<(String,String)> = conn.query_row(
            "SELECT payload,sha256 FROM check_schedule_settings WHERE project_id=?1", [project], |r| Ok((r.get(0)?,r.get(1)?))
).optional().map_err(error)?;
        row.map(|(payload,digest)| {
            integrity(&payload,&digest)?;
            let settings = sam_domain::strict_json::parse(payload.as_bytes())?;
            Ok((settings,digest))
        }).transpose()
    }
    /// Bind project identity, saved project revision, saved preference version and settings.
    pub fn preview_check_schedule_settings(
        &self, project: &str, revision: i64, expected: Option<&str>,
        settings: &sam_domain::check_schedule::Settings,
) -> Result<String, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let (approval, _) = Self::check_schedule_preview(&tx, project, revision, expected, settings)?;
        tx.commit().map_err(error)?;
        Ok(approval)
    }

    pub fn commit_check_schedule_settings(
        &mut self, project: &str, revision: i64, expected: Option<&str>,
        settings: &sam_domain::check_schedule::Settings, approved: &str,
) -> Result<String, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        locks::require_writable_in(&tx, project)?;
        let (approval, payload) = Self::check_schedule_preview(&tx, project, revision, expected, settings)?;
        if approval != approved { return Err("Check Schedule settings changed after preview. Review again.".into()); }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch("CREATE TABLE IF NOT EXISTS check_schedule_settings (project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(project_id), payload TEXT NOT NULL, sha256 TEXT NOT NULL) STRICT;").map_err(error)?;
        tx.execute("INSERT INTO check_schedule_settings(project_id,payload,sha256) VALUES (?1,?2,?3) ON CONFLICT(project_id) DO UPDATE SET payload=excluded.payload,sha256=excluded.sha256", params![project,payload,digest]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(digest)
    }

    fn check_schedule_preview(
        conn: &Connection, project: &str, revision: i64, expected: Option<&str>,
        settings: &sam_domain::check_schedule::Settings,
) -> Result<(String, String), String> {
        let head: i64 = conn.query_row("SELECT revision FROM projects WHERE project_id=?1", [project], |row| row.get(0)).map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Self::no_such_project(conn, project),
            other => error(other),
        })?;
        if head != revision { return Err("The project revision changed. Reopen Check Schedule.".into()); }
        if Self::read_check_schedule_settings(conn, project)?.as_ref().map(|(_, digest)| digest.as_str()) != expected {
            return Err("Check Schedule settings changed in another session. Reopen the dialog.".into());
        }
        let payload = serde_json::to_string(settings).map_err(error)?;
        if payload.len() > MAX_PAYLOAD { return Err("Check Schedule settings are too large".into()); }
        let review = serde_json::to_vec(&("check-schedule-settings-v1", project, revision, expected, &payload)).map_err(error)?;
        Ok((sha256(&review), payload))
    }

    pub fn list(&self) -> Result<Vec<ProjectSummary>, String> {
        let sql = if Self::baseline_archives_exist(&self.connection)? {
            "SELECT project_id,name,revision FROM projects WHERE project_id NOT IN (SELECT source_id FROM baseline_conversions) ORDER BY project_id"
        } else {
            "SELECT project_id,name,revision FROM projects ORDER BY project_id"
        };
        let mut q = self
.connection
.prepare(sql)
.map_err(error)?;
        q.query_map([], |r| {
            Ok(ProjectSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                revision: r.get(2)?,
            })
        })
.map_err(error)?
.collect::<Result<Vec<_>, _>>()
.map_err(error)
    }
    pub fn load(&self, id: &str) -> Result<Record, String> {
        let record = self.load_deferred(id)?;
        // A deferred integrity check has run beside the decode above; no project is returned from a workspace that failed it.
        self.require_integrity()?;
        Ok(record)
    }
    /// `load` without waiting for a deferred integrity check: the caller must call `require_integrity`
    /// before it uses anything read from the project (the export builds the file while the check runs).
    pub fn load_deferred(&self, id: &str) -> Result<Record, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let record = Self::load_head(&tx, id)?;
        tx.commit().map_err(error)?;
        Ok(record)
    }
    /// Read several current heads from one SQLite snapshot.
    pub fn load_project_group(&self, ids: &[&str]) -> Result<Vec<Record>, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let records = ids.iter().map(|id| Self::load_head(&tx, id)
.map_err(|message| format!("Project {id}: {message}")))
.collect::<Result<Vec<_>, _>>()?;
        tx.commit().map_err(error)?;
        Ok(records)
    }
    /// Read a consistent set of typed project heads for the integrity checker.
    /// Envelope failures still refuse the read. Semantic checks are the job of the report.
    pub fn read_project_checker_inputs(&self, ids: &[String]) -> Result<Vec<(i64, ProjectState)>, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let mut inputs = Vec::with_capacity(ids.len());
        for id in ids {
            let (revision, payload, digest) = Self::read_head_payload(&tx, id)?;
            let payload = materialize_payload(&tx, payload, &digest)?;
            let state: ProjectState = sam_domain::strict_json::parse_bounded(payload.as_bytes(), MAX_PROJECT_JSON_BYTES)?;
            if payload.len().saturating_sub(state.document.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES {
                return Err("Stored project exceeds its payload size limit".into());
            }
            if state.document.schema_version != 1 || state.document.input.project.id != *id {
                return Err("Stored project identity or document version is invalid".into());
            }
            inputs.push((revision, state));
        }
        tx.commit().map_err(error)?;
        Ok(inputs)
    }

    fn load_head(connection: &Connection, id: &str) -> Result<Record, String> {
        let (revision, payload, digest) = Self::read_head_payload(connection, id)?;
        Ok(Record {
            revision,
            state: decode(connection, payload, digest, id)?,
        })
    }

    fn read_head_payload(connection: &Connection, id: &str) -> Result<(i64, String, String), String> {
        Self::require_active_project(connection, id)?;
        connection
.query_row(
                "SELECT revision,payload,sha256 FROM projects WHERE project_id=?1 AND length(CAST(payload AS BLOB))<=?2",
                params![id, MAX_PROJECT_JSON_BYTES as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
)
.map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Self::no_such_project(connection, id),
                other => error(other),
            })
    }
    /// What a project ID the workspace does not hold says: so, and which IDs it does hold (r38: "Query returned no rows").
    fn no_such_project(connection: &Connection, id: &str) -> String {
        let held: Vec<String> = connection
.prepare("SELECT project_id FROM projects ORDER BY project_id")
.and_then(|mut q| {
                let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>();
                rows
            })
.unwrap_or_default();
        sam_domain::file_messages::no_such_project(id, &held)
    }
    /// The revisions of a project the workspace holds; a project it does not hold is refused like every other command
    /// refuses one.
    pub fn history_of_known_project(&self, id: &str) -> Result<Vec<i64>, String> {
        let held = self.history(id)?;
        if held.is_empty() {
            return Err(Self::no_such_project(&self.connection, id));
        }
        Ok(held)
    }
    /// "Query returned no rows" for `time-impact --revision 99`).
    fn no_such_revision(&self, id: &str, revision: i64) -> String {
        match self.history(id) {
            Ok(held) if !held.is_empty() => {
                let held: Vec<String> = held.iter().map(i64::to_string).collect();
                format!("Project {id} has no revision {revision}. Its revisions are: {}.", held.join(", "))
            }
            _ => Self::no_such_project(&self.connection, id),
        }
    }
    pub fn history(&self, id: &str) -> Result<Vec<i64>, String> {
        let mut q = self
.connection
.prepare("SELECT revision FROM revisions WHERE project_id=?1 ORDER BY revision DESC")
.map_err(error)?;
        q.query_map([id], |r| r.get(0))
.map_err(error)?
.collect::<Result<Vec<_>, _>>()
.map_err(error)
    }
    /// A committed revision exactly as saved. A revision saved before the project's ID changed names the ID it had
    /// then; the caller names it by the project's current ID.
    pub fn load_revision(&self, id: &str, revision: i64) -> Result<ProjectState, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let (payload, digest): (String, String) = tx
.query_row(
                "SELECT payload,sha256 FROM revisions WHERE project_id=?1 AND revision=?2 AND length(CAST(payload AS BLOB))<=?3",
                params![id, revision, MAX_PROJECT_JSON_BYTES as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
)
.map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => self.no_such_revision(id, revision),
                other => error(other),
            })?;
        let payload = unpack_history(payload)?;
        let saved_as = project_rename::identity_at(&tx, id, revision)?;
        let state = decode(&tx, payload, digest, &saved_as)?;
        tx.commit().map_err(error)?;
        Ok(state)
    }
    /// Exact committed state for recovery, including fields this build cannot
    /// deserialize. The checksum is mandatory; this does not certify semantics.
    pub fn revision_payload(&self, id: &str, revision: i64) -> Result<String, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let (payload, digest): (String, String) = tx.query_row(
            "SELECT payload,sha256 FROM revisions WHERE project_id=?1 AND revision=?2 AND length(CAST(payload AS BLOB))<=?3",
            params![id, revision, MAX_PROJECT_JSON_BYTES as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
).map_err(error)?;
        let payload = unpack_history(payload)?;
        let payload = materialize_payload(&tx, payload, &digest)?;
        tx.commit().map_err(error)?;
        Ok(payload)
    }
    /// expected=0 creates. Otherwise compare-and-swap the head and history in one transaction.
    pub fn save(&mut self, expected: i64, state: &ProjectState) -> Result<i64, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let revision = Self::save_in_transaction(&tx, expected, state)?;
        let attempted = [(state.document.input.project.id.clone(), expected, revision, state)];
        let committed = Self::finish_commit(tx);
        self.confirmed(committed, &attempted)?;
        Ok(revision)
    }

    /// `save` for a caller that already serialized `state`: `payload` must be exactly
    /// `serde_json::to_string(state)`; its digest is computed here. Nothing else differs.
    pub fn save_serialized(&mut self, expected: i64, state: &ProjectState, payload: &str) -> Result<i64, String> {
        let digest = sha256(payload.as_bytes());
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let revision = Self::save_payload_in_transaction(&tx, expected, state, Some((payload, &digest)))?;
        let attempted = [(state.document.input.project.id.clone(), expected, revision, state)];
        let committed = Self::finish_commit(tx);
        self.confirmed(committed, &attempted)?;
        Ok(revision)
    }

    /// The commit step and its failure points. A failure here leaves the transaction rolled back
    /// or already committed; `confirmed` reads the stored head to say which.
    fn finish_commit(tx: Transaction<'_>) -> Result<(), String> {
        if let Err(cause) = fault_point!("sqlite:before-commit") {
            drop(tx);
            return Err(cause);
        }
        tx.commit().map_err(error)?;
        fault_point!("sqlite:after-commit")
    }

    /// Turns a commit that did not report success into one plain statement of what is stored:
    /// the old revision exactly as before, or the new revision.
    fn confirmed(
        &self,
        committed: Result<(), String>,
        attempted: &[(String, i64, i64, &ProjectState)],
) -> Result<(), String> {
        let Err(cause) = committed else { return Ok(()) };
        let cause = cause.trim_end_matches('.');
        let mut stored = Vec::new();
        for (id, expected, revision, state) in attempted {
            let head: Result<Option<(i64, String)>, _> = self
.connection
.query_row("SELECT revision, sha256 FROM projects WHERE project_id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
.optional();
            let wanted = serde_json::to_string(state).map(|payload| sha256(payload.as_bytes())).unwrap_or_default();
            stored.push(match head {
                Ok(Some((head, digest))) if head == *revision && digest == wanted => format!("{id}: saved as revision {revision}"),
                Ok(Some((head, _))) if head == *expected => format!("{id}: still at revision {expected}, exactly as before"),
                Ok(None) if *expected == 0 => format!("{id}: not created"),
                Ok(Some((head, _))) => format!("{id}: now at revision {head}, changed by another save"),
                Ok(None) => format!("{id}: no longer stored"),
                Err(_) => format!("{id}: its stored revision could not be read"),
            });
        }
        let saved = stored.iter().all(|line| line.contains(": saved as revision"));
        let unchanged = stored.iter().all(|line| line.contains("exactly as before") || line.ends_with("not created"));
        Err(if saved {
            format!("The save finished and is stored ({}), but its confirmation failed ({cause}). Nothing more is needed; do not send the same approval again. Check with workspace save-status.", stored.join("; "))
        } else if unchanged {
            format!("The save did not finish ({cause}). Nothing was changed ({}). To try again, run a fresh Preview and commit that. While nothing else has changed, sending the same approval again would also commit, because it still matches.", stored.join("; "))
        } else {
            format!("The save did not report success ({cause}). The stored state needs checking ({}). Run workspace save-status before trying again.", stored.join("; "))
        })
    }

    /// Says plainly what is stored for one project against the revision the user saved from.
    pub fn save_status(&self, id: &str, before_revision: i64, approved_state_digest: Option<&str>) -> Result<SaveStatus, String> {
        let head = self.load(id)?;
        let head_is_approved = match approved_state_digest {
            Some(approved) => Some(state_digest(&head.state)? == approved),
            None => None,
        };
        let mut history = self.history(id)?;
        history.sort_unstable();
        let contiguous = history.iter().copied().eq(1..=head.revision);
        Ok(SaveStatus { project: id.to_owned(), before_revision, head_revision: head.revision, history_contiguous: contiguous, head_is_approved })
    }

    /// Admit all project heads and their initial revisions together.
    pub fn create_projects<'a>(
        &mut self,
        states: impl IntoIterator<Item = &'a ProjectState>,
) -> Result<Vec<i64>, String> {
        self.save_project_group(states.into_iter().map(|state| (0, state, true)))
    }

    /// Save changed members and verify every member's head in one transaction.
    pub fn save_project_group<'a>(
        &mut self,
        members: impl IntoIterator<Item = (i64, &'a ProjectState, bool)>,
) -> Result<Vec<i64>, String> {
        self.save_project_group_in(members, None, &[], None)
    }

    /// `save_project_group` and the workspace's global dictionaries in one transaction (xchgacct: a reviewed XER copy adds
    /// the file's cost accounts to the enterprise list as it creates the project). The lists save at the next revision
    /// only if `expected_revision` is still the saved one; any refusal saves nothing.
    pub fn save_project_group_with_global_dictionaries<'a>(
        &mut self,
        members: impl IntoIterator<Item = (i64, &'a ProjectState, bool)>,
        expected_revision: i64,
        lists: &sam_domain::global_dictionaries::GlobalDictionaries,
) -> Result<Vec<i64>, String> {
        // r23-import (B7): a verified copy of the whole workspace before its dictionaries change.
        self.automatic_backup("a change to the workspace dictionaries")?;
        self.save_project_group_in(members, None, &[], Some((expected_revision, lists)))
    }

    /// Publish the reviewed OBS import and project heads under the same SQLite write lock.
    pub fn save_obs_import<'a>(
        &mut self,
        members: impl IntoIterator<Item = (i64, &'a ProjectState, bool)>,
        reviewed_obs: &sam_domain::obs::Directory,
        change: Option<&sam_domain::obs::Change>,
) -> Result<Vec<i64>, String> {
        self.save_project_group_in(members, Some((reviewed_obs, change)), &[], None)
    }

    pub fn save_project_with_specifications(
        &mut self,
        expected: i64,
        state: &ProjectState,
        changed: bool,
        pins: &[(&sam_domain::planner_profiles::SpecificationPin, &sam_domain::global_change::Rule)],
) -> Result<i64, String> {
        self.save_project_group_in([(expected, state, changed)], None, pins, None).map(|revisions| revisions[0])
    }

    fn save_project_group_in<'a>(
        &mut self,
        members: impl IntoIterator<Item = (i64, &'a ProjectState, bool)>,
        obs_import: Option<(&sam_domain::obs::Directory, Option<&sam_domain::obs::Change>)>,
        pins: &[(&sam_domain::planner_profiles::SpecificationPin, &sam_domain::global_change::Rule)],
        dictionaries: Option<(i64, &sam_domain::global_dictionaries::GlobalDictionaries)>,
) -> Result<Vec<i64>, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        if !pins.is_empty() {
            planner_profiles::read(&tx)?.check_specifications(pins)?;
        }
        if let Some((expected, lists)) = dictionaries {
            global_dictionaries::write_in(&tx, expected, lists)?;
        }
        let mut obs_after = None;
        if let Some((reviewed, change)) = obs_import {
            let current = obs::read(&tx)?;
            if &current != reviewed {
                return Err("The OBS changed since Import Preview. Review the import again.".into());
            }
            if let Some(change) = change {
                let next = current.apply_project_import(change)?;
                obs::write(&tx, &next)?;
                obs_after = Some(next);
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut revisions = Vec::new();
        let mut attempted = Vec::new();
        for (expected, state, changed) in members {
            let id = state.document.input.project.id.as_str();
            if !ids.insert(id) {
                return Err(format!("Project {id}: repeated project in group save"));
            }
            let result = if changed {
                Self::save_in_transaction(&tx, expected, state)
            } else {
                Self::require_revision(&tx, expected, id).map(|()| expected)
            };
            let revision = result.map_err(|error| format!("Project {id}: {error}"))?;
            revisions.push(revision);
            if changed {
                attempted.push((id.to_owned(), expected, revision, state));
            }
            fault_point!("sqlite:group-after-member")?;
        }
        let committed = Self::finish_commit(tx);
        if attempted.is_empty() && let Some(after) = obs_after {
            if let Err(cause) = committed {
                if obs::read(&self.connection).ok().as_ref() != Some(&after) {
                    return Err(format!("OBS commit did not report success ({cause}). Reopen OBS to verify its revision before retrying."));
                }
            }
        } else {
            self.confirmed(committed, &attempted)?;
        }
        Ok(revisions)
    }

    fn require_revision(tx: &Transaction<'_>, expected: i64, id: &str) -> Result<(), String> {
        Self::require_active_project(tx, id)?;
        let actual: Option<i64> = tx
.query_row("SELECT revision FROM projects WHERE project_id=?1", [id], |r| r.get(0))
.optional()
.map_err(error)?;
        if actual.unwrap_or(0) != expected {
            return Err(format!(
                "Save conflict: expected revision {expected}, stored revision {}. Your edits remain open; export them or reload the stored project.",
                actual.unwrap_or(0)
));
        }
        Ok(())
    }

    fn save_in_transaction(tx: &Transaction<'_>, expected: i64, state: &ProjectState) -> Result<i64, String> {
        Self::save_payload_in_transaction(tx, expected, state, None)
    }

    fn save_payload_in_transaction(
        tx: &Transaction<'_>, expected: i64, state: &ProjectState, reviewed_payload: Option<(&str, &str)>,
) -> Result<i64, String> {
        if expected != 0 {
            locks::require_writable_in(tx, &state.document.input.project.id)?;
        }
        Self::store_revision(tx, expected, state, reviewed_payload)
    }

    // Startup repairs preserve existing locks, including a check-out. A stale copy cannot replace the new head.
    fn store_revision(
        tx: &Transaction<'_>, expected: i64, state: &ProjectState, reviewed_payload: Option<(&str, &str)>,
) -> Result<i64, String> {
        // The one funnel every project save passes (single, group, copy, rename, EPS, checkout): a deferred open's
        // placeholder text is never stored, whichever command or route built the state.
        sam_domain::deferred_text::require_none(&state.document)?;
        calendars::validate_bindings(tx, state)?;
        if !state.document.interproject_relationships.is_empty() && Self::baseline_archives_exist(tx)? {
            let owner = &state.document.input.project.id;
            let peers = state.document.interproject_relationships.iter()
.flat_map(|link| [&link.predecessor.project, &link.successor.project])
.filter(|peer| *peer != owner).collect::<std::collections::BTreeSet<_>>();
            for peer in peers {
                Self::require_active_project(tx, peer)?;
            }
        }
        sam_domain::expenses::validate(&state.document)?;
        sam_domain::activity_steps::validate_document(&state.document)?;
        sam_domain::activity_details::validate(&state.document)?;
        sam_domain::resource_details::validate(&state.document)?;
        sam_domain::resource_usage::validate_document(&state.document)?;
        sam_domain::resource_cost_accounts::validate(&state.document)?;
        sam_domain::finance::validate(&state.document)?;
        sam_domain::global_change::validate_document(&state.document)?;
        sam_domain::thresholds::validate_document(&state.document)?;
        sam_domain::summaries::validate_state(&state.summaries)?; sam_domain::reflections::validate_state(&state.reflections)?;
        sam_domain::activity_codes::validate_document(&state.document)?;
        sam_domain::structure_codes::validate_document(&state.document)?;
        sam_domain::subject_udf::validate_document(&state.document)?;
        sam_domain::activity_udf::validate_document(&state.document)?;
        sam_domain::activity_notebook::validate_document(&state.document)?;
        sam_domain::project_issues::validate_document(&state.document)?;
        sam_domain::risk::validate_document(&state.document)?;
        sam_domain::project_record::validate_document(&state.document)?;
        sam_domain::wbs_category::validate_categories(&state.document)?;
        sam_domain::wbs_details::validate(&state.document)?;
        state.activity_layouts.validate()?;
        sam_domain::earned_value::validate_saved(state)?;
        state.validate_leveling_options()?;
        sam_domain::baselines::validate(state)?;
        if expected == 0 {
            sam_domain::baselines::require_readable_admission(state)?;
        }
        let doc = &state.document;
        if expected < 0
            || doc.schema_version != 1
            || doc.input.project.id.trim().is_empty()
            || doc.name.trim().is_empty()
        {
            return Err("Invalid project identity, document version or expected revision".into());
        }
        let generated;
        let (payload, digest) = match reviewed_payload {
            Some(payload) => payload,
            None => {
                let text = serde_json::to_string(state).map_err(error)?;
                let checksum = sha256(text.as_bytes());
                generated = (text, checksum);
                (generated.0.as_str(), generated.1.as_str())
            }
        };
        if payload.len() > MAX_PROJECT_JSON_BYTES
            || payload.len().saturating_sub(doc.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES
        {
            return Err(format!("Project data exceeds the {MAX_PROJECT_DATA_MIB} MiB storage limit"));
        }
        let revision = expected.checked_add(1).ok_or("Revision limit reached")?;
        Self::require_revision(tx, expected, &doc.input.project.id)?;
        fault_point!("sqlite:before-write")?;
        // Existing unreadable capsules remain recoverable without legitimizing a
        // newly injected/altered bad capsule. Historical recovery uses exact bytes.
        let mut unverified: Vec<_> = state
.baselines
.iter()
.filter_map(|(id, b)| {
                b.verify(id, &doc.input.project.id)
.err()
.map(|problem| (id, b, problem))
            })
.collect();
        if !unverified.is_empty() {
            let mut q = tx.prepare("SELECT revision,payload,sha256 FROM revisions WHERE project_id=?1 ORDER BY revision DESC").map_err(error)?;
            let mut rows = q.query([&doc.input.project.id]).map_err(error)?;
            while !unverified.is_empty() {
                let Some(row) = rows.next().map_err(error)? else {
                    break;
                };
                let revision: i64 = row.get(0).map_err(error)?;
                let payload: String = row.get(1).map_err(error)?;
                let digest: String = row.get(2).map_err(error)?;
                let saved_as = project_rename::identity_at(tx, &doc.input.project.id, revision)?;
                if let Ok(old) = unpack_history(payload).and_then(|payload| decode(tx, payload, digest, &saved_as)) {
                    unverified.retain(|(id, b, _)| old.baselines.get(*id) != Some(*b));
                }
            }
            if let Some((_, _, problem)) = unverified.into_iter().next() {
                return Err(problem);
            }
        }
        let sources = attachments(doc);
        let compact;
        let payload = if sources.iter().any(Option::is_some) {
            compact = Slots::inspect(payload)?.detach(doc)?;
            Self::ensure_schema_in(tx, XER_SOURCE_LIMIT_SCHEMA)?;
            for source in sources.into_iter().flatten() {
                tx.execute(
                    "INSERT INTO xer_sources(sha256,bytes) VALUES (?1,?2) ON CONFLICT(sha256) DO NOTHING",
                    params![source.sha256, source.bytes],
).map_err(error)?;
                let matches: bool = tx.query_row(
                    "SELECT bytes=?2 FROM xer_sources WHERE sha256=?1",
                    params![source.sha256, source.bytes], |row| row.get(0),
).map_err(error)?;
                if !matches {
                    return Err("Retained XER conflicts with its stored SHA-256".into());
                }
            }
            compact.as_str()
        } else {
            payload
        };
        // The history copy is deflated while the head row is written.
        let (packed, head) = std::thread::scope(|scope| {
            let packer = std::thread::Builder::new().stack_size(8 << 20).spawn_scoped(scope, || pack_history(payload).into_owned());
            let head = (|| -> Result<(), String> {
            if expected == 0 {
                tx.execute(
                    "INSERT INTO projects VALUES (?1,?2,?3,?4,?5)",
                    params![doc.input.project.id, doc.name, revision, payload, digest],
)
.map_err(error)?;
            } else {
                let count = tx.execute("UPDATE projects SET name=?1,revision=?2,payload=?3,sha256=?4 WHERE project_id=?5 AND revision=?6",
                    params![doc.name,revision,payload,digest,doc.input.project.id,expected]).map_err(error)?;
                if count != 1 {
                    return Err("Save conflict; no changes committed".into());
                }
            }
                Ok(())
            })();
            let packed = match packer {
                Ok(handle) => handle.join().unwrap_or_else(|_| pack_history(payload).into_owned()),
                Err(_) => pack_history(payload).into_owned(),
            };
            (packed, head)
        });
        head?;
        fault_point!("sqlite:after-head-write")?;
        if packed.starts_with(HISTORY_DEFLATE_PREFIX) {
            Self::ensure_schema_in(tx, PACKED_HISTORY_SCHEMA)?;
        }
        tx.execute(
            "INSERT INTO revisions VALUES (?1,?2,?3,?4)",
            params![doc.input.project.id, revision, packed, digest],
)
.map_err(error)?;
        for (role, source) in ["active", "original"].into_iter().zip(sources) {
            if let Some(source) = source {
                tx.execute(
                    "INSERT INTO revision_xer_sources(project_id,revision,role,sha256) VALUES (?1,?2,?3,?4)",
                    params![doc.input.project.id, revision, role, source.sha256],
).map_err(error)?;
            }
        }
        fault_point!("sqlite:after-history-write")?;
        Ok(revision)
    }
    /// A consistent SQLite backup, not a copy of a possibly incomplete WAL database.
    ///
    /// The copy is made under a temporary name beside the new file and given its own name only when it is complete and
    /// checked, so a program stopped half way leaves no partial backup under the final name. It is written in the
    /// ordinary single-file form (no -wal or -shm file beside it). An existing file is never replaced.
    pub fn backup(&self, path: &Path) -> Result<(), String> {
        sam_domain::safe_files::check_output_path(path)?;
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(sam_domain::file_messages::cannot_create(path, &std::io::Error::from(std::io::ErrorKind::AlreadyExists)));
        }
        let (staged, file) = sam_domain::safe_files::create_staged(path)?;
        drop(file);
        if let Err(reason) = self.backup_into(&staged) {
            remove_with_sidecars(&staged);
            return Err(reason);
        }
        sam_domain::safe_files::publish_staged(&staged, path)
    }
    fn backup_into(&self, path: &Path) -> Result<(), String> {
        let mut destination =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| open_failure(path, &e))?;
        {
            let backup =
                rusqlite::backup::Backup::new(&self.connection, &mut destination).map_err(error)?;
            if backup.step(-1).map_err(error)? != rusqlite::backup::StepResult::Done {
                return Err("Backup could not acquire a consistent snapshot. Nothing was written; try again.".into());
            }
        }
        let check: String = destination
.query_row("PRAGMA integrity_check", [], |r| r.get(0))
.map_err(error)?;
        if check != "ok" {
            return Err(format!("Backup integrity check failed: {check}"));
        }
        // "Verified" includes the saved records: their count and content must match the workspace's.
        self.verify_records_copied(&destination)?;
        // One file: a copy of a workspace in write-ahead mode would otherwise ask for -wal and -shm files beside it.
        let _mode: String = destination.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0)).map_err(error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn opening_cleans_abandoned_markers_but_keeps_live_builds_and_other_files() {
        let db = path("markers");
        drop(Workspace::create(&db).unwrap());
        let marker = |tag: &str| db.with_file_name(format!("{}.base-{tag}.building", db.file_name().unwrap().to_string_lossy()));
        let dead = marker("deadbeef00000000");
        let live = marker("0123456789abcdef");
        let other = marker("notes");
        for file in [&dead, &live, &other] {
            std::fs::write(file, "21").unwrap();
        }
        let builder = std::fs::File::open(&live).unwrap();
        builder.lock_shared().unwrap();
        drop(Workspace::open_read_only(&db).unwrap());
        assert!(!dead.exists() && live.exists() && other.exists());
        drop(builder);
        drop(Workspace::open(&db).unwrap());
        assert!(!live.exists() && other.exists());
        let _ = std::fs::remove_file(other);
        let _ = std::fs::remove_file(db);
    }

    #[test]
    fn large_history_payloads_are_stored_deflated_and_read_back_exactly() {
        let small = "{\"a\":1}".to_owned();
        assert_eq!(super::pack_history(&small), small);
        let large = format!("{{\"rows\":[{}]}}", "{\"id\":\"ACT-0001\",\"name\":\"Pour footing\"},".repeat(60_000));
        let packed = super::pack_history(&large).into_owned();
        assert!(packed.starts_with("sam-z1:") && packed.len() < large.len() / 4);
        assert_eq!(super::unpack_history(packed.clone()).unwrap(), large);
        assert_eq!(super::unpack_history(small.clone()).unwrap(), small);
        assert!(super::unpack_history(format!("{}x!", &packed[..40])).is_err());
    }
    #[test]
    fn a_deferred_open_still_refuses_a_workspace_that_fails_its_integrity_check() {
        let file = path("deferred-integrity");
        let mut store = Workspace::create(&file).unwrap();
        let id = sample().document.input.project.id.clone();
        store.save(0, &sample()).unwrap();
        drop(store);
        // An untouched workspace opens and loads through the deferred open.
        let ok = Workspace::open_read_only_deferred(&file).unwrap();
        assert_eq!(ok.load(&id).unwrap().revision, 1);
        drop(ok);
        // Cut pages off the end of the file (inside the stored project rows): the check that runs beside the decode,
        // and a plain open, both refuse, and no project is returned.
        let length = std::fs::metadata(&file).unwrap().len();
        assert!(length > 16384, "the sample workspace is too small to cut: {length}");
        std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(length - 8192).unwrap();
        let _ = std::fs::remove_file(file.with_extension("db-wal"));
        let refused = Workspace::open_read_only_deferred(&file).and_then(|w| w.load(&id).map(|_| ()));
        assert!(refused.is_err(), "a damaged workspace was accepted");
        // The ordinary open refuses it too, so the two agree.
        assert!(Workspace::open_read_only(&file).and_then(|w| w.load(&id).map(|_| ())).is_err());
    }
    fn base_for(label: &str) -> export_base::NewExportBase {
        export_base::NewExportBase {
            mode: "calculated".into(), version: "25.12 or later".into(), obs_sha256: "obs".into(), engine_sha256: "engine".into(),
            state_digest: "digest".into(), report: "{}".into(), bytes: format!("XER {label}").into_bytes(),
        }
    }

    #[test]
    fn a_stored_export_base_is_served_only_for_the_exact_head_it_was_saved_with() {
        let file = path("export-base");
        let mut store = Workspace::create(&file).unwrap();
        let state = sample();
        let id = state.document.input.project.id.clone();
        let payload = serde_json::to_string(&state).unwrap();
        assert!(store.export_base(&id).unwrap().is_none(), "an older schema holds no base");
        let revision = store.save_serialized_with_export_base(0, &state, &payload, || Some(base_for("one"))).unwrap();
        assert_eq!(store.schema_status().unwrap().version, EXPORT_BASE_SCHEMA);
        // A build from before schema 6 refuses the workspace as unsupported.
        assert!(!(SCHEMA..=PACKED_HISTORY_SCHEMA).contains(&EXPORT_BASE_SCHEMA));
        let base = store.export_base(&id).unwrap().expect("the base belongs to the head");
        assert_eq!((base.revision, base.bytes.as_slice()), (revision, b"XER one".as_slice()));
        // Altered bytes fail their own digest.
        store.connection.execute("UPDATE export_base SET bytes=?1", [b"XER two".to_vec()]).unwrap();
        assert!(store.export_base(&id).unwrap().is_none(), "altered bytes were served");
        store.connection.execute("UPDATE export_base SET bytes=?1", [b"XER one".to_vec()]).unwrap();
        assert!(store.export_base(&id).unwrap().is_some());
        // An altered stamp (the head digest) is not the head.
        store.connection.execute("UPDATE export_base SET head_sha256='0'", []).unwrap();
        assert!(store.export_base(&id).unwrap().is_none(), "a stamp that is not the head's was served");
        store.connection.execute("UPDATE export_base SET head_sha256=(SELECT sha256 FROM projects)", []).unwrap();
        assert!(store.export_base(&id).unwrap().is_some());
        // Any later save makes the base stale (a new head), also one that stores none.
        let mut next = state.clone();
        next.document.name.push('!');
        let later = serde_json::to_string(&next).unwrap();
        store.save_serialized_with_export_base(revision, &next, &later, || None).unwrap();
        assert!(store.export_base(&id).unwrap().is_none(), "a base of an earlier revision was served");
        let plain = {
            store.save(revision + 1, &state).unwrap()
        };
        assert!(plain > revision && store.export_base(&id).unwrap().is_none());
    }

    #[test]
    fn packed_history_moves_the_workspace_to_a_schema_older_builds_refuse() {
        let file = path("packed-schema");
        let mut store = Workspace::create(&file).unwrap();
        let before = store.schema_status().unwrap();
        assert!(before.version < PACKED_HISTORY_SCHEMA && before.pending.iter().any(|p| p.contains("deflated")));
        let tx = store.connection.transaction().unwrap();
        Workspace::ensure_schema_in(&tx, PACKED_HISTORY_SCHEMA).unwrap();
        tx.commit().unwrap();
        assert_eq!(store.schema_status().unwrap().version, PACKED_HISTORY_SCHEMA);
        // The range of schemas the build before this change accepted ends at the XER source limit schema.
        assert!(!(SCHEMA..=XER_SOURCE_LIMIT_SCHEMA).contains(&PACKED_HISTORY_SCHEMA));
        drop(store);
        // This build still opens it; a build that does not know schema 5 refuses it as unsupported, as it refuses any newer one.
        assert!(Workspace::open(&file).is_ok());
        let future = Connection::open(&file).unwrap();
        future.execute_batch("PRAGMA user_version=8").unwrap();
        drop(future);
        let refused = Workspace::open(&file).err().unwrap();
        assert!(refused.contains("not a supported SAM workspace") && refused.contains("schema 8"), "{refused}");
    }
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn source_bytes_are_shared_by_roles_and_revisions_and_survive_backup() {
        let mut state = sample();
        let file = path("source-dedup");
        let backup = path("source-dedup-backup");
        let id = state.document.input.project.id.clone();
        let bytes = vec![b'x'; (2 << 20) + 11];
        let source = sam_domain::workspace::XerSource {
            encoding: "windows1252".into(),
            sha256: sha256(&bytes),
            bytes,
        };
        state.document.source_xer = Some(source.clone());
        state.document.original_source_xer = Some(source);
        let first = serde_json::to_string(&state).unwrap();
        let mut store = Workspace::create(&file).unwrap();
        assert_eq!(store.save(0, &state).unwrap(), 1);
        state.document.name = "Revised project".into();
        let second = serde_json::to_string(&state).unwrap();
        assert_eq!(store.save(1, &state).unwrap(), 2);
        let blobs: i64 = store.connection.query_row("SELECT count(*) FROM xer_sources", [], |r| r.get(0)).unwrap();
        let links: i64 = store.connection.query_row("SELECT count(*) FROM revision_xer_sources", [], |r| r.get(0)).unwrap();
        assert_eq!((blobs, links), (1, 4));
        assert_eq!(store.revision_payload(&id, 1).unwrap(), first);
        assert_eq!(store.revision_payload(&id, 2).unwrap(), second);
        assert_eq!(state_digest(&store.load(&id).unwrap().state).unwrap(), sha256(second.as_bytes()));
        store.backup(&backup).unwrap();
        let restored = Workspace::open_read_only(&backup).unwrap();
        assert_eq!(restored.revision_payload(&id, 1).unwrap(), first);
        store.connection.execute("UPDATE xer_sources SET bytes = X'61'", []).unwrap();
        assert!(store.load_revision(&id, 1).err().unwrap().contains("SHA-256"));
    }

    #[test]
    fn historical_inline_arrays_keep_their_exact_revision_payload_after_a_save() {
        let state = sample();
        let id = &state.document.input.project.id;
        let mut historical = serde_json::to_value(&state).unwrap();
        let bytes = b"old bytes";
        historical["document"]["source_xer"] = serde_json::json!({
            "encoding": "utf8", "sha256": sha256(bytes), "bytes": bytes,
        });
        let inline = serde_json::to_string(&historical).unwrap();
        let mut store = Workspace::create(&path("source-legacy-array")).unwrap();
        store.save(0, &state).unwrap();
        for table in ["projects", "revisions"] {
            store.connection.execute(
                &format!("UPDATE {table} SET payload=?1,sha256=?2 WHERE project_id=?3"),
                params![inline, sha256(inline.as_bytes()), id],
).unwrap();
        }
        let mut state = store.load(id).unwrap().state;
        state.document.name = "After inline revision".into();
        assert_eq!(store.save(1, &state).unwrap(), 2);
        assert_eq!(store.revision_payload(id, 1).unwrap(), inline);
        assert_eq!(store.load(id).unwrap().state.document.source_xer.unwrap().bytes, bytes);
    }
    pub(super) fn path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "sam-storage-{label}-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
))
    }
    pub(super) fn sample() -> ProjectState {
        let input = serde_json::from_str(include_str!(
            "../../../tests/fixtures/first-schedule/input-before.json"
))
.unwrap();
        let settings = serde_json::from_str(include_str!(
            "../../../tests/fixtures/first-schedule/settings.json"
))
.unwrap();
        ProjectState {
            file_dates_v1: None,
            last_schedule_v1: None,
            compat_conversion_v2: None,
            activity_planned_finishes: Default::default(),
            check_schedule: None,
            performance_inputs: None,
            activity_layouts: Default::default(),
            baselines: Default::default(),
            baseline_assignments: Default::default(),
            accepted_leveling: None,
            leveling_options: None,
            requires_leveling_options_review: false,
            summaries: vec![],
            reflections: vec![],
            document: sam_domain::workspace::ProjectDocument {
                native_compat: None,
                original_source_xer: None,
                assignment_pricing: None,
                interproject_relationships: vec![],
                activity_planned_finishes: Default::default(),
                activity_numbering: None,
                activity_expenses: vec![],
                activity_steps: vec![],
                activity_notes: vec![],
                activity_details: vec![],
                finance: vec![],
                global_changes: vec![],
                thresholds: vec![],
                resource_cost_accounts: vec![],
                resource_details: vec![],
                project_issues: vec![],
                project_risks: vec![],
                top_down: vec![],
                project_record: None,
                expense_categories: vec![],
                cost_accounts: vec![],
        activity_udf_definitions: vec![],
        activity_udf_values: vec![],
        activity_code_directory: vec![],
        structure_codes: vec![],
        subject_udfs: vec![],
        activity_code_assignments: vec![],
                resource_directory: vec![],
                schema_version: 1,
                source_xer: None,
                activity_source_codes: Default::default(),
                wbs_source_codes: Default::default(),
                adopted_families: Default::default(),
                source_project_ids: Default::default(),
                activity_guids: Default::default(),
                name: "Reference".into(),
                input,
                settings,
                activity_names: Default::default(),
                wbs_names: Default::default(),
                wbs_categories: Default::default(),
                wbs_details: None,
            },
            calculation: None,
            prior_options_schedule_v1: None,
        }
    }
    #[test]
    fn check_schedule_preferences_are_separate_and_conflict_checked() {
        let path = path("check-schedule-separate");
        let mut first = Workspace::create(&path).unwrap();
        let state = sample();
        first.save(0, &state).unwrap();
        let mut second = Workspace::open(&path).unwrap();
        assert!(first.check_schedule_settings("SAMREF-001").unwrap().is_none());
        let mut options = sam_domain::check_schedule::Settings::default();
        options.dangling.enabled[0] = true;
        let preview = first.preview_check_schedule_settings("SAMREF-001", 1, None, &options).unwrap();
        assert!(first.check_schedule_settings("SAMREF-001").unwrap().is_none());
        options.dangling.targets[0] = "8".into();
        assert!(first.commit_check_schedule_settings("SAMREF-001", 1, None, &options, &preview).is_err());
        assert!(first.check_schedule_settings("SAMREF-001").unwrap().is_none());
        let approved = first.preview_check_schedule_settings("SAMREF-001", 1, None, &options).unwrap();
        let mut read_only = Workspace::open_read_only(&path).unwrap();
        assert!(read_only.commit_check_schedule_settings("SAMREF-001", 1, None, &options, &approved).is_err());
        assert!(first.check_schedule_settings("SAMREF-001").unwrap().is_none());
        let other_holder = format!("{}-other-holder", locks::local_actor());
        second.take_project_lock("SAMREF-001", locks::LockKind::Exclusive, &other_holder).unwrap();
        assert!(first.commit_check_schedule_settings("SAMREF-001", 1, None, &options, &approved).is_err());
        assert!(first.check_schedule_settings("SAMREF-001").unwrap().is_none());
        second.release_project_lock("SAMREF-001", &other_holder, false).unwrap();
        let version = first.commit_check_schedule_settings("SAMREF-001", 1, None, &options, &approved).unwrap();
        assert!(second.commit_check_schedule_settings("SAMREF-001", 1, None, &options, &approved).is_err());
        options.large_float = "44 d".into();
        let approved = second.preview_check_schedule_settings("SAMREF-001", 1, Some(&version), &options).unwrap();
        second.commit_check_schedule_settings("SAMREF-001", 1, Some(&version), &options, &approved).unwrap();
        assert_eq!(first.load("SAMREF-001").unwrap().revision, 1);
        assert_eq!(first.check_schedule_settings("SAMREF-001").unwrap().unwrap().0, options);
        let saved = first.check_schedule_settings("SAMREF-001").unwrap().unwrap();
        let approval = first.preview_check_schedule_settings("SAMREF-001", 1, Some(&saved.1), &options).unwrap();
        first.save(1, &state).unwrap();
        assert!(first.commit_check_schedule_settings("SAMREF-001", 1, Some(&saved.1), &options, &approval).is_err());
        assert_eq!(second.check_schedule_settings("SAMREF-001").unwrap().unwrap(), saved);
    }
    #[test]
    fn check_schedule_settings_survive_workspace_reopen_and_legacy_absence() {
        let path = path("check-schedule");
        let mut workspace = Workspace::create(&path).unwrap();
        let mut state = sample();
        assert!(!serde_json::to_string(&state).unwrap().contains("check_schedule"));
        workspace.save(0, &state).unwrap();
        assert!(workspace.load("SAMREF-001").unwrap().state.check_schedule.is_none());
        let mut settings = sam_domain::check_schedule::Settings::default();
        settings.enabled[0] = true;
        settings.large_float = "44 d".into();
        state.check_schedule = Some(settings.clone());
        workspace.save(1, &state).unwrap();
        drop(workspace);
        let reopened = Workspace::open(&path).unwrap();
        assert_eq!(reopened.load("SAMREF-001").unwrap().state.check_schedule, Some(settings));
    }
    #[test]
    fn concurrent_save_and_failed_history_insert_never_lose_head() {
        let path = path("atomic");
        let mut a = Workspace::create(&path).unwrap();
        let mut state = sample();
        assert_eq!(a.save(0, &state).unwrap(), 1);
        let mut b = Workspace::open(&path).unwrap();
        state.document.name = "Changed".into();
        assert_eq!(a.save(1, &state).unwrap(), 2);
        assert!(b.save(1, &sample()).unwrap_err().contains("conflict"));
        a.connection.execute_batch("CREATE TRIGGER fail_history BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'injected disk-write failure'); END;").unwrap();
        state.document.name = "Must roll back".into();
        assert!(a.save(2, &state).is_err());
        assert_eq!(b.load("SAMREF-001").unwrap().state.document.name, "Changed");
        assert_eq!(b.history("SAMREF-001").unwrap(), vec![2, 1]);
    }
    #[test]
    fn backup_reopens_and_corruption_is_rejected() {
        let mut a = Workspace::create(&path("backup-source")).unwrap();
        a.save(0, &sample()).unwrap();
        let backup = path("backup");
        a.backup(&backup).unwrap();
        assert!(a.backup(&backup).is_err());
        let b = Workspace::open(&backup).unwrap();
        assert_eq!(b.load("SAMREF-001").unwrap().revision, 1);
        a.connection
.execute("UPDATE projects SET payload='{}'", [])
.unwrap();
        assert!(a.load("SAMREF-001").is_err());
        assert!(a.load_revision("SAMREF-001", 1).is_ok());
    }
    #[test]
    fn foreign_database_and_future_schema_remain_untouched() {
        let p = path("foreign");
        let c = Connection::open(&p).unwrap();
        c.execute_batch("CREATE TABLE precious(value TEXT); INSERT INTO precious VALUES ('keep');")
.unwrap();
        drop(c);
        let bytes = std::fs::read(&p).unwrap();
        assert!(Workspace::open(&p).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), bytes);
        let a = Workspace::create(&path("future")).unwrap();
        a.connection
.execute_batch("PRAGMA user_version=999")
.unwrap();
        assert!(Workspace::open(a.path()).is_err());
        assert!(Workspace::create(&p).is_err());
    }
}

/// Fault matrix for the SQLite save (test-only build: `--features fault-injection`).
/// Every failure point is armed in turn on a single save and on a two-project group save. After each,
/// a fresh connection must find the stored rows byte for byte equal to the rows before the save, or
/// equal to the rows the approved state produces, with a history that has no gap or duplicate.
#[cfg(all(test, feature = "fault-injection"))]
mod fault_matrix {
    use super::fault::{arm, disarm, Mode};
    use super::tests::{path, sample};
    use super::*;

    type Rows = Vec<(String, i64, String, String)>;

    fn rows(path: &Path) -> (Rows, Rows) {
        let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut heads = c.prepare("SELECT project_id,revision,payload,sha256 FROM projects ORDER BY 1").unwrap();
        let heads = heads.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(Result::unwrap).collect();
        let mut hist = c.prepare("SELECT project_id,revision,payload,sha256 FROM revisions ORDER BY 1,2").unwrap();
        let hist = hist.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(Result::unwrap).collect();
        (heads, hist)
    }

    fn named(id: &str) -> ProjectState {
        let mut state = sample();
        state.document.input.project.id = id.into();
        state.document.name = format!("{id} before");
        state
    }

    fn history_is_gapless(history: &Rows) {
        let mut last: Option<(&str, i64)> = None;
        for (id, revision, _, digest) in history {
            assert_eq!(digest, &sha256(history.iter().find(|r| &r.0 == id && r.1 == *revision).unwrap().2.as_bytes()));
            match last {
                Some((previous, number)) if previous == id => assert_eq!(*revision, number + 1, "gap or duplicate in {id}"),
                _ => assert_eq!(*revision, 1, "history of {id} must start at 1"),
            }
            last = Some((id, *revision));
        }
    }

    const POINTS: [(&str, bool); 5] = [
        ("sqlite:before-write", false),
        ("sqlite:after-head-write", false),
        ("sqlite:after-history-write", false),
        ("sqlite:before-commit", false),
        ("sqlite:after-commit", true),
    ];

    #[test]
    fn single_save_leaves_exactly_the_old_or_the_new_state() {
        for (point, lands) in POINTS {
            let db = path(&format!("fault-single-{}", point.replace(':', "-")));
            let mut workspace = Workspace::create(&db).unwrap();
            let mut state = named("FAULT-1");
            assert_eq!(workspace.save(0, &state).unwrap(), 1);
            let before = rows(&db);
            state.document.name = "FAULT-1 after".into();
            arm(point, Mode::Error);
            let refused = workspace.save(1, &state).unwrap_err();
            disarm();
            drop(workspace);
            let fresh = Workspace::open(&db).unwrap();
            let after = rows(&db);
            history_is_gapless(&after.1);
            if lands {
                assert!(refused.starts_with("The save finished and is stored"), "{point}: {refused}");
                assert_eq!(after.0.len(), 1);
                assert_eq!(after.0[0].1, 2);
                assert_eq!(after.0[0].2, serde_json::to_string(&state).unwrap(), "{point}: head is the approved state byte for byte");
                assert_eq!(after.1[..1], before.1[..], "{point}: revision 1 untouched");
                assert_eq!(after.1.len(), 2);
                assert_eq!(after.1[1].2, after.0[0].2);
                assert_eq!(fresh.load("FAULT-1").unwrap().revision, 2);
            } else {
                assert!(refused.starts_with("The save did not finish") || refused.starts_with("Injected fault"), "{point}: {refused}");
                assert_eq!(after, before, "{point}: the stored rows equal the rows before the save, byte for byte");
                assert_eq!(fresh.load("FAULT-1").unwrap().revision, 1);
            }
        }
    }

    #[test]
    fn failures_inside_the_transaction_name_the_old_state_when_the_commit_step_fails() {
        let db = path("fault-wording");
        let mut workspace = Workspace::create(&db).unwrap();
        let mut state = named("FAULT-W");
        workspace.save(0, &state).unwrap();
        state.document.name = "changed".into();
        arm("sqlite:before-commit", Mode::Error);
        let refused = workspace.save(1, &state).unwrap_err();
        disarm();
        assert!(refused.contains("still at revision 1, exactly as before"), "{refused}");
        assert!(refused.contains("fresh Preview"), "{refused}");
        assert_eq!(workspace.save_status("FAULT-W", 1, None).unwrap().sentence().split(':').next(), Some("Not saved"));
    }

    #[test]
    fn group_save_is_all_or_nothing_at_every_point() {
        let mut points: Vec<(&str, bool)> = POINTS.to_vec();
        points.push(("sqlite:group-after-member", false));
        for (point, lands) in points {
            let db = path(&format!("fault-group-{}", point.replace(':', "-")));
            let mut workspace = Workspace::create(&db).unwrap();
            let (mut a, mut b) = (named("FAULT-A"), named("FAULT-B"));
            workspace.create_projects([&a, &b]).unwrap();
            let before = rows(&db);
            a.document.name = "A after".into();
            b.document.name = "B after".into();
            arm(point, Mode::Error);
            let refused = workspace.save_project_group([(1, &a, true), (1, &b, true)]).unwrap_err();
            disarm();
            drop(workspace);
            let after = rows(&db);
            history_is_gapless(&after.1);
            if lands {
                assert!(refused.starts_with("The save finished and is stored"), "{point}: {refused}");
                assert!(after.0.iter().all(|head| head.1 == 2));
                assert_eq!(after.0[0].2, serde_json::to_string(&a).unwrap());
                assert_eq!(after.0[1].2, serde_json::to_string(&b).unwrap());
            } else {
                assert_eq!(after, before, "{point}: no member is saved, byte for byte");
            }
        }
    }

    #[test]
    fn a_resent_old_approval_after_the_head_moved_writes_nothing() {
        let db = path("fault-resend");
        let mut workspace = Workspace::create(&db).unwrap();
        let mut state = named("FAULT-R");
        workspace.save(0, &state).unwrap();
        state.document.name = "first".into();
        arm("sqlite:after-commit", Mode::Error);
        assert!(workspace.save(1, &state).is_err());
        disarm();
        let before = rows(&db);
        let refused = workspace.save(1, &state).unwrap_err();
        assert!(refused.contains("conflict"), "{refused}");
        assert_eq!(rows(&db), before);
    }
    #[test]
    fn saved_is_said_only_when_the_stored_head_is_the_approved_state() {
        // A's commit never lands (before COMMIT); B then stores a different change: head moves by one.
        let db = path("fault-whose");
        let mut workspace = Workspace::create(&db).unwrap();
        let mut a = named("FAULT-S");
        workspace.save(0, &a).unwrap();
        let mut b = a.clone();
        a.document.name = "A's rename".into();
        b.document.name = "B's rename".into();
        let (digest_a, digest_b) = (state_digest(&a).unwrap(), state_digest(&b).unwrap());
        arm("sqlite:before-commit", Mode::Error);
        assert!(workspace.save(1, &a).is_err());
        disarm();
        let unchanged = workspace.save_status("FAULT-S", 1, Some(&digest_a)).unwrap().sentence();
        assert!(unchanged.starts_with("Not saved:") && unchanged.contains("resent") == false && unchanged.contains("would also commit"), "{unchanged}");
        assert_eq!(workspace.save(1, &b).unwrap(), 2);
        let mine = workspace.save_status("FAULT-S", 1, Some(&digest_a)).unwrap().sentence();
        assert!(mine.starts_with("Not saved:") && mine.contains("Another change was saved since your Preview") && !mine.contains("Saved:"), "{mine}");
        let theirs = workspace.save_status("FAULT-S", 1, Some(&digest_b)).unwrap().sentence();
        assert!(theirs.starts_with("Saved:"), "{theirs}");
        let unknown = workspace.save_status("FAULT-S", 1, None).unwrap().sentence();
        assert!(unknown.starts_with("Not confirmed:") && !unknown.contains("Saved:"), "{unknown}");
        // A third save makes it "more than one save"; A's change is still not the head.
        let mut c = b.clone();
        c.document.name = "C's rename".into();
        workspace.save(2, &c).unwrap();
        let many = workspace.save_status("FAULT-S", 1, Some(&digest_a)).unwrap().sentence();
        assert!(many.starts_with("Not saved:") && many.contains("more than one save"), "{many}");
        // The resent old approval is refused and writes nothing.
        let before = rows(&db);
        assert!(workspace.save(1, &a).unwrap_err().contains("conflict"));
        assert_eq!(rows(&db), before);
        // A's own commit that landed is "Saved" by digest.
        let db2 = path("fault-landed");
        let mut w2 = Workspace::create(&db2).unwrap();
        let mut s2 = named("FAULT-L");
        w2.save(0, &s2).unwrap();
        s2.document.name = "landed".into();
        arm("sqlite:after-commit", Mode::Error);
        assert!(w2.save(1, &s2).is_err());
        disarm();
        assert!(w2.save_status("FAULT-L", 1, Some(&state_digest(&s2).unwrap())).unwrap().sentence().starts_with("Saved:"));
    }
}

#[cfg(test)]
mod save_status_tests {
    use super::*;

    #[test]
    fn the_sentence_never_calls_a_save_saved_from_revision_numbers_alone() {
        assert!(save_sentence("P", 4, 5, None).starts_with("Not confirmed:"));
        assert!(save_sentence("P", 4, 7, None).contains("more than one save"));
        assert!(save_sentence("P", 4, 5, Some(false)).starts_with("Not saved:"));
        assert!(save_sentence("P", 4, 5, Some(false)).contains("Another change was saved since"));
        assert!(save_sentence("P", 4, 5, Some(true)).starts_with("Saved:"));
        assert!(save_sentence("P", 4, 4, None).starts_with("Not saved:") && save_sentence("P", 4, 4, None).contains("would also commit"));
        assert!(save_sentence("P", 4, 2, Some(true)).contains("older than"));
    }

    #[test]
    fn the_approved_state_is_a_digest_or_a_saved_preview_file() {
        assert_eq!(approved_state_digest(&"AB".repeat(32)).unwrap(), "ab".repeat(32));
        assert!(approved_state_digest("D:/no/such/preview.json").is_err());
    }
}
