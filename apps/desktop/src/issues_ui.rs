//! Project > Issues, as the 25.12 release's Project Issues window: a
//! docked view with the standard columns (Issue, WBS, Status, Priority, Activity ID, Activity Name), Edit > Add and Delete acting
//! on its rows, and the standard details tabs at the bottom (General, Details, Notes, User Defined Fields) edited in place. Each
//! field commits through the issue register's own command (`Command::SaveIssue`, checked against the record as it was
//! read; the Responsible Manager through the project record's Responsible Managers): a local project stages it until
//! Commit; a shared project sends it for review first. gapsF2b (capplan C04 c04-issues-details / -notes / -udf): Details
//! is the standard threshold box (Threshold Parameter, Lower and Upper Threshold, Actual Value) over the Applies to WBS /
//! Resource / Activity box, Notes is the standard Issue Notes memo with Modify, Print and Copy, and User Defined Fields the standard grid.
use crate::lang::{told, tr};
use crate::{app::App, issue_draft::IssueDraft};
use crate::docked_views::{ISSUE_TABS, above, commit_memo, date_shown, next_id, pick, record_table, tab_strip};
use crate::compat_fields::{self, Choice};
use eframe::egui;
use sam_domain::{
    project_issues::{self, IssuePriority, IssueStatus, ProjectIssue},
    thresholds::{self as th, Record},
    workspace::ProjectDocument,
};

/// The standard Project Issues columns in the standard order.
pub(crate) const ISSUE_COLUMNS: [&str; 6] = ["Issue", "WBS", "Status", "Priority", "Activity ID", "Activity Name"];

const STATUSES: [Choice; 3] = [
    Choice { key: "Open", label: "Open" },
    Choice { key: "On Hold", label: "On Hold" },
    Choice { key: "Closed", label: "Closed" },
];

/// The standard priorities SAM keeps (the standard behaviour also has Top and Lowest), in the standard order.
pub(crate) const PRIORITIES: [Choice; 3] = [
    Choice { key: "High", label: "High" },
    Choice { key: "Normal", label: "Normal" },
    Choice { key: "Low", label: "Low" },
];

pub(crate) fn status_words(status: IssueStatus) -> &'static str {
    match status {
        IssueStatus::Open => "Open",
        IssueStatus::OnHold => "On Hold",
        IssueStatus::Closed => "Closed",
    }
}

fn status_of(words: &str) -> Option<IssueStatus> {
    [IssueStatus::Open, IssueStatus::OnHold, IssueStatus::Closed].into_iter().find(|s| status_words(*s) == words)
}

pub(crate) fn priority_words(priority: IssuePriority) -> &'static str {
    match priority {
        IssuePriority::Low => "Low",
        IssuePriority::Normal => "Normal",
        IssuePriority::High => "High",
    }
}

pub(crate) fn priority_of(words: &str) -> Option<IssuePriority> {
    [IssuePriority::High, IssuePriority::Normal, IssuePriority::Low].into_iter().find(|p| priority_words(*p) == words)
}

fn issue_cells(doc: &ProjectDocument, i: &ProjectIssue) -> Vec<String> {
    let activity = i.activity_ids.first().cloned().unwrap_or_default();
    vec![
        i.title.clone(),
        i.tracking.wbs_id.clone().unwrap_or_default(),
        status_words(i.status).to_owned(),
        priority_words(i.priority).to_owned(),
        activity.clone(),
        doc.activity_names.get(&activity).cloned().unwrap_or_default(),
    ]
}

fn blank_issue() -> ProjectIssue {
    ProjectIssue {
        id: String::new(), title: String::new(), description: String::new(), status: IssueStatus::Open, owner_resource_id: None,
        priority: Default::default(), activity_ids: vec![], identified_by: None, date_identified: None, tracking: Default::default(),
    }
}

/// What a generated issue records about its threshold (the threshold records of the project), by issue ID: the
/// threshold's lower and upper bounds when the check ran, and the value it found (the standard Lower Threshold, Upper Threshold
/// and Actual Value).
fn origins(doc: &ProjectDocument) -> std::collections::HashMap<String, [String; 3]> {
    let mut out = std::collections::HashMap::new();
    if let Ok(records) = th::edit_document(doc) {
        for record in &records {
            let Record::Generated(g) = record else { continue };
            out.insert(g.issue_id.clone(), [g.lower.clone().unwrap_or_default(), g.upper.clone().unwrap_or_default(), crate::thresholds_ui::generated_value(g)]);
        }
    }
    out
}

fn staged(shared: bool) -> &'static str {
    if shared { "Issue change sent for review." } else { "Issue changed. Commit to save." }
}

impl App {
    /// The issues table in the main window (docked_views.rs); `print` writes it as Print Preview's page.
    pub(crate) fn show_issues(&mut self, ui: &mut egui::Ui, print: bool) {
        if !self.issues_open { return; }
        let Some(session) = &self.session else { self.issues_open = false; return; };
        let doc = session.document();
        let records = project_issues::edit_document(doc);
        let rows: Vec<(String, Vec<String>)> = records.as_ref().map(|r| r.iter().map(|i| (i.id.clone(), issue_cells(doc, i))).collect()).unwrap_or_default();
        if let Err(error) = &records {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        // A reviewed Add is chosen before Confirm writes it: keep the choice while its row is not in the table yet.
        if self.docked.issue_pending.as_ref().is_some_and(|p| rows.iter().any(|(id, _)| id == p)) {
            self.docked.issue_pending = None;
        }
        if !matches!(self.dialog, Some(crate::dialogs::Dialog::Review { .. })) && self.docked.issue.as_ref().is_some_and(|c| self.docked.issue_pending.as_ref() != Some(c) && !rows.iter().any(|(id, _)| id == c)) {
            self.docked.issue = None;
        }
        record_table(ui, "Project Issues", &ISSUE_COLUMNS, &rows, &mut self.docked.issue);
        if print {
            let table: Vec<Vec<String>> = rows.into_iter().map(|(_, cells)| cells).collect();
            let html = crate::compat_dictionary::print_html("Project Issues", &ISSUE_COLUMNS, &table);
            let result = crate::compat_dictionary::write_print(&self.workspace_path, "project-issues", &html);
            self.report(result);
        }
    }

    /// Edit > Add: a new issue row (the next free I<n>, "New Issue"), chosen, its General tab shown.
    pub(crate) fn add_issue(&mut self) {
        let Some(session) = &self.session else { return };
        let doc = session.document();
        let command = project_issues::edit_document(doc).and_then(|rows| {
            let mut draft = IssueDraft::new(None);
            draft.id = next_id("I", rows.iter().map(|r| r.id.as_str()));
            draft.title = "New Issue".into();
            draft.command(doc).map(|c| (draft.id, c))
        });
        let shared = self.lan.active();
        let result = command.and_then(|(id, c)| self.apply(c).map(|()| id));
        if let Ok(id) = &result {
            self.docked.issue = Some(id.clone());
            self.docked.issue_pending = Some(id.clone());
            self.docked.issue_tab = 0;
        }
        self.report(result.map(|_| staged(shared).to_owned()));
    }

    /// Edit > Delete answered Yes: the chosen issue's removal.
    pub(crate) fn delete_issue(&mut self) {
        let Some(session) = &self.session else { return };
        let doc = session.document();
        let Some(row) = self.docked.issue.as_ref().and_then(|id| project_issues::edit_document(doc).ok()?.into_iter().find(|r| &r.id == id)) else { return };
        let shared = self.lan.active();
        let result = IssueDraft::removal_command(&row, doc).and_then(|command| self.apply(command));
        if result.is_ok() {
            self.docked.issue = None;
        }
        self.report(result.map(|()| (if shared { "Issue removal sent for review." } else { "Issue removed. Commit to save." }).into()));
    }

    /// The chosen issue's details at the bottom of the main window: The standard four tabs, each field committed in place. With
    /// no issue chosen the tabs show the standard fields empty and greyed.
    pub(crate) fn issue_details(&mut self, ui: &mut egui::Ui) {
        let Some(session) = self.session.as_ref() else { return };
        let doc = session.document();
        let records = project_issues::edit_document(doc);
        let chosen = self.docked.issue.as_ref().and_then(|id| records.as_ref().ok()?.iter().find(|r| &r.id == id).cloned());
        let on = chosen.is_some() && (self.can_edit_project());
        let shown = chosen.clone().unwrap_or_else(blank_issue);
        let mut draft = IssueDraft::new(chosen.clone());
        let subject = format!("issue:{}", shown.id);
        let manager = if chosen.is_some() { self.manager_shown(doc, &subject) } else { String::new() };
        let resources: Vec<(String, String)> = doc.resource_directory.iter().map(|r| (r.id.clone(), format!("{} - {}", r.id, r.name))).collect();
        let activities: Vec<(String, String)> = doc.input.activities.iter().map(|a| (a.id.clone(), doc.activity_names.get(&a.id).cloned().unwrap_or_default())).collect();
        let wbs: Vec<(String, String)> = doc.input.wbs.iter().map(|w| (w.id.clone(), format!("{} - {}", w.id, doc.wbs_names.get(&w.id).cloned().unwrap_or_default()))).collect();
        let layouts = session.tracking_layout_names();
        let origin = origins(doc).remove(&shown.id);
        let shared_target = self.lan.discussion_target().is_some();
        let mut tab = self.docked.issue_tab;
        let mut committed = false;
        let mut manager_pick: Option<String> = None;
        let (mut history, mut notify) = (false, false);
        tab_strip(ui, &ISSUE_TABS, &mut tab);
        if tab == 3 {
            // The standard User Defined Fields grid for the issue (the shared subject tab: Subject::Issue).
            self.docked.issue_tab = tab;
            self.subject_udf_tab(ui, sam_domain::subject_udf::Subject::Issue, &shown.id);
            return;
        }
        egui::ScrollArea::both().id_salt("issue-details").auto_shrink([false, false]).show(ui, |ui| match tab {
            0 => {
                ui.horizontal_top(|ui| {
                    crate::theme::group_box(ui, |ui| {
                        ui.set_width(560.);
                        above(ui, "Issue Name", |ui| {
                            if let Some(title) = compat_fields::commit_field(ui, ("issue-name", &shown.id), &shown.title, "Issue Name", 540., on) {
                                draft.title = title.trim().to_owned();
                                committed = true;
                            }
                        });
                        ui.add_space(crate::layout::SP_SM);
                        ui.horizontal(|ui| {
                            above(ui, "Responsible Manager", |ui| {
                                manager_pick = pick(ui, &manager, "Responsible Manager", 230., on, || self.obs_choices());
                            });
                            above(ui, "Date Identified", |ui| {
                                if let Some(d) = compat_fields::commit_date(ui, ("issue-identified", &shown.id), shown.date_identified.as_deref().unwrap_or(""), "Date Identified", crate::date_picker::Kind::Date, on, None) {
                                    draft.date_identified = d.get(..10).unwrap_or(&d).to_owned();
                                    committed = true;
                                }
                            });
                        });
                        ui.add_space(crate::layout::SP_SM);
                        ui.horizontal(|ui| {
                            above(ui, "Tracking Layout", |ui| {
                                let current = shown.tracking.tracking_layout.clone().unwrap_or_default();
                                if let Some(l) = pick(ui, &current, "Tracking Layout", 230., on, || std::iter::once((String::new(), String::new())).chain(layouts.iter().map(|l| (l.clone(), l.clone()))).collect()) {
                                    draft.tracking_layout = l;
                                    committed = true;
                                }
                            });
                            above(ui, "Identified By", |ui| {
                                let by = shown.identified_by.clone().unwrap_or_default();
                                if let Some(text) = compat_fields::commit_field(ui, ("issue-identified-by", &shown.id), &by, "Identified By", 250., on) {
                                    draft.identified_by = text.trim().to_owned();
                                    committed = true;
                                }
                            });
                        });
                    });
                    crate::theme::group_box(ui, |ui| {
                        ui.set_width(250.);
                        above(ui, "Status", |ui| {
                            if let Some(s) = compat_fields::commit_choice(ui, ("issue-status", &shown.id), status_words(shown.status), &STATUSES, "Status", 230., on).as_deref().and_then(status_of) {
                                draft.status = s;
                                committed = true;
                            }
                        });
                        ui.add_space(crate::layout::SP_SM);
                        above(ui, "Priority", |ui| {
                            if let Some(p) = compat_fields::commit_choice(ui, ("issue-priority", &shown.id), priority_words(shown.priority), &PRIORITIES, "Priority", 230., on).as_deref().and_then(priority_of) {
                                draft.priority = p;
                                committed = true;
                            }
                        });
                        ui.add_space(crate::layout::SP_SM);
                        // SAM keeps no resolution date for an issue.
                        above(ui, "Resolution Date", |ui| compat_fields::shown_field(ui, "", "Resolution Date", 230.));
                    });
                });
            }
            1 => {
                // The standard Details tab (capplan C04 c04-issues-details): the threshold box, then the Applies to box.
                crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        above(ui, "Threshold Parameter", |ui| {
                            let current = shown.tracking.threshold_parameter.as_deref().and_then(|p| th::Parameter::parse(p).ok()).map(|p| p.label().to_owned()).unwrap_or_default();
                            if let Some(p) = pick(ui, &current, "Threshold Parameter", 250., on, || {
                                std::iter::once((String::new(), String::new()))
.chain(crate::threshold_draft::PARAMETERS.iter().map(|p| (p.name().to_owned(), crate::threshold_draft::parameter_words(*p))))
.collect()
                            }) {
                                draft.threshold_parameter = p;
                                committed = true;
                            }
                        });
                        // A generated issue shows the threshold record's bounds and the value its check found (read-only);
                        // otherwise the three boxes are the planner's own, committed in place (c04-issues-details-filled).
                        let tr = &shown.tracking;
                        let boxes = [
                            ("Lower Threshold", "issue-lower", 0, tr.lower_value.clone().unwrap_or_default()),
                            ("Upper Threshold", "issue-upper", 1, tr.upper_value.clone().unwrap_or_default()),
                            ("Actual Value", "issue-actual", 2, tr.actual_value.clone().unwrap_or_default()),
                        ];
                        for (name, salt, i, stored) in boxes {
                            above(ui, name, |ui| {
                                if let Some(o) = &origin {
                                    compat_fields::shown_field(ui, &o[i], name, 150.);
                                } else if let Some(text) = compat_fields::commit_field(ui, (salt, &shown.id), &stored, name, 150., on) {
                                    match i { 0 => draft.lower_value = text, 1 => draft.upper_value = text, _ => draft.actual_value = text }
                                    committed = true;
                                }
                            });
                        }
                    });
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        above(ui, "Applies to WBS", |ui| {
                            let current = shown.tracking.wbs_id.clone().unwrap_or_default();
                            if let Some(w) = pick(ui, &current, "Applies to WBS", 420., on, || std::iter::once((String::new(), String::new())).chain(wbs.iter().cloned()).collect()) {
                                draft.wbs_id = w;
                                committed = true;
                            }
                        });
                        above(ui, "Applies to Resource", |ui| {
                            let current = shown.tracking.resource_id.clone().unwrap_or_default();
                            if let Some(r) = pick(ui, &current, "Applies to Resource", 330., on, || std::iter::once((String::new(), String::new())).chain(resources.iter().cloned()).collect()) {
                                draft.resource_id = r;
                                committed = true;
                            }
                        });
                    });
                    ui.horizontal_top(|ui| {
                        // names one activity; SAM keeps any further links behind the first.
                        let first = shown.activity_ids.first().cloned().unwrap_or_default();
                        above(ui, "Activity ID", |ui| compat_fields::shown_field(ui, &first, "Activity ID", 180.));
                        above(ui, "Applies to Activity", |ui| {
                            let name = activities.iter().find(|(a, _)| *a == first).map(|(_, n)| n.clone()).unwrap_or_default();
                            if let Some(a) = pick(ui, &name, "Applies to Activity", 570., on, || {
                                std::iter::once((String::new(), String::new())).chain(activities.iter().map(|(id, n)| (id.clone(), format!("{id} - {n}")))).collect()
                            }) {
                                let rest: Vec<String> = draft.activity_ids.iter().skip(1).filter(|x| **x != a).cloned().collect();
                                draft.activity_ids = if a.is_empty() { rest } else { std::iter::once(a).chain(rest).collect() };
                                committed = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        // SAM's own: the resource that owns the issue, and Notify (a shared project's E-Mail settings).
                        above(ui, "Issue Owner", |ui| {
                            let current = shown.owner_resource_id.clone().unwrap_or_default();
                            if let Some(r) = pick(ui, &current, "Issue Owner", 250., on, || std::iter::once((String::new(), String::new())).chain(resources.iter().cloned()).collect()) {
                                draft.owner_resource_id = r;
                                committed = true;
                            }
                        });
                        notify = ui.add_enabled(on && shared_target, crate::kit::cmd("Notify...")).clicked();
                    });
                });
            }
            2 => {
                // The standard Issue Notes memo with Modify, Print and Copy (capplan C04 c04-issues-notes); PROJISSU issue_notes.
                crate::theme::strong(ui, tr("Issue Notes"));
                if let Some(text) = commit_memo(ui, ("issue-notes", &shown.id), &shown.description, "Issue Notes", on) {
                    draft.description = text;
                    committed = true;
                }
                ui.horizontal(|ui| {
                    // SAM edits the notes in place above, so the standard Modify (its notes editor) has nothing to open.
                    ui.add_enabled(false, crate::kit::cmd("Modify")).on_disabled_hover_text(tr("Type in the Issue Notes box; SAM saves the notes when you leave it"));
                    ui.add_enabled(false, crate::kit::cmd("Print")).on_disabled_hover_text(tr("Printing a single note is not available in SAM; use Copy"));
                    if ui.add_enabled(!shown.description.is_empty(), crate::kit::cmd("Copy")).clicked() {
                        ui.ctx().copy_text(shown.description.clone());
                    }
                });
                // SAM's own: the issue's dated tracking history (who added what, and when).
                ui.collapsing(tr("Tracking history"), |ui| {
                    crate::layout::table_grid("issue-notes-grid").striped(true).num_columns(3).show(ui, |ui| {
                        for head in ["Date", "User", "Note"] {
                            crate::theme::strong(ui, head);
                        }
                        ui.end_row();
                        for note in &shown.tracking.history {
                            ui.label(crate::rate_display::moment(&note.at));
                            ui.label(&note.by);
                            ui.label(told(&note.text));
                            ui.end_row();
                        }
                    });
                    history = ui.add_enabled(on, crate::kit::cmd("Add...")).clicked();
                });
            }
            _ => {}
        });
        self.docked.issue_tab = tab;
        if let Some(node) = manager_pick {
            self.set_responsible_manager(&subject, &node);
        }
        if history && let Some(row) = chosen.clone() {
            self.open_issue_history(row);
        }
        if notify && let Some(row) = chosen.clone() {
            let drafted = self.session.as_ref().map(|s| sam_commands::issue_notify_draft(s.document(), &row.id));
            match (self.lan.discussion_target(), drafted) {
                (Some((client, project, _)), Some(Ok((subject, body)))) => {
                    self.issue_notify = Some(crate::issue_notify_ui::IssueNotify::new(client, project, row.id.clone(), row.title.clone(), subject, body));
                }
                (_, Some(Err(error))) => self.report(Err(error.to_string())),
                _ => {}
            }
        }
        if committed && draft.changed() {
            let shared = self.lan.active();
            let result = draft.command(self.session.as_ref().expect("open").document()).and_then(|command| self.apply(command));
            self.report(result.map(|()| staged(shared).to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_columns_show_each_issue_field_in_order() {
        let mut doc = sam_commands::new_document("COLS", "Columns", "2156-01-01 08:00").unwrap();
        doc.activity_names.insert("A1".into(), "Pour slab".into());
        let mut i = blank_issue();
        i.title = "Access".into();
        i.status = IssueStatus::OnHold;
        i.priority = IssuePriority::High;
        i.activity_ids = vec!["A1".into()];
        i.tracking.wbs_id = Some("W1".into());
        assert_eq!(issue_cells(&doc, &i), ["Access", "W1", "On Hold", "High", "A1", "Pour slab"]);
        assert_eq!((status_of("On Hold"), priority_of("Low")), (Some(IssueStatus::OnHold), Some(IssuePriority::Low)));
    }
}
