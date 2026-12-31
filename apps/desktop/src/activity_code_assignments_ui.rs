use crate::lang::{told, tr, trs};
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::{Command, Session};
use sam_domain::workspace::ProjectDocument;

#[derive(Debug)]
pub struct Draft {
    document: ProjectDocument,
    state: serde_json::Value,
    revision: i64,
    pub activity_id: String,
    pub code_id: String,
    pub value_id: String,
    original: Option<String>,
    pub clear: bool,
    pub discard: bool,
}
impl Draft {
    pub fn new(s: &Session, activity_id: &str, code_id: &str, clear: bool) -> Result<Self, String> {
        let rows = sam_commands::activity_code_assignments(s.document())?;
        if !s
.document()
.input
.activities
.iter()
.any(|a| a.id == activity_id)
        {
            return Err("Select an existing activity".into());
        }
        let original = rows
.iter()
.find(|r| r.activity_id == activity_id && r.code_id == code_id)
.map(|r| r.value_id.clone());
        if !code_id.is_empty() && original.is_none() {
            return Err("Select an existing assignment".into());
        }
        Ok(Self {
            document: s.document().clone(),
            state: serde_json::to_value(s.state()).map_err(|e| e.to_string())?,
            revision: s.revision(),
            activity_id: activity_id.into(),
            code_id: code_id.into(),
            value_id: original.clone().unwrap_or_default(),
            original,
            clear,
            discard: false,
        })
    }
    pub fn changed(&self) -> bool {
        !self.clear
            && match &self.original {
                Some(old) => &self.value_id != old,
                None => !self.code_id.is_empty() || !self.value_id.is_empty(),
            }
    }
    pub fn request_close(&mut self) -> bool {
        if self.changed() {
            self.discard = true;
            false
        } else {
            true
        }
    }
    pub fn command(&self, s: &Session) -> Result<Command, String> {
        if s.revision() != self.revision
            || serde_json::to_value(s.state()).map_err(|e| e.to_string())? != self.state
        {
            return Err(
                "The project changed since this assignment opened. Cancel and open it again."
.into(),
);
        }
        if self.clear {
            Ok(Command::ClearActivityCode {
                activity_id: self.activity_id.clone(),
                code_id: self.code_id.clone(),
            })
        } else {
            Ok(Command::AssignActivityCode {
                activity_id: self.activity_id.clone(),
                code_id: self.code_id.clone(),
                value_id: self.value_id.clone(),
                replace: self.original.is_some(),
            })
        }
    }
}

impl App {
    pub(crate) fn code_assignment_draft_changed(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::ActivityCodeAssignment { draft }) if draft.changed())
    }
    pub(crate) fn require_code_assignment_draft_saved(&self) -> Result<(), String> {
        if self.code_assignment_draft_changed() {
            Err("Save or discard the code assignment you are editing first.".into())
        } else {
            Ok(())
        }
    }
    /// SAM's one-assignment form. The menus, toolbar and Codes tab open the standard Assign Activity Codes window instead
    ///; the shared walkthrough tests still drive this form.
    #[allow(dead_code)]
    pub(crate) fn open_code_assignment(&mut self, activity: &str, code: &str, clear: bool) {
        let result = self
.session
.as_ref()
.ok_or_else(|| "No open project".to_owned())
.and_then(|s| Draft::new(s, activity, code, clear));
        match result {
            Ok(draft) => self.open_dialog(Dialog::ActivityCodeAssignment {
                draft: Box::new(draft),
            }),
            Err(e) => self.report(Err(e)),
        }
    }
    pub fn code_assignment_details(
        &mut self,
        ui: &mut egui::Ui,
        doc: &ProjectDocument,
        activity: &str,
) {
        // The standard Codes tab shows only the table and its buttons.
        let rows = match sam_commands::activity_code_assignments(doc) {
            Ok(rows) => rows,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return;
            }
        };
        let codes = match sam_commands::activity_code_directory(doc) {
            Ok(rows) => rows,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return;
            }
        };
        // The standard Codes tab: a table of Activity Code, Code Value and Description, with Assign and Remove under it.
        // Assign adds a code, or changes the value of the picked row; Remove clears the picked row.
        let pick_key = egui::Id::new(("activity-code-pick", activity));
        let mut picked: Option<String> = ui.data(|d| d.get_temp::<String>(pick_key));
        if picked.as_ref().is_some_and(|id| !rows.iter().any(|r| r.activity_id == activity && &r.code_id == id)) {
            picked = None;
        }
        let show_descriptions = crate::rate_display::application().code_descriptions;
        crate::kit::tab_table(ui, ("activity-codes-table", activity), "Activity Codes", &["Activity Code", "Code Value", "Description"], 110., |ui| {
            for row in rows.iter().filter(|r| r.activity_id == activity) {
                let code = codes
.iter()
.find(|c| c.id == row.code_id)
.expect("validated code");
                let value = code
.values
.iter()
.find(|v| v.id == row.value_id)
.expect("validated value");
                if crate::file_grid::cell(ui, picked.as_ref() == Some(&code.id), format!("{} | {}", code.id, code.name)).clicked() {
                    picked = Some(code.id.clone());
                }
                // User Preferences > Application > Codes: the Code Value (the standard default) or the value's
                // description alone.
                ui.label(if show_descriptions && !value.name.is_empty() { "" } else { value.id.as_str() });
                ui.label(if value.description.is_empty() { value.name.as_str() } else { value.description.as_str() });
                ui.end_row();
            }
        });
        // An empty table is the standard "no codes assigned". Assign opens the standard Assign Activity Codes window for this activity
        //; Remove takes the picked row's value off at once (Undo restores).
        crate::kit::row(ui, |ui| {
            if ui.add(crate::kit::cmd("Assign")).clicked() {
                self.open_assign_activity_codes(vec![activity.to_owned()]);
            }
            if ui
.add_enabled(picked.is_some(), crate::kit::cmd("Remove"))
.clicked()
                && let Some(code) = &picked
            {
                let result = self
.apply(Command::ClearActivityCode { activity_id: activity.to_owned(), code_id: code.clone() })
.map(|()| format!("Code {code} removed from {activity}. Commit saves it; Undo and Redo are available."));
                self.report(result);
            }
        });
        match &picked {
            Some(id) => {
                ui.data_mut(|d| d.insert_temp(pick_key, id.clone()));
            }
            None => {
                ui.data_mut(|d| d.remove::<String>(pick_key));
            }
        }
    }
    pub fn code_assignment_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, if draft.clear {
            "Clear Activity Code"
        } else if draft.original.is_some() {
            "Replace Activity Code"
        } else {
            "Assign Activity Code"
        });
        ui.label(trs(format!(
            "Activity: {} | {}",
            draft.activity_id,
            draft
.document
.activity_names
.get(&draft.activity_id)
.map(String::as_str)
.unwrap_or("")
)));
        let Some(s) = &self.session else {
            return (false, Some(Err("No open project".into())));
        };
        let codes = match sam_commands::activity_code_directory(&draft.document) {
            Ok(rows) => rows,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return (crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() && draft.request_close(), None);
            }
        };
        let rows = sam_commands::activity_code_assignments(&draft.document)
.expect("validated draft assignments");
        let mut close = false;
        if draft.original.is_some() {
            let code = codes.iter().find(|c| c.id == draft.code_id);
            ui.label(trs(format!(
                "Activity Code: {} | {}",
                draft.code_id,
                code.map_or("Unavailable", |c| c.name.as_str())
)));
            let old = draft.original.as_deref().unwrap();
            let value = code.and_then(|c| c.values.iter().find(|v| v.id == old));
            ui.label(trs(format!(
                "Current value: {} | {}",
                old,
                value.map_or("Unavailable", |v| v.name.as_str())
)));
        } else {
            let label = ui.label(tr("Activity Code"));
            let previous = draft.code_id.clone();
            egui::ComboBox::from_id_salt("assignment-code")
.selected_text(codes.iter().find(|c| c.id == draft.code_id).map_or_else(
                    || "Select a code".into(),
                    |c| format!("{} | {}", c.id, c.name),
))
.width(390.)
.show_ui(ui, |ui| {
                    for code in &codes {
                        if !code.values.is_empty()
                            && !rows
.iter()
.any(|r| r.activity_id == draft.activity_id && r.code_id == code.id)
                        {
                            ui.selectable_value(
                                &mut draft.code_id,
                                code.id.clone(),
                                format!("{} | {}", code.id, code.name),
);
                        }
                    }
                })
.response
.labelled_by(label.id);
            if previous != draft.code_id {
                draft.value_id.clear();
            }
        }
        if !draft.clear {
            let code = codes.iter().find(|c| c.id == draft.code_id);
            let label = ui.label(tr("Code value"));
            egui::ComboBox::from_id_salt("assignment-value")
.selected_text(
                    code.and_then(|c| c.values.iter().find(|v| v.id == draft.value_id))
.map_or_else(
                            || "Select a value".into(),
                            |v| format!("{} | {}", v.id, v.name),
),
)
.width(390.)
.show_ui(ui, |ui| {
                    if let Some(code) = code {
                        for v in &code.values {
                            ui.selectable_value(
                                &mut draft.value_id,
                                v.id.clone(),
                                format!("{} | {}", v.id, v.name),
);
                        }
                    }
                })
.response
.labelled_by(label.id);
            if let Some(v) = code.and_then(|c| c.values.iter().find(|v| v.id == draft.value_id)) {
                ui.label(&v.description);
            }
        }
        crate::kit::rule(ui);
        if draft.discard {
            ui.colored_label(COPPER_TEXT, tr("Discard this unsaved code assignment?"));
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Discard assignment draft")).clicked() {
                    close = true;
                }
                if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                    draft.discard = false;
                }
            });
        } else {
            let mut apply = false;
            crate::kit::row(ui, |ui| {
                let label = if draft.clear {
                    "Confirm clear"
                } else if draft.original.is_some() {
                    "Replace assignment"
                } else {
                    "Assign value"
                };
                if ui
.add_enabled(
                        draft.clear || !draft.value_id.is_empty(),
                        crate::kit::cmd(label),
)
.clicked()
                {
                    apply = true;
                }
                if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                    close = draft.request_close();
                }
            });
            if apply {
                let result = draft.command(s).and_then(|c| self.apply(c)).map(|()| {
                    "Code assignment changed. Commit saves it; Undo and Redo are available.".into()
                });
                return (result.is_ok(), Some(result));
            }
        }
        (close, None)
    }
}
