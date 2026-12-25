//! Marks an `egui::Grid` as a table for screen readers and for the screen dump (AccessKit role Grid), the way the standard
//! "no grid". Shared by every window: `crate::layout::form_grid(..).show(ui,..).as_grid(ui, "Roles");`.
use crate::lang::told;
use eframe::egui;

pub trait GridRole {
    /// Report this grid as a Grid node named `name` (a hover-only node over the grid's rectangle: it takes no clicks).
    fn as_grid(self, ui: &egui::Ui, name: &str) -> Self;
}

impl<R> GridRole for egui::InnerResponse<R> {
    fn as_grid(self, ui: &egui::Ui, name: &str) -> Self {
        let id = self.response.id.with(("grid-role", name));
        // The part of the grid on screen: a grid wider or taller than its scroll area reports the visible window, as
        // Actuals' projects grid reported 544 px across under a 468 px pane).
        let shown = self.response.rect.intersect(ui.clip_rect());
        let rect = if shown.is_positive() { shown } else { self.response.rect };
        ui.interact(rect, id, egui::Sense::hover())
.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Grid, true, crate::lang::tr(name)));
        self
    }
}

/// Report the captions of a painted table header (`crate::table::header`) as Label nodes over their columns, so a
/// Activity Details Resources grid). Hover-only nodes: they take no clicks.
pub fn header_labels(ui: &egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, header: egui::Rect, cols: &[f32], labels: &[&str]) {
    let base = egui::Id::new(("grid-header", salt));
    for (i, label) in labels.iter().enumerate() {
        let left = header.left() + cols.get(i).copied().unwrap_or(0.);
        let right = header.left() + cols.get(i + 1).copied().unwrap_or(header.width());
        let rect = egui::Rect::from_min_max(egui::pos2(left, header.top()), egui::pos2(right.max(left), header.bottom()));
        ui.interact(rect, base.with(i), egui::Sense::hover())
.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, told(*label)));
    }
}

/// A text box in a grid cell keeps the width its window gives it. egui lets a widget in any
/// column but the last take only that column's width of the frame before, and a text box shrinks to what it is given:
/// a box sized with `desired_width` stayed as narrow as its column was in the window's first frame, often just the
/// header's width (the Bars list's names cut to "Rem" and "Criti"). `cell_width` asks for the width and holds it as
/// the box's least width too, so the column grows to it. Shared by every grid's text boxes.
pub trait CellWidth {
    fn cell_width(self, width: f32) -> Self;
}

impl CellWidth for egui::TextEdit<'_> {
    fn cell_width(self, width: f32) -> Self {
        self.desired_width(width).min_size(egui::vec2(width, 0.))
    }
}
