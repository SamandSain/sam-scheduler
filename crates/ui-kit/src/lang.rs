//! SAM's words in other languages, for what is drawn: the lookup itself is the crate sam-lang, which the reports use too
//! (crates/lang; a language is one text file in crates/lang/lang). Here are its forms for egui's texts.
pub use sam_lang::*;
use std::borrow::Cow;

/// A caption with its looks, for the shared drawing functions that take any text. Only a whole text of SAM's is said differently:
/// what they are given may be a name a person chose.
pub fn rich(text: eframe::egui::RichText) -> eframe::egui::RichText {
    let said = tr(text.text());
    if said == text.text() { text } else { eframe::egui::RichText::new(said) }
}
/// As `rich`, for a window's title: one with a name in it ("Window Analysis: Harbour Street") is known by its pattern.
pub fn title(text: eframe::egui::RichText) -> eframe::egui::RichText {
    match told(text.text()) { Cow::Owned(said) if said != text.text() => eframe::egui::RichText::new(said), _ => text }
}

/// As `rich`, for the text of a button or a row.
pub fn widget(text: eframe::egui::WidgetText) -> eframe::egui::WidgetText {
    let said = tr(text.text());
    if said == text.text() { text } else { said.into() }
}

/// As `widget`, for a hint or a message: a sentence of SAM's is known by its pattern too.
pub fn message(text: eframe::egui::WidgetText) -> eframe::egui::WidgetText {
    match told(text.text()) { Cow::Owned(said) if said != text.text() => said.into(), _ => text }
}
