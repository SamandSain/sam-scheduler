//! The grid SAM's file and project dialogs draw (column titles, rows, one selected row), in SAM's look.
//! The grid is named for assistive tools and the screen dump as a grid (Role::Grid).
//!
//! One component draws every such list (Open Project, Select A Portfolio, Project Users): the selected row is filled
//! edge to edge in blue-select with a blue marker (never just its text), every other row alternates white and the faint
//! stripe, a band line (an EPS) spans the width in blue-tint, the list never grows wider than a dialog, and an empty
//! list says why it is empty and what to do (r13-uiwalk; DESIGN-MEMORY "Dialogs lay out cleanly").

use crate::lang::told;
use eframe::egui;

/// The widest a grid is drawn, so a list in a window with no width of its own (a modal over a dialog) stays a list.
const MAX_WIDTH: f32 = 640.;
/// A list is never drawn shorter than this many rows, so an empty one still reads as a list.
const MIN_ROWS: f32 = 3.;
const ROW_HEIGHT: f32 = 24.;
/// How far a row's fill reaches past its first and last cell, into the frame's margin, so the selection marker never covers a letter.
const EDGE: f32 = 5.;

/// What the user did in a grid this frame.
#[derive(Default)]
pub struct Picked {
    /// The row clicked once (selected).
    pub selected: Option<usize>,
    /// The row double-clicked (the dialog's default action).
    pub activated: Option<usize>,
}

/// One line of a grid.
#[derive(Clone)]
pub enum Line {
    /// A line that spans the grid and cannot be selected (an EPS band).
    Band(String),
    /// A selectable row: its cells, and the name a screen reader or the screen dump calls the row.
    Row { cells: Vec<String>, name: String },
}

/// Draws `titles` over `rows`; `selected` is highlighted. A click on a row selects it, a double click activates it.
pub fn show(ui: &mut egui::Ui, salt: &str, name: &str, titles: &[&str], rows: &[Vec<String>], selected: Option<usize>) -> Picked {
    show_empty(ui, salt, name, titles, rows, selected, "")
}

/// `show`, with the sentence an empty list shows in place of its rows.
pub fn show_empty(ui: &mut egui::Ui, salt: &str, name: &str, titles: &[&str], rows: &[Vec<String>], selected: Option<usize>, empty: &str) -> Picked {
    let lines: Vec<Line> = rows
.iter()
.map(|cells| Line::Row { name: cells.first().cloned().unwrap_or_default(), cells: cells.clone() })
.collect();
    show_lines(ui, salt, name, titles, &lines, selected, empty)
}

/// Draws `titles` over `lines`; `selected` is the index of the highlighted line. The result's indexes are line indexes.
pub fn show_lines(ui: &mut egui::Ui, salt: &str, name: &str, titles: &[&str], lines: &[Line], selected: Option<usize>, empty: &str) -> Picked {
    let mut picked = Picked::default();
    let frame = crate::layout::group_frame(ui);
    // On a phone two columns fit beside each other: the first, and the second with what the others say after it. Every cell stays in its
    // room, and the whole of it is under the finger.
    let phone = crate::kit::in_bar(ui);
    let width = if phone { crate::kit::within(ui, MAX_WIDTH) - frame.total_margin().sum().x } else { ui.available_width().min(MAX_WIDTH) };
    let told_short: Vec<Line>;
    let (titles, lines) = if phone && titles.len() > 2 {
        told_short = lines.iter().map(|line| match line {
            Line::Row { cells, name } if cells.len() > 2 => Line::Row { name: name.clone(), cells: vec![cells[0].clone(), cells[1..].iter().filter(|cell| !cell.is_empty()).cloned().collect::<Vec<_>>().join(" \u{b7} ")] },
            other => other.clone(),
        }).collect();
        (&titles[..2], told_short.as_slice())
    } else { (titles, lines) };
    let first = if phone && titles.len() > 1 { width * 0.42 } else { width };
    let part = |ui: &mut egui::Ui, column: usize, text: egui::RichText| -> egui::Rect {
        if !phone { return ui.label(text).rect; }
        ui.scope(|ui| { ui.set_max_width(if column == 0 { first } else { width - first - crate::layout::SP_MD }); ui.add(egui::Label::new(text).truncate()).rect }).inner
    };
    let outer = frame.show(ui, |ui| {
        ui.set_max_width(width);
        ui.set_min_width(width.min(520.));
        egui::ScrollArea::vertical().id_salt((salt, "scroll")).max_height(340.).auto_shrink([false, true]).show(ui, |ui| {
            let _rows = crate::kit::ListRows::begin(ui);
            let (left, right) = (ui.max_rect().left(), ui.max_rect().right());
            crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid(salt).num_columns(titles.len().max(1)).min_col_width(if phone { 40. } else { 110. }).min_row_height(ROW_HEIGHT).show(ui, |ui| {
                for t in titles {
                    crate::theme::strong(ui, told(*t));
                }
                ui.end_row();
                let mut stripe = false;
                for (i, line) in lines.iter().enumerate() {
                    // The row's fill goes under its cells: reserve its place in the painter, fill it once the row is drawn.
                    let under = ui.painter().add(egui::Shape::Noop);
                    let mut cells_rect = egui::Rect::NOTHING;
                    match line {
                        Line::Band(text) => {
                            let first = if text.is_empty() { ui.label("") } else { ui.label(egui::RichText::new(told(text)).family(crate::theme::semibold_family())) };
                            cells_rect = cells_rect.union(first.rect);
                            for _ in 1..titles.len() {
                                cells_rect = cells_rect.union(ui.label("").rect);
                            }
                            let band = egui::Rect::from_x_y_ranges((left - EDGE)..=(right + EDGE), full_height(cells_rect));
                            ui.painter().set(under, egui::Shape::rect_filled(band, 0., crate::theme::GROUP));
                            stripe = false;
                        }
                        Line::Row { cells, name } => {
                            let on = selected == Some(i);
                            for (c, cell) in cells.iter().enumerate() {
                                let text = if on && c == 0 { egui::RichText::new(cell).family(crate::theme::semibold_family()) } else { egui::RichText::new(cell) };
                                cells_rect = cells_rect.union(part(ui, c, text));
                            }
                            for _ in cells.len()..titles.len() {
                                cells_rect = cells_rect.union(ui.label("").rect);
                            }
                            let row = egui::Rect::from_x_y_ranges((left - EDGE)..=(right + EDGE), full_height(cells_rect));
                            let whole = ui.interact(row, ui.id().with((salt, "row", i)), egui::Sense::click());
                            whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
                            let fill = if on {
                                crate::theme::BLUE_SELECT
                            } else if whole.hovered() {
                                crate::theme::BLUE_TINT
                            } else if stripe {
                                crate::theme::STRIPE
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            let mut shapes = vec![egui::Shape::rect_filled(row, 0., fill)];
                            if on {
                                shapes.push(egui::Shape::rect_filled(egui::Rect::from_min_size(row.min, egui::vec2(crate::theme::MARKER, row.height())), 0., crate::theme::BLUE));
                            }
                            ui.painter().set(under, egui::Shape::Vec(shapes));
                            if whole.double_clicked() {
                                picked.activated = Some(i);
                            } else if whole.clicked() {
                                picked.selected = Some(i);
                            }
                            stripe = !stripe;
                        }
                    }
                    ui.end_row();
                }
            }));
            if lines.iter().all(|l| matches!(l, Line::Band(_))) {
                ui.add_space(crate::layout::SP_SM);
                if !empty.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(told(empty)).color(crate::theme::SECONDARY)).wrap());
                }
                ui.add_space((MIN_ROWS - lines.len() as f32 - 1.).max(0.) * ROW_HEIGHT);
            }
        });
    });
    mark(ui, salt, name, outer.response.rect);
    picked
}

/// A row's whole height: its cells' centre line, ROW_HEIGHT tall (the fill and the click target are the row, not the text).
fn full_height(cells: egui::Rect) -> egui::Rangef {
    let middle = cells.center().y;
    egui::Rangef::new(middle - ROW_HEIGHT / 2., middle + ROW_HEIGHT / 2.)
}

/// Names `rect` as a grid for assistive tools (and the screen dump) without taking any click.
pub fn mark(ui: &mut egui::Ui, salt: &str, name: &str, rect: egui::Rect) {
    let id = ui.id().with(("file-grid", salt));
    ui.interact(rect, id, egui::Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Grid, true, crate::lang::tr(name)));
}

// ---- A selectable row anywhere else (r13-uiwalk2: "a list row is selected edge to edge everywhere; one helper") ----

/// A selectable row in a plain list (a dictionary's ids, a picker's values, a tree of nodes): the blue-select fill spans
/// the whole row width with the blue marker at its left edge, every other row alternates white and the faint stripe, the
/// whole row is the click target. A drop-in for `ui.selectable_label(selected, text)` where that is one row of many.
pub fn row(ui: &mut egui::Ui, selected: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    // (A list beside a form sets its own width first, as every side-by-side list in a dialog does; a row never fills a whole screen.)
    // A row or a cell shows what a person named: nothing is looked up. A list of SAM's own words passes them through lang::word.
    let text: egui::WidgetText = text.into();
    let name = text.text().to_owned();
    let height = ui.spacing().interact_size.y.max(ROW_HEIGHT - 4.) + 2.;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width().clamp(60., MAX_WIDTH), height), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name.clone()));
    if ui.is_rect_visible(rect) {
        let stripe = next_stripe(ui, rect);
        let spacing = ui.spacing().item_spacing.y / 2.;
        let band = rect.expand2(egui::vec2(EDGE, spacing));
        paint_fill(ui.painter(), band, selected, response.hovered(), stripe);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(6., 0.))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        // A title longer than the row is cut with "..."; the full title shows when the pointer rests on it.
        inner.add(egui::Label::new(text).selectable(false).truncate());
    }
    response
}

/// A selectable row of several columns in a plain list (the EPS tree's ID and Name): the same edge to edge fill, marker,
/// stripe and whole-row click target as `row`, with `contents` drawn left to right inside it (the columns carry their own
/// widths). The row's own response is the click target; the columns inside it take no click.
pub fn columns_row(ui: &mut egui::Ui, selected: bool, name: &str, contents: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let height = ui.spacing().interact_size.y.max(ROW_HEIGHT - 4.) + 2.;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width().clamp(60., MAX_WIDTH), height), egui::Sense::click());
    let name = name.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name.clone()));
    if ui.is_rect_visible(rect) {
        let stripe = next_stripe(ui, rect);
        let spacing = ui.spacing().item_spacing.y / 2.;
        let band = rect.expand2(egui::vec2(EDGE, spacing));
        paint_fill(ui.painter(), band, selected, response.hovered(), stripe);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(6., 0.))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        contents(&mut inner);
    }
    response
}

/// Like `row`, for a list of titles that can be long (help topics): a title longer than the row wraps onto a second line
/// and the row grows to fit, so no title is cut with "..." (r13-uiwalk3).
pub fn row_wrapped(ui: &mut egui::Ui, selected: bool, text: &str) -> egui::Response {
    let width = ui.available_width().clamp(60., MAX_WIDTH);
    let color = ui.visuals().text_color();
    let text = crate::lang::tr(text);
    let galley = ui.painter().layout(text.to_owned(), crate::theme::font(crate::theme::BODY), color, (width - 12.).max(20.));
    let min = ui.spacing().interact_size.y.max(ROW_HEIGHT - 4.) + 2.;
    let height = min.max(galley.size().y + 6.);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let name = text.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name.clone()));
    if ui.is_rect_visible(rect) {
        let stripe = next_stripe(ui, rect);
        let spacing = ui.spacing().item_spacing.y / 2.;
        let band = rect.expand2(egui::vec2(EDGE, spacing));
        paint_fill(ui.painter(), band, selected, response.hovered(), stripe);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(6., 0.))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        inner.add(egui::Label::new(text).selectable(false).wrap());
    }
    response
}

/// The fill of one row of a table (an egui Grid): reserve it before the row's first cell, then draw the row's selectable
/// cell(s) with `cell`. The fill spans from the grid's left edge to the visible right edge, under every cell of the row.
pub struct RowFill {
    under: egui::layers::ShapeIdx,
    left: f32,
    /// The right edge of what the table has drawn so far (its heading row at least): the fill stops there, never at the window's edge.
    right: f32,
}

impl RowFill {
    /// Call before the row's first cell is drawn.
    pub fn begin(ui: &mut egui::Ui) -> Self {
        // The fill runs across the table's columns (as wide as the grid has grown: its headings and earlier rows), never on
        // under the window's button column beside it (r17; Currencies drew its selection and row rules behind Close, Add...).
        // Inside a framed list the row runs to the list's inner edge (window rule 10, kit::list_right).
        let edge = ui.min_rect().right().min(ui.clip_rect().right());
        let edge = crate::kit::list_right(ui).map_or(edge, |r| r.max(edge).min(ui.clip_rect().right() + EDGE));
        Self { under: ui.painter().add(egui::Shape::Noop), left: ui.cursor().min.x, right: edge - EDGE }
    }

    /// A selectable cell of the row: its text, clickable; the row's fill is drawn behind the whole row.
    pub fn cell(&self, ui: &mut egui::Ui, selected: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
        let text: egui::WidgetText = text.into();
        let name = text.text().to_owned();
        let response = ui.add(egui::Label::new(text).selectable(false).sense(egui::Sense::click()));
        // r19: a clickable row cell is a selectable item in the accessibility tree (it was a Label with no name of its own,
        // which a screen reader and the tests' click could not find).
        response.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::ListItem, true, selected, name.clone()));
        self.paint(ui, response.rect, selected, response.hovered());
        response
    }

    /// Fills the row around a cell already drawn (`cell_rect`): `selected` is blue-select with the marker, a hover is the tint.
    pub fn paint(&self, ui: &mut egui::Ui, cell_rect: egui::Rect, selected: bool, hovered: bool) {
        let right = (self.right + EDGE).max(cell_rect.right() + EDGE);
        let middle = cell_rect.center().y;
        let band = egui::Rect::from_x_y_ranges((self.left - EDGE)..=right, egui::Rangef::new(middle - ROW_HEIGHT / 2., middle + ROW_HEIGHT / 2.));
        let hovered = hovered || ui.rect_contains_pointer(band);
        let mut shapes = Vec::new();
        paint_fill_shapes(&mut shapes, band, selected, hovered, false);
        ui.painter().set(self.under, egui::Shape::Vec(shapes));
    }
}

fn paint_fill(painter: &egui::Painter, band: egui::Rect, selected: bool, hovered: bool, stripe: bool) {
    let mut shapes = Vec::new();
    paint_fill_shapes(&mut shapes, band, selected, hovered, stripe);
    painter.add(egui::Shape::Vec(shapes));
}

fn paint_fill_shapes(shapes: &mut Vec<egui::Shape>, band: egui::Rect, selected: bool, hovered: bool, stripe: bool) {
    let fill = if selected {
        crate::theme::BLUE_SELECT
    } else if hovered {
        crate::theme::BLUE_TINT
    } else if stripe {
        crate::theme::STRIPE
    } else {
        egui::Color32::TRANSPARENT
    };
    shapes.push(egui::Shape::rect_filled(band, 0., fill));
    // A rule under every row, the reference's grid line.
    let y = band.bottom() - 0.5;
    shapes.push(egui::Shape::line_segment([egui::pos2(band.left(), y), egui::pos2(band.right(), y)], egui::Stroke::new(1., crate::theme::GRID_LINE)));
    if selected {
        shapes.push(egui::Shape::rect_filled(egui::Rect::from_min_size(band.min, egui::vec2(crate::theme::MARKER, band.height())), 0., crate::theme::BLUE));
    }
}

/// Whether the next row of this list is a striped one: counts the rows drawn in this pass by their left edge and layer.
fn next_stripe(ui: &egui::Ui, rect: egui::Rect) -> bool {
    let key = egui::Id::new(("row-stripe", ui.layer_id(), rect.left().round() as i32));
    let pass = ui.ctx().cumulative_pass_nr();
    let count = ui.data_mut(|d| {
        let slot = d.get_temp_mut_or_insert_with::<(u64, u32)>(key, || (pass, 0));
        if slot.0 != pass {
            *slot = (pass, 0);
        }
        slot.1 += 1;
        slot.1
    });
    count % 2 == 0
}

/// The selectable first cell of a table row (an egui Grid row whose first cell is its name): `RowFill::begin` and `cell` in one.
pub fn cell(ui: &mut egui::Ui, selected: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    RowFill::begin(ui).cell(ui, selected, text)
}

/// What an empty plain list says, in the same plain words as an empty `show_empty` grid: why the list is empty and what to do.
pub fn empty_note(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(told(text)).color(crate::theme::SECONDARY)).wrap());
}
