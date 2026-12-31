//! Bring your projects: files of any scheduling program SAM reads, one after the other, each project with the finish it had there beside
//! the finish SAM calculates. The command line's `convert` and `lan bring` read through this, and so do the windows. Nothing is written.
pub use crate::bring_sheet::{Columns, NOT_ONE, Offer, Remembered, offers};
use crate::{Result, Session, msp_exchange, schd};
use sam_exchange::{TextEncoding, msp_xml, near::working_minutes_between, project_import::ImportContext, xml::CompatXmlDocument, xml_import};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// The endings of the files SAM reads here.
pub const KINDS: [&str; 7] = ["mpp", "mpx", "xml", "xer", "schd", "xlsx", "csv"];

/// Which of the kinds a file is, by its name.
pub fn kind(name: &str) -> Option<&'static str> {
    let ending = name.rsplit_once('.')?.1.to_ascii_lowercase();
    KINDS.into_iter().find(|kind| *kind == ending)
}

/// Which of the kinds a file is, by what stands in it: its beginning is enough. People rename files, and mail programs drop endings. None:
/// nothing SAM reads here ("zip" for an archive that may hold such files).
pub fn kind_inside(head: &[u8]) -> Option<&'static str> {
    // The mark of UTF-8, the marks of UTF-16 and the noughts between its letters say nothing.
    let text: Vec<u8> = head.iter().take(4096).copied().filter(|b| !matches!(b, 0 | 0xef | 0xbb | 0xbf | 0xfe | 0xff)).collect();
    let text = text.trim_ascii_start();
    let has = |what: &[u8]| text.windows(what.len()).any(|w| w == what);
    if head.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) { Some("mpp") }
        else if head.starts_with(b"PK\x03\x04") { Some("zip") }
        else if text.starts_with(b"ERMHDR") { Some("xer") }
        else if text.starts_with(b"MPX") { Some("mpx") }
        else if text.starts_with(b"<") && (has(b"schemas.microsoft.com/project") || has(b"APIBusinessObjects")) { Some("xml") }
        else { None }
}

/// A workbook of Excel is an archive with this in it.
fn is_workbook(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") && zip::ZipArchive::new(std::io::Cursor::new(bytes)).is_ok_and(|zip| zip.index_for_name("xl/workbook.xml").is_some())
}

/// The most files of an archive that are looked at, and the most bytes they may have together: an archive can be made to swell without end.
const MOST_FILES: usize = 5_000;
const MOST_BYTES: u64 = 1024 * 1024 * 1024;

/// The files to read in a file: itself, or what an archive holds, with their names. An archive in an archive is opened once more, not
/// deeper. Files SAM does not read are left out.
pub fn unpack(name: &str, bytes: Vec<u8>) -> Result<Vec<(String, Vec<u8>)>> {
    let mut room = MOST_BYTES;
    let mut out = vec![];
    open(name, bytes, 2, &mut room, &mut out)?;
    Ok(out)
}

fn open(name: &str, bytes: Vec<u8>, deeper: u8, room: &mut u64, out: &mut Vec<(String, Vec<u8>)>) -> Result<()> {
    use std::io::Read as _;
    match kind_inside(&bytes) {
        Some("zip") => {}
        Some(_) => { out.push((name.to_owned(), bytes)); return Ok(()) }
        None => { if kind(name) == Some("csv") { out.push((name.to_owned(), bytes)); } return Ok(()) }
    }
    // SAM's own project file is an archive too.
    if schd::open(&bytes).is_ok() { out.push((name.to_owned(), bytes)); return Ok(()) }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|e| format!("{name}: the archive cannot be opened ({e})."))?;
    // A workbook or a document is one file, not a folder of them.
    if is_workbook(&bytes) { out.push((name.to_owned(), bytes.clone())); return Ok(()) }
    if deeper == 0 || zip.index_for_name("[Content_Types].xml").is_some() { return Ok(()) }
    if zip.len() > MOST_FILES { return Err(format!("{name}: the archive holds more than {MOST_FILES} files. Unpack it and choose the folder.")); }
    for at in 0..zip.len() {
        let entry = zip.by_index(at).map_err(|e| format!("{name}: the archive cannot be read ({e})."))?;
        if entry.is_dir() { continue; }
        let inside = format!("{name}/{}", entry.name().map_err(|e| format!("{name}: the name of a file in the archive cannot be read ({e})."))?);
        let mut file = vec![];
        entry.take(*room + 1).read_to_end(&mut file).map_err(|e| format!("{inside}: {e}"))?;
        if file.len() as u64 > *room { return Err(format!("{name}: the files in the archive are too large together. Unpack it and choose the folder.")); }
        // What is not read costs nothing.
        let before = out.len();
        let size = file.len() as u64;
        open(&inside, file, deeper - 1, room, out)?;
        if out.len() > before { *room -= size; }
    }
    Ok(())
}

/// Start and finish of each activity.
type Dates = BTreeMap<String, (String, String)>;

/// A project of a file.
pub struct Found {
    pub session: Session,
    /// What the import said about it.
    pub said: Value,
    /// The dates the other program gave its activities, as the file has them.
    there: Dates,
    /// What of it could not be read.
    notes: Vec<String>,
    /// It was read by the columns of a spreadsheet, which a person may know better (`offers`).
    sheet: bool,
}

/// An activity with other dates in SAM than in the program it comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Other {
    pub activity: String,
    pub name: String,
    /// Start and finish there, and in SAM.
    pub there: (String, String),
    pub here: (String, String),
}

/// One project, for the page that sets the finishes beside each other.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub project: String,
    pub name: String,
    pub activities: usize,
    pub relationships: usize,
    /// All its work is done.
    pub finished: bool,
    pub data_date: String,
    /// The day the last activity finishes there and in SAM. None there: the file has no dates. None here: SAM could not calculate it.
    pub finish_there: Option<String>,
    pub finish_here: Option<String>,
    /// How many activities could be compared, and how many of them have other dates.
    pub compared: usize,
    pub others: usize,
    /// The earliest of those: what comes after it is mostly late or early because of it.
    pub first: Option<Other>,
    /// Why SAM could not calculate it.
    pub blocked: Option<String>,
    /// How many baselines came with it.
    #[serde(default)]
    pub baselines: usize,
    /// What of it could not be read.
    #[serde(default)]
    pub notes: Vec<String>,
    /// It was read by the columns of a spreadsheet, so a person can say otherwise.
    #[serde(default)]
    pub sheet: bool,
}

impl Line {
    /// Every date is the same.
    pub fn same(&self) -> bool { self.compared > 0 && self.others == 0 && self.finish_there == self.finish_here }
}

/// The choices a file cannot carry. `moves`: the dates follow every change by themselves, as Microsoft Project does it.
fn context(moves: bool) -> ImportContext {
    ImportContext { automatic_scheduling: moves, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn encoding_of(bytes: &[u8]) -> TextEncoding { if std::str::from_utf8(bytes).is_ok() { TextEncoding::Utf8 } else { TextEncoding::Windows1252 } }

/// A file before `read`, with the code page a person named: only an XER is written in one.
pub fn told(bytes: Vec<u8>, encoding: Option<&str>) -> Result<(Vec<u8>, Option<TextEncoding>)> {
    let Some(name) = encoding else { return Ok((bytes, None)) };
    let bytes = if bytes.starts_with(b"PK") { sam_exchange::xer_zip::unpack_if_zip(bytes.clone()).unwrap_or(bytes) } else { bytes };
    if !bytes.starts_with(b"ERMHDR") { return Ok((bytes, sam_exchange::TextEncoding::parse(name).ok())); }
    sam_exchange::code_page::told(bytes, name).map(|(bytes, encoding)| (bytes, Some(encoding)))
}

/// What people said about the columns of spreadsheets: of this file, and of others before it.
#[derive(Clone, Debug, Default)]
pub struct Told { pub columns: Option<Columns>, pub remembered: Remembered }

/// The projects of a file. `encoding` is for an XER that does not say its own; without it an XER is read as UTF-8 when it is that. `stays`:
/// the projects are kept and worked on, so one from Microsoft Project has its dates at once and they go on moving by themselves.
pub fn read(name: &str, bytes: Vec<u8>, encoding: Option<TextEncoding>, stays: bool) -> Result<Vec<Found>> { read_told(name, bytes, encoding, stays, &Told::default()) }

/// `read`, with what people said about the columns of a spreadsheet.
pub fn read_told(name: &str, bytes: Vec<u8>, encoding: Option<TextEncoding>, stays: bool, told: &Told) -> Result<Vec<Found>> {
    let json = |report: serde_json::Result<Value>| report.unwrap_or_default();
    let project = |format: msp_xml::Format, bytes: Vec<u8>| -> Result<Vec<Found>> {
        let (preview, mut session) = msp_exchange::import_check(format, bytes, context(stays))?;
        msp_exchange::first_dates(&mut session);
        let there = preview.dates.rows().map(|(id, start, finish)| (id.to_owned(), (start.to_owned(), finish.to_owned()))).collect();
        Ok(vec![Found { session, notes: vec![], said: json(serde_json::to_value(&preview.report)), there, sheet: false }])
    };
    // What stands in the file counts; its name only where that says nothing.
    let kind = match kind_inside(&bytes) { Some("zip") if schd::open(&bytes).is_ok() => Some("schd"), Some("zip") if is_workbook(&bytes) => Some("xlsx"), Some("zip") | None => kind(name), found => found };
    match kind {
        Some("mpp") => project(msp_xml::Format::Mpp, bytes),
        Some("mpx") => project(msp_xml::Format::Mpx, bytes),
        Some("schd") => {
            let session = schd::open(&bytes)?.session(None)?;
            let there = shown(&session);
            Ok(vec![Found { session, notes: vec![], said: Value::Null, there, sheet: false }])
        }
        Some("xml") if is_microsoft(&bytes) => project(msp_xml::Format::Xml, bytes),
        Some("xml") => xml_import::preview_packet(bytes, context(false))?.into_iter().map(|preview| {
            let there = xml_dates(&preview.document)?;
            let mut session = Session::new(preview.document)?;
            let notes = without_baselines(session.take_file_baselines());
            Ok(Found { session, notes, said: json(serde_json::to_value(&preview.report)), there, sheet: false })
        }).collect(),
        Some("xer") => {
            let bytes = sam_exchange::xer_zip::unpack_if_zip(bytes)?;
            let encoding = encoding.unwrap_or_else(|| encoding_of(&bytes));
            crate::preview_workspace_xer_bytes(bytes, encoding, context(false))?.into_iter().map(|preview| {
                let mut session = Session::new(preview.document)?;
                let there = shown(&session);
                let notes = without_baselines(session.take_file_baselines());
                Ok(Found { session, notes, said: json(serde_json::to_value(&preview.report)), there, sheet: false })
            }).collect()
        }
        Some(ending @ ("xlsx" | "csv")) => {
            // A workbook with the tables of an exchange file has everything; any other is read by its headings.
            if ending == "xlsx" && told.columns.is_none() && let Ok((previews, _)) = crate::xlsx_exchange::preview_workspace_xlsx(&bytes, context(false)) && !previews.is_empty() {
                return previews.into_iter().map(|preview| {
                    let session = Session::new(preview.document)?;
                    let there = shown(&session);
                    Ok(Found { session, notes: vec![], said: json(serde_json::to_value(&preview.report)), there, sheet: false })
                }).collect();
            }
            let sheet = crate::bring_sheet::read(name, &bytes, told.columns.as_ref(), &told.remembered)?;
            let mut notes: Vec<String> = sheet.unread.iter().take(3).cloned().collect();
            if sheet.unread.len() > 3 { notes.push(format!("{} more cells could not be read.", sheet.unread.len() - 3)); }
            Ok(vec![Found { session: sheet.session, notes, said: Value::Null, there: sheet.there, sheet: true }])
        }
        _ => Err("SAM reads .mpp, .mpx, .xml, .xer, .schd, .xlsx and .csv files here.".into()),
    }
}

fn without_baselines(taken: Result<usize>) -> Vec<String> { taken.err().map(|why| format!("Its baselines were left out: {why}")).into_iter().collect() }

/// Microsoft Project's XML says so in its first lines.
pub fn is_microsoft(bytes: &[u8]) -> bool {
    // UTF-16 has a nought between the letters.
    let head: Vec<u8> = bytes.iter().take(4096).copied().filter(|b| *b != 0).collect();
    String::from_utf8_lossy(&head).contains("schemas.microsoft.com/project")
}

/// The dates the screens show: SAM's own calculation, or before the first one those of the file.
fn shown(session: &Session) -> Dates {
    let Some(calculated) = session.state().displayed_calculation().or(session.state().file_dates_v1.as_deref()) else { return Dates::new() };
    let actual: BTreeMap<&str, (Option<&str>, Option<&str>)> = session.document().input.activities.iter().map(|a| (a.id.as_str(), (a.actual_start.as_deref(), a.actual_finish.as_deref()))).collect();
    calculated.activities.iter().filter_map(|row| {
        let id = row.key.activity.as_str();
        let (start, finish) = actual.get(id).copied().unwrap_or_default();
        let one = |actual: Option<&str>, key: &str| actual.map(|t| t.replace('T', " ")).or_else(|| row.values.get(key).cloned()).filter(|t| !t.is_empty());
        Some((id.to_owned(), (one(start, "early_start_date")?, one(finish, "early_end_date")?)))
    }).collect()
}

fn xml_dates(document: &sam_domain::workspace::ProjectDocument) -> Result<Dates> {
    let Some(xml) = document.source_xer.as_ref().map(xml_import::retained_xml).transpose()?.flatten() else { return Ok(Dates::new()) };
    Ok(CompatXmlDocument::parse(xml)?.records().into_iter().filter(|r| r.element == "Activity" && r.project.as_deref().is_none_or(|p| p == document.input.project.id)).filter_map(|r| {
        let leaf = |names: [&str; 2]| names.iter().find_map(|name| r.leaves.get(*name).cloned().flatten()).filter(|t| !t.is_empty()).map(|t| t.replace('T', " "));
        Some((r.leaves.get("Id").cloned().flatten()?, (leaf(["ActualStartDate", "StartDate"])?, leaf(["ActualFinishDate", "FinishDate"])?)))
    }).collect())
}

impl Found {
    /// Calculates a copy and sets its dates beside the ones it came with.
    pub fn line(&self) -> Line {
        let doc = self.session.document();
        let mut line = Line { project: doc.input.project.id.clone(), name: doc.name.clone(), activities: doc.input.activities.len(), relationships: doc.input.relationships.len(), data_date: doc.input.project.data_date.clone(),
            finished: !doc.input.activities.is_empty() && doc.input.activities.iter().all(|a| a.status == "completed"),
            baselines: self.session.state().baselines.len(), notes: self.notes.clone(), sheet: self.sheet, ..Line::default() };
        let day = |t: &str| t.get(..10).unwrap_or(t).to_owned();
        line.finish_there = self.there.values().map(|(_, finish)| finish).max().map(|t| day(t));
        let mut trial = match Session::new(doc.clone()) { Ok(trial) => trial, Err(why) => { line.blocked = Some(why); return line } };
        if let Err(why) = trial.schedule() { line.blocked = Some(why); return line }
        let here = shown(&trial);
        line.finish_here = here.values().map(|(_, finish)| finish).max().map(|t| day(t));
        for activity in trial.document().input.activities.iter().filter(|a| !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary")) {
            let (Some(there), Some(here)) = (self.there.get(&activity.id), here.get(&activity.id)) else { continue };
            line.compared += 1;
            let calendar = trial.document().input.calendar_by_id(&activity.calendar).unwrap_or(&trial.document().input.calendar);
            // The end of one shift and the start of the next are the same moment of work.
            let same = |a: &str, b: &str| a.get(..16) == b.get(..16) || { let (a, b) = if a < b { (a, b) } else { (b, a) }; working_minutes_between(calendar, a, b) == Ok(0) };
            if same(&there.0, &here.0) && same(&there.1, &here.1) { continue; }
            line.others += 1;
            if line.first.as_ref().is_none_or(|first| there.0 < first.there.0) {
                line.first = Some(Other { activity: activity.id.clone(), name: trial.document().activity_names.get(&activity.id).cloned().unwrap_or_default(), there: there.clone(), here: here.clone() });
            }
        }
        line
    }
}

/// What goes to a server in one step, with the places of its projects in `found`.
pub enum Parcel {
    /// One project with everything it has (`lan-client` `bring_in`).
    Project(usize, Vec<u8>),
    /// The whole file: its projects are tied to each other by relationships, so the server has to get them in one step.
    File(Vec<usize>, Box<crate::obs_import::FileRequest>),
}

/// The projects of one file as they go to a server. `bytes` is the file.
pub fn parcels(bytes: &[u8], encoding: Option<TextEncoding>, found: &[Found]) -> Result<Vec<Parcel>> {
    let ids: std::collections::BTreeSet<&str> = found.iter().map(|f| f.session.document().input.project.id.as_str()).collect();
    let tied = found.iter().flat_map(|f| &f.session.document().interproject_relationships).any(|link| ids.contains(link.predecessor.project.as_str()) && ids.contains(link.successor.project.as_str()));
    if tied {
        let source = if kind_inside(bytes) == Some("xml") {
            crate::obs_import::FileSource::Xml { bytes: bytes.to_vec() }
        } else {
            // Unicode before it goes, so that an older server reads the same letters.
            let bytes = sam_exchange::code_page::unicode(sam_exchange::xer_zip::unpack_if_zip(bytes.to_vec())?);
            let encoding = match encoding.filter(|_| std::str::from_utf8(&bytes).is_err()).unwrap_or_else(|| encoding_of(&bytes)) { TextEncoding::Utf8 => "utf8", TextEncoding::Windows1252 => "windows1252" }.to_owned();
            crate::obs_import::FileSource::Xer { bytes, encoding, policy: Default::default() }
        };
        let request = crate::obs_import::FileRequest { source, context: context(false), expected_revisions: Default::default(), new_copies: Default::default() };
        return Ok(vec![Parcel::File((0..found.len()).collect(), Box::new(request))]);
    }
    found.iter().enumerate().map(|(at, f)| Ok(Parcel::Project(at, if f.session.state().calculation.is_some() { f.session.whole_project_bytes()? } else { f.session.export_project_bytes()? }))).collect()
}
