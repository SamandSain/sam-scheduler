//! Shared compact table paint and hit regions for the native workspace.
use crate::theme::INK;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Vec2};

/// The header's font: semibold, like the approved look's table headers.
fn header_font() -> FontId {
    crate::theme::semibold(crate::theme::SMALL)
}
/// `text` shortened line by line to `max` points, ending in "…" where a line is cut (text never collides).
pub fn elide(painter: &egui::Painter, text: &str, font: &FontId, max: f32) -> String {
    let width = |s: &str| painter.layout_no_wrap(s.to_owned(), font.clone(), INK).size().x;
    text.split('\n')
.map(|line| {
            if width(line) <= max {
                return line.to_owned();
            }
            let mut cut: String = line.to_owned();
            while !cut.is_empty() && width(&format!("{cut}…")) > max {
                cut.pop();
            }
            format!("{}…", cut.trim_end())
        })
.collect::<Vec<_>>()
.join("\n")
}
pub fn header(ui: &mut egui::Ui, width: f32, height: f32, cols: &[f32], labels: &[&str]) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter().rect_filled(rect, 0., crate::theme::BLUE_TINT);
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1., crate::theme::BLUE_SELECT_EDGE));
    for (i, label) in labels.iter().enumerate() {
        // A label never spills into the next column, however narrow this one is: it ends in "…" instead.
        let right = rect.left() + cols.get(i + 1).copied().unwrap_or(rect.width());
        let clip = Rect::from_min_max(Pos2::new(rect.left() + cols[i], rect.top()), Pos2::new(right, rect.bottom()));
        let text = elide(ui.painter(), label, &header_font(), right - (rect.left() + cols[i]) - 10.);
        ui.painter().with_clip_rect(clip).text(Pos2::new(rect.left() + cols[i] + 7., rect.center().y), Align2::LEFT_CENTER, text, header_font(), INK);
    }
    rect
}
/// Background of a table row; frozen columns repaint it under themselves.
pub fn row_fill(index: usize, selected: bool, group: bool) -> Color32 {
    if selected {
        if crate::theme::high_contrast() { crate::theme::HIGH_SELECT } else { crate::theme::BLUE_SELECT }
    } else if group {
        crate::theme::BLUE_TINT
    } else if index.is_multiple_of(2) {
        crate::theme::STRIPE
    } else {
        crate::theme::CANVAS
    }
}
/// Repaint the header's frozen columns at `shift` so they stay in view while the table scrolls.
pub fn header_frozen(ui: &mut egui::Ui, header: Rect, cols: &[f32], labels: &[&str], count: usize, shift: f32) {
    if count == 0 || count >= cols.len() {
        return;
    }
    let block = Rect::from_min_max(
        Pos2::new(header.left() + shift, header.top()),
        Pos2::new(header.left() + cols[count] + shift, header.bottom()),
);
    ui.painter().rect_filled(block, 0., crate::theme::BLUE_TINT);
    for (i, label) in labels.iter().take(count).enumerate() {
        let clip = Rect::from_min_max(
            Pos2::new(header.left() + cols[i] + shift, header.top()),
            Pos2::new(header.left() + cols[i + 1] + shift, header.bottom()),
);
        let text = elide(ui.painter(), label, &header_font(), cols[i + 1] - cols[i] - 10.);
        ui.painter().with_clip_rect(clip).text(
            Pos2::new(header.left() + cols[i] + shift + 7., header.center().y),
            Align2::LEFT_CENTER,
            text,
            header_font(),
            INK,
);
    }
    ui.painter().line_segment(
        [block.right_top(), block.right_bottom()],
        egui::Stroke::new(1., crate::theme::BORDER),
);
}
pub fn row(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    index: usize,
    selected: bool,
    group: bool,
) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let fill = row_fill(index, selected, group);
    ui.painter().rect_filled(rect, 0., fill);
    // A rule under every row, the reference's grid line.
    // Inside the row's own rectangle, so the next row's fill does not cover it.
    let y = rect.bottom() - 0.5;
    ui.painter().line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], egui::Stroke::new(1., crate::theme::GRID_LINE));
    if selected {
        // The selected row's Sam blue marker (the approved look).
        ui.painter().rect_filled(Rect::from_min_size(rect.min, Vec2::new(3., rect.height())), 0., crate::theme::BLUE);
    }
    (rect, response)
}
/// A cell lined up left, centre or right (a layout's Edit Column alignment, UI-04).
pub fn cell_aligned(
    ui: &mut egui::Ui,
    rect: Rect,
    left: f32,
    right: f32,
    text: egui::RichText,
    align: sam_domain::layouts::ColumnAlign,
) -> Response {
    use sam_domain::layouts::ColumnAlign as A;
    let layout = match align {
        A::Left => return cell(ui, rect, left, right, text),
        A::Center => egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
        A::Right => egui::Layout::right_to_left(egui::Align::Center),
    };
    let cell = Rect::from_min_max(
        Pos2::new(rect.left() + left, rect.top()),
        Pos2::new(rect.left() + right, rect.bottom()),
);
    let label = egui::Label::new(text).truncate().selectable(false).sense(Sense::hover());
    ui.scope_builder(egui::UiBuilder::new().max_rect(cell).layout(layout), |ui| ui.add(label)).inner
}
pub fn cell(
    ui: &mut egui::Ui,
    rect: Rect,
    left: f32,
    right: f32,
    text: egui::RichText,
) -> Response {
    let cell = Rect::from_min_max(
        Pos2::new(rect.left() + left, rect.top()),
        Pos2::new(rect.left() + right, rect.bottom()),
);
    // A tall row (Table Font and Row > Optimize height by row content) wraps its text instead of cutting it.
    let wrap = rect.height() >= 30.;
    let label = egui::Label::new(text)
.wrap_mode(if wrap { egui::TextWrapMode::Wrap } else { egui::TextWrapMode::Truncate })
.selectable(false)
.sense(Sense::hover());
    ui.scope_builder(
        egui::UiBuilder::new()
.max_rect(cell)
.layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| ui.add(label),
)
.inner
}
