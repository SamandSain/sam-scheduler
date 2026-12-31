use crate::lang::{told, tr, trs, word};
use crate::{app::App, dialogs::Dialog, theme::CRITICAL};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    schedule::Activity,
    costs::Money,
    material_resources::{MaterialPrice, ProgressEntry},
    resource_details::{self, Edit, Record, Unit},
    workspace::ProjectDocument,
};

#[derive(Debug)]
pub enum Draft {
    Units {
        resource: String,
        base: String,
        conversions: String,
        currency: String,
        price: String,
        replace: bool,
    },
    Prices {
        resource: String,
        rows: String,
        replace: bool,
    },
    Assignment {
        activity: String,
        resource: String,
        choices: Vec<(String, Vec<String>)>,
        unit: String,
        planned: String,
        remaining: String,
        replace: bool,
    },
    Progress {
        activity: String,
        resource: String,
        unit: String,
        actual: String,
        remaining: String,
    },
}

fn save(record: Record, replace: bool) -> Command {
    Command::EditResourceDetails { edit: Edit::Save { record, replace } }
}
fn remove(key: String) -> Command {
    Command::EditResourceDetails { edit: Edit::Remove { key } }
}
impl Draft {
    fn command(&self) -> Result<Command, String> {
        Ok(match self {
            Self::Units { resource, base, conversions, currency, price, replace } => {
                let units = crate::resources::exact_rows(conversions).map(|row| {
                    let [unit, factor] = row?;
                    Ok(Unit { id: unit.into(), base_quantity: factor.into() })
                }).collect::<Result<Vec<_>, String>>()?;
                let price_per_base_unit = if currency.trim().is_empty() && price.trim().is_empty() {
                    None
                } else {
                    Some(Money { currency: currency.trim().into(), amount: price.trim().into() })
                };
                save(Record::Material {
                    resource_id: resource.clone(), base_unit: base.trim().into(), units, price_per_base_unit,
                }, *replace)
            }
            Self::Prices { resource, rows, replace } => {
                let prices = crate::resources::exact_rows(rows).map(|row| {
                    let [effective, currency, amount] = row?;
                    Ok(MaterialPrice { effective: effective.into(), price: Money { currency: currency.into(), amount: amount.into() } })
                }).collect::<Result<Vec<_>, String>>()?;
                if *replace && prices.is_empty() {
                    remove(format!("material-prices:{resource}"))
                } else {
                    save(Record::MaterialPrices { resource_id: resource.clone(), prices }, *replace)
                }
            }
            Self::Assignment { activity, resource, unit, planned, remaining, replace, .. } => save(
                Record::MaterialAssignment {
                    activity_id: activity.clone(), resource_id: resource.clone(), unit: unit.clone(),
                    planned: planned.trim().into(), actual: "0".into(), remaining: remaining.trim().into(),
                }, *replace,
),
            Self::Progress { activity, resource, actual, remaining, .. } => Command::EditResourceDetails {
                edit: Edit::MaterialProgress {
                    activity_id: activity.clone(), resource_id: resource.clone(),
                    entry: ProgressEntry::ActualRemaining { actual: actual.trim().into(), remaining: remaining.trim().into() },
                },
            },
        })
    }
}

fn input(ui: &mut egui::Ui, caption: &str, text: &mut String, multiline: bool) {
    let label = ui.label(told(caption));
    let edit = if multiline {
        egui::TextEdit::multiline(text).desired_rows(4)
    } else {
        egui::TextEdit::singleline(text)
    };
    ui.add(edit.desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(label.id);
}

pub fn form(ui: &mut egui::Ui, draft: &mut Draft) -> (Option<Result<Command, String>>, bool) {
    match draft {
        Draft::Units { resource, base, conversions, currency, price, .. } => {
            crate::theme::heading(ui, "Material Units");
            ui.label(resource.as_str());
            input(ui, "Base unit", base, false);
            input(ui, "Conversions (unit | quantity in base units)", conversions, true);
            input(ui, "Flat price currency", currency, false);
            input(ui, "Flat price per base unit", price, false);
        }
        Draft::Prices { resource, rows, replace } => {
            crate::theme::heading(ui, "Dated Material Prices");
            ui.label(resource.as_str());
            input(ui, "YYYY-MM-DD HH:MM | currency | price per base unit", rows, true);
            if *replace {
                ui.small(tr("Clear every row to remove the dated table."));
            }
        }
        Draft::Assignment { activity, resource, choices, unit, planned, remaining, replace } => {
            crate::theme::heading(ui, "Material Assignment");
            ui.label(activity.as_str());
            if *replace {
                ui.label(resource.as_str());
            } else {
                let selected = resource.clone();
                let label = ui.label(tr("Material resource"));
                egui::ComboBox::from_id_salt("material-assignment-resource").selected_text(word(&selected))
.show_ui(ui, |ui| {
                        for (id, _) in choices.iter() {
                            ui.selectable_value(resource, id.clone(), id);
                        }
                    }).response.labelled_by(label.id);
                if selected != *resource {
                    *unit = choices.iter().find(|(id, _)| id == resource).map(|(_, units)| units[0].clone()).unwrap_or_default();
                }
            }
            let label = ui.label(tr("Unit"));
            egui::ComboBox::from_id_salt("material-assignment-unit").selected_text(word(unit.as_str()))
.show_ui(ui, |ui| {
                    if let Some((_, units)) = choices.iter().find(|(id, _)| id == resource) {
                        for choice in units {
                            ui.selectable_value(unit, choice.clone(), word(choice));
                        }
                    }
                }).response.labelled_by(label.id);
            input(ui, "Planned units", planned, false);
            input(ui, "Remaining units", remaining, false);
        }
        Draft::Progress { activity, resource, unit, actual, remaining } => {
            crate::theme::heading(ui, "Material Progress");
            ui.label(format!("{activity} / {resource} ({unit})"));
            input(ui, "Actual units", actual, false);
            input(ui, "Remaining units", remaining, false);
        }
    }
    crate::kit::row(ui, |ui| {
        let command = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Apply"), crate::kit::cmd("Apply")).clicked().then(|| draft.command());
        (command, crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked())
    }).inner
}

impl App {
    pub(super) fn material_spec_controls(&mut self, ui: &mut egui::Ui, resource: &str, allowed: bool) {
        let Some(session) = &self.session else { return };
        let records = match resource_details::editable(session.document()) {
            Ok(records) => records,
            Err(error) => {
                ui.colored_label(CRITICAL, told(error));
                return;
            }
        };
        let spec = records.iter().find_map(|row| match row {
            Record::Material { resource_id, base_unit, units, price_per_base_unit } if resource_id == resource =>
                Some((base_unit, units, price_per_base_unit)),
            _ => None,
        });
        let prices = records.iter().find_map(|row| match row {
            Record::MaterialPrices { resource_id, prices } if resource_id == resource => Some(prices),
            _ => None,
        });
        if let Some((base, units, price)) = spec {
            ui.label(trs(format!("Base unit {base} | {} conversion(s) | Flat price {}", units.len(), crate::costs::label(price.as_ref()))));
        } else {
            ui.label(tr("Define a base unit before assigning this Material resource."));
        }
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(allowed, crate::kit::cmd("Edit Material Units")).clicked() {
                let draft = Draft::Units {
                    resource: resource.into(),
                    base: spec.map(|(base, ..)| base.clone()).unwrap_or_default(),
                    conversions: spec.map(|(_, units, _)| units.iter().map(|u| format!("{} | {}", u.id, u.base_quantity)).collect::<Vec<_>>().join("\n")).unwrap_or_default(),
                    currency: spec.and_then(|(_, _, price)| price.as_ref()).map(|p| p.currency.clone()).unwrap_or_default(),
                    price: spec.and_then(|(_, _, price)| price.as_ref()).map(|p| p.amount.clone()).unwrap_or_default(),
                    replace: spec.is_some(),
                };
                self.open_material(draft);
            }
            if ui.add_enabled(allowed && spec.is_some(), crate::kit::cmd("Edit Dated Material Prices")).clicked() {
                let rows = prices.map(|prices| prices.iter().map(|p| {
                    format!("{} | {} | {}", p.effective, p.price.currency, p.price.amount)
                }).collect::<Vec<_>>().join("\n")).unwrap_or_default();
                self.open_material(Draft::Prices { resource: resource.into(), rows, replace: prices.is_some() });
            }
        });
    }

    pub(super) fn material_assignments(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity: &Activity) {
        let Ok(records) = resource_details::editable(doc) else { return };
        let choices: Vec<_> = records.iter().filter_map(|row| match row {
            Record::Material { resource_id, base_unit, units, .. } => Some((
                resource_id.clone(), std::iter::once(base_unit.clone()).chain(units.iter().map(|unit| unit.id.clone())).collect::<Vec<_>>(),
)),
            _ => None,
        }).collect();
        let rows: Vec<_> = records.iter().filter(|row| matches!(row, Record::MaterialAssignment { activity_id, .. } if *activity_id == activity.id)).collect();
        if choices.is_empty() || activity.activity_type == "wbs_summary" {
            return;
        }
        let edit = self.can_edit_project();
        let unassigned: Vec<_> = choices.iter().filter(|(id, _)| !rows.iter().any(|row| row.resource() == Some(id.as_str()))).cloned().collect();
        crate::kit::rule(ui);
        crate::theme::strong(ui, tr("Material Assignments"));
        if let Some((id, units)) = unassigned.first()
            && ui.add_enabled(edit && activity.status == "not_started", crate::kit::cmd("Add Material Assignment")).clicked()
        {
            self.open_material(Draft::Assignment {
                activity: activity.id.clone(), resource: id.clone(), unit: units[0].clone(),
                choices: unassigned, planned: String::new(), remaining: String::new(), replace: false,
            });
        }
        for row in rows {
            let Record::MaterialAssignment { activity_id, resource_id, unit, planned, actual, remaining } = row else { continue };
            ui.push_id(resource_id, |ui| crate::layout::button_strip(ui, |ui| {
                ui.label(trs(format!("{resource_id} | Planned {planned} | Actual {actual} | Remaining {remaining} {unit}")));
                if activity.status == "not_started" {
                    if crate::dialogs::side_button(ui, edit, crate::kit::cmd("Edit Material Assignment").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                        self.open_material(Draft::Assignment {
                            activity: activity_id.clone(), resource: resource_id.clone(), choices: choices.clone(), unit: unit.clone(),
                            planned: planned.clone(), remaining: remaining.clone(), replace: true,
                        });
                    }
                } else if crate::dialogs::side_button(ui, edit, crate::kit::cmd("Enter Material Progress").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                    self.open_material(Draft::Progress {
                        activity: activity_id.clone(), resource: resource_id.clone(), unit: unit.clone(),
                        actual: actual.clone(), remaining: remaining.clone(),
                    });
                }
                if crate::dialogs::side_button(ui, edit, crate::kit::cmd("Remove Material Assignment").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                    let result = self.apply(remove(row.key())).map(|()| "Material assignment ready to review.".into());
                    self.report(result);
                }
            }));
        }
    }

    fn open_material(&mut self, draft: Draft) {
        self.open_dialog(Dialog::Material { draft: Box::new(draft) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_material_conversion_and_prices_keep_their_input_precision() {
        let draft = Draft::Units {
            resource: "M".into(), base: "kg".into(), conversions: "bag | 25.400".into(),
            currency: "USD".into(), price: "0.125".into(), replace: false,
        };
        let command = serde_json::to_value(draft.command().unwrap()).unwrap();
        assert_eq!(command["edit"]["record"]["units"][0]["base_quantity"], "25.400");
        assert_eq!(command["edit"]["record"]["price_per_base_unit"]["amount"], "0.125");
        assert!(crate::resources::exact_rows::<3>("2025-01-01 08:00 | USD").next().unwrap().is_err());
    }
}
