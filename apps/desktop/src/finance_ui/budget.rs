//! Budget and Spending tab: project and WBS budgets and the dated spending plan. The forms for
//! `Kind::Budget` and `Kind::Spending` and the tab's list. Edited by the budget bundle only.
use crate::lang::{tr, trs};
use super::{Draft, Kind, Removal, View, edit_button, money_text, option_money, optional, total_text};
use eframe::egui;
use sam_domain::{
    costs::Money,
    finance::{Record, Scope},
    finance_budget::LogStatus,
};

fn status_text(s: LogStatus) -> &'static str {
    match s {
        LogStatus::Pending => "pending",
        LogStatus::Approved => "approved",
        LogStatus::Rejected => "rejected",
    }
}
fn status_from(text: &str) -> LogStatus {
    match text {
        "approved" => LogStatus::Approved,
        "rejected" => LogStatus::Rejected,
        _ => LogStatus::Pending,
    }
}
/// Starting values of a new draft: (field index, value).
pub(super) fn defaults(kind: Kind) -> Vec<(usize, &'static str)> {
    match kind {
        Kind::Budget => vec![(0, "project")],
        Kind::Spending | Kind::Benefit => vec![(1, "project")],
        Kind::BudgetLog => vec![(1, "project"), (5, "pending")],
        Kind::Spread => vec![(0, "project")],
        _ => vec![],
    }
}

fn scope_text(scope: &Scope) -> String {
    scope.key()
}
fn scope_from(text: &str) -> Scope {
    match text.strip_prefix("wbs:") {
        Some(id) => Scope::Wbs { id: id.to_string() },
        None => Scope::Project,
    }
}
fn scope_words(scope: &Scope) -> String {
    match scope {
        Scope::Project => "Project".into(),
        Scope::Wbs { id } => format!("WBS {id}"),
    }
}

pub(super) fn labels(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Budget => &["Budget scope", "Original currency", "Original amount", "Current currency", "Current amount"],
        Kind::Spending => &["Spending ID", "Spending scope", "Spending date (YYYY-MM-DD)", "Spending currency", "Spending amount", "Financial period"],
        Kind::BudgetLog => &["Change ID", "Change scope", "Change date (YYYY-MM-DD)", "Change currency", "Change amount (minus for a decrease)", "Change status", "Responsible", "Reason"],
        Kind::Spread => &["Spread scope", "Financial calendar", "First period", "Last period"],
        Kind::Benefit => &["Benefit ID", "Benefit scope", "Benefit date (YYYY-MM-DD)", "Benefit currency", "Benefit amount", "Financial period"],
        _ => &[],
    }
}
/// Fields that choose among existing records rather than take typed text.
pub(super) fn is_choice(kind: Kind, i: usize) -> bool {
    matches!((kind, i), (Kind::Budget, 0) | (Kind::Spending | Kind::Benefit, 1 | 5) | (Kind::BudgetLog, 1 | 5) | (Kind::Spread, 0..=3))
}
/// Fields that name the record; they stay fixed while an existing record is edited.
pub(super) fn is_key(kind: Kind, i: usize) -> bool {
    matches!((kind, i), (Kind::Spending | Kind::Benefit, 0) | (Kind::Budget, 0) | (Kind::BudgetLog, 0) | (Kind::Spread, 0))
}
pub(super) fn save_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Budget => "Save budget",
        Kind::BudgetLog => "Save budget change",
        Kind::Spread => "Save budget spread",
        Kind::Benefit => "Save benefit",
        _ => "Save spending",
    }
}
pub(super) fn title(kind: Kind, replace: bool) -> &'static str {
    match (kind, replace) {
        (Kind::Budget, false) => "Add project or WBS budget",
        (Kind::Budget, true) => "Edit project or WBS budget",
        (Kind::BudgetLog, false) => "Add budget change log entry",
        (Kind::BudgetLog, true) => "Edit budget change log entry",
        (Kind::Spread, false) => "Add budget spread",
        (Kind::Spread, true) => "Edit budget spread",
        (Kind::Benefit, false) => "Add benefit plan entry",
        (Kind::Benefit, true) => "Edit benefit plan entry",
        (_, false) => "Add spending plan entry",
        (_, true) => "Edit spending plan entry",
    }
}
pub(super) fn hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Budget => "Leave a currency and amount both blank for no value. Budgets are independent estimates, not summed across WBS levels.",
        Kind::BudgetLog => "One signed change to the scope's budget. Only approved entries count toward the current budget shown from the log; pending ones are listed apart and rejected ones are not summed. The entered budgets are never changed by the log.",
        Kind::Spread => "Spreads the scope's current budget over the periods of one calendar from the first to the last period, in proportion to each period's days. The parts add up exactly; the last period takes any remainder. Shown only, not saved as spending.",
        _ => "An entry linked to a period must fall inside that period. The amount is kept exactly as typed.",
    }
}
/// The draft fields of an existing budget or spending record; `None` for any other record.
pub(super) fn fields(r: &Record) -> Option<Vec<String>> {
    let money = |m: &Option<Money>| m.as_ref().map_or_else(|| (String::new(), String::new()), |m| (m.currency.clone(), m.amount.clone()));
    match r {
        Record::Budget { scope, original, current } => {
            let (oc, oa) = money(original);
            let (cc, ca) = money(current);
            Some(vec![scope_text(scope), oc, oa, cc, ca])
        }
        Record::Spending { id, scope, date, amount, period_id } => {
            Some(vec![id.clone(), scope_text(scope), date.clone(), amount.currency.clone(), amount.amount.clone(), period_id.clone().unwrap_or_default()])
        }
        Record::BudgetLog { id, scope, date, currency, amount, status, responsible, reason } => Some(vec![
            id.clone(),
            scope_text(scope),
            date.clone(),
            currency.clone(),
            amount.clone(),
            status_text(*status).into(),
            responsible.clone().unwrap_or_default(),
            reason.clone().unwrap_or_default(),
        ]),
        Record::BudgetSpread { scope, calendar_id, first_period, last_period } => {
            Some(vec![scope_text(scope), calendar_id.clone(), first_period.clone(), last_period.clone()])
        }
        Record::Benefit { id, scope, date, amount, period_id } => {
            Some(vec![id.clone(), scope_text(scope), date.clone(), amount.currency.clone(), amount.amount.clone(), period_id.clone().unwrap_or_default()])
        }
        _ => None,
    }
}
pub(super) fn record(d: &Draft) -> Result<Record, String> {
    let f = &d.fields;
    Ok(match d.kind {
        Kind::Budget => Record::Budget {
            scope: scope_from(&f[0]),
            original: d.money(1, 2, false)?,
            current: d.money(3, 4, false)?,
        },
        Kind::BudgetLog => {
            if f[3].is_empty() || f[4].is_empty() {
                return Err("Enter both a currency and an amount for the change. Nothing was changed.".into());
            }
            Record::BudgetLog {
                id: f[0].clone(),
                scope: scope_from(&f[1]),
                date: f[2].clone(),
                currency: f[3].clone(),
                amount: f[4].clone(),
                status: status_from(&f[5]),
                responsible: optional(&f[6]),
                reason: optional(&f[7]),
            }
        }
        Kind::Spread => Record::BudgetSpread { scope: scope_from(&f[0]), calendar_id: f[1].clone(), first_period: f[2].clone(), last_period: f[3].clone() },
        Kind::Benefit => Record::Benefit {
            id: f[0].clone(),
            scope: scope_from(&f[1]),
            date: f[2].clone(),
            amount: d.money(3, 4, true)?.expect("required"),
            period_id: optional(&f[5]),
        },
        _ => Record::Spending {
            id: f[0].clone(),
            scope: scope_from(&f[1]),
            date: f[2].clone(),
            amount: d.money(3, 4, true)?.expect("required"),
            period_id: optional(&f[5]),
        },
    })
}
pub(super) fn choice_options(kind: Kind, i: usize, v: &View) -> Vec<(String, String)> {
    let mut out = vec![];
    match (kind, i) {
        (Kind::Budget, 0) | (Kind::Spending | Kind::Benefit, 1) | (Kind::BudgetLog, 1) | (Kind::Spread, 0) => {
            out.push(("project".into(), "Project".into()));
            for (id, name) in &v.wbs {
                out.push((format!("wbs:{id}"), format!("WBS {id} | {name}")));
            }
        }
        (Kind::BudgetLog, 5) => {
            for s in [LogStatus::Pending, LogStatus::Approved, LogStatus::Rejected] {
                out.push((status_text(s).into(), s.words().into()));
            }
        }
        (Kind::Spread, 1) => {
            for r in &v.records {
                if let Record::Calendar { id, name, .. } = r {
                    out.push((id.clone(), format!("{id} | {name}")));
                }
            }
        }
        (Kind::Spread, 2 | 3) => {
            for r in &v.records {
                if let Record::Period { id, calendar_id, name, start, end } = r {
                    out.push((id.clone(), format!("{id} | {calendar_id} | {name} | {} to {}", crate::rate_display::date(start), crate::rate_display::date(end))));
                }
            }
        }
        (Kind::Spending | Kind::Benefit, 5) => {
            out.push((String::new(), "(none)".into()));
            for r in &v.records {
                if let Record::Period { id, name, start, end, .. } = r {
                    out.push((id.clone(), format!("{id} | {name} | {} to {}", crate::rate_display::date(start), crate::rate_display::date(end))));
                }
            }
        }
        _ => {}
    }
    out
}

pub(super) fn list(ui: &mut egui::Ui, v: &View, ok: bool, start: &mut Option<Draft>, removal: &mut Option<Removal>) {
    ui.horizontal_wrapped(|ui| {
        if edit_button(ui, ok, "Add Budget…".into()) {
            *start = Some(Draft::new(Kind::Budget, None));
        }
        if edit_button(ui, ok, "Add Spending…".into()) {
            *start = Some(Draft::new(Kind::Spending, None));
        }
        if edit_button(ui, ok, "Add Budget Change…".into()) {
            *start = Some(Draft::new(Kind::BudgetLog, None));
        }
        if edit_button(ui, ok, "Add Budget Spread…".into()) {
            *start = Some(Draft::new(Kind::Spread, None));
        }
        if edit_button(ui, ok, "Add Benefit…".into()) {
            *start = Some(Draft::new(Kind::Benefit, None));
        }
    });
    // FIN-BUDGET-3: the benefit plan beside the spending plan.
    let benefits: Vec<&Record> = v.records.iter().filter(|r| matches!(r, Record::Benefit { .. })).collect();
    if !benefits.is_empty() {
        ui.strong(tr("Benefit plan"));
        for r in benefits {
            if let Record::Benefit { id, scope, date, amount, period_id } = r {
                ui.horizontal_wrapped(|ui| {
                    ui.label(trs(format!("Benefit {id} | {} | {} | {} | Period: {}", scope_words(scope), crate::rate_display::date(date), money_text(amount), period_id.as_deref().unwrap_or("none"))));
                    if edit_button(ui, ok, format!("Edit benefit {id}…")) {
                        *start = Some(Draft::new(Kind::Benefit, Some(r)));
                    }
                    if edit_button(ui, ok, format!("Remove benefit {id}…")) {
                        *removal = Some(Removal { key: r.key(), text: format!("benefit plan entry {id}") });
                    }
                });
            }
        }
        ui.add_space(crate::layout::SP_SM);
    }
    let Some(report) = &v.report else { return };
    ui.strong(tr("Budgets"));
    if report.budgets.is_empty() {
        crate::list_dialog::empty_note(ui, "No budgets yet. Choose Add to enter the first budget.");
    }
    for row in &report.budgets {
        let Some(r) = v.records.iter().find(|r| matches!(r, Record::Budget { scope, .. } if *scope == row.scope)) else { continue };
        let words = scope_words(&row.scope);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(trs(format!("Budget {words}: original {} | current {}", option_money(&row.original), option_money(&row.current))));
            if edit_button(ui, ok, format!("Edit budget {words}…")) {
                *start = Some(Draft::new(Kind::Budget, Some(r)));
            }
            if edit_button(ui, ok, format!("Remove budget {words}…")) {
                *removal = Some(Removal { key: r.key(), text: format!("the budget of {words}") });
            }
        });
        ui.label(trs(format!(
            "Planned spending here: {} | Current budget minus planned spending: {}",
            total_text(&row.direct_spending),
            row.unplanned_budget.as_ref().map_or_else(|| row.notice.clone().unwrap_or_else(|| "not available".into()), |b| crate::rate_display::money(&b.currency, &b.amount))
)));
    }
    ui.add_space(crate::layout::SP_SM);
    ui.strong(tr("Spending plan"));
    ui.small(tr("Amounts are shown in your Currency format (Edit > User Preferences > Currency)."));
    if report.spending.item_count == 0 {
        ui.label(tr("No spending plan entries in this project."));
    } else {
        ui.label(trs(format!("All entries: {}", total_text(&report.spending))));
    }
    for r in &v.records {
        if let Record::Spending { id, scope, date, amount, period_id } = r {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(trs(format!(
                    "Spending {id} | {} | {date} | {} | Period: {}",
                    scope_words(scope),
                    money_text(amount),
                    period_id.as_deref().unwrap_or("none")
)));
                if edit_button(ui, ok, format!("Edit spending {id}…")) {
                    *start = Some(Draft::new(Kind::Spending, Some(r)));
                }
                if edit_button(ui, ok, format!("Remove spending {id}…")) {
                    *removal = Some(Removal { key: r.key(), text: format!("spending entry {id}") });
                }
            });
        }
    }
    if !report.spending_by_period.is_empty() {
        ui.add_space(crate::layout::SP_SM);
        ui.strong(tr("Spending by financial period"));
        for p in &report.spending_by_period {
            ui.label(format!("{}: {}", p.period_id.as_deref().unwrap_or("No period"), total_text(&p.amount)));
        }
    }
    log_list(ui, v, ok, start, removal);
}

/// The budget change log per scope with its entries, and the budget spreads.
fn log_list(ui: &mut egui::Ui, v: &View, ok: bool, start: &mut Option<Draft>, removal: &mut Option<Removal>) {
    let Some(report) = &v.report else { return };
    if !report.budget_log.is_empty() {
        ui.add_space(crate::layout::SP_SM);
        ui.strong(tr("Budget change log"));
        for row in &report.budget_log {
            ui.separator();
            let words = scope_words(&row.scope);
            ui.label(trs(format!(
                "{words}: {} approved, {} pending, {} rejected | Current budget from approved changes: {}{}",
                row.approved_entries,
                row.pending_entries,
                row.rejected_entries,
                row.current_from_log.as_ref().map_or_else(|| row.notice.clone().unwrap_or_else(|| "not available".into()), |c| crate::rate_display::money(&c.currency, &c.amount)),
                match row.matches_entered_current {
                    Some(true) => " (equals the entered current budget)",
                    Some(false) => " (differs from the entered current budget)",
                    None => "",
                }
)));
            for c in &row.by_currency {
                ui.small(trs(format!("{}: approved {} | pending {}", c.currency, crate::rate_display::money(&c.currency, &c.approved), crate::rate_display::money(&c.currency, &c.pending))));
            }
        }
    }
    for r in &v.records {
        if let Record::BudgetLog { id, scope, date, currency, amount, status, responsible, reason } = r {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(trs(format!(
                    "Change {id} | {} | {date} | {currency} {amount} | {} | Responsible: {} | Reason: {}",
                    scope_words(scope),
                    status.words(),
                    responsible.as_deref().unwrap_or("none"),
                    reason.as_deref().unwrap_or("none")
)));
                if edit_button(ui, ok, format!("Edit change {id}…")) {
                    *start = Some(Draft::new(Kind::BudgetLog, Some(r)));
                }
                if edit_button(ui, ok, format!("Remove change {id}…")) {
                    *removal = Some(Removal { key: r.key(), text: format!("budget change {id}") });
                }
            });
        }
    }
    if !report.budget_spreads.is_empty() {
        ui.add_space(crate::layout::SP_SM);
        ui.strong(tr("Budget spreads"));
    }
    for row in &report.budget_spreads {
        ui.separator();
        let words = scope_words(&row.scope);
        let Some(r) = v.records.iter().find(|r| matches!(r, Record::BudgetSpread { scope, .. } if *scope == row.scope)) else { continue };
        ui.horizontal_wrapped(|ui| {
            ui.label(trs(format!(
                "Spread {words}: calendar {} | {} to {} | budget {}",
                row.calendar_id,
                row.first_period,
                row.last_period,
                option_money(&row.basis)
)));
            if edit_button(ui, ok, format!("Edit spread {words}…")) {
                *start = Some(Draft::new(Kind::Spread, Some(r)));
            }
            if edit_button(ui, ok, format!("Remove spread {words}…")) {
                *removal = Some(Removal { key: r.key(), text: format!("the budget spread of {words}") });
            }
        });
        if let Some(n) = &row.notice {
            ui.small(n.clone());
        }
        for p in &row.parts {
            ui.small(trs(format!("{} | {} to {} | {} days | {}", p.period_id, crate::rate_display::date(&p.start), crate::rate_display::date(&p.end), p.days, money_text(&p.amount))));
        }
    }
}
