//! Records of the 0.4 features on a shared project (Schedule Health's deliberate marks, saved Time Impact Analyses,
//! submission records with the copy of the submitted schedule, and the pack settings).
//!
//! On a project in a local workspace they live in the workspace's own database (`crate::local_records`), so a backup or a
//! copy of the workspace carries them and two workspace files never share them. On a project on SAM's shared server they
//! live in the server's database, so the whole team sees them: one scheduler marks an item deliberate, records UP04 or
//! saves an analysis, and the next person sees it. The JSON bodies are the same in both places, so a project can move
//! between them.
//!
//! Every feature goes through `RecordStore`: `Local(workspace file)` or `Shared(a `SharedRecords` of one project)`.
//! The shared server's rules (what a name may be, how large a record may be, when a write is stale) are the pure
//! functions here, so the server, the in-memory stand-in used by the contract tests and the desktop all give the same
//! answers.
use crate::Result;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The largest body of one record, in bytes.
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// The largest attached file (a submission's schedule copy), in bytes. A request is limited to 16 MiB in all and a
/// file travels as text 4/3 its size, so 10 MiB is what fits.
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
/// The version of every record body this SAM reads; a body from a newer SAM is refused, never overwritten.
pub const BODY_VERSION: u64 = 1;
/// The longest name of a record.
pub const MAX_NAME_CHARS: usize = 256;

/// What a record is. The wire spelling is the one the server stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Schedule Health's deliberate marks of one project (one record, named `marks`).
    HealthMarks,
    /// One saved Time Impact Analysis, by its name.
    TimeImpact,
    /// One submission record, by the pack's name; the copy of the submitted schedule is its attached file.
    Submission,
    /// The project's Submission Pack settings (one record, named `settings`).
    PackSettings,
    /// One saved Window Analysis, by its name. Kept by a local workspace only (workspace-wide, project `""`): the shared
    /// server does not hold it, so it is not in `Kind::ALL`, the list the server parses.
    WindowAnalysis,
}

impl Kind {
    /// The kinds the shared server keeps.
    pub const ALL: [Kind; 4] = [Kind::HealthMarks, Kind::TimeImpact, Kind::Submission, Kind::PackSettings];
    /// The kinds a local workspace keeps in its own database.
    pub const LOCAL: [Kind; 5] = [Kind::HealthMarks, Kind::TimeImpact, Kind::Submission, Kind::PackSettings, Kind::WindowAnalysis];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::HealthMarks => "health-marks",
            Kind::TimeImpact => "time-impact",
            Kind::Submission => "submission",
            Kind::PackSettings => "pack-settings",
            Kind::WindowAnalysis => "window-analysis",
        }
    }

    /// A kind the shared server keeps, by its wire spelling.
    pub fn parse(text: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == text)
    }

    /// A kind a local workspace keeps, by its stored spelling.
    pub fn parse_local(text: &str) -> Option<Kind> {
        Kind::LOCAL.into_iter().find(|k| k.as_str() == text)
    }

    /// The words a person reads for it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::HealthMarks => "the deliberate marks",
            Kind::TimeImpact => "the saved analysis",
            Kind::Submission => "the submission record",
            Kind::PackSettings => "the pack settings",
            Kind::WindowAnalysis => "the saved Window Analysis",
        }
    }

    /// The one name a project has for a kind that holds a single record.
    pub fn fixed_name(self) -> Option<&'static str> {
        match self {
            Kind::HealthMarks => Some(MARKS_NAME),
            Kind::PackSettings => Some(SETTINGS_NAME),
            Kind::TimeImpact | Kind::Submission | Kind::WindowAnalysis => None,
        }
    }

    pub fn takes_attachment(self) -> bool {
        self == Kind::Submission
    }
}

pub const MARKS_NAME: &str = "marks";
pub const SETTINGS_NAME: &str = "settings";

/// A record as it travels between the server and the client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub kind: Kind,
    pub name: String,
    pub revision: i64,
    pub updated_by: String,
    /// UTC, `YYYY-MM-DD HH:MM`.
    pub updated_at: String,
    pub body: serde_json::Value,
    /// The size of the attached file, 0 when there is none.
    pub attachment_bytes: u64,
    /// The attached file, base64; present only when one record is read, never in a listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_base64: Option<String>,
}

/// The records of a project (optionally one kind), without their attached files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listing {
    pub project_id: String,
    pub role: String,
    pub records: Vec<Record>,
}

/// The answer to reading one record: `record` is none when there is not one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Read {
    pub record: Option<Record>,
}

/// Write one record: a new one (`expected_revision` none) or a replacement of the revision the writer read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteRequest {
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub expected_revision: Option<i64>,
    pub body: serde_json::Value,
    #[serde(default)]
    pub attachment_base64: Option<String>,
}

/// Delete one record, as the writer read it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteRequest {
    pub kind: Kind,
    pub name: String,
    pub expected_revision: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub kind: Kind,
    pub name: String,
    /// The revision now stored; 0 after a delete.
    pub revision: i64,
    pub message: String,
}

/// Why a write or delete is not made.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Invalid(String),
    Stale { current: i64, message: String },
}

/// The one decided write.
#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    Put { kind: Kind, name: String, revision: i64, body: serde_json::Value, attachment: Option<Vec<u8>> },
    Delete { kind: Kind, name: String, revision: i64 },
}

/// The current stored copy a plan is made against.
#[derive(Clone, Debug, PartialEq)]
pub struct Current {
    pub revision: i64,
    pub updated_by: String,
    pub updated_at: String,
}

pub fn encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn decode(text: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text.trim()).map_err(|_| "The attached file is not readable text-encoded data. Nothing was saved.".to_owned())
}

fn megabytes(bytes: usize) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// Check a name, and a kind's fixed name.
pub fn check_name(kind: Kind, name: &str) -> std::result::Result<(), String> {
    if let Some(fixed) = kind.fixed_name() {
        return if name == fixed { Ok(()) } else { Err(format!("{} has one record on a project, named {fixed}.", capital(kind.label()))) };
    }
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed != name {
        return Err("Name the record with 1 to 256 characters, with no space at the start or the end.".into());
    }
    if name.chars().count() > MAX_NAME_CHARS || name.chars().any(|c| if matches!(kind, Kind::Submission | Kind::TimeImpact | Kind::WindowAnalysis) { sam_domain::safe_files::is_hidden_or_control(c) } else { sam_domain::safe_files::is_disguising(c) }) {
        return Err("Name the record with 1 to 256 characters and no control, hidden, text-direction or look-alike space characters.".into());
    }
    Ok(())
}

/// Who keeps a record that is too large: the shared server's limits say so in its own words.
fn keeper(shared: bool) -> &'static str {
    if shared { "a shared record" } else { "a record" }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// Check a body: a JSON object not larger than the limit, saved by this SAM or an older one.
pub fn check_body(kind: Kind, body: &serde_json::Value) -> std::result::Result<(), String> {
    check_body_limit(kind, body, MAX_BODY_BYTES)
}

/// `check_body` with the largest body this store keeps (the shared server's limit, or a local workspace's own).
pub fn check_body_limit(kind: Kind, body: &serde_json::Value, max: usize) -> std::result::Result<(), String> {
    let Some(object) = body.as_object() else {
        return Err(format!("{} must be a JSON object. Nothing was saved.", capital(kind.label())));
    };
    let size = serde_json::to_vec(body).map_or(usize::MAX, |b| b.len());
    if size > max {
        return Err(format!("{} is {}; {} keeps up to {}. Nothing was saved.", capital(kind.label()), megabytes(size), keeper(max == MAX_BODY_BYTES), megabytes(max)));
    }
    if let Some(version) = object.get("version").and_then(serde_json::Value::as_u64)
        && version > BODY_VERSION
    {
        return Err(format!(
            "{} was saved by a newer SAM Scheduler (version {version}); this one reads version {BODY_VERSION}. Update SAM Scheduler to open it. Nothing was changed.",
            capital(kind.label())
));
    }
    Ok(())
}

/// How every stale refusal begins; a client that can merge safely (the marks) tests for it and reads again.
pub const STALE_PREFIX: &str = "Someone else changed this since you opened it";

pub fn is_stale(message: &str) -> bool {
    message.starts_with(STALE_PREFIX)
}

/// The plain refusal of a write made from an out-of-date read.
pub fn stale_message(kind: Kind, name: &str, now: Option<&Current>, creating: bool) -> String {
    match now {
        Some(c) if creating && kind == Kind::Submission => format!(
            "{name} is already recorded as a submission (by {} at {}). Choose another name for the pack.", c.updated_by, c.updated_at
),
        Some(c) => format!(
            "{STALE_PREFIX}: {} \"{name}\" was saved by {} at {} (revision {}). Open it again to see their change, then save yours.",
            kind.label(), c.updated_by, c.updated_at, c.revision
),
        None => format!("{STALE_PREFIX}: {} \"{name}\" has been removed. Open the list again.", kind.label()),
    }
}

/// Decide a write against what is stored now.
pub fn plan_write(current: Option<&Current>, request: &WriteRequest) -> std::result::Result<Write, Refusal> {
    plan_write_limits(current, request, MAX_BODY_BYTES, MAX_ATTACHMENT_BYTES)
}

/// `plan_write` with the largest body and attached file the store keeps. The shared server's limits are `MAX_BODY_BYTES`
/// and `MAX_ATTACHMENT_BYTES` (a request is limited in all); a local workspace has no request to bound and uses its own.
pub fn plan_write_limits(current: Option<&Current>, request: &WriteRequest, body_max: usize, attachment_max: usize) -> std::result::Result<Write, Refusal> {
    check_name(request.kind, &request.name).map_err(Refusal::Invalid)?;
    check_body_limit(request.kind, &request.body, body_max).map_err(Refusal::Invalid)?;
    let attachment = match &request.attachment_base64 {
        None => None,
        Some(_) if !request.kind.takes_attachment() => {
            return Err(Refusal::Invalid(format!("{} keeps no attached file.", capital(request.kind.label()))));
        }
        Some(text) => {
            // The encoded text is bounded first, so an oversized request is never decoded.
            if text.len() > attachment_max / 3 * 4 + 8 {
                return Err(Refusal::Invalid(format!("The schedule copy is larger than {} keeps ({}). Nothing was saved.", keeper(attachment_max == MAX_ATTACHMENT_BYTES), megabytes(attachment_max))));
            }
            let bytes = decode(text).map_err(Refusal::Invalid)?;
            if bytes.len() > attachment_max {
                return Err(Refusal::Invalid(format!(
                    "The schedule copy is {}; {} keeps up to {}. Nothing was saved.", megabytes(bytes.len()), keeper(attachment_max == MAX_ATTACHMENT_BYTES), megabytes(attachment_max)
)));
            }
            Some(bytes)
        }
    };
    match (current, request.expected_revision) {
        (None, None) => Ok(Write::Put { kind: request.kind, name: request.name.clone(), revision: 1, body: request.body.clone(), attachment }),
        (Some(c), Some(r)) if c.revision == r => Ok(Write::Put { kind: request.kind, name: request.name.clone(), revision: r + 1, body: request.body.clone(), attachment }),
        (Some(c), expected) => Err(Refusal::Stale { current: c.revision, message: stale_message(request.kind, &request.name, Some(c), expected.is_none()) }),
        (None, Some(_)) => Err(Refusal::Stale { current: 0, message: stale_message(request.kind, &request.name, None, false) }),
    }
}

/// Decide a delete against what is stored now.
pub fn plan_delete(current: Option<&Current>, request: &DeleteRequest) -> std::result::Result<Write, Refusal> {
    match current {
        Some(c) if c.revision == request.expected_revision => Ok(Write::Delete { kind: request.kind, name: request.name.clone(), revision: c.revision }),
        Some(c) => Err(Refusal::Stale { current: c.revision, message: stale_message(request.kind, &request.name, Some(c), false) }),
        None => Err(Refusal::Stale { current: 0, message: stale_message(request.kind, &request.name, None, false) }),
    }
}

/// The audit line of a write or delete, as the server stores it.
pub fn audit_text(write: &Write) -> String {
    match write {
        Write::Put { kind, name, revision, .. } if *revision == 1 => format!("Recorded {} \"{name}\" ({}).", kind.label(), kind.as_str()),
        Write::Put { kind, name, revision, .. } => format!("Changed {} \"{name}\" ({}), now revision {revision}.", kind.label(), kind.as_str()),
        Write::Delete { kind, name, .. } => format!("Removed {} \"{name}\" ({}).", kind.label(), kind.as_str()),
    }
}

/// One record as a client holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub name: String,
    pub revision: i64,
    pub updated_by: String,
    pub updated_at: String,
    pub body: serde_json::Value,
    /// The size of the attached file.
    pub attachment_bytes: u64,
    /// The attached file; filled by `read`, never by `list`.
    pub attachment: Option<Vec<u8>>,
}

impl Stored {
    pub fn from_wire(record: &Record) -> Result<Stored> {
        Ok(Stored {
            name: record.name.clone(),
            revision: record.revision,
            updated_by: record.updated_by.clone(),
            updated_at: record.updated_at.clone(),
            body: record.body.clone(),
            attachment_bytes: record.attachment_bytes,
            attachment: record.attachment_base64.as_deref().map(decode).transpose()?,
        })
    }
}

/// One project's shared records, as the desktop and the command line reach them (the lan client implements it).
/// Every method speaks plain words in its errors.
pub trait SharedRecords: Send + Sync {
    /// The records of one kind, without their attached files, by name.
    fn list(&self, kind: Kind) -> Result<Vec<Stored>>;
    /// One record with its attached file; none when there is not one.
    fn read(&self, kind: Kind, name: &str) -> Result<Option<Stored>>;
    /// Write one record: `expected_revision` none creates it (refused when it exists), `Some(r)` replaces revision `r`
    /// (refused when someone else has changed it). Returns the record as stored.
    fn write(&self, kind: Kind, name: &str, expected_revision: Option<i64>, body: &serde_json::Value, attachment: Option<&[u8]>) -> Result<Stored>;
    /// Delete one record as it was read.
    fn delete(&self, kind: Kind, name: &str, expected_revision: i64) -> Result<()>;
}

/// Where a project's records are kept: the local workspace's own database, or the shared server.
#[derive(Clone)]
pub enum RecordStore {
    /// The workspace file; the records are rows in its database (never files beside it).
    Local(PathBuf),
    /// The shared server's records of one project.
    Shared(Arc<dyn SharedRecords>),
}

impl RecordStore {
    pub fn local(workspace: &Path) -> Self {
        RecordStore::Local(workspace.to_path_buf())
    }

    pub fn shared(records: Arc<dyn SharedRecords>) -> Self {
        RecordStore::Shared(records)
    }

    /// The records of one project (a shared store is already one project's; `project` is ignored there). Use
    /// `crate::local_records::WORKSPACE_SCOPE` for the records that belong to a local workspace as a whole.
    pub fn records(&self, project: &str) -> Arc<dyn SharedRecords> {
        match self {
            RecordStore::Local(workspace) => Arc::new(crate::local_records::LocalRecords::new(workspace, project)),
            RecordStore::Shared(records) => Arc::clone(records),
        }
    }

    pub fn is_shared(&self) -> bool {
        matches!(self, RecordStore::Shared(_))
    }

    /// The workspace file of a local store.
    pub fn workspace(&self) -> Option<&Path> {
        match self {
            RecordStore::Local(path) => Some(path),
            RecordStore::Shared(_) => None,
        }
    }
}

impl std::fmt::Debug for RecordStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordStore::Local(path) => write!(f, "RecordStore::Local({})", path.display()),
            RecordStore::Shared(_) => write!(f, "RecordStore::Shared"),
        }
    }
}

/// The time now, UTC, labelled: `YYYY-MM-DD HH:MM UTC` (the one rule for every time a saved record carries).
pub fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string()
}

/// Read a record's body as the feature's type; a body that is not that type is refused in plain words.
pub fn parse_body<T: serde::de::DeserializeOwned>(kind: Kind, stored: &Stored) -> Result<T> {
    serde_json::from_value(stored.body.clone()).map_err(|e| format!("{} \"{}\" on the shared project is not readable by this SAM Scheduler ({e}).", capital(kind.label()), stored.name))
}

/// Write a feature's value as the record body (the same JSON the local file holds).
pub fn body_of<T: Serialize>(value: &T) -> Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

/// A stand-in for the shared server with the same rules (the planner above), in memory: the contract tests use it to
/// show a feature gives the same results through `Shared` as through `Local`, and that two people stay in step.
pub mod memory {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    type Book = BTreeMap<(Kind, String), (Stored, Option<Vec<u8>>)>;

    /// The server's table for one project.
    #[derive(Clone, Default)]
    pub struct MemoryServer {
        book: Arc<Mutex<Book>>,
    }

    /// One person's view of it.
    #[derive(Clone)]
    pub struct MemoryRecords {
        server: MemoryServer,
        who: String,
    }

    impl MemoryServer {
        pub fn new() -> Self {
            Self::default()
        }

        /// The records as this person reaches them.
        pub fn person(&self, who: &str) -> MemoryRecords {
            MemoryRecords { server: self.clone(), who: who.to_owned() }
        }

        /// As a `RecordStore` for this person.
        pub fn store(&self, who: &str) -> RecordStore {
            RecordStore::shared(Arc::new(self.person(who)))
        }

        pub fn len(&self) -> usize {
            self.book.lock().map_or(0, |b| b.len())
        }

        pub fn is_empty(&self) -> bool {
            self.len() == 0
        }
    }

    fn refuse(refusal: Refusal) -> String {
        match refusal {
            Refusal::Invalid(m) => m,
            Refusal::Stale { message, .. } => message,
        }
    }

    impl SharedRecords for MemoryRecords {
        fn list(&self, kind: Kind) -> Result<Vec<Stored>> {
            let book = self.server.book.lock().map_err(|_| "The records are busy.".to_owned())?;
            Ok(book.iter().filter(|((k, _), _)| *k == kind).map(|(_, (s, _))| Stored { attachment: None, ..s.clone() }).collect())
        }

        fn read(&self, kind: Kind, name: &str) -> Result<Option<Stored>> {
            let book = self.server.book.lock().map_err(|_| "The records are busy.".to_owned())?;
            Ok(book.get(&(kind, name.to_owned())).map(|(s, a)| Stored { attachment: a.clone(), ..s.clone() }))
        }

        fn write(&self, kind: Kind, name: &str, expected_revision: Option<i64>, body: &serde_json::Value, attachment: Option<&[u8]>) -> Result<Stored> {
            let mut book = self.server.book.lock().map_err(|_| "The records are busy.".to_owned())?;
            let key = (kind, name.to_owned());
            let current = book.get(&key).map(|(s, _)| Current { revision: s.revision, updated_by: s.updated_by.clone(), updated_at: s.updated_at.clone() });
            let request = WriteRequest { kind, name: name.to_owned(), expected_revision, body: body.clone(), attachment_base64: attachment.map(encode) };
            let Write::Put { revision, attachment, .. } = plan_write(current.as_ref(), &request).map_err(refuse)? else { return Err("Not a write.".into()) };
            let stored = Stored {
                name: name.to_owned(), revision, updated_by: self.who.clone(), updated_at: now(), body: body.clone(),
                attachment_bytes: attachment.as_ref().map_or(0, |a| a.len() as u64), attachment: None,
            };
            book.insert(key, (stored.clone(), attachment));
            Ok(stored)
        }

        fn delete(&self, kind: Kind, name: &str, expected_revision: i64) -> Result<()> {
            let mut book = self.server.book.lock().map_err(|_| "The records are busy.".to_owned())?;
            let key = (kind, name.to_owned());
            let current = book.get(&key).map(|(s, _)| Current { revision: s.revision, updated_by: s.updated_by.clone(), updated_at: s.updated_at.clone() });
            plan_delete(current.as_ref(), &DeleteRequest { kind, name: name.to_owned(), expected_revision }).map_err(refuse)?;
            book.remove(&key);
            Ok(())
        }
    }
}
