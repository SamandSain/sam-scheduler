//! its rows, and the standard General and Details tabs at the bottom edited in place. Each field commits through the threshold
//! command (`Command::SaveThreshold`, checked against the record as it was read; the Responsible Manager through the
//! project record's Responsible Managers): staged (standalone) or sent for review (shared) as an Issues change is.
//! Monitoring is Tools > Monitor Thresholds, as in the standard behaviour. gapsF2b (capplan C04 c04-thresholds-details): the Details tab
//! is the standard Monitor Time Window box and its Threshold Issues grid (Issue, Status, Priority, Resolution Date) with Go To
//! and Delete.
use crate::lang::{told, tr, trs};
use crate::{
    app::App,
    docked_views::{THRESHOLD_TABS, above, next_id, pick, record_table, tab_strip},
    issues_ui::{PRIORITIES, priority_of, priority_words},
    compat_fields::{self, Choice},
    threshold_draft::{PARAMETERS, ThresholdDraft, parameter_words, unit_words},
};
use crate::grid_role::GridRole;
use eframe::egui;
use sam_domain::{
    thresholds::{self as th, Frac, Generated, Parameter, Record, Status, Threshold, Unit},
    workspace::ProjectDocument,
};

/// The standard Project Thresholds columns in the standard order.
pub(crate) const THRESHOLD_COLUMNS: [&str; 4] = ["Threshold Parameter", "WBS", "Status", "Priority"];

const STATUSES: [Choice; 2] = [Choice { key: "Enabled", label: "Enabled" }, Choice { key: "Disabled", label: "Disabled" }];
const DETAILS: [Choice; 2] = [Choice { key: "Activity", label: "Activity" }, Choice { key: "WBS", label: "WBS" }];

/// A generated issue's recorded value in its parameter's unit ("20 h", "-1.5 d", "0.8 ratio").
pub(crate) fn generated_value(g: &Generated) -> String {
    match Parameter::parse(&g.parameter) {
        Ok(parameter) if parameter.unit() != Unit::Hours => {
            let places = parameter.unit().places() as u32;
            let shown = Frac::parse_exact(&g.value_hours).map_or_else(|| g.value_hours.clone(), |f| f.decimal(places));
            format!("{shown} {}", unit_words(parameter.unit()))
        }
        // A duration or float in the user's Duration Format (fmtsweep).
        _ => crate::rate_display::hours_text(&g.value_hours, None),
    }
}

fn parameter_label(t: &Threshold) -> String {
    Parameter::parse(&t.parameter).map(|p| p.label().to_owned()).unwrap_or_else(|_| t.parameter.clone())
}

fn threshold_cells(t: &Threshold) -> Vec<String> {
    vec![
        parameter_label(t),
        t.wbs_id.clone(),
        if t.status == Status::Enabled { "Enabled" } else { "Disabled" }.to_owned(),
        priority_words(t.priority).to_owned(),
    ]
}

fn thresholds_of(doc: &ProjectDocument) -> Result<Vec<Threshold>, String> {
    th::edit_document(doc).map(|records| records.into_iter().filter_map(|r| match r { Record::Threshold(t) => Some(t), _ => None }).collect())
}

fn staged(shared: bool) -> &'static str {
    if shared { "Threshold change sent for review." } else { "Threshold changed. Commit to save." }
}

impl App {
    pub(crate) fn threshold_draft_changed(&self) -> bool {
        self.threshold_draft.as_ref().is_some_and(|draft| draft.changed())
    }

    /// The thresholds table in the main window (docked_views.rs); `print` writes it as Print Preview's page.
    pub(crate) fn show_thresholds(&mut self, ui: &mut egui::Ui, print: bool) {
        if !self.thresholds_open { return; }
        let Some(session) = &self.session else { self.thresholds_open = false; return; };
        let records = thresholds_of(session.document());
        let rows: Vec<(String, Vec<String>)> = records.as_ref().map(|r| r.iter().map(|t| (t.id.clone(), threshold_cells(t))).collect()).unwrap_or_default();
        if let Err(error) = &records {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        if !matches!(self.dialog, Some(crate::dialogs::Dialog::Review { .. })) && self.docked.threshold.as_ref().is_some_and(|c| !rows.iter().any(|(id, _)| id == c)) {
            self.docked.threshold = None;
        }
        record_table(ui, "Project Thresholds", &THRESHOLD_COLUMNS, &rows, &mut self.docked.threshold);
        if print {
            let table: Vec<Vec<String>> = rows.into_iter().map(|(_, cells)| cells).collect();
            let html = crate::compat_dictionary::print_html("Project Thresholds", &THRESHOLD_COLUMNS, &table);
            let result = crate::compat_dictionary::write_print(&self.workspace_path, "project-thresholds", &html);
            self.report(result);
        }
    }

    /// Edit > Add: a new threshold row (the next free T<n>; Total Float with a lower threshold of 0 on the project's own
    /// WBS element), chosen, its General tab shown.
    pub(crate) fn add_threshold(&mut self) {
        let root = self.project_root();
        let Some(session) = &self.session else { return };
        let doc = session.document();
        let command = thresholds_of(doc).and_then(|rows| {
            let mut draft = ThresholdDraft::new(None, &root);
            draft.id = next_id("T", rows.iter().map(|t| t.id.as_str()));
            draft.lower = "0".into();
            draft.command(doc).map(|c| (draft.id, c))
        });
        let shared = self.lan.active();
        let result = command.and_then(|(id, c)| self.apply(c).map(|()| id));
        if let Ok(id) = &result {
            self.docked.threshold = Some(id.clone());
            self.docked.threshold_tab = 0;
        }
        self.threshold_notice = result.as_ref().err().cloned();
        self.report(result.map(|_| staged(shared).to_owned()));
    }

    /// The Threshold Issues grid's Delete: The standard question, then the issue's removal (the Issues view's own command).
    fn threshold_issue_delete_question(&mut self, ctx: &egui::Context) {
        let Some(id) = self.docked.deleting_threshold_issue.clone() else { return };
        use crate::compat_dictionary::Answer;
        match crate::compat_dictionary::message_box(ctx, "threshold-issue-delete", "Confirmation", "Delete the selected issue?", &[Answer::Yes, Answer::No]) {
            Some(Answer::Yes) => {
                self.docked.deleting_threshold_issue = None;
                let Some(session) = &self.session else { return };
                let doc = session.document();
                let Some(issue) = sam_domain::project_issues::edit_document(doc).ok().and_then(|all| all.into_iter().find(|i| i.id == id)) else { return };
                let shared = self.lan.active();
                let result = crate::issue_draft::IssueDraft::removal_command(&issue, doc).and_then(|command| self.apply(command));
                if result.is_ok() {
                    self.docked.threshold_issue = None;
                }
                self.report(result.map(|()| (if shared { "Issue removal sent for review." } else { "Issue removed. Commit to save." }).into()));
            }
            Some(_) => self.docked.deleting_threshold_issue = None,
            None => {}
        }
    }

    /// Edit > Delete answered Yes: the chosen threshold's removal (its generated issues go with it; Undo restores them).
    pub(crate) fn delete_threshold(&mut self) {
        let Some(session) = &self.session else { return };
        let doc = session.document();
        let Some(row) = self.docked.threshold.as_ref().and_then(|id| thresholds_of(doc).ok()?.into_iter().find(|t| &t.id == id)) else { return };
        let shared = self.lan.active();
        let result = ThresholdDraft::removal_command(&row, doc).and_then(|command| self.apply(command));
        if result.is_ok() {
            self.docked.threshold = None;
        }
        self.threshold_notice = result.as_ref().err().cloned();
        self.report(result.map(|()| (if shared { "Threshold removal sent for review." } else { "Threshold removal ready to review." }).into()));
    }

    /// The chosen threshold's details at the bottom of the main window: The standard General and Details tabs, each field
    /// committed in place. With no threshold chosen the tabs show the standard fields empty and greyed.
    pub(crate) fn threshold_details(&mut self, ui: &mut egui::Ui) {
        let root = self.project_root();
        let Some(session) = self.session.as_ref() else { return };
        let doc = session.document();
        let chosen = self.docked.threshold.as_ref().and_then(|id| thresholds_of(doc).ok()?.into_iter().find(|t| &t.id == id));
        let on = chosen.is_some() && (self.can_edit_project());
        let mut draft = ThresholdDraft::new(chosen.clone(), &root);
        let shown = draft.clone();
        let subject = format!("threshold:{}", shown.id);
        let manager = if chosen.is_some() { self.manager_shown(doc, &subject) } else { String::new() };
        let parameter = if chosen.is_some() { parameter_words(shown.parameter) } else { String::new() };
        let wbs: Vec<(String, String)> = doc.input.wbs.iter().map(|w| (w.id.clone(), format!("{} - {}", w.id, doc.wbs_names.get(&w.id).cloned().unwrap_or_default()))).collect();
        let resources: Vec<(String, String)> = doc.resource_directory.iter().map(|r| (r.id.clone(), format!("{} - {}", r.id, r.name))).collect();
        let layouts = session.tracking_layout_names();
        let blank = |text: &str| if chosen.is_some() { text.to_owned() } else { String::new() };
        // The issues this threshold's checks generated (threshold records), as the standard Threshold Issues grid lists them.
        let generated: Vec<sam_domain::project_issues::ProjectIssue> = {
            let ids: Vec<String> = th::edit_document(doc).map(|records| records.into_iter().filter_map(|r| match r {
                Record::Generated(g) if chosen.is_some() && g.threshold_id == shown.id => Some(g.issue_id),
                _ => None,
            }).collect()).unwrap_or_default();
            sam_domain::project_issues::edit_document(doc).map(|issues| issues.into_iter().filter(|i| ids.contains(&i.id)).collect()).unwrap_or_default()
        };
        let mut picked_issue = self.docked.threshold_issue.clone().filter(|id| generated.iter().any(|i| &i.id == id));
        let (mut go_to, mut delete_issue) = (false, false);
        let mut tab = self.docked.threshold_tab;
        let mut committed = false;
        let mut manager_pick: Option<String> = None;
        // ISSUES-THRESH-3: the chosen threshold's saved Tracking layout opens from its details.
        let mut open_tracking: Option<String> = None;
        tab_strip(ui, &THRESHOLD_TABS, &mut tab);
        egui::ScrollArea::both().id_salt("threshold-details").auto_shrink([false, false]).show(ui, |ui| match tab {
            0 => {
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::row(ui, |ui| {
                        above(ui, "Threshold Parameter", |ui| {
                            if let Some(p) = pick(ui, &parameter, "Threshold Parameter", 470., on, || {
                                PARAMETERS.iter().map(|p| (p.name().to_owned(), parameter_words(*p))).collect()
                            }) && let Ok(p) = Parameter::parse(&p)
                            {
                                draft.parameter = p;
                                committed = true;
                            }
                        });
                        above(ui, "Lower Threshold", |ui| {
                            if let Some(text) = compat_fields::commit_field(ui, ("threshold-lower", &shown.id), &shown.lower, "Lower Threshold", 178., on) {
                                draft.lower = text.trim().to_owned();
                                committed = true;
                            }
                        });
                        above(ui, "Upper Threshold", |ui| {
                            if let Some(text) = compat_fields::commit_field(ui, ("threshold-upper", &shown.id), &shown.upper, "Upper Threshold", 178., on) {
                                draft.upper = text.trim().to_owned();
                                committed = true;
                            }
                        });
                    });
                });
                crate::kit::beside(ui, |ui| {
                    crate::theme::group_box(ui, |ui| {
                        crate::kit::row(ui, |ui| {
                            above(ui, "WBS to Monitor", |ui| {
                                if let Some(w) = pick(ui, &blank(&shown.wbs_id), "WBS to Monitor", 250., on, || wbs.clone()) {
                                    draft.wbs_id = w;
                                    committed = true;
                                }
                            });
                            above(ui, "Detail to Monitor", |ui| {
                                let detail = if chosen.is_none() { "" } else if shown.wbs_detail { "WBS" } else { "Activity" };
                                if let Some(d) = compat_fields::commit_choice(ui, ("threshold-detail", &shown.id), detail, &DETAILS, "Detail to Monitor", 250., on) {
                                    draft.wbs_detail = d == "WBS";
                                    committed = true;
                                }
                            });
                        });
                        ui.add_space(crate::layout::SP_SM);
                        crate::kit::row(ui, |ui| {
                            above(ui, "Responsible Manager", |ui| {
                                manager_pick = pick(ui, &manager, "Responsible Manager", 250., on, || self.obs_choices());
                            });
                            above(ui, "Tracking Layout", |ui| {
                                if let Some(l) = pick(ui, &shown.tracking_layout, "Tracking Layout", 250., on, || {
                                    std::iter::once((String::new(), String::new())).chain(layouts.iter().map(|l| (l.clone(), l.clone()))).collect()
                                }) {
                                    draft.tracking_layout = l;
                                    committed = true;
                                }
                                if chosen.is_some() && layouts.contains(&shown.tracking_layout)
                                    && ui.add(crate::kit::cmd("Open Tracking layout")).on_hover_text(trs(format!("Open the Tracking layout {} this threshold names", shown.tracking_layout))).clicked()
                                {
                                    open_tracking = Some(shown.tracking_layout.clone());
                                }
                            });
                        });
                    });
                    crate::theme::group_box(ui, |ui| {
                        above(ui, "Status", |ui| {
                            let status = if chosen.is_none() { "" } else if shown.enabled { "Enabled" } else { "Disabled" };
                            if let Some(s) = compat_fields::commit_choice(ui, ("threshold-status", &shown.id), status, &STATUSES, "Status", 250., on) {
                                draft.enabled = s == "Enabled";
                                committed = true;
                            }
                        });
                        ui.add_space(crate::layout::SP_SM);
                        above(ui, "Issue Priority", |ui| {
                            let priority = if chosen.is_none() { "" } else { priority_words(shown.priority) };
                            if let Some(p) = compat_fields::commit_choice(ui, ("threshold-priority", &shown.id), priority, &PRIORITIES, "Issue Priority", 250., on).as_deref().and_then(priority_of) {
                                draft.priority = p;
                                committed = true;
                            }
                        });
                    });
                });
            }
            _ => {
                crate::kit::beside(ui, |ui| {
                    crate::theme::group_box(ui, |ui| {
                        crate::kit::set_width(ui, 320.);
                        crate::theme::strong(ui, tr("Monitor Time Window"));
                        above(ui, "From Date", |ui| {
                            if let Some(d) = compat_fields::commit_date(ui, ("threshold-from", &shown.id), &shown.window_from, "From Date", crate::date_picker::Kind::DateTime, on, None) {
                                draft.window_from = d;
                                committed = true;
                            }
                        });
                        above(ui, "To Date", |ui| {
                            if let Some(d) = compat_fields::commit_date(ui, ("threshold-to", &shown.id), &shown.window_to, "To Date", crate::date_picker::Kind::DateTime, on, None) {
                                draft.window_to = d;
                                committed = true;
                            }
                        });
                        ui.add_space(crate::layout::SP_SM);
                        // SAM's own: the resource that owns the issues a check generates, and the SAM user answerable for them.
                        above(ui, "Issue Owner", |ui| {
                            if let Some(r) = pick(ui, &shown.owner_resource_id, "Issue Owner", 250., on, || std::iter::once((String::new(), String::new())).chain(resources.iter().cloned()).collect()) {
                                draft.owner_resource_id = r;
                                committed = true;
                            }
                        });
                        above(ui, "Responsible User", |ui| {
                            if let Some(text) = compat_fields::commit_field(ui, ("threshold-user", &shown.id), &shown.responsible_user, "Responsible User", 250., on) {
                                draft.responsible_user = text.trim().to_owned();
                                committed = true;
                            }
                        });
                    });
                    crate::theme::group_box(ui, |ui| {
                        crate::kit::set_min_width(ui, 460.);
                        crate::theme::strong(ui, tr("Threshold Issues"));
                        egui::ScrollArea::vertical().id_salt("threshold-issues").max_height(120.).show(ui, |ui| {
                            crate::layout::table_grid("threshold-issues-grid").striped(true).num_columns(4).min_col_width(96.).show(ui, |ui| {
                                for head in ["Issue", "Status", "Priority", "Resolution Date"] {
                                    crate::theme::strong(ui, head);
                                }
                                ui.end_row();
                                for issue in &generated {
                                    let on_row = picked_issue.as_deref() == Some(issue.id.as_str());
                                    let fill = crate::file_grid::RowFill::begin(ui);
                                    for cell in [issue.title.as_str(), crate::lang::tr(crate::issues_ui::status_words(issue.status)), crate::lang::tr(priority_words(issue.priority)), ""] {
                                        // SAM keeps no resolution date for an issue (the last cell stays empty).
                                        let response = fill.cell(ui, on_row, cell);
                                        let response = if cell.is_empty() { response.accessible_name(trs(format!("Resolution Date of {} (blank)", issue.id))) } else { response };
                                        if response.clicked() {
                                            picked_issue = Some(issue.id.clone());
                                        }
                                    }
                                    ui.end_row();
                                }
                            }).as_grid(ui, "Threshold Issues");
                        });
                        crate::kit::row(ui, |ui| {
                            go_to = ui.add_enabled(picked_issue.is_some(), crate::kit::cmd("Go To")).clicked();
                            delete_issue = ui.add_enabled(on && picked_issue.is_some(), crate::kit::cmd("Delete")).clicked();
                        });
                    });
                });
            }
        });
        self.docked.threshold_tab = tab;
        self.docked.threshold_issue = picked_issue.clone();
        // Go To: the issue chosen in the Project Issues view, as goes to it.
        if go_to && let Some(id) = picked_issue.clone() {
            self.docked.issue = Some(id);
            self.docked.issue_tab = 0;
            self.open_docked(crate::app::View::Issues);
            return;
        }
        if delete_issue {
            self.docked.deleting_threshold_issue = picked_issue.clone();
        }
        self.threshold_issue_delete_question(ui.ctx());
        if let Some(name) = open_tracking {
            let mut draft = Box::<crate::tracking_ui::Draft>::default();
            if let Some(session) = &self.session { draft.load(session, &name); }
            self.open_dialog(crate::dialogs::Dialog::Tracking { draft });
            return;
        }
        if let Some(node) = manager_pick {
            self.set_responsible_manager(&subject, &node);
        }
        if committed && draft.changed() {
            let shared = self.lan.active();
            let result = draft.command(self.session.as_ref().expect("open").document()).and_then(|command| self.apply(command));
            self.threshold_notice = result.as_ref().err().cloned();
            self.report(result.map(|()| staged(shared).to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::{project_issues::IssuePriority, thresholds::Detail};

    #[test]
    fn reference_columns_show_each_threshold_field_in_order() {
        let t = Threshold {
            id: "T1".into(), parameter: Parameter::TotalFloatHours.name().into(), lower: Some("0".into()), upper: None,
            detail: Detail::Activity, wbs_id: "ROOT".into(), status: Status::Disabled, priority: IssuePriority::High,
            owner_resource_id: None, window: None, tracking_layout: None, responsible_user: None,
        };
        assert_eq!(threshold_cells(&t), [Parameter::TotalFloatHours.label(), "ROOT", "Disabled", "High"]);
    }
}
