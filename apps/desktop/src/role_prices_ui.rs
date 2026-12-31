//! The Roles window's Prices tab (the standard behaviour: a role's dated Price / Unit 1 to 5 and Max Units/Time, from an effective date).
//! One Save stages the role's whole table as one `EditResourceDetails` command (the same reviewed route as every
//! other role edit); an assignment whose Rate Source is Role follows the saved table (commands::costs).
use crate::lang::{tr, trs};
use crate::grid_role::CellWidth;
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::Command;
use sam_domain::{
    costs::Money,
    resource_details::{Edit, Record, RoleRate},
    workspace::ProjectDocument,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub effective: String,
    pub prices: [String; 5],
    pub max_units: String,
}

#[derive(Debug, Default)]
pub struct State {
    role_id: String,
    rows: Vec<Row>,
    saved: Vec<Row>,
    pub currency: String,
    exists: bool,
    selected: Option<usize>,
}

fn rows_of(rates: &[RoleRate]) -> Vec<Row> {
    rates
.iter()
.map(|rate| {
            let mut prices: [String; 5] = Default::default();
            prices[0] = rate.price_per_hour.amount.clone();
            for (i, other) in rate.other_prices.iter().enumerate().take(4) {
                prices[i + 1] = other.as_ref().map(|m| m.amount.clone()).unwrap_or_default();
            }
            Row { effective: rate.effective.clone(), prices, max_units: rate.max_units_per_hour.clone().unwrap_or_default() }
        })
.collect()
}

/// The table as role rates in one currency; the refusal names the first row that cannot be one.
pub fn rates_of(rows: &[Row], currency: &str) -> Result<Vec<RoleRate>, String> {
    let money = |amount: &str| Money { currency: currency.trim().to_owned(), amount: amount.trim().to_owned() };
    rows.iter()
.enumerate()
.map(|(i, row)| {
            if row.prices[0].trim().is_empty() {
                return Err(format!("Row {}: Price / Unit needs an amount", i + 1));
            }
            let others: Vec<Option<Money>> = row.prices[1..].iter().map(|p| (!p.trim().is_empty()).then(|| money(p))).collect();
            Ok(RoleRate {
                effective: row.effective.trim().to_owned(),
                price_per_hour: money(&row.prices[0]),
                max_units_per_hour: (!row.max_units.trim().is_empty()).then(|| row.max_units.trim().to_owned()),
                other_prices: if others.iter().all(Option::is_none) { Vec::new() } else { others },
            })
        })
.collect()
}

impl State {
    pub fn changed(&self) -> bool {
        self.rows != self.saved
    }
    fn load(&mut self, doc: &ProjectDocument, role_id: &str) {
        if self.role_id == role_id {
            return;
        }
        let rates = sam_domain::resource_details::read(doc)
.unwrap_or_default()
.into_iter()
.find_map(|record| match record {
                Record::RoleRates { role_id: id, rates } if id == role_id => Some(rates),
                _ => None,
            });
        self.exists = rates.is_some();
        let rates = rates.unwrap_or_default();
        self.currency = rates.first().map_or_else(|| "USD".to_owned(), |r| r.price_per_hour.currency.clone());
        self.rows = rows_of(&rates);
        self.saved = self.rows.clone();
        self.role_id = role_id.to_owned();
        self.selected = None;
    }
    /// The command that stores this table: Save (new or replace), or Remove when every row was deleted.
    pub fn command(&self) -> Result<Command, String> {
        if self.rows.is_empty() {
            return Ok(Command::EditResourceDetails { edit: Edit::Remove { key: format!("role-rates:{}", self.role_id) } });
        }
        let rates = rates_of(&self.rows, &self.currency)?;
        Ok(Command::EditResourceDetails {
            edit: Edit::Save { record: Record::RoleRates { role_id: self.role_id.clone(), rates }, replace: self.exists },
        })
    }
}

/// Draw the tab for one role. `command` is set when Save prices is pressed.
pub fn show(ui: &mut egui::Ui, doc: &ProjectDocument, role_id: &str, state: &mut State, ok: bool, command: &mut Option<Command>, error: &mut Option<String>) {
    state.load(doc, role_id);
    let titles = crate::rate_display::rate_types();
    crate::kit::row(ui, |ui| {
        if ui.add_enabled(ok, crate::kit::cmd("Add")).clicked() {
            let effective = state.rows.last().map_or_else(|| doc.input.project.data_date.clone(), |r| r.effective.clone());
            state.rows.push(Row { effective, ..Default::default() });
            state.selected = Some(state.rows.len() - 1);
        }
        if ui.add_enabled(ok && state.selected.is_some_and(|i| i < state.rows.len()), crate::kit::cmd("Delete")).clicked() {
            if let Some(i) = state.selected.take() {
                state.rows.remove(i);
            }
        }
        let label = ui.label(tr("Currency"));
        ui.add(egui::TextEdit::singleline(&mut state.currency).desired_width(60.)).labelled_by(label.id);
        if ui.add_enabled(ok && state.changed(), crate::kit::cmd("Save prices")).clicked() {
            match state.command() {
                Ok(c) => *command = Some(c),
                Err(e) => *error = Some(e),
            }
        }
        if ui.add_enabled(state.changed(), crate::kit::cmd("Discard price changes")).clicked() {
            state.rows = state.saved.clone();
            state.selected = None;
        }
    });
    if state.rows.is_empty() {
        ui.label(tr("This role has no prices."));
    }
    egui::ScrollArea::horizontal().id_salt("role-prices-scroll").show(ui, |ui| {
        crate::layout::table_grid("role-prices-grid").num_columns(7).striped(true).show(ui, |ui| {
            crate::theme::strong(ui, tr("Effective Date"));
            for t in 0..5 {
                crate::theme::strong(ui, titles.get(t).cloned().unwrap_or_default());
            }
            crate::theme::strong(ui, tr("Max Units/Time"));
            ui.end_row();
            for (i, row) in state.rows.iter_mut().enumerate() {
                let on = state.selected == Some(i);
                let fill = crate::file_grid::RowFill::begin(ui);
                crate::kit::row(ui, |ui| {
                    if fill.cell(ui, on, format!("{}", i + 1)).clicked() {
                        state.selected = Some(i);
                    }
                    ui.add_enabled(ok, egui::TextEdit::singleline(&mut row.effective).cell_width(120.))
.accessible_name(trs(format!("Effective Date, row {}", i + 1)));
                });
                for (t, price) in row.prices.iter_mut().enumerate() {
                    ui.add_enabled(ok, egui::TextEdit::singleline(price).cell_width(70.))
.accessible_name(trs(format!("{}, row {}", titles.get(t).cloned().unwrap_or_default(), i + 1)));
                }
                ui.add_enabled(ok, egui::TextEdit::singleline(&mut row.max_units).cell_width(70.))
.accessible_name(trs(format!("Max Units/Time, row {}", i + 1)));
                ui.end_row();
            }
        }).as_grid(ui, "Role Prices");
    });
    ui.small(tr("Effective Date is YYYY-MM-DD HH:MM, ascending. A price applies from its date until the next row. An assignment whose Rate Source is Role is priced from these rows, never from its resource's."));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_become_one_currency_role_rates_and_empty_other_prices_stay_unpriced() {
        let rows = vec![
            Row { effective: "2027-04-01 08:00".into(), prices: ["110".into(), "".into(), "".into(), "".into(), "".into()], max_units: "".into() },
            Row { effective: "2027-04-12 08:00".into(), prices: ["150".into(), "160".into(), "".into(), "".into(), "".into()], max_units: "2".into() },
        ];
        let rates = rates_of(&rows, "USD").unwrap();
        assert_eq!(rates[0].price_per_hour.amount, "110");
        assert!(rates[0].other_prices.is_empty());
        assert_eq!(rates[1].other_prices.len(), 4);
        assert_eq!(rates[1].other_prices[0].as_ref().unwrap().amount, "160");
        assert!(rates[1].other_prices[1].is_none());
        assert_eq!(rates[1].max_units_per_hour.as_deref(), Some("2"));
        assert_eq!(rows_of(&rates), rows);
        assert!(rates_of(&[Row::default()], "USD").is_err(), "a blank price is refused");
    }
}
