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
}

impl Default for Settings {
    fn default() -> Self {
        Self { percent: STANDARD, high_contrast: false }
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

/// Saved settings of a workspace folder; the standard look when nothing valid was saved.
pub fn load(dir: &Path) -> Settings {
    let value = std::fs::read_to_string(dir.join(FILE)).ok()
.and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let Some(value) = value else { return Settings::default() };
    Settings {
        percent: value.get("text_size_percent").and_then(serde_json::Value::as_i64).map(nearest).unwrap_or(STANDARD),
        high_contrast: value.get("high_contrast").and_then(serde_json::Value::as_bool).unwrap_or(false),
    }
}

/// Saves beside the workspace. A workspace that is not a folder keeps nothing.
pub fn save(dir: &Path, settings: Settings) -> Result<(), String> {
    if !dir.is_dir() { return Ok(()); }
    let text = serde_json::json!({ "text_size_percent": settings.percent, "high_contrast": settings.high_contrast }).to_string();
    std::fs::write(dir.join(FILE), text).map_err(|e| format!("Could not save the display settings: {e}"))
}

const APPLIED: &str = "sam-accessibility-applied";

/// Puts `settings` on the interface. Cheap when nothing changed since the last frame.
pub fn apply(ctx: &egui::Context, settings: Settings) {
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
        save(&dir, Settings { percent: 150, high_contrast: true }).unwrap();
        assert_eq!(load(&dir), Settings { percent: 150, high_contrast: true });
        std::fs::write(dir.join(FILE), "not json").unwrap();
        assert_eq!(load(&dir), Settings::default());
        std::fs::write(dir.join(FILE), r#"{"text_size_percent":123}"#).unwrap();
        assert_eq!(load(&dir).percent, 125);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
