use crate::lang::{told, tr, trs, word};
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    costs::Money,
    expenses::{AccrualType, ActivityExpense, ExpenseKind, ExpenseReport},
};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fields {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub units: String,
    pub accrual_type: Option<AccrualType>,
    pub category: Option<sam_domain::expense_categories::CategoryAssignment>,
    pub cost_account: Option<sam_domain::cost_accounts::AccountAssignment>,
    pub money: [(String, String); 3],
}
#[derive(Debug)]
pub struct Draft {
    pub activity_id: String,
    pub fields: Fields,
    original: Fields,
    pub replace: bool,
    pub discard: bool,
}
impl Draft {
    pub fn new(activity_id: String, row: Option<&ActivityExpense>) -> Self {
        let fields = row.map_or_else(Fields::default, |r| Fields {
            id: r.id.clone(),
            name: r.name.clone(),
            vendor: r.vendor.clone(),
            units: r.planned_units.clone().unwrap_or_default(),
            accrual_type: r.accrual_type,
            category: r.category.clone(),
            cost_account: r.cost_account.clone(),
            money: [&r.price_per_unit, &r.actual_cost, &r.remaining_cost].map(|m| {
                m.as_ref()
.map_or_else(Default::default, |m| (m.currency.clone(), m.amount.clone()))
            }),
        });
        Self {
            activity_id,
            original: fields.clone(),
            fields,
            replace: row.is_some(),
            discard: false,
        }
    }
    pub fn changed(&self) -> bool {
        self.fields != self.original
    }
    pub fn request_close(&mut self) -> bool {
        self.discard = self.changed();
        !self.discard
    }
    pub fn command(&self) -> Result<Command, String> {
        let money = |i: usize| -> Result<Option<Money>, String> {
            let (currency, amount) = &self.fields.money[i];
            if currency.is_empty() && amount.is_empty() {
                return Ok(None);
            }
            if currency.is_empty() || amount.is_empty() {
                return Err("Enter both currency and amount, or clear both for unknown".into());
            }
            let m = Money {
                currency: currency.clone(),
                amount: amount.clone(),
            };
            m.validate()?;
            Ok(Some(m))
        };
        let expense = ActivityExpense {
            kind: ExpenseKind::Manual,
            id: self.fields.id.clone(),
            activity_id: self.activity_id.clone(),
            name: self.fields.name.clone(),
            vendor: self.fields.vendor.clone(),
            accrual_type: self.fields.accrual_type,
            category: self.fields.category.clone(),
            cost_account: self.fields.cost_account.clone(),
            planned_units: (!self.fields.units.is_empty()).then(|| self.fields.units.clone()),
            price_per_unit: money(0)?,
            actual_cost: money(1)?,
            remaining_cost: money(2)?,
        };
        expense.validate()?;
        Ok(Command::SaveExpense {
            expense,
            replace: self.replace,
        })
    }
}

fn text(ui: &mut egui::Ui, label: &str, value: &mut String, enabled: bool) {
    let l = ui.label(told(label));
    ui.add_enabled_ui(enabled, |ui| {
        ui.add_sized([crate::kit::within(ui, 310.), 24.], egui::TextEdit::singleline(value))
    })
.inner
.labelled_by(l.id);
    ui.end_row();
}
/// An expense amount in the user's Currency format (fmtsweep).
fn money(m: Option<&Money>) -> String {
    crate::rate_display::money_or(m, "Unknown")
}

impl App {
    pub fn open_expense_report(&mut self) {
        if let Some(s) = &self.session {
            let path = self
.workspace_path
.parent()
.unwrap_or(Path::new("."))
.join(format!(
                    "{}-expenses-r{}.json",
                    s.document().input.project.id,
                    s.revision()
));
            self.open_dialog(Dialog::ExpenseReport {
                report: Box::new(s.expense_report()),
                path: path.display().to_string(),
            });
        }
    }
    pub fn expense_details(
        &mut self,
        ui: &mut egui::Ui,
        doc: &sam_domain::workspace::ProjectDocument,
        activity: &str,
) {
        let support = sam_commands::require_expense_edit(doc);
        // The standard Expenses tab (25.12): a table (Expense Item, Cost Account, Expense Category, Accrual Type, Budgeted Cost,
        // Actual Cost, Remaining Cost, At Completion Cost, Vendor) with Add and Delete beneath it. SAM
        // keeps its Edit, Remove and Expense Report buttons beside the table.
        let pick_key = egui::Id::new(("expense-selected", activity));
        let mut picked: Option<String> = ui.data(|d| d.get_temp::<String>(pick_key));
        let mut rows: Vec<ActivityExpense> = Vec::new();
        let mut unrecognized = false;
        for value in &doc.activity_expenses {
            match ActivityExpense::read(value) {
                Ok(r) if r.activity_id == activity => rows.push(r),
                Err(_) => unrecognized = true,
                _ => {}
            }
        }
        if picked.as_ref().is_some_and(|id| !rows.iter().any(|r| &r.id == id)) { picked = None; }
        if let Err(e) = &support {
            ui.colored_label(CRITICAL, told(e));
        }
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(support.is_ok(), crate::kit::cmd("Add")).clicked() {
                self.open_dialog(Dialog::Expense { draft: Box::new(Draft::new(activity.into(), None)) });
            }
            let chosen = picked.as_ref().and_then(|id| rows.iter().find(|r| &r.id == id));
            if ui.add_enabled(support.is_ok() && chosen.is_some(), crate::kit::cmd("Delete")).clicked() {
                if let Some(r) = chosen {
                    self.open_dialog(Dialog::RemoveExpense { id: r.id.clone(), name: r.name.clone() });
                }
            }
            if ui.add(crate::kit::cmd("Expense Report…")).clicked() {
                self.open_expense_report();
            }
        });
        egui::ScrollArea::horizontal().id_salt("expenses-table-scroll").show(ui, |ui| {
            crate::kit::tab_table(ui, ("expenses-table", activity), "Expenses", &["Expense Item", "Cost Account", "Expense Category", "Accrual Type", "Budgeted Cost", "Actual Cost", "Remaining Cost", "At Completion Cost", "Vendor"], 110., |ui| {
                for r in &rows {
                    let calc = sam_domain::expenses::calculate(r.clone()).ok();
                    let cost = |m: Option<&Money>| crate::rate_display::money_or(m, "");
                    let item = format!("{} | {}", r.id, r.name);
                    let fill = crate::file_grid::RowFill::begin(ui);
                    let resp = crate::kit::row(ui, |ui| {
                        let resp = fill.cell(ui, picked.as_deref() == Some(r.id.as_str()), item);
                        if ui.add_enabled(support.is_ok(), egui::Button::new(trs(format!("Edit {}…", r.id)))).clicked() {
                            self.open_dialog(Dialog::Expense { draft: Box::new(Draft::new(activity.into(), Some(r))) });
                        }
                        if ui.add_enabled(support.is_ok(), egui::Button::new(trs(format!("Remove {}…", r.id)))).clicked() {
                            self.open_dialog(Dialog::RemoveExpense { id: r.id.clone(), name: r.name.clone() });
                        }
                        resp
                    }).inner;
                    if resp.clicked() { picked = Some(r.id.clone()); }
                    if resp.double_clicked() && support.is_ok() {
                        self.open_dialog(Dialog::Expense { draft: Box::new(Draft::new(activity.into(), Some(r))) });
                    }
                    ui.label(crate::cost_accounts::label(doc, r.cost_account.as_ref()));
                    ui.label(crate::expense_categories::label(doc, r.category.as_ref()));
                    ui.label(told(r.accrual_type.unwrap_or(AccrualType::Unspecified).label()));
                    ui.label(cost(calc.as_ref().and_then(|c| c.planned.as_ref())));
                    ui.label(cost(r.actual_cost.as_ref()));
                    ui.label(cost(r.remaining_cost.as_ref()));
                    ui.label(cost(calc.as_ref().and_then(|c| c.at_completion.as_ref())));
                    ui.label(&r.vendor);
                    ui.end_row();
                }
            });
        });
        if unrecognized {
            ui.colored_label(CRITICAL, tr("Unrecognized expense kept. Editing and reporting are blocked; a SAM project export keeps it."));
        }
        if let Some(id) = &picked { ui.data_mut(|d| d.insert_temp(pick_key, id.clone())); } else { ui.data_mut(|d| d.remove_temp::<String>(pick_key)); }
    }

    pub fn expense_body(
        &mut self,
        ui: &mut egui::Ui,
        d: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        let workspace_accounts = self.workspace_cost_accounts();
        crate::theme::heading(ui, if d.replace {
            "Edit Activity Expense"
        } else {
            "Add Activity Expense"
        });
        ui.label(trs(format!("Activity: {} | Manual local inputs", d.activity_id)));
        ui.small(
            tr("Blank means unknown; 0 is explicit zero. Money requires currency and amount together."),
);
        let height = (ui.ctx().content_rect().height() - 225.).clamp(160., 360.);
        egui::ScrollArea::vertical()
.id_salt("expense-fields")
.max_height(height)
.show(ui, |ui| {
                crate::layout::form_grid("expense-inputs")
.show(ui, |ui| {
                        text(ui, "Expense ID", &mut d.fields.id, !d.replace);
                        text(ui, "Expense name", &mut d.fields.name, true);
                        text(ui, "Vendor", &mut d.fields.vendor, true);
                        if let Some(s) = &self.session {
                            let label = ui.label(tr("Expense category"));
                            let rows =
                                sam_domain::expense_categories::recognized_rows(s.document());
                            egui::ComboBox::from_id_salt("expense-category")
.width(crate::kit::within(ui, 310.))
.selected_text(word(crate::expense_categories::label(
                                    s.document(),
                                    d.fields.category.as_ref(),
)))
.show_ui(ui, |ui| {
                                    use sam_domain::expense_categories::CategoryAssignment;
                                    ui.selectable_value(
                                        &mut d.fields.category,
                                        Some(CategoryAssignment::Unassigned),
                                        tr("Unassigned"),
);
                                    if let Ok(rows) = &rows {
                                        for row in rows {
                                            ui.selectable_value(
                                                &mut d.fields.category,
                                                Some(CategoryAssignment::Category {
                                                    id: row.id.clone(),
                                                }),
                                                format!("{} | {}", row.id, row.name),
);
                                        }
                                    }
                                })
.response
.labelled_by(label.id);
                            ui.end_row();
                        }
                        if let Some(s) = &self.session {
                            let label = ui.label(tr("Cost account"));
                            // The enterprise (workspace) accounts and the project's own: choosing a workspace account gives the
                            // project its own copy through the ordinary save command when the expense is saved.
                            let rows = sam_domain::cost_accounts::recognized_rows(s.document()).map(|own| {
                                crate::cost_accounts::merged_rows(&workspace_accounts, &own).into_iter().map(|(_, a)| a).collect::<Vec<_>>()
                            });
                            egui::ComboBox::from_id_salt("expense-cost-account")
.width(crate::kit::within(ui, 310.))
.selected_text(word(crate::cost_accounts::label_with(
                                    s.document(),
                                    &workspace_accounts,
                                    d.fields.cost_account.as_ref(),
)))
.show_ui(ui, |ui| {
                                    use sam_domain::cost_accounts::AccountAssignment;
                                    ui.selectable_value(
                                        &mut d.fields.cost_account,
                                        Some(AccountAssignment::Unassigned),
                                        tr("Unassigned"),
);
                                    if let Ok(rows) = &rows {
                                        for row in rows {
                                            ui.selectable_value(
                                                &mut d.fields.cost_account,
                                                Some(AccountAssignment::Account {
                                                    id: row.id.clone(),
                                                }),
                                                format!("{} | {}", row.id, row.name),
);
                                        }
                                    }
                                })
.response
.labelled_by(label.id);
                            ui.end_row();
                        }
                        let label = ui.label(tr("Accrual type"));
                        egui::ComboBox::from_id_salt("expense-accrual-type")
.width(crate::kit::within(ui, 310.))
.selected_text(
                                told(d.fields
.accrual_type
.unwrap_or(AccrualType::Unspecified)
.label()),
)
.show_ui(ui, |ui| {
                                for t in [
                                    AccrualType::Unspecified,
                                    AccrualType::StartOfActivity,
                                    AccrualType::EndOfActivity,
                                    AccrualType::UniformOverActivity,
                                ] {
                                    ui.selectable_value(
                                        &mut d.fields.accrual_type,
                                        Some(t),
                                        told(t.label()),
);
                                }
                            })
.response
.labelled_by(label.id);
                        ui.end_row();
                        text(ui, "Planned units", &mut d.fields.units, true);
                        for (i, title) in ["Unit price", "Actual cost", "Remaining cost"]
.iter()
.enumerate()
                        {
                            text(
                                ui,
                                &format!("{title} currency"),
                                &mut d.fields.money[i].0,
                                true,
);
                            text(ui, title, &mut d.fields.money[i].1, true);
                        }
                    });
            });
        ui.small(tr("Amounts are exact; there is no currency conversion or automatic actuals. Costs are spread by the activity's start and finish or evenly over working hours."));
        ui.small(tr("Expense edits keep the schedule; saved performance may become out of date and accepted leveling is cleared (Undo is available)."));
        let (mut close, mut outcome) = (false, None);
        if d.discard {
            ui.colored_label(COPPER_TEXT, tr("Discard this unsaved expense draft?"));
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Discard draft")).clicked() {
                    close = true;
                }
                if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                    d.discard = false;
                }
            });
        } else {
            crate::kit::row(ui, |ui| {
                if ui
.button(if d.replace {
                        tr("Replace expense")
                    } else {
                        tr("Add expense")
                    })
.clicked()
                {
                    outcome = Some(d.command().and_then(|c| self.apply_expense_with_account(c)).map(|()| {
                        "Expense changed. Commit saves it; the report needs saved changes.".into()
                    }));
                }
                if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                    close = d.request_close();
                }
            });
        }
        (close, outcome)
    }

    pub fn expense_report_body(
        &self,
        ui: &mut egui::Ui,
        cached: &Result<ExpenseReport, String>,
        path: &mut String,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Cost Account Report");
        ui.small(tr("Every expense in the project, with the category and cost account it is charged to."));
        let Some(s) = &self.session else {
            return (true, None);
        };
        let valid = cached.as_ref().map_err(Clone::clone).and_then(|r| {
            if s.dirty()
                || s.revision() != r.current_revision
                || serde_json::to_vec(s.state())
.map(|b| sam_domain::sha256(&b))
.ok()
.as_deref()
                    != Some(&r.state_sha256)
            {
                Err(
                    "The project changed. Commit, then reopen the report; the earlier figures are hidden."
.into(),
)
            } else {
                Ok(r)
            }
        });
        match &valid {
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
            }
            Ok(r) => {
                ui.label(trs(format!("{} | Data date {}", r.project_id, crate::rate_display::date(&r.data_date))));
                let height = (ui.ctx().content_rect().height() - 245.).clamp(100., 330.);
                egui::ScrollArea::vertical()
.id_salt("expense-report-rows")
.max_height(height)
.auto_shrink([false, true])
.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
.show(ui, |ui| {
                        ui.collapsing(trs(format!("Expense categories ({})", r.categories.len())), |ui| {
                            if r.categories.is_empty() { ui.label(tr("No expense categories are defined.")); }
                            for row in &r.categories { ui.label(format!("{} | {}", row.id, row.name)); }
                        });
                        ui.collapsing(trs(format!("Cost accounts ({})", r.cost_accounts.len())), |ui| {
                            if r.cost_accounts.is_empty() { ui.label(tr("No cost accounts are defined.")); }
                            for row in &r.cost_accounts {
                                ui.label(trs(format!("{} | {} | Parent: {}",row.id,row.name,row.parent_id.as_deref().unwrap_or("Root"))));
                                if !row.description.is_empty() { ui.label(&row.description); }
                            }
                        });
                        if r.rows.is_empty() {
                            crate::list_dialog::empty_note(ui, "No expenses recorded in this project yet.");
                        }
                        for row in &r.rows {
                            ui.push_id(&row.input.id, |ui| {
                                crate::kit::rule(ui);
                                crate::theme::strong(ui, format!(
                                    "{} | {} | {}",
                                    row.input.activity_id, row.input.id, row.input.name
));
                                ui.label(trs(format!("Category: {}", row.category_name.as_deref().unwrap_or("Unassigned"))));
                                ui.label(trs(format!("Cost account: {}", crate::cost_accounts::label(s.document(), row.input.cost_account.as_ref()))));
                                crate::layout::table_grid("expense-results").num_columns(4)
.show(ui, |ui| {
                                        for (i, (label, value)) in [
                                            ("Planned", money(row.planned.as_ref())),
                                            ("At completion", money(row.at_completion.as_ref())),
                                            ("Actual", money(row.input.actual_cost.as_ref())),
                                            ("Remaining", money(row.input.remaining_cost.as_ref())),
                                        ]
.into_iter()
.enumerate()
                                        {
                                            ui.label(told(label));
                                            ui.label(value);
                                            if i % 2 == 1 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                                for note in &row.notes {
                                    ui.small(told(note));
                                }
                                if let Some(event) = &row.planned_accrual.event {
                                    ui.label(trs(format!("Planned endpoint: {} | {}", crate::rate_display::date(&event.date), money(Some(&event.amount)))));
                                    ui.small(tr("A projection from the schedule; not a posted entry or a recorded accrual."));
                                } else if let Some(d) = &row.planned_accrual.distribution {
                                    ui.label(trs(format!("Uniform planned: {} over {}", crate::rate_display::money(&d.total.currency, &d.total.amount), crate::rate_display::units_number(d.working_hours))))
.on_hover_text(trs(format!("{} {} exactly", d.total.currency, crate::rate_display::exact(&d.total.amount))));
                                    ui.small(tr("Local activity-calendar projection; exact fractions in each hover. Not reference-verified."));
                                    ui.collapsing(trs(format!("Working intervals ({})", d.intervals.len())), |ui| {
                                        ui.label(trs(format!("Calendar: {} | Per hour: {}", d.calendar_id, crate::rate_display::money(&d.amount_per_hour.currency, &d.amount_per_hour.amount))))
.on_hover_text(trs(format!("{} {} exactly", d.amount_per_hour.currency, crate::rate_display::exact(&d.amount_per_hour.amount))));
                                        for i in &d.intervals {
                                            ui.label(trs(format!("{} to {} | {} | {}", crate::rate_display::date(&i.start), crate::rate_display::date(&i.finish), crate::rate_display::units_number(i.working_hours), crate::rate_display::money(&i.amount.currency, &i.amount.amount))))
.on_hover_text(trs(format!("{} {} exactly", i.amount.currency, crate::rate_display::exact(&i.amount.amount))));
                                        }
                                    });
                                } else if let Some(reason) = &row.planned_accrual.unavailable {
                                    ui.small(trs(format!("Planned accrual unavailable: {reason}")));
                                }
                            });
                        }
                    });
            }
        }
        crate::kit::rule(ui);
        let l = ui.label(tr("Save the report as"));
        crate::file_picker::path_box(ui, path, crate::file_picker::Kind::Save, "New expense report path", f32::INFINITY).labelled_by(l.id);
        ui.small(tr("JSON includes every activity row and the inputs behind it. An existing file is never overwritten."));
        let (mut close, mut outcome) = (false, None);
        crate::kit::row(ui, |ui| {
            if ui
.add_enabled(valid.is_ok(), crate::kit::cmd("Export expenses"))
.clicked()
            {
                outcome = Some(
                    crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())
.and_then(|()| s.export_expenses(Path::new(path)))
.map(|()| "Expense report exported".into()),
);
            }
            close = crate::list_dialog::close_button(ui);
        });
        (close, outcome)
    }
}
