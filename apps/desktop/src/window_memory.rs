//! The main window's size and maximised state between runs (r23-import, C12). Saved to `window.json` in SAM's settings
//! folder while the window is used (the ordinary size, kept even while maximised) and read before the window opens; the
//! system places the window. Nothing is sent anywhere.
use eframe::egui;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The smallest window SAM opens (the same minimum the window has).
const MIN: [f32; 2] = [960., 640.];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Saved {
    /// The window's outer top left corner and its inner size, in egui points.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
    /// Points to screen pixels when it was saved.
    pub scale: f32,
}

fn file() -> Option<std::path::PathBuf> {
    sam_storage::platform::config_file("window.json")
}

pub(crate) fn load() -> Option<Saved> {
    // Written by hand as JSON (the desktop crate has no serde derive): {"x", "y", "width", "height", "maximized", "scale"}.
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()?;
    let n = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).map(|f| f as f32);
    let saved = Saved { x: n("x")?, y: n("y")?, width: n("width")?, height: n("height")?, maximized: v.get("maximized")?.as_bool()?, scale: n("scale")? };
    let sane = [saved.x, saved.y, saved.width, saved.height, saved.scale].iter().all(|v| v.is_finite()) && saved.scale > 0.;
    (sane && saved.width >= MIN[0] && saved.height >= MIN[1]).then_some(saved)
}

fn store(saved: &Saved) {
    if let Some(path) = file() {
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let v = serde_json::json!({ "x": saved.x, "y": saved.y, "width": saved.width, "height": saved.height, "maximized": saved.maximized, "scale": saved.scale });
        if let Ok(bytes) = serde_json::to_vec_pretty(&v) {
            let _ = std::fs::write(path, bytes);
        }
    }
}

/// The window builder with the remembered size and maximised state; unchanged when nothing was saved. The place on
/// screen is left to the system: a place saved on a monitor that is unplugged since would
/// open the window off every screen, and finding the screens needs either unsafe code (forbidden in this crate) or a
/// helper process at every start, which slowed starting. So SAM keeps the size, which is what planners resize.
pub(crate) fn apply(builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    let Some(saved) = load() else { return builder };
    builder.with_inner_size([saved.width, saved.height]).with_maximized(saved.maximized)
}

/// Opens a window in the middle of the main screen and no bigger than the room there. Windows' own place steps down from
/// the window before it, so on a 1920 x 1080 screen the bottom of SAM could lie below the edge. eframe has centred the
/// window when this runs (`NativeOptions::centered`), so its place and size give the screen's size; without a place (no
/// screen found) nothing changes.
pub(crate) fn on_screen(builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    /// The window's own frame and title bar with the taskbar (or the Mac's menu bar and a little of its Dock), in points.
    const AROUND: egui::Vec2 = egui::vec2(16., 88.);
    let (Some(place), Some(size)) = (builder.position, builder.inner_size) else { return builder };
    let screen = place.to_vec2() * 2. + size;
    let least = builder.min_inner_size.unwrap_or_default();
    let size = size.min(screen - AROUND).max(least);
    let place = ((screen - AROUND - size) / 2.).max(egui::Vec2::ZERO);
    builder.with_inner_size(size).with_position(place.to_pos2())
}

struct Watch {
    /// The ordinary (not maximised) size and place last seen.
    normal: Option<Saved>,
    written: Option<Saved>,
    last_write: Instant,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

/// The window as the next start opens it. View > Text Size makes a point bigger, and a window is opened before any text size is known: its
/// place and size are kept in points of the standard size, or at 125 % it came back 1.25 times smaller at every other start.
fn seen(place: egui::Pos2, size: egui::Vec2, text_size: f32, scale: f32) -> Saved {
    Saved { x: place.x * text_size, y: place.y * text_size, width: size.x * text_size, height: size.y * text_size, maximized: false, scale }
}

/// Called every frame: notes the window's size, place and maximised state and writes them when they changed (at most
/// once a second, and at once when the window is closing).
pub(crate) fn observe(ctx: &egui::Context) {
    let (info, closing) = ctx.input(|i| (i.viewport().clone(), i.viewport().close_requested()));
    let (Some(inner), Some(outer)) = (info.inner_rect, info.outer_rect) else { return };
    let maximized = info.maximized.unwrap_or(false);
    let scale = ctx.pixels_per_point();
    let Ok(mut guard) = WATCH.lock() else { return };
    let watch = guard.get_or_insert_with(|| Watch { normal: None, written: None, last_write: Instant::now() - Duration::from_secs(5) });
    if !maximized && !info.minimized.unwrap_or(false) && !info.fullscreen.unwrap_or(false) {
        watch.normal = Some(seen(outer.min, inner.size(), ctx.zoom_factor(), scale));
    }
    let Some(normal) = watch.normal else { return };
    let now = Saved { maximized, ..normal };
    if watch.written == Some(now) || !(closing || watch.last_write.elapsed() >= Duration::from_secs(1)) {
        return;
    }
    store(&now);
    watch.written = Some(now);
    watch.last_write = Instant::now();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What eframe hands over: the window in the middle of the screen, partly outside when it is bigger.
    fn opened(screen: [f32; 2], size: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let place = (egui::Vec2::from(screen) - egui::Vec2::from(size)) / 2.;
        let b = on_screen(egui::ViewportBuilder::default().with_inner_size(size).with_min_inner_size(MIN).with_position(place.to_pos2()));
        (b.position.unwrap().into(), b.inner_size.unwrap().into())
    }

    #[test]
    fn a_bigger_text_size_does_not_change_the_window_at_the_next_start() {
        // 1440 x 900 pixels at 125 % are 1152 x 720 of the bigger points.
        let kept = seen(egui::pos2(80., 40.), egui::vec2(1152., 720.), 1.25, 1.25);
        assert_eq!((kept.x, kept.y, kept.width, kept.height), (100., 50., 1440., 900.));
        assert_eq!(seen(egui::pos2(80., 40.), egui::vec2(1440., 900.), 1., 1.).width, 1440.);
    }

    #[test]
    fn the_window_opens_inside_the_screen() {
        assert_eq!(opened([1920., 1080.], [1440., 900.]), ([232., 46.], [1440., 900.]));
        // A laptop beside a bigger monitor: the title bar stays on the screen and the window gets smaller.
        assert_eq!(opened([1366., 768.], [1440., 900.]), ([0., 0.], [1350., 680.]));
        // Never below the smallest window SAM works in; its title bar still shows.
        assert_eq!(opened([1093., 614.], [1440., 900.]), ([0., 0.], [1077., 640.]));
        // No screen found: left to the system.
        assert_eq!(on_screen(egui::ViewportBuilder::default().with_inner_size([1440., 900.])).position, None);
    }
}
