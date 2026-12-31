use crate::lang::{told, tr, trs, word};
use eframe::egui;
use sam_commands::baseline_fields::{Cell, Report, Row, Rule, Subject, field_by_id};
use sam_domain::baselines::{BaselineSlot, MatchMode};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Debug)]
pub(crate) struct FieldView {
    pub use_visible: bool,
    subject: Subject,
    selected_field: Option<&'static str>,
    availability: Availability,
    value_filter: String,
    labor_basis: bool,
    cached_slot: Option<BaselineSlot>,
    cached_match_mode: Option<MatchMode>,
    cached_scope: Option<BTreeSet<String>>,
    cached: Result<Arc<Report>, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Availability {
    All,
    Present,
    Unavailable,
}

impl Default for FieldView {
    fn default() -> Self {
        Self {
            use_visible: false,
            subject: Subject::Activity,
            selected_field: None,
            availability: Availability::All,
            value_filter: String::new(),
            labor_basis: false,
            cached_slot: None,
            cached_match_mode: None,
            cached_scope: None,
            cached: Err(String::new()),
        }
    }
}

impl FieldView {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &sam_commands::Session,
        slot: BaselineSlot,
        scope: Option<BTreeSet<String>>,
        currency: Option<&sam_domain::currencies::Dictionary>,
) {
        let changed_scope = ui
.checkbox(&mut self.use_visible, tr("Use shown activities for totals"))
.changed();
        if changed_scope {
            // Build from the new scope next frame, after the activity selection is available.
            return;
        }
        let match_mode = session.baseline_match_mode();
        if self.cached_slot != Some(slot) || self.cached_scope != scope
            || self.cached_match_mode != Some(match_mode)
        {
            self.cached = session.baseline_fields(slot, scope.as_ref()).map(Arc::new);
            self.cached_slot = Some(slot);
            self.cached_match_mode = Some(match_mode);
            self.cached_scope = scope;
        }
        let report = match &self.cached {
            Ok(report) => report,
            Err(reason) => {
                ui.label(told(reason));
                return;
            }
        };
        ui.horizontal_wrapped(|ui| {
            for (subject, label) in [
                (Subject::Project, "Project"),
                (Subject::Wbs, "WBS"),
                (Subject::Activity, "Activities"),
                (Subject::Assignment, "Assignments"),
                (Subject::CostAccount, "Cost accounts"),
                (Subject::Expense, "Expenses"),
                (Subject::Resource, "Resources"),
                (Subject::Role, "Roles"),
                (Subject::Funding, "Funding"),
                (Subject::Issue, "Issues"),
                (Subject::Risk, "Risks"),
                (Subject::RiskMatrix, "Risk matrix"),
                (Subject::Step, "Steps"),
                (Subject::BudgetChange, "Budget changes"),
                (Subject::CalendarDay, "Standard work week"),
                (Subject::UserFieldDefinition, "Project field definitions"),
                (Subject::UserFieldValue, "User field values"),
                (Subject::GanttBar, "Gantt bars"),
                (Subject::Document, "Documents"),
                (Subject::CurrencyDefinition, "Currencies"),
            ] {
                ui.selectable_value(&mut self.subject, subject, told(label));
            }
        });
        let choices = report
.catalogue
.iter()
.filter(|f| f.applies(self.subject, slot));
        if self
.selected_field
.and_then(field_by_id)
.is_none_or(|field| !field.applies(self.subject, slot))
        {
            self.selected_field = choices.clone().next().map(|f| f.id);
        }
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("baseline_dictionary_field")
.selected_text(
                    self.selected_field
.and_then(field_by_id)
.map_or("Field", |f| f.label),
)
.show_ui(ui, |ui| {
                    for field in choices {
                        ui.selectable_value(&mut self.selected_field, Some(field.id), word(field.label));
                    }
                }).response.accessible_name(tr("Baseline field"));
            egui::ComboBox::from_id_salt("baseline_dictionary_availability")
.selected_text(match self.availability {
                    Availability::All => tr("All values"),
                    Availability::Present => tr("With a value"),
                    Availability::Unavailable => tr("Unavailable"),
                })
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.availability, Availability::All, tr("All values"));
                    ui.selectable_value(
                        &mut self.availability,
                        Availability::Present,
                        tr("With a value"),
);
                    ui.selectable_value(
                        &mut self.availability,
                        Availability::Unavailable,
                        tr("Unavailable"),
);
                }).response.accessible_name(tr("Availability"));
            ui.add(
                egui::TextEdit::singleline(&mut self.value_filter)
.hint_text(tr("Find value"))
.desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)),
);
        });
        let Some(field) = self.selected_field.and_then(field_by_id) else {
            return;
        };
        if field.labor_variant.is_some() {
            ui.checkbox(&mut self.labor_basis, tr("Use labor units"));
        }
        let labor = field.labor_variant.filter(|_| self.labor_basis);
        fn value<'a>(
            row: &'a Row,
            field: &sam_commands::baseline_fields::Field,
            labor: bool,
) -> Option<&'a Cell> {
            if labor {
                row.labor_cell(field)
            } else {
                row.cell(field)
            }
        }
        let unit = labor.map_or(field.unit, |labor| labor.unit);
        let show_operands = !matches!(field.rule, Rule::Current(_));
        let find = self.value_filter.trim().to_lowercase();
        let display =
            |value: Option<&Cell>| value.map_or_else(|| "—".into(), |cell| cell.display(unit));
        let currency_rows = currency.filter(|_| self.subject == Subject::CurrencyDefinition)
.map(|dictionary| sam_commands::baseline_fields::currency_rows(dictionary, slot))
.unwrap_or_default();
        let rows = report
.rows
.iter()
.chain(&currency_rows)
.filter(|row| row.subject == self.subject)
.filter(|row| {
                let value = value(row, field, labor.is_some());
                let availability = match self.availability {
                    Availability::All => true,
                    Availability::Present => value.is_some(),
                    Availability::Unavailable => value.is_none(),
                };
                availability
                    && (find.is_empty()
                        || value
.is_some_and(|cell| cell.display(unit).to_lowercase().contains(&find)))
            })
.collect::<Vec<_>>();
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 5.;
        egui::ScrollArea::vertical()
.id_salt("baseline_dictionary_rows")
.max_height(150.)
.show_rows(ui, row_height, rows.len(), |ui, range| {
                crate::layout::table_grid("baseline_dictionary_grid").num_columns(if show_operands { 4 } else { 2 })
.show(ui, |ui| {
                        crate::theme::strong(ui, tr("ID"));
                        if show_operands {
                            crate::theme::strong(ui, tr("Baseline"));
                            crate::theme::strong(ui, tr("Current"));
                        }
                        crate::theme::strong(ui, field.label);
                        ui.end_row();
                        for row in &rows[range] {
                            let id = row
.activity_id
.as_ref()
.map_or_else(|| row.id.clone(), |a| format!("{a} / {}", row.id));
                            ui.label(id);
                            if show_operands {
                                let (before, after) = row.operands(field);
                                ui.label(display(before));
                                ui.label(display(after));
                            }
                            let text = display(value(row, field, labor.is_some()));
                            if let (Some(population), Some(members)) =
                                (&row.activity_count_population, row.count_members(field))
                            {
                                ui.push_id((field.id, &row.id), |ui| {
                                    ui.menu_button(told(text), |ui| {
                                        crate::theme::strong(ui, told(population.scope.label()));
                                        let members = members.collect::<Vec<_>>();
                                        if members.is_empty() {
                                            ui.weak(tr("No matching activities"));
                                        }
                                        egui::ScrollArea::vertical().max_height(200.).show_rows(
                                            ui,
                                            row_height,
                                            members.len(),
                                            |ui, range| {
                                                for (_, activity) in &members[range] {
                                                    ui.label(*activity);
                                                }
                                            },
);
                                    });
                                });
                            } else {
                                let cell = ui.label(told(text));
                                if let Some(provenance) = row.date_provenance.get(field.id) {
                                    cell.on_hover_text(provenance.replace('_', " "));
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        ui.small(trs(format!("{} rows", rows.len())));
        egui::CollapsingHeader::new(tr("Field availability")).show(ui, |ui| {
            for notice in &report.notices {
                ui.small(told(notice));
            }
        });
    }
}
