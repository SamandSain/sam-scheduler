use crate::lang::{told, tr};
use eframe::egui::{self, Color32, FontId, Stroke, TextStyle};
const HINTS_ID: &str = "sam-hint-help-enabled";
pub fn hints_enabled(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(egui::Id::unique(HINTS_ID)).unwrap_or(true))
}
pub fn set_hints_enabled(ctx: &egui::Context, enabled: bool) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(HINTS_ID), enabled));
}
/// All application hover hints use the same Hint Help setting.
pub trait HintResponse {
    fn with_hint(self, text: impl Into<egui::WidgetText>) -> Self;
    fn with_disabled_hint(self, text: impl Into<egui::WidgetText>) -> Self;
}
impl HintResponse for egui::Response {
    fn with_hint(self, text: impl Into<egui::WidgetText>) -> Self {
        if hints_enabled(&self.ctx) { self.on_hover_text(crate::lang::message(text.into())) } else { self }
    }
    fn with_disabled_hint(self, text: impl Into<egui::WidgetText>) -> Self {
        if hints_enabled(&self.ctx) { self.on_disabled_hover_text(crate::lang::message(text.into())) } else { self }
    }
}
// Chrome tokens.
pub const INK: Color32 = Color32::from_rgb(34, 55, 70);
/// Sam CAD blue: selection, primary buttons and the menu band.
pub const BLUE: Color32 = Color32::from_rgb(30, 99, 130);
pub const BLUE_DEEP: Color32 = Color32::from_rgb(21, 74, 98);
// Blue on a surface says one of two things: selected, or under the pointer and ready to be clicked. Headings, captions, group
// selected or not or what can be clicked"; one pale blue did all of these jobs).
/// Under the pointer.
pub const BLUE_TINT: Color32 = Color32::from_rgb(221, 238, 251);
/// Selected rows and toggled toolbar buttons; a row also carries the marker (`paint_selected`).
pub const BLUE_SELECT: Color32 = Color32::from_rgb(158, 204, 238);
pub const BLUE_SELECT_EDGE: Color32 = Color32::from_rgb(92, 158, 206);
/// Table headings, captions and the time scale: nothing to click.
pub const HEAD: Color32 = Color32::from_rgb(230, 234, 238);
/// A group's row in a list.
pub const GROUP: Color32 = Color32::from_rgb(239, 242, 244);
/// The main action (Schedule) and the data date.
pub const COPPER: Color32 = Color32::from_rgb(199, 118, 50);
pub const COPPER_TEXT: Color32 = Color32::from_rgb(154, 90, 34);
pub const COPPER_TINT: Color32 = Color32::from_rgb(251, 229, 208);
pub const COPPER_EDGE: Color32 = Color32::from_rgb(234, 184, 140);
/// Docks and chrome; tables, toolbars, details and dialogs sit on white.
pub const PANEL: Color32 = Color32::from_rgb(242, 244, 246);
// Darker since r17.
pub const BORDER: Color32 = Color32::from_rgb(146, 167, 183);
pub const SECONDARY: Color32 = Color32::from_rgb(90, 109, 123);
/// Tables, toolbars, details, dialogs and menus.
pub const CANVAS: Color32 = Color32::WHITE;
/// A disabled caption or drawn mark: the disabled icons' grey ink, still legible on the panel (the border grey was too faint).
pub const DISABLED_TEXT: Color32 = Color32::from_rgb(118, 132, 144);
/// Text coverage curve on light grounds (alpha = coverage^gamma; 1 is the raw rasteriser): below 1 the anti-aliased edge pixels are darker, so thin stems read as full strokes.
const TEXT_GAMMA: f32 = 0.85;
/// Icons, focus and links.
pub const BLUE_BRIGHT: Color32 = Color32::from_rgb(47, 134, 198);
/// Every other table row.
pub const STRIPE: Color32 = Color32::from_rgb(249, 250, 251);
/// Lines inside a boxed grid (the date window's days).
pub const GRID_LINE: Color32 = Color32::from_rgb(204, 216, 226);
/// A floating window's or dialog's edge.
pub const WINDOW_EDGE: Color32 = Color32::from_rgb(112, 140, 162);
/// Green and slate state chips (Saved, Active; neutral facts) and their text.
pub const GREEN_TINT: Color32 = Color32::from_rgb(213, 239, 223);
pub const GREEN_TEXT: Color32 = Color32::from_rgb(29, 100, 64);
pub const SLATE_TINT: Color32 = Color32::from_rgb(229, 234, 239);
pub const SLATE_TEXT: Color32 = Color32::from_rgb(63, 82, 99);
/// A not-started activity's status mark (the icon palette's slate).
pub const NOT_STARTED: Color32 = Color32::from_rgb(135, 151, 166);
/// Gantt chart overlays: the weekend shading, the Progress Spotlight band, the curtain's dimming and a notebook box.
pub const NONWORK_SHADE: Color32 = Color32::from_black_alpha(8);
pub const SPOTLIGHT: Color32 = Color32::from_rgba_unmultiplied_const(244, 200, 60, 70);
pub const CURTAIN_DIM: Color32 = Color32::from_rgba_unmultiplied_const(40, 52, 64, 90);
pub const NOTE_FILL: Color32 = Color32::from_rgb(255, 253, 231);
/// A dialog's main button (OK, Apply, Select...): white semibold on Sam blue (DESIGN-MEMORY.md "Look"). Every main
/// button is made here, so they all look alike; `schedule_button` is the copper one that runs the schedule.
pub fn primary_button(text: &str) -> egui::Button<'static> {
    let caption = egui::WidgetText::from(egui::RichText::new(crate::lang::button(text)).color(CANVAS).font(semibold(BODY)));
    // Its standard icon before the caption, as every command has (r17; kit::icon_for).
    match crate::kit::icon_for(text) {
        Some(icon) => egui::Button::new((crate::icons::atom(icon, 16.), caption)).wrap_mode(egui::TextWrapMode::Extend).fill(BLUE),
        None => egui::Button::new(caption).fill(BLUE),
    }
}
/// `primary_button`, or, while it cannot be used (`enabled` false), the same caption plain in ink: egui fades a disabled
/// button, and a white caption on a faded blue button cannot be read (r13-uiwalk). Pass the condition the button is
/// added with: `ui.add_enabled(ok, main_button("OK", ok))`.
pub fn main_button(text: &str, enabled: bool) -> egui::Button<'static> {
    if enabled {
        primary_button(text)
    } else {
        let caption = egui::WidgetText::from(egui::RichText::new(crate::lang::button(text)).color(INK).font(semibold(BODY)));
        match crate::kit::icon_for(text) {
            Some(icon) => egui::Button::new((crate::icons::atom(icon, 16.), caption)).wrap_mode(egui::TextWrapMode::Extend),
            None => egui::Button::new(caption),
        }
    }
}
/// Makes the scroll bars of the scroll area drawn next in this ui solid and visible (a handle in SAM's border blue on a pale
/// trough: the theme's controls are white, so egui's own handle colour vanished on a white dialog), and returns the ui's
/// style as it was, to give back to the content (`ui.set_style`) so only the bars change.
pub fn solid_bars(ui: &mut egui::Ui) -> std::sync::Arc<egui::Style> {
    let original = ui.style().clone();
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = HEAD;
    visuals.widgets.inactive.bg_fill = SECONDARY;
    visuals.widgets.hovered.bg_fill = INK;
    visuals.widgets.active.bg_fill = INK;
    original
}
/// A vertical scroll area for a dialog's body that is as tall as its content, up to `room`. egui sizes a scroll area
/// inside a side-by-side row from the row's own (one line) height, which cut the Timescale, Bars and Table Font and Row
/// dialogs off mid-row with no scroll bar showing room to go on (r13-uiwalk); this remembers the content's height from
/// the last frame and asks for it.
pub fn fit_scroll<R>(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, room: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let salt = egui::Id::new(salt);
    let remembered = salt.with("content-height");
    let known: f32 = ui.ctx().data(|d| d.get_temp(remembered)).unwrap_or(0.);
    // Solid bars, drawn while the content is taller than the room (the floating bars are invisible until the pointer is over them).
    let bars = if known > room { egui::scroll_area::ScrollBarVisibility::AlwaysVisible } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded };
    let out = ui
.scope(|ui| {
            let original = solid_bars(ui);
            egui::ScrollArea::vertical().id_salt(salt).max_height(room).min_scrolled_height(known.min(room)).scroll_bar_visibility(bars).show(ui, |ui| {
                ui.set_style(original);
                add(ui)
            })
        })
.inner;
    if (out.content_size.y - known).abs() > 1. {
        ui.ctx().data_mut(|d| d.insert_temp(remembered, out.content_size.y));
        ui.ctx().request_repaint();
    }
    out.inner
}
/// The size the content of a `fit_scroll_both` body had last frame (zero before it was drawn).
pub fn fit_known(ctx: &egui::Context, salt: impl std::hash::Hash + std::fmt::Debug) -> egui::Vec2 {
    ctx.data(|d| d.get_temp(egui::Id::new(salt).with("content-size"))).unwrap_or(egui::Vec2::ZERO)
}
/// A dialog's or pane's body that scrolls in both directions, with solid scroll bars you can see, when it is bigger than
/// `room` (width, height) and is exactly as big as its content when it is not (r13-uiwalk4). Like `fit_scroll`, it asks for
/// the size the content had last frame, so a body made of rows inside rows is not cut to one row's size. Nothing outside the
/// body moves: a button column drawn beside it stays where it is.
pub fn fit_scroll_both<R>(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, room: egui::Vec2, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let salt = egui::Id::new(salt);
    let remembered = salt.with("content-size");
    let known: egui::Vec2 = ui.ctx().data(|d| d.get_temp(remembered)).unwrap_or(egui::Vec2::ZERO);
    let room = egui::vec2(room.x.max(160.), room.y.max(120.));
    let frame_nr = ui.ctx().cumulative_frame_nr();
    let (seen_key, peak_key) = (salt.with("peak-seen"), salt.with("peak-size"));
    let last: u64 = ui.ctx().data(|d| d.get_temp(seen_key)).unwrap_or(0);
    let peak: egui::Vec2 = if frame_nr.saturating_sub(last) > 3 { egui::Vec2::ZERO } else { ui.ctx().data(|d| d.get_temp(peak_key)).unwrap_or(egui::Vec2::ZERO) };
    // "Always" draws both bars, so a body that is only too tall gets the one it needs and none along its foot.
    let bars = if known.x > room.x && known.y > room.y { egui::scroll_area::ScrollBarVisibility::AlwaysVisible } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded };
    let out = ui
.scope(|ui| {
            let original = solid_bars(ui);
            egui::ScrollArea::both()
.id_salt(salt)
.scroll_bar_visibility(bars)
.max_width(room.x)
.max_height(room.y)
.min_scrolled_width(known.x.min(room.x))
.min_scrolled_height(known.y.min(room.y))
.auto_shrink([true, true])
.show(ui, |ui| {
                    ui.set_style(original);
                    // One frame size across the tabs and states of a dialog while it stays open (r13-uiwalk4): the body is at
                    // least as big as the biggest it has been since the dialog opened, so the frame does not jump or resize
                    // when a tab is chosen.
                    ui.set_min_size(peak.min(room));
                    // r18: a few points inside the clip, so
                    // a radio button's or check box's ring at the body's left edge is drawn whole.
                    egui::Frame::NONE.inner_margin(egui::Margin { left: 3, right: 2, top: 1, bottom: 1 }).show(ui, add).inner
                })
        })
.inner;
    if std::env::var_os("SAM_DEBUG_FIT").is_some() {
        eprintln!("fit {salt:?} known {known:?} room {room:?} content {:?} inner {:?} bars {bars:?}", out.content_size, out.inner_rect);
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(seen_key, frame_nr);
        d.insert_temp(peak_key, peak.max(out.content_size));
    });
    if (out.content_size.y - known.y).abs() > 1. || (out.content_size.x - known.x).abs() > 1. {
        ui.ctx().data_mut(|d| d.insert_temp(remembered, out.content_size));
        ui.ctx().request_repaint();
    }
    out.inner
}
/// The key of the scale the Details pane's fields are drawn at (1.0 when not set; `fit_width`).
const FIELD_SCALE: &str = "sam-details-field-scale";

/// The width a field of a Details form is drawn at: `width` times the scale `details_scroll` found it needs so the form fits
/// the pane, never narrower than 80 points (or `width` if that is less): the reference's duration box is 83 pixels, and a
/// date or duration under 80 points no longer shows whole (r19; it was 70). Outside a Details pane the scale is 1.
pub fn fit_width(ui: &egui::Ui, width: f32) -> f32 {
    let scale: f32 = ui.ctx().data(|d| d.get_temp(egui::Id::new(FIELD_SCALE))).unwrap_or(1.);
    crate::kit::within(ui, (width * scale).max(width.min(80.)))
}

/// The body of a Details pane: scrolls in both directions inside the pane with solid scroll bars you can see (the floating
/// bars egui draws by default are invisible until the pointer is over them, so a form cut by the pane's edge showed no
/// bar at all), and its fields (`fit_width`) shrink toward their minimum before it scrolls (r13-uiwalk4). `constrain` holds
/// a body that lays out by the width it has to the pane's width; the one that brings its own tab strip passes false.
pub fn details_scroll<R>(ui: &mut egui::Ui, salt: &str, constrain: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let memory = egui::Id::new(("details-field-scale", salt));
    let scale: f32 = ui.ctx().data(|d| d.get_temp(memory)).unwrap_or(1.);
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(FIELD_SCALE), scale));
    let out = ui
.scope(|ui| {
            let original = solid_bars(ui);
            egui::ScrollArea::both().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_style(original);
                if constrain {
                    ui.set_max_width(ui.available_width().min(ui.ctx().content_rect().width()));
                }
                add(ui)
            })
        })
.inner;
    ui.ctx().data_mut(|d| d.remove::<f32>(egui::Id::new(FIELD_SCALE)));
    let (content, view) = (out.content_size.x, out.inner_rect.width());
    let next = if content > view + 1. {
        (scale * view / content).max(0.5)
    } else if scale < 1. && content / scale <= view {
        1.
    } else {
        scale
    };
    if (next - scale).abs() > 0.02 {
        ui.ctx().data_mut(|d| d.insert_temp(memory, next));
        ui.ctx().request_repaint();
    }
    out.inner
}
/// The dialog frame of every modal window that is not drawn by `App::show_dialog` (r13-uiwalk4): egui's `Modal`, with its
/// body in a vertical scroll area as tall as the window leaves, so a window taller than the screen scrolls inside its frame
/// and never extends beyond the window.
pub struct Modal {
    id: egui::Id,
}
impl Modal {
    pub fn new(id: egui::Id) -> Self {
        Self { id }
    }
    pub fn show<T>(self, ctx: &egui::Context, content: impl FnOnce(&mut egui::Ui) -> T) -> egui::ModalResponse<T> {
        let id = self.id;
        egui::Modal::new(id).area(crate::kit::window_place(ctx, id)).show(ctx, |ui| {
            let room = ctx.content_rect().height() - ui.spacing().window_margin.sum().y - 56. - crate::kit::bar_height(ctx, ui.layer_id());
            if crate::kit::small(ctx) {
                // On a phone a wide window scrolls inside the screen.
                let across = ctx.content_rect().width() - ui.spacing().window_margin.sum().x - 24.;
                return fit_scroll_both(ui, ("sam-modal-body", id), egui::vec2(across, room.max(120.)), content);
            }
            fit_scroll(ui, ("sam-modal-body", id), room.max(120.), content)
        })
    }
}
/// The main button that runs the schedule: copper, the main action's colour.
pub fn schedule_button(text: &str) -> egui::Button<'static> {
    // Its icon beside the caption, as every command has (r17).
    let caption = egui::WidgetText::from(egui::RichText::new(crate::lang::button(text)).color(CANVAS).font(semibold(BODY)));
    egui::Button::new((crate::icons::atom(crate::icons::IconId::Schedule, 16.), caption)).wrap_mode(egui::TextWrapMode::Extend).fill(COPPER)
}
/// The colour of a drawn control mark (caret, chevron, cross, plus) for the widget's state.
fn mark_colour(ui: &egui::Ui, hovered: bool) -> Color32 {
    if !ui.is_enabled() { DISABLED_TEXT } else if hovered { INK } else { SECONDARY }
}
/// A small filled triangle pointing down (a drop-down's caret) or up, centred on `c`.
pub fn paint_caret(painter: &egui::Painter, c: egui::Pos2, down: bool, colour: Color32) {
    let (tip, base) = if down { (c.y + 2., c.y - 1.5) } else { (c.y - 2., c.y + 1.5) };
    painter.add(egui::Shape::convex_polygon(vec![egui::pos2(c.x - 3., base), egui::pos2(c.x + 3., base), egui::pos2(c.x, tip)], colour, Stroke::NONE));
}
/// A drop-down's caret as a button part, beside an icon or a caption.
pub fn caret_atom<'a>(down: bool) -> egui::Atom<'a> {
    egui::Atom::paint(egui::vec2(8., 14.), move |ui, args| paint_caret(ui.painter(), args.rect.center(), down, mark_colour(ui, false)))
}
/// The standard More Buttons chevron at the end of a toolbar or the menu bar: two small chevrons, drawn (never a text glyph).
pub fn chevrons_atom<'a>(colour: Color32) -> egui::Atom<'a> {
    egui::Atom::paint(egui::vec2(12., 14.), move |ui, args| {
        let c = args.rect.center();
        let colour = if ui.is_enabled() { colour } else { DISABLED_TEXT };
        for dx in [-3., 2.] {
            let x = c.x + dx;
            ui.painter().add(egui::Shape::line(vec![egui::pos2(x - 1.5, c.y - 3.5), egui::pos2(x + 1.5, c.y), egui::pos2(x - 1.5, c.y + 3.5)], Stroke::new(1.5, colour)));
        }
    })
}
/// A toolbar whose buttons are all hidden keeps its grip: two columns of dots where the bar starts, as Windows draws it.
pub fn grip(ui: &mut egui::Ui, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(8., 22.), egui::Sense::hover());
    for row in 0..4 {
        for col in 0..2 {
            let at = rect.center() + egui::vec2(-1.5 + 3. * col as f32, -4.5 + 3. * row as f32);
            ui.painter().circle_filled(at, 0.9, BORDER);
        }
    }
    let name = name.to_owned();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, name.clone()));
    response
}
/// A tree's expand / collapse box (codes, OBS, cost accounts, dictionaries, the Activities groups): a small white
/// square with a plus or a minus drawn in it, as Windows trees draw it; hovered it takes the blue tint. Named Expand or
/// Collapse for assistive technology; a caller may name it more closely with `accessible_name`.
pub struct TreeToggle {
    closed: bool,
}
impl TreeToggle {
    pub fn new(closed: bool) -> Self {
        TreeToggle { closed }
    }
}
impl egui::Widget for TreeToggle {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(16., 16.), egui::Sense::click());
        let enabled = ui.is_enabled();
        let hovered = enabled && response.hovered();
        let square = egui::Rect::from_center_size(rect.center(), egui::vec2(11., 11.));
        ui.painter().rect(square, egui::CornerRadius::same(2), if hovered { BLUE_TINT } else { CANVAS },
            Stroke::new(1., if hovered { BLUE_SELECT_EDGE } else if enabled { SECONDARY } else { BORDER }), egui::StrokeKind::Inside);
        let ink = Stroke::new(1.4, if enabled { INK } else { DISABLED_TEXT });
        let c = square.center();
        ui.painter().line_segment([c - egui::vec2(3., 0.), c + egui::vec2(3., 0.)], ink);
        if self.closed {
            ui.painter().line_segment([c - egui::vec2(0., 3.), c + egui::vec2(0., 3.)], ink);
        }
        let name = if self.closed { "Expand" } else { "Collapse" };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, name));
        response
    }
}
pub fn tree_toggle(ui: &mut egui::Ui, closed: bool) -> egui::Response {
    ui.add(TreeToggle::new(closed))
}
/// A tab's close cross, drawn: grey, red on a blue tint when hovered. Named "Close".
pub fn close_button(ui: &mut egui::Ui) -> egui::Response { close_cross(ui, 16., "Close") }
/// The same cross in a square of `side` points, under the name `name`.
pub fn close_cross(ui: &mut egui::Ui, side: f32, name: &'static str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    let hovered = ui.is_enabled() && response.hovered();
    if hovered {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(3), BLUE_TINT);
    }
    let colour = if hovered { CRITICAL } else { mark_colour(ui, false) };
    let c = rect.center();
    let d = 0.22 * side;
    for (a, b) in [(egui::vec2(-d, -d), egui::vec2(d, d)), (egui::vec2(d, -d), egui::vec2(-d, d))] {
        ui.painter().line_segment([c + a, c + b], Stroke::new(1.5, colour));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, tr(name)));
    response
}
/// The type scale (r15-typography, DESIGN-MEMORY.md "Type"): five sizes in points at 100% and nothing between them. Every font in the app
/// is one of these (through [`font`], [`semibold`] or [`snap`]); a chart that zooms its labels multiplies one of them and snaps the result.
/// Chart and time-scale labels, hints inside drawings.
pub const CHART: f32 = 11.;
/// Secondary lines, column headers, tab captions, dock captions.
pub const SMALL: f32 = 12.;
/// Everything people read and type: table cells, fields, buttons, menus.
pub const BODY: f32 = 13.;
/// Window and section headings (semibold).
pub const HEADING: f32 = 15.;
/// A wizard page's or the About window's title (semibold).
pub const TITLE: f32 = 20.;
#[cfg(not(any(test, feature = "test-state")))]
static PIXELS_PER_POINT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);
// r19: the tests draw several windows at once, one per thread, at different Text Sizes: a process-wide scale made one test's
// fonts follow another's zoom (layouts that never settled, menus measured at the wrong size). Each test thread keeps its own.
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static PIXELS_PER_POINT: std::cell::Cell<u32> = const { std::cell::Cell::new(0x3f80_0000) };
}
#[cfg(not(any(test, feature = "test-state")))]
fn scale_bits() -> u32 { PIXELS_PER_POINT.load(std::sync::atomic::Ordering::Relaxed) }
#[cfg(not(any(test, feature = "test-state")))]
fn set_scale_bits(bits: u32) { PIXELS_PER_POINT.store(bits, std::sync::atomic::Ordering::Relaxed); }
#[cfg(any(test, feature = "test-state"))]
fn scale_bits() -> u32 { PIXELS_PER_POINT.with(std::cell::Cell::get) }
#[cfg(any(test, feature = "test-state"))]
fn set_scale_bits(bits: u32) { PIXELS_PER_POINT.with(|c| c.set(bits)); }
/// A size in points that lands on a whole number of device pixels at the screen's current scale (13 points is 13 px at 100%, 20 px at
/// 150% where 19.5 would blur every stem). Glyphs rasterised at a whole pixel size and drawn at whole pixel positions stay sharp.
pub fn snap(size: f32) -> f32 {
    let ppp = f32::from_bits(scale_bits());
    if ppp > 0. && ppp.is_finite() { ((size * ppp).round().max(1.) / ppp * 64.).round() / 64. } else { size }
}
/// SAM's regular face at a size on the type scale (snapped to whole device pixels).
pub fn font(size: f32) -> FontId {
    FontId::new(snap(size), egui::FontFamily::Proportional)
}
/// The bold face: Segoe UI Semibold on Windows, the proportional faces elsewhere (snapped to whole device pixels).
pub fn semibold(size: f32) -> FontId {
    FontId::new(snap(size), egui::FontFamily::Name(SEMIBOLD.into()))
}
/// The semibold family, for a `RichText` that must read as a heading or an emphasis: egui's own `strong` only changes the colour,
/// which for SAM's ink is no change at all (r15-typography), so every "strong" in the app is this face.
pub fn semibold_family() -> egui::FontFamily {
    egui::FontFamily::Name(SEMIBOLD.into())
}
/// A bold line (a section heading inside a window, a field-group title): `ui.strong` drawn in the semibold face.
pub fn strong(ui: &mut egui::Ui, text: impl Into<egui::RichText>) -> egui::Response {
    ui.label(crate::lang::rich(text.into()).family(semibold_family()))
}
/// Wrapped reading text (help topics, what is new, notes): a line height of 1.45 times the body size, so lines of a paragraph do not crowd.
pub fn paragraph(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(told(text.into())).line_height(Some(snap(BODY * 1.45)))
}
/// Called every frame: when the display scale (the window's own, times the Text Size the planner chose) has changed, the sizes of the
/// text styles are snapped again, so the body text is a whole number of device pixels at every scale.
pub fn sync_scale(ctx: &egui::Context) {
    let ppp = ctx.pixels_per_point();
    // r19: the scale the styles were last snapped for is kept per window (context), not only in the one process-wide value
    // `snap` reads: two windows at different scales (the tests run several at once) flipped that value every frame and
    // each repainted forever. The process-wide value still follows the window being drawn, for `snap`.
    set_scale_bits(ppp.to_bits());
    let key = egui::Id::new("sam-styles-snapped-for-ppp");
    if ctx.data(|d| d.get_temp::<f32>(key)) == Some(ppp) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(key, ppp));
    ctx.style_mut_of(egui::Theme::Light, text_styles);
    ctx.request_repaint();
}
fn text_styles(style: &mut egui::Style) {
    style.text_styles.insert(TextStyle::Body, font(BODY));
    style.text_styles.insert(TextStyle::Button, font(BODY));
    style.text_styles.insert(TextStyle::Small, font(SMALL));
    style.text_styles.insert(TextStyle::Heading, semibold(HEADING));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(snap(BODY), egui::FontFamily::Monospace));
}
pub(crate) const SEMIBOLD: &str = "semibold";
/// A state chip (status bar, project status): a rounded pill, colour by meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip { Green, Blue, Copper, Slate, Red, Amber, Violet }
/// 0.4 (design\0.4 kit): a failed check, a review item and a deliberate mark, and the review box's panel.
pub const FAIL_TINT: Color32 = Color32::from_rgb(246, 226, 223);
pub const AMBER_TINT: Color32 = Color32::from_rgb(251, 232, 200);
pub const AMBER_TEXT: Color32 = Color32::from_rgb(138, 90, 18);
pub const AMBER_PANEL: Color32 = Color32::from_rgb(253, 246, 233);
pub const AMBER_EDGE: Color32 = Color32::from_rgb(226, 196, 143);
pub const VIOLET_TINT: Color32 = Color32::from_rgb(231, 225, 246);
const BLUE_CHIP: Color32 = Color32::from_rgb(212, 230, 242);
/// A selected row of a list: the fill from edge to edge and the marker at its left.
pub fn paint_selected(painter: &egui::Painter, row: egui::Rect) {
    painter.rect_filled(row, 0., if high_contrast() { HIGH_SELECT } else { BLUE_SELECT });
    paint_marker(painter, row);
}
/// The same as one shape, for a row whose fill goes under what is drawn already.
pub fn selected_shape(row: egui::Rect) -> egui::Shape {
    let (fill, marker) = if high_contrast() { (HIGH_SELECT, Color32::BLACK) } else { (BLUE_SELECT, BLUE) };
    egui::Shape::Vec(vec![egui::Shape::rect_filled(row, 0., fill), egui::Shape::rect_filled(egui::Rect::from_min_size(row.min, egui::vec2(MARKER, row.height())), 0., marker)])
}
/// The marker alone, over a row that is filled already.
pub fn paint_marker(painter: &egui::Painter, row: egui::Rect) {
    painter.rect_filled(egui::Rect::from_min_size(row.min, egui::vec2(MARKER, row.height())), 0., if high_contrast() { Color32::BLACK } else { BLUE });
}
/// How wide the marker at the left of a selected row is.
pub const MARKER: f32 = 4.;
pub fn chip(ui: &mut egui::Ui, text: &str, kind: Chip) -> egui::Response {
    let text = &*told(text);
    let (fill, fg) = match kind {
        Chip::Green => (GREEN_TINT, GREEN_TEXT),
        Chip::Blue => (BLUE_CHIP, BLUE_DEEP),
        Chip::Copper => (COPPER_TINT, COPPER_TEXT),
        Chip::Slate => (SLATE_TINT, SLATE_TEXT),
        Chip::Red => (FAIL_TINT, LATE_TEXT),
        Chip::Amber => (AMBER_TINT, AMBER_TEXT),
        Chip::Violet => (VIOLET_TINT, REVISION_TEXT),
    };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), semibold(11.5), fg);
    let size = egui::vec2(galley.size().x + 16., 20.);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, egui::CornerRadius::same(10), fill);
    ui.painter().galley(rect.center() - galley.size() / 2., galley, fg);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, told(text)));
    response
}
/// A tab (window tabs, details tabs): the selected one is white with a blue top line, the others quiet.
///
/// The tab's colours are set on the caller's ui for the one button and put back after it, not in a scope of its own:
/// a scope is a container of its own in the AccessKit tree, so a strip of scoped tabs that wraps to a second line
/// stopped reading as one tab strip in the screen dump. Drawn
/// like this, a tab sits in its row exactly as a selectable button does.
#[cfg(not(any(test, feature = "test-state")))]
static HIGH_CONTRAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// r19: per test thread, like the scale above (a test that turned High Contrast on changed other tests' colours).
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static HIGH_CONTRAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// View > High Contrast: the shared tokens that are drawn by hand (selected rows, tab names) read it too.
#[cfg(not(any(test, feature = "test-state")))]
pub fn set_high_contrast(on: bool) { HIGH_CONTRAST.store(on, std::sync::atomic::Ordering::Relaxed); }
#[cfg(not(any(test, feature = "test-state")))]
pub fn high_contrast() -> bool { HIGH_CONTRAST.load(std::sync::atomic::Ordering::Relaxed) }
#[cfg(any(test, feature = "test-state"))]
pub fn set_high_contrast(on: bool) { HIGH_CONTRAST.with(|c| c.set(on)); }
#[cfg(any(test, feature = "test-state"))]
pub fn high_contrast() -> bool { HIGH_CONTRAST.with(std::cell::Cell::get) }
/// The selected row's fill: the soft blue, or a strong yellow with black text in high contrast.
pub const HIGH_SELECT: Color32 = Color32::from_rgb(255, 224, 102);
pub fn tab(ui: &mut egui::Ui, selected: bool, caption: &str) -> egui::Response {
    let caption = &*told(caption);
    // The reference's tab (r17; Page Setup, the details tabs): a box with a border on its top and sides, the chosen one white with
    // its caption in semibold and a blue line along its top, open at the bottom onto its page; the others on the panel colour.
    let hc = high_contrast();
    let colour = if selected || hc { INK } else { SECONDARY };
    let galley = ui.painter().layout_no_wrap(caption.to_owned(), if selected { semibold(BODY) } else { font(BODY) }, colour);
    // As wide as the caption and its padding, no wider: the details tabs (General... Summary) fit a small window.
    let size = egui::vec2(galley.size().x + 18., 26.);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let edge = if hc { Color32::BLACK } else { BORDER };
    let fill = if selected { CANVAS } else if response.hovered() { BLUE_TINT } else { PANEL };
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, fill);
    let stroke = Stroke::new(1., edge);
    painter.line_segment([rect.left_bottom(), rect.left_top() + egui::vec2(0., 2.)], stroke);
    painter.line_segment([rect.left_top() + egui::vec2(2., 0.), rect.right_top() - egui::vec2(2., 0.)], stroke);
    painter.line_segment([rect.right_top() + egui::vec2(0., 2.), rect.right_bottom()], stroke);
    if selected {
        painter.line_segment([rect.left_top() + egui::vec2(2., 1.), rect.right_top() + egui::vec2(-2., 1.)], Stroke::new(if hc { 4. } else { 2. }, if hc { Color32::BLACK } else { BLUE }));
    } else {
        painter.line_segment([rect.left_bottom(), rect.right_bottom()], stroke);
    }
    painter.galley(rect.center() - galley.size() / 2., galley, colour);
    if response.has_focus() {
        painter.rect_stroke(rect.shrink(2.), 2., Stroke::new(1., BLUE_BRIGHT), egui::StrokeKind::Inside);
    }
    let name = caption.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name.clone()));
    response
}

/// A row of tabs (`add` draws them with `tab`) that scrolls sideways when it does not fit its room, moved by two arrow buttons
/// at its right end as the reference's tab strips are, never by a scroll bar under the tabs (r19, the small window: the details
/// tabs ran past the edge over a dark bar and Summary could not be seen). Whether it overflows is read from the last frame.
pub fn tab_strip<R>(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let key = egui::Id::new(("tab-strip", id));
    let (overflow, jump): (bool, Option<f32>) = ui.ctx().data(|d| d.get_temp(key)).unwrap_or((false, None));
    const ARROW: egui::Vec2 = egui::vec2(18., 24.);
    ui.horizontal(|ui| {
        let arrows = if overflow { 2. * ARROW.x + 2. * ui.spacing().item_spacing.x } else { 0. };
        let room = (ui.available_width() - arrows).max(60.);
        let mut area = egui::ScrollArea::horizontal()
.id_salt(("tab-strip-scroll", id))
.max_width(room)
.auto_shrink([true, true])
.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(x) = jump {
            area = area.horizontal_scroll_offset(x);
        }
        let out = area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                add(ui)
            })
.inner
        });
        let (shown, whole, at) = (out.inner_rect.width(), out.content_size.x, out.state.offset().x);
        let over = whole > shown + 0.5;
        let mut next = None;
        if over {
            let last = (whole - shown).max(0.);
            let step = (shown * 0.5).max(80.);
            for (left, enabled, name) in [(true, at > 0.5, "Scroll tabs left"), (false, at < last - 0.5, "Scroll tabs right")] {
                let (rect, response) = ui.allocate_exact_size(ARROW, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
                let painter = ui.painter();
                painter.rect(rect, 3., if enabled && response.hovered() { BLUE_TINT } else { PANEL }, Stroke::new(1., BORDER), egui::StrokeKind::Inside);
                let c = rect.center();
                let (dx, dy) = (3.5, 5.);
                let points = if left {
                    vec![egui::pos2(c.x + dx, c.y - dy), egui::pos2(c.x - dx, c.y), egui::pos2(c.x + dx, c.y + dy)]
                } else {
                    vec![egui::pos2(c.x - dx, c.y - dy), egui::pos2(c.x + dx, c.y), egui::pos2(c.x - dx, c.y + dy)]
                };
                painter.add(egui::Shape::convex_polygon(points, if enabled { INK } else { DISABLED_TEXT }, Stroke::NONE));
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
                if enabled && response.clicked() {
                    next = Some(if left { (at - step).max(0.) } else { (at + step).min(last) });
                }
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(key, (over, next)));
        if next.is_some() || over != overflow {
            ui.ctx().request_repaint();
        }
        out.inner
    })
.inner
}

/// The width of the tab column of the standard preference windows (about 125 of the standard pixels).
pub const SIDE_TAB_WIDTH: f32 = 135.;

/// sample; SAM drew them as a row of tabs over the page). `page` draws the page of the tab it is given. The column
/// reports itself as one TabList node, so a screen reader and the screen dump read it as one tab strip.
pub fn side_tabs<T: Copy + PartialEq, R>(ui: &mut egui::Ui, tabs: &[(T, &str)], current: &mut T, page: impl FnOnce(&mut egui::Ui, T) -> R) -> R {
    // A phone held upright has no room for a column beside the page: the tabs stand over it.
    if crate::kit::upright(ui) {
        let strip = crate::kit::row(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2., 2.);
            for (value, title) in tabs {
                if tab(ui, *current == *value, title).clicked() { *current = *value; }
            }
        });
        ui.interact(strip.response.rect, strip.response.id.with("sam-side-tabs"), egui::Sense::hover())
.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::TabList, true, tr("Tabs")));
        ui.add_space(crate::layout::SP_SM);
        let shown = *current;
        return ui.vertical(|ui| page(ui, shown)).inner;
    }
    ui.horizontal_top(|ui| {
        let column = ui.vertical(|ui| {
            // Wider when a caption asks for it (another language).
            let widest = tabs.iter().map(|(_, title)| ui.painter().layout_no_wrap(told(*title).into_owned(), semibold(BODY), INK).size().x).fold(0., f32::max);
            let width = SIDE_TAB_WIDTH.max((widest + 24.).ceil());
            ui.set_width(width);
            // The reference's tab column: one even column of rows, each the column's
            // width, its caption at the left; the chosen row white with a blue bar at its left, the others on the panel colour.
            ui.spacing_mut().item_spacing.y = 0.;
            for (value, title) in tabs {
                if side_tab(ui, *current == *value, title, width).clicked() {
                    *current = *value;
                }
            }
        });
        ui.interact(column.response.rect, column.response.id.with("sam-side-tabs"), egui::Sense::hover())
.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::TabList, true, tr("Tabs")));
        // The divider is drawn to the height of the content, not with crate::kit::rule(ui): in a horizontal row that one fills
        // the room the window may still grow into, and an auto-sized window grew with it on every frame (the Admin
        // Categories window came out about 1200 px tall and kept moving; lpdesk).
        let line_x = ui.cursor().left() + 4.;
        ui.add_space(crate::layout::SP_SM);
        let shown = *current;
        // r18: the page keeps the largest size any page of this window has taken (at least 420 high), so the window stays
        // one size as the pages change, as the reference's does (User Preferences shrank and grew with each page).
        let key = egui::Id::new(("sam-side-tabs-room", tabs.first().map(|t| t.1)));
        let room: egui::Vec2 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(egui::vec2(0., 420.));
        let page_out = ui.vertical(|ui| {
            ui.set_min_size(room);
            page(ui, shown)
        });
        let keep = room.max(page_out.response.rect.size());
        ui.ctx().data_mut(|d| d.insert_temp(key, keep));
        let bottom = column.response.rect.bottom().max(page_out.response.rect.bottom());
        ui.painter().vline(line_x, column.response.rect.top()..=bottom, ui.visuals().widgets.noninteractive.bg_stroke);
        page_out.inner
    })
.inner
}

/// One row of the tab column (`side_tabs`).
fn side_tab(ui: &mut egui::Ui, selected: bool, caption: &str, width: f32) -> egui::Response {
    let caption = &*told(caption);
    let hc = high_contrast();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.), egui::Sense::click());
    let fill = if selected { CANVAS } else if response.hovered() { BLUE_TINT } else { PANEL };
    let painter = ui.painter();
    painter.rect_filled(rect, 0., fill);
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1., if hc { Color32::BLACK } else { BORDER }));
    if selected {
        painter.rect_filled(egui::Rect::from_min_size(rect.left_top(), egui::vec2(3., rect.height())), 0., if hc { Color32::BLACK } else { BLUE });
    }
    let colour = if selected || hc { INK } else { SECONDARY };
    painter.text(egui::pos2(rect.left() + 12., rect.center().y), egui::Align2::LEFT_CENTER, caption, if selected { semibold(BODY) } else { font(BODY) }, colour);
    if response.has_focus() {
        painter.rect_stroke(rect.shrink(2.), 2., Stroke::new(1., BLUE_BRIGHT), egui::StrokeKind::Inside);
    }
    let name = caption.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name.clone()));
    response
}

/// A grid cell of a fixed size with its content from the left edge, as the standard grids draw captions (C03
pub fn left_cell(ui: &mut egui::Ui, size: impl Into<egui::Vec2>, widget: impl egui::Widget) -> egui::Response {
    let size = size.into();
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(size);
        ui.add(widget)
    })
.inner
}

/// The standard group box: a framed box whose heading and rows stack top to bottom wherever it sits. An egui frame takes its
/// dump pictures: Project Issues and Thresholds' captions squeezed to a letter's width, Collapse To's caption beside its
/// list, the risk impact boxes' headings beside their grids).
pub fn group_box<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    crate::layout::group_frame(ui).show(ui, |ui| ui.vertical(add).inner)
}

/// A window's title; on a phone a long one (Submission Pack: the project) goes on in the next line.
fn title_line(ui: &mut egui::Ui, text: egui::RichText) -> egui::Response {
    if !crate::kit::in_bar(ui) { return ui.heading(text); }
    let room = crate::kit::within(ui, f32::INFINITY);
    ui.scope(|ui| { ui.set_max_width(room); ui.add(egui::Label::new(text.heading()).wrap()) }).inner
}
/// A dialog or section heading. When it names a menu command (Schedule, Calendars, Level Resources...), the
/// command's icon leads it, so every dialog's title carries its icon from the one map in icons.rs.
pub fn heading(ui: &mut egui::Ui, text: impl Into<egui::RichText>) -> egui::Response {
    let text = text.into();
    let icon = crate::icons::for_title(text.text());
    let text = crate::lang::title(text);
    match icon {
        Some(icon) => {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(22., 22.), egui::Sense::hover());
                crate::icons::paint(ui.painter(), rect, icon, ui.is_enabled());
                title_line(ui, text)
            })
.inner
        }
        None => title_line(ui, text),
    }
}
pub const CRITICAL: Color32 = Color32::from_rgb(184, 66, 55);
// Negative float text must remain legible on the selected pale-blue row.
// Critical bars retain their existing <= 0 schedule meaning and color.
pub const NEGATIVE_FLOAT: Color32 = Color32::from_rgb(150, 40, 30);
pub const FLOAT_STATE: Color32 = Color32::from_rgb(80, 98, 110);
pub const REMAINING: Color32 = Color32::from_rgb(70, 137, 104);
pub const ACTUAL: Color32 = Color32::from_rgb(48, 115, 184);
/// Window Analysis (0.3): the part of a window's movement that came from revisions (violet, the codes-and-changes family;
/// progress uses ACTUAL), and the text of a delay and of a gain (darker than the bar colours, 4.5:1 on white).
pub const REVISION: Color32 = Color32::from_rgb(132, 98, 214);
pub const REVISION_TEXT: Color32 = Color32::from_rgb(91, 62, 168);
pub const ACTUAL_TEXT: Color32 = Color32::from_rgb(31, 90, 150);
pub const LATE_TEXT: Color32 = Color32::from_rgb(168, 57, 47);
pub const GAIN_TEXT: Color32 = Color32::from_rgb(46, 110, 79);
pub fn install(ctx: &egui::Context) {
    // The bundled Ubuntu face lacks navigation symbols. Hack is already
    // bundled and licensed; use it only when the proportional face has no glyph.
    let mut fonts = egui::FontDefinitions::default();
    fonts
.families
.get_mut(&egui::FontFamily::Proportional)
.unwrap()
.push("Hack".into());
    // The platform's own interface face (Segoe UI and Semibold on Windows, Helvetica Neue on a Mac), read at run time from
    // the system fonts folders and never copied or shipped (font_faces.rs, the one font-folder lookup). Where it is
    // missing, the bundled faces stay first. Other scripts find their font when one is drawn (font_faces::ScriptFonts).
    let mut semibold_faces: Vec<String> = Vec::new();
    let faces = crate::font_faces::ui_faces();
    if let Some(data) = faces.regular {
        fonts.font_data.insert("system-ui".into(), data.into());
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "system-ui".into());
    }
    if let Some(data) = faces.semibold {
        fonts.font_data.insert("system-ui-semibold".into(), data.into());
        semibold_faces.push("system-ui-semibold".into());
    }
    // The semibold family always exists (headings and chips name it): the platform's semibold face, then every proportional face.
    semibold_faces.extend(fonts.families[&egui::FontFamily::Proportional].iter().cloned());
    fonts.families.insert(egui::FontFamily::Name(SEMIBOLD.into()), semibold_faces);
    ctx.set_font_providers(vec![std::sync::Arc::new(crate::font_faces::ScriptFonts::default())]);
    // Persian is read from the right, and so is the program (accessibility.rs says it again when the language changes).
    crate::mirror::set(ctx, crate::lang::spoken() == "fa");
    ctx.set_fonts(fonts);
    let mut style = egui::Style {
        visuals: egui::Visuals::light(),
..Default::default()
    };
    // Leave selection text free to use the selection stroke.
    style.visuals.override_text_color = None;
    style.visuals.widgets.noninteractive.fg_stroke.color = INK;
    style.visuals.widgets.inactive.fg_stroke.color = INK;
    style.visuals.widgets.hovered.fg_stroke.color = INK;
    style.visuals.widgets.active.fg_stroke.color = INK;
    style.visuals.widgets.open.fg_stroke.color = INK;
    style.visuals.panel_fill = PANEL;
    // Dialogs and menus sit on white, like the tables and details (the approved look).
    style.visuals.window_fill = CANVAS;
    style.visuals.extreme_bg_color = CANVAS;
    // Every scroll bar in the app is solid and drawn in ink whenever its content continues (r13-uiwalk4: egui's floating bars are
    // invisible until the pointer is over them, so a list cut mid-row showed nothing to say it goes on).
    style.spacing.scroll = egui::style::ScrollStyle { foreground_color: true, ..egui::style::ScrollStyle::solid() };
    style.visuals.faint_bg_color = STRIPE;
    style.visuals.code_bg_color = PANEL;
    // A selected choice, list row or dialog tab button is blue-select with ink text, as selected table rows and toggled
    // primary button's colour, and ink text drawn over it could not be read). Selected text takes the same tint.
    style.visuals.selection.bg_fill = BLUE_SELECT;
    style.visuals.selection.stroke = Stroke::new(1., INK);
    // A disabled control is drawn at this share of its colours (egui's 0.5 left a white caption on a pale blue button
    // unreadable: r13-uiwalk).
    style.visuals.disabled_alpha = 0.7;
    // Messages and links in SAM's colours, not egui's pure red, orange and default blue: problems in the critical red,
    // warnings in copper text, links in the bright blue.
    style.visuals.error_fg_color = CRITICAL;
    style.visuals.warn_fg_color = COPPER_TEXT;
    style.visuals.hyperlink_color = BLUE_BRIGHT;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., BORDER);
    style.visuals.widgets.inactive.bg_fill = CANVAS;
    style.visuals.widgets.inactive.weak_bg_fill = CANVAS;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1., BORDER);
    style.visuals.widgets.hovered.bg_fill = BLUE_TINT;
    style.visuals.widgets.hovered.weak_bg_fill = BLUE_TINT;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1., BLUE_SELECT_EDGE);
    style.visuals.widgets.active.bg_fill = BLUE_SELECT;
    style.visuals.widgets.active.weak_bg_fill = BLUE_SELECT;
    style.visuals.widgets.open.weak_bg_fill = BLUE_TINT;
    style.visuals.window_corner_radius = egui::CornerRadius::same(8);
    style.visuals.window_stroke = Stroke::new(1., WINDOW_EDGE);
    style.visuals.menu_corner_radius = egui::CornerRadius::same(6);
    style.spacing.item_spacing = egui::vec2(7., 5.);
    style.spacing.button_padding = egui::vec2(8., 4.);
    style.spacing.interact_size.y = 25.;
    style.spacing.window_margin = egui::Margin::same(crate::layout::SP_LG as i8);
    set_scale_bits(ctx.pixels_per_point().to_bits());
    text_styles(&mut style);
    // Text rendering (egui 0.37 TextOptions, chosen from side-by-side pictures, r15-typography): light hinting fits every glyph to the pixel
    // rows (crisp baselines and x-height; font_faces.rs), sub-pixel binning keeps the spacing between letters even (whole-pixel glyph positions
    // left gaps such as "Na me"), and dark text on white takes extra edge coverage so Segoe UI's thin stems read as full strokes.
    style.visuals.text_options.subpixel_binning = true;
    style.visuals.text_options.font_hinting = true;
    style.visuals.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(TEXT_GAMMA);;
    // A hint or a faded caption is the secondary ink, not ink at 60 per cent.
    style.visuals.weak_text_color = Some(SECONDARY);
    ctx.set_theme(egui::Theme::Light);
    ctx.set_style_of(egui::Theme::Light, style);
}
/// A menu's rows, scrolling when they are taller than the window (as Windows scrolls a long menu). Every main
/// menu, submenu, toolbar drop-down and right-click menu draws its rows through this, so an item is never placed
/// beyond the window's edge where it cannot be reached (the View menu is about 950 points tall at 960x640).
pub fn menu_scroll<R>(ui: &mut egui::Ui, rows: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let room = (ui.ctx().content_rect().height() - ui.spacing().menu_margin.sum().y - 2. * ui.spacing().item_spacing.y).max(120.);
    // A popup's first frame is laid out within egui's default area size (400 points tall) and keeps that height, so
    // the menu's own space is opened to the window's height first; the popup then sits wherever it fits on screen.
    ui.set_max_height(room);
    egui::ScrollArea::vertical().max_height(room).show(ui, rows).inner
}
/// The body of a floating window (Project Issues, Risks, Thresholds, Issue Navigator...), scrolling when it is taller
/// UI's taller lines the Project Issues window's buttons were drawn below a 640-point window).
pub fn window_body<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let room = (ui.ctx().content_rect().height() - 2. * ui.spacing().interact_size.y - ui.spacing().window_margin.sum().y - 8.).max(160.);
    ui.set_max_height(room);
    // On a phone it is as wide as the screen leaves it, like every other window there.
    let phone = crate::kit::small(ui.ctx());
    if phone {
        let across = ui.ctx().content_rect().width() - ui.spacing().window_margin.sum().x - 24.;
        ui.set_max_width(across);
        crate::kit::window_edge(ui, across);
    }
    egui::ScrollArea::new([phone, true]).id_salt("sam-window-body").max_height(room).show(ui, body).inner
}
pub fn field(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(egui::RichText::new(told(label)).small().color(SECONDARY));
    // A field with no value shows a dash, not an empty gap.
    if value.trim().is_empty() { ui.weak("\u{2013}"); } else { ui.label(value); }
    ui.end_row();
}
/// Familiar labels for known values; retain unfamiliar stored values verbatim.
pub fn display_value(value: &str) -> String {
    // The standard wording for every enumeration it shows (activity, duration and % complete types, constraints;
    if let Some(label) = crate::compat_fields::compat_label(value) {
        return tr(label).into();
    }
    let known = match value {
        "task_dependent" => "Task Dependent",
        "resource_dependent" => "Resource Dependent",
        "level_of_effort" => "Level of Effort",
        "wbs_summary" => "WBS Summary",
        "physical" => "Physical",
        "units" => "Units",
        "start_milestone" => "Start Milestone",
        "finish_milestone" => "Finish Milestone",
        "not_started" => "Not Started",
        "in_progress" => "In Progress",
        "completed" => "Completed",
        "fixed_duration_and_units" => "Fixed Duration & Units",
        "fixed_units" => "Fixed Units",
        "fixed_duration" => "Fixed Duration and Units/Time",
        "fixed_units_per_time" => "Fixed Units/Time",
        "duration" => "Duration",
        "each_project" => "Each project",
        "smallest_of_start_and_finish" => "Smallest of Start Float and Finish Float",
        "predecessor" => "Predecessor Activity Calendar",
        _ => return value.into(),
    };
    tr(known).into()
}

/// A drop-down button's caption with the triangle that marks it as a menu.
pub fn drop_down(caption: &str) -> String {
    format!("{caption}  \u{25BC}")
}
