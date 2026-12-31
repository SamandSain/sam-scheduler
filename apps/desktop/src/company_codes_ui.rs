//! Enterprise > Global and EPS Activity Codes (STRUCTURE-008, CODES-DICT-2): the Global and EPS scoped activity
//! code types a source namespace keeps on the shared SAM server. A server administrator opens a namespace's
//! dictionary, drafts type and value changes and sends them to
//! the server's reviewed company-activity-codes route as a Preview. Review Changes lists the server's own lines
//! and Confirm commits exactly that Preview. Cancel, a stale revision and a lost administrator grant write nothing.
//! A type that projects are bound to is read-only here (the server refuses it, naming the reviewed company fields
//! batch). No parity is claimed for the route or its rules.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_commands::{
    Command,
    activity_code_definitions::CompanySource,
    company_activity_codes::{Change, Directory, Preview, Request, Scope},
    lan::PreviewCommit,
};
use sam_domain::activity_codes::{self, ActivityCode, CodeKind, CodeValue, Direction};
use sam_lan_client::RequestError;

const PATH: &str = "/api/v1/admin/company-activity-codes";
const PREVIEW_PATH: &str = "/api/v1/admin/company-activity-codes-preview";

#[derive(Debug, Default)]
struct Fields {
    id: String,
    name: String,
    max_length: String,
    eps: bool,
    owner: String,
    value_id: String,
    value_name: String,
    value_description: String,
    value_parent: String,
    value_color: String,
}

#[derive(Debug)]
pub(crate) struct Shared {
    origin: String,
    namespace: String,
    directory: Option<Directory>,
    selected: Option<String>,
    fields: Fields,
    /// The request last sent for review, and the server's Preview of it awaiting Confirm.
    sent: Option<Request>,
    review: Option<(Request, Preview)>,
}

pub(crate) enum Operation {
    Open(String),
    Preview(Request),
    Save(PreviewCommit<Request>),
}

pub(crate) enum Response {
    Open(Result<Directory, RequestError>),
    Preview(Result<Preview, RequestError>),
    Save(Result<Preview, RequestError>),
    ConnectionError(String),
}

/// Percent-encode a namespace for the query string: everything but the unreserved characters.
pub(crate) fn encode(namespace: &str) -> String {
    let mut out = String::new();
    for byte in namespace.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Run one operation against the server. Used by `App::start_company_codes` on the worker thread.
#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
pub(crate) async fn run(client: &sam_lan_client::Client, operation: Operation) -> Response {
    match operation {
        Operation::Open(namespace) => Response::Open(client.admin_get(&format!("{PATH}?namespace={}", encode(&namespace))).await),
        Operation::Preview(request) => Response::Preview(client.admin_post(PREVIEW_PATH, &request).await),
        Operation::Save(approval) => Response::Save(client.admin_post(PATH, &approval).await),
    }
}

/// The new type for the Add Type form, or the plain-words reason it cannot be built.
fn new_type(fields: &Fields) -> Result<(Scope, ActivityCode), String> {
    let max_length: u16 = fields.max_length.trim().parse().map_err(|_| "Maximum length is a whole number from 1 to 255.".to_string())?;
    let scope = if fields.eps {
        Scope::Eps { owner_source_id: fields.owner.trim().to_owned() }
    } else {
        Scope::Global
    };
    let definition = ActivityCode {
        kind: CodeKind::Local, id: fields.id.trim().to_owned(), name: fields.name.trim().to_owned(),
        max_length, values: vec![], secure: false, scope: None,
    };
    Ok((scope, definition))
}

impl Shared {
    pub(crate) fn new(origin: String) -> Self {
        Self { origin, namespace: String::new(), directory: None, selected: None, fields: Fields::default(), sent: None, review: None }
    }

    fn reset(&mut self) {
        self.directory = None;
        self.selected = None;
        self.sent = None;
        self.review = None;
    }

    pub(crate) fn receive(&mut self, response: Response) -> Result<String, String> {
        match response {
            Response::ConnectionError(error) => {
                self.reset();
                Err(error)
            }
            Response::Open(result) => match result {
                Ok(directory) => {
                    let count = directory.entries.len();
                    self.reset();
                    self.directory = Some(directory);
                    Ok(format!("Company activity codes opened: {count} type(s)."))
                }
                Err(error) => {
                    self.after_failure(&error);
                    Err(error.to_string())
                }
            },
            Response::Preview(result) => match result {
                Ok(preview) => {
                    let Some(request) = self.sent.take() else {
                        return Err("The Preview arrived without its request. Review the change again.".into());
                    };
                    if sam_commands::company_activity_codes::identity(&request, &preview.before, &preview.after)?
                        != preview.preview_sha256
                    {
                        return Err("The server's reply was not what SAM expected. Open Dictionary again.".into());
                    }
                    self.review = Some((request, preview));
                    Ok("Review the changes, then Confirm to save them.".into())
                }
                Err(error) => {
                    self.sent = None;
                    self.after_failure(&error);
                    Err(error.to_string())
                }
            },
            Response::Save(result) => match result {
                Ok(preview) => {
                    let expected = self.review.take().map(|(_, preview)| preview);
                    if expected.as_ref() != Some(&preview) {
                        self.reset();
                        return Err("The receipt differs from the reviewed dictionary. Open Dictionary to check the saved result.".into());
                    }
                    self.selected = self.selected.take().filter(|id| preview.after.entries.iter().any(|e| &e.definition.id == id));
                    self.directory = Some(preview.after);
                    Ok("Company activity codes saved.".into())
                }
                Err(error) => {
                    self.after_failure(&error);
                    Err(error.to_string())
                }
            },
        }
    }

    fn after_failure(&mut self, error: &RequestError) {
        self.review = None;
        match error.status {
            // A refusal of the change keeps the dictionary on screen; a stale revision asks for a reopen.
            Some(422) => {}
            _ => self.reset(),
        }
    }

    /// The request for one staged change, bound to the namespace.
    fn request(&self, change: Change) -> Request {
        Request { namespace: self.namespace.trim().to_owned(), changes: vec![change] }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Global and EPS Activity Codes");
        if app.lan.busy() {
            ui.label(tr("Contacting the SAM server\u{2026}"));
            return (false, None);
        }
        if let Some((request, preview)) = self.review.clone() {
            return self.show_review(app, ui, ctx, request, preview);
        }
        let before = (self.origin.clone(), self.namespace.clone());
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("SAM Server"));
            ui.add(egui::TextEdit::singleline(&mut self.origin).hint_text(tr("Address of your SAM server")).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(label.id);
        });
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Namespace"));
            ui.add(egui::TextEdit::singleline(&mut self.namespace).hint_text(tr("Name of the shared code set")).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(label.id);
        });
        if (self.origin.clone(), self.namespace.clone()) != before {
            self.reset();
        }
        let mut operation = None;
        let mut error = None;
        let ready = !self.origin.trim().is_empty() && !self.namespace.trim().is_empty();
        if ui.add_enabled(ready, crate::kit::cmd("Open Dictionary")).on_disabled_hover_text(tr("Enter the server address and the name of the shared code set first.")).clicked() {
            operation = Some(Operation::Open(self.namespace.trim().to_owned()));
        }
        ui.label(tr("Administrators only. A type that projects already use is read-only here."));
        if self.directory.is_none() {
            crate::list_dialog::empty_note(ui, "Enter the server address and the name of the shared code set, then choose Open Dictionary to list its code types.");
        }
        if self.directory.is_some() {
            self.draw_directory(ui, &mut operation, &mut error);
        }
        let mut copy = None;
        let close = crate::kit::row(ui, |ui| {
            if let Some(entry) = self.directory.as_ref().and_then(|directory| {
                directory.entries.iter().find(|entry| self.selected.as_deref() == Some(entry.definition.id.as_str()))
            }) {
                let (origin, project) = app.lan.target();
                let can_copy = operation.is_none() && app.lan.can_edit() && origin == self.origin.trim();
                if ui.add_enabled(can_copy, egui::Button::new(trs(format!("Copy to project {project}"))))
.on_disabled_hover_text(tr("Open an editable project on this SAM server.")).clicked()
                {
                    copy = Some(CompanySource { namespace: self.namespace.trim().to_owned(),
                        scope: entry.scope.clone(), expected_revision: entry.revision, code: entry.definition.clone() });
                }
            }
            crate::list_dialog::close_button(ui)
        }).inner;
        if let Some(error) = error {
            return (false, Some(Err(error)));
        }
        let result = if let Some(source) = copy {
            Some(app.apply(Command::CopyCompanyActivityCode { source }).map(|()| "Reviewing a project copy of the company activity code.".into()))
        } else {
            operation.and_then(|operation| app.start_company_codes(self.origin.trim().into(), operation, ctx).err().map(Err))
        };
        (close, result)
    }

    fn draw_directory(&mut self, ui: &mut egui::Ui, operation: &mut Option<Operation>, error: &mut Option<String>) {
        let Some(directory) = self.directory.clone() else { return };
        crate::kit::rule(ui);
        if directory.entries.is_empty() {
            ui.label(tr("This namespace has no company activity code types yet."));
        }
        crate::layout::table_grid("company-activity-codes").striped(true).show(ui, |ui| {
            for heading in ["Scope", "ID", "Name", "Values", "Revision", "Projects", "Secure"] {
                crate::theme::strong(ui, told(heading));
            }
            ui.end_row();
            for entry in &directory.entries {
                let fill = crate::file_grid::RowFill::begin(ui);
                ui.label(told(entry.scope.label()));
                let chosen = self.selected.as_deref() == Some(entry.definition.id.as_str());
                if fill.cell(ui, chosen, &entry.definition.id).clicked() && !chosen {
                    self.selected = Some(entry.definition.id.clone());
                    self.fields.value_id.clear();
                    self.fields.value_name.clear();
                    self.fields.value_description.clear();
                    self.fields.value_parent.clear();
                    self.fields.value_color.clear();
                }
                ui.label(&entry.definition.name);
                ui.label(entry.definition.values.len().to_string());
                ui.label(entry.revision.to_string());
                ui.label(entry.bound_projects.to_string());
                ui.label(if entry.definition.secure { tr("secure") } else { "" });
                ui.end_row();
            }
        });
        crate::kit::rule(ui);
        crate::theme::strong(ui, tr("Add Type"));
        crate::layout::form_grid("company-activity-codes-add").show(ui, |ui| {
            for (caption, value) in [("ID", &mut self.fields.id), ("Name", &mut self.fields.name), ("Maximum length", &mut self.fields.max_length)] {
                let label = ui.label(told(caption));
                ui.add(egui::TextEdit::singleline(value)).labelled_by(label.id);
                ui.end_row();
            }
            ui.label(tr("Scope"));
            crate::kit::row(ui, |ui| {
                ui.selectable_value(&mut self.fields.eps, false, tr("Global"));
                ui.selectable_value(&mut self.fields.eps, true, tr("EPS"));
            });
            ui.end_row();
            if self.fields.eps {
                let label = ui.label(tr("EPS node ID"));
                ui.add(egui::TextEdit::singleline(&mut self.fields.owner)).labelled_by(label.id);
                ui.end_row();
            }
        });
        if ui.add(crate::kit::cmd("Add Type")).clicked() {
            match new_type(&self.fields) {
                Ok((scope, definition)) => {
                    let request = self.request(Change::SaveType { scope, expected_revision: 0, definition });
                    self.sent = Some(request.clone());
                    *operation = Some(Operation::Preview(request));
                }
                Err(message) => *error = Some(message),
            }
        }
        if let Some(entry) = self.selected.as_deref().and_then(|id| directory.entries.iter().find(|e| e.definition.id == id)) {
            crate::kit::rule(ui);
            crate::theme::strong(ui, trs(format!("Selected type {} ({})", entry.definition.id, entry.scope.label())));
            if entry.bound_projects > 0 {
                ui.label(trs(format!("Bound to {} project(s): read-only here.", entry.bound_projects)));
            }
            self.draw_selected(ui, entry, operation, error);
        }
    }

    fn draw_selected(
        &mut self, ui: &mut egui::Ui, entry: &sam_commands::company_activity_codes::Entry,
        operation: &mut Option<Operation>, error: &mut Option<String>,
) {
        egui::ScrollArea::vertical().id_salt("company-code-values").max_height(145.).show(ui, |ui| {
            crate::layout::table_grid("company-code-value-rows").striped(true).show(ui, |ui| {
                for heading in ["Value ID", "Name", "Parent", "Color"] { crate::theme::strong(ui, told(heading)); }
                ui.end_row();
                for value in &entry.definition.values {
                    if entry.bound_projects > 0 {
                        ui.label(&value.id);
                    } else if crate::file_grid::cell(ui, self.fields.value_id == value.id, &value.id).clicked() {
                        self.fields.value_id.clone_from(&value.id);
                        self.fields.value_name.clone_from(&value.name);
                        self.fields.value_description.clone_from(&value.description);
                        self.fields.value_parent = value.parent_id.clone().unwrap_or_default();
                        self.fields.value_color = value.color.clone().unwrap_or_default();
                    }
                    ui.label(&value.name);
                    ui.label(value.parent_id.as_deref().unwrap_or("Root"));
                    ui.label(value.color.as_deref().unwrap_or("—"));
                    ui.end_row();
                }
            });
        });
        if entry.bound_projects > 0 { return; }
        let mut change = None;
        crate::kit::row(ui, |ui| {
            let label = if entry.definition.secure { "Lift secure mark" } else { "Make type secure" };
            if ui.button(told(label)).clicked() {
                let mut definition = entry.definition.clone();
                definition.secure = !definition.secure;
                change = Some(Change::SaveType { scope: entry.scope.clone(), expected_revision: entry.revision, definition });
            }
            if ui.add(crate::kit::cmd("Remove Type")).clicked() {
                change = Some(Change::RemoveType { id: entry.definition.id.clone(), expected_revision: entry.revision });
            }
        });
        crate::layout::form_grid("company-activity-codes-value").show(ui, |ui| {
            for (caption, value) in [
                ("Value ID", &mut self.fields.value_id), ("Value name", &mut self.fields.value_name),
                ("Description", &mut self.fields.value_description), ("Parent value ID (blank for a root)", &mut self.fields.value_parent),
                ("Color (#RRGGBB, blank for none)", &mut self.fields.value_color),
            ] {
                let label = ui.label(told(caption));
                ui.add(egui::TextEdit::singleline(value)).labelled_by(label.id);
                ui.end_row();
            }
        });
        let id = self.fields.value_id.trim();
        let existing = entry.definition.values.iter().find(|value| value.id == id);
        let color = self.fields.value_color.trim().to_ascii_uppercase();
        let color = (!color.is_empty()).then_some(color);
        crate::layout::button_strip(ui, |ui| {
            if crate::dialogs::side_button(ui, existing.is_none() && !id.is_empty(), crate::kit::cmd("Add Value").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                let mut definition = entry.definition.clone();
                let parent = self.fields.value_parent.trim();
                definition.values.push(CodeValue {
                    id: id.to_owned(), name: self.fields.value_name.trim().to_owned(),
                    description: self.fields.value_description.trim().to_owned(),
                    parent_id: (!parent.is_empty()).then(|| parent.to_owned()), color: color.clone(),
                });
                change = Some(Change::SaveType { scope: entry.scope.clone(), expected_revision: entry.revision, definition });
            }
            if crate::dialogs::side_button(ui, existing.is_some(), crate::kit::cmd("Save Value").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                let mut definition = entry.definition.clone();
                if let Some(value) = definition.values.iter_mut().find(|value| value.id == id) {
                    let parent = self.fields.value_parent.trim();
                    value.name = self.fields.value_name.trim().to_owned();
                    value.description = self.fields.value_description.trim().to_owned();
                    value.parent_id = (!parent.is_empty()).then(|| parent.to_owned());
                    value.color = color.clone();
                }
                change = Some(Change::SaveType { scope: entry.scope.clone(), expected_revision: entry.revision, definition });
            }
            for (label, direction) in [("Move Up", Direction::Up), ("Move Down", Direction::Down)] {
                if ui.add_enabled(existing.is_some(), crate::kit::cmd(label)).clicked() {
                    let mut definition = entry.definition.clone();
                    match activity_codes::move_value(&mut definition.values, id, direction) {
                        Ok(()) => change = Some(Change::SaveType { scope: entry.scope.clone(), expected_revision: entry.revision, definition }),
                        Err(message) => *error = Some(message),
                    }
                }
            }
            if crate::dialogs::side_button(ui, existing.is_some(), crate::kit::cmd("Remove Value").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                let mut definition = entry.definition.clone();
                definition.values.retain(|value| value.id != id);
                change = Some(Change::SaveType { scope: entry.scope.clone(), expected_revision: entry.revision, definition });
            }
        });
        if let Some(change) = change {
            let request = self.request(change);
            self.sent = Some(request.clone());
            *operation = Some(Operation::Preview(request));
        }
    }

    /// Review Changes: the server's exact Preview. Confirm commits that Preview; Cancel sends nothing.
    fn show_review(
        &mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, request: Request, preview: Preview,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Review Changes");
        ui.label(trs(format!("Company activity codes of namespace {}", preview.namespace)));
        egui::ScrollArea::vertical().max_height(300.).show(ui, |ui| {
            for line in &preview.lines { ui.label(told(line)); }
        });
        let (confirm, cancel) = crate::dialogs::footer(ui, "Confirm");
        if cancel {
            self.review = None;
            return (false, Some(Ok("Nothing was saved.".into())));
        }
        if !confirm {
            return (false, None);
        }
        let approval = PreviewCommit { request, preview_sha256: preview.preview_sha256 };
        let result = app.start_company_codes(self.origin.trim().into(), Operation::Save(approval), ctx).err().map(Err);
        (false, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_namespace_is_percent_encoded_for_the_query() {
        assert_eq!(encode("compat Prod/2022"), "compat%20Prod%2F2022");
        assert_eq!(encode("plain-name_1.0"), "plain-name_1.0");
    }

    #[test]
    fn an_add_type_form_builds_a_global_or_an_eps_type_and_refuses_a_bad_length() {
        let mut fields = Fields { id: " TRADE ".into(), name: "Trade".into(), max_length: "20".into(), ..Fields::default() };
        let (scope, code) = new_type(&fields).unwrap();
        assert_eq!(scope, Scope::Global);
        assert_eq!(code.id, "TRADE");
        fields.eps = true;
        fields.owner = "E1".into();
        assert_eq!(new_type(&fields).unwrap().0, Scope::Eps { owner_source_id: "E1".into() });
        fields.max_length = "many".into();
        assert!(new_type(&fields).is_err());
    }
}
