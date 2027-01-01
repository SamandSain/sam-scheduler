//! Font faces a layout may name: The standard Font dialog offers every Windows font, and a layout's Table Font
//! and Row or Time Scale font names one. SAM draws a face when Windows has it, read at run time from the Windows fonts
//! folder like theme.rs reads Segoe UI (never copied or shipped); any other name is drawn in SAM's own face. On a Mac the
//! same names are drawn from the Mac's font folders, a Windows face the Mac lacks by the Mac's closest own face.
//!
//! [`faces`] lists the faces this machine can draw (SAM's own first). [`font_id`] gives the egui font for a face,
//! installing it into egui's fonts the first time it is asked for: until egui has it (the next frame), SAM's own face
//! is used, so no frame ever names a family egui does not hold.
use eframe::egui::{self, FontFamily, FontId};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

/// One font file and the face inside it (a `.ttc` collection holds several; a plain `.ttf` is face 0).
type Cand = (&'static str, u32);

/// A face a layout may name, and the files that draw it on each platform, best first: the Windows file, then the Mac
/// file, then the Mac's closest own face when the named one is not installed (Calibri and Candara are Office fonts,
/// absent on a Mac). An empty bold list means the face is drawn regular when bold is asked.
struct Face {
    name: &'static str,
    regular: &'static [Cand],
    bold: &'static [Cand],
}

/// Faces SAM knows the files of. The standard default "MS Sans Serif" is a bitmap font Windows replaces with Microsoft Sans
/// Serif, as SAM does.
const FILES: &[Face] = &[
    Face { name: "Arial", regular: &[("arial.ttf", 0), ("Helvetica.ttc", 0), ("LiberationSans-Regular.ttf", 0)], bold: &[("arialbd.ttf", 0), ("Helvetica.ttc", 1), ("LiberationSans-Bold.ttf", 0)] },
    Face { name: "Calibri", regular: &[("calibri.ttf", 0), ("Avenir Next.ttc", 7), ("Carlito-Regular.ttf", 0)], bold: &[("calibrib.ttf", 0), ("Avenir Next.ttc", 2), ("Carlito-Bold.ttf", 0)] },
    Face { name: "Cambria", regular: &[("cambria.ttc", 0), ("Georgia.ttf", 0), ("Caladea-Regular.ttf", 0)], bold: &[("cambriab.ttf", 0), ("Georgia Bold.ttf", 0), ("Caladea-Bold.ttf", 0)] },
    Face { name: "Candara", regular: &[("candara.ttf", 0), ("Avenir Next.ttc", 7)], bold: &[("candarab.ttf", 0), ("Avenir Next.ttc", 2)] },
    Face { name: "Consolas", regular: &[("consola.ttf", 0), ("Menlo.ttc", 0), ("DejaVuSansMono.ttf", 0)], bold: &[("consolab.ttf", 0), ("Menlo.ttc", 1), ("DejaVuSansMono-Bold.ttf", 0)] },
    Face { name: "Courier New", regular: &[("cour.ttf", 0), ("Courier New.ttf", 0), ("LiberationMono-Regular.ttf", 0)], bold: &[("courbd.ttf", 0), ("Courier New Bold.ttf", 0), ("LiberationMono-Bold.ttf", 0)] },
    Face { name: "Georgia", regular: &[("georgia.ttf", 0)], bold: &[("georgiab.ttf", 0), ("Georgia Bold.ttf", 0)] },
    Face { name: "Microsoft Sans Serif", regular: &[("micross.ttf", 0), ("Microsoft Sans Serif.ttf", 0), ("Arial.ttf", 0), ("Helvetica.ttc", 0)], bold: &[] },
    Face { name: "Palatino Linotype", regular: &[("pala.ttf", 0), ("Palatino.ttc", 0)], bold: &[("palab.ttf", 0), ("Palatino.ttc", 2)] },
    Face { name: "Tahoma", regular: &[("tahoma.ttf", 0), ("Verdana.ttf", 0), ("DejaVuSans.ttf", 0)], bold: &[("tahomabd.ttf", 0), ("Verdana Bold.ttf", 0), ("DejaVuSans-Bold.ttf", 0)] },
    Face { name: "Times New Roman", regular: &[("times.ttf", 0), ("Times New Roman.ttf", 0), ("LiberationSerif-Regular.ttf", 0)], bold: &[("timesbd.ttf", 0), ("Times New Roman Bold.ttf", 0), ("LiberationSerif-Bold.ttf", 0)] },
    Face { name: "Trebuchet MS", regular: &[("trebuc.ttf", 0), ("Trebuchet MS.ttf", 0)], bold: &[("trebucbd.ttf", 0), ("Trebuchet MS Bold.ttf", 0)] },
    Face { name: "Verdana", regular: &[("verdana.ttf", 0), ("DejaVuSans.ttf", 0)], bold: &[("verdanab.ttf", 0), ("Verdana Bold.ttf", 0), ("DejaVuSans-Bold.ttf", 0)] },
];

/// Where this platform keeps its fonts, read at run time and never copied or shipped: Windows %WINDIR%\Fonts (and the
/// per-user folder); macOS the system, supplemental, library and user folders; Linux /usr/share/fonts and the user's.
/// This is the one font-folder lookup; theme.rs and the layout faces both use it.
pub fn fonts_dirs() -> &'static [std::path::PathBuf] {
    static DIRS: OnceLock<Vec<std::path::PathBuf>> = OnceLock::new();
    DIRS.get_or_init(|| {
        // The browser has no font folders: the bundled faces are used.
        if cfg!(target_arch = "wasm32") {
            return Vec::new();
        }
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let mut dirs: Vec<std::path::PathBuf> = Vec::new();
        if cfg!(target_os = "windows") {
            if let Some(w) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
                dirs.push(std::path::Path::new(&w).join("Fonts"));
            }
            if let Some(l) = std::env::var_os("LOCALAPPDATA") {
                dirs.push(std::path::Path::new(&l).join("Microsoft/Windows/Fonts"));
            }
        } else if cfg!(target_os = "macos") {
            for d in ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts"] {
                dirs.push(d.into());
            }
            dirs.extend(home.map(|h| h.join("Library/Fonts")));
        } else {
            dirs.push("/usr/share/fonts".into());
            dirs.push("/usr/local/share/fonts".into());
            dirs.extend(home.map(|h| h.join(".local/share/fonts")));
        }
        dirs
    })
}

/// The bytes of a font file by name, searched in every font folder; the name matches without regard to case. Off Windows the
/// folders below are searched too: Linux groups fonts by kind and family ("opentype/noto/NotoSansCJK-Regular.ttc").
pub fn read_font_file(file: &str) -> Option<Vec<u8>> {
    fonts_dirs().iter().find_map(|dir| std::fs::read(dir.join(file)).ok()).or_else(|| std::fs::read(font_files().get(&file.to_lowercase())?).ok())
}

/// Every font file of this machine by its name in small letters (the folders are listed once, not read).
fn font_files() -> &'static BTreeMap<String, std::path::PathBuf> {
    static LISTING: OnceLock<BTreeMap<String, std::path::PathBuf>> = OnceLock::new();
    fn list(dir: &std::path::Path, deeper: u8, names: &mut BTreeMap<String, std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if deeper > 0 && path.is_dir() {
                list(&path, deeper - 1, names);
            } else {
                names.entry(entry.file_name().to_string_lossy().to_lowercase()).or_insert(path);
            }
        }
    }
    LISTING.get_or_init(|| {
        let mut names = BTreeMap::new();
        for dir in fonts_dirs() {
            list(dir, if cfg!(target_os = "windows") { 0 } else { 3 }, &mut names);
        }
        names
    })
}

/// The first of `cands` that this machine has, as egui font data (the face index set for a collection).
fn load_first(cands: &[Cand]) -> Option<egui::FontData> {
    cands.iter().find_map(|&(file, index)| {
        let mut data = egui::FontData::from_owned(read_font_file(file)?);
        data.index = index;
        Some(crisp(data))
    })
}

fn crisp(mut data: egui::FontData) -> egui::FontData {
    // Crisp rows: light hinting snaps stems, baseline and x-height to the pixel rows and leaves the horizontal shapes and spacing alone
    // (egui's default is the normal mode with position-independent rendering, which was softer).
    data.tweak.hinting = Some(true);
    data.tweak.hinting_target = egui::epaint::text::HintingTarget::Smooth(egui::epaint::text::SmoothHinting {
        light: true,
        symmetric_rendering: false,
        preserve_linear_metrics: true,
    });
    data
}

/// SAM's own interface faces on this machine (DESIGN-MEMORY.md "Type"): Segoe UI and Segoe UI Semibold on Windows;
/// on macOS the Mac's Helvetica Neue (regular, and a heavier face for semibold: a.ttc whose faces egui reads by
/// index; the system face SF is a variable font egui cannot set a weight on); none elsewhere, so egui's bundled faces
/// stay. Each is None when its file is missing, and the caller then keeps egui's bundled faces.
pub struct UiFaces {
    pub regular: Option<egui::FontData>,
    pub semibold: Option<egui::FontData>,
}

/// Helvetica Neue's face inside HelveticaNeue.ttc used for SAM's semibold (10 is Medium, 1 is Bold).
const MAC_SEMIBOLD_INDEX: u32 = 1;

pub fn ui_faces() -> UiFaces {
    if cfg!(target_os = "windows") {
        UiFaces { regular: load_first(&[("segoeui.ttf", 0)]), semibold: load_first(&[("seguisb.ttf", 0)]) }
    } else if cfg!(target_os = "macos") {
        UiFaces {
            regular: load_first(&[("HelveticaNeue.ttc", 0), ("Helvetica.ttc", 0), ("SFNS.ttf", 0)]),
            semibold: load_first(&[("HelveticaNeue.ttc", MAC_SEMIBOLD_INDEX), ("Helvetica.ttc", 1)]),
        }
    } else {
        UiFaces { regular: None, semibold: None }
    }
}

/// A face's own measures as parts of its size: above the line its letters stand on, below it, and the space it wants between two lines.
#[derive(Clone, Copy, Debug)]
struct Measures { above: f32, below: f32, between: f32 }

impl Measures {
    fn height(self) -> f32 { self.above + self.below + self.between }

    /// Read from the font's tables in the order epaint reads them: OS/2 where it says so, else hhea, else OS/2 again.
    fn of(data: &egui::FontData) -> Option<Self> {
        let bytes: &[u8] = (*data.font).as_ref();
        let long = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
        let short = |at: usize| Some(i16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
        let start = if bytes.get(..4)? == b"ttcf" { long(12 + 4 * data.index as usize)? } else { 0 };
        let tables = usize::try_from(short(start + 4)?).ok()?;
        let table = |tag: &[u8]| (0..tables).map(|n| start + 12 + 16 * n).find(|at| bytes.get(*at..at + 4) == Some(tag)).and_then(|at| long(at + 8));
        let size = f32::from(u16::from_be_bytes(bytes.get(table(b"head")? + 18..)?.get(..2)?.try_into().ok()?));
        let three = |at: usize| Some([short(at)?, short(at + 2)?, short(at + 4)?].map(f32::from));
        let (line, os2) = (table(b"hhea").and_then(|at| three(at + 4)), table(b"OS/2"));
        let typographic = os2.and_then(|at| three(at + 68));
        let told = os2.and_then(|at| short(at + 62)).is_some_and(|chosen| chosen & 0x80 != 0);
        let [above, below, between] = if told { typographic } else { line.filter(|m| m[0] != 0. || m[1] != 0.).or(typographic) }?;
        (size > 0.).then(|| Self { above: above / size, below: -below / size, between: between / size })
    }

    /// Of the face the letters of `family` stand beside: SAM's own, or the one a layout names.
    fn beside(family: &FontFamily) -> Option<Self> {
        let named = match family {
            FontFamily::Name(name) => name.strip_prefix("sam-face:").and_then(|face| canonical(face.trim_end_matches(":bold"))),
            _ => None,
        };
        if let Some(own) = named.and_then(|face| load_first(face.regular)) { return Self::of(&own); }
        static SAMS: OnceLock<Option<Measures>> = OnceLock::new();
        *SAMS.get_or_init(|| match ui_faces().regular {
            Some(face) => Self::of(&face),
            None => egui::FontDefinitions::default().font_data.get("Ubuntu-Light").and_then(|face| Self::of(face)),
        })
    }
}

/// Letters of another script stand on the same line as the ones beside them. egui puts the middle of both faces on one height, with the
/// space a face wants between two lines counted in: Yu Gothic wants half its size, so Japanese stood a third of its size too high (1 Jan
/// 2027). What is less than half a pixel stays.
fn on_the_line(mut data: egui::FontData, beside: Option<Measures>) -> egui::FontData {
    if let (Some(own), Some(beside)) = (Measures::of(&data), beside) {
        let lower = beside.above - own.above - (beside.height() - own.height()) / 2.;
        if lower.abs() > HALF_A_PIXEL { data.tweak.y_offset_factor = lower; }
    }
    data
}
const HALF_A_PIXEL: f32 = 0.04;

/// Finds this machine's font for a character SAM's own faces lack (Chinese, Japanese, Korean, Thai, Hindi...) the first time one is
/// drawn, so nobody loads a script's font who never meets the script. Han characters differ between the languages that use them,
/// so their font follows the language SAM speaks. In the browser eframe draws such letters with the computer's own fonts; only the
/// font a PDF needs is fetched (`browser`).
#[derive(Default)]
pub struct ScriptFonts {
    /// The files given so far: a font without the wanted character is not given twice.
    given: std::sync::Mutex<std::collections::BTreeSet<(String, &'static str)>>,
}

impl egui::epaint::text::FontProvider for ScriptFonts {
    fn font_for(&self, request: &egui::FallbackRequest<'_>) -> Option<egui::FontInsert> {
        let family = format!("{:?}", request.family);
        // Persian and Arabic: the face the PDFs use is in the program already, so it looks the same on every computer and in the browser.
        if matches!(request.cluster.chars().next()?, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{08A0}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}') {
            let bold = family.contains(crate::theme::SEMIBOLD);
            let name = if bold { "NotoSansArabic-Bold" } else { "NotoSansArabic-Regular" };
            let first = self.given.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((family.clone(), name));
            if first { return Some(egui::FontInsert { name: name.into(), data: on_the_line(crisp(egui::FontData::from_static(sam_commands::report_page::arabic_font(bold))), Measures::beside(request.family)), families: Vec::new() }); }
        }
        #[cfg(target_arch = "wasm32")]
        browser::met(request.cluster.chars().next()?);
        for &(file, index) in script_files(request.cluster.chars().next()?, crate::lang::spoken()) {
            if !self.given.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((family.clone(), file)) { continue; }
            if let Some(data) = load_first(&[(file, index)]) {
                // Beside a face a layout names the same font has a place of its own.
                let name = if family.contains("sam-face:") { format!("system:{file} {family}") } else { format!("system:{file}") };
                return Some(egui::FontInsert { name, data: on_the_line(data, Measures::beside(request.family)), families: Vec::new() });
            }
        }
        None
    }
}

/// This machine's font for Chinese, Japanese and Korean, for the PDF writer: the file's bytes and the face in it.
pub fn script_font_file() -> Option<(Vec<u8>, u32)> {
    #[cfg(target_arch = "wasm32")]
    return browser::take(script_files('\u{4E00}', crate::lang::spoken())[0].0).map(|bytes| (bytes, 0));
    #[cfg(not(target_arch = "wasm32"))]
    script_files('\u{4E00}', crate::lang::spoken()).iter().find_map(|&(file, face)| Some((read_font_file(file)?, face)))
}

/// The open fonts beside the page (tools/web-fonts.sh), for PDFs: a browser draws Chinese, Japanese and Korean itself but gives nobody
/// the shapes of the letters. Each is fetched once, when a letter of its script is first drawn.
#[cfg(target_arch = "wasm32")]
pub mod browser {
    use std::{collections::BTreeMap, sync::{Mutex, OnceLock, PoisonError}};

    static BRING: OnceLock<fn(&'static str)> = OnceLock::new();
    /// None: asked for, not here yet, or taken by the PDF writer.
    static FILES: Mutex<BTreeMap<&'static str, Option<Vec<u8>>>> = Mutex::new(BTreeMap::new());

    /// How a file of `fonts/` is fetched; `arrived` gets it.
    pub fn bring_with(bring: fn(&'static str)) { let _ = BRING.set(bring); }
    pub fn arrived(file: &'static str, bytes: Vec<u8>) { FILES.lock().unwrap_or_else(PoisonError::into_inner).insert(file, Some(bytes)); }

    /// A letter SAM's own faces lack was drawn. The names of the languages in View > Language fetch nothing.
    pub(super) fn met(c: char) {
        if crate::lang::LANGUAGES.iter().any(|l| l.name.contains(c)) { return; }
        let (Some(&(file, _)), Some(bring)) = (super::script_files(c, crate::lang::spoken()).first(), BRING.get()) else { return };
        if FILES.lock().unwrap_or_else(PoisonError::into_inner).contains_key(file) { return; }
        FILES.lock().unwrap_or_else(PoisonError::into_inner).insert(file, None);
        bring(file);
    }

    /// The font of `file` when it is here, or else another one that is.
    pub(super) fn take(file: &str) -> Option<Vec<u8>> {
        let mut files = FILES.lock().unwrap_or_else(PoisonError::into_inner);
        files.get_mut(file).and_then(Option::take).or_else(|| files.values_mut().find_map(Option::take))
    }
}

/// What tools/web-fonts.sh puts into `fonts/` beside the page: Chinese, Japanese, Korean. The start of the file's checksum is in its name,
/// so a browser keeps it.
const BESIDE_THE_PAGE: [Cand; 3] = [("NotoSansSC-faa6c9df.otf", 0), ("NotoSansJP-dff723ba.otf", 0), ("NotoSansKR-69975a0a.otf", 0)];

/// The files that may hold `c`, the likeliest first.
fn script_files(c: char, language: &str) -> &'static [Cand] {
    #[derive(PartialEq)]
    enum Script { Hangul, Kana, Han, Thai, Indic, Other }
    let script = match u32::from(c) {
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => Script::Hangul,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF61..=0xFF9F => Script::Kana,
        0x2E80..=0x303F | 0x3100..=0x312F | 0x3190..=0x31EF | 0x3200..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => Script::Han,
        0x0E00..=0x0EFF | 0x1780..=0x17FF => Script::Thai,
        0x0900..=0x0DFF => Script::Indic,
        _ => Script::Other,
    };
    let script = match (script, language) {
        (Script::Han, "ja") => Script::Kana,
        (Script::Han, "ko") => Script::Hangul,
        (script, _) => script,
    };
    let traditional = language == "zh-TW";
    if cfg!(target_arch = "wasm32") {
        return match script {
            Script::Hangul => &[BESIDE_THE_PAGE[2]],
            Script::Kana => &[BESIDE_THE_PAGE[1]],
            Script::Han => &[BESIDE_THE_PAGE[0]],
            Script::Thai | Script::Indic | Script::Other => &[],
        };
    }
    if cfg!(target_os = "windows") {
        match script {
            Script::Hangul => &[("malgun.ttf", 0), ("gulim.ttc", 0), ("msyh.ttc", 0)],
            Script::Kana => &[("YuGothR.ttc", 0), ("meiryo.ttc", 0), ("msgothic.ttc", 0), ("msyh.ttc", 0)],
            Script::Han if traditional => &[("msjh.ttc", 0), ("mingliu.ttc", 0), ("msyh.ttc", 0), ("simsun.ttc", 0)],
            Script::Han => &[("msyh.ttc", 0), ("simsun.ttc", 0), ("msjh.ttc", 0), ("YuGothR.ttc", 0), ("msgothic.ttc", 0)],
            Script::Thai => &[("LeelawUI.ttf", 0), ("tahoma.ttf", 0)],
            Script::Indic => &[("Nirmala.ttc", 0), ("Nirmala.ttf", 0)],
            Script::Other => &[("seguisym.ttf", 0), ("ebrima.ttf", 0), ("arial.ttf", 0)],
        }
    } else if cfg!(target_os = "macos") {
        match script {
            Script::Hangul => &[("AppleSDGothicNeo.ttc", 0), ("Arial Unicode.ttf", 0)],
            Script::Kana => &[("ヒラギノ角ゴシック W3.ttc", 0), ("Hiragino Sans GB.ttc", 0), ("Arial Unicode.ttf", 0)],
            Script::Han => &[("Hiragino Sans GB.ttc", 0), ("STHeiti Light.ttc", 0), ("Arial Unicode.ttf", 0)],
            Script::Thai => &[("ThonburiUI.ttc", 0), ("Thonburi.ttc", 0), ("Arial Unicode.ttf", 0)],
            Script::Indic => &[("Kohinoor.ttc", 0), ("Arial Unicode.ttf", 0)],
            Script::Other => &[("Arial Unicode.ttf", 0), ("Apple Symbols.ttf", 0)],
        }
    } else {
        match script {
            Script::Hangul | Script::Kana | Script::Han => &[("NotoSansCJK-Regular.ttc", 0), ("DroidSansFallbackFull.ttf", 0), ("wqy-microhei.ttc", 0)],
            Script::Thai => &[("NotoSansThai-Regular.ttf", 0), ("Loma.ttf", 0)],
            Script::Indic => &[("NotoSansDevanagari-Regular.ttf", 0), ("Lohit-Devanagari.ttf", 0)],
            Script::Other => &[("DejaVuSans.ttf", 0), ("NotoSans-Regular.ttf", 0)],
        }
    }
}

/// The face a name stands for: The standard MS Sans Serif is Microsoft Sans Serif; names match without regard to case.
fn canonical(face: &str) -> Option<&'static Face> {
    let face = face.trim();
    let face = if face.eq_ignore_ascii_case("MS Sans Serif") { "Microsoft Sans Serif" } else { face };
    FILES.iter().find(|f| f.name.eq_ignore_ascii_case(face))
}

/// The faces this machine can draw, SAM's own first.
pub fn faces() -> &'static [String] {
    static FACES: OnceLock<Vec<String>> = OnceLock::new();
    FACES.get_or_init(|| {
        let mut out = vec![crate::compat_pickers::SAM_FACE.to_owned()];
        out.extend(FILES.iter().filter(|f| f.regular.iter().any(|&(file, _)| have_file(file))).map(|f| f.name.to_owned()));
        out
    })
}

/// Whether a font file is installed.
fn have_file(file: &str) -> bool { font_files().contains_key(&file.to_lowercase()) }

/// True when the face is SAM's own (or none is named).
pub fn is_sam_face(face: Option<&str>) -> bool {
    face.is_none_or(|f| f.trim().is_empty() || f.trim().eq_ignore_ascii_case(crate::compat_pickers::SAM_FACE))
}

fn family_name(face: &str, bold: bool) -> String {
    format!("sam-face:{face}{}", if bold { ":bold" } else { "" })
}

fn requested_id() -> egui::Id {
    egui::Id::new("sam-font-faces-requested")
}

/// The egui font for `face` at `size`, bold or not. SAM's own face (and a face Windows lacks) gives SAM's proportional
/// or semibold font; another face is installed on first use and drawn from the next frame on.
pub fn font_id(ctx: &egui::Context, face: Option<&str>, size: f32, bold: bool) -> FontId {
    let sam = || if bold { crate::theme::semibold(size) } else { FontId::proportional(size) };
    if is_sam_face(face) {
        return sam();
    }
    let Some(found) = face.and_then(canonical) else { return sam() };
    let name = found.name;
    // A face with no bold file is drawn regular (as Windows would synthesise it, SAM keeps the face).
    let bold = bold && !found.bold.is_empty();
    let family = FontFamily::Name(family_name(name, bold).into());
    if ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        return FontId::new(size, family);
    }
    let key = family_name(name, bold);
    // Asked faces by the pass they were asked in: one still missing two passes later (the theme set its fonts again,
    // or two faces were asked in one pass) is asked again. Faces asked in the same pass build on one another.
    let pass = ctx.cumulative_pass_nr();
    let mut asked = ctx.data(|d| d.get_temp::<BTreeMap<String, u64>>(requested_id())).unwrap_or_default();
    if asked.get(&key).is_none_or(|at| pass > at + 2) {
        asked.insert(key.clone(), pass);
        ctx.data_mut(|d| d.insert_temp(requested_id(), asked));
        let cands = if bold { found.bold } else { found.regular };
        if let Some(data) = load_first(cands) {
            let pending = ctx.data(|d| d.get_temp::<(u64, Arc<egui::FontDefinitions>)>(pending_id())).filter(|(at, _)| *at == pass);
            let mut defs = pending.map_or_else(|| ctx.fonts(|f| f.definitions().clone()), |(_, defs)| (*defs).clone());
            defs.font_data.insert(key.clone(), data.into());
            // The face first, then SAM's faces for any character it lacks.
            let mut chain = vec![key.clone()];
            chain.extend(defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
            defs.families.insert(family, chain);
            ctx.data_mut(|d| d.insert_temp(pending_id(), (pass, Arc::new(defs.clone()))));
            ctx.set_fonts(defs);
            ctx.request_repaint();
        }
    }
    sam()
}

fn pending_id() -> egui::Id {
    egui::Id::new("sam-font-faces-pending")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browsers_fonts_are_the_ones_its_package_holds() {
        let script = include_str!("../../../tools/web-fonts.sh");
        for (file, _) in super::BESIDE_THE_PAGE {
            let start = file.split(['-', '.']).nth(1).unwrap();
            assert!(script.lines().any(|line| line.starts_with(&format!("bring {file} ")) && line.rsplit(' ').next().unwrap().starts_with(start)), "{file}");
        }
    }

    /// Every font this machine has for another script stands where SAM's own letters stand, and where a layout's face does.
    #[test]
    fn a_letter_of_another_script_stands_on_the_line_of_its_neighbours() {
        let mut moved = vec![];
        for family in [FontFamily::Proportional, FontFamily::Name(family_name("Arial", false).into())] {
            let Some(beside) = Measures::beside(&family) else { continue };
            for (letter, language) in [('\u{3042}', "ja"), ('\u{6708}', "ja"), ('\u{ac00}', "ko"), ('\u{4e2d}', "zh-CN"), ('\u{4e2d}', "zh-TW"), ('\u{0e01}', "en"), ('\u{0905}', "en")] {
                for &(file, index) in script_files(letter, language) {
                    let Some(data) = load_first(&[(file, index)]) else { continue };
                    let own = Measures::of(&data).unwrap_or_else(|| panic!("{file}"));
                    let data = on_the_line(data, Some(beside));
                    // As epaint places it (text_layout.rs): the middles of both faces on one height, then the tweak.
                    let stands = (beside.height() - own.height()) / 2. + own.above + data.tweak.y_offset_factor;
                    assert!((stands - beside.above).abs() <= HALF_A_PIXEL, "{file} {family:?}: {stands} beside {}", beside.above);
                    if data.tweak.y_offset_factor != 0. { moved.push(file); }
                }
            }
        }
        assert!(!have_file("YuGothR.ttc") || moved.contains(&"YuGothR.ttc"));
    }

    #[test]
    fn reference_default_face_is_microsoft_sans_serif_and_sams_own_face_needs_no_file() {
        assert_eq!(canonical("MS Sans Serif").map(|f| f.name), Some("Microsoft Sans Serif"));
        assert_eq!(canonical("arial").map(|f| f.name), Some("Arial"));
        assert!(canonical("No Such Face").is_none());
        assert!(is_sam_face(None) && is_sam_face(Some("Segoe UI")) && !is_sam_face(Some("Arial")));
        assert_eq!(faces().first().map(String::as_str), Some(crate::compat_pickers::SAM_FACE));
        // An unknown face draws in SAM's own font at once.
        let ctx = egui::Context::default();
        assert_eq!(font_id(&ctx, Some("No Such Face"), 12., false), FontId::proportional(12.));
    }
}
