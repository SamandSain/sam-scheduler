use crate::lang::{tr, trs};
use crate::app::App;
use eframe::egui;
use sam_commands::{GlobalNameChange, GlobalNamesPreview, Session};

#[derive(Debug)]
struct Row {
    selected: bool,
    id: String,
    old: String,
    new: String,
}

#[derive(Debug)]
pub struct Draft {
    rows: Vec<Row>,
    preview: Option<GlobalNamesPreview>,
}

impl Draft {
    pub fn new(session: &Session) -> Self {
        let doc = session.document();
        let rows = doc.input.activities.iter().map(|a| {
            let name = doc.activity_names.get(&a.id).cloned().unwrap_or_default();
            Row { selected: false, id: a.id.clone(), old: name.clone(), new: name }
        }).collect();
        Self { rows, preview: None }
    }
}

impl App {
    pub(crate) fn global_names_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Global Change — activity names");
        ui.label(tr("Select activities and enter their new names. A project imported from a source file cannot be changed here."));
        let mut outcome = None;
        if let Some(preview) = &draft.preview {
            crate::theme::strong(ui, tr("Preview: review each change before applying"));
            if preview.removes_accepted_leveling() {
                crate::theme::strong(ui, tr("Applying these changes removes the accepted leveling scenario. Undo restores it before Commit."));
            }
            // Window rule 11: the changes as a table of flat cells (r18 walk: one line of text per change).
            let rows: Vec<[String; 3]> = preview.rows().iter().map(|r| [r.activity_id.clone(), r.old_name.clone(), r.new_name.clone()]).collect();
            let cols = [
                crate::kit::Col::fit(ui, "Activity ID", rows.iter().map(|r| r[0].as_str())),
                crate::kit::Col::fit(ui, "Current Name", rows.iter().map(|r| r[1].as_str())),
                crate::kit::Col::fit(ui, "New Name", rows.iter().map(|r| r[2].as_str())),
            ];
            names_table(ui, "global-names-preview", &cols, rows.len(), |ui, i, c| {
                ui.label(&rows[i][c]);
            });
            // Window rule 2: the window's commands in its column.
            let need = crate::dialogs::column_text_width(ui, "Apply changes");
            if crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Apply changes")).clicked() {
                let receipt = draft.preview.take().expect("preview exists");
                let shared = self.lan.active();
                outcome = Some(self.apply_global_names_preview(receipt).map(|()| if shared { "Review the new activity names and confirm them to save.".into() } else { "Activity names changed; Commit to save.".into() }));
            }
            if crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Back to edit")).clicked() { draft.preview = None; }
        } else {
            // Window rule 11 (r18 walk): one row per activity in a table of flat cells, Select, Activity ID, Current Name and
            // New Name (each activity was a framed card of four lines with a field across the whole window).
            let cols = [
                crate::kit::Col { title: "Select", width: 56. },
                crate::kit::Col::fit(ui, "Activity ID", draft.rows.iter().map(|r| r.id.as_str())),
                crate::kit::Col::fit(ui, "Current Name", draft.rows.iter().map(|r| r.old.as_str())),
                crate::kit::Col { title: "New Name", width: 260. },
            ];
            let n = draft.rows.len();
            names_table(ui, "global-names-edit", &cols, n, |ui, i, c| {
                let row = &mut draft.rows[i];
                match c {
                    0 => {
                        crate::kit::cell_check(ui, &mut row.selected, &format!("Select {}", row.id));
                    }
                    1 => {
                        ui.label(&row.id);
                    }
                    2 => {
                        ui.label(&row.old);
                    }
                    _ => {
                        let selected = row.selected;
                        ui.add_enabled(selected, egui::TextEdit::singleline(&mut row.new).desired_width(f32::INFINITY)).accessible_name(trs(format!("New name {}", row.id)));
                    }
                }
            });
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Preview changes"), crate::kit::cmd("Preview changes")).clicked() {
                let changes = draft.rows.iter().filter(|r| r.selected).map(|r| GlobalNameChange {
                    activity_id: r.id.clone(), old_name: r.old.clone(), new_name: r.new.clone(),
                }).collect();
                match self.session.as_ref().ok_or("No project is open".to_string()).and_then(|s| s.preview_global_names(changes)) {
                    Ok(preview) => draft.preview = Some(preview),
                    Err(error) => outcome = Some(Err(error)),
                }
            }
        }
        let cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
        (cancel, outcome)
    }
}

/// A framed table of `n` rows under its headings band (window rules 10 and 11): `cell(ui, row, column)` draws one flat cell.
fn names_table(ui: &mut egui::Ui, salt: &str, cols: &[crate::kit::Col], n: usize, mut cell: impl FnMut(&mut egui::Ui, usize, usize)) {
    let width = crate::kit::cols_width(cols);
    let height = (crate::kit::ROW_H * (n.min(12) as f32 + 1.) + 4.).max(crate::kit::ROW_H * 4.);
    crate::kit::list_frame(ui, salt, egui::vec2(width + 14., height), |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        crate::kit::heading_band(ui, cols);
        for i in 0..n {
            crate::kit::table_row(ui, cols, false, |ui, c| cell(ui, i, c));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::Command;

    #[test]
    fn drafts_block_both_receipt_and_direct_global_change() {
        let mut app = App::new(std::path::PathBuf::new());
        app.session = Some(Session::new(sam_commands::new_document("G", "Global", "2152-01-01 08:00").unwrap()).unwrap());
        app.apply(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Old".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        let changes = || vec![GlobalNameChange { activity_id: "A".into(), old_name: "Old".into(), new_name: "New".into() }];
        app.notebook_draft = crate::notebook_ui::NotebookDraft::unfinished_for_test();
        let receipt = app.session.as_ref().unwrap().preview_global_names(changes()).unwrap();
        assert!(app.apply_global_names_preview(receipt).unwrap_err().contains("notebook entry you are editing"));
        assert!(app.apply(Command::GlobalNames { changes: changes() }).is_err());
        app.notebook_draft = Default::default();
        app.step_draft = crate::steps_ui::StepDraft::unfinished_for_test();
        let receipt = app.session.as_ref().unwrap().preview_global_names(changes()).unwrap();
        assert!(app.apply_global_names_preview(receipt).unwrap_err().contains("step you are editing"));
        assert!(app.apply(Command::GlobalNames { changes: changes() }).is_err());
        assert_eq!(app.session.as_ref().unwrap().document().activity_names["A"], "Old");
        app.step_draft = Default::default();
        let receipt = app.session.as_ref().unwrap().preview_global_names(changes()).unwrap();
        app.apply_global_names_preview(receipt).unwrap();
        assert_eq!(app.session.as_ref().unwrap().document().activity_names["A"], "New");
    }
}
