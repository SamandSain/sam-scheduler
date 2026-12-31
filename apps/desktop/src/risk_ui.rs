//! Project > Risks, as the 25.12 release's Risks window: a docked view with
//! The standard columns (Risk ID, Risk Name, Risk Category, Risk Type, Risk Status, Risk Owner, Identified By, Identified On),
//! Edit > Add and Delete acting on its rows, and the standard details tabs at the bottom (General, Impact, Activities,
//! Description, Cause, Effect, Notes, User Defined Fields) edited in place. Each field commits as commits it, through
//! the risk register's own command (`Command::SaveRisk`, checked against the record as it was read): a local project
//! stages it until Commit; a shared project sends it to the server's reviewed risk route and saves it when Review
//! Changes is confirmed (`lan/risks.rs`). SAM's scoring matrix (Impact tab) is SAM's own: The standard behaviour has no such
//! window. gapsF2b (capplan C04 c04-risks*): the Impact tab has the standard Pre-Response, Response and Post-Response boxes, the
//! Activities tab the standard columns with Assign and Remove, Notes is editable, and User Defined Fields is the standard grid.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::docked_views::{RISK_TABS, above, commit_memo, date_shown, next_id, pick, record_table, tab_strip};
use crate::grid_role::GridRole;
use crate::compat_fields::{self, Choice};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    risk::{self, Band, Level, ProjectRisk, RiskMatrix, RiskStatus, RiskType},
    workspace::ProjectDocument,
};

/// The standard risk Type drop-down (General tab).
const TYPES: [Choice; 2] = [Choice { key: "Threat", label: "Threat" }, Choice { key: "Opportunity", label: "Opportunity" }];

/// The standard Risks columns in the standard order.
pub(crate) const RISK_COLUMNS: [&str; 8] = ["Risk ID", "Risk Name", "Risk Category", "Risk Type", "Risk Status", "Risk Owner", "Identified By", "Identified On"];

/// The standard Status drop-down (XML's six, gapsF2b). SAM's older Accepted and Closed still show on a risk that holds them.
const STATUSES: [Choice; 6] = [
    Choice { key: "Proposed", label: "Proposed" },
    Choice { key: "Open", label: "Open" },
    Choice { key: "Active", label: "Active" },
    Choice { key: "Rejected", label: "Rejected" },
    Choice { key: "Managed", label: "Managed" },
    Choice { key: "Impacted", label: "Impacted" },
];

fn status_of(label: &str) -> Option<RiskStatus> {
    [RiskStatus::Proposed, RiskStatus::Open, RiskStatus::Accepted, RiskStatus::Rejected, RiskStatus::Impacted, RiskStatus::Closed, RiskStatus::Active, RiskStatus::Managed]
.into_iter()
.find(|s| s.label() == label)
}

/// What the Risks window keeps between frames.
#[derive(Default)]
pub struct RiskUi {
    pub open: bool,
    pub draft: Option<RiskDraft>,
    /// The scoring matrix being edited, when its window is open.
    pub matrix: Option<RiskMatrix>,
}

/// One risk as its fields are edited. Commands are checked against the current document.
#[derive(Clone, Debug)]
pub struct RiskDraft {
    pub id: String,
    pub name: String,
    pub description: String,
    pub status: RiskStatus,
    pub category: String,
    pub owner_resource_id: String,
    pub identified_by: String,
    pub date_identified: String,
    pub cause: String,
    pub effect: String,
    pub probability: String,
    pub cost_impact: String,
    pub schedule_impact: String,
    pub response_plan: String,
    pub cost_exposure: String,
    pub activity_ids: Vec<String>,
    pub risk_type: Option<RiskType>,
    pub response_type: String,
    pub post_probability: String,
    pub post_schedule_impact: String,
    pub post_cost_impact: String,
    pub notes: String,
    original: Option<ProjectRisk>,
}

fn some(text: &str) -> Option<String> {
    if text.is_empty() { None } else { Some(text.to_owned()) }
}

fn blank_risk() -> ProjectRisk {
    ProjectRisk {
        id: String::new(), name: String::new(), description: String::new(), status: RiskStatus::Open,
        category: None, owner_resource_id: None, identified_by: None, date_identified: None, cause: String::new(),
        effect: String::new(), probability: None, cost_impact: None, schedule_impact: None,
        response_plan: String::new(), cost_exposure: None, activity_ids: vec![], compat: None,
        risk_type: None, response_type: None, post_probability: None, post_schedule_impact: None, post_cost_impact: None,
        notes: String::new(),
    }
}

impl RiskDraft {
    pub fn new(original: Option<ProjectRisk>) -> Self {
        let r = original.clone().unwrap_or_else(blank_risk);
        Self {
            id: r.id, name: r.name, description: r.description, status: r.status, category: r.category.unwrap_or_default(),
            owner_resource_id: r.owner_resource_id.unwrap_or_default(), identified_by: r.identified_by.unwrap_or_default(),
            date_identified: r.date_identified.unwrap_or_default(), cause: r.cause, effect: r.effect,
            probability: r.probability.unwrap_or_default(), cost_impact: r.cost_impact.unwrap_or_default(),
            schedule_impact: r.schedule_impact.unwrap_or_default(), response_plan: r.response_plan,
            cost_exposure: r.cost_exposure.unwrap_or_default(), activity_ids: r.activity_ids, risk_type: r.risk_type,
            response_type: r.response_type.unwrap_or_default(), post_probability: r.post_probability.unwrap_or_default(),
            post_schedule_impact: r.post_schedule_impact.unwrap_or_default(), post_cost_impact: r.post_cost_impact.unwrap_or_default(),
            notes: r.notes, original,
        }
    }

    fn risk(&self) -> ProjectRisk {
        ProjectRisk {
            id: self.id.clone(), name: self.name.clone(), description: self.description.clone(), status: self.status,
            category: some(&self.category), owner_resource_id: some(&self.owner_resource_id),
            identified_by: some(&self.identified_by), date_identified: some(&self.date_identified),
            cause: self.cause.clone(), effect: self.effect.clone(), probability: some(&self.probability),
            cost_impact: some(&self.cost_impact), schedule_impact: some(&self.schedule_impact),
            response_plan: self.response_plan.clone(), cost_exposure: some(&self.cost_exposure),
            activity_ids: self.activity_ids.clone(),
            // The extension is not edited on this screen; an existing risk keeps it.
            compat: self.original.as_ref().and_then(|o| o.compat.clone()),
            risk_type: self.risk_type,
            response_type: some(&self.response_type),
            post_probability: some(&self.post_probability),
            post_schedule_impact: some(&self.post_schedule_impact),
            post_cost_impact: some(&self.post_cost_impact),
            notes: self.notes.clone(),
        }
    }

    pub fn changed(&self) -> bool {
        match &self.original {
            Some(original) => *original != self.risk(),
            None => self.risk() != Self::new(None).risk(),
        }
    }

    pub fn command(&self, doc: &ProjectDocument) -> Result<Command, String> {
        let rows = risk::edit_document(doc)?;
        if let Some(original) = &self.original {
            if !rows.iter().any(|row| row == original) {
                return Err("The risk changed since editing began. Discard and select it again.".into());
            }
            if self.id != original.id {
                return Err("An existing risk ID cannot be changed.".into());
            }
        }
        let risk = self.risk();
        risk.validate()?;
        Ok(Command::SaveRisk { risk, replace: self.original.is_some() })
    }

    /// Build a removal only for the exact record the user selected for confirmation.
    pub fn removal_command(original: &ProjectRisk, doc: &ProjectDocument) -> Result<Command, String> {
        let rows = risk::edit_document(doc)?;
        if !rows.iter().any(|row| row == original) {
            return Err("The risk changed since removal was requested. Select it again.".into());
        }
        Ok(Command::RemoveRisk { id: original.id.clone() })
    }
}

/// The standard Risk Type (Threat or Opportunity): the risk's own (gapsF2b), else what a record imported before the type was
/// read holds (PRORISK risk_to_type), else empty.
fn risk_type(r: &ProjectRisk) -> String {
    r.risk_type.map(|t| t.label().to_owned()).unwrap_or_else(|| {
        r.compat.as_ref().and_then(|p| p.raw.get("risk_to_type")).map(|t| t.rsplit('_').next().unwrap_or(t).to_owned()).unwrap_or_default()
    })
}

/// The risk's Notes: its own, else (a record imported before notes were read) the record's PRORISK notes.
fn risk_notes(r: &ProjectRisk) -> String {
    if !r.notes.is_empty() || r.compat.as_ref().is_some_and(|p| p.mapped.contains_key("notes")) {
        return r.notes.clone();
    }
    r.compat.as_ref().and_then(|p| p.raw.get("notes")).cloned().unwrap_or_default()
}

/// A resource ID as its name (the ID itself when it is no resource of the project).
fn resource_name(doc: &ProjectDocument, id: &str) -> String {
    doc.resource_directory.iter().find(|r| r.id == id).map_or_else(|| id.to_owned(), |r| r.name.clone())
}

fn risk_cells(doc: &ProjectDocument, r: &ProjectRisk) -> Vec<String> {
    vec![
        r.id.clone(),
        r.name.clone(),
        r.category.clone().unwrap_or_default(),
        risk_type(r),
        r.status.label().to_owned(),
        r.owner_resource_id.as_deref().map(|o| resource_name(doc, o)).unwrap_or_default(),
        r.identified_by.clone().unwrap_or_default(),
        r.date_identified.as_deref().map(date_shown).unwrap_or_default(),
    ]
}

/// A drop-down of the scoring matrix's levels ("" is none); the label picked, if another.
fn level_choice(ui: &mut egui::Ui, salt: &str, stored: &str, levels: &[Level], name: &str, enabled: bool) -> Option<String> {
    let mut value = stored.to_owned();
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(("risk-level", salt))
.selected_text(told(if value.is_empty() { "(none)".to_owned() } else { value.clone() }))
.width(150.)
.show_ui(ui, |ui| {
                ui.selectable_value(&mut value, String::new(), tr("(none)"));
                for level in levels {
                    ui.selectable_value(&mut value, level.label.clone(), format!("{} ({})", level.label, level.value));
                }
            })
.response
.accessible_name(told(name));
    });
    (value != stored).then_some(value)
}

/// Editable level rows (probability or impact): label, value, the level's percent (probability) or cost (impact) that
/// The standard exposure cost uses (gapsF2b), and a Remove button while more than two remain.
fn level_rows(ui: &mut egui::Ui, id: &str, levels: &mut Vec<Level>) {
    let mut remove = None;
    let can_remove = levels.len() > 2;
    for (index, level) in levels.iter_mut().enumerate() {
        crate::kit::row(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut level.label).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).id_salt((id, index, "label")));
            ui.add(egui::DragValue::new(&mut level.value).range(1..=100).prefix(tr("value ")));
            let (amount, hint) = if id == "probability" { (&mut level.percent, "percent") } else { (&mut level.cost, "cost") };
            let mut text = amount.clone().unwrap_or_default();
            if ui.add(egui::TextEdit::singleline(&mut text).desired_width(crate::layout::W_SHORT).hint_text(told(hint)).id_salt((id, index, "amount")))
.on_hover_text(tr("The exposure cost is this percent of the cost impact level's cost"))
.changed()
            {
                *amount = (!text.trim().is_empty()).then(|| text.trim().to_owned());
            }
            if ui.add_enabled(can_remove, crate::kit::cmd("Remove")).clicked() {
                remove = Some(index);
            }
        });
    }
    if let Some(index) = remove {
        levels.remove(index);
    }
    if levels.len() < 9 && ui.button(trs(format!("Add {id} level"))).clicked() {
        let next = levels.last().map_or(1, |l| (l.value + 1).min(100));
        levels.push(Level { label: format!("Level {}", levels.len() + 1), value: next, percent: None, cost: None });
    }
}

/// The status line words for a staged (local) or sent (shared) risk change.
fn staged(shared: bool) -> &'static str {
    if shared { "Risk change sent for review." } else { "Risk changed. Commit to save." }
}

impl App {
    pub(crate) fn risk_draft_changed(&self) -> bool {
        self.risk_ui.draft.as_ref().is_some_and(RiskDraft::changed)
            || self.risk_ui.matrix.as_ref().zip(self.session.as_ref()).is_some_and(|(m, s)| risk::matrix_of(s.document()).is_ok_and(|saved| saved != *m))
    }

    pub(crate) fn reset_risk_ui(&mut self) {
        self.risk_ui = RiskUi::default();
    }

    /// The risks table in the main window (docked_views.rs); `print` writes it as Print Preview's page.
    pub(crate) fn show_risks(&mut self, ui: &mut egui::Ui, print: bool) {
        if !self.risk_ui.open { return; }
        let Some(session) = &self.session else { self.risk_ui.open = false; return; };
        let doc = session.document();
        let records = risk::risks_of(doc);
        let refused = risk::edit_document(doc).err();
        let rows: Vec<(String, Vec<String>)> = records.as_ref().map(|r| r.iter().map(|r| (r.id.clone(), risk_cells(doc, r))).collect()).unwrap_or_default();
        if let Err(error) = &records {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        } else if let Some(error) = &refused {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        // A reviewed Add is chosen before Confirm writes it: keep the choice while a Review is open.
        if !matches!(self.dialog, Some(crate::dialogs::Dialog::Review { .. })) && self.docked.risk.as_ref().is_some_and(|c| !rows.iter().any(|(id, _)| id == c)) {
            self.docked.risk = None;
        }
        record_table(ui, "Risks", &RISK_COLUMNS, &rows, &mut self.docked.risk);
        if print {
            let table: Vec<Vec<String>> = rows.into_iter().map(|(_, cells)| cells).collect();
            let html = crate::compat_dictionary::print_html("Risks", &RISK_COLUMNS, &table);
            let result = crate::compat_dictionary::write_print(&self.workspace_path, "risks", &html);
            self.report(result);
        }
        self.risk_matrix_window(ui.ctx());
    }

    /// Edit > Add: a new risk row (the next free R<n>, "New Risk"), chosen, its General tab shown.
    pub(crate) fn add_risk(&mut self) {
        let Some(session) = &self.session else { return };
        let doc = session.document();
        let command = risk::edit_document(doc).and_then(|rows| {
            let mut draft = RiskDraft::new(None);
            draft.id = next_id("R", rows.iter().map(|r| r.id.as_str()));
            draft.name = "New Risk".into();
            draft.command(doc).map(|c| (draft.id, c))
        });
        let shared = self.lan.active();
        let result = command.and_then(|(id, c)| self.apply(c).map(|()| id));
        if let Ok(id) = &result {
            self.docked.risk = Some(id.clone());
            self.docked.risk_tab = 0;
        }
        self.report(result.map(|_| staged(shared).to_owned()));
    }

    /// Edit > Delete answered Yes: the chosen risk's removal.
    pub(crate) fn delete_risk(&mut self) {
        let Some(session) = &self.session else { return };
        let doc = session.document();
        let Some(row) = self.docked.risk.as_ref().and_then(|id| risk::risks_of(doc).ok()?.into_iter().find(|r| &r.id == id)) else { return };
        let shared = self.lan.active();
        let result = RiskDraft::removal_command(&row, doc).and_then(|command| self.apply(command));
        if result.is_ok() {
            self.docked.risk = None;
        }
        self.report(result.map(|()| (if shared { "Risk removal sent for review." } else { "Risk removed. Commit to save." }).into()));
    }

    /// The chosen risk's details at the bottom of the main window: The standard eight tabs, each field committed in place.
    /// With no risk chosen the tabs show the standard fields empty and greyed.
    pub(crate) fn risk_details(&mut self, ui: &mut egui::Ui) {
        let Some(session) = self.session.as_ref() else { return };
        let doc = session.document();
        let chosen = self.docked.risk.as_ref().and_then(|id| risk::risks_of(doc).ok()?.into_iter().find(|r| &r.id == id));
        let on = chosen.is_some() && risk::edit_document(doc).is_ok() && (self.can_edit_project());
        let shown = chosen.clone().unwrap_or_else(blank_risk);
        let mut draft = RiskDraft::new(chosen.clone());
        let matrix = risk::matrix_of(doc).unwrap_or_default();
        let resources: Vec<(String, String)> = doc.resource_directory.iter().map(|r| (r.id.clone(), format!("{} - {}", r.id, r.name))).collect();
        let owner = shown.owner_resource_id.as_deref().map(|o| resource_name(doc, o)).unwrap_or_default();
        let activity_names: Vec<(String, String)> = doc.input.activities.iter().map(|a| (a.id.clone(), doc.activity_names.get(&a.id).cloned().unwrap_or_default())).collect();
        let mut categories: Vec<String> = sam_domain::categories::Dictionary::default().risk_categories;
        categories.extend(risk::categories_in_use(doc));
        categories.sort();
        categories.dedup();
        // The linked activities' calculated dates: Exposure Start / Finish and the Activities tab.
        let analysis = sam_commands::risk_analysis::analysis(session).ok();
        let linked: Vec<[String; 5]> = analysis.as_ref().and_then(|a| a["risks"].as_array().cloned()).into_iter().flatten()
.filter(|r| r["id"].as_str() == Some(shown.id.as_str()))
.flat_map(|r| r["linked_activities"].as_array().cloned().unwrap_or_default())
.map(|l| {
                let g = |k: &str| l[k].as_str().unwrap_or("").to_owned();
                [g("activity"), g("name"), g("early_start"), g("early_finish"), g("total_float_hours")]
            })
.collect();
        let exposure_start = linked.iter().map(|l| l[2].as_str()).filter(|d| !d.is_empty()).min().map(date_shown).unwrap_or_default();
        let exposure_finish = linked.iter().map(|l| l[3].as_str()).filter(|d| !d.is_empty()).max().map(date_shown).unwrap_or_default();
        // A risk linked to no activity is exposed over the whole project: The standard behaviour shows the project's Planned Start and
        // Scheduled Finish (capplan C04 c04-risks-general-filled: 29-Mar-27 / 30-Apr-27 = the filled export's project dates).
        let exposure_start = if exposure_start.is_empty() { date_shown(&sam_commands::project_record::Details::of(doc).planned_start) } else { exposure_start };
        let exposure_finish = if exposure_finish.is_empty() { session.scheduled_finish().map(date_shown).unwrap_or_default() } else { exposure_finish };
        let notes = risk_notes(&shown);
        let project_id = doc.input.project.id.clone();
        let mut tab = self.docked.risk_tab;
        let mut open_matrix = false;
        let mut committed = false;
        tab_strip(ui, &RISK_TABS, &mut tab);
        if tab == 7 {
            // The standard User Defined Fields grid for the risk (the shared subject tab: Subject::Risk).
            self.docked.risk_tab = tab;
            self.subject_udf_tab(ui, sam_domain::subject_udf::Subject::Risk, &shown.id);
            return;
        }
        egui::ScrollArea::both().id_salt("risk-details").auto_shrink([false, false]).show(ui, |ui| match tab {
            0 => {
                crate::kit::row(ui, |ui| {
                    above(ui, "ID", |ui| compat_fields::shown_field(ui, &shown.id, "ID", 108.));
                    above(ui, "Name", |ui| {
                        if let Some(name) = compat_fields::commit_field(ui, ("risk-name", &shown.id), &shown.name, "Name", 486., on) {
                            draft.name = name.trim().to_owned();
                            committed = true;
                        }
                    });
                });
                crate::kit::rule(ui);
                crate::kit::beside(ui, |ui| {
                    crate::layout::form_grid("risk-general-1").num_columns(2).show(ui, |ui| {
                        ui.label(tr("Category"));
                        if let Some(c) = pick(ui, &shown.category.clone().unwrap_or_default(), "Risk Category", 124., on, || {
                            std::iter::once((String::new(), String::new())).chain(categories.iter().map(|c| (c.clone(), c.clone()))).collect()
                        }) {
                            draft.category = c;
                            committed = true;
                        }
                        ui.end_row();
                        ui.label(tr("Type"));
                        if let Some(t) = compat_fields::commit_choice(ui, ("risk-type", &shown.id), &risk_type(&shown), &TYPES, "Type", 140., on).as_deref().and_then(RiskType::parse) {
                            draft.risk_type = Some(t);
                            committed = true;
                        }
                        ui.end_row();
                        ui.label(tr("Owner"));
                        if let Some(o) = pick(ui, &owner, "Owner", 124., on, || std::iter::once((String::new(), String::new())).chain(resources.iter().cloned()).collect()) {
                            draft.owner_resource_id = o;
                            committed = true;
                        }
                        ui.end_row();
                        ui.label(tr("Status"));
                        if let Some(s) = compat_fields::commit_choice(ui, ("risk-status", &shown.id), shown.status.label(), &STATUSES, "Status", 140., on).as_deref().and_then(status_of) {
                            draft.status = s;
                            committed = true;
                        }
                        ui.end_row();
                    });
                    ui.add_space(crate::layout::SP_XL);
                    crate::layout::form_grid("risk-general-2").num_columns(2).show(ui, |ui| {
                        ui.label(tr("Exposure Start"));
                        compat_fields::shown_field(ui, &exposure_start, "Exposure Start", 150.);
                        ui.end_row();
                        ui.label(tr("Exposure Finish"));
                        compat_fields::shown_field(ui, &exposure_finish, "Exposure Finish", 150.);
                        ui.end_row();
                        // The standard exposure costs: the probability level's percent of the cost impact level's cost (gapsF2b; the
                        // matrix's percents and costs; to confirm against the standard filled captures).
                        ui.label(tr("Pre-Response Exposure Cost"));
                        // In the user's Currency format, the base currency (fmtsweep).
                        let cost = |cents: u64| crate::rate_display::money(&crate::rate_display::base_currency(), &risk::money_text(cents));
                        compat_fields::shown_field(ui, &matrix.pre_exposure(&shown).map(cost).unwrap_or_default(), "Pre-Response Exposure Cost", 150.);
                        ui.end_row();
                        ui.label(tr("Post-Response Exposure Cost"));
                        compat_fields::shown_field(ui, &matrix.post_exposure(&shown).map(cost).unwrap_or_default(), "Post-Response Exposure Cost", 150.);
                        ui.end_row();
                    });
                    ui.add_space(crate::layout::SP_XL);
                    crate::layout::form_grid("risk-general-3").num_columns(2).show(ui, |ui| {
                        ui.label(tr("Identified On"));
                        if let Some(d) = compat_fields::commit_date(ui, ("risk-identified-on", &shown.id), shown.date_identified.as_deref().unwrap_or(""), "Identified On", crate::date_picker::Kind::Date, on, None) {
                            draft.date_identified = d.get(..10).unwrap_or(&d).to_owned();
                            committed = true;
                        }
                        ui.end_row();
                        ui.label(tr("Identified By"));
                        crate::kit::row(ui, |ui| {
                            let by = shown.identified_by.clone().unwrap_or_default();
                            if let Some(text) = compat_fields::commit_field(ui, ("risk-identified-by", &shown.id), &by, "Identified By", 150., on) {
                                draft.identified_by = text.trim().to_owned();
                                committed = true;
                            }
                            ui.add_enabled_ui(on, |ui| {
                                ui.menu_button("...", |ui| {
                                    for (id, label) in &resources {
                                        if ui.button(told(label)).clicked() {
                                            draft.identified_by = resource_name(doc, id);
                                            committed = true;
                                            ui.close();
                                        }
                                    }
                                });
                            });
                        });
                        ui.end_row();
                        // SAM's own: the stated amount the project stands to lose (the standard behaviour calculates its exposure costs).
                        ui.label(tr("Cost Exposure"));
                        let exposure = shown.cost_exposure.clone().unwrap_or_default();
                        if let Some(text) = compat_fields::commit_field(ui, ("risk-cost-exposure", &shown.id), &exposure, "Cost Exposure", 150., on) {
                            draft.cost_exposure = text.trim().to_owned();
                            committed = true;
                        }
                        ui.end_row();
                    });
                });
            }
            1 => {
                // The standard three boxes (capplan C04 c04-risks-impact): Pre-Response, Response, Post-Response. With no
                // Pre-Response level chosen the standard behaviour greys Response Type and the Post-Response boxes (c04-risks-impact-filled);
                // what enables them is unconfirmed (CAPTURE-QUEUE row 35), SAM enables them from the first Pre-Response level.
                let pre_set = shown.probability.is_some() || shown.schedule_impact.is_some() || shown.cost_impact.is_some();
                let response_on = on && (pre_set || shown.response_type.is_some() || shown.post_probability.is_some() || shown.post_schedule_impact.is_some() || shown.post_cost_impact.is_some());
                crate::kit::beside(ui, |ui| {
                    crate::theme::group_box(ui, |ui| {
                        crate::kit::set_width(ui, 300.);
                        crate::theme::strong(ui, tr("Pre-Response"));
                        crate::layout::form_grid("risk-impact-pre").num_columns(2).show(ui, |ui| {
                            ui.label(tr("Probability"));
                            if let Some(p) = level_choice(ui, "probability", shown.probability.as_deref().unwrap_or(""), &matrix.probability, "Pre-Response Probability", on) {
                                draft.probability = p;
                                committed = true;
                            }
                            ui.end_row();
                            ui.label(tr("Schedule"));
                            if let Some(p) = level_choice(ui, "schedule", shown.schedule_impact.as_deref().unwrap_or(""), &matrix.impact, "Pre-Response Schedule", on) {
                                draft.schedule_impact = p;
                                committed = true;
                            }
                            ui.end_row();
                            ui.label(tr("Cost"));
                            if let Some(p) = level_choice(ui, "cost", shown.cost_impact.as_deref().unwrap_or(""), &matrix.impact, "Pre-Response Cost", on) {
                                draft.cost_impact = p;
                                committed = true;
                            }
                            ui.end_row();
                            ui.label(tr("Score"));
                            let score = matrix.score(&shown).map(|s| format!("{s} ({})", matrix.band(s))).unwrap_or_default();
                            compat_fields::shown_field(ui, &score, "Pre-Response Score", 150.);
                            ui.end_row();
                        });
                    });
                    crate::theme::group_box(ui, |ui| {
                        crate::kit::set_width(ui, 280.);
                        crate::theme::strong(ui, tr("Response"));
                        crate::kit::row(ui, |ui| {
                            ui.label(tr("Response Type"));
                            let current = shown.response_type.clone().unwrap_or_default();
                            let mut value = current.clone();
                            ui.add_enabled_ui(response_on, |ui| {
                                egui::ComboBox::from_id_salt(("risk-response-type", &shown.id))
.selected_text(told(if value.is_empty() { "(none)".to_owned() } else { value.clone() }))
.width(130.)
.show_ui(ui, |ui| {
                                        ui.selectable_value(&mut value, String::new(), tr("(none)"));
                                        let listed = risk::RESPONSE_TYPES.iter().map(|t| (*t).to_owned());
                                        for t in listed.chain((!current.is_empty() && !risk::RESPONSE_TYPES.contains(&current.as_str())).then(|| current.clone())) {
                                            ui.selectable_value(&mut value, t.clone(), told(t));
                                        }
                                    })
.response
.accessible_name(tr("Response Type"));
                            });
                            if value != current {
                                draft.response_type = value;
                                committed = true;
                            }
                        });
                        ui.label(tr("Response Description"));
                        if let Some(text) = commit_memo(ui, ("risk-response", &shown.id), &shown.response_plan, "Response Description", response_on) {
                            draft.response_plan = text;
                            committed = true;
                        }
                    });
                    crate::theme::group_box(ui, |ui| {
                        crate::kit::set_width(ui, 300.);
                        crate::theme::strong(ui, tr("Post-Response"));
                        crate::layout::form_grid("risk-impact-post").num_columns(2).show(ui, |ui| {
                            ui.label(tr("Probability"));
                            if let Some(p) = level_choice(ui, "post-probability", shown.post_probability.as_deref().unwrap_or(""), &matrix.probability, "Post-Response Probability", response_on) {
                                draft.post_probability = p;
                                committed = true;
                            }
                            ui.end_row();
                            ui.label(tr("Schedule"));
                            if let Some(p) = level_choice(ui, "post-schedule", shown.post_schedule_impact.as_deref().unwrap_or(""), &matrix.impact, "Post-Response Schedule", response_on) {
                                draft.post_schedule_impact = p;
                                committed = true;
                            }
                            ui.end_row();
                            ui.label(tr("Cost"));
                            if let Some(p) = level_choice(ui, "post-cost", shown.post_cost_impact.as_deref().unwrap_or(""), &matrix.impact, "Post-Response Cost", response_on) {
                                draft.post_cost_impact = p;
                                committed = true;
                            }
                            ui.end_row();
                            ui.label(tr("Score"));
                            let score = matrix.post_score(&shown).map(|s| format!("{s} ({})", matrix.band(s))).unwrap_or_default();
                            compat_fields::shown_field(ui, &score, "Post-Response Score", 150.);
                            ui.end_row();
                        });
                    });
                });
                // SAM's scoring matrix (the probability and impact levels and score bands the levels above come from).
                open_matrix = ui.add_enabled(chosen.is_some() || risk::edit_document(doc).is_ok(), crate::kit::cmd("Scoring Matrix...")).clicked();
            }
            2 => {
                let key = ui.make_persistent_id(("risk-activity-chosen", &shown.id));
                let mut current: Option<String> = ui.data(|d| d.get_temp::<Option<String>>(key)).flatten();
                egui::ScrollArea::vertical().id_salt("risk-activities").max_height(130.).show(ui, |ui| {
                    // The standard columns (capplan C04 c04-risks-activities): Project, Activity ID, Activity Name, Start, Finish.
                    crate::layout::table_grid("risk-activities-grid").striped(true).num_columns(5).min_col_width(90.).show(ui, |ui| {
                        for head in ["Project", "Activity ID", "Activity Name", "Start", "Finish"] {
                            crate::theme::strong(ui, head);
                        }
                        ui.end_row();
                        for id in &shown.activity_ids {
                            let row = linked.iter().find(|l| &l[0] == id);
                            let name = activity_names.iter().find(|(a, _)| a == id).map(|(_, n)| n.clone()).unwrap_or_default();
                            let picked = current.as_deref() == Some(id.as_str());
                            let fill = crate::file_grid::RowFill::begin(ui);
                            ui.label(project_id.as_str());
                            if fill.cell(ui, picked, id.as_str()).clicked() {
                                current = Some(id.clone());
                            }
                            ui.label(name);
                            ui.label(row.map(|r| date_shown(&r[2])).unwrap_or_default());
                            ui.label(row.map(|r| date_shown(&r[3])).unwrap_or_default());
                            ui.end_row();
                        }
                    }).as_grid(ui, "Risk Activities");
                });
                crate::kit::row(ui, |ui| {
                    ui.add_enabled_ui(on, |ui| {
                        ui.menu_button(tr("Assign"), |ui| {
                            egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                                for (id, name) in activity_names.iter().filter(|(a, _)| !shown.activity_ids.contains(a)) {
                                    if ui.button(format!("{id} - {name}")).clicked() {
                                        draft.activity_ids.push(id.clone());
                                        committed = true;
                                        ui.close();
                                    }
                                }
                            });
                        });
                    });
                    if ui.add_enabled(on && current.as_ref().is_some_and(|c| shown.activity_ids.contains(c)), crate::kit::cmd("Remove")).clicked()
                        && let Some(c) = current.take()
                    {
                        draft.activity_ids.retain(|a| *a != c);
                        committed = true;
                    }
                });
                ui.data_mut(|d| d.insert_temp::<Option<String>>(key, current));
            }
            3 | 4 | 5 => {
                let (stored, name) = match tab {
                    3 => (&shown.description, "Description"),
                    4 => (&shown.cause, "Cause"),
                    _ => (&shown.effect, "Effect"),
                };
                // The standard memo with its caption bar (capplan C04 c04-risks-description / -cause / -effect).
                crate::theme::strong(ui, name);
                if let Some(text) = commit_memo(ui, ("risk-memo", name, &shown.id), stored, name, on) {
                    match tab {
                        3 => draft.description = text,
                        4 => draft.cause = text,
                        _ => draft.effect = text,
                    }
                    committed = true;
                }
            }
            6 => {
                // The standard Notes (PRORISK notes; gapsF2b: the risk's own field, edited in place).
                crate::theme::strong(ui, tr("Notes"));
                if let Some(text) = commit_memo(ui, ("risk-notes", &shown.id), &notes, "Notes", on) {
                    draft.notes = text;
                    committed = true;
                }
            }
            _ => {}
        });
        self.docked.risk_tab = tab;
        if open_matrix {
            self.risk_ui.matrix = Some(matrix);
        }
        if committed && draft.changed() {
            let shared = self.lan.active();
            let result = draft.command(self.session.as_ref().expect("open").document()).and_then(|command| self.apply(command));
            self.report(result.map(|()| staged(shared).to_owned()));
        }
    }

    /// SAM's scoring matrix window (Impact tab's Scoring Matrix...): the probability and impact levels and the score bands.
    fn risk_matrix_window(&mut self, ctx: &egui::Context) {
        let Some(m) = self.risk_ui.matrix.as_mut() else { return };
        let (mut save, mut close) = (false, false);
        egui::Window::new(tr("Scoring Matrix")).default_width(460.).collapsible(false).show(ctx, |ui| {
            crate::theme::strong(ui, tr("Probability levels"));
            level_rows(ui, "probability", &mut m.probability);
            crate::theme::strong(ui, tr("Impact levels"));
            level_rows(ui, "impact", &mut m.impact);
            crate::theme::strong(ui, tr("Score bands"));
            let mut remove = None;
            for (index, band) in m.bands.iter_mut().enumerate() {
                crate::kit::row(ui, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut band.label).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).id_salt(("band", index)));
                    ui.add(egui::DragValue::new(&mut band.min_score).range(0..=10_000).prefix(tr("from score ")));
                    if ui.add(crate::kit::cmd("Remove")).clicked() { remove = Some(index); }
                });
            }
            if let Some(index) = remove { if m.bands.len() > 1 { m.bands.remove(index); } }
            if m.bands.len() < 8 && ui.add(crate::kit::cmd("Add band")).clicked() {
                let next = m.bands.last().map_or(0, |b| b.min_score + 1);
                m.bands.push(Band { label: format!("Band {}", m.bands.len() + 1), min_score: next });
            }
            if let Err(error) = m.validate() { ui.colored_label(crate::theme::CRITICAL, told(error)); }
            crate::kit::row(ui, |ui| {
                save = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "OK"), crate::kit::cmd("OK")).clicked();
                close = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
            });
        });
        if save {
            let matrix = self.risk_ui.matrix.clone().expect("open");
            let shared = self.lan.active();
            let result = matrix.validate().and_then(|()| self.apply(Command::SaveRiskMatrix { matrix }));
            if result.is_ok() { self.risk_ui.matrix = None; }
            self.report(result.map(|()| (if shared { "Scoring matrix sent for review." } else { "Scoring matrix changed. Commit to save." }).into()));
        }
        if close { self.risk_ui.matrix = None; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::{new_document, Session};

    #[test]
    fn a_draft_detects_stale_records_and_builds_save_and_remove_commands() {
        let mut session = Session::new(new_document("DRAFT", "Draft", "2156-01-01 08:00").unwrap()).unwrap();
        let mut draft = RiskDraft::new(None);
        assert!(!draft.changed());
        draft.id = "R-1".into();
        draft.name = "Late permit".into();
        draft.probability = "High".into();
        draft.cost_impact = "Low".into();
        draft.cost_exposure = "1500.5".into();
        assert!(draft.changed());
        session.execute(draft.command(session.document()).unwrap()).unwrap();
        let original = risk::risks_of(session.document()).unwrap().remove(0);
        assert_eq!(original.cost_exposure.as_deref(), Some("1500.5"));
        let mut editor = RiskDraft::new(Some(original.clone()));
        assert!(!editor.changed());
        editor.response_plan = "Order early".into();
        assert!(editor.changed());
        editor.id = "R-2".into();
        assert!(editor.command(session.document()).is_err(), "an existing ID cannot change");
        editor.id = "R-1".into();
        editor.cost_exposure = "12.345".into();
        assert!(editor.command(session.document()).is_err(), "three decimals are refused");
        editor.cost_exposure = "12.34".into();
        session.execute(editor.command(session.document()).unwrap()).unwrap();
        assert!(RiskDraft::removal_command(&original, session.document()).is_err(), "the record changed since it was selected");
        let current = risk::risks_of(session.document()).unwrap().remove(0);
        session.execute(RiskDraft::removal_command(&current, session.document()).unwrap()).unwrap();
        assert!(risk::risks_of(session.document()).unwrap().is_empty());
    }

    #[test]
    fn the_impact_tabs_post_response_values_type_and_notes_save_with_the_risk() {
        let mut session = Session::new(new_document("IMPACT", "Impact", "2156-01-01 08:00").unwrap()).unwrap();
        let mut draft = RiskDraft::new(None);
        draft.id = "R1".into();
        draft.name = "Late permit".into();
        draft.risk_type = Some(RiskType::Threat);
        draft.probability = "High".into();
        draft.post_probability = "Low".into();
        draft.post_cost_impact = "Medium".into();
        draft.response_type = "Reduce".into();
        draft.response_plan = "Apply early".into();
        draft.notes = "Ask the city weekly".into();
        session.execute(draft.command(session.document()).unwrap()).unwrap();
        let saved = risk::risks_of(session.document()).unwrap().remove(0);
        assert_eq!((saved.risk_type, saved.response_type.as_deref(), saved.post_probability.as_deref(), saved.post_cost_impact.as_deref()),
            (Some(RiskType::Threat), Some("Reduce"), Some("Low"), Some("Medium")));
        assert_eq!((risk_type(&saved).as_str(), risk_notes(&saved).as_str()), ("Threat", "Ask the city weekly"));
        assert!(!RiskDraft::new(Some(saved)).changed());
        let mut bad = RiskDraft::new(None);
        bad.id = "R2".into();
        bad.name = "Bad level".into();
        bad.post_probability = "Nowhere".into();
        assert!(bad.command(session.document()).and_then(|c| session.execute(c)).is_err(), "a post-response level outside the matrix is refused");
    }

    #[test]
    fn reference_columns_show_each_risk_field_in_order() {
        let doc = new_document("COLS", "Columns", "2156-01-01 08:00").unwrap();
        let mut r = blank_risk();
        r.id = "R1".into();
        r.name = "Late permit".into();
        r.category = Some("Permits".into());
        r.status = RiskStatus::Proposed;
        r.identified_by = Some("Planner".into());
        let cells = risk_cells(&doc, &r);
        assert_eq!(cells.len(), RISK_COLUMNS.len());
        assert_eq!(&cells[..5], ["R1", "Late permit", "Permits", "", "Proposed"]);
        assert_eq!(cells[6], "Planner");
        assert_eq!(status_of("Impacted"), Some(RiskStatus::Impacted));
    }
}
