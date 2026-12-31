//! Project > Expenses: The standard Expenses window, one table of every expense of the open project with the
//! activity each belongs to and the standard columns (Activity ID, Activity Name, Expense Item, Expense Category, Cost Account,
//! Vendor, Accrual Type, Price/Unit, Budgeted Units, Budgeted Cost, Actual Cost, Remaining Cost, At Completion Cost),
//! a Totals row, click-a-header sorting and a filter box. It reads the committed expense report
//! (`Session::expense_report`), so the figures are the ones the Activity Expense Report and the export carry; editing
//! stays on each activity's Expenses tab, and Report... opens the full report.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_domain::expenses::{ExpenseReport, AccrualType};

/// The standard column captions, left to right.
pub(crate) const COLUMNS: [&str; 13] = [
    "Activity ID", "Activity Name", "Expense Item", "Expense Category", "Cost Account", "Vendor", "Accrual Type",
    "Price/Unit", "Budgeted Units", "Budgeted Cost", "Actual Cost", "Remaining Cost", "At Completion Cost",
];
/// The columns that hold money (the Totals row sums the last four, which share one currency or show Mixed).
const FIRST_NUMBER: usize = 7;

/// The open window: the report as read, the sort and the filter text.
pub(crate) struct ExpensesWindow {
    report: Result<ExpenseReport, String>,
    sort: Option<(usize, bool)>,
    filter: String,
}

/// An amount in the user's Currency format (fmtsweep).
fn money(m: Option<&sam_domain::costs::Money>) -> String {
    crate::rate_display::money_or(m, "")
}

/// Every expense of the report as one row of text per [`COLUMNS`].
pub(crate) fn table_rows(report: &ExpenseReport, doc: &sam_domain::workspace::ProjectDocument) -> Vec<Vec<String>> {
    rows_with(report, doc, &money)
}

/// The same rows with every amount as plain "USD 12.50" text, whatever the user's Currency format: the Totals row adds
/// these exactly (a "$12.50" cell has no currency to compare).
fn plain_rows(report: &ExpenseReport, doc: &sam_domain::workspace::ProjectDocument) -> Vec<Vec<String>> {
    rows_with(report, doc, &|m| m.map_or_else(String::new, |m| format!("{} {}", m.currency, m.amount)))
}

fn rows_with(report: &ExpenseReport, doc: &sam_domain::workspace::ProjectDocument, money: &dyn Fn(Option<&sam_domain::costs::Money>) -> String) -> Vec<Vec<String>> {
    report.rows.iter().map(|row| {
        let e = &row.input;
        vec![
            e.activity_id.clone(),
            doc.activity_names.get(&e.activity_id).cloned().unwrap_or_default(),
            e.name.clone(),
            row.category_name.clone().unwrap_or_default(),
            crate::cost_accounts::label(doc, e.cost_account.as_ref()),
            e.vendor.clone(),
            e.accrual_type.map_or_else(String::new, |a: AccrualType| a.label().to_owned()),
            money(e.price_per_unit.as_ref()),
            e.planned_units.clone().unwrap_or_default(),
            money(row.planned.as_ref()),
            money(e.actual_cost.as_ref()),
            money(e.remaining_cost.as_ref()),
            money(row.at_completion.as_ref()),
        ]
    }).collect()
}

/// The number at the front of a money cell ("USD 12.50" gives 12.5), for sorting.
fn number(cell: &str) -> Option<f64> {
    // "USD 12.50", "$12.50" and "1,000.50" all read as their number.
    cell.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect::<String>().parse().ok()
}

/// Rows containing `filter` (any cell, case-insensitive), ordered by a click-sorted column.
pub(crate) fn arrange(rows: &[Vec<String>], filter: &str, sort: Option<(usize, bool)>) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    let mut keep: Vec<usize> = (0..rows.len())
.filter(|&i| needle.is_empty() || rows[i].iter().any(|c| c.to_lowercase().contains(&needle)))
.collect();
    if let Some((col, descending)) = sort {
        keep.sort_by(|&a, &b| {
            let ord = if col >= FIRST_NUMBER {
                number(&rows[a][col]).partial_cmp(&number(&rows[b][col])).unwrap_or(std::cmp::Ordering::Equal)
            } else {
                rows[a][col].to_lowercase().cmp(&rows[b][col].to_lowercase())
            };
            if descending { ord.reverse() } else { ord }
        });
    }
    keep
}

/// The Totals row's four cost cells (Budgeted, Actual, Remaining, At Completion) over `shown` rows: exact decimal
/// sums, "Mixed" when the rows carry more than one currency, blank when no row has a value.
pub(crate) fn totals(rows: &[Vec<String>], shown: &[usize]) -> Vec<String> {
    (9..13).map(|col| {
        let mut currency: Option<&str> = None;
        let mut sum = "0".to_owned();
        let mut any = false;
        for &i in shown {
            let cell = rows[i][col].as_str();
            let Some((cur, amount)) = cell.split_once(' ') else { continue };
            match currency {
                None => currency = Some(cur),
                Some(c) if c != cur => return "Mixed".to_owned(),
                _ => {}
            }
            match sam_domain::costs::sum(&sum, amount) {
                Ok(s) => { sum = s; any = true; }
                Err(_) => return "Unknown".to_owned(),
            }
        }
        if any { format!("{} {}", currency.unwrap_or(""), sum) } else { String::new() }
    }).collect()
}

impl App {
    /// Project > Expenses.
    pub(crate) fn open_expenses_window(&mut self) {
        let Some(s) = &self.session else { return };
        self.expenses_window = Some(ExpensesWindow { report: s.expense_report().map_err(|e| e.to_string()), sort: None, filter: String::new() });
    }

    /// The open window's expenses read again after any change to the project (edit_rules.rs rule 4).
    pub(crate) fn refresh_expenses_window(&mut self) {
        if let (Some(w), Some(s)) = (&mut self.expenses_window, &self.session) {
            w.report = s.expense_report().map_err(|e| e.to_string());
        }
    }

    /// Draws the Expenses window while it is open (called once a frame).
    pub(crate) fn show_expenses_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.expenses_window.take() else { return };
        let (mut close, mut refresh, mut report) = (false, false, false);
        let rows = match (&w.report, &self.session) {
            (Ok(r), Some(s)) => table_rows(r, s.document()),
            _ => Vec::new(),
        };
        let shown = arrange(&rows, &w.filter, w.sort);
        let plain = match (&w.report, &self.session) {
            (Ok(r), Some(s)) => plain_rows(r, s.document()),
            _ => Vec::new(),
        };
        // The Totals row in the user's Currency format: "USD 20" for one currency, "Mixed" for several.
        let totals: Vec<String> = totals(&plain, &shown).into_iter().map(|t| match t.split_once(' ') {
            Some((currency, amount)) if t != "Mixed" => crate::rate_display::money(currency, amount),
            _ => t,
        }).collect();
        let modal = crate::theme::Modal::new(egui::Id::new("compat-expenses-window")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 980_f32.min(ui.ctx().content_rect().width() - 90.));
            crate::theme::heading(ui, "Expenses");
            match &w.report {
                Err(e) => { ui.colored_label(crate::theme::CRITICAL, told(e.as_str())); }
                Ok(r) => { ui.label(trs(format!("{} | Data Date {}", r.project_id, crate::gantt::display_date_time(&r.data_date, false)))); }
            }
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Filter"));
                ui.add(egui::TextEdit::singleline(&mut w.filter).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id);
                ui.weak(trs(format!("{} of {} expenses", shown.len(), rows.len())));
            });
            let height = (ui.ctx().content_rect().height() - 300.).clamp(120., 420.);
            egui::ScrollArea::both().id_salt("expenses-window-rows").max_height(height).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
                crate::layout::table_grid("expenses-window").striped(true).num_columns(COLUMNS.len()).show(ui, |ui| {
                    for (c, name) in COLUMNS.iter().enumerate() {
                        // The sorted column carries a drawn caret (down: descending), never a glyph.
                        let text = egui::RichText::new(crate::lang::tr(name)).family(crate::theme::semibold_family());
                        let button = match w.sort { Some((s, d)) if s == c => egui::Button::new((text, crate::theme::caret_atom(d))), _ => egui::Button::new(text) };
                        if ui.add(button.frame(false)).clicked() {
                            w.sort = match w.sort { Some((s, false)) if s == c => Some((c, true)), Some((s, true)) if s == c => None, _ => Some((c, false)) };
                        }
                    }
                    ui.end_row();
                    for &i in &shown {
                        for (c, cell) in rows[i].iter().enumerate() {
                            if c >= FIRST_NUMBER { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(cell)); } else { ui.label(cell); }
                        }
                        ui.end_row();
                    }
                    if !shown.is_empty() {
                        crate::theme::strong(ui, tr("Totals"));
                        for _ in 1..9 { ui.label(""); }
                        for t in &totals { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| crate::theme::strong(ui, told(t))); }
                        ui.end_row();
                    }
                });
                if rows.is_empty() && w.report.is_ok() { ui.label(tr("No expenses recorded.")); }
            });
            crate::kit::rule(ui);
            crate::kit::row(ui, |ui| {
                refresh = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Refresh"), crate::kit::cmd("Refresh")).clicked();
                report = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Report..."), crate::kit::cmd("Report...")).clicked();
                close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
            });
        });
        close |= crate::kit::dismissed(&modal);
        if refresh { self.expenses_window = Some(w); self.open_expenses_window(); return; }
        if close { return; }
        self.expenses_window = Some(w);
        if report { self.expenses_window = None; self.open_expense_report(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, budget: &str, actual: &str) -> Vec<String> {
        let mut r = vec![String::new(); COLUMNS.len()];
        r[0] = id.into();
        r[9] = budget.into();
        r[10] = actual.into();
        r
    }

    #[test]
    fn totals_add_exactly_and_say_mixed_for_two_currencies() {
        let rows = vec![row("A1", "USD 10.10", "USD 1"), row("A2", "USD 0.20", ""), row("A3", "", "")];
        let t = totals(&rows, &[0, 1, 2]);
        assert_eq!(t[0], "USD 10.3");
        assert_eq!(t[1], "USD 1");
        assert_eq!(t[2], "");
        let mixed = vec![row("A1", "USD 1", ""), row("A2", "EUR 1", "")];
        assert_eq!(totals(&mixed, &[0, 1])[0], "Mixed");
    }

    #[test]
    fn filter_keeps_matching_rows_and_money_columns_sort_by_number() {
        let rows = vec![row("A1", "USD 9", ""), row("B2", "USD 10", ""), row("A3", "USD 2", "")];
        assert_eq!(arrange(&rows, "a", None), vec![0, 2]);
        assert_eq!(arrange(&rows, "", Some((9, false))), vec![2, 0, 1]);
        assert_eq!(arrange(&rows, "", Some((9, true))), vec![1, 0, 2]);
        assert_eq!(arrange(&rows, "", Some((0, true))), vec![1, 2, 0]);
    }
}
