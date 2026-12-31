//! The standard notes box (screenblk): the formatted notes under a dictionary's list (OBS General, Funding Sources, Cost
//! (TfrmHTMLEditor: a formatting toolbar over the note, OK and Cancel at the foot); SAM's editor is rich_editor.rs, and
//! what OK keeps is what SAM's sanitizer returns. The standard behaviour keeps these notes as HTML (OBS obs_descr, for one), so SAM keeps
//! the sanitized HTML; a plain note saved by an earlier SAM build shows as written and opens in the editor as a
//! paragraph. Print writes the note as a page beside the workspace; Copy puts its text on the clipboard.
use crate::lang::told;
use eframe::egui;

/// The editor window while it is open: the note's HTML as typed and the toolbar's prompts.
#[derive(Clone, Debug, Default)]
pub(crate) struct Editor {
    pub(crate) text: String,
    state: crate::rich_editor::EditorState,
    error: Option<String>,
    /// for an OBS element); None keeps SAM's "Modify".
    title: Option<String>,
}

/// Which of the standard three buttons was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Modify,
    Print,
    Copy,
}

/// How the editor window ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Done {
    /// OK: the sanitized note to keep.
    Keep(String),
    Cancel,
}

/// Whether a stored note is HTML (the standard notes and SAM's own since screenblk) rather than plain text.
pub(crate) fn is_html(note: &str) -> bool {
    note.trim_start().starts_with('<')
}

/// The note's text without its formatting (Copy, and lists that show one line of it).
pub(crate) fn plain(note: &str) -> String {
    if is_html(note) { sam_domain::rich_text::to_plain(note) } else { note.to_owned() }
}

/// The editor opened on `note`.
pub(crate) fn editor(note: &str) -> Editor {
    let text = if is_html(note) || note.is_empty() { note.to_owned() } else { sam_domain::rich_text::from_plain(note) };
    Editor { text, ..Editor::default() }
}

/// The editor opened on `note` under the standard title for it; an empty title draws no title, as the standard OBS editor has none
///.
pub(crate) fn editor_titled(note: &str, title: impl Into<String>) -> Editor {
    Editor { title: Some(title.into()), ..editor(note) }
}

/// The note as the standard behaviour shows it under the list: read only, in a box of `size`, with its formatting.
pub(crate) fn show_note(ui: &mut egui::Ui, id_salt: &str, note: &str, size: egui::Vec2) {
    let size = egui::vec2(crate::kit::within(ui, size.x), size.y);
    crate::layout::group_frame(ui).show(ui, |ui| {
        ui.set_min_size(size - egui::vec2(12., 12.));
        ui.set_max_width(size.x - 12.);
        egui::ScrollArea::vertical().id_salt(("html-note", id_salt)).max_height(size.y - 12.).show(ui, |ui| {
            if is_html(note) {
                match sam_domain::rich_text::sanitize(note) {
                    Ok(clean) => crate::rich_text::show(ui, &clean),
                    Err(_) => {
                        ui.label(plain(note));
                    }
                }
            } else {
                ui.label(told(note));
            }
        });
    });
}

/// The standard Modify, Print and Copy under the note (85 x 21 each). Modify needs `can_modify`; Print and Copy need a note.
pub(crate) fn buttons(ui: &mut egui::Ui, can_modify: bool, has_note: bool) -> Option<Act> {
    let size = egui::vec2(85., 21.);
    let mut act = None;
    crate::kit::row(ui, |ui| {
        if crate::dialogs::side_button(ui, can_modify, crate::kit::cmd("Modify").min_size(size)).clicked() {
            act = Some(Act::Modify);
        }
        if crate::dialogs::side_button(ui, has_note, crate::kit::cmd("Print").min_size(size)).clicked() {
            act = Some(Act::Print);
        }
        if crate::dialogs::side_button(ui, has_note, crate::kit::cmd("Copy").min_size(size)).clicked() {
            act = Some(Act::Copy);
        }
    });
    act
}

/// Print: the note as a page beside the workspace (named after `stem`), titled `title`; the message to show.
pub(crate) fn print(workspace: &std::path::Path, stem: &str, title: &str, note: &str) -> Result<String, String> {
    let body = if is_html(note) { sam_domain::rich_text::sanitize(note)? } else { sam_domain::rich_text::from_plain(note) };
    let escaped = title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let html = format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>{escaped}</title><style>body{{font-family:Segoe UI,Arial,sans-serif}}</style></head><body><h2>{escaped}</h2>{body}</body></html>");
    crate::compat_dictionary::write_print(workspace, stem, &html)
}

/// Copy: the note's text on the clipboard.
pub(crate) fn copy(ctx: &egui::Context, note: &str) {
    ctx.copy_text(plain(note));
}

/// The standard HTML editor window (Modify) over the window that opened it. `Some` once OK or Cancel ends it; a note the
/// sanitizer refuses keeps the window open with the reason.
pub(crate) fn show_editor(ctx: &egui::Context, id: &str, editor: &mut Editor) -> Option<Done> {
    let mut done = None;
    let window = crate::theme::Modal::new(egui::Id::new(("html-note-editor", id))).show(ctx, |ui| {
        crate::kit::set_min_width(ui, 680.);
        match editor.title.as_deref() {
            None => {
                crate::theme::heading(ui, "Modify");
            }
            Some("") => {}
            Some(title) => {
                crate::theme::heading(ui, title);
            }
        }
        crate::rich_editor::show(ui, &format!("html-note-editor-{id}"), &mut editor.state, &mut editor.text, 14);
        if let Some(e) = &editor.error {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
        crate::kit::row(ui, |ui| {
            ui.add_space(400.);
            if crate::dialogs::column_button(ui, crate::theme::primary_button("OK")).clicked() {
                match sam_domain::rich_text::sanitize(&editor.text) {
                    Ok(clean) => done = Some(Done::Keep(clean)),
                    Err(e) => editor.error = Some(e),
                }
            }
            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                done = Some(Done::Cancel);
            }
        });
    });
    if done.is_none() && crate::kit::dismissed(&window) {
        done = Some(Done::Cancel);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_notes_open_as_a_paragraph_and_html_stays_html() {
        assert!(!is_html("Site office"));
        assert!(is_html("  <p>Site</p>"));
        assert_eq!(editor("Site office").text, sam_domain::rich_text::from_plain("Site office"));
        assert_eq!(editor("<p>x</p>").text, "<p>x</p>");
        assert_eq!(editor("").text, "");
        assert_eq!(plain("Site office"), "Site office");
        assert_eq!(plain("<p>Site <b>office</b></p>"), "Site office");
    }

    #[test]
    fn a_titled_editor_keeps_the_note_and_reference_title() {
        let e = editor_titled("Capital funding", "Capital programme - Funding Source Description");
        assert_eq!(e.text, sam_domain::rich_text::from_plain("Capital funding"));
        assert_eq!(e.title.as_deref(), Some("Capital programme - Funding Source Description"));
        assert_eq!(editor_titled("<p>North division</p>", "").title.as_deref(), Some(""), "the OBS editor has no title");
        assert_eq!(editor("x").title, None);
    }
}
