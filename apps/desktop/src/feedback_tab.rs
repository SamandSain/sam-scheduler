//! Activity Details > Feedback tab (ACTIVITIES-019, local part): notes to resources and
//! retained resource feedback, with a new-feedback flag until the manager marks it read.
//! Every change is one `EditActivityDetails` command through `App::apply`, so a local Apply
//! opens Review Changes and a shared project previews it on the server. The draft lives in
//! egui memory, not in `App`, so it is not an unfinished-draft guard for Save or Undo.
//! Resources entering feedback through EPPM Progress Reporter / Team Member is not built.
use crate::lang::{told, tr};
use crate::app::App;
use eframe::egui;
use sam_commands::Command;

pub(crate) const FEEDBACK_NOTE: &str = "Notes to resources and feedback from resources, kept with the activity. The New Feedback column counts feedback not yet marked read. Resources cannot send feedback themselves: that needs EPPM Progress Reporter, which SAM does not provide, so feedback is entered here.";
use sam_domain::{
    activity_details::{self, Edit, FeedbackKind, Record},
    workspace::ProjectDocument,
};

#[derive(Clone)]
struct FeedbackDraft {
    resource_id: String,
    text: String,
    from_resource: bool,
}

impl Default for FeedbackDraft {
    fn default() -> Self {
        Self { resource_id: String::new(), text: String::new(), from_resource: false }
    }
}

/// The next unused feedback ID on an activity: F1, F2,... (case-insensitive).
pub(crate) fn next_feedback_id(records: &[Record], activity_id: &str) -> String {
    let used = |n: usize| {
        records.iter().any(|r| matches!(r, Record::Feedback { activity_id: a, id, .. }
            if a == activity_id && id.eq_ignore_ascii_case(&format!("F{n}"))))
    };
    (1..).find(|n| !used(*n)).map(|n| format!("F{n}")).unwrap_or_default()
}

impl App {
    fn send_feedback(&mut self, edit: Edit, done: &str) {
        let result = self.apply(Command::EditActivityDetails { edit }).map(|()| done.to_owned());
        self.report(result);
    }

    pub fn feedback_details(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity_id: &str) {
        crate::theme::strong(ui, tr("Activity feedback"));
        let object = sam_commands::project_payload::Object::ResourceFeedback { activity_id: activity_id.to_owned() };
        if self.deferred_text_pane(ui, object.clone()) {
            return;
        }
        // A Microsoft Project or SDEF projection is not a source and retains no feedback (X11).
        if doc.has_compat_source() {
            // N32: the retained notes to resources (TASKNOTE) and feedback (TASKFDBK), read when asked, read-only.
            let revision = self.session.as_ref().map_or(0, sam_commands::Session::revision);
            ui.collapsing(tr("All notes and feedback, with those in the imported source file"), |ui| {
                crate::lan::large_text::retained_detail(ui, doc, revision, object, "Read the source notes and feedback");
            });
        }
        let records = match activity_details::editable(doc) {
            Ok(records) => records,
            Err(error) => {
                ui.colored_label(crate::theme::CRITICAL, told(error));
                return;
            }
        };
        // The standard Feedback tab: "Notes to Resources" and "Feedback from Resources" side by side, each a list over a text
        // box with Add; the New box on the right is checked while feedback is unread and marks it read when cleared.
        let key = egui::Id::new("activity-feedback-draft");
        let mut draft = ui.data_mut(|d| d.get_temp::<FeedbackDraft>(key)).unwrap_or_default();
        let (mut note_text, mut feedback_text) = (std::mem::take(&mut draft.text), draft.resource_id.clone());
        let mut edit: Option<(Edit, &str)> = None;
        let new_id = next_feedback_id(&records, activity_id);
        ui.columns(2, |cols| {
            for (side, ui) in cols.iter_mut().enumerate() {
                let from_resource = side == 1;
                let kind = if from_resource { FeedbackKind::ResourceFeedback } else { FeedbackKind::NoteToResource };
                crate::kit::row(ui, |ui| {
                    crate::theme::strong(ui, if from_resource { tr("Feedback from Resources") } else { tr("Notes to Resources") });
                    if from_resource {
                        let unread = records.iter().any(|r| matches!(r, Record::Feedback { activity_id: o, direction, unread: true, .. }
                            if o == activity_id && *direction == FeedbackKind::ResourceFeedback));
                        let mut new = unread;
                        if ui.add_enabled(unread, egui::Checkbox::new(&mut new, tr("New"))).changed() && !new {
                            for r in &records {
                                if let Record::Feedback { activity_id: o, id, direction, unread: true, .. } = r
                                    && o == activity_id && *direction == FeedbackKind::ResourceFeedback
                                {
                                    edit = Some((Edit::MarkFeedbackRead { activity_id: o.clone(), id: id.clone() }, "Feedback marked read; Commit saves changes."));
                                }
                            }
                        }
                    }
                });
                egui::ScrollArea::vertical().id_salt(("feedback-list", side)).max_height(90.).show(ui, |ui| {
                    let mut shown = 0;
                    for r in &records {
                        let Record::Feedback { activity_id: owner, id, direction, resource_id, text, .. } = r else { continue };
                        if owner != activity_id || *direction != kind {
                            continue;
                        }
                        shown += 1;
                        ui.horizontal_wrapped(|ui| {
                            if !resource_id.is_empty() {
                                crate::theme::strong(ui, resource_id.as_str());
                            }
                            ui.label(told(text.as_str()));
                            if ui.small_button(tr("Remove")).clicked() {
                                edit = Some((Edit::RemoveFeedback { activity_id: owner.clone(), id: id.clone() }, "Feedback removed; Commit saves changes."));
                            }
                        });
                    }
                    if shown == 0 {
                        ui.label("");
                    }
                });
                let text = if from_resource { &mut feedback_text } else { &mut note_text };
                let l = ui.label(if from_resource { tr("Feedback text") } else { tr("Note text") });
                ui.add(egui::TextEdit::multiline(text).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(l.id);
                // Both sides show the standard "Add"; the screen reader name tells them apart.
                if ui.add_enabled(!text.trim().is_empty(), crate::kit::cmd("Add"))
.accessible_name(if from_resource { tr("Add feedback") } else { tr("Add note") })
.clicked() {
                    let record = Record::Feedback {
                        activity_id: activity_id.to_owned(),
                        id: new_id.clone(),
                        direction: kind,
                        resource_id: String::new(),
                        text: text.clone(),
                        unread: from_resource,
                    };
                    edit = Some((Edit::Save { record, replace: false }, "Feedback added; Commit saves changes."));
                    text.clear();
                }
            }
        });
        draft.text = note_text;
        draft.resource_id = feedback_text;
        if let Some((edit, done)) = edit {
            self.send_feedback(edit, done);
        }
        ui.data_mut(|d| d.insert_temp(key, draft));
    }
}
