//! The Copy or Delete Project window (Admin > Copy or Delete Project...): reviewed project copy and guarded project
//! delete (STRUCTURE-015, SAM specification: The standard behaviour does both from the Enterprise Projects window of an the database database).
//! With a SAM server named it works on that server's project through the planner's own account; with the server left
//! empty it works on the open standalone workspace file. Every change is a Preview first, then a Commit of exactly
//! that Preview; the rules are crates/commands project_copy.rs (workspace) and the server's store/project_copy.rs.
//! Each call runs on its own thread so the window never blocks.
use crate::lang::{told, tr, trs};
use crate::app::{Action, App};
use eframe::egui;
use sam_commands::{
    lan::PreviewCommit,
    project_copy::{CopyPreview, CopyRequest, DeletePreview, DeleteRequest, Options},
};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Clone, Debug)]
enum Review {
    Copy { request: CopyRequest, preview: CopyPreview },
    Delete { request: DeleteRequest, preview: DeletePreview },
}

enum Task {
    PreviewCopy(CopyRequest),
    CommitCopy(PreviewCommit<CopyRequest>),
    PreviewDelete(DeleteRequest),
    CommitDelete(PreviewCommit<DeleteRequest>),
}

enum Outcome {
    Reviewed(Review),
    Done(String),
}

fn work(server: &str, workspace: &Path, task: Task) -> Result<Outcome, String> {
    use sam_commands::project_copy as rules;
    let shared = !server.is_empty();
    let fail = |e: sam_lan_client::RequestError| e.to_string();
    match task {
        Task::PreviewCopy(request) => {
            let preview = if shared {
                Client::from_env(server)?.preview_project_copy(&request).map_err(fail)?
            } else {
                rules::copy_preview(&Workspace::open_read_only(workspace)?, &request)?
            };
            Ok(Outcome::Reviewed(Review::Copy { request, preview }))
        }
        Task::CommitCopy(approval) => {
            let receipt = if shared {
                Client::from_env(server)?.commit_project_copy(&approval).map_err(fail)?
            } else {
                rules::copy_commit(&mut Workspace::open(workspace)?, approval)?
            };
            Ok(Outcome::Done(format!(
                "Copied {} as {} (revision {}). Refresh the project list to see it.",
                receipt.source, receipt.project, receipt.revision
)))
        }
        Task::PreviewDelete(request) => {
            let preview = if shared {
                Client::from_env(server)?.preview_project_delete(&request).map_err(fail)?
            } else {
                rules::delete_preview(&Workspace::open_read_only(workspace)?, &request)?
            };
            Ok(Outcome::Reviewed(Review::Delete { request, preview }))
        }
        Task::CommitDelete(approval) => {
            let receipt = if shared {
                Client::from_env(server)?.commit_project_delete(&approval).map_err(fail)?
            } else {
                rules::delete_commit(&mut Workspace::open(workspace)?, approval)?
            };
            Ok(Outcome::Done(format!(
                "Deleted {} with {} stored revisions{}.",
                receipt.project,
                receipt.revisions_removed,
                if receipt.placement_removed { " and its EPS placement" } else { "" }
)))
        }
    }
}

fn start(ctx: &egui::Context, server: String, workspace: PathBuf, task: Task) -> Result<Receiver<Result<Outcome, String>>, String> {
    let (tx, rx) = mpsc::channel();
    let context = ctx.clone();
    std::thread::Builder::new()
.name("sam-project-copy".into())
.spawn(move || {
            let result = sam_commands::on_command_stack(|| work(&server, &workspace, task));
            let _ = tx.send(result);
            context.request_repaint();
        })
.map_err(|error| format!("Could not start the project copy request: {error}"))?;
    Ok(rx)
}

#[derive(Debug)]
pub(crate) struct CopyDelete {
    server: String,
    project: String,
    new_id: String,
    new_name: String,
    options: Options,
    /// What the delete must be typed as before it is allowed.
    confirm: String,
    review: Option<Review>,
    status: Option<String>,
    waiting: Option<Receiver<Result<Outcome, String>>>,
    refresh: bool,
}

/// True when a Preview still describes what the fields now say; any edit makes the Preview stale.
fn copy_matches(review: &CopyRequest, now: &CopyRequest) -> bool {
    review == now
}

fn delete_matches(review: &DeleteRequest, now: &DeleteRequest) -> bool {
    review == now
}

impl CopyDelete {
    pub(crate) fn new(app: &App) -> Self {
        let (server, shared_id) = app.lan.target();
        let project = if shared_id.is_empty() {
            app.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default()
        } else {
            shared_id
        };
        let new_id = if project.is_empty() { String::new() } else { format!("{project}-COPY") };
        Self {
            server, project, new_id, new_name: String::new(), options: Options::all(), confirm: String::new(),
            review: None, status: None, waiting: None, refresh: false,
        }
    }

    /// The window for one project of the Projects window.
    pub(crate) fn for_project(app: &App, project: &str) -> Self {
        let mut window = Self::new(app);
        window.project = project.to_owned();
        window.new_id = format!("{project}-COPY");
        window
    }

    fn copy_request(&self) -> CopyRequest {
        CopyRequest {
            source: self.project.trim().to_owned(),
            new_id: self.new_id.trim().to_owned(),
            new_name: self.new_name.trim().to_owned(),
            options: self.options,
        }
    }

    fn delete_request(&self) -> DeleteRequest {
        DeleteRequest { project: self.project.trim().to_owned() }
    }

    /// The project list needs reading again after a copy or delete in the open workspace file.
    pub(crate) fn take_action(&mut self) -> Option<Action> {
        std::mem::take(&mut self.refresh).then_some(Action::Refresh)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Copy or Delete Project");
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    outcome = Some(match result {
                        Ok(Outcome::Reviewed(review)) => {
                            self.review = Some(review);
                            Ok("Review the Preview below, then commit it or change the settings.".to_owned())
                        }
                        Ok(Outcome::Done(message)) => {
                            self.review = None;
                            self.confirm.clear();
                            self.status = Some(message.clone());
                            self.refresh = self.server.trim().is_empty();
                            Ok(message)
                        }
                        Err(error) => Err(error),
                    });
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Contacting the project…"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    outcome = Some(Err("The request stopped. Check the project list before trying again.".into()));
                }
            }
        }
        ui.label(
            tr("A copy carries what you choose and stays in the same place in the project structure. A delete removes the project and its \
             history and cannot be undone. Both show a Preview first."),
);
        if crate::menus::later_ui() {
            let label = ui.label(tr("SAM Server (leave empty for this workspace)"));
            ui.add(egui::TextEdit::singleline(&mut self.server)).labelled_by(label.id);
        }
        let label = ui.label(tr("Project ID (the project to copy or delete)"));
        ui.add(egui::TextEdit::singleline(&mut self.project)).labelled_by(label.id);
        let label = ui.label(tr("New project ID (for a copy)"));
        let first = ui.add(egui::TextEdit::singleline(&mut self.new_id)).labelled_by(label.id);
        crate::kit::first_field(ui, &first);
        let label = ui.label(tr("New project name (for a copy)"));
        ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(crate::kit::within(ui, 420.))).labelled_by(label.id);
        ui.label(tr("The copy carries the schedule, and also:"));
        crate::layout::form_grid("copy-options").num_columns(2).show(ui, |ui| {
            ui.checkbox(&mut self.options.baselines, tr("Baselines"));
            ui.checkbox(&mut self.options.resources, tr("Resources and assignments"));
            ui.end_row();
            ui.checkbox(&mut self.options.finance, tr("Finance and costs"));
            ui.checkbox(&mut self.options.codes_and_fields, tr("Codes and fields"));
            ui.end_row();
            ui.checkbox(&mut self.options.notes_and_details, tr("Notes, steps and details"));
            ui.checkbox(&mut self.options.issues, tr("Issues"));
            ui.end_row();
        });
        let copy_now = self.copy_request();
        let delete_now = self.delete_request();
        let idle = self.waiting.is_none();
        let mut task = None;
        match &self.review {
            Some(Review::Copy { request, preview }) => {
                let current = copy_matches(request, &copy_now);
                crate::kit::rule(ui);
                crate::theme::strong(ui, tr("Copy Preview"));
                egui::ScrollArea::vertical().max_height(220.).id_salt("copy-preview").show(ui, |ui| {
                    for line in &preview.lines {
                        ui.label(told(line));
                    }
                });
                if !current {
                    ui.label(tr("The settings changed after this Preview. Preview the copy again before committing."));
                }
                if ui.add_enabled(idle && current, crate::kit::cmd("Copy Project")).clicked() {
                    task = Some(Task::CommitCopy(PreviewCommit { request: request.clone(), preview_sha256: preview.preview_sha256.clone() }));
                }
            }
            Some(Review::Delete { request, preview }) => {
                let current = delete_matches(request, &delete_now);
                crate::kit::rule(ui);
                crate::theme::strong(ui, tr("Delete Preview"));
                egui::ScrollArea::vertical().max_height(220.).id_salt("delete-preview").show(ui, |ui| {
                    for line in &preview.lines {
                        ui.label(told(line));
                    }
                });
                if !current {
                    ui.label(tr("The project ID changed after this preview. Preview the delete again before committing."));
                }
                let refused = !preview.refusals.is_empty();
                let label = ui.label(trs(format!("Type {} to confirm the delete", request.project)));
                ui.add(egui::TextEdit::singleline(&mut self.confirm)).labelled_by(label.id);
                let confirmed = self.confirm.trim() == request.project;
                if ui.add_enabled(idle && current && !refused && confirmed, crate::kit::cmd("Delete Project")).clicked() {
                    task = Some(Task::CommitDelete(PreviewCommit { request: request.clone(), preview_sha256: preview.preview_sha256.clone() }));
                }
            }
            None => {}
        }
        if let Some(status) = &self.status {
            ui.label(told(status.as_str()));
        }
        let mut close = false;
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Copy\u{2026}"), |ui: &mut eframe::egui::Ui| ui.add_enabled(idle, crate::kit::cmd("Copy\u{2026}"))).on_hover_text(tr("Shows what the copy will contain; nothing is made until you commit it")).clicked() {
                task = Some(Task::PreviewCopy(copy_now.clone()));
            }
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Delete\u{2026}"), |ui: &mut eframe::egui::Ui| ui.add_enabled(idle, crate::kit::cmd("Delete\u{2026}"))).on_hover_text(tr("Shows what the delete will remove; nothing is removed until you commit it")).clicked() {
                task = Some(Task::PreviewDelete(delete_now.clone()));
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        if let Some(task) = task {
            match start(ctx, self.server.trim().to_owned(), app.workspace_path.clone(), task) {
                Ok(receiver) => self.waiting = Some(receiver),
                Err(error) => outcome = Some(Err(error)),
            }
        }
        (close, outcome)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_setting_makes_the_preview_stale() {
        let reviewed = CopyRequest { source: "A".into(), new_id: "B".into(), new_name: "Copy".into(), options: Options::all() };
        assert!(copy_matches(&reviewed, &reviewed.clone()));
        let mut changed = reviewed.clone();
        changed.options.issues = false;
        assert!(!copy_matches(&reviewed, &changed));
        changed = reviewed.clone();
        changed.new_id = "C".into();
        assert!(!copy_matches(&reviewed, &changed));
        assert!(!delete_matches(&DeleteRequest { project: "A".into() }, &DeleteRequest { project: "B".into() }));
    }
}
