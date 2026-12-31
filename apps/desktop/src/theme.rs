//! SAM's look (colours, fonts, buttons, windows) lives in sam-ui-kit, which the browser build shares. This adds the one
//! piece that needs the desktop's help topics.
use eframe::egui;
pub use sam_ui_kit::theme::*;

/// The foot of a preference window: Help then Close at the right (User and Admin Preferences); `topic` is the help
/// topic. True when Close was pressed. SAM's own commands for the window go left of it, drawn by `left`.
pub fn help_close_row(ui: &mut egui::Ui, topic: &'static str, left: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut close = false;
    if crate::kit::in_bar(ui) {
        // On a phone the two stand in the bar at the foot of the screen; the window's own buttons keep their row.
        ui.horizontal_wrapped(left);
        ui.vertical(|ui| {
            close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close")).clicked();
            crate::dialog_help::column_button(ui, topic, egui::vec2(96., 0.));
        });
        crate::dialog_help::topic_text(ui, topic);
        return close;
    }
    // Window rule 8: Help and Close end at the content's right edge without claiming the dialog's whole room.
    let right_width = 2. * 96. + ui.spacing().item_spacing.x;
    crate::kit::split_row(ui, left, right_width, |ui| {
        crate::dialog_help::column_button(ui, topic, egui::vec2(96., 0.));
        close = ui.add(crate::kit::cmd("Close").min_size(egui::vec2(96., 0.))).clicked();
    });
    crate::dialog_help::topic_text(ui, topic);
    close
}
