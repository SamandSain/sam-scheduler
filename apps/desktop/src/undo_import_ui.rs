//! File > Undo Last Import (r23-import, B7). The question names the file, the time and each project the import added
//! or replaced, then does exactly what its Preview said, on its own thread so the window never blocks. A project the
//! import added is removed; a replaced one gets its earlier revision back as a new revision (so the undo is itself in
//! Revision History). It is refused, in plain words, once anything has changed a project since the import. Rules:
//! crates/commands import_safety.rs; the command line and MCP run the same Preview and Commit.
use crate::lang::{told, tr, trs};
use crate::app::{Action, App};
use eframe::egui;
use sam_commands::import_safety::{self, UndoPreview};
use sam_storage::Workspace;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Debug)]
pub(crate) struct UndoImport {
    workspace: PathBuf,
    preview: Result<UndoPreview, String>,
    status: Option<String>,
    waiting: Option<Receiver<Result<String, String>>>,
    refresh: bool,
}

impl UndoImport {
    pub(crate) fn new(app: &App) -> Self {
        let preview = if app.lan.active() {
            Err("Undo Last Import works on a workspace on this computer.".to_owned())
        } else {
            Workspace::open_read_only(&app.workspace_path).and_then(|store| import_safety::preview_undo(&store))
        };
        Self { workspace: app.workspace_path.clone(), preview, status: None, waiting: None, refresh: false }
    }

    /// The project list needs reading again once the import is undone.
    pub(crate) fn take_action(&mut self) -> Option<Action> {
        std::mem::take(&mut self.refresh).then_some(Action::Refresh)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Undo Last Import");
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    outcome = Some(match result {
                        Ok(message) => {
                            self.status = Some(message.clone());
                            self.refresh = true;
                            Ok(message)
                        }
                        Err(error) => Err(error),
                    });
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Undoing the import\u{2026}"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    outcome = Some(Err("The undo stopped. Check the project list before trying again.".into()));
                }
            }
        }
        let idle = self.waiting.is_none();
        let mut task = None;
        match (&self.status, &self.preview) {
            (Some(done), _) => {
                ui.label(told(done.as_str()));
            }
            (None, Err(reason)) => {
                ui.label(told(reason.as_str()));
            }
            (None, Ok(preview)) => {
                ui.label(trs(format!("This takes back the import of {} made on {}.", preview.source, preview.time_text)));
                crate::kit::rule(ui);
                egui::ScrollArea::vertical().max_height(260.).id_salt("undo-import-lines").show(ui, |ui| {
                    for line in &preview.lines {
                        ui.label(told(line));
                    }
                });
                ui.label(trs(format!("The workspace as it was before the import is saved at {}.", preview.backup)));
                let open_project = app.session.is_some();
                if let Some(reason) = &preview.refusal {
                    crate::kit::rule(ui);
                    ui.label(told(reason.as_str()));
                } else if open_project {
                    ui.label(tr("Close the open project first: the import may have changed it."));
                }
                let allowed = idle && preview.refusal.is_none() && !open_project;
                if ui.add_enabled(allowed, crate::kit::cmd("Undo Import")).on_hover_text(tr("Does exactly what is listed above; nothing else changes")).clicked() {
                    task = Some(preview.preview_sha256.clone());
                }
            }
        }
        let mut close = false;
        crate::kit::row(ui, |ui| {
            let caption = if self.status.is_some() || self.preview.is_err() { "Close" } else { "Cancel" };
            close = crate::dialogs::column_button(ui, crate::kit::cmd(caption)).clicked();
        });
        if let Some(sha) = task {
            let (tx, rx) = mpsc::channel();
            let (workspace, context) = (self.workspace.clone(), ctx.clone());
            let started = std::thread::Builder::new().name("sam-undo-import".into()).spawn(move || {
                let result = sam_commands::on_command_stack(|| {
                    let mut store = Workspace::open(&workspace)?;
                    let receipt = import_safety::commit_undo(&mut store, &sha)?;
                    Ok(format!(
                        "The import is undone: {} project(s) removed, {} restored to their earlier revision. A backup of the workspace before the undo is at {}.",
                        receipt.removed.len(), receipt.restored.len(), receipt.backup
))
                });
                let _ = tx.send(result);
                context.request_repaint();
            });
            match started {
                Ok(_) => self.waiting = Some(rx),
                Err(error) => outcome = Some(Err(format!("Could not start the undo: {error}"))),
            }
        }
        (close, outcome)
    }
}
