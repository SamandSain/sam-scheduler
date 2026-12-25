//! The standard "Display: <list>" button at the top of a dictionary window's list (Admin Categories tabs, Currencies, Units of
//! SAM shows the same button with the menu items the standard behaviour offers there, greyed where the window has no such view.
use crate::lang::{told, tr};
use eframe::egui;

/// The button, captioned `Display: <name>`.
pub(crate) fn display_menu(ui: &mut egui::Ui, name: &str) {
    crate::kit::display_menu(ui, &format!("Display: {name}"), |ui| {
        for label in ["Columns", "Table Font and Row..."] {
            ui.add_enabled(false, egui::Button::new(told(label))).on_disabled_hover_text(tr("Not in SAM's version of this window: the list keeps its own columns, font and order"));
        }
    });
}
