//! The "Display: <list>" bar at the top of a dictionary window's list (Admin Categories tabs, Units of Measure, Financial Period
//! was a menu of two entries that never did anything).
use eframe::egui;

/// The bar with the list's name.
pub(crate) fn display_menu(ui: &mut egui::Ui, name: &str) {
    crate::kit::display_caption(ui, name);
}
