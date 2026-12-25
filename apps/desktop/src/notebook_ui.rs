use crate::app::App;
use crate::lang::{told, tr, trs, word};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{activity_notebook::{self, ActivityNote}, workspace::ProjectDocument};

#[derive(Default)]
pub struct NotebookDraft {
    context: (String, String),
    topic_id: String,
    topic: String,
    /// Plain text, or the HTML source when `rich` is on.
    text: String,
    /// Formatted note: `text` is HTML, cleaned by the sanitizer when the note is saved.
    rich: bool,
    original: Option<ActivityNote>,
    editor: crate::rich_editor::EditorState,
    /// UI-02 Assign Notebook Topic: the Admin Categories topics offered at the Activity level, read once per
    /// draft (the local workspace at once, a shared server when asked). Picking one fills the Topic and, when empty,
    /// the Topic ID. From the standard help, to be confirmed by the interface inventory.
    topics: Option<Result<Vec<String>, String>>,
}

/// The Admin Categories notebook topics a note on an activity may use, in the dictionary's order.
pub(crate) fn activity_topics(dictionary: &sam_domain::categories::Dictionary) -> Vec<String> {
    dictionary.notebook_topics.iter().filter(|t| t.activity).map(|t| t.name.clone()).collect()
}

/// A Topic ID for a note on `topic`: its letters and digits (other characters become hyphens), at most 40 bytes,
/// made unique against `taken` (compared ignoring case, as the notebook does) with a -2, -3,... suffix.
pub(crate) fn topic_id_for(topic: &str, taken: &[String]) -> String {
    let mut stem: String = topic.trim().chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    while stem.contains("--") { stem = stem.replace("--", "-"); }
    let stem = stem.trim_matches('-');
    let stem = if stem.is_empty() { "NOTE" } else { stem };
    let free = |id: &str| !taken.iter().any(|t| t.eq_ignore_ascii_case(id));
    let cut = |s: &str, max: usize| s[..s.len().min(max)].to_owned();
    let first = cut(stem, 40);
    if free(&first) { return first; }
    (2..).map(|n| { let suffix = format!("-{n}"); format!("{}{suffix}", cut(stem, 40 - suffix.len())) }).find(|id| free(id)).unwrap_or_default()
}

impl NotebookDraft {
    #[cfg(test)]
    pub(crate) fn unfinished_for_test() -> Self {
        Self { topic_id: "unfinished".into(), ..Default::default() }
    }
    #[cfg(test)]
    pub(crate) fn original_is_some_for_test(&self) -> bool {
        self.original.is_some()
    }
    pub(crate) fn has_changes(&self) -> bool {
        match &self.original {
            Some(old) => {
                self.topic_id != old.topic_id
                    || self.topic != old.topic
                    || self.rich != old.html.is_some()
                    || self.text != old.html.as_deref().unwrap_or(&old.text)
            }
            None => !self.topic_id.is_empty() || !self.topic.is_empty() || !self.text.is_empty() || self.rich,
        }
    }
}

impl App {
    /// Read the Admin Categories topics: the local workspace, or the shared server (any account may read them).
    fn read_notebook_topics(&self) -> Result<Vec<String>, String> {
        let saved: sam_domain::categories::Saved = if self.lan.active() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                ui_blocking!(sam_lan_client::Client::from_env(&self.lan.target().0)?.admin_get("/api/v1/admin-categories").map_err(|e| e.to_string()))?
            }
            // The browser asks as a job; the picker asks again each frame until the server answers.
            #[cfg(target_arch = "wasm32")]
            {
                let client = sam_lan_client::Client::from_env(&self.lan.target().0)?;
                crate::dialogs::browser_call::call("notebook-topics", || async move {
                    client.admin_get::<sam_domain::categories::Saved>("/api/v1/admin-categories").await.map_err(|e| e.to_string())
                })?
            }
        } else {
            match self.store.as_ref() {
                Some(store) => sam_commands::admin_categories::read(store)?,
                // The browser try-out has no workspace lists: the project's own topics only.
                None if crate::app::in_tryout() => sam_domain::categories::Saved::default(),
                None => return Err("No workspace is open.".into()),
            }
        };
        Ok(activity_topics(&saved.dictionary))
    }

    /// Assign Notebook Topic (UI-02): choose a topic from the Admin Categories list for the note being written.
    /// Only fills the draft; the note is still saved by Add note / Replace note through the reviewed route.
    fn notebook_topic_picker(&mut self, ui: &mut egui::Ui, taken: &[String], editing: bool) {
        if self.notebook_draft.topics.is_none() && !self.lan.active() {
            self.notebook_draft.topics = Some(self.read_notebook_topics());
        }
        ui.horizontal(|ui| {
            match &self.notebook_draft.topics {
                None => {
                    let loading = crate::dialogs::browser_call::working(ui.ctx(), "notebook-topics");
                    if ui.add(crate::kit::cmd("Load notebook topics")).clicked() || loading {
                        let read = self.read_notebook_topics();
                        if matches!(&read, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                            crate::dialogs::browser_call::show_working(ui);
                        } else {
                            self.notebook_draft.topics = Some(read);
                        }
                    }
                }
                Some(Err(e)) => {
                    ui.colored_label(crate::theme::CRITICAL, trs(format!("Notebook topics unavailable: {e}")));
                }
                Some(Ok(list)) if list.is_empty() => {
                    ui.label(tr("No notebook topic is enabled for activities in Admin Categories."));
                }
                Some(Ok(list)) => {
                    let list = list.clone();
                    let label = ui.label(tr("Notebook topic"));
                    let mut chosen = None;
                    egui::ComboBox::from_id_salt("notebook-topic-pick")
.selected_text(if self.notebook_draft.topic.is_empty() { tr("Select a topic") } else { self.notebook_draft.topic.as_str() })
.width(260.)
.show_ui(ui, |ui| {
                            for name in &list {
                                if ui.selectable_label(*name == self.notebook_draft.topic, word(name)).clicked() {
                                    chosen = Some(name.clone());
                                }
                            }
                        })
.response
.labelled_by(label.id);
                    if let Some(name) = chosen {
                        if !editing && self.notebook_draft.topic_id.is_empty() {
                            self.notebook_draft.topic_id = topic_id_for(&name, taken);
                        }
                        self.notebook_draft.topic = name;
                    }
                }
            }
        });
    }

    pub fn notebook_details(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity_id: &str) {
        let context = (doc.input.project.id.clone(), activity_id.to_owned());
        if self.notebook_draft.context != context {
            if self.notebook_draft.has_changes() {
                ui.colored_label(crate::theme::CRITICAL, tr("Save or discard the notebook draft before changing activity."));
                return;
            }
            self.notebook_draft = NotebookDraft { context, ..Default::default() };
        }
        let object = sam_commands::project_payload::Object::Notebook { activity_id: activity_id.to_owned() };
        if self.deferred_text_pane(ui, object.clone()) {
            return;
        }
        // A Microsoft Project or SDEF import keeps notes as local records (X11); a source keeps its own.
        if doc.has_compat_source() {
            // N32: an imported project keeps its notebook in the retained source (TASKMEMO), read when asked.
            ui.label(crate::app::words_for(
                "This project's notebook is in its imported source file. Editing notes needs a local project.",
                "This project's notebook comes from the file it was imported from. You can read it here; notes are edited in a project made with File > New, or in SAM installed free.",
));
            let revision = self.session.as_ref().map_or(0, sam_commands::Session::revision);
            crate::lan::large_text::retained_detail(ui, doc, revision, object, "Read the notebook");
            return;
        }
        if doc.activity_notes.iter().any(|row| row["kind"] != activity_notebook::RECORD_KIND) {
            ui.label(tr("Notebook editing requires a local project with recognized note records."));
            return;
        }
        let rows: Vec<_> = doc.activity_notes.iter().filter(|row| row["activity_id"] == activity_id).collect();
        // The standard Notebook tab (25.12): the "Notebook Topic" list with Add and Delete beneath it, and beside it the
        // selected note's text with Modify, Print and Copy. SAM's note form follows below.
        let pick_key = egui::Id::new(("notebook-selected-topic", activity_id));
        let mut picked: Option<String> = ui.data(|d| d.get_temp::<String>(pick_key));
        if picked.as_ref().is_some_and(|id| !rows.iter().any(|r| r["topic_id"].as_str() == Some(id.as_str()))) { picked = None; }
        let picked_row = picked.as_ref().and_then(|id| rows.iter().find(|r| r["topic_id"].as_str() == Some(id.as_str())).copied());
        let picked_note = picked_row.and_then(|r| activity_notebook::read_record(r).ok());
        let (mut add, mut delete, mut modify, mut copy) = (false, false, false, false);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(220.);
                crate::theme::strong(ui, tr("Notebook Topic"));
                {
                    let ui = &mut *ui;
                    if rows.is_empty() {
                        crate::file_grid::empty_note(ui, "This activity has no notes yet. Press Add to write one.");
                    }
                    for row in &rows {
                        let (Some(topic_id), Some(topic)) = (row["topic_id"].as_str(), row["topic"].as_str()) else {
                            ui.label(tr("An unreadable note is kept in this activity."));
                            continue;
                        };
                        let text = format!("{topic}{}", if row["html"].is_string() { " (formatted)" } else { "" });
                        if crate::file_grid::row(ui, picked.as_deref() == Some(topic_id), text).on_hover_text(topic_id).clicked() {
                            picked = Some(topic_id.to_owned());
                        }
                    }
                }
                ui.horizontal(|ui| {
                    add = ui.add(crate::kit::cmd("Add")).clicked();
                    delete = ui.add_enabled(picked_row.is_some(), crate::kit::cmd("Delete")).clicked();
                });
            });
            ui.vertical(|ui| {
                crate::theme::strong(ui, told(match &picked_note { Some(n) => n.topic.clone(), None => "(No Notebook Topic selected)".to_owned() }));
                let mut shown = picked_note.as_ref().map(|n| if n.html.is_some() { sam_domain::rich_text::to_plain(n.html.as_deref().unwrap_or("")) } else { n.text.clone() }).unwrap_or_default();
                ui.add(egui::TextEdit::multiline(&mut shown).desired_rows(5).desired_width(420.).interactive(false)).accessible_name(tr("Notebook Topic text"));
                ui.horizontal(|ui| {
                    modify = ui.add_enabled(picked_note.is_some(), crate::kit::cmd("Modify")).clicked();
                    ui.add_enabled(false, crate::kit::cmd("Print")).on_disabled_hover_text(tr("Printing a single note is not available in SAM; use Copy."));
                    copy = ui.add_enabled(picked_note.is_some(), crate::kit::cmd("Copy")).clicked();
                });
            });
        });
        if let Some(id) = &picked { ui.data_mut(|d| d.insert_temp(pick_key, id.clone())); } else { ui.data_mut(|d| d.remove_temp::<String>(pick_key)); }
        if copy {
            if let Some(n) = &picked_note {
                ui.ctx().copy_text(if n.html.is_some() { sam_domain::rich_text::to_plain(n.html.as_deref().unwrap_or("")) } else { n.text.clone() });
                self.report(Ok("Copied the note.".into()));
            }
        }
        if add {
            if self.notebook_draft.has_changes() {
                self.report(Err("Save or discard the notebook entry you are editing first.".into()));
            } else {
                self.notebook_draft = NotebookDraft { context: self.notebook_draft.context.clone(), ..Default::default() };
                ui.data_mut(|d| d.remove_temp::<String>(pick_key));
            }
        }
        if modify {
            if self.notebook_draft.has_changes() {
                self.report(Err("Save or discard the notebook entry you are editing first.".into()));
            } else if let Some(note) = picked_note.clone() {
                self.notebook_draft.topic_id = note.topic_id.clone();
                self.notebook_draft.topic = note.topic.clone();
                self.notebook_draft.rich = note.html.is_some();
                self.notebook_draft.text = note.html.clone().unwrap_or_else(|| note.text.clone());
                self.notebook_draft.original = Some(note);
            }
        }
        if delete {
            if let Some(topic_id) = picked.clone() {
                let result = if self.notebook_draft.has_changes() {
                    Err("Save or discard the notebook entry you are editing first.".into())
                } else {
                    self.apply(Command::RemoveNote { activity_id: activity_id.to_owned(), topic_id }).map(|()| "Note removed; Commit saves changes.".to_owned())
                };
                if result.is_ok() { self.notebook_draft = NotebookDraft::default(); ui.data_mut(|d| d.remove_temp::<String>(pick_key)); }
                self.report(result);
            }
        }
        crate::kit::rule(ui);
        let editing = self.notebook_draft.original.is_some();
        ui.label(if editing { tr("Edit note") } else { tr("New note") });
        let taken: Vec<String> = rows.iter().filter(|r| r["activity_id"].as_str() == Some(activity_id)).filter_map(|r| r["topic_id"].as_str().map(str::to_owned)).collect();
        self.notebook_topic_picker(ui, &taken, editing);
        ui.horizontal(|ui| {
            let label = ui.label(tr("Topic ID"));
            let first = ui.add_enabled(!editing, egui::TextEdit::singleline(&mut self.notebook_draft.topic_id)).labelled_by(label.id);
            crate::kit::first_field(ui, &first);
            let label = ui.label(tr("Topic"));
            ui.text_edit_singleline(&mut self.notebook_draft.topic).labelled_by(label.id);
        });
        let was_rich = self.notebook_draft.rich;
        ui.checkbox(&mut self.notebook_draft.rich, tr("Formatted note (HTML)"));
        if was_rich != self.notebook_draft.rich {
            // Switching mode converts the draft so no text is lost.
            self.notebook_draft.text = if self.notebook_draft.rich {
                sam_domain::rich_text::from_plain(&self.notebook_draft.text)
            } else {
                sam_domain::rich_text::to_plain(&self.notebook_draft.text)
            };
        }
        let label = ui.label(told(if self.notebook_draft.rich { crate::menus::key_label("Note HTML (select text, then click a format; Ctrl+B, Ctrl+I, Ctrl+U work too)") } else { "Note text".to_string() }));
        if self.notebook_draft.rich {
            let draft = &mut self.notebook_draft;
            crate::rich_editor::show(ui, "notebook_rich_editor", &mut draft.editor, &mut draft.text, 6);
        } else {
            ui.add(egui::TextEdit::multiline(&mut self.notebook_draft.text).desired_rows(5).desired_width(480.0)).labelled_by(label.id);
        }
        if self.notebook_draft.rich {
            egui::CollapsingHeader::new(tr("Formatted preview")).show(ui, |ui| {
                match sam_domain::rich_text::sanitize(&self.notebook_draft.text) {
                    Ok(clean) => crate::rich_text::show(ui, &clean),
                    Err(error) => { ui.colored_label(crate::theme::CRITICAL, told(error)); }
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button(if editing { tr("Replace note") } else { tr("Add note") }).clicked() {
                let unchanged = self.notebook_draft.original.as_ref().is_none_or(|old| rows.iter().any(|r|
                    r["topic_id"] == old.topic_id && activity_notebook::read_record(r).is_ok_and(|current| current == *old)));
                let result = if !unchanged { Err("The note changed since editing began. Select it again before replacing.".to_owned()) } else {
                    let draft = &self.notebook_draft;
                    let note = if draft.rich {
                        ActivityNote::rich(activity_id, &draft.topic_id, &draft.topic, &draft.text)
                    } else {
                        Ok(ActivityNote { activity_id: activity_id.to_owned(), topic_id: draft.topic_id.clone(), topic: draft.topic.clone(), text: draft.text.clone(), html: None })
                    };
                    note.and_then(|note| self.apply(Command::SaveNote { note, replace: editing })).map(|()| "Note added or updated; Commit saves changes.".to_owned())
                };
                if result.is_ok() { self.notebook_draft = NotebookDraft::default(); }
                self.report(result);
            }
            if (editing || self.notebook_draft.has_changes()) && ui.add(crate::kit::cmd("Discard note draft")).clicked() {
                self.notebook_draft = NotebookDraft::default();
                self.report(Ok("Note draft discarded".into()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
    use super::*;
    use crate::app::Action;
    use sam_commands::Session;

    #[test]
    fn only_activity_level_topics_are_offered_in_dictionary_order() {
        let mut d = sam_domain::categories::Dictionary::default();
        d.notebook_topics = vec![
            sam_domain::categories::NotebookTopic { name: "Scope".into(), eps: false, project: false, wbs: false, activity: true },
            sam_domain::categories::NotebookTopic { name: "Charter".into(), eps: true, project: true, wbs: false, activity: false },
            sam_domain::categories::NotebookTopic { name: "Access".into(), eps: false, project: false, wbs: true, activity: true },
        ];
        assert_eq!(activity_topics(&d), ["Scope", "Access"]);
    }

    #[test]
    fn a_picked_topic_gets_a_valid_unique_topic_id() {
        assert_eq!(topic_id_for("Scope", &[]), "Scope");
        assert_eq!(topic_id_for("Review Comments / QA", &[]), "Review-Comments-QA");
        assert_eq!(topic_id_for("Scope", &["scope".into()]), "Scope-2");
        assert_eq!(topic_id_for("Scope", &["Scope".into(), "SCOPE-2".into()]), "Scope-3");
        assert_eq!(topic_id_for(" / ", &[]), "NOTE");
        let long = "A".repeat(60);
        assert_eq!(topic_id_for(&long, &[]).len(), 40);
        let second = topic_id_for(&long, &["A".repeat(40)]);
        assert!(second.len() <= 40 && second.ends_with("-2"));
        // Every produced ID passes the notebook's own ID rule.
        for id in [topic_id_for("Review Comments / QA", &[]), second] {
            assert!(ActivityNote { activity_id: "A".into(), topic_id: id, topic: "T".into(), text: String::new(), html: None }.validate().is_ok());
        }
    }

    #[test]
    fn notebook_draft_blocks_state_transitions() {
        let mut app = App::new(std::path::PathBuf::new());
        app.session = Some(Session::new(sam_commands::new_document("N", "Notebook", "2152-01-01 08:00").unwrap()).unwrap());
        let add = |id: &str| serde_json::from_value::<Command>(serde_json::json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8})).unwrap();
        app.apply(add("A")).unwrap();
        app.apply(add("B")).unwrap();
        assert!(app.select_activity("A".into()));
        app.notebook_draft = NotebookDraft { context: ("N".into(), "A".into()), topic_id: "one".into(), topic: "Topic".into(), text: "unfinished".into(), rich: false, original: None, editor: Default::default(), topics: None };
        assert_eq!(app.project_save_status(), "Unsaved changes • Unsaved entry");
        let _test_temp = test_temp::TempDir::new();
        let output = _test_temp.path().join("unfinished-must-not-export.sam.json");
        assert!(app.export_sam_project(&output).unwrap_err().contains("you are editing"));
        assert!(!output.exists());
        let before = serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap();
        assert!(app.save().unwrap_err().contains("notebook entry you are editing"));
        assert_eq!(app.notebook_draft.text, "unfinished");
        assert!(!app.select_activity("B".into()));
        assert_eq!(app.selected, "A");
        assert!(app.apply(Command::DeleteActivity { id: "A".into() }).is_err());
        // Each destructive transition must refuse before touching a workspace or session.
        let ctx = egui::Context::default();
        for action in [Action::New, Action::Open("N".into()), Action::Open("other".into()),
            Action::Recover("N".into(), 1), Action::Close, Action::Exit,
            Action::Workspace(std::path::PathBuf::from("missing.db"), true),
            Action::Import(std::path::PathBuf::from("missing.xer")), Action::Refresh] {
            let error = app.perform(action, &ctx).unwrap_err();
            assert!(error.contains("notebook entry you are editing"), "unexpected refusal: {error}");
            assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), before);
            assert_eq!(app.notebook_draft.text, "unfinished");
        }
        // The normal request path must not open a dialog or enqueue an action,
        // including the shortcut that reopens the already-selected project.
        for action in [Action::New, Action::Open("N".into()), Action::Close, Action::Exit] {
            app.request(action, &ctx);
            assert!(app.failure && app.message.contains("notebook entry you are editing"));
            assert!(app.pending.is_none());
            assert!(app.dialog.is_none());
            assert_eq!(app.selected, "A");
        }
        app.undo_redo(false);
        assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), before);
        assert_eq!(app.notebook_draft.text, "unfinished");
        app.notebook_draft = NotebookDraft::default();
        assert!(app.select_activity("B".into()));
        app.undo_redo(false);
        assert_ne!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), before);
    }
}
