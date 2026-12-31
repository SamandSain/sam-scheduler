//! Project Details: the whole record in one dialog (STRUCTURE-016, STRUCTURE-017). General (name, status,
//! leveling priority), Dates (planned start, must finish by, data date), Settings (fiscal year begins) and
//! the Defaults tab (activity, duration and percent complete types, duration, calendar, cost account) that
//! a newly created activity or expense takes. Applies through `Command::EditProjectRecord`, the same command the
//! shared server's project-record route runs. A new Project ID (the standard behaviour "You can type a new unique ID in this field")
//! goes on its own through Review Changes and is saved at once.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::date_picker::{DateEdit, Kind};
use crate::app::App;

/// The Projects window's Details tabs edited in place, as the standard are.
pub(crate) mod inplace;
use eframe::egui;
use sam_commands::{project_record::Details, Command};
use sam_domain::{
    project_record::{self, ProjectStatus, ACTIVITY_TYPES, DURATION_TYPES, FISCAL_MONTHS},
    workspace::ProjectDocument,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Dates,
    /// Project notebook topics.
    Notebook,
    Settings,
    Defaults,
    /// Drive dates, multiple assignments and the other Resources tab switches.
    Resources,
    /// The Calculations tab: actual units, linking and the default price.
    Calculations,
    /// Responsible Managers (STRUCTURE-004): the OBS element for the project, each WBS element, issue and threshold.
    Managers,
}

/// A Projects-table cell this form holds (cell_edit.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectCell {
    Name,
    PlannedStart,
    DataDate,
    MustFinishBy,
    Status,
}

/// One notebook topic as typed: its text is plain; an unedited topic keeps the HTML it came with.
#[derive(Clone, Debug)]
pub(crate) struct NoteDraft {
    topic: String,
    text: String,
    original: sam_domain::project_options::NotebookTopic,
}
impl NoteDraft {
    fn of(topic: &sam_domain::project_options::NotebookTopic) -> Self {
        Self { topic: topic.topic.clone(), text: sam_domain::rich_text::to_plain(&topic.html), original: topic.clone() }
    }
    fn topic(&self) -> sam_domain::project_options::NotebookTopic {
        let html = if self.text == sam_domain::rich_text::to_plain(&self.original.html) {
            self.original.html.clone()
        } else {
            sam_domain::rich_text::from_plain(&self.text)
        };
        sam_domain::project_options::NotebookTopic { topic: self.topic.trim().to_owned(), html }
    }
}

/// The form as typed. Numbers stay text until Apply so a half-typed value is not rewritten under the cursor.
#[derive(Debug)]
pub struct Draft {
    pub tab: Tab,
    project_id: String,
    name: String,
    planned_start: String,
    data_date: String,
    must_finish_by: String,
    status: ProjectStatus,
    priority: String,
    fiscal_start_month: u32,
    activity_type: String,
    duration_type: String,
    percent_complete_type: String,
    duration_hours: String,
    /// Empty keeps the project's own calendar.
    calendar_id: String,
    /// Empty leaves a new expense without an account.
    cost_account_id: String,
    calendars: Vec<String>,
    accounts: Vec<(String, String)>,
    project_calendar: String,
    /// The project's Forecast Start (B01, SCH-23); blank clears it (Dates, B27).
    forecast_start: String,
    /// The project's actual-units update choice (B09 follow-up), carried unchanged: no control shows it yet.
    add_actual_to_remaining: bool,
    web_site_url: String,
    default_rate_type: Option<u8>,
    /// The Settings, Resources and Calculations switches (notebook and price are kept in the two fields below).
    options: sam_domain::project_options::ProjectOptions,
    notebook: Vec<NoteDraft>,
    /// Default Price / Unit as typed.
    price: String,
    /// The schedule settings the Settings tab's Define Critical Activities edits (critical_method, critical_threshold_hours).
    settings: sam_domain::schedule::ScheduleSettings,
    /// Link Budget and At Completion was ticked and waits for the standard confirmation question.
    confirm_link_budget: bool,
    /// Subject -> OBS element ID (STRUCTURE-004).
    responsible_managers: std::collections::BTreeMap<String, String>,
    /// The subjects that can have a manager: (key, label).
    subjects: Vec<(String, String)>,
    /// The OBS tree (depth, ID, name), read when the Responsible Managers tab first opens.
    obs: Option<Result<Vec<(usize, String, String)>, String>>,
}

/// The subjects that can have a responsible manager: the project, its WBS elements, issues and thresholds.
fn manager_subjects(doc: &ProjectDocument) -> Vec<(String, String)> {
    let mut out = vec![("project".to_string(), format!("Project {}", doc.input.project.id))];
    for w in &doc.input.wbs {
        let name = doc.wbs_names.get(&w.id).cloned().unwrap_or_default();
        out.push((format!("wbs:{}", w.id), format!("WBS {}  {name}", w.id)));
    }
    let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    for i in &doc.project_issues {
        let id = text(i, "id");
        if !id.is_empty() {
            out.push((format!("issue:{id}"), format!("Issue {id}  {}", text(i, "title"))));
        }
    }
    for t in &doc.thresholds {
        let id = text(t, "id");
        if !id.is_empty() {
            out.push((format!("threshold:{id}"), format!("Threshold {id}  {}", text(t, "parameter"))));
        }
    }
    out
}

pub fn activity_type_label(value: &str) -> &'static str {
    match value {
        "task_dependent" => "Task Dependent",
        "resource_dependent" => "Resource Dependent",
        "level_of_effort" => "Level of Effort",
        _ => "Unavailable",
    }
}
pub fn duration_type_label(value: &str) -> &'static str {
    match value {
        "fixed_duration_and_units" => "Fixed Duration & Units",
        "fixed_duration" => "Fixed Duration and Units/Time",
        "fixed_units" => "Fixed Units",
        "fixed_units_per_time" => "Fixed Units/Time",
        _ => "Unavailable",
    }
}

impl Draft {
    pub fn new(doc: &ProjectDocument, tab: Tab) -> Self {
        let details = Details::of(doc);
        let record = details.record;
        let mut calendars: Vec<String> = doc.input.calendars().map(|c| c.id.clone()).collect();
        calendars.sort();
        let accounts = sam_domain::cost_accounts::recognized_rows(doc)
.map(|rows| rows.into_iter().map(|a| (a.id, a.name)).collect())
.unwrap_or_default();
        Self {
            tab,
            project_id: doc.input.project.id.clone(),
            name: details.name,
            planned_start: details.planned_start,
            data_date: details.data_date,
            must_finish_by: details.must_finish_by.unwrap_or_default(),
            status: record.status,
            priority: record.leveling_priority.to_string(),
            fiscal_start_month: record.fiscal_start_month,
            activity_type: record.defaults.activity_type,
            duration_type: record.defaults.duration_type,
            percent_complete_type: record.defaults.percent_complete_type,
            duration_hours: record.defaults.duration_hours.to_string(),
            calendar_id: record.defaults.calendar_id.unwrap_or_default(),
            cost_account_id: record.defaults.cost_account_id.unwrap_or_default(),
            calendars,
            accounts,
            project_calendar: doc.input.calendar.id.clone(),
            forecast_start: record.forecast_start.unwrap_or_default(),
            add_actual_to_remaining: record.add_actual_to_remaining,
            web_site_url: record.web_site_url.unwrap_or_default(),
            default_rate_type: record.default_rate_type,
            notebook: record.options.notebook.iter().map(NoteDraft::of).collect(),
            price: record.options.default_price_per_unit.clone(),
            options: record.options,
            settings: doc.settings.clone(),
            confirm_link_budget: false,
            responsible_managers: record.responsible_managers,
            subjects: manager_subjects(doc),
            obs: None,
        }
    }

    /// One Projects-table cell typed into this form (cell_edit.rs): the cell then sends the form's own command.
    pub(crate) fn set_cell(&mut self, field: ProjectCell, text: &str) -> Result<(), String> {
        match field {
            ProjectCell::Name => self.name = text.to_owned(),
            ProjectCell::PlannedStart => self.planned_start = text.trim().to_owned(),
            ProjectCell::DataDate => self.data_date = text.trim().to_owned(),
            ProjectCell::MustFinishBy => self.must_finish_by = text.trim().to_owned(),
            ProjectCell::Status => {
                self.status = ProjectStatus::ALL
.into_iter()
.find(|s| s.label() == text)
.ok_or_else(|| format!("{text} is not a project status."))?;
            }
        }
        Ok(())
    }

    /// The form's value for one Projects-table cell, as the cell's editor starts it.
    pub(crate) fn cell(&self, field: ProjectCell) -> String {
        match field {
            ProjectCell::Name => self.name.clone(),
            ProjectCell::PlannedStart => self.planned_start.clone(),
            ProjectCell::DataDate => self.data_date.clone(),
            ProjectCell::MustFinishBy => self.must_finish_by.clone(),
            ProjectCell::Status => self.status.label().to_owned(),
        }
    }

    /// The new Project ID typed on the General tab, or None when it is the project's own. A new ID is applied on its
    /// own: with other changes in the form, Apply says so and changes nothing.
    pub(crate) fn renamed(&self, doc: Option<&ProjectDocument>) -> Result<Option<String>, String> {
        let Some(doc) = doc else { return Ok(None) };
        if self.project_id == doc.input.project.id {
            return Ok(None);
        }
        let mut unchanged = Draft::new(doc, self.tab);
        unchanged.project_id.clone_from(&self.project_id);
        let same = |a: Result<Command, String>, b: Result<Command, String>| match (a, b) {
            (Ok(a), Ok(b)) => serde_json::to_value(a).ok() == serde_json::to_value(b).ok(),
            _ => false,
        };
        if !same(self.command(), unchanged.command()) {
            return Err("Apply the new Project ID on its own: it is saved at once. Apply the other details first, or set the ID back. Nothing was changed.".into());
        }
        Ok(Some(self.project_id.clone()))
    }

    /// The options as typed: the switches, the price in its plain form and the notebook topics.
    fn options_typed(&self) -> sam_domain::project_options::ProjectOptions {
        let mut options = self.options.clone();
        let price = self.price.trim();
        options.default_price_per_unit = sam_domain::costs::sum(price, "0").unwrap_or_else(|_| price.to_owned());
        options.notebook = self.notebook.iter().map(NoteDraft::topic).collect();
        options
    }

    /// The schedule-settings command for Define Critical Activities, when the form changed it.
    pub(crate) fn settings_command(&self, doc: &ProjectDocument) -> Option<Command> {
        let (method, threshold) = (&self.settings.critical_method, self.settings.critical_threshold_hours);
        if *method == doc.settings.critical_method && threshold == doc.settings.critical_threshold_hours {
            return None;
        }
        Some(Command::SetCriticalActivities { method: method.clone(), threshold_hours: threshold })
    }

    /// The command this form means, or why it cannot be sent.
    pub fn command(&self) -> Result<Command, String> {
        let number = |label: &str, text: &str| {
            text.trim().parse::<u32>().map_err(|_| format!("{label} must be a whole number"))
        };
        let blank = |text: &String| (!text.trim().is_empty()).then(|| text.trim().to_owned());
        let record = project_record::ProjectRecord {
            status: self.status,
            leveling_priority: number("Leveling Priority", &self.priority)?,
            fiscal_start_month: self.fiscal_start_month,
            defaults: project_record::ProjectDefaults {
                activity_type: self.activity_type.clone(),
                duration_type: self.duration_type.clone(),
                percent_complete_type: self.percent_complete_type.clone(),
                duration_hours: number("Default Duration (in whole hours)", &self.duration_hours)?,
                calendar_id: blank(&self.calendar_id),
                cost_account_id: blank(&self.cost_account_id),
            },
            forecast_start: (!self.forecast_start.trim().is_empty()).then(|| self.forecast_start.trim().to_owned()),
            add_actual_to_remaining: self.add_actual_to_remaining,
            default_rate_type: self.default_rate_type,
            web_site_url: blank(&self.web_site_url),
            options: self.options_typed(),
            responsible_managers: self.responsible_managers.clone(),
            imported_responsible_managers: Default::default(),
        };
        Ok(Command::EditProjectRecord {
            details: Details {
                name: self.name.clone(),
                planned_start: self.planned_start.clone(),
                data_date: self.data_date.clone(),
                must_finish_by: blank(&self.must_finish_by),
                record,
            },
        })
    }
}

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> egui::Response) {
    let caption = ui.label(told(label));
    add(ui).labelled_by(caption.id);
    ui.end_row();
}

impl App {
    /// Define Critical Activities first (a schedule setting), then the project record.
    /// Both are one OK: one Review Changes and one Undo step (edit_rules.rs rule 2).
    fn apply_details(&mut self, draft: &Draft) -> Result<String, String> {
        let mut commands: Vec<sam_commands::Command> = self.session.as_ref().and_then(|s| draft.settings_command(s.document())).into_iter().collect();
        commands.push(draft.command()?);
        self.apply_all(commands).map(|()| "Project details updated".to_owned())
    }

    /// One Responsible Manager change (`subject` is `issue:<ID>` or `threshold:<ID>`; an empty `node` clears it), sent
    /// as Project Details sends its Responsible Managers tab (the Project Issues and Project Thresholds General tabs;
    pub(crate) fn set_responsible_manager(&mut self, subject: &str, node: &str) {
        let Some(mut draft) = self.session.as_ref().map(|s| Draft::new(s.document(), Tab::General)) else { return };
        if node.is_empty() {
            draft.responsible_managers.remove(subject);
        } else {
            draft.responsible_managers.insert(subject.to_owned(), node.to_owned());
        }
        let result = self.apply_details(&draft);
        self.report(result);
    }

    pub(crate) fn project_fields_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Project Details");
        crate::kit::row(ui, |ui| {
            for (tab, caption) in [(Tab::General, "General"), (Tab::Notebook, "Notebook"), (Tab::Dates, "Dates"), (Tab::Defaults, "Defaults"), (Tab::Resources, "Resources"), (Tab::Settings, "Settings"), (Tab::Calculations, "Calculations"), (Tab::Managers, "Responsible Managers")] {
                if crate::theme::tab(ui, draft.tab == tab, caption).clicked() { draft.tab = tab; }
            }
        });
        if draft.tab == Tab::Managers && draft.obs.is_none() {
            draft.obs = Some(crate::obs_ui::load(self).map(|d| {
                d.tree().into_iter().map(|(depth, id)| { let name = d.nodes[&id].name.clone(); (depth, id, name) }).collect()
            }));
        }
        // The standard behaviour opens an empty Must Finish By's calendar on the project's finish.
        let converted = self.session.as_ref().is_some_and(|s| sam_commands::compat_conversion::is_converted(s.document()));
        let project_finish = self.session.as_ref().and_then(|s| s.scheduled_finish()).unwrap_or_default().to_owned();
        // Window rule 12: the page framed under its tabs.
        crate::kit::tab_body(ui, |ui| crate::layout::form_grid("project-fields").num_columns(2).show(ui, |ui| match draft.tab {
            Tab::Managers => match draft.obs.clone() {
                Some(Ok(tree)) if tree.is_empty() => {
                    row(ui, "OBS", |ui| ui.label(tr("The OBS is empty: add elements in Enterprise > OBS.")));
                }
                Some(Err(e)) => {
                    row(ui, "OBS", |ui| ui.colored_label(crate::theme::CRITICAL, told(e)));
                }
                Some(Ok(tree)) => {
                    for (key, label) in draft.subjects.clone() {
                        let current = draft.responsible_managers.get(&key).cloned();
                        let mut choice = current.clone();
                        row(ui, &label, |ui| {
                            egui::ComboBox::from_id_salt(("manager", &key))
.width(crate::kit::within(ui, 260.))
.selected_text(current.as_deref().map(|id| tree.iter().find(|t| t.1 == id).map(|t| t.2.clone()).unwrap_or_else(|| format!("{id} (not in the OBS)"))).unwrap_or_else(|| "(none)".into()))
.show_ui(ui, |ui| {
                                    ui.selectable_value(&mut choice, None, tr("(none)"));
                                    for (depth, id, name) in &tree {
                                        ui.selectable_value(&mut choice, Some(id.clone()), format!("{}{name}", "  ".repeat(*depth)));
                                    }
                                })
.response.accessible_name(tr("Responsible Manager"))});
                        if choice != current {
                            match choice {
                                Some(c) => { draft.responsible_managers.insert(key, c); }
                                None => { draft.responsible_managers.remove(&key); }
                            }
                        }
                    }
                }
                None => {}
            },
            Tab::General => {
                row(ui, "Project ID", |ui| ui.add(egui::TextEdit::singleline(&mut draft.project_id).cell_width(crate::kit::within(ui, 310.))));
                row(ui, "Project Name", |ui| ui.add(egui::TextEdit::singleline(&mut draft.name).cell_width(crate::kit::within(ui, 310.))));
                row(ui, "Status", |ui| {
                    egui::ComboBox::from_id_salt("project-status")
.selected_text(told(draft.status.label()))
.show_ui(ui, |ui| {
                            for status in ProjectStatus::ALL {
                                ui.selectable_value(&mut draft.status, status, told(status.label()));
                            }
                        })
.response.accessible_name(tr("Status"))});
                row(ui, "Leveling Priority", |ui| ui.add(egui::TextEdit::singleline(&mut draft.priority).cell_width(80.)));
                row(ui, "Project Web Site URL", |ui| ui.add(egui::TextEdit::singleline(&mut draft.web_site_url).cell_width(crate::kit::within(ui, 310.))));
            }
            Tab::Dates => {
                row(ui, "Planned Start", |ui| ui.add(DateEdit::new(&mut draft.planned_start, Kind::DateTime).name("Planned Start").width(310.).default_time(8, 0)));
                row(ui, "Must Finish By", |ui| ui.add(DateEdit::new(&mut draft.must_finish_by, Kind::DateTime).name("Must Finish By").width(310.).hint("blank clears").open_on(project_finish.clone())));
                row(ui, "Data Date", |ui| ui.add(DateEdit::new(&mut draft.data_date, Kind::DateTime).name("Data Date").width(310.)));
                row(ui, "Forecast Start", |ui| ui.add(DateEdit::new(&mut draft.forecast_start, Kind::DateTime).name("Forecast Start").width(310.).hint("blank clears; used when Schedule uses forecast start")));
            }
            Tab::Settings => {
                row(ui, "Fiscal year begins on the 1st day of", |ui| {
                    egui::ComboBox::from_id_salt("project-fiscal-start")
.selected_text(word(FISCAL_MONTHS[(draft.fiscal_start_month.clamp(1, 12) - 1) as usize]))
.show_ui(ui, |ui| {
                            for (i, month) in FISCAL_MONTHS.iter().enumerate() {
                                ui.selectable_value(&mut draft.fiscal_start_month, i as u32 + 1, word(*month));
                            }
                        })
.response.accessible_name(tr("Fiscal year begins on the 1st day of"))});
                row(ui, "Character for separating code fields for the WBS tree", |ui| ui.add(egui::TextEdit::singleline(&mut draft.options.code_separator).cell_width(40.).char_limit(1)));
                row(ui, "Baseline for earned value calculations", |ui| {
                    ui.vertical(|ui| {
                        ui.radio_value(&mut draft.options.use_project_baseline, true, tr("Project baseline"));
                        ui.radio_value(&mut draft.options.use_project_baseline, false, tr("User's primary baseline"));
                    })
.response
                });
                row(ui, "Summarize to WBS Level", |ui| ui.add(egui::DragValue::new(&mut draft.options.summarize_to_level).range(1..=u32::MAX).speed(0.1)));
                row(ui, "Define Critical Activities", |ui| {
                    ui.vertical(|ui| {
                        let c = crate::schedule_options_ui::Ctx { editable: true, converted, longest_not_calculated: false };
                        crate::schedule_options_ui::critical_method(ui, &mut draft.settings, c);
                    })
.response
                });
            }
            Tab::Notebook => {
                let mut remove = None;
                for (i, note) in draft.notebook.iter_mut().enumerate() {
                    row(ui, &format!("Topic {}", i + 1), |ui| ui.add(egui::TextEdit::singleline(&mut note.topic).cell_width(crate::kit::within(ui, 310.))));
                    row(ui, &format!("Notes {}", i + 1), |ui| ui.add(egui::TextEdit::multiline(&mut note.text).desired_width(crate::kit::within(ui, crate::layout::W_LONG)).desired_rows(4)));
                    row(ui, "", |ui| { let b = ui.button(trs(format!("Remove Topic {}", i + 1))); if b.clicked() { remove = Some(i); } b });
                }
                if let Some(i) = remove { draft.notebook.remove(i); }
                row(ui, "", |ui| {
                    let b = ui.add(crate::kit::cmd("Add Topic"));
                    if b.clicked() {
                        draft.notebook.push(NoteDraft { topic: String::new(), text: String::new(), original: Default::default() });
                    }
                    b
                });
            }
            Tab::Resources => {
                let o = &mut draft.options;
                for (label, value) in [
                    ("Drive activity dates by default", &mut o.drive_dates_by_default),
                    ("Resources can be assigned to the same activity more than once", &mut o.multi_assign),
                    ("Allow negative actual units", &mut o.allow_negative_actuals),
                ] {
                    row(ui, label, |ui| ui.checkbox(value, ""));
                }
            }
            Tab::Calculations => {
                // How a changed actual updates the assignment (B09 follow-up).
                row(ui, "When actual units change", |ui| {
                    ui.vertical(|ui| {
                        ui.radio_value(&mut draft.add_actual_to_remaining, false, tr("Subtract Actual from At Completion"));
                        ui.radio_value(&mut draft.add_actual_to_remaining, true, tr("Add Actual to Remaining"));
                    })
.response
                });
                // asks before it links: ticking the box raises a Yes / No question; No leaves it unticked.
                row(ui, "Link Budget and At Completion for not started activities", |ui| {
                    let mut linked = draft.options.link_budget_at_completion;
                    let response = ui.checkbox(&mut linked, "");
                    if response.changed() {
                        if linked { draft.confirm_link_budget = true; } else { draft.options.link_budget_at_completion = false; }
                    }
                    response
                });
                let o = &mut draft.options;
                for (label, value) in [
                    ("Activity percent complete based on activity steps", &mut o.percent_from_steps),
                    ("Recalculate Actual Units and Cost when duration % complete changes", &mut o.recalc_actuals_on_percent),
                    ("Update units when costs change on resource assignments", &mut o.update_units_on_cost),
                    ("Link actual to date and actual this period units and cost", &mut o.link_actual_this_period),
                ] {
                    row(ui, label, |ui| ui.checkbox(value, ""));
                }
                // The standard behaviour shows the two reset rules as a radio pair (one PROJECT column, reset_planned_flag).
                row(ui, "When remaining and original differ", |ui| {
                    ui.vertical(|ui| {
                        ui.radio_value(&mut draft.options.reset_original_to_remaining, true, tr("Reset Original Duration and Units to Remaining"));
                        ui.radio_value(&mut draft.options.reset_original_to_remaining, false, tr("Reset Remaining Duration and Units to Original"));
                    })
.response
                });
                row(ui, "Default Price / Unit", |ui| ui.add(egui::TextEdit::singleline(&mut draft.price).cell_width(110.)));
                row(ui, "Default Price Time Units", |ui| {
                    egui::ComboBox::from_id_salt("project-default-price-time")
.selected_text(word(draft.options.default_price_time_unit.clone()))
.show_ui(ui, |ui| {
                            for unit in sam_domain::project_options::PRICE_TIME_UNITS {
                                ui.selectable_value(&mut draft.options.default_price_time_unit, unit.to_owned(), word(unit));
                            }
                        })
.response.accessible_name(tr("Default Price Time Units"))});
            }
            Tab::Defaults => {
                row(ui, "Default Activity Type", |ui| {
                    egui::ComboBox::from_id_salt("project-default-activity-type")
.selected_text(told(activity_type_label(&draft.activity_type)))
.show_ui(ui, |ui| {
                            for t in ACTIVITY_TYPES {
                                ui.selectable_value(&mut draft.activity_type, t.to_owned(), told(activity_type_label(t)));
                            }
                        })
.response.accessible_name(tr("Default Activity Type"))});
                row(ui, "Default Duration Type", |ui| {
                    egui::ComboBox::from_id_salt("project-default-duration-type")
.selected_text(told(duration_type_label(&draft.duration_type)))
.show_ui(ui, |ui| {
                            for t in DURATION_TYPES {
                                ui.selectable_value(&mut draft.duration_type, t.to_owned(), told(duration_type_label(t)));
                            }
                        })
.response.accessible_name(tr("Default Duration Type"))});
                let percent = draft.percent_complete_type.clone();
                row(ui, "Default Percent Complete Type", |ui| ui.label(if percent == "duration" { tr("Duration") } else { tr("Unavailable") }));
                // The standard time units: typed as 5d or 40h, a number alone in the user's unit; kept in whole hours.
                row(ui, "Default Duration", |ui| crate::compat_fields::hours_text(ui, "project-default-duration", &mut draft.duration_hours, false, [80., 24.]));
                let own = draft.project_calendar.clone();
                row(ui, "Default Calendar", |ui| {
                    let shown = if draft.calendar_id.is_empty() { format!("{} (project calendar)", sam_domain::calendars::display_name(&own)) } else { sam_domain::calendars::display_name(&draft.calendar_id).to_owned() };
                    egui::ComboBox::from_id_salt("project-default-calendar")
.selected_text(word(shown))
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut draft.calendar_id, String::new(), trs(format!("{} (project calendar)", sam_domain::calendars::display_name(&own))));
                            for id in draft.calendars.clone() {
                                if id != own {
                                    let shown = sam_domain::calendars::display_name(&id).to_owned();
                                    ui.selectable_value(&mut draft.calendar_id, id.clone(), word(shown));
                                }
                            }
                        })
.response.accessible_name(tr("Default Calendar"))});
                row(ui, "Increment Activity ID based on selected activity", |ui| ui.checkbox(&mut draft.options.id_from_selected, ""));
                row(ui, "Default Cost Account", |ui| {
                    let shown = draft
.accounts
.iter()
.find(|(id, _)| *id == draft.cost_account_id)
.map_or("None".to_owned(), |(id, name)| format!("{id}  {name}"));
                    egui::ComboBox::from_id_salt("project-default-cost-account")
.selected_text(word(shown))
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut draft.cost_account_id, String::new(), tr("None"));
                            for (id, name) in draft.accounts.clone() {
                                ui.selectable_value(&mut draft.cost_account_id, id.clone(), format!("{id}  {name}"));
                            }
                        })
.response.accessible_name(tr("Default Cost Account"))});
            }
        }));
        if draft.tab == Tab::Calculations && draft.confirm_link_budget {
            crate::kit::rule(ui);
            ui.label(tr("All of the Remaining Cost and Unit values for not started activities will be recalculated from the Budgeted Cost and Units. Do you wish to continue?"));
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Yes")).clicked() { draft.options.link_budget_at_completion = true; draft.confirm_link_budget = false; }
                if ui.add(crate::kit::cmd("No")).clicked() { draft.confirm_link_budget = false; }
            });
        }
        match draft.tab {
            Tab::General => {
                ui.small(tr("Leveling Priority is 1 (highest) to 100 (lowest). A new Project ID is saved at once, in the project and every record naming it; apply it on its own."));
            }
            Tab::Dates => {
                ui.small(tr("YYYY-MM-DD HH:MM. Data Date releases remaining work; Must Finish By is calculated by the scheduler."));
            }
            Tab::Settings => {
                ui.small(tr("The month the project's fiscal year begins; fiscal periods and rollups use it. The separator joins WBS codes in a path."));
            }
            Tab::Notebook => {
                ui.small(tr("The project's own notebook topics. A topic name is up to 32 characters."));
            }
            Tab::Resources => {
                ui.small(tr("Defaults for resource assignments in this project."));
            }
            Tab::Calculations => {
                ui.small(tr("When actual units change: Subtract Actual from At Completion keeps at-completion units; Add Actual to Remaining keeps remaining units. The default price is for activities without a resource or role."));
            }
            Tab::Defaults => {
                ui.small(tr("A new activity takes these types, duration and calendar; a new expense takes the cost account. The Resources and Calculations tabs hold the resource switches and the default price per unit."));
            }
            Tab::Managers => {
                ui.small(tr("The OBS element responsible for the project, each WBS element, issue and threshold. An issue a threshold generates takes the threshold's manager. Edit the OBS in Enterprise > OBS."));
            }
        }
        let (ok, cancel) = crate::dialogs::footer(ui, "Apply");
        let outcome = ok.then(|| match draft.renamed(self.session.as_ref().map(|s| s.document())) {
            // A new Project ID goes on its own to Review Changes, as the ID cell sends it.
            Ok(Some(new_id)) => self.rename_project(&new_id).map(|()| format!("Project ID {new_id}: Confirm in Review Changes.")),
            Ok(None) => self.apply_details(draft),
            Err(error) => Err(error),
        });
        (cancel, outcome)
    }
}
