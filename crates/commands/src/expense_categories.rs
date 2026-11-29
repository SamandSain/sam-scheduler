use crate::{Result, expenses};
use sam_domain::{
    expense_categories::{CategoryAssignment, ExpenseCategory, recognized_rows},
    workspace::ProjectDocument,
};

pub fn save(doc: &mut ProjectDocument, category: ExpenseCategory, replace: bool) -> Result<()> {
    expenses::require_edit(doc)?;
    category.validate()?;
    let rows = recognized_rows(doc)?;
    let index = rows.iter().position(|r| r.id == category.id);
    if index.is_some() != replace {
        return Err(if replace {
            "Unknown Category ID to replace"
        } else {
            "Category ID already exists; explicitly choose replace"
        }
.into());
    }
    let value = serde_json::to_value(category).map_err(|e| e.to_string())?;
    if let Some(index) = index {
        doc.expense_categories[index] = value;
    } else {
        doc.expense_categories.push(value);
    }
    Ok(())
}
pub fn remove(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    expenses::require_edit(doc)?;
    let index = recognized_rows(doc)?
.iter()
.position(|r| r.id == id)
.ok_or("Unknown Category ID")?;
    if sam_domain::expenses::recognized_rows(doc)?.iter().any(|r| matches!(&r.category, Some(CategoryAssignment::Category { id: assigned }) if assigned == id)) {
        return Err("Category is assigned. Explicitly clear or reassign every expense before removing it; nothing was discarded".into());
    }
    doc.expense_categories.remove(index);
    Ok(())
}
