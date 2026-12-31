//! Admin > Enterprise Funding Sources (RESOURCES-012): the company-wide funding source dictionary that a
//! project's funding sources may name. SAM's own layout (the 22.12 release behaviour): a grid of
//! sources (Source ID, Name, Parent, Default share) with Add and Delete and a detail form for the selected source.
//! Standalone, the dialog reads and saves the local workspace; with a shared project open it uses SAM's own server
//! (any account reads; only a server administrator reviews and commits). Every change goes through Review Changes.
//! Admin > Financial Period Calendars opens the same store as its own dialog: The standard "Financial Period
//! Calendars" window (Add, Delete, Copy, Paste, Modify..., Used By..., Close) with "Financial Periods for: <calendar>".
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::footer_enabled};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::{finance_dictionary::{self, Preview, Request}, lan::PreviewCommit};
use sam_domain::finance_dictionary::{Change, Dictionary, MAX_SOURCES, Saved, Source};
use crate::jobs::wait;
use sam_lan_client::Client;
use std::sync::mpsc::{Receiver, TryRecvError};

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
    crate::jobs::spawn("sam-funding-dictionary", ctx, crate::jobs::job!(move {
        let reply = match Client::from_env(&origin) {
            Err(error) => match operation {
                Operation::Read => Reply::Read(Err(error)),
                Operation::Preview(_) => Reply::Preview(Err(error)),
                Operation::Commit(_) => Reply::Commit(Err(error)),
            },
            Ok(client) => match operation {
                Operation::Read => Reply::Read(wait!(client.funding_dictionary()).map_err(|e| e.to_string())),
                Operation::Preview(request) => Reply::Preview(wait!(client.preview_funding_dictionary(&request)).map_err(|e| e.to_string())),
                Operation::Commit(commit) => Reply::Commit(wait!(client.commit_funding_dictionary(&commit)).map_err(|e| e.to_string())),
            },
        };
        reply
    })).map_err(|error| format!("Could not start the Enterprise Funding Sources request: {error}"))
}

#[derive(Debug)]
struct Review {
    request: Request,
    sha: String,
    lines: Vec<String>,
}

/// Which of the standard two windows this dictionary store is shown as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Enterprise > Funding Sources.
    Funding,
    /// Admin > Financial Period Calendars.
    Calendars,
}

#[derive(Debug)]
pub(crate) struct FundingDictionary {
    kind: Kind,
    /// The SAM server when a shared project is open; None for the local workspace.
    origin: Option<String>,
    started: bool,
    saved: Option<Saved>,
    draft: Option<Dictionary>,
    selected: Option<usize>,
    review: Option<Review>,
    waiting: Option<Receiver<Reply>>,
    committing: bool,
    /// FIN-BUDGET-3: the selected enterprise financial calendar and the last enterprise report (lines).
    selected_calendar: Option<usize>,
    report: Option<Vec<String>>,
    /// "Financial Periods for: <calendar>" (Modify...), while shown.
    modify: Option<PeriodsWindow>,
    /// Used By...: the calendar and its projects, while shown.
    used_by: Option<crate::compat_windows::UsedBy>,
    /// The standard HTML editor on the selected funding source's notes (Modify), while open (screenblk).
    notes: Option<crate::html_notes::Editor>,
}

fn unique(taken: impl Fn(&str) -> bool) -> String {
    (1..).map(|n| format!("SOURCE{n}")).find(|c| !taken(c)).unwrap_or_default()
}

/// Rename a source and move every child and the selection reference with it, so a rename never orphans a child.
fn rename(d: &mut Dictionary, index: usize, new: String) {
    let old = std::mem::replace(&mut d.sources[index].id, new.clone());
    for s in d.sources.iter_mut() {
        if s.parent_id.as_deref() == Some(old.as_str()) {
            s.parent_id = Some(new.clone());
        }
    }
}

/// The arrows live for source `index`: by its place among the sources under the same parent (the order the arrows'
/// moves read), as the standard tree arrows (screens2).
fn source_arrows(d: &Dictionary, index: usize) -> crate::compat_dictionary::TreeArrows {
    let parent = &d.sources[index].parent_id;
    let same: Vec<usize> = (0..d.sources.len()).filter(|&n| &d.sources[n].parent_id == parent).collect();
    let at = same.iter().position(|&n| n == index).unwrap_or(0);
    crate::compat_dictionary::TreeArrows::of(parent.is_some(), at, same.len())
}

/// Delete a source; its children move up to its parent (they are never deleted with it).
fn delete(d: &mut Dictionary, index: usize) {
    let gone = d.sources.remove(index);
    for s in d.sources.iter_mut() {
        if s.parent_id.as_deref() == Some(gone.id.as_str()) {
            s.parent_id = gone.parent_id.clone();
        }
    }
}

impl FundingDictionary {
    pub(crate) fn new(origin: Option<String>) -> Self {
        Self { kind: Kind::Funding, origin, started: false, saved: None, draft: None, selected: None, review: None, waiting: None, committing: false, selected_calendar: None, report: None, modify: None, used_by: None, notes: None }
    }

    /// Admin > Financial Period Calendars: the workspace's financial period calendars as their own window (the standard
    /// command edits its global dictionary, not the open project).
    pub(crate) fn calendars(origin: Option<String>) -> Self {
        Self { kind: Kind::Calendars, ..Self::new(origin) }
    }

    fn request(&self) -> Result<Request, String> {
        let (saved, draft) = self.saved.as_ref().zip(self.draft.as_ref()).ok_or("The funding sources are not loaded.")?;
        Ok(Request { change: Change { expected_revision: saved.revision, dictionary: draft.clone() } })
    }

    fn adopt(&mut self, saved: Saved) {
        self.draft = Some(saved.dictionary.clone());
        self.saved = Some(saved);
        self.review = None;
        self.committing = false;
        self.selected = None;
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
                Ok("Enterprise funding sources loaded.".into())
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
                Ok(format!("Enterprise funding sources saved."))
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
            Operation::Read => Reply::Read(finance_dictionary::read(store)),
            Operation::Preview(request) => Reply::Preview(finance_dictionary::preview(store, &request)),
            Operation::Commit(commit) => Reply::Commit(finance_dictionary::commit_in_workspace(store, commit)),
        };
        let result = self.receive(reply);
        if result.is_err() { self.committing = false; }
        Some(result)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, if self.kind == Kind::Calendars { "Financial Period Calendars" } else { "Funding Sources" });
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    let result = self.receive(reply);
                    if result.is_err() { self.committing = false; }
                    outcome = Some(result);
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Contacting the SAM server…"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.review = None;
                    self.committing = false;
                    outcome = Some(Err("The Enterprise Funding Sources request stopped. Open it again.".into()));
                }
            }
        }
        if !self.started {
            self.started = true;
            if let Some(result) = self.run(app, ctx, Operation::Read) { outcome = Some(result); }
            if self.waiting.is_some() { return (false, outcome); }
        }
        let mut close = false;
        let mut operation = None;
        let mut print: Option<String> = None;
        let mut note_print: Option<String> = None;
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
            ui.label(tr("The funding sources could not be read. Close this window and open it again."));
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        } else {
            // Where these are kept, and who may change them, is in Help (dlg-admin); the standard window names no store.
            let eps_nodes: Vec<String> = app.store.as_ref().and_then(|s| s.eps_directory().ok()).map(|d| d.nodes.keys().cloned().collect()).unwrap_or_default();
            if let Some(draft) = self.draft.as_mut() {
                egui::ScrollArea::vertical().id_salt("enterprise-finance").max_height(520.).show(ui, |ui| {
                    if self.kind == Kind::Funding {
                        if let Some(html) = sources_page(ui, draft, &mut self.selected, &mut close, &mut self.notes, &mut note_print) {
                            print = Some(html);
                        }
                        crate::kit::rule(ui);
                        eps_budgets_page(ui, draft, &eps_nodes);
                    } else {
                        let local = self.origin.is_none();
                        match calendars_page(ui, draft, &mut self.selected_calendar, local, &mut close) {
                            Some(CalendarAct::Modify(i)) => self.modify = Some(PeriodsWindow::new(i)),
                            Some(CalendarAct::UsedBy(id)) => {
                                // workspace's projects, read from what is saved).
                                if let Some(store) = app.store.as_ref() {
                                    let users = crate::compat_windows::calendar_users(store, &id);
                                    self.used_by = Some((id, users));
                                }
                            }
                            None => {}
                        }
                    }
                });
                if let Some(window) = self.modify.as_mut() {
                    if !window.show(ctx, draft) { self.modify = None; }
                }
            }
            crate::compat_windows::used_by_modal(ctx, &mut self.used_by);
            if let Some(html) = print.take() {
                outcome = Some(crate::compat_dictionary::write_print(&app.workspace_path, "funding-sources", &html));
            }
            if let Some(note) = note_print.take() {
                outcome = Some(crate::html_notes::print(&app.workspace_path, "funding-source-notes", "Funding Source", &note));
            }
            // FIN-BUDGET-3: the enterprise report reads every project of the local workspace.
            if self.origin.is_none() && self.kind == Kind::Funding {
                crate::kit::rule(ui);
                if ui.add(crate::kit::cmd("Enterprise Budget and Funding Report")).on_hover_text(tr("EPS budget distribution and each funding source's allocation to the workspace's projects, from what is saved")).clicked() {
                    self.report = Some(match app.store.as_ref().map(sam_commands::finance_dictionary::enterprise_report_in_workspace) {
                        Some(Ok(report)) => report_lines(&report),
                        Some(Err(e)) => vec![e],
                        None => vec!["No workspace is open.".into()],
                    });
                }
                if let Some(lines) = &self.report {
                    egui::ScrollArea::vertical().id_salt("enterprise-report").max_height(200.).show(ui, |ui| {
                        for line in lines { ui.label(told(line)); }
                    });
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
                    self.selected = None;
                }
                // Both windows' Close is the top button of their column.
            });
        }
        if let Some(operation) = operation {
            if let Some(result) = self.run(app, ctx, operation) { outcome = Some(result); }
        }
        (close, outcome)
    }
}

/// An optional amount with its three-letter currency; both blank clears it.
/// An amount and a currency box; `caption` names both for assistive tools.
fn money_edit(ui: &mut egui::Ui, id: &str, money: &mut Option<sam_domain::costs::Money>, caption: &str) {
    let (mut amount, mut currency) = money.as_ref().map(|m| (m.amount.clone(), m.currency.clone())).unwrap_or_default();
    let a = ui.add(egui::TextEdit::singleline(&mut amount).id_salt((id, "amount")).desired_width(crate::layout::W_SHORT).hint_text(tr("amount"))).accessible_name(trs(format!("{caption}: amount")));
    let c = ui.add(egui::TextEdit::singleline(&mut currency).id_salt((id, "currency")).desired_width(48.).hint_text(tr("USD"))).accessible_name(trs(format!("{caption}: currency")));
    if a.changed() || c.changed() {
        *money = (!amount.is_empty() || !currency.is_empty()).then(|| sam_domain::costs::Money { currency, amount });
    }
}

/// EPS budgets (FIN-BUDGET-3): one row per budgeted EPS node.
fn eps_budgets_page(ui: &mut egui::Ui, d: &mut Dictionary, nodes: &[String]) {
    use sam_domain::finance_dictionary::EpsBudget;
    crate::theme::strong(ui, tr("EPS budgets"));
    let mut remove = None;
    crate::layout::table_grid("eps-budget-grid").striped(true).show(ui, |ui| {
        for title in ["EPS node", "Original budget", "Current budget", ""] { crate::theme::strong(ui, told(title)); }
        ui.end_row();
        for (i, b) in d.eps_budgets.iter_mut().enumerate() {
            if nodes.is_empty() {
                ui.add(egui::TextEdit::singleline(&mut b.node_id).id_salt(("eps-node", i)).cell_width(120.)).accessible_name(tr("EPS node"));
            } else {
                egui::ComboBox::from_id_salt(("eps-node", i)).selected_text(b.node_id.clone()).show_ui(ui, |ui| {
                    for n in nodes { ui.selectable_value(&mut b.node_id, n.clone(), n); }
                }).response.accessible_name(tr("EPS node"));
            }
            crate::kit::row(ui, |ui| money_edit(ui, &format!("eps-original-{i}"), &mut b.original, "Original budget"));
            crate::kit::row(ui, |ui| money_edit(ui, &format!("eps-current-{i}"), &mut b.current, "Current budget"));
            if ui.small_button(tr("Remove")).clicked() { remove = Some(i); }
            ui.end_row();
        }
    }).as_grid(ui, "EPS Budgets");
    if let Some(i) = remove { d.eps_budgets.remove(i); }
    if ui.add(crate::kit::cmd("Add EPS Budget")).clicked() {
        let node = nodes.iter().find(|n| !d.eps_budgets.iter().any(|b| &b.node_id == *n)).cloned().unwrap_or_else(|| "EPS".into());
        d.eps_budgets.push(EpsBudget { node_id: node, original: None, current: None });
    }
}

/// What a click in the Financial Period Calendars window asks the dialog to do.
enum CalendarAct {
    /// Modify... (the standard Financial Periods for: the calendar), by index.
    Modify(usize),
    /// Used By... for this Calendar ID.
    UsedBy(String),
}

/// Whether Delete is live for calendar `index`: The standard behaviour keeps its default financial period calendar and greys Delete on it
/// (C03 c03-fincal / c03-fincal-selected: "Calendar", ticked Default and the only one, chosen with Delete greyed; the
fn calendar_deletable(d: &Dictionary, index: usize) -> bool {
    d.period_calendars.len() > 1 && d.period_calendars.get(index).is_some_and(|c| !c.default)
}

fn unique_calendar(d: &Dictionary) -> String {
    (1..).map(|n| format!("FC{n}")).find(|c| !d.period_calendars.iter().any(|x| x.id.eq_ignore_ascii_case(c))).unwrap_or_default()
}

/// Admin > Financial Period Calendars (FIN-BUDGET-3, the standard window): a list of the enterprise calendars with Add,
/// Delete, Copy, Paste, Modify... and Used By... under the standard "Display: Financial Period Calendars" menu button.
/// Modify... opens the periods; the calendar's ID and name are edited in the detail line under the list.
fn calendars_page(ui: &mut egui::Ui, d: &mut Dictionary, selected: &mut Option<usize>, local: bool, close: &mut bool) -> Option<CalendarAct> {
    use sam_domain::finance_dictionary::EnterpriseCalendar;
    let mut act = None;
    crate::display_menu::display_menu(ui, "Financial Period Calendars");
    // The standard behaviour opens the list with its first calendar current, so Modify... and Used By... are live.
    if selected.is_none() && !d.period_calendars.is_empty() { *selected = Some(0); }
    let mut default_set = None;
    // The standard window: the list and one column right of it, Close, Add, Delete, Copy, Paste, Modify...,
    // Used By..., Help, one width.
    crate::kit::beside(ui, |ui| {
    crate::list_dialog::list_box(ui, "financial-calendars", 470., 260., |ui| {
    crate::layout::table_grid("financial-calendars-grid").striped(true).show(ui, |ui| {
        for title in ["Calendar ID", "Calendar Name", "Periods", "Default"] { crate::theme::strong(ui, told(title)); }
        ui.end_row();
        for (i, c) in d.period_calendars.iter().enumerate() {
            let row = crate::file_grid::cell(ui, *selected == Some(i), &c.id).accessible_name(format!("{} · {}", c.id, c.name));
            if row.clicked() || row.secondary_clicked() { *selected = Some(i); }
            if row.double_clicked() { act = Some(CalendarAct::Modify(i)); }
            ui.label(&c.name);
            ui.label(c.periods.len().to_string());
            let mut on = c.default;
            if ui.checkbox(&mut on, "").on_hover_text(tr("Default calendar")).changed() { default_set = Some((i, on)); }
            ui.end_row();
        }
    }).as_grid(ui, "Financial Period Calendars");
    // The headings first, then the note, as every list says it has no rows.
    if d.period_calendars.is_empty() {
        crate::list_dialog::empty_note(ui, "No financial period calendars yet. Choose Add to create one.");
    }
    });
    if let Some((i, on)) = default_set {
        for (n, c) in d.period_calendars.iter_mut().enumerate() { c.default = on && n == i; }
    }
    let current = selected.filter(|&i| i < d.period_calendars.len());
    let kept = crate::dictionary_clipboard::kept::<EnterpriseCalendar>(ui.ctx(), "financial-calendars");
    ui.vertical(|ui| {
        use crate::compat_dictionary::column_button as button;
        if button(ui, true, crate::kit::cmd("Close")).clicked() {
            *close = true;
        }
        if button(ui, true, crate::kit::cmd("Add")).clicked() {
            let id = unique_calendar(d);
            d.period_calendars.push(EnterpriseCalendar { id, name: "New Financial Calendar".into(), periods: vec![], default: false });
            *selected = Some(d.period_calendars.len() - 1);
        }
        if button(ui, current.is_some_and(|i| calendar_deletable(d, i)), crate::kit::cmd("Delete")).clicked() {
            if let Some(i) = current { d.period_calendars.remove(i); *selected = None; }
        }
        if button(ui, current.is_some(), crate::kit::cmd("Copy")).clicked() {
            if let Some(i) = current { crate::dictionary_clipboard::keep(ui.ctx(), "financial-calendars", d.period_calendars[i].clone()); }
        }
        if button(ui, kept.is_some(), crate::kit::cmd("Paste")).clicked() {
            if let Some(mut calendar) = kept.clone() {
                calendar.id = unique_calendar(d);
                calendar.default = false;
                d.period_calendars.push(calendar);
                *selected = Some(d.period_calendars.len() - 1);
            }
        }
        if button(ui, current.is_some(), crate::kit::cmd("Modify...")).clicked() {
            act = current.map(CalendarAct::Modify);
        }
        if button(ui, current.is_some() && local, crate::kit::cmd("Used By...")).clicked() {
            act = current.map(|i| CalendarAct::UsedBy(d.period_calendars[i].id.clone()));
        }
        crate::dialog_help::column_button(ui, "dlg-admin", crate::compat_dictionary::COLUMN_BUTTON);
    });
    });
    crate::dialog_help::topic_text(ui, "dlg-admin");
    if let Some(i) = selected.filter(|&i| i < d.period_calendars.len()) {
        crate::kit::rule(ui);
        let c = &mut d.period_calendars[i];
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Calendar ID"));
            ui.add(egui::TextEdit::singleline(&mut c.id).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(label.id);
            let label = ui.label(tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(label.id);
        });
    }
    act
}

/// Batch Create (the standard Financial Periods > Batch Create): the span, and how it is cut into periods.
#[derive(Debug)]
struct Batch {
    start: String,
    end: String,
    /// 0 every N weeks ending on `weekday`, 1 every N months (ending on the month's last day), 2 every N years.
    pattern: usize,
    /// Every, 3 beside the second): weeks, then months.
    weeks: u32,
    months: u32,
    weekday: chrono::Weekday,
}

impl Batch {
    /// The periods, as (start, end) pairs, inside the span; empty when a date is blank or the span is backwards.
    fn periods(&self) -> Vec<(String, String)> {
        use chrono::{Datelike, Duration, NaiveDate};
        let parse = |t: &str| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok();
        let (Some(start), Some(end)) = (parse(&self.start), parse(&self.end)) else { return vec![] };
        let every = match self.pattern { 0 => self.weeks, 1 => self.months, _ => 1 }.max(1) as i64;
        let mut out = Vec::new();
        let mut from = start;
        while from <= end && out.len() < 2000 {
            let to = match self.pattern {
                0 => {
                    let ahead = (self.weekday.num_days_from_monday() as i64 - from.weekday().num_days_from_monday() as i64).rem_euclid(7);
                    from + Duration::days(ahead + 7 * (every - 1))
                }
                1 => {
                    let months = from.year() as i64 * 12 + from.month0() as i64 + every;
                    let first = NaiveDate::from_ymd_opt((months / 12) as i32, (months % 12) as u32 + 1, 1).unwrap_or(from);
                    first - Duration::days(1)
                }
                _ => NaiveDate::from_ymd_opt(from.year() + every as i32, 1, 1).map_or(from, |d| d - Duration::days(1)),
            };
            let to = to.min(end).max(from);
            out.push((from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string()));
            from = to + Duration::days(1);
        }
        out
    }
}

/// "Financial Periods for: <calendar>" (the standard Modify...): the periods with Add, Delete and Batch Create.
#[derive(Debug)]
struct PeriodsWindow {
    calendar: usize,
    selected: Option<usize>,
    /// The standard behaviour draws the period definition (two dates, Every N weeks ending on a weekday, Every N months, Every Year and
    /// Batch Create) under the list the whole time, so it is always here; its dates are set when the window opens.
    batch: Batch,
    seeded: bool,
    /// Add's "Select Financial Period Timescale" window while open.
    add: Option<AddPeriod>,
}

/// The standard Select Financial Period Timescale: the new
/// period's Start Date and End Date, with Help, Add and Close. Add keeps the window open on the next span.
#[derive(Debug)]
struct AddPeriod {
    start: String,
    end: String,
    error: Option<String>,
}

/// The dates Add proposes: today and four weeks from it, the standard proposal (23-Nov-26 to 20-Dec-26
/// with no periods, C03 c03-fincal-add; 21-Nov-26 to 18-Dec-26 in the 22.12 release beside a period of July
/// periods run past today starts the day after its last one, so the proposal never overlaps them.
fn add_dates(periods: &[sam_domain::finance_dictionary::EnterprisePeriod], today: chrono::NaiveDate) -> (String, String) {
    let parse = |t: &str| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok();
    let after_last = periods.iter().filter_map(|p| parse(&p.end)).max().map(|d| d + chrono::Duration::days(1));
    let start = after_last.map_or(today, |d| d.max(today));
    let end = start + chrono::Duration::days(27);
    (start.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string())
}

/// Adds the period `start` to `end` (YYYY-MM-DD) to the calendar's draft: real dates, start on or before end and no
/// overlap with a period it has, the same rules the save checks. The new period is named by its span.
fn add_period(periods: &mut Vec<sam_domain::finance_dictionary::EnterprisePeriod>, start: &str, end: &str) -> Result<(), String> {
    let parse = |t: &str| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok();
    let (Some(from), Some(to)) = (parse(start), parse(end)) else {
        return Err("Enter a Start Date and an End Date.".into());
    };
    if from > to {
        return Err("The End Date must be on or after the Start Date.".into());
    }
    if let Some(other) = periods.iter().find(|p| matches!((parse(&p.start), parse(&p.end)), (Some(a), Some(b)) if a <= to && from <= b)) {
        return Err(format!("The period overlaps {} ({} to {}).", other.name, other.start, other.end));
    }
    let id = next_period_id(periods);
    periods.push(sam_domain::finance_dictionary::EnterprisePeriod { id, name: format!("{start} to {end}"), start: start.into(), end: end.into() });
    Ok(())
}

impl AddPeriod {
    fn new(periods: &[sam_domain::finance_dictionary::EnterprisePeriod]) -> Self {
        let (start, end) = add_dates(periods, today());
        Self { start, end, error: None }
    }

    /// Draws the window over Financial Periods for; true once Close (or Escape) ends it.
    fn show(&mut self, ctx: &egui::Context, periods: &mut Vec<sam_domain::finance_dictionary::EnterprisePeriod>) -> bool {
        let mut close = false;
        let shown = crate::theme::Modal::new(egui::Id::unique("financial-period-timescale")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 330.);
            crate::theme::heading(ui, "Select Financial Period Timescale");
            crate::layout::group_frame(ui).show(ui, |ui| {
                crate::kit::beside(ui, |ui| {
                    for (label, value) in [("Start Date", &mut self.start), ("End Date", &mut self.end)] {
                        ui.vertical(|ui| {
                            let caption = ui.label(told(label));
                            ui.add(crate::date_picker::DateEdit::new(value, crate::date_picker::Kind::Date).name(label).width(137.)).labelled_by(caption.id);
                        });
                        ui.add_space(crate::layout::SP_XL);
                    }
                });
            });
            if let Some(e) = &self.error {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
            crate::kit::row(ui, |ui| {
                let size = egui::vec2(90., 25.);
                crate::dialog_help::column_button(ui, "dlg-admin", size);
                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked() {
                    match add_period(periods, &self.start, &self.end) {
                        Ok(()) => *self = Self::new(periods),
                        Err(e) => self.error = Some(e),
                    }
                }
                close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
            });
            crate::dialog_help::topic_text(ui, "dlg-admin");
        });
        close || crate::kit::dismissed(&shown)
    }
}

impl PeriodsWindow {
    fn new(calendar: usize) -> Self {
        Self { calendar, selected: None, batch: Batch { start: String::new(), end: String::new(), pattern: 0, weeks: 4, months: 3, weekday: chrono::Weekday::Sat }, seeded: false, add: None }
    }

    /// Draws the window; false once it is closed.
    fn show(&mut self, ctx: &egui::Context, d: &mut Dictionary) -> bool {
        use sam_domain::finance_dictionary::EnterprisePeriod;
        let Some(name) = d.period_calendars.get(self.calendar).map(|c| c.name.clone()) else { return false };
        let shown = crate::theme::Modal::new(egui::Id::new("financial-periods-window")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 560.);
            crate::theme::heading(ui, &format!("Financial Periods for: {name}"));
            let c = &mut d.period_calendars[self.calendar];
            // The standard window: the periods with Batch Create on the left and one
            // in a row under the grid and Close and Help at the foot).
            let mut close = false;
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    // The separator and scroll area fill whatever width the window offers, which stretched the window to
                    // about 3000 px and put the button column off the screen: fix the list column's width.
                    crate::kit::set_width(ui, 440.);
                    crate::display_menu::display_menu(ui, "Financial Periods");
                    let mut remove = None;
                    egui::ScrollArea::vertical().id_salt("financial-periods-scroll").max_height(300.).show(ui, |ui| {
                        crate::layout::table_grid("enterprise-periods").striped(true).show(ui, |ui| {
                            for title in ["#", "Period ID", "Period Name", "Start", "End", ""] { crate::theme::strong(ui, told(title)); }
                            ui.end_row();
                            for (n, p) in c.periods.iter_mut().enumerate() {
                                let on = self.selected == Some(n);
                                if crate::file_grid::cell(ui, on, format!("{}", n + 1)).clicked() { self.selected = Some(n); }
                                ui.add(egui::TextEdit::singleline(&mut p.id).id_salt(("period-id", n)).cell_width(90.)).accessible_name(trs(format!("Period {} ID", n + 1)));
                                ui.add(egui::TextEdit::singleline(&mut p.name).id_salt(("period-name", n)).cell_width(150.)).accessible_name(trs(format!("Period {} name", n + 1)));
                                ui.push_id(("period-start", n), |ui| ui.add(crate::date_picker::DateEdit::new(&mut p.start, crate::date_picker::Kind::Date).name(format!("Period {} start", n + 1))));
                                ui.push_id(("period-end", n), |ui| ui.add(crate::date_picker::DateEdit::new(&mut p.end, crate::date_picker::Kind::Date).name(format!("Period {} end", n + 1))));
                                if ui.small_button(tr("Remove")).clicked() { remove = Some(n); }
                                ui.end_row();
                            }
                        }).as_grid(ui, "Financial Periods");
                    });
                    if let Some(n) = remove { c.periods.remove(n); self.selected = None; }
                    {
                        if !self.seeded {
                            // The standard behaviour opens the definition with Add's own proposal: today and four weeks from it, or the span after the last period.
                            let (start, end) = add_dates(&c.periods, today());
                            self.batch.start = start;
                            self.batch.end = end;
                            self.seeded = true;
                        }
                        let b = &mut self.batch;
                        crate::kit::rule(ui);
                        crate::kit::row(ui, |ui| {
                            ui.label(tr("Start"));
                            ui.add(crate::date_picker::DateEdit::new(&mut b.start, crate::date_picker::Kind::Date).name("Batch start"));
                            ui.label(tr("End"));
                            ui.add(crate::date_picker::DateEdit::new(&mut b.end, crate::date_picker::Kind::Date).name("Batch end"));
                        });
                        crate::kit::row(ui, |ui| {
                            ui.radio_value(&mut b.pattern, 0, tr("Every"));
                            ui.add(egui::DragValue::new(&mut b.weeks).range(1..=52).suffix(tr(" week(s)")));
                            let ending = ui.label(tr("ending on"));
                            egui::ComboBox::from_id_salt("batch-weekday").selected_text(word(weekday_name(b.weekday))).show_ui(ui, |ui| {
                                for w in [chrono::Weekday::Sun, chrono::Weekday::Mon, chrono::Weekday::Tue, chrono::Weekday::Wed, chrono::Weekday::Thu, chrono::Weekday::Fri, chrono::Weekday::Sat] {
                                    ui.selectable_value(&mut b.weekday, w, word(weekday_name(w)));
                                }
                            }).response.labelled_by(ending.id);
                        });
                        crate::kit::row(ui, |ui| {
                            ui.radio_value(&mut b.pattern, 1, tr("Every"));
                            ui.add(egui::DragValue::new(&mut b.months).range(1..=12).suffix(tr(" month(s), to the month's last day")));
                        });
                        ui.radio_value(&mut b.pattern, 2, tr("Every Year"));
                        let made = b.periods();
                        if ui.add_enabled(!made.is_empty(), crate::kit::cmd("Batch Create")).clicked() {
                            for (start, end) in made {
                                let id = next_period_id(&c.periods);
                                let name = format!("{start} to {end}");
                                c.periods.push(EnterprisePeriod { id, name, start, end });
                            }
                        }
                    }
                });
                ui.vertical(|ui| {
                    use crate::compat_dictionary::column_button as button;
                    close = button(ui, true, crate::kit::cmd("Close")).clicked();
                    // The standard Add opens Select Financial Period Timescale for the new period's dates.
                    if button(ui, self.add.is_none(), crate::kit::cmd("Add")).clicked() {
                        self.add = Some(AddPeriod::new(&c.periods));
                    }
                    if button(ui, self.selected.is_some_and(|n| n < c.periods.len()), crate::kit::cmd("Delete")).clicked() {
                        if let Some(n) = self.selected.take().filter(|&n| n < c.periods.len()) { c.periods.remove(n); }
                    }
                    crate::dialog_help::column_button(ui, "dlg-admin", crate::compat_dictionary::COLUMN_BUTTON);
                });
            });
            crate::dialog_help::topic_text(ui, "dlg-admin");
            close
        });
        if let Some(add) = self.add.as_mut() {
            let periods = &mut d.period_calendars[self.calendar].periods;
            let before = periods.len();
            if add.show(ctx, periods) {
                self.add = None;
            }
            if periods.len() > before {
                self.selected = Some(periods.len() - 1);
            }
            return !shown.inner;
        }
        !(shown.inner || crate::kit::dismissed(&shown))
    }
}

fn next_period_id(periods: &[sam_domain::finance_dictionary::EnterprisePeriod]) -> String {
    (1..).map(|n| format!("P{n}")).find(|x| !periods.iter().any(|p| p.id.eq_ignore_ascii_case(x))).unwrap_or_default()
}

/// Today's date from the system clock (chrono's clock feature is not enabled here).
fn today() -> chrono::NaiveDate {
    let days = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    chrono::NaiveDate::from_ymd_opt(1970, 1, 1).map_or_else(Default::default, |e| e + chrono::Duration::days(days))
}

fn weekday_name(w: chrono::Weekday) -> &'static str {
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][w.num_days_from_monday() as usize]
}


/// The enterprise report as plain lines.
fn report_lines(report: &serde_json::Value) -> Vec<String> {
    let text = |v: &serde_json::Value| v.as_str().map(str::to_owned).unwrap_or_else(|| if v.is_null() { "none".into() } else { v.to_string() });
    let money = |v: &serde_json::Value| if v.is_null() { "none".to_string() } else { crate::rate_display::money(&text(&v["currency"]), &text(&v["amount"])) };
    let mut lines = vec![];
    for b in report["eps_budgets"].as_array().into_iter().flatten() {
        lines.push(format!("EPS {}: current {}, distributed {}, undistributed {}", text(&b["node_id"]), money(&b["current"]), text(&b["distributed"]), text(&b["undistributed"])));
        for n in b["notices"].as_array().into_iter().flatten() { lines.push(format!("    {}", text(n))); }
    }
    for f in report["funding_sources"].as_array().into_iter().flatten() {
        lines.push(format!("Funding source {}: amount {}, allocated {}, unallocated {}", text(&f["source_id"]), money(&f["amount"]), text(&f["allocated"]), text(&f["unallocated"])));
        for (currency, amount) in f["allocated_by_currency"].as_object().into_iter().flatten() {
            lines.push(format!("    Allocated {}", crate::rate_display::money(currency, &text(amount))));
        }
        for n in f["notices"].as_array().into_iter().flatten() { lines.push(format!("    {}", text(n))); }
    }
    if lines.is_empty() { lines.push("No EPS budgets or funded sources yet.".into()); }
    lines
}

/// The funding sources as a printable page (Display > Print Preview and the Print button under the list).
fn print_page(d: &Dictionary) -> String {
    let order = crate::compat_dictionary::tree_order(&d.sources, |s| s.id.as_str(), |s| s.parent_id.as_deref());
    let rows: Vec<Vec<String>> = order.iter().map(|&(depth, i)| {
        let s = &d.sources[i];
        vec![format!("{}{}", "    ".repeat(depth), s.id), s.name.clone(), s.default_share_percent.clone().unwrap_or_default()]
    }).collect();
    crate::compat_dictionary::print_html("Funding Sources", &["Funding Source ID", "Funding Source Name", "Default share (%)"], &rows)
}

/// Enterprise > Funding Sources in the standard layout. Returns the sources table to print (Display: Print Preview); `notes`
/// is the standard HTML editor on the selected source's notes while open, and `note_print` the note Print asked for.
/// The standard pane under the funding source grid: the source's name, then its notes (HTML) with
/// Modify, Print and Copy under them; Modify opens the standard HTML editor. Greyed with nothing selected, as in the standard behaviour.
fn source_pane(ui: &mut egui::Ui, d: &mut Dictionary, selected: Option<usize>, notes: &mut Option<crate::html_notes::Editor>, note_print: &mut Option<String>) {
    // The standard pane under the list: the funding source's name, then its notes (HTML) with Modify,
    // Print and Copy under them; Modify opens the standard HTML editor. Greyed with nothing selected, as in the standard behaviour. A source moves in
    // the tree with the arrows beside the list.
    let chosen = selected.filter(|&i| i < d.sources.len());
    let note = chosen.and_then(|i| d.sources[i].description.clone()).unwrap_or_default();
    crate::kit::row(ui, |ui| {
        let l = ui.label(tr("Funding Source Name"));
        match chosen {
            Some(i) => {
                ui.add(egui::TextEdit::singleline(&mut d.sources[i].name).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
            }
            None => {
                ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
            }
        }
    });
    crate::html_notes::show_note(ui, "funding", &note, egui::vec2(423., 150.));
    match crate::html_notes::buttons(ui, chosen.is_some() && notes.is_none(), !note.trim().is_empty()) {
        Some(crate::html_notes::Act::Modify) => {
            // titles its editor "<source name> - Funding Source Description".
            let name = chosen.map(|i| d.sources[i].name.clone()).unwrap_or_default();
            *notes = Some(crate::html_notes::editor_titled(&note, format!("{name} - Funding Source Description")));
        }
        Some(crate::html_notes::Act::Print) => *note_print = Some(note.clone()),
        Some(crate::html_notes::Act::Copy) => crate::html_notes::copy(ui.ctx(), &note),
        None => {}
    }
    if let Some(editor) = notes.as_mut() {
        match crate::html_notes::show_editor(ui.ctx(), "funding", editor) {
            Some(crate::html_notes::Done::Keep(html)) => {
                if let Some(i) = chosen {
                    d.sources[i].description = Some(html).filter(|h| !h.trim().is_empty());
                }
                *notes = None;
            }
            Some(crate::html_notes::Done::Cancel) => *notes = None,
            None => {}
        }
    }
}

fn sources_page(
    ui: &mut egui::Ui,
    d: &mut Dictionary,
    selected: &mut Option<usize>,
    close: &mut bool,
    notes: &mut Option<crate::html_notes::Editor>,
    note_print: &mut Option<String>,
) -> Option<String> {
    crate::theme::strong(ui, tr("Funding sources"));
    // The standard "Display: Funding Sources" menu above the grid.
    let tree = d.sources.iter().any(|s| s.parent_id.is_some());
    let act = crate::compat_dictionary::display_menu(ui, "funding", "Display: Funding Sources", &crate::compat_dictionary::funding_items("Funding Source Details", tree));
    let mut printed = None;
    let order = crate::compat_dictionary::tree_order(&d.sources, |s| s.id.as_str(), |s| s.parent_id.as_deref());
    if act == Some(crate::compat_dictionary::DisplayAct::Print) {
        printed = Some(print_page(d));
    }
    let (mut left, mut right, mut up, mut down) = (false, false, false, false);
    // The standard arrangement: the grid with the source's pane under it at the left and
    // the button column at the right, running down beside the pane (Help at 412 beside the name box at 411). SAM put the
    // be pressed once the column took the standard move pad and Help).
    crate::kit::beside(ui, |ui| {
      ui.vertical(|ui| {
        let frame = crate::theme::group_box(ui, |ui| {
            // r18: the list keeps a list's size with few rows (it shrank to its headings and one line).
            crate::kit::set_min_size(ui, egui::vec2(430., 150.));
            crate::layout::table_grid("funding-dictionary-grid").striped(true).show(ui, |ui| {
                for title in ["Source ID", "Name", "Parent", "Default share (%)"] { crate::theme::strong(ui, told(title)); }
                ui.end_row();
                for &(depth, i) in &order {
                    let s = &d.sources[i];
                    if crate::file_grid::cell(ui, *selected == Some(i), format!("{}{}", "    ".repeat(depth), s.id)).accessible_name(s.id.clone()).clicked() { *selected = Some(i); }
                    ui.label(&s.name);
                    ui.label(s.parent_id.as_deref().unwrap_or(""));
                    ui.label(s.default_share_percent.as_deref().unwrap_or(""));
                    ui.end_row();
                }
            });
            if d.sources.is_empty() { ui.label(tr("No enterprise funding sources yet.")); }
        });
        crate::compat_dictionary::mark_grid(ui, frame.response.rect, "Funding Sources");
        ui.add_space(crate::layout::SP_SM);
        source_pane(ui, d, *selected, notes, note_print);
      });
        // The standard buttons: Add, Del. / Merge, Cut, Copy, Paste, then the four arrows.
        ui.vertical(|ui| {
            let size = egui::vec2(108., 25.);
            if crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked() {
                *close = true;
            }
            if crate::dialogs::side_button(ui, d.sources.len() < MAX_SOURCES, crate::kit::cmd("Add").min_size(size)).clicked() {
                let id = unique(|c| d.sources.iter().any(|s| s.id.eq_ignore_ascii_case(c)));
                d.sources.push(Source { id, name: "New Funding Source".into(), parent_id: None, default_share_percent: None, amount: None, description: None });
                *selected = Some(d.sources.len() - 1);
            }
            if crate::dialogs::side_button(ui, selected.is_some_and(|i| i < d.sources.len()), crate::kit::cmd("Del. / Merge").min_size(size)).clicked() {
                if let Some(i) = selected.take().filter(|&i| i < d.sources.len()) { delete(d, i); }
            }
            let current = selected.filter(|&i| i < d.sources.len());
            let kept = crate::dictionary_clipboard::kept::<Source>(ui.ctx(), "funding");
            match crate::dictionary_clipboard::buttons(ui, current.is_some(), kept.is_some() && d.sources.len() < MAX_SOURCES) {
                Some(crate::dictionary_clipboard::Act::Copy) => if let Some(i) = current { crate::dictionary_clipboard::keep(ui.ctx(), "funding", d.sources[i].clone()); },
                Some(crate::dictionary_clipboard::Act::Cut) => if let Some(i) = current {
                    crate::dictionary_clipboard::keep(ui.ctx(), "funding", d.sources[i].clone());
                    *selected = None;
                    delete(d, i);
                },
                Some(crate::dictionary_clipboard::Act::Paste) => if let Some(mut source) = kept {
                    source.id = unique(|c| d.sources.iter().any(|s| s.id.eq_ignore_ascii_case(c)));
                    if source.parent_id.as_ref().is_some_and(|p| !d.sources.iter().any(|s| &s.id == p)) { source.parent_id = None; }
                    d.sources.push(source);
                    *selected = Some(d.sources.len() - 1);
                },
                None => {}
            }
            ui.add_space(crate::layout::SP_SM);
            // The standard arrows follow the source's place in the tree (C03 c03-funding: only Move Down for the first of two
            // top-level sources; screens2).
            let can = current.map_or_else(crate::compat_dictionary::TreeArrows::default, |i| source_arrows(d, i));
            let pressed = crate::compat_dictionary::arrow_pad(ui, can);
            (left, up, down, right) = (pressed.left, pressed.up, pressed.down, pressed.right);
            // frame drew it at the window's top right).
            ui.add_space(crate::layout::SP_SM);
            crate::dialog_help::column_button(ui, "dlg-admin", size);
        });
    });
    crate::dialog_help::topic_text(ui, "dlg-admin");
    if let Some(i) = selected.filter(|&i| i < d.sources.len()) {
        let parent = d.sources[i].parent_id.clone();
        let same: Vec<usize> = (0..d.sources.len()).filter(|&n| d.sources[n].parent_id == parent).collect();
        let at = same.iter().position(|&n| n == i).unwrap_or(0);
        if left {
            // Out one level: under the parent's own parent.
            d.sources[i].parent_id = parent.and_then(|p| d.sources.iter().find(|s| s.id == p).and_then(|s| s.parent_id.clone()));
        } else if right && at > 0 {
            // In one level: under the source above it at the same level.
            d.sources[i].parent_id = Some(d.sources[same[at - 1]].id.clone());
        } else if up && at > 0 {
            d.sources.swap(i, same[at - 1]);
            *selected = Some(same[at - 1]);
        } else if down && at + 1 < same.len() {
            d.sources.swap(i, same[at + 1]);
            *selected = Some(same[at + 1]);
        }
    }
    let chosen = selected.filter(|&i| i < d.sources.len());
    let Some(i) = chosen else {
        return printed;
    };
    // SAM's own fields of a source (its ID, and the FIN-BUDGET-3 default share and fund amount).
    let mut id = d.sources[i].id.clone();
    crate::layout::form_grid("funding-dictionary-detail").num_columns(2).show(ui, |ui| {
        ui.label(tr("Source ID"));
        ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut id)).accessible_name(tr("Source ID"));
        ui.end_row();
        let s = &mut d.sources[i];
        ui.label(tr("Default share percent (optional)"));
        let mut share = s.default_share_percent.clone().unwrap_or_default();
        if ui.add_sized([crate::kit::within(ui, crate::layout::W_MEDIUM), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut share)).accessible_name(tr("Default share percent (optional)")).changed() {
            s.default_share_percent = if share.is_empty() { None } else { Some(share) };
        }
        ui.end_row();
        ui.label(tr("Fund amount and currency (optional)"));
        crate::kit::row(ui, |ui| money_edit(ui, "funding-amount", &mut s.amount, "Fund amount and currency (optional)"));
        ui.end_row();
    });
    if id != d.sources[i].id { rename(d, i, id); }
    ui.small(tr("A share is above 0 and at most 100, with up to 4 decimals. Deleting a source moves its child sources up to its parent."));
    printed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, parent: Option<&str>) -> Source {
        Source { id: id.into(), name: id.into(), parent_id: parent.map(Into::into), default_share_percent: None, amount: None, description: None }
    }

    fn batch(pattern: usize, every: u32, start: &str, end: &str) -> Batch {
        Batch { start: start.into(), end: end.into(), pattern, weeks: every, months: every, weekday: chrono::Weekday::Sat }
    }

    #[test]
    fn batch_create_cuts_the_span_by_month_week_and_year() {
        let months = batch(1, 1, "2026-01-15", "2026-03-10").periods();
        assert_eq!(months, vec![
            ("2026-01-15".to_string(), "2026-01-31".to_string()),
            ("2026-02-01".to_string(), "2026-02-28".to_string()),
            ("2026-03-01".to_string(), "2026-03-10".to_string()),
        ]);
        // is a Saturday: weekly periods end on Saturdays, the first one running to the first Saturday.
        let weeks = batch(0, 1, "2026-11-18", "2026-12-05").periods();
        assert_eq!(weeks, vec![
            ("2026-11-18".to_string(), "2026-11-21".to_string()),
            ("2026-11-22".to_string(), "2026-11-28".to_string()),
            ("2026-11-29".to_string(), "2026-12-05".to_string()),
        ]);
        let years = batch(2, 1, "2026-06-01", "2027-12-31").periods();
        assert_eq!(years, vec![
            ("2026-06-01".to_string(), "2026-12-31".to_string()),
            ("2027-01-01".to_string(), "2027-12-31".to_string()),
        ]);
        assert!(batch(1, 1, "2026-03-10", "2026-01-01").periods().is_empty());
        assert!(batch(1, 1, "", "2026-01-01").periods().is_empty());
    }

    fn period(id: &str, start: &str, end: &str) -> sam_domain::finance_dictionary::EnterprisePeriod {
        sam_domain::finance_dictionary::EnterprisePeriod { id: id.into(), name: id.into(), start: start.into(), end: end.into() }
    }

    #[test]
    fn add_proposes_today_and_four_weeks_like_compat() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 23).unwrap();
        // The 25.12 release with no periods: 23-Nov-26 to 20-Dec-26.
        assert_eq!(add_dates(&[], today), ("2026-11-23".to_string(), "2026-12-20".to_string()));
        // The 22.12 release beside a July 2010 period still proposed today: periods that
        // ended before today do not move the proposal.
        let periods = [period("P1", "2026-01-01", "2026-01-31"), period("P2", "2026-02-01", "2026-02-28")];
        assert_eq!(add_dates(&periods, today), ("2026-11-23".to_string(), "2026-12-20".to_string()));
        // Periods running past today: the day after the last one, so Add never overlaps them.
        let ahead = [period("P1", "2026-11-01", "2026-12-31")];
        assert_eq!(add_dates(&ahead, today), ("2027-01-01".to_string(), "2027-01-28".to_string()));
    }

    /// The standard tree arrows over the sources (C03 c03-funding; screens2): the first of two top-level sources moves only
    /// down; a child moves left and, with a source above it, right and up; a lone source has every arrow greyed.
    #[test]
    fn source_arrows_follow_the_tree_like_compat() {
        use crate::compat_dictionary::TreeArrows;
        let d = Dictionary { sources: vec![s("CAP", None), s("GRANT", Some("CAP")), s("OPS", None), s("GRANT2", Some("CAP"))], ..Default::default() };
        assert_eq!(source_arrows(&d, 0), TreeArrows { left: false, right: false, up: false, down: true });
        assert_eq!(source_arrows(&d, 2), TreeArrows { left: false, right: true, up: true, down: false });
        assert_eq!(source_arrows(&d, 1), TreeArrows { left: true, right: false, up: false, down: true });
        assert_eq!(source_arrows(&d, 3), TreeArrows { left: true, right: true, up: true, down: false });
        let lone = Dictionary { sources: vec![s("U1-FS", None)], ..Default::default() };
        assert_eq!(source_arrows(&lone, 0), TreeArrows::default());
    }

    #[test]
    fn add_keeps_the_save_rules_for_dates_and_overlaps() {
        let mut periods = vec![period("P1", "2026-01-01", "2026-01-31")];
        assert!(add_period(&mut periods, "2026-02-10", "2026-02-01").is_err(), "an end before the start is refused");
        assert!(add_period(&mut periods, "", "2026-02-01").is_err(), "a blank date is refused");
        assert!(add_period(&mut periods, "2026-01-31", "2026-02-27").is_err(), "a period overlapping another is refused");
        assert_eq!(periods.len(), 1, "a refused Add changes nothing");
        add_period(&mut periods, "2026-02-01", "2026-02-28").unwrap();
        assert_eq!(periods.len(), 2);
        assert_eq!((periods[1].id.as_str(), periods[1].start.as_str(), periods[1].end.as_str()), ("P2", "2026-02-01", "2026-02-28"));
        let d = Dictionary { period_calendars: vec![sam_domain::finance_dictionary::EnterpriseCalendar { id: "FC".into(), name: "FC".into(), periods, default: false }], ..Default::default() };
        assert!(d.validate().is_ok(), "what Add makes passes the save's own check");
    }

    #[test]
    fn renaming_a_source_moves_its_children_with_it() {
        let mut d = Dictionary { sources: vec![s("TOP", None), s("KID", Some("TOP"))], ..Default::default() };
        rename(&mut d, 0, "ROOT".into());
        assert_eq!(d.sources[1].parent_id.as_deref(), Some("ROOT"));
        assert!(d.validate().is_ok());
    }

    #[test]
    fn deleting_a_source_moves_its_children_up() {
        let mut d = Dictionary { sources: vec![s("TOP", None), s("MID", Some("TOP")), s("KID", Some("MID"))], ..Default::default() };
        delete(&mut d, 1);
        assert_eq!(d.sources[1].parent_id.as_deref(), Some("TOP"));
        assert!(d.validate().is_ok());
    }
}
