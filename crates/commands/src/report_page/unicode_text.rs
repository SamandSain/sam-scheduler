//! Text the PDF's built-in Helvetica cannot draw: Arabic, Hebrew, Greek, Cyrillic, extended Latin. The report PDF writer
//! ([`super::pdf`]) sends such a text here: it is split into right-to-left and left-to-right runs (unicode-bidi), each run into
//! stretches per embedded font (Noto Sans, Noto Sans Arabic, Noto Sans Hebrew, regular and bold, all SIL OFL 1.1; see
//! notices\noto-fonts), shaped (harfrust: Arabic letters take their joined forms) and returned as glyphs in display order. Text
//! that Helvetica can draw never comes here, so Latin-only PDFs are written exactly as before.
use harfrust::{Direction, FontRef, GlyphId, ShapeOptions, ShaperData, UnicodeBuffer};
use skrifa::instance::{LocationRef, Size};
use skrifa::MetadataProvider;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;
use unicode_bidi::ParagraphBidiInfo;

/// The six embedded fonts: Noto Sans, Noto Sans Arabic, Noto Sans Hebrew, each regular then bold. A font id is
/// `script * 2 + bold`.
const DATA: [&[u8]; 6] = [
    include_bytes!("../../assets/fonts/NotoSans-Regular.ttf"),
    include_bytes!("../../assets/fonts/NotoSans-Bold.ttf"),
    include_bytes!("../../assets/fonts/NotoSansArabic-Regular.ttf"),
    include_bytes!("../../assets/fonts/NotoSansArabic-Bold.ttf"),
    include_bytes!("../../assets/fonts/NotoSansHebrew-Regular.ttf"),
    include_bytes!("../../assets/fonts/NotoSansHebrew-Bold.ttf"),
];
/// The PostScript names, in the order of [`DATA`].
const NAMES: [&str; 6] = [
    "NotoSans-Regular",
    "NotoSans-Bold",
    "NotoSansArabic-Regular",
    "NotoSansArabic-Bold",
    "NotoSansHebrew-Regular",
    "NotoSansHebrew-Bold",
];
pub(super) const FONT_COUNT: usize = 6;
/// The embedded Noto Sans Arabic (it has the Persian letters), for the screen where the computer or the browser gives no font for them.
pub fn arabic_font(bold: bool) -> &'static [u8] { DATA[2 + usize::from(bold)] }
/// The font of this computer for the scripts the embedded ones lack (Chinese, Japanese, Korean...). It is far too large to carry in
/// the program or to put whole into a PDF, so the PDF holds the shapes of the letters it uses (`pdf_out`, `outline`).
pub(super) const SCRIPT_FONT: usize = 6;
static SCRIPT: OnceLock<Option<Loaded>> = OnceLock::new();
static FIND_SCRIPT: OnceLock<fn() -> Option<(Vec<u8>, u32)>> = OnceLock::new();

/// Tells the PDF writer how to find that font: the file's bytes and the face in it. Asked by the first letter that needs it, once (in the browser until it has arrived).
/// Without it (the server, the command line) such letters stay empty boxes, and the page says so.
pub fn find_script_font_with(find: fn() -> Option<(Vec<u8>, u32)>) {
    let _ = FIND_SCRIPT.set(find);
}

/// One embedded font, read once.
pub(super) struct Loaded {
    pub font: FontRef<'static>,
    pub data: &'static [u8],
    pub upem: f32,
    pub ascent: f32,
    pub descent: f32,
    pub cap_height: f32,
    pub bbox: [f32; 4],
}

fn load(data: &'static [u8], face: u32) -> Option<Loaded> {
    let font = FontRef::from_index(data, face).ok()?;
    let m = font.metrics(Size::unscaled(), LocationRef::default());
    let b = m.bounds.map_or([0.0, m.descent, m.average_width.unwrap_or(1000.0), m.ascent], |b| [b.x_min, b.y_min, b.x_max, b.y_max]);
    Some(Loaded {
        font,
        data,
        upem: f32::from(m.units_per_em.max(1)),
        ascent: m.ascent,
        descent: m.descent,
        cap_height: m.cap_height.unwrap_or(m.ascent),
        bbox: b,
    })
}

/// The font `id` (0 to 5, or [`SCRIPT_FONT`]), or None if its file could not be read.
pub(super) fn loaded(id: usize) -> Option<&'static Loaded> {
    if id == SCRIPT_FONT {
        if let Some(known) = SCRIPT.get() { return known.as_ref(); }
        let found = FIND_SCRIPT.get().and_then(|find| find()).and_then(|(bytes, face)| load(Box::leak(bytes.into_boxed_slice()), face));
        // The browser fetches it: not here yet is not never.
        if found.is_none() && cfg!(target_arch = "wasm32") { return None; }
        return SCRIPT.get_or_init(|| found).as_ref();
    }
    static ALL: OnceLock<Vec<Option<Loaded>>> = OnceLock::new();
    ALL.get_or_init(|| DATA.iter().map(|d| load(d, 0)).collect()).get(id)?.as_ref()
}

/// The PostScript name of font `id`.
pub(super) fn font_name(id: usize) -> &'static str {
    NAMES.get(id).copied().unwrap_or("NotoSans-Regular")
}

fn covers(id: usize, c: char) -> bool {
    loaded(id).is_some_and(|l| l.font.charmap().map(c).is_some())
}

/// The font that draws `c`: the Arabic and Hebrew faces for their own letters, Noto Sans for everything else it has, else any
/// face that has the character; invisible direction marks and joiners stay with the font before them.
fn pick_font(c: char, bold: bool, prev: Option<usize>) -> usize {
    let b = usize::from(bold);
    // A word separator stays in the word's font so it does not become a one-glyph font run.
    if c == ' ' && let Some(id) = prev && covers(id, c) {
        return id;
    }
    let cp = c as u32;
    if matches!(cp, 0x0600..=0x06FF | 0x0750..=0x077F | 0x0870..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF | 0x1EE00..=0x1EEFF) {
        return 2 + b;
    }
    if matches!(cp, 0x0590..=0x05FF | 0xFB1D..=0xFB4F) {
        return 4 + b;
    }
    if matches!(cp, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069) {
        return prev.unwrap_or(b);
    }
    [0, 2, 4].into_iter().map(|f| f + b).chain([SCRIPT_FONT]).find(|id| covers(*id, c)).unwrap_or(b)
}

/// The width of `c` in 1/1000 em in the embedded font that draws it, None if no embedded font has it.
pub(super) fn char_units(c: char, bold: bool) -> Option<u32> {
    let l = loaded(pick_font(c, bold, None))?;
    let gid = l.font.charmap().map(c)?;
    let w = l.font.glyph_metrics(Size::unscaled(), LocationRef::default()).advance_width(gid)?;
    Some((w * 1000.0 / l.upem).round().max(0.0) as u32)
}

/// One glyph to draw, in font units of its font.
pub(super) struct Glyph {
    pub font: usize,
    pub gid: u16,
    /// Source byte of the shaped cluster, independent of its display position.
    pub logical: usize,
    /// How far the pen moves after it (shaped, with kerning).
    pub advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
    /// The font's own advance for the glyph: what the PDF viewer moves by if nothing repositions.
    pub natural: i32,
    /// The text this glyph stands for (for copy and search); empty for a glyph that continues the previous one's text.
    pub text: String,
}

/// A text laid out for display.
pub(super) struct Shaped {
    pub glyphs: Vec<Glyph>,
    /// Glyph ranges for the directional runs, in left-to-right page order.
    pub runs: Vec<Range<usize>>,
    /// The width in 1/1000 em.
    pub width: f32,
    /// True when some character has no glyph in any embedded font (the PDF draws the font's empty box).
    pub missing: bool,
}

/// The shaping state of one PDF: the shaper tables of each font, built the first time the font is used.
#[derive(Default)]
pub(super) struct Engine {
    data: [Option<ShaperData>; FONT_COUNT + 1],
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    /// `text` in display order: bidi runs in visual order, each cut per font and shaped.
    pub fn shape(&mut self, text: &str, bold: bool) -> Shaped {
        let mut shaped = Shaped { glyphs: Vec::new(), runs: Vec::new(), width: 0.0, missing: false };
        if text.is_empty() {
            return shaped;
        }
        // In a report in Persian a sentence that begins with a Latin word ("XER...") is a Persian sentence too.
        let persian = sam_lang::from_the_right() && text.chars().any(|c| matches!(unicode_bidi::bidi_class(c), unicode_bidi::BidiClass::R | unicode_bidi::BidiClass::AL));
        let info = ParagraphBidiInfo::new(text, persian.then(unicode_bidi::Level::rtl));
        let (levels, runs) = info.visual_runs(0..text.len());
        for run in runs {
            let rtl = levels.get(run.start).is_some_and(|l| l.is_rtl());
            let mut parts: Vec<(usize, Range<usize>)> = Vec::new();
            // A run can start with a space after a number. Keep that space in
            // the following word's font when there is no preceding word.
            let run_text = &text[run.clone()];
            let mut prev = run_text.strip_prefix(' ')
.and_then(|tail| tail.trim_start_matches(' ').chars().next())
.map(|c| pick_font(c, bold, None));
            for (i, c) in run_text.char_indices() {
                let id = pick_font(c, bold, prev);
                let (start, end) = (run.start + i, run.start + i + c.len_utf8());
                match parts.last_mut() {
                    Some((last, range)) if *last == id => range.end = end,
                    _ => parts.push((id, start..end)),
                }
                prev = Some(id);
            }
            if rtl {
                parts.reverse();
            }
            let start = shaped.glyphs.len();
            for (id, range) in parts {
                self.shape_part(id, range.start, &text[range], rtl, &mut shaped);
            }
            shaped.runs.push(start..shaped.glyphs.len());
        }
        shaped
    }

    fn shape_part(&mut self, id: usize, offset: usize, text: &str, rtl: bool, out: &mut Shaped) {
        let Some(l) = loaded(id) else {
            out.missing = true;
            return;
        };
        let data = self.data[id].get_or_insert_with(|| ShaperData::new(&l.font));
        let shaper = data.shaper(&l.font).build();
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        buffer.set_direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight });
        let result = shaper.shape(buffer, ShapeOptions::new());
        let (infos, positions) = (result.glyph_infos(), result.glyph_positions());
        let mut clusters: Vec<u32> = infos.iter().map(|i| i.cluster).collect();
        clusters.sort_unstable();
        clusters.dedup();
        let metrics = l.font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let mut seen = BTreeSet::new();
        for (info, pos) in infos.iter().zip(positions) {
            let natural = metrics.advance_width(GlyphId::new(info.glyph_id)).unwrap_or(0.0).round() as i32;
            let part = if seen.insert(info.cluster) {
                let start = info.cluster as usize;
                let end = clusters.iter().copied().find(|c| *c > info.cluster).map_or(text.len(), |c| c as usize);
                text.get(start..end).unwrap_or("").to_owned()
            } else {
                String::new()
            };
            if info.glyph_id == 0 {
                out.missing = true;
            }
            out.width += pos.x_advance as f32 * 1000.0 / l.upem;
            out.glyphs.push(Glyph {
                font: id,
                logical: offset + info.cluster as usize,
                gid: info.glyph_id.min(u32::from(u16::MAX)) as u16,
                advance: pos.x_advance,
                x_offset: pos.x_offset,
                y_offset: pos.y_offset,
                natural,
                text: part,
            });
        }
    }
}

#[test]
fn spaces_on_both_sides_of_numbers_use_the_word_fonts_space_glyph() {
    let mut engine = Engine::new();
    for bold in [false, true] {
        for (name, regular) in [("عمل 12 جديد", 2), ("הקמת 12 האתר", 4), ("Phase 2 East", 0)] {
            let id = regular + usize::from(bold);
            let space = loaded(id).unwrap().font.charmap().map(' ').unwrap();
            let shaped = engine.shape(name, bold);
            let spaces: Vec<_> = shaped.glyphs.iter().filter(|g| g.text == " ").collect();
            assert_eq!(spaces.len(), 2, "{name}");
            for glyph in spaces {
                assert_eq!(glyph.font, id);
                assert_eq!(u32::from(glyph.gid), space.to_u32());
                assert!(glyph.advance > 0 && glyph.natural > 0);
            }
        }
    }
}
