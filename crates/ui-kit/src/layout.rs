//! sized properly and placed properly too"). Windows used to pick their own gaps (2, 4, 6, 7, 8, 10, 12, 14, 16, 18,
//! 20, 22, 24, 25, 28, 40, 60 points), their own label widths and their own group boxes. They now share these pieces:
//!   * a spacing scale: `SP_XS` 4, `SP_SM` 8, `SP_MD` 12, `SP_LG` 16, `SP_XL` 24. A gap in a window is one of these;
//!   * `form_grid`: labels in one left-aligned column (as wide as the longest label), fields in the next, one row
//!     gap (`SP_SM`) and one column gap (`SP_LG`). Every two-column "label, then its box" layout is this;
//!   * `table_grid`: rows of cells (headings, striped rows) with tight rows (`SP_XS`) and one column gap (`SP_MD`);
//!   * `group` / `group_frame`: the one group box (one border, one inner margin `SP_SM`);
//!   * `Width`: The standard field widths (Short / Medium / Long / Fill) and the `text_row` / `row` helpers that
//!     draw a label and its field in a form grid;
//!   * `stacked`: a label above its field, for a form with no grid (a narrow window, a single field);
//!   * `section`: a bold heading, then its content one `SP_SM` below, with one gap after it.
//! Typography (sizes, weights, colours) is not set here.
#![allow(dead_code)]
use crate::lang::told;
use eframe::egui;

pub const SP_XS: f32 = 4.;
pub const SP_SM: f32 = 8.;
pub const SP_MD: f32 = 12.;
pub const SP_LG: f32 = 16.;
pub const SP_XL: f32 = 24.;

/// The least width of a form's columns: the labels of every form grid in a window start the boxes at the same place, so the boxes
/// of one section stand level with those of the next (Time Units: Units Format and Duration Format).
pub const LABEL_COLUMN: f32 = 96.;

/// Below this width a window stacks the label above its field (`stacked`); at and above it the label stands beside.
pub const NARROW: f32 = 380.;

pub const W_SHORT: f32 = 100.;
pub const W_MEDIUM: f32 = 180.;
pub const W_LONG: f32 = 310.;

/// The widest a dialog's controls are drawn, left of the dialog's button column.
pub const DIALOG_WIDTH: f32 = 690.;
/// The width a dialog's notes wrap at when its controls are narrower (window rule 8: a readable measure, about the reference's
/// dialog width at SAM's text size).
pub const TEXT_MEASURE: f32 = 460.;

/// Standard field widths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    /// A number, a code, a percentage (100).
    Short,
    /// A date, a name, a drop-down (180).
    Medium,
    /// A description, a path (310).
    Long,
    /// Everything the row has left.
    Fill,
}
impl Width {
    pub fn points(self, ui: &egui::Ui) -> f32 {
        match self {
            Width::Short => W_SHORT,
            Width::Medium => W_MEDIUM,
            Width::Long => W_LONG,
            Width::Fill => ui.available_width().max(W_SHORT),
        }
    }
}

/// A form: label column, then the field column; one row gap and one column gap.
pub fn form_grid(id: impl std::hash::Hash + std::fmt::Debug) -> egui::Grid {
    egui::Grid::new(id).spacing([SP_LG, SP_SM]).min_col_width(LABEL_COLUMN)
}

/// A table of cells: tight rows and one column gap.
pub fn table_grid(id: impl std::hash::Hash + std::fmt::Debug) -> egui::Grid {
    egui::Grid::new(id).spacing([SP_MD, SP_XS])
}

/// The one group box frame: the border of every group, with one inner margin.
pub fn group_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(SP_SM as i8))
}

/// A group box that takes the parent's layout (as `ui.group` did).
pub fn group<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    group_frame(ui).show(ui, add)
}

/// A group box whose heading and rows stack top to bottom, the reference's (r17): one border, the heading in semibold on a band
/// across the box's top, then the content with the inner margin.
pub fn section<R>(ui: &mut egui::Ui, heading: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    const BAND: f32 = 22.;
    let margin = egui::Margin { left: SP_SM as i8, right: SP_SM as i8, top: if heading.is_empty() { SP_SM as i8 } else { 0 }, bottom: SP_SM as i8 };
    // A box in a left-to-right row sits beside other controls: it keeps its content's width. Stretched to the window's
    // content edge it pushed what follows it further out each frame until the dialog reached its widest (r18 walk: Find's
    // Direction box ran 500 points past its two radio buttons).
    let stretch = ui.layout().main_dir().is_vertical();
    egui::Frame::new()
.stroke(egui::Stroke::new(1., crate::theme::BORDER))
.fill(crate::theme::CANVAS)
.inner_margin(margin)
.show(ui, |ui| {
            ui.vertical(|ui| {
                // r18 (window rules 8 and 10): the boxes of a dialog share one width, the body's content width, as the
                // reference's group boxes do; the width is the content's, so a box never widens the window.
                // Its outer edge (inner width, right margin and border) ends at the content's right edge, a little inside it, so
                // the box never measures wider than the content it was sized from (sized to the edge exactly, it grew by its
                // border's width every frame up to the window's limit).
                let inner = if stretch { crate::kit::fill_right_known(ui).map(|right| (right - ui.max_rect().left() - SP_SM - 3.).max(0.)) } else { None };
                if let Some(width) = inner {
                    ui.set_min_width(width);
                }
                let band = ui.painter().add(egui::Shape::Noop);
                let top = ui.cursor().top();
                if !heading.is_empty() {
                    ui.add_space(BAND + SP_XS);
                }
                // Lines, footers and boxes inside the box fill to its inner edge, not the window's (r18 walk: Timescale's rule ran
                // through the Date Format box's right side).
                let left = ui.max_rect().left();
                let out = match inner {
                    Some(width) => crate::kit::with_fill(ui, left, width, add),
                    None => add(ui),
                };
                if !heading.is_empty() {
                    // The band spans the box from border to border, whatever width the content took.
                    let content = ui.min_rect();
                    let rect = egui::Rect::from_min_max(egui::pos2(content.left() - SP_SM + 1., top + 1.), egui::pos2(content.right() + SP_SM - 1., top + BAND));
                    let galley = ui.painter().layout_no_wrap(told(heading).into_owned(), crate::theme::semibold(crate::theme::BODY), crate::theme::INK);
                    // r19: the painted heading is in the accessibility tree too, as a label over its band (it was invisible to
                    // screen readers and to the tests that look a section up by its heading).
                    let id = ui.id().with(("section-heading", heading, (top * 10.) as i32));
                    ui.interact(rect, id, egui::Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, told(heading)));
                    ui.painter().set(
                        band,
                        egui::Shape::Vec(vec![
                            egui::Shape::rect_filled(rect, 0., crate::theme::PANEL),
                            egui::Shape::line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1., crate::theme::BORDER)),
                            egui::Shape::galley(egui::pos2(rect.left() + SP_SM, rect.center().y - galley.size().y / 2.), galley, crate::theme::INK),
                        ]),
);
                }
                out
            })
.inner
        })
}

/// A labelled row of a form grid: the label in the first column, the field in the next, then the row ends.
pub fn row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let caption = ui.label(told(label));
    let out = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SP_SM;
        add(ui)
    });
    let _ = caption;
    ui.end_row();
    out.inner
}

/// A labelled one-line text box of a form grid, at a standard width.
pub fn text_row(ui: &mut egui::Ui, label: &str, value: &mut String, width: Width) -> egui::Response {
    let caption = ui.label(told(label));
    let w = width.points(ui);
    let response = ui.add_sized([w, ui.spacing().interact_size.y], egui::TextEdit::singleline(value)).labelled_by(caption.id);
    ui.end_row();
    response
}

/// A label above its field, no grid.
pub fn stacked<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = SP_XS;
        ui.label(told(label));
        add(ui)
    })
.inner
}

/// True when the window is narrow enough that forms stack their labels above the fields.
pub fn is_narrow(ui: &egui::Ui) -> bool {
    ui.available_width() < NARROW
}

/// A gap of the scale between two blocks.
pub fn gap(ui: &mut egui::Ui, size: f32) {
    ui.add_space(size);
}

/// The least width of a command button standing in a row of buttons (not in the dialog's button column): every button of
/// one row is at least this wide, so a row of "Browse...", "Export layouts" and "Import source layout" is even, not ragged.
pub const STRIP_BUTTON: f32 = 128.;

/// A row of buttons (and the odd box beside them): one gap (`SP_SM`) between neighbours and below a wrapped line, every
/// button at least `STRIP_BUTTON` wide, wrapping onto the next line rather than running past the dialog.
pub fn button_strip<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    // Never wider than a dialog's body: a row of wide buttons wraps instead of widening the dialog frame after frame.
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(DIALOG_WIDTH));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(SP_SM, SP_SM);
            add(ui)
        })
.inner
    })
}

/// A button of a `button_strip` row: `STRIP_BUTTON` wide at the least (egui's own minimum is its text).
pub fn strip_button(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    // Its command's icon beside the caption, as every command has (r17; kit::icon_for).
    let text: egui::WidgetText = text.into();
    let icon = crate::kit::icon_for(text.text());
    let text = crate::lang::widget(text);
    let button = match icon {
        Some(icon) => egui::Button::new((crate::icons::atom(icon, 16.), text)).wrap_mode(egui::TextWrapMode::Extend),
        None => egui::Button::new(text),
    };
    ui.add(button.min_size(egui::vec2(STRIP_BUTTON, 0.)))
}

/// A caption band across the room the page has, the reference's group caption (r17; User Preferences "Date Format", "Time
/// Format",...): the heading in semibold on the panel band, a rule above and below it, then a small gap.
pub fn band_heading(ui: &mut egui::Ui, heading: &str) -> egui::Response {
    let heading = &*told(heading);
    ui.add_space(SP_XS);
    let width = ui.available_width().min(DIALOG_WIDTH);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 22.), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0., crate::theme::PANEL);
    painter.line_segment([rect.left_top(), rect.right_top()], egui::Stroke::new(1., crate::theme::BORDER));
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1., crate::theme::BORDER));
    painter.text(egui::pos2(rect.left() + SP_SM, rect.center().y), egui::Align2::LEFT_CENTER, heading, crate::theme::semibold(crate::theme::BODY), crate::theme::INK);
    let name = heading.to_owned();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name.clone()));
    ui.add_space(SP_XS);
    response
}
