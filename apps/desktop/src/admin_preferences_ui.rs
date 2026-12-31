//! Admin > Admin Preferences (ADMINISTRATION-006 part 2): the ten release 22 tabs over the one revisioned record.
//! Standalone, the dialog reads and saves the local workspace; with a shared project open it uses SAM's own server
//! (a server administrator reviews and commits; other accounts cannot). Every change goes through Review Changes:
//! the Preview names each changed setting in plain words and Confirm saves only what was reviewed.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::footer_enabled};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::{admin_preferences::{self, Preview, Request}, lan::PreviewCommit};
use sam_domain::admin_preferences::{
    BaselineEarnedValue, CostSpread, EtcTechnique, Industry, PercentCompleteTechnique, Preferences, Settings,
    SummaryInterval, Weekday, Change, Site, RATE_TYPE_DEFAULT_TITLES,
};
use crate::jobs::wait;
use sam_lan_client::Client;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab { General, DataLimits, IdLengths, TimePeriods, EarnedValue, Reports, Options, RateTypes, Industry, ExceptionSites }

const TABS: [(Tab, &str); 10] = [
    (Tab::General, "General"), (Tab::DataLimits, "Data Limits"), (Tab::IdLengths, "ID Lengths"),
    (Tab::TimePeriods, "Time Periods"), (Tab::EarnedValue, "Earned Value"), (Tab::Reports, "Reports"),
    (Tab::Options, "Options"), (Tab::RateTypes, "Rate Types"), (Tab::Industry, "Industry"),
    (Tab::ExceptionSites, "Exception Site List"),
];

const WEEKDAYS: [(Weekday, &str); 7] = [
    (Weekday::Sunday, "Sunday"), (Weekday::Monday, "Monday"), (Weekday::Tuesday, "Tuesday"), (Weekday::Wednesday, "Wednesday"),
    (Weekday::Thursday, "Thursday"), (Weekday::Friday, "Friday"), (Weekday::Saturday, "Saturday"),
];
const INTERVALS: [(SummaryInterval, &str); 5] = [
    (SummaryInterval::Day, "Day"), (SummaryInterval::Week, "Week"), (SummaryInterval::Month, "Month"),
    (SummaryInterval::Quarter, "Quarter"), (SummaryInterval::Year, "Year"),
];
/// SAM's seven stored industries.
#[cfg(test)]
const INDUSTRIES: [(Industry, &str); 7] = [
    (Industry::EngineeringAndConstruction, "Engineering and Construction"), (Industry::Government, "Government"),
    (Industry::AerospaceAndDefense, "Aerospace and Defense"), (Industry::HighTechnology, "High-Technology"),
    (Industry::ManufacturingAndOthers, "Manufacturing and Others"), (Industry::Utilities, "Utilities"),
    (Industry::OilAndGas, "Oil and Gas"),
];

/// The words release 22 shows for a value, used by the dialog and its tests.
fn words<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(v, _)| *v == value).map_or("", |(_, w)| w)
}

enum Operation {
    Read,
    Preview(Request),
    Commit(PreviewCommit<Request>),
}

enum Reply {
    Read(Result<Preferences, String>),
    Preview(Result<Preview, String>),
    Commit(Result<Preferences, String>),
}

fn start(ctx: &egui::Context, origin: String, operation: Operation) -> Result<Receiver<Reply>, String> {
    crate::jobs::spawn("sam-admin-preferences", ctx, crate::jobs::job!(move {
        let reply = match Client::from_env(&origin) {
            Err(error) => match operation {
                Operation::Read => Reply::Read(Err(error)),
                Operation::Preview(_) => Reply::Preview(Err(error)),
                Operation::Commit(_) => Reply::Commit(Err(error)),
            },
            Ok(client) => match operation {
                Operation::Read => Reply::Read(wait!(client.admin_get("/api/v1/admin/preferences")).map_err(|e| e.to_string())),
                Operation::Preview(request) => Reply::Preview(
                    wait!(client.admin_post("/api/v1/admin/preferences-preview", &request)).map_err(|e| e.to_string())),
                Operation::Commit(commit) => Reply::Commit(
                    wait!(client.admin_post::<serde_json::Value>("/api/v1/admin/preferences", &commit)).map_err(|e| e.to_string())
.and_then(|v| serde_json::from_value::<Preferences>(v["after"].clone())
.map_err(|_| "The server returned an unexpected answer. Read the preferences again.".to_string()))),
            },
        };
        reply
    })).map_err(|error| format!("Could not start the Admin Preferences request: {error}"))
}

#[derive(Debug)]
struct Review {
    request: Request,
    sha: String,
    lines: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct AdminPreferences {
    /// The SAM server when a shared project is open; None for the local workspace.
    origin: Option<String>,
    started: bool,
    saved: Option<Preferences>,
    draft: Option<Settings>,
    tab: Tab,
    report_set: usize,
    site_selected: Option<usize>,
    review: Option<Review>,
    waiting: Option<Receiver<Reply>>,
    committing: bool,
}

impl AdminPreferences {
    pub(crate) fn new(origin: Option<String>) -> Self {
        Self { origin, started: false, saved: None, draft: None, tab: Tab::General, report_set: 0, site_selected: None,
               review: None, waiting: None, committing: false }
    }

    fn request(&self) -> Result<Request, String> {
        let (saved, draft) = self.saved.as_ref().zip(self.draft.as_ref()).ok_or("The preferences are not loaded.")?;
        Ok(Request { change: Change { expected_revision: saved.revision, settings: draft.clone() } })
    }

    fn adopt(&mut self, saved: Preferences) {
        crate::rate_display::set_first_day_of_week(saved.settings.general.first_day_of_week);
        // Time Periods (hours per day, week, month, year; use assigned calendar) size every duration and unit shown,
        // locally or on the server (fmtsweep).
        crate::rate_display::set_time_periods(&saved.settings.time_periods);
        // Saved Rate Types reach every rate type list at once, as the standard do.
        crate::rate_display::set_rate_types(saved.settings.rate_types.clone());
        self.draft = Some(saved.settings.clone());
        self.saved = Some(saved);
        self.review = None;
        self.committing = false;
        self.site_selected = None;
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
                Ok("Admin Preferences loaded.".into())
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
                Ok(format!("Admin Preferences saved."))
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
            Operation::Read => Reply::Read(admin_preferences::read(store)),
            Operation::Preview(request) => Reply::Preview(admin_preferences::preview(store, &request)),
            Operation::Commit(commit) => Reply::Commit(admin_preferences::commit(store, commit)),
        };
        let committed = matches!(reply, Reply::Commit(_));
        let result = self.receive(reply);
        if result.is_err() { self.committing = false; }
        // A saved Time Periods or Rate Types change reaches every duration, unit and rate list at once.
        if result.is_ok() { crate::rate_display::refresh_from(store); }
        // The Activities rows keep a few texts built once: build them again after a save (fmtsweep).
        if committed && result.is_ok() { app.refresh_rows(); }
        Some(result)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Admin Preferences");
        let mut outcome = None;
        // Help > Online Help and F1 use the saved location (INTERFACE-029).
        if let Some(saved) = &self.saved {
            crate::help::remember_online_help(&saved.settings.options.online_help_url, saved.settings.options.always_launch_online_help);
        }
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    let committed = matches!(reply, Reply::Commit(_));
                    let result = self.receive(reply);
                    if result.is_err() { self.committing = false; }
                    // A choice saved on the server shows at once too (fmtsweep).
                    if committed && result.is_ok() { app.refresh_rows(); }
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
                    outcome = Some(Err("The Admin Preferences request stopped. Open Admin Preferences again.".into()));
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
            ui.label(tr("The preferences could not be read. Close this window and open it again."));
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        } else {
            // Where these are kept, and who may change them, is in Help (dlg-admin); the standard window names no store.
            // The standard tab column on the left.
            let (draft, report_set, site_selected, shared) = (&mut self.draft, &mut self.report_set, &mut self.site_selected, self.origin.is_some());
            crate::theme::side_tabs(ui, &TABS, &mut self.tab, |ui, tab| {
                // One height for every tab, short enough that the footer row stays on screen: a long tab scrolls inside the pane.
                let pane = (ui.ctx().content_rect().height() - 330.).clamp(180., 400.);
                egui::ScrollArea::vertical().id_salt("admin-preferences-pane").min_scrolled_height(pane).max_height(pane).auto_shrink([false, false]).show(ui, |ui| {
                    if let Some(settings) = draft.as_mut() {
                        tab_body(ui, tab, settings, report_set, site_selected, shared);
                    }
                });
            });
            ui.add_space(crate::layout::SP_MD);
            crate::kit::rule(ui);
            let changed = self.saved.as_ref().zip(self.draft.as_ref()).is_some_and(|(s, d)| s.settings != *d);
            // The standard Help and Close at the right of the foot; SAM's Review Changes and Discard Changes left of them.
            close = crate::theme::help_close_row(ui, "dlg-admin", |ui| {
                if ui.add_enabled(changed, crate::kit::cmd("Review Changes…")).clicked() {
                    match self.request() {
                        Ok(request) => operation = Some(Operation::Preview(request)),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
                if ui.add_enabled(changed, crate::kit::cmd("Discard Changes")).clicked() {
                    self.draft = self.saved.as_ref().map(|s| s.settings.clone());
                    self.site_selected = None;
                }
            });
        }
        if let Some(operation) = operation {
            if let Some(result) = self.run(app, ctx, operation) { outcome = Some(result); }
        }
        (close, outcome)
    }
}

fn number(ui: &mut egui::Ui, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>) {
    let caption = ui.label(told(label));
    ui.add(egui::DragValue::new(value).range(range)).labelled_by(caption.id);
    ui.end_row();
}

fn number_box(ui: &mut egui::Ui, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>, width: f32) {
    let caption = ui.label(told(label));
    let key = ui.make_persistent_id(("ap-number-box", label));
    let mut text = ui
.data(|d| d.get_temp::<(String, u32)>(key))
.filter(|(_, v)| v == value)
.map_or_else(|| value.to_string(), |(t, _)| t);
    ui.add(egui::TextEdit::singleline(&mut text).desired_width(crate::kit::within(ui, width))).labelled_by(caption.id);
    if let Ok(n) = text.trim().parse::<u32>() && range.contains(&n) {
        *value = n;
    }
    ui.data_mut(|d| d.insert_temp(key, (text, *value)));
    ui.end_row();
}

fn text(ui: &mut egui::Ui, label: &str, value: &mut String, width: f32) {
    let caption = ui.label(told(label));
    ui.add(egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, width))).labelled_by(caption.id);
    ui.end_row();
}

/// A number kept in tenths (hours) or hundredths, shown with its decimals.
fn scaled(ui: &mut egui::Ui, label: &str, value: &mut u32, scale: f64, decimals: usize, enabled: bool) {
    let caption = ui.label(told(label));
    let mut shown = f64::from(*value) / scale;
    let response = ui.add_enabled(enabled, egui::DragValue::new(&mut shown).fixed_decimals(decimals).speed(1.0 / scale)).labelled_by(caption.id);
    if response.changed() { *value = (shown.max(0.) * scale).round() as u32; }
    ui.end_row();
}

fn combo<T: Copy + PartialEq>(ui: &mut egui::Ui, label: &str, table: &[(T, &'static str)], value: &mut T) {
    let caption = ui.label(told(label));
    egui::ComboBox::from_id_salt(label).selected_text(told(words(table, *value))).show_ui(ui, |ui| {
        for (v, w) in table { ui.selectable_value(value, *v, word(*w)); }
    }).response.labelled_by(caption.id);
    ui.end_row();
}

fn tab_body(ui: &mut egui::Ui, tab: Tab, s: &mut Settings, report_set: &mut usize, site_selected: &mut Option<usize>, shared: bool) {
    match tab {
        Tab::General => {
            crate::layout::form_grid("ap-general").num_columns(2).show(ui, |ui| {
                text(ui, "Code Separator", &mut s.general.code_separator, 40.);
                combo(ui, "First day of week", &WEEKDAYS, &mut s.general.first_day_of_week);
                number_box(ui, "Default Duration (days)", &mut s.general.default_duration_days, 1..=999, 60.);
            });
            ui.checkbox(&mut s.general.finish_date_filters_use_start_of_period, tr("Finish date filters use start of Current Date, Week, and Month"));
            ui.checkbox(&mut s.general.password_policy_enabled, tr("Enable password policy"));
            if shared {
                ui.checkbox(&mut s.general.project_checker_enabled, tr("Enable Project Checker"));
            }
            // What the policy asks of a password is in Help (dlg-admin); the standard tab shows only the check box.
        }
        Tab::DataLimits => {
            crate::layout::band_heading(ui, "Data Limits");
            ui.label(tr("Specify the maximum number of levels for trees."));
            let d = &mut s.data_limits;
            crate::layout::form_grid("ap-limits").num_columns(2).show(ui, |ui| {
                number(ui, "EPS/WBS tree maximum levels", &mut d.eps_wbs_levels, 1..=25);
                number(ui, "OBS tree maximum levels", &mut d.obs_levels, 1..=25);
                number(ui, "Resources tree maximum levels", &mut d.resource_levels, 1..=25);
                number(ui, "Role tree maximum levels", &mut d.role_levels, 1..=25);
                number(ui, "Cost Account tree maximum levels", &mut d.cost_account_levels, 1..=25);
                number(ui, "Activity Code tree maximum levels", &mut d.activity_code_levels, 1..=25);
                number(ui, "Resource Code tree maximum levels", &mut d.resource_code_levels, 1..=25);
                number(ui, "Project Code tree maximum levels", &mut d.project_code_levels, 1..=25);
                number(ui, "Role Code tree maximum levels", &mut d.role_code_levels, 1..=25);
                number(ui, "Assignment Code tree maximum levels", &mut d.assignment_code_levels, 1..=25);
            });
            crate::kit::rule(ui);
            crate::layout::form_grid("ap-limits-2").num_columns(2).show(ui, |ui| {
                number(ui, "Maximum activity codes per project", &mut d.activity_codes_per_project, 1..=500);
                number(ui, "Maximum baselines per project", &mut d.baselines_per_project, 1..=99);
                number(ui, "Maximum baselines copied with project", &mut d.baselines_copied_with_project, 0..=99);
                number(ui, "Maximum Financial Period Calendars", &mut d.financial_period_calendars, 1..=99);
            });
        }
        Tab::IdLengths => {
            ui.label(tr("Specify the maximum number of characters to allow for ID fields at each tree level."));
            let i = &mut s.id_lengths;
            crate::layout::form_grid("ap-ids").num_columns(2).show(ui, |ui| {
                number(ui, "Project ID maximum characters", &mut i.project, 1..=40);
                number(ui, "WBS Code maximum characters", &mut i.wbs_code, 1..=40);
                number(ui, "Resource ID maximum characters", &mut i.resource, 1..=40);
                number(ui, "Activity ID maximum characters", &mut i.activity, 1..=40);
                number(ui, "Cost Account ID maximum characters", &mut i.cost_account, 1..=40);
                number(ui, "Role ID maximum characters", &mut i.role, 1..=40);
            });
        }
        Tab::TimePeriods => {
            let t = &mut s.time_periods;
            crate::layout::section(ui, "Hours per Time Period", |ui| {
                ui.label(tr("Specify the number of work hours for each time period."));
                crate::layout::form_grid("ap-hours").num_columns(2).show(ui, |ui| {
                    scaled(ui, "Hours/Day", &mut t.hours_per_day_tenths, 10., 1, true);
                    scaled(ui, "Hours/Week", &mut t.hours_per_week_tenths, 10., 1, true);
                    scaled(ui, "Hours/Month", &mut t.hours_per_month_tenths, 10., 1, true);
                    scaled(ui, "Hours/Year", &mut t.hours_per_year_tenths, 10., 1, true);
                });
                ui.checkbox(&mut t.use_assigned_calendar, tr("Use assigned calendar to specify the number of work hours for each time period"));
            });
            crate::layout::section(ui, "Time Period Abbreviations", |ui| {
                ui.label(tr("Specify the abbreviation for each time period."));
                crate::layout::form_grid("ap-abbr").num_columns(2).show(ui, |ui| {
                    text(ui, "Minutes", &mut t.minutes_abbreviation, 50.);
                    text(ui, "Hours", &mut t.hours_abbreviation, 50.);
                    text(ui, "Days", &mut t.days_abbreviation, 50.);
                    text(ui, "Weeks", &mut t.weeks_abbreviation, 50.);
                    text(ui, "Months", &mut t.months_abbreviation, 50.);
                    text(ui, "Years", &mut t.years_abbreviation, 50.);
                });
            });
        }
        Tab::EarnedValue => {
            let e = &mut s.earned_value;
            crate::layout::section(ui, "Technique for computing performance percent complete", |ui| {
                ui.radio_value(&mut e.percent_complete, PercentCompleteTechnique::ActivityPercentComplete, tr("Activity % Complete"));
                ui.radio_value(&mut e.percent_complete, PercentCompleteTechnique::WbsMilestones, tr("Use WBS Milestones"));
                ui.radio_value(&mut e.percent_complete, PercentCompleteTechnique::ZeroHundred, tr("0/100 % Complete"));
                ui.radio_value(&mut e.percent_complete, PercentCompleteTechnique::FiftyFifty, tr("50/50 % Complete"));
                crate::kit::row(ui, |ui| {
                    ui.radio_value(&mut e.percent_complete, PercentCompleteTechnique::Custom, tr("Custom % Complete"));
                    let custom = e.percent_complete == PercentCompleteTechnique::Custom;
                    // The standard behaviour shows the spinner with no caption of its own.
                    ui.add_enabled(custom, egui::DragValue::new(&mut e.custom_percent).range(0..=100)).accessible_name(tr("Custom % Complete value"));
                });
            });
            crate::layout::section(ui, "Technique for computing Estimate to Complete (ETC)", |ui| {
                ui.radio_value(&mut e.etc, EtcTechnique::RemainingCost, tr("ETC = remaining cost for activity"));
                ui.label(tr("or ETC = PF * (Budget at Completion - Earned Value), where:"));
                ui.radio_value(&mut e.etc, EtcTechnique::PfOne, tr("PF = 1"));
                ui.radio_value(&mut e.etc, EtcTechnique::PfOneOverCpi, tr("PF = 1/CPI"));
                ui.radio_value(&mut e.etc, EtcTechnique::PfOneOverCpiSpi, tr("PF = 1/(CPI * SPI)"));
                crate::kit::row(ui, |ui| {
                    ui.radio_value(&mut e.etc, EtcTechnique::PfFixed, tr("PF ="));
                    let fixed = e.etc == EtcTechnique::PfFixed;
                    // The standard PF box is a plain text box beside "PF ="; two decimals.
                    let shown = format!("{}.{:02}", e.performance_factor_hundredths / 100, e.performance_factor_hundredths % 100);
                    if let Some(typed) = crate::compat_fields::commit_field(ui, "ap-pf-value", &shown, "PF value", 70., fixed)
                        && let Ok(value) = typed.trim().parse::<f64>()
                        && value.is_finite() && value >= 0.
                    {
                        e.performance_factor_hundredths = (value * 100.).round() as u32;
                    }
                });
            });
            crate::layout::section(ui, "Earned value calculation", |ui| {
                crate::layout::form_grid("ap-ev-baseline").num_columns(2).show(ui, |ui| {
                    combo(ui, "When calculating earned value from a baseline use",
                        &[(BaselineEarnedValue::BudgetedPlannedDates, "Budgeted values with planned dates"),
                          (BaselineEarnedValue::BudgetedCurrentDates, "Budgeted values with current dates")],
                        &mut e.baseline_calculation);
                });
            });
        }
        Tab::Reports => {
            crate::layout::band_heading(ui, "Report Headers and Footers");
            ui.label(tr("Specify three sets of header, footer, and custom labels to place on application reports."));
            crate::kit::row(ui, |ui| {
                ui.radio_value(report_set, 0, tr("First Set"));
                ui.radio_value(report_set, 1, tr("Second Set"));
                ui.radio_value(report_set, 2, tr("Third Set"));
            });
            let n = (*report_set).min(2);
            let set = &mut s.reports[n];
            crate::layout::form_grid("ap-reports").num_columns(2).show(ui, |ui| {
                text(ui, &format!("Header Label {}", n + 1), &mut set.header, 260.);
                text(ui, &format!("Footer Label {}", n + 1), &mut set.footer, 260.);
                text(ui, &format!("Custom Label {}", n + 1), &mut set.custom, 260.);
            });
        }
        Tab::Options => {
            // Spread); SAM's own settings (XER import template, Databases, Agents) follow them.
            let o = &mut s.options;
            crate::layout::band_heading(ui, "Specify the interval to summarize and store resource spreads");
            crate::layout::group(ui, |ui| {
                ui.label(tr("Select summarization periods"));
                ui.checkbox(&mut o.summarize_by_calendar, tr("By calendar"));
                crate::layout::form_grid("ap-summary").num_columns(2).show(ui, |ui| {
                    combo(ui, "WBS Level", &INTERVALS, &mut o.wbs_level_interval);
                    combo(ui, "Resource/Role Assignment Level", &INTERVALS, &mut o.assignment_level_interval);
                });
                ui.checkbox(&mut o.summarize_by_financial_period, tr("By financial period"));
            });
            crate::layout::section(ui, "Online Help URL", |ui| {
                ui.add(egui::TextEdit::singleline(&mut o.online_help_url).desired_width(crate::kit::within(ui, 420.))).accessible_name(tr("Online Help URL"));
                ui.checkbox(&mut o.always_launch_online_help, tr("Always launch Online Help for the F1 shortcut key and context-sensitive help"));
            });
            crate::layout::section(ui, "Document Security", |ui| {
                ui.label(tr("Show security warning when launching these types of files."));
                ui.add(egui::TextEdit::singleline(&mut o.security_warning_extensions).desired_width(crate::kit::within(ui, 420.))).accessible_name(tr("Show security warning when launching these types of files."));
            });
            crate::layout::section(ui, "Cost Spread", |ui| {
                ui.label(tr("Spread cost based on"));
                ui.radio_value(&mut o.cost_spread, CostSpread::Linear, tr("Linear Spread"));
                ui.radio_value(&mut o.cost_spread, CostSpread::Unit, tr("Unit Spread"));
            });
            crate::kit::rule(ui);
            ui.label(tr("XER import template"));
            crate::dialogs::responsible_manager_import_policy(ui, &mut s.xer_responsible_manager);
            if crate::menus::outside_ui() { compat_core_writes(ui, &mut s.compat_core_writes); }
            agent_commits(ui, &mut s.agent_commits);
        }
        Tab::RateTypes => {
            crate::layout::band_heading(ui, "Resource and Role Rate Types");
            ui.label(tr("Specify titles for Resource and Role Rate Types."));
            crate::layout::table_grid("ap-rates").num_columns(2).striped(true).show(ui, |ui| {
                crate::theme::strong(ui, tr("Default Title"));
                crate::theme::strong(ui, tr("User-defined Title"));
                ui.end_row();
                for (n, title) in s.rate_types.iter_mut().enumerate() {
                    let caption = ui.label(RATE_TYPE_DEFAULT_TITLES[n]);
                    ui.add(egui::TextEdit::singleline(title).cell_width(crate::kit::within(ui, 220.))).labelled_by(caption.id);
                    ui.end_row();
                }
            }).as_grid(ui, "Rate Types");
        }
        Tab::Industry => {
            crate::layout::band_heading(ui, "Industry");
            // The standard four choices: each pair SAM keeps apart is one radio button; a stored value of
            // either half shows that button chosen, and choosing it stores the first half.
            for (value, also, title) in [
                (Industry::EngineeringAndConstruction, Industry::EngineeringAndConstruction, "Engineering and Construction"),
                (Industry::Government, Industry::AerospaceAndDefense, "Government, Aerospace and Defense"),
                (Industry::HighTechnology, Industry::ManufacturingAndOthers, "High-Technology, Manufacturing and Others"),
                (Industry::Utilities, Industry::OilAndGas, "Utilities, Oil and Gas"),
            ] {
                if ui.radio(s.industry == value || s.industry == also, told(title)).clicked() && s.industry != value && s.industry != also {
                    s.industry = value;
                }
            }
        }
        Tab::ExceptionSites => {
            crate::layout::band_heading(ui, "Exception Site List");
            crate::layout::table_grid("ap-sites").num_columns(3).striped(true).show(ui, |ui| {
                crate::theme::strong(ui, "");
                crate::theme::strong(ui, tr("Site"));
                crate::theme::strong(ui, tr("Enabled"));
                ui.end_row();
                for (index, row) in s.exception_sites.iter_mut().enumerate() {
                    let picked = *site_selected == Some(index);
                    if crate::file_grid::cell(ui, picked, format!("{}", index + 1)).clicked() { *site_selected = Some(index); }
                    let caption = ui.label(trs(format!("Site {}", index + 1)));
                    ui.add(egui::TextEdit::singleline(&mut row.site).cell_width(crate::kit::within(ui, 300.))).labelled_by(caption.id);
                    ui.checkbox(&mut row.enabled, "");
                    ui.end_row();
                }
            }).as_grid(ui, "Exception Site List");
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Add")).clicked() {
                    s.exception_sites.push(Site { site: String::new(), enabled: true });
                    *site_selected = Some(s.exception_sites.len() - 1);
                }
                if ui.add_enabled(site_selected.is_some_and(|i| i < s.exception_sites.len()), crate::kit::cmd("Delete")).clicked() {
                    if let Some(i) = site_selected.take() { s.exception_sites.remove(i); }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_cover_every_choice() {
        for (w, _) in WEEKDAYS { assert!(!words(&WEEKDAYS, w).is_empty()); }
        for (i, _) in INTERVALS { assert!(!words(&INTERVALS, i).is_empty()); }
        for (i, _) in INDUSTRIES { assert!(!words(&INDUSTRIES, i).is_empty()); }
        assert_eq!(TABS.len(), 10);
        assert_eq!(words(&INDUSTRIES, Industry::EngineeringAndConstruction), "Engineering and Construction");
    }

    #[test]
    fn request_carries_the_reviewed_revision_and_the_edited_settings() {
        let mut dialog = AdminPreferences::new(None);
        assert!(dialog.request().is_err(), "nothing to review before the preferences are loaded");
        let saved = Preferences::default();
        dialog.adopt(saved.clone());
        dialog.draft.as_mut().unwrap().general.default_duration_days = 7;
        let request = dialog.request().unwrap();
        assert_eq!(request.change.expected_revision, saved.revision);
        assert_eq!(request.change.settings.general.default_duration_days, 7);
        // The Preview of that request names the one changed setting.
        let preview = admin_preferences::preview_against(&saved, &request).unwrap();
        // The Preview also names the revision it writes.
        assert_eq!(preview.lines.iter().filter(|l| l.contains("Default Duration")).count(), 1, "{:?}", preview.lines);
        assert!(preview.lines.iter().all(|l| l.contains("Default Duration") || l.contains("revision")), "{:?}", preview.lines);
    }
}

/// Databases: writing activities, relationships, assignments, WBS, resources and roles into a
/// company database. OFF by default, and allowed only on the databases listed here as test databases, each by the
fn compat_core_writes(ui: &mut egui::Ui, setting: &mut sam_domain::admin_preferences::CompatCoreWrites) {
    use sam_domain::admin_preferences::{MAX_TEST_DATABASES, TestDatabase};
    crate::layout::section(ui, "Enterprise databases", |ui| {
        ui.checkbox(&mut setting.enabled, tr("Write activities, relationships, assignments, WBS, resources and roles (marked test databases only)"));
        let mut remove = None;
        for (index, db) in setting.test_databases.iter_mut().enumerate() {
            crate::kit::row(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut db.name).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).hint_text(tr("Name")));
                ui.add(egui::TextEdit::singleline(&mut db.fingerprint).desired_width(crate::kit::within(ui, crate::layout::W_LONG)).hint_text(tr("Test fingerprint")));
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            setting.test_databases.remove(index);
        }
        if setting.test_databases.len() < MAX_TEST_DATABASES && ui.add(crate::kit::cmd("Add Test Database")).clicked() {
            setting.test_databases.push(TestDatabase::default());
        }
        if let Err(error) = setting.validate() {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
    });
}

/// Agents: an AI agent connected through `sam-scheduler mcp` may
/// preview any change, and its Commit asks a person every time, except on the projects listed here. Empty (the
/// default) means every agent Commit asks.
fn agent_commits(ui: &mut egui::Ui, setting: &mut sam_domain::admin_preferences::AgentCommits) {
    use sam_domain::admin_preferences::MAX_AGENT_COMMIT_PROJECTS;
    crate::layout::section(ui, "Agents", |ui| {
        // SAM-only (no counterpart): the projects an MCP agent saves without asking a person. How it works is in Help.
        ui.label(tr("Projects agents may save without approval"));
        let mut remove = None;
        for (index, id) in setting.projects.iter_mut().enumerate() {
            crate::kit::row(ui, |ui| {
                ui.add(egui::TextEdit::singleline(id).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).hint_text(tr("Project ID")));
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            setting.projects.remove(index);
        }
        if setting.projects.len() < MAX_AGENT_COMMIT_PROJECTS && ui.add(crate::kit::cmd("Add Project")).clicked() {
            setting.projects.push(String::new());
        }
        if let Err(error) = setting.validate() {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
    });
}
