//! Enterprise > Company Calendars (CALENDARS-3, STRUCTURE-010): the company (Global) calendars that SAM's shared
//! server keeps for a migration namespace, one registry that projects bind their calendars to. A SAM administrator
//! reads them, edits a calendar's work week (or the whole reviewed request as JSON), asks the server for its Preview
//! and commits exactly that approval; the server pushes the calendar into every bound project at the revisions the
//! request names. SAM's own screen: The standard behaviour keeps Global calendars in one database, which SAM's server mirrors by
//! namespace. Standalone projects keep their calendars in Enterprise > Calendars.
use crate::lang::{told, tr, trs};
use eframe::egui;
use crate::jobs::wait;
use sam_lan_client::Client;
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, TryRecvError};

enum Reply {
    Read(Result<Value, String>),
    Usage(Result<Vec<sam_commands::calendars::Usage>, String>),
    Preview(Result<(Value, Value), String>),
    Commit(Result<Value, String>),
}

/// A job that gets the client: the closure on the desktop, an async block in the browser (same body either way).
#[cfg(not(target_arch = "wasm32"))]
macro_rules! with_client {
    (move |$client:ident| $body:expr) => {
        move |$client: Client| $body
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! with_client {
    (move |$client:ident| $body:expr) => {
        move |$client: Client| async move { $body }
    };
}

#[cfg(not(target_arch = "wasm32"))]
fn start(ctx: &egui::Context, origin: String, job: impl FnOnce(Client) -> Reply + Send + 'static) -> Result<Receiver<Reply>, String> {
    crate::jobs::spawn("sam-company-calendars", ctx, crate::jobs::job!(move {
        let reply = match Client::from_env(&origin) {
            Ok(client) => wait!(job(client)),
            Err(error) => Reply::Read(Err(error)),
        };
        reply
    }))
.map_err(|error| format!("Could not start the Company Calendars request: {error}"))
}
#[cfg(target_arch = "wasm32")]
fn start<F: std::future::Future<Output = Reply> + 'static>(
    ctx: &egui::Context, origin: String, job: impl FnOnce(Client) -> F + 'static,
) -> Result<Receiver<Reply>, String> {
    crate::jobs::spawn("sam-company-calendars", ctx, crate::jobs::job!(move {
        let reply = match Client::from_env(&origin) {
            Ok(client) => wait!(job(client)),
            Err(error) => Reply::Read(Err(error)),
        };
        reply
    }))
.map_err(|error| format!("Could not start the Company Calendars request: {error}"))
}

const WEEKDAYS: [(u32, &str); 7] = [(1, "Mon"), (2, "Tue"), (3, "Wed"), (4, "Thu"), (5, "Fri"), (6, "Sat"), (7, "Sun")];

#[derive(Default)]
pub(crate) struct CompanyCalendars {
    /// The SAM server of the open shared project; None standalone.
    origin: Option<String>,
    namespace: String,
    copy: crate::calendar_copy_ui::CopyPanel,
    usage_id: String,
    usage: Option<Vec<sam_commands::calendars::Usage>>,
    listing: Vec<Value>,
    selected: Option<usize>,
    /// The reviewed request being prepared, as JSON text the administrator may adjust.
    request: String,
    /// The request and the server's Preview of it, waiting for Commit.
    review: Option<(Value, Value)>,
    waiting: Option<Receiver<Reply>>,
    error: Option<String>,
    notice: Option<String>,
}

impl std::fmt::Debug for CompanyCalendars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompanyCalendars").field("namespace", &self.namespace).field("listing", &self.listing.len()).finish()
    }
}

/// The reviewed request that pushes `calendar` (as edited) to every project bound to it.
fn request_for(namespace: &str, row: &Value, calendar: &Value) -> Value {
    let revision = row.get("revision").and_then(Value::as_i64).unwrap_or(0);
    let id = row.get("calendar_id").and_then(Value::as_str).unwrap_or_default();
    let projects: Vec<Value> = row
.get("targets")
.and_then(Value::as_array)
.into_iter()
.flatten()
.map(|t| json!({"project_id": t["project_id"], "local_id": t["local_id"], "expected_revision": t["expected_revision"]}))
.collect();
    json!({
        "source_namespace": namespace,
        "batch_id": format!("desktop-calendar-{id}-{}", revision + 1),
        "expected_revision": revision,
        "object": {"kind": "calendar", "definition": calendar},
        "projects": projects,
    })
}

fn lifecycle_request(namespace: &str, row: &Value, target: Option<&Value>) -> Value {
    let id = &row["calendar_id"];
    let revision = &row["revision"];
    let operation = if let Some(target) = target {
        json!({"kind": "release", "project_id": target["project_id"], "local_id": target["local_id"],
            "expected_revision": target["expected_revision"]})
    } else {
        json!({"kind": "retire"})
    };
    let pin = sam_domain::sha256(&serde_json::to_vec(&(id, revision, &operation)).expect("JSON values serialize"));
    json!({"source_namespace": namespace, "batch_id": format!("desktop-calendar-lifecycle-{pin}"),
        "calendar_id": id, "expected_revision": revision, "operation": operation})
}

fn weekdays_of(calendar: &Value) -> Vec<u32> {
    calendar.get("working_weekdays").and_then(Value::as_array).into_iter().flatten().filter_map(|d| d.as_u64().map(|d| d as u32)).collect()
}

fn words(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn read_calendars(ctx: &egui::Context, origin: String, namespace: String) -> Result<Receiver<Reply>, String> {
    start(ctx, origin, with_client!(move |client| {
        Reply::Read(wait!(client.company_calendars(&namespace)).map_err(|error| error.to_string()))
    }))
}

fn show_lifecycle_preview(ui: &mut egui::Ui, receipt: &Value) {
    let id = receipt["calendar_id"].as_str().unwrap_or_default();
    if receipt["retired"].as_bool() == Some(true) {
        ui.label(trs(format!("Retire company calendar {id}. Its ID and original definition will stay in the archive.")));
        return;
    }
    let previous = receipt["bindings_before"].as_object();
    let remaining = receipt["bindings_after"].as_object();
    if let (Some(previous), Some(remaining)) = (previous, remaining) {
        for (project, local) in previous.iter().filter(|(id, _)| !remaining.contains_key(*id)) {
            ui.label(trs(format!("Release {id} from project {project}. The project keeps calendar {}.",
                local.as_str().unwrap_or_default())));
        }
    }
    let uses = &receipt["local_uses"];
    if uses["project_default"].as_bool() == Some(true) { ui.label(tr("Project default calendar stays assigned.")); }
    for (label, key) in [("Activities", "activities"), ("Resources", "resources"), ("Derived calendars", "base_of")] {
        if let Some(ids) = uses[key].as_array().filter(|ids| !ids.is_empty()) {
            let words = ids.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
            ui.label(trs(format!("{label} that keep the local calendar · {words}")));
        }
    }
}

impl CompanyCalendars {
    pub(crate) fn new(origin: Option<String>) -> Self {
        Self { origin, ..Default::default() }
    }

    pub(crate) fn take_action(&mut self) -> Option<crate::app::Action> {
        self.copy.action.take()
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.waiting else { return };
        let reply = match rx.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.waiting = None;
                self.error = Some("The Company Calendars request stopped. Read the calendars again before retrying.".into());
                return;
            }
        };
        self.waiting = None;
        match reply {
            Reply::Read(Ok(listing)) => {
                self.listing = listing.as_array().cloned().unwrap_or_default();
                self.selected = None;
                self.error = None;
            }
            Reply::Usage(Ok(rows)) => {
                self.usage = Some(rows);
                self.error = None;
            }
            Reply::Preview(Ok(review)) => {
                self.review = Some(review);
                self.error = None;
            }
            Reply::Commit(Ok(receipt)) => {
                let expected = self.review.take().map(|(_, preview)| preview);
                let matches = expected.as_ref().is_some_and(|preview| {
                    preview["preview_sha256"] == receipt["preview_sha256"]
                        && preview["result"]["receipt"] == receipt["result"]["receipt"]
                });
                self.review = None;
                self.listing.clear();
                self.selected = None;
                self.request.clear();
                self.notice = matches.then(|| "Company calendar change committed.".into());
                self.error = (!matches).then(|| "The receipt differs from the reviewed change. Read the company calendars to check the saved result.".into());
                if matches && let Some(origin) = self.origin.clone() {
                    match read_calendars(ctx, origin, self.namespace.trim().to_owned()) {
                        Ok(rx) => self.waiting = Some(rx),
                        Err(error) => self.error = Some(error),
                    }
                }
            }
            Reply::Read(Err(e)) | Reply::Preview(Err(e)) | Reply::Commit(Err(e)) | Reply::Usage(Err(e)) => {
                self.review = None;
                self.error = Some(e);
            }
        }
    }

    pub(crate) fn show(&mut self, app: &mut crate::app::App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Company Calendars");
        self.poll(ctx);
        if self.waiting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            ui.label(tr("Contacting the SAM server…"));
            return (false, None);
        }
        if self.origin.is_some() {
            let label = ui.label(tr("Namespace"));
            if ui.add_enabled(self.waiting.is_none(), egui::TextEdit::singleline(&mut self.namespace)).labelled_by(label.id).changed() {
                self.listing.clear();
                self.selected = None;
                self.review = None;
                self.usage = None;
            }
        }
        let copy = self.copy.show(app, ui, self.origin.as_deref(), self.namespace.trim());
        self.show_usage(app, ui);
        let Some(origin) = self.origin.clone() else {
            crate::list_dialog::empty_note(ui, "Company calendars are kept on a SAM server. Connect to a server to list and change them; until then you can copy a calendar from the open project or see where a calendar is used.");
            crate::kit::rule(ui);
            let close = crate::kit::row(ui, |ui| {
                let close = crate::compat_dictionary::column_button(ui, true, crate::kit::cmd("Close")).clicked();
                crate::dialog_help::column_button(ui, "dlg-calendars", crate::compat_dictionary::COLUMN_BUTTON);
                close
            }).inner;
            crate::dialog_help::topic_text(ui, "dlg-calendars");
            return (close, copy);
        };
        ui.small(tr("Workweek changes update bound projects. Releasing a binding keeps the project's calendar and its assignments."));
        let namespace_before = self.namespace.clone();
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(self.waiting.is_none() && !self.namespace.trim().is_empty(), crate::kit::cmd("Read")).clicked() {
                let namespace = self.namespace.trim().to_owned();
                self.notice = None;
                match read_calendars(ctx, origin.clone(), namespace) {
                    Ok(rx) => {
                        self.waiting = Some(rx);
                        self.listing.clear();
                        self.selected = None;
                        self.request.clear();
                        self.review = None;
                    },
                    Err(e) => self.error = Some(e),
                }
            }
        });
        if self.namespace != namespace_before {
            self.listing.clear();
            self.selected = None;
            self.request.clear();
            self.review = None;
        }
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
        if let Some(n) = &self.notice {
            ui.label(n);
        }
        egui::ScrollArea::vertical().id_salt("company-calendars").max_height(180.).show(ui, |ui| {
            crate::layout::table_grid("company-calendars-grid").striped(true).show(ui, |ui| {
                for h in ["Calendar", "Revision", "Work week", "Hours a day", "Bound projects"] {
                    crate::theme::strong(ui, h);
                }
                ui.end_row();
                for (i, row) in self.listing.iter().enumerate() {
                    let calendar = &row["calendar"];
                    let id = row.get("calendar_id").and_then(Value::as_str).unwrap_or_default();
                    if ui.add_enabled(self.waiting.is_none(), egui::Button::selectable(self.selected == Some(i), id)).clicked() {
                        self.selected = Some(i);
                        self.usage_id = id.into();
                        self.usage = None;
                        self.request = if row["targets"].as_array().is_some_and(|targets| !targets.is_empty()) {
                            words(&request_for(self.namespace.trim(), row, calendar))
                        } else {
                            String::new()
                        };
                        self.review = None;
                    }
                    ui.label(row.get("revision").map(Value::to_string).unwrap_or_default());
                    let days = weekdays_of(calendar);
                    ui.label(WEEKDAYS.iter().filter(|(d, _)| days.contains(d)).map(|(_, n)| crate::lang::tr(n)).collect::<Vec<_>>().join(" "));
                    ui.label(calendar.get("hours_per_day").map(Value::to_string).unwrap_or_default());
                    ui.label(row.get("targets").and_then(Value::as_array).map_or(0, Vec::len).to_string());
                    ui.end_row();
                }
            });
        });
        if self.listing.is_empty() {
            ui.label(tr("No company calendars read yet. Enter the namespace and Read."));
        }
        if let Some(row) = self.selected.and_then(|index| self.listing.get(index)) {
            let targets = row["targets"].as_array().map_or(&[][..], Vec::as_slice);
            let mut draft = None;
            crate::theme::strong(ui, tr("Bound Projects"));
            if targets.is_empty() {
                ui.label(tr("No bound projects."));
                if ui.add(crate::kit::cmd("Retire Calendar")).clicked() {
                    draft = Some(lifecycle_request(self.namespace.trim(), row, None));
                }
            } else {
                egui::ScrollArea::vertical().id_salt("company-calendar-bindings").max_height(130.).show(ui, |ui| {
                    crate::layout::table_grid("company-calendar-bound-projects").striped(true).show(ui, |ui| {
                        for title in ["Project", "Project calendar", "Project revision", ""] { crate::theme::strong(ui, told(title)); }
                        ui.end_row();
                        for target in targets {
                            ui.label(target[tr("project_id")].as_str().unwrap_or_default());
                            ui.label(target[tr("local_id")].as_str().unwrap_or_default());
                            ui.label(target[tr("expected_revision")].to_string());
                            if ui.add(crate::kit::cmd("Release binding")).clicked() {
                                draft = Some(lifecycle_request(self.namespace.trim(), row, Some(target)));
                            }
                            ui.end_row();
                        }
                    });
                });
            }
            if ui.add_enabled(!targets.is_empty(), crate::kit::cmd("Edit Workweek")).clicked() {
                draft = Some(request_for(self.namespace.trim(), row, &row["calendar"]));
            }
            if let Some(draft) = draft {
                self.request = words(&draft);
                self.review = None;
            }
            // The work week of the request's calendar, edited in place; anything else in the JSON below.
            if let Ok(mut request) = serde_json::from_str::<Value>(&self.request)
                && request.get("operation").is_none()
            {
                let mut days = weekdays_of(&request["object"]["definition"]);
                let before = days.clone();
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Working days"));
                    for (d, n) in WEEKDAYS {
                        let mut on = days.contains(&d);
                        if ui.checkbox(&mut on, crate::lang::tr(n)).changed() {
                            if on { days.push(d) } else { days.retain(|x| *x != d) }
                        }
                    }
                });
                if days != before {
                    days.sort_unstable();
                    request["object"]["definition"]["working_weekdays"] = json!(days);
                    self.request = words(&request);
                    self.review = None;
                }
            }
            ui.collapsing(tr("Request Details"), |ui| {
                egui::ScrollArea::vertical().id_salt("company-calendar-request").max_height(200.).show(ui, |ui| {
                    if ui.add(egui::TextEdit::multiline(&mut self.request).code_editor().desired_width(f32::INFINITY)).changed() {
                        self.review = None;
                    }
                });
            });
        }
        if let Some((_, preview)) = &self.review {
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Review Changes"));
            egui::ScrollArea::vertical().id_salt("company-calendar-preview").max_height(160.).show(ui, |ui| {
                let receipt = &preview["result"]["receipt"];
                if receipt.get("bindings_before").is_some() { show_lifecycle_preview(ui, receipt); }
                else { ui.monospace(told(words(preview))); }
            });
        } else if let Ok(draft) = serde_json::from_str::<Value>(&self.request) {
            match draft["operation"]["kind"].as_str() {
                Some("retire") => { ui.label(tr("Preview retirement of the selected company calendar.")); }
                Some("release") => { ui.label(trs(format!("Preview release for project {}.",
                    draft["operation"]["project_id"].as_str().unwrap_or_default()))); }
                _ => {}
            }
        }
        let mut close = false;
        crate::kit::row(ui, |ui| {
            let can = self.waiting.is_none() && self.selected.is_some() && !self.request.is_empty();
            if ui.add_enabled(can, crate::kit::cmd("Preview")).clicked() {
                match serde_json::from_str::<Value>(&self.request) {
                    Err(e) => self.error = Some(format!("The request could not be read: {e}")),
                    Ok(request) => {
                        self.notice = None;
                        match start(ctx, origin.clone(), with_client!(move |c| {
                            Reply::Preview(wait!(c.preview_company_calendar(&request)).map(|p| (request, p)).map_err(|e| e.to_string()))
                        })) {
                            Ok(rx) => self.waiting = Some(rx),
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
            }
            let approval = self.review.as_ref().and_then(|(_, p)| p.get("preview_sha256").and_then(Value::as_str).map(str::to_owned));
            if ui.add_enabled(can && approval.is_some(), crate::kit::cmd("Commit")).clicked()
                && let (Some((request, _)), Some(approval)) = (self.review.clone(), approval)
            {
                match start(ctx, origin.clone(), with_client!(move |c| Reply::Commit(wait!(c.commit_company_calendar(&request, &approval)).map_err(|e| e.to_string())))) {
                    Ok(rx) => self.waiting = Some(rx),
                    Err(e) => self.error = Some(e),
                }
            }
            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
                close = true;
            }
        });
        (close, copy)
    }

    fn show_usage(&mut self, app: &crate::app::App, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(tr("Used By")).default_open(true).show(ui, |ui| {
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("Catalog calendar ID"));
                if ui.add_enabled(self.waiting.is_none(), egui::TextEdit::singleline(&mut self.usage_id)).labelled_by(label.id).changed() {
                    self.usage = None;
                }
                let ready = self.waiting.is_none() && !self.usage_id.trim().is_empty()
                    && (self.origin.is_none() || !self.namespace.trim().is_empty());
                if ui.add_enabled(ready, crate::kit::cmd("Read usage")).clicked() {
                    self.error = None;
                    self.usage = None;
                    let id = self.usage_id.trim().to_owned();
                    if let Some(origin) = self.origin.clone() {
                        let namespace = self.namespace.trim().to_owned();
                        match start(ui.ctx(), origin, with_client!(move |client| {
                            Reply::Usage(wait!(client.company_calendar_used_by(&namespace, &id)).map_err(|e| e.to_string()))
                        })) {
                            Ok(rx) => self.waiting = Some(rx),
                            Err(error) => self.error = Some(error),
                        }
                    } else {
                        match sam_storage::Workspace::open_read_only(&app.workspace_path)
.and_then(|store| sam_commands::calendars::catalog_used_by(&store, &id))
                        {
                            Ok(rows) => self.usage = Some(rows),
                            Err(error) => self.error = Some(error),
                        }
                    }
                }
            });
            if let Some(rows) = &self.usage {
                crate::calendar_dialog::show_usage(ui, rows);
            }
            if self.origin.is_none() && let Some(error) = &self.error {
                ui.colored_label(crate::theme::CRITICAL, told(error));
            }
        });
    }
}
