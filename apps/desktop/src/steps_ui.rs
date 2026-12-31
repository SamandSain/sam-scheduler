use crate::lang::{told, tr};
use crate::app::App;
use crate::grid_role::GridRole;
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    activity_details::Record,
    activity_steps::{self, ActivityStep},
    workspace::ProjectDocument,
};

#[derive(Default)]
pub struct StepDraft {
    context: (String, String),
    id: String,
    name: String,
    completed: bool,
    /// The step's description as typed in the form's editor.
    description: String,
    editor: crate::rich_editor::EditorState,
    original: Option<ActivityStep>,
    /// A weighted step opened with Modify: its record when editing began.
    original_weighted: Option<Record>,
}

impl StepDraft {
    #[cfg(test)]
    pub(crate) fn unfinished_for_test() -> Self {
        Self { name: "unfinished".into(), ..Default::default() }
    }
    pub(crate) fn has_changes(&self) -> bool {
        match (&self.original, &self.original_weighted) {
            (Some(original), _) => {
                self.id != original.id || self.name != original.name || self.completed != original.completed
                    || self.description != original.description
            }
            (None, Some(Record::Step { name, completed, description, .. })) => {
                self.name != *name || self.completed != *completed || self.description != *description
            }
            _ => !self.id.is_empty() || !self.name.is_empty() || self.completed || !self.description.is_empty(),
        }
    }
    /// Whether the form edits a step opened with Modify (a plain or a weighted one).
    fn editing(&self) -> bool {
        self.original.is_some() || self.original_weighted.is_some()
    }
}

#[cfg(test)]
impl StepDraft {
    /// The description box's text (the rich editor's box carries no accessible name of its own).
    pub(crate) fn description_for_test(&self) -> &str {
        &self.description
    }
    pub(crate) fn type_description_for_test(&mut self, text: &str) {
        self.description = text.to_owned();
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.id.is_empty() && self.name.is_empty() && !self.completed && self.description.is_empty()
            && self.original.is_none() && self.original_weighted.is_none()
    }
}

#[cfg(test)]
mod draft_transition_tests {
    use super::*;
    use crate::app::Action;
    use sam_commands::Session;

    #[test]
    fn step_draft_prevents_misleading_status_and_sam_export() {
        let root = crate::test_dir::TestDir::new();
        let path = root.join("project.sam.json");
        let mut app = App::new(root.join("workspace.db"));
        let mut session = Session::new(sam_commands::new_document("P", "Project", "2151-01-01 08:00").unwrap()).unwrap();
        let mut store = sam_storage::Workspace::create(&root.join("saved.db")).unwrap();
        session.save(&mut store).unwrap();
        app.session = Some(session);
        assert_eq!(app.project_save_status(), "Saved");
        app.step_draft.name = "unfinished".into();
        assert_eq!(app.project_save_status(), "Unsaved entry");
        assert!(app.export_sam_project(&path).unwrap_err().contains("you are editing"));
        assert!(!path.exists());
        app.apply(Command::AddWbs { id: "W".into(), name: "Work".into(), parent: app.project_root() }).unwrap();
        assert_eq!(app.project_save_status(), "Unsaved changes • Unsaved entry");
        app.step_draft = StepDraft::default();
        assert_eq!(app.project_save_status(), "Unsaved changes");
        app.export_sam_project(&path).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn unfinished_step_draft_blocks_undo_and_redo_until_discarded() {
        let mut app = App::new(std::path::PathBuf::new());
        app.session = Some(Session::new(sam_commands::new_document("P", "Project", "2151-01-01 08:00").unwrap()).unwrap());
        app.apply(Command::AddWbs { id: "W".into(), name: "Work".into(), parent: app.project_root() }).unwrap();
        app.step_draft = StepDraft { context: ("P".into(), "A".into()), id: "S".into(), name: "unfinished".into(), ..Default::default() };
        let before = serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap();
        assert!(app.save().unwrap_err().contains("step you are editing"));
        assert_eq!(app.step_draft.name, "unfinished");
        app.undo_redo(false);
        assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), before);
        assert_eq!(app.step_draft.name, "unfinished");
        assert!(app.failure);
        app.step_draft = StepDraft::default();
        app.undo_redo(false);
        let undone = serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap();
        assert_ne!(undone, before);
        app.step_draft.name = "another draft".into();
        app.undo_redo(true);
        assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), undone);
        assert_eq!(app.step_draft.name, "another draft");
        app.step_draft = StepDraft::default();
        app.undo_redo(true);
        assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), before);
    }

    #[test]
    fn drafts_clear_across_matching_project_sessions() {
        let root = crate::test_dir::TestDir::new();
        let a = root.join("a.db");
        let b = root.join("b.db");
        for path in [&a, &b] {
            let mut store = sam_storage::Workspace::create(path).unwrap();
            let mut session = Session::new(sam_commands::new_document("SAME", "Same", "2151-01-01 08:00").unwrap()).unwrap();
            session.save(&mut store).unwrap();
        }
        let mut app = App::new(a);
        let ctx = egui::Context::default();
        let seed = |app: &mut App| {
            app.step_draft = StepDraft { context: ("SAME".into(), "A".into()), id: "S".into(), name: "stale".into(), completed: true, original: Some(ActivityStep { activity_id: "A".into(), id: "S".into(), name: "original".into(), completed: false, description: String::new() }), ..Default::default() };
        };
        let cleared = |app: &App| assert!(app.step_draft.is_empty());
        for action in [Action::Open("SAME".into()), Action::Refresh, Action::Recover("SAME".into(), 1), Action::Close, Action::Open("SAME".into()), Action::Workspace(b, false), Action::Open("SAME".into())] {
            seed(&mut app);
            assert!(app.perform(action.clone(), &ctx).is_err());
            assert_eq!(app.step_draft.name, "stale");
            app.step_draft = StepDraft::default();
            app.perform(action, &ctx).unwrap();
            cleared(&app);
        }
        app.apply(Command::AddWbs { id: "W".into(), name: "Work".into(), parent: app.project_root() }).unwrap();
        app.undo_redo(false);
        cleared(&app);
        app.undo_redo(true);
        cleared(&app);
        seed(&mut app);
        let imported = sam_commands::new_document("OTHER", "Other", "2151-01-01 08:00").unwrap();
        assert!(app.perform(Action::ImportDocument(Box::new(imported.clone())), &ctx).is_err());
        assert_eq!(app.step_draft.name, "stale");
        app.step_draft = StepDraft::default();
        app.perform(Action::ImportDocument(Box::new(imported)), &ctx).unwrap();
        cleared(&app);
    }

    #[test]
    fn hidden_draft_clears_on_selection_and_delete_recreate() {
        let mut app = App::new(std::path::PathBuf::new());
        app.session = Some(Session::new(sam_commands::new_document("P", "Project", "2151-01-01 08:00").unwrap()).unwrap());
        let add = |id: &str| serde_json::from_value::<Command>(serde_json::json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8})).unwrap();
        app.apply(add("A")).unwrap();
        app.apply(add("B")).unwrap();
        app.select_activity("A".into());
        app.detail = crate::menus::detail_index(crate::menus::Pane::Activities, crate::menus::Body::General); // Steps is hidden.
        let seed = |app: &mut App| app.step_draft = StepDraft { context: ("P".into(), "A".into()), id: "S".into(), name: "stale".into(), completed: true, ..Default::default() };
        seed(&mut app);
        assert!(!app.select_activity("B".into()));
        assert_eq!(app.selected, "A");
        assert_eq!(app.step_draft.name, "stale");
        app.step_draft = StepDraft::default();
        assert!(app.select_activity("B".into()));
        assert!(app.step_draft.is_empty());
        app.select_activity("A".into());
        seed(&mut app);
        assert!(app.apply(Command::DeleteActivity { id: "A".into() }).is_err());
        assert_eq!(app.step_draft.name, "stale");
        app.step_draft = StepDraft::default();
        app.apply(Command::DeleteActivity { id: "A".into() }).unwrap();
        app.apply(add("A")).unwrap();
        assert!(app.step_draft.is_empty());
    }
}

/// A weighted step of the selected activity as the tab lists it (templates and Assign Steps add them).
#[derive(Clone)]
struct Weighted {
    id: String,
    name: String,
    weight: u32,
    completed: bool,
    percent_complete: Option<String>,
    description: String,
}

impl Weighted {
    fn record(&self, activity_id: &str) -> Record {
        Record::Step {
            activity_id: activity_id.to_owned(),
            id: self.id.clone(),
            name: self.name.clone(),
            weight: self.weight,
            completed: self.completed,
            percent_complete: self.percent_complete.clone(),
            description: self.description.clone(),
        }
    }
}

impl App {
    pub fn steps_details(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity_id: &str) {
        let context = (doc.input.project.id.clone(), activity_id.to_owned());
        if self.step_draft.context != context {
            self.step_draft = StepDraft {
                context,
..Default::default()
            };
        }
        let rows = match activity_steps::edit_document(doc) {
            Ok(rows) => rows,
            Err(_) if crate::app::in_tryout() && doc.source_xer.is_some() => {
                // The browser try-out's sample comes from a file: its steps are kept as they were and not edited here.
                ui.label(tr("This project's steps come from the file it was imported from, so they cannot be changed in the browser. Install SAM free to edit steps; add steps to a project made with File > New."));
                return;
            }
            Err(error) => {
                ui.colored_label(crate::theme::CRITICAL, told(error));
                ui.label(tr("The original records are kept; editing is not available."));
                return;
            }
        };
        // The same guarded summary as the CLI refuses a step list it cannot read; the standard tab shows no count.
        if let Err(error) = activity_steps::summarize_document(doc) {
            ui.colored_label(crate::theme::CRITICAL, told(error));
            return;
        }
        let activity_rows: Vec<_> = rows.iter().filter(|row| row.activity_id == activity_id).collect();
        // The weighted steps (templates and Assign Steps add them) follow the plain ones, as XER export writes them.
        let weighted: Vec<Weighted> = sam_domain::activity_details::editable(doc)
.unwrap_or_default()
.into_iter()
.filter_map(|r| match r {
                Record::Step { activity_id: owner, id, name, weight, completed, percent_complete, description } if owner == activity_id => {
                    Some(Weighted { id, name, weight, completed, percent_complete, description })
                }
                _ => None,
            })
.collect();
        // The standard Steps tab: the Step Name / Completed grid with Add, Add from
        // Template, Delete, Move up and Move down beneath it, and beside it the selected step's description headed by
        // its name with Modify, Print and Copy. Modify
        // fills SAM's step form below with the step and its description, as the Notebook tab's Modify fills the note
        // form; Print writes the description as a page beside the workspace and Copy puts its text on the clipboard,
        // as the standard notes boxes do (html_notes.rs).
        let pick_key = egui::Id::new(("steps-selected", activity_id));
        let mut selected: Option<String> = ui.data(|d| d.get_temp::<String>(pick_key));
        if selected.as_ref().is_some_and(|id| !activity_rows.iter().any(|r| &r.id == id) && !weighted.iter().any(|w| &w.id == id)) { selected = None; }
        let selected_index = selected.as_ref().and_then(|id| activity_rows.iter().position(|r| &r.id == id));
        let selected_weighted = selected.as_ref().and_then(|id| weighted.iter().find(|w| &w.id == id)).cloned();
        let selected_name = selected_index.map(|i| activity_rows[i].name.clone()).or_else(|| selected_weighted.as_ref().map(|w| w.name.clone()));
        let selected_description = selected_index
.map(|i| activity_rows[i].description.clone())
.or_else(|| selected_weighted.as_ref().map(|w| w.description.clone()))
.unwrap_or_default();
        let (mut tb_add, mut tb_template, mut tb_delete, mut tb_up, mut tb_down) = (false, false, false, false, false);
        let mut note_act: Option<crate::html_notes::Act> = None;
        let mut toggled: Option<(String, bool, bool)> = None;
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(300.);
                crate::layout::table_grid(("steps-grid", activity_id)).striped(true).num_columns(2).show(ui, |ui| {
                    crate::theme::strong(ui, tr("Step Name"));
                    crate::theme::strong(ui, tr("Completed"));
                    ui.end_row();
                    for row in activity_rows.iter().copied() {
                        if crate::file_grid::cell(ui, selected.as_deref() == Some(row.id.as_str()), row.name.as_str()).on_hover_text(row.id.as_str()).clicked() {
                            selected = Some(row.id.clone());
                        }
                        let mut done = row.completed;
                        if ui.checkbox(&mut done, "").on_hover_text(tr("Completed")).changed() {
                            toggled = Some((row.id.clone(), done, false));
                        }
                        ui.end_row();
                    }
                    for w in &weighted {
                        if crate::file_grid::cell(ui, selected.as_deref() == Some(w.id.as_str()), w.name.as_str()).on_hover_text(w.id.as_str()).clicked() {
                            selected = Some(w.id.clone());
                        }
                        let mut done = w.completed;
                        if ui.checkbox(&mut done, "").on_hover_text(tr("Completed")).changed() {
                            toggled = Some((w.id.clone(), done, true));
                        }
                        ui.end_row();
                    }
                }).as_grid(ui, "Steps");
                crate::kit::row(ui, |ui| {
                    tb_add = ui.add(crate::kit::cmd("Add")).clicked();
                    tb_template = ui.add(crate::kit::cmd("Add from Template")).clicked();
                    tb_delete = ui.add_enabled(selected_index.is_some() || selected_weighted.is_some(), crate::kit::cmd("Delete")).clicked();
                    // Move up and Move down act among the plain steps (SAM keeps weighted steps in their record order).
                    tb_up = ui.add_enabled(selected_index.is_some_and(|i| i > 0), crate::kit::cmd("Move up")).clicked();
                    tb_down = ui.add_enabled(selected_index.is_some_and(|i| i + 1 < activity_rows.len()), crate::kit::cmd("Move down")).clicked();
                });
            });
            ui.vertical(|ui| {
                crate::theme::strong(ui, selected_name.clone().unwrap_or_else(|| "(No Step Name selected)".to_owned()));
                crate::html_notes::show_note(ui, "step-description", &selected_description, egui::vec2(392., 110.));
                note_act = crate::html_notes::buttons(ui, selected_name.is_some(), !selected_description.trim().is_empty());
            });
        });
        if let Some((id, done, is_weighted)) = toggled {
            let result = if is_weighted {
                // A completion change clears the step's own % Complete (it must agree with Completed).
                let edit = weighted.iter().find(|w| w.id == id).map(|w| sam_domain::activity_details::Edit::Save {
                    record: Weighted { completed: done, percent_complete: None, ..w.clone() }.record(activity_id),
                    replace: true,
                });
                match edit {
                    Some(edit) => self.apply(Command::EditActivityDetails { edit }).map(|()| "Step updated".to_owned()),
                    None => Err("The step is no longer in this activity.".to_owned()),
                }
            } else if self.step_draft.has_changes() {
                Err("Save or discard the step you are editing first.".to_owned())
            } else {
                match activity_rows.iter().find(|r| r.id == id) {
                    Some(row) => self.apply(Command::SaveStep { step: ActivityStep { completed: done, ..(*row).clone() }, replace: true })
.map(|()| "Step updated; Commit saves changes.".to_owned()),
                    None => Err("The step is no longer in this activity.".to_owned()),
                }
            };
            self.report(result);
        }
        match note_act {
            Some(crate::html_notes::Act::Copy) => {
                crate::html_notes::copy(ui.ctx(), &selected_description);
                self.report(Ok("Copied the step description.".into()));
            }
            Some(crate::html_notes::Act::Print) => {
                let title = format!("Step: {}", selected_name.clone().unwrap_or_default());
                let result = crate::html_notes::print(&self.workspace_path, "step-description", &title, &selected_description);
                self.report(result);
            }
            Some(crate::html_notes::Act::Modify) => {
                if self.step_draft.has_changes() {
                    self.report(Err("Save or discard the step you are editing before editing another step.".into()));
                } else if let Some(i) = selected_index {
                    let row = activity_rows[i];
                    self.step_draft = StepDraft {
                        context: self.step_draft.context.clone(),
                        id: row.id.clone(),
                        name: row.name.clone(),
                        completed: row.completed,
                        description: row.description.clone(),
                        original: Some(row.clone()),
..Default::default()
                    };
                } else if let Some(w) = &selected_weighted {
                    self.step_draft = StepDraft {
                        context: self.step_draft.context.clone(),
                        id: w.id.clone(),
                        name: w.name.clone(),
                        completed: w.completed,
                        description: w.description.clone(),
                        original_weighted: Some(w.record(activity_id)),
..Default::default()
                    };
                }
            }
            None => {}
        }
        if tb_template {
            // The standard Add from Template: the Activity Step Templates to add to this activity (Assign > Steps' picker).
            self.open_step_template_picker();
        }
        if tb_add {
            if self.step_draft.has_changes() {
                self.report(Err("Save or discard the step you are editing first.".into()));
            } else {
                self.step_draft = StepDraft { context: self.step_draft.context.clone(), ..Default::default() };
                self.report(Ok("Enter the new step below and press Add step.".into()));
            }
        }
        if tb_delete {
            if let Some(w) = &selected_weighted {
                let result = if self.step_draft.has_changes() {
                    Err("Save or discard the step you are editing before removing a step.".into())
                } else {
                    let edit = sam_domain::activity_details::Edit::RemoveStep { activity_id: activity_id.to_owned(), id: w.id.clone() };
                    self.apply(Command::EditActivityDetails { edit }).map(|()| "Step removed".to_owned())
                };
                if result.is_ok() { self.step_draft.original_weighted = None; selected = None; }
                self.report(result);
            } else if let (Some(id), Some(_)) = (selected.clone(), selected_index) {
                let result = if self.step_draft.has_changes() {
                    Err("Save or discard the step you are editing before removing a step.".into())
                } else {
                    self.apply(Command::RemoveStep { activity_id: activity_id.to_owned(), id: id.clone() })
.map(|()| "Step removed from project; Commit saves changes.".to_owned())
                };
                if result.is_ok() { self.step_draft.original = None; selected = None; }
                self.report(result);
            }
        } else if let (Some(id), Some(_)) = (selected.clone(), selected_index)
            && (tb_up || tb_down)
        {
            let result = self.apply(Command::MoveStep { activity_id: activity_id.to_owned(), id, up: tb_up }).map(|()| "Step moved".to_owned());
            self.report(result);
        }
        if let Some(id) = &selected { ui.data_mut(|d| d.insert_temp(pick_key, id.clone())); } else { ui.data_mut(|d| d.remove_temp::<String>(pick_key)); }
        crate::kit::rule(ui);
        let editing = self.step_draft.editing();
        ui.label(if editing { tr("Edit step") } else { tr("New step") });
        crate::kit::row(ui, |ui| {
            let id_label = ui.label(tr("Step ID"));
            ui.add_enabled(
                !editing,
                egui::TextEdit::singleline(&mut self.step_draft.id),
)
.labelled_by(id_label.id);
            let name_label = ui.label(tr("Step name"));
            ui.text_edit_singleline(&mut self.step_draft.name)
.labelled_by(name_label.id);
            ui.checkbox(&mut self.step_draft.completed, tr("Complete"));
        });
        // The step's description, as the standard HTML editor edits it (select text, then a format; Ctrl+B, Ctrl+I, Ctrl+U).
        ui.label(tr("Step description"));
        {
            let draft = &mut self.step_draft;
            crate::rich_editor::show(ui, "step_description_editor", &mut draft.editor, &mut draft.description, 3);
        }
        crate::kit::row(ui, |ui| {
            if ui
.button(if editing { tr("Replace step") } else { tr("Add step") })
.clicked()
            {
                let result = self.save_step_draft(&rows, &weighted, activity_id);
                if result.is_ok() {
                    self.step_draft = StepDraft { context: self.step_draft.context.clone(), ..Default::default() };
                }
                self.report(result);
            }
            if (editing || self.step_draft.has_changes()) && ui.button(if editing { tr("Cancel edit") } else { tr("Discard draft") }).clicked() {
                self.step_draft = StepDraft { context: self.step_draft.context.clone(), ..Default::default() };
                self.report(Ok("Step draft discarded".into()));
            }
        });
        self.step_templates(ui, doc, activity_id);
    }

    /// Add step or Replace step: the draft as a plain step (SaveStep) or, for a weighted step opened with Modify, its
    /// record with the new name, completion and description (weight kept; its own % Complete kept only while
    /// Completed is unchanged). The description is kept in SAM's form (`activity_steps::description`). Refused when the
    /// step changed since Modify.
    fn save_step_draft(&mut self, rows: &[ActivityStep], weighted: &[Weighted], activity_id: &str) -> Result<String, String> {
        let description = activity_steps::description(&self.step_draft.description)?;
        if let Some(original) = self.step_draft.original_weighted.clone() {
            let Record::Step { id, completed, percent_complete, .. } = &original else {
                return Err("The step draft is not a step.".into());
            };
            let Some(current) = weighted.iter().find(|w| &w.id == id) else {
                return Err("The step is no longer in this activity.".into());
            };
            if current.record(activity_id) != original {
                return Err("The step changed since editing began. Select it again before replacing.".into());
            }
            let done = self.step_draft.completed;
            let next = Weighted {
                name: self.step_draft.name.clone(),
                completed: done,
                percent_complete: if done == *completed { percent_complete.clone() } else { None },
                description,
..current.clone()
            };
            let edit = sam_domain::activity_details::Edit::Save { record: next.record(activity_id), replace: true };
            return self.apply(Command::EditActivityDetails { edit }).map(|()| "Step updated; Commit saves changes.".to_owned());
        }
        let editing = self.step_draft.original.is_some();
        if self.step_draft.original.as_ref().is_some_and(|old| !rows.iter().any(|r| r == old)) {
            return Err("The step changed since editing began. Select it again before replacing.".to_owned());
        }
        let step = ActivityStep {
            activity_id: activity_id.to_owned(),
            id: self.step_draft.id.clone(),
            name: self.step_draft.name.clone(),
            completed: self.step_draft.completed,
            description,
        };
        self.apply(Command::SaveStep { step, replace: editing })
.map(|()| "Step added or updated; Commit saves changes.".to_owned())
    }
}
