use crate::lang::{told, tr, trs, word};
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui;
use sam_commands::Command;
use sam_domain::costs::{AssignmentCosts, Money, RESULT_FIELD, SCOPE};

#[derive(Debug)]
pub struct Draft {
    pub activity_id: Option<String>,
    pub resource_id: String,
    pub enabled: bool,
    pub currency: String,
    pub amount: String,
    pub dated_report: Option<Result<sam_domain::dated_costs::DatedCostReport, String>>,
    pub dated_present: bool,
    /// The saved currency dictionary when one is in use: the currency is then chosen from it and checked against it.
    pub dictionary: Option<sam_domain::currencies::Dictionary>,
}
impl Draft {
    pub fn new(activity_id: Option<String>, resource_id: String, money: Option<Money>) -> Self {
        Self {
            activity_id,
            resource_id,
            enabled: money.is_some(),
            currency: money
.as_ref()
.map(|m| m.currency.clone())
.unwrap_or_default(),
            amount: money.map(|m| m.amount).unwrap_or_default(),
            dated_report: None,
            dated_present: false,
            dictionary: None,
        }
    }
}
/// A cost or price in the user's Currency format (fmtsweep), or "Not entered / unknown".
pub fn label(m: Option<&Money>) -> String {
    crate::rate_display::money_or(m, "Not entered / unknown")
}
pub fn form(ui: &mut egui::Ui, d: &mut Draft) -> (Option<Command>, bool) {
    let actual = d.activity_id.is_some();
    crate::theme::heading(ui, if actual {
        "Assignment Costs"
    } else {
        "Resource Units & Prices"
    });
    ui.label(trs(format!("Resource: {}", d.resource_id)));
    if let Some(a) = &d.activity_id {
        ui.label(trs(format!("Activity: {a}")));
    }
    if d.dated_report.is_some() {
        ui.small(tr("Edit historical actual separately. The dated estimate below uses current project inputs, not this change."));
    } else {
        ui.label(told(SCOPE));
    }
    if !actual && d.dated_present {
        ui.colored_label(
            CRITICAL,
            tr("Clear dated prices and Apply in Edit Dated Prices before entering a flat price."),
);
    }
    ui.checkbox(
        &mut d.enabled,
        if actual {
            tr("Store explicit historical Actual cost")
        } else {
            tr("Store flat price per hour")
        },
);
    crate::layout::form_grid("cost-fields").show(ui, |ui| {
        for (title, value) in [
            ("Currency", &mut d.currency),
            (
                if actual {
                    "Actual cost"
                } else {
                    "Price per hour"
                },
                &mut d.amount,
),
        ] {
            let l = ui.label(told(title));
            if let (Some(dictionary), "Currency") = (&d.dictionary, title) {
                ui.add_enabled_ui(d.enabled, |ui| {
                    egui::ComboBox::from_id_salt("cost-currency")
.selected_text(word(value.clone()))
.width(crate::kit::within(ui, 240.))
.show_ui(ui, |ui| {
                            for c in &dictionary.currencies {
                                ui.selectable_value(value, c.id.clone(), format!("{} ({})", c.id, c.name));
                            }
                        })
.response.accessible_name(tr("Currency"))})
.inner
.labelled_by(l.id);
                ui.end_row();
                continue;
            }
            ui.add_enabled_ui(d.enabled, |ui| {
                ui.add_sized([crate::kit::within(ui, 240.), 24.], egui::TextEdit::singleline(value))
            })
.inner
.labelled_by(l.id);
            ui.end_row();
        }
    });
    ui.small(if actual{tr("Enter the total so far, not a rate. This does not change Actual units. Clear the checkbox to remove the cost; a missing cost stays unknown.")}else{tr("This flat price reprices planned and remaining estimates for every assignment on all dates. Actual costs keep their own amount and currency. Clear the checkbox to remove the price.")});
    let money = d.enabled.then(|| Money {
        currency: d.currency.clone(),
        amount: d.amount.clone(),
    });
    let valid = money
.as_ref()
.map(|m| match &d.dictionary {
            Some(dictionary) => m.validate_in(dictionary),
            None => m.validate(),
        })
.transpose();
    if let Err(reason) = &valid {
        ui.colored_label(CRITICAL, told(reason));
    }
    ui.small(if d.dated_report.is_some() {
        tr("Apply sets the actual cost; reopen Costs to recalculate dated estimates. Commit saves.")
    } else {
        tr("Apply makes the changes and clears calculated results; Schedule recalculates. Commit saves.")
    });
    let (mut command, mut close) = (None, false);
    crate::kit::row(ui, |ui| {
        if ui
.add_enabled(
                valid.is_ok() && (actual || !d.dated_present || !d.enabled),
                crate::kit::cmd("Apply"),
)
.clicked()
        {
            command = Some(if let Some(a) = &d.activity_id {
                Command::SetAssignmentActualCost {
                    activity_id: a.clone(),
                    resource_id: d.resource_id.clone(),
                    cost: money,
                }
            } else {
                Command::SetResourcePrice {
                    resource_id: d.resource_id.clone(),
                    price: money,
                }
            });
        }
        close = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
    });
    (command, close)
}
impl App {
    pub fn show_assignment_costs(&self, ui: &mut egui::Ui, activity: &str, resource: &str) {
        let row = self
.session
.as_ref()
.and_then(|s| s.state().calculation.as_ref())
.and_then(|c| c.activities.iter().find(|a| a.key.activity == activity))
.and_then(|a| a.values.get(RESULT_FIELD))
.and_then(|v| serde_json::from_str::<Vec<AssignmentCosts>>(v).ok())
.and_then(|rows| rows.into_iter().find(|r| r.resource_id == resource));
        if let Some(row) = row {
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Calculated costs (exact)"));
            crate::layout::form_grid("calculated-costs").show(ui, |ui| {
                for (title, value) in [
                    ("Planned estimate", row.planned.as_ref()),
                    ("Remaining estimate", row.remaining.as_ref()),
                    ("Historical actual", row.actual.as_ref()),
                    ("At completion", row.at_completion.as_ref()),
                ] {
                    ui.label(told(title));
                    ui.label(label(value));
                    ui.end_row();
                }
            });
            ui.small(told(row.note));
        } else {
            ui.label(tr("Costs not calculated. Run Schedule after editing."));
        }
    }
    pub fn cost_dialog(&mut self, ui: &mut egui::Ui, d: &mut Draft) -> (Option<Command>, bool) {
        let actions = form(ui, d);
        if let Some(activity) = &d.activity_id {
            if let Some(report) = &d.dated_report {
                crate::dated_costs::report(ui, self, report, activity, &d.resource_id);
            } else {
                self.show_assignment_costs(ui, activity, &d.resource_id);
            }
        }
        actions
    }
    pub fn open_cost(
        &mut self,
        activity_id: Option<String>,
        resource_id: String,
        money: Option<Money>,
) {
        let mut draft = Draft::new(activity_id, resource_id, money);
        draft.dictionary = self.currency_dictionary();
        if let Some(s) = &self.session {
            draft.dated_present = s
.document()
.resource_directory
.iter()
.any(|r| r.id == draft.resource_id && !r.dated_prices.is_empty());
            if draft.activity_id.is_some() && draft.dated_present {
                draft.dated_report = Some(match &draft.dictionary {
                    Some(d) => sam_commands::dated_costs_with_dictionary(s.document(), d),
                    None => sam_commands::dated_costs(s.document()),
                });
            }
        }
        self.open_dialog(Dialog::Costs {
            draft: Box::new(draft),
        });
    }
}
