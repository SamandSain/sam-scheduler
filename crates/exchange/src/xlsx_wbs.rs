//! SAM's WBS-only workbook profile. The native Professional layout is capture-dependent.
use crate::xlsx::{MAX_XLSX_BYTES, address, bad_text, cell_text, check_archive, xlsx_error};
use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use rust_xlsxwriter::{DocProperties, ExcelDateTime, Workbook};
use sam_domain::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use std::io::Cursor;

const SHEET: &str = "SAM WBS";
const HEADERS: [&str; 5] = [
    "Project ID",
    "WBS Code",
    "WBS Name",
    "Parent WBS Code",
    "Sibling Position",
];
pub const MAX_ROWS: usize = 5_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub code: String,
    pub name: String,
    pub parent: Option<String>,
    pub position: usize,
}

pub fn nodes(doc: &ProjectDocument) -> Vec<Node> {
    let positions = sam_domain::wbs::sibling_positions(&doc.input.wbs);
    doc.input
.wbs
.iter()
.map(|wbs| Node {
            code: wbs.id.clone(),
            name: doc.wbs_names.get(&wbs.id).unwrap_or(&wbs.id).clone(),
            parent: wbs.parent.clone(),
            position: positions[wbs.id.as_str()],
        })
.collect()
}

pub fn export(doc: &ProjectDocument) -> Result<Vec<u8>, String> {
    let rows = nodes(doc);
    if rows.len() > MAX_ROWS {
        return Err(format!(
            "A WBS workbook supports at most {MAX_ROWS} WBS rows."
));
    }
    let mut workbook = Workbook::new();
    let created = ExcelDateTime::from_ymd(2000, 1, 1).map_err(xlsx_error)?;
    workbook.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let sheet = workbook
.add_worksheet()
.set_name(SHEET)
.map_err(xlsx_error)?;
    for (column, header) in HEADERS.into_iter().enumerate() {
        sheet
.write_string(0, column as u16, header)
.map_err(xlsx_error)?;
    }
    for (i, node) in rows.iter().enumerate() {
        let row = (i + 1) as u32;
        for (column, value) in [
            doc.input.project.id.as_str(),
            &node.code,
            &node.name,
            node.parent.as_deref().unwrap_or(""),
        ]
.into_iter()
.enumerate()
        {
            if bad_text(value) {
                return Err(format!(
                    "{SHEET}!{} contains a control character.",
                    address(row as usize, column)
));
            }
            sheet
.write_string(row, column as u16, value)
.map_err(xlsx_error)?;
        }
        sheet
.write_number(row, 4, node.position as f64)
.map_err(xlsx_error)?;
    }
    workbook.save_to_buffer().map_err(xlsx_error)
}

pub fn read(bytes: &[u8], project: &str) -> Result<Vec<(usize, Node)>, String> {
    if bytes.len() > MAX_XLSX_BYTES {
        return Err("WBS workbook exceeds the XLSX byte limit.".into());
    }
    check_archive(bytes)?;
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).map_err(xlsx_error)?;
    if workbook.sheet_names() != [SHEET] {
        return Err(
            "Choose a WBS-only workbook exported by SAM. Expected a single SAM WBS worksheet."
.into(),
);
    }
    let formulas = workbook.worksheet_formula(SHEET).map_err(xlsx_error)?;
    if let Some((row, column, _)) = formulas
.used_cells()
.find(|(_, _, formula)| !formula.is_empty())
    {
        let (top, left) = formulas.start().unwrap_or_default();
        return Err(format!(
            "{SHEET}!{} must contain a value rather than a formula.",
            address(row + top as usize, column + left as usize)
));
    }
    let rows = workbook.worksheet_range(SHEET).map_err(xlsx_error)?;
    if rows.start() != Some((0, 0)) || rows.width() != HEADERS.len() || rows.height() > MAX_ROWS + 1
    {
        return Err(format!(
            "{SHEET} needs five columns and at most {MAX_ROWS} data rows."
));
    }
    let mut output = Vec::new();
    for (row, cells) in rows.rows().enumerate() {
        if row == 0 {
            for (column, header) in HEADERS.into_iter().enumerate() {
                if cells[column] != Data::String(header.into()) {
                    return Err(format!("{SHEET}!{} must be {header}.", address(0, column)));
                }
            }
            continue;
        }
        if cells.iter().all(|cell| *cell == Data::Empty) {
            continue;
        }
        let text = |col: usize| cell_text(&cells[col], SHEET, row, col);
        let identity = |col: usize, optional: bool| match &cells[col] {
            Data::String(_) => text(col),
            Data::Empty if optional => Ok(String::new()),
            _ => Err(format!(
                "{SHEET}!{} must be text to preserve the exact code.",
                address(row, col)
)),
        };
        if identity(0, false)? != project {
            return Err(format!(
                "{SHEET}!A{} must contain project ID {project}.",
                row + 1
));
        }
        let code = identity(1, false)?;
        let name = identity(2, false)?;
        if code.trim().is_empty() || name.trim().is_empty() {
            return Err(format!(
                "{SHEET}!B{} and C{} require a WBS code and name.",
                row + 1,
                row + 1
));
        }
        let parent = identity(3, true)?;
        let position: usize = text(4)?.parse().map_err(|_| {
            format!(
                "{SHEET}!E{} requires a zero-based sibling position.",
                row + 1
)
        })?;
        output.push((
            row + 1,
            Node {
                code,
                name,
                parent: (!parent.is_empty()).then_some(parent),
                position,
            },
));
    }
    if output.is_empty() {
        return Err("The WBS worksheet contains no data rows.".into());
    }
    Ok(output)
}
