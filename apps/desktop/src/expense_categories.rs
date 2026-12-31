use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    expense_categories::{CategoryAssignment, CategoryKind, ExpenseCategory, recognized_rows},
    workspace::ProjectDocument,
};

pub fn label(doc: &ProjectDocument, choice: Option<&CategoryAssignment>) -> String {
    match choice {
        None | Some(CategoryAssignment::Unassigned) => "Unassigned".into(),
        Some(CategoryAssignment::Category { id }) => recognized_rows(doc)
.ok()
.and_then(|rows| rows.into_iter().find(|r| r.id == *id))
.map_or_else(
                || format!("Unknown category: {id}"),
                |r| format!("{} | {}", r.id, r.name),
),
    }
}

#[derive(Debug)]
pub struct Draft {
    pub id: String,
    pub name: String,
    original: (String, String),
    pub replace: bool,
    pub discard: bool,
}
impl Draft {
    pub fn new(row: Option<&ExpenseCategory>) -> Self {
        let (id, name) = row.map_or_else(Default::default, |r| (r.id.clone(), r.name.clone()));
        Self {
            original: (id.clone(), name.clone()),
            id,
            name,
            replace: row.is_some(),
            discard: false,
        }
    }
    pub fn changed(&self) -> bool {
        self.id != self.original.0 || self.name != self.original.1
    }
    pub fn command(&self) -> Command {
        Command::SaveExpenseCategory {
            category: ExpenseCategory {
                kind: CategoryKind::Local,
                id: self.id.clone(),
                name: self.name.clone(),
            },
            replace: self.replace,
        }
    }
}
#[derive(Debug, Default)]
pub struct Manager {
    pub draft: Option<Draft>,
    pub remove: Option<ExpenseCategory>,
}
impl Manager {
    pub fn request_close(&mut self) -> bool {
        if let Some(d) = &mut self.draft
            && d.changed()
        {
            d.discard = true;
            return false;
        }
        true
    }
}

impl App {
    pub fn expense_categories_body(
        &mut self,
        ui: &mut egui::Ui,
        m: &mut Manager,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Admin Categories");
        crate::theme::strong(ui, tr("Expense Categories"));
        let Some(s) = &self.session else {
            return (true, None);
        };
        let support = sam_commands::require_expense_edit(s.document());
        let rows = recognized_rows(s.document());
        if let Err(e) = &support {
            ui.colored_label(CRITICAL, told(e));
        }
        let mut command = None;
        let mut back = false;
        if let Some(d) = &mut m.draft {
            crate::kit::rule(ui);
            crate::theme::strong(ui, if d.replace {
                tr("Rename expense category")
            } else {
                tr("Add expense category")
            });
            crate::layout::form_grid("category-fields")
.show(ui, |ui| {
                    let l = ui.label(tr("Category ID"));
                    ui.add_enabled(
                        !d.replace,
                        egui::TextEdit::singleline(&mut d.id).cell_width(crate::kit::within(ui, 310.)),
)
.labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(tr("Category name"));
                    ui.add(egui::TextEdit::singleline(&mut d.name).cell_width(crate::kit::within(ui, 310.)))
.labelled_by(l.id);
                    ui.end_row();
                });
            ui.small(
                tr("ID stays fixed. Rename updates every assigned expense label in this project."),
);
            if d.discard {
                ui.colored_label(COPPER_TEXT, tr("Discard this unsaved category draft?"));
                crate::kit::row(ui, |ui| {
                    if ui.add(crate::kit::cmd("Discard category draft")).clicked() {
                        back = true;
                    }
                    if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                        d.discard = false;
                    }
                });
            } else {
                crate::kit::row(ui, |ui| {
                    if ui
.add_enabled(
                            support.is_ok(),
                            egui::Button::new(if d.replace {
                                tr("Rename category")
                            } else {
                                tr("Add category")
                            }),
)
.clicked()
                    {
                        command = Some(d.command());
                    }
                    if ui.add(crate::kit::cmd("Cancel edit")).clicked() {
                        if d.changed() {
                            d.discard = true;
                        } else {
                            back = true;
                        }
                    }
                });
            }
        } else if let Some(row) = &m.remove {
            crate::kit::rule(ui);
            ui.label(trs(format!("Remove {} | {}?", row.id, row.name)));
            ui.label(
                tr("Assigned categories cannot be removed. Clear or reassign every expense first."),
);
            crate::kit::row(ui, |ui| {
                if ui
.add_enabled(support.is_ok(), crate::kit::cmd("Remove category"))
.clicked()
                {
                    command = Some(Command::RemoveExpenseCategory { id: row.id.clone() });
                }
                if ui.add(crate::kit::cmd("Cancel removal")).clicked() {
                    back = true;
                }
            });
        } else {
            if ui
.add_enabled(support.is_ok(), crate::kit::cmd("Add Category…"))
.clicked()
            {
                m.draft = Some(Draft::new(None));
            }
            let height = (ui.ctx().content_rect().height() - 280.).clamp(100., 300.);
            egui::ScrollArea::vertical()
.id_salt("category-directory")
.max_height(height)
.show(ui, |ui| match &rows {
                    Err(e) => {
                        ui.colored_label(CRITICAL, told(e));
                    }
                    Ok(rows) => {
                        if rows.is_empty() {
                            ui.label(tr("No expense categories in this project."));
                        }
                        for row in rows {
                            ui.push_id(&row.id, |ui| {
                                crate::layout::button_strip(ui, |ui| {
                                    ui.label(format!("{} | {}", row.id, row.name));
                                    if ui
.add_enabled(
                                            support.is_ok(),
                                            egui::Button::new(trs(format!("Rename {}…", row.id))),
)
.clicked()
                                    {
                                        m.draft = Some(Draft::new(Some(row)));
                                    }
                                    if ui
.add_enabled(
                                            support.is_ok(),
                                            egui::Button::new(trs(format!("Remove {}…", row.id))),
)
.clicked()
                                    {
                                        m.remove = Some(row.clone());
                                    }
                                });
                            });
                        }
                    }
                });
        }
        if back {
            m.draft = None;
            m.remove = None;
        }
        if let Some(c) = command {
            match self.apply(c) {
                Ok(()) => {
                    m.draft = None;
                    m.remove = None;
                    self.dialog_error = None;
                    self.report(Ok(
                        "Category changed. Commit saves it; Undo and Redo are available.".into(),
));
                }
                Err(e) => return (false, Some(Err(e))),
            }
        }
        crate::kit::rule(ui);
        (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() && m.request_close(), None)
    }
}
