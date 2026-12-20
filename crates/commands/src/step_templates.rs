//! Templates follow the standard behaviour: enterprise-wide"). The standard behaviour keeps step templates in the enterprise, not in a project, so SAM keeps
//! them in the workspace's global dictionaries (`GlobalDictionaries::step_templates`, globaldict's store), and a session
//! opened from the workspace applies them from there (`Session::step_templates`, `activity_details::apply_with`).
//!
//! A project saved before the move still holds its own (`sam_step_template_v1` detail records). `adopt` moves them into
//! the workspace's list when the project is opened: a template whose name and steps the workspace already has becomes
//! that one template; one that conflicts with a workspace template's ID or name is kept with a suffix and a note
//! (`sam_domain::global_dictionaries::adopt_step_templates`). XER import and export are unchanged: The standard XER carries no
//! step templates (they are enterprise data), and SAM's reader never made any.
use crate::{Command, Result, Session};
use sam_domain::{
    activity_details::{self, Edit, Record, TemplateStep},
    global_dictionaries::{self, GlobalTemplate},
    subject_udf::Fields,
};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;

/// The step templates a project document still holds itself.
pub fn project_templates(doc: &sam_domain::workspace::ProjectDocument) -> Result<Vec<GlobalTemplate>> {
    Ok(activity_details::editable(doc)?
.into_iter()
.filter_map(|r| match r {
            Record::Template { id, name, steps } => Some(GlobalTemplate { id, name, steps }),
            _ => None,
        })
.collect())
}

/// An activity's steps as template steps, as Save this activity's steps as template takes them: its steps (weight 1),
/// then its weighted steps with their weights, each with its description.
pub fn activity_steps(doc: &sam_domain::workspace::ProjectDocument, activity_id: &str) -> Result<Vec<TemplateStep>> {
    let mut steps: Vec<TemplateStep> = sam_domain::activity_steps::edit_document(doc)?
.into_iter()
.filter(|step| step.activity_id == activity_id)
.map(|step| TemplateStep { id: step.id, name: step.name, weight: 1, description: step.description })
.collect();
    steps.extend(activity_details::editable(doc)?.into_iter().filter_map(|row| match row {
        Record::Step { activity_id: owner, id, name, weight, description, .. } if owner == activity_id => {
            Some(TemplateStep { id, name, weight, description })
        }
        _ => None,
    }));
    Ok(steps)
}

/// Moves the open project's own step templates into the workspace's Activity Step Templates and saves both, before
/// anything else changes the session (it must be just opened from `store`, with nothing to commit). Returns the notes
/// to show; none when the project holds no templates of its own.
///
/// The workspace's list is saved first (revision-checked), then the project without the moved templates, as one
/// revision. When the project's save fails, the session goes back to what was opened and the error says so; the next
/// open finds those templates already in the workspace and moves them without adding second copies. The move is not
/// an edit of the user's, so it leaves nothing to undo, and the notices the open produced stay.
#[cfg(feature = "local-store")]
pub fn adopt(store: &mut Workspace, session: &mut Session) -> Result<Vec<String>> {
    let own = project_templates(session.document())?;
    if own.is_empty() {
        return Ok(vec![]);
    }
    if session.dirty() || session.revision() == 0 {
        return Err("The project's own step templates move to the workspace's Activity Step Templates when it is opened with nothing to commit; they stay in the project for now.".into());
    }
    let project_id = session.document().input.project.id.clone();
    // A template whose steps hold field values stays: the values are the project's records and name the template.
    // Field records SAM cannot read leave every template where it is.
    let kept = match Fields::read(session.document()) {
        Ok(fields) => fields.step_templates_with_values(),
        Err(_) => own.iter().map(|t| t.id.to_ascii_lowercase()).collect(),
    };
    let lists = store.global_dictionaries()?;
    let adoption = global_dictionaries::adopt_step_templates(&lists.step_templates, &project_id, &own, &kept);
    let saved = if adoption.templates != lists.step_templates {
        let mut next = lists.clone();
        next.step_templates = adoption.templates.clone();
        store.save_global_dictionaries(lists.revision, &next)?.step_templates
    } else {
        lists.step_templates
    };
    session.workspace_step_templates = saved;
    if adoption.moved.is_empty() {
        return Ok(adoption.notes);
    }
    let left: Vec<GlobalTemplate> = own.into_iter().filter(|t| !adoption.moved.contains(&t.id)).collect();
    let notices = session.notices.clone();
    session.execute_reviewed(Command::EditActivityDetails { edit: Edit::SetTemplates { templates: left } })?;
    let result = session.save(store);
    if result.is_err() {
        session.undo();
    }
    session.undo.clear();
    session.redo.clear();
    session.notices = notices;
    match result {
        Ok(_) => Ok(adoption.notes),
        Err(e) => Err(format!(
            "The workspace's Activity Step Templates now include project {project_id}'s templates, but the project could not be saved without its own copies ({e}); they move when it is next opened."
)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_unsaved_project_keeps_its_templates_for_now() {
        let mut session = Session::new(crate::new_document("P", "Plan", "2026-01-05 08:00").unwrap()).unwrap();
        let template = Record::Template { id: "T1".into(), name: "Checks".into(), steps: vec![TemplateStep { id: "S1".into(), name: "Inspect".into(), weight: 1, description: String::new() }] };
        session.execute(Command::EditActivityDetails { edit: Edit::Save { record: template, replace: false } }).unwrap();
        assert_eq!(project_templates(session.document()).unwrap().len(), 1);
        let dir = std::env::temp_dir().join(format!("sam-adopt-unsaved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = Workspace::create(&dir.join("w.db")).unwrap();
        let error = adopt(&mut store, &mut session).unwrap_err();
        assert!(error.contains("stay in the project for now"), "{error}");
        assert_eq!(project_templates(session.document()).unwrap().len(), 1);
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
