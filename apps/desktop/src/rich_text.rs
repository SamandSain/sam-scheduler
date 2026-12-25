//! Showing sanitized rich text (notebook notes) in the desktop.
//!
//! `lines` is pure: it turns the safe HTML of `sam_domain::rich_text` into display
//! lines of styled spans, so the formatting rules are testable without a window.
//! `show` paints those lines. Images are never fetched or decoded here (a link to a
//! remote image or an inline image shows as `[image: alt]`), and a link opens only
//! the http, https or mailto address the sanitizer kept.
use crate::lang::told;
use eframe::egui;
use sam_domain::rich_text::{self, Element, Node, Tag};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// Nesting depth of lists, for the left margin.
    pub indent: usize,
    /// 1 to 3 for h1 to h3, 0 for body text.
    pub heading: u8,
    pub spans: Vec<Span>,
}

#[derive(Clone, Default)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    link: Option<String>,
}

struct Walk {
    lines: Vec<Line>,
    current: Line,
    lists: Vec<Option<u32>>,
}

impl Walk {
    fn end_line(&mut self) {
        if !self.current.spans.is_empty() {
            let indent = self.current.indent;
            self.lines.push(std::mem::take(&mut self.current));
            self.current.indent = indent;
        }
    }
    fn begin(&mut self, heading: u8) {
        self.end_line();
        self.current.indent = self.lists.len();
        self.current.heading = heading;
    }
    fn text(&mut self, text: &str, style: &Style) {
        self.current.spans.push(Span {
            text: text.replace('\u{a0}', " "),
            bold: style.bold,
            italic: style.italic,
            underline: style.underline || style.link.is_some(),
            link: style.link.clone(),
        });
    }
    fn nodes(&mut self, nodes: &[Node], style: &Style) {
        for node in nodes {
            match node {
                Node::Text(t) => self.text(t, style),
                Node::Element(e) => self.element(e, style),
            }
        }
    }
    fn element(&mut self, e: &Element, style: &Style) {
        let mut inner = style.clone();
        match e.tag {
            Tag::Br => {
                // A break keeps an empty line when nothing is on this one.
                if self.current.spans.is_empty() {
                    self.current.spans.push(Span::default());
                }
                self.end_line();
            }
            Tag::Img => {
                let alt = e.attr("alt").unwrap_or("");
                let text = if alt.is_empty() { "[image]".to_owned() } else { format!("[image: {alt}]") };
                self.text(&text, style);
            }
            Tag::Strong => {
                inner.bold = true;
                self.nodes(&e.children, &inner);
            }
            Tag::Em => {
                inner.italic = true;
                self.nodes(&e.children, &inner);
            }
            Tag::U => {
                inner.underline = true;
                self.nodes(&e.children, &inner);
            }
            Tag::A => {
                inner.link = e.attr("href").map(str::to_owned);
                self.nodes(&e.children, &inner);
            }
            Tag::P | Tag::Table => {
                self.begin(0);
                self.nodes(&e.children, style);
                self.end_line();
            }
            Tag::H1 | Tag::H2 | Tag::H3 => {
                let level = match e.tag {
                    Tag::H1 => 1,
                    Tag::H2 => 2,
                    _ => 3,
                };
                self.begin(level);
                inner.bold = true;
                self.nodes(&e.children, &inner);
                self.end_line();
                self.current.heading = 0;
            }
            Tag::Ul | Tag::Ol => {
                self.end_line();
                self.lists.push(if e.tag == Tag::Ol { Some(0) } else { None });
                self.nodes(&e.children, style);
                self.end_line();
                self.lists.pop();
                self.current.indent = self.lists.len();
            }
            Tag::Li => {
                self.begin(0);
                self.current.indent = self.lists.len().saturating_sub(1);
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{n}. ")
                    }
                    _ => "\u{2022} ".to_owned(),
                };
                self.text(&marker, &Style::default());
                self.nodes(&e.children, style);
                self.end_line();
            }
            Tag::Tr => {
                self.begin(0);
                for (i, cell) in e.children.iter().enumerate() {
                    if i > 0 {
                        self.text("  |  ", &Style::default());
                    }
                    if let Node::Element(c) = cell {
                        let mut cell_style = style.clone();
                        cell_style.bold |= c.tag == Tag::Th;
                        self.nodes(&c.children, &cell_style);
                    }
                }
                self.end_line();
            }
            Tag::Td | Tag::Th => self.nodes(&e.children, style),
        }
    }
}

/// Display lines for sanitized HTML (anything else is cleaned first by the parser).
pub fn lines(html: &str) -> Result<Vec<Line>, String> {
    let nodes = rich_text::parse(html)?;
    let mut walk = Walk { lines: Vec::new(), current: Line::default(), lists: Vec::new() };
    walk.nodes(&nodes, &Style::default());
    walk.end_line();
    Ok(walk.lines)
}

/// Paint the lines. A refused value shows its plain reason instead.
pub fn show(ui: &mut egui::Ui, html: &str) {
    let lines = match lines(html) {
        Ok(lines) => lines,
        Err(error) => {
            ui.colored_label(crate::theme::CRITICAL, told(error));
            return;
        }
    };
    for line in &lines {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(16.0 * line.indent as f32);
            for span in &line.spans {
                let mut text = crate::theme::paragraph(&span.text);
                if span.bold {
                    text = text.family(crate::theme::semibold_family());
                }
                if span.italic {
                    text = text.italics();
                }
                if span.underline {
                    text = text.underline();
                }
                if line.heading > 0 {
                    text = text.font(crate::theme::semibold(match line.heading {
                        1 => crate::theme::TITLE,
                        2 => crate::theme::HEADING,
                        _ => crate::theme::BODY,
                    }));
                }
                match &span.link {
                    Some(url) => {
                        ui.hyperlink_to(text, url);
                    }
                    None => {
                        ui.label(text);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.spans.iter().map(|s| s.text.as_str()).collect()).collect()
    }

    #[test]
    fn blocks_lists_tables_links_and_images_become_lines() {
        let html = rich_text::sanitize(
            "<h1>Title</h1><p>Hello <b>bold</b> <i>it</i> <a href=\"https://e.test\">site</a><br>next</p>\
             <ul><li>one</li><li>two<ol><li>deep</li></ol></li></ul>\
             <table><tr><th>H</th><td>1</td></tr></table><p><img src=\"https://e.test/i.png\" alt=\"logo\"></p>",
)
.unwrap();
        let out = lines(&html).unwrap();
        assert_eq!(
            text_of(&out),
            ["Title", "Hello bold it site", "next", "\u{2022} one", "\u{2022} two", "1. deep", "H  |  1", "[image: logo]"]
);
        assert_eq!(out[0].heading, 1);
        assert!(out[0].spans[0].bold);
        assert!(out[1].spans[1].bold && out[1].spans[3].italic);
        let link = out[1].spans.iter().find(|s| s.link.is_some()).unwrap();
        assert_eq!((link.text.as_str(), link.link.as_deref(), link.underline), ("site", Some("https://e.test"), true));
        assert_eq!((out[3].indent, out[5].indent), (0, 1));
        assert!(out[6].spans[0].bold, "table header cells are bold");
    }

    #[test]
    fn unsafe_markup_never_reaches_the_lines() {
        let out = lines("<p onclick=\"x\">safe<script>alert(1)</script><a href=\"javascript:x\">bad</a></p>").unwrap();
        assert_eq!(text_of(&out), ["safebad"]);
        assert!(out[0].spans.iter().all(|s| s.link.is_none()));
        assert!(lines(&"<ul>".repeat(40)).is_err());
        assert!(lines("").unwrap().is_empty());
    }
}
