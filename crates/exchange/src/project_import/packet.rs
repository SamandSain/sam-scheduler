use super::{ImportContext, ImportReport, MAX_SOURCE_BYTES, Preview, Result, mapped, preview, xer_date};
use crate::{Table, TextEncoding, XerDocument};
use crate::precision::XerHours;
use sam_domain::{
    sha256,
    workspace::{ClosedPeerEvents, InterprojectEndpoint, InterprojectRelationship, XerSource},
};
use std::collections::{BTreeMap, BTreeSet};

// Shared records and the full packet occur in each standalone project state: four packets' worth
// (1 GiB at the 256 MiB source limit; the memory check, not this ceiling, decides what a computer can hold).
const MAX_RETAINED_BATCH_BYTES: usize = 4 * MAX_SOURCE_BYTES;

pub struct PacketProjectMetadata {
    pub links: Vec<InterprojectRelationship>,
    original_baseline_rows: usize,
    retains_closed_peer: bool,
    import_notes: Vec<String>,
    /// The project's links before the standard import turned its relationships to reference-only projects into
    /// external dates (`external_dates`); `None` when none of its links was turned. A project saved before
    legacy_links: Option<Vec<InterprojectRelationship>>,
    /// How many of the project's relationships became external dates on import.
    turned_into_dates: usize,
}

impl PacketProjectMetadata {
    fn empty() -> Self {
        Self { links: vec![], original_baseline_rows: 0, retains_closed_peer: false, import_notes: vec![], legacy_links: None, turned_into_dates: 0 }
    }

    /// Whether a saved project's interproject relationships agree with its original packet: the links the standard
    /// import keeps, or every link, its reference-only ones included.
    pub fn matches(&self, links: &[InterprojectRelationship]) -> bool {
        self.links == links || self.legacy_links.as_deref() == Some(links)
    }

    /// reference-only projects and reads them as closed-peer links, as it did then.
    pub fn for_document(mut self, links: &[InterprojectRelationship]) -> Self {
        if self.links != links && let Some(legacy) = self.legacy_links.take().filter(|legacy| legacy == links) {
            self.links = legacy;
            self.retains_closed_peer = true;
            self.turned_into_dates = 0;
        }
        self
    }

    pub fn annotate_report(self, report: &mut ImportReport) {
        report.notes.extend(self.import_notes);
        if self.turned_into_dates > 0 {
            report.notes.push(format!(
                "{} relationship(s) to a reference-only project in the file became External Early Start or External Late Finish dates of this project's activities (the relationship dates written in TASKPRED aref and arls); it imports neither the reference project nor those relationships.",
                self.turned_into_dates,
));
        }
        if self.original_baseline_rows > 0 {
            report.notes.push(format!(
                "The original packet retains {} baseline picker rows for projects outside this import.",
                self.original_baseline_rows,
));
        }
        if !self.links.is_empty() {
            report.notes.retain(|note| !note.starts_with("Use source name edits"));
            if self.retains_closed_peer {
                report.notes.push("A reference-only source peer is retained in the original packet. Schedule can use its retained activity dates when honoring a supported closed relationship.".into());
            } else {
                report.calculation_blockers.push(
                    "Interproject relationships require linked-project scheduling or saved closed-peer dates".into(),
);
            }
            report.interproject_relationships = self.links;
        }
    }
}

pub(crate) fn archive_project_code<'a>(projects: &'a Table, source_id: &str, project: &str) -> Result<&'a str> {
    let id_col = projects.field("proj_id")?;
    let name_col = projects.field("proj_short_name")?;
    let mut ids = BTreeSet::new();
    let mut codes = BTreeSet::new();
    let mut original = None;
    for row in &projects.rows {
        let id = row[id_col].as_str();
        let code = row[name_col].as_str();
        if id.is_empty() || code.is_empty() || !ids.insert(id) || !codes.insert(code) {
            return Err("The original XER must have distinct, nonempty numeric project IDs and codes".into());
        }
        if id == source_id {
            original = Some(code);
        } else if code == project {
            return Err("The project code belongs to a different project in the original XER".into());
        }
    }
    original.ok_or_else(|| "The working XER and original archive have different numeric project identities".into())
}

pub fn packet_metadata_for_project(source: &XerSource, working: &XerSource, project: &str) -> Result<PacketProjectMetadata> {
    let packet = crate::retained_packet(source)?;
    let projects = packet.table("PROJECT")?;
    if projects.rows.len() <= 1 {
        return Ok(PacketProjectMetadata::empty());
    }
    let id_col = projects.field("proj_id")?;
    let name_col = projects.field("proj_short_name")?;
    let (_, working_id) = crate::retained_project(working, Some(project))?;
    let original = archive_project_code(projects, &working_id, project)?;
    let ids = projects.rows.iter().map(|row| row[id_col].as_str()).collect();
    let (links, import_notes) = interproject_links(&packet, projects, id_col, name_col)?;
    let references = reference_projects(&packet, projects, id_col, &links)?;
    let turned = external_dates(&packet, &references)?.is_some();
    let mut metadata = metadata_for(original, &links, original_baseline_rows(&packet, &ids), &references, turned);
    if !metadata.links.is_empty() {
        metadata.import_notes = import_notes;
    }
    for link in metadata.links.iter_mut().chain(metadata.legacy_links.iter_mut().flatten()) {
        link.rekey_project(original, project);
    }
    Ok(metadata)
}

/// `packet_metadata_for_project` for a document: its links name every project by its SAM Project ID, through the
/// document's `source_project_ids` for projects whose ID changed since import. The file is unchanged.
pub fn packet_metadata_for_document(doc: &sam_domain::workspace::ProjectDocument) -> Result<PacketProjectMetadata> {
    let source = doc.original_source_xer.as_ref().ok_or("This project keeps no original source packet")?;
    let working = doc.source_xer.as_ref().ok_or("Original source schedule requires a working XER")?;
    let mut metadata = packet_metadata_for_project(source, working, &doc.input.project.id)?;
    for link in metadata.links.iter_mut().chain(metadata.legacy_links.iter_mut().flatten()) {
        for endpoint in [&mut link.predecessor, &mut link.successor] {
            let current = doc.sam_project_id(&endpoint.project).to_owned();
            endpoint.project = current;
        }
    }
    Ok(metadata)
}

fn metadata_for(
    project: &str,
    links: &[InterprojectRelationship],
    original_baseline_rows: usize,
    references: &BTreeSet<&str>,
    turned_into_dates: bool,
) -> PacketProjectMetadata {
    let links: Vec<_> = links.iter()
.filter(|link| link.predecessor.project == project || link.successor.project == project)
.cloned().collect();
    let to_reference = |link: &InterprojectRelationship| {
        references.contains(link.predecessor.source_project_id.as_str())
            || references.contains(link.successor.source_project_id.as_str())
    };
    // The standard behaviour imports a relationship to a reference-only project as an external date, never as a relationship.
    let (links, legacy_links) = if turned_into_dates && links.iter().any(to_reference) {
        (links.iter().filter(|link| !to_reference(link)).cloned().collect(), Some(links))
    } else {
        (links, None)
    };
    let retains_closed_peer = links.iter().any(to_reference);
    let turned_into_dates = legacy_links.as_ref().map_or(0, |all| all.len() - links.len());
    PacketProjectMetadata { links, original_baseline_rows, retains_closed_peer, import_notes: vec![], legacy_links, turned_into_dates }
}

/// The projects of a file the standard behaviour does not import: a project the file carries only for its relationships
/// (PROJECT.loaded_scope_level 1, no SCHEDOPTIONS row) linked to a project the standard behaviour does import. The 25.12 release imported
/// xer-parser/test, whose full project has a SCHEDOPTIONS row, and the public external-link sample (MultiprojectWithExternal), whose file
/// has no SCHEDOPTIONS table at all); a file of full projects (compat-viewer Hotel Project, 4 at level 7) is
/// imported whole.
fn reference_projects<'a>(
    packet: &'a XerDocument,
    projects: &'a Table,
    id_col: usize,
    links: &[InterprojectRelationship],
) -> Result<BTreeSet<&'a str>> {
    let Ok(scope) = projects.field("loaded_scope_level") else { return Ok(BTreeSet::new()) };
    if links.is_empty() {
        return Ok(BTreeSet::new());
    }
    let scheduled: BTreeSet<_> = match packet.table("SCHEDOPTIONS") {
        Ok(options) => {
            let owner = options.field("proj_id")?;
            options.rows.iter().map(|row| row[owner].as_str()).collect()
        }
        Err(_) => BTreeSet::new(),
    };
    let partial: BTreeSet<_> = projects.rows.iter().filter_map(|row| {
        let id = row[id_col].as_str();
        (row[scope] == "1" && !scheduled.contains(id)).then_some(id)
    }).collect();
    let known: BTreeSet<_> = projects.rows.iter().map(|row| row[id_col].as_str()).collect();
    let mut references = BTreeSet::new();
    for link in links {
        let p = link.predecessor.source_project_id.as_str();
        let s = link.successor.source_project_id.as_str();
        for (peer, full) in [(p, s), (s, p)] {
            if partial.contains(peer) && known.contains(full) && !partial.contains(full) {
                references.insert(*partial.get(peer).expect("known reference project"));
            }
        }
    }
    Ok(references)
}

/// What the standard import writes for the relationships of a file's imported projects to its reference-only
/// projects (`reference_projects`). The 25.12 release imports no such relationship. Instead the imported successor's
/// External Early Start is the relationship's TASKPRED.aref and the imported predecessor's External Late Finish
/// its TASKPRED.arls, for every type and lag (those dates already hold them):
///   its arls). The standard Schedule then reported 8 activities with external dates and 0 relationships with
///   other projects.
/// - xer-parser/test: M1320 has three FF links from project 935 with arefs 2026-04-09 09:40, 2026-03-31 09:40
///   and 2026-04-09 09:40; the standard behaviour wrote 2026-04-09 09:40, the latest. The file's own dates of the reference
///   activities (A7820 early finish 2026-02-03 09:40) are not used.
/// - ext-ignore-on: the relationships' aref and arls are blank (exported with relationships ignored) and
///   wrote no external date.
/// - the public external-link sample (MultiprojectWithExternal): A1010 gets the aref 2023-10-18 10:00.
/// Unverified: the earliest of several arls is taken by symmetry
/// with the arefs, and an external date already in the file is kept when it is the more restrictive.
/// `None` when the file has no reference-only project or does not carry these columns (TASKPRED aref and
/// arls, TASK external_early_start_date and external_late_end_date): its links keep SAM's closed-peer route.
struct ExternalDates {
    early_start: BTreeMap<(String, String), String>,
    late_finish: BTreeMap<(String, String), String>,
}

fn external_dates(packet: &XerDocument, references: &BTreeSet<&str>) -> Result<Option<ExternalDates>> {
    if references.is_empty() {
        return Ok(None);
    }
    let (Ok(links), Ok(tasks)) = (packet.table("TASKPRED"), packet.table("TASK")) else { return Ok(None) };
    let (Ok(aref), Ok(arls), Ok(from_project)) = (links.field("aref"), links.field("arls"), links.field("pred_proj_id")) else {
        return Ok(None);
    };
    if tasks.field("external_early_start_date").is_err() || tasks.field("external_late_end_date").is_err() {
        return Ok(None);
    }
    let to_project = links.field("proj_id")?;
    let predecessor = links.field("pred_task_id")?;
    let successor = links.field("task_id")?;
    let mut dates = ExternalDates { early_start: BTreeMap::new(), late_finish: BTreeMap::new() };
    for row in &links.rows {
        let (from, to) = (row[from_project].as_str(), row[to_project].as_str());
        if from.is_empty() || from == to {
            continue;
        }
        let (held, key, value, latest) = match (references.contains(from), references.contains(to)) {
            (true, false) => (&mut dates.early_start, (to, &row[successor]), &row[aref], true),
            (false, true) => (&mut dates.late_finish, (from, &row[predecessor]), &row[arls], false),
            _ => continue,
        };
        // A relationship date SAM cannot read gives no external date (no refusal of a file the standard behaviour imports).
        let Ok(Some(value)) = xer_date(value) else { continue };
        let key = (key.0.to_owned(), key.1.clone());
        if held.get(&key).is_none_or(|kept| restricts(&value, kept, latest)) {
            held.insert(key, value);
        }
    }
    Ok(Some(dates))
}

/// Whether `date` is the more restrictive bound: the later early start, the earlier late finish. Both are
/// `YYYY-MM-DD HH:MM` text (`xer_date`), so text order is date order.
fn restricts(date: &str, kept: &str, latest: bool) -> bool {
    if latest { date > kept } else { date < kept }
}

impl ExternalDates {
    /// The TASK rows of one imported project with the external dates the standard import gives them, or `None`
    /// when none of its activities gets one.
    fn task_rows(&self, tasks: &PacketTable<'_>, project: &str) -> Result<Option<Vec<Vec<String>>>> {
        let table = tasks.table;
        let (owner, id) = (table.field("proj_id")?, table.field("task_id")?);
        let (early, late) = (table.field("external_early_start_date")?, table.field("external_late_end_date")?);
        let key = |row: &Vec<String>| (row[owner].clone(), row[id].clone());
        let rows = tasks.rows(project);
        if !rows.iter().any(|row| self.early_start.contains_key(&key(row)) || self.late_finish.contains_key(&key(row))) {
            return Ok(None);
        }
        rows.into_iter().map(|row| {
            let mut row = row.clone();
            let identity = key(&row);
            for (column, dates, latest) in [(early, &self.early_start, true), (late, &self.late_finish, false)] {
                let Some(date) = dates.get(&identity) else { continue };
                if xer_date(&row[column])?.is_none_or(|kept| restricts(date, &kept, latest)) {
                    row[column].clone_from(date);
                }
            }
            Ok(row)
        }).collect::<Result<Vec<_>>>().map(Some)
    }
}

/// Whether the calculated export of the project held in `working` writes it alone as expected: every
/// other project of its original packet is a reference-only project whose relationships the import turned
/// into external dates, so the standard behaviour never imported it. Any other packet, or one this cannot read, keeps the export
/// into the whole packet, as before.
pub(crate) fn exported_alone(packet: &XerDocument, working: &XerSource) -> bool {
    let Ok(projects) = packet.table("PROJECT") else { return false };
    if projects.rows.len() <= 1 {
        return false;
    }
    let (Ok(id_col), Ok(name_col)) = (projects.field("proj_id"), projects.field("proj_short_name")) else { return false };
    let Ok((links, _)) = interproject_links(packet, projects, id_col, name_col) else { return false };
    let Ok(references) = reference_projects(packet, projects, id_col, &links) else { return false };
    if references.is_empty() || !matches!(external_dates(packet, &references), Ok(Some(_))) {
        return false;
    }
    let Ok((_, working_id)) = crate::retained_project(working, None) else { return false };
    projects.rows.iter().all(|row| row[id_col] == working_id || references.contains(row[id_col].as_str()))
}

/// Read activity dates from a reference-only peer in the original XER. Full
/// projects can have stale imported dates and need a saved SAM calculation.
pub fn retained_closed_peer_events(
    source: &XerSource,
    peer: &InterprojectEndpoint,
    successor: bool,
) -> Result<Option<ClosedPeerEvents>> {
    if source.bytes.len() > MAX_SOURCE_BYTES || sha256(&source.bytes) != source.sha256 {
        return Err("Original source schedule failed its size/checksum check".into());
    }
    let encoding = TextEncoding::parse(&source.encoding)?;
    let (packet, _) = XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding)?;
    let projects = packet.table("PROJECT")?;
    let id = projects.field("proj_id")?;
    let code = projects.field("proj_short_name")?;
    let (links, _) = interproject_links(&packet, projects, id, code)?;
    if !reference_projects(&packet, projects, id, &links)?.contains(peer.source_project_id.as_str()) {
        return Ok(None);
    }
    let tasks = packet.table("TASK")?;
    let p = tasks.field("proj_id")?;
    let t = tasks.field("task_id")?;
    let task = tasks.rows.iter().find(|row| row[p] == peer.source_project_id && row[t] == peer.source_activity_id)
.ok_or("Closed source peer activity is missing")?;
    if task[tasks.field("task_code")?] != peer.activity
        || task[tasks.field("task_type")?] != "TT_Task" || task[tasks.field("status_code")?] != "TK_NotStart"
    {
        return Err("Retained closed peer must be a Not Started task-dependent activity".into());
    }
    let (early_field, late_field) = if successor {
        ("early_start_date", "late_start_date")
    } else {
        ("early_end_date", "late_end_date")
    };
    let early = xer_date(&task[tasks.field(early_field)?])?.ok_or("Closed source peer has no retained early date")?;
    let late = xer_date(&task[tasks.field(late_field)?])?.ok_or("Closed source peer has no retained late date")?;
    Ok(Some(ClosedPeerEvents { early, late, revision: None }))
}

/// The working source for each admitted project is independently readable.
/// Every project also retains the unchanged packet for original-source recovery.
pub fn preview_workspace(
    bytes: Vec<u8>,
    encoding: TextEncoding,
    context: ImportContext,
) -> Result<Vec<Preview>> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return preview(bytes, encoding, context).map(|project| vec![project]);
    }
    // A file in another code page becomes Unicode here, before anything is read from it, and says so in its notes.
    let page = crate::code_page::foreign(&bytes);
    let (bytes, encoding) = match page { Some(page) => (page.read(&bytes).into_bytes(), TextEncoding::Utf8), None => (bytes, encoding) };
    let alone = |raw: Vec<u8>, context: ImportContext| preview(raw, encoding, context).map(|mut project| {
        if let Some(page) = page { project.report.notes.insert(0, crate::code_page::note(page)); }
        vec![project]
    });
    // A UTF-8 byte order mark decides the encoding (`TextEncoding::for_import`). A single-project file is read by
    // `preview`, which makes the same choice and gives the note; a packet's projects are given it below.
    let (encoding, encoding_note) = encoding.for_import(&bytes);
    let encoding_note = page.map(crate::code_page::note).or(encoding_note);
    // No count of activities, WBS elements or relationships is a limit: the file is refused only
    // when the memory it needs cannot be had.
    sam_domain::capacity::require_memory(
        bytes.len().saturating_mul(sam_domain::capacity::XER_MEMORY_PER_BYTE),
        "Importing, scheduling and exporting this XER file",
)?;
    let (packet, mut notes) = XerDocument::parse_as_compat_loads(bytes, encoding)?;
    super::known_version(&packet.header[1])?;
    let Ok(projects) = packet.table("PROJECT") else {
        return alone(packet.raw, context);
    };
    if projects.rows.len() <= 1 {
        return alone(packet.raw, context);
    }
    if let Some(note) = encoding_note {
        notes.insert(0, note);
    }
    let id_col = projects.field("proj_id")?;
    let name_col = projects.field("proj_short_name")?;
    let ids: BTreeSet<&str> = projects.rows.iter().map(|row| row[id_col].as_str()).collect();
    let names: BTreeSet<&str> = projects.rows.iter().map(|row| row[name_col].as_str()).collect();
    if ids.contains("") || ids.len() != projects.rows.len() || names.len() != projects.rows.len() {
        return Err("PROJECT: a multi-project XER requires distinct project IDs and codes".into());
    }

    let (links, link_notes) = interproject_links(&packet, projects, id_col, name_col)?;
    let original_baseline_rows = original_baseline_rows(&packet, &ids);
    let references = reference_projects(&packet, projects, id_col, &links)?;
    let external = external_dates(&packet, &references)?;
    // B30 follow-up (k): a PROJECT row whose orig_proj_id names another project of the file is that project's
    // baseline (the 22.12 release ppmSchema: "identifies the original project if this is a baseline project"). It is not
    // a separate project: `baseline_previews` reads it for the reviewed baseline import of its owner.
    let owners_of: BTreeMap<&str, &str> = match projects.field("orig_proj_id") {
        Ok(column) => projects
.rows
.iter()
.filter(|row| ids.contains(row[column].as_str()) && row[column] != row[id_col])
.map(|row| (row[id_col].as_str(), row[column].as_str()))
.collect(),
        Err(_) => BTreeMap::new(),
    };

    let (code_types, code_notes) = activity_code_type_project_filters(&packet)?;
    let indexed = packet
.tables
.iter()
.map(|table| PacketTable::new(table, &ids, &code_types))
.collect::<Result<Vec<_>>>()?;
    notes.extend(code_notes);
    notes.extend(indexed.iter().flat_map(|table| table.notes.iter().cloned()));
    let outside = outside_links(&packet, &ids);
    let original = XerSource {
        encoding: match encoding {
            TextEncoding::Utf8 => "utf8",
            TextEncoding::Windows1252 => "windows1252",
        }
.into(),
        sha256: sha256(packet.original_bytes()),
        bytes: packet.original_bytes().to_vec(),
    };
    let mut previews = Vec::with_capacity(projects.rows.len());
    let mut retained_bytes = 0;
    for row in &projects.rows {
        let id = row[id_col].as_str();
        let name = &row[name_col];
        if references.contains(id) || owners_of.contains_key(id) {
            continue;
        }
        // The working source holds what the standard import keeps: this project's rows, with the external dates
        // its relationships to reference-only projects become.
        let tasks = match (&external, indexed.iter().find(|table| table.table.name == "TASK")) {
            (Some(dates), Some(table)) => dates.task_rows(table, id)?,
            _ => None,
        };
        let source = XerDocument::encode_tables(
            &packet.header,
            indexed.iter().map(|table| match &tasks {
                Some(rows) if table.table.name == "TASK" => (table.table, rows.iter().collect::<Vec<_>>()),
                _ => (table.table, table.rows(id)),
            }),
            encoding,
)?;
        retained_bytes += source.len() + original.bytes.len();
        if retained_bytes > MAX_RETAINED_BATCH_BYTES {
            return Err(format!("The projects' retained XER sources exceed the {} MiB workspace import limit", MAX_RETAINED_BATCH_BYTES >> 20));
        }
        let mut project = preview(source, encoding, context.clone())
.map_err(|error| format!("Project {name}: {error}"))?;
        let mut metadata = metadata_for(name, &links, original_baseline_rows, &references, external.is_some());
        if !metadata.links.is_empty() {
            metadata.import_notes = link_notes.clone();
        }
        project.document.interproject_relationships = metadata.links.clone();
        metadata.annotate_report(&mut project.report);
        project.report.notes.extend(notes.iter().cloned());
        if let Some(count) = outside.get(id) {
            project.report.notes.push(format!(
                "TASKPRED: {count} relationship(s) link this project's activities to activities of a project the file does not hold. They stay in the original file only and go back unchanged in an export. For a relationship to a project that is not open, the activities' External Early Start and External Late Finish dates (TASK external_early_start_date, external_late_end_date) stand in for them when external relationships are honored."
));
        }
        project.report.notes.push(format!(
            "Export Original Source returns the XER with all {} project rows (SHA-256 {}).",
            projects.rows.len(), original.sha256,
));
        let held = owners_of.values().filter(|owner| **owner == id).count();
        if held > 0 {
            project.report.notes.push(format!(
                "The file holds {held} baseline(s) of this project. Import them as its baselines with the reviewed baseline import (workspace import-baselines)."
));
        }
        project.document.original_source_xer = Some(original.clone());
        previews.push(project);
    }
    Ok(previews)
}

/// The baselines of a packet project (B30 follow-up (k)): each PROJECT row of the retained packet whose orig_proj_id
/// is the working source's project, read as its own single-project XER through the ordinary import, with its short
/// name. A packet without orig_proj_id, or without baselines of this project, gives none.
pub fn baseline_previews(packet_source: &XerSource, working: &XerSource, context: ImportContext) -> Result<Vec<(String, Preview)>> {
    let encoding = TextEncoding::parse(&packet_source.encoding)?;
    let (packet, _) = XerDocument::parse_as_compat_loads(packet_source.bytes.clone(), encoding)?;
    let (own, _) = XerDocument::parse_as_compat_loads(working.bytes.clone(), TextEncoding::parse(&working.encoding)?)?;
    let own_id = {
        let table = own.table("PROJECT")?;
        let column = table.field("proj_id")?;
        table.rows.first().map(|row| row[column].clone()).ok_or("The retained source holds no PROJECT row")?
    };
    let Ok(projects) = packet.table("PROJECT") else { return Ok(vec![]) };
    let Ok(origin) = projects.field("orig_proj_id") else { return Ok(vec![]) };
    let (id_col, name_col) = (projects.field("proj_id")?, projects.field("proj_short_name")?);
    let ids: BTreeSet<&str> = projects.rows.iter().map(|row| row[id_col].as_str()).collect();
    let (code_types, _) = activity_code_type_project_filters(&packet)?;
    let indexed = packet
.tables
.iter()
.map(|table| PacketTable::new(table, &ids, &code_types))
.collect::<Result<Vec<_>>>()?;
    let mut out = vec![];
    for row in projects.rows.iter().filter(|row| row[origin] == own_id && row[id_col] != own_id) {
        let id = row[id_col].as_str();
        let source = XerDocument::encode_tables(&packet.header, indexed.iter().map(|table| (table.table, table.rows(id))), encoding)?;
        let baseline = preview(source, encoding, context.clone()).map_err(|error| format!("Baseline {}: {error}", row[name_col]))?;
        out.push((row[name_col].clone(), baseline));
    }
    Ok(out)
}

/// The standard Baseline Type, Date Added and Last Update Date of each baseline of the working source's project in the retained
/// packet, by the baseline's short name as `baseline_previews` gives it: PROJECT.base_type_id naming a BASETYPE
/// row's base_type, PROJECT.add_date and PROJECT.last_baseline_update_date. Columns or tables the file lacks give none.
pub fn baseline_meta(packet_source: &XerSource, working: &XerSource) -> Result<BTreeMap<String, sam_domain::baselines::BaselineMeta>> {
    let encoding = TextEncoding::parse(&packet_source.encoding)?;
    let (packet, _) = XerDocument::parse_as_compat_loads(packet_source.bytes.clone(), encoding)?;
    let (own, _) = XerDocument::parse_as_compat_loads(working.bytes.clone(), TextEncoding::parse(&working.encoding)?)?;
    let own_id = {
        let table = own.table("PROJECT")?;
        let column = table.field("proj_id")?;
        table.rows.first().map(|row| row[column].clone()).ok_or("The retained source holds no PROJECT row")?
    };
    let mut out = BTreeMap::new();
    let Ok(projects) = packet.table("PROJECT") else { return Ok(out) };
    let Ok(origin) = projects.field("orig_proj_id") else { return Ok(out) };
    let (id_col, name_col) = (projects.field("proj_id")?, projects.field("proj_short_name")?);
    let types: BTreeMap<String, String> = packet.table("BASETYPE").ok()
.and_then(|t| Some((t, t.field("base_type_id").ok()?, t.field("base_type").ok()?)))
.map(|(t, id, name)| t.rows.iter().map(|row| (row[id].clone(), row[name].clone())).collect())
.unwrap_or_default();
    let cell = |row: &Vec<String>, field: &str| projects.field(field).ok().map(|c| row[c].clone()).unwrap_or_default();
    for row in projects.rows.iter().filter(|row| row[origin] == own_id && row[id_col] != own_id) {
        let meta = sam_domain::baselines::BaselineMeta {
            baseline_type: types.get(&cell(row, "base_type_id")).filter(|n| !n.trim().is_empty()).map(|n| n.trim().to_owned()),
            date_added: sam_domain::baselines::compat_minute(&cell(row, "add_date")),
            last_update: sam_domain::baselines::compat_minute(&cell(row, "last_baseline_update_date")),
        };
        out.insert(row[name_col].clone(), meta);
    }
    Ok(out)
}

/// The short name of the baseline the packet's project names as its own.
pub fn current_baseline(packet_source: &XerSource, working: &XerSource) -> Result<Option<String>> {
    let (packet, _) = XerDocument::parse_as_compat_loads(packet_source.bytes.clone(), TextEncoding::parse(&packet_source.encoding)?)?;
    let (own, _) = XerDocument::parse_as_compat_loads(working.bytes.clone(), TextEncoding::parse(&working.encoding)?)?;
    let (Ok(projects), Ok(own)) = (packet.table("PROJECT"), own.table("PROJECT")) else { return Ok(None) };
    let (Ok(current), Ok(origin), id, name) = (projects.field("sum_base_proj_id"), projects.field("orig_proj_id"), projects.field("proj_id")?, projects.field("proj_short_name")?) else { return Ok(None) };
    let own_id = own.field("proj_id")?;
    let Some(own_id) = own.rows.first().map(|row| row[own_id].as_str()) else { return Ok(None) };
    let named = projects.rows.iter().find(|row| row[id] == own_id).map(|row| row[current].as_str()).unwrap_or_default();
    Ok(projects.rows.iter().find(|row| !named.is_empty() && row[id] == named && row[origin] == own_id).map(|row| row[name].clone()))
}

fn baseline_picker(table: &Table) -> bool {
    table.name == "BASELINE_EXPORT"
        && ["proj_id", "proj_name", "baseline_type", "export_flag", "data_date", "last_update_date"]
.iter().all(|key| table.field(key).is_ok())
}

fn original_baseline_rows(packet: &XerDocument, ids: &BTreeSet<&str>) -> usize {
    let Ok(table) = packet.table("BASELINE_EXPORT") else { return 0 };
    if !baseline_picker(table) {
        return 0;
    }
    let Ok(owner) = table.field("proj_id") else { return 0 };
    table.rows.iter().filter(|row| !row[owner].is_empty() && !ids.contains(row[owner].as_str())).count()
}

pub(crate) fn interproject_links(
    packet: &XerDocument,
    projects: &Table,
    id_column: usize,
    name_column: usize,
) -> Result<(Vec<InterprojectRelationship>, Vec<String>)> {
    let Ok(links) = packet.table("TASKPRED") else { return Ok((vec![], vec![])) };
    let Ok(pred_project) = links.field("pred_proj_id") else { return Ok((vec![], vec![])) };
    let project = links.field("proj_id")?;
    let different_projects = |row: &&Vec<String>| !row[pred_project].is_empty() && row[pred_project] != row[project];
    let project_codes: BTreeMap<_, _> = projects.rows.iter()
.map(|row| (row[id_column].as_str(), row[name_column].as_str())).collect();
    // A link to a project the file does not hold is not imported: The standard behaviour imports no
    // relationship to an activity it does not import. It stays in the original file and its project gets a note.
    let inside = |row: &&Vec<String>| project_codes.contains_key(row[pred_project].as_str()) && project_codes.contains_key(row[project].as_str());
    let external: Vec<_> = links.rows.iter().filter(different_projects).filter(inside).collect();
    if external.is_empty() {
        return Ok((vec![], vec![]));
    }
    let tasks = packet.table("TASK")?;
    let task_project = tasks.field("proj_id")?;
    let task_id = tasks.field("task_id")?;
    let task_code = tasks.field("task_code")?;
    let mut task_codes = BTreeMap::new();
    for row in &tasks.rows {
        let identity = (row[task_project].as_str(), row[task_id].as_str());
        if task_codes.insert(identity, row[task_code].as_str()).is_some() {
            return Err("TASK: duplicate source identity within a project".into());
        }
    }
    let endpoint = |project_id: &str, activity_id: &str| -> Result<InterprojectEndpoint> {
        let project = project_codes.get(project_id).ok_or_else(|| format!(
            "TASKPRED: interproject link references project {project_id:?} outside the packet",
))?;
        let activity = task_codes.get(&(project_id, activity_id)).ok_or_else(|| format!(
            "TASKPRED: interproject link references activity {activity_id:?} missing from project {project}",
))?;
        Ok(InterprojectEndpoint {
            project: (*project).into(), activity: (*activity).into(),
            source_project_id: project_id.into(), source_activity_id: activity_id.into(),
        })
    };
    let id = links.field("task_pred_id")?;
    let predecessor = links.field("pred_task_id")?;
    let successor = links.field("task_id")?;
    let kind = links.field("pred_type")?;
    let lag = links.field("lag_hr_cnt")?;
    let mut ids = BTreeSet::new();
    for row in &links.rows {
        if row[id].is_empty() || !ids.insert((&row[project], &row[id])) {
            return Err("TASKPRED: empty or duplicate relationship identity within a project".into());
        }
    }
    let mut hours = XerHours::default();
    let external = external.into_iter().map(|row| {
        let digits = row[id].strip_prefix('-').unwrap_or(&row[id]);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(format!("TASKPRED: invalid interproject relationship identity {:?}", row[id]));
        }
        Ok(InterprojectRelationship {
            source_id: row[id].clone(),
            predecessor: endpoint(&row[pred_project], &row[predecessor])?,
            successor: endpoint(&row[project], &row[successor])?,
            relationship_type: mapped(&row[kind], &[("PR_FS", "FS"), ("PR_SS", "SS"), ("PR_FF", "FF"), ("PR_SF", "SF")]),
            lag_hours: hours.lag(&row[lag], &row[id])?,
        })
    }).collect::<Result<Vec<_>>>()?;
    let mut notes = Vec::new();
    hours.append_notes(&mut notes);
    Ok((external, notes))
}

/// How many relationships of each project of the file link it to a project the file does not hold.
/// Before, such a file was refused ("interproject link references project... outside the packet", or "record
/// references unknown project" for a link stored with the other project). The standard behaviour imports no relationship to an activity it
/// does not import and schedules one to a project that is not open through the activity's external dates; the links stay
/// in the original file and go back unchanged in an export.
fn outside_links(packet: &XerDocument, ids: &BTreeSet<&str>) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Ok(links) = packet.table("TASKPRED") else { return out };
    let (Ok(from), Ok(to)) = (links.field("pred_proj_id"), links.field("proj_id")) else { return out };
    for row in &links.rows {
        let (from, to) = (row[from].as_str(), row[to].as_str());
        if from.is_empty() || from == to {
            continue;
        }
        match (ids.contains(from), ids.contains(to)) {
            (true, false) => *out.entry(from.to_owned()).or_default() += 1,
            (false, true) => *out.entry(to.to_owned()).or_default() += 1,
            _ => {}
        }
    }
    out
}

/// Which project each activity code type belongs to ("" for a type every project of the packet shares), with notes. A
/// no date; the standard behaviour writes every type once, so only a file from another tool holds such rows, and the standard reading of them is
/// unverified). The rows stay in every project's working file and in the original file.
fn activity_code_type_project_filters(packet: &XerDocument) -> Result<(BTreeMap<&str, &str>, Vec<String>)> {
    let Ok(types) = packet.table("ACTVTYPE") else {
        return Ok((BTreeMap::new(), vec![]));
    };
    if types.rows.is_empty() {
        return Ok((BTreeMap::new(), vec![]));
    }
    let key = types.field("actv_code_type_id")?;
    let owner = types.field("proj_id").ok();
    let scope = types.field("actv_code_type_scope").ok();
    let mut filters = BTreeMap::new();
    let mut repeated = 0usize;
    for row in &types.rows {
        let id = row[key].as_str();
        let source_owner = owner.map_or("", |column| row[column].as_str());
        let project_filter = if scope.is_some_and(|column| row[column] == "AS_EPS") {
            // Retain the opaque dictionary for review. TASKACTV is still filtered by project.
            ""
        } else {
            source_owner
        };
        if id.is_empty() {
            repeated += 1;
            continue;
        }
        if let Some(first) = filters.get(id).copied() {
            repeated += 1;
            if first != project_filter {
                filters.insert(id, "");
            }
            continue;
        }
        filters.insert(id, project_filter);
    }
    let notes = if repeated > 0 {
        vec![format!("ACTVTYPE: {repeated} activity code type row(s) have no ID or repeat an earlier type's; a repeated type is shared by the projects that name it, and the rows stay in the original file. Each type is normally written once, so the reading of these is unverified.")]
    } else {
        vec![]
    };
    Ok((filters, notes))
}

struct PacketTable<'a> {
    table: &'a Table,
    by_project: Option<BTreeMap<&'a str, Vec<usize>>>,
    /// What the split could not place as the file names it, for the import notes.
    notes: Vec<String>,
}

impl<'a> PacketTable<'a> {
    fn new(
        table: &'a Table,
        ids: &BTreeSet<&str>,
        code_types: &BTreeMap<&'a str, &'a str>,
) -> Result<Self> {
        if table.rows.is_empty() {
            return Ok(Self { table, by_project: None, notes: vec![] });
        }
        let mut notes = vec![];
        let owner_required = matches!(
            table.name.as_str(),
            "PROJECT" | "SCHEDOPTIONS" | "PROJWBS" | "TASK" | "TASKPRED" | "TASKRSRC"
);
        let direct_owner = table.field("proj_id");
        let external_predecessor = (table.name == "TASKPRED").then(|| table.field("pred_proj_id").ok()).flatten();
        let baseline_picker = baseline_picker(table);
        let code_table = matches!(table.name.as_str(), "ACTVTYPE" | "ACTVCODE");
        let owner = match (table.name.as_str(), direct_owner) {
            ("ACTVCODE", _) => {
                let code_type = table.field("actv_code_type_id")?;
                notes.extend(activity_code_parent_notes(table, code_type)?);
                code_type
            }
            ("ACTVTYPE", _) => table.field("actv_code_type_id")?,
            (_, Ok(column)) => column,
            (_, Err(error)) if owner_required => return Err(error),
            (_, Err(_)) => return Ok(Self { table, by_project: None, notes }),
        };
        let (mut unknown_types, mut unknown_projects, mut unplaced) = (0usize, BTreeSet::new(), 0usize);
        let mut by_project = BTreeMap::<&str, Vec<usize>>::new();
        for (index, row) in table.rows.iter().enumerate() {
            let key = row[owner].as_str();
            // A code row of a type the file does not hold is shared: codes move no date.
            let id = if code_table {
                code_types.get(key).copied().unwrap_or_else(|| {
                    unknown_types += 1;
                    ""
                })
            } else {
                key
            };
            if baseline_picker && !id.is_empty() && !ids.contains(id) {
                continue;
            }
            // A relationship stored with a project the file does not hold (its successor there) is one of `outside_links`.
            if table.name == "TASKPRED" && !id.is_empty() && !ids.contains(id) {
                continue;
            }
            if !(ids.contains(id) || (id.is_empty() && !owner_required)) {
                // A row of a project the file does not hold: a dictionary or detail row is shared, so
                // a project that names it still finds it; a project's options or an assignment of one has nothing to
                // attach to and stays in the original file only. Its structure (PROJWBS, TASK) without its PROJECT row
                // is a damaged file and is still refused.
                match table.name.as_str() {
                    "PROJWBS" | "TASK" | "PROJECT" => {
                        return Err(format!("{}: record references unknown project {id:?}", table.name));
                    }
                    "SCHEDOPTIONS" | "TASKRSRC" => {
                        unplaced += 1;
                        unknown_projects.insert(id);
                        continue;
                    }
                    _ => {
                        unknown_projects.insert(id);
                        by_project.entry("").or_default().push(index);
                        continue;
                    }
                }
            }
            if external_predecessor.is_some_and(|column| !row[column].is_empty() && row[column] != id) {
                continue;
            }
            by_project.entry(id).or_default().push(index);
        }
        if unknown_types > 0 {
            notes.push(format!("{}: {unknown_types} row(s) name an activity code type the file does not hold; they are shared by every project of the file and stay in the original file.", table.name));
        }
        if !unknown_projects.is_empty() {
            let projects = unknown_projects.iter().map(|id| format!("{id:?}")).collect::<Vec<_>>().join(", ");
            notes.push(if unplaced > 0 {
                format!("{}: {unplaced} row(s) of project(s) {projects}, which the file does not hold, stay in the original file only.", table.name)
            } else {
                format!("{}: rows of project(s) {projects}, which the file does not hold, are shared by every project of the file and stay in the original file.", table.name)
            });
        }
        Ok(Self { table, by_project: Some(by_project), notes })
    }

    fn rows(&self, id: &str) -> Vec<&'a Vec<String>> {
        let Some(by_project) = &self.by_project else {
            return self.table.rows.iter().collect();
        };
        let shared = by_project.get("").map(Vec::as_slice).unwrap_or_default();
        let local = by_project.get(id).map(Vec::as_slice).unwrap_or_default();
        let mut indices: Vec<_> = shared.iter().chain(local).copied().collect();
        indices.sort_unstable();
        indices.into_iter().map(|index| &self.table.rows[index]).collect()
    }
}

/// Notes on activity code values whose ID is blank or repeated, or whose parent is not a value of the same type
///.
fn activity_code_parent_notes(table: &Table, code_type: usize) -> Result<Vec<String>> {
    let Ok(parent) = table.field("parent_actv_code_id") else {
        return Ok(vec![]);
    };
    let id = table.field("actv_code_id")?;
    let mut notes = vec![];
    let mut types_by_value = BTreeMap::new();
    let mut repeated = 0usize;
    for row in &table.rows {
        let value = row[id].as_str();
        if value.is_empty() || types_by_value.insert(value, row[code_type].as_str()).is_some() {
            repeated += 1;
        }
    }
    let orphans = table.rows.iter().filter(|row| {
        let parent_id = row[parent].as_str();
        !parent_id.is_empty() && types_by_value.get(parent_id).copied() != Some(row[code_type].as_str())
    }).count();
    if repeated > 0 {
        notes.push(format!("ACTVCODE: {repeated} activity code value row(s) have no ID or repeat an earlier value's; they stay as the file has them. Each value is normally written once, so the reading of these is unverified."));
    }
    if orphans > 0 {
        notes.push(format!("ACTVCODE: {orphans} activity code value(s) name a parent that is not a value of their own code type; they stay as the file has them. The reading of these is unverified."));
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_meta_reads_basetype_and_the_baseline_projects_dates() {
        let source = |text: &str| XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(text.as_bytes()), bytes: text.as_bytes().to_vec() };
        let header = "ERMHDR\t25.12\t2026-11-23\tProject\tx\tx\tdb\tx\tUSD\r\n";
        let packet = format!("{header}%T\tBASETYPE\r\n%F\tbase_type_id\tbase_type_seq_num\tbase_type\r\n%R\t3\t1\tCustomer Sign-Off\r\n\
            %T\tPROJECT\r\n%F\tproj_id\tproj_short_name\torig_proj_id\tbase_type_id\tadd_date\tlast_baseline_update_date\r\n\
            %R\t1\tMAIN\t\t\t2026-01-05 08:00\t\r\n%R\t2\tMAIN - B1\t1\t3\t2026-02-02 09:30\t2026-03-01 10:00\r\n%R\t3\tMAIN - B2\t1\t\t2026-02-09 00:00\t\r\n%E\r\n");
        let working = format!("{header}%T\tPROJECT\r\n%F\tproj_id\tproj_short_name\r\n%R\t1\tMAIN\r\n%E\r\n");
        let meta = baseline_meta(&source(&packet), &source(&working)).unwrap();
        assert_eq!(meta.len(), 2, "the project itself is not one of its baselines");
        let b1 = &meta["MAIN - B1"];
        assert_eq!(b1.baseline_type.as_deref(), Some("Customer Sign-Off"));
        assert_eq!(b1.date_added.as_deref(), Some("2026-02-02 09:30"));
        assert_eq!(b1.last_update.as_deref(), Some("2026-03-01 10:00"));
        let b2 = &meta["MAIN - B2"];
        assert_eq!((b2.baseline_type.as_deref(), b2.last_update.as_deref()), (None, None), "<None> and never updated");
        assert_eq!(b2.date_added.as_deref(), Some("2026-02-09 00:00"));
    }

    fn link(id: &str, from: (&str, &str), to: (&str, &str)) -> InterprojectRelationship {
        let end = |(project, source): (&str, &str)| InterprojectEndpoint {
            project: project.into(), activity: format!("{project}-A"), source_project_id: source.into(), source_activity_id: id.into(),
        };
        InterprojectRelationship {
            source_id: id.into(), predecessor: end(from), successor: end(to), relationship_type: "FS".into(), lag_hours: Default::default(),
        }
    }

    #[test]
    fn links_to_a_reference_project_turn_into_dates_and_saved_projects_keep_their_old_links() {
        let links = [link("1", ("H", "2"), ("MAIN", "1")), link("2", ("MAIN", "1"), ("FULL", "3"))];
        let references = BTreeSet::from(["2"]);
        let turned = metadata_for("MAIN", &links, 0, &references, true);
        assert_eq!(turned.links, [links[1].clone()], "only the link to a full project stays a relationship");
        assert_eq!(turned.turned_into_dates, 1);
        assert!(!turned.retains_closed_peer);
        assert!(turned.matches(&[links[1].clone()]));
        assert!(turned.matches(&links), "a project imported before external links were supported still holds both links");
        assert!(!turned.matches(&[]));
        let legacy = metadata_for("MAIN", &links, 0, &references, true).for_document(&links);
        assert_eq!(legacy.links, links);
        assert!(legacy.retains_closed_peer);
        assert_eq!(legacy.turned_into_dates, 0);
        // Without TASKPRED aref/arls nothing is turned: the closed-peer route is kept, as before.
        let kept = metadata_for("MAIN", &links, 0, &references, false);
        assert_eq!(kept.links, links);
        assert!(kept.retains_closed_peer && kept.legacy_links.is_none());
    }

    #[test]
    fn the_latest_early_start_and_the_earliest_late_finish_restrict() {
        assert!(restricts("2026-04-09 09:40", "2026-03-31 09:40", true));
        assert!(!restricts("2026-03-31 09:40", "2026-04-09 09:40", true));
        assert!(!restricts("2026-04-09 09:40", "2026-04-09 09:40", true));
        assert!(restricts("2026-03-03 08:00", "2026-03-09 08:00", false));
        assert!(!restricts("2026-03-09 08:00", "2026-03-03 08:00", false));
    }
}
