//! The PDF of laid-out pages: pdf-writer with the built-in Helvetica in WinAnsi, as the Report Wizard's PDF does. A text the
//! built-in font cannot draw (Arabic, Hebrew, Greek, Cyrillic...) is shaped and drawn with the embedded Noto fonts instead
//! ([`super::unicode_text`]); only the fonts a PDF uses are embedded, so a Latin-only PDF is written exactly as before.
use super::text::{is_winansi_text, text_width, winansi};
use super::unicode_text::{self, Engine, Shaped, FONT_COUNT, SCRIPT_FONT};
use super::{Mark, PageMarks, TextAlign};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Name, Pdf, Rect, Ref, Str, TextStr};
use skrifa::{MetadataProvider, instance::{Size, LocationRef}, outline::{DrawSettings, OutlinePen}};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set when a PDF written in this process held a letter no embedded font has; the command that wrote the PDF reads it with
/// [`take_missing_letters_note`] and says so in its own output (the PDF carries the same note at the foot of the page).
static MISSING_LETTERS: AtomicBool = AtomicBool::new(false);

/// What a command says after writing a PDF in which some page had to show empty boxes for a script no embedded font has
/// (Chinese, Japanese, Korean...); None when no such PDF was written since the last call. Calling it clears the flag.
pub fn take_missing_letters_note() -> Option<String> {
    MISSING_LETTERS.swap(false, Ordering::SeqCst).then(|| "Note: some letters are in a script the PDF fonts do not hold (for example Chinese, Japanese or Korean) and are shown as empty boxes on the PDF page; the HTML, Excel and JSON outputs hold every letter.".to_owned())
}

/// One character code per shape and spelling. Different letters can share a
/// base shape, with only the position or number of dots distinguishing them.
#[derive(Default)]
struct Codes {
    /// (glyph, source text) to (CID, natural advance). Kerning belongs to the run.
    entries: BTreeMap<(u16, String), (u16, i32)>,
    next: u16,
}
type Used = [Codes; FONT_COUNT];
const FONT_OBJECTS: i32 = 6;

fn code(codes: &mut Codes, gid: u16, text: &str, advance: i32) -> u16 {
    // Identity-H uses two-byte codes. Reserve 0020 for the font's actual space,
    // even when a space is the first character in this font.
    let entry = codes.entries.entry((gid, text.to_owned())).or_insert_with(|| {
        if text == " " {
            return (0x20, advance);
        }
        let Some(next) = codes.next.checked_add(if codes.next == 0x1f { 2 } else { 1 }) else { return (0, 0) };
        codes.next = next;
        (next, advance)
    });
    entry.0
}

/// Said at the foot of a page that holds a letter no embedded font has (drawn as an empty box).
const MISSING_NOTE: &str = "Some letters on this page are in a script this PDF cannot draw (shown as empty boxes). The HTML and XLSX reports hold every letter.";

struct Group {
    font: usize,
    x: f32,
    y: f32,
    bytes: Vec<u8>,
    /// Byte offsets and kerning adjustments in thousandths of an em.
    adjustments: Vec<(usize, f32)>,
    /// Where the viewer puts the next glyph if nothing repositions it.
    natural_end: f32,
}

fn flush(c: &mut Content, group: &mut Option<Group>, current: &mut Option<usize>, size: f32, dir: f32) {
    if let Some(g) = group.take() {
        if *current != Some(g.font) {
            let name = format!("U{}", g.font);
            c.set_font(Name(name.as_bytes()), size);
            *current = Some(g.font);
        }
        c.set_text_matrix([1., 0., 0., dir, g.x, g.y]);
        if g.adjustments.is_empty() {
            c.show(Str(&g.bytes));
        } else {
            let mut show = c.show_positioned();
            let mut items = show.items();
            let mut start = 0;
            for (end, amount) in g.adjustments {
                items.show(Str(&g.bytes[start..end])).adjust(amount);
                start = end;
            }
            items.show(Str(&g.bytes[start..]));
        }
    }
}

// A dot or accent that continues a cluster has no separate character.
// Paint it from the same font outline so readers never decode a raw glyph ID.
struct Pen<'a> {
    content: &'a mut Content,
    last: (f32, f32),
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.content.move_to(x, y);
        self.last = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.content.line_to(x, y);
        self.last = (x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let (u, v) = self.last;
        self.curve_to((u + 2. * a) / 3., (v + 2. * b) / 3., (x + 2. * a) / 3., (y + 2. * b) / 3., x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, d: f32, e: f32, x: f32, y: f32) {
        self.content.cubic_to(a, b, d, e, x, y);
        self.last = (x, y);
    }
    fn close(&mut self) {
        self.content.close_path();
    }
}

fn outline(c: &mut Content, g: &unicode_text::Glyph, x: f32, y: f32, scale: f32, dir: f32) {
    let Some(l) = unicode_text::loaded(g.font) else { return };
    let outlines = l.font.outline_glyphs();
    let Some(glyph) = outlines.get(harfrust::GlyphId::new(u32::from(g.gid))) else { return };
    c.save_state().transform([scale, 0., 0., dir * scale, x, y]);
    let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
    let mut pen = Pen { content: c, last: (0., 0.) };
    if glyph.draw(settings, &mut pen).is_ok() {
        c.fill_nonzero();
    } else {
        c.end_path();
    }
    c.restore_state();
}

/// Names have no language field. Give a hint for a single recognizable
/// right-to-left alphabet, leaving ambiguous names and digits alone.
fn name_language(text: &str) -> Option<&'static str> {
    let mut language = None;
    for ch in text.chars() {
        let tag = match ch {
            '\u{05d0}'..='\u{05ea}' => "he",
            '\u{0621}'..='\u{063a}' | '\u{0641}'..='\u{064a}' => "ar",
            '\u{0671}'..='\u{06ff}' if ch.is_alphabetic() => return None,
            _ => continue,
        };
        if language.is_some_and(|previous| previous != tag) {
            return None;
        }
        language = Some(tag);
    }
    language
}

/// Keep the name in reading order for readers that use ActualText. Readers
/// that reconstruct it from the page need the glyphs in visual order, with
/// each directional run in its own text object.
fn draw_shaped(c: &mut Content, shaped: &Shaped, actual: &str, left: f32, baseline: f32, size: f32, dir: f32, used: &mut Used) {
    {
        let mut span = c.begin_marked_content_with_properties(Name(b"Span"));
        let mut properties = span.properties();
        properties.actual_text(TextStr(actual));
        if let Some(lang) = name_language(actual) {
            properties.pair(Name(b"Lang"), TextStr(lang));
        }
    }
    let mut pen = left;
    let mut marks = Vec::new();
    for run in &shaped.runs {
        let (mut group, mut current) = (None::<Group>, None::<usize>);
        c.begin_text();
        for cluster in shaped.glyphs[run.clone()].chunk_by(|a, b| a.logical == b.logical) {
            let first = &cluster[0];
            let Some(l) = unicode_text::loaded(first.font) else { continue };
            let scale = size / l.upem;
            // Map the advancing glyph to the entire cluster, including all
            // letters of a ligature. Extra dots and accents carry no text.
            let main = cluster.iter().max_by_key(|g| g.advance).unwrap();
            for g in cluster {
                let x = pen + g.x_offset as f32 * scale;
                let y = baseline + g.y_offset as f32 * scale * dir;
                pen += g.advance as f32 * scale;
                // This computer's own font is not embedded: its letters are drawn as shapes, and ActualText keeps them searchable.
                if !std::ptr::eq(g, main) || g.font == SCRIPT_FONT {
                    marks.push((g, x, y, scale));
                    continue;
                }
                let cid = code(&mut used[g.font], g.gid, &first.text, g.natural);
                let natural = g.natural as f32 * scale;
                if let Some(k) = group.as_mut() && k.font == g.font && k.y == y {
                    let delta = k.natural_end - x;
                    if delta.abs() >= 0.005 && size != 0.0 {
                        k.adjustments.push((k.bytes.len(), delta * 1000.0 / size));
                        k.natural_end = x;
                    }
                    k.bytes.extend_from_slice(&cid.to_be_bytes());
                    k.natural_end += natural;
                } else {
                    flush(c, &mut group, &mut current, size, dir);
                    group = Some(Group {
                        font: g.font, x, y, bytes: cid.to_be_bytes().to_vec(),
                        adjustments: Vec::new(), natural_end: x + natural,
                    });
                }
            }
        }
        flush(c, &mut group, &mut current, size, dir);
        c.end_text();
    }
    // Path operators must be outside BT/ET.
    for (g, x, y, scale) in marks {
        outline(c, g, x, y, scale, dir);
    }
    c.end_marked_content();
}

const F1: &[u8] = b"F1";
const F2: &[u8] = b"F2";

fn rgb(c: [u8; 3]) -> (f32, f32, f32) {
    (f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0)
}

/// What a PDF writer needs to draw text Helvetica cannot: one per PDF being written. The report PDF writer ([`pdf`]) and the
/// desktop's own print writers (Activities, Report Wizard, Roles, Planner, Visualizer) all draw such text through it, so the
/// shaping, the fonts and the copy-and-search map are written once. A PDF that never gets such text embeds nothing.
#[derive(Default)]
pub struct PdfInk {
    engine: Engine,
    used: Used,
    missing: bool,
}

impl PdfInk {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when `text` needs the embedded fonts (a letter Helvetica's WinAnsi cannot hold).
    pub fn needs_fonts(text: &str) -> bool {
        !is_winansi_text(text)
    }

    /// Draw `text` shaped with the embedded fonts, its `align` point at (`x`, `y`) in the page's user space. `dir` is 1.0 when y
    /// points up, -1.0 when the page's own transform flipped it (the desktop's sheets). Colour is the caller's fill colour. Returns true when a letter has no glyph in any embedded font.
    pub fn show(&mut self, c: &mut Content, text: &str, bold: bool, size: f32, x: f32, y: f32, dir: f32, align: TextAlign) -> bool {
        let shaped = self.engine.shape(text, bold);
        let width = shaped.width * size / 1000.0;
        let left = match align {
            TextAlign::Left => x,
            TextAlign::Center => x - width / 2.0,
            TextAlign::Right => x - width,
        };
        self.missing |= shaped.missing;
        draw_shaped(c, &shaped, text, left, y, size, dir, &mut self.used);
        shaped.missing
    }

    /// True when some text drawn so far has a letter no embedded font holds (drawn as an empty box).
    pub fn missing_letters(&self) -> bool {
        self.missing
    }

    /// How many object numbers [`PdfInk::resources`] and [`PdfInk::write`] reserve from `first`.
    pub const RESERVED: i32 = FONT_OBJECTS * FONT_COUNT as i32;

    /// The font resource names and objects of the embedded fonts used so far, for a page's font dictionary. Object numbers
    /// `first` to `first + RESERVED` belong to the fonts (only the used ones are written).
    pub fn resources(&self, first: i32) -> Vec<(String, Ref)> {
        (0..FONT_COUNT).filter(|id| !self.used[*id].entries.is_empty()).map(|id| (format!("U{id}"), Ref::new(first + FONT_OBJECTS * id as i32))).collect()
    }

    /// Write the embedded fonts that were used.
    pub fn write(&self, pdf: &mut Pdf, first: i32) {
        for id in (0..FONT_COUNT).filter(|id| !self.used[*id].entries.is_empty()) {
            write_embedded_font(pdf, id, Ref::new(first + FONT_OBJECTS * id as i32), &self.used[id]);
        }
    }
}

/// The PDF bytes of `pages`, one PDF page each, titled `title`.
pub fn pdf(pages: &[PageMarks], title: &str) -> Vec<u8> {
    let (catalog, tree, f1, f2, info) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5));
    let page_refs: Vec<(Ref, Ref)> = pages.iter().enumerate().map(|(i, _)| (Ref::new(6 + 2 * i as i32), Ref::new(7 + 2 * i as i32))).collect();
    let mut ink = PdfInk::new();
    let mut contents = Vec::with_capacity(pages.len());
    for marks in pages {
        let ph = marks.height;
        let mut c = Content::new();
        let mut page_missing = false;
        for mark in &marks.marks {
            match mark {
                Mark::Rect { x, y, w, h, fill } => {
                    let (r, g, b) = rgb(*fill);
                    c.set_fill_rgb(r, g, b);
                    c.rect(*x, ph - y - h, *w, *h).fill_nonzero();
                }
                Mark::Line { x1, y1, x2, y2, color, width } => {
                    let (r, g, b) = rgb(*color);
                    c.save_state();
                    c.set_stroke_rgb(r, g, b);
                    c.set_line_width(*width);
                    c.move_to(*x1, ph - y1);
                    c.line_to(*x2, ph - y2);
                    c.stroke();
                    c.restore_state();
                }
                Mark::Text { x, y, size, bold, color, align, text } => {
                    let (r, g, b) = rgb(*color);
                    if is_winansi_text(text) {
                        let width = text_width(text, *size, *bold);
                        let left = match align {
                            TextAlign::Left => *x,
                            TextAlign::Center => x - width / 2.0,
                            TextAlign::Right => x - width,
                        };
                        c.set_fill_rgb(r, g, b);
                        c.begin_text();
                        c.set_font(Name(if *bold { F2 } else { F1 }), *size);
                        c.set_text_matrix([1., 0., 0., 1., left, ph - y]);
                        c.show(Str(&winansi(text)));
                        c.end_text();
                    } else {
                        c.set_fill_rgb(r, g, b);
                        page_missing |= ink.show(&mut c, text, *bold, *size, *x, ph - y, 1.0, *align);
                    }
                }
                Mark::Clip { x, y, w, h } => {
                    c.save_state();
                    c.rect(*x, ph - y - h, *w, *h).clip_nonzero().end_path();
                }
                Mark::EndClip => {
                    c.restore_state();
                }
            }
        }
        if page_missing {
            MISSING_LETTERS.store(true, Ordering::SeqCst);
            c.set_fill_rgb(0.4, 0.4, 0.4);
            c.begin_text();
            c.set_font(Name(F1), 6.0);
            c.set_text_matrix([1., 0., 0., 1., 18.0, 6.0]);
            c.show(Str(&winansi(MISSING_NOTE)));
            c.end_text();
        }
        contents.push(c.finish());
    }

    // The embedded fonts this PDF uses: six objects each (numbered by font), after the pages.
    let first_font = 6 + 2 * pages.len() as i32;

    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.type1_font(f1).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f2).base_font(Name(b"Helvetica-Bold")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.document_info(info).title(TextStr(title)).creator(TextStr("SAM Scheduler"));
    pdf.pages(tree).kids(page_refs.iter().map(|p| p.0)).count(pages.len() as i32);
    let resource_names = ink.resources(first_font);
    for ((marks, content), (page_ref, content_ref)) in pages.iter().zip(&contents).zip(&page_refs) {
        let ph = marks.height;
        pdf.stream(*content_ref, content);
        let mut page = pdf.page(*page_ref);
        page.parent(tree).media_box(Rect::new(0., 0., marks.width, ph)).contents(*content_ref);
        let mut resources = page.resources();
        let mut fonts = resources.fonts();
        fonts.pair(Name(F1), f1).pair(Name(F2), f2);
        for (name, r) in &resource_names {
            fonts.pair(Name(name.as_bytes()), *r);
        }
    }
    ink.write(&mut pdf, first_font);
    pdf.finish()
}

/// One embedded font as a Type 0 font over an Identity-H TrueType descendant: the glyph widths and the text each glyph stands
/// for (so the PDF can be searched and copied), and the font file, compressed.
fn write_embedded_font(pdf: &mut Pdf, id: usize, first: Ref, codes: &Codes) {
    let Some(l) = unicode_text::loaded(id) else { return };
    let (type0, cid, descriptor, file, to_unicode) = (first, Ref::new(first.get() + 1), Ref::new(first.get() + 2), Ref::new(first.get() + 3), Ref::new(first.get() + 4));
    let cid_map = Ref::new(first.get() + 5);
    let last = codes.entries.values().map(|entry| entry.0).max().unwrap_or(0);
    let mut glyphs = vec![(0u16, 0i32, ""); usize::from(last) + 1];
    for ((gid, text), (code, advance)) in &codes.entries {
        glyphs[usize::from(*code)] = (*gid, *advance, text.as_str());
    }
    let gids: Vec<u8> = glyphs.iter().flat_map(|(gid, _, _)| gid.to_be_bytes()).collect();
    pdf.stream(cid_map, &gids);
    let name = unicode_text::font_name(id);
    let k = 1000.0 / l.upem;
    let info = || SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
    pdf.type0_font(type0).base_font(Name(name.as_bytes())).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(to_unicode);
    {
        let mut font = pdf.cid_font(cid);
        font.subtype(CidFontType::Type2).base_font(Name(name.as_bytes())).system_info(info()).font_descriptor(descriptor).default_width(0.0).cid_to_gid_map_stream(cid_map);
        let mut widths = font.widths();
        widths.consecutive(1, glyphs.iter().skip(1).map(|(_, advance, _)| *advance as f32 * k));
    }
    pdf.font_descriptor(descriptor)
.name(Name(name.as_bytes()))
.flags(FontFlags::NON_SYMBOLIC)
.bbox(Rect::new(l.bbox[0] * k, l.bbox[1] * k, l.bbox[2] * k, l.bbox[3] * k))
.italic_angle(0.0)
.ascent(l.ascent * k)
.descent(l.descent * k)
.cap_height(l.cap_height * k)
.stem_v(if id % 2 == 1 { 120.0 } else { 80.0 })
.font_file2(file);
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(l.data, 6);
    let mut stream = pdf.stream(file, &packed);
    stream.filter(Filter::FlateDecode);
    stream.pair(Name(b"Length1"), l.data.len() as i32);
    drop(stream);
    let mut map = UnicodeCmap::new(Name(b"Adobe-Identity-UCS"), info());
    for (code, (_, _, text)) in glyphs.iter().enumerate().skip(1) {
        if !text.is_empty() {
            map.pair_with_multiple(code as u16, text.chars());
        }
    }
    let bytes = map.finish();
    pdf.cmap(to_unicode, &bytes).name(Name(b"Adobe-Identity-UCS")).system_info(info());
}
