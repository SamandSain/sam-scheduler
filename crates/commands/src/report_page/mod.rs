//! The report page writer: one printed look for every report SAM prints (Schedule Health, the six Schedule Reports,
//! Changes since the last submission, Time Impact Analysis). A [`Page`] holds the title block, an optional figures row,
//! a table and the footer; [`lay_out`] turns it into plain [`PageMarks`] that the PDF ([`pdf`]) and the desktop's Print
//! Preview draw the same way; [`html`] and [`xlsx`] give the other outputs. The marks are in points, y downwards.
mod html_out;
mod layout;
mod pdf_out;
mod text;
mod unicode_text;
mod xlsx_out;

pub use html_out::{html, html_document};
pub use layout::lay_out;
pub use pdf_out::{pdf, take_missing_letters_note, PdfInk};
pub use text::{fit_text, is_winansi_text, text_width, winansi};
pub use unicode_text::{arabic_font, find_script_font_with};
pub use xlsx_out::{sheet_title, xlsx};

use serde::{Deserialize, Serialize};

/// The rows of an Excel sheet or a table, each cell that is a date as files hold it in the reader's calendar (`sam_lang::stored`).
pub(crate) fn dated_cells(mut rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    if sam_lang::persian_days() {
        for cell in rows.iter_mut().flatten() {
            if let std::borrow::Cow::Owned(day) = sam_lang::stored(cell) {
                *cell = day;
            }
        }
    }
    rows
}

/// The pages as one file: PDF, web page or Excel workbook. What a report holds as data (JSON) is the report's own to write.
pub fn written(pages: &[Page], output: crate::schedule_reports::Output, paper: Paper) -> Result<Vec<u8>, String> {
    use crate::schedule_reports::Output;
    let title = pages.first().map(|p| p.title.clone()).unwrap_or_default();
    Ok(match output {
        Output::Pdf => pdf(&lay_out(pages, paper), &title),
        Output::Html => html_document(pages).into_bytes(),
        Output::Excel => xlsx(pages)?,
        Output::Json => return Err("These pages are not written as JSON.".into()),
    })
}

/// The footer every SAM report carries on the left.
pub const FOOTER: &str = "Calculated by SAM Scheduler from the project as saved; nothing was changed.";

/// A colour as red, green, blue.
pub type Rgb = [u8; 3];

/// How a figure or a cell is marked: late is red, early is green.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Plain,
    Red,
    Green,
}

/// One figure of the figures row: a label, a value and an optional note under it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Right,
    Center,
}

/// One column: its title, its share of the table's width (shares are relative), its alignment and, for a bar column, the
/// labels of the days across the top (one per day of the period).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub title: String,
    pub share: f32,
    #[serde(default)]
    pub align: Align,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ticks: Vec<String>,
}

/// A span of days within a bar column (day 0 is the period's first day).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub first_day: usize,
    pub days: usize,
}

/// A bar across the period: red when critical, the done share dark, a thin grey baseline bar beneath when given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    pub first_day: usize,
    pub days: usize,
    /// The days the bar column holds.
    pub of_days: usize,
    #[serde(default)]
    pub critical: bool,
    /// The done share, 0 to 1, drawn dark from the left.
    #[serde(default)]
    pub done: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Span>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Cell {
    Empty,
    Text(String),
    Date(String),
    Number(String),
    /// Text with a red or green mark (late or early, a failed or passed figure).
    Mark { text: String, tone: Tone },
    Bar(Bar),
    /// Small grey words where a bar would be ("after this period").
    Note(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Row {
    /// A WBS band (or any heading) across the table: the WBS code and name.
    Band { label: String },
    Cells { cells: Vec<Cell> },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

/// A report page as the screens draw it: the title block, figures, table and footer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    /// "North Yard Pump Station · NYPS-U04".
    pub project_line: String,
    /// The meta lines at the right of the title block (data date, period, what the page shows).
    pub meta: Vec<String>,
    pub figures: Vec<Figure>,
    /// Plain lines between the figures and the table (a report that has nothing to show says why here).
    #[serde(default)]
    pub notes: Vec<String>,
    pub table: Table,
    /// The footer's left text; [`FOOTER`] unless a caller has a reason.
    pub footer: String,
    /// The printed date, as it reads on the page ("04-May-27").
    pub printed: String,
}

impl Page {
    /// The title is SAM's own ("Milestones", "Time Impact Analysis: {}") and is said in the language SAM speaks. Everything else a
    /// page holds is put in ready to print: SAM's words through sam_lang where the page is made, names as people typed them.
    pub fn new(title: &str, project_line: &str, printed: &str) -> Self {
        Self { title: sam_lang::trs(title.to_owned()), project_line: project_line.into(), meta: vec![], figures: vec![], notes: vec![], table: Table::default(), footer: sam_lang::signature().map_or_else(|| sam_lang::tr(FOOTER).to_owned(), |mark| format!("{mark} \u{00B7} {}", sam_lang::tr(FOOTER))), printed: printed.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperSize {
    A3,
    A4,
    Letter,
    Tabloid,
}

/// A paper size and its orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paper {
    pub size: PaperSize,
    pub landscape: bool,
}

impl Default for Paper {
    fn default() -> Self {
        Self { size: PaperSize::A3, landscape: true }
    }
}

impl Paper {
    /// Width and height in points as the sheet lies (a landscape sheet is wider than tall).
    pub fn points(self) -> (f32, f32) {
        let (w, h) = match self.size {
            PaperSize::A3 => (841.89, 1190.55),
            PaperSize::A4 => (595.28, 841.89),
            PaperSize::Letter => (612.0, 792.0),
            PaperSize::Tabloid => (792.0, 1224.0),
        };
        if self.landscape { (h, w) } else { (w, h) }
    }
    /// "A3, landscape", as the Schedule Reports screen words it.
    pub fn words(self) -> String {
        let size = match self.size {
            PaperSize::A3 => "A3",
            PaperSize::A4 => "A4",
            PaperSize::Letter => "Letter",
            PaperSize::Tabloid => "Tabloid",
        };
        format!("{size}, {}", if self.landscape { "landscape" } else { "portrait" })
    }
    /// Reads "A3", "a4 portrait", "Letter, landscape", "tabloid".
    pub fn parse(text: &str) -> Result<Self, String> {
        let lower = text.to_ascii_lowercase();
        let size = if lower.contains("a3") {
            PaperSize::A3
        } else if lower.contains("a4") {
            PaperSize::A4
        } else if lower.contains("letter") {
            PaperSize::Letter
        } else if lower.contains("tabloid") {
            PaperSize::Tabloid
        } else {
            return Err(format!("Paper \"{text}\" is not one SAM prints on. Use A3, A4, Letter or Tabloid, with landscape or portrait."));
        };
        Ok(Self { size, landscape: !lower.contains("portrait") })
    }
}

/// The text alignment of a [`Mark::Text`]: x is the left edge, the centre or the right edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// One drawn thing, in points from the page's top left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Mark {
    Rect { x: f32, y: f32, w: f32, h: f32, fill: Rgb },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, color: Rgb, width: f32 },
    Text { x: f32, y: f32, size: f32, bold: bool, color: Rgb, align: TextAlign, text: String },
    /// Everything until the matching [`Mark::EndClip`] is cut to this rectangle.
    Clip { x: f32, y: f32, w: f32, h: f32 },
    EndClip,
}

/// One page's marks. `y` of a text is its baseline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageMarks {
    pub width: f32,
    pub height: f32,
    pub marks: Vec<Mark>,
}
