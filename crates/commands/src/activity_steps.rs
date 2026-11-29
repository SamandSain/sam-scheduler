use crate::Result;
use sam_domain::{
    activity_steps::{self, ActivityStep},
    workspace::ProjectDocument,
};

pub fn save(doc: &mut ProjectDocument, step: ActivityStep, replace: bool) -> Result<()> {
    let mut rows = activity_steps::edit_document(doc)?;
    let index = rows
.iter()
.position(|r| r.activity_id == step.activity_id && r.id == step.id);
    if index.is_some() != replace {
        return Err("Choose a new step ID or explicitly replace an existing step".into());
    }
    if let Some(i) = index {
        rows[i] = step;
    } else {
        rows.push(step);
    }
    let ids = doc.input.activities.iter().map(|a| a.id.clone()).collect();
    activity_steps::validate_steps(&rows, &ids)?;
    doc.activity_steps = rows
.iter()
.map(activity_steps::write_record)
.collect::<Result<Vec<_>>>()?;
    Ok(())
}
pub fn remove(doc: &mut ProjectDocument, activity_id: &str, id: &str) -> Result<()> {
    let rows = activity_steps::edit_document(doc)?;
    let i = rows
.iter()
.position(|r| r.activity_id == activity_id && r.id == id)
.ok_or("Unknown step")?;
    doc.activity_steps.remove(i);
    Ok(())
}
pub fn move_step(doc: &mut ProjectDocument, activity_id: &str, id: &str, up: bool) -> Result<()> {
    let rows = activity_steps::edit_document(doc)?;
    let indices: Vec<usize> = rows.iter().enumerate()
.filter_map(|(i, row)| (row.activity_id == activity_id).then_some(i))
.collect();
    let position = indices.iter().position(|&i| rows[i].id == id).ok_or("Unknown step")?;
    let other = if up {
        position.checked_sub(1)
    } else {
        position.checked_add(1).filter(|&i| i < indices.len())
    }.ok_or("Step is already at the edge of the list")?;
    doc.activity_steps.swap(indices[position], indices[other]);
    Ok(())
}
pub fn require_unreferenced(doc: &ProjectDocument, id: &str) -> Result<()> {
    if doc.activity_steps.is_empty() {
        return Ok(());
    }
    if activity_steps::edit_document(doc)?
.iter()
.any(|r| r.activity_id == id)
    {
        return Err("Remove this activity's steps before deleting it".into());
    }
    Ok(())
}
