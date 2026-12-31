//! The Reflections window (Tools > Reflections...; CONTROLS-005, desktop). A reflection is a working copy of the
//! open project kept beside it: edit it, read what changed since it was created, merge selected changes back with an
//! explicit rule for every conflict, undo that merge, discard it, or publish it as its own new project. SAM
//! specification: The standard behaviour keeps a reflection as a separate EPS project; the rules are crates/commands reflections.rs and
//! reflection_project.rs. Nothing here decides a rule: every change is a Preview of the command layer's own staging,
//! then a Commit of exactly that Preview (the revision, state and report are hashed). With a SAM server named it works
//! on that server's project through the planner's own account; with the server left empty it works on the open
//! standalone workspace file. Each call runs on its own thread so the window never blocks.
use crate::lang::{told, tr, trs, word};
use crate::app::{Action, App};
use eframe::egui;
use sam_commands::{
    lan::{PreviewCommit, ProjectRevision},
    project_copy::{CopyPreview, Options},
    reflection_project,
    reflections::{self, Change, Request, Use},
    Session,
};
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

/// The reflection change a Preview was made for, and what it would store.
#[derive(Clone, Debug)]
struct Reviewed {
    request: Request,
    sha256: String,
    report: Value,
}

#[derive(Clone, Debug)]
struct PublishReview {
    request: reflection_project::Request,
    preview: CopyPreview,
}

enum Task {
    Load,
    Preview(Vec<Change>),
    Commit(Request, String),
    PreviewPublish(reflection_project::Request),
    CommitPublish(PreviewCommit<reflection_project::Request>),
}

enum Outcome {
    Report(Value),
    Reviewed(Reviewed),
    Publish(PublishReview),
    Done(String, Option<Value>),
}

fn load(server: &str, workspace: &Path, id: &str) -> Result<ProjectRevision, String> {
    if server.is_empty() {
        let session = Session::open(&Workspace::open_read_only(workspace)?, id)?;
        Ok(ProjectRevision { revision: session.revision(), state: session.state().clone() })
    } else {
        Ok(Client::from_env(server)?.open(id).map_err(|e| e.to_string())?.project)
    }
}

fn report_of(current: ProjectRevision) -> Result<Value, String> {
    reflections::report(&Session::from_persisted_state(current.state, current.revision)?)
}

fn work(server: &str, workspace: &Path, id: &str, task: Task) -> Result<Outcome, String> {
    let shared = !server.is_empty();
    let fail = |e: sam_lan_client::RequestError| e.to_string();
    match task {
        Task::Load => Ok(Outcome::Report(report_of(load(server, workspace, id)?)?)),
        Task::Preview(changes) => {
            let current = load(server, workspace, id)?;
            let request = Request { expected_revision: current.revision, changes };
            let (sha256, report) = if shared {
                let preview = Client::from_env(server)?.preview_reflection(id, &request).map_err(fail)?;
                (preview.preview_sha256, preview.reflection_report)
            } else {
                let session = reflections::stage(current, &request)?;
                let preview = reflections::preview(&session)?;
                (preview.preview_sha256, preview.reflection_report)
            };
            Ok(Outcome::Reviewed(Reviewed { request, sha256, report }))
        }
        Task::Commit(request, sha256) => {
            let revision = if shared {
                Client::from_env(server)?
.commit_reflection(id, &PreviewCommit { request, preview_sha256: sha256 })
.map_err(fail)?
            } else {
                let current = load(server, workspace, id)?;
                let session = reflections::stage(current, &request)?;
                if reflections::preview(&session)?.preview_sha256 != sha256 {
                    return Err("The project changed since this Preview. Preview the change again. Nothing was saved.".into());
                }
                let saved = Workspace::open(workspace)?
.save_project_group([(session.revision(), session.state(), session.dirty())])?[0];
                ProjectRevision { revision: saved, state: session.state().clone() }
            };
            let message = "Saved.".to_string();
            Ok(Outcome::Done(message, Some(report_of(revision)?)))
        }
        Task::PreviewPublish(request) => {
            let preview = if shared {
                Client::from_env(server)?.preview_reflection_project(&request).map_err(fail)?
            } else {
                reflection_project::preview(&Workspace::open_read_only(workspace)?, &request)?
            };
            Ok(Outcome::Publish(PublishReview { request, preview }))
        }
        Task::CommitPublish(approval) => {
            let receipt = if shared {
                Client::from_env(server)?.commit_reflection_project(&approval).map_err(fail)?
            } else {
                reflection_project::commit(&mut Workspace::open(workspace)?, approval)?
            };
            Ok(Outcome::Done(
                format!(
                    "Created {} (revision {}) from the reflection of {} at revision {}. Refresh the project list to see it.",
                    receipt.project, receipt.revision, receipt.source, receipt.source_revision
),
                None,
))
        }
    }
}

fn start(
    ctx: &egui::Context, server: String, workspace: PathBuf, id: String, task: Task,
) -> Result<Receiver<Result<Outcome, String>>, String> {
    let (tx, rx) = mpsc::channel();
    let context = ctx.clone();
    std::thread::Builder::new()
.name("sam-reflection".into())
.spawn(move || {
            let result = sam_commands::on_command_stack(|| work(&server, &workspace, &id, task));
            let _ = tx.send(result);
            context.request_repaint();
        })
.map_err(|error| format!("Could not start the reflection request: {error}"))?;
    Ok(rx)
}

/// A compact one-line view of a stored value.
fn shown(value: &Value) -> String {
    match value {
        Value::Null => "(none)".into(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn text_of<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

/// One change row as a line: what, where, and the three values.
pub(crate) fn change_line(row: &Value) -> String {
    let field = row.get("field").and_then(Value::as_str).map(|f| format!(" {f}")).unwrap_or_default();
    let mut line = format!(
        "{}  {} {}{}: {} (was {}; source now {}; reflection {})",
        text_of(row, "change"),
        text_of(row, "kind"),
        text_of(row, "key"),
        field,
        text_of(row, "op"),
        shown(&row["base"]),
        shown(&row["source"]),
        shown(&row["reflection"]),
);
    match text_of(row, "state") {
        "conflict" => line.push_str(&format!("  CONFLICT ({})", text_of(row, "conflict"))),
        "already_in_source" => line.push_str("  already in the source"),
        _ => {}
    }
    line
}

/// The read-only lines of a report that has merged or will merge: counts and merged rows.
pub(crate) fn report_lines(report: &Value) -> Vec<String> {
    let mut lines = vec![];
    if let Some(reason) = report.get("unavailable").and_then(Value::as_str) {
        lines.push(format!("Reflections are unavailable here: {reason}"));
        return lines;
    }
    match report.get("reflection") {
        None | Some(Value::Null) => lines.push("This project has no reflection.".into()),
        Some(r) => lines.push(format!(
            "Reflection {} \"{}\" ({}), created from revision {}.",
            text_of(r, "id"), text_of(r, "name"), text_of(r, "status"),
            r.get("created_from_revision").map(shown).unwrap_or_default()
)),
    }
    if let Some(c) = report.get("counts") {
        lines.push(format!(
            "{} change(s): {} clean, {} conflicting, {} already in the source.",
            shown(&c["changes"]), shown(&c["clean"]), shown(&c["conflicts"]), shown(&c["already_in_source"])
));
    }
    if let Some(error) = report.get("changes_unavailable").and_then(Value::as_str) {
        lines.push(format!("Changes cannot be listed: {error}"));
    }
    if let Some(merge) = report.get("merge") {
        let undo = merge.get("undo_available").and_then(Value::as_bool).unwrap_or(false);
        lines.push(if undo { "Merged. Undo merge is available.".into() } else { "Merged. Undo merge is no longer available (the source changed).".into() });
        for row in merge.get("rows").and_then(Value::as_array).into_iter().flatten() {
            lines.push(format!("  {}", shown(row)));
        }
    }
    lines
}

fn change_rows(report: &Value) -> &[Value] {
    report.get("changes").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn has_open_reflection(report: &Value) -> bool {
    report.get("reflection").is_some_and(|r| r.is_object()) && report.get("merge").is_none()
}

fn is_merged(report: &Value) -> bool {
    report.get("merge").is_some()
}

/// The selected changes and the rule for each conflict, as the merge request.
pub(crate) fn merge_change(selected: &BTreeSet<String>, rules: &BTreeMap<String, Use>) -> Change {
    Change::MergeReflection {
        select: selected.iter().cloned().collect(),
        resolutions: rules.iter().filter(|(id, _)| selected.contains(*id)).map(|(id, rule)| (id.clone(), *rule)).collect(),
    }
}

/// Edit commands typed as one JSON object or an array of them.
pub(crate) fn edit_change(text: &str) -> Result<Change, String> {
    let value: Value = serde_json::from_str(text.trim()).map_err(|e| format!("The edit could not be read: {e}"))?;
    let commands = match value {
        Value::Array(items) => items,
        object @ Value::Object(_) => vec![object],
        _ => return Err("Enter one command object or an array of command objects.".into()),
    };
    if commands.is_empty() || commands.iter().any(|c| !c.is_object()) {
        return Err("Each edit must be a command object such as {\"command\":\"upsert_activity\", ...}.".into());
    }
    Ok(Change::EditReflection { commands })
}

#[derive(Debug)]
pub(crate) struct Reflections {
    server: String,
    project: String,
    new_id: String,
    new_name: String,
    edit: String,
    report: Option<Value>,
    selected: BTreeSet<String>,
    rules: BTreeMap<String, Use>,
    review: Option<Reviewed>,
    publish_id: String,
    publish_name: String,
    options: Options,
    publish_review: Option<PublishReview>,
    status: Option<String>,
    waiting: Option<Receiver<Result<Outcome, String>>>,
    loaded: bool,
    reopen: Option<String>,
}

impl Reflections {
    pub(crate) fn new(app: &App) -> Self {
        let (server, shared_id) = app.lan.target();
        let project = if shared_id.is_empty() {
            app.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default()
        } else {
            shared_id
        };
        let publish_id = if project.is_empty() { String::new() } else { format!("{project}-REFLECTION") };
        Self {
            server, project, new_id: "REFLECT".into(), new_name: String::new(), edit: String::new(), report: None,
            selected: BTreeSet::new(), rules: BTreeMap::new(), review: None, publish_id, publish_name: String::new(),
            options: Options::all(), publish_review: None, status: None, waiting: None, loaded: false, reopen: None,
        }
    }

    /// The open project needs reading again after a saved reflection change in the open workspace file.
    pub(crate) fn take_action(&mut self) -> Option<Action> {
        self.reopen.take().map(Action::Open)
    }

    fn forget_review(&mut self) {
        self.review = None;
        self.publish_review = None;
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Reflections");
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    outcome = Some(match result {
                        Ok(Outcome::Report(report)) => {
                            self.selected.clear();
                            self.rules.clear();
                            self.report = Some(report);
                            Ok("Reflection read.".to_owned())
                        }
                        Ok(Outcome::Reviewed(reviewed)) => {
                            self.review = Some(reviewed);
                            Ok("Review the Preview below, then commit it or cancel it.".to_owned())
                        }
                        Ok(Outcome::Publish(review)) => {
                            self.publish_review = Some(review);
                            Ok("Review the new project below, then commit it or cancel it.".to_owned())
                        }
                        Ok(Outcome::Done(message, report)) => {
                            self.forget_review();
                            if let Some(report) = report {
                                self.selected.clear();
                                self.rules.clear();
                                self.report = Some(report);
                                let open = app.session.as_ref().map(|s| s.document().input.project.id.clone());
                                if self.server.trim().is_empty() && open.as_deref() == Some(self.project.trim()) {
                                    self.reopen = Some(self.project.trim().to_owned());
                                }
                            }
                            self.status = Some(message.clone());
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
                    outcome = Some(Err("The request stopped. Read the reflection again before trying again.".into()));
                }
            }
        }
        ui.label(
            tr("A reflection is a working copy of the project kept beside it. Edit it, then merge selected changes back, \
             publish it as its own project, or discard it. Every change shows a Preview first and commits exactly that Preview."),
);
        if crate::menus::later_ui() {
            let label = ui.label(tr("SAM Server (leave empty for this workspace)"));
            ui.add(egui::TextEdit::singleline(&mut self.server)).labelled_by(label.id);
        }
        let label = ui.label(tr("Project ID (the project that holds the reflection)"));
        ui.add(egui::TextEdit::singleline(&mut self.project)).labelled_by(label.id);
        let idle = self.waiting.is_none();
        let mut task = None;
        if !self.loaded {
            self.loaded = true;
            task = Some(Task::Load);
        }
        if ui.add_enabled(idle, crate::kit::cmd("Read reflection")).clicked() {
            self.forget_review();
            task = Some(Task::Load);
        }
        crate::kit::rule(ui);
        let mut next_review = None;
        match self.report.clone() {
            None => {
                ui.label(tr("The reflection has not been read yet."));
            }
            Some(report) => {
                for line in report_lines(&report) {
                    ui.label(told(line));
                }
                if report.get("reflection").is_none_or(Value::is_null) && report.get("unavailable").is_none() {
                    let label = ui.label(tr("New reflection ID"));
                    let first = ui.add(egui::TextEdit::singleline(&mut self.new_id)).labelled_by(label.id);
                    crate::kit::first_field(ui, &first);
                    let label = ui.label(tr("New reflection name"));
                    ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(crate::kit::within(ui, 420.))).labelled_by(label.id);
                    if ui.add_enabled(idle, crate::kit::cmd("Preview Create reflection")).clicked() {
                        next_review = Some(vec![Change::CreateReflection { id: self.new_id.trim().to_owned(), name: self.new_name.trim().to_owned() }]);
                    }
                }
                if has_open_reflection(&report) {
                    crate::theme::strong(ui, tr("Changes since the reflection was created"));
                    ui.label(tr("Select the changes to merge. A conflicting change needs a rule: keep the reflection's value or the source's."));
                    egui::ScrollArea::vertical().max_height(220.).id_salt("reflection-changes").show(ui, |ui| {
                        for row in change_rows(&report) {
                            let id = text_of(row, "change").to_owned();
                            let merged = text_of(row, "state") == "already_in_source";
                            ui.horizontal_wrapped(|ui| {
                                let mut on = self.selected.contains(&id);
                                if ui.add_enabled(!merged, egui::Checkbox::new(&mut on, told(change_line(row)))).changed() {
                                    if on { self.selected.insert(id.clone()); } else { self.selected.remove(&id); }
                                }
                            });
                            if text_of(row, "state") == "conflict" {
                                let allowed: Vec<&str> = row.get("resolutions").and_then(Value::as_array)
.map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                                let current = match self.rules.get(&id) {
                                    Some(Use::Reflection) => "Keep the reflection's value",
                                    Some(Use::Source) => "Keep the source's value",
                                    None => "Choose a rule",
                                };
                                crate::kit::row(ui, |ui| {
                                    ui.label(trs(format!("Rule for {id}:")));
                                    egui::ComboBox::from_id_salt(format!("reflection-rule-{id}")).selected_text(word(current)).show_ui(ui, |ui| {
                                        if allowed.contains(&"reflection")
                                            && ui.selectable_label(self.rules.get(&id) == Some(&Use::Reflection), tr("Keep the reflection's value")).clicked() {
                                            self.rules.insert(id.clone(), Use::Reflection);
                                        }
                                        if ui.selectable_label(self.rules.get(&id) == Some(&Use::Source), tr("Keep the source's value")).clicked() {
                                            self.rules.insert(id.clone(), Use::Source);
                                        }
                                    }).response.accessible_name(trs(format!("Rule for {id}")));
                                });
                            }
                        }
                    });
                    if ui.add_enabled(idle && !self.selected.is_empty(), crate::kit::cmd("Preview Merge selected")).clicked() {
                        next_review = Some(vec![merge_change(&self.selected, &self.rules)]);
                    }
                    crate::kit::rule(ui);
                    let label = ui.label(tr("Edit the reflection: one command, or a list of them"));
                    ui.add(egui::TextEdit::multiline(&mut self.edit).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(label.id);
                    if ui.add_enabled(idle && !self.edit.trim().is_empty(), crate::kit::cmd("Preview Edit reflection")).clicked() {
                        match edit_change(&self.edit) {
                            Ok(change) => next_review = Some(vec![change]),
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                }
                if is_merged(&report) && ui.add_enabled(idle, crate::kit::cmd("Preview Undo merge")).clicked() {
                    next_review = Some(vec![Change::UndoMerge]);
                }
                if report.get("reflection").is_some_and(Value::is_object)
                    && ui.add_enabled(idle, crate::kit::cmd("Preview Discard reflection")).clicked()
                {
                    next_review = Some(vec![Change::DiscardReflection]);
                }
            }
        }
        if let Some(changes) = next_review {
            self.forget_review();
            task = Some(Task::Preview(changes));
        }
        if let Some(reviewed) = &self.review {
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Preview: what this change would save"));
            egui::ScrollArea::vertical().max_height(180.).id_salt("reflection-preview").show(ui, |ui| {
                ui.label(trs(format!("{} operation(s) ready on version {}.", reviewed.request.changes.len(), reviewed.request.expected_revision)));
                for line in report_lines(&reviewed.report) {
                    ui.label(told(line));
                }
            });
            let mut cancel = false;
            crate::kit::row(ui, |ui| {
                if ui.add_enabled(idle, crate::kit::cmd("Commit")).clicked() {
                    task = Some(Task::Commit(reviewed.request.clone(), reviewed.sha256.clone()));
                }
                cancel = ui.add(crate::kit::cmd("Cancel Preview")).clicked();
            });
            if cancel {
                self.review = None;
            }
        }
        crate::kit::rule(ui);
        crate::theme::strong(ui, tr("Publish the reflection as its own project"));
        ui.label(tr("The new project is a copy of the reflection's working version, not yet scheduled; the source and its reflection do not change."));
        let label = ui.label(tr("New project ID"));
        ui.add(egui::TextEdit::singleline(&mut self.publish_id)).labelled_by(label.id);
        let label = ui.label(tr("New project name"));
        ui.add(egui::TextEdit::singleline(&mut self.publish_name).desired_width(crate::kit::within(ui, 420.))).labelled_by(label.id);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.options.baselines, tr("Baselines"));
            ui.checkbox(&mut self.options.resources, tr("Resources and assignments"));
            ui.checkbox(&mut self.options.finance, tr("Finance and costs"));
            ui.checkbox(&mut self.options.codes_and_fields, tr("Codes and fields"));
            ui.checkbox(&mut self.options.notes_and_details, tr("Notes, steps and details"));
            ui.checkbox(&mut self.options.issues, tr("Issues"));
        });
        let reflection_id = self.report.as_ref().and_then(|r| r.get("reflection")).map(|r| text_of(r, "id").to_owned()).unwrap_or_default();
        if ui.add_enabled(idle && !reflection_id.is_empty(), crate::kit::cmd("Preview Publish as project")).clicked() {
            self.review = None;
            self.publish_review = None;
            task = Some(Task::PreviewPublish(reflection_project::Request {
                source: self.project.trim().to_owned(),
                reflection: reflection_id,
                new_id: self.publish_id.trim().to_owned(),
                new_name: self.publish_name.trim().to_owned(),
                options: self.options,
            }));
        }
        if let Some(review) = &self.publish_review {
            crate::theme::strong(ui, tr("New project Preview"));
            egui::ScrollArea::vertical().max_height(180.).id_salt("reflection-publish-preview").show(ui, |ui| {
                for line in &review.preview.lines {
                    ui.label(told(line));
                }
            });
            let mut cancel = false;
            crate::kit::row(ui, |ui| {
                if ui.add_enabled(idle, crate::kit::cmd("Commit new project")).clicked() {
                    task = Some(Task::CommitPublish(PreviewCommit {
                        request: review.request.clone(),
                        preview_sha256: review.preview.preview_sha256.clone(),
                    }));
                }
                cancel = ui.add(crate::kit::cmd("Cancel Preview")).clicked();
            });
            if cancel {
                self.publish_review = None;
            }
        }
        if let Some(status) = &self.status {
            ui.label(told(status.as_str()));
        }
        let close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        if let Some(task) = task {
            let dirty_here = self.server.trim().is_empty()
                && !matches!(task, Task::Load)
                && app.session.as_ref().is_some_and(|s| s.dirty() && s.document().input.project.id == self.project.trim());
            if dirty_here {
                outcome = Some(Err("Commit or discard the pending edits to this project (F10) before changing its reflection.".into()));
            } else {
                match start(ctx, self.server.trim().to_owned(), app.workspace_path.clone(), self.project.trim().to_owned(), task) {
                    Ok(receiver) => self.waiting = Some(receiver),
                    Err(error) => outcome = Some(Err(error)),
                }
            }
        }
        (close, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_merge_request_carries_only_selected_changes_and_their_rules() {
        let selected: BTreeSet<String> = ["c1".to_string(), "c2".to_string()].into();
        let rules: BTreeMap<String, Use> = [("c2".to_string(), Use::Source), ("c9".to_string(), Use::Reflection)].into();
        match merge_change(&selected, &rules) {
            Change::MergeReflection { select, resolutions } => {
                assert_eq!(select, vec!["c1".to_string(), "c2".to_string()]);
                assert_eq!(resolutions.len(), 1);
                assert_eq!(resolutions["c2"], Use::Source);
            }
            other => panic!("expected a merge, got {other:?}"),
        }
    }

    #[test]
    fn an_edit_is_one_command_or_an_array_and_nothing_else() {
        assert!(matches!(edit_change(r#"{"command":"upsert_activity"}"#), Ok(Change::EditReflection { commands }) if commands.len() == 1));
        assert!(matches!(edit_change(r#"[{"command":"a"},{"command":"b"}]"#), Ok(Change::EditReflection { commands }) if commands.len() == 2));
        assert!(edit_change("[]").is_err());
        assert!(edit_change("[1]").is_err());
        assert!(edit_change("7").is_err());
        assert!(edit_change("not json").is_err());
    }

    #[test]
    fn a_conflicting_change_line_names_the_conflict_and_all_three_values() {
        let row = json!({"change":"c3","kind":"activity","key":"A1010","field":"name","op":"edit",
            "base":"Pour","source":"Pour slab","reflection":"Pour deck","state":"conflict","conflict":"changed_in_source","resolutions":["reflection","source"]});
        let line = change_line(&row);
        assert!(line.contains("CONFLICT (changed_in_source)"));
        assert!(line.contains("Pour deck") && line.contains("Pour slab") && line.contains("was Pour;"));
    }

    #[test]
    fn report_lines_say_when_there_is_no_reflection_and_when_merged_undo_is_gone() {
        assert_eq!(report_lines(&json!({"reflection": null})), vec!["This project has no reflection.".to_string()]);
        let merged = json!({"reflection": {"id":"R","name":"N","status":"merged","created_from_revision":3},
            "merge": {"rows": [], "undo_available": false}});
        assert!(report_lines(&merged).iter().any(|l| l.contains("no longer available")));
        assert!(is_merged(&merged) && !has_open_reflection(&merged));
    }
}
