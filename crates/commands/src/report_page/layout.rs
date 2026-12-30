//! Laying a [`Page`] out on paper: page breaks, the repeating table header, bars and the footer.
use super::text::{fit_text, text_width};
use super::{Align, Bar, Cell, Mark, Page, PageMarks, Paper, Rgb, Row, TextAlign, Tone};
use sam_exchange::xlsx_table::{BAR_BASE, BAR_BLUE, BAR_DONE, BAR_RED};

const MARGIN: f32 = 36.0;
const FONT: f32 = 8.0;
const ROW_H: f32 = 15.0;
const HEAD_H: f32 = 18.0;
const TICKS_H: f32 = 9.0;
const FOOT_H: f32 = 16.0;
/// Between the last note and the table.
const NOTES_GAP: f32 = 5.0;
const INK: Rgb = [29, 43, 54];
const GREY: Rgb = [91, 107, 120];
const RULE: Rgb = [225, 232, 238];
const BAND: Rgb = [223, 234, 242];
const HEAD: Rgb = [238, 243, 247];
const RED: Rgb = [168, 57, 47];
const GREEN: Rgb = [46, 110, 79];
const BOX: Rgb = [201, 214, 223];

fn row_height(_row: &Row) -> f32 {
    ROW_H
}

/// A note on as many lines as it needs: how to fix a failed check is a paragraph, not a line.
fn note_lines(note: &str, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for part in note.split('\n') {
        let mut line = String::new();
        // Chinese, Japanese and Korean may break between any two letters; the others between words.
        for word in part.split_inclusive(|c: char| c == ' ' || ('\u{2E80}'..'\u{D7B0}').contains(&c) || ('\u{FF00}'..'\u{FFF0}').contains(&c)) {
            if !line.is_empty() && text_width(&format!("{line}{}", word.trim_end()), 8.5, false) > width {
                lines.push(std::mem::take(&mut line).trim_end().to_owned());
            }
            line.push_str(word);
        }
        lines.push(line.trim_end().to_owned());
    }
    lines
}

/// The largest size, down to 7 points, at which a figure's value stands in its box whole.
fn figure_size(value: &str, width: f32) -> f32 {
    [15.0, 13.0, 11.0, 9.0, 8.0, 7.0].into_iter().find(|size| text_width(value, *size, true) <= width).unwrap_or(7.0)
}

/// The height of the title block on the first page, and of the running title on the others.
fn title_height(page: &Page, first: bool, width: f32) -> f32 {
    if !first {
        return 20.0;
    }
    let meta = page.meta.len() as f32 * 11.0 + 6.0;
    let mut h = meta.max(36.0) + 8.0;
    if !page.figures.is_empty() {
        h += 46.0;
    }
    h += page.notes.iter().map(|note| note_lines(note, width).len()).sum::<usize>() as f32 * 12.0 + if page.notes.is_empty() { 0.0 } else { NOTES_GAP };
    h
}

fn head_height(page: &Page) -> f32 {
    if page.table.columns.iter().any(|c| !c.ticks.is_empty()) { HEAD_H + TICKS_H } else { HEAD_H }
}

/// The rows each page holds. A band never ends a page: it moves to the next page with the row that follows it.
fn break_pages(page: &Page, paper: Paper) -> Vec<std::ops::Range<usize>> {
    let (w, h) = paper.points();
    let limit = h - MARGIN - FOOT_H;
    let rows = &page.table.rows;
    let mut pages = vec![];
    let mut start = 0;
    loop {
        let first = pages.is_empty();
        let mut y = MARGIN + title_height(page, first, w - 2.0 * MARGIN) + head_height(page);
        let mut i = start;
        while i < rows.len() {
            let mut need = row_height(&rows[i]);
            if matches!(rows[i], Row::Band { .. }) {
                // The band and every band right after it, then the first row that is not a band.
                let mut j = i + 1;
                while j < rows.len() && matches!(rows[j], Row::Band { .. }) {
                    need += row_height(&rows[j]);
                    j += 1;
                }
                if j < rows.len() {
                    need += row_height(&rows[j]);
                }
            }
            if y + need > limit && i > start {
                break;
            }
            y += row_height(&rows[i]);
            i += 1;
        }
        pages.push(start..i);
        if i >= rows.len() {
            break;
        }
        start = i;
    }
    pages
}

struct Drawing {
    marks: Vec<Mark>,
}

impl Drawing {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: Rgb) {
        self.marks.push(Mark::Rect { x, y, w, h, fill });
    }
    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgb, width: f32) {
        self.marks.push(Mark::Line { x1, y1, x2, y2, color, width });
    }
    fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, color: Rgb, align: TextAlign, text: &str) {
        if text.is_empty() {
            return;
        }
        self.marks.push(Mark::Text { x, y, size, bold, color, align, text: text.to_owned() });
    }
}

fn tone_color(tone: Tone) -> (Rgb, bool) {
    match tone {
        Tone::Plain => (INK, false),
        Tone::Red => (RED, true),
        Tone::Green => (GREEN, false),
    }
}

fn align_x(align: Align, x: f32, w: f32) -> (f32, TextAlign) {
    match align {
        Align::Left => (x + 3.0, TextAlign::Left),
        Align::Right => (x + w - 3.0, TextAlign::Right),
        Align::Center => (x + w / 2.0, TextAlign::Center),
    }
}

/// Lay every page out on `paper`, numbered "Page n of m" across all of them. The table header repeats on every printed
/// page, a band never ends a page, and the footer reads "Page n of m · printed <date>".
pub fn lay_out(pages: &[Page], paper: Paper) -> Vec<PageMarks> {
    let total: usize = pages.iter().map(|p| break_pages(p, paper).len()).sum();
    let mut out = vec![];
    for page in pages {
        let offset = out.len();
        out.extend(lay_out_one(page, paper, offset, total));
    }
    out
}

fn lay_out_one(page: &Page, paper: Paper, offset: usize, total: usize) -> Vec<PageMarks> {
    let (w, h) = paper.points();
    let body_w = w - 2.0 * MARGIN;
    let columns = &page.table.columns;
    let share_sum: f32 = columns.iter().map(|c| c.share.max(0.01)).sum::<f32>().max(0.01);
    let mut xs = vec![];
    let mut widths = vec![];
    let mut x = MARGIN;
    for c in columns {
        let cw = body_w * c.share.max(0.01) / share_sum;
        xs.push(x);
        widths.push(cw);
        x += cw;
    }
    let pages = break_pages(page, paper);
    let mut out = vec![];
    for (n, range) in pages.iter().enumerate() {
        let first = n == 0;
        let mut d = Drawing { marks: vec![] };
        let mut y = MARGIN;
        if first {
            d.text(MARGIN, y + 14.0, 16.0, true, INK, TextAlign::Left, &fit_text(&page.title, 16.0, true, body_w * 0.6));
            d.text(MARGIN, y + 27.0, 9.0, false, GREY, TextAlign::Left, &fit_text(&page.project_line, 9.0, false, body_w * 0.6));
            for (i, line) in page.meta.iter().enumerate() {
                d.text(w - MARGIN, y + 9.0 + i as f32 * 11.0, 8.5, false, GREY, TextAlign::Right, &fit_text(line, 8.5, false, body_w * 0.38));
            }
            y += (page.meta.len() as f32 * 11.0 + 6.0).max(36.0) + 8.0;
            if !page.figures.is_empty() {
                let count = page.figures.len() as f32;
                let share = (body_w - 8.0 * (count - 1.0)) / count;
                let mut fx = MARGIN;
                for f in &page.figures {
                    // A sentence in a box ("8 of 11 counted checks pass") makes its box wider, as far as the page has room.
                    let fw = (text_width(&f.value, 15.0, true) + 14.5).max(170.0).min(share);
                    d.rect(fx, y, fw, 40.0, BOX);
                    d.rect(fx + 0.5, y + 0.5, fw - 1.0, 39.0, [255, 255, 255]);
                    d.text(fx + 7.0, y + 10.5, 7.5, false, GREY, TextAlign::Left, &fit_text(&f.label, 7.5, false, fw - 14.0));
                    let (color, _) = tone_color(f.tone);
                    let size = figure_size(&f.value, fw - 14.0);
                    d.text(fx + 7.0, y + 25.5, size, true, color, TextAlign::Left, &fit_text(&f.value, size, true, fw - 14.0));
                    if let Some(note) = &f.note {
                        // Its letters stay clear of the box's edge, the ones that hang below the line as well.
                        d.text(fx + 7.0, y + 35.0, 6.5, false, GREY, TextAlign::Left, &fit_text(note, 6.5, false, fw - 14.0));
                    }
                    fx += fw + 8.0;
                }
                y += 46.0;
            }
            for line in page.notes.iter().flat_map(|note| note_lines(note, body_w)) {
                d.text(MARGIN, y + 9.0, 8.5, false, INK, TextAlign::Left, &fit_text(&line, 8.5, false, body_w));
                y += 12.0;
            }
            if !page.notes.is_empty() {
                y += NOTES_GAP;
            }
        } else {
            d.text(MARGIN, y + 11.0, 10.0, true, INK, TextAlign::Left, &fit_text(&sam_lang::trs(format!("{} (continued)", page.title)), 10.0, true, body_w * 0.7));
            y += 20.0;
        }
        // The table header, on every page.
        let head_h = head_height(page);
        d.rect(MARGIN, y, body_w, head_h, HEAD);
        for (i, c) in columns.iter().enumerate() {
            let (tx, al) = align_x(c.align, xs[i], widths[i]);
            let title_y = y + 12.0;
            d.text(tx, title_y, FONT, true, INK, al, &fit_text(&c.title, FONT, true, widths[i] - 6.0));
            if !c.ticks.is_empty() {
                let day_w = (widths[i] - 4.0) / c.ticks.len() as f32;
                let widest = c.ticks.iter().map(|t| text_width(t, 6.0, false)).fold(0.0f32, f32::max) + 1.5;
                let step = (widest / day_w).ceil().max(1.0) as usize;
                for (k, tick) in c.ticks.iter().enumerate() {
                    if k % step == 0 {
                        d.text(xs[i] + 2.0 + (k as f32 + 0.5) * day_w, y + head_h - 3.0, 6.0, false, GREY, TextAlign::Center, tick);
                    }
                }
            }
        }
        d.line(MARGIN, y + head_h, MARGIN + body_w, y + head_h, GREY, 0.6);
        y += head_h;
        for row in &page.table.rows[range.clone()] {
            match row {
                Row::Band { label } => {
                    d.rect(MARGIN, y, body_w, ROW_H, BAND);
                    d.text(MARGIN + 4.0, y + 10.5, FONT, true, INK, TextAlign::Left, &fit_text(label, FONT, true, body_w - 8.0));
                }
                Row::Cells { cells } => {
                    for (i, cell) in cells.iter().enumerate().take(columns.len()) {
                        draw_cell(&mut d, cell, columns[i].align, xs[i], y, widths[i]);
                    }
                    d.line(MARGIN, y + ROW_H, MARGIN + body_w, y + ROW_H, RULE, 0.4);
                }
            }
            y += ROW_H;
        }
        // The footer.
        let foot_y = h - MARGIN;
        d.line(MARGIN, foot_y - 9.0, MARGIN + body_w, foot_y - 9.0, RULE, 0.5);
        d.text(MARGIN, foot_y, 7.5, false, GREY, TextAlign::Left, &fit_text(&page.footer, 7.5, false, body_w * 0.65));
        d.text(w - MARGIN, foot_y, 7.5, false, GREY, TextAlign::Right, &sam_lang::trs(format!("Page {} of {} \u{00B7} printed {}", offset + n + 1, total, page.printed)));
        out.push(PageMarks { width: w, height: h, marks: d.marks });
    }
    out
}

fn draw_cell(d: &mut Drawing, cell: &Cell, align: Align, x: f32, y: f32, w: f32) {
    let base = y + 10.5;
    let (tx, al) = align_x(align, x, w);
    match cell {
        Cell::Empty => {}
        Cell::Text(t) | Cell::Date(t) | Cell::Number(t) => d.text(tx, base, FONT, false, INK, al, &fit_text(t, FONT, false, w - 6.0)),
        Cell::Mark { text, tone } => {
            let (color, bold) = tone_color(*tone);
            d.text(tx, base, FONT, bold, color, al, &fit_text(text, FONT, bold, w - 6.0));
        }
        Cell::Note(t) => d.text(x + 3.0, base, 7.0, false, GREY, TextAlign::Left, &fit_text(t, 7.0, false, w - 6.0)),
        Cell::Bar(bar) => draw_bar(d, bar, x, y, w),
    }
}

fn draw_bar(d: &mut Drawing, bar: &Bar, x: f32, y: f32, w: f32) {
    let of = bar.of_days.max(1) as f32;
    let day_w = (w - 4.0) / of;
    d.marks.push(Mark::Clip { x, y, w, h: ROW_H });
    if bar.days > 0 {
        let bx = x + 2.0 + bar.first_day as f32 * day_w;
        let bw = bar.days as f32 * day_w;
        d.rect(bx, y + 3.0, bw, 7.0, if bar.critical { BAR_RED } else { BAR_BLUE });
        let done = bar.done.clamp(0.0, 1.0);
        if done > 0.0 {
            d.rect(bx, y + 3.0, bw * done, 7.0, BAR_DONE);
        }
    }
    if let Some(span) = bar.baseline {
        d.rect(x + 2.0 + span.first_day as f32 * day_w, y + 11.0, span.days as f32 * day_w, 2.0, BAR_BASE);
    }
    d.marks.push(Mark::EndClip);
}
