//! N32/N33: a shared project opened with Large text data fields on demand. The server's deferred read
//! holds `NOT_LOADED` placeholders for each notebook and feedback text; the Notebook and Feedback tabs read the
//! object a planner opens through the revision-bound project-detail route and show it read-only. Until a full read
//! replaces the deferred one (Refresh, F5), `Lan::can_edit` is off, `saved_session` refuses exports and
//! `allowed` limits the menus to commands that only look, so a placeholder is never saved, copied, printed or
//! exported. Imported projects keep these texts in their retained source, read here on demand as well.
use crate::lang::{told, tr, trs};
use super::{Lan, Reply};
use crate::{app::App, menus::Cmd};
use eframe::egui;
use sam_commands::project_payload::{self, Content, Deferral, Object, Payload};
use sam_domain::{activity_details::{FeedbackKind, Record}, workspace::ProjectDocument};
use std::collections::BTreeMap;

/// Why a whole-project command waits while large text is deferred.
pub(crate) const REFUSAL: &str = "Large text data fields are loaded on demand for this shared project, so editing, copying, printing and exporting wait until all of it is read. Choose Refresh (F5) to read all details, or turn off Edit > User Preferences > Application > Load large text data fields on demand.";

#[derive(Default)]
pub(super) struct LargeText {
    deferral: Option<Deferral>,
    details: BTreeMap<Object, Detail>,
}

enum Detail {
    Loading,
    Loaded(Payload),
    Failed(String),
}

impl LargeText {
    pub(super) fn new(deferral: Option<Deferral>) -> Self {
        Self { deferral, details: BTreeMap::new() }
    }
    pub(super) fn pending(&self) -> bool {
        self.deferral.is_some()
    }
}

pub(super) struct DetailReply {
    object: Object,
    revision: i64,
    result: Result<Payload, String>,
}

/// What the status line says when a whole-project command starts the full read (N32 hydration).
pub(crate) const HYDRATING: &str = "Reading all details of this shared project first (Large text data fields are loaded on demand). Choose the command again when the read finishes.";

/// True when running `cmd` should first read every deferred detail: large text is pending, no other shared request is
/// running, and the command is one that needs the whole project. The full read never edits or saves anything.
pub(crate) fn hydrates(pending: bool, busy: bool, cmd: Cmd) -> bool {
    pending && !busy && !allowed(cmd)
}

/// Commands that only look at the open project stay available while its large text is deferred.
pub(crate) fn allowed(cmd: Cmd) -> bool {
    matches!(cmd,
        Cmd::OpenShared | Cmd::CloseAll | Cmd::Exit | Cmd::Refresh | Cmd::About | Cmd::UserPreferences
        | Cmd::Go(..) | Cmd::OpenSelectedProject | Cmd::Find | Cmd::FindNext | Cmd::SelectAll
        | Cmd::ShowDetails | Cmd::HideDetails | Cmd::ToggleDetails | Cmd::ShowTraceLogic | Cmd::CustomizeDetails
        | Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::RelationshipLines | Cmd::NetworkView | Cmd::VisualizerView
        | Cmd::HierarchyChart | Cmd::ChartArrange(_) | Cmd::ChartAlign(_) | Cmd::ChartTemplate(_) | Cmd::ChartCustomize
        | Cmd::ChartFontColors | Cmd::ShowTable | Cmd::ShowGantt | Cmd::GanttOptions | Cmd::LineNumbers
        | Cmd::ToggleStatusBar | Cmd::ToggleHints | Cmd::ExpandAll | Cmd::CollapseAll | Cmd::CollapseTo
        | Cmd::ToggleToolbar(_) | Cmd::ResetToolbars | Cmd::TabGroupHorizontal | Cmd::TabGroupVertical
        | Cmd::TabGroupMerge | Cmd::TileHorizontally | Cmd::TileVertically)
}

impl Lan {
    /// True while the open shared project holds deferred large text placeholders.
    pub(crate) fn large_text_pending(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| r.large_text.pending())
    }

    fn start_large_text_read(&mut self, ctx: &egui::Context, object: Object) -> Result<(), String> {
        let r = self.remote.as_mut().ok_or("No shared project is open.")?;
        let deferral = r.large_text.deferral.as_ref().ok_or("All large text of this project is already read.")?;
        let request = deferral.request(&object)?;
        let (client, id, revision) = (r.client.clone(), r.id.clone(), deferral.revision);
        r.large_text.details.insert(object.clone(), Detail::Loading);
        let started = self.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.project_detail(&id, &request)).map_err(|error| error.to_string());
            Reply::LargeText(Box::new(DetailReply { object, revision, result }))
        }));
        if started.is_err()
            && let Some(r) = self.remote.as_mut()
        {
            r.large_text.details.retain(|_, detail| !matches!(detail, Detail::Loading));
        }
        started
    }
}

impl App {
    /// While large text is deferred, draws the Notebook or Feedback tab for `object` read-only, reading the object on
    /// first visit. False when nothing is deferred, so the caller draws its usual tab.
    pub(crate) fn deferred_text_pane(&mut self, ui: &mut egui::Ui, object: Object) -> bool {
        let Some(remote) = self.lan.remote.as_ref() else { return false };
        let Some(deferral) = remote.large_text.deferral.as_ref() else { return false };
        ui.small(trs(format!(
            "Long text is loaded when needed ({} KB not loaded yet). This tab is read-only until it is all loaded.",
            deferral.bytes().div_ceil(1024)
)));
        if !deferral.pending(&object) {
            ui.label(tr("Nothing on this tab was deferred."));
        } else {
            let start = match remote.large_text.details.get(&object) {
                None => !self.lan.busy(),
                Some(Detail::Loading) => {
                    ui.label(tr("Reading from the server…"));
                    false
                }
                Some(Detail::Loaded(payload)) => {
                    show_content(ui, &payload.content);
                    false
                }
                Some(Detail::Failed(error)) => {
                    ui.colored_label(crate::theme::CRITICAL, told(error));
                    ui.button(tr("Read again")).clicked()
                }
            };
            if remote.large_text.details.get(&object).is_none() && self.lan.busy() {
                ui.label(tr("Waiting for another shared request to finish…"));
            }
            if start {
                let ctx = ui.ctx().clone();
                if let Err(error) = self.lan.start_large_text_read(&ctx, object) {
                    self.report(Err(error));
                }
            }
        }
        if ui.button(tr("Read all details (Refresh)")).clicked() {
            let ctx = ui.ctx().clone();
            let result = self.start_shared_refresh(&ctx);
            if let Err(error) = result {
                self.report(Err(error));
            }
        }
        true
    }

    pub(super) fn receive_large_text(&mut self, reply: DetailReply) -> Result<String, String> {
        let DetailReply { object, revision, result } = reply;
        let r = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let Some(deferral) = r.large_text.deferral.as_ref().filter(|d| d.revision == revision) else {
            // A Refresh already replaced the deferred read; this answer is for an older revision.
            return Ok("All details are read.".into());
        };
        let checked = result.and_then(|payload| deferral.accepts(&payload).map(|()| payload));
        let (detail, message) = match checked {
            Ok(payload) => (Detail::Loaded(payload), Ok("Detail read.".to_owned())),
            Err(error) => (Detail::Failed(error.clone()), Err(error)),
        };
        r.large_text.details.insert(object, detail);
        message
    }
}

/// A detail read-only: notebook topics (formatted ones as formatted), feedback entries, or resource notes.
pub(crate) fn show_content(ui: &mut egui::Ui, content: &Content) {
    match content {
        Content::Notebook(notes) => {
            if notes.is_empty() {
                ui.label(tr("No notebook topics on this activity."));
            }
            for note in notes {
                ui.label(format!("{} — {}{}", note.topic_id, note.topic, if note.html.is_some() { " (formatted)" } else { "" }));
                match &note.html {
                    Some(html) => crate::rich_text::show(ui, html),
                    None => {
                        ui.label(told(note.text.as_str()));
                    }
                }
                ui.separator();
            }
        }
        Content::ResourceFeedback(records) => {
            if records.is_empty() {
                ui.label(tr("No feedback on this activity."));
            }
            for record in records {
                let Record::Feedback { id, direction, resource_id, text, unread, .. } = record else { continue };
                let who = if resource_id.is_empty() { "all resources".to_owned() } else { resource_id.clone() };
                ui.horizontal_wrapped(|ui| {
                    ui.label(match direction {
                        FeedbackKind::NoteToResource => trs(format!("{id} - Note to {who}")),
                        FeedbackKind::ResourceFeedback => trs(format!("{id} - Feedback from {who}")),
                    });
                    if *unread {
                        ui.colored_label(crate::theme::CRITICAL, tr("New"));
                    }
                    ui.label(told(text.as_str()));
                });
            }
        }
        Content::ResourceNotes(notes) => {
            if notes.text.is_empty() {
                ui.label(tr("No notes on this resource."));
            } else {
                match notes.format {
                    project_payload::NotesFormat::Html => crate::rich_text::show(ui, &notes.text),
                    project_payload::NotesFormat::Text => {
                        ui.label(notes.text.as_str());
                    }
                }
            }
        }
        Content::Calendar(calendar) => {
            ui.label(trs(format!("Calendar {}", calendar.id)));
        }
    }
}

/// An imported project's notebook or feedback from its retained source, read when asked and kept for this
/// revision in the window's memory. The source is already in the open project; nothing is requested or saved.
pub(crate) fn retained_detail(ui: &mut egui::Ui, doc: &ProjectDocument, revision: i64, object: Object, label: &str) {
    let key = egui::Id::unique(("retained-detail", doc.input.project.id.as_str(), revision, &object));
    let cached: Option<Result<Payload, String>> = ui.data_mut(|data| data.get_temp(key));
    match cached {
        None => {
            if ui.button(told(label)).clicked() {
                let request = project_payload::Request { version: project_payload::VERSION, expected_revision: revision, object };
                let result = project_payload::materialized(doc, revision, &request);
                ui.data_mut(|data| data.insert_temp(key, result));
            }
        }
        Some(Ok(payload)) => show_content(ui, &payload.content),
        Some(Err(error)) => {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not run yet.
    #[test]
    fn looking_commands_stay_and_whole_project_commands_read_everything_first() {
        assert!(allowed(Cmd::ZoomIn) && allowed(Cmd::Refresh) && allowed(Cmd::Find));
        assert!(!allowed(Cmd::Schedule) && !allowed(Cmd::Commit), "nothing that edits or saves runs on placeholder text");
        assert!(hydrates(true, false, Cmd::Schedule));
        assert!(!hydrates(true, true, Cmd::Schedule), "never while another shared request runs");
        assert!(!hydrates(false, false, Cmd::Schedule), "nothing deferred: nothing to read");
        assert!(!hydrates(true, false, Cmd::ZoomIn), "a looking command needs no full read");
    }
}
