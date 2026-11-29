//! Budget tables (FIN-BUDGET-2): BUDGCHNG (the budget change log) and WBSBUDG (spending and benefit plans).
//! Edited by: FIN-BUDGET-2 and any later budget bundle.
//!
//! Columns and lengths come from the 22.12 release standalone database schema (PPMDBSQLite.db, tables BUDGCHNG and
//! WBSBUDG), not an export: BUDGCHNG budg_chng_id, proj_id, wbs_id, chng_by_name (255), chng_short_name (32),
//! chng_date, chng_cost, status_code (30), chng_descr (130); WBSBUDG wbs_budg_id, proj_id, wbs_id, start_date,
//! spend_cost, benefit_cost. The status codes BC_Approved, BC_Pending and BC_NotApproved are the values the standard
//! database rows and its 22.12 reporting scripts use. A project-scope record goes on the project's root WBS node.
//! A spending and a benefit amount on the same scope and date share one WBSBUDG row as expected; the other
//! cost is left blank, and two amounts of one kind on the same scope and date are added exactly.
//! NOT confirmed against an export: The standard import of SAM's IDs (6001 up for changes, 6501 up for plan rows) and
//!
//! Refusals (before any byte is written): an amount in another currency than the export's, a change number over 32
//! characters, a responsible name over 255 or a reason over 130 characters, and a WBS scope that is not exported.
use super::{Ctx, Record};
use sam_domain::finance::{self, Record as Finance, Scope};
use sam_domain::finance_budget::LogStatus;
use std::collections::BTreeMap;

const FIRST_CHANGE_ID: usize = 6001;
const FIRST_PLAN_ID: usize = 6501;

fn read(ctx: &Ctx) -> Result<Vec<Finance>, String> {
    if ctx.doc.finance.is_empty() {
        return Ok(Vec::new());
    }
    finance::read(ctx.doc)
.map_err(|e| format!("XER export cannot carry the budget records: {e}. Use SAM project (.sam.json) to keep them"))
}

/// The export currency of the budget tables: the CURRTYPE row with exchange rate 1 (the database's base as expected),
/// else the first row, else the currency the export was asked for. Never "the first row" alone: a database holds 17.
fn export_currency<'a>(ctx: &'a Ctx) -> &'a str {
    let cell = |row: &'a Vec<(&'static str, String)>, key: &str| -> &'a str {
        row.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str()).unwrap_or_default()
    };
    let rows = &ctx.resources.currency;
    let row = rows.iter().find(|r| crate::xer_currency_import::is_one(cell(r, "base_exch_rate"))).or_else(|| rows.first());
    match row.map(|r| cell(r, "curr_short_name")) {
        Some(short) if !short.is_empty() => short,
        _ => ctx.currency,
    }
}

/// The WBS ID of a scope: the project's root node, else the exported WBS node.
fn wbs_id(ctx: &Ctx, scope: &Scope, what: &str) -> Result<usize, String> {
    match scope {
        Scope::Project => ctx
.ordered_wbs
.iter()
.find(|(_, w)| w.parent.is_none())
.and_then(|(_, w)| ctx.wbs_ids.get(w.id.as_str()).copied())
.ok_or_else(|| format!("{what}: the project has no root WBS node to carry it")),
        Scope::Wbs { id } => ctx.wbs_ids.get(id.as_str()).copied().ok_or_else(|| format!("{what}: its WBS {id} is not exported")),
    }
}

fn status(s: LogStatus) -> &'static str {
    match s {
        LogStatus::Approved => "BC_Approved",
        LogStatus::Pending => "BC_Pending",
        LogStatus::Rejected => "BC_NotApproved",
    }
}

fn within(text: &str, max: usize, what: &str) -> Result<(), String> {
    if text.chars().count() > max {
        return Err(format!("{what}: XER holds up to {max} characters; shorten it or use SAM project (.sam.json)"));
    }
    Ok(())
}

pub(super) fn budgchng(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let currency = export_currency(ctx);
    let mut logs: Vec<_> = read(ctx)?
.into_iter()
.filter_map(|r| match r {
            Finance::BudgetLog { id, scope, date, currency, amount, status, responsible, reason } => {
                Some((id, scope, date, currency, amount, status, responsible, reason))
            }
            _ => None,
        })
.collect();
    logs.sort_by(|a, b| (&a.2, a.0.to_ascii_lowercase()).cmp(&(&b.2, b.0.to_ascii_lowercase())));
    let mut rows = Vec::with_capacity(logs.len());
    for (i, (id, scope, date, cur, amount, st, responsible, reason)) in logs.iter().enumerate() {
        let what = format!("Budget change {id}");
        if cur != currency {
            return Err(format!("{what}: its amount is in {cur} but the export currency is {currency}; XER holds one currency per file"));
        }
        within(id, 32, &format!("{what} number"))?;
        let by = responsible.as_deref().unwrap_or_default();
        within(by, 255, &format!("{what} responsible name"))?;
        let descr = reason.as_deref().unwrap_or_default();
        within(descr, 130, &format!("{what} reason"))?;
        rows.push(row![
            "budg_chng_id" => FIRST_CHANGE_ID + i, "proj_id" => 1000, "wbs_id" => wbs_id(ctx, scope, &what)?,
            "chng_by_name" => by, "chng_short_name" => id, "chng_date" => format!("{date} 00:00"),
            "chng_cost" => amount, "status_code" => status(*st), "chng_descr" => descr
        ]);
    }
    Ok(rows)
}

pub(super) fn wbsbudg(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let currency = export_currency(ctx);
    // (WBS ID, date) -> (spending, benefit), exact decimal text.
    let mut plan: BTreeMap<(usize, String), (Option<String>, Option<String>)> = BTreeMap::new();
    for r in read(ctx)? {
        let (id, scope, date, amount, benefit) = match r {
            Finance::Spending { id, scope, date, amount, .. } => (id, scope, date, amount, false),
            Finance::Benefit { id, scope, date, amount, .. } => (id, scope, date, amount, true),
            _ => continue,
        };
        let what = format!("{} plan {id}", if benefit { "Benefit" } else { "Spending" });
        if amount.currency != currency {
            return Err(format!(
                "{what}: its amount is in {} but the export currency is {currency}; XER holds one currency per file",
                amount.currency
));
        }
        let wbs = wbs_id(ctx, &scope, &what)?;
        let entry = plan.entry((wbs, date)).or_default();
        let slot = if benefit { &mut entry.1 } else { &mut entry.0 };
        let next = match slot.take() {
            None => amount.amount,
            Some(previous) => sam_domain::costs::sum(&previous, &amount.amount)?,
        };
        *slot = Some(next);
    }
    Ok(plan
.into_iter()
.enumerate()
.map(|(i, ((wbs, date), (spend, benefit)))| {
            row![
                "wbs_budg_id" => FIRST_PLAN_ID + i, "proj_id" => 1000, "wbs_id" => wbs,
                "start_date" => format!("{date} 00:00"),
                "spend_cost" => spend.unwrap_or_default(), "benefit_cost" => benefit.unwrap_or_default()
            ]
        })
.collect())
}
