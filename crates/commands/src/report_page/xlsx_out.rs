//! The Excel workbook of one or more [`Page`]s: one sheet per page, the table as text (bars become their dates in words,
//! the figures and meta lines come first).
use super::{Cell, Page, Row};
use sam_exchange::xlsx_table::{SheetData, workbook_sheets};

fn sheet_name(title: &str, used: &[String]) -> String {
    let mut base: String = title.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(28).collect();
    if base.trim().is_empty() {
        base = sam_lang::tr("Report").into();
    }
    let mut name = base.clone();
    let mut n = 2;
    while used.iter().any(|u| u.eq_ignore_ascii_case(&name)) {
        name = format!("{base} {n}");
        n += 1;
    }
    name
}

/// A sheet's name as Excel takes it: at most 31 letters, without the signs it refuses. A word of another language may be longer.
pub fn sheet_title(title: &str) -> String {
    let name: String = title.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect();
    name.trim().trim_matches('\'').to_owned()
}

fn cell_text(cell: &Cell) -> String {
    match cell {
        Cell::Empty => String::new(),
        Cell::Text(t) | Cell::Date(t) | Cell::Number(t) | Cell::Note(t) => t.clone(),
        Cell::Mark { text, .. } => text.clone(),
        Cell::Bar(b) => {
            if b.days == 0 {
                String::new()
            } else {
                let (from, to) = (b.first_day + 1, b.first_day + b.days);
                sam_lang::trs(if b.critical { format!("day {from} to day {to} (critical)") } else { format!("day {from} to day {to}") })
            }
        }
    }
}

/// The workbook bytes, one sheet per page.
pub fn xlsx(pages: &[Page]) -> Result<Vec<u8>, String> {
    let mut sheets: Vec<SheetData> = vec![];
    let mut used: Vec<String> = vec![];
    for page in pages {
        let name = sheet_name(&page.title, &used);
        used.push(name.clone());
        let headers: Vec<String> = page.table.columns.iter().map(|c| c.title.clone()).collect();
        let mut rows: Vec<Vec<String>> = vec![];
        rows.push(vec![page.project_line.clone()]);
        for line in &page.meta {
            rows.push(vec![line.clone()]);
        }
        for f in &page.figures {
            let mut row = vec![f.label.clone(), f.value.clone()];
            if let Some(note) = &f.note {
                row.push(note.clone());
            }
            rows.push(row);
        }
        for note in &page.notes {
            rows.push(vec![note.clone()]);
        }
        rows.push(vec![]);
        for row in &page.table.rows {
            match row {
                Row::Band { label } => rows.push(vec![label.clone()]),
                Row::Cells { cells } => rows.push(cells.iter().map(cell_text).collect()),
            }
        }
        rows.push(vec![]);
        rows.push(vec![page.footer.clone(), sam_lang::trs(format!("Printed {}", page.printed))]);
        // The table header sits above its rows: put it after the title lines by making it the first table row.
        let header_at = rows.iter().position(|r| r.is_empty()).map_or(0, |i| i + 1);
        rows.insert(header_at, headers);
        sheets.push(SheetData { name, headers: vec![page.title.clone()], rows });
    }
    workbook_sheets(&sheets)
}
