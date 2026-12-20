//! Manual local expenses. Unknown records survive; recognized records have strict references.
use crate::{
    costs::{Money, decimal, product, sum},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub const SCOPE: &str = "Local manual expenses. Planned cost = planned units * unit price; at completion = entered actual + entered remaining in the same currency. Planned accrual uses local ordinary CPM endpoints or exact uniform working-hour intervals for unstarted Task Dependent activities only; not a financial posting or verified source accrual. Missing is unknown. No actual/remaining accrual, auto actuals, global categories/accounts, FX, earned value or expense exchange/parity.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccrualType {
    Unspecified,
    StartOfActivity,
    EndOfActivity,
    UniformOverActivity,
}
impl AccrualType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unspecified => "Not specified",
            Self::StartOfActivity => "Start of Activity",
            Self::EndOfActivity => "End of Activity",
            Self::UniformOverActivity => "Uniform Over Activity (local working hours)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExpenseKind {
    #[serde(rename = "sam_activity_expense_v1")]
    Manual,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityExpense {
    pub kind: ExpenseKind,
    pub id: String,
    pub activity_id: String,
    pub name: String,
    pub vendor: String,
    /// Legacy omission is preserved; explicit Unspecified clears a saved choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accrual_type: Option<AccrualType>,
    /// Omission/null preserves legacy choice on replacement; Unassigned explicitly clears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<crate::expense_categories::CategoryAssignment>,
    /// Omission/null preserves a saved reference; Unassigned explicitly clears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account: Option<crate::cost_accounts::AccountAssignment>,
    #[serde(deserialize_with = "explicit_choice")]
    pub planned_units: Option<String>,
    #[serde(deserialize_with = "explicit_choice")]
    pub price_per_unit: Option<Money>,
    #[serde(deserialize_with = "explicit_choice")]
    pub actual_cost: Option<Money>,
    #[serde(deserialize_with = "explicit_choice")]
    pub remaining_cost: Option<Money>,
}
fn explicit_choice<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}
pub fn identity(v: &str) -> Result<(), String> {
    identity_named(v, "Expense, category, cost account and activity")
}
/// The same check, naming the kind of ID being checked in its refusal.
pub(crate) fn identity_named(v: &str, what: &str) -> Result<(), String> {
    if v.is_empty()
        || v.len() > 40
        || !v
.bytes()
.all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(format!("{what} IDs require 1-40 ASCII letters, digits, dots, underscores or hyphens"));
    }
    Ok(())
}
impl ActivityExpense {
    pub fn recognized(v: &Value) -> bool {
        v.get("kind").and_then(Value::as_str) == Some("sam_activity_expense_v1")
    }
    pub fn read(v: &Value) -> Result<Self, String> {
        let row: Self = serde_json::from_value(v.clone()).map_err(|_| {
            "Unrecognized or malformed expense; original record retained".to_string()
        })?;
        row.validate()?;
        Ok(row)
    }
    pub fn validate(&self) -> Result<(), String> {
        identity(&self.id)?;
        crate::workspace::check_saved_compat_id(&self.activity_id)?;
        if let Some(crate::cost_accounts::AccountAssignment::Account { id }) = &self.cost_account {
            identity(id)?;
        }
        if let Some(crate::expense_categories::CategoryAssignment::Category { id }) = &self.category
        {
            identity(id)?;
        }
        if self.name.trim().is_empty()
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
            || self.vendor.len() > 256
            || self.vendor.chars().any(char::is_control)
        {
            return Err("Expense name requires 1-256 bytes; vendor allows up to 256 bytes. No control characters".into());
        }
        if let Some(v) = &self.planned_units {
            decimal(v)?;
        }
        for m in [
            &self.price_per_unit,
            &self.actual_cost,
            &self.remaining_cost,
        ]
.into_iter()
.flatten()
        {
            m.validate()?;
        }
        Ok(())
    }
}
/// Validate known rows at all persisted/input boundaries without discarding future records.
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    crate::expense_categories::validate(doc)?;
    crate::cost_accounts::validate(doc)?;
    let mut ids = BTreeSet::new();
    for value in &doc.activity_expenses {
        if !ActivityExpense::recognized(value) {
            continue;
        }
        let row = ActivityExpense::read(value)?;
        if !ids.insert(row.id.to_ascii_lowercase()) {
            return Err("Duplicate expense ID (ignoring ASCII letter case)".into());
        }
        if !doc.input.activities.iter().any(|a| a.id == row.activity_id) {
            return Err("Expense references unknown Activity ID".into());
        }
    }
    Ok(())
}
pub fn recognized_rows(doc: &ProjectDocument) -> Result<Vec<ActivityExpense>, String> {
    validate(doc)?;
    crate::expense_categories::recognized_rows(doc)?;
    crate::cost_accounts::recognized_rows(doc)?;
    doc.activity_expenses
.iter()
.map(ActivityExpense::read)
.collect()
}

#[derive(Clone, Debug, Serialize)]
pub struct ExpenseCostRow {
    pub input: ActivityExpense,
    pub category_name: Option<String>,
    pub cost_account_name: Option<String>,
    pub planned: Option<Money>,
    pub at_completion: Option<Money>,
    pub notes: Vec<String>,
    pub planned_accrual: PlannedAccrual,
}
#[derive(Clone, Debug, Serialize)]
pub struct PlannedExpenseEvent {
    pub date: String,
    pub amount: Money,
    pub basis: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct PlannedAccrual {
    pub event: Option<PlannedExpenseEvent>,
    pub distribution: Option<PlannedExpenseDistribution>,
    pub unavailable: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct PlannedExpenseDistribution {
    pub basis: String,
    pub calendar_id: String,
    pub working_hours: u32,
    pub amount_per_hour: crate::dated_costs::ExactMoney,
    pub total: crate::dated_costs::ExactMoney,
    pub intervals: Vec<PlannedExpenseInterval>,
}
#[derive(Clone, Debug, Serialize)]
pub struct PlannedExpenseInterval {
    pub start: String,
    pub finish: String,
    pub working_hours: u32,
    pub amount: crate::dated_costs::ExactMoney,
}
impl PlannedAccrual {
    pub fn unavailable(reason: &str) -> Self {
        Self {
            event: None,
            distribution: None,
            unavailable: Some(reason.into()),
        }
    }
}
pub fn calculate(input: ActivityExpense) -> Result<ExpenseCostRow, String> {
    input.validate()?;
    let mut notes = vec![];
    let planned = match (&input.planned_units, &input.price_per_unit) {
        (Some(q), Some(p)) => Some(Money {
            currency: p.currency.clone(),
            amount: product(q, &p.amount)?,
        }),
        _ => {
            notes.push("Planned cost unknown: enter both planned units and unit price".into());
            None
        }
    };
    let at_completion = match (&input.actual_cost, &input.remaining_cost) {
        (Some(a), Some(r)) if a.currency == r.currency => Some(Money {
            currency: a.currency.clone(),
            amount: sum(&a.amount, &r.amount)?,
        }),
        (Some(_), Some(_)) => {
            notes.push("At completion unavailable: actual and remaining currencies differ".into());
            None
        }
        _ => {
            notes.push("At completion unknown: enter both actual and remaining costs".into());
            None
        }
    };
    Ok(ExpenseCostRow {
        category_name: None,
        cost_account_name: None,
        input,
        planned,
        at_completion,
        notes,
        planned_accrual: PlannedAccrual::unavailable("Date basis has not been assessed"),
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct ExpenseReport {
    pub kind: String,
    pub scope: String,
    pub project_id: String,
    pub current_revision: i64,
    pub data_date: String,
    pub document_sha256: String,
    pub state_sha256: String,
    pub engine_source_sha256: String,
    pub rows: Vec<ExpenseCostRow>,
    pub categories: Vec<crate::expense_categories::ExpenseCategory>,
    pub cost_accounts: Vec<crate::cost_accounts::CostAccount>,
}
