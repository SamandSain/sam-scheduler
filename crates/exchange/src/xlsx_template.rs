//! XLSX exchange, part 3: templates (EXCHANGE-007, SAM's own specification; the project documentation).
//!
//! A template is a small JSON file that says which worksheets a workbook has, which XER table each one
//! shows, and which columns, in which order, under which titles. Export by template writes only those
//! worksheets and columns; import by template reads a workbook (written by SAM, or typed by hand to the
//! template) back through the same template into a UTF-8 XER, which then goes through the ordinary XER
//! import. A template is SAM's own idea: it is not a template file, and no parity is claimed.
use crate::xlsx::{
    META_SHEET, META_TITLE, MAX_CELL_CHARS, MAX_COLUMNS, MAX_DATA_ROWS, MAX_SHEETS, PROFILE_TEMPLATE, SheetReport, XlsxExport, XlsxExportReport,
    LeftOut, Widths, XlsxImport, XlsxImportReport, address, bad_text, cell_text, check_archive, exact_number, xlsx_error,
};
use crate::{Table, TextEncoding, XerDocument};
use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use rust_xlsxwriter::{DocProperties, ExcelDateTime, Workbook};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Cursor;

type Result<T> = std::result::Result<T, String>;

/// Largest template file read.
pub const MAX_TEMPLATE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// The XER field this column holds.
    pub field: String,
    /// The text over the column; default is SAM's subjects title for the field, else the field name.
    #[serde(default)]
    pub title: Option<String>,
    /// Import refuses a worksheet that has no such column.
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    /// The XER table this worksheet shows.
    pub table: String,
    /// The worksheet name; default is the table's subject name, else the table name.
    #[serde(default)]
    pub sheet: Option<String>,
    pub columns: Vec<Column>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub profile: String,
    pub name: String,
    /// The XER header line (`ERMHDR`, version,...) used when a workbook has no `_SAM` sheet.
    #[serde(default)]
    pub header: Vec<String>,
    pub sheets: Vec<Sheet>,
}

impl Sheet {
    pub fn sheet_name(&self) -> &str {
        self.sheet.as_deref().or_else(|| crate::xlsx_subjects::subject(&self.table)).unwrap_or(&self.table)
    }
}
impl Column {
    pub fn shown(&self, table: &str) -> String {
        self.title.clone().or_else(|| crate::xlsx_subjects::title(table, &self.field).map(str::to_owned)).unwrap_or_else(|| self.field.clone())
    }
}

fn bad_sheet_name(name: &str) -> bool {
    name.is_empty() || name.chars().count() > 31 || name.chars().any(|c| "[]:*?/\\".contains(c) || c.is_control()) || name.starts_with('\'') || name.ends_with('\'')
}

impl Template {
    /// Read and check a template file's bytes.
    pub fn parse(bytes: &[u8]) -> Result<Template> {
        if bytes.len() > MAX_TEMPLATE_BYTES {
            return Err(format!("A template file is at most {} KiB", MAX_TEMPLATE_BYTES / 1024));
        }
        let template: Template = sam_domain::strict_json::parse(bytes).map_err(|e| format!("Template: {e}"))?;
        template.check()?;
        Ok(template)
    }

    /// Every rule a template must meet before it is used in either direction.
    pub fn check(&self) -> Result<()> {
        if self.profile != PROFILE_TEMPLATE {
            return Err(format!("Template profile must be \"{PROFILE_TEMPLATE}\""));
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 120 || bad_text(&self.name) {
            return Err("Template name must be 1 to 120 characters without control characters".into());
        }
        if !self.header.is_empty() && (self.header[0] != "ERMHDR" || self.header.len() < 2 || self.header[1].is_empty() || self.header.iter().any(|v| bad_text(v))) {
            return Err("Template header must start with ERMHDR and a version, without control characters".into());
        }
        if self.sheets.is_empty() || self.sheets.len() + 1 > MAX_SHEETS {
            return Err(format!("A template lists 1 to {} worksheets", MAX_SHEETS - 1));
        }
        let mut names = BTreeSet::from([META_SHEET.to_ascii_lowercase()]);
        let mut tables = BTreeSet::new();
        for sheet in &self.sheets {
            let name = sheet.sheet_name();
            if sheet.table.is_empty() || sheet.table.chars().any(char::is_whitespace) || bad_text(&sheet.table) {
                return Err(format!("Template table \"{}\" is not an XER table name (no spaces)", sheet.table));
            }
            if bad_sheet_name(name) {
                return Err(format!("Template worksheet name \"{name}\" is not usable (1 to 31 characters, none of [ ] : * ? / \\)"));
            }
            if !names.insert(name.to_ascii_lowercase()) {
                return Err(format!("Template worksheet name {name} is used twice (or is {META_SHEET}), compared without regard to case"));
            }
            if !tables.insert(sheet.table.as_str()) {
                return Err(format!("Template lists table {} twice", sheet.table));
            }
            if sheet.columns.is_empty() || sheet.columns.len() > MAX_COLUMNS {
                return Err(format!("Template worksheet {name} lists 1 to {MAX_COLUMNS} columns"));
            }
            let mut fields = BTreeSet::new();
            let mut shown = BTreeSet::new();
            for column in &sheet.columns {
                if column.field.is_empty() || column.field.chars().any(char::is_whitespace) || bad_text(&column.field) {
                    return Err(format!("Template worksheet {name}: \"{}\" is not an XER field name (no spaces)", column.field));
                }
                if !fields.insert(column.field.as_str()) {
                    return Err(format!("Template worksheet {name} lists field {} twice", column.field));
                }
                let title = column.shown(&sheet.table);
                if title.is_empty() || bad_text(&title) || title.chars().count() > 255 {
                    return Err(format!("Template worksheet {name}: the title of {} must be 1 to 255 characters", column.field));
                }
                if !shown.insert(title) {
                    return Err(format!("Template worksheet {name}: two columns would show the same title"));
                }
            }
            // A title must not be a different column's XER field name, so the way back is never ambiguous.
            for column in &sheet.columns {
                let title = column.shown(&sheet.table);
                if title != column.field && fields.contains(title.as_str()) {
                    return Err(format!("Template worksheet {name}: the title \"{title}\" is another column's XER field name"));
                }
            }
        }
        Ok(())
    }
}

/// SAM's own ready templates: the name and the JSON text. Each is parsed and checked like a user file.
pub const BUILTIN: &[(&str, &str)] = &[
    (
        "activity-list",
        r#"{"profile":"sam-xlsx-template-v1","name":"Activity list","sheets":[{"table":"TASK","columns":[
{"field":"task_id","required":true},{"field":"proj_id","required":true},{"field":"wbs_id","required":true},{"field":"task_code","required":true},
{"field":"task_name"},{"field":"task_type"},{"field":"clndr_id"},{"field":"target_drtn_hr_cnt"},{"field":"remain_drtn_hr_cnt"},
{"field":"target_start_date"},{"field":"target_end_date"},{"field":"status_code"}]}]}"#,
),
    (
        "relationships",
        r#"{"profile":"sam-xlsx-template-v1","name":"Relationships","sheets":[{"table":"TASKPRED","columns":[
{"field":"task_pred_id","required":true},{"field":"task_id","required":true},{"field":"pred_task_id","required":true},{"field":"proj_id","required":true},
{"field":"pred_proj_id","required":true},{"field":"pred_type"},{"field":"lag_hr_cnt"}]}]}"#,
),
    (
        "resources",
        r#"{"profile":"sam-xlsx-template-v1","name":"Resources","sheets":[{"table":"RSRC","columns":[
{"field":"rsrc_id","required":true},{"field":"rsrc_name"},{"field":"rsrc_short_name"},{"field":"rsrc_type"},{"field":"email_addr"},{"field":"employee_code"}]}]}"#,
),
];

/// A built-in template by name.
pub fn builtin(name: &str) -> Result<Template> {
    let (_, text) = BUILTIN.iter().find(|(n, _)| *n == name).ok_or_else(|| {
        format!("No built-in template named \"{name}\"; they are: {}", BUILTIN.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", "))
    })?;
    Template::parse(text.as_bytes())
}

/// XER bytes to a workbook shaped by the template. A table the XER lacks is skipped and a field the table lacks
/// is written as an empty column, each named in the report's notes.
pub fn export(xer: &[u8], template: &Template) -> Result<XlsxExport> {
    template.check()?;
    let (document, encoding) = match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(document) => (document, "utf8"),
        // A file with a UTF-8 byte order mark is UTF-8: its own error is told, not a Windows-1252 complaint about the mark.
        Err(first) if xer.starts_with(&[0xef, 0xbb, 0xbf]) => return Err(first),
        Err(_) => (XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252)?, "windows1252"),
    };
    // The release stamp is checked against the same table every import uses.
    crate::project_import::known_version(&document.header[1])?;
    let mut notes = vec![format!(
        "Written from the SAM template \"{}\"; a template is SAM's own, not a source template file, and no compatibility claim is claimed.",
        template.name
)];
    if encoding == "windows1252" {
        notes.push("The XER was Windows-1252; the workbook holds Unicode text.".into());
    }
    let mut counts = [0usize; 3];
    let mut workbook = Workbook::new();
    let created = ExcelDateTime::from_ymd(2000, 1, 1).map_err(xlsx_error)?;
    workbook.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let used: Vec<(&Sheet, &Table)> = template
.sheets
.iter()
.filter_map(|s| match document.tables.iter().find(|t| t.name == s.table) {
            Some(t) => Some((s, t)),
            None => {
                notes.push(format!("The XER has no table {}; worksheet {} was not written.", s.table, s.sheet_name()));
                None
            }
        })
.collect();
    if used.is_empty() {
        return Err("None of the template's tables is in the XER; there is nothing to write".into());
    }
    let meta = workbook.add_worksheet();
    meta.set_name(META_SHEET).map_err(xlsx_error)?;
    meta.write_string(0, 0, META_TITLE).map_err(xlsx_error)?;
    meta.write_string(0, 1, PROFILE_TEMPLATE).map_err(xlsx_error)?;
    if document.header.len() > MAX_COLUMNS {
        return Err("The XER header line has too many fields".into());
    }
    for (c, value) in document.header.iter().enumerate() {
        if bad_text(value) {
            return Err(format!("XER header field {} holds a control character", c + 1));
        }
        if !value.is_empty() {
            meta.write_string(1, c as u16, value).map_err(xlsx_error)?;
        }
    }
    meta.write_string(2, 0, "header_fields").map_err(xlsx_error)?;
    meta.write_number(2, 1, document.header.len() as f64).map_err(xlsx_error)?;
    meta.write_string(3, 0, "template").map_err(xlsx_error)?;
    meta.write_string(3, 1, &template.name).map_err(xlsx_error)?;
    for (i, (sheet, table)) in used.iter().enumerate() {
        meta.write_string(4 + i as u32, 0, "sheet").map_err(xlsx_error)?;
        meta.write_string(4 + i as u32, 1, sheet.sheet_name()).map_err(xlsx_error)?;
        meta.write_string(4 + i as u32, 2, &table.name).map_err(xlsx_error)?;
    }
    let mut sheets = Vec::new();
    let mut left_out = LeftOut::default();
    for (sheet, table) in used {
        if table.rows.len() > MAX_DATA_ROWS {
            return Err(format!("Table {} has more than {MAX_DATA_ROWS} records", table.name));
        }
        let ws = workbook.add_worksheet();
        ws.set_name(sheet.sheet_name()).map_err(|e| format!("Worksheet {} cannot be named: {e}", sheet.sheet_name()))?;
        // Position of each template column in the table (None: the table has no such field).
        let positions: Vec<Option<usize>> = sheet.columns.iter().map(|c| table.fields.iter().position(|f| *f == c.field)).collect();
        for (c, (column, pos)) in sheet.columns.iter().zip(&positions).enumerate() {
            if pos.is_none() {
                notes.push(format!("Table {} has no field {}; its column in worksheet {} is empty.", table.name, column.field, sheet.sheet_name()));
            }
            ws.write_string(0, c as u16, column.shown(&table.name)).map_err(xlsx_error)?;
        }
        let mut widths = Widths::default();
        widths.row(&sheet.columns.iter().map(|c| c.shown(&table.name)).collect::<Vec<_>>());
        for (r, row) in table.rows.iter().enumerate() {
            widths.row(&positions.iter().map(|pos| pos.and_then(|p| row.get(p)).map_or("", String::as_str)).collect::<Vec<_>>());
            for (c, pos) in positions.iter().enumerate() {
                let value = pos.and_then(|p| row.get(p)).map_or("", String::as_str);
                if value.is_empty() {
                    counts[2] += 1;
                    continue;
                }
                let at = address(r + 1, c);
                let value = left_out.text(&table.name, &at, value);
                if value.chars().count() > MAX_CELL_CHARS {
                    return Err(format!("Table {} cell {at}: more than {MAX_CELL_CHARS} characters cannot be held in a worksheet cell", table.name));
                }
                if let Some(number) = exact_number(&value) {
                    ws.write_number(r as u32 + 1, c as u16, number).map_err(xlsx_error)?;
                    counts[0] += 1;
                } else {
                    ws.write_string(r as u32 + 1, c as u16, value).map_err(xlsx_error)?;
                    counts[1] += 1;
                }
            }
        }
        for (column, width) in widths.columns() {
            ws.set_column_width(column as u16, width).map_err(xlsx_error)?;
        }
        sheets.push(SheetReport { name: sheet.sheet_name().to_owned(), columns: sheet.columns.len(), rows: table.rows.len() });
    }
    notes.extend(left_out.note());
    let bytes = workbook.save_to_buffer().map_err(xlsx_error)?;
    let report = XlsxExportReport {
        profile: PROFILE_TEMPLATE,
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

/// A workbook read through the template back to XER bytes (UTF-8). The workbook's `_SAM` sheet, when it has one,
/// supplies the XER header; otherwise the template's `header` does. Nothing is written anywhere.
pub fn to_xer(bytes: &[u8], template: &Template) -> Result<XlsxImport> {
    template.check()?;
    check_archive(bytes)?;
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).map_err(|e| format!("Not a readable XLSX workbook: {e}"))?;
    let names = workbook.sheet_names();
    if names.len() > MAX_SHEETS {
        return Err(format!("The workbook has more than {MAX_SHEETS} worksheets"));
    }
    let mut header: Vec<String> = template.header.clone();
    let mut notes = vec![
        "Cell values only: formulas are read as their last stored value and never evaluated.".to_owned(),
        format!("Read through the SAM template \"{}\"; the XER was rebuilt from the workbook (UTF-8), not an original source file.", template.name),
    ];
    let mut data_sheets: Vec<&String> = names.iter().collect();
    if let Some(at) = names.iter().position(|n| n == META_SHEET) {
        if at != 0 {
            return Err(format!("{META_SHEET} must be the first worksheet when the workbook has one"));
        }
        data_sheets.remove(0);
        let meta = workbook.worksheet_range(META_SHEET).map_err(xlsx_error)?;
        if meta.start() != Some((0, 0)) {
            return Err(format!("{META_SHEET} must start at A1"));
        }
        let rows: Vec<&[Data]> = meta.rows().collect();
        let first = |row: usize, column: usize| -> Result<String> {
            rows.get(row).and_then(|r| r.get(column)).map_or(Ok(String::new()), |d| cell_text(d, META_SHEET, row, column))
        };
        if first(0, 0)? != META_TITLE || first(0, 1)? != PROFILE_TEMPLATE {
            return Err(format!("{META_SHEET} A1:B1 must read \"{META_TITLE}\" and \"{PROFILE_TEMPLATE}\""));
        }
        let width = rows.get(1).map_or(0, |r| r.len());
        let mut found: Vec<String> = (0..width).map(|c| first(1, c)).collect::<Result<_>>()?;
        if first(2, 0)? == "header_fields" {
            let count: usize = first(2, 1)?.parse().map_err(|_| format!("{META_SHEET} B3 must be the number of header fields"))?;
            if found.iter().skip(count).any(|v| !v.is_empty()) {
                return Err(format!("{META_SHEET} row 2 holds values beyond the {count} header fields"));
            }
            found.resize(count, String::new());
        } else {
            while found.last().is_some_and(String::is_empty) {
                found.pop();
            }
        }
        if found.first().map(String::as_str) != Some("ERMHDR") || found.len() < 2 || found[1].is_empty() {
            return Err(format!("{META_SHEET} row 2 must be the XER header line starting with ERMHDR and a version"));
        }
        header = found;
    } else {
        notes.push("The workbook has no _SAM sheet; the XER header line is the template's.".into());
    }
    if header.is_empty() {
        return Err("The workbook has no _SAM sheet and the template has no \"header\" line, so there is no XER header to write".into());
    }

    let mut tables = Vec::new();
    let mut sheets = Vec::new();
    for name in data_sheets {
        let spec = template
.sheets
.iter()
.find(|s| s.sheet_name() == name)
.ok_or_else(|| format!("Worksheet {name} is not one the template \"{}\" lists", template.name))?;
        let range = workbook.worksheet_range(name).map_err(xlsx_error)?;
        if range.start() != Some((0, 0)) {
            return Err(format!("Worksheet {name} must start at A1 with its column titles (it is empty or starts lower)"));
        }
        let mut rows = range.rows();
        let head = rows.next().ok_or_else(|| format!("Worksheet {name} has no header row"))?;
        let mut cells: Vec<String> = head.iter().enumerate().map(|(c, d)| cell_text(d, name, 0, c)).collect::<Result<_>>()?;
        while cells.last().is_some_and(String::is_empty) {
            cells.pop();
        }
        if cells.is_empty() {
            return Err(format!("Worksheet {name} has no column titles in row 1"));
        }
        let mut fields: Vec<String> = Vec::with_capacity(cells.len());
        for (c, cell) in cells.iter().enumerate() {
            let column = spec
.columns
.iter()
.find(|col| col.shown(&spec.table) == *cell)
.or_else(|| spec.columns.iter().find(|col| col.field == *cell))
.ok_or_else(|| {
                    format!(
                        "Worksheet {name} cell {}: \"{cell}\" is neither a column title nor an XER field name of the template's {}",
                        address(0, c),
                        spec.table
)
                })?;
            if fields.contains(&column.field) {
                return Err(format!("Worksheet {name} cell {}: column {} appears twice", address(0, c), column.field));
            }
            fields.push(column.field.clone());
        }
        if let Some(missing) = spec.columns.iter().find(|col| col.required && !fields.contains(&col.field)) {
            return Err(format!("Worksheet {name} has no column for {}, which the template requires", missing.field));
        }
        let mut records: Vec<Vec<String>> = Vec::new();
        for (index, row) in rows.enumerate() {
            let r = index + 1;
            let mut values: Vec<String> = row.iter().enumerate().map(|(c, d)| cell_text(d, name, r, c)).collect::<Result<_>>()?;
            if let Some(extra) = values.iter().enumerate().skip(fields.len()).find(|(_, v)| !v.is_empty()) {
                return Err(format!("Worksheet {name} cell {}: a value under no column title", address(r, extra.0)));
            }
            values.resize(fields.len(), String::new());
            if values.iter().all(String::is_empty) {
                continue;
            }
            if let Some(required) = spec.columns.iter().find(|col| {
                col.required && fields.iter().position(|f| *f == col.field).is_some_and(|p| values[p].is_empty())
            }) {
                let p = fields.iter().position(|f| *f == required.field).unwrap_or(0);
                return Err(format!("Worksheet {name} cell {}: {} is required by the template and is empty", address(r, p), required.field));
            }
            records.push(values);
        }
        sheets.push(SheetReport { name: name.clone(), columns: fields.len(), rows: records.len() });
        tables.push(Table { name: spec.table.clone(), fields, rows: records });
    }
    if tables.is_empty() {
        return Err("The workbook holds no worksheets the template lists".into());
    }
    for spec in &template.sheets {
        if !tables.iter().any(|t| t.name == spec.table) {
            notes.push(format!("The workbook has no worksheet {}; table {} is not in the XER.", spec.sheet_name(), spec.table));
        }
    }
    let xer = XerDocument::encode_tables(&header, tables.iter().map(|t| (t, t.rows.iter().collect())), TextEncoding::Utf8)?;
    XerDocument::parse(xer.clone(), TextEncoding::Utf8).map_err(|e| format!("The workbook does not make a valid XER: {e}"))?;
    let report = XlsxImportReport {
        profile: PROFILE_TEMPLATE,
        workbook_sha256: sam_domain::sha256(bytes),
        workbook_bytes: bytes.len(),
        xer_sha256: sam_domain::sha256(&xer),
        xer_bytes: xer.len(),
        header,
        sheets,
        notes,
    };
    Ok(XlsxImport { xer, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xer() -> Vec<u8> {
        let task = Table {
            name: "TASK".into(),
            fields: ["task_id", "proj_id", "wbs_id", "task_code", "task_name", "target_drtn_hr_cnt", "note"].iter().map(|s| (*s).to_owned()).collect(),
            rows: vec![
                ["1", "1", "1", "A1000", "Excavate", "40", "x"].iter().map(|s| (*s).to_owned()).collect(),
                ["2", "1", "1", "A1010", "Pour", "16.5", ""].iter().map(|s| (*s).to_owned()).collect(),
            ],
        };
        let calendar = Table { name: "CALENDAR".into(), fields: vec!["clndr_id".into(), "clndr_name".into()], rows: vec![vec!["1".into(), "Std".into()]] };
        let header: Vec<String> = ["ERMHDR", "22.12", "2026-11-19", "Project", "admin", "admin", "db", "Project Management", "USD"].iter().map(|s| (*s).to_owned()).collect();
        XerDocument::encode_tables(&header, [(&calendar, calendar.rows.iter().collect()), (&task, task.rows.iter().collect())], TextEncoding::Utf8).unwrap()
    }

    fn template(json: &str) -> Template {
        Template::parse(json.as_bytes()).unwrap()
    }

    const SMALL: &str = r#"{"profile":"sam-xlsx-template-v1","name":"t","sheets":[
        {"table":"TASK","sheet":"Plan","columns":[{"field":"task_code","title":"Code","required":true},{"field":"task_id"},{"field":"proj_id"},{"field":"wbs_id"},{"field":"task_name","title":"Name"}]}]}"#;

    #[test]
    fn built_in_templates_are_valid() {
        for (name, _) in BUILTIN {
            builtin(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        assert!(builtin("nope").unwrap_err().contains("activity-list"));
    }

    #[test]
    fn export_writes_only_template_sheets_and_columns_in_template_order() {
        let t = template(SMALL);
        let out = export(&xer(), &t).unwrap();
        assert_eq!(out.report.profile, PROFILE_TEMPLATE);
        assert_eq!(out.report.sheets.len(), 1);
        assert_eq!((out.report.sheets[0].name.as_str(), out.report.sheets[0].columns, out.report.sheets[0].rows), ("Plan", 5, 2));
        let mut wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(out.bytes.as_slice())).unwrap();
        let head: Vec<String> = wb.worksheet_range("Plan").unwrap().rows().next().unwrap().iter().map(|d| d.to_string()).collect();
        assert_eq!(head, ["Code", "Activity Internal ID", "Project Internal ID", "WBS Internal ID", "Name"]);
        assert_eq!(export(&xer(), &t).unwrap().bytes, out.bytes, "same input, same bytes");
    }

    #[test]
    fn import_by_template_rebuilds_the_chosen_columns_and_refuses_the_generic_reader() {
        let t = template(SMALL);
        let out = export(&xer(), &t).unwrap();
        let back = to_xer(&out.bytes, &t).unwrap();
        let doc = XerDocument::parse(back.xer.clone(), TextEncoding::Utf8).unwrap();
        assert_eq!(doc.tables.len(), 1);
        assert_eq!(doc.tables[0].fields, ["task_code", "task_id", "proj_id", "wbs_id", "task_name"]);
        assert_eq!(doc.tables[0].rows[1], ["A1010", "2", "1", "1", "Pour"]);
        assert_eq!(back.report.header[1], "22.12");
        assert!(crate::xlsx::to_xer(&out.bytes).unwrap_err().contains("template"));
    }

    #[test]
    fn hand_typed_workbook_needs_a_template_header_and_required_columns() {
        let t = template(SMALL);
        let build = |titles: &[&str], row: &[&str]| {
            let mut wb = Workbook::new();
            let ws = wb.add_worksheet();
            ws.set_name("Plan").unwrap();
            for (c, v) in titles.iter().enumerate() {
                ws.write_string(0, c as u16, *v).unwrap();
            }
            for (c, v) in row.iter().enumerate() {
                if !v.is_empty() {
                    ws.write_string(1, c as u16, *v).unwrap();
                }
            }
            wb.save_to_buffer().unwrap()
        };
        let book = build(&["Code", "task_id", "Name"], &["A1", "7", "Dig"]);
        // No _SAM sheet and no template header: nothing to write the XER header from.
        assert!(to_xer(&book, &t).unwrap_err().contains("header"));
        let mut with_header = t.clone();
        with_header.header = vec!["ERMHDR".into(), "22.12".into()];
        let ok = to_xer(&book, &with_header).unwrap();
        assert_eq!(ok.report.sheets[0].columns, 3);
        // A column title the template does not know is refused with the cell named.
        let err = to_xer(&build(&["Code", "Bogus"], &["A1", "x"]), &with_header).unwrap_err();
        assert!(err.contains("B1") && err.contains("Bogus"), "{err}");
        // A required column missing, and a required cell empty.
        assert!(to_xer(&build(&["Name"], &["Dig"]), &with_header).unwrap_err().contains("requires"));
        let err = to_xer(&build(&["Code", "Name"], &["", "Dig"]), &with_header).unwrap_err();
        assert!(err.contains("A2") && err.contains("required"), "{err}");
        // A worksheet the template does not list is refused.
        let mut wb = Workbook::new();
        wb.add_worksheet().set_name("Other").unwrap();
        assert!(to_xer(&wb.save_to_buffer().unwrap(), &with_header).unwrap_err().contains("not one the template"));
    }

    #[test]
    fn template_rules_refuse_bad_templates() {
        let bad = |json: &str| Template::parse(json.as_bytes()).unwrap_err();
        let sheet = |extra: &str| format!(r#"{{"profile":"sam-xlsx-template-v1","name":"t","sheets":[{extra}]}}"#);
        assert!(bad(r#"{"profile":"other","name":"t","sheets":[]}"#).contains("profile"));
        assert!(bad(&sheet("")).contains("worksheets"));
        assert!(bad(&sheet(r#"{"table":"TASK","columns":[{"field":"task_id"},{"field":"task_id"}]}"#)).contains("twice"));
        assert!(bad(&sheet(r#"{"table":"TASK","columns":[{"field":"a","title":"x"},{"field":"b","title":"x"}]}"#)).contains("same title"));
        assert!(bad(&sheet(r#"{"table":"TASK","columns":[{"field":"a","title":"b"},{"field":"b","title":"Q"}]}"#)).contains("another column's"));
        assert!(bad(&sheet(r#"{"table":"TASK","sheet":"_sam","columns":[{"field":"a"}]}"#)).contains("twice"));
        assert!(bad(&sheet(r#"{"table":"TASK","sheet":"a/b","columns":[{"field":"a"}]}"#)).contains("not usable"));
        assert!(bad(&sheet(r#"{"table":"TASK","columns":[{"field":"a"}]},{"table":"TASK","sheet":"Z","columns":[{"field":"a"}]}"#)).contains("table TASK twice"));
        assert!(bad(&sheet(r#"{"table":"TASK","columns":[{"field":"a"}],"surprise":1}"#)).contains("Template"));
    }

    #[test]
    fn export_names_skipped_tables_and_missing_fields() {
        let t = template(
            r#"{"profile":"sam-xlsx-template-v1","name":"t","sheets":[
            {"table":"TASK","columns":[{"field":"task_id"},{"field":"no_such_field"}]},{"table":"RSRC","columns":[{"field":"rsrc_id"}]}]}"#,
);
        let out = export(&xer(), &t).unwrap();
        assert_eq!(out.report.sheets.len(), 1);
        assert!(out.report.notes.iter().any(|n| n.contains("no table RSRC")));
        assert!(out.report.notes.iter().any(|n| n.contains("no field no_such_field")));
    }
}
