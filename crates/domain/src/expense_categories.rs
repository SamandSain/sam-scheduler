//! Original project-local category directory; opaque rows are retained, never interpreted.
use crate::{expenses::ActivityExpense, workspace::ProjectDocument};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CategoryKind {
    #[serde(rename = "sam_expense_category_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpenseCategory {
    pub kind: CategoryKind,
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CategoryAssignment {
    Unassigned,
    Category { id: String },
}
impl ExpenseCategory {
    pub fn recognized(v: &Value) -> bool {
        v.get("kind").and_then(Value::as_str) == Some("sam_expense_category_v1")
    }
    pub fn read(v: &Value) -> Result<Self, String> {
        let row: Self = serde_json::from_value(v.clone())
.map_err(|_| "Unrecognized or malformed expense category; original retained")?;
        row.validate()?;
        Ok(row)
    }
    pub fn validate(&self) -> Result<(), String> {
        crate::expenses::identity(&self.id)?;
        if self.name.is_empty()
            || self.name.trim() != self.name
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
        {
            return Err(
                "Category name requires 1-256 bytes, no outer whitespace or control characters"
.into(),
);
        }
        Ok(())
    }
}
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    let (mut ids, mut names, mut exact_ids) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for value in &doc.expense_categories {
        if !ExpenseCategory::recognized(value) {
            continue;
        }
        let row = ExpenseCategory::read(value)?;
        if !ids.insert(row.id.to_ascii_lowercase()) || !names.insert(row.name.to_lowercase()) {
            return Err("Duplicate expense category ID or name (ignoring case)".into());
        }
        exact_ids.insert(row.id);
    }
    for value in &doc.activity_expenses {
        if !ActivityExpense::recognized(value) {
            continue;
        }
        let row = ActivityExpense::read(value)?;
        if let Some(CategoryAssignment::Category { id }) = row.category
            && !exact_ids.contains(&id)
        {
            return Err("Expense references unknown Category ID".into());
        }
    }
    Ok(())
}
pub fn recognized_rows(doc: &ProjectDocument) -> Result<Vec<ExpenseCategory>, String> {
    validate(doc)?;
    doc.expense_categories
.iter()
.map(ExpenseCategory::read)
.collect()
}
