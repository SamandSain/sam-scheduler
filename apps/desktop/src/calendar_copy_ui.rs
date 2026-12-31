//! Reviewed copies from the saved calendar of the open project.
use crate::lang::{told, tr, trs};
use crate::app::{Action, App};
use eframe::egui;
use sam_commands::{
    calendars::{self, CatalogCopy, CatalogRequest, Change, CopySource, Request},
    lan::PreviewCommit,
};
use sam_domain::{calendars::CalendarType, schedule::Calendar};
use crate::jobs::wait;
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::{path::{Path, PathBuf}, sync::mpsc::{Receiver, TryRecvError}};

#[derive(Clone)]
enum Target {
    Project { id: String, request: Request },
    Workspace(CatalogRequest),
    Company(Value),
}

#[derive(Clone)]
struct Review {
    target: Target,
    preview: Calendar,
    approval: String,
}

enum Reply {
    Preview(Review),
    Saved(Option<String>),
}

pub(crate) struct CopyPanel {
    source: String,
    new_id: String,
    project: String,
    destination: CalendarType,
    review: Option<Review>,
    waiting: Option<Receiver<Result<Reply, String>>>,
    pub(crate) action: Option<Action>,
}

impl Default for CopyPanel {
    fn default() -> Self {
        Self {
            source: String::new(), new_id: String::new(), project: String::new(),
            destination: CalendarType::Project, review: None, waiting: None, action: None,
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn preview(path: &Path, origin: Option<&str>, source: CopySource, id: String, project: String,
    namespace: String, destination: CalendarType) -> Result<Reply, String> {
    let fail = |error: sam_lan_client::RequestError| error.to_string();
    let (target, calendar, approval) = if !project.is_empty() {
        let client = origin.map(Client::from_env).transpose()?;
        let revision = match &client {
            Some(client) => client.open(&project).await.map_err(fail)?.project.revision,
            None => Workspace::open_read_only(path)?.load(&project)?.revision,
        };
        let request = Request {
            expected_revision: revision, schedule: false,
            changes: vec![Change::CopyProjectCalendar { source, new_id: id.clone(), destination_type: destination }],
        };
        let preview = match client {
            Some(client) => client.preview_calendars(&project, &request).await.map_err(fail)?,
            None => calendars::preview_workspace(&Workspace::open_read_only(path)?, &project, &request)?,
        };
        let calendar = preview.project.state.document.input.calendar_by_id(&id)
.ok_or("Preview is missing the copied calendar.")?.clone();
        (Target::Project { id: project, request }, calendar, preview.preview_sha256)
    } else if let Some(origin) = origin {
        let copy = CatalogCopy { source, destination_type: destination };
        let batch_id = format!("calendar-copy-{}", sam_domain::sha256(&serde_json::to_vec(&(&id, &copy)).map_err(|e| e.to_string())?));
        let request = json!({"source_namespace":namespace,"batch_id":batch_id,"expected_revision":0,
            "copy":{"calendar_id":id,"source":copy.source,"destination_type":copy.destination_type},"projects":[]});
        let response: Value = Client::from_env(origin)?.preview_company_calendar(&request).await.map_err(fail)?;
        let calendar = serde_json::from_value(response["result"]["receipt"]["copied_calendar"].clone()).map_err(|e| e.to_string())?;
        let approval = response["preview_sha256"].as_str().ok_or("Preview is missing its approval.")?.to_owned();
        (Target::Company(request), calendar, approval)
    } else {
        let request = CatalogRequest {
            calendar_id: id, expected_catalog_revision: 0, calendar: None,
            copy: Some(CatalogCopy { source, destination_type: destination }),
            bindings: Default::default(), expected_revisions: Default::default(), schedule: false,
        };
        let staged = calendars::stage_catalog(&Workspace::open_read_only(path)?, &request)?;
        (Target::Workspace(request), staged.calendar.ok_or("Preview is missing the copied calendar.")?, staged.preview_sha256)
    };
    Ok(Reply::Preview(Review { target, preview: calendar, approval }))
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn commit(path: &Path, origin: Option<&str>, review: Review) -> Result<Reply, String> {
    let approval = review.approval;
    match review.target {
        Target::Project { id, request } => {
            if let Some(origin) = origin {
                Client::from_env(origin)?.commit_calendars(&id, &PreviewCommit { request, preview_sha256: approval }).await
.map_err(|e| e.to_string())?;
            } else {
                calendars::commit_workspace(path, &id, &request, &approval)?;
            }
            Ok(Reply::Saved(Some(id)))
        }
        Target::Workspace(request) => {
            calendars::commit_catalog(path, &request, &approval)?;
            Ok(Reply::Saved(None))
        }
        Target::Company(request) => {
            let _: Value = Client::from_env(origin.ok_or("The shared server is unavailable.")?)?
.commit_company_calendar(&request, &approval).await.map_err(|e| e.to_string())?;
            Ok(Reply::Saved(None))
        }
    }
}

/// The work of a copy request: the closure on the desktop (run on the command stack), an async block in the browser.
#[cfg(not(target_arch = "wasm32"))]
macro_rules! copy_work {
    (move |$path:ident, $origin:ident| $body:expr) => {
        move |$path: &Path, $origin: Option<&str>| $body
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! copy_work {
    (move |$path:ident, $origin:ident| $body:expr) => {
        move |$path: PathBuf, $origin: Option<String>| async move {
            let $path = $path.as_path();
            let $origin = $origin.as_deref();
            $body
        }
    };
}
#[cfg(not(target_arch = "wasm32"))]
macro_rules! on_stack {
    ($work:expr) => {
        sam_commands::on_command_stack(|| $work)
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! on_stack {
    ($work:expr) => {
        $work.await
    };
}

impl CopyPanel {
    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, ctx: &egui::Context, path: PathBuf, origin: Option<String>,
        work: impl FnOnce(&Path, Option<&str>) -> Result<Reply, String> + Send + 'static) -> Result<(), String> {
        let rx = crate::jobs::spawn("sam-copy-calendar", ctx, crate::jobs::job!(move {
            let result = on_stack!(work(&path, origin.as_deref()));
            result
        })).map_err(|e| e.to_string())?;
        self.waiting = Some(rx);
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    fn start<F: std::future::Future<Output = Result<Reply, String>> + 'static>(&mut self, ctx: &egui::Context,
        path: PathBuf, origin: Option<String>, work: impl FnOnce(PathBuf, Option<String>) -> F + 'static) -> Result<(), String> {
        let rx = crate::jobs::spawn("sam-copy-calendar", ctx, crate::jobs::job!(move {
            let result = on_stack!(work(path, origin));
            result
        })).map_err(|e| e.to_string())?;
        self.waiting = Some(rx);
        Ok(())
    }

    pub(crate) fn show(&mut self, app: &App, ui: &mut egui::Ui, origin: Option<&str>, namespace: &str) -> Option<Result<String, String>> {
        if let Some(rx) = &self.waiting {
            let reply = match rx.try_recv() {
                Ok(reply) => reply,
                Err(TryRecvError::Disconnected) => Err("The calendar copy request stopped.".into()),
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Reviewing calendar copy..."));
                    return None;
                }
            };
            self.waiting = None;
            match reply {
                Ok(Reply::Preview(review)) => self.review = Some(review),
                Ok(Reply::Saved(project)) => {
                    if let Some(id) = project && app.session.as_ref().is_some_and(|s| s.document().input.project.id == id) {
                        self.action = Some(if origin.is_some() { Action::Refresh } else { Action::Open(id) });
                    }
                    self.review = None;
                    return Some(Ok("Calendar copy saved.".into()));
                }
                Err(error) => {
                    self.review = None;
                    return Some(Err(error));
                }
            }
        }
        let Some(session) = app.session.as_ref() else { return None };
        let input = &session.document().input;
        let enabled = !session.dirty() && !app.lan.dirty() && session.revision() > 0;
        let mut result = None;
        egui::CollapsingHeader::new(tr("Copy from open project")).default_open(true).show(ui, |ui| {
            if !enabled {
                ui.label(tr("Save the open project before copying a calendar."));
            }
            if let Some(review) = self.review.clone() {
                match &review.target {
                    Target::Project { id, request } => {
                        ui.label(trs(format!("Project {id}")));
                    }
                    Target::Workspace(_) => { ui.label(tr("Workspace calendar catalog")); }
                    Target::Company(request) => {
                        if let Some(namespace) = request["source_namespace"].as_str() {
                            ui.label(trs(format!("Company calendar catalog {namespace}")));
                        }
                    }
                }
                ui.label(trs(format!("{} calendar {}", review.preview.calendar_type.map_or("", CalendarType::label), review.preview.id)));
                ui.label(match &review.preview.base_calendar_id {
                    Some(base) => trs(format!("Inherits from {base}.")),
                    None => "Independent calendar with the source's effective working time.".into(),
                });
                if review.preview.calendar_type == Some(CalendarType::Resource) {
                    ui.label(tr("Shared resource calendar with no personal owner."));
                }
                egui::ScrollArea::vertical().id_salt("calendar-copy-preview").max_height(135.).show(ui, |ui| {
                    ui.monospace(serde_json::to_string_pretty(&review.preview).unwrap_or_default());
                });
                crate::kit::row(ui, |ui| {
                    if ui.add_enabled(enabled, crate::kit::cmd("Commit copy")).clicked() {
                        let started = self.start(ui.ctx(), app.workspace_path.clone(), origin.map(str::to_owned),
                            copy_work!(move |path, origin| wait!(commit(path, origin, review))));
                        result = started.err().map(Err);
                    }
                    if ui.add(crate::kit::cmd("Cancel copy preview")).clicked() { self.review = None; }
                });
                return;
            }
            crate::kit::row(ui, |ui| {
                ui.label(trs(format!("Source project {}", input.project.id)));
                egui::ComboBox::from_id_salt("calendar-copy-source").selected_text(sam_domain::calendars::display_label(input, &self.source)).show_ui(ui, |ui| {
                    for calendar in input.calendars().filter(|c| matches!(c.calendar_type, None | Some(CalendarType::Project))) {
                        ui.selectable_value(&mut self.source, calendar.id.clone(), sam_domain::calendars::display_label(input, &calendar.id));
                    }
                }).response.accessible_name(tr("Source project"));
            });
            crate::kit::row(ui, |ui| {
                ui.label(tr("Copy to"));
                egui::ComboBox::from_id_salt("calendar-copy-type").selected_text(told(self.destination.label())).show_ui(ui, |ui| {
                    for kind in [CalendarType::Project, CalendarType::Global, CalendarType::Resource] {
                        ui.selectable_value(&mut self.destination, kind, told(kind.label()));
                    }
                }).response.accessible_name(tr("Copy to"));
                let label = ui.label(tr("New calendar ID"));
                ui.text_edit_singleline(&mut self.new_id).labelled_by(label.id);
            });
            let catalog = self.destination != CalendarType::Project;
            if !catalog {
                let label = ui.label(tr("Destination project (blank for the open project)"));
                ui.text_edit_singleline(&mut self.project).labelled_by(label.id);
            }
            let ready = enabled && !self.source.is_empty() && !self.new_id.trim().is_empty()
                && (!catalog || origin.is_none() || !namespace.is_empty());
            if ui.add_enabled(ready, crate::kit::cmd("Preview copy")).clicked() {
                let source = CopySource { project_id: input.project.id.clone(), expected_revision: session.revision(), calendar_id: self.source.clone() };
                let project = if catalog { String::new() } else if self.project.trim().is_empty() { input.project.id.clone() } else { self.project.trim().into() };
                let id = self.new_id.trim().to_owned();
                let namespace = namespace.to_owned();
                let destination = self.destination;
                let started = self.start(ui.ctx(), app.workspace_path.clone(), origin.map(str::to_owned),
                    copy_work!(move |path, origin| wait!(preview(path, origin, source, id, project, namespace, destination))));
                result = started.err().map(Err);
            }
        });
        result
    }
}
