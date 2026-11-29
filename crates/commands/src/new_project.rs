//! Stage the native project created by the wizard and command line.
use crate::{Session, new_document, project_record};
use sam_domain::{new_project::Request, workspace::ProjectState};

pub fn state(request: &Request) -> Result<ProjectState, String> {
    if request.planned_start != request.confirmed_start {
        return Err("Confirm the displayed Planned Start before reviewing the project.".into());
    }
    let mut document = new_document(&request.id, &request.name, &request.planned_start)?;
    let mut details = project_record::Details::of(&document);
    details.must_finish_by = request.must_finish_by.clone();
    details.record.default_rate_type = (request.rate_type != 1).then_some(request.rate_type);
    if let Some(manager) = &request.manager {
        details.record.responsible_managers.insert("project".into(), manager.clone());
    }
    project_record::apply(&mut document, details)?;
    Ok(Session::new(document)?.state().clone())
}
