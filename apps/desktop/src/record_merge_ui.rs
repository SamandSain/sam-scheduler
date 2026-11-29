//! The Merge with Latest Revision window. It opens
//! when a shared commit was refused because another user saved first: the edit made at the old revision is merged
//! record by record onto the project as it is now (`sam_commands::record_merge` on the server), conflicts are listed
//! with a choice each (mine or theirs), and Merge and Save commits exactly the reviewed merge. Each call runs on its
//! own thread so the window never blocks.
use crate::app::Action;
use eframe::egui;
use sam_commands::record_merge::{Commit, Preview, Request};
use sam_domain::workspace::ProjectState;
use sam_lan_client::Client;
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Debug)]
enum Done {
    Previewed(Box<Preview>),
    Saved(i64),
}

#[derive(Debug)]
pub(crate) struct RecordMerge {
    server: String,
    project: String,
    base_revision: i64,
    /// The whole project as the refused edit made it.
    state: Box<ProjectState>,
    /// Mine or theirs, by conflict path.
    choices: BTreeMap<String, String>,
    preview: Option<Preview>,
    status: Option<String>,
    waiting: Option<Receiver<Result<Done, String>>>,
    reopen: bool,
}

/// Which sides a conflict can take, in the window's words.
pub(crate) const SIDES: [(&str, &str); 2] = [("mine", "Keep my change"), ("theirs", "Keep the other change")];

impl RecordMerge {
    pub(crate) fn new(server: String, project: String, base_revision: i64, state: ProjectState) -> Self {
        Self {
            server, project, base_revision, state: Box::new(state), choices: BTreeMap::new(),
            preview: None, status: None, waiting: None, reopen: false,
        }
    }

    fn request(&self) -> Request {
        Request { base_revision: self.base_revision, state: (*self.state).clone(), resolutions: self.choices.clone() }
    }

    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce(Client) -> Result<Done, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let (server, context) = (self.server.clone(), ctx.clone());
        let spawned = std::thread::Builder::new().name("sam-record-merge".into()).spawn(move || {
            let _ = tx.send(Client::from_env(&server).and_then(work));
            context.request_repaint();
        });
        match spawned {
            Ok(_) => self.waiting = Some(rx),
            Err(error) => self.status = Some(format!("Could not start the merge request: {error}")),
        }
    }

    fn poll(&mut self) -> Option<Result<String, String>> {
        let rx = self.waiting.as_ref()?;
        let answer = match rx.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("The merge request stopped. Nothing was saved.".into()),
        };
        self.waiting = None;
        Some(match answer {
            Ok(Done::Previewed(preview)) => {
                let text = preview.sentence.clone();
                self.preview = Some(*preview);
                Ok(text)
            }
            Ok(Done::Saved(revision)) => {
                self.reopen = true;
                Ok(format!("Merge of {} saved. The project opens again to show it.", self.project))
            }
            Err(error) => Err(error),
        })
    }

    /// Open the shared project again once a merge is saved.
    pub(crate) fn take_action(&mut self) -> Option<Action> {
        std::mem::take(&mut self.reopen).then(|| Action::OpenShared { origin: self.server.clone(), id: self.project.clone() })
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut outcome = self.poll();
        if let Some(Err(error)) = &outcome {
            self.status = Some(error.clone());
        }
        let saved = matches!(&outcome, Some(Ok(_))) && self.reopen;
        crate::theme::heading(ui, "Merge with Latest Revision");
        ui.label(format!(
            "Your change to {} was made at revision {} and another user saved since. Changes to different records merge; a value both of you changed needs your choice. Nothing is saved until Merge and Save.",
            self.project, self.base_revision
));
        ui.small("Merging needs every project privilege and full visibility.");
        let busy = self.waiting.is_some();
        let mut changed = false;
        if let Some(preview) = &self.preview {
            crate::kit::rule(ui);
            ui.label(&preview.sentence);
            egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                for conflict in &preview.conflicts {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&conflict.sentence);
                        let mut side = self.choices.get(&conflict.path).cloned().unwrap_or_default();
                        let before = side.clone();
                        for (id, label) in SIDES {
                            ui.radio_value(&mut side, id.to_owned(), label);
                        }
                        if side != before {
                            self.choices.insert(conflict.path.clone(), side);
                            changed = true;
                        }
                    });
                }
            });
        }
        if changed {
            // A new choice gives a different merge: it must be previewed again before it can be saved.
            if let Some(preview) = &mut self.preview {
                preview.unresolved = vec!["(preview again)".into()];
            }
        }
        if let Some(status) = &self.status {
            ui.colored_label(crate::theme::CRITICAL, status);
        }
        let mut close = saved;
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, crate::kit::cmd("Preview Merge")).clicked() {
                self.status = None;
                let (id, request) = (self.project.clone(), self.request());
                self.start(ctx, move |client| client.record_merge_preview(&id, &request)
.map(|preview| Done::Previewed(Box::new(preview))).map_err(|e| e.to_string()));
                outcome = Some(Ok("Previewing the merge…".into()));
            }
            let ready = self.preview.as_ref().filter(|p| p.unresolved.is_empty());
            if ui.add_enabled(!busy && ready.is_some(), crate::kit::cmd("Merge and Save")).clicked()
                && let Some(preview) = ready
            {
                let commit = Commit {
                    request: self.request(), head_revision: preview.head_revision, preview_sha256: preview.preview_sha256.clone(),
                };
                let id = self.project.clone();
                self.start(ctx, move |client| client.record_merge_commit(&id, &commit)
.map(|saved| Done::Saved(saved.revision)).map_err(|e| e.to_string()));
                outcome = Some(Ok("Saving the merge…".into()));
            }
            if ui.add_enabled(!busy, crate::kit::cmd("Close")).clicked() {
                close = true;
            }
        });
        (close, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_sides_are_the_words_the_server_reads() {
        let words: Vec<_> = SIDES.iter().map(|(id, _)| *id).collect();
        assert_eq!(words, ["mine", "theirs"]);
        let raw: BTreeMap<String, String> = SIDES.iter().map(|(id, _)| (format!("/p/{id}"), (*id).to_owned())).collect();
        assert!(sam_commands::offline::parse_choices(&raw).is_ok());
    }
}
