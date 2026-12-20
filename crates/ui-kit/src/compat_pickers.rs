//! The colour and font constants and the colour arithmetic the pickers and the Gantt share (the dialogs stay in the
//! desktop app).
use eframe::egui::Color32;

/// Windows' 48 basic colours, row by row (the Color dialog the standard behaviour opens).
pub const BASIC_COLORS: [[u8; 3]; 48] = [
    [255, 128, 128], [255, 255, 128], [128, 255, 128], [0, 255, 128], [128, 255, 255], [0, 128, 255], [255, 128, 192], [255, 128, 255],
    [255, 0, 0], [255, 255, 0], [128, 255, 0], [0, 255, 64], [0, 255, 255], [0, 128, 192], [128, 128, 192], [255, 0, 255],
    [128, 64, 64], [255, 128, 64], [0, 255, 0], [0, 128, 128], [0, 64, 128], [128, 128, 255], [128, 0, 64], [255, 0, 128],
    [128, 0, 0], [255, 128, 0], [0, 128, 0], [0, 128, 64], [0, 0, 255], [0, 0, 160], [128, 0, 128], [128, 0, 255],
    [64, 0, 0], [128, 64, 0], [0, 64, 0], [0, 64, 64], [0, 0, 128], [0, 0, 64], [64, 0, 64], [64, 0, 128],
    [0, 0, 0], [128, 128, 0], [128, 128, 64], [128, 128, 128], [64, 128, 128], [192, 192, 192], [64, 0, 64], [255, 255, 255],
];

/// The Font dialog's Color list (Windows' 16 named colours).
pub const FONT_COLORS: [(&str, [u8; 3]); 16] = [
    ("Black", [0, 0, 0]), ("Maroon", [128, 0, 0]), ("Green", [0, 128, 0]), ("Olive", [128, 128, 0]),
    ("Navy", [0, 0, 128]), ("Purple", [128, 0, 128]), ("Teal", [0, 128, 128]), ("Gray", [128, 128, 128]),
    ("Silver", [192, 192, 192]), ("Red", [255, 0, 0]), ("Lime", [0, 255, 0]), ("Yellow", [255, 255, 0]),
    ("Blue", [0, 0, 255]), ("Fuchsia", [255, 0, 255]), ("Aqua", [0, 255, 255]), ("White", [255, 255, 255]),
];

/// The Font dialog's Size list.
pub const FONT_SIZES: [u8; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];

/// The face SAM draws its text in (theme.rs): the Font list offers it alone.
pub const SAM_FACE: &str = "Segoe UI";

/// The sample text of the standard font button and of the Font dialog.
pub const SAMPLE: &str = "AaBbYyZz";

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// "#RRGGBB" for a colour, as layouts store them.
pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// The colour of "#RRGGBB" text.
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().strip_prefix('#')?;
    if t.len() != 6 || !t.is_ascii() {
        return None;
    }
    let n = u32::from_str_radix(t, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// Windows' Color dialog numbers: Hue 0-239, Sat 0-240, Lum 0-240.
pub fn to_hsl(c: [u8; 3]) -> (u16, u16, u16) {
    let [r, g, b] = c.map(|v| f64::from(v) / 255.);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.;
    if (max - min).abs() < f64::EPSILON {
        return (160, 0, (l * 240.).round() as u16);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2. - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6. } else { 0. }
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    } / 6.;
    (((h * 240.).round() as u16) % 240, (s * 240.).round() as u16, (l * 240.).round() as u16)
}

/// The colour of Windows' Hue 0-239, Sat 0-240, Lum 0-240.
pub fn from_hsl(h: u16, s: u16, l: u16) -> [u8; 3] {
    let (h, s, l) = (f64::from(h.min(239)) / 240., f64::from(s.min(240)) / 240., f64::from(l.min(240)) / 240.);
    if s == 0. {
        let v = (l * 255.).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 { l * (1. + s) } else { l + s - l * s };
    let p = 2. * l - q;
    let channel = |mut t: f64| {
        if t < 0. {
            t += 1.;
        }
        if t > 1. {
            t -= 1.;
        }
        let v = if t < 1. / 6. {
            p + (q - p) * 6. * t
        } else if t < 0.5 {
            q
        } else if t < 2. / 3. {
            p + (q - p) * (2. / 3. - t) * 6.
        } else {
            p
        };
        (v * 255.).round().clamp(0., 255.) as u8
    };
    [channel(h + 1. / 3.), channel(h), channel(h - 1. / 3.)]
}
