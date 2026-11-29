//! A new Project ID from the Projects window's ID cell or Project Details > General. The 25.12 release help,
//! "General tab - Project Details": "You can type a new unique ID in this field or directly in the ID cell within the
//! hierarchy display." The change goes through Review Changes, which lists the project's own records and every
//! workspace record that follows; Confirm writes it at once (sam_commands project_rename), and Undo stages the old ID
//! again for Commit. A shared project previews and commits it through the server's rename route (lan/project_rename.rs).
use crate::app::App;
use crate::cell_edit::Table;
use crate::review::{Follow, Staged};
use sam_commands::{Command, ReviewRoute};

impl App {
    /// Stage a new Project ID for the open project in Review Changes.
    pub(crate) fn rename_project(&mut self, new_id: &str) -> Result<(), String> {
        if self.lan.busy() {
            return Err("A shared workspace request is still running.".into());
        }
        if self.lan.active() {
            return self.queue_shared_project_rename(new_id);
        }
        self.require_modal_drafts_saved()?;
        let session = self.session.as_ref().ok_or("Open a project first.")?;
        sam_commands::project_rename::check_project_id(new_id)?;
        let command = Command::RenameProject { new_id: new_id.to_owned() };
        if session.revision() == 0 {
            // A new project not yet committed: the ID is simply part of what its first Commit stores.
            return self.apply(command);
        }
        if session.dirty() {
            return Err("Commit (F10) or undo the other changes first: a new Project ID is written at once, on its own. Nothing was changed.".into());
        }
        if !self.open_projects.other.is_empty() {
            return Err("Close the other open projects first: a new Project ID is written to every project that names it. Nothing was changed.".into());
        }
        let store = self.store.as_ref().ok_or("No workspace is open")?;
        let old = session.stored_project_id().to_owned();
        let ReviewRoute::Review(mut preview) = session.route_for_review(command)? else {
            return Err("The new Project ID could not be ready to review. Nothing was changed.".into());
        };
        preview.extend_lines(sam_commands::project_rename::workspace_lines(store, &old, new_id)?);
        self.review_staged = Some(Staged {
            preview,
            done: Some(format!("Project ID changed from {old} to {new_id} and saved; every record naming it follows. Undo is available.")),
            follow: Some(Follow::ProjectRenamed { old, new: new_id.to_owned() }),
            shared: false,
        });
        Ok(())
    }

    /// Once a new Project ID is stored, the window's own lists name it: the Projects window, File > Recent Projects,
    /// the selected and default project and any error noted against the old ID.
    pub(crate) fn follow_project_rename(&mut self, old: &str, new: &str) {
        let mut renamed = false;
        for id in self.recent_projects.iter_mut().filter(|id| *id == old) {
            *id = new.to_owned();
            renamed = true;
        }
        if renamed {
            crate::recent_projects::save(&self.workspace_path, &self.recent_projects);
        }
        if self.selected_project == old {
            self.selected_project = new.to_owned();
        }
        if self.open_projects.default_project == old {
            self.open_projects.default_project = new.to_owned();
        }
        self.project_errors.remove(old);
        self.rekey_cell_row(Table::Projects, old, new);
        if let Err(error) = self.refresh_projects() {
            self.report(Err(error));
        }
        self.refresh_layout();
    }
}
