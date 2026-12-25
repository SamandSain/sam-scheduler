//! Revision History of a company project (Admin > Project Revision History): the saved versions the server lists,
//! newest first, who saved each and when. It only reads. The list is asked of the server on its own thread so the
//! window never blocks, and read again each time the window is opened.
use crate::lang::{told, tr, trs};
use super::Lan;
use crate::app::App;
use eframe::egui;
use sam_commands::lan::RevisionHistory;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(crate) struct Panel {
    rx: Option<Receiver<Result<RevisionHistory, String>>>,
    shown: Option<Result<RevisionHistory, String>>,
    asked: bool,
}

impl Lan {
    /// The window is being opened: forget the last list so it is read again.
    pub(crate) fn reset_history(&mut self) {
        self.history = Panel::default();
    }
}

/// The saved-by text of one version: the account, and the connected app when one saved for it.
pub(crate) fn saved_by(entry: &sam_commands::lan::RevisionEntry) -> String {
    match (&entry.saved_by, &entry.via_app) {
        (Some(who), Some(app)) => format!("{who} (through {app})"),
        (Some(who), None) => who.clone(),
        (None, _) => "the server".to_owned(),
    }
}

impl App {
    /// The body of the Revision History window for a company project.
    pub(crate) fn shared_history_body(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(rx) = &self.lan.history.rx {
            match rx.try_recv() {
                Ok(answer) => {
                    self.lan.history.rx = None;
                    self.lan.history.shown = Some(answer);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Err(TryRecvError::Disconnected) => {
                    self.lan.history.rx = None;
                    self.lan.history.shown = Some(Err("The request stopped before the server answered. Close this window and open it again.".into()));
                }
            }
        }
        if !self.lan.history.asked {
            self.lan.history.asked = true;
            if let Some((client, id)) = self.lan.remote.as_ref().map(|r| (r.client.clone(), r.id.clone())) {
                match crate::jobs::spawn("sam-history", &ctx, crate::jobs::job!(move {
                    crate::jobs::wait!(client.revision_history(&id)).map_err(|e| e.to_string())
                })) {
                    Ok(rx) => self.lan.history.rx = Some(rx),
                    Err(error) => self.lan.history.shown = Some(Err(format!("Could not start the request: {error}"))),
                }
            }
        }
        ui.label(tr("Every saved version of this project on the server, newest first. This window only shows them: it does not change the project."));
        match &self.lan.history.shown {
            None => {
                ui.label(tr("Reading the versions from the server..."));
            }
            Some(Err(error)) => {
                ui.colored_label(crate::theme::CRITICAL, told(error));
            }
            Some(Ok(history)) => {
                egui::ScrollArea::vertical().max_height(350.).show(ui, |ui| {
                    crate::layout::table_grid("shared-revision-history").striped(true).show(ui, |ui| {
                        for heading in ["Version", "Saved (UTC)", "Saved by"] {
                            crate::theme::strong(ui, told(heading));
                        }
                        ui.end_row();
                        for entry in &history.revisions {
                            ui.label(if entry.revision == history.head_revision { trs(format!("{} (current)", entry.revision)) } else { entry.revision.to_string() });
                            ui.label(&entry.saved_at);
                            ui.label(saved_by(entry));
                            ui.end_row();
                        }
                    });
                });
                if history.more {
                    ui.small(trs(format!("Showing the newest {} versions.", history.revisions.len())));
                }
            }
        }
    }
}
