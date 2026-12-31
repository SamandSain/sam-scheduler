//! Enterprise > Project Codes, Resource Codes and Role Codes (STRUCTURE-005/006/007): one dialog per subject.
//! It opens on the standard code window (code_window.rs, screenblk: one pane, the code type drop-down and Modify..., the value
//! grid and the standard button column), shared with the workspace's dictionary window with no project open. SAM's two own
//! pages are one step away in its Display: menu: the value each project, resource or role holds, and the
//! enterprise dictionary (SAM's own, kept once per workspace; the 22.12 release's Enterprise code dialogs are the model,
//! with no or the database sign-in). A project copies an enterprise type into its own codes. The enterprise
//! dictionary is edited as a whole through its reviewed Preview and Save. Code types and sibling values move up and
//! down, and a type or value is edited in place (name, value length, secure mark) (CODES-3). In a shared project
//! every edit goes to the server's reviewed codes route (lan/structure_codes.rs) and a type is copied from the
//! server's enterprise dictionary by ID. The same dictionary tab edits local and shared dictionaries.
//! Every project edit is one reviewed codes command (`Command::EditStructureCodes`), staged in the working copy;
//! Commit saves and Undo/Redo restores it.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::{
    Command,
    lan::PreviewCommit,
    structure_codes::{self, Change, enterprise},
};
use sam_domain::{
    activity_codes::{CodeValue, Direction},
    enterprise_codes as dictionary_rules,
    structure_codes::{CodeType, Codes, Subject},
};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Types,
    Assign,
    Enterprise,
}

#[derive(Debug)]
pub struct Manager {
    subject: Subject,
    tab: Tab,
    /// The standard code window (code_window.rs): the shown code type, the selected value, the cells being typed and the
    /// definitions window.
    codes: crate::code_window::State,
    holder_filter: CodeFilter,
    holder: String,
    pick: std::collections::BTreeMap<String, String>,
    // The enterprise dictionary under edit (all subjects kept; the tab shows this dialog's subject).
    draft: Option<Vec<CodeType>>,
    base_revision: i64,
    reviewed: Option<(enterprise::Request, enterprise::Preview)>,
    ent_type_id: String,
    ent_type_name: String,
    ent_type_length: String,
    ent_secure: bool,
    ent_value_type: String,
    ent_value_id: String,
    ent_value_name: String,
    ent_value_description: String,
    ent_value_parent: String,
    discard: bool,
    remote_dictionary: Option<dictionary_rules::Saved>,
    sent: Option<enterprise::Request>,
}

pub(crate) enum Operation {
    Read,
    Preview(enterprise::Request),
    Commit(PreviewCommit<enterprise::Request>),
}

pub(crate) enum Response {
    Read(Result<dictionary_rules::Saved, sam_lan_client::RequestError>),
    Preview(Result<enterprise::Preview, sam_lan_client::RequestError>),
    Commit(Result<enterprise::Preview, sam_lan_client::RequestError>),
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
pub(crate) async fn run(client: &sam_lan_client::Client, operation: Operation) -> Response {
    match operation {
        Operation::Read => Response::Read(client.enterprise_codes().await),
        Operation::Preview(request) => Response::Preview(client.admin_post("/api/v1/admin/enterprise-codes-preview", &request).await),
        Operation::Commit(approval) => Response::Commit(client.admin_post("/api/v1/admin/enterprise-codes", &approval).await),
    }
}

impl Manager {
    pub fn new(subject: Subject) -> Self {
        Self {
            subject,
            tab: Tab::default(),
            codes: crate::code_window::State::default(),
            holder_filter: CodeFilter::default(),
            holder: String::new(),
            pick: Default::default(),
            draft: None,
            base_revision: 0,
            reviewed: None,
            ent_type_id: String::new(),
            ent_type_name: String::new(),
            ent_type_length: String::new(),
            ent_secure: false,
            ent_value_type: String::new(),
            ent_value_id: String::new(),
            ent_value_name: String::new(),
            ent_value_description: String::new(),
            ent_value_parent: String::new(),
            discard: false,
            remote_dictionary: None,
            sent: None,
        }
    }

    pub(crate) fn receive(&mut self, response: Response) -> Result<String, String> {
        match response {
            Response::Read(result) => {
                self.remote_dictionary = Some(result.map_err(|error| error.to_string())?);
                Ok("Enterprise code dictionary opened.".into())
            }
            Response::Preview(result) => {
                self.reviewed = None;
                let request = self.sent.take().ok_or("The dictionary Preview arrived without its request.")?;
                let preview = result.map_err(|error| error.to_string())?;
                if enterprise::preview_against(&preview.before, &request)? != preview {
                    return Err("The server's reply was not what SAM expected.".into());
                }
                self.reviewed = Some((request, preview));
                Ok("Review the dictionary changes, then save the dictionary.".into())
            }
            Response::Commit(result) => {
                let expected = self.reviewed.take().map(|(_, preview)| preview);
                let preview = result.map_err(|error| error.to_string())?;
                if expected.as_ref() != Some(&preview) {
                    self.remote_dictionary = None;
                    return Err("The dictionary receipt differs from the Preview. Reload the dictionary to see the saved result.".into());
                }
                self.remote_dictionary = Some(preview.after);
                self.draft = None;
                Ok("Enterprise code dictionary saved.".into())
            }
        }
    }

    /// Typed text no command has taken yet, or enterprise dictionary edits that are not saved.
    pub fn changed(&self) -> bool {
        self.draft.is_some()
            || [&self.ent_type_id, &self.ent_type_name, &self.ent_value_id, &self.ent_value_name, &self.ent_value_description]
.iter()
.any(|text| !text.trim().is_empty())
    }
    pub fn request_close(&mut self) -> bool {
        if self.changed() {
            self.discard = true;
            false
        } else {
            true
        }
    }
    fn clear_forms(&mut self) {
        for text in [
            &mut self.ent_type_id, &mut self.ent_type_name, &mut self.ent_type_length, &mut self.ent_value_id, &mut self.ent_value_name, &mut self.ent_value_description, &mut self.ent_value_parent,
        ] {
            text.clear();
        }
        self.ent_secure = false;
    }
    fn title(&self) -> &'static str {
        match self.subject {
            Subject::Project => "Project Codes",
            Subject::Resource => "Resource Codes",
            Subject::Role => "Role Codes",
            Subject::Assignment => "Assignment Codes",
        }
    }
    fn holder_noun(&self) -> &'static str {
        match self.subject {
            Subject::Project => "project",
            Subject::Resource => "resource",
            _ => "role",
        }
    }
}

/// A drop-down; `caption` is its accessible name (every control carries one).
fn choose(ui: &mut egui::Ui, caption: &str, salt: &str, label: &str, current: &mut String, options: &[(String, String)], width: f32) -> egui::Response {
    let shown = options.iter().find(|(id, _)| id == current).map_or_else(|| label.to_owned(), |(_, text)| text.clone());
    egui::ComboBox::from_id_salt(salt).selected_text(word(shown)).width(width).show_ui(ui, |ui| {
        for (id, text) in options {
            ui.selectable_value(current, id.clone(), told(text));
        }
    }).response.on_hover_text(told(caption)).accessible_name(told(caption))
}

fn form(ui: &mut egui::Ui, salt: &str, rows: Vec<(&str, &mut String)>) {
    crate::layout::form_grid(salt.to_owned()).show(ui, |ui| {
        for (label, text) in rows {
            let l = ui.label(told(label));
            ui.add(egui::TextEdit::singleline(text).cell_width(crate::kit::within(ui, 260.))).labelled_by(l.id);
            ui.end_row();
        }
    });
}

fn parse_length(text: &str) -> Result<u16, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(20);
    }
    text.parse::<u16>().ok().filter(|n| (1..=255).contains(n)).ok_or_else(|| "Maximum value length is a whole number from 1 to 255; leave it empty for 20.".to_owned())
}

fn depth_of(code: &CodeType, id: &str) -> usize {
    let mut depth = 0;
    let mut cursor = code.values.iter().find(|v| v.id == id).and_then(|v| v.parent_id.as_deref());
    while let Some(parent) = cursor {
        depth += 1;
        if depth > code.values.len() {
            break;
        }
        cursor = code.values.iter().find(|v| v.id == parent).and_then(|v| v.parent_id.as_deref());
    }
    depth
}

/// Values parents first, children under them, siblings in their stored order (the order Up and Down change).
fn tree_order(t: &CodeType) -> Vec<&CodeValue> {
    fn walk<'a>(t: &'a CodeType, parent: Option<&str>, out: &mut Vec<&'a CodeValue>) {
        for v in t.values.iter().filter(|v| v.parent_id.as_deref() == parent) {
            if out.iter().any(|o| o.id == v.id) {
                continue;
            }
            out.push(v);
            walk(t, Some(v.id.as_str()), out);
        }
    }
    let mut out = Vec::new();
    walk(t, None, &mut out);
    out
}

fn value_options(t: &CodeType) -> Vec<(String, String)> {
    t.values.iter().map(|v| (v.id.clone(), format!("{} | {}", v.id, v.name))).collect()
}

#[derive(Debug, Default)]
pub(crate) struct CodeFilter {
    code: String,
    value: String,
    group: bool,
}

pub(crate) struct CodeView {
    value: String,
    pub(crate) group: bool,
    entries: std::collections::BTreeMap<String, (String, usize, String)>,
}

impl CodeView {
    pub(crate) fn includes(&self, id: &str) -> bool {
        self.value.is_empty() || self.entries.get(id).is_some_and(|(value, _, _)| *value == self.value)
    }

    pub(crate) fn group_of(&self, id: &str) -> (usize, &str) {
        self.entries.get(id).map_or((usize::MAX, "Unassigned"), |(_, rank, name)| (*rank, name.as_str()))
    }
}

impl CodeFilter {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, doc: &sam_domain::workspace::ProjectDocument, subject: Subject) -> Option<CodeView> {
        let codes = Codes::read(doc).ok()?;
        let mut types = codes.types.iter().filter(|row| row.subject == subject).peekable();
        types.peek()?;
        if codes.code_type(subject, &self.code).is_none() {
            self.code.clear();
            self.value.clear();
        }
        let previous = self.code.clone();
        let options = std::iter::once((String::new(), "(none)".into()))
.chain(types.map(|row| (row.id.clone(), row.name.clone()))).collect::<Vec<_>>();
        crate::kit::row(ui, |ui| {
            ui.label(tr("Code"));
            choose(ui, "Code", "directory-code", "(none)", &mut self.code, &options, 150.);
        });
        let code = codes.code_type(subject, &self.code)?;
        if previous != self.code || !code.values.iter().any(|row| row.id == self.value) {
            self.value.clear();
        }
        let options = std::iter::once((String::new(), "(all values)".into())).chain(value_options(code)).collect::<Vec<_>>();
        crate::kit::row(ui, |ui| {
            ui.label(tr("Filter value"));
            choose(ui, "Filter value", "directory-value", "(all values)", &mut self.value, &options, 150.);
            ui.checkbox(&mut self.group, tr("Group by value"));
        });
        let lookup: std::collections::BTreeMap<_, _> = tree_order(code).into_iter().enumerate()
.map(|(rank, row)| (row.id.as_str(), (rank, row.name.as_str()))).collect();
        let entries = codes.assignments.iter().filter(|a| a.subject == subject && a.code_id == code.id)
.filter_map(|a| {
                let (rank, name) = lookup.get(a.value_id.as_str())?;
                Some((a.subject_id.clone(), (a.value_id.clone(), *rank, (*name).to_owned())))
            }).collect();
        Some(CodeView { value: self.value.clone(), group: self.group, entries })
    }
}

fn parent_options(t: Option<&CodeType>) -> Vec<(String, String)> {
    t.map(|t| std::iter::once((String::new(), "(top value)".to_owned())).chain(value_options(t)).collect()).unwrap_or_default()
}

/// What an edit of the enterprise draft asks for, applied after the controls are drawn.
enum Draft {
    AddType(CodeType),
    AddValue { code_id: String, value: CodeValue },
    RemoveValue { code_id: String, id: String },
    RemoveType(String),
    MoveType { id: String, direction: Direction },
    MoveValue { code_id: String, id: String, direction: Direction },
    Withdraw(String),
    SetDefault { code_id: String, value_id: Option<String> },
    Reset,
}

fn apply_draft(types: &mut Vec<CodeType>, subject: Subject, edit: Draft) -> Result<(), String> {
    match edit {
        Draft::AddType(row) => {
            if types.iter().any(|t| t.subject == subject && t.id == row.id) {
                return Err(format!("The enterprise dictionary already has a {} code type {}", subject.label(), row.id));
            }
            types.push(row);
        }
        Draft::AddValue { code_id, value } => {
            let t = types.iter_mut().find(|t| t.subject == subject && t.id == code_id).ok_or("Select an enterprise code type")?;
            if t.values.iter().any(|v| v.id == value.id) {
                return Err(format!("Code type {code_id} already has a value {}", value.id));
            }
            t.values.push(value);
        }
        Draft::RemoveValue { code_id, id } => {
            let t = types.iter_mut().find(|t| t.subject == subject && t.id == code_id).ok_or("Select an enterprise code type")?;
            if t.values.iter().any(|v| v.parent_id.as_deref() == Some(id.as_str())) {
                return Err(format!("Remove the child values of {id} first"));
            }
            t.values.retain(|v| v.id != id);
        }
        Draft::RemoveType(id) => {
            let t = types.iter().find(|t| t.subject == subject && t.id == id).ok_or("Select an enterprise code type")?;
            if !t.values.is_empty() {
                return Err(format!("Remove the values of {id} first"));
            }
            types.retain(|t| !(t.subject == subject && t.id == id));
        }
        Draft::MoveType { id, direction } => sam_domain::structure_codes::move_type(types, subject, &id, direction)?,
        Draft::MoveValue { code_id, id, direction } => {
            let t = types.iter_mut().find(|t| t.subject == subject && t.id == code_id).ok_or("Select an enterprise code type")?;
            sam_domain::structure_codes::move_value(t, &id, direction)?;
        }
        Draft::Withdraw(id) => types.retain(|t| !(t.subject == subject && t.id == id)),
        Draft::SetDefault { code_id, value_id } => {
            let row = types.iter_mut().find(|row| row.subject == subject && row.id == code_id).ok_or("Select an enterprise code type")?;
            row.default_value_id = value_id;
        }
        Draft::Reset => unreachable!("Reset is handled by the caller"),
    }
    Ok(())
}

impl App {
    pub(crate) fn enterprise_codes_draft_changed(&self) -> bool {
        matches!(&self.dialog, Some(crate::dialogs::Dialog::EnterpriseCodes { manager }) if manager.changed())
    }
    pub fn enterprise_codes_body(&mut self, ui: &mut egui::Ui, m: &mut Manager) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, m.title());
        let Some(s) = &self.session else { return (true, None) };
        let doc = s.document().clone();
        let codes = match Codes::read(&doc) {
            Ok(codes) => codes,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
            }
        };
        let subject = m.subject;
        let noun = m.holder_noun();
        if self.lan.busy() {
            ui.label(tr("Contacting the SAM server…"));
            return (false, None);
        }
        let shared = self.lan.active();
        let local_dictionary = (!shared).then(|| self.store.as_ref().map(|store| store.enterprise_codes())).flatten();
        let saved = match local_dictionary {
            Some(Ok(saved)) => saved,
            Some(Err(e)) => {
                ui.colored_label(CRITICAL, told(e));
                return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
            }
            None => m.remote_dictionary.clone().unwrap_or_default(),
        };
        let types: Vec<CodeType> = codes.types.iter().filter(|t| t.subject == subject).cloned().collect();
        let mut changes: Vec<Change> = vec![];
        let mut draft_edit: Option<Draft> = None;
        let mut review = false;
        let mut save = false;
        let mut copy_error: Option<String> = None;
        let mut close = false;
        // The standard code window is one pane: the tab strip shows only on SAM's own Assign and Enterprise dictionary
        // pages, which the code pane reaches with two buttons under its grid.
        if m.tab != Tab::Types {
            crate::kit::row(ui, |ui| {
                for (tab, label) in [(Tab::Types, "Code types and values"), (Tab::Assign, "Assign"), (Tab::Enterprise, "Enterprise dictionary")] {
                    if crate::theme::tab(ui, m.tab == tab, label).clicked() { m.tab = tab; }
                }
            });
            crate::kit::rule(ui);
        }
        match m.tab {
            Tab::Types => {
                // The standard code window: the code type drop-down and Modify..., the
                // value grid under "Display: <code type>", and Close, Add, Delete, Cut, Copy, Paste, the four arrows and
                // Help; Modify... opens "<Subject> Code Definitions". lists every enterprise code: the workspace's
                // enterprise code types this project does not hold yet are listed after its own, and the first edit of
                // one copies it into the project (a project keeps its own copy of what it uses). SAM's Assign and
                // Enterprise dictionary pages and the default value are in the Display: menu.
                const EXTRAS: [&str; 4] = ["Assign Codes...", "Enterprise Dictionary...", "Set as Default Value", "Clear Default Value"];
                let ent_only: Vec<CodeType> = saved
.types
.iter()
.filter(|t| t.subject == subject && !types.iter().any(|own| own.id.eq_ignore_ascii_case(&t.id)))
.cloned()
.collect();
                let mut listed = types.clone();
                listed.extend(ent_only.iter().cloned());
                let shown = crate::code_window::show(ui, &mut m.codes, subject, &listed, &EXTRAS, "dlg-dictionaries");
                if shown.close {
                    close = m.request_close();
                }
                if let Some(e) = shown.error {
                    copy_error = Some(e);
                }
                match shown.extra {
                    Some(0) => m.tab = Tab::Assign,
                    Some(1) => m.tab = Tab::Enterprise,
                    Some(pick @ (2 | 3)) => match types.iter().find(|t| t.id == m.codes.type_id) {
                        Some(t) => {
                            let value_id = if pick == 2 { m.codes.value.clone() } else { None };
                            if pick == 3 || value_id.is_some() {
                                changes.push(Change::SetCodeDefault { subject, code_id: t.id.clone(), value_id });
                            }
                        }
                        None => copy_error = Some(format!("Choose one of this project's {noun} codes first.")),
                    },
                    _ => {}
                }
                use crate::code_window::Edit;
                let code_of = |edit: &Edit| -> String {
                    match edit {
                        Edit::SaveValue { code_id, .. } | Edit::RemoveValue { code_id, .. } | Edit::MoveValue { code_id, .. } | Edit::SetParent { code_id, .. } => code_id.clone(),
                        Edit::SaveType { id, .. } | Edit::RemoveType { id } | Edit::MoveType { id, .. } => id.clone(),
                    }
                };
                let is_enterprise = |id: &str| ent_only.iter().any(|t| t.id == id);
                // Deleting an enterprise code the project does not hold is the dictionary's business, not the project's.
                let refused: std::collections::BTreeSet<String> = shown
.edits
.iter()
.filter_map(|e| match e {
                        Edit::RemoveType { id } if is_enterprise(id) => Some(id.clone()),
                        _ => None,
                    })
.collect();
                if let Some(id) = refused.first() {
                    copy_error = Some(format!("{id} is the workspace's enterprise {noun} code; delete it in Display: Enterprise Dictionary..."));
                }
                let mut copied = std::collections::BTreeSet::new();
                for edit in shown.edits {
                    let code_id = code_of(&edit);
                    if refused.contains(&code_id) {
                        continue;
                    }
                    let new_type = matches!(edit, Edit::SaveType { replace: false, .. });
                    if !new_type && is_enterprise(&code_id) && copied.insert(code_id.clone()) {
                        if shared {
                            changes.push(Change::UseEnterpriseCodeType { subject, id: code_id.clone(), expected_dictionary_revision: Some(saved.revision) });
                        } else {
                            match structure_codes::enterprise_copy_changes(&doc, &saved, subject, &code_id) {
                                Ok(copy) => changes.extend(copy),
                                Err(e) => {
                                    copy_error = Some(e);
                                    continue;
                                }
                            }
                        }
                    }
                    match edit {
                        Edit::SaveValue { code_id, value, replace } => changes.push(Change::SaveCodeValue { subject, code_id, value, replace }),
                        Edit::RemoveValue { code_id, id } => {
                            // The standard behaviour deletes a value with its assignments.
                            for a in codes.assignments.iter().filter(|a| a.subject == subject && a.code_id == code_id && a.value_id == id) {
                                changes.push(Change::ClearCode { subject, subject_id: a.subject_id.clone(), code_id: code_id.clone() });
                            }
                            if listed.iter().any(|t| t.id == code_id && t.default_value_id.as_deref() == Some(id.as_str())) {
                                changes.push(Change::SetCodeDefault { subject, code_id: code_id.clone(), value_id: None });
                            }
                            changes.push(Change::RemoveCodeValue { subject, code_id, id });
                        }
                        Edit::MoveValue { code_id, id, direction } => changes.push(Change::MoveCodeValue { subject, code_id, id, direction }),
                        Edit::SetParent { code_id, id, parent_id } => changes.push(Change::SetCodeValueParent { subject, code_id, id, parent_id }),
                        Edit::SaveType { id, name, max_length, secure, replace } => {
                            changes.push(Change::SaveCodeType { subject, id, name, max_length, replace, secure: Some(secure) });
                        }
                        Edit::RemoveType { id } => changes.push(Change::RemoveCodeType { subject, id }),
                        Edit::MoveType { id, direction } => changes.push(Change::MoveCodeType { subject, id, direction }),
                    }
                }
            }
            Tab::Assign => {
                let mut holders: Vec<(String, String)> = match subject {
                    Subject::Project => vec![(doc.input.project.id.clone(), format!("{} (this project)", doc.input.project.id))],
                    Subject::Resource => doc.resource_directory.iter().map(|r| (r.id.clone(), format!("{} | {}", r.id, r.name))).collect(),
                    _ => sam_domain::structure_codes::role_ids(&doc)
.into_iter()
.map(|id| {
                            let name = doc.resource_details.iter().find(|r| r.get("id").and_then(Value::as_str) == Some(id)).and_then(|r| r.get("name")).and_then(Value::as_str).unwrap_or("");
                            (id.to_owned(), format!("{id} | {name}"))
                        })
.collect(),
                };
                if let Some(view) = m.holder_filter.show(ui, &doc, subject) {
                    holders.retain(|(id, _)| view.includes(id));
                    if view.group {
                        holders.sort_by_key(|(id, _)| view.group_of(id).0);
                        for (id, label) in &mut holders {
                            let (_, group) = view.group_of(id);
                            *label = format!("{group} · {label}");
                        }
                    }
                }
                if m.holder.is_empty() && subject == Subject::Project {
                    m.holder = doc.input.project.id.clone();
                }
                if holders.is_empty() {
                    ui.label(trs(format!("This project has no {noun}s. Add them in Enterprise > {} first.", if subject == Subject::Resource { "Resources" } else { "Roles" })));
                }
                crate::kit::row(ui, |ui| {
                    ui.label(noun.to_owned());
                    choose(ui, &noun.to_owned(), "ec-holder", &format!("Select a {noun}"), &mut m.holder, &holders, 320.);
                });
                if holders.iter().any(|(id, _)| id == &m.holder) {
                    if types.is_empty() {
                        ui.label(trs(format!("Add a {noun} code type first.")));
                    }
                    let has_default = types.iter().any(|t| t.default_value_id.is_some() && !codes.assignments.iter().any(|a| a.subject == subject && a.subject_id == m.holder && a.code_id == t.id));
                    if ui.add_enabled(has_default, crate::kit::cmd("Apply unassigned defaults")).clicked() {
                        changes.push(Change::ApplyCodeDefaults { subject, subject_id: m.holder.clone() });
                    }
                    for t in &types {
                        let held = codes.assignments.iter().find(|a| a.subject == subject && a.subject_id == m.holder && a.code_id == t.id).map(|a| a.value_id.clone());
                        let pick = m.pick.entry(format!("{}/{}", m.holder, t.id)).or_default();
                        if pick.is_empty() {
                            if let Some(held) = &held {
                                pick.clone_from(held);
                            }
                        }
                        crate::kit::row(ui, |ui| {
                            ui.label(format!("{} | {}", t.id, t.name));
                            choose(ui, &format!("Value for {}", t.name), &format!("ec-pick-{}", t.id), "Select a value", pick, &value_options(t), 240.);
                            let ready = !pick.is_empty() && held.as_deref() != Some(pick.as_str());
                            if ui.add_enabled(ready, egui::Button::new(if held.is_some() { tr("Replace") } else { tr("Assign") })).clicked() {
                                changes.push(Change::AssignCode { subject, subject_id: m.holder.clone(), code_id: t.id.clone(), value_id: pick.clone(), replace: held.is_some() });
                            }
                            if ui.add_enabled(held.is_some(), crate::kit::cmd("Clear")).clicked() {
                                changes.push(Change::ClearCode { subject, subject_id: m.holder.clone(), code_id: t.id.clone() });
                                pick.clear();
                            }
                        });
                    }
                }
            }
            Tab::Enterprise if shared && m.remote_dictionary.is_none() => {
                if ui.add(crate::kit::cmd("Open shared dictionary")).clicked() {
                    return (false, self.start_enterprise_codes(Operation::Read, ui.ctx()).err().map(Err));
                }
            }
            Tab::Enterprise => {
                if shared {
                    ui.label(tr("Server administrators can publish and withdraw code types."));
                    if ui.add_enabled(m.draft.is_none(), crate::kit::cmd("Reload shared dictionary")).clicked() {
                        return (false, self.start_enterprise_codes(Operation::Read, ui.ctx()).err().map(Err));
                    }
                } else if self.store.is_none() {
                    ui.label(tr("The enterprise dictionary needs an open workspace."));
                }
                let shown: &[CodeType] = m.draft.as_deref().unwrap_or(&saved.types);
                let rows: Vec<CodeType> = shown.iter().filter(|t| t.subject == subject).cloned().collect();
                egui::ScrollArea::vertical().max_height(230.).show(ui, |ui| {
                    if rows.is_empty() {
                        ui.label(trs(format!("No enterprise {noun} code types yet.")));
                    }
                    for t in &rows {
                        let own = codes.code_type(subject, &t.id);
                        let state = match own {
                            None => "not used by this project",
                            Some(own) if own == t => "same as this project's",
                            Some(_) => "differs from this project's",
                        };
                        ui.collapsing(trs(format!("{} | {} (value length {}{}) - {state}", t.id, t.name, t.max_length, if t.secure { ", secure" } else { "" })), |ui| {
                            for v in tree_order(t) {
                                crate::kit::row(ui, |ui| {
                                    ui.add_space(14. * depth_of(t, &v.id) as f32);
                                    if ui.small_button(tr("Up")).clicked() {
                                        draft_edit = Some(Draft::MoveValue { code_id: t.id.clone(), id: v.id.clone(), direction: Direction::Up });
                                    }
                                    if ui.small_button(tr("Down")).clicked() {
                                        draft_edit = Some(Draft::MoveValue { code_id: t.id.clone(), id: v.id.clone(), direction: Direction::Down });
                                    }
                                    ui.label(format!("{} | {}", v.id, v.name));
                                    if t.default_value_id.as_ref() == Some(&v.id) {
                                        if ui.small_button(tr("Clear default")).clicked() {
                                            draft_edit = Some(Draft::SetDefault { code_id: t.id.clone(), value_id: None });
                                        }
                                    } else if ui.small_button(tr("Set default")).clicked() {
                                        draft_edit = Some(Draft::SetDefault { code_id: t.id.clone(), value_id: Some(v.id.clone()) });
                                    }
                                    if ui.small_button(tr("Remove value")).clicked() {
                                        draft_edit = Some(Draft::RemoveValue { code_id: t.id.clone(), id: v.id.clone() });
                                    }
                                });
                            }
                            crate::kit::row(ui, |ui| {
                                if m.draft.is_none() && ui.button(if own.is_some() { tr("Replace this project's type with it") } else { tr("Copy to this project") }).clicked() {
                                    if shared {
                                        changes.push(Change::UseEnterpriseCodeType { subject, id: t.id.clone(), expected_dictionary_revision: Some(saved.revision) });
                                    } else {
                                        match structure_codes::enterprise_copy_changes(&doc, &saved, subject, &t.id) {
                                            Ok(copy) => changes.extend(copy),
                                            Err(e) => copy_error = Some(e),
                                        }
                                    }
                                }
                                if t.values.is_empty() && ui.add(crate::kit::cmd("Remove code type")).clicked() {
                                    draft_edit = Some(Draft::RemoveType(t.id.clone()));
                                }
                                if !t.values.is_empty() && ui.add(crate::kit::cmd("Withdraw from dictionary")).clicked() {
                                    draft_edit = Some(Draft::Withdraw(t.id.clone()));
                                }
                                if ui.add(crate::kit::cmd("Move type up")).clicked() {
                                    draft_edit = Some(Draft::MoveType { id: t.id.clone(), direction: Direction::Up });
                                }
                                if ui.add(crate::kit::cmd("Move type down")).clicked() {
                                    draft_edit = Some(Draft::MoveType { id: t.id.clone(), direction: Direction::Down });
                                }
                            });
                        });
                    }
                });
                for t in &types {
                    if !shown.iter().any(|row| row.subject == subject && row.id == t.id)
                        && ui.button(trs(format!("Publish {} to dictionary", t.id))).clicked()
                    {
                        draft_edit = Some(Draft::AddType((*t).clone()));
                    }
                }
                crate::kit::rule(ui);
                crate::theme::strong(ui, tr("New enterprise code type"));
                form(ui, "ec-ent-type", vec![("ID", &mut m.ent_type_id), ("Name", &mut m.ent_type_name), ("Maximum value length", &mut m.ent_type_length)]);
                ui.checkbox(&mut m.ent_secure, tr("Secure (changing its values needs the secure codes access item)"));
                if ui.add_enabled(!m.ent_type_id.trim().is_empty() && !m.ent_type_name.trim().is_empty(), crate::kit::cmd("Add enterprise code type")).clicked() {
                    match parse_length(&m.ent_type_length) {
                        Ok(max_length) => {
                            draft_edit = Some(Draft::AddType(CodeType { subject, id: m.ent_type_id.trim().into(), name: m.ent_type_name.trim().into(), max_length, values: vec![], secure: m.ent_secure, default_value_id: None }));
                        }
                        Err(e) => return (false, Some(Err(e))),
                    }
                }
                let ent_options: Vec<(String, String)> = rows.iter().map(|t| (t.id.clone(), format!("{} | {}", t.id, t.name))).collect();
                crate::theme::strong(ui, tr("New enterprise code value"));
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Code type"));
                    choose(ui, "Code type", "ec-ent-value-type", "Select a code type", &mut m.ent_value_type, &ent_options, 260.);
                });
                form(ui, "ec-ent-value", vec![("ID", &mut m.ent_value_id), ("Value", &mut m.ent_value_name), ("Description", &mut m.ent_value_description)]);
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Parent value"));
                    choose(ui, "Parent value", "ec-ent-value-parent", "(top value)", &mut m.ent_value_parent, &parent_options(rows.iter().find(|t| t.id == m.ent_value_type)), 260.);
                });
                if ui.add_enabled(!m.ent_value_type.is_empty() && !m.ent_value_id.trim().is_empty() && !m.ent_value_name.trim().is_empty(), crate::kit::cmd("Add enterprise code value")).clicked() {
                    draft_edit = Some(Draft::AddValue {
                        code_id: m.ent_value_type.clone(),
                        value: CodeValue {
                            id: m.ent_value_id.trim().into(),
                            name: m.ent_value_name.trim().into(),
                            description: m.ent_value_description.trim().into(),
                            parent_id: (!m.ent_value_parent.is_empty()).then(|| m.ent_value_parent.clone()),
                            color: None,
                        },
                    });
                }
                if m.draft.is_some() {
                    crate::kit::rule(ui);
                    crate::kit::row(ui, |ui| {
                        review = ui.add(crate::kit::cmd("Review dictionary changes")).clicked();
                        if ui.add_enabled(m.reviewed.is_some(), crate::kit::cmd("Save dictionary")).clicked() {
                            save = true;
                        }
                        if ui.add(crate::kit::cmd("Discard dictionary edits")).clicked() {
                            draft_edit = Some(Draft::Reset);
                        }
                    });
                    if let Some((_, preview)) = &m.reviewed {
                        for line in &preview.lines {
                            ui.label(told(line));
                        }
                    }
                }
            }
        }
        if m.discard {
            crate::kit::rule(ui);
            ui.colored_label(COPPER_TEXT, tr("Discard the unsaved entry and dictionary edits?"));
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Discard entry")).clicked() {
                    m.clear_forms();
                    m.draft = None;
                    m.reviewed = None;
                    m.discard = false;
                    close = true;
                }
                if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                    m.discard = false;
                }
            });
        } else if m.tab != Tab::Types {
            // SAM's Assign and Enterprise dictionary pages: back to the standard code window, or Close.
            crate::kit::rule(ui);
            crate::kit::row(ui, |ui| {
                if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Back"), crate::kit::cmd("Back")).clicked() {
                    m.tab = Tab::Types;
                }
                if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
                    close = m.request_close();
                }
            });
        }
        // Enterprise dictionary edits and review, applied once the controls are drawn.
        if let Some(edit) = draft_edit {
            m.reviewed = None;
            match edit {
                Draft::Reset => m.draft = None,
                edit => {
                    let mut types = m.draft.clone().unwrap_or_else(|| saved.types.clone());
                    if m.draft.is_none() {
                        m.base_revision = saved.revision;
                    }
                    match apply_draft(&mut types, subject, edit) {
                        Ok(()) => {
                            m.draft = Some(types);
                            m.ent_type_id.clear();
                            m.ent_type_name.clear();
                            m.ent_type_length.clear();
                            m.ent_value_id.clear();
                            m.ent_value_name.clear();
                            m.ent_value_description.clear();
                        }
                        Err(e) => return (close, Some(Err(e))),
                    }
                }
            }
        }
        if review {
            let Some(types) = m.draft.clone() else { return (close, None) };
            let request = enterprise::Request { change: dictionary_rules::Change { expected_revision: m.base_revision, types } };
            if shared {
                let result = self.start_enterprise_codes(Operation::Preview(request.clone()), ui.ctx());
                if result.is_ok() {
                    m.sent = Some(request);
                }
                return (close, result.err().map(Err));
            }
            return match enterprise::preview_against(&saved, &request) {
                Ok(preview) => {
                    let count = preview.lines.len();
                    m.reviewed = Some((request, preview));
                    (close, Some(Ok(format!("Dictionary change reviewed: {count} difference(s). Save dictionary to keep it."))))
                }
                Err(e) => {
                    m.reviewed = None;
                    (close, Some(Err(e)))
                }
            };
        }
        if save {
            if shared {
                let Some((request, preview)) = &m.reviewed else { return (close, None) };
                let approval = PreviewCommit { request: request.clone(), preview_sha256: preview.preview_sha256.clone() };
                return (close, self.start_enterprise_codes(Operation::Commit(approval), ui.ctx()).err().map(Err));
            }
            let Some((request, preview)) = m.reviewed.take() else { return (close, None) };
            let Some(store) = self.store.as_mut() else { return (close, Some(Err("No workspace is open".into()))) };
            return match enterprise::commit(store, PreviewCommit { request, preview_sha256: preview.preview_sha256 }) {
                Ok(done) => {
                    m.draft = None;
                    (close, Some(Ok(format!("Enterprise code dictionary saved (revision {}).", done.revision))))
                }
                Err(e) => (close, Some(Err(e))),
            };
        }
        if let Some(e) = copy_error {
            return (close, Some(Err(e)));
        }
        if changes.is_empty() {
            return (close, None);
        }
        let result = self.apply(Command::EditStructureCodes { changes }).map(|()| {
            if shared {
                format!("{} change sent to the server; Review Changes opens next.", m.title())
            } else {
                format!("{} change ready for review.", m.title())
            }
        });
        (close, Some(result))
    }
}
