//! Lossless XER inspection and bounded export of original Sam project inputs.
/// Phase stamps on stderr when SAM_TRACE_PHASES is set: seconds since the first stamp.
pub fn trace_phase(label: &str) {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    static START: OnceLock<sam_domain::clock::Instant> = OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("SAM_TRACE_PHASES").is_some()) {
        return;
    }
    let start = START.get_or_init(sam_domain::clock::Instant::now);
    eprintln!("[phase {:8.3}] {label} ({:?})", start.elapsed().as_secs_f64(), std::thread::current().id());
}

pub mod code_page;
pub mod project_export;
pub mod project_options_xer;
pub mod currency_convert;
mod xer_currency_import;
pub mod xer_version;
pub mod xer_compat_format;
mod xer_calculated;
/// The standard rendering of a quantity or Units/Time: 15 significant digits of its double arithmetic.
pub use xer_calculated::compat_number;
mod xer_overlay;
mod cells;
mod xer_layout;
mod xer_structure;
pub mod enterprise_codes_xer;
/// The identity of each enterprise object an imported project's file holds.
pub mod enterprise_identity;
pub mod structure_codes_xer;
mod precision;
pub mod currency_import;
pub mod categories_xer;
pub mod document_xer;
pub mod risk_compat;
pub mod wbs_qty_xer;
pub mod risk_xer;
pub mod risk_xml;
pub mod project_import;
pub mod compat_database;
pub mod compat_file;
pub mod baseline_import;
mod resource_export;
pub mod resource_import;
pub mod dictionary_import;
pub mod source_activity_fields;
pub mod source_activity_code_definitions;
pub mod source_codes;
pub mod source_names;
pub mod source_schedule;
pub mod source_typed;
pub mod source_families;
pub mod source_family_rows;
pub mod source_group;
pub mod xer_join;
pub mod source_leveling;
pub mod source_clipboard;
pub mod msp_xml;
pub mod near;
pub mod sdef;
pub mod xml;
pub mod xml_namespace;
/// OBS elements of an XML file (STRUCTURE-004).
pub mod xml_obs;
pub mod xml_export;
pub mod compat_xml;
pub mod xml_import;
pub mod wbs_details_source;
pub mod xer_memo;
/// Activity steps read back from XER TASKPROC and XML ActivityStep.
pub mod steps_exchange;
pub mod source_details;
pub mod xer_zip;
pub mod xml_zip;
pub mod xlsx;
pub mod xlsx_subjects;
pub mod xlsx_wbs;
pub mod xlsx_template;
pub mod xlsx_compat;
pub mod uncefact_compat;
pub mod msp_compat;
pub mod compat_reports;
/// Export to Excel: one worksheet of the table a window shows.
pub mod xlsx_table;
pub mod ipmdar;
pub(crate) mod ipmdar_compat;
pub(crate) mod ipmdar_fields;
pub mod cpp;
pub mod ipmdar_cpd;
pub mod pcf;
pub mod reader_source;
pub mod uncefact;
// Declared lengths observed read-only in the installed the 22.12 release SQLite schema.
// Boundary acceptance by itself remains a separate reference check.
pub(crate) const MAX_WBS_NAME: usize = 100;
/// A WBS category value name (PHASE.phase_name; the standard EPPM 26 web services give WBSCategory.Name 100 characters;
/// The standard limit is unverified). UI-02.
pub(crate) const MAX_PHASE_NAME: usize = 100;
pub(crate) const MAX_ACTIVITY_NAME: usize = 120;
use sam_domain::{ActivityKey, ActivityResult, Calculation, Producer, RunOutput, sha256};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
pub enum TextEncoding {
    Utf8,
    Windows1252,
}
impl TextEncoding {
    pub fn name(self) -> &'static str { match self { Self::Utf8 => "utf8", Self::Windows1252 => "windows1252" } }
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "utf8" | "utf-8" => Ok(Self::Utf8),
            "windows1252" | "windows-1252" => Ok(Self::Windows1252),
            _ => Err(format!("The encoding {s} is not one SAM reads. Use utf8 or windows1252 (utf-8 and windows-1252 also work).")),
        }
    }
    /// The encoding an imported file is read with: a file that starts with a UTF-8 byte order mark is
    /// UTF-8 whatever was chosen, with a note, since the mark says so and reading it as Windows-1252 was refused
    /// ("UTF-8 BOM conflicts with windows1252") although the standard behaviour imports such a file. Any other file keeps the choice.
    pub fn for_import(self, bytes: &[u8]) -> (Self, Option<String>) {
        let bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
        match self {
            Self::Windows1252 if bom => (
                Self::Utf8,
                Some("The file starts with a UTF-8 byte order mark, so it was read as UTF-8 rather than the chosen Windows-1252.".into()),
),
            // r23-import (B1): a file with no byte order mark that is valid UTF-8 and holds a multi-byte letter is UTF-8; reading
            // it as Windows-1252 would garble every accented letter without a warning. Plain ASCII reads the same either way.
            Self::Windows1252 if !bytes.is_ascii() && std::str::from_utf8(bytes).is_ok() => (
                Self::Utf8,
                Some("The file is UTF-8, so it was read as UTF-8 rather than the chosen Windows-1252.".into()),
),
            Self::Utf8 if !bom && std::str::from_utf8(bytes).is_err() => (
                Self::Windows1252,
                Some("The file is not valid UTF-8, so it was read as Windows-1252 rather than the chosen UTF-8.".into()),
),
            other => (other, None),
        }
    }
    /// The bytes of an XER the 25.12 release would write for `text`: Windows-1252, every character outside it as "?" (the 25.12 release's export
    /// encoder of every XER write path; the number is how many characters became "?".
    pub fn windows_1252_as_compat(text: &str) -> (Vec<u8>, usize) {
        let (bytes, _, unmappable) = encoding_rs::WINDOWS_1252.encode(text);
        if !unmappable {
            return (bytes.into_owned(), 0);
        }
        let mut out = Vec::with_capacity(text.len());
        let mut replaced = 0;
        let mut buffer = [0u8; 4];
        for c in text.chars() {
            let (one, _, bad) = encoding_rs::WINDOWS_1252.encode(c.encode_utf8(&mut buffer));
            if bad {
                out.push(b'?');
                replaced += 1;
            } else {
                out.extend_from_slice(&one);
            }
        }
        (out, replaced)
    }
    /// The text of an XER SAM wrote and the encoding it is in: UTF-8 when the file holds a letter Windows-1252 cannot write
    /// (`encode_written`), else Windows-1252. Every writer that reads an export back to add to it reads it with this.
    pub(crate) fn decode_written(bytes: &[u8]) -> (String, Self) {
        if !bytes.is_ascii() && let Ok(text) = std::str::from_utf8(bytes) {
            return (text.to_owned(), Self::Utf8);
        }
        let (text, _) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes);
        (text.into_owned(), Self::Windows1252)
    }
    /// The bytes of an XER written as Windows-1252, or, when `text` holds a letter outside Windows-1252 (Arabic, Hebrew,
    /// Greek, Chinese...), the whole file as UTF-8 so no letter becomes "?" and no file mixes two encodings. Returns the
    /// encoding the bytes are in; the caller labels the file with it.
    pub(crate) fn encode_written(text: &str) -> (Vec<u8>, Self) {
        let (bytes, replaced) = Self::windows_1252_as_compat(text);
        if replaced == 0 {
            (bytes, Self::Windows1252)
        } else {
            (text.as_bytes().to_vec(), Self::Utf8)
        }
    }
    /// The bytes `text` has in a file of this encoding (a character Windows-1252 lacks is written as an HTML number
    pub fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Windows1252 => encoding_rs::WINDOWS_1252.encode(text).0.into_owned(),
        }
    }
}

/// The standard behaviour loads one assignment of a resource to an activity per role, cost account and price: a later TASKRSRC row that repeats
/// pub-xernative-wk2 dropped all 42 such rows, e.g. activity 110's second LB1 row with 4 units, and kept it once it had
/// its own price, ST_Custom 5.00; pub-mpxj-resource-rates-test kept five R1 rows of five prices and dropped row 6643 once
/// it had row 6639's price; pub-xer-splitter-rehab-2 kept rows that differ only in cost account; a differing rate type or
/// price source alone did not keep a row). Returns a note when rows were dropped.
fn drop_repeated_assignments(tables: &mut [Table]) -> Option<String> {
    let table = tables.iter_mut().find(|t| t.name == "TASKRSRC")?;
    let (task, resource) = (table.field("task_id").ok()?, table.field("rsrc_id").ok()?);
    let (role, account, price) = (table.field("role_id").ok(), table.field("acct_id").ok(), table.field("cost_per_qty").ok());
    let cell = |row: &Vec<String>, at: Option<usize>| at.and_then(|i| row.get(i)).map(|v| v.trim().to_owned()).unwrap_or_default();
    let price_of = |row: &Vec<String>| {
        let text = cell(row, price);
        text.parse::<f64>().map(|v| format!("{v}")).unwrap_or(text)
    };
    let mut seen = BTreeSet::new();
    let before = table.rows.len();
    table.rows.retain(|row| {
        let rsrc = cell(row, Some(resource));
        rsrc.is_empty() || seen.insert((cell(row, Some(task)), rsrc, cell(row, role), cell(row, account), price_of(row)))
    });
    let dropped = before - table.rows.len();
    (dropped > 0).then(|| format!(
        "{dropped} TASKRSRC row(s) not loaded: a later assignment of the same resource, role, cost account and price to one activity, as "
))
}

/// The standard behaviour loads no assignment of a resource the file does not define: a file without resource tables (no RSRC, no RSRCRATE) loses
/// orphans2.py over the corpus, fuzz, coverage and 475 inputs): a reference case and a reference case (gantt test fixtures, assignments to rsrc_id
/// 5000 / 5001 with no RSRC table) exported 0 of their 80 and 24 TASKRSRC rows, and their activities' work and dates follow
///. No other file of those lists has a child row whose parent row is missing,
/// apart from a reference case's TASKACTV rows naming no ACTVCODE (40 of 40 dropped too; activity codes, not read here). A role-only
/// row (no rsrc_id) and a row whose activity is not in the file are left to the importer's own checks. Returns a note and
/// the rows it took out: The standard behaviour still lets them set their activities' durations (a driving assignment's Planned Duration span, an
/// In Progress activity's longest remaining assignment), so `project_import` reads them through
/// `XerDocument::assignment_tables`.
fn drop_unknown_resource_assignments(tables: &mut [Table]) -> Option<(String, Table)> {
    if tables.iter().any(|t| matches!(t.name.as_str(), "RSRC" | "RSRCRATE")) {
        return None;
    }
    let tasks: BTreeSet<String> = {
        let table = tables.iter().find(|t| t.name == "TASK")?;
        let id = table.field("task_id").ok()?;
        table.rows.iter().filter_map(|row| row.get(id).map(|v| v.trim().to_owned())).collect()
    };
    let table = tables.iter_mut().find(|t| t.name == "TASKRSRC")?;
    let (task, resource) = (table.field("task_id").ok()?, table.field("rsrc_id").ok()?);
    // An assignment table as the standard behaviour writes one (its remaining units column); SAM's contract fixtures add a few-column TASKRSRC
    // to an export of their own to check that unmodelled records are retained, and keep doing so.
    table.field("remain_qty").ok()?;
    let unknown = |row: &Vec<String>| {
        let named = row.get(resource).is_some_and(|v| !v.trim().is_empty());
        let on_task = row.get(task).is_some_and(|v| tasks.contains(v.trim()));
        named && on_task
    };
    let (out, kept): (Vec<Vec<String>>, Vec<Vec<String>>) = std::mem::take(&mut table.rows).into_iter().partition(unknown);
    table.rows = kept;
    let dropped = out.len();
    (dropped > 0).then(|| (format!(
        "{dropped} TASKRSRC row(s) not loaded: the file defines no resources (no RSRC rows) for the resource each names, as ; they still set their activities' durations"
), Table { name: "TASKRSRC".into(), fields: table.fields.clone(), rows: out }))
}

/// The standard behaviour loads no activity-code assignment whose code the file does not define: a file without an ACTVCODE table loses every TASKACTV
/// 0 of them (no other file of the corpus, fuzz, coverage and 475 inputs has an orphan TASKACTV row). Fidelity only: activity
/// with an actv_code_id column, so a few-column fixture table that tests retention stays.
fn drop_unknown_activity_code_assignments(tables: &mut [Table]) -> Option<String> {
    if tables.iter().any(|t| t.name == "ACTVCODE") {
        return None;
    }
    let table = tables.iter_mut().find(|t| t.name == "TASKACTV")?;
    table.field("actv_code_id").ok()?;
    table.field("task_id").ok()?;
    let dropped = table.rows.len();
    table.rows.clear();
    (dropped > 0).then(|| format!(
        "{dropped} TASKACTV row(s) not loaded: the file defines no activity codes (no ACTVCODE rows) for the code each names, as "
))
}

/// The standard behaviour imports a project whose TASK rows repeat an Activity ID (task_code) and gives each later repeat, in file order, the
/// ID with "-1" added (the 25.12 release, corpus a reference case from 24.12: of two KD rows and two K10 rows, records 10014 and 10015 read
/// Activity IDs are per project (proj_id); a blank ID is left for the importer's own check. Returns a note when IDs changed.
fn rename_repeated_activity_ids(tables: &mut [Table]) -> Option<String> {
    let table = tables.iter_mut().find(|t| t.name == "TASK")?;
    let code = table.field("task_code").ok()?;
    let project = table.field("proj_id").ok();
    let key = |row: &Vec<String>, value: &str| (project.and_then(|i| row.get(i)).cloned().unwrap_or_default(), value.to_owned());
    let mut taken: BTreeSet<(String, String)> = table.rows.iter().map(|row| key(row, &row[code])).collect();
    let mut seen = BTreeSet::new();
    let mut renamed = Vec::new();
    for row in &mut table.rows {
        if row[code].is_empty() || seen.insert(key(&*row, &row[code])) {
            continue;
        }
        let base = row[code].clone();
        let mut n = 1u32;
        let next = loop {
            let candidate = format!("{base}-{n}");
            if !taken.contains(&key(&*row, &candidate)) {
                break candidate;
            }
            n = n.checked_add(1)?;
        };
        taken.insert(key(&*row, &next));
        seen.insert(key(&*row, &next));
        renamed.push(format!("{base} -> {next}"));
        row[code] = next;
    }
    (!renamed.is_empty()).then(|| format!(
        "{} repeated Activity ID(s) renamed: {}",
        renamed.len(),
        renamed.iter().take(20).cloned().collect::<Vec<_>>().join(", ")
))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Table {
    pub name: String,
    pub fields: Vec<String>,
    pub rows: Vec<Vec<String>>,
}
impl Table {
    pub fn field(&self, name: &str) -> Result<usize, String> {
        self.fields
.iter()
.position(|f| f == name)
.ok_or_else(|| format!("{} lacks required field {name}", self.name))
    }
}

#[derive(Clone, Debug)]
pub struct XerDocument {
    raw: Vec<u8>,
    pub header: Vec<String>,
    pub tables: Vec<Table>,
    /// TASKRSRC rows the load took out (`drop_unknown_resource_assignments`): not loaded, but read for durations.
    unloaded_assignments: Option<Table>,
}

fn retained_project(
    source: &sam_domain::workspace::XerSource,
    expected_code: Option<&str>,
) -> Result<(XerDocument, String), String> {
    let xer = retained_packet(source)?;
    let project = xer.table("PROJECT")?;
    let [row] = project.rows.as_slice() else {
        return Err("Retained fields require single-project XER scope".into());
    };
    if let Some(code) = expected_code
        && row[project.field("proj_short_name")?] != code
    {
        return Err("The retained XER belongs to a different project".into());
    }
    let id = row[project.field("proj_id")?].clone();
    Ok((xer, id))
}

fn retained_packet(source: &sam_domain::workspace::XerSource) -> Result<XerDocument, String> {
    if source.bytes.len() > project_import::MAX_SOURCE_BYTES
        || sam_domain::sha256(&source.bytes) != source.sha256
    {
        return Err("Attached source schedule failed its size or checksum check".into());
    }
    let encoding = TextEncoding::parse(&source.encoding)?;
    XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding).map(|(packet, _)| packet)
}

/// Source creation values come from the retained row for this project. A missing or
/// unreadable source value stays unknown, even if SAM has an import timestamp.
pub fn project_creation(
    project: &str,
    original: Option<&sam_domain::workspace::XerSource>,
    working: Option<&sam_domain::workspace::XerSource>,
) -> Option<sam_domain::planner_profiles::ProjectCreation> {
    let source = original.or(working)?;
    let read = || {
        if source.bytes.len() > project_import::MAX_SOURCE_BYTES
            || sam_domain::sha256(&source.bytes) != source.sha256
        {
            return None;
        }
        if let Some(bytes) = xml_import::retained_xml(source).ok()? {
            return xml_import::project_creation(bytes, project).ok();
        }
        let (packet, _) = XerDocument::parse_as_compat_loads(source.bytes.clone(), TextEncoding::parse(&source.encoding).ok()?).ok()?;
        let projects = packet.table("PROJECT").ok()?;
        let code = projects.field("proj_short_name").ok()?;
        let mut rows = projects.rows.iter().filter(|row| row[code] == project);
        let row = rows.next().filter(|_| rows.next().is_none())?;
        let field = |name| projects.field(name).ok().map(|index| row[index].as_str());
        Some(sam_domain::planner_profiles::ProjectCreation::from_source(field("create_user"), field("create_date")))
    };
    Some(read().unwrap_or_default())
}

#[cfg(test)]
mod repeated_activity_id_tests {
    use super::*;

    /// The 25.12 release reads a reference case's two KD and two K10 rows as KD, KD-1, K10, K10-1; a taken "-1" moves on to "-2", and
    /// the same ID in another project is not a repeat.
    #[test]
    fn a_repeated_activity_id_is_renamed_as_compat_imports_it() {
        let bytes = "ERMHDR\t24.12\n%T\tTASK\n%F\ttask_id\tproj_id\ttask_code\n%R\t1\t9\tKD\n%R\t2\t9\tKD-1\n%R\t3\t9\tKD\n%R\t4\t9\tK10\n%R\t5\t9\tK10\n%R\t6\t8\tKD\n%E\n".as_bytes().to_vec();
        let (xer, notes) = XerDocument::parse_as_compat_loads(bytes, TextEncoding::Utf8).unwrap();
        let t = xer.table("TASK").unwrap();
        let codes: Vec<&str> = t.rows.iter().map(|r| r[2].as_str()).collect();
        assert_eq!(codes, ["KD", "KD-1", "KD-2", "K10", "K10-1", "KD"]);
        assert!(notes.iter().any(|n| n.contains("2 repeated Activity ID(s) renamed")), "{notes:?}");
    }
}

#[cfg(test)]
mod cut_off_words_tests {
    use super::*;

    const HEAD: &str = "ERMHDR\t22.12\n%T\tTASK\n%F\ttask_id\tproj_id\ttask_code\n";

    /// A file cut right after a complete row (its empty last value kept as a trailing tab) is not "in the middle of a row".
    #[test]
    fn a_file_cut_after_a_complete_row_is_not_said_to_be_mid_row() {
        let bytes = format!("{HEAD}%R\t1\t9\t\n%R\t2\t9\t").into_bytes();
        let message = check_incoming_xer(&bytes, Some(TextEncoding::Utf8)).unwrap_err();
        assert!(message.starts_with(CUT_OFF_MESSAGE) && !message.contains("in the middle of a row"), "{message}");
        let mid = format!("{HEAD}%R\t1\t9\tA\n%R\t2").into_bytes();
        let message = check_incoming_xer(&mid, Some(TextEncoding::Utf8)).unwrap_err();
        assert!(message.contains("in the middle of a row"), "{message}");
    }

    /// Round 6: a file of another kind is named as that kind, and a last line without its line end is cut off.
    #[test]
    fn a_file_of_another_kind_is_named_and_a_missing_last_line_end_is_cut_off() {
        let message = check_incoming_xer(b"%PDF-1.4\n1 0 obj\n<<>>\n", Some(TextEncoding::Utf8)).unwrap_err();
        assert!(message.contains("a PDF document") && !message.contains("cut off"), "{message}");
        let message = XerDocument::parse(b"VOLM    1\nPROJ    x\n".to_vec(), TextEncoding::Utf8).err().unwrap();
        assert!(message.contains("an SDEF file") && !message.contains("Missing ERMHDR"), "{message}");
        let message = XerDocument::parse(b"MPX,Microsoft Project\n".to_vec(), TextEncoding::Utf8).err().unwrap();
        assert!(message.contains("an MPX file"), "{message}");
        let cut = format!("{HEAD}%R\t1\t9\tA\r\n%E\r").into_bytes();
        let message = XerDocument::parse(cut, TextEncoding::Utf8).err().unwrap();
        assert!(message.starts_with(CUT_OFF_MESSAGE), "{message}");
    }

    /// The strict reader (inspect-xer, copy-xer, xer-to-xlsx) says a file cut mid-row may be cut off, as the import does.
    #[test]
    fn the_strict_reader_says_a_cut_off_file_may_be_cut_off() {
        let mid = format!("{HEAD}%R\t1\t9\tA\n%R\t2").into_bytes();
        let message = XerDocument::parse(mid, TextEncoding::Utf8).err().unwrap();
        assert!(message.starts_with(CUT_OFF_MESSAGE), "{message}");
        // A wrong row in a file that does end properly keeps the row message.
        let whole = format!("{HEAD}%R\t1\t9\n%E\n").into_bytes();
        let message = XerDocument::parse(whole, TextEncoding::Utf8).err().unwrap();
        assert!(message.contains("Row field count differs"), "{message}");
    }
}

#[cfg(test)]
mod project_creation_tests {
    use super::*;
    use sam_domain::workspace::XerSource;

    #[test]
    fn retained_project_creation_matches_the_source_record_by_id() {
        let bytes = b"ERMHDR\t22.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\tcreate_user\tcreate_date\n%R\t1\tP1\tAudrey\t2026-10-31 23:59\n%R\t2\tP2\t\t\n%E\n".to_vec();
        let source = XerSource { sha256: sha256(&bytes), encoding: "utf8".into(), bytes };
        let creation = project_creation("P1", Some(&source), None).unwrap();
        assert_eq!(creation.added_by.as_deref(), Some("Audrey"));
        assert_eq!(creation.date_added.unwrap().to_string(), "2026-10-31 23:59:00");
        for project in ["P2", "OTHER"] {
            assert_eq!(project_creation(project, Some(&source), None), Some(Default::default()));
        }
        assert_eq!(project_creation("P2", None, None), None);
    }
}

#[derive(Serialize)]
pub struct Inspection {
    pub sha256: String,
    pub bytes: usize,
    pub table_counts: BTreeMap<String, usize>,
    pub opaque_tables: Vec<String>,
    pub unprojected_columns: BTreeMap<String, Vec<String>>,
    pub warning: String,
}

pub const RESULT_FIELDS: &[&str] = &[
    "early_start_date",
    "early_end_date",
    "late_start_date",
    "late_end_date",
    "total_float_hr_cnt",
    "free_float_hr_cnt",
    "remain_drtn_hr_cnt",
];

/// One %R record read as a row of the last table (the checks and tolerances of `XerDocument::read`).
fn commit_row(tables: &mut [Table], mut cells: Vec<String>, lenient: bool, short: &mut usize, long: &mut usize, index: usize) -> Result<(), String> {
    let fail = |message: &str| format!("XER line {}: {message}", index + 1);
    let t = tables.last_mut().ok_or_else(|| fail("%R before %T"))?;
    let want = t.fields.len() + 1;
    if lenient && !t.fields.is_empty() && cells.len() < want {
        cells.resize(want, String::new());
        *short += 1;
    } else if lenient && !t.fields.is_empty() && cells.len() > want && cells[want..].iter().all(String::is_empty) {
        cells.truncate(want);
        *long += 1;
    }
    if t.fields.is_empty() || cells.len() - 1 != t.fields.len() {
        return Err(fail("Row field count differs from %F (including empty trailing values)"));
    }
    // The row keeps the cells already read.
    cells.remove(0);
    t.rows.push(cells);
    Ok(())
}

/// The note the tolerant reader (`parse_as_compat_loads`) gives a file that ends without its %E line.
pub const MISSING_END_NOTE: &str = "The file has no %E end line; read as it stands";

/// What a person is told when a file they bring in ends before its last line (a transfer that stopped, a full disk).
pub const CUT_OFF_MESSAGE: &str = "The file ends before its last line, so it may be cut off. Export it again and import the new file.";

/// Refuses a file brought in by a person when the reader found no end line. The tolerant reader still reads such a
/// file, because projects already saved may hold one; only a new import is turned away, since a file cut after one of
/// its tables (the relationships come late) imports with every later table silently empty. `notes` are the notes the
/// reader or a Preview gave for the file.
pub fn require_whole_file(notes: &[String]) -> Result<(), String> {
    if notes.iter().any(|n| n == MISSING_END_NOTE) {
        return Err(CUT_OFF_MESSAGE.to_owned());
    }
    Ok(())
}

/// Where a file with no end line stops, in plain words: the line number, the table it was in, and whether the last
/// row is shorter than the table's field line (a row cut in the middle). `None` when the last non-blank line is the
/// `%E` end line, an `ERM...` end line, or a line that is no record (the reader decides those).
/// The 1-based number of a file's last non-blank line.
fn last_line_number(bytes: &[u8]) -> Option<usize> {
    bytes
.split(|b| *b == b'\n')
.enumerate()
.filter(|(_, line)| !line.strip_suffix(b"\r").unwrap_or(line).trim_ascii().is_empty())
.map(|(index, _)| index + 1)
.last()
}

fn cut_off_place(bytes: &[u8]) -> Option<String> {
    // A last line whose line feed is missing (it ends in a lone carriage return) is cut off too: the strict readers called
    // its "%E" an unsupported record.
    if bytes.ends_with(b"\r") {
        let number = bytes.iter().filter(|b| **b == b'\n').count() + 1;
        return Some(format!("{CUT_OFF_MESSAGE} It stops at line {number}: the line end after its last line is missing."));
    }
    let (mut last, mut table, mut want): (Option<(usize, &[u8])>, Option<&[u8]>, Option<usize>) = (None, None, None);
    for (index, line) in bytes.split(|b| *b == b'\n').enumerate() {
        // Only the line break is dropped: the tabs of empty trailing values belong to a complete row.
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.trim_ascii().is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix(b"%T\t") {
            table = Some(name);
            want = None;
        } else if line.starts_with(b"%F\t") {
            want = Some(line.iter().filter(|b| **b == b'\t').count());
        }
        last = Some((index + 1, line));
    }
    let (number, line) = last?;
    if line.trim_ascii_end() == b"%E" || line.starts_with(b"ERM") || !line.starts_with(b"%") {
        return None;
    }
    let table = table.map(|name| format!(" in table {}", String::from_utf8_lossy(name)));
    let table = table.unwrap_or_default();
    let tabs = line.iter().filter(|b| **b == b'\t').count();
    let middle = line.starts_with(b"%R\t") && want.is_some_and(|fields| tabs < fields);
    Some(if middle {
        format!("{CUT_OFF_MESSAGE} It stops at line {number}{table}, in the middle of a row, and has no %E end line.")
    } else {
        format!("{CUT_OFF_MESSAGE} It stops at line {number}{table} and has no %E end line.")
    })
}

/// Plain words for a file that is plainly not an XER text file: UTF-16 text, a Microsoft Project `.mpp`, a zip package
/// (a workbook), or any file holding NUL bytes. None for a file that may be an XER.
pub(crate) fn not_an_xer_words(raw: &[u8]) -> Option<String> {
    if raw.starts_with(&[0xff, 0xfe]) || raw.starts_with(&[0xfe, 0xff]) {
        return Some("This file is saved as UTF-16 text, which SAM does not read. Save it again as UTF-8 (or Windows-1252) text, then use it.".into());
    }
    if raw.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Some("This is a Microsoft Project .mpp file, not an XER. Open it with File > Import, Microsoft Project.".into());
    }
    if raw.starts_with(b"PK\x03\x04") {
        return Some("This is a zip package (a workbook or a zipped file), not an XER text file. Unzip it, or choose the XER inside.".into());
    }
    if raw.contains(&0) {
        return Some("This file holds NUL bytes, so it is a binary file, not an XER text file. Choose the XER the scheduling program exported.".into());
    }
    // A PDF, a web page, an XML, SDEF or MPX file: said as what it is, by the one list every reader shares.
    sam_domain::file_messages::not_kind_words(raw, "an XER file")
}

fn invalid_xer_text(bytes: &[u8], error: std::str::Utf8Error) -> String {
    let line = bytes[..error.valid_up_to()].iter().filter(|b| **b == b'\n').count() + 1;
    format!("The file was declared as utf8 but line {line} holds a byte that is not valid UTF-8. If it was written in Windows-1252, choose windows1252. Otherwise export it again as UTF-8.")
}

/// The checks every XER a person brings in passes before it is read, on every path (desktop File > Import, command
/// line, agent operations, batches and the shared server's import): the size limit, text that is not valid in the
/// chosen encoding, and a file that stops before its end line. `encoding` is `None` where the caller works out the
/// encoding itself. Invalid text is never replaced silently: a file declared utf8 with a byte that is not UTF-8 is
/// refused, as the command-line inspection refuses it.
pub fn check_incoming_xer(bytes: &[u8], encoding: Option<TextEncoding>) -> Result<(), String> {
    let limit = sam_domain::workspace::MAX_XER_SOURCE_BYTES;
    if bytes.len() > limit {
        return Err(format!(
            "The file is larger than {} MiB; SAM imports an XER of at most {} MiB. Original file is unchanged.",
            limit >> 20,
            limit >> 20
));
    }
    if let Some(words) = not_an_xer_words(bytes) {
        return Err(words);
    }
    if matches!(encoding, Some(TextEncoding::Utf8))
        && let Err(error) = std::str::from_utf8(bytes)
    {
        return Err(invalid_xer_text(bytes, error));
    }
    if let Some(message) = cut_off_place(bytes) {
        return Err(message);
    }
    Ok(())
}

impl XerDocument {
    pub(crate) fn encode_tables<'a>(
        header: &[String],
        tables: impl IntoIterator<Item = (&'a Table, Vec<&'a Vec<String>>)>,
        encoding: TextEncoding,
) -> Result<Vec<u8>, String> {
        let mut text = header.join("\t") + "\r\n";
        for (table, rows) in tables {
            text.push_str(&format!("%T\t{}\r\n%F\t{}\r\n", table.name, table.fields.join("\t")));
            for row in rows {
                text.push_str(&format!("%R\t{}\r\n", row.join("\t")));
            }
        }
        text.push_str("%E\r\n");
        match encoding {
            TextEncoding::Utf8 => Ok(text.into_bytes()),
            TextEncoding::Windows1252 => {
                Ok(TextEncoding::windows_1252_as_compat(&text).0)
            }
        }
    }

    /// Readers with no encoding option follow the same detection rules as file import.
    pub fn parse_detected(raw: Vec<u8>) -> Result<(Self, Option<String>), String> {
        if let Some(page) = code_page::foreign(&raw) {
            return Self::parse(page.read(&raw).into_bytes(), TextEncoding::Utf8).map(|document| (document, Some(code_page::note(page))));
        }
        let (encoding, note) = TextEncoding::Windows1252.for_import(&raw);
        Self::parse(raw, encoding).map(|document| (document, note))
    }

    pub fn parse(raw: Vec<u8>, encoding: TextEncoding) -> Result<Self, String> {
        Self::read(raw, encoding, false).map(|(doc, _)| doc)
    }
    /// Reads a file with the tolerances the standard behaviour shows when it loads one: blank lines,
    /// trailing tabs after the last field name, rows shorter than their %F
    /// (missing values are blank) or longer only by empty values, and a missing
    /// %E. Each tolerance used is reported. Everything else is as strict as
    /// `parse`, including content after %E (refused that file).
    pub fn parse_as_compat_loads(
        raw: Vec<u8>,
        encoding: TextEncoding,
) -> Result<(Self, Vec<String>), String> {
        Self::read(raw, encoding, true)
    }
    /// `parse_as_compat_loads` of a file read before and not changed since, for the last file read this way
    ///. The typing of a project's assignments, the resource copy it is built on and the export of the
    /// project each read the same retained XER; the key is the file's own SHA-256, its encoding and the database it is
    /// read into (whose base currency decides `xer_currency_import`), so the shared reading is the one a fresh read gives.
    pub fn parse_as_compat_loads_shared(raw: &[u8], encoding: TextEncoding) -> Result<std::sync::Arc<(Self, Vec<String>)>, String> {
        static LAST: sam_domain::recent::Recent<std::sync::Arc<(XerDocument, Vec<String>)>> = sam_domain::recent::Recent::one();
        let key = format!("{:?}", (sam_domain::sha256(raw), matches!(encoding, TextEncoding::Utf8), xer_currency_import::target_signature(raw)));
        if let Some(parsed) = LAST.get("", &key) { return Ok(parsed); }
        let parsed = std::sync::Arc::new(Self::read(raw.to_vec(), encoding, true)?);
        LAST.put("", key, raw.len(), parsed.clone());
        Ok(parsed)
    }
    fn read(
        raw: Vec<u8>,
        encoding: TextEncoding,
        lenient: bool,
) -> Result<(Self, Vec<String>), String> {
        // At least what SAM writes.
        const LIMIT: usize = if sam_domain::workspace::MAX_XER_EXPORT_BYTES > 128 << 20 { sam_domain::workspace::MAX_XER_EXPORT_BYTES } else { 128 << 20 };
        if raw.len() > LIMIT {
            return Err(format!("XER inspection limit is {} MiB", LIMIT >> 20));
        }
        if let Some(words) = not_an_xer_words(&raw) {
            return Err(words);
        }
        let text = match encoding {
            TextEncoding::Utf8 => std::str::from_utf8(&raw)
.map_err(|e| invalid_xer_text(&raw, e))?
.trim_start_matches('\u{feff}')
.to_owned(),
            TextEncoding::Windows1252 => {
                if raw.starts_with(&[0xef, 0xbb, 0xbf]) {
                    return Err("The file starts with a UTF-8 byte order mark. Read it as UTF-8 (choose utf8) instead of Windows-1252.".into());
                }
                let (text, errors) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(&raw);
                if errors {
                    return Err("Invalid Windows-1252 input".into());
                }
                text.into_owned()
            }
        };
        if text.contains('\0') {
            return Err("NUL bytes are not supported in XER records".into());
        }
        let mut lines = text.lines().enumerate();
        let (_, first) = lines.next().ok_or("Empty XER")?;
        let mut header: Vec<String> = first.split('\t').map(str::to_owned).collect();
        if header.first().map(String::as_str) != Some("ERMHDR")
            || header.len() < 2
            || header[1].is_empty()
        {
            // Say what the file is.
            let start = first.trim_start_matches('\u{feff}').trim_start();
            let kind = if start.starts_with("%PDF") {
                Some("a PDF document")
            } else if start.starts_with("PK") {
                Some("a zip package (an Excel workbook or an archive)")
            } else if start.to_ascii_lowercase().starts_with("<!doctype html") || start.to_ascii_lowercase().starts_with("<html") {
                Some("a web page (HTML)")
            } else if start.starts_with("<?xml") || start.starts_with('<') {
                Some("an XML file")
            } else {
                None
            };
            return Err(match kind {
                Some(kind) => format!("This file is {kind}, not an XER file: an XER file starts with a line that begins ERMHDR. Use the command for that kind of file, or export the schedule as XER."),
                None => "Missing ERMHDR version header: an XER file starts with a line that begins ERMHDR. This file does not, so it is not an XER file, or its first line was cut off.".into(),
            });
        }
        let mut tables: Vec<Table> = Vec::new();
        let mut names = BTreeSet::new();
        let mut ended = false;
        let (mut blank, mut trailing, mut short, mut long) = (0usize, 0usize, 0usize, 0usize);
        let (mut joined, mut gap) = (0usize, 0usize);
        let mut pending: Option<(usize, Vec<String>)> = None;
        let mut end_line: Option<String> = None;
        for (index, line) in lines {
            let fail = |message: &str| format!("XER line {}: {message}", index + 1);
            // A file that stops before its end line is told so in the import's words, not as a bad row.
            let cut = |message: String| cut_off_place(&raw).unwrap_or(message);
            // Blank lines are read as expected; after the %E line they are accepted on every reader (a trailing
            // blank line is what an editor adds), never refused by the strict ones alone.
            if (lenient || ended) && line.trim().is_empty() {
                if pending.is_some() {
                    gap += 1;
                } else {
                    blank += 1;
                }
                continue;
            }
            if ended {
                return Err(fail("Content after %E"));
            }
            let mut cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
            // r23-import (B2): a line that cannot be a record (not %T, %F, %R or %E before a tab or the line end, not an
            // ERMTAIL-style end line) is a line break inside the previous %R's last value: it is joined to it with a line break,
            // the blank lines before it kept, and counted in the notes. A file that holds the 0x7F characters the reference
            // program writes for a line break is untouched: they stay inside the cell and read as before.
            if lenient
                && pending.is_some()
                && !matches!(cells[0].as_str(), "%T" | "%F" | "%R" | "%E")
                && !cells[0].starts_with("ERM")
            {
                if let Some((_, row)) = pending.as_mut() {
                    let mut pieces = line.split('\t').map(str::to_owned);
                    let first = pieces.next().unwrap_or_default();
                    if let Some(last) = row.last_mut() {
                        last.push('\n');
                        last.push_str(&"\n".repeat(gap));
                        last.push_str(&first);
                    }
                    row.extend(pieces);
                }
                gap = 0;
                joined += 1;
                continue;
            }
            if let Some((at, row)) = pending.take() {
                // A bad row in the middle keeps its own words; only the file's last line can be cut off (CI, 20 Dec 2026).
                commit_row(&mut tables, row, lenient, &mut short, &mut long, at)
.map_err(|e| if last_line_number(&raw) == Some(at + 1) { cut(e) } else { e })?;
                blank += gap;
                gap = 0;
            }
            match cells[0].as_str() {
                "%T" => {
                    if tables.last().is_some_and(|t| t.fields.is_empty()) {
                        return Err(fail("Previous table has no %F"));
                    }
                    if cells.len() != 2 || cells[1].is_empty() || !names.insert(cells[1].clone()) {
                        return Err(fail("Invalid or duplicate table"));
                    }
                    tables.push(Table {
                        name: cells[1].clone(),
                        fields: vec![],
                        rows: vec![],
                    });
                }
                "%F" => {
                    let t = tables.last_mut().ok_or_else(|| fail("%F before %T"))?;
                    let mut fields = cells[1..].to_vec();
                    if lenient && fields.last().is_some_and(String::is_empty) {
                        while fields.last().is_some_and(String::is_empty) {
                            fields.pop();
                        }
                        trailing += 1;
                    }
                    if !t.fields.is_empty()
                        || fields.is_empty()
                        || fields.iter().any(String::is_empty)
                        || fields.iter().collect::<BTreeSet<_>>().len() != fields.len()
                    {
                        return Err(fail("Invalid, duplicate or repeated field header"));
                    }
                    t.fields = fields;
                }
                "%R" => {
                    if tables.is_empty() {
                        return Err(fail("%R before %T"));
                    }
                    // Held until the next record: a line that is no record continues its last value (r23-import, B2).
                    pending = Some((index, cells));
                }
                "%E" => {
                    if lenient {
                        while cells.len() > 1 && cells.last().is_some_and(String::is_empty) {
                            cells.pop();
                        }
                    }
                    if cells.len() != 1
                        || tables.is_empty()
                        || tables.last().is_some_and(|t| t.fields.is_empty())
                    {
                        return Err(fail("Invalid %E or incomplete document"));
                    }
                    ended = true;
                }
                // P07 ends with an "ERMTAIL" line instead of %E, and the standard behaviour loads it.
                tag if lenient && !tag.starts_with('%') && tables.last().is_some_and(|t| !t.fields.is_empty()) => {
                    end_line = Some(tag.chars().take(32).collect::<String>());
                    ended = true;
                }
                _ => return Err(cut_off_place(&raw).unwrap_or_else(|| fail("Unsupported record tag; source is unchanged"))),
            }
        }
        if let Some((at, row)) = pending.take() {
            commit_row(&mut tables, row, lenient, &mut short, &mut long, at).map_err(|e| cut_off_place(&raw).unwrap_or(e))?;
            blank += gap;
        }
        let mut notes = vec![];
        if joined > 0 {
            notes.push(format!("{joined} line(s) that start no record were read as the rest of the value before them (a line break inside a note), joined with a line break"));
        }
        if let Some(tag) = end_line {
            notes.push(format!("The file ends with a {tag:?} line instead of %E; read up to it"));
        }
        if !ended {
            if !lenient {
                return Err(CUT_OFF_MESSAGE.into());
            }
            if tables.is_empty() || tables.last().is_some_and(|t| t.fields.is_empty()) {
                return Err(CUT_OFF_MESSAGE.into());
            }
            notes.push(MISSING_END_NOTE.to_owned());
        }
        for (n, what) in [
            (blank, "blank lines skipped"),
            (trailing, "field headers ending in tabs, read without the empty names"),
            (short, "rows shorter than their %F, the missing values read as blank"),
            (long, "rows longer than their %F by empty values only, the extra cells dropped"),
        ] {
            if n > 0 {
                notes.push(format!("{n} {what}"));
            }
        }
        // A file in the standard 15.2-and-older layout: its dated role limits are read back as dated role rates.
        if xer_version::writes_role_limits(&header[1]) {
            if let Some(note) = xer_version::fold_role_limits(&mut tables) {
                notes.push(format!("XER version {}: {note}", header[1]));
            }
        }
        // The 25.12 release's load rule (captures W/W2); the 19.12 release's own exports keep such rows, so it
        // follows the release that calculates the file (its stamp, or SAM_COMPAT_RELEASE), as `CalcRules` do.
        // A file stamped between 22.12 and 25.12 (23.x, 24.x) is imported by the newest all the same: The 25.12 release loaded
        // a reference case (a reference case, stamped 23.12) with one of its two identical assignment rows, where SAM's engine refused the
        // repeat ("multiple rows for the same task and resource"; xerformat3). 22.12 itself stays as it was.
        let loaded_by_newest = sam_domain::compat_version::Release::parse(&header[1])
.is_some_and(|r| r > sam_domain::compat_version::P22_12 && r < sam_domain::compat_version::P25_12);
        if lenient && (loaded_by_newest || sam_domain::compat_version::Profile::for_source_stamp(&header[1]).basis == sam_domain::compat_version::Basis::P25_12)
            && let Some(note) = drop_repeated_assignments(&mut tables)
        {
            notes.push(note);
        }
        // A project's Activity IDs are unique in the standard behaviour: a repeated one is renamed on import, whatever the file's release.
        if lenient && let Some(note) = rename_repeated_activity_ids(&mut tables) {
            notes.push(note);
        }
        // An assignment of a resource the file does not define is not loaded, whatever the file's release.
        let mut unloaded_assignments = None;
        if lenient && let Some((note, rows)) = drop_unknown_resource_assignments(&mut tables) {
            notes.push(note);
            unloaded_assignments = Some(rows);
        }
        if lenient && let Some(note) = drop_unknown_activity_code_assignments(&mut tables) {
            notes.push(note);
        }
        // The 25.12 release converts the file's money into its database's base currency (xer_currency_import); the same release rule.
        if lenient && sam_domain::compat_version::Profile::for_source_stamp(&header[1]).basis == sam_domain::compat_version::Basis::P25_12
            && let Some(note) = xer_currency_import::convert_to_database_currency(&raw, &mut header, &mut tables)
        {
            notes.push(note);
        }
        Ok((
            Self {
                raw,
                header,
                tables,
                unloaded_assignments,
            },
            notes,
))
    }
    pub fn original_bytes(&self) -> &[u8] {
        &self.raw
    }
    /// The file's assignment rows for its activities' durations: the loaded TASKRSRC table and the rows the load took out
    /// because the file defines no resource for them (`drop_unknown_resource_assignments`). The 25.12 release exports none of those
    /// rows, but its activities' durations follow them: a reference case (gantt fixture, 24 assignments to rsrc_id 5001, no RSRC
    /// table) kept each driving activity's Planned Duration as the working time between its planned dates and each In
    /// Progress one's remaining duration from its assignment (calc2 r8, local measure d5: +30 values where SAM read neither).
    pub fn assignment_tables(&self) -> impl Iterator<Item = &Table> {
        self.tables.iter().filter(|t| t.name == "TASKRSRC").chain(self.unloaded_assignments.iter())
    }
    /// The reading's base currency: the ERMHDR currency when a CURRTYPE row of that name has rate 1, else the only
    /// rate-1 row; after the 25.12 release's conversion on import, the database's base (`xer_currency_import`).
    pub fn base_currency(&self) -> Option<String> {
        xer_currency_import::file_base(&self.header, &self.tables)
    }
    pub fn table(&self, name: &str) -> Result<&Table, String> {
        self.tables
.iter()
.find(|t| t.name == name)
.ok_or_else(|| missing_table(name))
    }
    pub fn inspect(&self) -> Inspection {
        let mut unprojected_columns = BTreeMap::new();
        for table in &self.tables {
            let fields: Vec<_> = table
.fields
.iter()
.filter(|f| match table.name.as_str() {
                    "PROJECT" => !["proj_id", "proj_short_name"].contains(&f.as_str()),
                    "TASK" => {
                        !["proj_id", "task_code"].contains(&f.as_str())
                            && !RESULT_FIELDS.contains(&f.as_str())
                    }
                    _ => true,
                })
.cloned()
.collect();
            if !fields.is_empty() {
                unprojected_columns.insert(table.name.clone(), fields);
            }
        }
        Inspection {
            sha256:sha256(&self.raw), bytes:self.raw.len(),
            table_counts:self.tables.iter().map(|t| (t.name.clone(),t.rows.len())).collect(),
            opaque_tables:self.tables.iter().filter(|t| !["PROJECT","TASK"].contains(&t.name.as_str())).map(|t| t.name.clone()).collect(),
            unprojected_columns,
            warning:"Structural inspection only. Original bytes retained; no semantic project import, edited export, scheduling, or round-trip claim. Unprojected information is preserved but not interpreted.".into(),
        }
    }
    pub fn task_results(
        &self,
        input: &[u8],
        settings: &[u8],
        compat_build: &str,
) -> Result<RunOutput, String> {
        let projects = self.table("PROJECT")?;
        let pid = projects.field("proj_id")?;
        let pname = projects.field("proj_short_name")?;
        let mut ids = BTreeMap::new();
        let mut names = BTreeSet::new();
        for p in &projects.rows {
            if p[pid].is_empty()
                || p[pname].is_empty()
                || ids.insert(&p[pid], &p[pname]).is_some()
                || !names.insert(&p[pname])
            {
                return Err("Empty or duplicate project identity".into());
            }
        }
        let tasks = self.table("TASK")?;
        let tpid = tasks.field("proj_id")?;
        let code = tasks.field("task_code")?;
        let indices: Vec<_> = RESULT_FIELDS
.iter()
.map(|f| tasks.field(f))
.collect::<Result<_, _>>()?;
        let mut keys = BTreeSet::new();
        let mut activities = vec![];
        for task in &tasks.rows {
            let project = ids
.get(&task[tpid])
.ok_or("TASK references unknown project")?;
            let key = ActivityKey {
                project: (**project).clone(),
                activity: task[code].clone(),
            };
            if key.activity.is_empty() || !keys.insert(key.clone()) {
                return Err("Empty or duplicate activity identity".into());
            }
            let values = RESULT_FIELDS
.iter()
.zip(&indices)
.map(|(f, i)| (f.to_string(), task[*i].clone()))
.collect();
            activities.push(ActivityResult { key, values });
        }
        if activities.is_empty() {
            return Err("No activities to project".into());
        }
        Ok(RunOutput {
            schema_version: 1,
            producer: Producer::CompatExport,
            version: compat_build.into(),
            calculation: Calculation::ExternalExport,
            input_sha256: sha256(input),
            settings_sha256: sha256(settings),
            source_sha256: Some(sha256(&self.raw)),
            activities,
        })
    }
}

/// A file without a table a step needs, in plain words (r19: "Missing SCHEDOPTIONS table" reached planners and agents).
pub fn missing_table(name: &str) -> String {
    let what = match name {
        "PROJECT" => "project",
        "TASK" => "activities",
        "TASKPRED" => "relationships",
        "PROJWBS" => "WBS elements",
        "CALENDAR" => "calendars",
        "SCHEDOPTIONS" => "schedule options",
        "RSRC" => "resources",
        "TASKRSRC" => "resource assignments",
        _ => return format!("The file has no {name} records, which this step needs."),
    };
    format!("The file holds no {what} ({name} table), which this step needs.")
}

#[cfg(test)]
mod import_robustness_tests {
    use super::*;

    fn xer(body: &str) -> String {
        format!("ERMHDR\t22.12\n%T\tNOTES\n%F\tid\ttext\tn\n{body}%E\n")
    }
    fn read(bytes: Vec<u8>, chosen: TextEncoding) -> (XerDocument, Vec<String>) {
        let (encoding, note) = chosen.for_import(&bytes);
        let (document, mut notes) = XerDocument::parse_as_compat_loads(bytes, encoding).unwrap();
        notes.extend(note);
        (document, notes)
    }
    fn cell(document: &XerDocument, row: usize, column: usize) -> String {
        document.table("NOTES").unwrap().rows[row][column].clone()
    }

    /// A UTF-8 file with no byte order mark and accented names reads exactly, with a note, whatever was chosen.
    #[test]
    fn a_utf8_file_without_a_byte_order_mark_reads_as_utf8() {
        let bytes = xer("%R\t1\tCaf\u{e9} Z\u{fc}rich \u{2013} Montr\u{e9}al\t5\n").into_bytes();
        let (document, notes) = read(bytes, TextEncoding::Windows1252);
        assert_eq!(cell(&document, 0, 1), "Caf\u{e9} Z\u{fc}rich \u{2013} Montr\u{e9}al");
        assert!(notes.iter().any(|n| n == "The file is UTF-8, so it was read as UTF-8 rather than the chosen Windows-1252."), "{notes:?}");
    }

    /// A Windows-1252 file still reads as before: no note, the accented letters right.
    #[test]
    fn a_windows_1252_file_still_reads_as_before() {
        let (bytes, _) = TextEncoding::windows_1252_as_compat(&xer("%R\t1\tCaf\u{e9} Z\u{fc}rich\t5\n"));
        assert!(std::str::from_utf8(&bytes).is_err());
        let (document, notes) = read(bytes.clone(), TextEncoding::Windows1252);
        assert_eq!(cell(&document, 0, 1), "Caf\u{e9} Z\u{fc}rich");
        assert!(notes.iter().all(|n| !n.contains("UTF-8") && !n.contains("Windows-1252")), "{notes:?}");
        // Chosen as UTF-8 by mistake, the same bytes are read as Windows-1252 with a note.
        let (document, notes) = read(bytes, TextEncoding::Utf8);
        assert_eq!(cell(&document, 0, 1), "Caf\u{e9} Z\u{fc}rich");
        assert!(notes.iter().any(|n| n.contains("is not valid UTF-8, so it was read as Windows-1252")), "{notes:?}");
        // Plain ASCII reads the same either way and gets no note.
        let (_, notes) = read(xer("%R\t1\tplain\t5\n").into_bytes(), TextEncoding::Windows1252);
        assert!(notes.is_empty(), "{notes:?}");
    }

    /// A note with a raw line break in it imports whole, with the blank line kept, and the line is counted.
    #[test]
    fn a_note_with_a_raw_line_break_imports_whole() {
        let (document, notes) = read(xer("%R\t1\tfirst line\nsecond line\t5\n%R\t2\tone\n\n% complete again\t6\n").into_bytes(), TextEncoding::Utf8);
        let table = document.table("NOTES").unwrap();
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0], ["1", "first line\nsecond line", "5"]);
        assert_eq!(table.rows[1], ["2", "one\n\n% complete again", "6"]);
        assert!(notes.iter().any(|n| n.starts_with("2 line(s) that start no record")), "{notes:?}");
    }

    /// The reference program's own line breaks (two 0x7F characters) still read as before: inside the cell, untouched,
    /// and no line is counted as a continuation.
    #[test]
    fn the_reference_programs_line_breaks_read_as_before() {
        let (document, notes) = read(xer("%R\t1\tfirst\u{7f}\u{7f}second\t5\n").into_bytes(), TextEncoding::Utf8);
        assert_eq!(cell(&document, 0, 1), "first\u{7f}\u{7f}second");
        assert!(notes.iter().all(|n| !n.contains("start no record")), "{notes:?}");
    }

    /// An ERMTAIL-style end line is still an end line, not the rest of the last value.
    #[test]
    fn an_end_line_is_still_an_end_line() {
        let text = "ERMHDR\t22.12\n%T\tNOTES\n%F\tid\ttext\tn\n%R\t1\ta\t5\nERMTAIL\n";
        let (document, notes) = read(text.as_bytes().to_vec(), TextEncoding::Utf8);
        assert_eq!(cell(&document, 0, 1), "a");
        assert!(notes.iter().any(|n| n.contains("ERMTAIL")), "{notes:?}");
    }
}
