//! Deliberate offline shared editing (ADMINISTRATION-019, part 1). SAM specification, not parity: the Work
//! Offline behaviour on a Cloud Connect alias is documented by the database but not captured, so nothing here claims it.
//!
//! A user whose administrator enabled offline editing for a shared project (and for that account) takes a cached copy
//! of the project, signs in again by token after a restart, edits the copy while away, and on reconnect the server
//! reconciles the copy with the project as it is then: changes that touch different things merge, changes that touch
//! the same thing are listed as conflicts and nothing is saved until each is resolved.
//!
//! This module holds the rules both sides share and the client's cache file:
//! - `Operation`: what works from the cache and what needs the server (the unavailable operations).
//! - `reconcile`: the three-way merge of the project state (the copy the user took, the user's edited copy, the
//!   project now) with a visible conflict list and the user's per-conflict choices.
//! - `OfflineCache`: the cached project on the client, written atomically beside the workspace, with the offline
//!   sign-in check. The cache keeps a verifier derived from the account's token, never the token.
use sam_domain::workspace::ProjectState;
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const CACHE_VERSION: u64 = 1;
/// A cache file is a stored project plus its wrapper; a larger file is not read.
const MAX_CACHE_BYTES: u64 = 17 * 1024 * 1024;

// ---------------------------------------------------------------------------------------------------------------
// Operations while offline

/// What a user may try while working from the offline cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Operation {
    /// Read the cached project (every view, report and layout the cached data supports).
    ReadCachedProject,
    /// Edit the cached project and recalculate its schedule on this computer.
    EditCachedProject,
    /// Save the edited copy to the cache file (the offline draft).
    SaveToCache,
    /// Open a project that is not in the cache.
    OpenOtherProject,
    /// Open or save a project group or any project the cache does not hold.
    ProjectGroup,
    /// Take exclusive access, check out, check in or break a lock.
    ProjectLock,
    /// Commit a change to the shared project (it would skip reconciliation).
    CommitToServer,
    /// Shared layouts, SAM accounts, security profiles, jobs, currencies, EPS and other server administration.
    ServerAdministration,
    /// Shared notifications, history of other users' saves and live refresh.
    ServerHistory,
}

impl Operation {
    pub const ALL: [Operation; 9] = [
        Self::ReadCachedProject, Self::EditCachedProject, Self::SaveToCache, Self::OpenOtherProject, Self::ProjectGroup,
        Self::ProjectLock, Self::CommitToServer, Self::ServerAdministration, Self::ServerHistory,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::ReadCachedProject => "read-cached-project",
            Self::EditCachedProject => "edit-cached-project",
            Self::SaveToCache => "save-to-cache",
            Self::OpenOtherProject => "open-other-project",
            Self::ProjectGroup => "project-group",
            Self::ProjectLock => "project-lock",
            Self::CommitToServer => "commit-to-server",
            Self::ServerAdministration => "server-administration",
            Self::ServerHistory => "server-history",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ReadCachedProject => "read the cached project",
            Self::EditCachedProject => "edit the cached project",
            Self::SaveToCache => "save the edited copy to the cache",
            Self::OpenOtherProject => "open another project",
            Self::ProjectGroup => "open or save a project group",
            Self::ProjectLock => "take, release or break a project lock or check-out",
            Self::CommitToServer => "commit directly to the shared project",
            Self::ServerAdministration => "use server administration (accounts, profiles, shared layouts, jobs, currencies, EPS)",
            Self::ServerHistory => "read other users' saves and live refresh",
        }
    }
}

/// `Ok` when the cache can do it. Otherwise the plain sentence the desktop or command line shows; nothing happened.
pub fn check_operation(operation: Operation) -> Result<(), String> {
    match operation {
        Operation::ReadCachedProject | Operation::EditCachedProject | Operation::SaveToCache => Ok(()),
        Operation::CommitToServer => Err(
            "You cannot commit to the shared project while working offline. Your edits stay in the offline cache and are reconciled with the shared project when you go back online.".into()),
        other => Err(format!(
            "You cannot {} while working offline: it needs the shared server. Go back online to do it; your offline edits are kept.", other.label())),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Reconciliation

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Keep the value from the offline copy.
    Mine,
    /// Keep the value the shared project has now.
    Theirs,
}

impl Side {
    pub fn id(self) -> &'static str {
        match self {
            Self::Mine => "mine",
            Self::Theirs => "theirs",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "mine" => Some(Self::Mine),
            "theirs" => Some(Self::Theirs),
            _ => None,
        }
    }
}

/// The user's choices as they travel (path to `mine` or `theirs`), checked: an unknown word is refused.
pub fn parse_choices(raw: &BTreeMap<String, String>) -> Result<BTreeMap<String, Side>, String> {
    raw.iter().map(|(path, word)| {
        Side::parse(word).map(|side| (path.clone(), side)).ok_or_else(|| format!("The choice for {path} is mine or theirs, not {word}."))
    }).collect()
}

/// One thing both sides changed in different ways. `path` is a JSON Pointer into the project state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub path: String,
    /// The value in the offline copy (`null` and `deleted_offline` when it was removed there).
    pub mine: Value,
    pub theirs: Value,
    pub deleted_offline: bool,
    pub deleted_online: bool,
    /// One plain sentence for the conflict list.
    pub sentence: String,
}

impl Conflict {
    /// The wire form: `path`, `mine`, `theirs`, `deleted_offline`, `deleted_online`, `sentence`.
    pub fn to_value(&self) -> Value {
        serde_json::json!({
            "path": self.path, "mine": self.mine, "theirs": self.theirs,
            "deleted_offline": self.deleted_offline, "deleted_online": self.deleted_online, "sentence": self.sentence,
        })
    }
}

#[derive(Debug, PartialEq)]
pub struct Reconciled {
    /// The merged state. A conflict nobody resolved holds the shared project's value here; do not save while
    /// `unresolved` is not empty.
    pub merged: Value,
    /// Every conflict, resolved or not, in path order.
    pub conflicts: Vec<Conflict>,
    /// The paths in `conflicts` that no choice settled.
    pub unresolved: Vec<String>,
    /// Paths changed offline and taken into the merge.
    pub offline_changes: usize,
}

fn escape(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

fn child(path: &str, segment: &str) -> String {
    format!("{path}/{}", escape(segment))
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 80 {
        format!("{}...", text.chars().take(80).collect::<String>())
    } else {
        text
    }
}

struct Merge<'a> {
    choices: &'a BTreeMap<String, Side>,
    conflicts: Vec<Conflict>,
    unresolved: Vec<String>,
    offline_changes: usize,
    /// The calculation differed on both sides and the shared project's was taken without asking (see `merge`).
    calculation_taken: bool,
}

/// Elements of an array keyed by a unique string `id`, in order, or `None` when the array is not that shape.
fn keyed(items: &[Value]) -> Option<Vec<(String, &Value)>> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let id = item.as_object()?.get("id")?.as_str()?;
        if !seen.insert(id) {
            return None;
        }
        out.push((id.to_string(), item));
    }
    Some(out)
}

impl Merge<'_> {
    fn conflict(&mut self, path: &str, base: Option<&Value>, mine: Option<&Value>, theirs: Option<&Value>) -> Option<Value> {
        let _ = base;
        let deleted_offline = mine.is_none();
        let deleted_online = theirs.is_none();
        let what = if path.is_empty() { "the project".to_string() } else { path.to_string() };
        let sentence = match (mine, theirs) {
            (None, Some(t)) => format!("{what} was removed in your offline copy but changed in the shared project (now {}).", short(t)),
            (Some(m), None) => format!("{what} was changed in your offline copy (now {}) but removed from the shared project.", short(m)),
            (Some(m), Some(t)) => format!("{what} was changed to {} in your offline copy and to {} in the shared project.", short(m), short(t)),
            (None, None) => format!("{what} was removed on both sides."),
        };
        self.conflicts.push(Conflict {
            path: path.to_string(),
            mine: mine.cloned().unwrap_or(Value::Null),
            theirs: theirs.cloned().unwrap_or(Value::Null),
            deleted_offline, deleted_online, sentence,
        });
        match self.choices.get(path) {
            Some(Side::Mine) => { self.offline_changes += 1; mine.cloned() }
            Some(Side::Theirs) => theirs.cloned(),
            None => { self.unresolved.push(path.to_string()); theirs.cloned() }
        }
    }

    fn merge(&mut self, path: &str, base: Option<&Value>, mine: Option<&Value>, theirs: Option<&Value>) -> Option<Value> {
        if mine == theirs {
            if mine != base { self.offline_changes += 1; }
            return mine.cloned();
        }
        if mine == base {
            return theirs.cloned();
        }
        if theirs == base {
            self.offline_changes += 1;
            return mine.cloned();
        }
        // The calculation is derived from the project's inputs, not an edit: when both sides recalculated, no choice is asked
        // (both would give the same result from the same inputs). The shared project's is taken; `reconcile` clears it when
        // the merged inputs are not the shared project's.
        if path == "/calculation" {
            self.calculation_taken = true;
            return theirs.cloned();
        }
        match (mine, theirs) {
            (Some(Value::Object(m)), Some(Value::Object(t))) => {
                let empty = Map::new();
                let b = base.and_then(Value::as_object).unwrap_or(&empty);
                let mut out = Map::new();
                let keys: BTreeSet<&String> = m.keys().chain(t.keys()).chain(b.keys()).collect();
                // Keep the shared project's key order, then the keys only the offline copy has.
                let ordered: Vec<&String> = t.keys().chain(m.keys().filter(|key| !t.contains_key(*key))).chain(b.keys().filter(|key| !t.contains_key(*key) && !m.contains_key(*key))).collect();
                debug_assert_eq!(ordered.len(), keys.len());
                for key in ordered {
                    if let Some(value) = self.merge(&child(path, key), b.get(key), m.get(key), t.get(key)) {
                        out.insert(key.clone(), value);
                    }
                }
                Some(Value::Object(out))
            }
            (Some(Value::Array(m)), Some(Value::Array(t))) => {
                let empty = Vec::new();
                let b = base.and_then(Value::as_array).unwrap_or(&empty);
                match (keyed(b), keyed(m), keyed(t)) {
                    (Some(bk), Some(mk), Some(tk)) => {
                        let b: BTreeMap<&str, &Value> = bk.iter().map(|(id, v)| (id.as_str(), *v)).collect();
                        let m_map: BTreeMap<&str, &Value> = mk.iter().map(|(id, v)| (id.as_str(), *v)).collect();
                        let t_map: BTreeMap<&str, &Value> = tk.iter().map(|(id, v)| (id.as_str(), *v)).collect();
                        let order: Vec<&str> = tk.iter().map(|(id, _)| id.as_str())
.chain(mk.iter().map(|(id, _)| id.as_str()).filter(|id| !t_map.contains_key(id)))
.chain(bk.iter().map(|(id, _)| id.as_str()).filter(|id| !t_map.contains_key(id) && !m_map.contains_key(id)))
.collect();
                        let mut out = Vec::new();
                        for id in order {
                            if let Some(value) = self.merge(&child(path, id), b.get(id).copied(), m_map.get(id).copied(), t_map.get(id).copied()) {
                                out.push(value);
                            }
                        }
                        Some(Value::Array(out))
                    }
                    // Not an array of identified records: it is one value, changed differently on both sides.
                    _ => self.conflict(path, base, mine, theirs),
                }
            }
            _ => self.conflict(path, base, mine, theirs),
        }
    }
}

/// Three-way merge of project states as JSON. `base` is the revision the offline copy was taken from, `mine` the
/// offline copy as edited, `theirs` the project's head now. Objects merge key by key, arrays of records with a unique
/// string `id` merge record by record (the shared project's order first, then records added offline), and anything
/// else is one value. `choices` settles a conflict by its path.
pub fn reconcile(base: &Value, mine: &Value, theirs: &Value, choices: &BTreeMap<String, Side>) -> Reconciled {
    let mut merge = Merge { choices, conflicts: Vec::new(), unresolved: Vec::new(), offline_changes: 0, calculation_taken: false };
    let mut merged = merge.merge("", Some(base), Some(mine), Some(theirs)).unwrap_or(Value::Null);
    // Dates calculated from the shared project's inputs do not describe a merged project whose inputs differ from it.
    if merge.calculation_taken && merged.get("document") != theirs.get("document") {
        if let Some(object) = merged.as_object_mut() {
            object.insert("calculation".into(), Value::Null);
        }
    }
    let mut conflicts = merge.conflicts;
    conflicts.sort_by(|a, b| a.path.cmp(&b.path));
    let mut unresolved = merge.unresolved;
    unresolved.sort();
    Reconciled { merged, conflicts, unresolved, offline_changes: merge.offline_changes }
}

/// The plain sentence for a finished reconciliation.
pub fn sentence(r: &Reconciled, base_revision: i64, head: i64) -> String {
    if !r.unresolved.is_empty() {
        return format!(
            "The shared project moved from revision {base_revision} to {head}. {} of your offline changes conflict with it and need a choice (yours or the shared project's) before anything is saved.",
            r.unresolved.len());
    }
    if base_revision == head {
        format!("The shared project is still at revision {head}, so your {} offline changes were saved as the next revision.", r.offline_changes)
    } else {
        format!(
            "The shared project moved from revision {base_revision} to {head}. Your {} offline changes were merged onto it ({} conflicts settled by your choices) and saved as the next revision.",
            r.offline_changes, r.conflicts.len())
    }
}

/// The plain sentence when the reconnect saved no new revision: nothing offline differs from the shared project now
/// (for example every conflict was settled by keeping the shared project's value).
pub fn unchanged_sentence(head: i64) -> String {
    format!("Your offline copy adds nothing to the shared project, so nothing was changed: it stays at revision {head}.")
}

// ---------------------------------------------------------------------------------------------------------------
// Client cache

/// The verifier the cache keeps instead of the token: derived from the account's name and the token's SHA-256 (the
/// same value the server stores for the account), under a SAM-specific prefix so the stored value is not the
/// server's own.
pub fn verifier(account: &str, token: &str) -> String {
    let digest = sam_domain::sha256(token.as_bytes());
    sam_domain::sha256(format!("sam-offline-v1:{account}:{digest}").as_bytes())
}

#[derive(Clone, Debug)]
pub struct OfflineCache {
    pub version: u64,
    /// The server the copy came from (its origin).
    pub origin: String,
    pub account: String,
    pub verifier: String,
    pub project_id: String,
    /// The revision the copy was taken at.
    pub base_revision: i64,
    /// The projects the cache holds. Anything else is unavailable offline.
    pub scope: Vec<String>,
    /// The copy as edited (equal to what was taken until the first edit).
    pub working: ProjectState,
    /// Whether the user has edited since the copy was taken.
    pub edited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
    Ok,
    WrongAccount,
    WrongToken,
}

impl OfflineCache {
    pub fn new(origin: &str, account: &str, token: &str, base_revision: i64, working: ProjectState) -> Self {
        let project_id = working.document.input.project.id.clone();
        Self {
            version: CACHE_VERSION, origin: origin.into(), account: account.into(), verifier: verifier(account, token),
            scope: vec![project_id.clone()], project_id, base_revision, working, edited: false,
        }
    }

    /// Sign in to the cache after a restart without the server: the same account and token the copy was taken with.
    pub fn sign_in(&self, account: &str, token: &str) -> SignIn {
        if account != self.account {
            return SignIn::WrongAccount;
        }
        if verifier(account, token) == self.verifier { SignIn::Ok } else { SignIn::WrongToken }
    }

    pub fn sign_in_sentence(result: &SignIn) -> &'static str {
        match result {
            SignIn::Ok => "Signed in to the offline copy.",
            SignIn::WrongAccount => "This offline copy belongs to a different account.",
            SignIn::WrongToken => "That token does not match the offline copy's account.",
        }
    }

    /// Whether the cache holds the project. Offline, anything else is unavailable.
    pub fn holds(&self, project_id: &str) -> bool {
        self.scope.iter().any(|id| id == project_id)
    }

    pub fn open(&self, project_id: &str) -> Result<(), String> {
        if self.holds(project_id) { Ok(()) } else { check_operation(Operation::OpenOtherProject) }
    }

    /// Replace the working copy with an edited one.
    pub fn edit(&mut self, working: ProjectState) -> Result<(), String> {
        if working.document.input.project.id != self.project_id {
            return Err("The edited copy is not the cached project.".into());
        }
        self.working = working;
        self.edited = true;
        Ok(())
    }

    fn to_value(&self) -> Result<Value, String> {
        Ok(serde_json::json!({
            "version": self.version, "origin": self.origin, "account": self.account, "verifier": self.verifier,
            "project_id": self.project_id, "base_revision": self.base_revision, "scope": self.scope,
            "working": serde_json::to_value(&self.working).map_err(|error| format!("Cannot write the offline cache: {error}"))?,
            "edited": self.edited,
        }))
    }

    fn from_value(mut value: Value) -> Result<Self, String> {
        let unreadable = |what: &str| format!("The offline cache is not readable: {what}.");
        let object = value.as_object_mut().ok_or_else(|| unreadable("it is not an object"))?;
        const KEYS: [&str; 9] = ["version", "origin", "account", "verifier", "project_id", "base_revision", "scope", "working", "edited"];
        if let Some(key) = object.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(unreadable(&format!("it has an unknown field {key}")));
        }
        let text = |object: &Map<String, Value>, key: &str| object.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| unreadable(&format!("{key} is missing")));
        let working = object.remove("working").ok_or_else(|| unreadable("working is missing"))?;
        let working: ProjectState = serde_json::from_value(working).map_err(|error| unreadable(&error.to_string()))?;
        let scope = object.get("scope").and_then(Value::as_array).ok_or_else(|| unreadable("scope is missing"))?
.iter().map(|id| id.as_str().map(str::to_string).ok_or_else(|| unreadable("scope names a non-text project"))).collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            version: object.get("version").and_then(Value::as_u64).ok_or_else(|| unreadable("version is missing"))?,
            origin: text(object, "origin")?, account: text(object, "account")?, verifier: text(object, "verifier")?,
            project_id: text(object, "project_id")?,
            base_revision: object.get("base_revision").and_then(Value::as_i64).ok_or_else(|| unreadable("base_revision is missing"))?,
            scope, working,
            edited: object.get("edited").and_then(Value::as_bool).ok_or_else(|| unreadable("edited is missing"))?,
        })
    }

    /// `<dir>/<hash of origin and project>.offline.json`.
    pub fn path(dir: &Path, origin: &str, project_id: &str) -> PathBuf {
        let name = sam_domain::sha256(format!("{origin}\n{project_id}").as_bytes());
        dir.join(format!("{}.offline.json", &name[..32]))
    }

    /// Write the cache file: a temporary name, flushed, renamed over the old one, so a stop while writing leaves the
    /// previous complete cache.
    pub fn write(&self, dir: &Path) -> Result<PathBuf, String> {
        fs::create_dir_all(dir).map_err(|error| format!("Cannot create the offline cache folder: {error}"))?;
        let target = Self::path(dir, &self.origin, &self.project_id);
        let bytes = serde_json::to_vec(&self.to_value()?).map_err(|error| format!("Cannot write the offline cache: {error}"))?;
        let temporary = target.with_extension("json.tmp");
        let mut file = fs::File::create(&temporary).map_err(|error| format!("Cannot write the offline cache: {error}"))?;
        file.write_all(&bytes).and_then(|()| file.sync_all()).map_err(|error| format!("Cannot write the offline cache: {error}"))?;
        drop(file);
        fs::rename(&temporary, &target).map_err(|error| format!("Cannot write the offline cache: {error}"))?;
        Ok(target)
    }

    pub fn read(dir: &Path, origin: &str, project_id: &str) -> Result<Option<Self>, String> {
        let path = Self::path(dir, origin, project_id);
        let length = match fs::metadata(&path) {
            Ok(meta) => meta.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("Cannot read the offline cache: {error}")),
        };
        if length > MAX_CACHE_BYTES {
            return Err("The offline cache file is larger than a stored project, so it is not read.".into());
        }
        let bytes = fs::read(&path).map_err(|error| format!("Cannot read the offline cache: {error}"))?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|error| format!("The offline cache is not readable: {error}"))?;
        let cache = Self::from_value(value)?;
        if cache.version != CACHE_VERSION {
            return Err(format!("The offline cache is version {}, which this SAM does not read.", cache.version));
        }
        if cache.origin != origin || cache.project_id != project_id || !cache.holds(project_id) {
            return Err("The offline cache does not match its server and project.".into());
        }
        Ok(Some(cache))
    }

    /// Remove the cache file once its changes are reconciled, or to throw the offline edits away.
    pub fn remove(dir: &Path, origin: &str, project_id: &str) -> Result<(), String> {
        match fs::remove_file(Self::path(dir, origin, project_id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Cannot remove the offline cache: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn none() -> BTreeMap<String, Side> {
        BTreeMap::new()
    }

    /// Round 2 R3 finding 3: both sides recalculated, so the calculation differs on both; that is never a conflict.
    #[test]
    fn a_calculation_both_sides_recalculated_is_not_a_conflict() {
        let base = json!({"document": {"d": 8}, "calculation": {"finish": 1}});
        let both = reconcile(&base, &json!({"document": {"d": 8}, "calculation": {"finish": 2}}), &json!({"document": {"d": 8}, "calculation": {"finish": 3}}), &none());
        assert!(both.unresolved.is_empty() && both.conflicts.is_empty());
        assert_eq!(both.merged, json!({"document": {"d": 8}, "calculation": {"finish": 3}}));
        // The merged inputs differ from the shared project's: its calculation no longer describes them, so none is kept.
        let edited = reconcile(&base, &json!({"document": {"d": 10}, "calculation": {"finish": 2}}), &json!({"document": {"d": 8}, "calculation": {"finish": 3}}), &none());
        assert!(edited.unresolved.is_empty() && edited.conflicts.is_empty());
        assert_eq!(edited.merged, json!({"document": {"d": 10}, "calculation": null}));
    }

    #[test]
    fn edits_to_different_activities_merge() {
        let base = json!({"activities": [{"id": "A", "d": 8}, {"id": "B", "d": 8}]});
        let mine = json!({"activities": [{"id": "A", "d": 10}, {"id": "B", "d": 8}]});
        let theirs = json!({"activities": [{"id": "A", "d": 8}, {"id": "B", "d": 12}]});
        let r = reconcile(&base, &mine, &theirs, &none());
        assert!(r.unresolved.is_empty() && r.conflicts.is_empty());
        assert_eq!(r.merged, json!({"activities": [{"id": "A", "d": 10}, {"id": "B", "d": 12}]}));
        assert_eq!(r.offline_changes, 1);
    }

    #[test]
    fn edits_to_the_same_field_are_a_visible_conflict_until_chosen() {
        let base = json!({"activities": [{"id": "A", "d": 8}]});
        let mine = json!({"activities": [{"id": "A", "d": 10}]});
        let theirs = json!({"activities": [{"id": "A", "d": 12}]});
        let r = reconcile(&base, &mine, &theirs, &none());
        assert_eq!(r.unresolved, vec!["/activities/A/d".to_string()]);
        assert_eq!(r.conflicts.len(), 1);
        assert!(r.conflicts[0].sentence.contains("10") && r.conflicts[0].sentence.contains("12"));
        assert_eq!(r.merged["activities"][0]["d"], 12, "an unresolved conflict holds the shared value");
        let mut choices = none();
        choices.insert("/activities/A/d".into(), Side::Mine);
        let r = reconcile(&base, &mine, &theirs, &choices);
        assert!(r.unresolved.is_empty());
        assert_eq!(r.merged["activities"][0]["d"], 10);
        choices.insert("/activities/A/d".into(), Side::Theirs);
        assert_eq!(reconcile(&base, &mine, &theirs, &choices).merged["activities"][0]["d"], 12);
    }

    #[test]
    fn a_record_added_offline_and_one_added_online_both_survive() {
        let base = json!({"activities": [{"id": "A"}]});
        let mine = json!({"activities": [{"id": "A"}, {"id": "OFF"}]});
        let theirs = json!({"activities": [{"id": "A"}, {"id": "ON"}]});
        let r = reconcile(&base, &mine, &theirs, &none());
        assert!(r.conflicts.is_empty());
        assert_eq!(r.merged, json!({"activities": [{"id": "A"}, {"id": "ON"}, {"id": "OFF"}]}));
    }

    #[test]
    fn deleting_a_record_the_other_side_changed_is_a_conflict() {
        let base = json!({"activities": [{"id": "A", "d": 8}]});
        let mine = json!({"activities": []});
        let theirs = json!({"activities": [{"id": "A", "d": 12}]});
        let r = reconcile(&base, &mine, &theirs, &none());
        assert_eq!(r.unresolved, vec!["/activities/A".to_string()]);
        assert!(r.conflicts[0].deleted_offline && !r.conflicts[0].deleted_online);
        let mut choices = none();
        choices.insert("/activities/A".into(), Side::Mine);
        assert_eq!(reconcile(&base, &mine, &theirs, &choices).merged, json!({"activities": []}));
    }

    #[test]
    fn a_delete_the_other_side_left_alone_is_taken() {
        let base = json!({"activities": [{"id": "A"}, {"id": "B"}]});
        let mine = json!({"activities": [{"id": "B"}]});
        let theirs = base.clone();
        let r = reconcile(&base, &mine, &theirs, &none());
        assert!(r.conflicts.is_empty());
        assert_eq!(r.merged, mine);
    }

    #[test]
    fn plain_arrays_are_one_value() {
        let base = json!({"order": [1, 2]});
        let r = reconcile(&base, &json!({"order": [2, 1]}), &json!({"order": [1, 2, 3]}), &none());
        assert_eq!(r.unresolved, vec!["/order".to_string()]);
    }

    #[test]
    fn a_head_that_did_not_move_takes_the_offline_copy_whole() {
        let base = json!({"a": {"b": 1}, "c": [1]});
        let mine = json!({"a": {"b": 2}, "c": [1, 2]});
        let r = reconcile(&base, &mine, &base, &none());
        assert!(r.conflicts.is_empty());
        assert_eq!(r.merged, mine);
        assert_eq!(r.offline_changes, 1);
    }

    #[test]
    fn pointers_escape_slashes_and_tildes() {
        let base = json!({"a/b": {"c~d": 1}});
        let r = reconcile(&base, &json!({"a/b": {"c~d": 2}}), &json!({"a/b": {"c~d": 3}}), &none());
        assert_eq!(r.unresolved, vec!["/a~1b/c~0d".to_string()]);
    }

    #[test]
    fn only_the_cache_operations_work_offline() {
        for operation in Operation::ALL {
            let allowed = matches!(operation, Operation::ReadCachedProject | Operation::EditCachedProject | Operation::SaveToCache);
            assert_eq!(check_operation(operation).is_ok(), allowed, "{}", operation.id());
        }
        assert!(check_operation(Operation::ProjectLock).unwrap_err().contains("needs the shared server"));
        assert!(check_operation(Operation::CommitToServer).unwrap_err().contains("reconciled"));
    }

    #[test]
    fn sign_in_checks_account_and_token_and_stores_no_token() {
        let token = "ab".repeat(32);
        assert!(!verifier("ana", &token).contains(&token));
        assert_eq!(verifier("ana", &token), verifier("ana", &token));
        assert_ne!(verifier("ana", &token), verifier("bob", &token));
        assert_ne!(verifier("ana", &token), sam_domain::sha256(token.as_bytes()), "not the server's own digest");
    }

    #[test]
    fn sentences_say_what_happened() {
        let merged = Reconciled { merged: Value::Null, conflicts: Vec::new(), unresolved: Vec::new(), offline_changes: 3 };
        assert!(sentence(&merged, 5, 5).contains("still at revision 5"));
        assert!(sentence(&merged, 5, 7).contains("5 to 7"));
        let stuck = Reconciled { unresolved: vec!["/x".into()], ..merged };
        assert!(sentence(&stuck, 5, 7).contains("need a choice"));
    }
}
