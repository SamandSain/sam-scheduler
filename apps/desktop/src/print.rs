//! Printing and pagination of the Activities view (INTERFACE-021), as pure data and a PDF writer.
//! The standard behaviour prints the active layout: its own columns in layout order and widths, its Group and Sort bands with their
//! colours and summary values, its Gantt bars, relationship lines and data date line, under a timescale that runs
//! from Page Setup's Timescale Start to its Timescale Finish (by default the printed activities' earliest start and
//! SAM printed a fixed six-column table, cut IDs and names, printed "Not totalled" and "N/A", and started its
//! timescale at the layout's screen range, months before the activities.
//!
//! One print model serves File > Print, Print Preview and the PDF: `table` (the printed columns and lines),
//! `plan_sheet` (the page cut) and `render` (the PDF). The sheet is cut into pages by the page setup (paper,
//! orientation, margins, scale, fit to pages or fit timescale to pages wide, page order, header and footer) and
//! written with pdf-writer's standard Helvetica. Nothing here reads or writes project data.
use crate::lang::{told, tr, trs};
use crate::gantt::{Row, Rows};
use crate::gantt_bars::{chart_range, line_style, plan_row, ticks_with};
use chrono::NaiveDateTime;
use pdf_writer::{Content, Name, Pdf, Rect, Ref, Str, TextStr};
use sam_domain::page_setup::{Band, SectionContent};
use sam_commands::{ActivityReport, ActivityReportRow, ReportCell, ReportCellBasis};
use sam_domain::layouts::{ActivityColumn, BarShape, ColumnAlign, ColumnKind, GanttSettings, GroupTotal, LabelSide, LineStyle};
use std::collections::{BTreeMap, BTreeSet};

/// Height of one row and of the heading of SAM's other printed tables (planner windows), in sheet points (at 100%).
pub const ROW_H: f32 = 28.;
pub const HEAD_H: f32 = 34.;
/// Sheet points per day of the chart at 100% (a fitted timescale spaces its days to the page instead), and the
/// chart's padding on each side.
pub const PX_DAY: f32 = 6.;
const CHART_PAD: f32 = 12.;
/// The narrowest a fitted timescale prints, in sheet points: a table wider than the pages leaves the chart this.
const MIN_CHART: f32 = 144.;
/// Screen pixels to printed points: The standard behaviour prints its layout's pixel widths and row heights at 96 dots an inch.
pub const PX_PT: f32 = 0.75;
/// The standard table text when the layout sets none (MS Sans Serif 8, printed in Helvetica).
pub const TABLE_FONT: f32 = 8.;
/// One tier of the printed timescale.
const TIER_H: f32 = 13.;
/// The fallback table when there is no layout report: heading and width in sheet points.
pub const COLUMNS: [(&str, f32); 6] = [
    ("Activity ID", 82.),
    ("Activity Name", 220.),
    ("Original Duration", 60.),
    ("Start", 94.),
    ("Finish", 94.),
    ("Total Float", 60.),
];
/// A print asking for more pages than this is refused, with the way to make it smaller.
pub const MAX_PAGES: usize = 2000;
/// Height of the header and footer bands, in page points, when their text is not empty.
pub(crate) const BAND: f32 = 20.;
pub(crate) const MM: f32 = 72. / 25.4;

pub use sam_domain::page_setup::{Fit, Order, PageSetup, Paper, Part};

/// A header or footer with its fields filled in.
pub fn expand(text: &str, project: &str, page: usize, pages: usize, date: &str) -> String {
    // SAM's own default line ("Page {page} of {pages}") prints in the language SAM speaks; a line a person wrote stays as it is.
    crate::lang::tr(text).replace("{project}", project)
.replace("{pages}", &pages.to_string())
.replace("{page}", &page.to_string())
.replace("{date}", date)
}

/// How the sheet is cut into pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub scale: f32,
    pub pages_across: usize,
    pub pages_down: usize,
    pub rows_per_page: usize,
    /// Width of one page's body in sheet points, and the sheet's whole width.
    pub page_sheet_w: f32,
    pub sheet_w: f32,
    pub rows: usize,
    /// Sheet points per day of the chart: PX_DAY, or the spacing Fit timescale gives.
    pub px_day: f32,
    /// The first row of each page down (every rows_per_page rows, or where Break Page Every Group starts a page).
    pub starts: Vec<usize>,
}
impl Plan {
    /// Break Page Every Group (the standard Options tab): a page also starts at each of these rows.
    pub fn break_at(&mut self, breaks: &[usize]) -> Result<(), String> {
        let mut starts = vec![0];
        let mut at = 0;
        loop {
            let limit = at + self.rows_per_page;
            let end = breaks.iter().copied().filter(|b| *b > at && *b < limit).min().unwrap_or(limit);
            if end >= self.rows {
                break;
            }
            starts.push(end);
            at = end;
        }
        let pages = starts.len().saturating_mul(self.pages_across);
        if pages > MAX_PAGES {
            return Err(format!("This would print {pages} pages; the most SAM prints at once is {MAX_PAGES}. Clear Break Page Every Group (Page Setup) or the levels' Page Break (Group and Sort), or print fewer groups."));
        }
        self.pages_down = starts.len();
        self.starts = starts;
        Ok(())
    }
    pub fn pages(&self) -> usize {
        self.pages_across * self.pages_down
    }
    /// How cuts a sheet across pages: a table too wide for
    /// one page is cut between columns, never through one, and the Gantt chart starts right after the last columns, on
    /// their page (page 2 there: Budgeted Total Cost and Total Float, then the chart), continuing on further pages.
    /// Returns the sheet x each page across starts at, and for a page that shows only columns the sheet x its columns
    /// end at (nothing is drawn past it); None for a page that shows the chart.
    pub fn split_chart(&mut self, widths: &[f32], chart: bool) -> Result<(Vec<f32>, Vec<Option<f32>>), String> {
        let pw = self.page_sheet_w.max(1.);
        let groups = column_pages(widths, pw);
        let table_w: f32 = widths.iter().sum();
        let mut offsets: Vec<f32> = groups.iter().map(|g| g.0).collect();
        let mut ends: Vec<Option<f32>> = groups.iter().map(|g| Some(g.1)).collect();
        if chart {
            let (last_start, last_end) = groups.last().copied().unwrap_or((0., 0.));
            let mut next = if last_start + pw - last_end >= MIN_CHART {
                // The chart follows the last columns on their page.
                if let Some(e) = ends.last_mut() {
                    *e = None;
                }
                last_start + pw
            } else {
                offsets.push(table_w);
                ends.push(None);
                table_w + pw
            };
            while next < self.sheet_w - 0.5 {
                offsets.push(next);
                ends.push(None);
                next += pw;
            }
        }
        let pages = offsets.len().saturating_mul(self.pages_down);
        if pages > MAX_PAGES {
            return Err(format!("This would print {pages} pages; the most SAM prints at once is {MAX_PAGES}. Use Fit to pages, Fit timescale, a smaller scale, a shorter timescale range or the table only."));
        }
        self.pages_across = offsets.len();
        Ok((offsets, ends))
    }
    /// (across, down) of the page with this zero-based number.
    pub fn position(&self, order: Order, n: usize) -> (usize, usize) {
        match order {
            Order::DownThenOver => (n / self.pages_down, n % self.pages_down),
            Order::OverThenDown => (n % self.pages_across, n / self.pages_across),
        }
    }
}

/// The table's columns cut into pages of `pw` sheet points between columns as expected: each page's start and
/// end x. A column wider than a page is the only one cut, across as many pages as it needs.
pub fn column_pages(widths: &[f32], pw: f32) -> Vec<(f32, f32)> {
    let pw = pw.max(1.);
    let mut pages = Vec::new();
    let (mut start, mut x) = (0_f32, 0_f32);
    for w in widths {
        if x > start && x + w - start > pw + 0.01 {
            pages.push((start, x));
            start = x;
        }
        x += w;
        while x - start > pw + 0.01 {
            pages.push((start, start + pw));
            start += pw;
        }
    }
    pages.push((start, x));
    pages
}

/// What is laid out on the sheet before it is cut: the table's width, the chart's days (none for a table only), the
/// heading's and each row's height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub table_w: f32,
    /// The width of the columns printed on the chart's first page (the table's last page of columns, the standard cut), which
    /// Fit timescale leaves the chart beside; the whole table's width when it fits one page.
    pub last_w: f32,
    pub days: f32,
    pub chart: bool,
    pub head_h: f32,
    pub row_h: f32,
}
impl Sheet {
    fn chart_w(&self, px_day: f32) -> f32 {
        if self.chart { self.days.max(0.) * px_day + 2. * CHART_PAD } else { 0. }
    }
}

/// The page body's width and height in page points: the paper less the margins and the header and footer.
pub(crate) fn body_size(setup: &PageSetup) -> Result<(f32, f32), String> {
    let f = frame(setup)?;
    Ok((f.body[2], f.body[3]))
}

/// Cut a table of `rows` rows and `sheet_w` points (SAM's planner tables: no chart) into pages.
pub fn plan(rows: usize, sheet_w: f32, setup: &PageSetup) -> Result<Plan, String> {
    plan_sheet(rows, &Sheet { table_w: sheet_w, last_w: sheet_w, days: 0., chart: false, head_h: HEAD_H, row_h: ROW_H }, setup)
}

/// Cut a sheet into pages. Fit timescale to N pages wide prints at 100% and spaces the chart's days so table and
/// chart fill N pages across (the standard Page tab; a table wider than that leaves the chart MIN_CHART points).
pub fn plan_sheet(rows: usize, sheet: &Sheet, setup: &PageSetup) -> Result<Plan, String> {
    setup.validate()?;
    let (avail_w, avail_h) = body_size(setup)?;
    let sheet_h = sheet.head_h + rows as f32 * sheet.row_h;
    let mut px_day = PX_DAY;
    let scale = match setup.fit {
        Fit::Percent(p) => f32::from(p) / 100.,
        Fit::Pages { wide, tall } => {
            let by_w = avail_w * f32::from(wide) / (sheet.table_w + sheet.chart_w(px_day)).max(1.);
            let by_h = avail_h * f32::from(tall) / sheet_h;
            by_w.min(by_h).min(1.)
        }
        Fit::Timescale { wide } => {
            if sheet.chart && sheet.days > 0. {
                // fits the timescale beside the columns on the chart's first page.
                let beside = if avail_w - sheet.last_w >= MIN_CHART { sheet.last_w } else { 0. };
                let room = (avail_w * f32::from(wide) - beside).max(MIN_CHART) - 2. * CHART_PAD;
                px_day = room / sheet.days;
            }
            1.
        }
    };
    let sheet_w = sheet.table_w + sheet.chart_w(px_day);
    let page_sheet_w = avail_w / scale;
    let page_sheet_h = avail_h / scale;
    let rows_per_page = ((page_sheet_h - sheet.head_h) / sheet.row_h).floor();
    if rows_per_page < 1. {
        return Err("A page is too short for one row at this scale; lower the scale or the margins.".into());
    }
    let rows_per_page = rows_per_page as usize;
    let pages_down = rows.div_ceil(rows_per_page).max(1);
    // A fitted sheet fills its pages exactly; the tolerance keeps rounding from adding an empty page.
    let pages_across = ((sheet_w / page_sheet_w - 0.001).ceil() as usize).max(1);
    let pages = pages_down.saturating_mul(pages_across);
    if pages > MAX_PAGES {
        return Err(format!(
            "This would print {pages} pages; the most SAM prints at once is {MAX_PAGES}. Use Fit to pages, Fit timescale, a smaller scale, a shorter timescale range or the table only."
));
    }
    let starts = (0..pages_down).map(|d| d * rows_per_page).collect();
    Ok(Plan { scale, pages_across, pages_down, rows_per_page, page_sheet_w, sheet_w, rows, px_day, starts })
}

/// The rows a printout shows: every row, less those under a collapsed group heading.
pub fn visible_rows<'a>(rows: &'a Rows, collapsed: &BTreeSet<String>) -> Vec<&'a Row> {
    let mut out = Vec::new();
    let mut hidden_below: Option<usize> = None;
    for row in &rows.items {
        if let Some(depth) = hidden_below {
            if row.depth > depth {
                continue;
            }
            hidden_below = None;
        }
        out.push(row);
        if row.group && collapsed.contains(&row.id) {
            hidden_below = Some(row.depth);
        }
    }
    out
}

/// Helvetica widths for characters 32 to 126, in 1/1000 em.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722,
    778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556,
    278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260,
    334, 584,
];
pub fn text_width(text: &str, size: f32, bold: bool) -> f32 {
    let em: u32 = text
.chars()
.map(|c| if (' '..='~').contains(&c) { u32::from(HELVETICA[c as usize - 32]) } else { other_width(c, bold) })
.sum();
    em as f32 * size / 1000. * if bold { 1.06 } else { 1. }
}
/// The width in 1/1000 em of a letter outside printable ASCII: the real width of the embedded font that draws it when it is
/// not a WinAnsi letter (Arabic, Hebrew, Greek, Cyrillic...), else the average 556.
fn other_width(c: char, bold: bool) -> u32 {
    let mut one = [0u8; 4];
    let one = c.encode_utf8(&mut one);
    if sam_commands::report_page::is_winansi_text(one) {
        556
    } else {
        (sam_commands::report_page::text_width(one, 1000., bold) / if bold { 1.06 } else { 1. }).round() as u32
    }
}
/// Text cut with "..." so it fits `max` points.
pub fn fit_text(text: &str, size: f32, bold: bool, max: f32) -> String {
    if text_width(text, size, bold) <= max {
        return text.to_owned();
    }
    let mut out = String::new();
    for c in text.chars() {
        let next = format!("{out}{c}...");
        if text_width(&next, size, bold) > max {
            break;
        }
        out.push(c);
    }
    out.push_str("...");
    out
}
/// Text cut at the cell's edge, as the standard behaviour prints a value too wide for its column: no "..." is added.
pub fn clip_text(text: &str, size: f32, bold: bool, max: f32) -> String {
    if text_width(text, size, bold) <= max {
        return text.to_owned();
    }
    let mut out = String::new();
    for c in text.chars() {
        out.push(c);
        if text_width(&out, size, bold) > max {
            out.pop();
            break;
        }
    }
    out
}
/// A column title wrapped onto at most `lines` lines of `max` points, as the standard behaviour prints its column headings.
pub fn wrap_text(text: &str, size: f32, bold: bool, max: f32, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        // Chinese, Japanese and Korean write without spaces: a word too wide for the column goes on in the next line.
        if word.chars().any(|c| c >= '\u{2E80}') && text_width(word, size, bold) > max {
            if !current.is_empty() { out.push(std::mem::take(&mut current)); }
            for c in word.chars() {
                if !current.is_empty() && text_width(&format!("{current}{c}"), size, bold) > max { out.push(std::mem::take(&mut current)); }
                current.push(c);
            }
            continue;
        }
        let joined = if current.is_empty() { word.to_owned() } else { format!("{current} {word}") };
        if current.is_empty() || text_width(&joined, size, bold) <= max {
            current = joined;
        } else {
            out.push(std::mem::take(&mut current));
            current = word.to_owned();
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    if out.len() > lines {
        let rest = out.split_off(lines - 1).join(" ");
        out.push(rest);
    }
    out.into_iter().map(|l| clip_text(&l, size, bold, max)).collect()
}
/// PDF WinAnsi bytes: Latin-1 as is, the common typographic marks mapped, anything else '?'.
pub fn winansi(text: &str) -> Vec<u8> {
    text.chars()
.map(|c| match c {
            '\u{2026}' => 0x85,
            '\u{2013}' => 0x96,
            '\u{2014}' => 0x97,
            '\u{2018}' => 0x91,
            '\u{2019}' => 0x92,
            '\u{201C}' => 0x93,
            '\u{201D}' => 0x94,
            '\u{2022}' | '\u{00B7}' => 0xB7,
            c if (c as u32) >= 32 && (c as u32) < 256 && !(0x7F..0xA0).contains(&(c as u32)) => c as u32 as u8,
            _ => b'?',
        })
.collect()
}

/// One printed column of the activity table.
#[derive(Clone, Debug, PartialEq)]
pub struct PrintColumn {
    pub title: String,
    /// Width in sheet points at 100%.
    pub width: f32,
    pub align: ColumnAlign,
    /// Holds a list of Activity IDs: its cells wrap in the row instead of being cut.
    pub ids: bool,
    /// Holds dates or numbers: a value too wide for the column prints smaller, for half a date is a wrong one.
    pub whole: bool,
    /// Prints small pictures from its words (task_sheet::signs): Indicators and Task Mode.
    pub signs: Option<ActivityColumn>,
}
/// One printed row of the activity table.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The row's ID (an activity, a WBS or a group heading), for its bars and relationship lines.
    pub id: String,
    pub group: bool,
    pub depth: usize,
    /// A band's title, printed from the first column across the empty cells after it.
    pub title: String,
    /// One text per column, in column order; empty where the standard behaviour prints nothing.
    pub cells: Vec<String>,
    /// A band's colour.
    pub band: Option<[u8; 3]>,
    /// A band's font and colours from the layout's Levels (its group level, or its WBS depth).
    pub font: Option<sam_domain::layouts::TextFont>,
    /// A band's Group and Sort level (its index in the layout's group levels; a WBS band's is the WBS level's), for that
    /// level's Page Break.
    pub level: Option<usize>,
}
/// The printed activity table: its columns, its lines, and its text size and row height in sheet points.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub columns: Vec<PrintColumn>,
    pub lines: Vec<Line>,
    pub font: f32,
    pub row_h: f32,
    /// The table of Microsoft Project (task_sheet.rs): the place of its Name column, where summaries stand in their outline.
    pub sheet: Option<usize>,
}
impl Table {
    pub fn width(&self) -> f32 {
        self.columns.iter().map(|c| c.width).sum()
    }
    /// Each column title as the lines it wraps to in its width.
    pub fn titles(&self) -> Vec<Vec<String>> {
        self.columns.iter().map(|c| wrap_text(&c.title, self.font, true, c.width - 6., 3)).collect()
    }
    /// The heading row's height: the tallest wrapped title, with room for the timescale's `tiers` rows (0 without a chart).
    pub fn head_h(&self, tiers: usize) -> f32 {
        let lines = self.titles().iter().map(Vec::len).max().unwrap_or(1) as f32;
        let titles = lines * (self.font + 1.5) + 6.;
        titles.max(tiers as f32 * TIER_H)
    }
}

fn hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6)?;
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// The heading a printed column shows: the layout's own title (Edit Column), else the screen's heading.
fn column_title(report: &ActivityReport, column: ActivityColumn) -> String {
    use ActivityColumn as C;
    let own = match (report.layout.table.titles.get(&column), column) {
        (Some(title), _) => return title.clone(),
        // The sign itself, drawn over it.
        (None, C::Indicators) if report.layout.table.task_list => return String::new(),
        (None, C::TotalFloatHours) => "Total Float",
        (None, C::OriginalDurationHours) => "Original Duration",
        (None, C::RemainingDurationHours) => "Remaining Duration",
        (None, C::FreeFloatHours) => "Free Float",
        (None, c) => c.label(),
    };
    crate::lang::tr(own).into()
}

/// An activity's cell as expected: the value as the screen shows it, or nothing. SAM's screen words for a
/// missing value ("Not calculated", "N/A", "—") are never printed: The standard behaviour leaves such a cell blank.
pub fn activity_cell(column: ActivityColumn, cell: &ReportCell, span: Option<[i64; 4]>) -> String {
    use ActivityColumn as C;
    let Some(value) = cell.value.as_deref().filter(|v| !v.trim().is_empty()) else { return String::new() };
    match column {
        C::Start | C::Finish => display_date(value, cell.basis == ReportCellBasis::Actual),
        C::ActualStart | C::ActualFinish => display_date(value, true),
        C::EarlyStart | C::EarlyFinish | C::LateStart | C::LateFinish | C::ExpectedFinish
        | C::PrimaryConstraintDate | C::SecondaryConstraintDate => display_date(value, false),
        // Durations and floats in the user's Duration Format, in the activity calendar's days when Admin Preferences
        // say so (rate_display, as the screen's table).
        C::OriginalDurationHours | C::RemainingDurationHours | C::FreeFloatHours | C::TotalFloatHours => crate::rate_display::hours_text(value, span),
        C::ActivityType | C::DurationType | C::LevelingPriority => crate::gantt::catalog_value_label(value),
        // The standard wording ("Start On or After"); the stored key stays, filters read it (screens2 656daea8).
        C::Status | C::PrimaryConstraint | C::SecondaryConstraint => crate::theme::display_value(value),
        C::EstimateTimeToComplete | C::EtcLaborUnits => crate::rate_display::exact(value),
        C::BudgetedTotalCost => crate::rate_display::money_cell(value),
        _ => value.to_owned(),
    }
}

/// A band's summary value as expected: the value alone (the screen adds the rule's words, "earliest" or "total").
pub fn band_cell(column: ActivityColumn, total: &str, rule: Option<GroupTotal>) -> String {
    if total.trim().is_empty() {
        return String::new();
    }
    if rule == Some(GroupTotal::Count) {
        return total.to_owned();
    }
    match column.kind() {
        ColumnKind::Date => display_date(total, false),
        // A duration or float summary in the user's Duration Format, as the screen's band (gantt group_total_text).
        ColumnKind::Hours => crate::rate_display::hours_text(total, None),
        _ => format!("{total}h"),
    }
}

/// The printed order of the columns, as positions in the layout's own order (its columns, then its code and field columns): the
/// field columns stand after `after` when the layout shows it (Page Setup > Options).
fn print_order(report: &ActivityReport, after: Option<ActivityColumn>) -> Vec<usize> {
    let (own, fields) = (report.layout.columns.len(), report.custom_column_labels.len());
    let at = after.and_then(|c| report.layout.columns.iter().position(|x| *x == c)).map_or(own, |i| i + 1);
    // Microsoft Project prints its table as far as Finish, and the chart beside it: the links are its lines, the resources stand at the bars.
    let last = report.layout.columns.iter().position(|c| *c == ActivityColumn::Finish).filter(|_| report.layout.table.task_list && report.layout.gantt.task_bars).map_or(own, |i| i + 1);
    (0..at.min(last)).chain(own..own + fields).chain(at.min(last)..last).collect()
}

/// The printed columns, text size and row height of a layout (the standard widths and Table Font and Row, printed at 96 dots
/// an inch), or the fallback table's.
pub fn table_look(report: Option<&ActivityReport>, fields_after: Option<ActivityColumn>) -> (Vec<PrintColumn>, f32, f32) {
    let Some(report) = report else {
        let columns = COLUMNS.iter().map(|(title, width)| PrintColumn { title: (*title).into(), width: *width, align: ColumnAlign::Left, ids: false, whole: false, signs: None }).collect();
        return (columns, TABLE_FONT, 18. * PX_PT);
    };
    let layout = &report.layout;
    let mut columns: Vec<PrintColumn> = layout
.columns
.iter()
        // SAM points back to pixels, printed at 96 dots an inch (compat_layout::COMPAT_WIDTH_SCALE).
.map(|c| PrintColumn { title: column_title(report, *c), width: f32::from(layout.width_of(*c)) / sam_domain::compat_layout::COMPAT_WIDTH_SCALE * PX_PT, align: layout.table.align_of(*c), ids: matches!(c, ActivityColumn::Predecessors | ActivityColumn::Successors), whole: matches!(c.kind(), ColumnKind::Date | ColumnKind::Hours | ColumnKind::ExactHours) || matches!(c, ActivityColumn::DurationPercentComplete | ActivityColumn::SchedulePercentComplete | ActivityColumn::BudgetedTotalCost), signs: (layout.table.task_list && matches!(c, ActivityColumn::Indicators | ActivityColumn::TaskMode)).then_some(*c) })
.collect();
    let look = &layout.table;
    // SAM keeps the standard text size times 4/3 and its row height times 28/18 (compat_layout's Table Font and Row).
    let font = look.font_size.map_or(TABLE_FONT, |s| f32::from(s) * 0.75);
    // Code and field columns (INTERFACE-007): as wide as their values and the words of their title need, at most the screen's width.
    let most = 140. / sam_domain::compat_layout::COMPAT_WIDTH_SCALE * PX_PT;
    columns.extend(report.custom_column_labels.iter().enumerate().map(|(i, label)| {
        // The screen's heading names the field's ID as well; paper carries its title alone.
        let title = layout.custom_columns.get(i).and_then(|f| label.strip_suffix(&format!(" ({})", f.id))).filter(|t| !t.is_empty()).unwrap_or(label);
        let values = report.rows.iter().filter_map(|r| r.custom_cells.get(i).and_then(|c| c.value.as_deref())).map(|v| text_width(v, font, false));
        let words = title.split(' ').map(|w| text_width(w, font, true));
        PrintColumn { title: title.to_owned(), width: (values.chain(words).fold(0., f32::max) + 8.).min(most), align: ColumnAlign::Left, ids: false, whole: false, signs: None }
    }));
    let columns = print_order(report, fields_after).into_iter().map(|i| columns[i].clone()).collect();
    let row_h = (look.row_height_points() * 18. / f32::from(sam_domain::layouts::DEFAULT_ROW_HEIGHT) * PX_PT).max(font + 4.);
    (columns, font, row_h)
}

/// The printed table of these rows: the layout's columns, each activity's values, and each band's title, colour and
/// summary values (blank where a column has no summary). Without a layout report, SAM's fallback six columns.
pub fn table(rows: &[&Row], report: Option<&ActivityReport>, spans: &BTreeMap<String, [i64; 4]>, fields_after: Option<ActivityColumn>) -> Table {
    table_numbered(rows, report, spans, fields_after, &BTreeMap::new())
}

/// As `table`, with the number of each summary for the table of Microsoft Project (`Rows::outline`).
fn table_numbered(rows: &[&Row], report: Option<&ActivityReport>, spans: &BTreeMap<String, [i64; 4]>, fields_after: Option<ActivityColumn>, numbers: &BTreeMap<String, String>) -> Table {
    let (columns, font, row_h) = table_look(report, fields_after);
    let Some(report) = report else {
        let lines = rows
.iter()
.map(|row| {
                let date = |text: &str, actual: bool| if text.is_empty() { String::new() } else { display_date(text, actual) };
                let float = match &row.total_float {
                    crate::gantt::FloatValue::Hours(v) => crate::rate_display::hours_text(v, spans.get(row.id.as_str()).copied()),
                    _ => String::new(),
                };
                let cells = if row.group {
                    vec![String::new(); columns.len()]
                } else {
                    vec![row.id.clone(), row.name.clone(), row.duration.clone(), date(&row.start, row.actual_start), date(&row.finish, row.actual_finish), float]
                };
                Line { id: row.id.clone(), group: row.group, depth: row.depth, title: if row.group { row.name.clone() } else { String::new() }, cells, band: None, font: None, level: None }
            })
.collect();
        return Table { columns, lines, font, row_h, sheet: None };
    };
    let layout = &report.layout;
    // Every cell of the layout is worked out; `order` takes those that are printed.
    let width = report.layout.columns.len() + report.custom_column_labels.len();
    let order = print_order(report, fields_after);
    let by_id: BTreeMap<&str, &ActivityReportRow> = report.rows.iter().map(|r| (r.activity_id.as_str(), r)).collect();
    let headings: BTreeMap<String, &sam_commands::ReportGroupRow> = report.group_rows.iter().map(|g| (crate::gantt::group_row_id(g), g)).collect();
    // WBS bands' summaries come from the report (one source with the screen's WBS rows); their names from its groups.
    let wbs_names: BTreeMap<&str, &str> = report.groups.iter().map(|g| (g.wbs_id.as_str(), g.wbs_name.as_str())).collect();
    let wbs_level = layout.group_by.iter().position(|g| g.by == sam_domain::layouts::GroupBy::Wbs);
    let summary = |totals: &[Option<String>], custom: &[Option<String>]| -> Vec<String> {
        let mut cells: Vec<String> = layout
.columns
.iter()
.enumerate()
.map(|(i, c)| totals.get(i).cloned().flatten().map_or_else(String::new, |t| band_cell(*c, &t, layout.summary_rule(*c))))
.collect();
        cells.extend((0..layout.custom_columns.len()).map(|i| custom.get(i).cloned().flatten().unwrap_or_default()));
        cells.resize(width, String::new());
        cells
    };
    let lines = rows
.iter()
.map(|row| {
            let mut line = Line { id: row.id.clone(), group: row.group, depth: row.depth, title: String::new(), cells: vec![String::new(); width], band: None, font: None, level: None };
            if !row.group {
                if let Some(r) = by_id.get(row.id.as_str()) {
                    let span = spans.get(row.id.as_str()).copied();
                    let own = |c: ActivityColumn, cell: &ReportCell| match (layout.table.task_list.then(|| crate::gantt::sheet_cell(c, cell, row, span)).flatten(), c) {
                        // A space after each comma, so that a long list breaks between two links.
                        (Some(text), ActivityColumn::Predecessors | ActivityColumn::Successors) => text.replace(',', ", "),
                        (Some(text), _) => text,
                        (None, _) => activity_cell(c, cell, span),
                    };
                    let mut cells: Vec<String> = r.cells.iter().zip(&layout.columns).map(|(cell, c)| own(*c, cell)).collect();
                    cells.extend(r.custom_cells.iter().map(|c| c.value.clone().unwrap_or_default()));
                    cells.resize(width, String::new());
                    line.cells = cells;
                }
            } else if let Some(g) = headings.get(&row.id) {
                // A Group and Sort heading prints its value ("No value" when the activities have none) as expected.
                line.title = g.label.clone();
                line.cells = summary(&g.totals, &g.custom_totals);
                line.band = g.band.as_deref().and_then(hex_rgb);
                line.font = layout.band_fonts.get(g.level).cloned();
                line.level = Some(g.level);
            } else {
                let band = report.wbs_bands.get(&row.id).cloned().unwrap_or_default();
                // A WBS band prints the WBS name (the screen adds its path when activities sit directly under it).
                line.title = wbs_names.get(row.id.as_str()).map_or_else(|| row.name.clone(), |n| (*n).to_owned());
                line.cells = summary(&band.totals, &band.custom_totals);
                line.font = layout.band_fonts.get(row.depth).cloned();
                line.level = wbs_level;
            }
            if layout.table.task_list && row.group {
                // A summary is a bold white row of the outline, its name in the Name column.
                let totals = headings.get(&row.id).map(|g| &g.totals).or_else(|| report.wbs_bands.get(&row.id).map(|b| &b.totals));
                for (i, c) in layout.columns.iter().enumerate() {
                    line.cells[i] = crate::gantt::sheet_band_cell(*c, row, numbers, totals.and_then(|t| t.get(i).cloned().flatten()).as_deref());
                }
                if let Some(at) = layout.columns.iter().position(|c| *c == ActivityColumn::Name) { line.cells[at] = std::mem::take(&mut line.title); }
                line.band = Some([255, 255, 255]);
            }
            // The standard Levels colour is the band's colour.
            if let Some(back) = line.font.as_ref().and_then(|f| f.back.as_deref()).and_then(hex_rgb) {
                line.band = Some(back);
            }
            line.cells = order.iter().map(|i| std::mem::take(&mut line.cells[*i])).collect();
            line
        })
.collect();
    let sheet = layout.columns.iter().position(|c| *c == ActivityColumn::Name).filter(|_| layout.table.task_list).and_then(|at| order.iter().position(|i| *i == at));
    Table { columns, lines, font, row_h, sheet }
}

pub struct Job<'a> {
    pub project: &'a str,
    /// Printed date text for {date}, given by the caller so the output is reproducible.
    pub printed: &'a str,
    pub rows: &'a Rows,
    pub collapsed: &'a BTreeSet<String>,
    pub gantt: &'a GanttSettings,
    /// The View menu's Relationship Lines switch; the layout's own choice also applies.
    pub relationship_lines: bool,
    /// The Activities view's layout report: the printed columns, their values and the group bands. None prints SAM's
    /// fallback six columns from the rows.
    pub report: Option<&'a ActivityReport>,
    /// What a header or footer's [project_id], [layout_name], [filter_list] and [time] print.
    pub project_id: &'a str,
    pub layout_name: &'a str,
    pub filter: String,
    pub time: &'a str,
    /// The first start and the last finish of the whole project ([project_start], [project_finish]), whatever the layout filters.
    pub span: (String, String),
}
pub struct Printout {
    pub pdf: Vec<u8>,
    pub plan: Plan,
}
fn when(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok()
}
/// The printed chart's first moment and days, and where the table ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub first: Option<NaiveDateTime>,
    pub days: f32,
    pub table: f32,
}
impl Geometry {
    fn x(&self, text: &str, px_day: f32) -> Option<f32> {
        let first = self.first?;
        let at = when(text)?;
        Some(self.table + CHART_PAD + (at - first).num_minutes() as f32 / 1440. * px_day)
    }
}
/// The printed timescale: Page Setup's Timescale Start and Finish (the standard Options tab), else from the earliest start
/// to the latest finish of the activities printed. The layout's own screen range (View > Time Scale) is not used:
/// prints by the page setup's dates.
pub fn geometry(job: &Job, rows: &[&Row], setup: &PageSetup, table_w: f32) -> Geometry {
    let spans = rows.iter().filter(|r| r.group).filter_map(|r| job.rows.summaries.get(&r.id));
    let starts = rows.iter().filter(|r| !r.group).map(|r| r.start.as_str()).chain(spans.clone().map(|s| s.0.as_str()));
    let finishes = rows.iter().filter(|r| !r.group).map(|r| r.finish.as_str()).chain(spans.map(|s| s.1.as_str()));
    let first = starts.filter_map(when).min().or_else(|| when(&job.rows.data_date));
    let last = finishes.filter_map(when).max().or(first);
    let mut scale = job.gantt.timescale.clone();
    scale.start = setup.timescale_start.clone();
    scale.finish = setup.timescale_finish.clone();
    let (first, days) = chart_range(first, last, &scale, 1., &job.rows.data_date);
    let table = if setup.part == Part::ChartOnly { 0. } else { table_w };
    let days = if setup.timescale_finish.is_none() { days_with_labels(job, rows, setup, first, days, table) } else { days };
    Geometry { first, days, table }
}
/// Fit timescale without a Timescale Finish: as many more days as the words beside the last bars need, so none runs off the page.
/// With `days` on `room` points a bar that ends on day d has d x room / days before it, and its words stand after that.
fn days_with_labels(job: &Job, rows: &[&Row], setup: &PageSetup, first: Option<NaiveDateTime>, days: f32, table: f32) -> f32 {
    let (Fit::Timescale { wide }, Some(first), Ok((page_w, _))) = (setup.fit, first, body_size(setup)) else { return days };
    let room = page_w * f32::from(wide) - table - 2. * CHART_PAD;
    if days <= 0. || room < 2. * MIN_CHART { return days; }
    let size = (table_look(job.report, None).1 - 0.5).max(5.);
    let x = |text: &str| when(text).map(|at| (at - first).num_minutes() as f32 / 1440.);
    rows.iter().flat_map(|row| plan_row(row, job.rows, job.gantt, &x)).flat_map(|shape| {
        let ends = shape.x1.min(days);
        shape.label.iter().chain(&shape.extra_labels).filter(|(_, side)| *side == LabelSide::Right).map(|(text, _)| (ends, text_width(text, size, false) + 12.)).collect::<Vec<_>>()
    }).filter(|(_, words)| *words < room * 0.4).map(|(ends, words)| ends * room / (room - words)).fold(days, f32::max)
}
/// The rows of the printed timescale: the pair, the years over it and the weekday letters under it when the layout has them.
fn scale_rows(scale: &sam_domain::layouts::Timescale) -> usize {
    2 + usize::from(scale.shows_years()) + usize::from(scale.three_lines)
}
/// The Activity IDs of a Predecessors or Successors cell, all of them if they can be: on one line, else on as many lines as the row
/// holds in smaller letters, down to 4 points. IDs that still find no room are counted ("+3"), never dropped in silence.
/// Returns the text size and the lines.
fn fit_ids(text: &str, font: f32, width: f32, height: f32) -> (f32, Vec<String>) {
    if text_width(text, font, false) <= width { return (font, vec![text.to_owned()]); }
    let ids: Vec<&str> = text.split(", ").collect();
    let lines_at = |size: f32| {
        let mut lines = vec![String::new()];
        for (k, id) in ids.iter().enumerate() {
            let piece = if k + 1 < ids.len() { format!("{id},") } else { (*id).to_owned() };
            let line = lines.last_mut().expect("one line");
            let joined = if line.is_empty() { piece.clone() } else { format!("{line} {piece}") };
            if line.is_empty() || text_width(&joined, size, false) <= width { *line = joined; } else { lines.push(piece); }
        }
        lines
    };
    let mut size = font.max(4.);
    loop {
        let (lines, room) = (lines_at(size), ((height / (size * 1.08)).floor() as usize).max(1));
        if lines.len() <= room { return (size, lines); }
        if size <= 4. {
            // As many as fit, and how many more there are.
            for shown in (1..ids.len()).rev() {
                let short = format!("{} +{}", ids[..shown].join(", "), ids.len() - shown);
                let mut lines = vec![String::new()];
                for word in short.split(' ') {
                    let line = lines.last_mut().expect("one line");
                    let joined = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                    if line.is_empty() || text_width(&joined, size, false) <= width { *line = joined; } else { lines.push(word.to_owned()); }
                }
                if lines.len() <= room { return (size, lines); }
            }
            return (size, vec![format!("+{}", ids.len())]);
        }
        size = (size - 0.5).max(4.);
    }
}
/// The text size at which `text` fits `room`: its own, else smaller, down to 4 points.
fn shrunk(text: &str, size: f32, bold: bool, room: f32) -> f32 {
    let w = text_width(text, size, bold);
    if w <= room { size } else { (size * room / w * 0.995).max(4.) }
}
/// The sheet a job lays out, before it is cut.
fn sheet_of(job: &Job, rows: &[&Row], setup: &PageSetup) -> (Geometry, Sheet, f32, f32) {
    let (columns, font, row_h) = table_look(job.report, setup.fields_after);
    let look = Table { columns, lines: Vec::new(), font, row_h, sheet: None };
    let g = geometry(job, rows, setup, look.width());
    let chart = setup.part != Part::TableOnly;
    let tiers = if chart { scale_rows(&job.gantt.timescale) } else { 0 };
    let head_h = if setup.part == Part::ChartOnly { tiers as f32 * TIER_H } else { look.head_h(tiers) };
    let widths: Vec<f32> = look.columns.iter().map(|c| c.width).collect();
    let last_w = if setup.part == Part::ChartOnly { 0. } else { last_column_page(&widths, setup) };
    (g, Sheet { table_w: g.table, last_w, days: if chart && g.first.is_some() { g.days } else { 0. }, chart, head_h, row_h }, font, row_h)
}
/// The width of the table's last page of columns at 100% (Fit timescale prints at 100%).
fn last_column_page(widths: &[f32], setup: &PageSetup) -> f32 {
    let pw = body_size(setup).map_or(f32::MAX, |b| b.0);
    column_pages(widths, pw).last().map_or(0., |p| p.1 - p.0)
}
/// Page count and cut for a job, without writing anything (the dialog's preview).
pub fn plan_job(job: &Job, setup: &PageSetup) -> Result<Plan, String> {
    let rows = visible_rows(job.rows, job.collapsed);
    let (_, sheet, _, _) = sheet_of(job, &rows, setup);
    plan_sheet(rows.len(), &sheet, setup)
}

/// The text a desktop PDF holds in letters Helvetica cannot draw: one shared path for the Activities print, the Report Wizard,
/// the Roles, Planner and Visualizer prints. Text Helvetica can draw is written as before in the page's own font; any other
/// text (Arabic, Hebrew, Greek, Cyrillic...) is shaped and drawn with the embedded Noto fonts of sam-commands' report writer
/// (`PdfInk`), which writes only the fonts a PDF uses.
#[derive(Default)]
pub(crate) struct Ink(sam_commands::report_page::PdfInk);

impl Ink {
    /// Draw `s` from the left end of its baseline at (`x`, `y`): `font` (F1 to F4) says bold; `flip` is true when the page's own
    /// transform points y downwards (the sheets, whose text is flipped back upright). The fill colour is the caller's.
    pub(crate) fn draw(&mut self, c: &mut Content, font: &'static [u8], size: f32, x: f32, y: f32, flip: bool, s: &str) {
        let dir = if flip { -1. } else { 1. };
        if !s.is_empty() && !sam_commands::report_page::is_winansi_text(s) {
            let bold = font == F2 || font == F4;
            self.0.show(c, s, bold, size, x, y, dir, sam_commands::report_page::TextAlign::Left);
            return;
        }
        c.begin_text();
        c.set_font(Name(font), size);
        c.set_text_matrix([1., 0., 0., dir, x, y]);
        c.show(Str(&winansi(s)));
        c.end_text();
    }
    /// Add the embedded fonts used so far to a page's font dictionary. A writer leaves 36 object numbers free from `first` (6 per
    /// embedded font) and gives the same `first` to [`Ink::write`].
    pub(crate) fn fonts(&self, fonts: &mut pdf_writer::Dict, first: i32) {
        for (name, r) in self.0.resources(first) {
            fonts.pair(Name(name.as_bytes()), r);
        }
    }
    /// Write the embedded fonts that were used (nothing for a Latin-only PDF).
    pub(crate) fn write(&self, pdf: &mut Pdf, first: i32) {
        self.0.write(pdf, first);
    }
}
pub(crate) fn rgb(c: &mut Content, color: eframe::egui::Color32, fill: bool) {
    let (r, g, b) = (f32::from(color.r()) / 255., f32::from(color.g()) / 255., f32::from(color.b()) / 255.);
    if fill { c.set_fill_rgb(r, g, b) } else { c.set_stroke_rgb(r, g, b) };
}
pub(crate) const F1: &[u8] = b"F1";
pub(crate) const F2: &[u8] = b"F2";
const F3: &[u8] = b"F3";
const F4: &[u8] = b"F4";

/// Whether text on a band of this colour prints white (a dark band) or in ink.
fn light_text_on(band: [u8; 3]) -> bool {
    0.299 * f32::from(band[0]) + 0.587 * f32::from(band[1]) + 0.114 * f32::from(band[2]) < 140.
}

/// One drawing instruction of a printed page, in page points from the page's top-left corner, y pointing down. The
/// PDF and Print Preview draw the same marks, so the preview is the printout (printlane batch 3).
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Rect { x: f32, y: f32, w: f32, h: f32, fill: [u8; 3] },
    Line { points: Vec<[f32; 2]>, color: [u8; 3], width: f32, dashed: bool },
    Shape { points: Vec<[f32; 2]>, fill: [u8; 3] },
    /// Text from the left end of its baseline.
    Text { x: f32, y: f32, size: f32, bold: bool, italic: bool, color: [u8; 3], text: String },
    Picture { x: f32, y: f32, w: f32, h: f32, index: usize },
    /// The marks up to the matching EndClip draw only inside this box.
    Clip { x: f32, y: f32, w: f32, h: f32 },
    EndClip,
}

/// Draws in sheet points onto a page: page point = origin + sheet point x scale.
struct Pen {
    marks: Vec<Mark>,
    ox: f32,
    oy: f32,
    s: f32,
}
impl Pen {
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        [self.ox + x * self.s, self.oy + y * self.s]
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: [u8; 3]) {
        let [px, py] = self.at(x, y);
        self.marks.push(Mark::Rect { x: px, y: py, w: w * self.s, h: h * self.s, fill });
    }
    fn line(&mut self, points: &[[f32; 2]], color: [u8; 3], width: f32, dashed: bool) {
        let points = points.iter().map(|p| self.at(p[0], p[1])).collect();
        self.marks.push(Mark::Line { points, color, width: width * self.s, dashed });
    }
    fn shape(&mut self, points: &[[f32; 2]], fill: [u8; 3]) {
        let points = points.iter().map(|p| self.at(p[0], p[1])).collect();
        self.marks.push(Mark::Shape { points, fill });
    }
    fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, color: [u8; 3], text: &str) {
        if text.is_empty() {
            return;
        }
        let [px, py] = self.at(x, y);
        self.marks.push(Mark::Text { x: px, y: py, size: size * self.s, bold, italic: false, color, text: text.to_owned() });
    }
    fn styled_text(&mut self, x: f32, y: f32, size: f32, (bold, italic): (bool, bool), color: [u8; 3], text: &str) {
        if text.is_empty() {
            return;
        }
        let [px, py] = self.at(x, y);
        self.marks.push(Mark::Text { x: px, y: py, size: size * self.s, bold, italic, color, text: text.to_owned() });
    }
    fn clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let [px, py] = self.at(x, y);
        self.marks.push(Mark::Clip { x: px, y: py, w: w * self.s, h: h * self.s });
    }
}

const INK: [u8; 3] = [26, 31, 36];
const WHITE: [u8; 3] = [255, 255, 255];
const GRID: [u8; 3] = [199, 204, 209];
const FRAME: [u8; 3] = [110, 116, 122];
/// The standard sight lines print grey.
const SIGHT: [u8; 3] = [128, 128, 128];
fn rgb8(c: eframe::egui::Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

/// Where a page's header, body and footer go, in page points: [x, top, width, height].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub page_w: f32,
    pub page_h: f32,
    pub header: Option<[f32; 4]>,
    pub body: [f32; 4],
    pub footer: Option<[f32; 4]>,
}
/// The standard Margins tab: Top and Bottom bound the printed layout, the header and footer sit at their own distance from
/// the paper's edge, and a header or footer taller than the room the margin leaves moves the layout in.
pub fn frame(setup: &PageSetup) -> Result<Frame, String> {
    let (pw, ph) = setup.page_pt();
    let m = setup.margins_mm();
    let band = |b: &Option<Band>, text: &str| match b {
        Some(b) => b.height_in * 72.,
        None if !text.is_empty() => BAND,
        None => 0.,
    };
    let (hh, fh) = (band(&setup.header_band, &setup.header), band(&setup.footer_band, &setup.footer));
    let (left, right) = (m.left * MM, m.right * MM);
    let header_top = m.header * MM;
    let footer_bottom = ph - m.footer * MM;
    let top = (m.top * MM).max(header_top + hh);
    let bottom = (ph - m.bottom * MM).min(footer_bottom - fh);
    let (w, h) = (pw - left - right, bottom - top);
    if w < 72. || h < 72. {
        return Err("The margins, header and footer leave less than one inch of paper to print on.".into());
    }
    Ok(Frame {
        page_w: pw,
        page_h: ph,
        header: (hh > 0.).then_some([left, header_top, w, hh]),
        body: [left, top, w, h],
        footer: (fh > 0.).then_some([left, footer_bottom - fh, w, fh]),
    })
}

/// One bar of the printed legend, drawn as the chart draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct LegendBar {
    pub name: String,
    pub color: [u8; 3],
    pub marker: bool,
    /// The bar's shape code (bar_style::middle_extent).
    pub middle: u8,
    /// Its start and finish endpoints: shape code and colour.
    pub ends: [Option<(u8, [u8; 3])>; 2],
}

/// The bars a Gantt Chart Legend lists: the layout's drawn bars in its Bars list order, by name, colour and whether
/// Level of Effort and a baseline bar its chart does not show.
pub fn legend(gantt: &GanttSettings) -> Vec<LegendBar> {
    if gantt.task_bars {
        // Microsoft Project's own list, in its order, of what this chart draws. A summary is a line with its ends down.
        use sam_domain::task_sheet as sheet;
        let bar = |name: &str, color: &str, marker: bool, middle: u8, brackets: bool| {
            let color = crate::compat_pickers::parse_hex(color).unwrap_or(INK);
            LegendBar { name: tr(name).to_owned(), color, marker, middle, ends: if brackets { [Some((3, color)); 2] } else { [None, None] } }
        };
        return vec![
            bar("Task", sheet::TASK, false, 1, false), bar("Milestone", sheet::MILESTONE, true, 1, false), bar("Summary", sheet::SUMMARY, false, 2, true),
            bar("Project Summary", sheet::PROJECT_SUMMARY, false, 2, true), bar("Progress", sheet::PROGRESS, false, 5, false), LegendBar { middle: 0, ends: [Some((5, crate::compat_pickers::parse_hex(sheet::DEADLINE).unwrap_or(INK))), None], ..bar("Deadline", sheet::DEADLINE, false, 0, false) },
        ];
    }
    gantt
.bar_list()
.into_iter()
.filter(|k| gantt.drawn(*k))
.map(|k| {
            let bar = gantt.resolved(k);
            let color = crate::compat_pickers::parse_hex(&bar.color).unwrap_or(INK);
            // A bar's own name prints in the language SAM speaks; a name a person gave it stays.
            let own = k.compat_name() == Some(bar.name.as_str()) || k.label() == bar.name;
            let end = |e: &Option<sam_domain::layouts::BarEnd>| e.as_ref().filter(|e| e.shape != 0).map(|e| (e.shape, e.color.as_deref().and_then(crate::compat_pickers::parse_hex).unwrap_or(color)));
            let styled = gantt.styled(k);
            LegendBar {
                name: if own { told(bar.name).into_owned() } else { bar.name },
                color,
                marker: !styled && bar.shape != BarShape::Bar,
                // The chart's own shapes: level of effort is a thin bar unless the layout styles it (gantt_bars plan_row).
                middle: if k == sam_domain::layouts::BarKind::LevelOfEffort && !styled { 5 } else { bar.middle_shape },
                ends: if styled { [end(&bar.start), end(&bar.end)] } else { [None, None] },
            }
        })
.collect()
}

/// What the standard Text/Logo fields ([project_name], [page_number],...) print on one page.
pub struct Fields<'a> {
    pub project: &'a str,
    pub project_id: &'a str,
    pub layout: &'a str,
    pub filter: &'a str,
    pub data_date: &'a str,
    /// The first start and the last finish of the whole project, not only of what is printed.
    pub span: (&'a str, &'a str),
    pub date: &'a str,
    pub time: &'a str,
    pub page: usize,
    pub pages: usize,
}
const PAGE_LINE: &str = "Page [page_number] of [total_pages]";
/// A Text/Logo line with the standard fields filled in; a field SAM does not know prints nothing.
pub fn fill_fields(text: &str, f: &Fields) -> String {
    let mut out = String::new();
    // The standard page number line speaks SAM's language, as `expand` has it; a line a person wrote stays.
    let mut rest = if text == PAGE_LINE { tr(text) } else { text };
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let value = match after[..close].trim().to_ascii_lowercase().as_str() {
            "project_name" | "project" => f.project.to_owned(),
            "project_id" => f.project_id.to_owned(),
            "layout_name" => f.layout.to_owned(),
            "filter_list" => f.filter.to_owned(),
            "data_date" => display_date(f.data_date, false),
            "project_start" => display_date(f.span.0, false),
            "project_finish" => display_date(f.span.1, false),
            "program" => format!("SAM Scheduler {}", env!("CARGO_PKG_VERSION")),
            "date" => f.date.to_owned(),
            "time" => f.time.to_owned(),
            "page_number" | "page" => f.page.to_string(),
            "total_pages" | "pages" => f.pages.to_string(),
            _ => String::new(),
        };
        out.push_str(&value);
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// A picture a header or footer prints: its pixel size and the file's own bytes, which the PDF carries as they are
/// (a JPEG as DCT data, a PNG's image data with its PNG predictor).
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    pub jpeg: bool,
    /// Colour components: 1 grey, 3 RGB, 4 CMYK (JPEG only).
    pub components: u8,
}
fn jpeg_picture(b: &[u8]) -> Option<Picture> {
    if b.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let marker = b[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let s = b.get(i + 4..i + 10)?;
            let height = u32::from(u16::from_be_bytes([s[1], s[2]]));
            let width = u32::from(u16::from_be_bytes([s[3], s[4]]));
            let components = s[5];
            return (width > 0 && height > 0 && matches!(components, 1 | 3 | 4)).then(|| Picture { width, height, data: b.to_vec(), jpeg: true, components });
        }
        i += 2 + len;
    }
    None
}
fn png_picture(b: &[u8]) -> Option<Picture> {
    if b.get(..8)? != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let (mut i, mut width, mut height, mut components) = (8, 0, 0, 0u8);
    let mut data = Vec::new();
    while i + 8 <= b.len() {
        let len = u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize;
        let kind = b.get(i + 4..i + 8)?;
        let body = b.get(i + 8..i + 8 + len)?;
        match kind {
            b"IHDR" => {
                width = u32::from_be_bytes(body.get(0..4)?.try_into().ok()?);
                height = u32::from_be_bytes(body.get(4..8)?.try_into().ok()?);
                // 8-bit grey or RGB, not interlaced: the PDF reads its image data as it is. Others are not printed.
                let (depth, colour, interlace) = (*body.get(8)?, *body.get(9)?, *body.get(12)?);
                if depth != 8 || interlace != 0 {
                    return None;
                }
                components = match colour {
                    0 => 1,
                    2 => 3,
                    _ => return None,
                };
            }
            b"IDAT" => data.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        i += 12 + len;
    }
    (width > 0 && height > 0 && components > 0 && !data.is_empty()).then_some(Picture { width, height, data, jpeg: false, components })
}
/// A picture file as printable: JPEG, or 8-bit grey or RGB PNG without transparency. None for anything else.
pub fn read_picture(path: &str) -> Option<Picture> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 16 << 20 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    jpeg_picture(&bytes).or_else(|| png_picture(&bytes))
}

/// The marks of one header or footer: its sections side by side in their share of the width, each section's
/// content, divider lines when shown and a frame around the band.
#[allow(clippy::too_many_arguments)]
fn band_marks(marks: &mut Vec<Mark>, band: &Band, area: [f32; 4], fields: &Fields, legend: &[LegendBar], pictures: &BTreeMap<String, (usize, u32, u32)>) {
    let [x, y, w, h] = area;
    let total: f32 = band.sections.iter().map(|s| f32::from(s.width.max(1))).sum::<f32>().max(1.);
    let mut left = x;
    for (k, section) in band.sections.iter().enumerate() {
        let sw = w * f32::from(section.width.max(1)) / total;
        marks.push(Mark::Clip { x: left, y, w: sw, h });
        section_marks(marks, &section.content, [left, y, sw, h], fields, legend, pictures);
        marks.push(Mark::EndClip);
        left += sw;
        if band.dividers && k + 1 < band.sections.len() {
            marks.push(Mark::Line { points: vec![[left, y], [left, y + h]], color: FRAME, width: 0.5, dashed: false });
        }
    }
    marks.push(Mark::Line { points: vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]], color: FRAME, width: 0.6, dashed: false });
}

fn section_marks(marks: &mut Vec<Mark>, content: &SectionContent, area: [f32; 4], fields: &Fields, legend: &[LegendBar], pictures: &BTreeMap<String, (usize, u32, u32)>) {
    let [x, y, w, h] = area;
    let text = |marks: &mut Vec<Mark>, tx: f32, ty: f32, size: f32, bold: bool, s: &str| {
        if !s.is_empty() {
            marks.push(Mark::Text { x: tx, y: ty, size, bold, italic: false, color: INK, text: s.to_owned() });
        }
    };
    match content {
        SectionContent::None | SectionContent::NetworkLegend => {}
        SectionContent::Text { html } => {
            // Text/Logo: The standard paragraphs, each wrapped to the section and aligned as written.
            let mut at = y + 2.;
            for p in sam_domain::page_setup::paragraphs(html) {
                let size = p.size.clamp(4., 48.);
                for line in wrap_text(&fill_fields(&p.text, fields), size, p.bold, w - 8., 40) {
                    at += size * 1.15;
                    if at > y + h {
                        return;
                    }
                    let tw = text_width(&line, size, p.bold);
                    let tx = match p.align {
                        sam_domain::page_setup::Align::Left => x + 4.,
                        sam_domain::page_setup::Align::Center => x + (w - tw) / 2.,
                        sam_domain::page_setup::Align::Right => x + w - 4. - tw,
                    };
                    marks.push(Mark::Text { x: tx, y: at, size, bold: p.bold, italic: p.italic, color: INK, text: line });
                }
            }
        }
        SectionContent::GanttLegend => {
            // Gantt Chart Legend: a swatch and the bar's name, filled column by column with as many rows as the
            // section's height holds (the standard legend rows: two in its half-inch footer), then the next column; a column
            // 18). The 25.12 release: the footer's first row shows the 1st and 3rd bars
            // listed ([Actual Work, Critical Remaining Work]; [Actual Work, Milestone] with Remaining Work unticked;
            // Actual Level of Effort in the first column, a cut "P..." starting the second at the section's edge.
            let (row_h, col_w) = (12., 118.);
            let per_col = (((h - 4.) / row_h).floor() as usize).max(1);
            for (i, LegendBar { name, color, marker, middle, ends }) in legend.iter().enumerate() {
                let (cx, cy) = (x + 4. + (i / per_col) as f32 * col_w, y + 3. + (i % per_col) as f32 * row_h);
                if cx + 20. > x + w {
                    break;
                }
                if *marker {
                    let (mx, my, r) = (cx + 9., cy + row_h / 2., 2.8);
                    marks.push(Mark::Shape { points: vec![[mx, my - r], [mx + r, my], [mx, my + r], [mx - r, my]], fill: *color });
                } else {
                    let mid = cy + row_h / 2.;
                    if let Some((a, b)) = crate::bar_style::middle_extent(*middle, -2.5, 2.5) {
                        marks.push(Mark::Rect { x: cx, y: mid + a, w: 20., h: b - a, fill: *color });
                    }
                    for (end, ex) in ends.iter().zip([cx, cx + 20.]) {
                        if let Some((code, color)) = end {
                            marks.push(Mark::Shape { points: end_points(*code, ex, mid, 2.6, 3.), fill: *color });
                        }
                    }
                }
                text(marks, cx + 25., cy + row_h / 2. + 2.2, 6.5, false, &fit_text(name, 6.5, false, (col_w - 30.).min(x + w - cx - 27.)));
            }
        }
        SectionContent::RevisionBox { title, rows } => {
            // Revision Box: the title over Date, Revision, Checked and Approved (the standard column shares 16, 52, 16, 16).
            let row_h = 9.;
            let shares = [0.16, 0.52, 0.16, 0.16];
            let size = 6.5;
            let mut at = y;
            let tw = text_width(title, size, true);
            text(marks, x + (w - tw) / 2., at + row_h - 2.5, size, true, title);
            at += row_h;
            marks.push(Mark::Line { points: vec![[x, at], [x + w, at]], color: FRAME, width: 0.4, dashed: false });
            let heads = ["Date", "Revision", "Checked", "Approved"];
            let mut cx = x;
            let mut edges = Vec::new();
            for (head, share) in heads.iter().zip(shares) {
                let cw = w * share;
                let hw = text_width(head, size, false);
                text(marks, cx + (cw - hw) / 2., at + row_h - 2.5, size, false, head);
                cx += cw;
                edges.push(cx);
            }
            at += row_h;
            marks.push(Mark::Line { points: vec![[x, at], [x + w, at]], color: FRAME, width: 0.4, dashed: false });
            let mut k = 0;
            while at + row_h <= y + h + 0.01 {
                if let Some(r) = rows.get(k) {
                    let mut cx = x;
                    for (value, share) in [&r.date, &r.revision, &r.checked, &r.approved].into_iter().zip(shares) {
                        let cw = w * share;
                        text(marks, cx + 2., at + row_h - 2.5, size, false, &clip_text(value, size, false, cw - 4.));
                        cx += cw;
                    }
                }
                at += row_h;
                marks.push(Mark::Line { points: vec![[x, at], [x + w, at]], color: GRID, width: 0.3, dashed: false });
                k += 1;
            }
            for edge in edges.iter().take(3) {
                marks.push(Mark::Line { points: vec![[*edge, y + row_h], [*edge, at]], color: FRAME, width: 0.4, dashed: false });
            }
        }
        SectionContent::Picture { path, resize } => {
            let Some((index, pw, ph)) = pictures.get(path).copied() else { return };
            let (pw, ph) = (pw as f32 * PX_PT, ph as f32 * PX_PT);
            let room = (w - 4., h - 4.);
            let scale = if *resize { (room.0 / pw).min(room.1 / ph) } else { 1. };
            let (dw, dh) = (pw * scale, ph * scale);
            marks.push(Mark::Picture { x: x + (w - dw) / 2., y: y + (h - dh) / 2., w: dw, h: dh, index });
        }
    }
}

/// The outline of endpoint shape `code` centred at (cx, cy), `w` wide and `h` tall each side (bar_style.rs draws
/// the same shapes on screen; the stroked and starred ones print as their nearest filled shape).
fn end_points(code: u8, cx: f32, cy: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    let p = |x: f32, y: f32| [cx + x * w, cy + y * h];
    match code {
        1 | 16 => vec![p(-1., 5. / 6.), p(0., -1.), p(1., 5. / 6.)],
        2 | 17 => vec![p(-1., -5. / 6.), p(1., -5. / 6.), p(0., 1.)],
        3 => vec![p(-0.3, -1.), p(0.3, -1.), p(0.3, 1.), p(-0.3, 1.)],
        5 => vec![p(-0.4, -1.), p(0.4, -1.), p(0.4, 0.1), p(1., 0.1), p(0., 1.), p(-1., 0.1), p(-0.4, 0.1)],
        6 => vec![p(-0.4, 1.), p(0.4, 1.), p(0.4, -0.1), p(1., -0.1), p(0., -1.), p(-1., -0.1), p(-0.4, -0.1)],
        10 | 19 => (0..12).map(|k| {
            let a = k as f32 * std::f32::consts::TAU / 12.;
            [cx + w * a.cos(), cy + w * a.sin()]
        }).collect(),
        11 | 20 => vec![[cx - 0.8 * w, cy - 0.8 * w], [cx + 0.8 * w, cy - 0.8 * w], [cx + 0.8 * w, cy + 0.8 * w], [cx - 0.8 * w, cy + 0.8 * w]],
        12 | 14 => vec![p(-0.8, -1.), p(1., 0.), p(-0.8, 1.)],
        13 | 15 => vec![p(0.8, -1.), p(-1., 0.), p(0.8, 1.)],
        26 => vec![p(-1., 0.), p(-0.5, -1.), p(0.5, -1.), p(1., 0.), p(0.5, 1.), p(-0.5, 1.)],
        _ => vec![p(-1., 0.), p(0., -1.), p(1., 0.), p(0., 1.)],
    }
}

/// A printout laid out: the page cut, the frame of every page, each page's marks and the pictures they print.
pub struct Laid {
    pub plan: Plan,
    pub frame: Frame,
    pub pages: Vec<Vec<Mark>>,
    pub pictures: Vec<Picture>,
}

/// Where the project was made, when that was in a class (lang::sign_with): in small letters under the page, in its margin.
fn sign(marks: &mut Vec<Mark>, x: f32, page_h: f32) {
    if let Some(words) = crate::lang::signature() { marks.push(Mark::Text { x, y: page_h - 13., size: 6.5, bold: false, italic: false, color: [0x5b, 0x6b, 0x78], text: words }); }
}

/// Lay out every page of the printout as marks.
/// Group and Sort's Page Break (r30): a printed page starts at each band of a level that has it ticked. A band's heading
/// keeps the headings directly above it (the bands it opens under) on its page, so no page ends on a heading alone.
fn level_page_breaks(lines: &[Line], ticked: impl Fn(usize) -> bool) -> Vec<usize> {
    let marked = |l: &Line| l.group && l.level.is_some_and(&ticked);
    let mut out: Vec<usize> = lines
.iter()
.enumerate()
.filter(|(_, l)| marked(l))
.map(|(i, _)| {
            let mut start = i;
            while start > 0 && lines[start - 1].group {
                start -= 1;
            }
            start
        })
.filter(|start| *start > 0)
.collect();
    out.dedup();
    out
}

pub fn lay_out(job: &Job, setup: &PageSetup) -> Result<Laid, String> {
    let rows = visible_rows(job.rows, job.collapsed);
    let (g, sheet, _, _) = sheet_of(job, &rows, setup);
    let mut plan = plan_sheet(rows.len(), &sheet, setup)?;
    let table = table_numbered(&rows, job.report, &job.rows.calendar_spans, setup.fields_after, &job.rows.outline);
    let mut breaks: Vec<usize> = Vec::new();
    if setup.break_on_group {
        // Break Page Every Group: each heading of the first group level starts a new page.
        let top = table.lines.iter().filter(|l| l.group).map(|l| l.depth).min();
        breaks.extend(table.lines.iter().enumerate().filter(|(_, l)| l.group && Some(l.depth) == top).map(|(i, _)| i));
    }
    if let Some(report) = job.report {
        breaks.extend(level_page_breaks(&table.lines, |level| report.layout.group_by.get(level).is_some_and(|g| g.page_break)));
    }
    if !breaks.is_empty() {
        breaks.sort_unstable();
        breaks.dedup();
        plan.break_at(&breaks)?;
    }
    let page_frame = frame(setup)?;
    let titles = table.titles();
    let (head_h, row_h, font) = (sheet.head_h, table.row_h, table.font);
    let px_day = plan.px_day;
    let draw_table = setup.part != Part::ChartOnly;
    let draw_chart = setup.part != Part::TableOnly && g.first.is_some();
    let widths: Vec<f32> = if draw_table { table.columns.iter().map(|c| c.width).collect() } else { Vec::new() };
    let (offsets, ends) = if draw_table { plan.split_chart(&widths, draw_chart)? } else { (Vec::new(), Vec::new()) };
    // Pictures the header and footer print, read once.
    let mut pictures = Vec::new();
    let mut picture_index: BTreeMap<String, (usize, u32, u32)> = BTreeMap::new();
    for band in [&setup.header_band, &setup.footer_band].into_iter().flatten() {
        for section in &band.sections {
            if let SectionContent::Picture { path, .. } = &section.content
                && !picture_index.contains_key(path)
                && let Some(p) = read_picture(path)
            {
                picture_index.insert(path.clone(), (pictures.len(), p.width, p.height));
                pictures.push(p);
            }
        }
    }
    let legend = legend(job.gantt);
    let pages = plan.pages();
    let lines_on = job.gantt.relationship_lines.unwrap_or(job.relationship_lines);
    let chart_px = g.days * px_day;
    let (major_size, minor_size) = (font.max(6.), (font - 0.5).max(5.5));
    let mut tick_list = match (draw_chart, g.first) {
        // Measured in the PDF's own fonts, so printed labels never collide either.
        (true, Some(first)) => ticks_with(first, g.days, chart_px, &job.gantt.timescale, &|s: &str, major: bool| if major { text_width(s, major_size, true) } else { text_width(s, minor_size, false) }, &job.rows.tick_sources),
        _ => Vec::new(),
    };
    if let (true, Some(first), true) = (draw_chart, g.first, job.gantt.timescale.ordinal) {
        crate::gantt_bars::apply_ordinal(&mut tick_list, first, g.days, chart_px, &job.rows.tick_sources, &|s: &str, _| text_width(s, minor_size, false));
    }
    let row_index: BTreeMap<&str, usize> = rows.iter().enumerate().map(|(i, r)| (r.id.as_str(), i)).collect();
    let shapes: Vec<_> = if draw_chart {
        rows.iter().map(|r| plan_row(r, job.rows, job.gantt, &|d| g.x(d, px_day))).collect()
    } else {
        Vec::new()
    };
    // Bars are planned for the screen's 28-point rows; the printed row scales them.
    let ys = row_h / ROW_H;
    let label_size = (font - 0.5).max(5.);
    let tick_x = |t: &crate::gantt_bars::Tick| g.table + CHART_PAD + t.at_minutes as f32 / 1440. * px_day;
    let data_date_x = g.x(&job.rows.data_date, px_day);
    let options = &job.gantt.options;
    let data_date_color = crate::compat_pickers::parse_hex(&options.data_date_color).unwrap_or([0xC7, 0x76, 0x32]);
    let column_x: Vec<f32> = table.columns.iter().scan(0., |x, c| { let at = *x; *x += c.width; Some(at) }).collect();
    let [bx, by, bw, bh] = page_frame.body;
    let mut out = Vec::with_capacity(pages);
    for n in 0..pages {
        let (across, down) = plan.position(setup.order, n);
        let first_row = plan.starts.get(down).copied().unwrap_or(rows.len());
        let last_row = plan.starts.get(down + 1).copied().unwrap_or(rows.len()).min(rows.len());
        let x_off = offsets.get(across).copied().unwrap_or(across as f32 * plan.page_sheet_w);
        let mut marks = Vec::new();
        // Header and footer: The standard sections, or SAM's one-line text.
        let fields = Fields { project: job.project, project_id: job.project_id, layout: job.layout_name, filter: &job.filter, data_date: &job.rows.data_date, span: (&job.span.0, &job.span.1), date: job.printed, time: job.time, page: n + 1, pages };
        for (band, text, area, header) in [(&setup.header_band, &setup.header, page_frame.header, true), (&setup.footer_band, &setup.footer, page_frame.footer, false)] {
            let Some(area) = area else { continue };
            match band {
                Some(band) if band.include_on.prints_on(n + 1, pages) => band_marks(&mut marks, band, area, &fields, &legend, &picture_index),
                Some(_) => {}
                None => {
                    let line = fit_text(&expand(text, job.project, n + 1, pages, job.printed), if header { 9. } else { 8. }, false, area[2]);
                    let y = if header { area[1] + 11. } else { area[1] + area[3] - 4. };
                    marks.push(Mark::Text { x: area[0], y, size: if header { 9. } else { 8. }, bold: header, italic: false, color: INK, text: line });
                }
            }
        }
        // The body: clipped to its box, drawn in sheet points.
        let mut pen = Pen { marks: Vec::new(), ox: bx - x_off * plan.scale, oy: by, s: plan.scale };
        // A table page shows no chart; a chart page shows no table.
        let clip_w = match ends.get(across).copied().flatten() {
            Some(end) => bw.min((end - x_off) * plan.scale),
            None => bw,
        };
        pen.marks.push(Mark::Clip { x: bx, y: by, w: clip_w, h: bh });
        let sheet_w = plan.sheet_w;
        let bottom = head_h + (last_row - first_row) as f32 * row_h;
        // Column headings and timescale, repeated on every page.
        // The standard behaviour prints the heading row on white, in plain ink, not on a grey fill.
        let head_fill = setup.heading_color.as_deref().and_then(crate::compat_pickers::parse_hex);
        pen.rect(0., 0., sheet_w, head_h, head_fill.unwrap_or([255, 255, 255]));
        // White words on a dark heading, ink on a light one.
        let head_ink = head_fill.filter(|[r, g, b]| 0.299 * f32::from(*r) + 0.587 * f32::from(*g) + 0.114 * f32::from(*b) < 140.).map_or(INK, |_| [255, 255, 255]);
        if draw_table {
            for ((column, lines), x) in table.columns.iter().zip(&titles).zip(&column_x) {
                if table.sheet.is_some() && column.title.is_empty() && column.signs == Some(ActivityColumn::Indicators) {
                    // Project's blue "i".
                    let (disc, parts) = crate::task_sheet::information();
                    let (r, cx) = ((font * 0.62).min(column.width / 2. - 1.), x + column.width / 2.);
                    let cy = r + 2.5;
                    pen.shape(&(0..24).map(|n| (n as f32 * std::f32::consts::TAU / 24.).sin_cos()).map(|(s, c)| [cx + c * r, cy + s * r]).collect::<Vec<_>>(), disc);
                    for (points, color) in parts { pen.shape(&points.iter().map(|p| [cx + (p[0] - 0.5) * 2. * r, cy + (p[1] - 0.5) * 2. * r]).collect::<Vec<_>>(), color); }
                    continue;
                }
                // The standard behaviour sets the heading's words from the top of the heading row.
                let top = 1.;
                // A word of the heading that is wider than its column prints smaller, not cut.
                let heavy = head_fill.is_some() || table.sheet.is_none();
                let longest = column.title.split(' ').max_by(|a, b| text_width(a, font, heavy).total_cmp(&text_width(b, font, heavy))).unwrap_or_default();
                let small = shrunk(longest, font, heavy, column.width - 6.);
                let smaller = (small < font || !heavy).then(|| wrap_text(&column.title, small, heavy, column.width - 5.5, 3));
                let (font, lines) = (small, smaller.as_ref().unwrap_or(lines));
                for (k, line) in lines.iter().enumerate() {
                    let y = top + (k + 1) as f32 * (font + 1.5) - 1.;
                    let w = text_width(line, font, head_fill.is_some());
                    let at = match column.align {
                        ColumnAlign::Right => x + column.width - 3. - w,
                        ColumnAlign::Center => x + (column.width - w) / 2.,
                        ColumnAlign::Left => x + 3.,
                    };
                    pen.text(at, y, font, head_fill.is_some(), head_ink, line);
                }
            }
        }
        if draw_chart {
            // Two tiers: the coarser period over the finer one, a line between them; the years over them and the weekday letters under
            // them when the layout has those rows.
            let low = if job.gantt.timescale.three_lines { TIER_H } else { 0. };
            let years_h = if job.gantt.timescale.shows_years() { head_h - low - 2. * TIER_H } else { 0. };
            let minute_x = |minutes: i64| g.table + CHART_PAD + minutes as f32 / 1440. * px_day;
            if let Some(first) = g.first.filter(|_| years_h > 0.) {
                let years = crate::gantt_bars::year_line(first, g.days);
                for (i, (minutes, year)) in years.iter().enumerate() {
                    let (x, end) = (minute_x(*minutes), years.get(i + 1).map_or(sheet_w, |n| minute_x(n.0)));
                    let w = text_width(year, major_size, head_fill.is_some());
                    if end - x > w + 4. { pen.text(x + (end - x - w) / 2., years_h - 3., major_size, head_fill.is_some(), head_ink, year); }
                    if i > 0 { pen.line(&[[x, 0.], [x, years_h]], [153, 161, 168], 0.4, false); }
                }
                pen.line(&[[g.table, years_h], [sheet_w, years_h]], [153, 161, 168], 0.4, false);
            }
            if let Some(first) = g.first.filter(|_| low > 0.) {
                for (minutes, letter) in crate::gantt_bars::weekday_line(first, g.days, chart_px, &|s: &str, _| text_width(s, minor_size, false)) {
                    pen.text(minute_x(minutes) + 1.5, head_h - 3., minor_size, false, head_ink, &letter);
                }
                pen.line(&[[g.table, head_h - low], [sheet_w, head_h - low]], [153, 161, 168], 0.4, false);
            }
            let tiers_end = head_h - low;
            // The standard behaviour prints each label centred in its cell, in plain weight.
            for (i, t) in tick_list.iter().enumerate() {
                let x = tick_x(t);
                let end = |major: bool| tick_list[i + 1..].iter().find(|n| !major || !n.major.is_empty()).map_or(sheet_w, tick_x);
                for (major, text, size, y) in [(true, &t.major, major_size, tiers_end - TIER_H - 3.), (false, &t.minor, minor_size, tiers_end - 3.)] {
                    let w = text_width(text, size, false);
                    let room = end(major) - x;
                    let at = if room > w + 4. { x + (room - w) / 2. } else { x + 2. };
                    pen.text(at, y, size, head_fill.is_some(), head_ink, text);
                }
            }
            pen.line(&[[g.table, tiers_end - TIER_H], [sheet_w, tiers_end - TIER_H]], [153, 161, 168], 0.4, false);
            for t in &tick_list {
                let x = tick_x(t);
                pen.line(&[[x, if t.major.is_empty() { tiers_end - TIER_H } else { years_h }], [x, tiers_end]], [153, 161, 168], 0.4, false);
            }
        }
        pen.line(&[[0., head_h], [sheet_w, head_h]], [115, 122, 128], 0.6, false);
        // Rows: band fills, then grid lines, then the table's text.
        for (slot, i) in (first_row..last_row).enumerate() {
            let line = &table.lines[i];
            if line.group {
                // A band prints in its level's colour across table and chart; a heading without one in light grey.
                pen.rect(0., head_h + slot as f32 * row_h, sheet_w, row_h, line.band.unwrap_or([0xE4, 0xE8, 0xEC]));
            }
        }
        if draw_table {
            if setup.grid_lines {
                // The standard Grid Lines (Options tab): under every row and between the table's columns.
                for slot in 0..=(last_row - first_row) {
                    let y = head_h + slot as f32 * row_h;
                    pen.line(&[[0., y], [g.table, y]], GRID, 0.3, false);
                }
                // A band's title runs across the empty cells after it, and no column line runs through it.
                for (k, x) in column_x.iter().enumerate().skip(1) {
                    pen.line(&[[*x, 0.], [*x, head_h]], GRID, 0.3, false);
                    for (slot, line) in table.lines[first_row..last_row].iter().enumerate() {
                        let titled = table.sheet.is_none() && line.group && line.cells.iter().enumerate().skip(1).find(|(_, text)| !text.is_empty()).is_none_or(|(first, _)| k < first);
                        if titled { continue; }
                        let y = head_h + slot as f32 * row_h;
                        pen.line(&[[*x, y], [*x, y + row_h]], GRID, 0.3, false);
                    }
                }
            }
            pen.line(&[[g.table, 0.], [g.table, bottom]], [115, 122, 128], 0.5, false);
            for (slot, i) in (first_row..last_row).enumerate() {
                let line = &table.lines[i];
                // A band prints in the layout's Levels font (face as Helvetica, size, bold, italic, colour), else bold
                // in white or ink by the band's darkness.
                let (bold, italic) = line.font.as_ref().filter(|_| line.group).map_or((line.group, false), |f| (f.bold, f.italic));
                let color = match line.font.as_ref().filter(|_| line.group).and_then(|f| crate::compat_pickers::parse_hex(&f.color)) {
                    Some(ink) => ink,
                    None if line.group && line.band.is_some_and(light_text_on) => WHITE,
                    None => INK,
                };
                let size = line.font.as_ref().filter(|_| line.group).map_or(font, |f| (f32::from(f.size) * 0.75).clamp(5., row_h - 2.));
                let baseline = head_h + slot as f32 * row_h + row_h / 2. + size * 0.35;
                let indent = (line.depth.min(if table.sheet.is_some() { 12 } else { 8 }) as f32) * 6.;
                if line.group && table.sheet.is_none() {
                    // The title runs from the first column across the empty cells after it.
                    let span_end = line.cells.iter().enumerate().skip(1).find(|(_, t)| !t.is_empty()).map_or(g.table, |(k, _)| column_x[k]);
                    pen.styled_text(3. + indent, baseline, size, (bold, italic), color, &clip_text(&line.title, size, bold, span_end - 6. - indent));
                }
                for (k, cell) in line.cells.iter().enumerate() {
                    if cell.is_empty() || (line.group && k == 0 && table.sheet.is_none()) {
                        continue;
                    }
                    let column = &table.columns[k];
                    if let Some(signs) = column.signs.map(|c| crate::task_sheet::signs(c, cell)) {
                        let side = (font + 1.).min(row_h - 2.);
                        let mut x = column_x[k] + ((column.width - signs.len() as f32 * (side + 1.) + 1.) / 2.).max(1.);
                        let y = head_h + slot as f32 * row_h + (row_h - side) / 2.;
                        for (points, color) in signs.iter().flat_map(|sign| { let at = x; x += side + 1.; sign.iter().map(move |(points, color)| (points.iter().map(|p| [at + p[0] * side, y + p[1] * side]).collect::<Vec<_>>(), *color)) }).collect::<Vec<_>>() {
                            pen.shape(&points, color);
                        }
                        continue;
                    }
                    let pad = if k == table.sheet.unwrap_or(0) { indent } else { 0. };
                    if !line.group && column.ids {
                        let (size, lines) = fit_ids(cell, font, column.width - 6., row_h - 1.5);
                        let step = size * 1.08;
                        let mut y = head_h + slot as f32 * row_h + (row_h - step * lines.len() as f32) / 2. + size * 0.88;
                        for text in &lines {
                            pen.text(column_x[k] + 3., y, size, false, color, text);
                            y += step;
                        }
                        continue;
                    }
                    let size = if column.whole { shrunk(cell, size, bold, column.width - 6. - pad) } else { size };
                    let shown = if table.sheet.is_some() { fit_text(cell, size, bold, column.width - 6. - pad) } else { clip_text(cell, size, bold, column.width - 6. - pad) };
                    let w = text_width(&shown, size, bold);
                    let at = match column.align {
                        ColumnAlign::Right => column_x[k] + column.width - 3. - w,
                        ColumnAlign::Center => column_x[k] + (column.width - w) / 2.,
                        ColumnAlign::Left => column_x[k] + 3. + pad,
                    };
                    pen.styled_text(at, baseline, size, (bold, italic), color, &shown);
                }
            }
        }
        if draw_chart {
            // The standard sight lines from Bar Chart Options, its defaults included: dotted, every month and every 5 rows, as the
            // screen draws them.
            if let Some(first) = g.first {
                let anchors = sam_domain::layouts::TimescaleAnchors {
                    project_start: Some(first.date()),
                    project_finish: None,
                    data_date: when(&job.rows.data_date).map(|d| d.date()),
                    today: crate::date_picker::local_today(),
                    week_start: crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week()),
                };
                for (at, major, style) in crate::bar_chart_options::vertical_lines_with(options, first, g.days, &anchors, &job.rows.tick_sources.shift_starts) {
                    let x = g.table + CHART_PAD + at as f32 / 1440. * px_day;
                    pen.line(&[[x, head_h], [x, bottom]], SIGHT, if major { 0.6 } else { 0.4 }, style != LineStyle::Solid);
                }
            }
            if let Some((every, style)) = options.minor_rows {
                for (slot, i) in (first_row..last_row).enumerate() {
                    if (i + 1) % usize::from(every.max(1)) == 0 {
                        let y = head_h + (slot + 1) as f32 * row_h;
                        pen.line(&[[g.table, y], [sheet_w, y]], SIGHT, 0.4, style != LineStyle::Solid);
                    }
                }
            }
            // The data date line in Bar Chart Options' colour, width and style.
            if let Some(x) = g.first.filter(|_| job.gantt.task_bars).and_then(|_| rows.iter().filter(|r| !r.group && !r.start.is_empty()).map(|r| r.start.as_str()).min()).and_then(|start| g.x(start, px_day)) {
                // Microsoft Project's line where the project starts, and none at the status date.
                pen.line(&[[x, head_h], [x, bottom]], crate::compat_pickers::parse_hex(sam_domain::task_sheet::START_LINE).unwrap_or(SIGHT), 0.6, false);
            }
            if let Some(x) = data_date_x.filter(|_| !job.gantt.task_bars) {
                pen.line(&[[x, head_h], [x, bottom]], data_date_color, f32::from(options.data_date_width).max(1.) * 0.75, options.data_date_style != LineStyle::Solid);
            }
            // Relationship lines, clipped below the heading.
            if lines_on {
                let critical_line = rgb8(crate::gantt_bars::parse_color(&job.gantt.resolved(sam_domain::layouts::BarKind::Critical).color));
                pen.clip(g.table, head_h, sheet_w - g.table, bottom - head_h);
                // The critical path's own links stand out in the critical bars' colour, as planners read them, and lie over the others.
                let is_critical = |pred: &str, succ: &str| row_index.get(pred).zip(row_index.get(succ)).is_some_and(|(&p, &s)| rows[p].critical && rows[s].critical && !rows[p].actual_finish);
                let (critical, plain): (Vec<_>, Vec<_>) = job.rows.links.iter().enumerate().partition(|(_, (pred, succ))| is_critical(pred, succ));
                for (k, (pred, succ)) in plain.into_iter().chain(critical) {
                    let (Some(&p), Some(&s)) = (row_index.get(pred.as_str()), row_index.get(succ.as_str())) else { continue };
                    let on_page = |i: usize| i >= first_row && i < last_row;
                    if !on_page(p) && !on_page(s) {
                        continue;
                    }
                    if job.gantt.task_bars {
                        let ends = job.rows.link_ends.get(k).copied().unwrap_or_default();
                        let bar = |i: usize| shapes[i].iter().find(|s| matches!(s.kind, sam_domain::layouts::BarKind::Planned | sam_domain::layouts::BarKind::LevelOfEffort | sam_domain::layouts::BarKind::Milestone)).map(|s| (s.x0, s.x1, s.diamond));
                        let (Some(before), Some(after)) = (bar(p), bar(s)) else { continue };
                        let y = |i: usize| head_h + (i as f32 - first_row as f32) * row_h + row_h / 2.;
                        let from = if ends.from_finish { before.1 } else { before.0 };
                        let to = if !ends.to_start { after.1 } else if after.2 { after.0 - 3. } else { after.0 };
                        let link = crate::task_sheet::drop_link([from, y(p)], [to, y(s)], ends, row_h, 6. * ys, 3.2);
                        let blue = crate::compat_pickers::parse_hex(sam_domain::task_sheet::LINK).unwrap_or(INK);
                        pen.line(&link.line, blue, 0.6, false);
                        if on_page(s) { pen.shape(&link.head, blue); }
                        continue;
                    }
                    let Some(from) = shapes[p].iter().map(|s| s.x1).reduce(f32::max) else { continue };
                    let Some(to) = shapes[s].iter().map(|s| s.x0).reduce(f32::min) else { continue };
                    let y = |i: usize| head_h + (i as f32 - first_row as f32) * row_h + row_h / 2.;
                    let style = line_style(job.rows, job.gantt, pred, succ);
                    let mid = (from + 4.).min(to.max(from));
                    let color = if is_critical(pred, succ) && !style.dashed { critical_line } else { [77, 89, 102] };
                    pen.line(&[[from, y(p)], [mid, y(p)], [mid, y(s)], [to, y(s)]], color, style.width * 0.6, style.dashed);
                    // An arrowhead says which way the link runs: into the successor's bar, or down onto it where the line has no room beside it.
                    if on_page(s) {
                        let (long, half) = (3.6, 1.7);
                        let tip = if (to - mid).abs() >= long {
                            let back = to - long * (to - mid).signum();
                            [[to, y(s)], [back, y(s) - half], [back, y(s) + half]]
                        } else {
                            let way = (y(s) - y(p)).signum();
                            let at = y(s) - way * ROW_H * ys * 0.22;
                            [[to.max(mid), at], [to.max(mid) - half, at - way * long], [to.max(mid) + half, at - way * long]]
                        };
                        pen.shape(&tip, color);
                    }
                }
                pen.marks.push(Mark::EndClip);
            }
            // Bars.
            for (slot, i) in (first_row..last_row).enumerate() {
                let centre = head_h + slot as f32 * row_h + row_h / 2.;
                for shape in &shapes[i] {
                    let (y0, y1) = (shape.y0 * ys, shape.y1 * ys);
                    let fill = rgb8(shape.color);
                    if shape.diamond {
                        let (mid, half) = (shape.x0, (y1 - y0) / 2. + 1.);
                        let cy = centre + (y0 + y1) / 2.;
                        // Each marker prints in its own shape (GANTT-3).
                        let points: Vec<[f32; 2]> = match shape.shape {
                            BarShape::TriangleUp => vec![[mid, cy - half], [mid + half, cy + half], [mid - half, cy + half]],
                            BarShape::TriangleDown => vec![[mid - half, cy - half], [mid + half, cy - half], [mid, cy + half]],
                            BarShape::Circle => (0..16).map(|k| {
                                let a = k as f32 * std::f32::consts::TAU / 16.;
                                [mid + half * a.cos(), cy + half * a.sin()]
                            }).collect(),
                            _ => vec![[mid, cy - half], [mid + half, cy], [mid, cy + half], [mid - half, cy]],
                        };
                        pen.shape(&points, fill);
                    } else if shape.styled {
                        // The standard Bar Style: the bar's shape between its start and
                        // finish endpoints, each endpoint in its own shape and colour (patterns print solid).
                        if let Some((a, b)) = crate::bar_style::middle_extent(shape.middle_shape, y0, y1) {
                            for (from, to, thin) in crate::gantt_bars::neck_segments(shape.x0, shape.x1, &shape.neck) {
                                let t = if thin { crate::gantt_bars::neck_thickness(b - a) } else { b - a };
                                pen.rect(from, centre + (a + b - t) / 2., to - from, t, if thin { crate::gantt_bars::neck_color(fill) } else { fill });
                            }
                        }
                        let (hw, hh) = (3.5 * ys.max(0.5), (y1 - y0).max(4.) * 0.6);
                        let mid = centre + (y0 + y1) / 2.;
                        for (end, x) in [(shape.start, shape.x0), (shape.end, shape.x1)] {
                            if let Some((code, color, _)) = end {
                                pen.shape(&end_points(code, x, mid, hw, hh), rgb8(color));
                            }
                        }
                    } else {
                        for (from, to, thin) in crate::gantt_bars::neck_segments(shape.x0, shape.x1, &shape.neck) {
                            let t = if thin { crate::gantt_bars::neck_thickness(y1 - y0) } else { y1 - y0 };
                            pen.rect(from, centre + (y0 + y1 - t) / 2., to - from, t, if thin { crate::gantt_bars::neck_color(fill) } else { fill });
                        }
                    }
                    for (label, side) in shape.label.iter().chain(shape.extra_labels.iter()) {
                        let w = text_width(label, label_size, false);
                        let mid_y = centre + (y0 + y1) / 2. + label_size * 0.35;
                        // With the logic drawn, the words stand clear of the line that leaves the bar's end.
                        let gap = if shape.diamond { (y1 - y0) / 2. + 3. } else if lines_on { 7. } else { 2. };
                        let (x, y) = match side {
                            LabelSide::Right => (shape.x1 + gap, mid_y),
                            LabelSide::Left => (shape.x0 - w - gap, mid_y),
                            LabelSide::Above => (shape.x0, centre + y0 - 1.),
                            LabelSide::Below => (shape.x0, centre + y1 + label_size),
                            LabelSide::InsideStart => (shape.x0 + 2., mid_y),
                            LabelSide::InsideEnd => (shape.x1 - w - 2., mid_y),
                        };
                        pen.text(x, y, label_size, false, INK, label);
                    }
                }
            }
        }
        pen.marks.push(Mark::EndClip);
        marks.append(&mut pen.marks);
        // The layout's frame, as the standard behaviour draws round its printed layout.
        marks.push(Mark::Line { points: vec![[bx, by], [bx + bw, by], [bx + bw, by + bh], [bx, by + bh], [bx, by]], color: FRAME, width: 0.6, dashed: false });
        sign(&mut marks, bx, page_frame.page_h);
        out.push(marks);
    }
    Ok(Laid { plan, frame: page_frame, pages: out, pictures })
}

/// One printed line of a planner window's table (Projects, Resources,...): its cells, whether it is a heading
/// (the standard blue EPS band) and its dates for the Gantt bar beside the table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableLine {
    pub cells: Vec<String>,
    pub heading: bool,
    pub depth: usize,
    pub span: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
}

/// A planner window's table as one printout: its columns (title, width in sheet points) and lines, with the Gantt
/// beside the table when `chart` and any line has dates.
#[derive(Clone, Debug, Default)]
pub struct TableSheet {
    pub title: String,
    pub layout: String,
    pub printed: String,
    pub time: String,
    pub columns: Vec<(String, f32)>,
    pub lines: Vec<TableLine>,
    pub chart: bool,
}

/// The standard header on a planner window's print: three empty sections with the date and time at
/// the right, section dividers on. The footer carries the page number.
fn planner_band(header: bool) -> Band {
    use sam_domain::page_setup::{Align, Paragraph, Section};
    let text = |align: Align, text: &str| Section {
        width: 194,
        content: if text.is_empty() {
            SectionContent::None
        } else {
            SectionContent::Text { html: sam_domain::page_setup::html_of(&[Paragraph { align, size: 8., bold: false, italic: false, text: text.into() }]) }
        },
    };
    let sections = if header {
        vec![text(Align::Left, ""), text(Align::Center, ""), text(Align::Right, "[date] [time]")]
    } else {
        vec![text(Align::Left, ""), text(Align::Center, crate::lang::tr("Page [page_number] of [total_pages]")), text(Align::Right, "")]
    };
    Band { include_on: sam_domain::page_setup::IncludeOn::AllPages, height_in: if header { 0.25 } else { 0.5 }, dividers: true, sections }
}

/// Lay out a planner window's table (and Gantt beside it) as the same marks the Activities print uses, so File > Print,
/// Print Preview and the PDF of every window print one way, with the standard header box.
pub fn lay_out_table(sheet_in: &TableSheet, setup: &PageSetup) -> Result<Laid, String> {
    let mut setup = setup.clone();
    // SAM's own default lines ("{project}", "Page {page} of {pages}") are no header of the layout's own: those print
    // setup carries SAM's default lines).
    let sam_default = PageSetup::default();
    let own = |text: &str, default: &str| !text.trim().is_empty() && text != default;
    if setup.header_band.is_none() {
        setup.header_band = Some(if own(&setup.header, &sam_default.header) { crate::print_dialogs::band_of_text(&setup.header, true) } else { planner_band(true) });
    }
    if setup.footer_band.is_none() {
        setup.footer_band = Some(if own(&setup.footer, &sam_default.footer) { crate::print_dialogs::band_of_text(&setup.footer, false) } else { planner_band(false) });
    }
    let (font, row_h, head_h) = (8., 13.5, 22.);
    let table_w: f32 = sheet_in.columns.iter().map(|c| c.1).sum();
    let dated: Vec<(chrono::NaiveDate, chrono::NaiveDate)> = sheet_in.lines.iter().filter_map(|l| l.span).collect();
    let first = dated.iter().map(|d| d.0).min();
    let last = dated.iter().map(|d| d.1.max(d.0)).max();
    let draw_chart = sheet_in.chart && first.is_some();
    let days = match (first, last) {
        (Some(a), Some(b)) => ((b - a).num_days() + 1) as f32,
        _ => 0.,
    };
    let widths: Vec<f32> = sheet_in.columns.iter().map(|c| c.1).collect();
    let sheet = Sheet { table_w, last_w: last_column_page(&widths, &setup), days, chart: draw_chart, head_h, row_h };
    let mut plan = plan_sheet(sheet_in.lines.len(), &sheet, &setup)?;
    let (offsets, ends) = plan.split_chart(&widths, draw_chart)?;
    let page_frame = frame(&setup)?;
    let px_day = plan.px_day;
    let chart_px = days * px_day;
    let tick_list = match (draw_chart, first) {
        (true, Some(a)) => ticks_with(
            a.and_hms_opt(0, 0, 0).unwrap_or_default(),
            days,
            chart_px,
            &sam_domain::layouts::Timescale::default(),
            &|t: &str, major: bool| text_width(t, font, major),
            &crate::gantt_bars::TickSources::default(),
),
        _ => Vec::new(),
    };
    let tick_x = |t: &crate::gantt_bars::Tick| table_w + CHART_PAD + t.at_minutes as f32 / 1440. * px_day;
    let x_of = |d: chrono::NaiveDate| table_w + CHART_PAD + first.map_or(0., |a| (d - a).num_days() as f32) * px_day;
    let mut column_x = Vec::new();
    let mut x = 0.;
    for c in &sheet_in.columns {
        column_x.push(x);
        x += c.1;
    }
    let pages = plan.pages();
    let [bx, by, bw, bh] = page_frame.body;
    let mut out = Vec::with_capacity(pages);
    for n in 0..pages {
        let (across, down) = plan.position(setup.order, n);
        let first_row = plan.starts.get(down).copied().unwrap_or(sheet_in.lines.len());
        let last_row = plan.starts.get(down + 1).copied().unwrap_or(sheet_in.lines.len()).min(sheet_in.lines.len());
        let x_off = offsets.get(across).copied().unwrap_or(across as f32 * plan.page_sheet_w);
        let mut marks = Vec::new();
        let fields = Fields { project: &sheet_in.title, project_id: "", layout: &sheet_in.layout, filter: "", data_date: "", span: ("", ""), date: &sheet_in.printed, time: &sheet_in.time, page: n + 1, pages };
        for (band, area) in [(&setup.header_band, page_frame.header), (&setup.footer_band, page_frame.footer)] {
            if let (Some(band), Some(area)) = (band, area)
                && band.include_on.prints_on(n + 1, pages)
            {
                band_marks(&mut marks, band, area, &fields, &[], &BTreeMap::new());
            }
        }
        let mut pen = Pen { marks: Vec::new(), ox: bx - x_off * plan.scale, oy: by, s: plan.scale };
        let clip_w = match ends.get(across).copied().flatten() {
            Some(end) => bw.min((end - x_off) * plan.scale),
            None => bw,
        };
        pen.marks.push(Mark::Clip { x: bx, y: by, w: clip_w, h: bh });
        let bottom = head_h + (last_row - first_row) as f32 * row_h;
        for (slot, i) in (first_row..last_row).enumerate() {
            if sheet_in.lines[i].heading {
                pen.rect(0., head_h + slot as f32 * row_h, plan.sheet_w, row_h, [0, 0, 255]);
            }
        }
        // Column headings, words from the top of the heading row, plain as expected.
        for ((title, width), cx) in sheet_in.columns.iter().zip(&column_x) {
            pen.text(cx + 3., font + 1., font, false, INK, &fit_text(title, font, false, width - 6.));
        }
        for slot in 0..=(last_row - first_row) {
            let y = head_h + slot as f32 * row_h;
            pen.line(&[[0., y], [table_w, y]], GRID, 0.3, false);
        }
        for cx in column_x.iter().skip(1) {
            pen.line(&[[*cx, 0.], [*cx, bottom]], GRID, 0.3, false);
        }
        pen.line(&[[table_w, 0.], [table_w, bottom]], FRAME, 0.5, false);
        for (slot, i) in (first_row..last_row).enumerate() {
            let line = &sheet_in.lines[i];
            let y = head_h + slot as f32 * row_h + row_h - 3.5;
            for (k, ((_, width), cx)) in sheet_in.columns.iter().zip(&column_x).enumerate() {
                let Some(cell) = line.cells.get(k) else { continue };
                let indent = if k == 0 { 8. * line.depth as f32 } else { 0. };
                let (color, bold) = if line.heading { ([255, 255, 0], true) } else { (INK, false) };
                pen.text(cx + 3. + indent, y, font, bold, color, &fit_text(cell, font, bold, width - 6. - indent));
            }
        }
        if draw_chart {
            pen.line(&[[table_w, 0.], [plan.sheet_w, 0.]], FRAME, 0.4, false);
            pen.line(&[[table_w, TIER_H], [plan.sheet_w, TIER_H]], FRAME, 0.4, false);
            for t in &tick_list {
                let tx = tick_x(t);
                pen.text(tx + 2., TIER_H - 3., font, true, INK, &t.major);
                pen.text(tx + 2., head_h - 4., font - 0.5, false, INK, &t.minor);
                pen.line(&[[tx, if t.major.is_empty() { TIER_H } else { 0. }], [tx, head_h]], FRAME, 0.4, false);
            }
            for (slot, i) in (first_row..last_row).enumerate() {
                if let Some((a, b)) = sheet_in.lines[i].span {
                    let y = head_h + slot as f32 * row_h;
                    let (x0, x1) = (x_of(a), x_of(b.max(a)) + px_day);
                    pen.rect(x0, y + row_h * 0.3, (x1 - x0).max(1.), row_h * 0.4, [0x66, 0xCC, 0x00]);
                }
            }
        }
        pen.line(&[[0., head_h], [plan.sheet_w, head_h]], FRAME, 0.6, false);
        pen.marks.push(Mark::EndClip);
        marks.append(&mut pen.marks);
        marks.push(Mark::Line { points: vec![[bx, by], [bx + bw, by], [bx + bw, by + bh], [bx, by + bh], [bx, by]], color: FRAME, width: 0.6, dashed: false });
        sign(&mut marks, bx, page_frame.page_h);
        out.push(marks);
    }
    Ok(Laid { plan, frame: page_frame, pages: out, pictures: Vec::new() })
}

/// The PDF of a laid-out printout.
pub fn pdf_of(laid: &Laid, title: &str) -> Vec<u8> {
    let (pw, ph) = (laid.frame.page_w, laid.frame.page_h);
    let (catalog, tree, f1, f2, info) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5));
    let (f3, f4) = (Ref::new(6), Ref::new(7));
    let mut next = 8;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let picture_refs: Vec<Ref> = laid.pictures.iter().map(|_| alloc()).collect();
    let page_refs: Vec<(Ref, Ref)> = laid.pages.iter().map(|_| (alloc(), alloc())).collect();
    let names: Vec<String> = (1..=laid.pictures.len()).map(|i| format!("Im{i}")).collect();
    let font_base = next;
    let mut ink = Ink::default();
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.type1_font(f1).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f2).base_font(Name(b"Helvetica-Bold")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f3).base_font(Name(b"Helvetica-Oblique")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f4).base_font(Name(b"Helvetica-BoldOblique")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.document_info(info).title(TextStr(title)).creator(TextStr("SAM Scheduler"));
    pdf.pages(tree).kids(page_refs.iter().map(|p| p.0)).count(laid.pages.len() as i32);
    for (picture, r) in laid.pictures.iter().zip(&picture_refs) {
        let mut image = pdf.image_xobject(*r, &picture.data);
        image.width(picture.width as i32);
        image.height(picture.height as i32);
        image.bits_per_component(8);
        // Written as plain PDF names: DCTDecode passes a JPEG through, FlateDecode with the PNG predictor (15) a
        // PNG's image data.
        image.pair(Name(b"ColorSpace"), Name(match picture.components {
            1 => b"DeviceGray".as_slice(),
            4 => b"DeviceCMYK".as_slice(),
            _ => b"DeviceRGB".as_slice(),
        }));
        if picture.jpeg {
            image.pair(Name(b"Filter"), Name(b"DCTDecode"));
        } else {
            image.pair(Name(b"Filter"), Name(b"FlateDecode"));
            image
.insert(Name(b"DecodeParms"))
.dict()
.pair(Name(b"Predictor"), 15)
.pair(Name(b"Colors"), i32::from(picture.components))
.pair(Name(b"BitsPerComponent"), 8)
.pair(Name(b"Columns"), picture.width as i32);
        }
    }
    let fill = |c: &mut Content, rgb: [u8; 3]| {
        c.set_fill_rgb(f32::from(rgb[0]) / 255., f32::from(rgb[1]) / 255., f32::from(rgb[2]) / 255.);
    };
    for (marks, (page_ref, content_ref)) in laid.pages.iter().zip(&page_refs) {
        let mut c = Content::new();
        for mark in marks {
            match mark {
                Mark::Rect { x, y, w, h, fill: rgb } => {
                    fill(&mut c, *rgb);
                    c.rect(*x, ph - y - h, *w, *h).fill_nonzero();
                }
                Mark::Line { points, color, width, dashed } => {
                    let Some(first) = points.first() else { continue };
                    c.save_state();
                    c.set_stroke_rgb(f32::from(color[0]) / 255., f32::from(color[1]) / 255., f32::from(color[2]) / 255.);
                    c.set_line_width(*width);
                    if *dashed {
                        c.set_dash_pattern([3., 2.], 0.);
                    }
                    c.move_to(first[0], ph - first[1]);
                    for p in &points[1..] {
                        c.line_to(p[0], ph - p[1]);
                    }
                    c.stroke();
                    c.restore_state();
                }
                Mark::Shape { points, fill: rgb } => {
                    let Some(first) = points.first() else { continue };
                    fill(&mut c, *rgb);
                    c.move_to(first[0], ph - first[1]);
                    for p in &points[1..] {
                        c.line_to(p[0], ph - p[1]);
                    }
                    c.close_path().fill_nonzero();
                }
                Mark::Text { x, y, size, bold, italic, color, text } => {
                    fill(&mut c, *color);
                    let font = match (*bold, *italic) {
                        (false, false) => F1,
                        (true, false) => F2,
                        (false, true) => F3,
                        (true, true) => F4,
                    };
                    ink.draw(&mut c, font, *size, *x, ph - y, false, text);
                }
                Mark::Picture { x, y, w, h, index } => {
                    let Some(name) = names.get(*index) else { continue };
                    c.save_state();
                    c.transform([*w, 0., 0., *h, *x, ph - y - h]);
                    c.x_object(Name(name.as_bytes()));
                    c.restore_state();
                }
                Mark::Clip { x, y, w, h } => {
                    c.save_state();
                    c.rect(*x, ph - y - h, *w, *h).clip_nonzero().end_path();
                }
                Mark::EndClip => {
                    c.restore_state();
                }
            }
        }
        pdf.stream(*content_ref, &c.finish());
        let mut page = pdf.page(*page_ref);
        page.parent(tree).media_box(Rect::new(0., 0., pw, ph)).contents(*content_ref);
        let mut resources = page.resources();
        let mut fonts = resources.fonts();
        fonts.pair(Name(F1), f1).pair(Name(F2), f2).pair(Name(F3), f3).pair(Name(F4), f4);
        ink.fonts(&mut fonts, font_base);
        drop(fonts);
        if !names.is_empty() {
            let mut objects = resources.x_objects();
            for (name, r) in names.iter().zip(&picture_refs) {
                objects.pair(Name(name.as_bytes()), *r);
            }
        }
    }
    ink.write(&mut pdf, font_base);
    pdf.finish()
}

/// Lay out and write the printout.
pub fn render(job: &Job, setup: &PageSetup) -> Result<Printout, String> {
    let laid = lay_out(job, setup)?;
    let pdf = pdf_of(&laid, &format!("{} - Activities", job.project));
    Ok(Printout { pdf, plan: laid.plan })
}

/// Paint one laid-out page into `rect` (Print Preview): the same marks the PDF draws.
pub(crate) fn paint_page(painter: &egui::Painter, rect: egui::Rect, marks: &[Mark], page_w: f32) {
    let z = rect.width() / page_w.max(1.);
    let at = |x: f32, y: f32| rect.min + egui::vec2(x * z, y * z);
    let color = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);
    painter.rect_filled(rect, 0., egui::Color32::WHITE);
    let mut stack = vec![painter.with_clip_rect(rect)];
    // The page on paper is not turned with the program around it.
    crate::mirror::keep_upright(painter.ctx(), rect);
    for mark in marks {
        let Some(p) = stack.last().cloned() else { break };
        match mark {
            Mark::Rect { x, y, w, h, fill } => {
                p.rect_filled(egui::Rect::from_min_size(at(*x, *y), egui::vec2(w * z, h * z)), 0., color(*fill));
            }
            Mark::Line { points, color: c, width, dashed } => {
                let pts: Vec<egui::Pos2> = points.iter().map(|q| at(q[0], q[1])).collect();
                let stroke = egui::Stroke::new((width * z).max(0.4), color(*c));
                if *dashed {
                    p.extend(egui::Shape::dashed_line(&pts, stroke, 3. * z, 2. * z));
                } else {
                    p.add(egui::Shape::line(pts, stroke));
                }
            }
            Mark::Shape { points, fill } => {
                p.add(egui::Shape::convex_polygon(points.iter().map(|q| at(q[0], q[1])).collect(), color(*fill), egui::Stroke::NONE));
            }
            Mark::Text { x, y, size, bold, italic, color: c, text } => {
                let px = (size * z).max(1.);
                let font = if *bold { crate::theme::semibold(px) } else { egui::FontId::proportional(px) };
                let anchor = at(*x, *y) + egui::vec2(0., px * 0.22);
                if *italic {
                    let job = egui::text::LayoutJob::single_section(text.clone(), egui::TextFormat { font_id: font, color: color(*c), italics: true, ..Default::default() });
                    let galley = p.layout_job(job);
                    p.galley(anchor - egui::vec2(0., galley.size().y), galley, color(*c));
                } else {
                    p.text(anchor, egui::Align2::LEFT_BOTTOM, text, font, color(*c));
                }
            }
            Mark::Picture { x, y, w, h, .. } => {
                let r = egui::Rect::from_min_size(at(*x, *y), egui::vec2(w * z, h * z));
                p.rect_filled(r, 0., egui::Color32::from_gray(228));
                p.text(r.center(), egui::Align2::CENTER_CENTER, tr("Picture"), egui::FontId::proportional((8. * z).max(1.)), egui::Color32::from_gray(90));
            }
            Mark::Clip { x, y, w, h } => {
                let r = egui::Rect::from_min_size(at(*x, *y), egui::vec2(w * z, h * z)).intersect(p.clip_rect());
                stack.push(p.with_clip_rect(r));
            }
            Mark::EndClip => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
        }
    }
}

use crate::app::App;
use eframe::egui;
use std::io::Write as _;

/// The Print… button beside Save PDF: the dialog's page plan stays the preview; the
/// printer is chosen in Windows' print dialog. Windows only.
pub(crate) fn printer_button(ui: &mut egui::Ui, enabled: bool) -> bool {
    cfg!(windows)
        && ui.add_enabled(enabled, crate::kit::cmd("Print…"))
.on_hover_text(tr("Choose a printer and pages in the Windows print dialog. Save PDF keeps a file instead."))
.clicked()
}

/// Send a rendered printout to a Windows printer; Some(pages) when sent, None when the dialog was cancelled.
#[cfg(windows)]
pub(crate) fn send_to_printer(title: &str, pdf: &[u8], setup: &PageSetup, pages: usize) -> Result<Option<usize>, String> {
    crate::windows_print::submit_pdf(title, pdf, setup, pages)
}
#[cfg(not(windows))]
pub(crate) fn send_to_printer(_: &str, _: &[u8], _: &PageSetup, _: usize) -> Result<Option<usize>, String> {
    Err("Printing straight to a printer is available on Windows; save the PDF instead.".into())
}

/// Whether Print… can send to a printer here (Windows' print dialog; elsewhere Save PDF only).
pub(crate) fn printer_ready() -> bool {
    cfg!(windows)
}

/// The dialog's answer for a Print… press: close on a sent job, stay open on a cancel or an error.
pub(crate) fn printer_outcome(result: Result<Option<usize>, String>) -> (bool, Option<Result<String, String>>) {
    match result {
        Ok(Some(n)) => (true, Some(Ok(if n == 1 { "Sent 1 page to the printer.".to_owned() } else { format!("Sent {n} pages to the printer.") }))),
        Ok(None) => (false, None),
        Err(e) => (false, Some(Err(e))),
    }
}

/// A Page Setup timescale date box: empty for the printed activities' own dates, else a date or a relative date.
pub(crate) fn timescale_box(ui: &mut egui::Ui, label: &str, value: &mut Option<String>) {
    let mut text = value.clone().unwrap_or_default();
    crate::kit::row(ui, |ui| {
        let caption = ui.label(format!("{}:", told(label)));
        ui.add(egui::TextEdit::singleline(&mut text).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).hint_text(if label.contains("Start") { tr("earliest start") } else { tr("latest finish") }))
.labelled_by(caption.id)
.on_hover_text(tr("YYYY-MM-DD, or PS, PF, DD, CD, CW or CM. Empty: the earliest start or latest finish of the activities printed."));
    });
    let trimmed = text.trim();
    *value = (!trimmed.is_empty()).then(|| trimmed.to_owned());
}

/// A stored project date as printed: in the user's Date Format and clock (User Preferences) like the screen; the standard
/// dd-Mon-yy hh:mm when no preference is loaded. Empty or unreadable text prints blank; `actual` adds the standard " A".
pub(crate) fn display_date(stored: &str, actual: bool) -> String {
    if stored.trim().is_empty() { return String::new(); }
    let shown = match crate::rate_display::date_format() {
        Some(dates) => crate::date_picker::shown(stored, crate::date_picker::Kind::DateTime, Some(&dates)),
        None => crate::gantt::display_date(stored, false),
    };
    if shown == "\u{2014}" { return String::new(); }
    if actual { format!("{shown} A") } else { shown }
}

/// The printed date and time (local), for [date] / {date} and [time]: the user's Date Format and clock
/// (User Preferences), else the standard dd-Mon-yy and 12-hour time.
pub(crate) fn printed_now() -> (String, String) {
    let now = crate::date_picker::local_now();
    match crate::rate_display::date_format() {
        Some(dates) => {
            let stored = now.format("%Y-%m-%d").to_string();
            let time = if dates.clock_24_hour { now.format("%H:%M") } else { now.format("%I:%M %p") };
            (crate::date_picker::shown(&stored, crate::date_picker::Kind::Date, Some(&dates)), time.to_string())
        }
        None => (crate::lang::day(now.format("%d-%b-%y").to_string()), now.format("%I:%M %p").to_string()),
    }
}

/// A print job for a layout's report and the rows built for it (the Activities view's, or a named layout's).
fn job_of<'a>(report: &'a ActivityReport, whole: &Rows, rows: &'a Rows, collapsed: &'a BTreeSet<String>, relationship_lines: bool, layout_name: &'a str, printed: &'a str, time: &'a str) -> Job<'a> {
    Job {
        project: &report.project_name,
        printed,
        rows,
        collapsed,
        gantt: &report.layout.gantt,
        relationship_lines,
        report: Some(report),
        project_id: &report.project_id,
        layout_name,
        // The standard [filter_list] reads "TASK filter: All Activities" with no filter chosen.
        filter: trs(format!("TASK filter: {}", report.layout.applied_filter_name().filter(|n| !n.is_empty()).unwrap_or(tr("All Activities")))),
        time,
        span: {
            let own = || whole.items.iter().filter(|r| !r.group);
            (own().map(|r| r.start.as_str()).filter(|t| !t.is_empty()).min().unwrap_or_default().to_owned(), own().map(|r| r.finish.as_str()).max().unwrap_or_default().to_owned())
        },
    }
}

impl App {
    /// The Activities view as one print job: its rows, collapsed groups, layout report and Gantt settings. Shared
    /// by File > Print, Page Setup's page count and Print Preview.
    pub(crate) fn print_job<'a>(&'a self, report: &'a ActivityReport, printed: &'a str, time: &'a str) -> Job<'a> {
        job_of(report, &self.rows, &self.activity_rows, &self.collapsed_activity_groups, self.relationship_lines, report.layout_name.as_deref().unwrap_or_default(), printed, time)
    }
    /// One saved layout of the open project printed as File > Print would print it, as PDF bytes (r30, the Submission Pack
    /// prints every layout the planner ticks). The layout's own report, rows and page setup; the Activities view, the
    /// current layout and everything saved stay as they are. The whole project: no Find, no collapsed bands.
    pub(crate) fn named_layout_pdf(&self, name: &str) -> Result<Vec<u8>, String> {
        let session = self.session.as_ref().ok_or("Open the update first.")?;
        let layout = session
.state()
.activity_layouts
.saved
.get(name)
.ok_or_else(|| format!("The layout \"{name}\" is not one of this project's layouts."))?
.migrated();
        let report = session.activity_report_for_view(Some(&layout), "").map_err(|e| format!("The layout \"{name}\" cannot be printed: {e}"))?;
        let rows = crate::layouts::rows_for_report(&self.rows, &report, session);
        let (printed, time) = printed_now();
        let collapsed = BTreeSet::new();
        let job = job_of(&report, &self.rows, &rows, &collapsed, self.relationship_lines, name, &printed, &time);
        let setup = report.layout.page.clone().unwrap_or_else(PageSetup::compat_default);
        let laid = lay_out(&job, &setup).map_err(|e| format!("The layout \"{name}\" cannot be printed: {e}"))?;
        Ok(pdf_of(&laid, &format!("{} - {name}", report.project_name)))
    }
    /// A new PDF path beside the other exports: the report name with.pdf, never an existing file.
    pub fn default_print_path(&self) -> String {
        let base = std::path::PathBuf::from(self.default_activity_report_path()).with_extension("");
        let name = base.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "activities".into());
        let mut index = 0;
        loop {
            let suffix = if index == 0 { String::new() } else { format!("-{index}") };
            let path = base.with_file_name(format!("{name}-print{suffix}.pdf"));
            if !path.exists() {
                return path.display().to_string();
            }
            index += 1;
        }
    }
    /// The Print dialog: page setup, the page count it gives, and Save PDF.
    pub fn print_body(&mut self, ui: &mut egui::Ui, setup: &mut PageSetup, path: &mut String) -> (bool, Option<Result<String, String>>) {
        if self.visualizer_view && self.view == crate::app::View::Activities {
            return self.visualizer_print_body(ui, setup, path);
        }
        crate::theme::heading(ui, "Print");
        let Some(Ok(report)) = &self.layout_report else {
            ui.label(tr("There is no Activities view to print."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        ui.small(tr("Prints the Activities view as it shows now (the layout's columns, filter, Find, collapsed groups, bands, Gantt bars and timescale) to a PDF file or a printer."));
        if report.layout.page.is_some() {
            ui.small(tr("This page setup started from the layout's own (Layouts > Page Setup keeps a page setup with a layout)."));
        }
        // r18: the same captioned boxes and radio buttons as Page Setup (the options were toggle buttons, the paper's caption
        // after its box and the margins a button reading "12.7 mm margins").
        crate::layout::section(ui, "Orientation", |ui| {
            crate::kit::set_min_width(ui, 380.);
            crate::kit::row(ui, |ui| {
                ui.radio_value(&mut setup.landscape, false, tr("Portrait"));
                ui.radio_value(&mut setup.landscape, true, tr("Landscape"));
            });
        });
        crate::layout::section(ui, "Paper", |ui| {
            crate::kit::set_min_width(ui, 380.);
            // Window rule 9: on the window's columns, as the Scaling rows below.
            crate::kit::row(ui, |ui| {
                let caption = crate::kit::label_cell(ui, "Paper size:");
                egui::ComboBox::from_id_salt("print-paper").selected_text(told(setup.paper.label())).show_ui(ui, |ui| {
                    for paper in Paper::ALL {
                        ui.selectable_value(&mut setup.paper, paper, told(paper.label()));
                    }
                }).response.labelled_by(caption.id);
            });
            crate::kit::row(ui, |ui| {
                let margins = crate::kit::label_cell(ui, "Margins:");
                crate::kit::align_cell(ui, 1, |ui| ui.add(egui::DragValue::new(&mut setup.margin_mm).range(5.0..=50.0).suffix(" mm")).labelled_by(margins.id));
            });
        });
        crate::layout::section(ui, "Scaling", |ui| {
            crate::kit::set_min_width(ui, 380.);
            crate::planner_print::scaling(ui, setup, true)
        });
        crate::layout::section(ui, "Print", |ui| {
            crate::kit::set_min_width(ui, 380.);
            crate::kit::row(ui, |ui| {
                ui.radio_value(&mut setup.part, Part::TableAndChart, tr("Table and chart"));
                ui.radio_value(&mut setup.part, Part::TableOnly, tr("Table only"));
                ui.radio_value(&mut setup.part, Part::ChartOnly, tr("Chart only"));
            });
            crate::kit::row(ui, |ui| {
                ui.label(tr("Page order:"));
                ui.radio_value(&mut setup.order, Order::DownThenOver, tr("Down, then over"));
                ui.radio_value(&mut setup.order, Order::OverThenDown, tr("Over, then down"));
            });
        });
        timescale_box(ui, "Timescale Start", &mut setup.timescale_start);
        timescale_box(ui, "Timescale Finish", &mut setup.timescale_finish);
        // A header or footer with the standard sections is edited in File > Page Setup; SAM's one-line text otherwise.
        for (name, band, text) in [("Header", setup.header_band.is_some(), &mut setup.header), ("Footer", setup.footer_band.is_some(), &mut setup.footer)] {
            if band {
                ui.small(trs(format!("{0}: set in File > Page Setup > {0}.", told(name))));
            } else {
                crate::dialogs::text_field(ui, name, text);
            }
        }
        ui.small(tr("In headers and footers, {project} shows the project name, {page} the page number, {pages} the number of pages and {date} the date. File > Page Setup sets the header and footer."));
        let (printed, time) = printed_now();
        let job = self.print_job(report, &printed, &time);
        let preview = plan_job(&job, setup);
        match &preview {
            Ok(p) => {
                ui.label(trs(format!(
                    "Pages: {}, {} down by {} across, at {:.0}% (about {} rows a page).",
                    p.pages(),
                    p.pages_down,
                    p.pages_across,
                    p.scale * 100.,
                    p.rows_per_page
)));
            }
            Err(e) => {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
        }
        crate::dialogs::text_field(ui, "PDF path", path);
        ui.small(tr("Choose a new .pdf path; an existing file is never overwritten."));
        if printer_button(ui, preview.is_ok()) {
            let title = format!("{} - Activities", job.project);
            return printer_outcome(render(&job, setup).and_then(|out| send_to_printer(&title, &out.pdf, setup, out.plan.pages())));
        }
        let (save, cancel) = crate::dialogs::footer_enabled(ui, "Save PDF", preview.is_ok());
        let outcome = save.then(|| {
            if !std::path::Path::new(path.as_str()).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                return Err("Choose a .pdf path for the printout.".to_string());
            }
            let out = render(&job, setup)?;
            crate::files::write_new_io(path.as_str(), &out.pdf).map_err(|e| format!("Cannot create {path}: {e}"))?;
            Ok(printed_pages(out.plan.pages(), &path.to_string()))
        });
        (cancel, outcome)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::gantt::FloatValue;
    use sam_domain::layouts::ActivityLayout;

    /// Group and Sort's Page Break (r30): each band of a ticked level starts a page, carrying the headings directly above it.
    #[test]
    fn a_ticked_level_starts_a_page_at_each_band_with_its_headings() {
        let line = |group: bool, level: Option<usize>| Line { id: String::new(), group, depth: 0, title: String::new(), cells: vec![], band: None, font: None, level };
        // Project band, area 1 band, two activities, area 2 band, one activity, a manager heading, area 3 band, one activity.
        let lines = vec![
            line(true, Some(1)), line(true, Some(1)), line(false, None), line(false, None),
            line(true, Some(1)), line(false, None),
            line(true, Some(0)), line(true, Some(1)), line(false, None),
        ];
        // Level 1 ticked: no break before the first page; area 2 starts a page; area 3 starts one with the manager heading.
        assert_eq!(level_page_breaks(&lines, |l| l == 1), vec![4, 6]);
        // Level 0 ticked: the manager heading starts a page.
        assert_eq!(level_page_breaks(&lines, |l| l == 0), vec![6]);
        // Nothing ticked: no breaks.
        assert!(level_page_breaks(&lines, |_| false).is_empty());
    }
    use sam_domain::page_setup::{IncludeOn, Section};

    fn row(id: &str, group: bool, depth: usize, start: &str, finish: &str) -> Row {
        Row {
            estimates: Default::default(),
            id: id.into(),
            name: format!("Name of {id} with \u{2014} a dash"),
            duration: "40h".into(),
            start: start.into(),
            finish: finish.into(),
            group,
            depth,
            critical: id.ends_with('1'),
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: FloatValue::activity("8", false),
        }
    }
    fn rows(n: usize) -> Rows {
        let mut r = Rows::default();
        r.data_date = "2026-01-05 08:00".into();
        for i in 0..n {
            let day = 5 + (i % 20);
            r.items.push(row(&format!("A{i:04}1"), false, 1, &format!("2026-02-{day:02} 08:00"), &format!("2026-03-{day:02} 17:00")));
        }
        r.links.push(("A00001".into(), "A00011".into()));
        r
    }
    fn job<'a>(rows: &'a Rows, gantt: &'a GanttSettings, collapsed: &'a BTreeSet<String>) -> Job<'a> {
        Job { project: "Tower", printed: "19-Nov-26", rows, collapsed, gantt, relationship_lines: true, report: None, project_id: "T-1", layout_name: "Classic", filter: "TASK filter: All Activities".into(), time: "09:05 PM", span: Default::default() }
    }
    fn cell(value: Option<&str>, basis: ReportCellBasis) -> ReportCell {
        ReportCell { value: value.map(str::to_owned), basis }
    }
    /// A layout report over these rows (one cell per layout column, in the rows' order), WBS grouping.
    fn report(layout: ActivityLayout, rows: Vec<ActivityReportRow>, groups: Vec<sam_commands::ReportGroup>) -> ActivityReport {
        ActivityReport {
            schema: "sam_activity_report_v1",
            scope: "test",
            project_id: "P".into(),
            project_name: "Tower".into(),
            revision: 1,
            working_copy: false,
            state_sha256: String::new(),
            report_source_sha256: String::new(),
            document_sha256: String::new(),
            source_xer_sha256: None,
            data_date: "2026-01-05 08:00".into(),
            layout_name: Some("Printed".into()),
            layout_preview: false,
            quick_find: String::new(),
            layout,
            calculation: None,
            accepted_leveling_present: false,
            notices: Vec::new(),
            groups,
            group_rows: Vec::new(),
            group_total_rules: Vec::new(),
            wbs_bands: BTreeMap::new(),
            grand_totals: None,
            total_activity_count: rows.len(),
            matched_activity_count: rows.len(),
            rows,
            custom_column_labels: Vec::new(),
            highlighted_activity_count: None,
        }
    }

    #[test]
    fn a_printer_answer_closes_only_when_pages_were_sent() {
        assert_eq!(printer_outcome(Ok(None)), (false, None));
        assert_eq!(printer_outcome(Ok(Some(1))), (true, Some(Ok("Sent 1 page to the printer.".into()))));
        assert_eq!(printer_outcome(Ok(Some(3))).1, Some(Ok("Sent 3 pages to the printer.".into())));
        assert_eq!(printer_outcome(Err("No printer".into())), (false, Some(Err("No printer".into()))));
    }

    #[test]
    fn header_and_footer_fields_are_checked_and_filled() {
        assert_eq!(expand("{project} p{page}/{pages} {date}", "Tower", 2, 9, "19-Nov-26"), "Tower p2/9 19-Nov-26");
        let mut s = PageSetup::default();
        s.header = "{nope}".into();
        assert!(s.validate().unwrap_err().contains("unknown field {nope}"));
        s.header = "open {".into();
        assert!(s.validate().is_err());
        s.header = "x".repeat(201);
        assert!(s.validate().is_err());
    }
    #[test]
    fn setup_limits_are_refused_in_words() {
        let mut s = PageSetup::default();
        s.margin_mm = 4.;
        assert!(s.validate().is_err());
        s.margin_mm = 12.;
        s.fit = Fit::Percent(9);
        assert!(s.validate().is_err());
        s.fit = Fit::Pages { wide: 0, tall: 1 };
        assert!(s.validate().is_err());
        s.fit = Fit::Pages { wide: 1, tall: 1 };
        assert!(s.validate().is_ok());
        s.fit = Fit::Timescale { wide: 0 };
        assert!(s.validate().is_err());
        s.fit = Fit::Timescale { wide: 2 };
        assert!(s.validate().is_ok());
        s.timescale_start = Some("soon".into());
        assert!(s.validate().unwrap_err().contains("Timescale Start"));
        s.timescale_start = Some("2026-03-01".into());
        s.timescale_finish = Some("2026-02-01".into());
        assert!(s.validate().is_err());
        s.timescale_finish = Some("PF".into());
        assert!(s.validate().is_ok());
    }
    #[test]
    fn pagination_counts_rows_and_columns_of_pages() {
        let s = PageSetup { fit: Fit::Percent(100), ..PageSetup::default() };
        let (_, ph) = s.page_pt();
        let avail_h = ph - 2. * s.margin_mm * MM - 2. * BAND;
        let per_page = ((avail_h - HEAD_H) / ROW_H).floor() as usize;
        let p = plan(per_page * 2 + 1, 600., &s).unwrap();
        assert_eq!((p.pages_down, p.pages_across, p.rows_per_page), (3, 1, per_page));
        assert_eq!(p.pages(), 3);
        // Page order: down then over fills a column first; over then down fills a row first.
        let wide = plan(per_page, 3. * p.page_sheet_w - 1., &s).unwrap();
        assert_eq!((wide.pages_across, wide.pages_down), (3, 1));
        let two_by_two = plan(per_page + 1, 2. * p.page_sheet_w - 1., &s).unwrap();
        assert_eq!(two_by_two.position(Order::DownThenOver, 1), (0, 1));
        assert_eq!(two_by_two.position(Order::OverThenDown, 1), (1, 0));
    }
    #[test]
    fn fit_to_pages_shrinks_but_never_enlarges() {
        let mut s = PageSetup::default();
        s.fit = Fit::Pages { wide: 1, tall: 1 };
        let big = plan(200, 4000., &s).unwrap();
        assert_eq!((big.pages_across, big.pages_down), (1, 1));
        assert!(big.scale < 1.);
        let small = plan(2, 300., &s).unwrap();
        assert!((small.scale - 1.).abs() < f32::EPSILON);
    }
    /// The standard Fit timescale to N page(s) wide: the table at 100%, the chart's days spaced so the sheet fills N pages
    /// across, however long the project (printlane: SAM's 6 points a day printed 186 pages).
    #[test]
    fn fit_timescale_spaces_the_days_to_the_pages_wide() {
        let s = PageSetup::default();
        assert_eq!(s.fit, Fit::Timescale { wide: 1 });
        let sheet = Sheet { table_w: 400., last_w: 400., days: 900., chart: true, head_h: 26., row_h: 13.5 };
        let one = plan_sheet(40, &sheet, &s).unwrap();
        assert_eq!(one.pages_across, 1);
        assert!((one.scale - 1.).abs() < f32::EPSILON);
        assert!(one.px_day < PX_DAY);
        let two = plan_sheet(40, &sheet, &PageSetup { fit: Fit::Timescale { wide: 2 }, ..PageSetup::default() }).unwrap();
        assert_eq!(two.pages_across, 2);
        assert!(two.px_day > one.px_day);
        // A short project is spread over the page, not left at 6 points a day.
        let short = plan_sheet(4, &Sheet { days: 20., ..sheet }, &s).unwrap();
        assert!(short.px_day > PX_DAY && short.pages_across == 1);
        // A table wider than the page keeps the chart its narrowest and prints across.
        let wide = plan_sheet(4, &Sheet { table_w: 2000., last_w: 2000., ..sheet }, &s).unwrap();
        assert!(wide.pages_across > 1);
    }

    /// cuts a table too wide for one page between columns, and its chart starts right after the last columns, on
    /// Budgeted Total Cost and Total Float, then the chart).
    #[test]
    fn a_wide_table_is_cut_between_columns_and_the_chart_follows_its_last_columns() {
        assert_eq!(column_pages(&[100., 200., 300.], 350.), vec![(0., 300.), (300., 600.)]);
        assert_eq!(column_pages(&[100., 900.], 400.), vec![(0., 100.), (100., 500.), (500., 900.), (900., 1000.)]);
        let s = PageSetup::default();
        let (avail, _) = body_size(&s).unwrap();
        let widths = [avail * 0.6, avail * 0.3, avail * 0.2];
        let table_w: f32 = widths.iter().sum();
        let sheet = Sheet { table_w, last_w: avail * 0.2, days: 100., chart: true, head_h: 26., row_h: 13.5 };
        let mut plan = plan_sheet(10, &sheet, &s).unwrap();
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        // Fit timescale to 1 page wide: the chart fills what the last columns leave of their page.
        assert!(near(100. * plan.px_day + 2. * CHART_PAD, avail * 0.8));
        let (offsets, ends) = plan.split_chart(&widths, true).unwrap();
        assert_eq!(plan.pages_across, 2);
        assert!(near(offsets[0], 0.) && near(offsets[1], avail * 0.9));
        assert!(ends[0].is_some_and(|e| near(e, avail * 0.9)) && ends[1].is_none());
        // Without a chart the columns are still cut between, never through one.
        let (offsets, ends) = plan.split_chart(&widths, false).unwrap();
        assert_eq!((offsets.len(), plan.pages_across), (2, 2));
        assert!(ends.iter().all(Option::is_some));
    }
    #[test]
    fn too_many_pages_are_refused_with_a_way_out() {
        let err = plan(1_000_000, 600., &PageSetup::default()).unwrap_err();
        assert!(err.contains("Fit to pages"), "{err}");
    }
    #[test]
    fn collapsed_groups_hide_only_their_own_rows() {
        let mut r = Rows::default();
        r.items.push(row("G1", true, 0, "", ""));
        r.items.push(row("A1", false, 1, "2026-02-05 08:00", "2026-02-09 17:00"));
        r.items.push(row("G2", true, 1, "", ""));
        r.items.push(row("A2", false, 2, "2026-02-05 08:00", "2026-02-09 17:00"));
        r.items.push(row("G3", true, 0, "", ""));
        r.items.push(row("A3", false, 1, "2026-02-05 08:00", "2026-02-09 17:00"));
        let collapsed: BTreeSet<String> = ["G2".to_owned()].into();
        let ids: Vec<_> = visible_rows(&r, &collapsed).iter().map(|x| x.id.clone()).collect();
        assert_eq!(ids, ["G1", "A1", "G2", "G3", "A3"]);
        let collapsed: BTreeSet<String> = ["G1".to_owned()].into();
        let ids: Vec<_> = visible_rows(&r, &collapsed).iter().map(|x| x.id.clone()).collect();
        assert_eq!(ids, ["G1", "G3", "A3"]);
    }
    #[test]
    fn text_fitting_and_encoding() {
        assert!(text_width("Activity", 9., false) > text_width("Act", 9., false));
        let cut = fit_text("A very long activity name that cannot fit", 9., false, 60.);
        assert!(cut.ends_with("...") && text_width(&cut, 9., false) <= 60.);
        // clips at the cell's edge without "...", and prints a value whole when it fits.
        let clipped = clip_text("A very long activity name that cannot fit", 9., false, 60.);
        assert!(!clipped.ends_with("...") && text_width(&clipped, 9., false) <= 60. && !clipped.is_empty());
        assert_eq!(clip_text("SAMPLE-00000-202611", 8., false, 200.), "SAMPLE-00000-202611");
        assert_eq!(wrap_text("Output Quantity / Day", 8., true, 40., 3).len(), 3);
        assert_eq!(wrap_text("Start", 8., true, 40., 3), ["Start"]);
        assert_eq!(winansi("a\u{2014}b\u{2026}"), vec![b'a', 0x97, b'b', 0x85]);
        // Letters Helvetica cannot hold are not written here any more: the writers draw them through `Ink` (see the Arabic and
        // Hebrew test below); a text without such letters is the only one that reaches this function.
        assert!(!sam_commands::report_page::is_winansi_text("\u{4e2d}"));
    }
    /// The text of a PDF with every byte lower-cased, non-text bytes as '.', for finding names and code points in it.
    pub(crate) fn lowered(bytes: &[u8]) -> String {
        bytes.iter().map(|b| if b.is_ascii() && !b.is_ascii_control() || *b == b'\n' { (*b as char).to_ascii_lowercase() } else { '.' }).collect()
    }
    /// Arabic and Hebrew letters in a desktop PDF are drawn with the embedded fonts, not turned into '?'.
    pub(crate) fn assert_arabic_and_hebrew_held(bytes: &[u8]) {
        let t = lowered(bytes);
        assert!(bytes.starts_with(b"%PDF"));
        assert!(t.contains("notosansarabic-regular"), "the Arabic font is embedded");
        assert!(t.contains("notosanshebrew-regular"), "the Hebrew font is embedded");
        assert!(t.contains("0627"), "an Arabic alef is in the text map");
        assert!(t.contains("05d1"), "a Hebrew bet is in the text map");
        assert!(!t.contains("(??"), "no run of question marks stands in for the letters");
    }
    const ARABIC: &str = "\u{0627}\u{062E}\u{062A}\u{0628}\u{0627}\u{0631} \u{0627}\u{0644}\u{0645}\u{0648}\u{0642}\u{0639}";
    const HEBREW: &str = "\u{05D1}\u{05D3}\u{05D9}\u{05E7}\u{05D4} \u{05D0}\u{05EA}\u{05E8}";
    #[test]
    fn arabic_and_hebrew_activity_names_print_as_letters_not_question_marks() {
        let line = |name: &str| TableLine { cells: vec!["A1000".into(), name.into()], ..Default::default() };
        let sheet = TableSheet {
            title: "Names".into(), layout: "Classic".into(), printed: "24-Nov-26".into(), time: "09:35".into(),
            columns: vec![("Activity ID".into(), 95.), ("Activity Name".into(), 135.)],
            lines: vec![line(ARABIC), line(HEBREW), line("Plain Latin name")], chart: false,
        };
        let laid = lay_out_table(&sheet, &PageSetup::default()).unwrap();
        let bytes = pdf_of(&laid, "Names");
        assert_arabic_and_hebrew_held(&bytes);
        assert!(lowered(&bytes).contains("(plain latin name)"), "Latin text still prints in Helvetica");
        // A PDF with Latin text only embeds no font.
        let latin = TableSheet { lines: vec![line("Plain Latin name"), line("Caf\u{e9}")], ..sheet };
        let plain = lowered(&pdf_of(&lay_out_table(&latin, &PageSetup::default()).unwrap(), "Names"));
        assert!(!plain.contains("fontfile2") && !plain.contains("notosans"));
    }
    #[test]
    fn a_printout_is_a_pdf_with_one_page_object_per_page() {
        let r = rows(120);
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let mut setup = PageSetup::default();
        setup.paper = Paper::Letter;
        setup.landscape = false;
        let out = render(&job(&r, &g, &none), &setup).unwrap();
        assert!(out.pdf.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&out.pdf);
        assert_eq!(text.matches("/Type /Page\n").count() + text.matches("/Type /Page/").count() + text.matches("/Type/Page\n").count(), out.plan.pages());
        assert!(out.plan.pages() > 1);
        assert!(text.contains("Helvetica-Bold"));
        // The same inputs give the same bytes.
        assert_eq!(out.pdf, render(&job(&r, &g, &none), &setup).unwrap().pdf);
    }
    #[test]
    fn table_only_and_chart_only_print_and_an_empty_project_prints_one_page() {
        let r = rows(5);
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        for part in [Part::TableOnly, Part::ChartOnly] {
            let mut setup = PageSetup::default();
            setup.part = part;
            assert!(render(&job(&r, &g, &none), &setup).unwrap().plan.pages() >= 1);
        }
        // An empty project prints one row of pages.
        let empty = Rows::default();
        assert_eq!(render(&job(&empty, &g, &none), &PageSetup::default()).unwrap().plan.pages_down, 1);
    }

    /// The timescale runs from the printed activities' earliest start to their latest finish, not from the layout's
    /// screen range or an earlier data date (printlane: SAM's print began in March 2024, the activities in July).
    #[test]
    fn the_printed_timescale_is_fitted_to_the_printed_activities() {
        let mut r = rows(3);
        r.data_date = "2024-03-10 08:00".into();
        let mut g = GanttSettings::default();
        g.timescale.start = Some("2024-03-01".into());
        let none = BTreeSet::new();
        let j = job(&r, &g, &none);
        let shown = visible_rows(&r, &none);
        let geo = geometry(&j, &shown, &PageSetup::default(), 300.);
        let first = geo.first.unwrap();
        assert_eq!(first.date(), chrono::NaiveDate::from_ymd_opt(2026, 2, 5).unwrap());
        assert!(geo.days < 60., "{}", geo.days);
        // Page Setup's Timescale Start and Finish (the standard Options tab) decide when set.
        let set = PageSetup { timescale_start: Some("2026-01-01".into()), timescale_finish: Some("2026-04-30".into()), ..PageSetup::default() };
        let geo = geometry(&j, &shown, &set, 300.);
        assert_eq!(geo.first.unwrap().date(), chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
        assert!((geo.days - 120.).abs() < 1.01, "{}", geo.days);
    }

    /// No SAM developer words print: a completed activity's float, a missing date and a WBS band's float are blank,
    /// never "N/A", "Not calculated" or "Not totalled" (printlane).
    #[test]
    fn missing_values_print_blank_never_developer_words() {
        assert_eq!(activity_cell(ActivityColumn::TotalFloatHours, &cell(None, ReportCellBasis::NotApplicable), None), "");
        assert_eq!(activity_cell(ActivityColumn::Start, &cell(None, ReportCellBasis::NotCalculated), None), "");
        // Durations and floats in the user's Duration Format (rate_display), as the screen's table.
        assert_eq!(activity_cell(ActivityColumn::TotalFloatHours, &cell(Some("8"), ReportCellBasis::IndependentCpm), None), crate::rate_display::hours_text("8", None));
        assert!(activity_cell(ActivityColumn::Start, &cell(Some("2026-02-05 08:00"), ReportCellBasis::Actual), None).ends_with(" A"));
        assert_eq!(band_cell(ActivityColumn::Finish, "2026-03-24 17:00", Some(GroupTotal::Latest)), display_date("2026-03-24 17:00", false));
        assert_eq!(band_cell(ActivityColumn::OriginalDurationHours, "80", Some(GroupTotal::Sum)), crate::rate_display::hours_text("80", None));
        let mut r = Rows::default();
        r.items.push(Row { total_float: FloatValue::NotAggregated, ..row("W1", true, 0, "", "") });
        r.items.push(Row { total_float: FloatValue::NotApplicable, actual_start: true, actual_finish: true, ..row("A1", false, 1, "2026-02-05 08:00", "2026-02-09 17:00") });
        r.items.push(Row { total_float: FloatValue::NotCalculated, ..row("A2", false, 1, "2026-02-05 08:00", "2026-02-09 17:00") });
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let out = render(&job(&r, &g, &none), &PageSetup::default()).unwrap();
        for word in [&b"Not totalled"[..], b"N/A", b"Not calculated"] {
            assert!(!out.pdf.windows(word.len()).any(|w| w == word), "{}", String::from_utf8_lossy(word));
        }
    }

    /// The layout's own columns print in its order and widths, IDs and names whole where the column is wide enough;
    /// a WBS band prints the WBS name and its summaries (earliest start, latest finish), blank elsewhere.
    #[test]
    fn the_layout_columns_and_wbs_band_summaries_print() {
        use ActivityColumn as C;
        let layout = ActivityLayout {
            columns: vec![C::Id, C::Name, C::Start, C::Finish, C::TotalFloatHours],
            // SAM points (the standard 200 and 180 pixels at COMPAT_WIDTH_SCALE), so the long ID has a standard behaviour 200-pixel column to print in.
            widths: [(C::Id, 267), (C::Name, 240)].into(),
..ActivityLayout::default()
        };
        let long_id = "SAMPLE-00000-202611-A1000";
        let activity = |id: &str, start: &str, finish: &str, float: Option<&str>| ActivityReportRow {
            activity_id: id.into(),
            wbs_id: "W2".into(),
            cells: vec![
                cell(Some(id), ReportCellBasis::Input),
                cell(Some("Owner Approved Baseline Schedule Review"), ReportCellBasis::Input),
                cell(Some(start), ReportCellBasis::Actual),
                cell(Some(finish), ReportCellBasis::Actual),
                cell(float, if float.is_some() { ReportCellBasis::IndependentCpm } else { ReportCellBasis::NotApplicable }),
            ],
            custom_cells: Vec::new(),
            highlighted: false,
            estimates: Default::default(),
        };
        let groups = vec![sam_commands::ReportGroup { wbs_id: "W2".into(), wbs_name: "SCHEDULE SUMMARY".into(), path: vec!["W2".into(), "W1".into()] }];
        let mut rep = report(layout, vec![activity(long_id, "2024-07-30 07:00", "2024-08-06 17:00", None), activity("A1010", "2024-07-29 07:00", "2024-09-30 17:00", Some("16"))], groups);
        // The report's WBS band summaries (sam_commands' one source for screen and print), as it gives them.
        let band = sam_commands::BandTotals { totals: vec![None, None, Some("2024-07-29 07:00".into()), Some("2024-09-30 17:00".into()), Some("16".into())], custom_totals: Vec::new() };
        rep.wbs_bands.insert("W2".into(), band.clone());
        rep.wbs_bands.insert("W1".into(), band);
        let mut r = Rows::default();
        r.items.push(row("W1", true, 0, "", ""));
        r.items.push(Row { name: "W2 / W2 · SCHEDULE SUMMARY".into(), ..row("W2", true, 1, "", "") });
        r.items.push(row(long_id, false, 2, "2024-07-30 07:00", "2024-08-06 17:00"));
        r.items.push(row("A1010", false, 2, "2024-07-29 07:00", "2024-09-30 17:00"));
        let shown: Vec<&Row> = r.items.iter().collect();
        let t = table(&shown, Some(&rep), &BTreeMap::new(), None);
        assert_eq!(t.columns.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Activity ID", "Activity Name", "Start", "Finish", "Total Float"]);
        // compat_layout::COMPAT_WIDTH_SCALE).
        assert!((t.columns[0].width - 267. / sam_domain::compat_layout::COMPAT_WIDTH_SCALE * PX_PT).abs() < 0.01, "{}", t.columns[0].width);
        // The ID and name fit their columns and print whole.
        assert!(text_width(long_id, t.font, false) <= t.columns[0].width - 6. - 2. * 6.);
        assert_eq!(t.lines[2].cells[0], long_id);
        assert_eq!(t.lines[2].cells[4], "");
        assert_eq!(t.lines[3].cells[4], crate::rate_display::hours_text("16", None));
        // The WBS band: its name and the report's band summaries.
        assert_eq!(t.lines[1].title, "SCHEDULE SUMMARY");
        assert_eq!(t.lines[1].cells[2], display_date("2024-07-29 07:00", false));
        assert_eq!(t.lines[1].cells[3], display_date("2024-09-30 17:00", false));
        assert_eq!(t.lines[1].cells[4], crate::rate_display::hours_text("16", None));
        assert_eq!(t.lines[1].cells[0], "");
        // The parent band prints its own summaries.
        assert_eq!(t.lines[0].cells[2], t.lines[1].cells[2]);
        // The PDF carries the whole ID.
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let j = Job { report: Some(&rep), ..job(&r, &g, &none) };
        let out = render(&j, &PageSetup::default()).unwrap();
        assert!(out.pdf.windows(long_id.len()).any(|w| w == long_id.as_bytes()));
        assert_eq!(out.plan.pages_across, 1);
    }

    fn text_section(html: &str) -> Section {
        Section { width: 194, content: SectionContent::Text { html: html.into() } }
    }

    /// The standard header and footer print their sections: a Text/Logo title with its fields filled, the Gantt Chart Legend's
    /// bar names and a Revision Box with its title and columns.
    #[test]
    fn header_and_footer_sections_print() {
        let r = rows(10);
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let setup = PageSetup {
            header_band: Some(Band { sections: vec![text_section("<P align=center><STRONG><FONT size=4>[project_name] Rev</FONT></STRONG></P>")], height_in: 0.75, ..Band::default() }),
            footer_band: Some(Band {
                sections: vec![
                    Section { width: 194, content: SectionContent::GanttLegend },
                    text_section("<P>PROJECT ID: [project_id]</P>"),
                    Section { width: 194, content: SectionContent::RevisionBox { title: "REVISIONS".into(), rows: vec![sam_domain::page_setup::Revision { date: "16-Jul-26".into(), revision: "Baseline".into(), ..Default::default() }] } },
                ],
                height_in: 0.9,
..Band::default()
            }),
..PageSetup::default()
        };
        let out = render(&job(&r, &g, &none), &setup).unwrap();
        let has = |s: &str| out.pdf.windows(s.len()).any(|w| w == s.as_bytes());
        // The legend names the bars as expected.
        for text in ["(Tower Rev)", "(PROJECT ID: T-1)", "(REVISIONS)", "(Approved)", "(Baseline)", "(Remaining Work)"] {
            assert!(has(text), "{text}");
        }
        // The bands take their own heights; the body is what is left.
        let f = frame(&setup).unwrap();
        assert!((f.header.unwrap()[3] - 54.).abs() < 0.01 && (f.footer.unwrap()[3] - 64.8).abs() < 0.01);
        assert!(f.body[1] >= f.header.unwrap()[1] + 54. - 0.01);
    }

    /// The standard Gantt Chart Legend fills its columns top to bottom with the rows its section's height holds, two in a
    /// half-inch footer, so the first row shows the 1st and 3rd bars listed; a column whose swatch does not fit the
    /// section is not printed.
    #[test]
    fn the_legend_fills_columns_with_the_rows_its_section_holds() {
        let fields = Fields { project: "", project_id: "", layout: "", filter: "", data_date: "", span: ("", ""), date: "", time: "", page: 1, pages: 1 };
        let rows_of = |names: &[&str]| {
            let legend: Vec<LegendBar> = names.iter().map(|n| LegendBar { name: (*n).to_owned(), color: [0, 0, 255], marker: false, middle: 1, ends: [None, None] }).collect();
            let mut marks = Vec::new();
            section_marks(&mut marks, &SectionContent::GanttLegend, [0., 0., 250., 36.], &fields, &legend, &BTreeMap::new());
            let mut texts: Vec<(f32, f32, String)> = marks
.iter()
.filter_map(|m| match m { Mark::Text { x, y, text, .. } => Some((*y, *x, text.split(' ').next().unwrap_or_default().to_owned())), _ => None })
.collect();
            texts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let top = texts.first().map_or(0., |t| t.0);
            (texts.iter().filter(|t| (t.0 - top).abs() < 0.1).map(|t| t.2.clone()).collect::<Vec<_>>(), texts.len())
        };
        assert_eq!(rows_of(&["Actual Work", "Remaining Work", "Critical Remaining Work", "Milestone"]), (vec!["Actual".to_owned(), "Critical".into()], 4));
        assert_eq!(rows_of(&["Actual Work", "Critical Remaining Work", "Milestone"]).0, ["Actual", "Milestone"]);
        assert_eq!(rows_of(&["Project Baseline Bar", "Actual Work", "Critical Remaining Work", "Milestone"]).0, ["Project", "Critical"]);
        // A fifth bar would start a third column at 240 points, where its swatch leaves the 250-point section.
        assert_eq!(rows_of(&["Actual Work", "Remaining Work", "Critical Remaining Work", "Milestone", "Summary"]).1, 4);
    }

    /// Predecessor and successor IDs wrap in their cell, smaller when they must; what finds no room is counted, never dropped.
    #[test]
    fn a_list_of_ids_keeps_every_id_or_says_how_many_are_missing() {
        assert_eq!(fit_ids("A1000, A1010", 7.5, 90., 14.).1, ["A1000, A1010"]);
        let (size, lines) = fit_ids("A1000, A1010, A1020, A1030", 7.5, 50., 14.);
        assert!(size < 7.5 && lines.join(" ") == "A1000, A1010, A1020, A1030", "{size} {lines:?}");
        let many = (0..60).map(|n| format!("A{}", 1000 + n * 10)).collect::<Vec<_>>().join(", ");
        let (size, lines) = fit_ids(&many, 7.5, 50., 14.);
        let said = lines.join(" ");
        let (ids, more) = said.rsplit_once(" +").unwrap();
        assert_eq!((size, ids.split(", ").count() + more.parse::<usize>().unwrap()), (4., 60), "{said}");
        assert!(lines.iter().all(|line| text_width(line, size, false) <= 50.1));
    }

    /// Half a date is a wrong date: a value too wide for its column prints smaller.
    #[test]
    fn a_date_too_wide_for_its_column_is_made_smaller_not_cut() {
        let size = shrunk("27-May-27", 7.5, false, 32.);
        assert!(size < 7.5 && size > 4. && text_width("27-May-27", size, false) <= 32. && clip_text("27-May-27", size, false, 32.) == "27-May-27", "{size}");
        assert_eq!(shrunk("27-May-27", 7.5, false, 60.), 7.5);
    }

    /// The years over the months over the weeks, each row its own height, in the heading of every page.
    #[test]
    fn the_scale_prints_the_years_on_a_row_of_their_own() {
        let mut gantt = GanttSettings::default();
        let none = BTreeSet::new();
        let r = rows(200);
        let heading = |gantt: &GanttSettings| {
            let laid = lay_out(&job(&r, gantt, &none), &PageSetup::default()).unwrap();
            laid.pages[0].iter().filter_map(|m| match m { Mark::Text { y, text, .. } => Some((*y, text.clone())), _ => None }).collect::<Vec<_>>()
        };
        gantt.timescale.tiers = Some(sam_domain::layouts::TimescaleTiers::MonthWeek);
        assert!(!heading(&gantt).iter().any(|(_, t)| t == "2026"));
        gantt.timescale.year_line = true;
        let marks = heading(&gantt);
        let year = marks.iter().find(|(_, t)| t == "2026").expect("the year").0;
        let month = marks.iter().find(|(_, t)| ["February", "Feb", "March", "Mar"].contains(&t.as_str())).expect("a month without its year").0;
        assert!((month - year).abs() > 5., "{year} {month}");
        assert_eq!(scale_rows(&gantt.timescale), 3);
        // Years over years would say nothing.
        gantt.timescale.tiers = Some(sam_domain::layouts::TimescaleTiers::YearMonth);
        assert_eq!(scale_rows(&gantt.timescale), 2);
    }

    /// Include on First Page prints the header on page 1 only; No Pages never.
    #[test]
    fn include_on_decides_the_pages_a_band_prints_on() {
        let r = rows(200);
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let mut setup = PageSetup { header_band: Some(Band { include_on: IncludeOn::FirstPage, sections: vec![text_section("<P>[project_name] header</P>")], ..Band::default() }), ..PageSetup::default() };
        let laid = lay_out(&job(&r, &g, &none), &setup).unwrap();
        assert!(laid.pages.len() > 1);
        let shows = |marks: &[Mark]| marks.iter().any(|m| matches!(m, Mark::Text { text, .. } if text == "Tower header"));
        assert!(shows(&laid.pages[0]) && !laid.pages[1..].iter().any(|p| shows(p)));
        setup.header_band.as_mut().unwrap().include_on = IncludeOn::NoPages;
        assert!(!lay_out(&job(&r, &g, &none), &setup).unwrap().pages.iter().any(|p| shows(p)));
    }

    /// Break Page Every Group: each first-level heading starts a page.
    #[test]
    fn break_page_every_group_starts_each_group_on_a_page() {
        let mut r = Rows::default();
        r.data_date = "2026-01-05 08:00".into();
        for gi in 0..3 {
            r.items.push(row(&format!("G{gi}"), true, 0, "", ""));
            for a in 0..4 {
                r.items.push(row(&format!("A{gi}{a}"), false, 1, "2026-02-05 08:00", "2026-02-20 17:00"));
            }
        }
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let setup = PageSetup { break_on_group: true, ..PageSetup::default() };
        let laid = lay_out(&job(&r, &g, &none), &setup).unwrap();
        assert_eq!(laid.plan.starts, vec![0, 5, 10]);
        assert_eq!(laid.plan.pages_down, 3);
        let plain = lay_out(&job(&r, &g, &none), &PageSetup::default()).unwrap();
        assert_eq!(plain.plan.pages_down, 1);
    }

    /// Grid Lines off leaves the table without its row and column lines.
    #[test]
    fn grid_lines_follow_the_options_tab() {
        let r = rows(5);
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let count = |setup: &PageSetup| lay_out(&job(&r, &g, &none), setup).unwrap().pages[0].iter().filter(|m| matches!(m, Mark::Line { color, .. } if *color == GRID)).count();
        assert!(count(&PageSetup::default()) > count(&PageSetup { grid_lines: false, ..PageSetup::default() }));
    }

    #[test]
    fn text_logo_fields_are_filled() {
        let f = Fields { project: "Tower", project_id: "T-1", layout: "Classic", filter: "All Activities", data_date: "2026-01-05 08:00", span: ("2026-01-05 08:00", "2026-06-30 17:00"), date: "23-Nov-26", time: "09:05 PM", page: 2, pages: 7 };
        assert_eq!(fill_fields("[project_name] / [layout_name] / Page [page_number] of [total_pages] [date] [time] [unknown]", &f), "Tower / Classic / Page 2 of 7 23-Nov-26 09:05 PM ");
        assert_eq!(fill_fields("[filter_list]", &f), "All Activities");
        assert_eq!(fill_fields("[project_start] to [project_finish], [program]", &f), format!("{} to {}, SAM Scheduler {}", display_date("2026-01-05 08:00", false), display_date("2026-06-30 17:00", false), env!("CARGO_PKG_VERSION")));
        // The standard page line and the bars' own names print in the language SAM speaks; what a person wrote stays.
        crate::lang::speak("de");
        let (page, own) = (fill_fields(PAGE_LINE, &f), fill_fields("Page [page_number]", &f));
        let mut gantt = sam_domain::layouts::GanttSettings::default();
        let bars = legend(&gantt);
        gantt.bars.entry(sam_domain::layouts::BarKind::Actual).or_default().name = Some("My done work".into());
        let named = legend(&gantt);
        crate::lang::speak("en");
        assert!(page.contains('2') && page.contains('7') && !page.starts_with("Page"), "{page}");
        assert_eq!(own, "Page 2");
        assert!(bars.iter().all(|b| !["Actual Work", "Remaining Work", "Critical Remaining Work"].contains(&b.name.as_str())), "{bars:?}");
        assert!(named.iter().any(|b| b.name == "My done work"));
    }

    /// A picture prints from a JPEG (passed through as DCT data) or an 8-bit grey or RGB PNG; others are not read.
    #[test]
    fn pictures_read_their_size_from_jpeg_and_png() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x20, 0x03, 0x01, 0x22, 0x00];
        let p = jpeg_picture(&jpeg).unwrap();
        assert_eq!((p.width, p.height, p.components, p.jpeg), (32, 16, 3, true));
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let chunk = |png: &mut Vec<u8>, kind: &[u8], body: &[u8]| {
            png.extend_from_slice(&(body.len() as u32).to_be_bytes());
            png.extend_from_slice(kind);
            png.extend_from_slice(body);
            png.extend_from_slice(&[0, 0, 0, 0]);
        };
        chunk(&mut png, b"IHDR", &[0, 0, 0, 4, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
        chunk(&mut png, b"IDAT", &[0x78, 0x9C, 1, 2, 3]);
        chunk(&mut png, b"IEND", &[]);
        let p = png_picture(&png).unwrap();
        assert_eq!((p.width, p.height, p.components, p.jpeg, p.data.len()), (4, 2, 3, false, 5));
        // RGBA (colour type 6) is not printable as it is.
        let mut rgba = png.clone();
        rgba[8 + 8 + 9] = 6;
        assert!(png_picture(&rgba).is_none());
        assert!(jpeg_picture(b"not a picture").is_none());
    }

    /// A band prints in the layout's Levels font and colour for its WBS depth (printlane).
    #[test]
    fn bands_print_in_the_layouts_level_fonts() {
        use ActivityColumn as C;
        let mut layout = ActivityLayout { columns: vec![C::Id, C::Name], ..ActivityLayout::default() };
        layout.band_fonts = vec![sam_domain::layouts::TextFont {
            face: "Arial".into(),
            size: 16,
            bold: true,
            italic: true,
            underline: false,
            strikeout: false,
            color: "#FFFFFF".into(),
            back: Some("#008000".into()),
        }];
        let groups = vec![sam_commands::ReportGroup { wbs_id: "W1".into(), wbs_name: "SCHEDULE SUMMARY".into(), path: vec!["W1".into()] }];
        let row1 = ActivityReportRow { activity_id: "A1".into(), wbs_id: "W1".into(), cells: vec![cell(Some("A1"), ReportCellBasis::Input), cell(Some("Start"), ReportCellBasis::Input)], custom_cells: Vec::new(), highlighted: false, estimates: Default::default() };
        let mut rep = report(layout, vec![row1], groups);
        rep.wbs_bands.insert("W1".into(), sam_commands::BandTotals { totals: vec![None, None], custom_totals: Vec::new() });
        let mut r = Rows::default();
        r.items.push(row("W1", true, 0, "", ""));
        r.items.push(row("A1", false, 1, "2026-02-05 08:00", "2026-02-09 17:00"));
        let shown: Vec<&Row> = r.items.iter().collect();
        let t = table(&shown, Some(&rep), &BTreeMap::new(), None);
        assert_eq!(t.lines[0].band, Some([0, 0x80, 0]));
        assert!(t.lines[0].font.as_ref().is_some_and(|f| f.italic && f.bold));
        assert!(t.lines[1].font.is_none());
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let j = Job { report: Some(&rep), ..job(&r, &g, &none) };
        let laid = lay_out(&j, &PageSetup::default()).unwrap();
        assert!(laid.pages[0].iter().any(|m| matches!(m, Mark::Text { text, bold: true, italic: true, color: [255, 255, 255], .. } if text == "SCHEDULE SUMMARY")));
        let pdf = render(&j, &PageSetup::default()).unwrap().pdf;
        assert!(pdf.windows(21).any(|w| w == b"Helvetica-BoldOblique"));
    }

    /// The standard endpoint shapes print as the screen draws them: the summary bar's downward ends, the milestone diamond.
    #[test]
    fn bar_style_endpoints_print_in_their_shapes() {
        let down = end_points(2, 10., 10., 3., 4.);
        assert_eq!(down.len(), 3);
        assert_eq!(down[2], [10., 14.]);
        assert_eq!(end_points(4, 0., 0., 1., 1.).len(), 4);
        assert_eq!(end_points(10, 0., 0., 2., 2.).len(), 12);
    }

    /// Print Preview draws the marks the PDF draws: the same pages, and every clip closed.
    #[test]
    fn the_preview_and_the_pdf_share_one_page_model() {
        let r = rows(60);
        let g = GanttSettings::default();
        let none = BTreeSet::new();
        let laid = lay_out(&job(&r, &g, &none), &PageSetup::default()).unwrap();
        assert_eq!(laid.pages.len(), render(&job(&r, &g, &none), &PageSetup::default()).unwrap().plan.pages());
        for page in &laid.pages {
            let opened = page.iter().filter(|m| matches!(m, Mark::Clip { .. })).count();
            let closed = page.iter().filter(|m| matches!(m, Mark::EndClip)).count();
            assert_eq!(opened, closed);
        }
    }
}

/// The answer to a finished print to a file.
pub(crate) fn printed_pages(pages: usize, path: &str) -> String {
    if pages == 1 { format!("Printed 1 page to {path}.") } else { format!("Printed {pages} pages to {path}.") }
}
