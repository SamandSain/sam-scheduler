//! Copy, Cut and Paste buttons of the standard dictionary windows.
//! One clipboard slot per window kind lives in egui's temporary memory: Copy keeps the selected row, Cut keeps it and
//! then deletes it, Paste adds a new row from the kept one under a new ID.
use eframe::egui;

fn slot(window: &str) -> egui::Id {
    egui::Id::new(("dictionary-clipboard", window))
}
/// Keep `value` for the window's Paste.
pub fn keep<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, window: &str, value: T) {
    ctx.data_mut(|d| d.insert_temp(slot(window), value));
}
/// The kept row, if Copy or Cut was used in this window kind.
pub fn kept<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, window: &str) -> Option<T> {
    ctx.data(|d| d.get_temp::<T>(slot(window)))
}
/// Which of the three buttons was clicked (Cut and Copy need a selected row, Paste needs a kept one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Cut,
    Copy,
    Paste,
}
pub fn buttons(ui: &mut egui::Ui, has_selection: bool, can_paste: bool) -> Option<Act> {
    buttons_cut(ui, has_selection, has_selection, can_paste)
}
/// The same, with Cut enabled apart from Copy (the standard OBS window keeps Cut disabled).
pub fn buttons_cut(ui: &mut egui::Ui, has_selection: bool, can_cut: bool, can_paste: bool) -> Option<Act> {
    let mut act = None;
    // In a window's side column the three take the standard one column width; in a row, their text's.
    let size = if ui.layout().is_vertical() { crate::compat_dictionary::COLUMN_BUTTON } else { egui::Vec2::ZERO };
    for (label, on, what) in [("Cut", can_cut, Act::Cut), ("Copy", has_selection, Act::Copy), ("Paste", can_paste, Act::Paste)] {
        if crate::dialogs::side_button(ui, on, crate::kit::cmd(label).min_size(size)).clicked() {
            act = Some(what);
        }
    }
    act
}
