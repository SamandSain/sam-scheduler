//! "making sure the UI is fully fixed is #1"). The picture review found each of these dialogs drawing its own list box,
//! its own cluster of unlabeled arrow buttons, its own tab style and its own empty state. They now share these pieces:
//!   * `list_box`: the list at the left, in a frame with its own scroll bar, every row's text clipped to its cell;
//!   * the button column at the right: one width, captioned buttons (`move_buttons`: Move Up / Down / Out / In, with a
//!     tooltip), Help with the others, a small heading over a group of buttons;
//!   * `empty_note`: a sentence in place of a blank box;
//!   * `tabs`: the one tab style (theme::tab);
//!   * `planner_id` / `clipped`: a planner's name or short code in place of an internal id or a raw path.
use crate::lang::told;
use eframe::egui;

use crate::compat_dictionary::{ArrowPress, TreeArrows, COLUMN_BUTTON};

/// The list at the left: a frame of `width` x `height` with its own vertical scroll bar. Rows drawn inside are clipped to
/// the frame, so long text never runs under the button column.
pub(crate) fn list_box<R>(ui: &mut egui::Ui, id: &str, width: f32, height: f32, rows: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    crate::layout::group_frame(ui)
.show(ui, |ui| {
            crate::kit::set_width(ui, width);
            // r18: the box keeps its height with few rows (window rule 3; it shrank to its rows beside a full button column).
            egui::ScrollArea::both().id_salt(("list-box", id)).max_height(height).min_scrolled_height(height).auto_shrink([false, false]).show(ui, |ui| {
                // r18: top to bottom whatever row the box sits in (beside its button column the rows ran left to right:
                // the empty note beside the headings, Financial Period Calendars).
                ui.vertical(|ui| {
                    crate::kit::set_min_width(ui, width - 14.);
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                    rows(ui)
                })
.inner
            })
.inner
        })
}

/// A list's own heading row (bold column titles), each title in a cell of the given width.
pub(crate) fn head_row(ui: &mut egui::Ui, cells: &[(&str, f32)]) {
    crate::kit::row(ui, |ui| {
        for (title, width) in cells {
            crate::theme::left_cell(ui, [*width, 18.], egui::Label::new(egui::RichText::new(told(*title)).family(crate::theme::semibold_family())).truncate());
        }
    });
}

/// What a list says when it has no rows: a sentence, never a blank box.
pub(crate) fn empty_note(ui: &mut egui::Ui, text: &str) {
    ui.add_space(crate::layout::SP_SM);
    ui.label(egui::RichText::new(told(text)).color(crate::theme::SECONDARY));
    ui.add_space(crate::layout::SP_SM);
}

/// A small heading over a group of buttons or fields.
pub(crate) fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(told(text)).small().color(crate::theme::SECONDARY));
}

/// The four moves of a tree row as captioned buttons in the column, grouped under one small heading: Move Up, Move Down,
/// Move Out (to the parent's level) and Move In (under the row above). Replaces the unlabeled arrow cluster (which hung
/// outside the column and left a planner guessing).
pub(crate) fn move_buttons(ui: &mut egui::Ui, can: TreeArrows) -> ArrowPress {
    use crate::icons::{atom, IconId};
    let mut press = ArrowPress::default();
    if !crate::kit::small(ui.ctx()) { caption(ui, "Move the row"); }
    let mut one = |ui: &mut egui::Ui, icon: IconId, label: &str, tip: &str, on: bool| -> bool {
        crate::compat_dictionary::column_button(ui, on, egui::Button::new((atom(icon, 14.), label))).on_hover_text(told(tip)).on_disabled_hover_text(told(tip)).clicked()
    };
    press.up = one(ui, IconId::MoveUp, "Move Up", "Move the row up, before the row above it", can.up);
    press.down = one(ui, IconId::MoveDown, "Move Down", "Move the row down, after the row below it", can.down);
    press.left = one(ui, IconId::MoveLeft, "Move Out", "Move the row out one level, to its parent's level", can.left);
    press.right = one(ui, IconId::MoveRight, "Move In", "Move the row in one level, under the row above it", can.right);
    press
}

/// The tab row of a dialog, one style everywhere (theme::tab: white with a blue top line).
pub(crate) fn tabs(ui: &mut egui::Ui, current: &mut usize, labels: &[&str]) {
    crate::kit::row(ui, |ui| {
        for (i, label) in labels.iter().enumerate() {
            if crate::theme::tab(ui, *current == i, label).clicked() {
                *current = i;
            }
        }
    });
}

/// A label that is clipped to `width` (full text on hover) instead of running under its neighbours.
pub(crate) fn clipped(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
    crate::theme::left_cell(ui, [width, 18.], egui::Label::new(told(text)).selectable(false).truncate()).on_hover_text(told(text))
}

/// The Close button, the first of the dialog's button column (with Help under it), wherever the dialog's body ends.
pub(crate) fn close_button(ui: &mut egui::Ui) -> bool {
    crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
}

/// Move Out / Move In only, for a tree that keeps no sibling order (cost accounts, roles), as captioned buttons.
pub(crate) fn move_levels(ui: &mut egui::Ui, can_out: bool, can_in: bool) -> (bool, bool) {
    use crate::icons::{atom, IconId};
    let one = |ui: &mut egui::Ui, icon: IconId, label: &str, tip: &str, on: bool| -> bool {
        let size = if ui.layout().is_vertical() { COLUMN_BUTTON } else { egui::Vec2::ZERO };
        crate::dialogs::side_button(ui, on, egui::Button::new((atom(icon, 14.), label)).min_size(size)).on_hover_text(told(tip)).on_disabled_hover_text(told(tip)).clicked()
    };
    let out = one(ui, IconId::MoveLeft, "Move Out", "Move the row out one level, to its parent's level", can_out);
    let into = one(ui, IconId::MoveRight, "Move In", "Move the row in one level, under the row above it", can_in);
    (out, into)
}
