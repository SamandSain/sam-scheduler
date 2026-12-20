//! Preview and first Commit of a native project in a standalone workspace.
use crate::{Result, Session, error, json};
use sam_domain::{eps::Directory, sha256, workspace::NativeCompat};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct Preview {
    pub preview_sha256: String,
    pub destination: PathBuf,
    pub project: String,
    pub name: String,
    pub planned_start: String,
    pub data_date: String,
    pub calendar: String,
    pub eps_revision: i64,
    pub settings: sam_domain::schedule::ScheduleSettings,
    pub calculation: Option<sam_domain::workspace::CalculatedSchedule>,
}

pub fn needs_review(session: &Session) -> bool {
    session.revision() == 0 && session.document().native_compat == Some(NativeCompat::Created)
}

#[cfg(feature = "local-store")]
fn stage(store: &Workspace, session: &Session) -> Result<(Preview, Directory)> {
    if !needs_review(session) {
        return Err("Project Creation Preview requires an unsaved native project.".into());
    }
    let doc = session.document();
    let project = &doc.input.project;
    crate::validate(doc)?;
    crate::validation::validate_new_ids(doc)?;
    crate::compat_conversion::require_conversion_record(doc, "Nothing was created.")?;
    if store.list()?.iter().any(|row| row.id == project.id) {
        return Err(format!("Project ID {} already exists. Choose a different ID.", project.id));
    }
    // Admin Preferences, ID Lengths: every ID of the new project was typed for it.
    store.admin_preferences()?.settings.id_lengths.check_new_ids(None, doc)?;
    let destination = store.path().canonicalize().map_err(error)?;
    let eps = store.eps_directory()?;
    let preview_sha256 = sha256(&json(&("native_project_creation_v1", &destination, &eps, session.state()))?);
    let preview = Preview {
        preview_sha256,
        destination,
        project: project.id.clone(),
        name: doc.name.clone(),
        planned_start: project.planned_start.clone(),
        data_date: project.data_date.clone(),
        calendar: doc.input.calendar.id.clone(),
        eps_revision: eps.revision,
        settings: doc.settings.clone(),
        calculation: session.state().calculation.clone(),
    };
    Ok((preview, eps))
}

#[cfg(feature = "local-store")]
pub fn preview(store: &Workspace, session: &Session) -> Result<Preview> {
    stage(store, session).map(|(preview, _)| preview)
}

#[cfg(feature = "local-store")]
pub fn commit(store: &mut Workspace, session: &mut Session, approved: &str) -> Result<i64> {
    let (preview, eps) = stage(store, session)?;
    if preview.preview_sha256 != approved {
        return Err("New Project Preview mismatch. Preview the project again.".into());
    }
    let bytes = json(session.state())?;
    let revision = store.commit_project_creation(session.state(), &eps)?;
    session.mark_saved(revision, bytes);
    Ok(revision)
}
