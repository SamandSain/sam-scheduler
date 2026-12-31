//! Finance dialogs: financial periods, funding sources with the project's funding
//! allocations, and project budget and spending entries. Each dialog edits a draft of one record and
//! saves it only through `Command::EditFinance`, which the desktop stages in Review Changes: a
//! standalone project applies the reviewed Preview as one Undo step, a shared project sends the
//! server's finance Preview and Confirm commits that Preview with the expected revision. The records,
//! limits and refusals are the reviewed finance route's own (`sam_domain::finance`); money is kept as
//! the exact text typed and is never rounded or reformatted for display.
//!
//! This file holds what every topic shares (tabs, the draft, the dialog frame and the dispatch);
//! each topic's forms and list live in its own module beside it.
use crate::lang::{told, tr, trs, word};
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::{
    Command,
    finance_network::{MoneyTotal, finance_report},
};
use sam_domain::{
    costs::Money,
    finance::{Edit, Record, read},
    workspace::ProjectDocument,
};

mod budget;
mod earned_value;
mod funding;
mod periods;

pub const SCOPE: &str = "Stored in this project. An enterprise financial calendar can be copied in. Past actuals are not posted automatically and there is no currency conversion.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Periods,
    Funding,
    Budget,
    EarnedValue,
}
impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Periods => "Financial Periods",
            Self::Funding => "Funding Sources",
            Self::Budget => "Budget and Spending",
            Self::EarnedValue => "Earned Value",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Calendar,
    Period,
    Source,
    Funding,
    Budget,
    Spending,
    BudgetLog,
    Spread,
    /// FIN-BUDGET-3: a benefit plan entry (Benefit Plan).
    Benefit,
}
impl Kind {
    fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Calendar | Self::Period => periods::labels(self),
            Self::Source | Self::Funding => funding::labels(self),
            Self::Budget | Self::Spending | Self::BudgetLog | Self::Spread | Self::Benefit => budget::labels(self),
        }
    }
    /// Fields that choose among existing records rather than take typed text.
    fn is_choice(self, i: usize) -> bool {
        periods::is_choice(self, i) || funding::is_choice(self, i) || budget::is_choice(self, i)
    }
    /// Fields that name the record; they stay fixed while an existing record is edited.
    fn is_key(self, i: usize) -> bool {
        periods::is_key(self, i) || funding::is_key(self, i) || budget::is_key(self, i)
    }
    fn save_label(self) -> &'static str {
        match self {
            Self::Calendar | Self::Period => periods::save_label(self),
            Self::Source | Self::Funding => funding::save_label(self),
            Self::Budget | Self::Spending | Self::BudgetLog | Self::Spread | Self::Benefit => budget::save_label(self),
        }
    }
    fn title(self, replace: bool) -> &'static str {
        match self {
            Self::Calendar | Self::Period => periods::title(self, replace),
            Self::Source | Self::Funding => funding::title(self, replace),
            Self::Budget | Self::Spending | Self::BudgetLog | Self::Spread | Self::Benefit => budget::title(self, replace),
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Self::Calendar | Self::Period => periods::hint(self),
            Self::Source | Self::Funding => funding::hint(self),
            Self::Budget | Self::Spending | Self::BudgetLog | Self::Spread | Self::Benefit => budget::hint(self),
        }
    }
}

/// An amount in the user's Currency format (fmtsweep).
fn money_text(m: &Money) -> String {
    crate::rate_display::money(&m.currency, &m.amount)
}
fn option_money(m: &Option<Money>) -> String {
    m.as_ref().map_or_else(|| "not set".into(), money_text)
}
/// Exact subtotals by currency; currencies are never combined.
fn total_text(t: &MoneyTotal) -> String {
    if t.known_by_currency.is_empty() {
        return "none".into();
    }
    let parts = t.known_by_currency.iter().map(money_text).collect::<Vec<_>>().join("; ");
    if t.currency_conflict { format!("{parts} (separate currencies, no combined total)") } else { parts }
}
/// A blank field is no value.
fn optional(s: &String) -> Option<String> {
    if s.is_empty() { None } else { Some(s.clone()) }
}

#[derive(Debug)]
pub struct Draft {
    pub kind: Kind,
    pub replace: bool,
    pub fields: Vec<String>,
    original: Vec<String>,
    pub discard: bool,
}
impl Draft {
    pub fn new(kind: Kind, record: Option<&Record>) -> Self {
        let blank = || vec![String::new(); kind.labels().len()];
        let fields = match record {
            None => blank(),
            Some(r) => periods::fields(r).or_else(|| funding::fields(r)).or_else(|| budget::fields(r)).unwrap_or_else(blank),
        };
        let mut draft = Self { kind, replace: record.is_some(), original: fields.clone(), fields, discard: false };
        if record.is_none() && matches!(kind, Kind::Budget | Kind::Spending | Kind::BudgetLog | Kind::Spread | Kind::Benefit) {
            for (at, value) in budget::defaults(kind) {
                draft.fields[at] = value.into();
                draft.original[at] = value.into();
            }
        }
        draft
    }
    pub fn changed(&self) -> bool {
        self.fields != self.original
    }
    fn money(&self, currency: usize, amount: usize, required: bool) -> Result<Option<Money>, String> {
        let (c, a) = (&self.fields[currency], &self.fields[amount]);
        match (c.is_empty(), a.is_empty()) {
            (true, true) if !required => Ok(None),
            (false, false) => Ok(Some(Money { currency: c.clone(), amount: a.clone() })),
            _ if required => Err("Enter both a three-letter currency and an amount. Nothing was changed.".into()),
            _ => Err("Enter both the currency and the amount, or leave both blank. Nothing was changed.".into()),
        }
    }
    pub fn record(&self) -> Result<Record, String> {
        Ok(match self.kind {
            Kind::Calendar | Kind::Period => periods::record(self),
            Kind::Source | Kind::Funding => funding::record(self)?,
            Kind::Budget | Kind::Spending | Kind::BudgetLog | Kind::Spread | Kind::Benefit => budget::record(self)?,
        })
    }
    pub fn command(&self) -> Result<Command, String> {
        Ok(Command::EditFinance { edit: Edit::Save { record: self.record()?, replace: self.replace } })
    }
}

#[derive(Debug)]
pub struct Removal {
    pub key: String,
    pub text: String,
}

/// A pending "Store period performance" request (RESOURCES-015): the period and whether it replaces a stored one.
#[derive(Debug)]
pub struct StoreAsk {
    pub period_id: String,
    pub text: String,
    pub replace: bool,
}

#[derive(Debug)]
pub struct Manager {
    pub tab: Tab,
    pub draft: Option<Draft>,
    pub remove: Option<Removal>,
    pub store: Option<StoreAsk>,
}
impl Manager {
    pub fn new(tab: Tab) -> Self {
        Self { tab, draft: None, remove: None, store: None }
    }
    pub fn request_close(&mut self) -> bool {
        if let Some(d) = &mut self.draft
            && d.changed()
        {
            d.discard = true;
            return false;
        }
        true
    }
}

/// What the lists need from the open project, read once per frame.
struct View {
    records: Vec<Record>,
    report: Option<sam_commands::finance_network::FinanceReport>,
    problem: Option<String>,
    wbs: Vec<(String, String)>,
}
fn view(doc: &ProjectDocument, session: &sam_commands::Session) -> View {
    let wbs = doc.input.wbs.iter().map(|w| (w.id.clone(), doc.wbs_names.get(&w.id).cloned().unwrap_or_default())).collect();
    match read(doc) {
        Err(e) => View { records: vec![], report: None, problem: Some(e), wbs },
        Ok(records) => match finance_report(session) {
            Ok(report) => View { records, report: Some(report), problem: None, wbs },
            Err(e) => View { records, report: None, problem: Some(e), wbs },
        },
    }
}

/// Plain words for the one refusal the draft cannot avoid by form alone.
fn plain(kind: Kind, error: String) -> String {
    if error.starts_with("Duplicate finance identity") {
        return "That ID is already in use (IDs are compared ignoring capital letters). Choose another. Nothing was changed.".into();
    }
    if error.starts_with("Choose a new finance identity") {
        return match kind {
            Kind::Funding => "This source already has an allocation in this project. Use Edit on its row. Nothing was changed.".into(),
            Kind::Budget => "This scope already has a budget. Use Edit on its row. Nothing was changed.".into(),
            Kind::Spread => "This scope already has a budget spread. Use Edit on its row. Nothing was changed.".into(),
            _ => "That ID is already in use (IDs are compared ignoring capital letters). Choose another. Nothing was changed.".into(),
        };
    }
    error
}

fn choice_options(kind: Kind, i: usize, v: &View, own: &str) -> Vec<(String, String)> {
    match kind {
        Kind::Calendar | Kind::Period => periods::choice_options(i, v),
        Kind::Source | Kind::Funding => funding::choice_options(kind, i, v, own),
        Kind::Budget | Kind::Spending | Kind::BudgetLog | Kind::Spread | Kind::Benefit => budget::choice_options(kind, i, v),
    }
}

fn form(ui: &mut egui::Ui, d: &mut Draft, v: &View) {
    crate::kit::rule(ui);
    crate::theme::strong(ui, told(d.kind.title(d.replace)));
    let own = d.fields.first().cloned().unwrap_or_default();
    crate::layout::form_grid("finance-fields").show(ui, |ui| {
        for (i, label) in d.kind.labels().iter().enumerate() {
            let l = ui.label(told(*label));
            let fixed = d.replace && d.kind.is_key(i);
            if d.kind.is_choice(i) {
                let options = choice_options(d.kind, i, v, &own);
                let shown = options
.iter()
.find(|(value, _)| *value == d.fields[i])
.map_or_else(|| if d.fields[i].is_empty() { "(choose)".to_string() } else { format!("Unknown: {}", d.fields[i]) }, |(_, text)| text.clone());
                ui.add_enabled_ui(!fixed, |ui| {
                    egui::ComboBox::from_id_salt(format!("finance-choice-{i}"))
.width(310.)
.selected_text(word(shown))
.show_ui(ui, |ui| {
                            for (value, text) in options {
                                ui.selectable_value(&mut d.fields[i], value, told(text));
                            }
                        })
.response
.labelled_by(l.id);
                });
            } else if label.contains("(YYYY-MM-DD)") {
                // Every finance date (spending, budget change, benefit, period start and end) takes the shared date field.
                ui.add_enabled_ui(!fixed, |ui| {
                    ui.add(crate::date_picker::DateEdit::new(&mut d.fields[i], crate::date_picker::Kind::Date).name(*label).width(310.)).labelled_by(l.id);
                });
            } else {
                ui.add_enabled_ui(!fixed, |ui| {
                    ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut d.fields[i])).labelled_by(l.id);
                });
            }
            ui.end_row();
        }
    });
    ui.small(told(d.kind.hint()));
}

fn edit_button(ui: &mut egui::Ui, on: bool, text: String) -> bool {
    ui.add_enabled(on, crate::kit::cmd(&text)).clicked()
}

impl App {
    pub fn finance_body(&mut self, ui: &mut egui::Ui, m: &mut Manager) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, match m.tab {
            Tab::Periods => "Finance: Financial Periods",
            Tab::Funding => "Project Funding Sources",
            Tab::Budget => "Project Budget and Spending",
            Tab::EarnedValue => "Finance: Earned Value",
        });
        let Some(s) = &self.session else {
            return (true, None);
        };
        let editable = self.can_edit_project();
        let v = view(s.document(), s);
        let mut command: Option<Result<Command, String>> = None;
        let mut back = false;
        crate::kit::row(ui, |ui| {
            for tab in [Tab::Periods, Tab::Funding, Tab::Budget, Tab::EarnedValue] {
                if crate::theme::tab(ui, m.tab == tab, tab.title()).clicked() && m.tab != tab && m.draft.is_none() && m.remove.is_none() && m.store.is_none() {
                    m.tab = tab;
                }
            }
        });
        let ok = editable && v.problem.is_none();
        let mut start: Option<Draft> = None;
        let mut removal: Option<Removal> = None;
        let mut store: Option<StoreAsk> = None;
        // FIN-BUDGET-3: copy an enterprise financial calendar and its periods into the project (standalone workspace).
        let mut copy: Option<sam_domain::finance_dictionary::EnterpriseCalendar> = None;
        // r19: the chosen tab's page framed under the tabs (window rule 12), not hanging from the row of tabs.
        crate::kit::tab_body(ui, |ui| {
            if m.tab == Tab::Periods {
                ui.label(told(SCOPE));
            }
            if !editable {
                ui.colored_label(COPPER_TEXT, tr("View only: this account cannot edit the shared project."));
            }
            if let Some(e) = &v.problem {
                ui.colored_label(CRITICAL, told(e));
            }
            if m.tab == Tab::Periods && m.draft.is_none() && m.remove.is_none() && m.store.is_none() {
                if self.lan.active() {
                    ui.small(tr("Enterprise financial calendars are copied into a project from a standalone workspace."));
                } else {
                    let calendars = self.store.as_ref().and_then(|w| w.finance_dictionary().ok()).map(|d| d.dictionary.period_calendars).unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        for c in &calendars {
                            if edit_button(ui, ok, format!("Copy enterprise calendar {} ({} periods)", c.id, c.periods.len())) {
                                copy = Some(c.clone());
                            }
                        }
                    });
                }
            }
            if let Some(d) = &mut m.draft {
                form(ui, d, &v);
                if d.discard {
                    ui.colored_label(COPPER_TEXT, tr("Discard this unsaved finance draft?"));
                    crate::kit::row(ui, |ui| {
                        if ui.add(crate::kit::cmd("Discard finance draft")).clicked() {
                            back = true;
                        }
                        if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                            d.discard = false;
                        }
                    });
                } else {
                    crate::kit::row(ui, |ui| {
                        if ui.add_enabled(ok, crate::kit::cmd(d.kind.save_label())).clicked() {
                            command = Some(d.command());
                        }
                        if ui.add(crate::kit::cmd("Cancel edit")).clicked() {
                            if d.changed() {
                                d.discard = true;
                            } else {
                                back = true;
                            }
                        }
                    });
                }
            } else if let Some(a) = &m.store {
                crate::kit::rule(ui);
                crate::theme::strong(ui, if a.replace { tr("Replace stored performance") } else { tr("Store period performance") });
                ui.label(trs(format!("Period {}.", a.text)));
                ui.label(tr("Each assignment with an actual saves its actual units and cost for this period: the current actual minus what the earlier stored periods of the same calendar hold. Stored rows are not changed by later edits to the assignments."));
                crate::kit::row(ui, |ui| {
                    if ui.add_enabled(ok, egui::Button::new(if a.replace { tr("Replace stored performance") } else { tr("Store performance") })).clicked() {
                        command = Some(Ok(Command::EditFinance { edit: Edit::StorePeriod { period_id: a.period_id.clone(), replace: a.replace, figures: None } }));
                    }
                    if ui.add(crate::kit::cmd("Cancel store")).clicked() {
                        back = true;
                    }
                });
            } else if let Some(r) = &m.remove {
                crate::kit::rule(ui);
                if r.key.starts_with("period:") {
                    ui.label(sam_domain::finance_periods::DELETE_CONFIRM);
                    ui.small(trs(format!("Period to delete: {}", r.text)));
                    if v.records.iter().any(|x| matches!(x, sam_domain::finance::Record::PeriodPerformance { period_id, rows, activities, .. }
                        if Some(period_id.as_str()) == r.key.strip_prefix("period:") && (!rows.is_empty() || !activities.is_empty())))
                    {
                        ui.colored_label(COPPER_TEXT, sam_domain::finance_periods::DELETE_STORED_REFUSAL);
                    }
                } else {
                    ui.label(trs(format!("Remove {}?", r.text)));
                    ui.label(tr("A record that other records refer to cannot be removed. Unlink or remove those first."));
                }
                // UI-03 Funding Source in Use and the financial calendar and period uses (from the standard help, to be
                let uses = sam_commands::in_use::finance_record(&v.records, &r.key);
                if !uses.is_empty() {
                    ui.colored_label(COPPER_TEXT, trs(format!("In use: {}", sam_commands::in_use::summary(&uses))));
                    egui::ScrollArea::vertical().id_salt("finance-in-use").max_height(140.).show(ui, |ui| {
                        for u in &uses {
                            ui.small(told(u.line()));
                        }
                    });
                }
                // Select Replacement Funding Source (UI-03): delete the source and move its funding row.
                if let Some(source) = r.key.strip_prefix("source:")
                    && ok
                    && !uses.is_empty()
                {
                    let others = crate::replacement_ui::choices(
                        v.records.iter().filter_map(|x| match x {
                            sam_domain::finance::Record::Source { id, name, .. } => Some((id.as_str(), name.as_str())),
                            _ => None,
                        }),
                        source,
);
                    let doc = s.document();
                    if let Some(replace) = crate::replacement_ui::picker(
                        ui,
                        "funding-source",
                        "Delete and move its funding to another source",
                        "Delete source and move its funding",
                        &others,
                        |to| sam_commands::replacement::funding_source(doc, source, to),
                        |to, _| Command::ReplaceFundingSource { id: source.to_string(), replacement: Some(to.to_string()) },
) {
                        command = Some(Ok(replace));
                    }
                    if let Some(delete) = crate::replacement_ui::without_replacement(
                        ui,
                        "funding-source",
                        "Delete without a replacement",
                        "Delete source and its funding",
                        sam_commands::replacement::funding_source_without_replacement(doc, source),
                        |_| Command::ReplaceFundingSource { id: source.to_string(), replacement: None },
) {
                        command = Some(Ok(delete));
                    }
                }
                crate::kit::row(ui, |ui| {
                    if ui.add_enabled(ok && uses.is_empty(), crate::kit::cmd("Remove record")).clicked() {
                        command = Some(Ok(Command::EditFinance { edit: Edit::Remove { key: r.key.clone() } }));
                    }
                    if ui.add(crate::kit::cmd("Cancel removal")).clicked() {
                        back = true;
                    }
                });
            } else {
                let height = (ui.ctx().content_rect().height() - 300.).clamp(100., 320.);
                egui::ScrollArea::vertical().id_salt("finance-list").max_height(height).show(ui, |ui| match m.tab {
                    Tab::Periods => periods::list(ui, &v, ok, &mut start, &mut removal, &mut store),
                    Tab::Funding => funding::list(ui, &v, ok, &mut start, &mut removal),
                    Tab::Budget => budget::list(ui, &v, ok, &mut start, &mut removal),
                    Tab::EarnedValue => earned_value::list(ui, s),
                });
            }
        });
        if start.is_some() {
            m.draft = start;
        }
        if removal.is_some() {
            m.remove = removal;
        }
        if store.is_some() {
            m.store = store;
        }
        if back {
            m.draft = None;
            m.remove = None;
            m.store = None;
        }
        if let Some(calendar) = copy {
            let existing: std::collections::BTreeSet<String> = v.records.iter().map(Record::key).collect();
            // The calendar and its periods are one copy: one Review Changes and one Undo step, all or none
            // (edit_rules.rs rule 2).
            let commands = calendar.project_records().into_iter().map(|record| {
                let replace = existing.contains(&record.key());
                Command::EditFinance { edit: Edit::Save { record, replace } }
            }).collect();
            if let Err(e) = self.apply_all(commands) {
                return (false, Some(Err(format!("Copying enterprise calendar {} stopped: {e}. Nothing was copied.", calendar.id))));
            }
            self.report(Ok(format!("Enterprise calendar {} copied with {} period(s). Commit saves.", calendar.id, calendar.periods.len() + 1)));
        }
        if let Some(c) = command {
            let kind = m.draft.as_ref().map(|d| d.kind);
            let outcome = c.and_then(|c| self.apply(c).map_err(|e| kind.map_or(e.clone(), |k| plain(k, e))));
            match outcome {
                Ok(()) => {
                    m.draft = None;
                    m.remove = None;
                    m.store = None;
                    self.dialog_error = None;
                    self.report(Ok(if self.lan.active() {
                        "Reading the shared Preview.".into()
                    } else {
                        "Finance changed. Commit saves it; Undo and Redo are available.".into()
                    }));
                }
                Err(e) => return (false, Some(Err(e))),
            }
        }
        crate::kit::rule(ui);
        ui.small(tr("Changes are shown in Review Changes first. A shared project is saved only when you confirm the review."));
        (crate::list_dialog::close_button(ui) && m.request_close(), None)
    }
}
