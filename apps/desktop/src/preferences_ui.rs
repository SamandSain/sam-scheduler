//! Edit > User Preferences (INTERFACE-019 part 1, STRUCTURE-014): the signed-in user's Time Units, Dates and
//! Currency display choices. Standalone, the dialog reads and saves the local workspace's one user; with a shared
//! project open it reads and saves the signed-in account's own record on SAM's server. A save takes effect at once
//! for every duration shown (crate::rate_display); stored values and calculations never change.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::app::App;
use eframe::egui;
use sam_commands::user_preferences::{self as commands, Saved};
use sam_commands::lan::PreviewCommit;
use sam_domain::{
    admin_preferences::{Preferences as AdminPreferences, TimePeriods},
    user_preferences::{
        Change, Currency, DateCalendar, DateOrder, DateParts, Dates, NegativeStyle, Preferences, Settings, TimeUnit,
        TimeUnits, UnitScale, UnitsPerTime, FinancialPeriods, RoleLimitSource, format_amount, format_date, format_duration,
    },
};
use sam_lan_client::Client;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab { TimeUnits, Dates, Currency, Application, Assistance, Calculations, ResourceAnalysis, StartupFilters, RoleProfile, Password }

/// The standard tabs in the 25.12 release's order: Time Units, Dates, Currency,
/// Assistance, Application, Password, Resource Analysis, Calculations, Startup Filters.
/// The 25.12 release has no Financial Periods tab: its range is Application > Financial Period Data.
const TABS: [(Tab, &str); 9] = [
    (Tab::TimeUnits, "Time Units"), (Tab::Dates, "Dates"), (Tab::Currency, "Currency"), (Tab::Assistance, "Assistance"), (Tab::Application, "Application"), (Tab::Password, "Password"),
    (Tab::ResourceAnalysis, "Resource Analysis"), (Tab::Calculations, "Calculations"), (Tab::StartupFilters, "Startup Filters"),
];
/// The standard order and words.
const ORDERS: [(DateOrder, &str); 3] = [
    (DateOrder::MonthDayYear, "Month, Day, Year"), (DateOrder::DayMonthYear, "Day, Month, Year"), (DateOrder::YearMonthDay, "Year, Month, Day"),
];
const NEGATIVES: [(NegativeStyle, &str); 2] = [(NegativeStyle::Minus, "-1,234.50"), (NegativeStyle::Parentheses, "(1,234.50)")];

fn words<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(v, _)| *v == value).map_or("", |(_, w)| w)
}

enum Operation { Read, Save(Change), Preview(Change), Commit(PreviewCommit<Change>) }

enum Reply {
    Read(Result<(Preferences, TimePeriods), String>),
    Preview(Result<(Change, sam_domain::user_preferences::Preview), String>),
    Save(Result<Saved, String>),
}

fn start(ctx: &egui::Context, origin: String, operation: Operation) -> Result<Receiver<Reply>, String> {
    crate::jobs::spawn("sam-user-preferences", ctx, crate::jobs::job!(move {
        match Client::from_env(&origin) {
            Err(error) => match operation {
                Operation::Read => Reply::Read(Err(error)),
                Operation::Preview(_) => Reply::Preview(Err(error)),
                Operation::Save(_) | Operation::Commit(_) => Reply::Save(Err(error)),
            },
            Ok(client) => {
                match operation {
                    Operation::Read => Reply::Read(match crate::jobs::wait!(client.account_get::<Preferences>("/api/v1/me/preferences"))
.map_err(|e| e.to_string())
                    {
                        // The administrative time-period factors every duration is converted with.
                        Ok(p) => crate::jobs::wait!(client.account_get::<AdminPreferences>("/api/v1/preferences"))
.map(|a| a.settings.time_periods).map_err(|e| e.to_string()).map(|f| (p, f)),
                        Err(e) => Err(e),
                    }),
                    Operation::Save(change) => Reply::Save(crate::jobs::wait!(client.account_post("/api/v1/me/preferences", &change))
.map_err(|e| e.to_string())),
                    Operation::Preview(change) => Reply::Preview(crate::jobs::wait!(client.account_post("/api/v1/me/preferences/preview", &change))
.map(|preview| (change, preview)).map_err(|e| e.to_string())),
                    Operation::Commit(approval) => Reply::Save(crate::jobs::wait!(client.account_post("/api/v1/me/preferences/commit", &approval))
.map_err(|e| e.to_string())),
                }
            }
        }
    })).map_err(|error| format!("Could not start the User Preferences request: {error}"))
}

#[derive(Debug)]
pub(crate) struct UserPreferences {
    /// The SAM server when a shared project is open; None for the local workspace.
    origin: Option<String>,
    started: bool,
    saved: Option<Preferences>,
    draft: Option<Settings>,
    review: Option<(Change, sam_domain::user_preferences::Preview)>,
    factors: TimePeriods,
    tab: Tab,
    waiting: Option<Receiver<Reply>>,
    /// Opened as the Role Profile Options window: only that group, no tabs.
    role_only: bool,
}
/// The picture walk's page choice (r18: each page beside the reference's, r16-atlas captures\user-preferences).
#[cfg(test)]
impl UserPreferences {
    pub(crate) fn walk_tab(&mut self, i: usize) {
        self.tab = TABS[i % TABS.len()].0;
    }
}

impl UserPreferences {
    pub(crate) fn new(origin: Option<String>) -> Self {
        Self {
            origin, started: false, saved: None, draft: None, review: None, tab: Tab::TimeUnits, waiting: None, role_only: false,
            factors: sam_domain::admin_preferences::Settings::default().time_periods,
        }
    }

    /// The Role Profile Options window (the standard options window for a role's usage profile): the same reviewed save as User
    /// Preferences, showing only the role profile choices.
    pub(crate) fn role_profile_options(origin: Option<String>) -> Self {
        Self { tab: Tab::RoleProfile, role_only: true, ..Self::new(origin) }
    }

    fn adopt(&mut self, saved: Preferences, factors: TimePeriods) {
        crate::rate_display::set_display(&saved.settings, &factors);
        self.draft = Some(saved.settings.clone());
        self.saved = Some(saved);
        self.factors = factors;
    }

    fn receive(&mut self, reply: Reply) -> Result<String, String> {
        match reply {
            Reply::Read(result) => {
                let (saved, factors) = result?;
                self.adopt(saved, factors);
                Ok("User Preferences loaded.".into())
            }
            Reply::Preview(result) => {
                let (change, preview) = result?;
                if self.saved.as_ref().ok_or("Read User Preferences before requesting a Preview.")?.preview(&change)? != preview {
                    return Err("The User Preferences Preview differs from the proposed settings. Nothing was saved.".into());
                }
                self.review = Some((change, preview));
                Ok("Review the proposed User Preferences.".into())
            }
            Reply::Save(result) => {
                let saved = result?;
                let revision = saved.preferences.revision;
                self.adopt(saved.preferences, self.factors.clone());
                Ok(format!("User Preferences saved. {}", saved.lines.join(" ")))
            }
        }
    }

    /// The local workspace's answer, or the start of the server request. `Some` is an immediate result.
    fn run(&mut self, app: &mut App, ctx: &egui::Context, operation: Operation) -> Option<Result<String, String>> {
        if let Some(origin) = self.origin.clone() {
            return match start(ctx, origin, operation) {
                Ok(receiver) => { self.waiting = Some(receiver); None }
                Err(error) => Some(Err(error)),
            };
        }
        let Some(store) = app.store.as_mut() else { return Some(Err("No workspace is open.".into())) };
        let factors = store.admin_preferences().map(|p| p.settings.time_periods);
        let reply = match operation {
            Operation::Read => Reply::Read(commands::read(store).and_then(|p| factors.map(|f| (p, f)))),
            Operation::Save(change) => Reply::Save(commands::save(store, &change)),
            Operation::Preview(change) => Reply::Preview(commands::preview(store, &change).map(|preview| (change, preview))),
            Operation::Commit(approval) => Reply::Save(commands::commit(store, &approval)),
        };
        Some(self.receive(reply))
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, if self.role_only { "Role Profile Options" } else { "User Preferences" });
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    let saving = matches!(reply, Reply::Save(_));
                    outcome = Some(self.receive(reply));
                    // A choice saved on the server shows at once too.
                    if saving && outcome.as_ref().is_some_and(Result::is_ok) {
                        app.refresh_rows();
                    }
                    if let Some(saved) = &self.saved {
                        app.lan.set_role_limit_source(saved.settings.role_limit_source);
                    }
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Contacting the SAM server…"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    outcome = Some(Err("The User Preferences request stopped. Open User Preferences again.".into()));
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
        if let Some((_, preview)) = &self.review {
            crate::theme::strong(ui, tr("Review User Preferences"));
            for line in &preview.lines { ui.label(told(line)); }
            let (confirm, cancel) = crate::dialogs::footer(ui, "Confirm");
            if confirm {
                if let Some((request, preview)) = self.review.take() {
                    operation = Some(Operation::Commit(PreviewCommit { request, preview_sha256: preview.preview_sha256 }));
                }
            } else if cancel {
                self.review = None;
            }
        } else if self.draft.is_none() {
            ui.label(tr("The preferences could not be read. Close this window and open it again."));
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        } else {
            // Where the preferences are kept is in Help (dlg-preferences); the standard window names no store.
            let scale = UnitScale::from_admin(&self.factors);
            // The standard tab column on the left;
            // a role-only window has no tabs.
            let page = |ui: &mut egui::Ui, tab: Tab, draft: &mut Option<Settings>| {
            if let Some(settings) = draft.as_mut() {
                match tab {
                    Tab::TimeUnits => time_units(ui, settings, &scale),
                    Tab::Dates => dates(ui, &mut settings.dates),
                    Tab::Currency => currency(ui, &mut settings.currency),
                    Tab::Application => application(ui, &mut settings.application, &mut settings.financial_periods),
                    Tab::Assistance => assistance(ui, &mut settings.assistance),
                    Tab::Calculations => {
                        calculations(ui, &mut settings.calculations, &mut settings.application.retain_lag_on_dissolve);
                        // SAM's own choice, after the standard groups so they keep the standard order.
                        use sam_domain::baselines::MatchMode;
                        ui.add_space(crate::layout::SP_SM);
                        crate::kit::row(ui, |ui| {
                            ui.label(tr("Match baseline activities by"));
                            for mode in [MatchMode::ActivityId, MatchMode::Guid] {
                                ui.radio_value(&mut settings.baseline_match, mode, told(mode.label()));
                            }
                        });
                    }
                    Tab::Password => {
                        if let Some(origin) = &self.origin {
                            crate::sign_in_ui::status(ui, origin);
                        }
                        password(ui);
                    }
                    Tab::ResourceAnalysis => resource_analysis(ui, settings),
                    Tab::RoleProfile => role_profile(ui, settings),
                    Tab::StartupFilters => {
                        // r18: the reference's page (r16-atlas captures\user-preferences\page-startup-filters.png): the Startup
                        // Filters band with the filter grid first, then the two load-on-demand boxes, then the Open Project Data
                        // band with the summary-data box (SAM had the three boxes first under a heading of its own).
                        crate::layout::band_heading(ui, "Startup Filters");
                        crate::layout::form_grid("up-startup-filters").show(ui, |ui| {
                            ui.label("");
                            crate::theme::strong(ui, tr("Current project data only"));
                            crate::theme::strong(ui, tr("View all data (No Filter)"));
                            ui.end_row();
                            for (i, row) in sam_domain::user_preferences::STARTUP_FILTER_ROWS.iter().enumerate() {
                                crate::kit::row(ui, |ui| {
                                    let (r, _) = ui.allocate_exact_size(egui::vec2(14., 14.), egui::Sense::hover());
                                    crate::icons::paint(ui.painter(), r, crate::icons::IconId::Filter, true);
                                    ui.label(*row);
                                });
                                let all = &mut settings.application.view_all[i];
                                ui.radio_value(all, false, "").on_hover_text(trs(format!("{row}: current project data only")));
                                ui.radio_value(all, true, "").on_hover_text(trs(format!("{row}: view all data (no filter)")));
                                ui.end_row();
                            }
                        });
                        ui.add_space(crate::layout::SP_SM);
                        ui.checkbox(&mut settings.application.defer_resource_summaries, tr("Resource and role summaries"));
                        ui.checkbox(&mut settings.application.defer_large_text, tr("Large text data fields"));
                        ui.add_space(crate::layout::SP_SM);
                        crate::layout::band_heading(ui, "Open Project Data");
                        ui.checkbox(&mut settings.application.restrict_to_summary_data, tr("Restrict Projects and Tracking views to summary data"));
                    }
                }
            }
            };
            if self.role_only {
                page(ui, self.tab, &mut self.draft);
            } else {
                let draft = &mut self.draft;
                // The Password tab belongs to a shared server's accounts: hidden in the first release (menus::SHARED_SERVER_UI).
                let tabs: Vec<(Tab, &str)> = TABS.iter().copied().filter(|(t, _)| (crate::menus::server_ui() && !crate::menus::browser()) || *t != Tab::Password).collect();
                // (In the browser the account is a Sam&Sain one, and its password is changed on the website, so no tab.)
                crate::theme::side_tabs(ui, &tabs, &mut self.tab, |ui, tab| page(ui, tab, draft));
            }
            ui.add_space(crate::layout::SP_MD);
            crate::kit::rule(ui);
            let changed = self.saved.as_ref().zip(self.draft.as_ref()).is_some_and(|(s, d)| s.settings != *d && d.validate().is_ok());
            let review_required = self.saved.as_ref().zip(self.draft.as_ref()).is_some_and(|(s, d)|
                s.settings.requires_review(d));
            // The standard Help and Close at the right of the foot; SAM's Save / Review Changes and Discard Changes left of them.
            close = crate::theme::help_close_row(ui, "dlg-preferences", |ui| {
                let label = if review_required { "Review Changes" } else { "Save" };
                if ui.add_enabled(changed, crate::kit::cmd(label)).clicked() {
                    if let Some((saved, draft)) = self.saved.as_ref().zip(self.draft.as_ref()) {
                        let change = Change { expected_revision: saved.revision, settings: draft.clone() };
                        operation = Some(if review_required { Operation::Preview(change) } else { Operation::Save(change) });
                    }
                }
                if ui.add_enabled(changed, crate::kit::cmd("Discard Changes")).clicked() {
                    self.draft = self.saved.as_ref().map(|s| s.settings.clone());
                }
            });
        }
        if let Some(operation) = operation {
            let saving = matches!(operation, Operation::Save(_) | Operation::Commit(_));
            if let Some(result) = self.run(app, ctx, operation) {
                // A saved choice shows at once everywhere: the display source is set (adopt), and the
                // Activities rows, which keep a few texts, are built again.
                if saving && result.is_ok() {
                    app.refresh_rows();
                }
                outcome = Some(result);
            }
        }
        if let Some(saved) = &self.saved
            && app.session.as_ref().is_some_and(|session| session.baseline_match_mode() != saved.settings.baseline_match)
        {
            let mode = saved.settings.baseline_match;
            app.lan.set_baseline_match_mode(mode);
            if let Some(session) = &mut app.session { session.set_baseline_match_mode(mode); }
            app.refresh_layout();
        }
        (close, outcome)
    }
}

fn combo<T: Copy + PartialEq>(ui: &mut egui::Ui, label: &str, table: &[(T, &'static str)], value: &mut T) {
    let caption = ui.label(told(label));
    egui::ComboBox::from_id_salt(label).selected_text(told(words(table, *value))).show_ui(ui, |ui| {
        for (v, w) in table { ui.selectable_value(value, *v, word(*w)); }
    }).response.labelled_by(caption.id);
    ui.end_row();
}

fn digits(ui: &mut egui::Ui, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>) {
    let caption = ui.label(told(label));
    ui.add(egui::DragValue::new(value).range(range)).labelled_by(caption.id);
    ui.end_row();
}

/// The 25.12 release's Time Units tab: Units Format and Duration Format, each a unit (Hour, Day, Week, Month, Year),
/// its decimals (0, 1, 2), its label check box and a sample; then the Units/Time Format. A record from before the
/// split shows its one format in both until the Duration Format is changed.
fn time_units(ui: &mut egui::Ui, s: &mut Settings, scale: &UnitScale) {
    let units: Vec<(TimeUnit, &'static str)> = [TimeUnit::Hour, TimeUnit::Day, TimeUnit::Week, TimeUnit::Month, TimeUnit::Year]
.iter().map(|u| (*u, u.word())).collect();
    let decimals: [(u32, &'static str); 3] = [(0, "0"), (1, "1"), (2, "2")];
    fn format_box(ui: &mut egui::Ui, title: &str, salt: &str, t: &mut TimeUnits, units: &[(TimeUnit, &'static str)], decimals: &[(u32, &'static str)], label: &str, sample_minutes: i64, scale: &UnitScale) {
        // The reference's framed section with its caption band (r17).
        crate::layout::section(ui, title, |ui| {
        ui.set_width(ui.available_width());
        crate::layout::form_grid(salt).num_columns(4).show(ui, |ui| {
            let caption = ui.label(tr("Unit"));
            egui::ComboBox::from_id_salt((salt, "unit")).selected_text(told(words(units, t.unit))).show_ui(ui, |ui| {
                for (v, w) in units { ui.selectable_value(&mut t.unit, *v, word(*w)); }
            }).response.labelled_by(caption.id);
            let caption = ui.label(tr("Decimals"));
            egui::ComboBox::from_id_salt((salt, "decimals")).selected_text(t.decimal_places.to_string()).show_ui(ui, |ui| {
                for (v, w) in decimals { ui.selectable_value(&mut t.decimal_places, *v, word(*w)); }
            }).response.labelled_by(caption.id);
            ui.end_row();
            // The first column is as wide for both formats, so Unit and Decimals stand level in Units and Duration Format.
            ui.scope(|ui| { crate::kit::set_min_width(ui, 150.); ui.checkbox(&mut t.show_label, told(label)); });
            // The 25.12 release's Sub-unit box, captioned with the next smaller unit ("Minutes" beside Hour, "Hours" beside Day)
            // and greyed while the label is off.
            match t.unit.smaller() {
                Some(small) => {
                    let enabled = t.show_label;
                    ui.add_enabled(enabled, egui::Checkbox::new(&mut t.sub_unit, told(small.plural())))
.on_disabled_hover_text(tr("Turn on the unit label first; this adds the smaller unit to it."));
                }
                None => { ui.label(""); }
            }
            ui.end_row();
            ui.label("");
            ui.label("");
            let caption = ui.label(tr("Sample"));
            let mut sample = format_duration(sample_minutes, scale, t).unwrap_or_else(|e| e);
            // The standard sample boxes are live and read only.
            ui.add(egui::TextEdit::singleline(&mut sample).cell_width(90.).interactive(false)).labelled_by(caption.id);
            ui.end_row();
        });
        });
    }
    // The standard samples: 41 units in hours, a duration of 10 days.
    format_box(ui, "Units Format", "up-units-format", &mut s.time_units, &units, &decimals, "Show Unit label", 41 * 60, scale);
    ui.add_space(crate::layout::SP_SM);
    let mut duration = s.durations().clone();
    format_box(ui, "Durations Format", "up-duration-format", &mut duration, &units, &decimals, "Show Duration label", 80 * 60, scale);
    if &duration != s.durations() {
        s.duration_format = Some(duration);
    }
    if s.durations() == &sam_domain::user_preferences::OWN_DURATIONS && crate::rate_display::shows_hours_for_this_project() {
        ui.label(tr("This project's durations are shown in hours, because most of its activities are shorter than a day. Any other choice here replaces that."));
    }
    ui.add_space(crate::layout::SP_SM);
    crate::layout::section(ui, "Units/Time Format", |ui| {
        ui.set_width(ui.available_width());
        ui.label(tr("Resource Units/Time can be shown as a percentage or as units per duration"));
        for v in [UnitsPerTime::Percentage, UnitsPerTime::UnitsPerDuration] {
            ui.radio_value(&mut s.units_per_time, v, told(v.label()));
        }
    });
}

/// The standard Dates tab: Date Format (the order as radio buttons; 4-digit year, Month name, Leading zeroes; the
/// separator), Time Format (12 hour, 24 hour, Do not show time; Show minutes) and a sample.
fn dates(ui: &mut egui::Ui, stored: &mut Dates) {
    // The language's own calendar is shown as chosen; only a choice that differs from it is kept as one.
    let language = crate::lang::spoken();
    let before = stored.shown_in(language);
    let mut d = before.clone();
    dates_page(ui, &mut d);
    if d != before {
        if d.calendar == DateCalendar::of(language) { d.calendar = DateCalendar::Language; }
        *stored = d;
    }
}

fn dates_page(ui: &mut egui::Ui, d: &mut Dates) {
    crate::layout::band_heading(ui, "Calendar");
    let mut calendar = d.calendar;
    crate::kit::row(ui, |ui| for c in [DateCalendar::Gregorian, DateCalendar::Persian] {
        ui.radio_value(&mut calendar, c, told(c.label()));
    });
    d.choose_calendar(calendar);
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Date Format");
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            for (order, words) in ORDERS {
                ui.radio_value(&mut d.order, order, told(words));
            }
        });
        ui.add_space(40.);
        ui.vertical(|ui| {
            let mut four = d.year_digits == 4;
            if ui.checkbox(&mut four, tr("4-digit year")).changed() { d.year_digits = if four { 4 } else { 2 }; }
            ui.checkbox(&mut d.month_names, tr("Month name"));
            ui.checkbox(&mut d.leading_zeros, tr("Leading zeroes"));
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Separator"));
                egui::ComboBox::from_id_salt("up-separator").selected_text(word(d.separator.as_str()))
.show_ui(ui, |ui| {
                        // The standard list: -,. and /.
                        for s in ["-", ".", "/"] { ui.selectable_value(&mut d.separator, s.to_string(), word(s)); }
                    }).response.labelled_by(caption.id);
            });
        });
    });
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Time Format");
    if ui.radio(d.show_time && !d.clock_24_hour, tr("12 hour (1:30 PM)")).clicked() { d.show_time = true; d.clock_24_hour = false; }
    if ui.radio(d.show_time && d.clock_24_hour, tr("24 hour (13:30)")).clicked() { d.show_time = true; d.clock_24_hour = true; }
    if ui.radio(!d.show_time, tr("Do not show time")).clicked() { d.show_time = false; }
    ui.add_enabled(d.show_time, egui::Checkbox::new(&mut d.show_minutes, tr("Show minutes")))
.on_disabled_hover_text(tr("Choose a 12 hour or 24 hour time format first."));
    crate::kit::rule(ui);
    // r18: today's date at 1:30 pm, as the reference's sample shows today.
    let today = {
        use chrono::Datelike;
        chrono::Local::now().date_naive()
    };
    let sample = {
        use chrono::Datelike;
        DateParts { year: today.year(), month: today.month(), day: today.day(), hour: 13, minute: 30 }
    };
    crate::kit::row(ui, |ui| {
        let caption = ui.label(tr("Sample"));
        let mut text = format_date(sample, d, true).unwrap_or_else(|e| e);
        // Live and read only, as the standard.
        ui.add(egui::TextEdit::singleline(&mut text).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).interactive(false)).labelled_by(caption.id);
    });
}

/// Id of the flag the Password tab's button sets for the dialog host (dialogs.rs) to open the account window.
pub(crate) fn open_password_id() -> egui::Id { egui::Id::new("user-preferences-open-password") }

/// The 25.12 release's Password tab: group "User Password", the one line "Click the 'Password' button to
/// change your current application password." and one enabled button "Password", centered under it, no boxes. The
/// button opens SAM's account window (SAM Accounts...) in a shared workspace, where an account's password is changed;
/// none); `Settings.email` stays readable so old records load.
fn password(ui: &mut egui::Ui) {
    crate::layout::band_heading(ui, "User Password");
    // On Sam&Sain Cloud people sign in with their Sam&Sain account: its password is changed on the website.
    if crate::menus::browser() {
        ui.label(tr("Your password is managed on the Sam&Sain website."));
        ui.hyperlink_to(tr("cloud.samandsain.com"), "https://cloud.samandsain.com/account");
        return;
    }
    ui.label(tr("Change the password you use to sign in to the application."));
    ui.add_space(crate::layout::SP_SM);
    // Left aligned under the sentence and named for what it does, not for the tab.
    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Change Password...").min_size(egui::vec2(140., 25.))).clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(open_password_id(), true));
    }
}

/// The 25.12 release's Calculations tab: Resource Assignments, Assignment
/// Staffing (the new resource's or the current assignment's Units per Time, or ask; the resource's or the role's Price
/// per Unit, or ask) and Dissolving Activities > Retain Lag, in the standard order and words. Retain Lag is the stored
/// `application.retain_lag_on_dissolve` (where SAM kept it on the Application tab before).
fn calculations(ui: &mut egui::Ui, c: &mut sam_domain::user_preferences::Calculations, retain_lag: &mut bool) {
    use sam_domain::user_preferences::{AssignmentRecalc, PriceSource, ReplaceBasis};
    crate::layout::band_heading(ui, "Resource Assignments");
    ui.label(tr("When adding or removing multiple resource assignments on activities"));
    for v in [AssignmentRecalc::Preserve, AssignmentRecalc::Recalculate] {
        ui.radio_value(&mut c.resource_assignments, v, told(v.words()));
    }
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Assignment Staffing");
    ui.label(tr("When assigning a resource to an existing activity assignment:"));
    for v in [ReplaceBasis::NewResource, ReplaceBasis::Current, ReplaceBasis::Prompt] {
        ui.radio_value(&mut c.replace_resource, v, told(v.words()));
    }
    ui.add_space(crate::layout::SP_SM);
    ui.label(tr("When a resource and role share an activity assignment:"));
    for v in [PriceSource::Resource, PriceSource::Role, PriceSource::Prompt] {
        ui.radio_value(&mut c.price_per_unit, v, told(v.words()));
    }
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Dissolving Activities");
    ui.checkbox(retain_lag, tr("Retain Lag"));
}

/// The 25.12 release's Application tab: Startup Window (Application Startup
/// Window, Show the Welcome dialog at startup), Group and Sorting (Show ID / Code, Show Name / Description), Codes
/// (Code Value or Description) and Financial Period Data (the range, with Select). Retain Lag is on the Calculations
/// tab, as in the standard behaviour. What each does is in Help.
fn application(ui: &mut egui::Ui, a: &mut sam_domain::user_preferences::Application, periods: &mut FinancialPeriods) {
    use sam_domain::user_preferences::StartupWindow;
    crate::layout::band_heading(ui, "Startup Window");
    crate::kit::row(ui, |ui| {
        let caption = ui.label(tr("Application Startup Window"));
        egui::ComboBox::from_id_salt("up-startup-window").selected_text(told(a.startup_window.label())).show_ui(ui, |ui| {
            for w in StartupWindow::ALL { ui.selectable_value(&mut a.startup_window, w, told(w.label())); }
        }).response.labelled_by(caption.id);
    });
    ui.checkbox(&mut a.show_welcome, tr("Show the Welcome dialog at startup"));
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Group and Sorting");
    ui.label(tr("Labels on grouping bands"));
    ui.checkbox(&mut a.band_ids, tr("Show ID / Code"));
    ui.checkbox(&mut a.band_names, tr("Show Name / Description"));
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Codes");
    ui.label(tr("Specify how to display code values"));
    ui.radio_value(&mut a.code_descriptions, false, tr("Code Value"));
    ui.radio_value(&mut a.code_descriptions, true, tr("Description"));
    crate::kit::rule(ui);
    // The 25.12 release's Financial Period Data: the range as two boxes
    // joined by "to", and Select.
    crate::layout::band_heading(ui, "Financial Period Data");
    ui.label(tr("Select a date range to load Financial Period Data"));
    let open = egui::Id::new("up-financial-period-select");
    let mut selecting = ui.data(|d| d.get_temp::<bool>(open)).unwrap_or(false);
    crate::kit::row(ui, |ui| {
        for (n, (label, value)) in [("Start Date", &periods.from), ("End Date", &periods.to)].into_iter().enumerate() {
            if n == 1 {
                ui.label(tr("to"));
            }
            let mut shown = if value.is_empty() { String::new() } else { crate::gantt::display_date(&format!("{value} 00:00"), false) };
            // Live and read only: The standard behaviour fills them from Select.
            ui.add(egui::TextEdit::singleline(&mut shown).desired_width(crate::layout::W_SHORT).interactive(false)).accessible_name(told(label));
        }
        // The standard Select opens its own window, Select Financial Period Range, over User Preferences; while it is open the
        // row's button gives way to the window's own Select.
        if !selecting && ui.add(crate::kit::cmd("Select")).clicked() {
            selecting = true;
            ui.data_mut(|d| d.insert_temp(open.with("before"), periods.clone()));
        }
    });
    if selecting && financial_periods(ui.ctx(), open, periods) {
        selecting = false;
    }
    ui.data_mut(|d| d.insert_temp(open, selecting));
}

/// The 25.12 release's Resource Analysis tab: All Projects, Time-Distributed Data with its interval,
/// and the role limit.
fn resource_analysis(ui: &mut egui::Ui, s: &mut Settings) {
    use sam_domain::user_preferences::{AnalysisInterval, AnalysisProjects, RemainingDates};
    let r = &mut s.resource_analysis;
    crate::layout::band_heading(ui, "All Projects");
    ui.radio_value(&mut r.projects, AnalysisProjects::AllClosed, tr("All closed projects (except what-if projects)"));
    crate::kit::row(ui, |ui| {
        ui.radio_value(&mut r.projects, AnalysisProjects::ClosedWithPriority, tr("All closed projects with a leveling priority"));
        ui.label(tr("equal/higher than"));
        ui.add(egui::DragValue::new(&mut r.leveling_priority).range(1..=100)).on_hover_text(tr("Leveling priority"));
    });
    ui.radio_value(&mut r.projects, AnalysisProjects::OpenedOnly, tr("Opened projects only"));
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Time-Distributed Data");
    ui.radio_value(&mut r.remaining_dates, RemainingDates::RemainingEarly, tr("Remaining Early dates"));
    ui.radio_value(&mut r.remaining_dates, RemainingDates::Forecast, tr("Forecast dates"));
    crate::kit::row(ui, |ui| {
        let caption = ui.label(tr("Interval for time-distributed resource calculations"));
        egui::ComboBox::from_id_salt("up-analysis-interval").selected_text(told(r.interval.word())).show_ui(ui, |ui| {
            for i in AnalysisInterval::ALL { ui.selectable_value(&mut r.interval, i, told(i.word())); }
        }).response.labelled_by(caption.id);
    });
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Display the Role Limit based on");
    if ui.radio(s.role_limit_source == RoleLimitSource::Dictionary, tr("Custom role limit")).clicked() {
        s.role_limit_source = RoleLimitSource::Dictionary;
    }
    let calculated = s.role_limit_source.calculated();
    if ui.radio(calculated, tr("Calculated primary resources' limit")).clicked() && !calculated {
        s.role_limit_source = RoleLimitSource::AllPrimaryResources;
    }
    let mut exclude = s.role_limit_source == RoleLimitSource::ActivePrimaryResources;
    if ui.add_enabled(calculated, egui::Checkbox::new(&mut exclude, tr("Exclude inactive resources")))
.on_disabled_hover_text(tr("Choose \"Calculated primary resources' limit\" first.")).changed() {
        s.role_limit_source = if exclude { RoleLimitSource::ActivePrimaryResources } else { RoleLimitSource::AllPrimaryResources };
    }
}

/// Role Profile Options: what a role's usage profile
/// draws and how it opens. The limit itself follows Resource Analysis > Display the Role Limit based on.
fn role_profile(ui: &mut egui::Ui, s: &mut Settings) {
    use sam_domain::{usage_grid::Timescale, usage_profile::Measure};
    let o = &mut s.role_profile;
    crate::layout::band_heading(ui, "Display");
    ui.checkbox(&mut o.show_limit, tr("Show the role limit as a line"));
    ui.checkbox(&mut o.mark_over_limit, tr("Mark the buckets where demand is above the limit"));
    ui.checkbox(&mut o.show_cumulative, tr("Show the running total"));
    crate::kit::rule(ui);
    crate::layout::band_heading(ui, "Open the profile with");
    crate::kit::row(ui, |ui| {
        let caption = ui.label(tr("Units"));
        egui::ComboBox::from_id_salt("rp-measure").selected_text(word(o.measure.name())).show_ui(ui, |ui| {
            ui.selectable_value(&mut o.measure, Measure::Planned, tr("planned"));
            ui.selectable_value(&mut o.measure, Measure::Remaining, tr("remaining"));
        }).response.labelled_by(caption.id);
        let caption = ui.label(tr("Timescale"));
        egui::ComboBox::from_id_salt("rp-scale").selected_text(word(o.timescale.name())).show_ui(ui, |ui| {
            for t in Timescale::ALL { ui.selectable_value(&mut o.timescale, t, t.name()); }
        }).response.labelled_by(caption.id);
    });
    ui.small(tr("The role limit follows User Preferences > Resource Analysis > Display the Role Limit based on. Changes are reviewed before they are saved."));
}

fn assistance(ui: &mut egui::Ui, a: &mut sam_domain::user_preferences::Assistance) {
    ui.checkbox(&mut a.warn_out_of_sequence, tr("Warn about out-of-sequence activities"));
    ui.checkbox(&mut a.use_new_activity_wizard, tr("Use New Activity Wizard"));
}

fn currency(ui: &mut egui::Ui, c: &mut Currency) {
    crate::layout::form_grid("up-currency").num_columns(2).show(ui, |ui| {
        digits(ui, "Digits after decimal", &mut c.decimal_places, 0..=4);
        combo(ui, "Negative amounts", &NEGATIVES, &mut c.negative);
    });
    ui.checkbox(&mut c.show_symbol, tr("Show currency symbol"));
    ui.checkbox(&mut c.group_thousands, tr("Group thousands"));
    ui.checkbox(&mut c.decimal_comma, tr("Decimal comma"));
    crate::kit::rule(ui);
    let positive = format_amount("1234567.895", "$", c).unwrap_or_else(|e| e);
    let negative = format_amount("-1234.5", "$", c).unwrap_or_else(|e| e);
    ui.label(trs(format!("Sample: {positive}   {negative}")));
}

/// The standard Select Financial Period Range window: Start Date and End
/// the range it opened with. True when it closes.
fn financial_periods(ctx: &egui::Context, open: egui::Id, f: &mut FinancialPeriods) -> bool {
    let mut done = false;
    let window = crate::theme::Modal::new(egui::Id::new("up-financial-period-range")).show(ctx, |ui| {
        crate::theme::heading(ui, "Select Financial Period Range");
        crate::layout::group_frame(ui).show(ui, |ui| {
            crate::kit::beside(ui, |ui| {
                for (label, value) in [("Start Date", &mut f.from), ("End Date", &mut f.to)] {
                    ui.vertical(|ui| {
                        let caption = ui.label(told(label));
                        ui.add(crate::date_picker::DateEdit::new(value, crate::date_picker::Kind::Date).name(label).width(137.)).labelled_by(caption.id);
                    });
                    ui.add_space(crate::layout::SP_XL);
                }
            });
        });
        crate::kit::row(ui, |ui| {
            let size = egui::vec2(120., 25.);
            if crate::dialogs::side_button(ui, true, crate::kit::cmd("Remove").min_size(size)).clicked() { *f = FinancialPeriods::default(); }
            if crate::dialogs::side_button(ui, f.validate().is_ok(), crate::kit::cmd("Select").min_size(size)).clicked() { done = true; }
        });
        if let Err(e) = f.validate() {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
    });
    if !done && crate::kit::dismissed(&window) {
        if let Some(before) = ctx.data(|d| d.get_temp::<FinancialPeriods>(open.with("before"))) {
            *f = before;
        }
        done = true;
    }
    done
}
