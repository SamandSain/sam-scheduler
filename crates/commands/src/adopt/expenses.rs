//! Expense categories (COSTTYPE) and activity expenses (PROJCOST) of an imported project.
//! Each category is typed under its name, each expense under `XER-<cost_item_id>` on the activity its task is. What SAM
//! cannot type stays in the retained file only: an expense on a task the project lacks, one with no name, an unreadable
//! amount (read as unset), and two expenses of one activity with the same name (the export finds a row by activity and
//! name, so it leaves both as the file has them).
//! The XER export finds a row by its activity and name and writes only the cells an edit changed (`source_family_rows`).
use super::{Family, Patch};
use sam_domain::{
    cost_accounts::AccountAssignment,
    costs::Money,
    expense_categories::{CategoryAssignment, CategoryKind, ExpenseCategory},
    expenses::{AccrualType, ActivityExpense, ExpenseKind},
    workspace::ProjectDocument,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "expense categories and activity expenses", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.expense_categories.is_empty() || !doc.activity_expenses.is_empty()
}

fn sam_id(prefix: &str, text: &str) -> String {
    let mut id: String = format!("{prefix}{text}").chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    id.truncate(40);
    id
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    use sam_exchange::source_families::{cell, read};
    let source = doc.source_xer.as_ref()?;
    let code = doc.source_project_code();
    let file = read(source, code, &["TASK", "PROJCOST", "COSTTYPE"]).ok()?;
    let currency = sam_exchange::source_families::packet(source, code).ok()?.header.get(8).cloned().filter(|c| !c.is_empty()).unwrap_or_else(|| "USD".into());
    // Categories: unique names only (SAM's category list refuses a repeated name).
    let mut categories: Vec<ExpenseCategory> = Vec::new();
    let mut category_of: BTreeMap<String, String> = BTreeMap::new();
    let mut names = BTreeSet::new();
    for row in file.rows("COSTTYPE") {
        let name = cell(row, "cost_type").trim().to_owned();
        let valid = !name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control);
        if !valid || !names.insert(name.to_lowercase()) {
            continue;
        }
        let id = sam_id("", &name);
        if categories.iter().any(|c| c.id.eq_ignore_ascii_case(&id)) {
            continue;
        }
        category_of.insert(cell(row, "cost_type_id").to_owned(), id.clone());
        categories.push(ExpenseCategory { kind: CategoryKind::Local, id, name });
    }
    let accounts = super::accounts::by_source(doc);
    let current_of: BTreeMap<String, String> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).cloned().unwrap_or_else(|| a.id.clone()), a.id.clone()))
.collect();
    let activity_of: BTreeMap<String, String> = file.rows("TASK").iter()
.filter_map(|t| Some((cell(t, "task_id").to_owned(), current_of.get(cell(t, "task_code"))?.clone())))
.collect();
    let money = |text: &str| {
        let text = text.trim();
        (!text.is_empty() && sam_domain::costs::decimal(text).is_ok()).then(|| Money { currency: currency.clone(), amount: text.to_owned() })
    };
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for row in file.rows("PROJCOST") {
        *counts.entry((cell(row, "task_id").to_owned(), cell(row, "cost_name").to_owned())).or_default() += 1;
    }
    let mut expenses: Vec<ActivityExpense> = Vec::new();
    for row in file.rows("PROJCOST") {
        let (task, name) = (cell(row, "task_id"), cell(row, "cost_name").trim());
        let Some(activity) = activity_of.get(task) else { continue };
        if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) || counts[&(task.to_owned(), cell(row, "cost_name").to_owned())] > 1 {
            continue;
        }
        let vendor = cell(row, "vendor_name").to_owned();
        if vendor.len() > 256 || vendor.chars().any(char::is_control) {
            continue;
        }
        let expense = ActivityExpense {
            kind: ExpenseKind::Manual,
            id: sam_id("XER-", cell(row, "cost_item_id")),
            activity_id: activity.clone(),
            name: name.to_owned(),
            vendor,
            accrual_type: Some(match cell(row, "cost_load_type") {
                "CL_Start" => AccrualType::StartOfActivity,
                "CL_End" => AccrualType::EndOfActivity,
                "CL_Uniform" => AccrualType::UniformOverActivity,
                _ => AccrualType::Unspecified,
            }),
            category: category_of.get(cell(row, "cost_type_id")).map(|id| CategoryAssignment::Category { id: id.clone() }),
            cost_account: accounts.get(cell(row, "acct_id").trim()).map(|id| AccountAssignment::Account { id: id.clone() }),
            planned_units: Some(cell(row, "target_qty").trim().to_owned()).filter(|t| !t.is_empty() && sam_domain::costs::decimal(t).is_ok()),
            price_per_unit: money(cell(row, "cost_per_qty")),
            actual_cost: money(cell(row, "act_cost")),
            remaining_cost: money(cell(row, "remain_cost")),
        };
        if expense.validate().is_ok() {
            expenses.push(expense);
        }
    }
    if categories.is_empty() && expenses.is_empty() {
        return None;
    }
    let categories: Vec<serde_json::Value> = categories.iter().filter_map(|c| serde_json::to_value(c).ok()).collect();
    let expenses: Vec<serde_json::Value> = expenses.iter().filter_map(|e| serde_json::to_value(e).ok()).collect();
    Some(Arc::new(move |doc: &mut ProjectDocument| {
        doc.expense_categories = categories.clone();
        doc.activity_expenses = expenses.clone();
    }))
}
