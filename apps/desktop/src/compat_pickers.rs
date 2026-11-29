//! 25.12-colour-picker-button.png, 25.12-font-picker-button-AaBbYyZz.png, 25.12-colour-picker-button-AaBbYyZz.png).
//!
//! - [`color_button`] / [`color_button_hex`]: a colour box that opens the Windows Color dialog the standard behaviour uses (Basic colors 6 x 8,
//!   Custom colors 2 x 8, Define Custom Colors >> with Hue, Sat, Lum and Red, Green, Blue, Add to Custom Colors, OK and
//!   Cancel). The standard behaviour opens it from Bars, Table Font and Row, Bar Chart Options and the Edit Font & Color box.
//! - [`font_button`]: The standard "AaBbYyZz" button, which opens the Windows Font dialog (Font, Font style, Size, Effects:
//!   Strikeout and Underline, Color, Sample, Script). A caller states what its text can carry ([`FontSupport`]); the
//!   dialog offers only that, so no choice does nothing (SAM draws its own Segoe UI face, so the Font list is SAM's).
//! - [`edit_font_and_color`]: The standard Edit Font & Color box (Font: the AaBbYyZz button; Color: the colour box).
//!
//! Each control keeps its open dialog in egui memory under its own id and draws it as a modal above the dialog it sits
//! in, so a caller only calls the control every frame. The look (fonts, colours, buttons) is SAM's.
use eframe::egui::{self, Color32, RichText, Stroke};
use std::fmt::Debug;
use std::hash::Hash;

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

// ------------------------------------------------------------------ Color dialog

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColorDialog {
    pub chosen: [u8; 3],
    pub define: bool,
    /// The custom colour slot the next Add to Custom Colors fills.
    pub next_custom: usize,
}

/// The session's 16 custom colours (Windows keeps them while the program runs).
fn custom_id() -> egui::Id {
    egui::Id::unique("compat-color-dialog-custom-colors")
}
pub(crate) fn custom_colors(ctx: &egui::Context) -> [[u8; 3]; 16] {
    ctx.data(|d| d.get_temp(custom_id())).unwrap_or([[0, 0, 0]; 16])
}

fn swatch(ui: &mut egui::Ui, color: [u8; 3], selected: bool, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22., 18.), egui::Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect.shrink(2.), 1., rgb(color));
    painter.rect_stroke(rect.shrink(2.), 1., Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
    if selected {
        painter.rect_stroke(rect, 2., Stroke::new(2., crate::theme::INK), egui::StrokeKind::Inside);
    }
    let name = name.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &name));
    response
}

/// The Color dialog's body. Returns Some(true) on OK, Some(false) on Cancel or Escape.
pub(crate) fn color_dialog_body(ui: &mut egui::Ui, state: &mut ColorDialog) -> Option<bool> {
    let ctx = ui.ctx().clone();
    let mut custom = custom_colors(&ctx);
    crate::theme::heading(ui, "Color");
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.label("Basic colors:");
            egui::Grid::new("compat-basic-colors").spacing([2., 2.]).show(ui, |ui| {
                for (i, c) in BASIC_COLORS.iter().enumerate() {
                    if swatch(ui, *c, state.chosen == *c, &format!("Basic color {}", hex(*c))).clicked() {
                        state.chosen = *c;
                    }
                    if i % 8 == 7 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(crate::layout::SP_SM);
            ui.label("Custom colors:");
            egui::Grid::new("compat-custom-colors").spacing([2., 2.]).show(ui, |ui| {
                for (i, c) in custom.iter().enumerate() {
                    if swatch(ui, *c, state.chosen == *c && state.next_custom == i, &format!("Custom color {}", i + 1)).clicked() {
                        state.chosen = *c;
                        state.next_custom = i;
                    }
                    if i % 8 == 7 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(crate::layout::SP_SM);
            if ui.add_enabled(!state.define, crate::kit::cmd("Define Custom Colors >>")).clicked() {
                state.define = true;
            }
        });
        if state.define {
            ui.add_space(crate::layout::SP_MD);
            ui.vertical(|ui| {
                spectrum(ui, &mut state.chosen);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(64., 40.), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 1., rgb(state.chosen));
                    ui.painter().rect_stroke(rect, 1., Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
                    ui.label("Color|Solid");
                });
                let (mut h, mut s, mut l) = to_hsl(state.chosen);
                let [mut r, mut g, mut b] = state.chosen;
                crate::layout::table_grid("compat-color-numbers").num_columns(4).show(ui, |ui| {
                    let mut hsl_changed = false;
                    let mut rgb_changed = false;
                    let number = |ui: &mut egui::Ui, label: &str, value: &mut u16, max: u16| {
                        let caption = ui.label(label);
                        ui.add(egui::DragValue::new(value).range(0..=max)).labelled_by(caption.id).changed()
                    };
                    hsl_changed |= number(ui, "Hue:", &mut h, 239);
                    let mut r16 = u16::from(r);
                    rgb_changed |= number(ui, "Red:", &mut r16, 255);
                    ui.end_row();
                    hsl_changed |= number(ui, "Sat:", &mut s, 240);
                    let mut g16 = u16::from(g);
                    rgb_changed |= number(ui, "Green:", &mut g16, 255);
                    ui.end_row();
                    hsl_changed |= number(ui, "Lum:", &mut l, 240);
                    let mut b16 = u16::from(b);
                    rgb_changed |= number(ui, "Blue:", &mut b16, 255);
                    ui.end_row();
                    if rgb_changed {
                        (r, g, b) = (r16 as u8, g16 as u8, b16 as u8);
                        state.chosen = [r, g, b];
                    } else if hsl_changed {
                        state.chosen = from_hsl(h, s, l);
                    }
                });
                if ui.add(crate::kit::cmd("Add to Custom Colors")).clicked() {
                    custom[state.next_custom] = state.chosen;
                    state.next_custom = (state.next_custom + 1) % custom.len();
                    ctx.data_mut(|d| d.insert_temp(custom_id(), custom));
                }
            });
        }
    });
    let (ok, cancel) = crate::dialogs::footer(ui, "OK");
    if ok {
        Some(true)
    } else if cancel {
        Some(false)
    } else {
        None
    }
}

/// Windows' hue and saturation field at the current luminosity, and the luminosity bar beside it.
fn spectrum(ui: &mut egui::Ui, chosen: &mut [u8; 3]) {
    let (h, s, l) = to_hsl(*chosen);
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(160., 120.), egui::Sense::click_and_drag());
        let mut mesh = egui::Mesh::default();
        let (cols, rows) = (24usize, 8usize);
        for row in 0..rows {
            for col in 0..cols {
                let cell = egui::Rect::from_min_size(
                    rect.min + egui::vec2(col as f32 * rect.width() / cols as f32, row as f32 * rect.height() / rows as f32),
                    egui::vec2(rect.width() / cols as f32 + 0.5, rect.height() / rows as f32 + 0.5),
);
                let hue = (col * 240 / cols) as u16;
                let sat = (240 - row * 240 / rows) as u16;
                mesh.add_colored_rect(cell, rgb(from_hsl(hue, sat, 120)));
            }
        }
        ui.painter().add(egui::Shape::mesh(mesh));
        let at = rect.min + egui::vec2(f32::from(h) / 240. * rect.width(), (1. - f32::from(s) / 240.) * rect.height());
        ui.painter().circle_stroke(at, 4., Stroke::new(1.5, crate::theme::INK));
        if let Some(p) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged()) {
            let hue = ((p.x - rect.left()) / rect.width() * 240.).clamp(0., 239.) as u16;
            let sat = ((1. - (p.y - rect.top()) / rect.height()) * 240.).clamp(0., 240.) as u16;
            *chosen = from_hsl(hue, sat, if l == 0 || l == 240 { 120 } else { l });
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Slider, true, "Hue and saturation"));
        let (bar, response) = ui.allocate_exact_size(egui::vec2(14., 120.), egui::Sense::click_and_drag());
        let steps = 24;
        for i in 0..steps {
            let lum = (240 - i * 240 / steps) as u16;
            let cell = egui::Rect::from_min_size(bar.min + egui::vec2(0., i as f32 * bar.height() / steps as f32), egui::vec2(bar.width(), bar.height() / steps as f32 + 0.5));
            ui.painter().rect_filled(cell, 0., rgb(from_hsl(h, s, lum)));
        }
        let y = bar.top() + (1. - f32::from(l) / 240.) * bar.height();
        ui.painter().line_segment([egui::pos2(bar.right() + 1., y), egui::pos2(bar.right() + 6., y)], Stroke::new(2., crate::theme::INK));
        if let Some(p) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged()) {
            let lum = ((1. - (p.y - bar.top()) / bar.height()) * 240.).clamp(0., 240.) as u16;
            *chosen = from_hsl(h, s, lum);
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Slider, true, "Luminosity"));
    });
}

fn dialog_id(ui: &egui::Ui, salt: impl Hash + Debug) -> egui::Id {
    ui.scope_id().with(("compat-picker", salt))
}

/// Shows the modal over everything when `id` has an open dialog; returns its result once.
fn modal<T: Clone + Send + Sync + 'static>(
    ctx: &egui::Context,
    id: egui::Id,
    body: impl FnOnce(&mut egui::Ui, &mut T) -> Option<bool>,
) -> Option<(bool, T)> {
    let mut state: T = ctx.data(|d| d.get_temp(id))?;
    let shown = crate::theme::Modal::new(id.with("modal")).show(ctx, |ui| {
        ui.set_min_width(300.);
        body(ui, &mut state)
    });
    let escape = shown.should_close();
    let result = shown.inner.or(escape.then_some(false));
    match result {
        Some(ok) => {
            ctx.data_mut(|d| d.remove::<T>(id));
            Some((ok, state))
        }
        None => {
            ctx.data_mut(|d| d.insert_temp(id, state));
            None
        }
    }
}

/// A colour box that opens the Color dialog. `name` is its accessible name ("Color", "Data date line color").
/// Returns the box's response, marked changed when OK set a new colour.
pub fn color_button(ui: &mut egui::Ui, salt: impl Hash + Debug, name: &str, color: &mut [u8; 3]) -> egui::Response {
    let id = dialog_id(ui, salt);
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(57., 21.), egui::Sense::click());
    let painter = ui.painter();
    let enabled = ui.is_enabled();
    painter.rect_filled(rect, 2., if enabled { crate::theme::CANVAS } else { crate::theme::PANEL });
    painter.rect_stroke(rect, 2., Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
    painter.rect_filled(rect.shrink(4.), 1., if enabled { rgb(*color) } else { rgb(*color).gamma_multiply(0.4) });
    // A white or near-white colour reads as an empty box: outline the swatch and say its value on hover.
    painter.rect_stroke(rect.shrink(4.), 1., Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
    response = response.on_hover_text(format!("{name}: {}", hex(*color)));
    let label = name.to_owned();
    let value = hex(*color);
    response.widget_info(move || {
        let mut info = egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, &label);
        info.current_text_value = Some(value.clone());
        info
    });
    if response.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, ColorDialog { chosen: *color, define: false, next_custom: 0 }));
    }
    if let Some((true, state)) = modal::<ColorDialog>(ui.ctx(), id, color_dialog_body) {
        if state.chosen != *color {
            *color = state.chosen;
            response.mark_changed();
        }
    }
    response
}

/// [`color_button`] for a "#RRGGBB" colour as layouts store them; text that is not a colour shows as black until
/// OK sets one.
pub fn color_button_hex(ui: &mut egui::Ui, salt: impl Hash + Debug, name: &str, color: &mut String) -> egui::Response {
    let mut c = parse_hex(color).unwrap_or([0, 0, 0]);
    let response = color_button(ui, salt, name, &mut c);
    if response.changed() {
        *color = hex(c);
    }
    response
}

// ------------------------------------------------------------------ Font dialog

/// A font choice as the Font dialog edits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontChoice {
    pub family: String,
    pub size: u8,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
    pub color: [u8; 3],
}
impl Default for FontChoice {
    fn default() -> Self {
        Self { family: SAM_FACE.into(), size: 9, bold: false, italic: false, underline: false, strikeout: false, color: [0, 0, 0] }
    }
}
impl FontChoice {
    /// The standard Font style words.
    pub fn style(&self) -> &'static str {
        match (self.bold, self.italic) {
            (false, false) => "Regular",
            (false, true) => "Italic",
            (true, false) => "Bold",
            (true, true) => "Bold Italic",
        }
    }
    /// The sample text in this font, as SAM draws it.
    pub fn sample(&self, text: &str) -> RichText {
        let mut t = RichText::new(text).size(crate::theme::snap(f32::from(self.size)));
        if self.bold {
            t = t.font(crate::theme::semibold(f32::from(self.size)));
        }
        if self.italic {
            t = t.italics();
        }
        if self.underline {
            t = t.underline();
        }
        if self.strikeout {
            t = t.strikethrough();
        }
        t.color(rgb(self.color))
    }
    /// The sample in this font's own face when SAM can draw it.
    pub fn sample_in(&self, ctx: &egui::Context, text: &str) -> RichText {
        if crate::font_faces::is_sam_face(Some(&self.family)) {
            return self.sample(text);
        }
        let mut t = RichText::new(text).font(crate::font_faces::font_id(ctx, Some(&self.family), f32::from(self.size), self.bold));
        if self.italic {
            t = t.italics();
        }
        if self.underline {
            t = t.underline();
        }
        if self.strikeout {
            t = t.strikethrough();
        }
        t.color(rgb(self.color))
    }
}

/// What the caller's text carries: the dialog offers only these (sizes within `sizes`, the style, effects and colour
/// only when true).
#[derive(Clone, Copy, Debug)]
pub struct FontSupport {
    pub sizes: (u8, u8),
    pub bold: bool,
    pub italic: bool,
    pub effects: bool,
    pub color: bool,
    /// The caller draws other faces (font_faces.rs): the Font list offers every face this machine has.
    pub faces: bool,
}

#[derive(Clone, Debug)]
struct FontDialog {
    choice: FontChoice,
    size_text: String,
    support: (u8, u8, bool, bool, bool, bool),
    faces: bool,
}

fn font_dialog_body(ui: &mut egui::Ui, state: &mut FontDialog) -> Option<bool> {
    let (lo, hi, bold, italic, effects, color) = state.support;
    crate::theme::heading(ui, "Font");
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            let caption = ui.label("Font:");
            ui.add_enabled(false, egui::TextEdit::singleline(&mut state.choice.family).desired_width(crate::layout::W_MEDIUM)).labelled_by(caption.id);
            egui::Frame::NONE.stroke(Stroke::new(1., crate::theme::BORDER)).show(ui, |ui| {
                ui.set_min_size(egui::vec2(150., 90.));
                if state.faces {
                    egui::ScrollArea::vertical().id_salt("compat-font-faces").max_height(110.).show(ui, |ui| {
                        for face in crate::font_faces::faces() {
                            ui.selectable_value(&mut state.choice.family, face.clone(), face.as_str());
                        }
                    });
                } else {
                    ui.selectable_value(&mut state.choice.family, SAM_FACE.to_owned(), SAM_FACE);
                }
            });
        });
        ui.vertical(|ui| {
            ui.label("Font style:");
            let mut style = state.choice.style().to_owned();
            ui.add_enabled(false, egui::TextEdit::singleline(&mut style).desired_width(crate::layout::W_SHORT)).accessible_name("Font style");
            egui::Frame::NONE.stroke(Stroke::new(1., crate::theme::BORDER)).show(ui, |ui| {
                ui.set_min_size(egui::vec2(110., 90.));
                for (word, b, i) in [("Regular", false, false), ("Italic", false, true), ("Bold", true, false), ("Bold Italic", true, true)] {
                    let offered = (!b || bold) && (!i || italic);
                    let selected = state.choice.bold == b && state.choice.italic == i;
                    if ui.add_enabled(offered, egui::Button::selectable(selected, word)).clicked() {
                        state.choice.bold = b;
                        state.choice.italic = i;
                    }
                }
            });
        });
        ui.vertical(|ui| {
            let caption = ui.label("Size:");
            let typed = ui.add(egui::TextEdit::singleline(&mut state.size_text).desired_width(50.)).labelled_by(caption.id);
            if typed.changed()
                && let Ok(n) = state.size_text.trim().parse::<u8>()
                && (lo..=hi).contains(&n)
            {
                state.choice.size = n;
            }
            egui::ScrollArea::vertical().id_salt("compat-font-sizes").max_height(120.).show(ui, |ui| {
                ui.set_min_width(50.);
                for n in FONT_SIZES.into_iter().filter(|n| (lo..=hi).contains(n)) {
                    if ui.add(egui::Button::selectable(state.choice.size == n, n.to_string())).clicked() {
                        state.choice.size = n;
                        state.size_text = n.to_string();
                    }
                }
            });
        });
    });
    ui.add_space(crate::layout::SP_SM);
    ui.horizontal_top(|ui| {
        crate::layout::group(ui, |ui| {
            ui.vertical(|ui| {
                ui.label("Effects");
                ui.add_enabled(effects, egui::Checkbox::new(&mut state.choice.strikeout, "Strikeout"));
                ui.add_enabled(effects, egui::Checkbox::new(&mut state.choice.underline, "Underline"));
                let caption = ui.label("Color:");
                let shown = FONT_COLORS.iter().find(|(_, c)| *c == state.choice.color).map_or("Custom", |(n, _)| n);
                ui.add_enabled_ui(color, |ui| {
                    egui::ComboBox::from_id_salt("compat-font-color").selected_text(shown).show_ui(ui, |ui| {
                        for (name, c) in FONT_COLORS {
                            ui.selectable_value(&mut state.choice.color, c, name);
                        }
                    }).response.labelled_by(caption.id);
                });
            });
        });
        ui.vertical(|ui| {
            crate::layout::group(ui, |ui| {
                ui.set_min_size(egui::vec2(170., 60.));
                ui.vertical_centered(|ui| {
                    ui.label("Sample");
                    ui.label(state.choice.sample_in(ui.ctx(), SAMPLE));
                });
            });
            let caption = ui.label("Script:");
            egui::ComboBox::from_id_salt("compat-font-script").selected_text("Western").show_ui(ui, |ui| {
                let _ = ui.selectable_label(true, "Western");
            }).response.labelled_by(caption.id);
        });
    });
    let (ok, cancel) = crate::dialogs::footer(ui, "OK");
    if ok {
        Some(true)
    } else if cancel {
        Some(false)
    } else {
        None
    }
}

/// The standard "AaBbYyZz" button: the sample in the current font; a click opens the Font dialog with what `support` allows.
pub fn font_button(ui: &mut egui::Ui, salt: impl Hash + Debug, name: &str, choice: &mut FontChoice, support: FontSupport) -> egui::Response {
    let id = dialog_id(ui, salt);
    // The standard button is named by its sample, AaBbYyZz; `name` is its hint.
    let mut response = ui.add(egui::Button::new(choice.sample_in(ui.ctx(), SAMPLE)).min_size(egui::vec2(80., 25.))).on_hover_text(name);
    if response.clicked() {
        let state = FontDialog {
            choice: choice.clone(),
            size_text: choice.size.to_string(),
            support: (support.sizes.0, support.sizes.1, support.bold, support.italic, support.effects, support.color),
            faces: support.faces,
        };
        ui.ctx().data_mut(|d| d.insert_temp(id, state));
    }
    if let Some((true, state)) = modal::<FontDialog>(ui.ctx(), id, font_dialog_body) {
        if state.choice != *choice {
            *choice = state.choice;
            response.mark_changed();
        }
    }
    response
}

/// The standard Edit Font & Color box: "Font" (the AaBbYyZz button) and "Color" (the colour box). Returns true when either
/// changed.
pub fn edit_font_and_color(ui: &mut egui::Ui, salt: impl Hash + Debug + Copy, choice: &mut FontChoice, support: FontSupport) -> bool {
    let mut changed = false;
    crate::layout::form_grid(("compat-edit-font-color", salt)).num_columns(2).show(ui, |ui| {
        ui.label("Font");
        changed |= font_button(ui, (salt, "font"), "Font", choice, FontSupport { color: false, ..support }).changed();
        ui.end_row();
        ui.label("Color");
        changed |= color_button(ui, (salt, "color"), "Color", &mut choice.color).changed();
        ui.end_row();
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_reads_and_writes_layout_colours() {
        assert_eq!(parse_hex("#3073B8"), Some([0x30, 0x73, 0xB8]));
        assert_eq!(parse_hex(" #3073b8 "), Some([0x30, 0x73, 0xB8]));
        assert_eq!(parse_hex("3073B8"), None);
        assert_eq!(parse_hex("#30738"), None);
        assert_eq!(hex([0x30, 0x73, 0xB8]), "#3073B8");
    }

    #[test]
    fn windows_hue_sat_lum_round_trip_the_basic_colours() {
        assert_eq!(to_hsl([255, 0, 0]), (0, 240, 120));
        assert_eq!(to_hsl([0, 0, 255]), (160, 240, 120));
        assert_eq!(to_hsl([255, 255, 255]), (160, 0, 240));
        assert_eq!(from_hsl(80, 240, 120), [0, 255, 0]);
        for c in BASIC_COLORS {
            let (h, s, l) = to_hsl(c);
            let back = from_hsl(h, s, l);
            for k in 0..3 {
                assert!((i16::from(back[k]) - i16::from(c[k])).abs() <= 2, "{c:?} -> {:?} -> {back:?}", (h, s, l));
            }
        }
    }

    #[test]
    fn the_grids_and_lists_are_windows_own() {
        assert_eq!(BASIC_COLORS.len(), 48);
        assert_eq!(BASIC_COLORS[8], [255, 0, 0], "row 2 starts with red");
        assert_eq!(BASIC_COLORS[47], [255, 255, 255], "white is last");
        assert_eq!(FONT_COLORS.len(), 16);
        assert_eq!(FONT_SIZES.first(), Some(&8));
        assert_eq!(FONT_SIZES.last(), Some(&72));
        let mut f = FontChoice { bold: true, italic: true, ..FontChoice::default() };
        assert_eq!(f.style(), "Bold Italic");
        f.bold = false;
        assert_eq!(f.style(), "Italic");
    }
}
