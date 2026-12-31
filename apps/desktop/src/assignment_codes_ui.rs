//! Enterprise > Assignment Codes (STRUCTURE-019): the global assignment code types and values, the values held by
//! each local resource assignment, and the filter and grouping the standard Resource Assignments window offers on them.
//! Standalone only: a shared project's codes go through the codes route (the shared desktop route is separate).
//! Every edit is one reviewed codes command (`Command::EditStructureCodes`), staged in the working copy; Commit
//! saves and Undo/Redo restores it.
use crate::lang::{told, tr, word};
use crate::grid_role::CellWidth;
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::{Command, structure_codes::Change};
use sam_domain::{
    activity_codes::CodeValue,
    assignment_codes,
    structure_codes::{Codes, Subject},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Types,
    Assign,
    View,
}

#[derive(Debug, Default)]
pub struct Manager {
    tab: Tab,
    type_id: String,
    type_name: String,
    type_length: String,
    value_type: String,
    value_id: String,
    value_name: String,
    value_description: String,
    value_parent: String,
    assignment: String,
    pick: std::collections::BTreeMap<String, String>,
    view_code: String,
    view_value: String,
    view_children: bool,
    view_group: bool,
    discard: bool,
    /// The reference's code window over the assignment code types (r18, code_window.rs).
    codes: crate::code_window::State,
}
impl Manager {
    /// The window on its Assign tab for one assignment (`assignment_codes::key`), as the Resource Assignments window's
    /// Codes tab opens it.
    pub fn assign(assignment: String) -> Self {
        Self { tab: Tab::Assign, assignment, ..Self::default() }
    }
    /// Typed text in the new code type or new value form that no command has taken yet.
    pub fn changed(&self) -> bool {
        [&self.type_id, &self.type_name, &self.value_id, &self.value_name, &self.value_description]
.iter()
.any(|text| !text.trim().is_empty())
    }
    pub fn request_close(&mut self) -> bool {
        if self.changed() {
            self.discard = true;
            false
        } else {
            true
        }
    }
    fn clear_type_form(&mut self) {
        self.type_id.clear();
        self.type_name.clear();
        self.type_length.clear();
    }
    fn clear_value_form(&mut self) {
        self.value_id.clear();
        self.value_name.clear();
        self.value_description.clear();
        self.value_parent.clear();
    }
}

/// A drop-down; `caption` is its accessible name (every control carries one).
fn choose(ui: &mut egui::Ui, caption: &str, salt: &str, label: &str, current: &mut String, options: &[(String, String)], width: f32) {
    let shown = options.iter().find(|(id, _)| id == current).map_or_else(|| label.to_owned(), |(_, text)| text.clone());
    egui::ComboBox::from_id_salt(salt).selected_text(word(shown)).width(width).show_ui(ui, |ui| {
        for (id, text) in options {
            ui.selectable_value(current, id.clone(), told(text));
        }
    }).response.accessible_name(told(caption));
}

impl App {
    pub(crate) fn assignment_codes_draft_changed(&self) -> bool {
        matches!(&self.dialog, Some(crate::dialogs::Dialog::AssignmentCodes { manager }) if manager.changed())
    }
    pub fn assignment_codes_body(&mut self, ui: &mut egui::Ui, m: &mut Manager) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Assignment Codes");
        let Some(s) = &self.session else { return (true, None) };
        let doc = s.document().clone();
        let codes = match Codes::read(&doc) {
            Ok(codes) => codes,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return (crate::list_dialog::close_button(ui), None);
            }
        };
        let types: Vec<_> = codes.types.iter().filter(|t| t.subject == Subject::Assignment).cloned().collect();
        let type_options: Vec<(String, String)> = types.iter().map(|t| (t.id.clone(), format!("{} | {}", t.id, t.name))).collect();
        let rows = assignment_codes::view(&doc, &codes);
        let mut changes: Vec<Change> = vec![];
        let mut close = false;
        // r18: the code types and values in the reference's code window (code_window.rs), as Project, Resource and Role
        // Codes: the code type drop-down and Modify..., the value grid under its Display bar, the command column. SAM's
        // Assign Codes... and Filter and Group... sit in its Display menu and open their pages, with a way back.
        if m.tab == Tab::Types {
            const EXTRAS: [&str; 2] = ["Assign Codes...", "Filter and Group..."];
            let shown = crate::code_window::show(ui, &mut m.codes, Subject::Assignment, &types, &EXTRAS, "dlg-dictionaries");
            match shown.extra {
                Some(0) => m.tab = Tab::Assign,
                Some(1) => m.tab = Tab::View,
                _ => {}
            }
            let subject = Subject::Assignment;
            for edit in shown.edits {
                use crate::code_window::Edit;
                match edit {
                    Edit::SaveValue { code_id, value, replace } => changes.push(Change::SaveCodeValue { subject, code_id, value, replace }),
                    Edit::RemoveValue { code_id, id } => {
                        // As the reference: a value goes with the assignments that hold it.
                        for a in codes.assignments.iter().filter(|a| a.subject == subject && a.code_id == code_id && a.value_id == id) {
                            changes.push(Change::ClearCode { subject, subject_id: a.subject_id.clone(), code_id: code_id.clone() });
                        }
                        changes.push(Change::RemoveCodeValue { subject, code_id, id });
                    }
                    Edit::MoveValue { code_id, id, direction } => changes.push(Change::MoveCodeValue { subject, code_id, id, direction }),
                    Edit::SetParent { code_id, id, parent_id } => changes.push(Change::SetCodeValueParent { subject, code_id, id, parent_id }),
                    Edit::SaveType { id, name, max_length, secure, replace } => {
                        changes.push(Change::SaveCodeType { subject, id, name, max_length, replace, secure: Some(secure) });
                    }
                    Edit::RemoveType { id } => changes.push(Change::RemoveCodeType { subject, id }),
                    Edit::MoveType { id, direction } => changes.push(Change::MoveCodeType { subject, id, direction }),
                }
            }
            if let Some(e) = shown.error {
                return (false, Some(Err(e)));
            }
            close = shown.close && m.request_close();
        } else if ui.add(crate::kit::cmd("Back")).on_hover_text(tr("Back to the assignment code types and values")).clicked() {
            m.tab = Tab::Types;
        }
        match m.tab {
            // The code window above draws the code types and values.
            Tab::Types => {}
            Tab::Assign => {
                if rows.is_empty() {
                    ui.label(tr("This project has no resource assignments. Assign resources in Activities > Resources first."));
                }
                let options: Vec<(String, String)> = rows.iter().map(|r| (assignment_codes::key(&r.activity_id, &r.resource_id), format!("{} / {}", r.activity_id, r.resource_id))).collect();
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Assignment"));
                    choose(ui, "Assignment", "asg-pick", "Select an assignment", &mut m.assignment, &options, 320.);
                });
                if let Some(row) = rows.iter().find(|r| assignment_codes::key(&r.activity_id, &r.resource_id) == m.assignment) {
                    for t in &types {
                        let held = row.values.iter().find(|(code, _)| code == &t.id).map(|(_, value)| value.clone());
                        let pick = m.pick.entry(t.id.clone()).or_default();
                        if pick.is_empty() {
                            if let Some(held) = &held {
                                pick.clone_from(held);
                            }
                        }
                        crate::kit::row(ui, |ui| {
                            ui.label(format!("{} | {}", t.id, t.name));
                            let values: Vec<(String, String)> = t.values.iter().map(|v| (v.id.clone(), format!("{} | {}", v.id, v.name))).collect();
                            choose(ui, &format!("Value for {}", t.name), &format!("asg-pick-{}", t.id), "Select a value", pick, &values, 240.);
                            let ready = !pick.is_empty() && held.as_deref() != Some(pick.as_str());
                            if ui.add_enabled(ready, egui::Button::new(if held.is_some() { tr("Replace") } else { tr("Assign") })).clicked() {
                                changes.push(Change::AssignCode {
                                    subject: Subject::Assignment,
                                    subject_id: m.assignment.clone(),
                                    code_id: t.id.clone(),
                                    value_id: pick.clone(),
                                    replace: held.is_some(),
                                });
                            }
                            if ui.add_enabled(held.is_some(), crate::kit::cmd("Clear")).clicked() {
                                changes.push(Change::ClearCode { subject: Subject::Assignment, subject_id: m.assignment.clone(), code_id: t.id.clone() });
                                pick.clear();
                            }
                        });
                    }
                }
            }
            Tab::View => {
                ui.label(tr("Choose a code type to list the assignments that hold one of its values, narrow them to one value, or group them by value."));
                if types.is_empty() {
                    crate::list_dialog::empty_note(ui, "No assignment code types yet. Add one on the Code types and values tab.");
                }
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Code type"));
                    let before = m.view_code.clone();
                    choose(ui, "Code type", "asg-view-code", "Select a code type", &mut m.view_code, &type_options, 260.);
                    if before != m.view_code {
                        m.view_value.clear();
                    }
                });
                if let Some(t) = types.iter().find(|t| t.id == m.view_code) {
                    let values: Vec<(String, String)> = std::iter::once((String::new(), "(any value)".to_owned())).chain(t.values.iter().map(|v| (v.id.clone(), format!("{} | {}", v.id, v.name)))).collect();
                    crate::kit::row(ui, |ui| {
                        ui.label(tr("Filter on value"));
                        choose(ui, "Value", "asg-view-value", "(any value)", &mut m.view_value, &values, 260.);
                        ui.checkbox(&mut m.view_children, tr("Include child values"));
                        ui.checkbox(&mut m.view_group, tr("Group by this code"));
                    });
                    let shown: Vec<&assignment_codes::Row> = if m.view_value.is_empty() {
                        rows.iter().collect()
                    } else {
                        assignment_codes::filter(&rows, &codes, &m.view_code, &m.view_value, m.view_children)
                    };
                    let name_of = |id: &str| t.values.iter().find(|v| v.id == id).map_or(id.to_owned(), |v| v.name.clone());
                    egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                        let line = |ui: &mut egui::Ui, row: &assignment_codes::Row| {
                            let value = row.values.iter().find(|(code, _)| code == &m.view_code).map_or("(none)".to_owned(), |(_, v)| name_of(v));
                            ui.label(format!("{} / {}   {}", row.activity_id, row.resource_id, value));
                        };
                        if m.view_group {
                            let owned: Vec<assignment_codes::Row> = shown.iter().map(|r| (*r).clone()).collect();
                            for (value, group) in assignment_codes::group(&owned, &codes, &m.view_code) {
                                crate::theme::strong(ui, format!("{} ({})", value.as_deref().map_or("(no value)".to_owned(), name_of), group.len()));
                                for row in group {
                                    line(ui, row);
                                }
                            }
                        } else {
                            for row in &shown {
                                line(ui, row);
                            }
                        }
                        if shown.is_empty() {
                            ui.label(tr("No assignment matches."));
                        }
                    });
                }
            }
        }
        if m.tab != Tab::Types {
            crate::kit::rule(ui);
        }
        if m.discard {
            ui.colored_label(COPPER_TEXT, tr("Discard the unsaved entry?"));
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Discard entry")).clicked() {
                    m.clear_type_form();
                    m.clear_value_form();
                    m.discard = false;
                    close = true;
                }
                if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                    m.discard = false;
                }
            });
        } else if m.tab != Tab::Types && crate::list_dialog::close_button(ui) {
            close = m.request_close();
        }
        if changes.is_empty() {
            return (close, None);
        }
        let adds_type = changes.iter().any(|c| matches!(c, Change::SaveCodeType { .. }));
        let adds_value = changes.iter().any(|c| matches!(c, Change::SaveCodeValue { .. }));
        let result = self.apply(Command::EditStructureCodes { changes }).map(|()| "Assignment codes changed. Commit saves it; Undo and Redo are available.".to_owned());
        if result.is_ok() {
            if adds_type {
                m.clear_type_form();
            }
            if adds_value {
                m.clear_value_form();
            }
        }
        (close, Some(result))
    }
}

fn depth_of(code: &sam_domain::structure_codes::CodeType, id: &str) -> usize {
    let mut depth = 0;
    let mut cursor = code.values.iter().find(|v| v.id == id).and_then(|v| v.parent_id.as_deref());
    while let Some(parent) = cursor {
        depth += 1;
        if depth > code.values.len() {
            break;
        }
        cursor = code.values.iter().find(|v| v.id == parent).and_then(|v| v.parent_id.as_deref());
    }
    depth
}
