//! One worksheet of text cells: the table a window shows, for the standard Export to Excel (the Activities table's right-click
use crate::xlsx::{address, bad_text, xlsx_error};
use rust_xlsxwriter::{DocProperties, ExcelDateTime, Format, Workbook};

/// Most rows one export writes (Excel's own limit is 1,048,576).
pub const MAX_ROWS: usize = 1_000_000;

/// One worksheet of a workbook: its name, bold column titles and text rows.
pub struct SheetData {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The workbook bytes: sheet `sheet`, `headers` in bold on row 1, then `rows` (a row may be shorter than the headers).
pub fn workbook(sheet: &str, headers: &[String], rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    workbook_sheets(&[SheetData { name: sheet.to_owned(), headers: headers.to_vec(), rows: rows.to_vec() }])
}

/// The same for several sheets, in order (Window Analysis writes one sheet per section).
pub fn workbook_sheets(sheets: &[SheetData]) -> Result<Vec<u8>, String> {
    let mut book = Workbook::new();
    // A fixed creation time, so the same table gives the same bytes.
    let created = ExcelDateTime::from_ymd(2000, 1, 1).map_err(xlsx_error)?;
    book.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let bold = Format::new().set_bold();
    for sheet in sheets {
        if sheet.rows.len() > MAX_ROWS {
            return Err(format!("Export to Excel writes at most {MAX_ROWS} rows."));
        }
        let ws = book.add_worksheet().set_name(&sheet.name).map_err(xlsx_error)?;
        for (column, title) in sheet.headers.iter().enumerate() {
            ws.write_string_with_format(0, column as u16, title, &bold).map_err(xlsx_error)?;
        }
        for (i, row) in sheet.rows.iter().enumerate() {
            for (column, text) in row.iter().enumerate() {
                if bad_text(text) {
                    return Err(format!("{}!{} contains a control character.", sheet.name, address(i + 1, column)));
                }
                ws.write_string((i + 1) as u32, column as u16, text).map_err(xlsx_error)?;
            }
        }
    }
    book.save_to_buffer().map_err(xlsx_error)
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
        assert!(workbook("Activities", &headers, &[vec!["bad\u{1}".into()]]).unwrap_err().contains("control character"));
    }
}
