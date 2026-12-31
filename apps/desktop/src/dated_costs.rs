use crate::lang::{told, tr, trs};
use crate::theme::HintResponse;
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    costs::Money,
    dated_costs::{DatedCostReport, DatedPrice, ExactMoney},
};

#[derive(Debug)]
pub struct Draft {
    pub resource_id: String,
    pub rows: Vec<DatedPrice>,
    pub flat_present: bool,
    pub mspdi_rates: Option<sam_domain::mspdi::RateSheet>,
}

pub fn form(ui: &mut egui::Ui, d: &mut Draft) -> (Option<Command>, bool) {
    if let Some(sheet) = &mut d.mspdi_rates {
        return mspdi_form(ui, &d.resource_id, sheet);
    }
    crate::theme::heading(ui, "Dated Resource Prices");
    ui.label(trs(format!("Resource: {}", d.resource_id)));
    ui.small(tr("Remaining work only; actuals stay fixed. One currency, each date later than the one before, on a whole hour (YYYY-MM-DD HH:00). Each price starts at its date and hour."));
    if d.flat_present {
        ui.colored_label(
            CRITICAL,
            tr("Clear the flat price in Edit Price and Apply before entering dated prices."),
);
    }
    let mut remove = None;
    egui::ScrollArea::both()
.id_salt("dated-price-rows")
.max_height(210.)
.show(ui, |ui| {
            crate::layout::table_grid("dated-price-fields").striped(true)
.show(ui, |ui| {
                    // The five price columns carry Admin Preferences > Rate Types' titles (lists them wherever a rate type shows).
                    let rate_titles = crate::rate_display::rate_types();
                    crate::theme::strong(ui, tr("Effective date"));
                    crate::theme::strong(ui, tr("Currency"));
                    for title in &rate_titles {
                        crate::theme::strong(ui, told(title));
                    }
                    crate::theme::strong(ui, tr("Max Units/Time"));
                    crate::theme::strong(ui, "");
                    ui.end_row();
                    for (i, row) in d.rows.iter_mut().enumerate() {
                        ui.vertical(|ui| {
                            crate::kit::set_min_width(ui, 185.);
                            let caption = format!("Effective date {}", i + 1);
                            let label = ui.small(told(&caption));
                            ui.add(crate::date_picker::DateEdit::new(&mut row.effective, crate::date_picker::Kind::DateTime).name(&caption).width(185.))
.labelled_by(label.id);
                        });
                        for (title, text, width) in [
                            ("Currency", &mut row.price_per_hour.currency, 80.),
                            ("Price per hour", &mut row.price_per_hour.amount, 140.),
                        ] {
                            ui.vertical(|ui| {
                                crate::kit::set_min_width(ui, width);
                                let label = ui.small(format!("{title} {}", i + 1));
                                ui.add_sized([width, 24.], egui::TextEdit::singleline(text))
.labelled_by(label.id);
                            });
                        }
                        // Price types 2 to 5 (blank leaves the type unpriced at this date; same currency as price 1).
                        let currency = row.price_per_hour.currency.clone();
                        let mut others: Vec<String> = (0..4)
.map(|k| row.other_prices.get(k).and_then(Option::as_ref).map(|m| m.amount.clone()).unwrap_or_default())
.collect();
                        for (k, text) in others.iter_mut().enumerate() {
                            ui.vertical(|ui| {
                                crate::kit::set_min_width(ui, 110.);
                                let label = ui.small(trs(format!("Price {} of row {}", k + 2, i + 1)));
                                ui.add_sized([crate::kit::within(ui, 110.), 24.], egui::TextEdit::singleline(text)).labelled_by(label.id);
                            });
                        }
                        row.other_prices = others
.into_iter()
.map(|amount| (!amount.trim().is_empty()).then(|| Money { currency: currency.clone(), amount }))
.collect();
                        while row.other_prices.last().is_some_and(Option::is_none) {
                            row.other_prices.pop();
                        }
                        // Max Units/Time (h/h) of this row: every row states it or none; blank clears it.
                        let mut max = row.max_units_per_hour.clone().unwrap_or_default();
                        ui.vertical(|ui| {
                            crate::kit::set_min_width(ui, 110.);
                            let label = ui.small(trs(format!("Max Units/Time of row {}", i + 1)));
                            ui.add_sized([crate::kit::within(ui, 110.), 24.], egui::TextEdit::singleline(&mut max)).labelled_by(label.id);
                        });
                        row.max_units_per_hour = (!max.trim().is_empty()).then(|| max.trim().to_string());
                        if ui.button(trs(format!("Remove {}", i + 1))).clicked() {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                });
        });
    if let Some(i) = remove {
        d.rows.remove(i);
    }
    crate::kit::row(ui, |ui| {
        if ui.add(crate::kit::cmd("Add price row")).clicked() {
            let currency = d
.rows
.first()
.map(|r| r.price_per_hour.currency.clone())
.unwrap_or_default();
            d.rows.push(DatedPrice::single(
                String::new(),
                Money {
                    currency,
                    amount: String::new(),
                },
));
        }
        if ui.add(crate::kit::cmd("Clear dated prices")).clicked() {
            d.rows.clear();
        }
    });
    if d.rows.is_empty() {
        ui.label(tr("No dated prices. Apply explicitly clears the stored table."));
    }
    ui.small(tr("Apply changes this entire table; Commit saves it. To switch to flat pricing, clear this table and Apply, then Edit Price. Cancel discards your changes."));
    let (mut command, mut cancel) = (None, false);
    crate::kit::row(ui, |ui| {
        if ui
.add_enabled(
                !d.flat_present || d.rows.is_empty(),
                crate::kit::cmd("Apply"),
)
.clicked()
        {
            command = Some(Command::SetDatedResourcePrices {
                resource_id: d.resource_id.clone(),
                prices: d.rows.clone(),
            });
        }
        cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
    });
    (command, cancel)
}

fn mspdi_form(ui: &mut egui::Ui, resource: &str, sheet: &mut sam_domain::mspdi::RateSheet) -> (Option<Command>, bool) {
    crate::theme::heading(ui, "Microsoft Project Rate Tables");
    ui.label(format!("{resource} ({})", sheet.currency));
    ui.small(tr("Use YYYY-MM-DDTHH:MM:SS for dates. Rate format 2 is hourly. Blank fields omit the corresponding XML values."));
    let mut remove = None;
    egui::ScrollArea::both().id_salt("mspdi-rate-tables").max_height(310.).show(ui, |ui| {
        ui.collapsing(tr("Default rates and per-use charge"), |ui| {
            rate_fields(ui, &mut sheet.standard, &mut sheet.standard_format, &mut sheet.overtime,
                &mut sheet.overtime_format, &mut sheet.per_use);
        });
        for (index, row) in sheet.rows.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                let label = format!("Table {} - {}", char::from(b'A' + row.table.min(4)), row.from.as_deref().unwrap_or("No start date"));
                ui.collapsing(told(label), |ui| {
                    egui::ComboBox::from_id_salt("table")
.selected_text(char::from(b'A' + row.table.min(4)).to_string())
.show_ui(ui, |ui| for index in 0..5 {
                            ui.selectable_value(&mut row.table, index, char::from(b'A' + index).to_string());
                        }).response.accessible_name(tr("Cost table"));
                    optional_rate_date(ui, "Effective from", &mut row.from);
                    optional_rate_date(ui, "Effective to", &mut row.to);
                    rate_fields(ui, &mut row.standard, &mut row.standard_format, &mut row.overtime,
                        &mut row.overtime_format, &mut row.per_use);
                    if ui.small_button(tr("Remove rate")).clicked() { remove = Some(index); }
                });
            });
        }
    });
    if let Some(index) = remove { sheet.rows.remove(index); }
    if ui.add(crate::kit::cmd("Add rate")).clicked() {
        sheet.rows.push(sam_domain::mspdi::Rate {
            table: 0, from: None, to: None, standard: None, standard_format: Some(2),
            overtime: None, overtime_format: None, per_use: None,
        });
    }
    let (apply, cancel) = crate::dialogs::footer(ui, "Review Rates");
    (apply.then(|| Command::SetMspdiResourceRates { resource_id: resource.into(), sheet: sheet.clone() }), cancel)
}

fn rate_fields(ui: &mut egui::Ui, standard: &mut Option<String>, standard_format: &mut Option<u8>,
    overtime: &mut Option<String>, overtime_format: &mut Option<u8>, per_use: &mut Option<String>) {
    optional_rate_text(ui, "Standard rate", standard);
    optional_rate_format(ui, "Standard rate format", standard_format);
    optional_rate_text(ui, "Overtime rate", overtime);
    optional_rate_format(ui, "Overtime rate format", overtime_format);
    optional_rate_text(ui, "Cost per use", per_use);
}

fn optional_rate_text(ui: &mut egui::Ui, label: &str, value: &mut Option<String>) {
    crate::kit::row(ui, |ui| {
        let label = ui.label(told(label));
        let mut text = value.clone().unwrap_or_default();
        if ui.text_edit_singleline(&mut text).labelled_by(label.id).changed() {
            *value = (!text.is_empty()).then_some(text);
        }
    });
}

/// An optional XML date (YYYY-MM-DDTHH:MM:SS) through the shared date field; blank omits it.
fn optional_rate_date(ui: &mut egui::Ui, label: &str, value: &mut Option<String>) {
    crate::kit::row(ui, |ui| {
        let caption = ui.label(told(label));
        let mut text = value.clone().unwrap_or_default();
        if ui.add(crate::date_picker::DateEdit::new(&mut text, crate::date_picker::Kind::XmlDateTime).name(label)).labelled_by(caption.id).changed() {
            *value = (!text.is_empty()).then_some(text);
        }
    });
}

fn optional_rate_format(ui: &mut egui::Ui, label: &str, format: &mut Option<u8>) {
    crate::kit::row(ui, |ui| {
        let mut specified = format.is_some();
        if ui.checkbox(&mut specified, told(label)).changed() {
            *format = specified.then_some(2);
        }
        if let Some(format) = format { ui.add(egui::DragValue::new(format)); }
    });
}

/// A cost in the user's Currency format (fmtsweep).
fn money(m: Option<&ExactMoney>) -> String {
    crate::rate_display::exact_money_or(m, "Unknown")
}

/// `shown` with the exact value after it when `exact` is a fraction with no exact decimal ("0h (exactly 0.0666…
/// (1/15))"), so the working-hour detail still states every value exactly.
fn with_fraction(shown: String, exact: &str) -> String {
    let text = crate::rate_display::exact(exact.trim_start_matches('-'));
    if text.contains('/') { format!("{shown} (exactly {}{text})", if exact.starts_with('-') { "-" } else { "" }) } else { shown }
}
pub fn report(
    ui: &mut egui::Ui,
    app: &App,
    report: &Result<DatedCostReport, String>,
    activity: &str,
    resource: &str,
) {
    crate::kit::rule(ui);
    crate::theme::strong(ui, tr("Dated remaining costs"));
    let report = match report {
        Ok(r) => r,
        Err(e) => {
            ui.colored_label(CRITICAL, trs(format!("Cost report unavailable: {e}")));
            return;
        }
    };
    let current = app
.session
.as_ref()
.and_then(|s| serde_json::to_vec(s.document()).ok())
.is_some_and(|b| sam_domain::sha256(&b) == report.document_sha256);
    if !current {
        ui.colored_label(
            CRITICAL,
            tr("Inputs changed. Close and reopen Costs; previous results are hidden."),
);
        return;
    }
    ui.small(trs(format!(
        "Data Date {} · Current inputs, ordinary independent CPM; accepted leveling excluded.",
        crate::gantt::display_date_time(&report.data_date, false)
)));
    ui.small(tr("No planned or baseline estimate. Amounts use your Currency format; there is no currency conversion."))
.with_hint(&report.scope);
    let Some(row) = report
.assignments
.iter()
.find(|r| r.activity_id == activity && r.resource_id == resource)
    else {
        ui.label(tr("No calculated assignment in this profile."));
        return;
    };
    crate::layout::form_grid("dated-cost-summary").show(ui, |ui| {
        for (title, value) in [
            ("Remaining estimate", money(row.remaining.as_ref())),
            (
                "Historical actual",
                crate::costs::label(row.actual.as_ref()),
),
            ("At completion", money(row.at_completion.as_ref())),
            (
                "Actual overtime cost",
                row.overtime_factor
.as_ref()
.map(|f| format!("{} (factor {f})", money(row.actual_overtime_cost.as_ref())))
.unwrap_or_else(|| if row.actual_overtime_cost.is_some() { money(row.actual_overtime_cost.as_ref()) } else { "No overtime".into() }),
),
        ] {
            ui.label(told(title));
            ui.label(value);
            ui.end_row();
        }
    });
    ui.small(told(&row.note));
    ui.collapsing(tr("Working-hour detail"), |ui| {
        ui.label(trs(format!("Allocation calendar: {}", row.calendar_id)));
        ui.small(tr("Units, prices and costs in your User Preferences formats. Start included, finish excluded."));
        egui::ScrollArea::both().max_height(110.).show_rows(
            ui,
            22.,
            row.intervals.len(),
            |ui, range| {
                for i in range {
                    let r = &row.intervals[i];
                    // The working hours with their time, units and money in the user's formats (fmtsweep); a value the
                    // format rounds that has no exact decimal keeps its exact fraction beside it (SAM's audit detail).
                    let cost = r.cost.as_ref().map_or_else(|| "Unknown".into(), |m| with_fraction(money(Some(m)), &m.amount));
                    ui.label(format!(
                        "{} → {} | {} | {} /h | {}",
                        crate::rate_display::date_time(&r.start),
                        crate::rate_display::date_time(&r.finish),
                        with_fraction(crate::rate_display::units(&r.units_hours), &r.units_hours),
                        crate::costs::label(r.price_per_hour.as_ref()),
                        cost
));
                }
            },
);
    });
}
impl App {
    pub fn open_dated_prices(&mut self, resource_id: &str) {
        if let Some(r) = self.session.as_ref().and_then(|s| {
            s.document()
.resource_directory
.iter()
.find(|r| r.id == resource_id)
        }) {
            self.open_dialog(Dialog::DatedPrices {
                draft: Box::new(Draft {
                    resource_id: resource_id.into(),
                    rows: r.dated_prices.clone(),
                    flat_present: r.flat_price_per_hour.is_some(),
                    mspdi_rates: r.mspdi_rates.clone(),
                }),
            });
        }
    }
}
