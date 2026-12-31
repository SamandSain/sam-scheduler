//! Assignment pricing editor (RESOURCES-008): the price type (1 to 5) that prices the assignment, an optional price
//! of its own that overrides the resource's rates, the assignment's overtime factor and its actual overtime hours.
//! Pricing and overtime fields are staged together in a single reviewed change.
use crate::lang::{told, tr, trs, word};
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{assignments::ResourceAssignment, costs::Money};

/// The standard Rate Source on an assignment: the resource's own prices, a role's prices, or a price typed on the assignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateSource {
    Resource,
    Role,
    Override,
}

#[derive(Debug)]
pub struct Draft {
    pub source: RateSource,
    /// The role that prices the assignment when the source is Role, and the roles that have prices to choose from.
    pub role: String,
    pub roles: Vec<(String, String)>,
    pub activity_id: String,
    pub resource_id: String,
    pub price_type: u8,
    pub override_on: bool,
    pub currency: String,
    pub amount: String,
    pub factor: String,
    pub overtime_hours: String,
}

pub fn form(ui: &mut egui::Ui, d: &mut Draft) -> (Vec<Command>, bool) {
    crate::theme::heading(ui, "Assignment Pricing");
    ui.label(trs(format!("Activity {} / Resource {}", d.activity_id, d.resource_id)));
    ui.small(tr("The price type picks which of the resource's prices applies to this assignment each working hour. An override price replaces the rates on every date. An empty price type means unknown, not zero."));
    crate::kit::row(ui, |ui| {
        // The standard Rate Type list: Admin Preferences' five titles, Price / Unit to Price / Unit5 by default.
        let titles = crate::rate_display::rate_types();
        let title = |t: u8| titles.get(usize::from(t.clamp(1, 5)) - 1).cloned().unwrap_or_default();
        let label = ui.label(tr("Rate Type"));
        egui::ComboBox::from_id_salt("assignment-price-type")
.selected_text(told(title(d.price_type)))
.show_ui(ui, |ui| {
                for t in 1..=5u8 {
                    ui.selectable_value(&mut d.price_type, t, told(title(t)));
                }
            })
.response
.labelled_by(label.id);
    });
    // The standard Rate Source.
    crate::kit::row(ui, |ui| {
        ui.label(tr("Rate Source"));
        ui.selectable_value(&mut d.source, RateSource::Resource, tr("Resource"));
        ui.add_enabled_ui(!d.roles.is_empty(), |ui| ui.selectable_value(&mut d.source, RateSource::Role, tr("Role")))
.response
.on_disabled_hover_text(tr("Enter prices for a role in Enterprise > Roles > Prices first."));
        ui.selectable_value(&mut d.source, RateSource::Override, tr("Override"));
    });
    d.override_on = d.source == RateSource::Override;
    if d.source == RateSource::Role {
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Role"));
            let shown = d.roles.iter().find(|(id, _)| *id == d.role).map_or_else(|| "Choose a role".to_owned(), |(id, name)| format!("{id} | {name}"));
            egui::ComboBox::from_id_salt("assignment-rate-role")
.selected_text(word(shown))
.show_ui(ui, |ui| {
                    for (id, name) in &d.roles {
                        ui.selectable_value(&mut d.role, id.clone(), format!("{id} | {name}"));
                    }
                })
.response
.labelled_by(label.id);
        });
        ui.small(tr("The role's dated prices price this assignment, never the resource's."));
    }
    ui.add_enabled_ui(d.override_on, |ui| {
        crate::kit::row(ui, |ui| {
            let currency = ui.label(tr("Currency"));
            ui.add_sized([70., 24.], egui::TextEdit::singleline(&mut d.currency)).labelled_by(currency.id);
            let amount = ui.label(tr("Override price per hour"));
            ui.add_sized([crate::kit::within(ui, 120.), 24.], egui::TextEdit::singleline(&mut d.amount)).labelled_by(amount.id);
        });
    });
    crate::kit::rule(ui);
    crate::kit::row(ui, |ui| {
        let factor = ui.label(tr("Overtime factor"));
        ui.add_sized([80., 24.], egui::TextEdit::singleline(&mut d.factor)).labelled_by(factor.id);
        let hours = ui.label(tr("Actual overtime hours"));
        ui.add_sized([90., 24.], egui::TextEdit::singleline(&mut d.overtime_hours)).labelled_by(hours.id);
    });
    ui.small(tr("Overtime cost = overtime hours x the average daily price over the actual period x the overtime factor. A blank factor gives no overtime cost. Recalculate Assignment Costs copies the resource's factor here. Leave a box empty to clear it."));
    let (mut commands, mut cancel) = (Vec::new(), false);
    crate::kit::row(ui, |ui| {
        if ui.add(crate::kit::cmd("Apply")).clicked() {
            let blank = |s: &str| s.trim().is_empty();
            commands.push(Command::SetAssignmentPricing {
                activity_id: d.activity_id.clone(),
                resource_id: d.resource_id.clone(),
                price_type: d.price_type,
                override_price_per_hour: d.override_on.then(|| Money {
                    currency: d.currency.trim().to_string(),
                    amount: d.amount.trim().to_string(),
                }),
                rate_role: (d.source == RateSource::Role && !d.override_on).then(|| d.role.clone()).filter(|r| !r.is_empty()),
            });
            commands.push(Command::SetOvertimeFactor {
                resource_id: d.resource_id.clone(),
                activity_id: Some(d.activity_id.clone()),
                factor: (!blank(&d.factor)).then(|| d.factor.trim().to_string()),
            });
            commands.push(Command::SetAssignmentOvertimeHours {
                activity_id: d.activity_id.clone(),
                resource_id: d.resource_id.clone(),
                hours: (!blank(&d.overtime_hours)).then(|| d.overtime_hours.trim().to_string()),
            });
        }
        cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
    });
    (commands, cancel)
}

impl App {
    pub fn open_assignment_pricing(&mut self, activity_id: &str, resource_id: &str) {
        let Some(doc) = self.session.as_ref().map(|s| s.document()) else { return };
        let assignment = doc
.input
.activities
.iter()
.find(|a| a.id == activity_id)
.and_then(|a| {
                a.resources
.iter()
.filter_map(|v| ResourceAssignment::read(v).ok())
.find(|r| r.resource_id == resource_id)
            });
        let Some(assignment) = assignment else { return };
        let resource_currency = doc
.resource_directory
.iter()
.find(|r| r.id == resource_id)
.and_then(|r| {
                r.flat_price_per_hour
.as_ref()
.or_else(|| r.dated_prices.first().map(|p| &p.price_per_hour))
.map(|m| m.currency.clone())
            })
.unwrap_or_default();
        let pricing = assignment.pricing.clone().unwrap_or_default();
        let roles: Vec<(String, String)> = sam_domain::resource_details::role_rows(doc)
.map(|rows| rows.into_iter().filter(|r| r.rate_count > 0).map(|r| (r.id, r.name)).collect())
.unwrap_or_default();
        let source = if pricing.override_price_per_hour.is_some() {
            RateSource::Override
        } else if pricing.rate_role.is_some() {
            RateSource::Role
        } else {
            RateSource::Resource
        };
        let (override_on, currency, amount) = match &pricing.override_price_per_hour {
            Some(m) => (true, m.currency.clone(), m.amount.clone()),
            None => (false, resource_currency, String::new()),
        };
        self.open_dialog(Dialog::AssignmentPricing {
            draft: Box::new(Draft {
                source,
                role: pricing.rate_role.clone().unwrap_or_default(),
                roles,
                activity_id: activity_id.into(),
                resource_id: resource_id.into(),
                price_type: pricing.price_type,
                override_on,
                currency,
                amount,
                factor: assignment.overtime_factor.clone().unwrap_or_default(),
                overtime_hours: assignment.actual_overtime_units_hours.clone().unwrap_or_default(),
            }),
        });
    }
}
