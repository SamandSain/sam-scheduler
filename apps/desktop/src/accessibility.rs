//! Text size and high-contrast display settings (INTERFACE-025).
//!
//! The 22.12 release has no single accessibility page; its scaling follows the operating system. SAM carries its
//! own: View > Text Size steps the whole interface through fixed percentages, and View > High Contrast
//! darkens widget outlines and text. Both are saved beside the workspace in `accessibility.json`, like
//! the Status Bar setting, so a workspace opens as the planner left it. Schedule colours are untouched.
use eframe::egui;
use std::path::Path;

/// Offered text sizes, in percent of the standard interface.
pub const LEVELS: [u16; 8] = [75, 90, 100, 110, 125, 150, 175, 200];
pub const STANDARD: u16 = 100;
const FILE: &str = "accessibility.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub percent: u16,
    pub high_contrast: bool,
    /// View > Language; none until one is chosen, and SAM then speaks the computer's own language if it can.
    pub language: Option<&'static str>,
    /// The table's look this person chose for shared projects, whose layouts are not their own: Microsoft Project's (true) or the
    /// classic one. None until they choose, and a project then opens as the program did that it came from.
    pub task_sheet: Option<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { percent: STANDARD, high_contrast: false, language: None, task_sheet: None }
    }
}

/// The offered level nearest to `percent` (a hand-edited file may hold any number).
pub fn nearest(percent: i64) -> u16 {
    LEVELS.iter().copied().min_by_key(|l| (i64::from(*l) - percent).abs()).unwrap_or(STANDARD)
}

/// One step up (`+1`) or down (`-1`) from `percent`, stopping at the ends of the list.
pub fn step(percent: u16, direction: i8) -> u16 {
    let at = LEVELS.iter().position(|l| *l == nearest(i64::from(percent))).unwrap_or(2);
    let to = if direction >= 0 { (at + 1).min(LEVELS.len() - 1) } else { at.saturating_sub(1) };
    LEVELS[to]
}

pub fn factor(percent: u16) -> f32 {
    f32::from(percent) / 100.
}

/// The person's settings (kept_choices.rs); the standard look when nothing valid was saved.
pub fn load(dir: &Path) -> Settings {
    let Some(value) = crate::kept_choices::read(dir, FILE) else { return Settings::default() };
    Settings {
        percent: value.get("text_size_percent").and_then(serde_json::Value::as_i64).map(nearest).unwrap_or(STANDARD),
        high_contrast: value.get("high_contrast").and_then(serde_json::Value::as_bool).unwrap_or(false),
        language: value.get("language").and_then(serde_json::Value::as_str).and_then(known),
        task_sheet: value.get("task_sheet").and_then(serde_json::Value::as_bool),
    }
}

fn known(code: &str) -> Option<&'static str> { crate::lang::LANGUAGES.iter().find(|l| l.code == code).map(|l| l.code) }

/// The language a link asks for, `/try/?lang=fa&open=...`: whoever comes from a page in Persian reads SAM in Persian too, though their browser
/// is in English (31 Dec 2026). A choice made in SAM before goes first, and the link's is not kept.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn asked_in(search: &str) -> Option<&'static str> {
    let asked = search.trim_start_matches('?').split('&').find_map(|part| part.strip_prefix("lang="))?;
    let found = crate::lang::for_locale(asked);
    (found != crate::lang::ENGLISH || asked.to_ascii_lowercase().starts_with("en")).then_some(found.code)
}

/// The language chosen before any workspace is open, or the computer's own. Called once, when the program starts.
pub fn start_language(ctx: Option<&egui::Context>) {
    #[cfg(target_arch = "wasm32")]
    let chosen = crate::browser_storage::get("language").as_deref().and_then(known)
.or_else(|| web_sys::window().and_then(|w| w.location().search().ok()).as_deref().and_then(asked_in));
    #[cfg(not(target_arch = "wasm32"))]
    let chosen = crate::kept_choices::of_the_person(FILE).and_then(|v| v.get("language").and_then(serde_json::Value::as_str).and_then(known));
    let code = chosen.unwrap_or_else(|| sys_locale::get_locale().map_or(crate::lang::ENGLISH, |l| crate::lang::for_locale(&l)).code);
    speak(ctx, code);
    // The short dates of a layout that shows them as the computer writes them.
    crate::task_sheet::set_region(&sys_locale::get_locale().unwrap_or_default());
}

/// SAM speaks `code` from the next frame on. In the browser its words come from the server first: a page holds one language, not all.
fn speak(_ctx: Option<&egui::Context>, code: &'static str) {
    // The browser draws Han characters as the page's language writes them, and reads the page aloud in it.
    #[cfg(target_arch = "wasm32")]
    if let Some(page) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) { let _ = page.set_attribute("lang", code); }
    #[cfg(target_arch = "wasm32")]
    if code != crate::lang::ENGLISH.code && !crate::lang::knows(code) {
        thread_local! { static ASKED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) }; }
        if ASKED.with(|asked| asked.borrow().contains(&code)) { return; }
        ASKED.with(|asked| asked.borrow_mut().push(code));
        let ctx = _ctx.cloned();
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(bytes) = crate::browser_storage::fetch_bytes(&format!("lang/{code}.txt")).await && let Ok(text) = String::from_utf8(bytes) {
                crate::lang::learn(code, &text);
                crate::lang::speak(code);
                crate::rate_display::language_changed();
                if let Some(ctx) = ctx { ctx.request_repaint(); }
            }
        });
        return;
    }
    crate::lang::speak(code);
    crate::rate_display::language_changed();
}

/// Kept for the person at this computer, whatever database is open (kept_choices.rs).
pub fn save(dir: &Path, settings: Settings) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    if let Some(code) = settings.language { crate::browser_storage::set("language", code)?; }
    let mut value = serde_json::json!({ "text_size_percent": settings.percent, "high_contrast": settings.high_contrast });
    if let Some(code) = settings.language { value["language"] = code.into(); }
    if let Some(on) = settings.task_sheet { value["task_sheet"] = on.into(); }
    crate::kept_choices::write(dir, FILE, &value).map_err(|e| format!("Could not save the display settings: {e}"))
}

const APPLIED: &str = "sam-accessibility-applied";

/// Puts `settings` on the interface. Cheap when nothing changed since the last frame.
pub fn apply(ctx: &egui::Context, settings: Settings) {
    if let Some(code) = settings.language && code != crate::lang::spoken() {
        speak(Some(ctx), code);
        // Han characters are written differently in Chinese, Japanese and Korean: their font is chosen again.
        ctx.set_font_providers(vec![std::sync::Arc::new(crate::font_faces::ScriptFonts::default())]);
        ctx.request_repaint();
    }
    // Persian is read from the right, and so is the program.
    crate::mirror::set(ctx, crate::lang::from_the_right());
    let id = egui::Id::unique(APPLIED);
    let before: Option<(u16, bool)> = ctx.data(|d| d.get_temp(id));
    if before == Some((settings.percent, settings.high_contrast)) { return; }
    if before.is_none() {
        // View > Text Size owns Ctrl+Plus and Ctrl+Minus; egui's own keyboard zoom would step twice.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
    }
    crate::theme::set_high_contrast(settings.high_contrast);
    if before.map(|b| b.1) != Some(settings.high_contrast) {
        // The standard theme is the baseline for both looks.
        crate::theme::install(ctx);
        if settings.high_contrast { contrast(ctx); }
    }
    ctx.set_zoom_factor(factor(settings.percent));
    ctx.data_mut(|d| d.insert_temp(id, (settings.percent, settings.high_contrast)));
    ctx.request_repaint();
}

fn contrast(ctx: &egui::Context) {
    use crate::theme::HIGH_SELECT;
    let black = egui::Color32::BLACK;
    let white = egui::Color32::WHITE;
    ctx.style_mut_of(egui::Theme::Light, |style| {
        let v = &mut style.visuals;
        // One outline weight, black text, white grounds and a strong yellow selection: the same tokens as the standard theme,
        // pushed to their extremes, no heavier double boxes.
        v.panel_fill = white;
        v.window_fill = white;
        v.extreme_bg_color = white;
        v.faint_bg_color = white;
        v.selection.bg_fill = HIGH_SELECT;
        v.selection.stroke = egui::Stroke::new(1., black);
        v.hyperlink_color = egui::Color32::from_rgb(0, 51, 153);
        v.error_fg_color = egui::Color32::from_rgb(150, 0, 0);
        v.warn_fg_color = egui::Color32::from_rgb(110, 50, 0);
        v.disabled_alpha = 0.55;
        let w = &mut v.widgets;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.fg_stroke = egui::Stroke::new(1., black);
            state.bg_stroke = egui::Stroke::new(1., black);
            state.bg_fill = white;
            state.weak_bg_fill = white;
        }
        w.hovered.bg_fill = HIGH_SELECT;
        w.hovered.weak_bg_fill = HIGH_SELECT;
        w.active.bg_fill = HIGH_SELECT;
        w.active.weak_bg_fill = HIGH_SELECT;
        w.open.weak_bg_fill = HIGH_SELECT;
        v.window_stroke = egui::Stroke::new(1., black);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_may_ask_for_a_language() {
        for (search, code) in [("?lang=fa&open=/assets/templates/a.xer", Some("fa")), ("?open=/assets/a.mpp&lang=pt", Some("pt-BR")), ("?lang=es", Some("es")), ("?lang=PT-br", Some("pt-BR")), ("?lang=en", Some("en")),
            ("", None), ("?open=/assets/a.xer", None), ("?lang=", None), ("?lang=xx", None), ("?language=fa", None)] {
            assert_eq!(asked_in(search), code, "{search}");
        }
    }

    #[test]
    fn steps_stop_at_both_ends() {
        assert_eq!(step(100, 1), 110);
        assert_eq!(step(100, -1), 90);
        assert_eq!(step(200, 1), 200);
        assert_eq!(step(75, -1), 75);
    }

    #[test]
    fn odd_values_snap_to_an_offered_level() {
        // 116 is nearer 110 than 125.
        assert_eq!(nearest(116), 110);
        assert_eq!(nearest(-5), 75);
        assert_eq!(nearest(9000), 200);
        assert_eq!(step(116, 1), 125);
    }

    #[test]
    fn settings_round_trip_and_bad_files_give_the_standard_look() {
        let dir = std::env::temp_dir().join(format!("sam-a11y-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), Settings::default());
        save(&dir, Settings { percent: 150, high_contrast: true, language: Some("en"), task_sheet: Some(true) }).unwrap();
        assert_eq!(load(&dir), Settings { percent: 150, high_contrast: true, language: Some("en"), task_sheet: Some(true) });
        std::fs::write(dir.join(FILE), "not json").unwrap();
        assert_eq!(load(&dir), Settings::default());
        std::fs::write(dir.join(FILE), r#"{"text_size_percent":123}"#).unwrap();
        assert_eq!(load(&dir).percent, 125);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The usual database is a file. Until 0.5.4 nothing was kept beside it.
    #[test]
    fn the_language_and_the_text_size_are_still_there_after_a_restart_with_a_database_file() {
        let folder = std::env::temp_dir().join(format!("sam-kept-{}", std::process::id()));
        let (settings, database) = (folder.join("Roaming").join("SAM"), folder.join("SAMStandalone.db"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&database, "a file").unwrap();
        crate::kept_choices::TEST_FOLDER.with(|f| *f.borrow_mut() = Some(settings.clone()));
        assert_eq!(load(&database), Settings::default());
        let chosen = Settings { percent: 125, high_contrast: true, language: Some("fa"), task_sheet: None };
        save(&database, chosen).unwrap();
        assert!(settings.join(FILE).is_file(), "the settings folder is made when it is missing");
        // The next start: the language before any database is open, then all three with the same database and with another one.
        start_language(None);
        assert_eq!(crate::lang::spoken(), "fa");
        crate::lang::speak("en");
        assert_eq!((load(&database), load(&folder.join("another.db"))), (chosen, chosen));
        // The Status Bar goes the same way.
        assert!(crate::frame_tabs::load_status_visible(&database));
        crate::frame_tabs::save_status_visible(&database, false).unwrap();
        assert!(!crate::frame_tabs::load_status_visible(&database));
        crate::kept_choices::TEST_FOLDER.with(|f| *f.borrow_mut() = None);
        assert_eq!(load(&database), Settings::default(), "another test's choices are not seen");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
