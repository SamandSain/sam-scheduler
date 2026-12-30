//! Helpers regarding text selection for labels and text edit.

pub mod accesskit_text;

mod cursor_range;
mod label_text_selection;
pub mod text_cursor_state;
pub mod visuals;

pub use cursor_range::CCursorRange;
pub use label_text_selection::LabelSelectionState;
pub use text_cursor_state::TextCursorState;

// SAM: the finished picture can be turned about its middle (ui-kit mirror.rs: SAM in Persian starts at the right edge) while the texts in
// it stay upright. Inside a text, a place in the layout and the place seen there are then each other's mirror image.
std::thread_local! {
    static MIRRORED: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

/// SAM: the pass that now begins on this thread will be turned (or not).
pub fn set_mirrored(on: bool) {
    MIRRORED.with(|m| m.set(on));
    epaint::text::set_from_the_right(on);
}

/// SAM: will the pass being drawn on this thread be turned?
pub fn mirrored() -> bool {
    MIRRORED.with(core::cell::Cell::get)
}

/// SAM: `x` in `galley`, from the layout to what is seen or back.
pub(crate) fn turned(galley: &crate::Galley, x: f32) -> f32 {
    if mirrored() {
        galley.rect.left() + galley.rect.right() - x
    } else {
        x
    }
}
