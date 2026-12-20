pub use crate::checkout_copy::CheckoutCopy;
use crate::{Workspace, decode_state, error, locks, materialize_payload};
use rusqlite::{Connection, TransactionBehavior, params};
use sam_domain::{baselines::BaselineSlot, sha256, workspace::ProjectState};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Identifies one published checkout, even when a project is released and checked out
/// again at the same revision by the same operator.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generation {
    pub id: String,
    pub selection: Baselines,
}

/// The exact origin head and lock observed during Preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub project: String,
    pub revision: i64,
    pub sha256: String,
    pub lock: Option<locks::Lock>,
    pub generation: Option<Generation>,
}

impl Source {
    pub fn check_out(&self, actor: &str) -> Result<locks::Lock, String> {
        let lock = locks::acquire(
            self.lock.as_ref(),
            &self.project,
            locks::LockKind::CheckedOut,
            actor,
            self.revision,
)
.map_err(|e| e.message())?;
        self.require_revision(lock.base_revision)?;
        if self
.lock
.as_ref()
.is_some_and(|current| current.kind == locks::LockKind::CheckedOut)
        {
            return Err("The project is already checked out. Use its existing copy or release the checkout.".into());
        }
        Ok(lock)
    }

    pub fn check_in(&self, actor: &str, expected: i64) -> Result<(), String> {
        locks::check_in(self.lock.as_ref(), actor, self.revision).map_err(|e| e.message())?;
        self.require_revision(expected)
    }

    pub fn require_copy(
        &self,
        generation: Option<&str>,
        selection: &Baselines,
) -> Result<(), String> {
        let valid = match &self.generation {
            Some(saved) => Some(saved.id.as_str()) == generation && &saved.selection == selection,
            None => generation.is_none() && *selection == Baselines::All,
        };
        if !valid {
            return Err(
                "The copy belongs to a different checkout or its baseline selection changed."
.into(),
);
        }
        Ok(())
    }

    fn require_revision(&self, expected: i64) -> Result<(), String> {
        if expected != self.revision {
            return Err(locks::Refusal::Stale {
                base_revision: expected,
                head: self.revision,
            }
.message());
        }
        Ok(())
    }
}

/// All is the existing SAM default. An explicit empty list carries no baselines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Baselines {
    #[default]
    All,
    Selected(BTreeSet<String>),
}

impl Baselines {
    /// A blank or "all" preserves the full-copy default. "none" or comma-separated IDs is explicit.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim() {
            "" | "all" => Ok(Self::All),
            "none" => Ok(Self::Selected(BTreeSet::new())),
            ids => {
                let ids = ids.split(',').map(str::trim);
                let mut selected = BTreeSet::new();
                for id in ids {
                    if id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                        return Err(
                            "Choose all, none, or comma-separated baseline IDs from Preview."
.into(),
);
                    }
                    selected.insert(id.to_ascii_lowercase());
                }
                Ok(Self::Selected(selected))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineEntry {
    pub id: String,
    pub name: Option<String>,
    pub slots: Vec<BaselineSlot>,
    pub included: bool,
}

pub fn inventory(state: &ProjectState, selection: &Baselines) -> Vec<BaselineEntry> {
    state
.baselines
.iter()
.map(|(id, capsule)| BaselineEntry {
            id: id.clone(),
            name: capsule.raw_name(),
            slots: state
.baseline_assignments
.iter()
.filter(|(_, assigned)| *assigned == id)
.map(|(slot, _)| *slot)
.collect(),
            included: match selection {
                Baselines::All => true,
                Baselines::Selected(ids) => ids.contains(id),
            },
        })
.collect()
}

pub fn select(state: &mut ProjectState, selection: &Baselines) -> Result<(), String> {
    let Baselines::Selected(ids) = selection else {
        return Ok(());
    };
    if let Some(id) = ids.iter().find(|id| !state.baselines.contains_key(*id)) {
        return Err(format!(
            "Baseline {id} is missing from the checkout source."
));
    }
    state.baselines.retain(|id, _| ids.contains(id));
    state.baseline_assignments.retain(|_, id| ids.contains(id));
    Ok(())
}

/// An omitted baseline stays at the origin. Its assigned slot needs explicit inclusion to edit.
pub fn restore_omitted(
    original: &ProjectState,
    returned: &mut ProjectState,
    selection: &Baselines,
) -> Result<bool, String> {
    let Baselines::Selected(included) = selection else {
        return Ok(false);
    };
    if included
.iter()
.any(|id| !original.baselines.contains_key(id))
    {
        return Err("The original checkout includes an unknown baseline.".into());
    }
    let mut changed = false;
    for (id, capsule) in &original.baselines {
        if !included.contains(id) {
            if returned
.baselines
.get(id)
.is_some_and(|existing| existing != capsule)
            {
                return Err(format!(
                    "The returned baseline {id} conflicts with a baseline kept at the origin."
));
            }
            if !returned.baselines.contains_key(id) {
                returned.baselines.insert(id.clone(), capsule.clone());
                changed = true;
            }
        }
    }
    for (slot, id) in &original.baseline_assignments {
        if !included.contains(id) {
            match returned.baseline_assignments.get(slot) {
                Some(other) if other != id => {
                    return Err(format!(
                        "The {slot:?} slot belongs to an omitted baseline. Check it out to change its assignment."
));
                }
                None => {
                    returned.baseline_assignments.insert(*slot, id.clone());
                    changed = true;
                }
                _ => {}
            }
        }
    }
    Ok(changed)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape {
    pub activities: usize,
    pub relationships: usize,
    pub assignments: usize,
    pub baselines: Vec<BaselineEntry>,
}

impl Shape {
    pub fn of(state: &ProjectState, baselines: Vec<BaselineEntry>) -> Self {
        let input = &state.document.input;
        Self {
            activities: input.activities.len(),
            relationships: input.relationships.len(),
            assignments: input
.activities
.iter()
.map(|activity| activity.resources.len())
.sum(),
            baselines,
        }
    }
}

/// Preview changed field groups using the exact staged/committed text. Do not
/// deserialize opaque payload values or normalize their bytes during comparison.
pub fn changed_fields(before: &str, after: &str) -> Result<Vec<String>, String> {
    fn visit(
        before: &str,
        after: &str,
        prefix: &str,
        changes: &mut Vec<String>,
) -> Result<(), String> {
        if before == after {
            return Ok(());
        }
        let before: BTreeMap<String, &RawValue> = serde_json::from_str(before).map_err(error)?;
        let after: BTreeMap<String, &RawValue> = serde_json::from_str(after).map_err(error)?;
        for key in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
            let old = before.get(key).map(|raw| raw.get());
            let new = after.get(key).map(|raw| raw.get());
            if old == new {
                continue;
            }
            let name = format!("{prefix}{}", key.replace('_', " "));
            match (name.as_str(), old, new) {
                ("document" | "document / input", Some(old), Some(new)) => {
                    visit(old, new, &format!("{name} / "), changes)?
                }
                _ => changes.push(name),
            }
        }
        Ok(())
    }
    let mut changes = Vec::new();
    visit(before, after, "", &mut changes)?;
    Ok(changes)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub source: Source,
    pub actor: String,
    pub location: String,
    pub origin: String,
    pub selection: Baselines,
    pub before: Option<Shape>,
    pub after: Shape,
    pub changed_fields: Vec<String>,
    pub payload_sha256: String,
}

impl Review {
    pub fn digest(&self) -> Result<String, String> {
        serde_json::to_vec(self)
.map(|bytes| sha256(&bytes))
.map_err(error)
    }

    pub fn sentence(&self) -> String {
        let counts = |shape: &Shape| {
            format!(
                "{} activities, {} relationships, {} assignments",
                shape.activities, shape.relationships, shape.assignments
)
        };
        let change = if let Some(before) = &self.before {
            format!(
                "{} to {}. Project payload {}",
                counts(before),
                counts(&self.after),
                if self.source.sha256 == self.payload_sha256 {
                    "unchanged"
                } else {
                    "changed"
                }
)
        } else {
            counts(&self.after)
        };
        let fields = if self.changed_fields.is_empty() {
            String::new()
        } else {
            format!("\nChanged fields  {}", self.changed_fields.join(", "))
        };
        let baselines = self
.after
.baselines
.iter()
.map(|entry| {
                format!(
                    "{} [{}] {:?}{}",
                    entry.name.as_deref().unwrap_or("Unnamed baseline"),
                    entry.id,
                    entry.slots,
                    if entry.included {
                        ""
                    } else {
                        " (stays at origin)"
                    },
)
            })
.collect::<Vec<_>>()
.join("\n");
        format!(
            "{} revision {}. {change}.{fields}\nOrigin {}\nLock actor {}\nTransfer file {}\nPayload SHA-256 {}\n{baselines}",
            self.source.project,
            self.source.revision,
            self.origin,
            self.actor,
            self.location,
            self.payload_sha256,
)
    }

    pub fn require(&self, actual: &Self) -> Result<(), String> {
        if self != actual {
            return Err(
                "The transfer changed since Preview. Review the current transfer and try again."
.into(),
);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutRequest {
    pub origin: String,
    pub location: String,
    pub selection: Baselines,
}

#[derive(Serialize, Deserialize)]
pub struct OutPreview {
    pub review: Review,
    pub state: ProjectState,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InRequest {
    pub origin: String,
    pub location: String,
    pub base_revision: i64,
    pub generation: Option<String>,
    pub selection: Baselines,
    pub state: ProjectState,
}

struct Payload {
    state: ProjectState,
    text: String,
    sha256: String,
}

impl Payload {
    fn encode(state: ProjectState) -> Result<Self, String> {
        let text = serde_json::to_string(&state).map_err(error)?;
        if text.len() > crate::MAX_PROJECT_JSON_BYTES
            || text.len().saturating_sub(state.document.xer_payload_allowance()) > crate::MAX_PROJECT_DATA_BYTES
        {
            return Err("The transfer exceeds the project storage limit.".into());
        }
        Ok(Self {
            state,
            sha256: sha256(text.as_bytes()),
            text,
        })
    }

    fn read_verified(text: String, sha256: String, project: &str) -> Result<Self, String> {
        Ok(Self {
            state: decode_state(&text, project)?,
            text,
            sha256,
        })
    }
}

pub struct CheckOut {
    review: Review,
    payload: Payload,
    destination: PathBuf,
}

impl CheckOut {
    pub fn review(&self) -> &Review {
        &self.review
    }
}

pub struct CheckIn {
    review: Review,
    payload: Payload,
    work: Option<(PathBuf, Option<(i64, String)>)>,
}

impl CheckIn {
    pub fn review(&self) -> &Review {
        &self.review
    }
}

fn snapshot(connection: &Connection, id: &str) -> Result<Source, String> {
    Workspace::require_active_project(connection, id)?;
    let (revision, sha256) = connection
.query_row(
            "SELECT revision,sha256 FROM projects WHERE project_id=?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
)
.map_err(error)?;
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='checkout_generations' AND type='table')",
        [], |row| row.get(0),
).map_err(error)?;
    let generation = if exists {
        use rusqlite::OptionalExtension;
        let text: Option<String> = connection
.query_row(
                "SELECT checkout FROM checkout_generations WHERE project_id=?1",
                [id],
                |row| row.get(0),
)
.optional()
.map_err(error)?;
        text.map(|text| serde_json::from_str(&text).map_err(error))
.transpose()?
    } else {
        None
    };
    Ok(Source {
        project: id.to_owned(),
        revision,
        sha256,
        lock: locks::read(connection, id)?,
        generation,
    })
}

fn project_payload(connection: &Connection, source: &Source) -> Result<Payload, String> {
    let text = connection.query_row(
        "SELECT payload FROM projects WHERE project_id=?1 AND revision=?2 AND length(CAST(payload AS BLOB))<=?3",
        params![source.project, source.revision, crate::MAX_PROJECT_JSON_BYTES as i64],
        |row| row.get(0),
).map_err(error)?;
    let text = materialize_payload(connection, text, &source.sha256)?;
    Payload::read_verified(text, source.sha256.clone(), &source.project)
}

pub fn destination(path: &Path) -> Result<PathBuf, String> {
    let name = path.file_name().ok_or("Choose a transfer file.")?;
    if path
.extension()
.is_some_and(|ext| ext.eq_ignore_ascii_case("xml"))
    {
        return Err("Choose a .json checkout file. XML checkout requires the native XML transfer adapter.".into());
    }
    let parent = path
.parent()
.filter(|p| !p.as_os_str().is_empty())
.unwrap_or(Path::new("."));
    Ok(parent.canonicalize().map_err(error)?.join(name))
}

impl Workspace {
    pub fn preview_check_out(
        &self,
        id: &str,
        actor: &str,
        path: &Path,
        selection: Baselines,
) -> Result<CheckOut, String> {
        let destination = destination(path)?;
        PreparedFiles::require_free(&destination)?;
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let source = snapshot(&tx, id)?;
        source.check_out(actor)?;
        let mut payload = project_payload(&tx, &source)?;
        tx.commit().map_err(error)?;
        let baselines = inventory(&payload.state, &selection);
        if matches!(selection, Baselines::Selected(_)) {
            select(&mut payload.state, &selection)?;
            if baselines.iter().any(|entry| !entry.included) {
                payload = Payload::encode(payload.state)?;
            }
        }
        let origin = self.workspace_identity()?;
        let after = Shape::of(&payload.state, baselines);
        let review = Review {
            source,
            actor: actor.into(),
            location: destination.display().to_string(),
            origin,
            selection,
            before: None,
            after,
            changed_fields: Vec::new(),
            payload_sha256: payload.sha256.clone(),
        };
        Ok(CheckOut {
            review,
            payload,
            destination,
        })
    }

    pub fn commit_check_out(
        &mut self,
        approved: &Review,
        stage: CheckOut,
        actor: &str,
) -> Result<PathBuf, String> {
        approved.require(&stage.review)?;
        if actor != approved.actor || self.workspace_identity()? != approved.origin {
            return Err("The checkout actor or workspace changed since Preview.".into());
        }
        let tx = self
.connection
.transaction_with_behavior(TransactionBehavior::Immediate)
.map_err(error)?;
        let source = snapshot(&tx, &approved.source.project)?;
        let lock = source.check_out(actor)?;
        if source != approved.source {
            return Err("The checkout source changed since Preview.".into());
        }
        let generation = Generation {
            id: approved.digest()?,
            selection: approved.selection.clone(),
        };
        let copy = CheckoutCopy::new(None, lock.base_revision, stage.payload.state);
        let files = PreparedFiles::prepare(
            &stage.destination,
            &copy,
            &stage.payload.text,
            &stage.payload.sha256,
            Some(&approved.origin),
            Some(&generation),
)?;
        tx.execute_batch(locks::TABLE).map_err(error)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS checkout_generations (
                project_id TEXT PRIMARY KEY REFERENCES projects(project_id) ON DELETE CASCADE,
                checkout TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
        let generation_json = serde_json::to_string(&generation).map_err(error)?;
        tx.execute(
            "INSERT INTO checkout_generations VALUES (?1,?2)
             ON CONFLICT(project_id) DO UPDATE SET checkout=excluded.checkout",
            params![lock.project_id, generation_json],
)
.map_err(error)?;
        tx.execute(
            "INSERT INTO project_locks(project_id,kind,holder,base_revision) VALUES (?1,?2,?3,?4)
             ON CONFLICT(project_id) DO UPDATE SET kind=excluded.kind,base_revision=excluded.base_revision",
            params![lock.project_id, lock.kind.id(), lock.holder, lock.base_revision],
).map_err(error)?;
        let work = files.publish()?;
        if let Err(e) = Workspace::finish_commit(tx) {
            let current = snapshot(&self.connection, &lock.project_id);
            if !current.is_ok_and(|current| {
                current.lock.as_ref() == Some(&lock)
                    && current.generation.as_ref() == Some(&generation)
                    && current.revision == approved.source.revision
            }) {
                return Err(format!(
                    "Checkout commit could not be confirmed: {e}. The copy and work database remain at {}. Check Project Access status before retrying.",
                    stage.destination.display()
));
            }
        }
        Ok(work)
    }

    #[cfg(test)]
    pub(crate) fn preview_check_in(
        &self,
        expected: i64,
        state: ProjectState,
        actor: &str,
        location: String,
) -> Result<CheckIn, String> {
        self.preview_check_in_payload(
            expected,
            Payload::encode(state)?,
            actor,
            location,
            None,
            Baselines::All,
)
    }

    pub fn preview_check_in_copy(&self, path: &Path, actor: &str) -> Result<CheckIn, String> {
        let path = path.canonicalize().map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
        let archive = CheckoutCopy::read_envelope(&path)?;
        if archive.origin.is_some() {
            return Err("This copy belongs to a SAM server.".into());
        }
        if let Some(origin) = archive.local_origin.as_deref() {
            if origin != self.workspace_identity()? {
                return Err("This copy belongs to a different standalone workspace.".into());
            }
        }
        let work = CheckoutCopy::work_path(&path);
        let (payload, work_head) = if work.try_exists().map_err(error)? {
            let store = Workspace::open_read_only(&work)?;
            let tx = store.connection.unchecked_transaction().map_err(error)?;
            let source = snapshot(&tx, &archive.project_id)?;
            let payload = project_payload(&tx, &source)?;
            tx.commit().map_err(error)?;
            (payload, Some((source.revision, source.sha256)))
        } else {
            let payload = match archive.payload_sha256 {
                Some(sha256) => {
                    let text = String::from(Box::<str>::from(archive.state));
                    Payload::read_verified(text, sha256, &archive.project_id)?
                }
                None => Payload::encode(archive.decode()?)?,
            };
            (payload, None)
        };
        let (id, selection) = archive.checkout.map_or((None, Baselines::All), |value| {
            (Some(value.id), value.selection)
        });
        let mut stage = self.preview_check_in_payload(
            archive.base_revision,
            payload,
            actor,
            path.display().to_string(),
            id.as_deref(),
            selection,
)?;
        stage.work = Some((work, work_head));
        Ok(stage)
    }

    fn preview_check_in_payload(
        &self,
        expected: i64,
        mut payload: Payload,
        actor: &str,
        location: String,
        generation: Option<&str>,
        selection: Baselines,
) -> Result<CheckIn, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let source = snapshot(&tx, &payload.state.document.input.project.id)?;
        source.check_in(actor, expected)?;
        source.require_copy(generation, &selection)?;
        let original = project_payload(&tx, &source)?;
        let before = Some(Shape::of(
            &original.state,
            inventory(&original.state, &Baselines::All),
));
        if restore_omitted(&original.state, &mut payload.state, &selection)? {
            payload = Payload::encode(payload.state)?;
        }
        let after = Shape::of(&payload.state, inventory(&payload.state, &Baselines::All));
        let changed_fields = changed_fields(&original.text, &payload.text)?;
        tx.commit().map_err(error)?;
        let review = Review {
            source,
            actor: actor.into(),
            location,
            origin: self.workspace_identity()?,
            selection,
            before,
            after,
            changed_fields,
            payload_sha256: payload.sha256.clone(),
        };
        Ok(CheckIn {
            review,
            payload,
            work: None,
        })
    }

    pub fn commit_check_in(
        &mut self,
        approved: &Review,
        stage: CheckIn,
        actor: &str,
) -> Result<i64, String> {
        approved.require(&stage.review)?;
        if actor != approved.actor || self.workspace_identity()? != approved.origin {
            return Err("The check-in actor changed since Preview.".into());
        }
        let tx = self
.connection
.transaction_with_behavior(TransactionBehavior::Immediate)
.map_err(error)?;
        let source = snapshot(&tx, &approved.source.project)?;
        source.check_in(actor, approved.source.revision)?;
        if source != approved.source {
            return Err("The check-in source changed since Preview.".into());
        }
        if let Some((work, expected)) = stage.work {
            if current_work_head(&work, &source.project)? != expected {
                return Err(
                    "The editable copy changed since Preview. Review the current copy again."
.into(),
);
            }
        }
        tx.execute(
            "DELETE FROM project_locks WHERE project_id=?1",
            [&source.project],
)
.map_err(error)?;
        // one); the revision returned is then the one the project already is at.
        let revision = if source.sha256 == approved.payload_sha256 {
            source.revision
        } else {
            Workspace::save_payload_in_transaction(
                &tx,
                source.revision,
                &stage.payload.state,
                Some((&stage.payload.text, &stage.payload.sha256)),
)?
        };
        match Workspace::finish_commit(tx) {
            Ok(()) => Ok(revision),
            Err(e) => {
                let status = self.save_status(
                    &source.project,
                    source.revision,
                    Some(&approved.payload_sha256),
)?;
                if status.head_revision == revision
                    && status.head_is_approved == Some(true)
                    && self.project_lock(&source.project)?.is_none()
                {
                    return Ok(revision);
                }
                Err(format!("{e} {}", status.sentence()))
            }
        }
    }
}

/// Read only the working head identity when verifying a prepared check-in.
pub fn current_work_head(path: &Path, id: &str) -> Result<Option<(i64, String)>, String> {
    if !path.try_exists().map_err(error)? {
        return Ok(None);
    }
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
.map_err(error)?;
    db.query_row(
        "SELECT revision,sha256 FROM projects WHERE project_id=?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
)
.map(Some)
.map_err(error)
}

/// Complete both files privately, then publish with no-clobber links on the same volume.
pub struct PreparedFiles {
    directory: PathBuf,
    archive: PathBuf,
    work: PathBuf,
    destination: PathBuf,
    retain: bool,
}

impl PreparedFiles {
    pub fn require_free(path: &Path) -> Result<(), String> {
        for candidate in [path.to_owned(), CheckoutCopy::work_path(path)] {
            // Both files of a copy (the copy and its editable workspace) are made at the end by publishing, not through
            // the shared writer, so the name is checked here, before anything is staged or locked: no reserved device
            // name, no hidden or look-alike character, no colon.
            sam_domain::safe_files::check_output_path(&candidate)?;
            if candidate.try_exists().map_err(error)? {
                return Err(format!(
                    "{} already exists. Choose a new copy file.",
                    candidate.display()
));
            }
        }
        Ok(())
    }

    pub fn from_copy(
        path: &Path,
        copy: &CheckoutCopy,
        generation: &Generation,
) -> Result<Self, String> {
        let text = serde_json::to_string(&copy.state).map_err(error)?;
        Self::prepare(
            path,
            copy,
            &text,
            &sha256(text.as_bytes()),
            None,
            Some(generation),
)
    }

    fn prepare(
        path: &Path,
        copy: &CheckoutCopy,
        text: &str,
        digest: &str,
        local_origin: Option<&str>,
        generation: Option<&Generation>,
) -> Result<Self, String> {
        Self::require_free(path)?;
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = loop {
            let index = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = path.with_file_name(format!(".sam-transfer-{}-{index}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => break dir,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(error(e)),
            }
        };
        let staged = Self {
            archive: directory.join("copy.json"),
            work: directory.join("copy.work.db"),
            directory,
            destination: path.to_owned(),
            retain: false,
        };
        copy.write_payload(&staged.archive, text, digest, local_origin, generation)?;
        let mut workspace = Workspace::create(&staged.work)?;
        let tx = workspace
.connection
.transaction_with_behavior(TransactionBehavior::Immediate)
.map_err(error)?;
        Workspace::save_payload_in_transaction(&tx, 0, &copy.state, Some((text, digest)))?;
        tx.commit().map_err(error)?;
        let journal: String = workspace
.connection
.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
.map_err(error)?;
        if journal != "delete" {
            return Err(
                "The working database still has a separate journal. Checkout could not be staged."
.into(),
);
        }
        Ok(staged)
    }

    pub fn keep_for_recovery(&mut self) -> &Path {
        self.retain = true;
        &self.directory
    }

    pub fn publish(mut self) -> Result<PathBuf, String> {
        let work = CheckoutCopy::work_path(&self.destination);
        if let Err(e) = fs::hard_link(&self.work, &work) {
            return Err(self.publish_error(e));
        }
        if let Err(e) = fs::hard_link(&self.archive, &self.destination) {
            if let Err(cleanup) = fs::remove_file(&work) {
                let dir = self.keep_for_recovery().display();
                return Err(format!(
                    "{e}. Could not remove {}: {cleanup}. Recovery files are in {dir}.",
                    work.display()
));
            }
            return Err(self.publish_error(e));
        }
        self.retain = false;
        Ok(work)
    }

    fn publish_error(&self, e: std::io::Error) -> String {
        let recovery = if self.retain {
            format!(" Recovery files are in {}.", self.directory.display())
        } else {
            String::new()
        };
        format!(
            "Unable to publish {}: {e}.{recovery}",
            self.destination.display()
)
    }
}

impl Drop for PreparedFiles {
    fn drop(&mut self) {
        if !self.retain {
            for path in [
                &self.archive,
                &self.work,
                &self.work.with_extension("db-wal"),
                &self.work.with_extension("db-shm"),
                &self.work.with_extension("db-journal"),
            ] {
                let _ = fs::remove_file(path);
            }
            let _ = fs::remove_dir(&self.directory);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::baselines::{Baseline, BaselineContent, BaselineKind};

    fn setup(label: &str, state: &ProjectState) -> (Workspace, PathBuf, String) {
        let db = crate::tests::path(label);
        let copy = db.with_extension("json");
        let _ = fs::remove_file(&copy);
        let _ = fs::remove_file(CheckoutCopy::work_path(&copy));
        let mut workspace = Workspace::create(&db).unwrap();
        workspace.save(0, state).unwrap();
        (workspace, copy, state.document.input.project.id.clone())
    }

    #[test]
    fn checkout_refusals_leave_the_head_lock_and_destination_unchanged() {
        let state = crate::tests::sample();
        let (mut workspace, copy, id) = setup("checkout-preview-refusals", &state);
        let stage = || {
            workspace
.preview_check_out(&id, "ann", &copy, Baselines::All)
.unwrap()
        };
        let first = stage();
        let second = stage();
        let occupied = stage();
        let stale = stage();
        let mut altered = first.review().clone();
        altered.payload_sha256.push('x');
        assert!(workspace.commit_check_out(&altered, first, "ann").is_err());
        assert!(
            workspace
.commit_check_out(&second.review().clone(), second, "bob")
.is_err()
);
        let work = CheckoutCopy::work_path(&copy);
        fs::write(&work, b"occupied").unwrap();
        assert!(
            workspace
.commit_check_out(&occupied.review().clone(), occupied, "ann")
.is_err()
);
        assert_eq!(fs::read(&work).unwrap(), b"occupied");
        fs::remove_file(&work).unwrap();
        workspace.save(1, &state).unwrap();
        assert!(
            workspace
.commit_check_out(&stale.review().clone(), stale, "ann")
.is_err()
);
        assert_eq!(workspace.load(&id).unwrap().revision, 2);
        assert!(workspace.project_lock(&id).unwrap().is_none());
        assert!(!copy.exists());
        assert!(!work.exists());
    }

    #[test]
    fn checkin_failure_retains_the_lock_and_selected_checkout_preserves_omitted_baselines() {
        let mut state = crate::tests::sample();
        let bytes = b"retained source bytes".to_vec();
        let xer = sam_domain::workspace::XerSource {
            encoding: "utf8".into(),
            sha256: sha256(&bytes),
            bytes,
        };
        state.document.source_xer = Some(xer.clone());
        let mut capture = |name: &str| {
            let baseline = Baseline::capture(&BaselineContent {
                kind: BaselineKind::Snapshot,
                name: name.to_owned(),
                source_revision: 1,
                document: state.document.clone(),
                calculation: None,
                leveled: None,
            })
.unwrap();
            let id = baseline.id();
            state.baselines.insert(id.clone(), baseline);
            id
        };
        let selected = capture("Selected");
        let omitted = capture("Kept in origin");
        state
.baseline_assignments
.insert(BaselineSlot::Project, omitted.clone());
        let (mut workspace, copy, id) = setup("checkout-selected-baselines", &state);
        let stage = workspace
.preview_check_out(
                &id,
                "ann",
                &copy,
                Baselines::Selected([selected.clone()].into()),
)
.unwrap();
        assert_eq!(stage.review().after.baselines.len(), 2);
        let work = workspace
.commit_check_out(&stage.review().clone(), stage, "ann")
.unwrap();
        let archive = CheckoutCopy::read(&copy).unwrap();
        assert_eq!(archive.state.document.source_xer.unwrap().bytes, xer.bytes);
        assert_eq!(archive.state.baselines.len(), 1);
        assert_eq!(
            archive.state.baselines[&selected],
            state.baselines[&selected]
);
        assert!(archive.state.baseline_assignments.is_empty());
        let mut offline = Workspace::open(&work).unwrap();
        let stage = workspace.preview_check_in_copy(&copy, "ann").unwrap();
        let mut edited = offline.load(&id).unwrap().state;
        edited.document.name = "An offline edit".into();
        offline.save(1, &edited).unwrap();
        assert!(
            workspace
.commit_check_in(&stage.review().clone(), stage, "ann")
.is_err()
);
        assert!(workspace.preview_check_in_copy(&copy, "bob").is_err());
        let stage = workspace.preview_check_in_copy(&copy, "ann").unwrap();
        let mut mismatched = stage.review().clone();
        mismatched.location.push('x');
        assert!(
            workspace
.commit_check_in(&mismatched, stage, "ann")
.is_err()
);
        assert_eq!(workspace.load(&id).unwrap().revision, 1);
        assert!(workspace.project_lock(&id).unwrap().is_some());
        let stage = workspace.preview_check_in_copy(&copy, "ann").unwrap();
        assert_eq!(
            workspace
.commit_check_in(&stage.review().clone(), stage, "ann")
.unwrap(),
            2
);
        let reopened = Workspace::open_read_only(workspace.path()).unwrap();
        let actual = reopened.load(&id).unwrap();
        assert_eq!(actual.state.document.name, "An offline edit");
        assert_eq!(actual.state.document.source_xer.unwrap().bytes, xer.bytes);
        assert_eq!(actual.state.baselines, state.baselines);
        assert_eq!(
            actual.state.baseline_assignments,
            state.baseline_assignments
);
        assert!(reopened.project_lock(&id).unwrap().is_none());
    }

    #[test]
    fn a_rejected_project_save_rolls_back_the_checkin_lock_removal() {
        let state = crate::tests::sample();
        let (mut workspace, copy, id) = setup("checkout-save-refusal", &state);
        let stage = workspace
.preview_check_out(&id, "ann", &copy, Baselines::All)
.unwrap();
        workspace
.commit_check_out(&stage.review().clone(), stage, "ann")
.unwrap();
        let mut stage = workspace.preview_check_in_copy(&copy, "ann").unwrap();
        // A later admission refusal must roll back the lock deletion in the same transaction.
        let mut invalid = stage.payload.state;
        invalid.document.name.clear();
        stage.payload = Payload::encode(invalid).unwrap();
        stage.review.payload_sha256 = stage.payload.sha256.clone();
        assert!(
            workspace
.commit_check_in(&stage.review().clone(), stage, "ann")
.is_err()
);
        assert_eq!(workspace.history(&id).unwrap(), vec![1]);
        assert_eq!(workspace.project_lock(&id).unwrap().unwrap().holder, "ann");
    }

    #[test]
    fn a_released_checkout_cannot_be_returned_against_a_new_lock_at_the_same_head() {
        let state = crate::tests::sample();
        let (mut workspace, copy, id) = setup("checkout-generations", &state);
        let stage = workspace
.preview_check_out(&id, "ann", &copy, Baselines::All)
.unwrap();
        workspace
.commit_check_out(&stage.review().clone(), stage, "ann")
.unwrap();
        let pending = workspace.preview_check_in_copy(&copy, "ann").unwrap();
        workspace.release_project_lock(&id, "ann", false).unwrap();
        let replacement = copy.with_extension("replacement.json");
        let _ = fs::remove_file(&replacement);
        let _ = fs::remove_file(CheckoutCopy::work_path(&replacement));
        let stage = workspace
.preview_check_out(&id, "ann", &replacement, Baselines::All)
.unwrap();
        workspace
.commit_check_out(&stage.review().clone(), stage, "ann")
.unwrap();
        assert!(
            workspace
.commit_check_in(&pending.review().clone(), pending, "ann")
.is_err()
);
        assert!(workspace.preview_check_in_copy(&copy, "ann").is_err());
        assert!(workspace.preview_check_in_copy(&replacement, "ann").is_ok());
    }
}
