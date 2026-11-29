//! COSTTYPE and PROJCOST from SAM's typed expense records.
use super::{Ctx, Record};
use sam_domain::{
    cost_accounts::AccountAssignment,
    costs::Money,
    expense_categories::{self, CategoryAssignment},
    expenses::{self, AccrualType},
};

pub(super) fn categories(ctx: &Ctx) -> Result<Vec<Record>, String> {
    if ctx
.doc
.expense_categories
.iter()
.any(|v| !expense_categories::ExpenseCategory::recognized(v))
    {
        return Err("An unrecognized expense category has no XER mapping".into());
    }
    Ok(expense_categories::recognized_rows(ctx.doc)?
.into_iter()
.enumerate()
.map(|(i, category)| {
            row![
                "cost_type_id"=>i + 1, "seq_num"=>i, "cost_type"=>category.name
            ]
        })
.collect())
}

pub(super) fn expenses(ctx: &Ctx) -> Result<Vec<Record>, String> {
    if ctx
.doc
.activity_expenses
.iter()
.any(|v| !expenses::ActivityExpense::recognized(v))
    {
        return Err("An unrecognized activity expense has no XER mapping".into());
    }
    let categories = expense_categories::recognized_rows(ctx.doc)?;
    expenses::recognized_rows(ctx.doc)?.into_iter().enumerate().map(|(i, expense)| {
        let task = ctx.task_ids.get(expense.activity_id.as_str()).ok_or("Expense activity is outside this project")?;
        let account = match &expense.cost_account {
            Some(AccountAssignment::Account { id }) => super::accounts::exported_id(ctx, id)?.to_string(),
            _ => String::new(),
        };
        let category = match &expense.category {
            Some(CategoryAssignment::Category { id }) => categories.iter().position(|c| c.id == *id)
.map(|n| (n + 1).to_string()).ok_or("Expense category is outside this project")?,
            _ => String::new(),
        };
        let amount = |money: &Option<Money>| match money {
            Some(m) if m.currency == ctx.currency => Ok(m.amount.clone()),
            Some(m) => Err(format!("Expense {} has {} costs but XER stores project costs in {}", expense.id, m.currency, ctx.currency)),
            None => Ok(String::new()),
        };
        let planned = expenses::calculate(expense.clone())?.planned;
        Ok(row![
            "cost_item_id"=>i + 1, "proj_id"=>1000, "task_id"=>task, "acct_id"=>account,
            "cost_type_id"=>category, "cost_name"=>expense.name, "vendor_name"=>expense.vendor,
            "act_cost"=>amount(&expense.actual_cost)?, "cost_per_qty"=>amount(&expense.price_per_unit)?,
            "remain_cost"=>amount(&expense.remaining_cost)?, "target_cost"=>amount(&planned)?,
            "cost_load_type"=>match expense.accrual_type {
                Some(AccrualType::StartOfActivity) => "CL_Start",
                Some(AccrualType::EndOfActivity) => "CL_End",
                Some(AccrualType::UniformOverActivity) => "CL_Uniform",
                _ => "",
            },
            "auto_compute_act_flag"=>"N","target_qty"=>expense.planned_units.as_deref().unwrap_or("")
        ])
    }).collect()
}

/// The PROJCOST id of every expense, keyed by expense ID, as `expenses` numbers them.
pub(super) fn expense_ids(ctx: &Ctx) -> Result<std::collections::BTreeMap<String, usize>, String> {
    Ok(expenses::recognized_rows(ctx.doc)?.into_iter().enumerate().map(|(i, expense)| (expense.id, i + 1)).collect())
}
