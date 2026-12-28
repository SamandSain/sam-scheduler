//! The Excel workbook of one or more [`Page`]s: one sheet per page, the figures and meta lines first, then the table as text;
//! a bar column becomes one narrow column a day, with the bars coloured as in print.
use super::{Bar, Cell, Column, Page, Row};
use sam_exchange::xlsx_table::{DayBar, Drawn, SheetData, workbook_drawn};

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

/// A bar of row `row`: its done share in whole days.
fn day_bar(row: usize, bar: &Bar) -> DayBar {
    DayBar {
        row,
        first_day: bar.first_day,
        days: bar.days,
        done_days: (bar.days as f32 * bar.done.clamp(0.0, 1.0)).round() as usize,
        critical: bar.critical,
        baseline: bar.baseline.map(|span| (span.first_day, span.days)),
    }
}

/// The workbook bytes, one sheet per page.
pub fn xlsx(pages: &[Page]) -> Result<Vec<u8>, String> {
    let mut sheets: Vec<(SheetData, Drawn)> = vec![];
    let mut used: Vec<String> = vec![];
    for page in pages {
        let name = sheet_name(&page.title, &used);
        used.push(name.clone());
        // The bar column, which is the last one, has a label for each day.
        let days = page.table.columns.last().filter(|c| !c.ticks.is_empty()).map(|c| (page.table.columns.len() - 1, c.ticks.len()));
        let titles = |c: &Column| if c.ticks.is_empty() { vec![c.title.clone()] } else { c.ticks.clone() };
        let headers: Vec<String> = page.table.columns.iter().flat_map(titles).collect();
        let mut bars: Vec<DayBar> = vec![];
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
        // The table's titles sit above its rows.
        let title_row = rows.len();
        rows.push(headers);
        for row in &page.table.rows {
            match row {
                Row::Band { label } => rows.push(vec![label.clone()]),
                Row::Cells { cells } => {
                    let mut texts: Vec<String> = cells.iter().map(cell_text).collect();
                    if let (Some(_), Some(Cell::Bar(bar))) = (days, cells.last()) {
                        texts.pop();
                        bars.push(day_bar(rows.len(), bar));
                    }
                    rows.push(texts);
                }
            }
        }
        rows.push(vec![]);
        // Each on a line of its own, where it runs on over the empty cells and widens no column.
        rows.push(vec![page.footer.clone()]);
        rows.push(vec![sam_lang::trs(format!("Printed {}", page.printed))]);
        sheets.push((SheetData { name, headers: vec![page.title.clone()], rows }, Drawn { title_row: Some(title_row), day_columns: days, bars }));
    }
    workbook_drawn(&sheets)
}
