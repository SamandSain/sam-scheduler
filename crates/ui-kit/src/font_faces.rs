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

/// The bytes of a font file by name, searched in every font folder (and, off Windows, one folder level below each, as
/// Linux groups fonts by family); the name matches without regard to case.
pub fn read_font_file(file: &str) -> Option<Vec<u8>> {
    for dir in fonts_dirs() {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            return Some(bytes);
        }
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let entries: Vec<_> = entries.flatten().collect();
        let matches = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().eq_ignore_ascii_case(file);
        if let Some(e) = entries.iter().find(|e| matches(e)) {
            if let Ok(bytes) = std::fs::read(e.path()) {
                return Some(bytes);
            }
        }
        if cfg!(not(target_os = "windows")) {
            for sub in entries.iter().filter(|e| e.path().is_dir()) {
                if let Ok(inner) = std::fs::read_dir(sub.path()) {
                    if let Some(e) = inner.flatten().find(|e| matches(e)) {
                        if let Ok(bytes) = std::fs::read(e.path()) {
                            return Some(bytes);
                        }
                    }
                }
            }
        }
    }
    None
}

/// The first of `cands` that this machine has, as egui font data (the face index set for a collection).
fn load_first(cands: &[Cand]) -> Option<egui::FontData> {
    cands.iter().find_map(|&(file, index)| {
        let mut data = egui::FontData::from_owned(read_font_file(file)?);
        data.index = index;
        // Crisp rows: light hinting snaps stems, baseline and x-height to the pixel rows and leaves the horizontal shapes and spacing alone
        // (egui's default is the normal mode with position-independent rendering, which was softer).
        data.tweak.hinting = Some(true);
        data.tweak.hinting_target = egui::epaint::text::HintingTarget::Smooth(egui::epaint::text::SmoothHinting {
            light: true,
            symmetric_rendering: false,
            preserve_linear_metrics: true,
        });
        Some(data)
    })
}

/// SAM's own interface faces on this machine (DESIGN-MEMORY.md "Type"): Segoe UI and Segoe UI Semibold on Windows;
/// on macOS the Mac's Helvetica Neue (regular, and a heavier face for semibold: a.ttc whose faces egui reads by
/// index; the system face SF is a variable font egui cannot set a weight on); none elsewhere, so egui's bundled faces
/// stay. Each is None when its file is missing, and the caller then keeps egui's bundled faces.
pub struct UiFaces {
    pub regular: Option<egui::FontData>,
    pub semibold: Option<egui::FontData>,
    /// A face with Chinese and Japanese characters, appended after the others.
    pub cjk: Option<egui::FontData>,
}

/// Helvetica Neue's face inside HelveticaNeue.ttc used for SAM's semibold (10 is Medium, 1 is Bold).
const MAC_SEMIBOLD_INDEX: u32 = 1;

pub fn ui_faces() -> UiFaces {
    if cfg!(target_os = "windows") {
        UiFaces { regular: load_first(&[("segoeui.ttf", 0)]), semibold: load_first(&[("seguisb.ttf", 0)]), cjk: load_first(&[("msyh.ttc", 0)]) }
    } else if cfg!(target_os = "macos") {
        UiFaces {
            regular: load_first(&[("HelveticaNeue.ttc", 0), ("Helvetica.ttc", 0), ("SFNS.ttf", 0)]),
            semibold: load_first(&[("HelveticaNeue.ttc", MAC_SEMIBOLD_INDEX), ("Helvetica.ttc", 1)]),
            cjk: load_first(&[("Hiragino Sans GB.ttc", 0), ("STHeiti Light.ttc", 0)]),
        }
    } else {
        UiFaces { regular: None, semibold: None, cjk: None }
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

/// Whether a font file is installed (the folders are listed once, not read).
fn have_file(file: &str) -> bool {
    static LISTING: OnceLock<std::collections::BTreeSet<String>> = OnceLock::new();
    LISTING
.get_or_init(|| {
            let mut names = std::collections::BTreeSet::new();
            for dir in fonts_dirs() {
                for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    names.insert(e.file_name().to_string_lossy().to_lowercase());
                    if cfg!(not(target_os = "windows")) && e.path().is_dir() {
                        for i in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                            names.insert(i.file_name().to_string_lossy().to_lowercase());
                        }
                    }
                }
            }
            names
        })
.contains(&file.to_lowercase())
}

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
