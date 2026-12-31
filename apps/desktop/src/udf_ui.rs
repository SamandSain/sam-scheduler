//! User-defined fields of every subject area other than Activities in Enterprise > User Defined
//! Fields (UDF-2, UDF-3, STRUCTURE-009). The Subject Area selector of the one manager dialog lives in
//! activity_udf_ui.rs; this file holds the other areas: the field directory, exact value
//! entry for every data type, and the typed drafts. Edits stage as one `EditSubjectUdfs`
//! command in the project's working copy (Commit saves, Undo/Redo restores), the same way
//! activity fields do; the reviewed Preview/Commit routes stay with the shared server and CLI.
use crate::lang::{told, tr, trs, word};
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::{Command, Session, subject_udf::Change};
use sam_domain::subject_udf::{DataType, Fields, Subject};
use sam_domain::workspace::ProjectDocument;

pub const SCOPE: &str = "User fields for projects, WBS, resources, resource assignments, activity steps, step templates, issues, project risks, activity expenses, work products and documents. Types: Text, Indicator, Integer, Number, Cost, Start date and Finish date. Values are kept exactly as typed. At most 64 fields per area and 1000 values per project. Formulas and indicator conditions are not available. Enterprise fields come from the workspace list; the project keeps its own copy of each field it uses.";
const SAVE: &str = "Changes are made in this project. Commit saves; Undo and Redo restore. Removing a field needs every value of it cleared first.";
pub const ALL_TYPES: [DataType; 7] = [
    DataType::Text,
    DataType::Indicator,
    DataType::Integer,
    DataType::Number,
    DataType::Cost,
    DataType::StartDate,
    DataType::FinishDate,
];

/// The subject area chosen in the manager: Activities, or one of the standard other subject areas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    #[default]
    Activities,
    Subject(Subject),
}
impl Area {
    /// The 25.12 release's subject areas in its order, then SAM's
    /// Activity Step Templates, which the 25.12 release does not list.
    pub fn all() -> Vec<Area> {
        std::iter::once(Area::Activities)
.chain(
                [
                    Subject::Assignment,
                    Subject::Step,
                    Subject::Issue,
                    Subject::Expense,
                    Subject::Project,
                    Subject::Resource,
                    Subject::Risk,
                    Subject::Wbs,
                    Subject::WorkProduct,
                    Subject::StepTemplate,
                ]
.into_iter()
.map(Area::Subject),
)
.collect()
    }
    pub fn subject(self) -> Option<Subject> {
        match self {
            Area::Activities => None,
            Area::Subject(subject) => Some(subject),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Area::Activities => "Activities",
            // The standard names where they differ from SAM's (Activity Resource Assignments, Risks, Project Expenses).
            Area::Subject(Subject::Assignment) => "Activity Resource Assignments",
            Area::Subject(Subject::Risk) => "Risks",
            Area::Subject(Subject::Expense) => "Project Expenses",
            Area::Subject(subject) => subject.area(),
        }
    }
}

pub fn type_name(t: DataType) -> &'static str {
    match t {
        DataType::Text => "Text",
        DataType::Indicator => "Indicator",
        DataType::Integer => "Integer",
        DataType::Number => "Number",
        DataType::Cost => "Cost",
        DataType::StartDate => "Start date",
        DataType::FinishDate => "Finish date",
    }
}
/// Hint under the value box: the one accepted spelling of each type.
pub fn value_hint(t: DataType) -> &'static str {
    match t {
        DataType::Text => "Spaces are kept. Empty text counts as a value; Clear removes it. At most 255 characters.",
        DataType::Indicator => "Choose red, yellow, green or blue.",
        DataType::Integer => "A whole number without spaces, a leading + or extra zeros. Local range: -9223372036854775808 to 9223372036854775807.",
        DataType::Number => "Two decimal places, e.g. 0.00 or -0.01. No leading zeros, negative zero, spaces or +. No rounding.",
        DataType::Cost => "An amount with exactly two decimal places, e.g. 12.50. No currency symbol, thousands separator or rounding.",
        DataType::StartDate | DataType::FinishDate => "A date and time written YYYY-MM-DD HH:MM, e.g. 2028-02-29 17:00 (years 0001 to 9999).",
    }
}

#[derive(Debug)]
enum Kind {
    Definition { id: Option<String>, remove: bool },
    Value { subject_id: String, field: String, original: Option<String>, clear: bool },
}

#[derive(Debug)]
pub struct Draft {
    state: serde_json::Value,
    revision: i64,
    subject: Subject,
    kind: Kind,
    pub id: String,
    /// The field title for a definition; the value for a value.
    pub text: String,
    pub data_type: DataType,
    initial: (String, String),
    initial_type: DataType,
    default_value: Option<String>,
    initial_default: Option<String>,
    /// A workspace field the project does not hold yet: saving the value first gives the project its own copy.
    copy: Option<sam_domain::subject_udf::Definition>,
    label: String,
    pub discard: bool,
}

/// What this project's field records say, or why they cannot be edited here.
fn readable(doc: &ProjectDocument) -> Result<Fields, String> {
    if doc.source_xer.is_some() || doc.original_source_xer.is_some() {
        return Err("Project, WBS and resource fields are unavailable on imported source file".into());
    }
    Fields::read(doc)
}

/// The subjects of one area as (id, display name), from the domain's one list.
pub fn subjects(doc: &ProjectDocument, subject: Subject) -> Vec<(String, String)> {
    sam_domain::subject_udf::subjects(doc, subject)
}

impl Draft {
    pub fn definition(s: &Session, subject: Subject, id: Option<&str>, remove: bool) -> Result<Self, String> {
        let fields = readable(s.document())?;
        let row = id
.map(|id| fields.definition(subject, id).ok_or("Unknown Field ID"))
.transpose()?;
        if remove && row.is_none() {
            return Err("Select a field to remove".into());
        }
        let initial = (row.map_or_else(String::new, |d| d.id.clone()), row.map_or_else(String::new, |d| d.name.clone()));
        let data_type = row.map_or(DataType::Text, |d| d.data_type);
        let default_value = row.and_then(|d| d.default_value.clone());
        Ok(Self {
            state: serde_json::to_value(s.state()).map_err(|e| e.to_string())?,
            revision: s.revision(),
            subject,
            kind: Kind::Definition { id: id.map(str::to_owned), remove },
            id: initial.0.clone(),
            text: initial.1.clone(),
            data_type,
            initial_type: data_type,
            initial_default: default_value.clone(),
            copy: None,
            default_value,
            initial,
            label: String::new(),
            discard: false,
        })
    }
    pub fn value(s: &Session, subject: Subject, subject_id: &str, field: &str, clear: bool) -> Result<Self, String> {
        Self::value_using(s, subject, subject_id, field, clear, &[])
    }
    /// `value` for a field that may be a workspace (enterprise) field the project does not hold: the draft then carries
    /// the copy its command makes first (the project keeps its own copy, so exchange does not change).
    pub fn value_using(
        s: &Session,
        subject: Subject,
        subject_id: &str,
        field: &str,
        clear: bool,
        workspace: &[sam_domain::subject_udf::Definition],
) -> Result<Self, String> {
        let doc = s.document();
        let fields = readable(doc)?;
        let copy = match fields.definition(subject, field) {
            Some(_) => None,
            None => workspace.iter().find(|d| d.subject == subject && d.id == field).cloned(),
        };
        if copy.is_some() && clear {
            return Err("No value to clear".into());
        }
        let definition = fields.definition(subject, field).or(copy.as_ref()).ok_or("Unknown Field ID")?;
        if !sam_domain::subject_udf::subject_exists(doc, subject, subject_id) {
            return Err(sam_domain::subject_udf::unknown_subject(doc, subject, subject_id));
        }
        let original = fields
.values
.iter()
.find(|v| v.subject == subject && v.subject_id == subject_id && v.field_id == field)
.map(|v| v.value.clone());
        if clear && original.is_none() {
            return Err("No value to clear".into());
        }
        let text = original.clone().unwrap_or_default();
        Ok(Self {
            state: serde_json::to_value(s.state()).map_err(|e| e.to_string())?,
            revision: s.revision(),
            subject,
            kind: Kind::Value { subject_id: subject_id.into(), field: field.into(), original, clear },
            id: field.into(),
            initial: (field.into(), text.clone()),
            text,
            data_type: definition.data_type,
            initial_type: definition.data_type,
            default_value: None,
            initial_default: None,
            copy: copy.clone(),
            label: definition.name.clone(),
            discard: false,
        })
    }
    pub fn changed(&self) -> bool {
        match self.kind {
            Kind::Definition { remove: true, .. } | Kind::Value { clear: true, .. } => false,
            _ => self.id != self.initial.0 || self.text != self.initial.1 || self.data_type != self.initial_type || self.default_value != self.initial_default,
        }
    }
    pub fn request_close(&mut self) -> bool {
        if self.changed() {
            self.discard = true;
            false
        } else {
            true
        }
    }
    /// The one staged command this draft makes, after the same stale-state check the activity
    /// drafts use. Value spelling and every other rule are the shared command's.
    pub fn command(&self, s: &Session) -> Result<Command, String> {
        readable(s.document())?;
        if self.revision != s.revision() || self.state != serde_json::to_value(s.state()).map_err(|e| e.to_string())? {
            return Err("The project changed since this field opened. Cancel and open it again.".into());
        }
        let change = match &self.kind {
            Kind::Definition { id, remove } => {
                if id.as_ref().is_some_and(|id| id != &self.id) {
                    return Err("Existing Field IDs stay fixed".into());
                }
                if id.is_some() && self.data_type != self.initial_type {
                    return Err("Existing Field types stay fixed".into());
                }
                if *remove {
                    Change::RemoveField { subject: self.subject, id: self.id.clone() }
                } else {
                    Change::SaveField {
                        subject: self.subject,
                        id: self.id.clone(),
                        name: self.text.clone(),
                        data_type: self.data_type,
                        replace: id.is_some(),
                    }
                }
            }
            Kind::Value { subject_id, field, original, clear } => {
                if &self.id != field {
                    return Err("Existing subject and field references stay fixed".into());
                }
                if self.data_type != self.initial_type {
                    return Err("Existing Field types stay fixed".into());
                }
                if *clear {
                    Change::ClearValue { subject: self.subject, subject_id: subject_id.clone(), field_id: field.clone() }
                } else {
                    if self.data_type == DataType::Indicator && self.text.is_empty() {
                        return Err("Select an Indicator color explicitly".into());
                    }
                    Change::SetValue {
                        subject: self.subject,
                        subject_id: subject_id.clone(),
                        field_id: field.clone(),
                        value: self.text.clone(),
                        replace: original.is_some(),
                    }
                }
            }
        };
        let mut changes = vec![change];
        if let (Kind::Value { .. }, Some(copy)) = (&self.kind, &self.copy) {
            let mut first = vec![Change::SaveField { subject: copy.subject, id: copy.id.clone(), name: copy.name.clone(), data_type: copy.data_type, replace: false }];
            if copy.default_value.is_some() {
                first.push(Change::SetDefault { subject: copy.subject, field_id: copy.id.clone(), value: copy.default_value.clone() });
            }
            first.append(&mut changes);
            changes = first;
        }
        if matches!(self.kind, Kind::Definition { remove: false, .. }) && self.default_value != self.initial_default {
            changes.push(Change::SetDefault { subject: self.subject, field_id: self.id.clone(), value: self.default_value.clone() });
        }
        Ok(Command::EditSubjectUdfs { changes, revision: s.revision() })
    }
}

/// The subject-area state kept by the manager dialog.
#[derive(Debug, Default)]
pub struct State {
    pub area: Area,
    pub draft: Option<Draft>,
    /// The subject whose values the directory shows.
    pub selected: String,
    /// The definition row chosen in the grid (the standard Delete acts on it).
    pub chosen: Option<String>,
}
impl State {
    pub fn changed(&self) -> bool {
        self.draft.as_ref().is_some_and(Draft::changed)
    }
    pub fn request_close(&mut self) -> bool {
        self.draft.as_mut().is_none_or(Draft::request_close)
    }
}

type Outcome = (bool, Option<Result<String, String>>);

impl App {
    /// The field directory and value list for Project, WBS or Resources.
    pub(crate) fn subject_fields_view(&mut self, ui: &mut egui::Ui, state: &mut State, subject: Subject) -> Outcome {
        if let Some(draft) = &mut state.draft {
            let (close, outcome) = self.subject_editor_body(ui, draft);
            if close {
                state.draft = None;
            }
            if let Some(result) = outcome {
                if result.is_ok() {
                    self.dialog_error = None;
                    self.report(result);
                    return (false, None);
                }
                return (false, Some(result));
            }
            return (false, None);
        }
        let lists = self.workspace_lists();
        let mut open_workspace = false;
        let Some(s) = &self.session else {
            return (true, None);
        };
        let doc = s.document();
        let fields = match readable(doc) {
            Ok(fields) => fields,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return (crate::list_dialog::close_button(ui), None);
            }
        };
        let mut open: Option<Result<Draft, String>> = None;
        let mut undo = false;
        let mut apply_default = None;
        // The standard "Display: User Defined Fields" menu above the grid.
        let print = crate::compat_dictionary::display_menu(ui, "udf", "Display: User Defined Fields", &crate::compat_dictionary::list_items(None)) == Some(crate::compat_dictionary::DisplayAct::Print);
        // The workspace's fields first, then the project's own whose ID the workspace does not hold (the standard behaviour shows one enterprise list).
        let own: Vec<sam_domain::subject_udf::Definition> = fields.definitions.iter().filter(|d| d.subject == subject).cloned().collect();
        let enterprise: Vec<sam_domain::subject_udf::Definition> = lists.udf_definitions.iter().filter(|d| d.subject == subject).cloned().collect();
        let merged = sam_domain::global_dictionaries::listed(&enterprise, &own, |d| d.id.as_str());
        let definitions: Vec<&sam_domain::subject_udf::Definition> = merged.iter().map(|l| l.item).collect();
        let in_workspace = |id: &str| enterprise.iter().any(|d| d.id.eq_ignore_ascii_case(id));
        let held = |id: &str| own.iter().any(|d| d.id == id);
        if print {
            let table: Vec<Vec<String>> = definitions.iter().map(|d| vec![d.id.clone(), d.name.clone(), type_name(d.data_type).to_owned()]).collect();
            let html = crate::compat_dictionary::print_html("User Defined Fields", &["Field ID", "Title", "Data Type"], &table);
            return (false, Some(crate::compat_dictionary::write_print(&self.workspace_path, "user-defined-fields", &html)));
        }
        if state.chosen.as_ref().is_some_and(|c| !definitions.iter().any(|d| &d.id == c)) {
            state.chosen = None;
        }
        // The standard behaviour opens with the first row current, so Delete is live from the start.
        if state.chosen.is_none() { state.chosen = definitions.first().map(|d| d.id.clone()); }
        // The standard Add and Delete (Delete waits for a chosen row).
        // The same column as the Activity view: Close, Add, Delete, then Help (one layout for every subject area).
        let close = crate::list_dialog::close_button(ui);
        if crate::dialogs::column_button(ui, crate::kit::cmd("Add")).clicked() {
            open = Some(Draft::definition(s, subject, None, false));
        }
        let delete = crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(state.chosen.is_some(), crate::kit::cmd("Delete"))).clicked();
        if delete && let Some(id) = state.chosen.clone() {
            if in_workspace(&id) {
                open_workspace = true;
            } else {
                open = Some(Draft::definition(s, subject, Some(&id), true));
            }
        }
        if definitions.is_empty() {
            crate::list_dialog::empty_note(ui, &format!("No {} fields yet. Choose Add to create one.", subject.label()));
        }
        let directory = egui::ScrollArea::vertical().id_salt("subject-udf-directory").max_height(200.).show(ui, |ui| {
            for d in &definitions {
                ui.push_id(("def", &d.id), |ui| {
                    let fill = crate::file_grid::RowFill::begin(ui);
                    ui.horizontal_wrapped(|ui| {
                        let count = fields.values.iter().filter(|v| v.subject == subject && v.field_id == d.id).count();
                        let on = state.chosen.as_deref() == Some(d.id.as_str());
                        if fill.cell(ui, on, format!("{} | {} | {} | {} values", d.id, d.name, type_name(d.data_type), count)).clicked() {
                            state.chosen = Some(d.id.clone());
                        }
                        // An enterprise field changes in the workspace list, through its reviewed Preview.
                        let enterprise_field = in_workspace(&d.id);
                        if ui.button(trs(format!("Edit {}…", d.id))).clicked() {
                            if enterprise_field {
                                open_workspace = true;
                            } else {
                                open = Some(Draft::definition(s, subject, Some(&d.id), false));
                            }
                        }
                        if ui.button(trs(format!("Remove {}…", d.id))).clicked() {
                            if enterprise_field {
                                open_workspace = true;
                            } else {
                                open = Some(Draft::definition(s, subject, Some(&d.id), true));
                            }
                        }
                        if enterprise_field {
                            ui.weak(if held(&d.id) { tr("Enterprise") } else { tr("Enterprise, not yet in this project") });
                        }
                    });
                });
            }
        });
        crate::compat_dictionary::mark_grid(ui, directory.inner_rect, "User Defined Fields");
        crate::kit::rule(ui);
        let list = subjects(doc, subject);
        if !list.iter().any(|(id, _)| id == &state.selected) {
            state.selected = list.first().map(|(id, _)| id.clone()).unwrap_or_default();
        }
        if list.is_empty() {
            ui.label(trs(format!("This project has no {} to hold values.", subject.label())));
        } else if !definitions.is_empty() {
            crate::kit::row(ui, |ui| {
                let caption = ui.label(trs(format!("Values for {}", subject.label())));
                let shown = list.iter().find(|(id, _)| id == &state.selected).map_or(String::new(), |(id, name)| format!("{id} | {name}"));
                egui::ComboBox::from_id_salt("subject-udf-subject").selected_text(word(shown)).show_ui(ui, |ui| {
                    for (id, name) in &list {
                        ui.selectable_value(&mut state.selected, id.clone(), format!("{id} | {name}"));
                    }
                }).response.labelled_by(caption.id);
            });
            for d in &definitions {
                ui.push_id(("val", &d.id), |ui| {
                    let value = fields
.values
.iter()
.find(|v| v.subject == subject && v.subject_id == state.selected && v.field_id == d.id);
                    crate::layout::button_strip(ui, |ui| {
                        crate::theme::strong(ui, format!("{} | {} | {}", d.id, d.name, type_name(d.data_type)));
                        ui.label(value.map_or_else(|| "Not set".to_owned(), |v| v.value.clone()));
                        if value.is_none() && held(&d.id) && let Some(default) = &d.default_value
                            && crate::layout::strip_button(ui, format!("Apply default “{default}”")).clicked()
                        {
                            apply_default = Some(Change::ApplyDefault { subject, subject_id: state.selected.clone(), field_id: d.id.clone() });
                        }
                        for (label, clear) in [(if value.is_some() { "Replace" } else { "Set" }, false), ("Clear", true)] {
                            if clear && value.is_none() {
                                continue;
                            }
                            if crate::layout::strip_button(ui, format!("{label} {}…", d.id)).clicked() {
                                open = Some(Draft::value_using(s, subject, &state.selected, &d.id, clear, &enterprise));
                            }
                        }
                    });
                });
            }
        }
        // Durable undo of the latest saved field change, offered only while the shared rule allows it.
        if sam_commands::subject_udf::report(s).ok().is_some_and(|r| r["undo"]["available"] == true)
            && !s.dirty()
            && ui.add(crate::kit::cmd("Undo latest saved field change")).clicked()
        {
            undo = true;
        }
        crate::kit::rule(ui);
        // The window's Help, in the button column with Close (the standard behaviour has it there; screenblk2).
        crate::dialog_help::frame_column_button(ui, "dlg-dictionaries");
        crate::dialog_help::topic_text(ui, "dlg-dictionaries");
        if open_workspace {
            self.open_global_dictionary(crate::global_dictionary_window::Kind::Fields);
            return (false, None);
        }
        if let Some(change) = apply_default {
            let revision = s.revision();
            let result = self.apply(Command::EditSubjectUdfs { changes: vec![change], revision })
.map(|()| "Field default ready for review.".to_owned());
            return (false, Some(result));
        }
        match open {
            Some(Ok(d)) => state.draft = Some(d),
            Some(Err(e)) => return (false, Some(Err(e))),
            None => {}
        }
        if undo {
            let revision = s.revision();
            let result = self
.apply(Command::EditSubjectUdfs { changes: vec![Change::UndoLatest], revision })
.map(|()| "Latest field change undone. Commit saves.".into());
            return (false, Some(result));
        }
        (close, None)
    }

    fn subject_editor_body(&mut self, ui: &mut egui::Ui, d: &mut Draft) -> Outcome {
        let subject_label = d.subject.label();
        let (action, edit) = match &d.kind {
            Kind::Definition { id, remove } => {
                crate::theme::strong(ui, trs(format!(
                    "{} {} field definition",
                    if *remove { "Remove" } else if id.is_some() { "Edit" } else { "Add" },
                    subject_label
)));
                let l = ui.label(tr("Field ID"));
                let first = ui.add_enabled(id.is_none(), egui::TextEdit::singleline(&mut d.id).desired_width(crate::kit::within(ui, 400.))).labelled_by(l.id);
                crate::kit::first_field(ui, &first);
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Data Type"));
                    if id.is_none() {
                        for t in ALL_TYPES {
                            ui.selectable_value(&mut d.data_type, t, told(type_name(t)));
                        }
                    } else {
                        ui.label(trs(format!("{} (fixed)", type_name(d.data_type))));
                    }
                });
                if *remove {
                    ui.label(trs(format!("Title: {}", d.text)));
                    ui.label(tr("Clear every value of this field before removing it."));
                } else {
                    let l = ui.label(tr("Title"));
                    ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(crate::kit::within(ui, 400.))).labelled_by(l.id);
                    if d.data_type == DataType::Cost {
                        d.default_value = None;
                    } else {
                        let mut enabled = d.default_value.is_some();
                        if ui.checkbox(&mut enabled, tr("Set a SAM default")).changed() {
                            d.default_value = enabled.then(String::new);
                        }
                        if let Some(value) = &mut d.default_value {
                            let label = ui.label(tr("Default value"));
                            if matches!(d.data_type, DataType::StartDate | DataType::FinishDate) {
                                ui.add(crate::date_picker::DateEdit::new(value, crate::date_picker::Kind::DateTime).name("Default value")).labelled_by(label.id);
                            } else {
                                ui.text_edit_singleline(value).labelled_by(label.id);
                            }
                            ui.small(value_hint(d.data_type));
                        }
                    }
                }
                (if *remove { "Confirm removal" } else if id.is_some() { "Replace field" } else { "Add field" }, !remove)
            }
            Kind::Value { subject_id, original, clear, .. } => {
                crate::theme::heading(ui, format!(
                    "{} {} {}",
                    if *clear { "Clear" } else if original.is_some() { "Replace" } else { "Set" },
                    subject_label,
                    type_name(d.data_type)
));
                ui.label(format!("{}: {subject_id}", subject_label));
                ui.label(trs(format!("Field: {} | {}", d.id, d.label)));
                ui.label(original.as_ref().map_or_else(|| "Current value: Not set".into(), |v| format!("Current value: {v}")));
                if *clear {
                    ui.label(tr("This removes the stored value; the field becomes Not set."));
                } else if d.data_type == DataType::Indicator {
                    ui.label(tr("Indicator color (required)"));
                    crate::kit::row(ui, |ui| {
                        for color in ["red", "yellow", "green", "blue"] {
                            ui.selectable_value(&mut d.text, color.to_owned(), word(color));
                        }
                    });
                    ui.label(told(if d.text.is_empty() { "No color selected".to_owned() } else { trs(format!("Selected: {}", d.text)) }));
                } else {
                    let caption = format!("{} value", type_name(d.data_type));
                    let l = ui.label(told(&caption));
                    if matches!(d.data_type, DataType::StartDate | DataType::FinishDate) {
                        ui.add(crate::date_picker::DateEdit::new(&mut d.text, crate::date_picker::Kind::DateTime).name(&caption).width(260.)).labelled_by(l.id);
                    } else {
                        ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(crate::kit::within(ui, 430.))).labelled_by(l.id);
                    }
                    ui.small(value_hint(d.data_type));
                }
                (
                    if *clear { "Confirm clear" } else if original.is_some() { "Replace value" } else { "Set value" },
                    !clear,
)
            }
        };
        crate::kit::rule(ui);
        ui.small(told(SAVE));
        let mut close = false;
        let mut apply = false;
        if d.discard && edit {
            ui.colored_label(COPPER_TEXT, tr("Discard this unsaved user field?"));
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Discard field draft")).clicked() {
                    close = true;
                }
                if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                    d.discard = false;
                }
            });
        } else {
            crate::kit::row(ui, |ui| {
                if ui.button(action).clicked() {
                    apply = true;
                }
                if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                    close = d.request_close();
                }
            });
        }
        if apply {
            let result = self
.session
.as_ref()
.ok_or_else(|| "No open project".to_owned())
.and_then(|s| d.command(s))
.and_then(|command| self.apply(command))
.map(|()| "User field changed. Commit saves it; Undo and Redo are available.".into());
            return (result.is_ok(), Some(result));
        }
        (close, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let s = Session::new(sam_commands::new_document("S-UI", "Subjects", "2198-04-09 08:00").unwrap()).unwrap();
        s
    }

    #[test]
    fn project_cost_and_date_drafts_validate_and_reject_stale_state() {
        let mut s = session();
        let project = s.document().input.project.id.clone();
        for (id, t) in [("BUD", DataType::Cost), ("GO", DataType::StartDate)] {
            let mut def = Draft::definition(&s, Subject::Project, None, false).unwrap();
            def.id = id.into();
            def.text = id.into();
            def.data_type = t;
            s.execute(def.command(&s).unwrap()).unwrap();
        }
        let before = serde_json::to_value(s.state()).unwrap();
        let mut cost = Draft::value(&s, Subject::Project, &project, "BUD", false).unwrap();
        for bad in ["12.5", "$1.00", "-0.00"] {
            cost.text = bad.into();
            assert!(s.execute(cost.command(&s).unwrap()).is_err(), "{bad}");
            assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
        }
        cost.text = "12.50".into();
        s.execute(cost.command(&s).unwrap()).unwrap();
        assert!(cost.command(&s).is_err(), "a draft opened before the change is stale");
        let mut date = Draft::value(&s, Subject::Project, &project, "GO", false).unwrap();
        date.text = "2027-02-29 08:00".into();
        assert!(s.execute(date.command(&s).unwrap()).is_err());
        date.text = "2028-02-29 17:00".into();
        s.execute(date.command(&s).unwrap()).unwrap();
        let clear = Draft::value(&s, Subject::Project, &project, "BUD", true).unwrap();
        s.execute(clear.command(&s).unwrap()).unwrap();
        assert!(Draft::value(&s, Subject::Project, &project, "BUD", true).is_err());
    }

    #[test]
    fn indicator_draft_needs_an_explicit_color() {
        let mut s = session();
        let project = s.document().input.project.id.clone();
        let mut def = Draft::definition(&s, Subject::Project, None, false).unwrap();
        def.id = "RAG".into();
        def.text = "Status".into();
        def.data_type = DataType::Indicator;
        s.execute(def.command(&s).unwrap()).unwrap();
        let mut value = Draft::value(&s, Subject::Project, &project, "RAG", false).unwrap();
        assert!(value.command(&s).is_err());
        value.text = "green".into();
        assert!(value.command(&s).is_ok());
    }
}

