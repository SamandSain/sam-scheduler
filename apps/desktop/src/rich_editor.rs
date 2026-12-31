//! Click-to-format editor for formatted notes (INTERFACE-033, part 2).
//!
//! egui has no rich text widget, so the editor is a text box holding the note's HTML
//! with a toolbar that works on the selection or the caret: Bold, Italic and Underline
//! wrap (and unwrap) the selected text, headings, bullets and numbered lists wrap the
//! selected lines, and Link, Image and Table insert at the caret. Ctrl+B, Ctrl+I and
//! Ctrl+U do the same from the keyboard. `apply` is pure (character positions in, new
//! text and selection out) so the rules are testable without a window. Nothing the
//! editor writes is trusted: the notebook saves only what the sanitizer returns, and
//! the preview shows exactly that. Fonts, colours and alignment are not offered
//! (not mapped from the standard behaviour; behaviour).
use crate::lang::tr;
use eframe::egui;
use egui::text::{CCursor, CCursorRange};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Underline,
    Heading(u8),
    Paragraph,
    Bullets,
    Numbered,
    Link(String),
    Image { src: String, alt: String },
    Table { rows: usize, cols: usize },
    /// Removes tags from the selection (or the whole note when nothing is selected).
    Clear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub text: String,
    /// Selection after the edit, as character positions (start, end).
    pub selection: (usize, usize),
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |(i, _)| i)
}

fn escape_attr(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

fn strip_tags(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// Replaces `[start, end)` (character positions) by `piece` and places the selection
/// over `piece[sel_from..sel_to]` (character offsets inside `piece`).
fn splice(text: &str, start: usize, end: usize, piece: &str, sel_from: usize, sel_to: usize) -> Edit {
    let (b0, b1) = (byte_at(text, start), byte_at(text, end));
    let mut out = String::with_capacity(text.len() + piece.len());
    out.push_str(&text[..b0]);
    out.push_str(piece);
    out.push_str(&text[b1..]);
    Edit { text: out, selection: (start + sel_from, start + sel_to) }
}

fn inline_tag(text: &str, start: usize, end: usize, tag: &str) -> Edit {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let selected = &text[byte_at(text, start)..byte_at(text, end)];
    let len = selected.chars().count();
    // Toggle off: the selection is already wrapped in this tag.
    if selected.starts_with(&open) && selected.ends_with(&close) && selected.len() >= open.len() + close.len() {
        let inner = &selected[open.len()..selected.len() - close.len()];
        let n = inner.chars().count();
        return splice(text, start, end, inner, 0, n);
    }
    // Toggle off: the tags sit just outside the selection.
    let (b0, b1) = (byte_at(text, start), byte_at(text, end));
    if text[..b0].ends_with(&open) && text[b1..].starts_with(&close) {
        let o = open.chars().count();
        let c = close.chars().count();
        let edit = splice(text, start - o, end + c, selected, 0, len);
        return edit;
    }
    let piece = format!("{open}{selected}{close}");
    let o = open.chars().count();
    splice(text, start, end, &piece, o, o + len)
}

fn block_tag(text: &str, start: usize, end: usize, tag: &str) -> Edit {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let selected = &text[byte_at(text, start)..byte_at(text, end)];
    let len = selected.chars().count();
    let piece = format!("{open}{selected}{close}");
    let o = open.chars().count();
    splice(text, start, end, &piece, o, o + len)
}

fn list(text: &str, start: usize, end: usize, tag: &str) -> Edit {
    let selected = &text[byte_at(text, start)..byte_at(text, end)];
    let items: Vec<&str> = selected.lines().filter(|l| !l.trim().is_empty()).collect();
    if items.is_empty() {
        let piece = format!("<{tag}><li></li></{tag}>");
        let at = format!("<{tag}><li>").chars().count();
        return splice(text, start, end, &piece, at, at);
    }
    let mut piece = format!("<{tag}>");
    for item in &items {
        piece.push_str("<li>");
        piece.push_str(item.trim());
        piece.push_str("</li>");
    }
    piece.push_str(&format!("</{tag}>"));
    let n = piece.chars().count();
    splice(text, start, end, &piece, 0, n)
}

/// Applies `format` to the character range `selection` of `text` (any order, clamped).
pub fn apply(text: &str, selection: (usize, usize), format: &Format) -> Edit {
    let total = text.chars().count();
    let (a, b) = (selection.0.min(total), selection.1.min(total));
    let (start, end) = (a.min(b), a.max(b));
    match format {
        Format::Bold => inline_tag(text, start, end, "b"),
        Format::Italic => inline_tag(text, start, end, "i"),
        Format::Underline => inline_tag(text, start, end, "u"),
        Format::Heading(level) => block_tag(text, start, end, &format!("h{}", (*level).clamp(1, 3))),
        Format::Paragraph => block_tag(text, start, end, "p"),
        Format::Bullets => list(text, start, end, "ul"),
        Format::Numbered => list(text, start, end, "ol"),
        Format::Link(url) => {
            let selected = &text[byte_at(text, start)..byte_at(text, end)];
            let label = if selected.is_empty() { escape_attr(url) } else { selected.to_owned() };
            let open = format!("<a href=\"{}\">", escape_attr(url));
            let piece = format!("{open}{label}</a>");
            let o = open.chars().count();
            splice(text, start, end, &piece, o, o + label.chars().count())
        }
        Format::Image { src, alt } => {
            let piece = format!("<img src=\"{}\" alt=\"{}\">", escape_attr(src), escape_attr(alt));
            let n = piece.chars().count();
            splice(text, start, end, &piece, n, n)
        }
        Format::Table { rows, cols } => {
            let (rows, cols) = ((*rows).clamp(1, 20), (*cols).clamp(1, 10));
            let mut piece = String::from("<table>");
            for _ in 0..rows {
                piece.push_str("<tr>");
                for _ in 0..cols {
                    piece.push_str("<td></td>");
                }
                piece.push_str("</tr>");
            }
            piece.push_str("</table>");
            let at = "<table><tr><td>".chars().count();
            splice(text, start, end, &piece, at, at)
        }
        Format::Clear => {
            if start == end {
                let plain = strip_tags(text);
                let n = plain.chars().count();
                Edit { text: plain, selection: (n, n) }
            } else {
                let plain = strip_tags(&text[byte_at(text, start)..byte_at(text, end)]);
                let n = plain.chars().count();
                splice(text, start, end, &plain, 0, n)
            }
        }
    }
}

/// Draft state of the small Link and Image prompts under the toolbar.
#[derive(Clone, Debug, Default)]
pub struct EditorState {
    pub link_url: String,
    pub image_src: String,
    pub image_alt: String,
    pub table_rows: usize,
    pub table_cols: usize,
}

impl EditorState {
    fn rows(&self) -> usize { if self.table_rows == 0 { 2 } else { self.table_rows } }
    fn cols(&self) -> usize { if self.table_cols == 0 { 2 } else { self.table_cols } }
}

/// Toolbar plus HTML box. Returns true when the text changed this frame.
pub fn show(ui: &mut egui::Ui, id_salt: &str, state: &mut EditorState, text: &mut String, rows: usize) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let ctx = ui.ctx().clone();
    let mut pending: Option<Format> = None;
    if ui.memory(|m| m.has_focus(id)) {
        let keys = [(egui::Key::B, Format::Bold), (egui::Key::I, Format::Italic), (egui::Key::U, Format::Underline)];
        for (key, format) in keys {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                pending = Some(format);
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        for (name, format) in [
            ("Bold", Format::Bold),
            ("Italic", Format::Italic),
            ("Underline", Format::Underline),
            ("Heading 1", Format::Heading(1)),
            ("Heading 2", Format::Heading(2)),
            ("Heading 3", Format::Heading(3)),
            ("Paragraph", Format::Paragraph),
            ("Bullets", Format::Bullets),
            ("Numbered", Format::Numbered),
            ("Clear formatting", Format::Clear),
        ] {
            if ui.small_button(crate::lang::tr(name)).on_hover_text(tr("Applies to the selected text, or at the caret")).clicked() {
                pending = Some(format);
            }
        }
    });
    crate::kit::row(ui, |ui| {
        let link = ui.label(tr("Link address"));
        ui.add(egui::TextEdit::singleline(&mut state.link_url).hint_text(tr("https://")).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(link.id);
        if ui.small_button(tr("Insert link")).clicked() && !state.link_url.trim().is_empty() {
            pending = Some(Format::Link(state.link_url.trim().to_owned()));
        }
    });
    crate::kit::row(ui, |ui| {
        let src = ui.label(tr("Image address"));
        ui.add(egui::TextEdit::singleline(&mut state.image_src).hint_text(tr("https://")).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(src.id);
        let alt = ui.label(tr("Description"));
        ui.add(egui::TextEdit::singleline(&mut state.image_alt).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(alt.id);
        if ui.small_button(tr("Insert image")).clicked() && !state.image_src.trim().is_empty() {
            pending = Some(Format::Image { src: state.image_src.trim().to_owned(), alt: state.image_alt.trim().to_owned() });
        }
    });
    crate::kit::row(ui, |ui| {
        let (mut r, mut c) = (state.rows(), state.cols());
        let rows_label = ui.label(tr("Table rows"));
        ui.add(egui::DragValue::new(&mut r).range(1..=20)).labelled_by(rows_label.id);
        let cols_label = ui.label(tr("columns"));
        ui.add(egui::DragValue::new(&mut c).range(1..=10)).labelled_by(cols_label.id);
        state.table_rows = r;
        state.table_cols = c;
        if ui.small_button(tr("Insert table")).clicked() {
            pending = Some(Format::Table { rows: r, cols: c });
        }
    });
    let mut changed = false;
    let output = egui::TextEdit::multiline(text).id(id).desired_rows(rows).desired_width(crate::kit::within(ui, 480.0)).code_editor().show(ui);
    // The text box is named for assistive technology (and for a test that looks it up).
    output.response.clone().widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, tr("HTML note text")));
    changed |= output.response.changed();
    if let Some(format) = pending {
        let selection = egui::TextEdit::load_state(&ctx, id)
.and_then(|s| s.cursor.char_range())
.map(|r| (r.primary.index.0, r.secondary.index.0))
.unwrap_or_else(|| { let n = text.chars().count(); (n, n) });
        let edit = apply(text, selection, &format);
        if edit.text != *text {
            *text = edit.text;
            changed = true;
        }
        let mut s = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(egui::text::CharIndex(edit.selection.0)), CCursor::new(egui::text::CharIndex(edit.selection.1)))));
        s.store(&ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::rich_text;

    #[test]
    fn inline_formats_wrap_the_selection_and_toggle_off() {
        let e = apply("hello world", (6, 11), &Format::Bold);
        assert_eq!(e.text, "hello <b>world</b>");
        assert_eq!(e.selection, (9, 14));
        // Selecting the same word with its tags toggles the format off.
        let off = apply(&e.text, (6, 18), &Format::Bold);
        assert_eq!(off.text, "hello world");
        // Selecting just the word inside the tags also toggles off.
        let inner = apply(&e.text, (9, 14), &Format::Bold);
        assert_eq!(inner.text, "hello world");
        // No selection: the caret goes between the tags.
        let empty = apply("ab", (1, 1), &Format::Italic);
        assert_eq!(empty.text, "a<i></i>b");
        assert_eq!(empty.selection, (4, 4));
    }

    #[test]
    fn selections_count_characters_not_bytes() {
        let e = apply("caf\u{e9} \u{4e16}\u{754c}", (5, 7), &Format::Underline);
        assert_eq!(e.text, "caf\u{e9} <u>\u{4e16}\u{754c}</u>");
        let reversed = apply("abc", (3, 0), &Format::Bold);
        assert_eq!(reversed.text, "<b>abc</b>");
        let beyond = apply("abc", (1, 99), &Format::Bold);
        assert_eq!(beyond.text, "a<b>bc</b>");
    }

    #[test]
    fn lists_headings_links_images_and_tables_insert_valid_markup() {
        assert_eq!(apply("one\ntwo", (0, 7), &Format::Bullets).text, "<ul><li>one</li><li>two</li></ul>");
        assert_eq!(apply("", (0, 0), &Format::Numbered).text, "<ol><li></li></ol>");
        assert_eq!(apply("Title", (0, 5), &Format::Heading(9)).text, "<h3>Title</h3>");
        let link = apply("see docs", (4, 8), &Format::Link("https://a.test/?x=1&y=\"2\"".into()));
        assert_eq!(link.text, "see <a href=\"https://a.test/?x=1&amp;y=&quot;2&quot;\">docs</a>");
        let img = apply("", (0, 0), &Format::Image { src: "https://a.test/i.png".into(), alt: "A \"pic\"".into() });
        assert_eq!(img.text, "<img src=\"https://a.test/i.png\" alt=\"A &quot;pic&quot;\">");
        let table = apply("", (0, 0), &Format::Table { rows: 2, cols: 2 });
        assert_eq!(table.text, "<table><tr><td></td><td></td></tr><tr><td></td><td></td></tr></table>");
        assert_eq!(table.selection, (15, 15));
        assert_eq!(apply("", (0, 0), &Format::Table { rows: 99, cols: 0 }).text.matches("<tr>").count(), 20);
    }

    #[test]
    fn clear_formatting_removes_tags_from_selection_or_note() {
        assert_eq!(apply("<b>one</b> <i>two</i>", (0, 0), &Format::Clear).text, "one two");
        assert_eq!(apply("<b>one</b> <i>two</i>", (0, 10), &Format::Clear).text, "one <i>two</i>");
    }

    #[test]
    fn everything_the_toolbar_writes_survives_the_sanitizer_and_never_adds_script() {
        let mut text = String::from("alpha beta");
        for format in [
            Format::Bold,
            Format::Heading(2),
            Format::Bullets,
            Format::Link("https://a.test/".into()),
            Format::Link("javascript:alert(1)".into()),
            Format::Image { src: "https://a.test/i.png".into(), alt: "x".into() },
            Format::Table { rows: 2, cols: 3 },
        ] {
            text = apply(&text, (0, text.chars().count()), &format).text;
            let clean = rich_text::sanitize(&text).expect("toolbar output is accepted by the sanitizer");
            assert!(!clean.contains("javascript:"));
            assert!(!clean.contains("<script"));
            assert_eq!(rich_text::sanitize(&clean).unwrap(), clean);
        }
    }
}
