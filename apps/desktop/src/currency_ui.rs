//! Admin > Currencies and Units of Measure (ADMINISTRATION-015 part 4), over the one revisioned currency
//! dictionary. Laid out from the 22.12 release's own screens: a grid
//! "Display: Currencies" (Base, Currency ID, Currency Name, Currency Symbol, Exchange Rate) with Add and Delete,
//! detail tabs General and Appearance, and "Display: Units of Measure" (Unit Abbreviation, Unit Name) with Add,
//! Delete, Shift up and Shift down. The standard behaviour keeps the units list under Admin Categories; SAM shows it there too
//! (`units_tab`, screenblk), in this window (a second tab), and opens it directly from Admin > Units of Measure.
//! Standalone, the dialog reads and saves the local workspace; with a shared project open it uses SAM's own server
//! (any account reads; only a server administrator reviews and commits). Every change goes through Review Changes.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::footer_enabled};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::{currencies::{self, Preview, Request}, lan::PreviewCommit};
use sam_domain::currencies::{
    Change, Currency, Dictionary, Saved, Unit, MAX_CURRENCIES, MAX_UNITS,
};

/// The Appearance tab's lists in the order the 25.12 release shows them:
/// Decimal symbol, Number of decimal places, Digit grouping symbol, Positive and Negative currency format.
pub const COMPAT_DECIMAL_SYMBOLS: [&str; 2] = [",", "."];
pub const COMPAT_DECIMAL_PLACES: [u8; 3] = [0, 1, 2];
pub const COMPAT_GROUPING_SYMBOLS: [&str; 2] = [",", "."];
pub const COMPAT_POSITIVE_ORDER: [&str; 4] = ["$ 1.1", "$1.1", "1.1 $", "1.1$"];
pub const COMPAT_NEGATIVE_ORDER: [&str; 16] = [
    "$ 1.1-", "$ -1.1", "-$ 1.1", "$1.1-", "$-1.1", "-$1.1", "($ 1.1)", "($1.1)", "(1.1 $)", "(1.1$)", "1.1 $-", "1.1- $",
    "-1.1 $", "1.1$-", "1.1-$", "-1.1$",
];

use crate::jobs::wait;
use sam_lan_client::Client;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Page { Currencies, Units }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Detail { General, Appearance }

enum Operation {
    Read,
    Preview(Request),
    Commit(PreviewCommit<Request>),
}

enum Reply {
    Read(Result<Saved, String>),
    Preview(Result<Preview, String>),
    Commit(Result<Saved, String>),
}

fn start(ctx: &egui::Context, origin: String, operation: Operation) -> Result<Receiver<Reply>, String> {
    crate::jobs::spawn("sam-currencies", ctx, crate::jobs::job!(move {
        let reply = match Client::from_env(&origin) {
            Err(error) => match operation {
                Operation::Read => Reply::Read(Err(error)),
                Operation::Preview(_) => Reply::Preview(Err(error)),
                Operation::Commit(_) => Reply::Commit(Err(error)),
            },
            Ok(client) => match operation {
                Operation::Read => Reply::Read(wait!(client.currencies_read()).map_err(|e| e.to_string())),
                Operation::Preview(request) => Reply::Preview(
                    wait!(client.admin_post("/api/v1/admin/currencies-preview", &request)).map_err(|e| e.to_string())),
                Operation::Commit(commit) => Reply::Commit(
                    wait!(client.admin_post::<serde_json::Value>("/api/v1/admin/currencies", &commit)).map_err(|e| e.to_string())
.and_then(|v| serde_json::from_value::<Saved>(v["after"].clone())
.map_err(|_| "The server returned an unexpected answer. Read the currencies again.".to_string()))),
            },
        };
        reply
    })).map_err(|error| format!("Could not start the Currencies request: {error}"))
}

#[derive(Debug)]
struct Review {
    request: Request,
    sha: String,
    lines: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Currencies {
    /// The SAM server when a shared project is open; None for the local workspace.
    origin: Option<String>,
    started: bool,
    saved: Option<Saved>,
    draft: Option<Dictionary>,
    page: Page,
    detail: Detail,
    selected: Option<usize>,
    unit_selected: Option<usize>,
    review: Option<Review>,
    waiting: Option<Receiver<Reply>>,
    committing: bool,
    note: Option<String>,
    display: Display,
}

/// The standard "Display: Currencies" button menu. Find looks for text in a
/// currency's ID, name or symbol and selects it; Print Preview lists the rows as they would print.
#[derive(Debug, Default)]
pub(crate) struct Display {
    pub(crate) find: String,
    pub(crate) find_open: bool,
    pub(crate) preview: bool,
}

impl Display {
    /// The index of the next currency (after `from`, wrapping) whose ID, name or symbol holds the find text.
    pub(crate) fn next_match(&self, d: &Dictionary, from: Option<usize>) -> Option<usize> {
        let word = self.find.trim().to_lowercase();
        if word.is_empty() || d.currencies.is_empty() { return None; }
        let count = d.currencies.len();
        let start = from.map_or(0, |i| i + 1);
        (0..count).map(|n| (start + n) % count).find(|&i| {
            let c = &d.currencies[i];
            [&c.id, &c.name, &c.symbol].iter().any(|text| text.to_lowercase().contains(&word))
        })
    }
}

/// The exchange rate text for the old base after another currency becomes the base: one old base unit is
/// worth 1 / (new-base rate) of the new base, rounded to the six places a rate holds. None when it cannot be made.
fn reciprocal(rate: &str) -> Option<String> {
    let (whole, fraction) = rate.split_once('.').unwrap_or((rate, ""));
    if fraction.len() > 6 || whole.is_empty() && fraction.is_empty() { return None; }
    let digits = |t: &str| t.chars().all(|c| c.is_ascii_digit());
    if !digits(whole) || !digits(fraction) { return None; }
    let micro = whole.parse::<u128>().unwrap_or(0).checked_mul(1_000_000)?
        + format!("{fraction:0<6}").parse::<u128>().ok()?;
    if micro == 0 { return None; }
    let result = (1_000_000_000_000u128 + micro / 2) / micro;
    if result == 0 { return None; }
    let (w, f) = (result / 1_000_000, result % 1_000_000);
    let f = format!("{f:06}");
    let f = f.trim_end_matches('0');
    Some(if f.is_empty() { w.to_string() } else { format!("{w}.{f}") })
}

/// Make `index` the base: its rate becomes 1 and the old base takes the reciprocal of the new base's old rate.
fn set_base(d: &mut Dictionary, index: usize) {
    let Some(new) = d.currencies.get(index).map(|c| c.id.clone()) else { return };
    if new == d.base { return; }
    let old = std::mem::replace(&mut d.base, new);
    let new_rate = std::mem::replace(&mut d.currencies[index].exchange_rate, "1".into());
    if let (Some(rate), Some(o)) = (reciprocal(&new_rate), d.currencies.iter_mut().find(|c| c.id == old)) {
        o.exchange_rate = rate;
    }
}

fn unique(taken: impl Fn(&str) -> bool, stem: &str) -> String {
    (1..).map(|n| format!("{stem}{n}")).find(|c| !taken(c)).unwrap_or_default()
}

impl Currencies {
    pub(crate) fn new(origin: Option<String>, page: Page) -> Self {
        Self { origin, started: false, saved: None, draft: None, page, detail: Detail::General, selected: None,
               unit_selected: None, review: None, waiting: None, committing: false, note: None, display: Display::default() }
    }

    fn request(&self) -> Result<Request, String> {
        let (saved, draft) = self.saved.as_ref().zip(self.draft.as_ref()).ok_or("The currencies are not loaded.")?;
        Ok(Request { change: Change { expected_revision: saved.revision, dictionary: draft.clone() } })
    }

    fn adopt(&mut self, saved: Saved) {
        // The dictionary's symbols reach every amount shown at once (fmtsweep).
        crate::rate_display::set_currencies(&saved.dictionary);
        self.draft = Some(saved.dictionary.clone());
        self.saved = Some(saved);
        self.review = None;
        self.committing = false;
        self.selected = Some(0);
        self.unit_selected = None;
    }

    fn begin(&mut self, ctx: &egui::Context, operation: Operation) -> Result<(), String> {
        let origin = self.origin.clone().ok_or("No SAM server is open.")?;
        self.waiting = Some(start(ctx, origin, operation)?);
        Ok(())
    }

    fn receive(&mut self, reply: Reply) -> Result<String, String> {
        match reply {
            Reply::Read(result) => {
                self.adopt(result?);
                Ok(if self.page == Page::Units { "Units of measure loaded." } else { "Currencies loaded." }.into())
            }
            Reply::Preview(result) => {
                let preview = result.map_err(|e| { self.review = None; e })?;
                self.review = Some(Review { request: self.request()?, sha: preview.preview_sha256, lines: preview.lines });
                Ok("Review the changes, then confirm them.".into())
            }
            Reply::Commit(result) => {
                self.review = None;
                self.committing = false;
                let saved = result?;
                let revision = saved.revision;
                self.adopt(saved);
                Ok(format!("Currencies saved."))
            }
        }
    }

    /// The local workspace's answer, or the start of the server request. `Some` is an immediate result.
    fn run(&mut self, app: &mut App, ctx: &egui::Context, operation: Operation) -> Option<Result<String, String>> {
        if self.origin.is_some() {
            return self.begin(ctx, operation).err().map(Err);
        }
        let Some(store) = app.store.as_mut() else { return Some(Err("No workspace is open.".into())) };
        let reply = match operation {
            Operation::Read => Reply::Read(currencies::read(store)),
            Operation::Preview(request) => Reply::Preview(currencies::preview(store, &request)),
            Operation::Commit(commit) => Reply::Commit(currencies::commit_in_workspace(store, commit)),
        };
        let result = self.receive(reply);
        if result.is_err() { self.committing = false; }
        Some(result)
    }

    /// The server's answer when one has come, and the first read. False while a request is still out (the caller
    /// draws nothing else this frame).
    fn poll(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, outcome: &mut Option<Result<String, String>>) -> bool {
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    let result = self.receive(reply);
                    if result.is_err() { self.committing = false; }
                    *outcome = Some(result);
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Contacting the SAM server…"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.review = None;
                    self.committing = false;
                    *outcome = Some(Err("The Currencies request stopped. Open Currencies again.".into()));
                }
            }
        }
        if !self.started {
            self.started = true;
            if let Some(result) = self.run(app, ctx, Operation::Read) { *outcome = Some(result); }
            if self.waiting.is_some() { return false; }
        }
        true
    }

    /// Admin > Admin Categories > Units of Measure (screenblk): The standard behaviour keeps the units list on that tab, so the tab shows this
    /// dictionary's units in the standard layout, with the currency dictionary's own Review Changes and Discard Changes under
    /// them (Admin Categories' own changes keep theirs on the other tabs).
    pub(crate) fn units_tab(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> Option<Result<String, String>> {
        let mut outcome = None;
        if !self.poll(app, ui, ctx, &mut outcome) {
            return outcome;
        }
        let mut operation = None;
        if let Some((lines, sha, reviewed)) = self.review.as_ref().map(|r| (r.lines.clone(), r.sha.clone(), r.request.clone())) {
            crate::theme::strong(ui, tr("Review Changes: Units of Measure"));
            egui::ScrollArea::vertical().id_salt("units-review").max_height(300.).show(ui, |ui| {
                for line in &lines { ui.label(told(line)); }
            });
            crate::kit::row(ui, |ui| {
                if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Confirm"), |ui: &mut eframe::egui::Ui| ui.add_enabled(!self.committing, crate::kit::cmd("Confirm"))).clicked() {
                    self.committing = true;
                    operation = Some(Operation::Commit(PreviewCommit { request: reviewed, preview_sha256: sha }));
                }
                if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() { self.review = None; }
            });
        } else if let Some(draft) = self.draft.as_mut() {
            units_page(ui, draft, &mut self.unit_selected, None);
            if self.changed() {
                crate::kit::row(ui, |ui| {
                    if ui.add(crate::kit::cmd("Review Changes…")).clicked() {
                        match self.request() {
                            Ok(request) => operation = Some(Operation::Preview(request)),
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                    if ui.add(crate::kit::cmd("Discard Changes")).clicked() {
                        self.draft = self.saved.as_ref().map(|s| s.dictionary.clone());
                        self.unit_selected = None;
                    }
                });
            }
        } else {
            ui.label(tr("The units could not be read. Close this window and open it again."));
        }
        if let Some(operation) = operation {
            if let Some(result) = self.run(app, ctx, operation) { outcome = Some(result); }
        }
        outcome
    }

    /// Unsaved units in the Admin Categories tab.
    pub(crate) fn changed(&self) -> bool {
        self.saved.as_ref().zip(self.draft.as_ref()).is_some_and(|(s, d)| s.dictionary != *d)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, if self.page == Page::Currencies { "Currencies" } else { "Units Of Measure" });
        let mut outcome = None;
        if !self.poll(app, ui, ctx, &mut outcome) {
            return (false, outcome);
        }
        // A shared project's cost entries are checked against the dictionary this window last read.
        if self.origin.is_some() {
            if let Some(saved) = &self.saved { app.shared_currencies = (saved.revision > 0).then(|| saved.dictionary.clone()); }
        }
        let mut close = false;
        let mut operation = None;
        if let Some((lines, sha, reviewed)) = self.review.as_ref().map(|r| (r.lines.clone(), r.sha.clone(), r.request.clone())) {
            crate::theme::heading(ui, "Review Changes");
            egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                for line in &lines { ui.label(told(line)); }
            });
            let (confirm, cancel) = footer_enabled(ui, "Confirm", !self.committing);
            if confirm {
                self.committing = true;
                operation = Some(Operation::Commit(PreviewCommit { request: reviewed, preview_sha256: sha }));
            }
            if cancel { self.review = None; }
        } else if self.draft.is_none() {
            ui.label(tr("The currencies could not be read. Close this window and open it again."));
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        } else {
            // Where these are kept, who may change them and the built-in list are in Help (dlg-admin); the standard window names no
            // store and shows no note.
            // The standard Currencies window has no Units of Measure page: Admin > Units of Measure and Admin
            // Categories' Units of Measure tab open the units, so General and Appearance are this window's tabs.
            if let Some(note) = &self.note { ui.small(told(note.clone())); }
            if let Some(draft) = self.draft.as_mut() {
                match self.page {
                    Page::Currencies => currencies_page(ui, draft, &mut self.selected, &mut self.detail, &mut self.note, &mut self.display, &mut close),
                    Page::Units => units_page(ui, draft, &mut self.unit_selected, Some(&mut close)),
                }
            }
            ui.add_space(crate::layout::SP_MD);
            crate::kit::rule(ui);
            let changed = self.saved.as_ref().zip(self.draft.as_ref()).is_some_and(|(s, d)| s.dictionary != *d);
            crate::kit::row(ui, |ui| {
                if ui.add_enabled(changed, crate::kit::cmd("Review Changes…")).clicked() {
                    match self.request() {
                        Ok(request) => operation = Some(Operation::Preview(request)),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
                if ui.add_enabled(changed, crate::kit::cmd("Discard Changes")).clicked() {
                    self.draft = self.saved.as_ref().map(|s| s.dictionary.clone());
                    self.selected = Some(0);
                    self.unit_selected = None;
                    self.note = None;
                }
            });
        }
        if let Some(operation) = operation {
            if let Some(result) = self.run(app, ctx, operation) { outcome = Some(result); }
        }
        (close, outcome)
    }
}

/// The standard Currencies window: the list with its Display: menu and, at its right, the button
/// foot); the General and Appearance tabs below.
#[allow(clippy::too_many_arguments)]
fn currencies_page(ui: &mut egui::Ui, d: &mut Dictionary, selected: &mut Option<usize>, detail: &mut Detail, note: &mut Option<String>, display: &mut Display, close: &mut bool) {
    let mut find_next = ui.input(|i| i.key_pressed(egui::Key::F3));
    if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) { display.find_open = true; }
    crate::kit::display_menu(ui, "Display: Currencies", |ui| {
        if ui.add(crate::kit::cmd("Find...").shortcut_text(crate::menus::key_label("Ctrl+F"))).clicked() { display.find_open = true; ui.close(); }
        if ui.add_enabled(!display.find.trim().is_empty(), crate::kit::cmd("Find Next").shortcut_text(crate::menus::key_label("F3"))).clicked() { find_next = true; ui.close(); }
        if ui.add(crate::kit::cmd("Print Preview")).clicked() { display.preview = true; ui.close(); }
    });
    if display.find_open {
        crate::kit::row(ui, |ui| {
            let caption = ui.label(tr("Find"));
            let edit = ui.add(egui::TextEdit::singleline(&mut display.find).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id);
            if (ui.add(crate::kit::cmd("Find Next")).clicked() || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) && !display.find.trim().is_empty() { find_next = true; }
            if ui.add(crate::kit::cmd("Close Find")).clicked() { display.find_open = false; }
        });
    }
    if find_next {
        match display.next_match(d, *selected) {
            Some(i) => *selected = Some(i),
            None => *note = Some(format!("No currency matches \"{}\".", display.find.trim())),
        }
    }
    if display.preview {
        crate::layout::section(ui, "Print Preview · Currencies", |ui| {
            for c in &d.currencies {
                ui.label(format!("{}{}  {}  {}  {}", if c.id == d.base { "* " } else { "" }, c.id, c.name, c.symbol, c.exchange_rate));
            }
            if ui.add(crate::kit::cmd("Close Preview")).clicked() { display.preview = false; }
        });
    }
    // The standard behaviour opens the list with its first row current, so the General and Appearance tabs show it.
    if selected.is_none() && !d.currencies.is_empty() { *selected = Some(0); }
    let (mut pick, mut make_base) = (None, None);
    let (mut add, mut delete) = (false, false);
    let deletable = selected.filter(|&i| d.currencies.get(i).is_some_and(|c| c.id != d.base));
    crate::kit::beside(ui, |ui| {
    // r18 (window rule 3): a framed list of fixed height, the note under its headings (it sat beside the grid).
    crate::layout::group_frame(ui).show(ui, |ui| {
    crate::kit::set_min_size(ui, egui::vec2(440., 220.));
    egui::ScrollArea::new([crate::kit::in_bar(ui), true]).max_height(220.).max_width(crate::kit::within(ui, 660.)).auto_shrink([false, false]).id_salt("cur-grid-scroll").show(ui, |ui| {
        let _rows = crate::kit::ListRows::begin(ui);
        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("cur-grid").num_columns(5).striped(true).show(ui, |ui| {
            for title in ["Base", "Currency ID", "Currency Name", "Currency Symbol", "Exchange Rate"] { crate::theme::strong(ui, told(title)); }
            ui.end_row();
            for (i, c) in d.currencies.iter().enumerate() {
                let fill = crate::file_grid::RowFill::begin(ui);
                let mut is_base = c.id == d.base;
                if ui.checkbox(&mut is_base, "").on_hover_text(tr("Base currency")).changed() && is_base { make_base = Some(i); }
                let on = *selected == Some(i);
                for text in [c.id.as_str(), c.name.as_str(), c.symbol.as_str(), c.exchange_rate.as_str()] {
                    if fill.cell(ui, on, text).clicked() { pick = Some(i); }
                }
                ui.end_row();
            }
        })).as_grid(ui, "Currencies");
        if d.currencies.is_empty() {
            crate::file_grid::empty_note(ui, "No currencies are defined yet. Add one to price resources in it.");
        }
    });
    });
        ui.vertical(|ui| {
            let size = egui::vec2(108., 25.);
            *close |= crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
            ui.add_space(crate::layout::SP_SM);
            add = crate::dialogs::side_button(ui, d.currencies.len() < MAX_CURRENCIES, crate::kit::cmd("Add").min_size(size)).clicked();
            delete = crate::dialogs::side_button(ui, deletable.is_some(), crate::kit::cmd("Delete").min_size(size)).on_disabled_hover_text(tr("The base currency cannot be deleted.")).clicked();
            ui.add_space(crate::layout::SP_SM);
            crate::dialog_help::column_button(ui, "dlg-admin", size);
        });
    });
    crate::dialog_help::topic_text(ui, "dlg-admin");
    if let Some(i) = pick { *selected = Some(i); }
    if let Some(i) = make_base {
        set_base(d, i);
        *selected = Some(i);
        *note = Some("The base currency changed. Stored amounts are not converted; check each exchange rate before reviewing.".into());
    }
    if add {
        let id = unique(|c| d.knows(c), "CUR");
        d.currencies.push(Currency::new(&id, "New Currency", "$", "1"));
        *selected = Some(d.currencies.len() - 1);
        *detail = Detail::General;
    }
    if delete && let Some(i) = deletable {
        d.currencies.remove(i);
        *selected = Some(i.min(d.currencies.len().saturating_sub(1)));
    }
    crate::kit::rule(ui);
    crate::kit::row(ui, |ui| {
        if crate::theme::tab(ui, *detail == Detail::General, "General").clicked() { *detail = Detail::General; }
        if crate::theme::tab(ui, *detail == Detail::Appearance, "Appearance").clicked() { *detail = Detail::Appearance; }
    });
    // Window rule 12: the details framed under their tabs.
    crate::kit::tab_body(ui, |ui| {
    let Some(i) = selected.filter(|&i| i < d.currencies.len()) else {
        ui.label(tr("Select a currency to see its details."));
        return;
    };
    let was_base = d.currencies[i].id == d.base;
    let old_id = d.currencies[i].id.clone();
    match *detail {
        Detail::General => {
            let c = &mut d.currencies[i];
            crate::layout::form_grid("cur-general").num_columns(2).show(ui, |ui| {
                field(ui, "Currency ID", &mut c.id, 80., true);
                field(ui, "Currency name", &mut c.name, 240., true);
                field(ui, "Currency symbol", &mut c.symbol, 80., true);
                field(ui, "Exchange rate", &mut c.exchange_rate, 120., !was_base);
            });
        }
        Detail::Appearance => {
            let sample = d.format_amount(&old_id, "-1234.5").and_then(|n| d.format_amount(&old_id, "1234.5").map(|p| (p, n)));
            let c = &mut d.currencies[i];
            let a = &mut c.appearance;
            // The standard Appearance tab: five drop-downs with the standard lists, in the standard arrangement (picture
            // Number of decimal places and Digit grouping symbol under it, then a frame titled "$ = Sample currency
            // symbol" with Positive currency format beside Negative currency format. SAM drew one column of five.
            crate::layout::form_grid("cur-appearance").num_columns(2).show(ui, |ui| {
                format_combo(ui, "Decimal symbol", &COMPAT_DECIMAL_SYMBOLS, &mut a.decimal_symbol, 64.);
                ui.vertical(|ui| {
                    let caption = ui.add(egui::Label::new(tr("Number of decimal places")).wrap_mode(egui::TextWrapMode::Extend));
                    egui::ComboBox::from_id_salt("Number of decimal places").selected_text(a.decimal_places.to_string()).width(50.).show_ui(ui, |ui| {
                        for n in COMPAT_DECIMAL_PLACES { ui.selectable_value(&mut a.decimal_places, n, n.to_string()); }
                    }).response.labelled_by(caption.id);
                });
                ui.end_row();
                format_combo(ui, "Digit grouping symbol", &COMPAT_GROUPING_SYMBOLS, &mut a.digit_grouping_symbol, 64.);
                ui.end_row();
            });
            crate::layout::group_frame(ui).show(ui, |ui| {
                ui.label(tr("$ = Sample currency symbol"));
                crate::layout::form_grid("cur-appearance-formats").num_columns(2).show(ui, |ui| {
                    format_combo(ui, "Positive currency format", &COMPAT_POSITIVE_ORDER, &mut a.positive_format, 82.);
                    format_combo(ui, "Negative currency format", &COMPAT_NEGATIVE_ORDER, &mut a.negative_format, 82.);
                    ui.end_row();
                });
            });
            if let Ok((positive, negative)) = sample { ui.label(trs(format!("Sample: {positive}   {negative}"))); }
        }
    }
    if was_base && d.currencies[i].id != old_id { d.base = d.currencies[i].id.clone(); }
    });
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String, width: f32, enabled: bool) {
    let caption = ui.label(told(label));
    ui.add_enabled(enabled, egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, width))).labelled_by(caption.id);
    ui.end_row();
}

/// One of the standard Appearance lists: its caption over it, `width` wide (the standard behaviour: 50 for the symbols, 82 for the formats).
fn format_combo(ui: &mut egui::Ui, label: &str, options: &[&str], value: &mut String, width: f32) {
    ui.vertical(|ui| {
        // The caption on one line over its list, as the standard behaviour draws it (SAM's dump picture: it wrapped to the list's width).
        let caption = ui.add(egui::Label::new(told(label)).wrap_mode(egui::TextWrapMode::Extend));
        egui::ComboBox::from_id_salt(label).selected_text(word(value.clone())).width(width).show_ui(ui, |ui| {
            for option in options { ui.selectable_value(value, (*option).to_string(), word(*option)); }
        }).response.labelled_by(caption.id);
    });
}

/// The standard Units of Measure list: "Display: Units of Measure"
/// over the grid (Unit Abbreviation, Unit Name, edited in place), and Add, Delete, Shift up and Shift down in a column
/// beside it. The standard behaviour opens it with the first unit selected.
fn units_page(ui: &mut egui::Ui, d: &mut Dictionary, selected: &mut Option<usize>, close: Option<&mut bool>) {
    if selected.is_none() && !d.units.is_empty() { *selected = Some(0); }
    let mut pick = None;
    let (mut add, mut delete, mut up, mut down) = (false, false, false, false);
    let len = d.units.len();
    let sel = selected.filter(|&i| i < len);
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            crate::kit::set_width(ui, 297.);
            crate::display_menu::display_menu(ui, "Units of Measure");
            crate::layout::group_frame(ui).show(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(285., 294.));
                egui::ScrollArea::vertical().max_height(294.).id_salt("unit-grid-scroll").show(ui, |ui| {
                    let _rows = crate::kit::ListRows::begin(ui);
                    crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("unit-grid").num_columns(2).striped(true).show(ui, |ui| {
                        crate::theme::strong(ui, tr("Unit Abbreviation"));
                        crate::theme::strong(ui, tr("Unit Name"));
                        ui.end_row();
                        if d.units.is_empty() {
                            ui.label(egui::RichText::new(tr("No units of measure yet. Choose Add to create one.")).color(crate::theme::SECONDARY));
                            ui.end_row();
                        }
                        for (i, unit) in d.units.iter_mut().enumerate() {
                            let a = ui.add(egui::TextEdit::singleline(&mut unit.abbreviation).cell_width(90.)).accessible_name(trs(format!("Unit Abbreviation {}", i + 1)));
                            let n = ui.add(egui::TextEdit::singleline(&mut unit.name).cell_width(160.)).accessible_name(trs(format!("Unit Name {}", i + 1)));
                            if a.has_focus() || n.has_focus() || a.clicked() || n.clicked() { pick = Some(i); }
                            ui.end_row();
                        }
                    })).as_grid(ui, "Units of Measure");
                });
            });
        });
        ui.vertical(|ui| {
            let size = egui::vec2(108., 25.);
            // The same column as every list window: Close first, the commands, then Help.
            if let Some(close) = close { *close |= crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked(); }
            add = crate::dialogs::side_button(ui, len < MAX_UNITS, crate::kit::cmd("Add").min_size(size)).clicked();
            delete = crate::dialogs::side_button(ui, sel.is_some(), crate::kit::cmd("Delete").min_size(size)).clicked();
            up = crate::dialogs::side_button(ui, sel.is_some_and(|i| i > 0), crate::kit::cmd("Shift up").min_size(size)).clicked();
            down = crate::dialogs::side_button(ui, sel.is_some_and(|i| i + 1 < len), crate::kit::cmd("Shift down").min_size(size)).clicked();
            crate::dialog_help::column_button(ui, "dlg-admin", size);
        });
    });
    crate::dialog_help::topic_text(ui, "dlg-admin");
    // The rule for a material's units is in Help (dlg-admin); the standard tab shows no note.
    if pick.is_some() { *selected = pick; }
    if add {
        let abbreviation = unique(|c| d.has_unit(c), "UNIT");
        d.units.push(Unit { abbreviation, name: String::new() });
        *selected = Some(d.units.len() - 1);
    }
    if delete && let Some(i) = sel {
        d.units.remove(i);
        *selected = (!d.units.is_empty()).then(|| i.min(d.units.len() - 1));
    }
    if up && let Some(i) = sel.filter(|&i| i > 0) {
        d.units.swap(i, i - 1);
        *selected = Some(i - 1);
    }
    if down && let Some(i) = sel.filter(|&i| i + 1 < len) {
        d.units.swap(i, i + 1);
        *selected = Some(i + 1);
    }
}

impl App {
    /// The dictionary cost entries are checked against: the local workspace's saved dictionary, or for a shared
    /// project the one the Currencies window last read from the server. None until a dictionary has been saved
    /// (revision 0 is the built-in list, which refuses nothing), so workspaces that never set up currencies keep
    /// their money as it is.
    pub(crate) fn currency_dictionary(&self) -> Option<Dictionary> {
        if self.lan.active() { return self.shared_currencies.clone(); }
        let saved = self.store.as_ref()?.currency_dictionary().ok()?;
        (saved.revision > 0).then_some(saved.dictionary)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn find_next_walks_matching_currencies_and_wraps() {
        let mut d = Dictionary::default();
        d.currencies = vec![Currency::new("USD", "US Dollar", "$", "1"), Currency::new("EUR", "Euro", "€", "0.9"), Currency::new("AUD", "Australian Dollar", "$", "1.5")];
        let mut display = Display::default();
        display.find = "dollar".into();
        assert_eq!(display.next_match(&d, None), Some(0));
        assert_eq!(display.next_match(&d, Some(0)), Some(2));
        assert_eq!(display.next_match(&d, Some(2)), Some(0));
        display.find = "nothing".into();
        assert_eq!(display.next_match(&d, Some(0)), None);
    }

    use super::*;

    #[test]
    fn reciprocal_is_exact_where_it_can_be_and_rounded_to_six_places() {
        assert_eq!(reciprocal("0.5").as_deref(), Some("2"));
        assert_eq!(reciprocal("2").as_deref(), Some("0.5"));
        assert!(reciprocal("0.739088").is_some_and(|r| r.starts_with("1.353")));
        assert_eq!(reciprocal("0"), None);
        assert_eq!(reciprocal("1.1234567"), None);
        assert_eq!(reciprocal("x"), None);
    }

    #[test]
    fn making_a_currency_the_base_sets_its_rate_to_one_and_inverts_the_old_base() {
        let mut d = Dictionary {
            base: "CAD".into(),
            currencies: vec![Currency::new("CAD", "Canadian Dollar", "C$", "1"), Currency::new("EUR", "EURO", "E", "0.5")],
            units: vec![],
        };
        set_base(&mut d, 1);
        assert_eq!(d.base, "EUR");
        assert_eq!(d.currencies[1].exchange_rate, "1");
        assert_eq!(d.currencies[0].exchange_rate, "2");
        assert!(d.validate().is_ok());
    }
}

#[cfg(test)]
mod compat_lists {
    use super::*;
    use sam_domain::currencies::{NEGATIVE_FORMATS, POSITIVE_FORMATS};

    #[test]
    fn reference_appearance_lists_hold_exactly_the_formats_sam_formats() {
        let sorted = |v: &[&'static str]| {
            let mut v = v.to_vec();
            v.sort_unstable();
            v
        };
        assert_eq!(sorted(&COMPAT_POSITIVE_ORDER), sorted(&POSITIVE_FORMATS));
        assert_eq!(sorted(&COMPAT_NEGATIVE_ORDER), sorted(&NEGATIVE_FORMATS));
        assert!(COMPAT_DECIMAL_PLACES.iter().all(|&n| n <= sam_domain::currencies::MAX_DECIMAL_PLACES));
    }
}
