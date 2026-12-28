//! Worksheets of text cells: the table a window or a report shows (the Activities table's Export to Excel, the reports, the
//! analyses). The first row holds the titles; every cell is written as the text the table showed, in a column wide enough to
//! read it. A report's bars are coloured day columns.
use crate::xlsx::{Widths, worksheet_text, xlsx_error};
use rust_xlsxwriter::{Color, DocProperties, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook};

/// Most rows one export writes (Excel's own limit is 1,048,576).
pub const MAX_ROWS: usize = 1_000_000;

/// One worksheet of a workbook: its name, bold column titles and text rows.
pub struct SheetData {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// A bar of one row across the day columns; days count from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayBar {
    pub row: usize,
    pub first_day: usize,
    pub days: usize,
    /// The days of it that are done, from the left.
    pub done_days: usize,
    pub critical: bool,
    /// The baseline's first day and days, drawn as a line under the bar.
    pub baseline: Option<(usize, usize)>,
}

/// What a report's sheet has beyond text: the row of its table's titles (rows count from 0, as in `SheetData::rows`), the first
/// of its day columns and how many there are, and the bars in them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    pub title_row: Option<usize>,
    pub day_columns: Option<(usize, usize)>,
    pub bars: Vec<DayBar>,
}

/// The bars' colours: the same in the printed report and the workbook.
pub const BAR_BLUE: [u8; 3] = [47, 134, 198];
pub const BAR_RED: [u8; 3] = [192, 57, 43];
pub const BAR_DONE: [u8; 3] = [27, 58, 79];
pub const BAR_BASE: [u8; 3] = [154, 167, 177];

/// The workbook bytes: sheet `sheet`, `headers` in bold on row 1, then `rows` (a row may be shorter than the headers).
pub fn workbook(sheet: &str, headers: &[String], rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    workbook_sheets(&[SheetData { name: sheet.to_owned(), headers: headers.to_vec(), rows: rows.to_vec() }])
}

/// The same for several sheets, in order (Window Analysis writes one sheet per section).
pub fn workbook_sheets(sheets: &[SheetData]) -> Result<Vec<u8>, String> {
    write(sheets.iter().map(|sheet| (sheet, None)))
}

/// Report sheets: the same with their title rows and bars.
pub fn workbook_drawn(sheets: &[(SheetData, Drawn)]) -> Result<Vec<u8>, String> {
    write(sheets.iter().map(|(sheet, drawn)| (sheet, Some(drawn))))
}

fn write<'a>(sheets: impl Iterator<Item = (&'a SheetData, Option<&'a Drawn>)>) -> Result<Vec<u8>, String> {
    let mut book = Workbook::new();
    // A fixed creation time, so the same table gives the same bytes.
    let created = ExcelDateTime::from_ymd(2000, 1, 1).map_err(xlsx_error)?;
    book.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let bold = Format::new().set_bold();
    let wrapped = Format::new().set_text_wrap().set_align(FormatAlign::Top);
    let day_title = Format::new().set_bold().set_align(FormatAlign::Center);
    for (sheet, drawn) in sheets {
        if sheet.rows.len() > MAX_ROWS {
            return Err(format!("Export to Excel writes at most {MAX_ROWS} rows."));
        }
        let title_row = drawn.and_then(|d| d.title_row);
        let days = drawn.and_then(|d| d.day_columns);
        let is_day = |column: usize| days.is_some_and(|(first, count)| (first..first + count).contains(&column));
        let mut widths = Widths::default();
        let ws = book.add_worksheet().set_name(&sheet.name).map_err(xlsx_error)?;
        for (column, title) in sheet.headers.iter().enumerate() {
            ws.write_string_with_format(0, column as u16, worksheet_text(title), &bold).map_err(xlsx_error)?;
        }
        widths.row(&sheet.headers);
        for (i, row) in sheet.rows.iter().enumerate() {
            for (column, text) in row.iter().enumerate() {
                let (at, text) = ((i + 1) as u32, worksheet_text(text));
                if title_row == Some(i) {
                    ws.write_string_with_format(at, column as u16, text, if is_day(column) { &day_title } else { &bold }).map_err(xlsx_error)?;
                } else if Widths::too_long(&text) && row.get(column + 1).is_some_and(|next| !next.is_empty()) {
                    // The next cell would hide the end of it.
                    ws.write_string_with_format(at, column as u16, text, &wrapped).map_err(xlsx_error)?;
                } else {
                    ws.write_string(at, column as u16, text).map_err(xlsx_error)?;
                }
            }
            widths.row(row);
        }
        for (column, width) in widths.columns() {
            if !is_day(column) {
                ws.set_column_width(column as u16, width).map_err(xlsx_error)?;
            }
        }
        if let (Some(drawn), Some((first, count))) = (drawn, days) {
            for column in first..first + count {
                ws.set_column_width(column as u16, 3.0).map_err(xlsx_error)?;
            }
            for bar in &drawn.bars {
                for day in 0..count {
                    let on = (bar.first_day..bar.first_day + bar.days).contains(&day);
                    let base = bar.baseline.is_some_and(|(from, days)| (from..from + days).contains(&day));
                    if !on && !base {
                        continue;
                    }
                    let mut format = Format::new();
                    if on {
                        let fill = if day < bar.first_day + bar.done_days { BAR_DONE } else if bar.critical { BAR_RED } else { BAR_BLUE };
                        format = format.set_background_color(rgb(fill));
                    }
                    if base {
                        format = format.set_border_bottom(FormatBorder::Thick).set_border_bottom_color(rgb(BAR_BASE));
                    }
                    ws.write_blank((bar.row + 1) as u32, (first + day) as u16, &format).map_err(xlsx_error)?;
                }
            }
        }
    }
    book.save_to_buffer().map_err(xlsx_error)
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::RGB(u32::from_be_bytes([0, r, g, b]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
    use std::io::Cursor;

    #[test]
    fn the_table_reads_back_as_written() {
        let headers = vec!["Activity ID".to_owned(), "Activity Name".to_owned(), "Start".to_owned()];
        let rows = vec![
            vec!["WBS 1: Design (2 activities)".to_owned()],
            vec!["A1000".to_owned(), "Survey".to_owned(), "02-Nov-26".to_owned()],
            vec!["A1010".to_owned(), "Design".to_owned(), "09-Nov-26 A".to_owned()],
        ];
        let bytes = workbook("Activities", &headers, &rows).unwrap();
        assert_eq!(bytes, workbook("Activities", &headers, &rows).unwrap(), "the same table gives the same bytes");
        let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).unwrap();
        let range = book.worksheet_range("Activities").unwrap();
        let text = |r: u32, c: u32| match range.get_value((r, c)) {
            Some(Data::String(s)) => s.clone(),
            _ => String::new(),
        };
        assert_eq!((text(0, 0), text(0, 2)), ("Activity ID".into(), "Start".into()));
        assert_eq!(text(1, 0), "WBS 1: Design (2 activities)");
        assert_eq!((text(3, 0), text(3, 1), text(3, 2)), ("A1010".into(), "Design".into(), "09-Nov-26 A".into()));
        // A character no worksheet can hold is left out; the rest is written.
        let bytes = workbook("Activities", &headers, &[vec!["bad\u{1}".into(), "x\ty".into()]]).unwrap();
        let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).unwrap();
        assert_eq!(book.worksheet_range("Activities").unwrap().get_value((1, 0)), Some(&Data::String("bad".into())));
    }

    /// The XML of the first worksheet and of the styles.
    fn parts(bytes: Vec<u8>) -> (String, String) {
        use std::io::Read;
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut part = |name: &str| {
            let mut text = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut text).unwrap();
            text
        };
        (part("xl/worksheets/sheet1.xml"), part("xl/styles.xml"))
    }

    #[test]
    fn columns_are_as_wide_as_what_they_hold() {
        let rows = vec![
            vec!["A title over the whole table, which may run on over the empty cells beside it".to_owned()],
            vec!["A1000".to_owned(), "Fabricate and deliver structural steel".to_owned(), "x".repeat(200), "end".to_owned()],
            vec!["A1010".to_owned(), "\u{94a2}\u{7ed3}\u{6784}".to_owned()],
        ];
        let (sheet, _) = parts(workbook("Activities", &["ID".to_owned(), "Name".to_owned()], &rows).unwrap());
        let widths: Vec<f64> = sheet.split("<col ").skip(1).map(|c| c.split("width=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap()).collect();
        assert_eq!(widths.len(), 4, "{sheet}");
        assert!((7.0..12.0).contains(&widths[0]) && (39.0..44.0).contains(&widths[1]) && (59.0..63.0).contains(&widths[2]), "{widths:?}");
    }

    #[test]
    fn bars_are_coloured_day_columns() {
        let sheet = SheetData { name: "Look-ahead".into(), headers: vec!["Look-ahead".into()], rows: vec![vec!["Activity".into(), "01".into(), "02".into(), "03".into(), "04".into()], vec!["A1000".into()]] };
        let bar = DayBar { row: 1, first_day: 1, days: 2, done_days: 1, critical: true, baseline: Some((3, 1)) };
        let (sheet, styles) = parts(workbook_drawn(&[(sheet, Drawn { title_row: Some(0), day_columns: Some((1, 4)), bars: vec![bar] })]).unwrap());
        // Days 2 and 3 are the bar, day 4 the baseline; day 1 stays empty.
        for (cell, there) in [("B3", false), ("C3", true), ("D3", true), ("E3", true)] {
            assert_eq!(sheet.contains(&format!("r=\"{cell}\" s=")), there, "{cell} {sheet}");
        }
        for colour in [BAR_DONE, BAR_RED, BAR_BASE] {
            assert!(styles.contains(&format!("{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2])), "{colour:?} {styles}");
        }
    }
}
