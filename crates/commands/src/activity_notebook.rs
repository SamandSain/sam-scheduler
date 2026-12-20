use crate::Result;
use sam_domain::{activity_notebook::{self, ActivityNote}, workspace::ProjectDocument};

pub fn save(doc: &mut ProjectDocument, note: ActivityNote, replace: bool) -> Result<()> {
    let mut rows = activity_notebook::edit_document(doc)?;
    let index = rows.iter().position(|r| r.activity_id == note.activity_id && r.topic_id.eq_ignore_ascii_case(&note.topic_id));
    if index.is_some() != replace {
        return Err("Choose a new topic ID or explicitly replace an existing note".into());
    }
    if let Some(i) = index { rows[i] = note; } else { rows.push(note); }
    let ids = doc.input.activities.iter().map(|a| a.id.clone()).collect();
    activity_notebook::validate_notes(&rows, &ids)?;
    doc.activity_notes = rows.iter().map(activity_notebook::write_record).collect::<Result<Vec<_>>>()?;
    Ok(())
}

pub fn remove(doc: &mut ProjectDocument, activity_id: &str, topic_id: &str) -> Result<()> {
    let rows = activity_notebook::edit_document(doc)?;
    let i = rows.iter().position(|r| r.activity_id == activity_id && r.topic_id.eq_ignore_ascii_case(topic_id)).ok_or_else(|| format!("Unknown note: activity {activity_id} has no note with the topic {topic_id}. workspace notes DB PROJECT_ID lists the notes."))?;
    doc.activity_notes.remove(i);
    Ok(())
}

pub fn require_unreferenced(doc: &ProjectDocument, id: &str) -> Result<()> {
    if doc.activity_notes.is_empty() { return Ok(()); }
    if activity_notebook::edit_document(doc)?.iter().any(|r| r.activity_id == id) {
        return Err("Remove this activity's notes before deleting it".into());
    }
    Ok(())
}
