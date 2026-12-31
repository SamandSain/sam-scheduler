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
use crate::lang::{told, tr, word};
use eframe::egui::{self, Color32, RichText, Stroke};
use std::fmt::Debug;
use std::hash::Hash;
pub use sam_ui_kit::compat_pickers::*;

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
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            ui.label(tr("Basic colors:"));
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
            ui.label(tr("Custom colors:"));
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
                crate::kit::row(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(64., 40.), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 1., rgb(state.chosen));
                    ui.painter().rect_stroke(rect, 1., Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
                    ui.label(tr("Color|Solid"));
                });
                let (mut h, mut s, mut l) = to_hsl(state.chosen);
                let [mut r, mut g, mut b] = state.chosen;
                crate::layout::table_grid("compat-color-numbers").num_columns(4).show(ui, |ui| {
                    let mut hsl_changed = false;
                    let mut rgb_changed = false;
                    let number = |ui: &mut egui::Ui, label: &str, value: &mut u16, max: u16| {
                        let caption = ui.label(told(label));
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
    crate::kit::row(ui, |ui| {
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
        response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Slider, true, tr("Hue and saturation")));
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
        response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Slider, true, tr("Luminosity")));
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
        crate::kit::set_min_width(ui, 300.);
        body(ui, &mut state)
    });
    let escape = crate::kit::dismissed(&shown);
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
        let mut info = egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, told(&label));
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
        let mut t = RichText::new(told(text)).size(crate::theme::snap(f32::from(self.size)));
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
        let mut t = RichText::new(told(text)).font(crate::font_faces::font_id(ctx, Some(&self.family), f32::from(self.size), self.bold));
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
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            let caption = ui.label(tr("Font:"));
            ui.add_enabled(false, egui::TextEdit::singleline(&mut state.choice.family).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id);
            egui::Frame::NONE.stroke(Stroke::new(1., crate::theme::BORDER)).show(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(150., 90.));
                if state.faces {
                    egui::ScrollArea::vertical().id_salt("compat-font-faces").max_height(110.).show(ui, |ui| {
                        for face in crate::font_faces::faces() {
                            ui.selectable_value(&mut state.choice.family, face.clone(), face.as_str());
                        }
                    });
                } else {
                    ui.selectable_value(&mut state.choice.family, SAM_FACE.to_owned(), told(SAM_FACE));
                }
            });
        });
        ui.vertical(|ui| {
            ui.label(tr("Font style:"));
            let mut style = state.choice.style().to_owned();
            ui.add_enabled(false, egui::TextEdit::singleline(&mut style).desired_width(crate::layout::W_SHORT)).accessible_name(tr("Font style"));
            egui::Frame::NONE.stroke(Stroke::new(1., crate::theme::BORDER)).show(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(110., 90.));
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
            let caption = ui.label(tr("Size:"));
            let typed = ui.add(egui::TextEdit::singleline(&mut state.size_text).desired_width(50.)).labelled_by(caption.id);
            if typed.changed()
                && let Ok(n) = state.size_text.trim().parse::<u8>()
                && (lo..=hi).contains(&n)
            {
                state.choice.size = n;
            }
            egui::ScrollArea::vertical().id_salt("compat-font-sizes").max_height(120.).show(ui, |ui| {
                crate::kit::set_min_width(ui, 50.);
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
    crate::kit::beside(ui, |ui| {
        crate::layout::group(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(tr("Effects"));
                ui.add_enabled(effects, egui::Checkbox::new(&mut state.choice.strikeout, tr("Strikeout")));
                ui.add_enabled(effects, egui::Checkbox::new(&mut state.choice.underline, tr("Underline")));
                let caption = ui.label(tr("Color:"));
                let shown = FONT_COLORS.iter().find(|(_, c)| *c == state.choice.color).map_or("Custom", |(n, _)| n);
                ui.add_enabled_ui(color, |ui| {
                    egui::ComboBox::from_id_salt("compat-font-color").selected_text(word(shown)).show_ui(ui, |ui| {
                        for (name, c) in FONT_COLORS {
                            ui.selectable_value(&mut state.choice.color, c, word(name));
                        }
                    }).response.labelled_by(caption.id);
                });
            });
        });
        ui.vertical(|ui| {
            crate::layout::group(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(170., 60.));
                ui.vertical_centered(|ui| {
                    ui.label(tr("Sample"));
                    ui.label(state.choice.sample_in(ui.ctx(), SAMPLE));
                });
            });
            let caption = ui.label(tr("Script:"));
            egui::ComboBox::from_id_salt("compat-font-script").selected_text(tr("Western")).show_ui(ui, |ui| {
                let _ = ui.selectable_label(true, tr("Western"));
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
        ui.label(tr("Font"));
        changed |= font_button(ui, (salt, "font"), "Font", choice, FontSupport { color: false, ..support }).changed();
        ui.end_row();
        ui.label(tr("Color"));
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
