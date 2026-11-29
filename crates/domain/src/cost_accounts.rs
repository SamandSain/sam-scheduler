//! Project-local cost accounts. Unknown rows stay opaque; no registry semantics inferred.
use crate::{expenses::ActivityExpense, workspace::ProjectDocument};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountKind {
    #[serde(rename = "sam_cost_account_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostAccount {
    pub kind: AccountKind,
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(deserialize_with = "explicit_parent")]
    pub parent_id: Option<String>,
}
fn explicit_parent<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AccountAssignment {
    Unassigned,
    Account { id: String },
}
impl CostAccount {
    pub fn recognized(v: &Value) -> bool {
        v.get("kind").and_then(Value::as_str) == Some("sam_cost_account_v1")
    }
    pub fn read(v: &Value) -> Result<Self, String> {
        let row: Self = serde_json::from_value(v.clone())
.map_err(|_| "Unrecognized or malformed cost account; original retained")?;
        row.validate()?;
        Ok(row)
    }
    pub fn validate(&self) -> Result<(), String> {
        crate::expenses::identity(&self.id)?;
        if let Some(id) = &self.parent_id {
            crate::expenses::identity(id)?;
        }
        if self.name.is_empty()
            || self.name.trim() != self.name
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
        {
            return Err(
                "Cost account name requires 1-256 bytes, no outer whitespace or control characters"
.into(),
);
        }
        if self.description.len() > 4096
            || self
.description
.chars()
.any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err("Cost account description allows up to 4096 bytes of plain text (tabs/newlines allowed)".into());
        }
        Ok(())
    }
}
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    let mut folded = BTreeSet::new();
    let mut parents = BTreeMap::new();
    for value in &doc.cost_accounts {
        if !CostAccount::recognized(value) {
            continue;
        }
        let row = CostAccount::read(value)?;
        if !folded.insert(row.id.to_ascii_lowercase()) {
            return Err("Duplicate Cost Account ID (ignoring ASCII letter case)".into());
        }
        parents.insert(row.id, row.parent_id);
    }
    for parent in parents.values().flatten() {
        if !parents.contains_key(parent) {
            return Err("Cost account references unknown Parent ID".into());
        }
    }
    // Iterative traversal: imported depth never consumes the call stack.
    let mut checked = BTreeSet::new();
    for id in parents.keys() {
        let mut path = BTreeSet::new();
        let mut next = Some(id);
        while let Some(current) = next {
            if checked.contains(current) {
                break;
            }
            if !path.insert(current.clone()) {
                return Err("Cost account hierarchy contains a cycle".into());
            }
            next = parents[current].as_ref();
        }
        checked.extend(path);
    }
    for value in &doc.activity_expenses {
        if !ActivityExpense::recognized(value) {
            continue;
        }
        let row = ActivityExpense::read(value)?;
        if let Some(AccountAssignment::Account { id }) = row.cost_account
            && !parents.contains_key(&id)
        {
            return Err("Expense references unknown Cost Account ID".into());
        }
    }
    Ok(())
}
pub fn recognized_rows(doc: &ProjectDocument) -> Result<Vec<CostAccount>, String> {
    validate(doc)?;
    doc.cost_accounts.iter().map(CostAccount::read).collect()
}
