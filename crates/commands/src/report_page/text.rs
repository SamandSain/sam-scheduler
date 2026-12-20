//! Measuring and encoding text for the built-in Helvetica (WinAnsi), as the Report Wizard's PDF does it.

/// Helvetica widths for characters 32 to 126, in 1/1000 em.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722,
    778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556,
    278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260,
    334, 584,
];

/// The width of `text` in points at `size`.
pub fn text_width(text: &str, size: f32, bold: bool) -> f32 {
    let em: u32 = text
.chars()
.map(|c| {
            if (' '..='~').contains(&c) {
                u32::from(HELVETICA[c as usize - 32])
            } else if winansi_byte(c).is_none() {
                // A letter the built-in font cannot draw (Arabic, Hebrew, Greek...): the width of the embedded font's glyph.
                super::unicode_text::char_units(c, bold).unwrap_or(556)
            } else {
                556
            }
        })
.sum();
    em as f32 * size / 1000. * if bold { 1.06 } else { 1. }
}

/// Text cut with "..." so it fits `max` points.
pub fn fit_text(text: &str, size: f32, bold: bool, max: f32) -> String {
    if text_width(text, size, bold) <= max {
        return text.to_owned();
    }
    let mut out = String::new();
    for c in text.chars() {
        let next = format!("{out}{c}...");
        if text_width(&next, size, bold) > max {
            break;
        }
        out.push(c);
    }
    out.push_str("...");
    out
}

/// The WinAnsi byte of a character, or None when the built-in font has no such letter.
fn winansi_byte(c: char) -> Option<u8> {
    match c {
        '\u{2026}' => Some(0x85),
        '\u{2013}' => Some(0x96),
        '\u{2014}' => Some(0x97),
        '\u{2018}' => Some(0x91),
        '\u{2019}' => Some(0x92),
        '\u{201C}' => Some(0x93),
        '\u{201D}' => Some(0x94),
        '\u{2022}' | '\u{00B7}' => Some(0xB7),
        c if (c as u32) >= 32 && (c as u32) < 256 && !(0x7F..0xA0).contains(&(c as u32)) => Some(c as u32 as u8),
        _ => None,
    }
}

/// True when the built-in font can draw all of `text` (a control character prints as '?', as it always did); any other text
/// is drawn with the embedded Noto fonts.
pub fn is_winansi_text(text: &str) -> bool {
    text.chars().all(|c| winansi_byte(c).is_some() || (c as u32) < 32)
}

/// PDF WinAnsi bytes: Latin-1 as is, the common typographic marks mapped, anything else '?'. Text with a letter this cannot hold
/// is drawn with the embedded fonts instead (see [`is_winansi_text`]); this is only the Latin path.
pub fn winansi(text: &str) -> Vec<u8> {
    text.chars().map(|c| winansi_byte(c).unwrap_or(b'?')).collect()
}
