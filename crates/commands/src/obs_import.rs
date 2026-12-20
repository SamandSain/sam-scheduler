//! Reviewed XER/XML import of project and WBS responsible managers.
use crate::{Result, Session, obs_xer::{ObsRow, rows_from_xer}};
use sam_domain::{obs::{Change, Directory, ImportPolicy, Node}, workspace::{ProjectDocument, ProjectState}};
use sam_exchange::{TextEncoding, XerDocument};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

type Path = Vec<String>;
type Links = Vec<(Option<String>, String)>;
type Members = Vec<(i64, ProjectDocument)>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case", deny_unknown_fields)]
pub enum FileSource {
    Xer { #[serde(with = "wire_bytes")] bytes: Vec<u8>, encoding: String, policy: ImportPolicy },
    Xml { #[serde(with = "wire_bytes")] bytes: Vec<u8> },
    Xlsx { #[serde(with = "wire_bytes")] bytes: Vec<u8>, template: Option<sam_exchange::xlsx_template::Template> },
}

/// A file's bytes on the wire: base64 text (a third larger than the file, instead of the three or four characters a
/// JSON list of numbers takes per byte, so a file of about 12 MB fits the shared server's 16 MiB request limit where
/// one of about 5 MB did). A list of numbers, as earlier builds sent, is still read.
mod wire_bytes {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserializer, Serializer, de::{self, SeqAccess, Visitor}};
    use std::fmt;

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        struct BytesVisitor;
        impl<'de> Visitor<'de> for BytesVisitor {
            type Value = Vec<u8>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the file's bytes as base64 text")
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Vec<u8>, E> {
                STANDARD.decode(text).map_err(|_| E::custom("the file's bytes are not valid base64 text"))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
                let mut bytes = Vec::new();
                while let Some(byte) = seq.next_element::<u8>()? {
                    bytes.push(byte);
                }
                Ok(bytes)
            }
        }
        deserializer.deserialize_any(BytesVisitor)
    }
}

/// The name a server gives in its `/health` answer (`"reads": [...]`) when it reads a file's bytes as base64 text. A server
/// that does not say it only reads the older list of numbers.
pub const READS_FILE_BASE64: &str = "file-base64";

/// A request body (a `FileRequest`, or a `PreviewCommit` holding one) as JSON for a server that does not read base64: the
/// file's bytes become the older list of numbers. A body with no file bytes is left as it is.
pub fn bytes_as_list(body: &mut serde_json::Value) {
    let source = if body.get("request").is_some() { body.get_mut("request").and_then(|request| request.get_mut("source")) } else { body.get_mut("source") };
    let Some(bytes) = source.and_then(|source| source.get_mut("bytes")) else { return };
    let Some(text) = bytes.as_str() else { return };
    use base64::{Engine, engine::general_purpose::STANDARD};
    if let Ok(decoded) = STANDARD.decode(text) {
        *bytes = serde_json::Value::Array(decoded.into_iter().map(serde_json::Value::from).collect());
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRequest {
    pub source: FileSource,
    pub context: sam_exchange::project_import::ImportContext,
    /// Explicit revisions for replacements. An unlisted project must be new.
    #[serde(default)]
    pub expected_revisions: BTreeMap<String, i64>,
    /// Projects of the file to add as a new project under the next free ID (ID-1, ID-2,...) when their ID is already
    /// stored (r35-B). Missing: none, as before. An XLSX workbook never takes it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub new_copies: BTreeSet<String>,
}

/// Rename the members named in `copies` whose ID is in `stored` to the next free copy ID, before anything is staged
/// (`xer_import_actions::rename_copy_in_group`). A member named in `copies` that is not stored is left as it is.
/// Returns one plain sentence per copy made. Refused when a copy is also given a replacement revision.
pub fn add_copies(members: &mut Members, copies: &BTreeSet<String>, stored: &BTreeSet<String>) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    if copies.is_empty() {
        return Ok(notes);
    }
    for id in copies {
        if !members.iter().any(|(_, doc)| doc.input.project.id == *id) {
            return Err(format!("{id} is not a project in the file, so it cannot be added as a copy."));
        }
    }
    let mut taken: BTreeSet<String> = stored.iter().map(|id| id.to_lowercase())
.chain(members.iter().map(|(_, doc)| doc.input.project.id.to_lowercase())).collect();
    let mut docs: Vec<&mut ProjectDocument> = Vec::new();
    let mut revisions = Vec::new();
    for (revision, doc) in members.iter_mut() {
        revisions.push(*revision);
        docs.push(doc);
    }
    for index in 0..docs.len() {
        let id = docs[index].input.project.id.clone();
        if !copies.contains(&id) || !stored.contains(&id) {
            continue;
        }
        if revisions[index] != 0 {
            return Err(format!("{id} is given both a replacement revision and a copy. Choose one."));
        }
        let copy = crate::xer_import_actions::free_copy_id(&taken, &id)?;
        taken.insert(copy.to_lowercase());
        crate::xer_import_actions::rename_copy_in_group(&mut docs, index, &copy)?;
        notes.push(format!("{id} is already stored, so this copy is added as a new project {copy}."));
    }
    Ok(notes)
}

/// The ID each project named in `copies` would be given when it is added as a copy: the projects of the file in order
/// (`ids`), against the IDs already stored (`stored`). Only a stored ID in `copies` gets a copy ID. It follows the same
/// order and rule as `add_copies`, so a window can say the new ID before anything is renamed or stored.
pub fn planned_copy_ids(ids: &[String], copies: &BTreeSet<String>, stored: &BTreeSet<String>) -> Result<BTreeMap<String, String>> {
    let mut taken: BTreeSet<String> = stored.iter().map(|id| id.to_lowercase())
.chain(ids.iter().map(|id| id.to_lowercase())).collect();
    let mut planned = BTreeMap::new();
    for id in ids {
        if !copies.contains(id) || !stored.contains(id) {
            continue;
        }
        let copy = crate::xer_import_actions::free_copy_id(&taken, id)?;
        taken.insert(copy.to_lowercase());
        planned.insert(id.clone(), copy);
    }
    Ok(planned)
}

/// One XER file holding several projects, from each project's own Windows-1252 XER (`(project ID, file bytes)`), the
/// way a group export joins them. Used to make a multi-project file.
pub fn join_xer_files(parts: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let parts: Vec<_> = parts.iter().map(|(project, bytes)| sam_exchange::xer_join::Part {
        project, bytes, encoding: TextEncoding::Windows1252,
    }).collect();
    sam_exchange::xer_join::join(&parts, &[]).map(|joined| joined.bytes)
}

impl FileRequest {
    pub fn is_xlsx(&self) -> bool {
        matches!(self.source, FileSource::Xlsx { .. })
    }

    fn workbook_preview(&self, preview: &Preview) -> Result<String> {
        let payload = serde_json::to_vec(&("sam-xlsx-import", self, &preview.preview_sha256))
.map_err(|e| e.to_string())?;
        Ok(sam_domain::sha256(&payload))
    }

    #[cfg(feature = "local-store")]
    pub fn preview_local_workbook(&self, store: &Workspace) -> Result<Preview> {
        if !self.is_xlsx() {
            return Err("Choose an XLSX workbook.".into());
        }
        let (members, policy) = self.members()?;
        let mut preview = preview_with_policy(store, &members, policy)?.ok_or("The workbook contains no reviewable changes.")?;
        preview.preview_sha256 = self.workbook_preview(&preview)?;
        Ok(preview)
    }

    #[cfg(feature = "local-store")]
    pub fn commit_local_workbook(&self, store: &mut Workspace, approved: &str) -> Result<Preview> {
        if !self.is_xlsx() {
            return Err("Choose an XLSX workbook.".into());
        }
        let (members, policy) = self.members()?;
        let preview = preview_with_policy(store, &members, policy)?.ok_or("The workbook contains no reviewable changes.")?;
        if self.workbook_preview(&preview)? != approved {
            return Err("The workbook or its import result changed since Preview. Nothing was saved.".into());
        }
        let mut receipt = commit_with_policy(store, members, policy, &preview.preview_sha256)?;
        receipt.preview_sha256 = approved.into();
        Ok(receipt)
    }


    /// `members` with the copies of `new_copies` made for the stored IDs in `stored`, and a note for each.
    pub fn members_with_copies(&self, stored: &BTreeSet<String>) -> Result<(Members, ImportPolicy, Vec<String>)> {
        let (mut members, policy) = self.members()?;
        let notes = add_copies(&mut members, &self.new_copies, stored)?;
        Ok((members, policy, notes))
    }

    pub fn members(&self) -> Result<(Members, ImportPolicy)> {
        let (documents, policy): (Vec<ProjectDocument>, _) = match &self.source {
            FileSource::Xer { bytes, encoding, policy } => {
                let previews = crate::preview_workspace_xer_bytes(
                    bytes.clone(), TextEncoding::parse(encoding)?, self.context.clone(),
)?;
                (previews.into_iter().map(|p| p.document).collect(), *policy)
            }
            // X9: every Project of the file, each with its own part of the XML and the baselines it owns.
            FileSource::Xml { bytes } => (
                sam_exchange::xml_import::preview_packet(bytes.clone(), self.context.clone())?
.into_iter().map(|p| p.document).collect(),
                ImportPolicy::default(),
),
            FileSource::Xlsx { bytes, template } => {
                let (previews, _) = match template {
                    Some(template) => crate::xlsx_exchange::preview_workspace_xlsx_template(bytes, template, self.context.clone())?,
                    None => crate::xlsx_exchange::preview_workspace_xlsx(bytes, self.context.clone())?,
                };
                if previews.is_empty() {
                    return Err("The workbook contains no projects.".into());
                }
                (previews.into_iter().map(|p| p.document).collect(), ImportPolicy::DoNotImport)
            }
        };
        if self.expected_revisions.iter().any(|(id, revision)| *revision <= 0
            || !documents.iter().any(|p| p.input.project.id == *id)) {
            return Err("Expected revisions must identify projects in the import and be positive.".into());
        }
        let members = documents.into_iter().map(|document| {
            (self.expected_revisions.get(&document.input.project.id).copied().unwrap_or(0), document)
        }).collect();
        Ok((members, policy))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Preview {
    pub obs_revision: i64,
    pub additions: BTreeMap<String, Node>,
    pub updates: BTreeMap<String, NodeUpdate>,
    pub policy: ImportPolicy,
    pub projects: Vec<ProjectPreview>,
    pub manager_paths: BTreeMap<String, String>,
    pub notes: Vec<String>,
    pub preview_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeUpdate {
    pub before: Node,
    pub after: Node,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectPreview {
    pub project: String,
    pub expected_revision: i64,
    pub managers: BTreeMap<String, String>,
    pub current_managers: BTreeMap<String, String>,
    pub source_managers: BTreeMap<String, Vec<String>>,
    pub source_obs: Vec<ObsRow>,
    /// Source OBS ID and the saved row it matched before this import.
    pub matched_obs: BTreeMap<String, MatchedNode>,
    pub baseline: Option<crate::xml_baseline_import::Report>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatchedNode {
    pub local_id: String,
    pub current: Node,
}

pub struct Staged {
    pub preview: Preview,
    pub change: Change,
    pub states: Vec<ProjectState>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AccessChange {
    pub project: String,
    pub account: String,
    pub before: Option<AccessGrant>,
    pub after: Option<AccessGrant>,
}

#[derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize)]
pub struct AccessGrant {
    pub profile: String,
    pub obs: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SharedPreview {
    pub import: Preview,
    pub access_changes: Vec<AccessChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbook: Option<WorkbookReview>,
    pub preview_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkbookReview {
    pub sha256: String,
    pub bytes: usize,
    pub projects: Vec<WorkbookProject>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkbookProject {
    pub id: String,
    pub activities: usize,
    pub relationships: usize,
    pub wbs_rows: usize,
}

/// Resolve paths inside one source, never against another file's numeric IDs.
struct SourceDirectory<'a> {
    ids: BTreeMap<&'a str, Vec<&'a ObsRow>>,
    paths: BTreeMap<Path, usize>,
}

impl<'a> SourceDirectory<'a> {
    fn new(rows: &'a [ObsRow]) -> Self {
        let mut source = Self { ids: BTreeMap::new(), paths: BTreeMap::new() };
        for row in rows {
            source.ids.entry(&row.id).or_default().push(row);
        }
        for id in source.ids.keys() {
            if let Ok(branch) = source.branch(id) {
                *source.paths.entry(Self::key(&branch)).or_default() += 1;
            }
        }
        source
    }

    fn branch(&self, id: &str) -> Result<Vec<&'a ObsRow>> {
        let mut branch = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = Some(id);
        while let Some(id) = at {
            let rows = self.ids.get(id).ok_or_else(|| format!("OBS ID {id} is missing from the source directory"))?;
            let [row] = rows.as_slice() else {
                return Err(format!("OBS ID {id} appears multiple times in the source directory"));
            };
            if !seen.insert(id) || branch.len() >= 200 {
                return Err(format!("OBS ID {id} has a cyclic or overly deep source hierarchy"));
            }
            branch.push(*row);
            at = row.parent.as_deref();
        }
        branch.reverse();
        Ok(branch)
    }

    fn key(branch: &[&ObsRow]) -> Path {
        branch.iter().map(|row| row.name.trim().to_lowercase()).collect()
    }

    fn resolve(&self, id: &str, tree: &mut Directory, directory_only: bool) -> Result<String> {
        self.resolve_with_policy(id, tree, directory_only, ImportPolicy::KeepExisting)
    }

    fn resolve_with_policy(&self, id: &str, tree: &mut Directory, directory_only: bool, policy: ImportPolicy) -> Result<String> {
        let branch = self.branch(id)?;
        let path = Self::key(&branch);
        // Validate the entire chain before writing even an ancestor to the staged directory.
        for (i, row) in branch.iter().enumerate() {
            if self.paths.get(&path[..=i]) != Some(&1) {
                return Err(format!("OBS ID {id} has an ambiguous source path through {}", row.name));
            }
            let name = row.name.trim();
            if name.is_empty() || name.len() > 100 || name.chars().any(char::is_control)
                || row.description.as_ref().is_some_and(|description| description.len() > 4000)
            {
                return Err(format!("OBS ID {} has an invalid name or description", row.id));
            }
        }
        let mut parent = None;
        for (i, row) in branch.iter().enumerate() {
            let existing = tree.nodes.iter().find(|(_, node)| {
                node.parent == parent && node.name.to_lowercase() == path[i]
            });
            let mapped = if let Some((id, previous)) = existing {
                let id = id.clone();
                if policy == ImportPolicy::UpdateExisting {
                    let incoming = Node {
                        name: row.name.trim().to_owned(),
                        description: row.description.clone().unwrap_or_else(|| previous.description.clone()),
                        parent: parent.clone(),
                        seq: row.seq.unwrap_or(previous.seq),
                    };
                    tree.nodes.insert(id.clone(), incoming);
                }
                id
            } else {
                let key = serde_json::to_vec(&path[..=i]).map_err(|error| error.to_string())?;
                let hash = sam_domain::sha256(&key);
                // An explicitly created node may already use the preferred ID.
                let preferred = format!("XER-{}", row.id);
                let preferred = (directory_only && preferred.len() <= 40 && !preferred.chars().any(char::is_control))
.then_some(preferred);
                let ids = (0..=tree.nodes.len()).map(|n| format!("OBS-{}-{n}", &hash[..28]));
                let id = preferred.into_iter().chain(ids).find(|id| !tree.nodes.contains_key(id))
.ok_or("No free ID for the imported OBS element.")?;
                tree.nodes.insert(id.clone(), Node {
                    name: row.name.trim().to_owned(),
                    description: row.description.clone().unwrap_or_default(),
                    parent: parent.clone(),
                    seq: row.seq.unwrap_or_default(),
                });
                id
            };
            parent = Some(mapped);
        }
        parent.ok_or_else(|| format!("OBS ID {id} has no source path"))
    }
}

pub(super) fn directory_additions(current: &Directory, rows: &[ObsRow]) -> Result<(Change, Vec<String>)> {
    let source = SourceDirectory::new(rows);
    let mut tree = current.clone();
    for row in rows {
        source.resolve(&row.id, &mut tree, true)?;
    }
    tree.validate()?;
    let mut change = Change { expected_revision: current.revision, ..Default::default() };
    let mut notes = Vec::new();
    for (id, node) in &tree.nodes {
        if !current.nodes.contains_key(id) {
            change.upsert.insert(id.clone(), node.clone());
            notes.push(format!("Adds OBS element {}", tree.path(id)));
        }
    }
    if change.upsert.is_empty() {
        return Err("Every OBS element of the file is already in the OBS; nothing to add".into());
    }
    Ok((change, notes))
}

fn parse_xer(source: &sam_domain::workspace::XerSource) -> Result<XerDocument> {
    if sam_domain::sha256(&source.bytes) != source.sha256 {
        return Err("The retained XER failed its checksum.".into());
    }
    XerDocument::parse_as_compat_loads(source.bytes.clone(), TextEncoding::parse(&source.encoding)?)
.map(|(xer, _)| xer)
}

fn xer_links(xer: &XerDocument, project: &str) -> Result<Links> {
    let p = xer.table("PROJECT")?;
    let [row] = p.rows.as_slice() else { return Err("OBS mapping requires a scoped working XER".into()) };
    if row[p.field("proj_short_name")?] != project {
        return Err("The working XER belongs to a different project.".into());
    }
    let pid = &row[p.field("proj_id")?];
    let wbs = xer.table("PROJWBS")?;
    let Ok(obs) = wbs.field("obs_id") else { return Ok(Vec::new()) };
    let id = wbs.field("wbs_id")?;
    let owner = wbs.field("proj_id")?;
    let root_flag = wbs.field("proj_node_flag")?;
    let roots = wbs.rows.iter().filter(|row| &row[owner] == pid && row[root_flag] == "Y").count();
    if roots != 1 {
        return Err(format!("Project {project}: OBS mapping needs exactly one project WBS node"));
    }
    Ok(wbs.rows.iter().filter(|row| &row[owner] == pid && !row[obs].trim().is_empty()).map(|row| {
        ((row[root_flag] != "Y").then(|| row[id].clone()), row[obs].clone())
    }).collect())
}

fn source_links(document: &ProjectDocument, xml: Option<Vec<u8>>) -> Result<(Result<Vec<ObsRow>>, Links)> {
    let source = document.source_xer.as_ref().ok_or("OBS mapping requires retained source input")?;
    let project = &document.input.project.id;
    if let Some(bytes) = xml {
        return sam_exchange::xml_obs::project_managers(bytes, project);
    }
    let working = parse_xer(source)?;
    let links = xer_links(&working, project)?;
    let read = |xer: &XerDocument| {
        if links.is_empty() && xer.table("OBS").is_err() {
            Ok(Vec::new())
        } else {
            rows_from_xer(xer)
        }
    };
    let rows = if let Some(packet) = &document.original_source_xer {
        parse_xer(packet).and_then(|xer| read(&xer))
    } else {
        read(&working)
    };
    Ok((rows, links))
}

/// Returns no extra review for a source with no OBS or XML baseline workflows.
#[cfg(feature = "local-store")]
pub fn preview(store: &Workspace, members: &[(i64, ProjectDocument)]) -> Result<Option<Preview>> {
    preview_with_policy(store, members, ImportPolicy::default())
}

/// The Import Preview of a project import even when it has nothing to say about managers or baselines (a plain new project).
/// Its `preview_sha256` is the approval code `commit_with_policy` takes, so an import with no other review still has the two steps.
#[cfg(feature = "local-store")]
pub fn preview_always(store: &Workspace, members: &[(i64, ProjectDocument)], policy: ImportPolicy) -> Result<Preview> {
    Ok(stage_local(store, members.iter().map(|(revision, doc)| (*revision, doc)), policy)?.into_preview())
}

#[cfg(feature = "local-store")]
pub fn preview_with_policy(store: &Workspace, members: &[(i64, ProjectDocument)], policy: ImportPolicy) -> Result<Option<Preview>> {
    let local = stage_local(store, members.iter().map(|(revision, doc)| (*revision, doc)), policy)?;
    Ok(local.into_review_details())
}

fn has_details(preview: &Preview) -> bool {
    preview.policy != ImportPolicy::default() || !preview.notes.is_empty() || preview.projects.iter().any(|p| {
        p.baseline.is_some() || !p.source_obs.is_empty() || !p.source_managers.is_empty() || !p.current_managers.is_empty()
    })
}

pub(crate) struct LocalStage {
    obs: Directory,
    staged: Staged,
}

impl LocalStage {
    pub(crate) fn preview(&self) -> &Preview {
        &self.staged.preview
    }

    pub(crate) fn into_preview(self) -> Preview {
        self.staged.preview
    }

    pub(crate) fn into_review_details(self) -> Option<Preview> {
        has_details(self.preview()).then(|| self.into_preview())
    }

    #[cfg(feature = "local-store")]
    pub(crate) fn save(&self, store: &mut Workspace) -> Result<Vec<i64>> {
        let change = (!self.staged.change.upsert.is_empty()).then_some(&self.staged.change);
        let members = self.preview().projects.iter().zip(&self.staged.states)
.map(|(project, state)| (project.expected_revision, state, true));
        // r23-import (B7): a verified copy of the whole workspace first; the journal Undo Last Import reads after.
        let backup = crate::import_safety::before_import(store)?;
        let revisions = store.save_obs_import(members, &self.obs, change)?;
        let items = self.preview().projects.iter().zip(&self.staged.states).zip(&revisions).map(|((project, state), revision)| {
            crate::import_safety::ImportedItem {
                project_id: project.project.clone(),
                name: state.document.name.clone(),
                kind: if project.expected_revision > 0 { crate::import_safety::Kind::Replaced } else { crate::import_safety::Kind::Added },
                revision_before: (project.expected_revision > 0).then_some(project.expected_revision),
                revision_after: *revision,
            }
        }).collect();
        crate::import_safety::record_import(store, &backup, items);
        Ok(revisions)
    }
}

#[cfg(feature = "local-store")]
pub(crate) fn stage_local<'a>(
    store: &Workspace,
    members: impl IntoIterator<Item = (i64, &'a ProjectDocument)>,
    policy: ImportPolicy,
) -> Result<LocalStage> {
    let members: Vec<_> = members.into_iter().collect();
    let revisions: BTreeMap<_, _> = store.list()?.into_iter().map(|p| (p.id, p.revision)).collect();
    let mut before = BTreeMap::new();
    for (expected, doc) in &members {
        let id = &doc.input.project.id;
        require_revision(id, *expected, revisions.get(id).copied().unwrap_or(0))?;
        if *expected > 0 {
            store.require_local_project_writable(id)?;
            let saved = store.load(id)?;
            require_revision(id, *expected, saved.revision)?;
            before.insert(id.clone(), (saved.revision, saved.state));
        }
    }
    let obs = store.obs()?;
    let staged = stage_members(&obs, &before, &members, policy)?;
    Ok(LocalStage { obs, staged })
}

fn require_revision(id: &str, expected: i64, actual: i64) -> Result<()> {
    if expected == actual {
        return Ok(());
    }
    if expected == 0 {
        return Err(format!("Project {id} already exists at revision {actual}. Use a different Project ID or import into a separate workspace. Nothing was saved."));
    }
    Err(format!("{id} changed since Import Preview (expected {expected}, found {actual}). Review the import again."))
}

fn subject_links(document: &ProjectDocument, links: Links, notes: &mut Vec<String>) -> Result<BTreeMap<String, Vec<String>>> {
    let mut subjects = BTreeMap::<String, Vec<String>>::new();
    if links.is_empty() {
        return Ok(subjects);
    }
    let report = crate::report_retained_source(document)?;
    let wbs_map = report.identity_maps.get("PROJWBS");
    for (wbs, obs_id) in links {
        let subject = match wbs {
            None => "project".to_owned(),
            Some(wbs_id) => {
                let Some(target) = wbs_map.and_then(|ids| ids.get(&wbs_id)) else {
                    notes.push(format!("{}: source WBS {wbs_id} names OBS {obs_id} and has no imported match.", document.input.project.id));
                    continue;
                };
                format!("wbs:{target}")
            }
        };
        subjects.entry(subject).or_default().push(obs_id);
    }
    Ok(subjects)
}

/// Reused by both stores. Only resolved paths can become project/WBS assignments.
pub fn stage(obs: &Directory, before: &BTreeMap<String, (i64, ProjectState)>, members: &[(i64, ProjectDocument)], policy: ImportPolicy) -> Result<Staged> {
    let members: Vec<_> = members.iter().map(|(revision, doc)| (*revision, doc)).collect();
    stage_members(obs, before, &members, policy)
}

fn stage_members(
    obs: &Directory,
    before: &BTreeMap<String, (i64, ProjectState)>,
    members: &[(i64, &ProjectDocument)],
    policy: ImportPolicy,
) -> Result<Staged> {
    let mut tree = obs.clone();
    let mut notes = Vec::new();
    let mut projects = Vec::new();
    let mut states = Vec::new();
    let mut seen = BTreeSet::new();
    if members.is_empty() {
        return Err("No projects selected for import".into());
    }
    for (revision, document) in members {
        let project = &document.input.project.id;
        if !seen.insert(project) {
            return Err(format!("Project {project} occurs twice in the import."));
        }
        let saved = before.get(project);
        require_revision(project, *revision, saved.map_or(0, |(r, _)| *r))?;
        crate::compat_conversion::require_conversion_record(document, "Nothing was imported.")?;
        let source = document.source_xer.as_ref().ok_or("OBS mapping requires retained source input")?;
        let xml = sam_exchange::xml_import::retained_xml(source)?;
        let is_xml = xml.is_some();
        let (rows, links) = source_links(document, xml.clone())?;
        let source_managers = subject_links(document, links, &mut notes)?;
        let current_managers = saved.and_then(|(_, s)| s.document.project_record.as_ref())
.map(|r| r.responsible_managers.clone()).unwrap_or_default();
        let mut managers = current_managers.clone();
        managers.retain(|subject, id| {
            let valid_subject = subject == "project" || subject.strip_prefix("wbs:")
.is_some_and(|id| document.input.wbs.iter().any(|wbs| wbs.id == id));
            valid_subject && obs.nodes.contains_key(id)
        });
        let mut imported = BTreeMap::new();
        let mut source_obs = Vec::new();
        let mut matched_obs = BTreeMap::new();
        match rows {
            Err(error) => notes.push(format!("{project}: {error}. Incoming manager references remain unresolved.")),
            Ok(rows) => {
                let source = SourceDirectory::new(&rows);
                if !is_xml && policy != ImportPolicy::DoNotImport {
                    for row in &rows {
                        match source.resolve_with_policy(&row.id, &mut tree, false, policy) {
                            Ok(local_id) => {
                                if let Some(current) = obs.nodes.get(&local_id) {
                                    matched_obs.insert(row.id.clone(), MatchedNode { local_id, current: current.clone() });
                                }
                            }
                            Err(error) => notes.push(format!("{project}: {error}. OBS row {} was skipped.", row.id)),
                        }
                    }
                }
                for (subject, ids) in &source_managers {
                    let [id] = ids.as_slice() else {
                        notes.push(format!("{project} {subject}: more than one source manager reference."));
                        continue;
                    };
                    if !is_xml && policy == ImportPolicy::DoNotImport {
                        continue;
                    }
                    if !is_xml && policy == ImportPolicy::KeepExisting && managers.contains_key(subject) {
                        continue;
                    }
                    let matched = source.resolve_with_policy(id, &mut tree, false, if is_xml { ImportPolicy::KeepExisting } else { policy });
                    match matched {
                        Ok(mapped) => {
                            managers.insert(subject.clone(), mapped.clone());
                            imported.insert(subject.clone(), mapped);
                        }
                        Err(error) => notes.push(format!("{project} {subject}: {error}.")),
                    }
                }
                source_obs = rows;
            }
        }
        let mut document = (*document).clone();
        if !managers.is_empty() || document.project_record.is_some() {
            let record = document.project_record.get_or_insert_with(Default::default);
            record.responsible_managers.clone_from(&managers);
            record.imported_responsible_managers = imported;
        }
        let mut session = Session::new(document)?;
        let baseline = match xml {
            Some(bytes) => {
                let next_revision = revision.checked_add(1).ok_or("Project revisions exhausted")?;
                Some(crate::xml_baseline_import::stage(&mut session, saved.map(|(_, s)| s), next_revision, bytes)?)
            }
            None => {
                // Baselines and their assignments belong to the project, not to the file: a replacement keeps the
                // ones captured in SAM (round-2 finding R5-3). If they cannot be kept the Preview says so plainly.
                if let Some((_, old)) = saved.filter(|(_, old)| !old.baselines.is_empty() || !old.baseline_assignments.is_empty()) {
                    let mut next = session.state().clone();
                    next.baselines.clone_from(&old.baselines);
                    next.baseline_assignments.clone_from(&old.baseline_assignments);
                    match crate::baselines::validate_saved(&next) {
                        Ok(()) => {
                            notes.push(format!("{project}: the project's {} saved baseline(s) and its baseline assignment(s) stay with it; a replacement does not remove them.", old.baselines.len()));
                            session.replace(next);
                        }
                        Err(error) => notes.push(format!("{project}: the project's {} saved baseline(s) and its baseline assignment(s) cannot be kept with the new file ({error}), so this replacement removes them. They stay in the earlier revision in Revision History.", old.baselines.len())),
                    }
                }
                None
            }
        };
        let state = session.state().clone();
        let data_bytes = serde_json::to_vec(&state).map_err(crate::error)?.len()
.saturating_sub(state.document.xer_payload_allowance());
        if data_bytes > sam_domain::workspace::MAX_PROJECT_DATA_BYTES {
            return Err(format!("{project}: Import exceeds the workspace project data limit."));
        }
        states.push(state);
        projects.push(ProjectPreview { project: project.clone(), expected_revision: *revision, managers, current_managers, source_managers, source_obs, matched_obs, baseline });
    }
    tree.validate()?;
    let manager_paths = projects.iter().flat_map(|p| p.managers.values().chain(p.current_managers.values()))
.map(|id| (id.clone(), tree.path(id))).collect();
    let change = Change {
        expected_revision: obs.revision,
        upsert: tree.nodes.into_iter().filter(|(id, row)| obs.nodes.get(id) != Some(row)).collect(),
..Default::default()
    };
    let additions = change.upsert.iter().filter(|(id, _)| !obs.nodes.contains_key(*id))
.map(|(id, node)| (id.clone(), node.clone())).collect();
    let updates = change.upsert.iter().filter_map(|(id, after)| obs.nodes.get(id).map(|before| {
        (id.clone(), NodeUpdate { before: before.clone(), after: after.clone() })
    })).collect();
    let mut preview = Preview {
        obs_revision: obs.revision, additions, updates, policy, projects, manager_paths, notes, preview_sha256: String::new(),
    };
    let payload = serde_json::to_vec(&("sam-source-project-import-v2", obs, &change, &states, &preview)).map_err(|e| e.to_string())?;
    preview.preview_sha256 = sam_domain::sha256(&payload);
    Ok(Staged { preview, change, states })
}

#[cfg(feature = "local-store")]
pub fn commit(store: &mut Workspace, members: Members, approved: &str) -> Result<Preview> {
    commit_with_policy(store, members, ImportPolicy::default(), approved)
}

#[cfg(feature = "local-store")]
pub fn commit_with_policy(store: &mut Workspace, members: Members, policy: ImportPolicy, approved: &str) -> Result<Preview> {
    let local = stage_local(store, members.iter().map(|(revision, doc)| (*revision, doc)), policy)?;
    if local.preview().preview_sha256 != approved {
        return Err("The import result changed since Preview. Nothing was saved.".into());
    }
    local.save(store)?;
    Ok(local.into_preview())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_import_distinguishes_an_existing_id_from_a_stale_revision() {
        assert!(require_revision("A", 0, 2).unwrap_err().contains("already exists at revision 2"));
        assert!(require_revision("A", 1, 2).unwrap_err().contains("changed since"));
    }

    fn row(id: &str, name: &str, parent: Option<&str>) -> ObsRow {
        ObsRow {
            id: id.into(), name: name.into(), parent: parent.map(str::to_owned),
            description: None, seq: None,
        }
    }

    #[test]
    fn ambiguous_and_missing_source_ids_never_create_nodes_or_use_another_files_id() {
        let rows = [
            row("1", "North", None), row("2", "Lead", Some("1")), row("3", "Lead", Some("1")),
            row("5", "South", None), row("5", "Other branch", None), row("8", "Unknown parent", Some("7")),
        ];
        let source = SourceDirectory::new(&rows);
        let mut tree = Directory::default();
        assert!(source.resolve("2", &mut tree, false).unwrap_err().contains("ambiguous"));
        assert!(source.resolve("5", &mut tree, false).unwrap_err().contains("multiple"));
        assert!(source.resolve("8", &mut tree, false).unwrap_err().contains("missing"));
        assert!(tree.nodes.is_empty());
        let other = [row("2", "Independent", None)];
        let mapped = SourceDirectory::new(&other).resolve("2", &mut tree, false).unwrap();
        assert_eq!(tree.nodes[&mapped].name, "Independent");
        assert!(source.resolve("2", &mut tree, false).is_err());
    }

    /// Round 3 H-D: a file's bytes travel as base64 text (a 12 MB file fits the 16 MiB request limit), and the list of
    /// numbers earlier builds sent is still read.
    #[test]
    fn a_files_bytes_go_over_the_wire_as_base64_and_the_older_list_is_still_read() {
        let source = FileSource::Xml { bytes: (0..=255u8).collect() };
        let text = serde_json::to_string(&source).unwrap();
        assert!(text.contains("\"bytes\":\"AAECAw"), "{text}");
        assert!(text.len() < 400, "256 bytes take well under the 900 characters of a list of numbers: {}", text.len());
        match serde_json::from_str::<FileSource>(&text).unwrap() {
            FileSource::Xml { bytes } => assert_eq!(bytes, (0..=255u8).collect::<Vec<_>>()),
            other => panic!("read back as {other:?}"),
        }
        match serde_json::from_str::<FileSource>(r#"{"format":"xml","bytes":[60,80,62]}"#).unwrap() {
            FileSource::Xml { bytes } => assert_eq!(bytes, b"<P>"),
            other => panic!("read back as {other:?}"),
        }
        assert!(serde_json::from_str::<FileSource>(r#"{"format":"xml","bytes":"!!!"}"#).is_err());
    }

    /// Round 4 J-D: a body for a server that does not read base64 carries the older list of numbers, bare or inside the
    /// approval envelope, and still reads back as the same file.
    #[test]
    fn an_older_server_is_sent_the_list_form_of_a_files_bytes() {
        let source = FileSource::Xml { bytes: b"<P>".to_vec() };
        let mut bare = serde_json::json!({ "source": serde_json::to_value(&source).unwrap() });
        bytes_as_list(&mut bare);
        assert_eq!(bare["source"]["bytes"], serde_json::json!([60, 80, 62]));
        let mut approval = serde_json::json!({ "request": { "source": serde_json::to_value(&source).unwrap() }, "preview_sha256": "x" });
        bytes_as_list(&mut approval);
        assert_eq!(approval["request"]["source"]["bytes"], serde_json::json!([60, 80, 62]));
        match serde_json::from_value::<FileSource>(approval["request"]["source"].clone()).unwrap() {
            FileSource::Xml { bytes } => assert_eq!(bytes, b"<P>"),
            other => panic!("read back as {other:?}"),
        }
    }
}
