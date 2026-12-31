//! we click stuff and what shows up... are you gonna solve this everywhere and make sure nothing is missing"). One set of
//! pieces for the way a window is organised, so every window can follow the same pattern. The Filters window is the first
//! on it (filters_window.rs); the click map lists the windows still to move.
//!
//! The pieces:
//!   * `Btn` and `command_column`: the right-hand column of commands, one fixed width, each button an icon and a caption,
//!     in the reference's order and grouping (OK, Cancel, Apply | New, Delete, Copy, Paste | Modify | Make Global |
//!     Copy As Layout | Help); the default button marked, a disabled one drawn disabled with its reason on hover;
//!   * `list_frame`, `header_row`, `group_row`, `leaf_row`, `select_box`: a list or tree grid with group header rows
//!     (expand / collapse), an icon per row, a Select check box column, sortable column headings with a sort arrow
//!     and row-wide selection;
//!   * `option_group`, `radio_group`, `check_group`: a framed group with a caption, for the options under a list;
//!   * `Mn` and the `mn_` helpers: keyboard mnemonics, an underlined access letter in a caption written with `&` ("&Apply"),
//!     Alt+letter in a window; `assign` picks the letters of a menu's items (menus.rs, app.rs).
//! Everything is drawn from theme tokens (theme.rs) and spacing (layout.rs), never a colour or size of its own, so the look can
//! still change in one place.
#![allow(dead_code)]
use crate::lang::{told, tr, trs};
use eframe::egui::{self, Color32, Stroke};

use crate::icons::{self, IconId};
use crate::layout::{SP_LG, SP_SM, SP_XL, SP_XS};
use crate::theme;

/// The width of the command column's buttons and their height (the reference's 108 by 25 points at 100%).
pub const COLUMN_W: f32 = 120.;
pub const BUTTON_H: f32 = 25.;
const ICON: f32 = 16.;

// ------------------------------------------------------------------------------------------------ mnemonics

/// A caption with its access letter: "&Apply" is "Apply" with the A underlined; "&&" is a literal ampersand.
#[derive(Clone, Debug, PartialEq)]
pub struct Mn {
    pub text: String,
    /// The character index of the access letter in `text`.
    pub at: Option<usize>,
}

/// Persian and Arabic: the letters of a word are joined, so none of them can stand apart with a line under it. Such a caption has no
/// access letter, as in Chinese and Japanese.
fn is_joined(caption: &str) -> bool {
    caption.chars().any(|c| ('\u{0620}'..='\u{06FF}').contains(&c))
}

impl Mn {
    pub fn parse(caption: &str) -> Mn {
        let mut text = String::new();
        let mut at = None;
        let mut chars = caption.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '&' {
                text.push(c);
                continue;
            }
            match chars.peek() {
                Some('&') => {
                    text.push('&');
                    chars.next();
                }
                Some(_) => {
                    if at.is_none() {
                        at = Some(text.chars().count());
                    }
                }
                None => {}
            }
        }
        Mn { text, at }
    }

    /// The access letter, if the caption has one.
    pub fn letter(&self) -> Option<char> {
        self.at.filter(|_| !is_joined(&self.text)).and_then(|i| self.text.chars().nth(i))
    }

    /// The key that presses it (Alt+letter in a window, the bare letter in an open menu).
    pub fn key(&self) -> Option<egui::Key> {
        egui::Key::from_name(&self.letter()?.to_ascii_uppercase().to_string())
    }

    /// The caption as text with the access letter underlined, in `color` (the underline follows it).
    pub fn job(&self, font: egui::FontId, color: Color32) -> egui::text::LayoutJob {
        let mut job = egui::text::LayoutJob::default();
        let plain = |underline: bool| egui::text::TextFormat {
            font_id: font.clone(),
            color,
            underline: if underline { Stroke::new(1., color) } else { Stroke::NONE },
..Default::default()
        };
        match self.at.filter(|_| !is_joined(&self.text)) {
            Some(at) => {
                let before: String = self.text.chars().take(at).collect();
                let letter: String = self.text.chars().skip(at).take(1).collect();
                let after: String = self.text.chars().skip(at + 1).collect();
                job.append(&before, 0., plain(false));
                job.append(&letter, 0., plain(true));
                job.append(&after, 0., plain(false));
            }
            None => job.append(&self.text, 0., plain(false)),
        }
        job
    }

    /// The caption as widget text in the ui's own text colour (grey when the ui is disabled).
    pub fn widget_text(&self, ui: &egui::Ui) -> egui::WidgetText {
        let color = if ui.is_enabled() { ui.visuals().text_color() } else { theme::DISABLED_TEXT };
        egui::WidgetText::from(self.job(theme::font(theme::BODY), color))
    }
}

/// Alt+letter pressed for this caption, while this window is the one in front (a dialog is modal, so only its own controls
/// answer; an open menu keeps its own keys). Consumes the key.
pub fn alt_pressed(ui: &egui::Ui, mn: &Mn) -> bool {
    let Some(key) = mn.key() else { return false };
    let ctx = ui.ctx();
    if ctx.memory(|m| m.top_modal_layer()).is_some_and(|layer| layer != ui.layer_id()) || egui::Popup::is_any_open(ctx) {
        return false;
    }
    ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key))
}

/// A check box with an access letter: Alt+letter toggles it.
pub fn mn_checkbox(ui: &mut egui::Ui, value: &mut bool, caption: &str) -> egui::Response {
    let mn = Mn::parse(tr(caption));
    let mut response = ui.checkbox(value, mn.widget_text(ui));
    if alt_pressed(ui, &mn) {
        *value = !*value;
        response.mark_changed();
    }
    response
}

/// A radio button with an access letter: Alt+letter picks it.
pub fn mn_radio<T: PartialEq + Clone>(ui: &mut egui::Ui, value: &mut T, this: T, caption: &str) -> egui::Response {
    let mn = Mn::parse(tr(caption));
    let mut response = ui.radio_value(value, this.clone(), mn.widget_text(ui));
    if alt_pressed(ui, &mn) && *value != this {
        *value = this;
        response.mark_changed();
    }
    response
}

/// A label with an access letter that belongs to the field `add` draws beside it: Alt+letter moves focus to the field.
pub fn mn_labelled<R>(ui: &mut egui::Ui, caption: &str, add: impl FnOnce(&mut egui::Ui) -> egui::Response) -> egui::Response {
    let mn = Mn::parse(tr(caption));
    let label = ui.label(mn.widget_text(ui));
    let response = add(ui).labelled_by(label.id);
    if alt_pressed(ui, &mn) {
        response.request_focus();
    }
    response
}

/// The access letters of a menu's items: one per caption, the first letter of the first word that no earlier item uses (then
/// of a later word, then any letter), as Windows menus do. A caption that carries its own `&` keeps that letter. `None` for
/// a caption with no free letter. The index is a character position in the caption with its `&` marks removed.
pub fn assign(captions: &[&str]) -> Vec<Option<usize>> {
    let mut taken: Vec<char> = Vec::new();
    let mut out: Vec<Option<usize>> = vec![None; captions.len()];
    for (i, caption) in captions.iter().enumerate() {
        let mn = Mn::parse(caption);
        if let (Some(at), Some(c)) = (mn.at, mn.letter()) {
            taken.push(c.to_ascii_lowercase());
            out[i] = Some(at);
        }
    }
    for (i, caption) in captions.iter().enumerate() {
        if out[i].is_some() || is_joined(caption) {
            continue;
        }
        let text: Vec<char> = Mn::parse(caption).text.chars().collect();
        let word_starts = text.iter().enumerate().filter(|(n, c)| c.is_alphanumeric() && (*n == 0 || !text[n - 1].is_alphanumeric())).map(|(n, _)| n);
        let any = text.iter().enumerate().filter(|(_, c)| c.is_alphanumeric()).map(|(n, _)| n);
        let pick = word_starts.chain(any).find(|&n| !taken.contains(&text[n].to_ascii_lowercase()));
        if let Some(n) = pick {
            taken.push(text[n].to_ascii_lowercase());
            out[i] = Some(n);
        }
    }
    out
}

/// A caption with the letter `at` chosen for it underlined (what `assign` returned), as widget text in `color`.
pub fn caption_text(caption: &str, at: Option<usize>, color: Color32) -> egui::WidgetText {
    let mn = Mn { text: Mn::parse(caption).text, at };
    egui::WidgetText::from(mn.job(theme::font(theme::BODY), color))
}

// ------------------------------------------------------------------------------------------------ command column

/// One button of the command column.
#[derive(Clone, Copy)]
pub struct Btn<'a> {
    /// The caption, with `&` before its access letter.
    pub caption: &'a str,
    pub icon: Option<IconId>,
    /// The window's default button (Enter presses it): drawn in the main-button colours.
    pub default: bool,
    pub enabled: bool,
    /// Why the button is disabled: shown when the pointer rests on it.
    pub why: &'a str,
    /// What the button does, shown when the pointer rests on it while it is enabled.
    pub hint: &'a str,
}

impl<'a> Btn<'a> {
    /// A command with its standard icon (`icon_for`), live, not the default.
    pub fn new(caption: &'a str) -> Self {
        Btn { caption, icon: icon_for(caption), default: false, enabled: true, why: "", hint: "" }
    }
    pub fn icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn default(mut self) -> Self {
        self.default = true;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn why(mut self, why: &'a str) -> Self {
        self.why = why;
        self
    }
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }
}

/// One command button at the column's width: the icon at the left, the caption centred in the rest.
pub fn button(ui: &mut egui::Ui, b: Btn) -> egui::Response {
    button_at(ui, b, egui::vec2(COLUMN_W, BUTTON_H))
}

/// As [`button`], at least `width` wide (a command column's one width).
fn button_at(ui: &mut egui::Ui, b: Btn, size: egui::Vec2) -> egui::Response {
    let mn = Mn::parse(tr(b.caption));
    let color = if !b.enabled {
        theme::DISABLED_TEXT
    } else if b.default {
        theme::CANVAS
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    let text = egui::WidgetText::from(mn.job(if b.default { theme::semibold(theme::BODY) } else { theme::font(theme::BODY) }, color));
    let icon = match b.icon {
        Some(icon) => icons::atom(icon, ICON),
        None => icons::blank(ICON),
    };
    // A caption never wraps inside its button ("Modify..." broke onto two lines at the column's width).
    let mut button = egui::Button::new((icon, egui::Atom::grow(), text, egui::Atom::grow())).wrap_mode(egui::TextWrapMode::Extend).min_size(size);
    // The default button is SAM blue while it can be pressed; disabled it is drawn plain, as every disabled button.
    if b.default && b.enabled {
        button = button.fill(theme::BLUE);
    }
    let mut response = ui.add_enabled(b.enabled, button);
    if !b.enabled && !b.why.is_empty() {
        response = response.on_disabled_hover_text(told(b.why));
    } else if b.enabled && !b.hint.is_empty() {
        response = response.on_hover_text(told(b.hint));
    }
    if b.enabled && alt_pressed(ui, &mn) {
        response.mark_changed();
        // A key press answers as a click: callers read `clicked`, so report it through the same flag.
        return keyed_click(ui, response);
    }
    response
}

/// The response of a button pressed from the keyboard: egui has no way to fake a click on an existing response, so the
/// press is recorded for `pressed` and the response is the one drawn; `Column::button` reads both.
fn keyed_click(ui: &egui::Ui, response: egui::Response) -> egui::Response {
    ui.ctx().data_mut(|d| d.insert_temp(response.id.with("kit-key"), ui.ctx().cumulative_pass_nr()));
    response
}

/// True when the button was clicked or its access key pressed.
pub fn pressed(ui: &egui::Ui, response: &egui::Response) -> bool {
    response.clicked() || ui.ctx().data(|d| d.get_temp::<u64>(response.id.with("kit-key"))).is_some_and(|pass| pass == ui.ctx().cumulative_pass_nr())
}

/// The box a window starts in: as soon as it is shown it takes the typing, with its text chosen so that typing replaces it.
/// Without it a person types a name, presses Enter and nothing has happened (24 Dec, a first-time user's walk).
pub fn first_field(ui: &egui::Ui, field: &egui::Response) {
    // A window's first picture only measures it, with every box disabled: the box is not shown until it can be typed in.
    if !field.enabled() { return; }
    let (ctx, key, pass) = (ui.ctx(), field.id.with("kit-first-field"), ui.ctx().cumulative_pass_nr());
    let before = ctx.data_mut(|d| { let before = d.get_temp::<u64>(key); d.insert_temp(key, pass); before });
    if before.is_some_and(|before| pass <= before + 2) || ctx.memory(|m| m.focused().is_some()) {
        return;
    }
    field.request_focus();
    if let Some(mut state) = egui::TextEdit::load_state(ctx, field.id) {
        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(usize::MAX));
        state.cursor.set_char_range(Some(all));
        state.store(ctx, field.id);
    }
}

/// Where the pointer is, for what a part of the window shows by itself under it (the link handles beside a bar, the wheel
/// over the chart): None while another window stands over that place or a dialog is open. The raw position from the input
/// knows neither, and the bars behind an open dialog reacted to the pointer (0.5.4's trial on a clean Windows).
pub fn pointer_here(ui: &egui::Ui) -> Option<egui::Pos2> {
    let at = ui.input(|i| i.pointer.hover_pos())?;
    let mine = ui.is_enabled() && ui.memory(|m| m.allows_interaction(ui.layer_id())) && ui.ctx().layer_id_at(at).is_none_or(|layer| layer == ui.layer_id());
    mine.then_some(at)
}

/// True when a window is to close: Esc on the topmost one, or a close asked for inside it. A click beside the window does
/// nothing, as in every Windows program: egui's own rule closed it and lost what was typed (24 Dec, a first-time user's walk).
pub fn dismissed<T>(window: &egui::ModalResponse<T>) -> bool {
    if window.backdrop_response.clicked() { window.response.should_close() } else { window.should_close() }
}

/// On a phone a window's commands stand in a bar at the foot of the screen, under the thumb. Beside the controls there is no room for them:
/// the window scrolled sideways, and "Sign In" was out of sight (30 Dec 2026). Which windows are on a phone is said once, by the app.
pub fn set_small(ctx: &egui::Context, on: bool) { ctx.data_mut(|d| d.insert_temp(egui::Id::new("kit-small-screen"), on)); }
pub fn small(ctx: &egui::Context) -> bool { ctx.data(|d| d.get_temp::<bool>(egui::Id::new("kit-small-screen"))).unwrap_or(false) }

/// Whether the commands of this ui go into the bar: it belongs to a window, and the screen is a phone's. A pane of the main screen keeps its own.
pub fn in_bar(ui: &egui::Ui) -> bool { matches!(ui.layer_id().order, egui::Order::Middle | egui::Order::Foreground) && small(ui.ctx()) }

/// A button of the bar is as high as a finger needs; the space around it.
const BAR_BUTTON_H: f32 = 40.;
const BAR_GAP: f32 = 8.;

fn bar_key(window: egui::LayerId) -> egui::Id { egui::Id::new("kit-command-bar-height").with(window) }

/// How high the bar of a window is drawn: `window_place` and the window's room leave it free.
fn set_bar_height(ui: &egui::Ui, height: f32) {
    let (key, pass) = (bar_key(ui.layer_id()), ui.ctx().cumulative_pass_nr());
    let known = ui.ctx().data(|d| d.get_temp::<(u64, f32)>(key));
    ui.ctx().data_mut(|d| d.insert_temp(key, (pass, height)));
    if known.is_none_or(|(_, known)| (known - height).abs() > 0.5) { ui.ctx().request_discard("the command bar of a phone"); }
}

/// How high the bar of this window was a moment ago; nothing in a window without one.
pub fn bar_height(ctx: &egui::Context, window: egui::LayerId) -> f32 {
    if !small(ctx) { return 0.; }
    ctx.data(|d| d.get_temp::<(u64, f32)>(bar_key(window))).filter(|(pass, _)| ctx.cumulative_pass_nr() <= pass + 2).map_or(0., |(_, height)| height)
}

/// Where a window stands: in the middle of the screen, on a phone in the middle of what its bar leaves.
pub fn window_place(ctx: &egui::Context, id: egui::Id) -> egui::Area {
    let up = bar_height(ctx, egui::LayerId::new(egui::Order::Foreground, id)) / 2.;
    egui::Modal::default_area(id).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0., -up))
}

/// A part of a window that is drawn over the screen's foot. It stays above its window, whatever is pressed last.
fn bar_part<R>(ui: &egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, at: egui::Pos2, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let (ctx, window, enabled, visible) = (ui.ctx().clone(), ui.layer_id(), ui.is_enabled(), ui.is_visible());
    let area = egui::Area::new(window.id.with("kit-command-bar").with(salt)).order(egui::Order::Foreground).fade_in(false).constrain(false).fixed_pos(at);
    ctx.set_sublayer(window, area.layer());
    area.show(&ctx, |ui| {
        if !enabled { ui.disable(); }
        if !visible { ui.set_invisible(); }
        add(ui)
    })
}

/// What the bar of a window knows: the pass it counts in, how wide each button wants to be that came so far, and the same of the pass before.
#[derive(Clone, Default)]
struct Bar { pass: u64, wants: Vec<f32>, known: Vec<f32> }

/// Where the buttons of these widths stand in a bar `across` points wide: each with its row, its left edge and its width, and how many rows
/// there are. A row is filled to its end. Four alike stand two and two, not three and one.
fn bar_rows(across: f32, wants: &[f32]) -> (Vec<(usize, f32, f32)>, usize) {
    let fill = |most: usize| {
        let mut rows: Vec<Vec<f32>> = vec![vec![]];
        for want in wants {
            let want = want.clamp(COLUMN_W - 24., across);
            let row = rows.last().expect("a row");
            if !row.is_empty() && (row.len() == most || row.iter().sum::<f32>() + row.len() as f32 * BAR_GAP + want > across) { rows.push(vec![]); }
            rows.last_mut().expect("a row").push(want);
        }
        rows
    };
    let first = fill(usize::MAX);
    let even = fill(wants.len().div_ceil(first.len()).max(1));
    let rows = if even.len() == first.len() { even } else { first };
    let places = rows.iter().enumerate().flat_map(|(n, row)| {
        let more = (across - row.iter().sum::<f32>() - (row.len().max(1) - 1) as f32 * BAR_GAP).max(0.) / row.len().max(1) as f32;
        let mut left = 0.;
        row.iter().map(move |want| { let place = (n, left, want + more); left += want + more + BAR_GAP; place }).collect::<Vec<_>>()
    }).collect();
    (places, rows.len())
}

/// The next button of this window's bar. Every kind of command column comes here (`command_column`, the dialog frame's column, a window's own
/// one), so a window that has two of them has one bar.
pub fn bar_button(ui: &egui::Ui, widget: impl egui::Widget) -> egui::Response {
    let (ctx, key, pass) = (ui.ctx(), egui::Id::new("kit-bar").with(ui.layer_id()), ui.ctx().cumulative_pass_nr());
    let mut bar = ctx.data(|d| d.get_temp::<Bar>(key)).unwrap_or_default();
    if bar.pass != pass {
        // What the last pass had is what this one is laid out for; a window that was closed for a while begins anew.
        let known = if pass > bar.pass + 2 { vec![] } else { std::mem::take(&mut bar.wants) };
        bar = Bar { pass, wants: vec![], known };
    }
    let (n, screen) = (bar.wants.len(), ctx.content_rect());
    let new = n >= bar.known.len();
    if new { bar.known.push(0.); }
    let (places, rows) = bar_rows(screen.width() - 2. * BAR_GAP, &bar.known);
    let height = BAR_GAP + rows as f32 * (BAR_BUTTON_H + BAR_GAP);
    if n == 0 {
        let rect = egui::Rect::from_min_max(egui::pos2(screen.left(), screen.bottom() - height), screen.max);
        bar_part(ui, "ground", rect.min, |ui| {
            let (_, space) = ui.allocate_space(rect.size());
            ui.painter().rect_filled(space, 0., theme::CANVAS);
            ui.painter().hline(space.x_range(), space.top(), Stroke::new(1., theme::BORDER));
        });
        set_bar_height(ui, height);
    }
    let (row, left, width) = places[n];
    let at = egui::pos2(screen.left() + BAR_GAP + left, screen.bottom() - height + BAR_GAP + row as f32 * (BAR_BUTTON_H + BAR_GAP));
    let response = bar_part(ui, n, at, |ui| ui.add_sized(egui::vec2(width, BAR_BUTTON_H), widget)).inner;
    let want = response.intrinsic_size().map_or(0., |size| size.x.ceil());
    if new || (want - bar.known[n]).abs() > 0.5 { ctx.request_discard("the buttons of a phone's bar"); }
    bar.wants.push(want);
    ctx.data_mut(|d| d.insert_temp(key, bar));
    response
}

/// The right-hand column of commands; on a phone the bar at the foot of the screen.
pub struct Column<'a> {
    ui: &'a mut egui::Ui,
    bar: bool,
    /// The column's one width: the reference's 120 points, or its widest caption's button when that is wider.
    width: f32,
    /// The widest button drawn this frame.
    widest: f32,
}

/// Draws the command column: one width for the column and every button in it, a small gap between buttons and a larger
/// one between groups. A caption longer than the reference's width widens the whole column the next frame, so its
/// buttons stay one width (end test pass, 4 Dec 2026: "Remove Administrator" and "Take Exclusive Access" stood out of
/// their columns).
pub fn command_column<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut Column) -> R) -> R {
    if in_bar(ui) { return ui.vertical(|ui| add(&mut Column { ui, bar: true, width: COLUMN_W, widest: COLUMN_W })).inner; }
    ui.vertical(|ui| {
        let key = ui.id().with("kit-command-column-width");
        let width = ui.ctx().data(|d| d.get_temp::<f32>(key)).unwrap_or(COLUMN_W).max(COLUMN_W);
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = SP_XS;
        let (inner, widest) = {
            let mut column = Column { ui, bar: false, width, widest: COLUMN_W };
            let inner = add(&mut column);
            (inner, column.widest)
        };
        // The controls beside it make room for it (`beside_commands`).
        let known = commands_width(ui);
        let pass = ui.ctx().cumulative_pass_nr();
        ui.ctx().data_mut(|d| d.insert_temp(commands_key(ui), (pass, widest)));
        if (widest - width).abs() > 0.5 || known.is_none_or(|known| (widest - known).abs() > 0.5) {
            ui.ctx().data_mut(|d| d.insert_temp(key, widest));
            ui.ctx().request_discard("kit command column width");
        }
        inner
    })
.inner
}

fn commands_key(ui: &egui::Ui) -> egui::Id { egui::Id::new("kit-commands-beside").with(ui.layer_id()) }

/// How wide the command column of this window was a moment ago; none in a window without one.
pub fn commands_width(ui: &egui::Ui) -> Option<f32> {
    let (pass, width) = ui.ctx().data(|d| d.get_temp::<(u64, f32)>(commands_key(ui)))?;
    (ui.ctx().cumulative_pass_nr() <= pass + 2).then_some(width)
}

/// How wide the controls beside a command column are: `wanted`, or less where the column would be pushed off the screen. A caption is
/// longer in some languages, and the screen of a browser is small (25 Dec 2026: seven windows cut their buttons in German at 1000 points).
pub fn beside_commands(ui: &egui::Ui, wanted: f32) -> f32 {
    let column = if in_bar(ui) { 0. } else { COLUMN_GAP + commands_width(ui).unwrap_or(COLUMN_W) };
    let around = ui.spacing().window_margin.sum().x + 24. + ui.spacing().scroll.allocated_width() + 10.;
    wanted.min((ui.ctx().content_rect().width() - around - column).max(200.))
}

/// How wide a part of a window is drawn: `wanted`, and in a window on a phone no wider than the room it has there. Windows are laid out for a
/// computer; on a phone Open Project, New and Schedule Health went on to the right of the screen and had to be pushed sideways (30 Dec 2026).
pub fn within(ui: &egui::Ui, wanted: f32) -> f32 {
    if !in_bar(ui) { return wanted; }
    // From where the next part stands to the window's edge, as the window said it: a cell of a form knows only its own column.
    let edge = ui.ctx().data(|d| d.get_temp::<f32>(edge_key(ui)));
    let room = if ui.layout().prefer_right_to_left() { ui.available_width() } else { edge.unwrap_or(ui.max_rect().right()) - ui.cursor().left() };
    wanted.min(room.min(ui.ctx().content_rect().width() - 60.).max(120.))
}
/// A row of a window's parts. On a phone what does not fit beside the others goes on in the next line, so that no button of it is out of sight.
pub fn row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> { if in_bar(ui) { ui.horizontal_wrapped(add) } else { ui.horizontal(add) } }
/// Whether this is a window on a phone held upright: narrow and high. Sideways it is wide and low.
pub fn upright(ui: &egui::Ui) -> bool { in_bar(ui) && ui.ctx().content_rect().width() < 600. }
/// Parts of a window that stand beside each other, their tops in line: two lists, two groups, the controls and their commands. On a phone
/// they stand under each other (31 Dec 2026: the second list of Columns, the chosen columns, was out of sight).
/// A phone held sideways has the width for them.
pub fn beside<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> { if upright(ui) { ui.vertical(add) } else { ui.horizontal_top(add) } }
/// A text that is not to be longer than its room: on a phone its end is left out, and the whole of it is under the finger.
pub fn held_text(ui: &mut egui::Ui, text: &str) -> egui::Response {
    if !in_bar(ui) { return ui.label(text); }
    let room = within(ui, f32::INFINITY);
    ui.scope(|ui| { ui.set_max_width(room); ui.add(egui::Label::new(text).truncate()) }).inner.on_hover_text(text)
}
fn edge_key(ui: &egui::Ui) -> egui::Id { egui::Id::new("kit-window-edge").with(ui.layer_id()) }
/// A window on a phone says where its parts end: `width` from where they begin. It moves with them when somebody pushes them sideways.
pub fn window_edge(ui: &egui::Ui, width: f32) { let edge = ui.cursor().left() + width; ui.ctx().data_mut(|d| d.insert_temp(edge_key(ui), edge)); }
/// The width of a whole part: like `within`, and the frames around it stay in sight too, whose margins a stacked part knows.
fn framed(ui: &egui::Ui, wanted: f32) -> f32 {
    let width = within(ui, wanted);
    if in_bar(ui) && ui.layout().main_dir().is_vertical() && ui.available_width().is_finite() { width.min(ui.available_width().max(120.)) } else { width }
}
pub fn set_width(ui: &mut egui::Ui, wanted: f32) { let width = framed(ui, wanted); ui.set_width(width); }
pub fn set_max_width(ui: &mut egui::Ui, wanted: f32) { let width = framed(ui, wanted); ui.set_max_width(width); }
pub fn set_min_size(ui: &mut egui::Ui, wanted: egui::Vec2) { let width = framed(ui, wanted.x); ui.set_min_size(egui::vec2(width, wanted.y)); }
/// A table that is wider than a phone is pushed sideways in its own place, not with the whole window.
pub fn sideways<R>(ui: &mut egui::Ui, salt: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if !in_bar(ui) { return add(ui); }
    let room = within(ui, f32::INFINITY);
    egui::ScrollArea::horizontal().id_salt(salt).max_width(room).show(ui, add).inner
}
/// What comes next in a form goes into a line of its own on a phone held upright: a field after a long question.
pub fn next_line(ui: &mut egui::Ui) { if upright(ui) { ui.end_row(); } }
/// What stands at the right end of a row: a number with its caption before it. On a phone it has the next line where the row has no room left.
pub fn at_right<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> { whole_in_line(ui, 230.); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add) }
/// Room for a part of `width` that is made of several (a date with its button): in a row that wraps it goes into the next line as a whole.
pub fn whole_in_line(ui: &mut egui::Ui, width: f32) { if in_bar(ui) && ui.layout().main_wrap() && ui.available_size_before_wrap().x < width { ui.end_row(); } }
pub fn set_min_width(ui: &mut egui::Ui, wanted: f32) { let width = framed(ui, wanted); ui.set_min_width(width); }

/// The columns of a list as they are drawn: as given, or in a window with a command column narrowed to the room beside it, the widest
/// first. The headings and every row ask here with the same columns, so they stay in line.
fn held<'a, 'c>(ui: &egui::Ui, cols: &'c [Col<'a>]) -> std::borrow::Cow<'c, [Col<'a>]> {
    if commands_width(ui).is_none() && bar_height(ui.ctx(), ui.layer_id()) == 0. { return cols.into(); }
    let most = beside_commands(ui, f32::INFINITY) - (panel_width(ui, cols) - cols_width(cols));
    if cols_width(cols) <= most { return cols.into(); }
    let mut cols = cols.to_vec();
    narrow(&mut cols, most);
    cols.into()
}

/// The columns a list of texts shows. Where not all of them fit on a phone, the first two that name the row stay, and the second says the
/// others after itself (`joined`), as the lists of files do. A table with fields in its cells keeps every column (`held`).
fn listed<'a, 'c>(ui: &egui::Ui, cols: &'c [Col<'a>]) -> std::borrow::Cow<'c, [Col<'a>]> {
    if !in_bar(ui) { return held(ui, cols); }
    let most = beside_commands(ui, f32::INFINITY) - (panel_width(ui, cols) - cols_width(cols));
    let least: f32 = cols.iter().map(|c| c.width.min(LEAST)).sum();
    // A narrow column before them (a mark, a tick) names nothing.
    let Some(last) = cols.iter().enumerate().filter(|(_, c)| c.width > 44.).map(|(i, _)| i).nth(1).filter(|last| least > most && last + 1 < cols.len()) else { return held(ui, cols) };
    let mut cols = cols[..=last].to_vec();
    let marks: f32 = cols.iter().filter(|c| c.width <= 44.).map(|c| c.width).sum();
    let first = cols.iter().position(|c| c.width > 44.).expect("two of them are");
    cols[first].width = cols[first].width.min((most - marks) * 0.42);
    cols[last].width = most - marks - cols[first].width;
    cols.into()
}

/// The cells of a row for the columns that are shown: what has no column of its own is said after the last one's.
fn joined<'t>(cells: &[(&'t str, Color32)], shown: usize) -> Vec<(std::borrow::Cow<'t, str>, Color32)> {
    let mut out: Vec<(std::borrow::Cow<str>, Color32)> = cells.iter().take(shown).map(|(text, colour)| ((*text).into(), *colour)).collect();
    if let Some((last, _)) = out.last_mut() {
        for (more, _) in cells.iter().skip(shown).filter(|(text, _)| !text.trim().is_empty()) {
            let last = last.to_mut();
            if !last.trim().is_empty() { last.push_str(" \u{b7} "); }
            last.push_str(more.trim());
        }
    }
    out
}

/// How wide a table of these columns is drawn in this window (`held`), for what must be as wide as it.
pub fn drawn_width(ui: &egui::Ui, cols: &[Col]) -> f32 { cols_width(&held(ui, cols)) }

impl Column<'_> {
    /// A button; true when it was pressed (clicked, or its Alt+letter).
    pub fn button(&mut self, b: Btn) -> bool {
        // The width its caption needs (the icon, the text and the button's own padding), not the width it was drawn at, so
        // a column whose long caption has gone narrows again.
        let font = if b.default { theme::semibold(theme::BODY) } else { theme::font(theme::BODY) };
        let text = self.ui.painter().layout_no_wrap(Mn::parse(tr(b.caption)).text, font, theme::INK).size().x;
        let spacing = self.ui.spacing();
        // A button's parts (icon, space, caption, space) sit one icon spacing apart, inside the button's padding.
        let needs = (text + ICON + 2. * spacing.button_padding.x + 3. * spacing.icon_spacing).ceil();
        self.widest = self.widest.max(needs);
        let response = if self.bar { bar_button(self.ui, |ui: &mut egui::Ui| button_at(ui, b, egui::Vec2::ZERO)) } else { button_at(self.ui, b, egui::vec2(self.width, BUTTON_H)) };
        b.enabled && pressed(self.ui, &response)
    }
    /// The gap between two groups of buttons.
    pub fn gap(&mut self) {
        if !self.bar { self.ui.add_space(SP_SM); }
    }
    /// The ui, for what the column holds besides buttons.
    pub fn ui(&mut self) -> &mut egui::Ui {
        self.ui
    }
}

// ------------------------------------------------------------------------------------------------ list and tree grid

/// The ascending or descending order of a sorted column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Ascending,
    Descending,
}

impl Sort {
    pub fn flip(self) -> Sort {
        match self {
            Sort::Ascending => Sort::Descending,
            Sort::Descending => Sort::Ascending,
        }
    }
    /// Orders two sort keys the way this sort wants.
    pub fn order<T: Ord + ?Sized>(self, a: &T, b: &T) -> std::cmp::Ordering {
        match self {
            Sort::Ascending => a.cmp(b),
            Sort::Descending => b.cmp(a),
        }
    }
}

/// The frame of a list: a thin border round a white scroll area of a fixed size.
pub fn list_frame<R>(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, size: egui::Vec2, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // On a phone the frame stays in the window, and a wider table is pushed sideways inside it.
    let size = egui::vec2(within(ui, size.x + 2.) - 2., size.y);
    let sideways = in_bar(ui);
    egui::Frame::new()
.stroke(Stroke::new(1., theme::BORDER))
.fill(theme::CANVAS)
.show(ui, |ui| {
            ui.set_width(size.x);
            ui.set_min_height(size.y);
            // Window rule 10: a solid bar in its own strip at the frame's right edge, the rows left of it (it was a floating bar
            let original = theme::solid_bars(ui);
            egui::ScrollArea::new([sideways, true])
.id_salt(salt)
.max_height(size.y)
.auto_shrink([false, false])
.show(ui, |ui| {
                    ui.set_style(original);
                    // Window rule 10: every row's fill and line runs to the list's inner edge (the scroll bar's strip), as its
                    // bands do (r18 walk: Filters' and Calendars' row lines stopped at their last column, the bands ran on).
                    let _rows = ListRows::begin(ui);
                    add(ui)
                })
.inner
        })
.inner
}

fn list_right_key(ui: &egui::Ui) -> egui::Id {
    egui::Id::new(("kit-list-right", ui.layer_id()))
}

/// While it lives, the rows drawn in this scrolling list run to its inner right edge (window rule 10): `let _rows =
/// kit::ListRows::begin(ui);` first thing in a list's scroll area (`list_frame` does it). The edge before comes back on drop.
pub struct ListRows {
    ctx: egui::Context,
    key: egui::Id,
    saved: Option<f32>,
}

impl ListRows {
    pub fn begin(ui: &egui::Ui) -> Self {
        let key = list_right_key(ui);
        let saved = ui.ctx().data(|d| d.get_temp::<f32>(key));
        let right = ui.max_rect().right().min(ui.clip_rect().right());
        ui.ctx().data_mut(|d| d.insert_temp(key, right));
        ListRows { ctx: ui.ctx().clone(), key, saved }
    }
}

impl Drop for ListRows {
    fn drop(&mut self) {
        let (key, saved) = (self.key, self.saved);
        self.ctx.data_mut(|d| match saved {
            Some(v) => {
                d.insert_temp(key, v);
            }
            None => {
                d.remove::<f32>(key);
            }
        });
    }
}

/// The inner right edge of the framed list being drawn (`list_frame`), for rows that fill across it; None outside one.
pub fn list_right(ui: &egui::Ui) -> Option<f32> {
    ui.ctx().data(|d| d.get_temp::<f32>(list_right_key(ui)))
}

/// One column heading of a list.
#[derive(Clone, Copy)]
pub struct Head<'a> {
    pub title: &'a str,
    /// A click on the heading sorts by it.
    pub sortable: bool,
}

/// The sort the list is in: the column and its direction, kept for the window between frames (the first column, ascending, until a
/// heading is clicked).
pub fn sort_of(ui: &egui::Ui, id: impl std::hash::Hash + std::fmt::Debug) -> (usize, Sort) {
    let key = egui::Id::new(("kit-sort", id));
    ui.ctx().data(|d| d.get_temp::<(usize, bool)>(key)).map_or((0, Sort::Ascending), |(c, down)| (c, if down { Sort::Descending } else { Sort::Ascending }))
}

/// The heading row of a list drawn in a grid: the titles in bold; a sortable one is clickable and the sorted one carries its arrow
/// (up for ascending, down for descending). Returns the sort now in force.
pub fn header_row(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug + Copy, cols: &[Head]) -> (usize, Sort) {
    let key = egui::Id::new(("kit-sort", id));
    let (mut col, mut sort) = sort_of(ui, id);
    for (i, head) in cols.iter().enumerate() {
        let shown = head.sortable && i == col;
        let response = ui
.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SP_XS;
                let text = ui.add(egui::Label::new(egui::RichText::new(tr(head.title)).font(theme::semibold(theme::BODY))).selectable(false).sense(if head.sortable { egui::Sense::click() } else { egui::Sense::hover() }));
                if shown {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10., 10.), egui::Sense::hover());
                    theme::paint_caret(ui.painter(), rect.center(), sort == Sort::Descending, theme::SECONDARY);
                }
                text
            })
.inner;
        if head.sortable && response.clicked() {
            if i == col {
                sort = sort.flip();
            } else {
                col = i;
                sort = Sort::Ascending;
            }
            ui.ctx().data_mut(|d| d.insert_temp(key, (col, sort == Sort::Descending)));
        }
    }
    ui.end_row();
    (col, sort)
}

/// A group header row of a tree drawn in a grid: the expand / collapse box, the group's icon and its caption in bold on a band
/// across the row, then `blank_cells` empty cells to end the row. Returns true when the box was clicked (`closed` is flipped).
pub fn group_row(ui: &mut egui::Ui, closed: &mut bool, icon: Option<IconId>, caption: &str, blank_cells: usize) -> bool {
    let band = ui.painter().add(egui::Shape::Noop);
    let left = ui.cursor().min.x;
    let mut toggled = false;
    let out = ui.horizontal(|ui| {
        if theme::tree_toggle(ui, *closed).clicked() {
            *closed = !*closed;
            toggled = true;
        }
        if let Some(icon) = icon {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
            icons::paint(ui.painter(), rect, icon, true);
        }
        theme::strong(ui, told(caption));
    });
    for _ in 0..blank_cells {
        ui.label("");
    }
    let rect = out.response.rect;
    // Window rule 10: the band ends at the list's right edge (the scroll area's room), never at whatever clips it further out (it
    // ran under the Filters window's buttons).
    let right = ui.clip_rect().right().min(ui.max_rect().right()).max(rect.right());
    ui.painter().set(band, egui::Shape::rect_filled(egui::Rect::from_x_y_ranges(left..=right, rect.y_range()).expand2(egui::vec2(0., 1.)), 0., theme::GROUP));
    ui.end_row();
    toggled
}

/// An item row of a tree drawn in a grid, its first cell: `levels` indents, the row's icon, the caption. The whole row is the
/// click area and takes the selection fill. Returns the row's response (clicked, double clicked); the caller adds the other cells.
pub fn leaf_row(ui: &mut egui::Ui, levels: f32, min_width: f32, icon: Option<IconId>, caption: &str, selected: bool) -> egui::Response {
    let fill = crate::file_grid::RowFill::begin(ui);
    let out = ui.horizontal(|ui| {
        ui.set_min_width(min_width);
        ui.add_space(SP_XL * levels);
        if let Some(icon) = icon {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
            icons::paint(ui.painter(), rect, icon, true);
        }
        ui.add(egui::Label::new(told(caption)).selectable(false));
    });
    let rect = out.response.rect;
    let response = ui.interact(rect, out.response.id.with("kit-row"), egui::Sense::click());
    fill.paint(ui, rect, selected, response.hovered());
    response
}

/// The Select column's check box of a row: true when it was changed.
pub fn select_box(ui: &mut egui::Ui, on: &mut bool, name: &str) -> bool {
    ui.add(egui::Checkbox::without_text(on)).accessible_name(trs(format!("Select {name}"))).changed()
}

// ------------------------------------------------------------------------------------------------ option groups

/// A framed group under a list, with its caption on top (the reference's "When applying the selected filter(s):").
pub fn option_group<R>(ui: &mut egui::Ui, caption: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let stretch = ui.layout().main_dir().is_vertical();
    crate::layout::group_frame(ui)
.show(ui, |ui| {
            // Window rule 8: as wide as the window's content (measured the frame before), never the room it is given; beside
            // other controls, as wide as its own (it filled the whole room and pushed them out).
            if stretch && let Some(right) = fill_right_known(ui) {
                ui.set_min_width((right - ui.max_rect().left() - PAD - 3.).max(0.));
            }
            ui.label(told(caption));
            ui.add_space(SP_XS);
            add(ui)
        })
.inner
}

/// A framed group of radio buttons; each caption may carry its access letter. True when the pick changed.
pub fn radio_group<T: PartialEq + Clone>(ui: &mut egui::Ui, caption: &str, value: &mut T, items: &[(T, &str)]) -> bool {
    let mut changed = false;
    option_group(ui, caption, |ui| {
        for (this, label) in items {
            changed |= mn_radio(ui, value, this.clone(), label).changed();
        }
    });
    changed
}

/// A framed group of check boxes; each caption may carry its access letter. True when one changed.
pub fn check_group(ui: &mut egui::Ui, caption: &str, items: &mut [(&str, &mut bool)]) -> bool {
    let mut changed = false;
    option_group(ui, caption, |ui| {
        for (label, value) in items.iter_mut() {
            changed |= mn_checkbox(ui, value, label).changed();
        }
    });
    changed
}

/// The gap between the list's side and the command column.
pub const COLUMN_GAP: f32 = SP_LG;

// ------------------------------------------------------------------------------------------------ list windows (r17)
//
// should be able to build this properly once there should be some rules"). A list window is the reference's: a framed list
// panel at the left (the Display bar along its top, the headings on a band, then the rows), the command column at the right,
// both from the same top. The panel is as wide as its columns and as tall as its visible rows or the column, whichever is
// taller, so the window is exactly the panel and the column: no band of empty space beside, under or between them.

/// The height of a list row, of the headings band and of the Display bar.
pub const ROW_H: f32 = 22.;

/// The standard icon of a command caption ("&Add", "Modify...", "Close"): every command in a column carries one, in every language,
/// so the caption is read as it is written in the code.
pub fn icon_for(caption: &str) -> Option<IconId> {
    let text = Mn::parse(caption).text;
    let plain = text.trim_end_matches("...").trim_end_matches('\u{2026}').trim();
    // The exact commands first (the reference's own captions).
    let exact = match plain {
        "OK" | "Select" => Some(IconId::Ok),
        "Cancel" => Some(IconId::Cancel),
        "Close" => Some(IconId::CloseAll),
        "Apply" | "Apply Change" => Some(IconId::Apply),
        "Add" | "New" => Some(IconId::Add),
        "Delete" | "Remove" => Some(IconId::Delete),
        "Cut" => Some(IconId::Cut),
        "Copy" => Some(IconId::Copy),
        "Paste" => Some(IconId::Paste),
        "Modify" | "Edit" => Some(IconId::Modify),
        "Make Global" => Some(IconId::MakeGlobal),
        "Copy As Layout" => Some(IconId::CopyAsLayout),
        "Help" => Some(IconId::Help),
        "Move Up" | "Shift up" | "Up" => Some(IconId::MoveUp),
        "Move Down" | "Shift down" | "Down" => Some(IconId::MoveDown),
        "Move Left" | "Move Out" | "Back" | "Previous" | "Prev" => Some(IconId::MoveLeft),
        "Move Right" | "Move In" | "Next" => Some(IconId::MoveRight),
        "Open" => Some(IconId::LayoutOpen),
        "Save" => Some(IconId::LayoutSave),
        "Save As" => Some(IconId::LayoutSaveAs),
        "Report a Problem" | "Email the Report" => Some(IconId::Send),
        "Print" => Some(IconId::Print),
        "Print Preview" => Some(IconId::PrintPreview),
        "Import" => Some(IconId::Import),
        "Export" => Some(IconId::Export),
        "Default" | "Reset" => Some(IconId::Refresh),
        "Sort" => Some(IconId::GroupSort),
        "Yes" | "Confirm" | "Approve" | "Accept" | "Keep" | "Keep it" | "Done" | "Finish" => Some(IconId::Ok),
        "No" | "Reject" | "Discard" | "Stop" => Some(IconId::Cancel),
        _ => None,
    };
    if exact.is_some() {
        return exact;
    }
    // Then by what the caption does, from its words (every other command: "Remove value", "Commit Changes", "Find Next").
    let lower = plain.to_lowercase();
    let starts = |w: &str| lower == w || lower.starts_with(&format!("{w} "));
    let has = |w: &str| lower.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
    Some(if has("delete") || lower.starts_with("del") {
        IconId::Delete
    } else if starts("move up") || starts("move type up") || starts("shift up") {
        IconId::MoveUp
    } else if starts("move down") || starts("move type down") || starts("shift down") {
        IconId::MoveDown
    } else if starts("shift left") {
        IconId::MoveLeft
    } else if starts("shift right") || starts("move") {
        IconId::MoveRight
    } else if starts("zoom in") {
        IconId::ZoomIn
    } else if starts("zoom out") {
        IconId::ZoomOut
    } else if starts("range copy") {
        IconId::Copy
    } else if starts("range paste") {
        IconId::Paste
    } else if starts("go") || starts("goto") {
        IconId::Find
    } else if starts("sort") || lower.starts_with("group") {
        IconId::GroupSort
    } else if has("sign") || starts("test") || has("profiles") || has("token") || has("password") {
        IconId::Security
    } else if starts("restore") || starts("reapply") {
        IconId::Redo
    } else if has("history") {
        IconId::History
    } else if starts("summarize") {
        IconId::Summarize
    } else if has("spreadsheet") {
        IconId::UsageSpreadsheet
    } else if has("usage") {
        IconId::UsageProfileResource
    } else if starts("tracking") || starts("monitor") {
        IconId::ThresholdMonitor
    } else if plain == "WBS" {
        IconId::Wbs
    } else if has("portfolio") || has("portfolios") {
        IconId::Portfolio
    } else if has("page") {
        IconId::PageSetup
    } else if starts("notify") || starts("post") || starts("record") {
        IconId::MailSettings
    } else if starts("merge") {
        IconId::WbsMerge
    } else if has("details") {
        IconId::Details
    } else if has("database") || has("eppm") {
        IconId::DbSettings
    } else if starts("work") || starts("workweek") || starts("nonwork") {
        IconId::Calendar
    } else if starts("pricing") || has("rate") || has("points") || has("matrix") {
        IconId::Units
    } else if starts("hold") || starts("leave") || starts("release") || starts("deactivate") || starts("withdraw") || starts("stop") {
        IconId::Cancel
    } else if starts("launch") || starts("fill") || starts("make") || starts("override") {
        IconId::Apply
    } else if lower.starts_with("to ") {
        IconId::MakeGlobal
    } else if has("colors") || has("colours") {
        IconId::Palette
    } else if has("progress") {
        IconId::UpdateProgress
    } else if has("relationships") {
        IconId::Link
    } else if has("value") {
        IconId::EarnedValue
    } else if lower.starts_with("i have") || starts("activate") {
        IconId::Ok
    } else if starts("back") {
        IconId::MoveLeft
    } else if starts("calculate") {
        IconId::Schedule
    } else if starts("batch") {
        IconId::Add
    } else if has("lock") {
        IconId::Security
    } else if has("characteristics") {
        IconId::Details
    } else if has("date") {
        IconId::Calendar
    } else if lower.starts_with("color") || lower.starts_with("colour") {
        IconId::Palette
    } else if lower.starts_with("shift") {
        IconId::Shifts
    } else if has("eps") {
        IconId::Eps
    } else if has("workspaces") || has("workspace") {
        IconId::WorkspaceOpen
    } else if has("templates") {
        IconId::Steps
    } else if plain == "Activities" {
        IconId::Activities
    } else if starts("close") {
        IconId::CloseAll
    } else if starts("cancel") || starts("discard") || starts("reject") || starts("undo") {
        IconId::Cancel
    } else if starts("remove") || starts("delete") || starts("clear") || starts("dissolve") {
        IconId::Delete
    } else if starts("commit") || starts("accept") || starts("stage") {
        IconId::Commit
    } else if starts("refresh") || starts("reload") || starts("recalculate") || starts("reset") || starts("read") {
        IconId::Refresh
    } else if starts("find") || starts("search") || starts("used") {
        IconId::Find
    } else if starts("replace") {
        IconId::Replace
    } else if starts("assign") {
        IconId::AssignResources
    } else if starts("add") || starts("new") || starts("insert") || starts("create") {
        IconId::Add
    } else if starts("copy") || starts("duplicate") {
        IconId::Copy
    } else if starts("paste") {
        IconId::Paste
    } else if starts("expand") {
        IconId::ExpandAll
    } else if starts("collapse") {
        IconId::CollapseAll
    } else if starts("export") || (starts("save") && (has("pdf") || has("csv") || has("file"))) {
        IconId::Export
    } else if starts("import") || starts("load") {
        IconId::Import
    } else if starts("save") || starts("keep") {
        IconId::LayoutSave
    } else if starts("open") || starts("browse") || starts("choose") {
        IconId::FileOpen
    } else if starts("print") {
        IconId::Print
    } else if starts("preview") || starts("review") || starts("view") || starts("show") || starts("list") {
        IconId::PrintPreview
    } else if starts("edit") || starts("modify") || starts("rename") || starts("change") || starts("set") {
        IconId::Modify
    } else if starts("schedule") {
        IconId::Schedule
    } else if starts("level") {
        IconId::Level
    } else if starts("apply") || starts("update") || starts("use") || starts("run") {
        IconId::Apply
    } else if starts("share") || starts("send") || starts("publish") {
        IconId::Send
    } else if starts("approve") || starts("confirm") || starts("yes") || starts("ok") || starts("done") {
        IconId::Ok
    } else if has("options") || has("preferences") || has("settings") {
        IconId::UserPreferences
    } else if has("layout") || has("layouts") {
        IconId::Layout
    } else if has("filter") || has("filters") {
        IconId::Filter
    } else if has("columns") {
        IconId::Columns
    } else if has("font") {
        IconId::TableFont
    } else if has("report") || has("reports") {
        IconId::Reports
    } else if has("log") || has("notes") || has("note") || has("notebook") {
        IconId::Documents
    } else if has("projects") || has("project") {
        IconId::Projects
    } else if has("users") || has("user") || has("resource") || has("resources") {
        IconId::Resources
    } else if has("calendar") || has("calendars") {
        IconId::Calendar
    } else if has("baseline") || has("baselines") {
        IconId::Baseline
    } else if has("budget") || has("cost") || has("costs") || has("spending") {
        IconId::Budget
    } else if has("periods") || has("timescale") || has("time") {
        IconId::Timescale
    } else if has("template") || has("steps") {
        IconId::Steps
    } else if has("code") || has("codes") {
        IconId::CodesActivity
    } else if has("toolbars") {
        IconId::ToolbarsReset
    } else {
        return None;
    })
}

/// One column of a list panel: its heading and width.
#[derive(Clone, Copy, Debug)]
pub struct Col<'a> {
    pub title: &'a str,
    pub width: f32,
}

impl<'a> Col<'a> {
    pub const fn new(title: &'a str, width: f32) -> Self {
        Col { title, width }
    }

    /// A column as wide as its heading or its widest cell, with the kit's padding either side (window rule 8: sizes come from
    /// content, never from a number written into one window).
    pub fn fit<S: AsRef<str>>(ui: &egui::Ui, title: &'a str, cells: impl IntoIterator<Item = S>) -> Self {
        let measure = |text: &str, font: egui::FontId| ui.painter().layout_no_wrap(text.to_owned(), font, theme::INK).size().x;
        let widest = cells.into_iter().map(|c| measure(c.as_ref(), theme::font(theme::BODY))).fold(measure(tr(title), theme::semibold(theme::BODY)), f32::max);
        Col { title, width: (widest + 2. * PAD).ceil() }
    }
}

/// The width of a panel's columns together.
pub fn cols_width(cols: &[Col]) -> f32 {
    cols.iter().map(|c| c.width).sum()
}

/// Makes a panel over these columns exactly `width` wide: the spare width goes to the column `wide`; when the columns ask for more than
/// there is, the widest give way first, none under 80 points (a cut text shows whole on hover).
pub fn fit_columns(ui: &egui::Ui, cols: &mut [Col], width: f32, wide: usize) {
    let over = panel_width(ui, cols) - width;
    if over <= 0. {
        if let Some(col) = cols.get_mut(wide) {
            col.width -= over;
        }
        return;
    }
    let most = cols_width(cols) - over;
    narrow(cols, most);
}

/// Takes from the widest columns until all of them together are `most` wide, none under 80 points.
/// A column that is narrowed keeps this.
const LEAST: f32 = 80.;
fn narrow(cols: &mut [Col], most: f32) {
    let mut over = cols_width(cols) - most;
    while over > 0.5 {
        let Some(at) = (0..cols.len()).max_by(|a, b| cols[*a].width.total_cmp(&cols[*b].width)).filter(|i| cols[*i].width > LEAST) else { return };
        let next = cols.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, c)| c.width).fold(LEAST, f32::max).min(cols[at].width);
        let cut = (cols[at].width - next).max(4.).min(over).min(cols[at].width - LEAST);
        cols[at].width -= cut;
        over -= cut;
    }
}

/// The outer width of `list_panel` over these columns: the columns, the scroll bar's strip and the frame's two lines, for a
/// bar or box that must line up with the panel (window rule 13).
pub fn panel_width(ui: &egui::Ui, cols: &[Col]) -> f32 {
    let bar = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin + ui.spacing().scroll.bar_outer_margin;
    cols_width(cols) + bar + 2.
}

/// The Display bar along a list panel's top: a caret and "Display:..." on the panel band, the width of the panel. Clicking
/// it opens the caller's menu (`egui::Popup::menu(&response)`).
pub fn display_bar(ui: &mut egui::Ui, caption: &str, width: f32) -> egui::Response {
    bar(ui, caption, width, caption.starts_with("Display:"))
}

/// The "Display:..." options menu over a list, drawn as the reference draws it everywhere: the caret and the caption on the
/// panel band, as wide as the list under it (r18: three looks before, a plain button, a button with a trailing arrow, and
/// this bar). A drop-in for `ui.menu_button`.
pub fn display_menu<R>(ui: &mut egui::Ui, caption: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<Option<R>> {
    // As wide as its caption; `bar` widens it to the list under it (r18: a 480-point cap left it short of wider lists and
    // the room it was clamped to made it longer than narrow ones).
    let text = ui.painter().layout_no_wrap(told(caption).into_owned(), theme::font(theme::BODY), theme::INK).size().x;
    let response = bar(ui, caption, text + 2. * SP_SM + 16., true);
    let inner = egui::Popup::menu(&response).show(add).map(|r| r.inner);
    egui::InnerResponse { inner, response }
}

/// The same bar over a list that has no choices of its own: its name, no caret and nothing to press.
pub fn display_caption(ui: &mut egui::Ui, caption: &str) -> egui::Response {
    let name = ["Display: ", "Display - "].iter().find_map(|lead| caption.strip_prefix(lead)).unwrap_or(caption);
    let text = ui.painter().layout_no_wrap(told(name).into_owned(), theme::semibold(theme::BODY), theme::INK).size().x;
    bar(ui, name, text + 2. * SP_SM, false)
}

/// A bar that opens a menu: the caret and the caption on the panel band (the Activities window's "Layout:..." and
/// "Filter:..." bars).
pub fn menu_bar(ui: &mut egui::Ui, caption: &str, width: f32) -> egui::Response {
    bar(ui, caption, width, true)
}

fn bar(ui: &mut egui::Ui, caption: &str, width: f32, menu: bool) -> egui::Response {
    let caption = &*told(caption);
    let sense = if menu { egui::Sense::click() } else { egui::Sense::hover() };
    // Window rule 8: a bar over a list is as wide as that list. In a top-to-bottom column the column's content as it measured
    // the frame before (the list under the bar) sets the width, and the bar claims no more than that, so it never widens the
    // column (r18 walk: Display bars short of their lists in Select a Portfolio and the code windows).
    let width = {
        let before = ui.response().rect;
        let left = ui.cursor().left();
        // Never past the room the column gives (a section that sets its own width).
        let right = before.right().min(ui.max_rect().right().max(ui.min_rect().right()));
        if ui.layout().main_dir().is_vertical() && before.is_finite() && right > left + width {
            right - left
        } else {
            width
        }
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, ROW_H), sense);
    let painter = ui.painter();
    // One that opens a menu looks like the drop-down it is: white in a border; a plain caption is a grey heading.
    if sense.senses_click() {
        painter.rect(rect, 0., if response.hovered() { theme::BLUE_TINT } else { theme::CANVAS }, Stroke::new(1., if response.hovered() { theme::BLUE_SELECT_EDGE } else { theme::BORDER }), egui::StrokeKind::Inside);
    } else {
        painter.rect_filled(rect, 0., theme::HEAD);
        painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1., theme::BORDER));
    }
    // A "Display:..." bar opens its menu and carries the caret; any other caption is the panel's plain title ("Define Shifts").
    let mut x = rect.left() + SP_SM;
    if menu {
        theme::paint_caret(painter, egui::pos2(x + 3., rect.center().y), true, theme::SECONDARY);
        x += 12.;
    }
    painter.text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, caption, if menu { theme::font(theme::BODY) } else { theme::semibold(theme::BODY) }, theme::INK);
    let name = caption.to_owned();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name.clone()));
    response
}

/// A details tab's table as the reference draws one (r16-atlas captures\activity-details): a framed grid as wide as the
/// pane, its headings on the tinted band, rows striped, at least `min_height` tall so an empty table keeps its frame (r18:
/// the tabs drew bare headings floating on the pane). `rows` draws the rows of a grid with `heads.len` columns.
pub fn tab_table<R>(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, name: &str, heads: &[&str], min_height: f32, rows: impl FnOnce(&mut egui::Ui) -> R) -> R {
    use crate::grid_role::GridRole;
    egui::Frame::new()
.stroke(Stroke::new(1., theme::BORDER))
.fill(theme::CANVAS)
.inner_margin(egui::Margin::symmetric(SP_XS as i8, 0))
.show(ui, |ui| {
            ui.set_min_size(egui::vec2(ui.available_width(), min_height));
            let band = ui.painter().add(egui::Shape::Noop);
            let top = ui.cursor().top();
            let inner = crate::layout::table_grid(salt).striped(true).num_columns(heads.len().max(1)).min_row_height(ROW_H).show(ui, |ui| {
                for h in heads {
                    theme::strong(ui, *h);
                }
                ui.end_row();
                rows(ui)
            });
            let inner = inner.as_grid(ui, name).inner;
            let rect = egui::Rect::from_x_y_ranges(ui.max_rect().left() - SP_XS..=ui.max_rect().right() + SP_XS, top..=top + ROW_H);
            ui.painter().set(band, egui::Shape::rect_filled(rect, 0., theme::HEAD));
            ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1., theme::BORDER));
            inner
        })
.inner
}

/// Draws `add` (a table whose first row is its headings) with the tinted heading band and its rule behind that first row,
/// as every table of the reference shows its headings (r18: the usage spreadsheets drew bare bold headings).
pub fn with_heading_band<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let band = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().top();
    let left = ui.cursor().left();
    let inner = add(ui);
    // In a framed list the band runs to the list's inner edge, as its rows do (window rule 10).
    let right = list_right(ui).map_or(ui.min_rect().right() + SP_XS, |r| r.max(ui.min_rect().right()));
    let rect = egui::Rect::from_x_y_ranges(left - SP_XS..=right, top - 2.0..=top + ROW_H);
    ui.painter().set(band, egui::Shape::rect_filled(rect, 0., theme::HEAD));
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1., theme::BORDER));
    inner
}

/// The headings band of a list panel: each title in semibold at its column's left, a thin rule between columns and under the band.
pub fn heading_band(ui: &mut egui::Ui, cols: &[Col]) {
    let cols = held(ui, cols).into_owned();
    headings(ui, &cols);
}

/// The headings over rows of `list_row`, for a list that is not a `list_panel`.
pub fn list_headings(ui: &mut egui::Ui, cols: &[Col]) {
    let cols = listed(ui, cols).into_owned();
    headings(ui, &cols);
}

fn headings(ui: &mut egui::Ui, cols: &[Col]) {
    let (rect, band_response) = ui.allocate_exact_size(egui::vec2(cols_width(cols), ROW_H), egui::Sense::hover());
    // r19: each heading is named for the accessibility tree (it was painted text only, so a test or a screen reader could not find
    // "Project ID/Baseline ID" or "Select Projects" on a screen); one hover-only widget per heading, over its cell.
    {
        let mut x = rect.left();
        for (i, col) in cols.iter().enumerate() {
            let cell = egui::Rect::from_x_y_ranges(x..=x + col.width, rect.y_range());
            let name = tr(col.title).to_owned();
            if !name.trim().is_empty() {
                ui.interact(cell, band_response.id.with(("heading", i)), egui::Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name.clone()));
            }
            x += col.width;
        }
    }
    let painter = ui.painter();
    // Over the scroll bar's strip too, to the panel's edge (window rule 10).
    let band = egui::Rect::from_x_y_ranges(rect.left()..=ui.max_rect().right().max(rect.right()), rect.y_range());
    painter.rect_filled(band, 0., theme::HEAD);
    painter.line_segment([band.left_bottom(), band.right_bottom()], Stroke::new(1., theme::BORDER));
    let mut x = rect.left();
    for (i, col) in cols.iter().enumerate() {
        let cell = egui::Rect::from_x_y_ranges(x..=x + col.width, rect.y_range());
        paint_cell_text(painter, cell, cell.left() + SP_SM, cell.center().y, tr(col.title), theme::semibold(theme::BODY), theme::INK);
        x += col.width;
        if i + 1 < cols.len() {
            painter.line_segment([egui::pos2(x, rect.top() + 3.), egui::pos2(x, rect.bottom() - 3.)], Stroke::new(1., theme::BORDER));
        }
    }
}

/// Paints one cell's text from `left` at height `y`, shortened to the cell with "…" where it does not fit (r28 walk B2:
/// names were cut flat at the column's edge, and nothing showed the rest). True when it was shortened, so the row can show
/// it whole on hover ([`hover_whole`]).
pub fn paint_cell_text(painter: &egui::Painter, cell: egui::Rect, left: f32, y: f32, text: &str, font: egui::FontId, colour: Color32) -> bool {
    let room = cell.right() - SP_XS - left;
    // Two points of slack: text the cell clipped by a pixel before stays whole (the clip still holds it to the cell).
    let shown = crate::table::elide(painter, text, &font, room + 2.);
    let cut = shown != text;
    painter.with_clip_rect(cell.shrink2(egui::vec2(SP_XS, 0.))).text(egui::pos2(left, y), egui::Align2::LEFT_CENTER, shown, font, colour);
    cut
}

/// The whole text of the shortened cell under the pointer, as the row's hover text (each `cuts` entry: the cell and its
/// whole text).
pub fn hover_whole(ui: &egui::Ui, response: egui::Response, cuts: &[(egui::Rect, String)]) -> egui::Response {
    if !response.hovered() || cuts.is_empty() {
        return response;
    }
    match ui.ctx().pointer_hover_pos().and_then(|p| cuts.iter().find(|(cell, _)| cell.contains(p))) {
        Some((_, whole)) => response.on_hover_text(whole.clone()),
        None => response,
    }
}

/// One row of a list panel: the whole row is the click area; the selected row takes the selection fill, a hovered one the tint.
/// The first cell carries `icon` before its text; a cell's text too long for its column ends in "…" and shows whole on
/// hover. Read `clicked` / `double_clicked`.
pub fn list_row(ui: &mut egui::Ui, cols: &[Col], selected: bool, icon: Option<IconId>, cells: &[&str]) -> egui::Response {
    let inked: Vec<(&str, Color32)> = cells.iter().map(|c| (*c, theme::INK)).collect();
    list_row_tinted(ui, cols, selected, icon, &inked)
}

/// As [`list_row`], each cell in its own text colour (Window Analysis: a delay in LATE_TEXT, a gain in GAIN_TEXT); a
/// colour is always one of the theme's tokens.
pub fn list_row_tinted(ui: &mut egui::Ui, cols: &[Col], selected: bool, icon: Option<IconId>, tinted: &[(&str, Color32)]) -> egui::Response {
    let cols = &*listed(ui, cols);
    let cells: Vec<&str> = tinted.iter().map(|(c, _)| *c).collect();
    let tinted = &joined(tinted, cols.len());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(cols_width(cols), ROW_H), egui::Sense::click());
    let painter = ui.painter();
    if selected {
        theme::paint_selected(painter, rect);
    } else if response.hovered() {
        painter.rect_filled(rect, 0., theme::BLUE_TINT);
    }
    // The reference's grid lines: a rule under every row and between the columns.
    painter.line_segment([egui::pos2(rect.left(), rect.bottom() - 0.5), egui::pos2(rect.right(), rect.bottom() - 0.5)], Stroke::new(1., theme::GRID_LINE));
    let mut cuts: Vec<(egui::Rect, String)> = vec![];
    let mut x = rect.left();
    for (i, col) in cols.iter().enumerate() {
        if i > 0 {
            painter.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], Stroke::new(1., theme::GRID_LINE));
        }
        let cell = egui::Rect::from_x_y_ranges(x..=x + col.width, rect.y_range());
        let mut left = cell.left() + SP_SM;
        if i == 0
            && let Some(icon) = icon
        {
            let at = egui::Rect::from_center_size(egui::pos2(left + ICON / 2., cell.center().y), egui::vec2(ICON, ICON));
            icons::paint(painter, at, icon, true);
            left += ICON + SP_XS;
        }
        if let Some((text, colour)) = tinted.get(i)
            && paint_cell_text(painter, cell, left, cell.center().y, text, theme::font(theme::BODY), *colour)
        {
            cuts.push((cell, text.trim().to_owned()));
        }
        x += col.width;
    }
    let response = hover_whole(ui, response, &cuts);
    let name = cells.join(", ");
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name.clone()));
    response
}

/// What a list panel reported: the Display bar (to hang its menu on) and what the rows returned.
pub struct Panel<R> {
    pub display: Option<egui::Response>,
    /// Where the rows stand on the screen, for what an empty list offers instead of them.
    pub room: egui::Rect,
    pub inner: R,
}

/// The reference's list panel: a white panel with a thin border, the Display bar along its top (when `display` is given), the
/// headings band, then the rows in their own scroll area; `height` tall in all and as wide as the columns. With no rows to show,
/// `empty` (when given) is written in the rows' area, never above the panel.
pub fn list_panel<R>(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    cols: &[Col],
    height: f32,
    display: Option<&str>,
    empty: Option<&str>,
    rows: impl FnOnce(&mut egui::Ui) -> R,
) -> Panel<R> {
    let cols = &*listed(ui, cols);
    let width = cols_width(cols);
    let salt = egui::Id::new(("kit-list-panel", salt));
    // Window rule 10: the scroll bar's own strip right of the columns (solid, never over the rows).
    let bar = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin + ui.spacing().scroll.bar_outer_margin;
    egui::Frame::new()
.stroke(Stroke::new(1., theme::BORDER))
.fill(theme::CANVAS)
.show(ui, |ui| {
            // The panel stacks top to bottom whatever its parent's layout (a list window lays the panel and the column across).
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(width + bar);
                ui.set_height(height);
                ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
                let top = ui.cursor().top();
                let display = display.map(|caption| display_bar(ui, caption, width + bar));
                headings(ui, cols);
                let room = (height - (ui.cursor().top() - top)).max(ROW_H);
                let original = theme::solid_bars(ui);
                let inner = egui::ScrollArea::vertical().id_salt(salt).max_height(room).min_scrolled_height(room).auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_style(original);
                    ui.set_width(width);
                    if let Some(empty) = empty {
                        ui.add_space(SP_SM);
                        ui.horizontal(|ui| {
                            ui.add_space(SP_SM);
                            ui.add(egui::Label::new(egui::RichText::new(told(empty)).color(theme::SECONDARY)).wrap());
                        });
                    }
                    rows(ui)
                });
                Panel { display, room: inner.inner_rect, inner: inner.inner }
            })
.inner
        })
.inner
}

/// Draws only the rows of a long list that are in view, each `ROW_H` tall, and keeps the list as tall as all of them (for the rows
/// of [`list_panel`]).
pub fn rows_in_view(ui: &mut egui::Ui, count: usize, mut row: impl FnMut(&mut egui::Ui, usize)) {
    let (top, clip) = (ui.cursor().top(), ui.clip_rect());
    let first = (((clip.top() - top) / ROW_H).floor().max(0.) as usize).min(count);
    let last = (((clip.bottom() - top) / ROW_H).ceil().max(0.) as usize).clamp(first, count);
    ui.add_space(first as f32 * ROW_H);
    for i in first..last {
        row(ui, i);
    }
    ui.add_space((count - last) as f32 * ROW_H);
}

/// A list window's body: the list panel (at least `visible` rows tall, and as tall as the command column) at the left, the
/// command column at the right, one gap between them, both from the same top. Returns what the panel and the column returned.
#[allow(clippy::too_many_arguments)]
pub fn list_window<R, C>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    cols: &[Col],
    visible: usize,
    display: Option<&str>,
    empty: Option<&str>,
    rows: impl FnOnce(&mut egui::Ui) -> R,
    column: impl FnOnce(&mut Column) -> C,
) -> (Panel<R>, C) {
    let key = egui::Id::new(("kit-list-window", id));
    let column_h: f32 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(0.);
    let bars = if display.is_some() { 2. } else { 1. };
    let height = (ROW_H * (visible as f32 + bars) + 2.).max(column_h);
    beside(ui, |ui| {
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        let panel = list_panel(ui, key, cols, height, display, empty, rows);
        // The window's command column is the kit's one (one width for every button in it).
        let col = ui.vertical(|ui| command_column(ui, column));
        let h = col.response.rect.height();
        if (h - column_h).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(key, h));
            ui.ctx().request_discard("kit list window height");
        }
        (panel, col.inner)
    })
.inner
}

/// A group row of a list panel (the reference's "Global" band over its layouts): the expand / collapse box, the caption in
/// semibold on the band colour, the width of the panel. A click on the row folds or unfolds the group: read `clicked`.
pub fn list_group_row(ui: &mut egui::Ui, cols: &[Col], caption: &str, closed: bool) -> egui::Response {
    let cols = &*listed(ui, cols);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(cols_width(cols), ROW_H), egui::Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 0., if response.hovered() { theme::BLUE_TINT } else { theme::GROUP });
    let boxed = egui::Rect::from_center_size(egui::pos2(rect.left() + SP_SM + 5., rect.center().y), egui::vec2(9., 9.));
    painter.rect_filled(boxed, 0., theme::CANVAS);
    painter.rect_stroke(boxed, 0., Stroke::new(1., theme::SECONDARY), egui::StrokeKind::Inside);
    painter.line_segment([egui::pos2(boxed.left() + 2., boxed.center().y), egui::pos2(boxed.right() - 2., boxed.center().y)], Stroke::new(1., theme::INK));
    if closed {
        painter.line_segment([egui::pos2(boxed.center().x, boxed.top() + 2.), egui::pos2(boxed.center().x, boxed.bottom() - 2.)], Stroke::new(1., theme::INK));
    }
    painter.text(egui::pos2(boxed.right() + SP_SM, rect.center().y), egui::Align2::LEFT_CENTER, caption, theme::semibold(theme::BODY), theme::INK);
    let name = caption.to_owned();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, if closed { trs(format!("Expand {name}")) } else { trs(format!("Collapse {name}")) }));
    response
}

/// A framed section of a window, the reference's: its caption on a band along the top ("Display Options", "Group By"), then
/// its content with the inner margin, `width` wide.
pub fn band_section<R>(ui: &mut egui::Ui, caption: &str, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = within(ui, width);
    egui::Frame::new()
.stroke(Stroke::new(1., theme::BORDER))
.fill(theme::CANVAS)
.show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(width - 2.);
                ui.spacing_mut().item_spacing.y = 0.;
                display_bar(ui, caption, width - 2.);
                egui::Frame::new()
.inner_margin(egui::Margin { left: SP_SM as i8, right: SP_SM as i8, top: SP_XS as i8, bottom: SP_XS as i8 })
.show(ui, |ui| {
                        let inner = width - 2. - 2. * SP_SM;
                        ui.set_width(inner);
                        ui.spacing_mut().item_spacing.y = SP_XS;
                        let left = ui.max_rect().left();
                        with_fill(ui, left, inner, add)
                    })
.inner
            })
.inner
        })
.inner
}

/// A command button with its standard icon before its caption (the reference puts one on every command: Add, Delete, Close,
/// Cancel, Apply, Copy, Paste, Modify..., Help,...; `icon_for`), the one source of every such button in SAM (r17); a caption with
/// no standard icon is a plain button. The caption never wraps.
pub fn cmd(caption: &str) -> egui::Button<'static> {
    let text = egui::WidgetText::from(crate::lang::button(caption).into_owned());
    match icon_for(caption) {
        Some(icon) => egui::Button::new((icons::atom(icon, ICON), text)).wrap_mode(egui::TextWrapMode::Extend),
        None => egui::Button::new(text),
    }
}


// ---- Window rules 8 and 9: sizes come from content, fills claim no width, one alignment column ----

/// The one inner padding of every box, list and row (window rule 8).
pub const PAD: f32 = SP_SM;

fn fill_key(ui: &egui::Ui) -> egui::Id {
    egui::Id::new(("kit-fill", ui.layer_id()))
}

/// Called by the dialog frame before it draws a body: the body's left edge and its natural width as measured the frame
/// before (the widest real control: fills claim none), for the parts that fill (`rule`, right-aligned footers).
pub fn set_fill(ui: &egui::Ui, left: f32, width: f32) {
    ui.ctx().data_mut(|d| d.insert_temp(fill_key(ui), (left, width)));
}

/// The right edge a filling part reaches in this window: its content's width when the frame knows it, else None (the
/// first frame: a fill then takes no room at all, so it can never make the window wider than its controls).
pub fn fill_right_known(ui: &egui::Ui) -> Option<f32> {
    ui.ctx()
.data(|d| d.get_temp::<(f32, f32)>(fill_key(ui)))
.filter(|(_, w)| *w > 0.)
.map(|(left, w)| (left + w).min(ui.max_rect().right()).max(ui.min_rect().right()))
}

/// The right edge a painted line reaches (it claims no width, so it can never feed back into the window's size): in the
/// dialog's body itself, its measured content even past the text measure (a wide row: Workspace Status' lines stopped at
/// 460 points under rows of 560); in a narrower ui (a column beside others, a box), that ui's own edge as for every fill.
fn line_right(ui: &egui::Ui) -> f32 {
    let known = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(fill_key(ui))).filter(|(_, w)| *w > 0.);
    match known {
        Some((left, w)) if ui.max_rect().right() >= left + crate::layout::TEXT_MEASURE - 8. => (left + w).max(ui.min_rect().right()),
        _ => fill_right(ui),
    }
}

/// The width a list or box takes to fill its top-to-bottom column (window rule 8): the column's width as it measured the frame
/// before (the widest of what it holds), at least `floor`. Taking exactly that never widens the column.
pub fn column_fill(ui: &egui::Ui, floor: f32) -> f32 {
    let before = ui.response().rect;
    if ui.layout().main_dir().is_vertical() && before.is_finite() {
        // Never past the room the column gives (a column that set its own width; r18: Group and Sort's sections grew without it).
        // What the column already holds this frame (a grid above, drawn past the room) counts as room.
        (before.right().min(ui.max_rect().right().max(ui.min_rect().right())) - ui.cursor().left()).max(floor)
    } else {
        floor
    }
}

/// Runs `add` with the fill edge at `left + width`, a box's inner edge, so the lines, footers and boxes inside a box stop at
/// it; the window's edge comes back afterwards (window rule 10).
pub fn with_fill<R>(ui: &mut egui::Ui, left: f32, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let key = fill_key(ui);
    let saved = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(key));
    set_fill(ui, left, width);
    let out = add(ui);
    ui.ctx().data_mut(|d| match saved {
        Some(v) => {
            d.insert_temp(key, v);
        }
        None => {
            d.remove::<(f32, f32)>(key);
        }
    });
    out
}

/// The right edge a line or band reaches: the content's width in a dialog, else the room it has (panes, menus).
pub fn fill_right(ui: &egui::Ui) -> f32 {
    fill_right_known(ui).unwrap_or_else(|| ui.max_rect().right())
}

/// Names a number box whose caption sits beside it rather than tied to it ("Do not exceed [2] lines per row"), so a screen
/// reader announces what it is and its value, greyed or not (r19 test pass: the greyed boxes had no name at all).
pub fn name_number(response: &egui::Response, name: &str, value: f64) {
    let (enabled, name) = (response.enabled(), name.to_owned());
    response.widget_info(move || {
        let mut info = egui::WidgetInfo::new(egui::accesskit::Role::SpinButton);
        info.enabled = enabled;
        info.label = Some(name.clone());
        info.value = Some(value);
        info
    });
}

/// A separator line that never makes its window wider (window rule 8): across the content's width, taking only its height.
/// In a left-to-right row it is the usual upright separator.
pub fn rule(ui: &mut egui::Ui) -> egui::Response {
    if ui.layout().main_dir().is_horizontal() {
        return ui.separator();
    }
    let height = (ui.spacing().item_spacing.y * 2.).max(6.);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(0., height), egui::Sense::hover());
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(ui.max_rect().left()..=line_right(ui), rect.center().y, stroke);
    response
}

/// Lays `parts` out from the row's left, then `right` so that it ends at the content's right edge (a footer's Help and
/// Close, a wizard's Prev, Next and Finish), without claiming more width than the parts need (window rule 8).
pub fn split_row(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right_width: f32, right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        left(ui);
        let gap = ui.spacing().item_spacing.x * 4.;
        let at = fill_right_known(ui).map_or(gap, |edge| (edge - ui.cursor().left() - right_width).max(gap));
        ui.add_space(at);
        right(ui);
    });
}

fn align_key(ui: &egui::Ui) -> egui::Id {
    egui::Id::new(("kit-align", ui.layer_id()))
}

/// The width of alignment column `col` in this window (window rule 9): the widest content any row put in it the frame
/// before, or `natural` while that is wider; `natural` is recorded for the next frame.
fn align_width(ui: &egui::Ui, col: usize, natural: f32) -> f32 {
    // The widest cell the window has put in this column (kept for the window's layer while it stays open): every row then takes
    // that width, so the columns hold from the first row drawn to the last (a per-frame measure did not carry between frames in
    // every run and left each row at its own width).
    let key = align_key(ui);
    ui.ctx().data_mut(|d| {
        let mut widths: Vec<f32> = d.get_temp(key).unwrap_or_default();
        if widths.len() <= col {
            widths.resize(col + 1, 0.);
        }
        widths[col] = widths[col].max(natural.ceil());
        let width = widths[col];
        d.insert_temp(key, widths);
        width
    })
}

/// One cell of a window's alignment column `col` (window rule 9): as wide as that column's widest cell in any box of the
/// window, its content at the left. A caption, a leading radio button, a field or the words after it each sit in their
/// column, so every box's rows line up.
pub fn align_cell<R>(ui: &mut egui::Ui, col: usize, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let height = ui.spacing().interact_size.y;
    let known = align_width(ui, col, 0.);
    let (inner, natural) = ui
.allocate_ui_with_layout(egui::vec2(known.max(1.), height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let r = add(ui);
            let natural = ui.min_rect().width();
            // Up to the column's width by exactly what is missing (set_min_width in a left-to-right row adds the width after
            // the content instead, which made every cell its content plus the column).
            if known > natural {
                ui.add_space(known - natural);
            }
            (r, natural)
        })
.inner;
    align_width(ui, col, natural);
    inner
}

/// A caption in alignment column 0 (window rule 9).
pub fn label_cell(ui: &mut egui::Ui, text: &str) -> egui::Response {
    align_cell(ui, 0, |ui| ui.label(told(text)))
}

// look at how floaty this looks") ----

/// A tabbed page as the reference draws one (window rule 12): the tab strip, and under it the page in one frame that the
/// chosen tab opens onto, its content inside the kit's padding. `current` is the chosen tab's index; returns what `page` did.
pub fn tab_page<R>(ui: &mut egui::Ui, captions: &[&str], current: &mut usize, page: impl FnOnce(&mut egui::Ui, usize) -> R) -> R {
    // The page is as wide as its column (a grid above it, as in Bars), never narrower than its tabs (r18 walk: Bars' page stopped
    // 90 points short of the grid over it).
    let column = column_fill(ui, 0.);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let strip = row(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (i, caption) in captions.iter().enumerate() {
                if theme::tab(ui, *current == i, caption).clicked() {
                    *current = i;
                }
            }
        });
        let shown = *current;
        let frame = egui::Frame::new()
.stroke(Stroke::new(1., theme::BORDER))
.fill(theme::CANVAS)
.inner_margin(egui::Margin::same(PAD as i8))
.show(ui, |ui| {
                ui.set_min_width((strip.response.rect.width() - 2. * PAD).max(column - 2. * PAD - 3.).max(0.));
                ui.spacing_mut().item_spacing.y = SP_XS;
                page(ui, shown)
            });
        // The chosen tab opens onto the page: no frame line under it.
        let _ = frame.response;
        frame.inner
    })
.inner
}

/// The framed page under a tab strip the caller drew just before it (window rule 12, for windows whose tabs are not drawn by
/// `tab_page`): the frame meets the strip, is as wide as its column (a list or grid above it, never narrower than the
/// strip), and holds `add` inside the kit's padding.
pub fn tab_body<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let column = column_fill(ui, 0.);
    ui.add_space(-ui.spacing().item_spacing.y);
    egui::Frame::new()
.stroke(Stroke::new(1., theme::BORDER))
.fill(theme::CANVAS)
.inner_margin(egui::Margin::same(PAD as i8))
.show(ui, |ui| {
            ui.set_min_width((column - 2. * PAD - 3.).max(0.));
            ui.spacing_mut().item_spacing.y = SP_XS;
            add(ui)
        })
.inner
}

/// Draws `add` with the reference's flat cells (window rule 11): inside a table a text box, drop-down or check box has no
/// rounded frame of its own, only the table's lines; the field shows its frame while it is being edited.
pub fn flat_cells<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
            w.bg_stroke = Stroke::NONE;
            w.weak_bg_fill = Color32::TRANSPARENT;
            w.bg_fill = Color32::TRANSPARENT;
            w.corner_radius = egui::CornerRadius::ZERO;
        }
        for w in [&mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = egui::CornerRadius::ZERO;
        }
        ui.spacing_mut().interact_size.y = ROW_H - 4.;
        ui.spacing_mut().button_padding.y = 1.;
        add(ui)
    })
.inner
}

/// A check box in a table cell (window rule 11): the box drawn plainly with the table's line colour and the tick in ink, so it
/// shows in a flat cell where a widget's own frame is taken away. Returns the response (changed when clicked).
pub fn cell_check(ui: &mut egui::Ui, on: &mut bool, name: &str) -> egui::Response {
    let side = ROW_H - 9.;
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let painter = ui.painter();
    painter.rect(rect, 1., theme::CANVAS, Stroke::new(1., if response.hovered() { theme::BLUE } else { theme::BORDER }), egui::StrokeKind::Inside);
    if *on {
        let r = rect.shrink(3.);
        painter.line(vec![egui::pos2(r.left(), r.center().y), egui::pos2(r.left() + r.width() * 0.4, r.bottom()), egui::pos2(r.right(), r.top())], Stroke::new(1.6, theme::INK));
    }
    let checked = *on;
    let name = name.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, name.clone()));
    response
}

/// One row of a table of cells (window rule 11): each cell its column's width and the kit's compact row height, its content
/// drawn flat at the cell's left with the padding, the table's lines between the cells and under the row, the whole row taking
/// the selection fill. `cell` draws column `i`'s content.
pub fn table_row(ui: &mut egui::Ui, cols: &[Col], selected: bool, mut cell: impl FnMut(&mut egui::Ui, usize)) -> egui::Response {
    let cols = &*held(ui, cols);
    let width = cols_width(cols);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, ROW_H), egui::Sense::click());
    let painter = ui.painter().clone();
    if selected {
        theme::paint_selected(&painter, rect);
    }
    let mut x = rect.left();
    for (i, col) in cols.iter().enumerate() {
        let cell_rect = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(col.width, ROW_H));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
.id_salt(("kit-table-cell", i))
.max_rect(cell_rect.shrink2(egui::vec2(SP_XS, 1.)))
.layout(egui::Layout::left_to_right(egui::Align::Center)),
);
        child.set_clip_rect(cell_rect.intersect(ui.clip_rect()));
        flat_cells(&mut child, |ui| cell(ui, i));
        x += col.width;
        if i + 1 < cols.len() {
            painter.line_segment([egui::pos2(x - 0.5, rect.top()), egui::pos2(x - 0.5, rect.bottom())], Stroke::new(1., theme::GRID_LINE));
        }
    }
    painter.line_segment([egui::pos2(rect.left(), rect.bottom() - 0.5), egui::pos2(rect.right(), rect.bottom() - 0.5)], Stroke::new(1., theme::GRID_LINE));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_s_bar_fills_its_rows() {
        let rows = |across: f32, wants: &[f32]| { let (places, rows) = bar_rows(across, wants); let mut count = vec![0; rows]; for (row, left, width) in &places { count[*row] += 1; assert!(*left >= 0. && left + width <= across + 0.1, "{left} {width}"); } count };
        assert_eq!(rows(374., &[80., 90., 85.]), [3]);
        assert_eq!(rows(374., &[80., 90., 85., 70.]), [2, 2]);
        assert_eq!(rows(374., &[110., 90., 150., 100., 210., 90., 90.]), [3, 2, 2]);
        assert_eq!(rows(374., &[900., 90.]), [1, 1]);
        assert_eq!(rows(828., &[110.; 6]), [6]);
        assert_eq!(rows(374., &[80.]), [1]);
    }

    #[test]
    fn a_command_keeps_its_icon_in_every_language() {
        for language in crate::lang::LANGUAGES {
            crate::lang::speak(language.code);
            assert_eq!([icon_for("&Close"), icon_for("Cancel"), icon_for("&Help")], [Some(IconId::CloseAll), Some(IconId::Cancel), Some(IconId::Help)], "{}", language.code);
        }
        crate::lang::speak("en");
    }
}
