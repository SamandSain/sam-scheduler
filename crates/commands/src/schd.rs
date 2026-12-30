//! SAM's own project file, `.schd` (28 Dec 2026, the project documentation): one project with everything SAM keeps for it, in one file.
//!
//! It is a ZIP, as.docx and.xlsx are. `contents.json` says what the file is, which version of the format it has and the size and
//! SHA-256 of every other part; `project.json` is the whole project (`Session::whole_project_bytes`: inputs, baselines, layouts,
//! leveled result, dates and the original XER); `records.json` holds what a workspace keeps beside the project
//! (Schedule Health's deliberate marks, Time Impact and Window Analyses, submission records, pack settings), which `.sam.json`
//! leaves out; `attachments/` holds the schedule copy of each submission.
//!
//! The records can be left out: an analysis of a delay is not for the other side of a claim, and a file is easily passed on.
//! Other programs use the ending `.schd` too, so what a file is comes from its contents. A file of a newer format, a damaged one
//! and one with a part this version does not know are refused in plain words: nothing is dropped in silence.
use crate::shared_records::{Kind, RecordStore, Stored};
use crate::{Result, Session, import_session_bytes};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};
use std::path::Path;

pub const EXTENSION: &str = ".schd";
pub const FORMAT: &str = "sam-schedule";
pub const VERSION: u32 = 1;

const CONTENTS: &str = "contents.json";
const PROJECT: &str = "project.json";
const RECORDS: &str = "records.json";
const ATTACHMENTS: &str = "attachments/";
/// `contents.json` is small; the parts are bounded by what it says and by these.
const MAX_CONTENTS: u64 = 4 * 1024 * 1024;
const MAX_PARTS: usize = 10_000;
/// All parts together, unpacked.
const MAX_UNPACKED: u64 = 1024 * 1024 * 1024;

const NOT_OURS: &str = "This .schd file was not made by SAM Scheduler. Other programs use the same ending. Nothing was opened.";
const NEWER: &str = "This file was made by a newer version of SAM Scheduler. Update SAM Scheduler to open it. Nothing was opened.";

/// Whether a path has SAM's ending.
pub fn is_schd(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("schd"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    pub format: String,
    pub version: u32,
    /// "SAM Scheduler 0.5.4".
    pub made_by: String,
    /// UTC, labelled: `YYYY-MM-DD HH:MM UTC`.
    pub made_at: String,
    pub project_id: String,
    pub project_name: String,
    pub parts: Vec<Part>,
}

/// One record as the file holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackedRecord {
    pub kind: Kind,
    pub name: String,
    pub updated_by: String,
    pub updated_at: String,
    pub body: serde_json::Value,
    /// The part that holds its attached file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<String>,
}

/// How many of each a file holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub analyses: usize,
    pub submissions: usize,
    pub marks: usize,
}

impl Counts {
    fn of<'a>(records: impl Iterator<Item = (Kind, &'a serde_json::Value)>) -> Self {
        let mut counts = Counts::default();
        for (kind, body) in records {
            match kind {
                Kind::TimeImpact | Kind::WindowAnalysis => counts.analyses += 1,
                Kind::Submission => counts.submissions += 1,
                Kind::HealthMarks => counts.marks += body.get("marks").and_then(|m| m.as_array()).map_or(0, Vec::len),
                Kind::PackSettings => {}
            }
        }
        counts
    }

    pub fn none(self) -> bool {
        self == Counts::default()
    }
}

/// A `.schd` read and checked. The project itself is read again when it is added.
#[derive(Clone)]
pub struct Opened {
    pub contents: Contents,
    /// `project.json`, as it stands in the file.
    pub project: Vec<u8>,
    pub records: Vec<PackedRecord>,
    attachments: Vec<(String, Vec<u8>)>,
    pub project_id: String,
    pub project_name: String,
    pub data_date: String,
    pub activities: usize,
    pub counts: Counts,
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Opened({}, {} records)", self.project_id, self.records.len())
    }
}

/// Whether a saved analysis is about the project: it names it (or an ID it had before) as what it read.
fn names_project(value: &serde_json::Value, ids: &[String]) -> bool {
    match value {
        serde_json::Value::Object(map) => map.iter().any(|(key, v)| (key == "project_id" && v.as_str().is_some_and(|v| ids.iter().any(|id| id == v))) || names_project(v, ids)),
        serde_json::Value::Array(all) => all.iter().any(|v| names_project(v, ids)),
        _ => false,
    }
}

/// Every record a store keeps for a project, each with its attached file.
fn records_of(store: &RecordStore, project: &str) -> Result<Vec<(Kind, Stored)>> {
    let mut out = vec![];
    let own = store.records(project);
    for kind in [Kind::HealthMarks, Kind::PackSettings, Kind::Submission] {
        for listed in own.list(kind)? {
            let whole = if listed.attachment_bytes == 0 { listed } else { own.read(kind, &listed.name)?.ok_or("A record changed while the file was being made. Nothing was written; try again.")? };
            out.push((kind, whole));
        }
    }
    // A local workspace keeps its analyses for the whole workspace; a shared project's are its own.
    if store.is_shared() {
        out.extend(own.list(Kind::TimeImpact)?.into_iter().map(|s| (Kind::TimeImpact, s)));
        return Ok(out);
    }
    #[allow(unused_mut)]
    let mut ids = vec![project.to_owned()];
    #[cfg(feature = "local-store")]
    if let Some(path) = store.workspace() {
        ids.extend(sam_storage::Workspace::open_for_records(path)?.former_project_ids(project)?);
    }
    let all = store.records(crate::local_records::WORKSPACE_SCOPE);
    for kind in [Kind::TimeImpact, Kind::WindowAnalysis] {
        out.extend(all.list(kind)?.into_iter().filter(|s| names_project(&s.body, &ids)).map(|s| (kind, s)));
    }
    Ok(out)
}

fn part(name: &str, bytes: &[u8]) -> Part {
    Part { name: name.to_owned(), bytes: bytes.len() as u64, sha256: sam_domain::sha256(bytes) }
}

/// The project as a `.schd`. With a store, what it keeps beside the project goes along; without one the file holds the project
/// alone. Returns the file's bytes and what went along. Nothing is written.
pub fn pack(session: &Session, store: Option<&RecordStore>, version: &str) -> Result<(Vec<u8>, Counts)> {
    let doc = session.document();
    let mut parts = vec![(PROJECT.to_owned(), session.whole_project_bytes()?)];
    let mut records = vec![];
    if let Some(store) = store {
        for (kind, stored) in records_of(store, &doc.input.project.id)? {
            let attachment = stored.attachment.map(|bytes| {
                let name = format!("{ATTACHMENTS}{}.xer", parts.len());
                parts.push((name.clone(), bytes));
                name
            });
            records.push(PackedRecord { kind, name: stored.name, updated_by: stored.updated_by, updated_at: stored.updated_at, body: stored.body, attachment });
        }
        if !records.is_empty() {
            parts.push((RECORDS.to_owned(), crate::json(&records)?));
        }
    }
    if parts.iter().map(|(_, b)| b.len() as u64).sum::<u64>() > MAX_UNPACKED || parts.len() > MAX_PARTS {
        return Err("With its submissions and analyses this project is larger than one file can hold. Leave them out, or use Workspace > Backup instead. Nothing was written.".into());
    }
    let contents = Contents {
        format: FORMAT.into(),
        version: VERSION,
        made_by: format!("SAM Scheduler {version}"),
        made_at: crate::shared_records::now(),
        project_id: doc.input.project.id.clone(),
        project_name: doc.name.clone(),
        parts: parts.iter().map(|(name, bytes)| part(name, bytes)).collect(),
    };
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
    let first = (CONTENTS.to_owned(), serde_json::to_vec_pretty(&contents).map_err(|e| e.to_string())?);
    for (name, bytes) in std::iter::once(&first).chain(&parts) {
        zip.start_file(name.as_str(), options).map_err(|e| format!("Cannot write {name} into the file: {e}"))?;
        zip.write_all(bytes).map_err(|e| format!("Cannot write {name} into the file: {e}"))?;
    }
    let bytes = zip.finish().map_err(|e| format!("Cannot finish the file: {e}"))?.into_inner();
    Ok((bytes, Counts::of(records.iter().map(|r| (r.kind, &r.body)))))
}

fn damaged(part: &str) -> String {
    format!("This file is damaged, or it was changed outside SAM Scheduler ({part}). Nothing was opened. Ask for the file again.")
}

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// One part, never more of it than `most`.
fn read_part(zip: &mut Zip<'_>, name: &str, most: u64) -> Result<Vec<u8>> {
    let entry = zip.by_name(name).map_err(|_| damaged(name))?;
    let mut bytes = vec![];
    entry.take(most + 1).read_to_end(&mut bytes).map_err(|_| damaged(name))?;
    if bytes.len() as u64 > most {
        return Err(damaged(name));
    }
    Ok(bytes)
}

/// Read and check a `.schd`: what it is, its version, every part against its size and SHA-256, and that the project in it opens.
pub fn open(bytes: &[u8]) -> Result<Opened> {
    let mut zip: Zip<'_> = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| if bytes.starts_with(b"PK") { damaged("the end of the file") } else { NOT_OURS.to_owned() })?;
    if zip.by_name(CONTENTS).is_err() {
        return Err(NOT_OURS.into());
    }
    let head: serde_json::Value = serde_json::from_slice(&read_part(&mut zip, CONTENTS, MAX_CONTENTS)?).map_err(|_| damaged(CONTENTS))?;
    if head.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(NOT_OURS.into());
    }
    if head.get("version").and_then(serde_json::Value::as_u64).ok_or_else(|| damaged(CONTENTS))? > u64::from(VERSION) {
        return Err(NEWER.into());
    }
    let contents: Contents = serde_json::from_value(head).map_err(|_| damaged(CONTENTS))?;
    if contents.parts.iter().map(|p| p.bytes).fold(0, u64::saturating_add) > MAX_UNPACKED || contents.parts.len() > MAX_PARTS {
        return Err("This file unpacks to more than SAM Scheduler opens. Nothing was opened.".into());
    }
    // Every part the file has is named in its contents, once.
    let listed: std::collections::BTreeSet<&str> = contents.parts.iter().map(|p| p.name.as_str()).collect();
    if listed.len() != contents.parts.len() || zip.len() != contents.parts.len() + 1 {
        return Err(damaged(CONTENTS));
    }
    let (mut project, mut records, mut attachments) = (None, vec![], vec![]);
    for p in &contents.parts {
        let bytes = read_part(&mut zip, &p.name, p.bytes)?;
        if bytes.len() as u64 != p.bytes || sam_domain::sha256(&bytes) != p.sha256 {
            return Err(damaged(&p.name));
        }
        match p.name.as_str() {
            PROJECT => project = Some(bytes),
            RECORDS => records = serde_json::from_slice::<Vec<PackedRecord>>(&bytes).map_err(|_| damaged(RECORDS))?,
            name if name.starts_with(ATTACHMENTS) => attachments.push((name.to_owned(), bytes)),
            _ => return Err(NEWER.into()),
        }
    }
    let project = project.ok_or_else(|| damaged(PROJECT))?;
    if records.iter().filter_map(|r| r.attachment.as_ref()).any(|name| !attachments.iter().any(|(n, _)| n == name)) {
        return Err(damaged(RECORDS));
    }
    let session = import_session_bytes(&project)?;
    let doc = session.document();
    let counts = Counts::of(records.iter().map(|r| (r.kind, &r.body)));
    Ok(Opened {
        project_id: doc.input.project.id.clone(), project_name: doc.name.clone(), data_date: doc.input.project.data_date.clone(), activities: doc.input.activities.len(),
        contents, project, records, attachments, counts,
    })
}

/// The file at a path, read and checked.
pub fn open_file(path: &Path) -> Result<Opened> {
    crate::import_safety::note_source(path);
    let most = MAX_UNPACKED;
    let mut bytes = vec![];
    std::fs::File::open(path).and_then(|f| f.take(most + 1).read_to_end(&mut bytes)).map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    if bytes.len() as u64 > most {
        return Err("This file is larger than SAM Scheduler opens. Nothing was opened.".into());
    }
    open(&bytes)
}

impl Opened {
    /// The project of the file, not saved yet; under `id` when one is given.
    pub fn session(&self, id: Option<&str>) -> Result<Session> {
        let mut session = import_session_bytes(&self.project)?;
        if let Some(id) = id {
            session.as_new_project(id)?;
        }
        Ok(session)
    }

    /// Whether a project of the workspace is the one in the file, with nothing changed since. Another version of SAM may have written the
    /// same project in other words, so the file's is written anew before the two are set beside each other.
    pub fn same_as(&self, session: &Session) -> bool {
        session.whole_project_bytes().is_ok_and(|now| now == self.project || self.session(None).and_then(|file| file.whole_project_bytes()).is_ok_and(|file| file == now))
    }

    /// How many of the file's records the workspace does not have for the project `id`.
    #[cfg(feature = "local-store")]
    pub fn missing_records(&self, workspace: &Path, id: &str) -> Result<usize> {
        if self.records.is_empty() {
            return Ok(0);
        }
        let store = sam_storage::Workspace::open_for_records(workspace)?;
        let mut missing = 0;
        for r in &self.records {
            missing += usize::from(!holds(&store, r, id)?);
        }
        Ok(missing)
    }

    /// Put the file's records beside its project, saved as `id` in the workspace. Nothing already there is replaced: an analysis
    /// whose name another one has is added as "name (2)". Returns how many were added.
    #[cfg(feature = "local-store")]
    pub fn add_records(&self, workspace: &Path, id: &str) -> Result<usize> {
        use sam_storage::records::{RecordDecision, RecordNew};
        if self.records.is_empty() {
            return Ok(0);
        }
        let store = sam_storage::Workspace::open_for_records(workspace)?;
        let mut added = 0;
        for r in &self.records {
            // The same analysis came with an earlier file; marks, settings and submissions already there stay as they are.
            if holds(&store, r, id)? {
                continue;
            }
            let scope = scope_of(r.kind, id);
            let mut body = r.body.clone();
            let own_name = match r.kind { Kind::HealthMarks => Some("project"), Kind::Submission => Some("project_id"), _ => None };
            if let Some(key) = own_name { body[key] = id.into(); }
            let mut name = r.name.clone();
            crate::shared_records::check_name(r.kind, &name)?;
            let attachment = r.attachment.as_ref().and_then(|part| self.attachments.iter().find(|(n, _)| n == part)).map(|(_, bytes)| bytes.clone());
            for n in 2.. {
                match store.record_read(scope, r.kind.as_str(), &name)? {
                    None => {
                        let text = serde_json::to_string(&body).map_err(|e| e.to_string())?;
                        store.record_change(scope, r.kind.as_str(), &name, |now| match now {
                            Some(_) => Err("The workspace changed while the project was being added.".into()),
                            None => Ok(RecordDecision::Put(RecordNew { revision: 1, updated_by: r.updated_by.clone(), updated_at: r.updated_at.clone(), body: text, attachment: attachment.clone() })),
                        })?;
                        added += 1;
                        break;
                    }
                    // Another analysis has the name. A name has at most 80 characters (`time_impact::saved::clean_name`).
                    Some(_) => {
                        name = format!("{} ({n})", r.name.chars().take(70).collect::<String>().trim_end());
                        body["name"] = name.clone().into();
                    }
                }
            }
        }
        Ok(added)
    }
}

/// Analyses belong to a local workspace as a whole, the other records to their project.
#[cfg(feature = "local-store")]
fn scope_of(kind: Kind, project: &str) -> &str {
    if matches!(kind, Kind::TimeImpact | Kind::WindowAnalysis) { crate::local_records::WORKSPACE_SCOPE } else { project }
}

/// Whether the workspace has this record: an analysis with the same contents under any name, another record under its name.
#[cfg(feature = "local-store")]
fn holds(store: &sam_storage::Workspace, record: &PackedRecord, project: &str) -> Result<bool> {
    let scope = scope_of(record.kind, project);
    if scope == project {
        return Ok(store.record_read(scope, record.kind.as_str(), &record.name)?.is_some());
    }
    let nameless = |mut body: serde_json::Value| { if let Some(map) = body.as_object_mut() { map.remove("name"); } body };
    let ours = nameless(record.body.clone());
    Ok(store.records_list(scope, record.kind.as_str())?.iter().any(|row| serde_json::from_str(&row.body).is_ok_and(|held| nameless(held) == ours)))
}

/// What went along, for the line after an export and the window that opens a file, each its own words: "saved analyses: 2".
pub fn counted(counts: Counts) -> Vec<String> {
    let mut out = vec![];
    if counts.analyses > 0 { out.push(format!("saved analyses: {}", counts.analyses)); }
    if counts.submissions > 0 { out.push(format!("submissions: {}", counts.submissions)); }
    if counts.marks > 0 { out.push(format!("marked items: {}", counts.marks)); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new(crate::new_document("HARBOUR", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        for id in ["A", "B"] {
            s.execute(serde_json::from_value(serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap();
        }
        s.schedule().unwrap();
        s
    }

    fn zipped(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_file_opens_as_the_project_it_was_made_of() {
        let s = session();
        let (bytes, counts) = pack(&s, None, "9.9").unwrap();
        assert!(counts.none());
        let file = open(&bytes).unwrap();
        assert_eq!((file.project_id.as_str(), file.project_name.as_str(), file.activities, file.contents.made_by.as_str()), ("HARBOUR", "Harbour Street", 2, "SAM Scheduler 9.9"));
        assert!(file.same_as(&s));
        assert_eq!(file.session(None).unwrap().scheduled_finish(), s.scheduled_finish());
        assert_eq!(file.session(Some("HARBOUR-1")).unwrap().document().input.project.id, "HARBOUR-1");
    }

    #[test]
    fn other_files_newer_files_and_damaged_files_are_refused_in_words() {
        let says = |bytes: &[u8]| open(bytes).unwrap_err();
        assert_eq!(says(b"{\"timetable\": 1}"), NOT_OURS);
        assert_eq!(says(&zipped(&[("timetable.xml", b"<t/>")])), NOT_OURS);
        assert_eq!(says(&zipped(&[(CONTENTS, b"{\"format\": \"other\", \"version\": 1}")])), NOT_OURS);
        assert_eq!(says(&zipped(&[(CONTENTS, b"{\"format\": \"sam-schedule\", \"version\": 2, \"new\": true}")])), NEWER);
        let (good, _) = pack(&session(), None, "9.9").unwrap();
        assert!(says(&good[..good.len() / 2]).contains("damaged"));
        // A project changed by hand no longer has the SHA-256 its contents name.
        let mut zip = zip::ZipArchive::new(Cursor::new(good.as_slice())).unwrap();
        let contents = read_part(&mut zip, CONTENTS, MAX_CONTENTS).unwrap();
        let project = read_part(&mut zip, PROJECT, 1 << 30).unwrap();
        let changed = String::from_utf8(project.clone()).unwrap().replace("Harbour Street", "Harbour Straat");
        assert!(says(&zipped(&[(CONTENTS, &contents), (PROJECT, changed.as_bytes())])).contains("project.json"));
        // A part nobody listed is not passed over.
        assert!(says(&zipped(&[(CONTENTS, &contents), (PROJECT, &project), ("more.json", b"{}")])).contains("damaged"));
    }
}
