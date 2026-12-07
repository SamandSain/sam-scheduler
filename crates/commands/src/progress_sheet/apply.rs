//! Apply: the preview's changes as the ordinary activity edits SAM already has (actual start, actual finish, remaining
//! duration and status together through `activity_progress`, Physical % Complete, and the Notebook note through
//! `save_note`, topic "Progress"). The result is a staged set: the desktop passes it to Review Changes and the agent to
//! its Preview and Commit. Nothing is written here; the Notebook topic needs no separate record (a topic is just the
//! note's own topic ID and name), so the note is part of the same staged change.
use super::types::*;
use crate::activity_network::{Change, Request};
use crate::lan::ProjectRevision;
use crate::Session;
use sam_domain::activity_notebook::ActivityNote;
use sam_domain::workspace::ProjectState;

/// The staged edits for a preview, in a stable order (progress, percent, note per activity, in the sheet's order).
pub fn changes(state: &ProjectState, preview: &ImportPreview) -> Result<Vec<Change>, String> {
    if let Some(why) = &preview.refused {
        return Err(format!("{why} Nothing was staged."));
    }
    let mut out = Vec::new();
    for edit in &preview.edits {
        if let Some(p) = &edit.progress {
            out.push(Change::ActivityProgress {
                id: edit.activity.clone(),
                status: p.status.clone(),
                actual_start: p.actual_start.clone(),
                actual_finish: p.actual_finish.clone(),
                remaining_duration_hours: p.remaining_duration_hours,
            });
        }
        if let Some(p) = &edit.percent_complete {
            out.push(Change::SetActivityPercentComplete {
                id: edit.activity.clone(),
                percent_complete_type: p.percent_complete_type.clone(),
                physical_percent_complete: Some(p.physical_percent_complete.clone()),
            });
        }
        if let Some(n) = &edit.note {
            out.push(Change::SaveNote {
                note: ActivityNote {
                    activity_id: edit.activity.clone(),
                    topic_id: NOTE_TOPIC_ID.into(),
                    topic: NOTE_TOPIC.into(),
                    text: n.text.clone(),
                    html: None,
                },
                replace: n.replace,
            });
        }
    }
    if out.is_empty() {
        return Err("Nothing in this sheet changes the project, so there is nothing to apply.".into());
    }
    // A preview made at a new data date moves the project's data date first, so the actuals are checked against it.
    if let Some(data_date) = &preview.new_data_date {
        out.insert(0, Change::ProjectDetails {
            name: state.document.name.clone(),
            planned_start: state.document.input.project.planned_start.clone(),
            data_date: data_date.clone(),
        });
    }
    Ok(out)
}

/// The request the reviewed activity route takes (Preview then Commit). No Schedule runs: the planner presses F9 after.
pub fn request(state: &ProjectState, preview: &ImportPreview, expected_revision: i64) -> Result<Request, String> {
    Ok(Request { expected_revision, changes: changes(state, preview)?, schedule: false })
}

/// The project as it would stand after the changes: a staged session for Review Changes or a Preview. The saved project
/// is not touched (the session is a copy), so nothing is written until the caller commits what it showed.
pub fn stage(current: ProjectRevision, preview: &ImportPreview) -> Result<Session, String> {
    let request = request(&current.state, preview, current.revision)?;
    crate::activity_network::stage(current, &request)
}
