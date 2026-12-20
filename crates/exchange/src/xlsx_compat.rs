//!
//! The form, from the standard file: one worksheet per subject area of the template, named for its XER table (TASK, TASKPRED,
//! PROJCOST, RSRC, TASKRSRC), then USERDATA. Row 1 holds the database field names, row 2 the column captions, data from
//! row 3. Every cell is text (`t="str"`) except dates, which are Excel serial numbers with the style `yyyy-MM-dd HH:mm`.
//! Part names, element prefix (`x:`), the byte-order marks on the rels and content types, the `cols` element and the
//! USERDATA settings text are as expected. Row order is the XER's. SAM's own layouts (xlsx.rs) stay for SAM's round trip.
use crate::xlsx::{SheetReport, XlsxExport, XlsxExportReport};
use crate::{Table, TextEncoding, XerDocument};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use std::collections::HashMap;
use std::io::{Cursor, Write};

type Result<T> = std::result::Result<T, String>;

pub const PROFILE_COMPAT: &str = "xlsx-default-template-v1";

/// One cell: text, or a date as an Excel serial number.
enum Cell {
    Text(String),
    Date(Option<f64>),
}

fn t(s: impl Into<String>) -> Cell {
    Cell::Text(s.into())
}

/// An Excel serial (days since 1899-12-30) from an XER `YYYY-MM-DD HH:MM[:SS]` stamp; None when blank or unreadable.
pub fn serial(stamp: &str) -> Option<f64> {
    let stamp = stamp.trim();
    let dt = NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M")
.or_else(|_| NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S"))
.or_else(|_| NaiveDate::parse_from_str(stamp, "%Y-%m-%d").map(|d| d.and_time(NaiveTime::MIN)))
.ok()?;
    let days = dt.date().signed_duration_since(NaiveDate::from_ymd_opt(1899, 12, 30)?).num_days() as f64;
    let seconds = dt.time().signed_duration_since(NaiveTime::MIN).num_seconds() as f64;
    Some(days + seconds / 86_400.0)
}

/// The serial as expected: 15 significant digits, no trailing zeros (46489.3333333333, 46363.25).
fn serial_text(value: f64) -> String {
    let digits = 15usize.saturating_sub(value.abs().log10().floor() as usize + 1);
    let mut s = format!("{value:.digits$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

/// A number as the standard text cells show it: no trailing zeros ("1000", "-1", "0.5").
pub(crate) fn number_text(value: f64) -> String {
    let mut s = format!("{value:.6}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" { "0".into() } else { s }
}

pub(crate) fn number_of(s: &str) -> f64 {
    s.trim().parse().unwrap_or(0.0)
}

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\r', "&#xD;")
}

pub struct Rows<'a> {
    pub(crate) table: Option<&'a Table>,
}
impl<'a> Rows<'a> {
    pub fn of(doc: &'a XerDocument, name: &str) -> Self {
        Rows { table: doc.table(name).ok() }
    }
    pub fn each(&self) -> Vec<Row<'a>> {
        match self.table {
            Some(t) => t.rows.iter().map(|r| Row { fields: &t.fields, values: r }).collect(),
            None => Vec::new(),
        }
    }
}
#[derive(Clone, Copy)]
pub struct Row<'a> {
    pub(crate) fields: &'a [String],
    pub(crate) values: &'a [String],
}
impl<'a> Row<'a> {
    pub fn get(&self, field: &str) -> &'a str {
        self.fields.iter().position(|f| f == field).and_then(|i| self.values.get(i)).map(String::as_str).unwrap_or("")
    }
}

fn status_text(code: &str) -> &'static str {
    match code {
        "TK_Complete" => "Completed",
        "TK_Active" => "In Progress",
        _ => "Not Started",
    }
}

fn resource_type_text(code: &str) -> &'static str {
    match code {
        "RT_Equip" => "Nonlabor",
        "RT_Mat" => "Material",
        _ => "Labor",
    }
}

/// Short-name path of a hierarchy row: ancestors first, joined by '.' (the standard WBS code, account path, role path).
pub(crate) fn path_of(id: &str, rows: &HashMap<String, (String, String)>) -> String {
    let mut names = Vec::new();
    let mut at = id.to_owned();
    for _ in 0..64 {
        let Some((short, parent)) = rows.get(&at) else { break };
        names.push(short.clone());
        if parent.is_empty() {
            break;
        }
        at = parent.clone();
    }
    names.reverse();
    names.join(".")
}

pub(crate) fn hierarchy(doc: &XerDocument, table: &str, id: &str, short: &str, parent: &str) -> HashMap<String, (String, String)> {
    Rows::of(doc, table).each().iter().map(|r| (r.get(id).to_owned(), (r.get(short).to_owned(), r.get(parent).to_owned()))).collect()
}

/// The workbook the standard default template (Activities, Relationships, Expenses, Resources, Resource assignments) gives for the XER.
pub fn export(xer: &[u8]) -> Result<XlsxExport> {
    let (doc, encoding) = match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(d) => (d, "utf8"),
        // A file with a UTF-8 byte order mark is UTF-8: its own error is told, not a Windows-1252 complaint about the mark.
        Err(first) if xer.starts_with(&[0xef, 0xbb, 0xbf]) => return Err(first),
        Err(_) => (XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252)?, "windows1252"),
    };
    // The release stamp is checked against the same table every import uses.
    crate::project_import::known_version(&doc.header[1])?;
    let tasks = Rows::of(&doc, "TASK").each();
    let wbs = hierarchy(&doc, "PROJWBS", "wbs_id", "wbs_short_name", "parent_wbs_id");
    let wbs_names: HashMap<String, String> = Rows::of(&doc, "PROJWBS").each().iter().map(|r| (r.get("wbs_id").to_owned(), r.get("wbs_name").to_owned())).collect();
    let accounts = hierarchy(&doc, "ACCOUNT", "acct_id", "acct_short_name", "parent_acct_id");
    let roles = hierarchy(&doc, "ROLES", "role_id", "role_short_name", "parent_role_id");
    let role_short: HashMap<String, String> = Rows::of(&doc, "ROLES").each().iter().map(|r| (r.get("role_id").to_owned(), r.get("role_short_name").to_owned())).collect();
    let units: HashMap<String, String> = Rows::of(&doc, "UMEASURE").each().iter().map(|r| (r.get("unit_id").to_owned(), r.get("unit_name").to_owned())).collect();
    let projects: HashMap<String, String> = Rows::of(&doc, "PROJECT").each().iter().map(|r| (r.get("proj_id").to_owned(), r.get("proj_short_name").to_owned())).collect();
    let day_hours: HashMap<String, f64> =
        Rows::of(&doc, "CALENDAR").each().iter().map(|r| (r.get("clndr_id").to_owned(), number_of(r.get("day_hr_cnt")))).collect();
    let rsrcs = Rows::of(&doc, "RSRC").each();
    let rsrc_by_id: HashMap<&str, Row> = rsrcs.iter().map(|r| (r.get("rsrc_id"), *r)).collect();
    let rsrc_short = |id: &str| rsrc_by_id.get(id).map(|r| r.get("rsrc_short_name").to_owned()).unwrap_or_default();
    let rsrc_name = |id: &str| rsrc_by_id.get(id).map(|r| r.get("rsrc_name").to_owned()).unwrap_or_default();
    let currency_rows = Rows::of(&doc, "CURRTYPE").each();
    let symbol = currency_rows
.iter()
.find(|r| crate::xer_currency_import::is_one(r.get("base_exch_rate")))
.or_else(|| currency_rows.first())
.map(|r| r.get("curr_symbol").to_owned())
.unwrap_or_default();
    let money = |title: &str| if symbol.is_empty() { title.to_owned() } else { format!("{title}({symbol})") };
    let task_by_id: HashMap<&str, &Row> = tasks.iter().map(|r| (r.get("task_id"), r)).collect();
    let assignments = Rows::of(&doc, "TASKRSRC").each();

    let wbs_path = |id: &str| path_of(id, &wbs);
    let wbs_full = |id: &str| format!("{} {}", wbs_path(id), wbs_names.get(id).cloned().unwrap_or_default());
    let first = |r: &Row, a: &str, b: &str, c: &str| {
        [a, b, c].iter().map(|f| r.get(f)).find(|v| !v.is_empty()).unwrap_or("").to_owned()
    };

    // TASK
    let mut task_rows = Vec::new();
    for r in &tasks {
        let kind = r.get("task_type");
        let start = first(r, "act_start_date", "early_start_date", "target_start_date");
        let end = first(r, "act_end_date", "early_end_date", "target_end_date");
        let (start, end) = match kind {
            "TT_Mile" => (start, String::new()),
            "TT_FinMile" => (String::new(), end),
            _ => (start, end),
        };
        let names: Vec<String> = assignments.iter().filter(|a| a.get("task_id") == r.get("task_id")).map(|a| rsrc_name(a.get("rsrc_id"))).collect();
        task_rows.push(vec![
            t(r.get("task_code")),
            t(status_text(r.get("status_code"))),
            t(wbs_path(r.get("wbs_id"))),
            t(r.get("task_name")),
            Cell::Date(serial(&start)),
            Cell::Date(serial(&end)),
            t(names.join(", ")),
            t(""),
        ]);
    }

    // TASKPRED
    let mut pred_rows = Vec::new();
    for r in Rows::of(&doc, "TASKPRED").each() {
        let (Some(p), Some(s)) = (task_by_id.get(r.get("pred_task_id")), task_by_id.get(r.get("task_id"))) else { continue };
        let per_day = day_hours.get(p.get("clndr_id")).copied().filter(|h| *h > 0.0).unwrap_or(8.0);
        pred_rows.push(vec![
            t(p.get("task_code")),
            t(s.get("task_code")),
            t(r.get("pred_type").trim_start_matches("PR_")),
            t(status_text(p.get("status_code"))),
            t(status_text(s.get("status_code"))),
            t(projects.get(p.get("proj_id")).cloned().unwrap_or_default()),
            t(projects.get(s.get("proj_id")).cloned().unwrap_or_default()),
            t(wbs_full(p.get("wbs_id"))),
            t(wbs_full(s.get("wbs_id"))),
            t(p.get("task_name")),
            t(s.get("task_name")),
            t(number_text(number_of(r.get("lag_hr_cnt")) / per_day)),
            t(rsrc_short(p.get("rsrc_id"))),
            t(rsrc_short(s.get("rsrc_id"))),
            t(""),
        ]);
    }

    // PROJCOST
    let mut cost_rows = Vec::new();
    for r in Rows::of(&doc, "PROJCOST").each() {
        let Some(task) = task_by_id.get(r.get("task_id")) else { continue };
        let (act, remain) = (number_of(r.get("act_cost")), number_of(r.get("remain_cost")));
        cost_rows.push(vec![
            t(task.get("task_code")),
            t(r.get("cost_name")),
            t(status_text(task.get("status_code"))),
            t(number_text(number_of(r.get("target_cost")))),
            t(number_text(act)),
            t(number_text(remain)),
            t(number_text(act + remain)),
            t(""),
        ]);
    }

    // RSRC
    let mut rsrc_rows = Vec::new();
    for r in &rsrcs {
        let per_day = day_hours.get(r.get("clndr_id")).copied().filter(|h| *h > 0.0).unwrap_or(8.0);
        rsrc_rows.push(vec![
            t(r.get("rsrc_short_name")),
            t(r.get("rsrc_name")),
            t(resource_type_text(r.get("rsrc_type"))),
            t(units.get(r.get("unit_id")).cloned().unwrap_or_default()),
            t(role_short.get(r.get("role_id")).cloned().unwrap_or_default()),
            t(number_text(number_of(r.get("def_qty_per_hr")) * per_day)),
        ]);
    }

    // TASKRSRC
    let mut assign_rows = Vec::new();
    for r in &assignments {
        let Some(task) = task_by_id.get(r.get("task_id")) else { continue };
        let start = first(r, "act_start_date", "restart_date", "target_start_date");
        let end = first(r, "act_end_date", "reend_date", "target_end_date");
        assign_rows.push(vec![
            t(rsrc_short(r.get("rsrc_id"))),
            t(task.get("task_code")),
            t(status_text(task.get("status_code"))),
            t(if r.get("role_id").is_empty() { String::new() } else { path_of(r.get("role_id"), &roles) }),
            t(if r.get("acct_id").is_empty() { String::new() } else { path_of(r.get("acct_id"), &accounts) }),
            t(resource_type_text(r.get("rsrc_type"))),
            Cell::Date(serial(&start)),
            Cell::Date(serial(&end)),
            t(""),
        ]);
    }

    let sheets: Vec<(&str, Vec<&str>, Vec<String>, Vec<Vec<Cell>>)> = vec![
        (
            "TASK",
            vec!["task_code", "status_code", "wbs_id", "task_name", "start_date", "end_date", "resource_list", "delete_record_flag"],
            ["Activity ID", "Activity Status", "WBS Code", "Activity Name", "(*)Start", "(*)Finish", "(*)Resources", "Delete This Row"].map(String::from).to_vec(),
            task_rows,
),
        (
            "TASKPRED",
            vec![
                "pred_task_id", "task_id", "pred_type", "PREDTASK__status_code", "TASK__status_code", "pred_proj_id", "proj_id",
                "predtask__projwbs__wbs_full_name", "task__projwbs__wbs_full_name", "predtask__task_name", "task__task_name", "lag_hr_cnt",
                "predtask__rsrc_id", "task__rsrc_id", "delete_record_flag",
            ],
            [
                "Predecessor", "Successor", "Relationship Type", "(*)Predecessor Activity Status", "(*)Successor Activity Status",
                "(*)Predecessor Project", "(*)Successor Project", "(*)Predecessor WBS", "(*)Successor WBS", "(*)Predecessor Activity Name",
                "(*)Successor Activity Name", "Lag(h)", "(*)Predecessor Primary Resource", "(*)Successor Primary Resource", "Delete This Row",
            ]
.map(String::from)
.to_vec(),
            pred_rows,
),
        (
            "PROJCOST",
            vec!["task_id", "cost_name", "TASK__status_code", "target_cost", "act_cost", "remain_cost", "total_cost", "delete_record_flag"],
            vec![
                "Activity ID".into(), "Expense Item".into(), "(*)Activity Status".into(), money("Budgeted Cost"), money("Actual Cost"),
                money("Remaining Cost"), money("At Completion Cost"), "Delete This Row".into(),
            ],
            cost_rows,
),
        (
            "RSRC",
            vec!["rsrc_short_name", "rsrc_name", "rsrc_type", "unit_id", "role_id", "def_qty_per_hr"],
            ["Resource ID", "Resource Name", "(*)Resource Type", "Unit of Measure", "(*)Role ID", "Default Units / Time(h/h)"].map(String::from).to_vec(),
            rsrc_rows,
),
        (
            "TASKRSRC",
            vec!["rsrc_id", "task_id", "TASK__status_code", "role_id", "acct_id", "rsrc_type", "start_date", "end_date", "delete_record_flag"],
            [
                "Resource ID", "Activity ID", "(*)Activity Status", "Role ID", "Cost Account ID", "(*)Resource Type", "(*)Start", "(*)Finish",
                "Delete This Row",
            ]
.map(String::from)
.to_vec(),
            assign_rows,
),
    ];

    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut reports = Vec::new();
    let (mut numbers, mut texts, mut blanks) = (0usize, 0usize, 0usize);
    let mut xmls = Vec::new();
    for (name, fields, captions, rows) in &sheets {
        let mut x = String::from(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><x:worksheet xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><x:cols><x:col min=\"4\" max=\"10\" width=\"20\" style=\"1\" bestFit=\"1\" customWidth=\"1\" /></x:cols><x:sheetData>",
);
        let head = |r: usize, cells: Vec<String>, x: &mut String| {
            x.push_str(&format!("<x:row r=\"{r}\">"));
            for (c, s) in cells.iter().enumerate() {
                x.push_str(&format!("<x:c r=\"{}{r}\" t=\"str\"><x:v>{}</x:v></x:c>", col(c), esc(s)));
            }
            x.push_str("</x:row>");
        };
        head(1, fields.iter().map(|s| s.to_string()).collect(), &mut x);
        head(2, captions.clone(), &mut x);
        for (i, row) in rows.iter().enumerate() {
            let r = i + 3;
            x.push_str(&format!("<x:row r=\"{r}\">"));
            for (c, cell) in row.iter().enumerate() {
                match cell {
                    Cell::Text(s) => {
                        if s.is_empty() { blanks += 1 } else { texts += 1 }
                        x.push_str(&format!("<x:c r=\"{}{r}\" t=\"str\"><x:v>{}</x:v></x:c>", col(c), esc(s)));
                    }
                    Cell::Date(Some(v)) => {
                        numbers += 1;
                        x.push_str(&format!("<x:c r=\"{}{r}\" s=\"1\" t=\"n\"><x:v>{}</x:v></x:c>", col(c), serial_text(*v)));
                    }
                    Cell::Date(None) => {
                        blanks += 1;
                        x.push_str(&format!("<x:c r=\"{}{r}\" t=\"str\"><x:v></x:v></x:c>", col(c)));
                    }
                }
            }
            x.push_str("</x:row>");
        }
        x.push_str("</x:sheetData></x:worksheet>");
        reports.push(SheetReport { name: (*name).to_owned(), columns: fields.len(), rows: rows.len() });
        xmls.push(x);
    }
    // USERDATA: the user's preferences as the standard behaviour writes them (hours, plain numbers, date form, dollar).
    xmls.push(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><x:worksheet xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><x:cols><x:col min=\"4\" max=\"10\" width=\"20\" style=\"1\" bestFit=\"1\" customWidth=\"1\" /></x:cols><x:sheetData><x:row r=\"1\"><x:c r=\"A1\" t=\"str\"><x:v>user_data</x:v></x:c></x:row><x:row r=\"2\"><x:c r=\"A2\" t=\"str\"><x:v>UserSettings Do Not Edit</x:v></x:c></x:row><x:row r=\"3\"><x:c r=\"A3\" t=\"str\"><x:v>DurationQtyType=QT_Hour\r\nShowAsPercentage=0\r\nSmallScaleQtyType=QT_Hour\r\nDateFormat=yyyy/mm/dd\r\nCurrencyFormat=Dollar\r\n</x:v></x:c></x:row></x:sheetData></x:worksheet>".to_owned(),
);
    reports.push(SheetReport { name: "USERDATA".into(), columns: 1, rows: 3 });
    let names: Vec<&str> = sheets.iter().map(|s| s.0).chain(std::iter::once("USERDATA")).collect();

    let rid = |i: usize| format!("R{:016x}", 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(i as u64 + 1));
    let mut wb = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?><x:workbook xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><x:sheets>");
    let mut rels = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"/xl/styles.xml\" Id=\"Rstyles00000000\" />");
    let mut types = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\" /><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\" /><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\" />");
    for (i, name) in names.iter().enumerate() {
        wb.push_str(&format!("<x:sheet name=\"{name}\" sheetId=\"{}\" r:id=\"{}\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" />", i + 1, rid(i)));
        rels.push_str(&format!("<Relationship Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"/xl/worksheets/sheet{}.xml\" Id=\"{}\" />", i + 1, rid(i)));
        types.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\" />", i + 1));
    }
    wb.push_str("</x:sheets></x:workbook>");
    rels.push_str("</Relationships>");
    types.push_str("</Types>");
    parts.push(("xl/workbook.xml".into(), wb.into_bytes()));
    parts.push((
        "_rels/.rels".into(),
        "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"/xl/workbook.xml\" Id=\"Rworkbook0000000\" /></Relationships>".as_bytes().to_vec(),
));
    parts.push(("xl/styles.xml".into(), STYLES.as_bytes().to_vec()));
    parts.push(("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()));
    for (i, x) in xmls.into_iter().enumerate() {
        parts.push((format!("xl/worksheets/sheet{}.xml", i + 1), x.into_bytes()));
    }
    parts.push(("[Content_Types].xml".into(), types.into_bytes()));

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in &parts {
        zip.start_file(name.as_str(), options).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();
    let report = XlsxExportReport {
        profile: PROFILE_COMPAT,
        source_sha256: sam_domain::sha256(xer),
        source_bytes: xer.len(),
        source_encoding: encoding,
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.len(),
        sheets: reports,
        number_cells: numbers,
        text_cells: texts,
        blank_cells: blanks,
        notes: vec![
            "Source Spreadsheet (XLSX) export with the default template (Activities, Relationships, Expenses, Resources, Resource assignments, then USERDATA): field names in row 1, captions in row 2, dates as Excel serials.".into(),
            "Lag and Default Units / Time are written per day of the calendar, as a captured file shows (-8h lag is -1).".into(),
            "This layout is write-only; SAM's round trip uses the tables, subjects and template layouts.".into(),
        ],
    };
    let _ = names;
    Ok(XlsxExport { bytes, report })
}

fn col(index: usize) -> String {
    let mut n = index + 1;
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    s
}

const STYLES: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?><x:styleSheet xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:x14ac=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac\" xmlns:x16r2=\"http://schemas.microsoft.com/office/spreadsheetml/2015/02/main\" mc:Ignorable=\"x14ac x16r2\" xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><x:numFmts count=\"1\"><x:numFmt numFmtId=\"165\" formatCode=\"yyyy-MM-dd HH:mm\" /></x:numFmts><x:fonts count=\"1\" x14ac:knownFonts=\"1\"><x:font /></x:fonts><x:fills count=\"2\"><x:fill><x:patternFill patternType=\"none\" /></x:fill></x:fills><x:borders count=\"1\"><x:border /></x:borders><x:cellXfs count=\"2\"><x:xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" /><x:xf numFmtId=\"165\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" /></x:cellXfs></x:styleSheet>";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serials_are_reference() {
        assert_eq!(serial_text(serial("2027-04-12 08:00").unwrap()), "46489.3333333333");
        assert_eq!(serial_text(serial("2027-04-13 17:00").unwrap()), "46490.7083333333");
        assert_eq!(number_text(-8.0 / 8.0), "-1");
    }
}
