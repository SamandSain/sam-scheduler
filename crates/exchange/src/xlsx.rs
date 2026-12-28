//! XLSX exchange, part 1: the tables of an XER file as an Excel workbook, and back
//! (EXCHANGE-007, SAM's own specification).
//!
//! One worksheet per XER table, named by the table (PROJECT, TASK, TASKPRED,...). Row 1 holds
//! the XER field names and every later row is one record, so a workbook carries exactly what
//! the XER carries and nothing is guessed. A first worksheet `_SAM` holds the XER header line.
//! Numbers that Excel shows as numbers are written as numbers only when reading them back gives
//! the identical text; every other value (dates, leading zeros, long digit strings, text) is
//! written as text, so export then import returns the same XER bytes. Import reads cell values
//! only: a formula's cached value is used, never evaluated.
use crate::{Table, TextEncoding, XerDocument};
use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use rust_xlsxwriter::{DocProperties, ExcelDateTime, Workbook};
use serde::Serialize;
use std::collections::BTreeSet;
use std::io::Cursor;

pub const PROFILE: &str = "sam-xlsx-tables-v1";
/// Part 2: one worksheet per subject (Activities, Resources,...) with display column titles in row 1.
pub const PROFILE_SUBJECTS: &str = "sam-xlsx-subjects-v1";
/// Part 3: a workbook written from, and read back through, a SAM template (see `xlsx_template`).
pub const PROFILE_TEMPLATE: &str = "sam-xlsx-template-v1";
pub const META_SHEET: &str = "_SAM";
pub(crate) const META_TITLE: &str = "SAM XLSX";
/// Largest workbook read (the workbook, not the XER it holds; the XER import has its own limit).
pub const MAX_XLSX_BYTES: usize = 16 * 1024 * 1024;
/// Largest total of the uncompressed parts inside the workbook archive (a zip-bomb guard).
const MAX_UNPACKED_BYTES: u64 = 128 * 1024 * 1024;
pub(crate) const MAX_SHEETS: usize = 200;
/// Excel's limits: 1,048,576 rows including the header row, 16,384 columns, 32,767 characters per cell.
pub(crate) const MAX_DATA_ROWS: usize = 1_048_575;
pub(crate) const MAX_COLUMNS: usize = 16_384;
pub(crate) const MAX_CELL_CHARS: usize = 32_767;

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Serialize)]
pub struct SheetReport {
    pub name: String,
    pub columns: usize,
    pub rows: usize,
}

#[derive(Debug, Serialize)]
pub struct XlsxExportReport {
    pub profile: &'static str,
    pub source_sha256: String,
    pub source_bytes: usize,
    pub source_encoding: &'static str,
    pub sha256: String,
    pub bytes: usize,
    pub sheets: Vec<SheetReport>,
    pub number_cells: usize,
    pub text_cells: usize,
    pub blank_cells: usize,
    pub notes: Vec<String>,
}
#[derive(Debug)]
pub struct XlsxExport {
    pub bytes: Vec<u8>,
    pub report: XlsxExportReport,
}

#[derive(Debug, Serialize)]
pub struct XlsxImportReport {
    pub profile: &'static str,
    pub workbook_sha256: String,
    pub workbook_bytes: usize,
    pub xer_sha256: String,
    pub xer_bytes: usize,
    pub header: Vec<String>,
    pub sheets: Vec<SheetReport>,
    pub notes: Vec<String>,
}
#[derive(Debug)]
pub struct XlsxImport {
    /// The XER (UTF-8) rebuilt from the workbook; feed it to the XER import with `TextEncoding::Utf8`.
    pub xer: Vec<u8>,
    pub report: XlsxImportReport,
}

/// `12`, `-3.5`, `0.25`: no sign, leading zero, exponent or trailing zero Excel would drop, at most
/// 15 digits, and the number's own text must equal the original (so `-0` stays text).
pub(crate) fn exact_number(s: &str) -> Option<f64> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let (whole, fraction) = match digits.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (digits, None),
    };
    let plain = !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && (whole == "0" || !whole.starts_with('0'))
        && fraction.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()) && !f.ends_with('0'));
    let count = whole.len() + fraction.map_or(0, str::len);
    if !plain || count > 15 {
        return None;
    }
    let value: f64 = s.parse().ok()?;
    (number_text(value) == s).then_some(value)
}
pub(crate) fn number_text(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

pub(crate) fn bad_text(value: &str) -> bool {
    // r19-cli: a line break, a tab or the delete character is ordinary text in a worksheet cell (calendar data holds the
    // delete character as its separator); other control
    // characters cannot be written to a workbook.
    value.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{7f}'))
}

/// The text as a worksheet cell can hold it: without the control characters no workbook can store.
pub(crate) fn worksheet_text(value: &str) -> std::borrow::Cow<'_, str> {
    if bad_text(value) { value.chars().filter(|c| !bad_text(c.encode_utf8(&mut [0; 4]))).collect::<String>().into() } else { value.into() }
}

/// The cells that lost control characters on the way into a workbook, for the export's report.
#[derive(Debug, Default)]
pub(crate) struct LeftOut {
    cells: usize,
    first: Option<String>,
}
impl LeftOut {
    /// The text the cell gets; counts it when something was left out.
    pub(crate) fn text<'a>(&mut self, table: &str, at: &str, value: &'a str) -> std::borrow::Cow<'a, str> {
        if bad_text(value) {
            self.cells += 1;
            self.first.get_or_insert_with(|| format!("{table} {at}"));
        }
        worksheet_text(value)
    }
    pub(crate) fn note(&self) -> Option<String> {
        self.first.as_ref().map(|first| format!("Control characters, which no workbook can hold, were left out. Cells: {}, the first one {first}.", self.cells))
    }
}

/// How wide a sheet's columns must be to read what they hold, between 8 and 60 letters.
#[derive(Default)]
pub(crate) struct Widths(Vec<usize>);
impl Widths {
    const MOST: usize = 60;
    /// The letters' room: a Chinese, Japanese or Korean one takes two.
    fn of(text: &str) -> usize {
        text.lines().map(|line| line.chars().map(|c| if matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60) { 2 } else { 1 }).sum()).max().unwrap_or(0)
    }
    pub(crate) fn too_long(text: &str) -> bool {
        Self::of(text) > Self::MOST
    }
    /// A row with one text only is a title or a note: it runs on over the empty cells beside it.
    pub(crate) fn row<T: AsRef<str>>(&mut self, cells: &[T]) {
        if cells.iter().filter(|c| !c.as_ref().is_empty()).count() < 2 {
            return;
        }
        if self.0.len() < cells.len() {
            self.0.resize(cells.len(), 0);
        }
        for (width, cell) in self.0.iter_mut().zip(cells) {
            *width = (*width).max(Self::of(cell.as_ref()).min(Self::MOST));
        }
    }
    pub(crate) fn columns(&self) -> impl Iterator<Item = (usize, f64)> + '_ {
        self.0.iter().enumerate().map(|(column, width)| (column, (*width).max(6) as f64 + 2.0))
    }
}

fn column_letters(mut column: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (column % 26) as u8);
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}
pub(crate) fn address(row: usize, column: usize) -> String {
    format!("{}{}", column_letters(column), row + 1)
}

pub(crate) fn xlsx_error(e: impl std::fmt::Display) -> String {
    format!("XLSX: {e}")
}

/// A workbook's bytes, its sheets, its number, text and blank cells, and what was left out.
pub(crate) type Written = (Vec<u8>, Vec<SheetReport>, [usize; 3], LeftOut);

/// Write the header and tables as a workbook (tables layout), for the tests.
#[cfg(test)]
fn tables_to_xlsx(header: &[String], tables: &[Table]) -> Result<Written> {
    tables_to_xlsx_layout(header, tables, false)
}

/// The same, in the tables layout (`subjects` false) or the subjects layout (true; see `xlsx_subjects`).
pub(crate) fn tables_to_xlsx_layout(header: &[String], tables: &[Table], subjects: bool) -> Result<Written> {
    if tables.len() + 1 > MAX_SHEETS {
        return Err(format!("The XER has {} tables; a SAM workbook holds at most {}", tables.len(), MAX_SHEETS - 1));
    }
    let mut counts = [0usize; 3]; // number, text, blank
    let mut left_out = LeftOut::default();
    let mut workbook = Workbook::new();
    // A fixed creation time, so the same XER always gives the same workbook bytes.
    let created = ExcelDateTime::from_ymd(2000, 1, 1).map_err(xlsx_error)?;
    workbook.set_properties(&DocProperties::new().set_creation_datetime(&created));

    let meta = workbook.add_worksheet();
    meta.set_name(META_SHEET).map_err(xlsx_error)?;
    meta.write_string(0, 0, META_TITLE).map_err(xlsx_error)?;
    meta.write_string(0, 1, if subjects { PROFILE_SUBJECTS } else { PROFILE }).map_err(xlsx_error)?;
    if header.len() > MAX_COLUMNS {
        return Err("The XER header line has too many fields".into());
    }
    for (c, value) in header.iter().enumerate() {
        if bad_text(value) {
            return Err(format!("XER header field {} holds a control character", c + 1));
        }
        if !value.is_empty() {
            meta.write_string(1, c as u16, value).map_err(xlsx_error)?;
        }
    }
    meta.write_string(2, 0, "header_fields").map_err(xlsx_error)?;
    meta.write_number(2, 1, header.len() as f64).map_err(xlsx_error)?;
    let layouts: Vec<Option<crate::xlsx_subjects::SheetLayout>> = if subjects {
        let mut taken = BTreeSet::from([META_SHEET.to_ascii_lowercase()]);
        tables.iter().map(|t| crate::xlsx_subjects::layout(t, &mut taken).map(Some)).collect::<Result<_>>()?
    } else {
        tables.iter().map(|_| None).collect()
    };
    for (i, (table, layout)) in tables.iter().zip(&layouts).enumerate() {
        if let Some(layout) = layout {
            // Row 4 onward: which worksheet holds which XER table.
            meta.write_string(3 + i as u32, 0, "sheet").map_err(xlsx_error)?;
            meta.write_string(3 + i as u32, 1, &layout.sheet).map_err(xlsx_error)?;
            meta.write_string(3 + i as u32, 2, &table.name).map_err(xlsx_error)?;
        }
    }

    let mut sheets = Vec::new();
    for (table, layout) in tables.iter().zip(&layouts) {
        if table.fields.len() > MAX_COLUMNS {
            return Err(format!("Table {} has more than {MAX_COLUMNS} fields", table.name));
        }
        if table.rows.len() > MAX_DATA_ROWS {
            return Err(format!("Table {} has more than {MAX_DATA_ROWS} records", table.name));
        }
        if table.name.eq_ignore_ascii_case(META_SHEET) {
            return Err(format!("A table named {} would collide with the workbook's own sheet", table.name));
        }
        let sheet = workbook.add_worksheet();
        let sheet_name = layout.as_ref().map_or(table.name.as_str(), |l| l.sheet.as_str());
        sheet.set_name(sheet_name).map_err(|e| format!("Table {} cannot be a worksheet name: {e}", table.name))?;
        for (c, field) in table.fields.iter().enumerate() {
            if field.is_empty() || bad_text(field) {
                return Err(format!("Table {} has an empty or control-character field name", table.name));
            }
            let shown = layout.as_ref().map_or(field.as_str(), |l| l.titles[c].as_str());
            sheet.write_string(0, c as u16, shown).map_err(xlsx_error)?;
        }
        let mut widths = Widths::default();
        match layout {
            Some(layout) => widths.row(&layout.titles),
            None => widths.row(&table.fields),
        }
        for (r, row) in table.rows.iter().enumerate() {
            widths.row(row);
            for (c, value) in row.iter().enumerate() {
                let at = address(r + 1, c);
                if c >= table.fields.len() && !value.is_empty() {
                    return Err(format!("Table {} cell {at}: more values than fields", table.name));
                }
                if value.is_empty() {
                    counts[2] += 1;
                    continue;
                }
                let value = left_out.text(&table.name, &at, value);
                if value.chars().count() > MAX_CELL_CHARS {
                    return Err(format!("Table {} cell {at}: more than {MAX_CELL_CHARS} characters cannot be held in a worksheet cell", table.name));
                }
                if let Some(number) = exact_number(&value) {
                    sheet.write_number(r as u32 + 1, c as u16, number).map_err(xlsx_error)?;
                    counts[0] += 1;
                } else {
                    // Always a string cell, never a formula: "=1+1" stays the text "=1+1".
                    sheet.write_string(r as u32 + 1, c as u16, value).map_err(xlsx_error)?;
                    counts[1] += 1;
                }
            }
        }
        for (column, width) in widths.columns() {
            sheet.set_column_width(column as u16, width).map_err(xlsx_error)?;
        }
        sheets.push(SheetReport { name: sheet_name.to_owned(), columns: table.fields.len(), rows: table.rows.len() });
    }
    let bytes = workbook.save_to_buffer().map_err(xlsx_error)?;
    Ok((bytes, sheets, counts, left_out))
}

/// XER bytes (UTF-8 or Windows-1252, as the XER exporters write them) to a workbook.
pub fn export(xer: &[u8]) -> Result<XlsxExport> {
    export_layout(xer, false)
}

/// Part 2: the same XER as a subjects workbook (worksheets named for their subject, display titles in row 1).
pub fn export_subjects(xer: &[u8]) -> Result<XlsxExport> {
    export_layout(xer, true)
}

fn export_layout(xer: &[u8], subjects: bool) -> Result<XlsxExport> {
    let (document, encoding) = match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(document) => (document, "utf8"),
        // A file with a UTF-8 byte order mark is UTF-8: its own error is told, not a Windows-1252 complaint about the mark.
        Err(first) if xer.starts_with(&[0xef, 0xbb, 0xbf]) => return Err(first),
        Err(_) => (XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252)?, "windows1252"),
    };
    // The release stamp is checked against the same table every import uses.
    crate::project_import::known_version(&document.header[1])?;
    let (bytes, sheets, counts, left_out) = tables_to_xlsx_layout(&document.header, &document.tables, subjects)?;
    let mut notes = vec![if subjects {
        "SAM's subjects layout (one worksheet per subject, display titles in row 1, the _SAM sheet maps worksheets to XER tables); modelled on the columns of other Excel exports but not their layout, and no compatibility claim is made.".to_owned()
    } else {
        "SAM's own workbook layout (one worksheet per XER table, XER field names in row 1); it is not the layout of any other Excel export.".to_owned()
    }];
    if encoding == "windows1252" {
        notes.push("The XER was Windows-1252; the workbook holds Unicode text, and importing it back gives a UTF-8 XER.".into());
    }
    notes.extend(left_out.note());
    let report = XlsxExportReport {
        profile: if subjects { PROFILE_SUBJECTS } else { PROFILE },
        source_sha256: sam_domain::sha256(xer),
        source_bytes: xer.len(),
        source_encoding: encoding,
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.len(),
        sheets,
        number_cells: counts[0],
        text_cells: counts[1],
        blank_cells: counts[2],
        notes,
    };
    Ok(XlsxExport { bytes, report })
}

pub(crate) fn cell_text(data: &Data, sheet: &str, row: usize, column: usize) -> Result<String> {
    let at = address(row, column);
    let text = match data {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) if f.is_finite() => number_text(*f),
        Data::Float(_) => return Err(format!("{sheet} cell {at}: not a finite number")),
        Data::Bool(_) => return Err(format!("{sheet} cell {at}: a TRUE/FALSE value; write it as text")),
        Data::DateTime(_) | Data::DateTimeIso(_) | Data::DurationIso(_) => {
            return Err(format!(
                "{sheet} cell {at}: an Excel date or time value; keep dates as text in the XER form (YYYY-MM-DD HH:MM)"
));
        }
        Data::Error(e) => return Err(format!("{sheet} cell {at}: a formula error ({e})")),
    };
    if bad_text(&text) {
        return Err(format!("{sheet} cell {at}: line breaks, tabs and control characters are not allowed in an XER record"));
    }
    Ok(text)
}

/// Every worksheet of a workbook as text, in workbook order: its name and its rows from A1, each cell as the text a
/// planner reads (numbers in shortest form, ISO dates as their text, errors and booleans spelled). For comparing
/// SAM's workbooks with the standard; nothing is checked against the XER rules.
pub fn sheets_text(bytes: &[u8]) -> Result<Vec<(String, Vec<Vec<String>>)>> {
    check_archive(bytes)?;
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).map_err(|e| format!("Not a readable XLSX workbook: {e}"))?;
    let mut out = Vec::new();
    for name in workbook.sheet_names() {
        let range = workbook.worksheet_range(&name).map_err(xlsx_error)?;
        let (top, left) = range.start().unwrap_or((0, 0));
        let mut rows: Vec<Vec<String>> = vec![Vec::new(); top as usize];
        for row in range.rows() {
            let mut cells = vec![String::new(); left as usize];
            cells.extend(row.iter().map(|d| match d {
                Data::Empty => String::new(),
                Data::String(s) => s.clone(),
                Data::Int(i) => i.to_string(),
                Data::Float(f) => number_text(*f),
                Data::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
                // An Excel date value as its serial number: The standard behaviour writes dates as text (the standard import and export guide),
                // so a date value in either workbook is itself a difference to report.
                Data::DateTime(t) => format!("excel-date:{}", number_text(t.as_f64())),
                Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
                Data::Error(e) => format!("#{e:?}"),
            }));
            rows.push(cells);
        }
        out.push((name, rows));
    }
    Ok(out)
}

/// Check the archive before the reader opens it: bounded size and a bounded uncompressed total.
pub fn check_archive(bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_XLSX_BYTES {
        return Err(format!("XLSX import limit is {} MiB", MAX_XLSX_BYTES / (1024 * 1024)));
    }
    if !bytes.starts_with(b"PK")
        && let Some(words) = sam_domain::file_messages::not_kind_words(bytes, "an XLSX workbook")
    {
        return Err(words);
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Not an XLSX workbook: {e}"))?;
    let mut total = 0u64;
    for index in 0..archive.len() {
        let part = archive.by_index_raw(index).map_err(|e| format!("Not an XLSX workbook: {e}"))?;
        total = total.saturating_add(part.size());
    }
    if total > MAX_UNPACKED_BYTES {
        return Err("The workbook unpacks to more than 128 MiB; refused".into());
    }
    Ok(())
}

/// A workbook written by `export` (and edited in Excel) back to XER bytes. Nothing is written anywhere.
pub fn to_xer(bytes: &[u8]) -> Result<XlsxImport> {
    check_archive(bytes)?;
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).map_err(|e| format!("Not a readable XLSX workbook: {e}"))?;
    let names = workbook.sheet_names();
    if names.len() > MAX_SHEETS {
        return Err(format!("The workbook has more than {MAX_SHEETS} worksheets"));
    }
    if names.first().map(String::as_str) != Some(META_SHEET) {
        return Err(format!("The first worksheet must be {META_SHEET}, as written by SAM's XLSX export; this workbook is not one"));
    }
    let meta = workbook.worksheet_range(META_SHEET).map_err(xlsx_error)?;
    if meta.start() != Some((0, 0)) {
        return Err(format!("{META_SHEET} must start at A1"));
    }
    let meta_rows: Vec<&[Data]> = meta.rows().collect();
    let first = |row: usize, column: usize| -> Result<String> {
        meta_rows.get(row).and_then(|r| r.get(column)).map_or(Ok(String::new()), |d| cell_text(d, META_SHEET, row, column))
    };
    let profile = first(0, 1)?;
    let subjects = profile == PROFILE_SUBJECTS;
    if profile == PROFILE_TEMPLATE {
        return Err("This workbook was written from a SAM template; import it with the same template (the template file is needed to map its columns)".into());
    }
    if first(0, 0)? != META_TITLE || (profile != PROFILE && !subjects) {
        return Err(format!("{META_SHEET} A1:B1 must read \"{META_TITLE}\" and \"{PROFILE}\" or \"{PROFILE_SUBJECTS}\""));
    }
    let width = meta_rows.get(1).map_or(0, |r| r.len());
    let mut header: Vec<String> = (0..width).map(|c| first(1, c)).collect::<Result<_>>()?;
    if first(2, 0)? == "header_fields" {
        let count: usize = first(2, 1)?.parse().map_err(|_| format!("{META_SHEET} B3 must be the number of header fields"))?;
        if header.iter().skip(count).any(|v| !v.is_empty()) {
            return Err(format!("{META_SHEET} row 2 holds values beyond the {count} header fields"));
        }
        header.resize(count, String::new());
    } else {
        while header.last().is_some_and(String::is_empty) {
            header.pop();
        }
    }
    if header.first().map(String::as_str) != Some("ERMHDR") || header.len() < 2 || header[1].is_empty() {
        return Err(format!("{META_SHEET} row 2 must be the XER header line starting with ERMHDR and a version"));
    }

    // Subjects layout: worksheet name -> XER table name, from the _SAM rows from row 4.
    let mut sheet_tables: Vec<(String, String)> = Vec::new();
    if subjects {
        for r in 3..meta_rows.len() {
            match first(r, 0)?.as_str() {
                "" if first(r, 1)?.is_empty() && first(r, 2)?.is_empty() => {}
                "sheet" => {
                    let (sheet, table) = (first(r, 1)?, first(r, 2)?);
                    if sheet.is_empty() || table.is_empty() || table.chars().any(char::is_whitespace) {
                        return Err(format!("{META_SHEET} row {}: a sheet row needs a worksheet name and an XER table name", r + 1));
                    }
                    if sheet_tables.iter().any(|(s, t)| s == &sheet || t == &table) {
                        return Err(format!("{META_SHEET} row {}: worksheet {sheet} or table {table} is listed twice", r + 1));
                    }
                    sheet_tables.push((sheet, table));
                }
                other => return Err(format!("{META_SHEET} row {}: expected \"sheet\", found \"{other}\"", r + 1)),
            }
        }
        let listed: BTreeSet<&str> = sheet_tables.iter().map(|(s, _)| s.as_str()).collect();
        let present: BTreeSet<&str> = names.iter().skip(1).map(String::as_str).collect();
        if listed != present {
            return Err(format!("The worksheets must be exactly the ones {META_SHEET} lists (rows from 4); the workbook and its map disagree"));
        }
    }

    let mut tables = Vec::new();
    let mut sheets = Vec::new();
    for name in names.iter().skip(1) {
        let table_name: String = if subjects {
            sheet_tables.iter().find(|(s, _)| s == name).map(|(_, t)| t.clone()).unwrap_or_default()
        } else {
            name.clone()
        };
        let range = workbook.worksheet_range(name).map_err(xlsx_error)?;
        if range.start() != Some((0, 0)) {
            return Err(format!("Worksheet {name} must start at A1 with its field names (it is empty or starts lower)"));
        }
        let mut rows = range.rows();
        let head = rows.next().ok_or_else(|| format!("Worksheet {name} has no header row"))?;
        let mut fields: Vec<String> = head.iter().enumerate().map(|(c, d)| cell_text(d, name, 0, c)).collect::<Result<_>>()?;
        while fields.last().is_some_and(String::is_empty) {
            fields.pop();
        }
        if fields.is_empty() {
            return Err(format!("Worksheet {name} has no field names in row 1"));
        }
        if subjects {
            fields = crate::xlsx_subjects::fields_from_titles(&table_name, name, &fields)?;
        }
        let mut seen = BTreeSet::new();
        for (c, field) in fields.iter().enumerate() {
            if field.is_empty() || field.chars().any(char::is_whitespace) || !seen.insert(field.as_str()) {
                return Err(format!("Worksheet {name} cell {}: a field name must be present, unique and without spaces", address(0, c)));
            }
        }
        if table_name.chars().any(char::is_whitespace) {
            return Err(format!("Worksheet name \"{name}\" is not an XER table name (no spaces)"));
        }
        let mut records: Vec<Vec<String>> = Vec::new();
        for (index, row) in rows.enumerate() {
            let r = index + 1;
            let mut values: Vec<String> = row.iter().enumerate().map(|(c, d)| cell_text(d, name, r, c)).collect::<Result<_>>()?;
            if let Some(extra) = values.iter().enumerate().skip(fields.len()).find(|(_, v)| !v.is_empty()) {
                return Err(format!("Worksheet {name} cell {}: a value under no field name", address(r, extra.0)));
            }
            values.resize(fields.len(), String::new());
            if values.iter().all(String::is_empty) {
                continue; // a blank row is not a record
            }
            records.push(values);
        }
        sheets.push(SheetReport { name: name.clone(), columns: fields.len(), rows: records.len() });
        tables.push(Table { name: table_name, fields, rows: records });
    }
    if tables.is_empty() {
        return Err("The workbook holds no table worksheets".into());
    }
    let xer = XerDocument::encode_tables(&header, tables.iter().map(|t| (t, t.rows.iter().collect())), TextEncoding::Utf8)?;
    // The rebuilt text must itself be a well-formed XER before it goes anywhere.
    XerDocument::parse(xer.clone(), TextEncoding::Utf8).map_err(|e| format!("The workbook does not make a valid XER: {e}"))?;
    let report = XlsxImportReport {
        profile: if subjects { PROFILE_SUBJECTS } else { PROFILE },
        workbook_sha256: sam_domain::sha256(bytes),
        workbook_bytes: bytes.len(),
        xer_sha256: sam_domain::sha256(&xer),
        xer_bytes: xer.len(),
        header,
        sheets,
        notes: vec![
            "Cell values only: formulas are read as their last stored value and never evaluated.".into(),
            "The XER was rebuilt from the workbook (UTF-8); it is not an original source file.".into(),
        ],
    };
    Ok(XlsxImport { xer, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(rows: &[&[&str]]) -> Vec<u8> {
        let fields = ["task_id", "task_code", "task_name", "target_drtn_hr_cnt", "note"];
        let table = Table {
            name: "TASK".into(),
            fields: fields.iter().map(|f| (*f).to_owned()).collect(),
            rows: rows.iter().map(|r| r.iter().map(|v| (*v).to_owned()).collect()).collect(),
        };
        let header: Vec<String> = ["ERMHDR", "22.12", "2026-11-19", "Project", "admin", "admin", "db", "Project Management", "USD"]
.iter()
.map(|s| (*s).to_owned())
.collect();
        let calendar = Table { name: "CALENDAR".into(), fields: vec!["clndr_id".into(), "clndr_name".into()], rows: vec![vec!["1".into(), "Standard 5 Day".into()]] };
        XerDocument::encode_tables(&header, [(&calendar, calendar.rows.iter().collect()), (&table, table.rows.iter().collect())], TextEncoding::Utf8).unwrap()
    }

    #[test]
    fn xer_to_workbook_and_back_is_byte_identical() {
        let xer = sample(&[&["1", "A1000", "Excavate", "40", ""], &["2", "A1010", "Pour", "16.5", "x"]]);
        let exported = export(&xer).unwrap();
        assert_eq!(exported.report.sheets.len(), 2);
        assert_eq!(exported.report.sheets[1].rows, 2);
        let imported = to_xer(&exported.bytes).unwrap();
        assert_eq!(imported.xer, xer);
        assert_eq!(imported.report.header[1], "22.12");
    }

    #[test]
    fn values_that_excel_would_change_stay_text_and_survive() {
        let tricky = ["007", "1.50", "-0", "1e5", "12345678901234567", "0.1", "+5", " lead", "trail ", "=1+1", "@SUM(A1)", "-3", "Ünïcode"];
        let rows: Vec<Vec<&str>> = tricky.iter().map(|v| vec!["1", "A", *v, *v, ""]).collect();
        let row_refs: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
        let xer = sample(&row_refs);
        let exported = export(&xer).unwrap();
        assert!(exported.report.number_cells > 0 && exported.report.text_cells > 0);
        assert_eq!(to_xer(&exported.bytes).unwrap().xer, xer);
    }

    #[test]
    fn exact_number_accepts_only_text_that_reads_back_identically() {
        for ok in ["0", "12", "-3.5", "0.25", "123456789012345", "100"] {
            assert_eq!(number_text(exact_number(ok).unwrap()), ok);
        }
        for bad in ["", "-", "-0", "00", "007", "1.", ".5", "1.50", "1e5", "+1", "1234567890123456", "0.1234567890123456", "1,000", "NaN"] {
            assert!(exact_number(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn export_refuses_control_characters_and_oversize_cells() {
        let table = |value: &str| Table { name: "TASK".into(), fields: vec!["task_id".into()], rows: vec![vec![value.to_owned()]] };
        let header: Vec<String> = vec!["ERMHDR".into(), "22.12".into()];
        // A control character is left out and said; the rest of the text is there.
        let (bytes, _, _, left_out) = tables_to_xlsx(&header, &[table("a\u{1}b")]).unwrap();
        assert_eq!(left_out.note().unwrap(), "Control characters, which no workbook can hold, were left out. Cells: 1, the first one TASK A2.");
        assert!(to_xer(&bytes).unwrap().xer.windows(2).any(|w| w == b"ab"));
        // r19-cli: calendar data holds line breaks and the delete character; both are ordinary text in a cell.
        assert!(tables_to_xlsx(&header, &[table("a\u{7f}b\r\nc\td")]).is_ok());
        assert!(tables_to_xlsx(&header, &[table(&"x".repeat(MAX_CELL_CHARS + 1))]).is_err());
        assert!(tables_to_xlsx(&header, &[table(&"x".repeat(MAX_CELL_CHARS))]).is_ok());
        let clash = Table { name: "_sam".into(), fields: vec!["a".into()], rows: vec![] };
        assert!(tables_to_xlsx(&header, &[clash]).is_err());
    }

    #[test]
    fn subjects_workbook_names_sheets_for_subjects_and_round_trips_byte_identically() {
        let xer = sample(&[&["1", "A1000", "Excavate", "40", ""], &["2", "A1010", "Pour", "16.5", "x"]]);
        let exported = export_subjects(&xer).unwrap();
        assert_eq!(exported.report.profile, PROFILE_SUBJECTS);
        let names: Vec<&str> = exported.report.sheets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Calendars", "Activities"]);
        let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(exported.bytes.as_slice())).unwrap();
        let range = workbook.worksheet_range("Activities").unwrap();
        let titles: Vec<String> = range.rows().next().unwrap().iter().map(|d| d.to_string()).collect();
        assert_eq!(titles, ["Activity Internal ID", "Activity ID", "Activity Name", "Original Duration (h)", "note"]);
        let imported = to_xer(&exported.bytes).unwrap();
        assert_eq!(imported.xer, xer);
        assert_eq!(imported.report.profile, PROFILE_SUBJECTS);
        assert_eq!(imported.report.sheets[1].name, "Activities");
        // The tables layout of the same XER still imports to the same bytes.
        assert_eq!(to_xer(&export(&xer).unwrap().bytes).unwrap().xer, xer);
    }

    #[test]
    fn subjects_import_accepts_a_xer_field_name_for_a_title_and_refuses_an_unknown_title() {
        let xer = sample(&[&["1", "A1000", "Excavate", "40", ""]]);
        let document = XerDocument::parse(xer.clone(), TextEncoding::Utf8).unwrap();
        let rebuild = |edit: &dyn Fn(&mut Vec<Table>)| -> std::result::Result<Vec<u8>, String> {
            let mut tables: Vec<Table> = document
.tables
.iter()
.map(|t| Table { name: t.name.clone(), fields: t.fields.clone(), rows: t.rows.clone() })
.collect();
            edit(&mut tables);
            let (bytes, ..) = tables_to_xlsx_layout(&document.header, &tables, true)?;
            Ok(bytes)
        };
        // A table whose field holds a name the title table does not know is shown by that name and imports.
        let ok = rebuild(&|t| t[1].fields[4] = "udf_x".into()).unwrap();
        assert!(to_xer(&ok).is_ok());
        // A worksheet whose title row holds words that are neither a title nor a field name is refused, cell named.
        let bad = rebuild(&|t| t[1].fields[4] = "Not A Title".into()).unwrap();
        let err = to_xer(&bad).unwrap_err();
        assert!(err.contains("E1") && err.contains("Not A Title"), "{err}");
    }

    #[test]
    fn subjects_import_refuses_a_worksheet_the_map_does_not_list() {
        let xer = sample(&[&["1", "A1000", "Excavate", "40", ""]]);
        let exported = export_subjects(&xer).unwrap();
        assert_eq!(exported.report.sheets[1].name, "Activities");
        // A workbook whose worksheet the _SAM map does not list is refused.
        let mut other = Workbook::new();
        let meta = other.add_worksheet();
        meta.set_name(META_SHEET).unwrap();
        meta.write_string(0, 0, META_TITLE).unwrap();
        meta.write_string(0, 1, PROFILE_SUBJECTS).unwrap();
        for (c, v) in ["ERMHDR", "22.12"].iter().enumerate() {
            meta.write_string(1, c as u16, *v).unwrap();
        }
        meta.write_string(2, 0, "header_fields").unwrap();
        meta.write_number(2, 1, 2.0).unwrap();
        meta.write_string(3, 0, "sheet").unwrap();
        meta.write_string(3, 1, "Activities").unwrap();
        meta.write_string(3, 2, "TASK").unwrap();
        let sheet = other.add_worksheet();
        sheet.set_name("Tasks renamed").unwrap();
        sheet.write_string(0, 0, "task_id").unwrap();
        let err = to_xer(&other.save_to_buffer().unwrap()).unwrap_err();
        assert!(err.contains("disagree"), "{err}");
    }

    #[test]
    fn import_refuses_workbooks_that_are_not_sam_workbooks() {
        let mut other = Workbook::new();
        other.add_worksheet().write_string(0, 0, "task_id").unwrap();
        let plain = other.save_to_buffer().unwrap();
        assert!(to_xer(&plain).unwrap_err().contains(META_SHEET));
        assert!(to_xer(b"not a zip").is_err());
        for (header, kind) in [("ERMHDR", "XER"), ("<root/>", "XML"), ("VOLM  1", "SDEF"), ("MPX,", "MPX")] {
            let error = to_xer(header.as_bytes()).unwrap_err();
            assert!(error.contains(kind) && error.contains("XLSX"), "{error}");
        }
    }

    #[test]
    fn import_refuses_dates_booleans_and_stray_columns() {
        let exported = export(&sample(&[&["1", "A", "n", "8", ""]])).unwrap();
        // Rebuild the same workbook with an Excel date, then a boolean, in a record cell.
        let rebuild = |edit: &dyn Fn(&mut rust_xlsxwriter::Worksheet)| {
            let mut workbook = Workbook::new();
            let meta = workbook.add_worksheet();
            meta.set_name(META_SHEET).unwrap();
            meta.write_string(0, 0, META_TITLE).unwrap();
            meta.write_string(0, 1, PROFILE).unwrap();
            meta.write_string(1, 0, "ERMHDR").unwrap();
            meta.write_string(1, 1, "22.12").unwrap();
            let sheet = workbook.add_worksheet();
            sheet.set_name("TASK").unwrap();
            sheet.write_string(0, 0, "task_id").unwrap();
            sheet.write_string(0, 1, "task_name").unwrap();
            edit(sheet);
            workbook.save_to_buffer().unwrap()
        };
        assert!(to_xer(&exported.bytes).is_ok());
        let date = rebuild(&|s| {
            let format = rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd");
            s.write_datetime_with_format(1, 0, &ExcelDateTime::from_ymd(2026, 11, 19).unwrap(), &format).unwrap();
        });
        assert!(to_xer(&date).unwrap_err().contains("date or time"));
        let boolean = rebuild(&|s| {
            s.write_boolean(1, 0, true).unwrap();
        });
        assert!(to_xer(&boolean).unwrap_err().contains("TRUE/FALSE"));
        let stray = rebuild(&|s| {
            s.write_string(1, 0, "1").unwrap();
            s.write_string(1, 2, "orphan").unwrap();
        });
        assert!(to_xer(&stray).unwrap_err().contains("under no field name"));
        let blank_row_and_gap = rebuild(&|s| {
            s.write_string(1, 0, "1").unwrap();
            s.write_string(3, 1, "named").unwrap();
        });
        let xer = to_xer(&blank_row_and_gap).unwrap();
        assert_eq!(xer.report.sheets[0].rows, 2);
    }

    #[test]
    fn same_xer_gives_the_same_workbook_bytes() {
        let xer = sample(&[&["1", "A", "n", "8", ""]]);
        assert_eq!(export(&xer).unwrap().bytes, export(&xer).unwrap().bytes);
    }
}
