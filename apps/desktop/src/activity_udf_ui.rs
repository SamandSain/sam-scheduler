use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::Dialog, theme::*};
use crate::grid_role::GridRole;
use eframe::egui;
use sam_commands::{Command, Session};
use sam_domain::activity_udf::{DataType, FieldValue, IndicatorColor, Integer, Number};
use sam_domain::workspace::ProjectDocument;
use sam_exchange::source_activity_fields::ActivityTextFields;

fn desktop_fields(
    doc: &ProjectDocument,
) -> Result<(Vec<sam_domain::activity_udf::Definition>, Vec<FieldValue>), String> {
    sam_commands::activity_custom_fields(doc)
}
/// The workspace's activity fields first, then the project's own whose ID the workspace does not hold (one enterprise list).
fn merged_definitions(
    workspace: &[sam_domain::activity_udf::Definition],
    own: &[sam_domain::activity_udf::Definition],
) -> Vec<sam_domain::activity_udf::Definition> {
    sam_domain::global_dictionaries::listed(workspace, own, |d| d.id.as_str()).into_iter().map(|l| l.item.clone()).collect()
}
pub(crate) const SCOPE: &str = "Project-local Activities / Text, Indicator, Integer, Number, Cost, Start date and Finish date. Table columns, filters/reports and source exchange are unavailable.";
pub(crate) const SAVE: &str = "Changes are made in this project. Commit saves; Undo and Redo restore. Changes can make saved performance out of date and clear accepted leveling.";

#[derive(Debug)]
enum Kind {
    Definition {
        id: Option<String>,
        remove: bool,
    },
    Value {
        activity: String,
        field: String,
        original: Option<FieldValue>,
        clear: bool,
    },
}
#[derive(Debug)]
pub struct Draft {
    state: serde_json::Value,
    revision: i64,
    kind: Kind,
    pub id: String,
    pub text: String,
    pub data_type: DataType,
    pub color: Option<IndicatorColor>,
    initial: (String, String),
    initial_type: DataType,
    initial_color: Option<IndicatorColor>,
    /// A workspace field the project does not hold yet: the project takes its own copy first (`prerequisite`).
    copy: Option<sam_domain::activity_udf::Definition>,
    label: String,
    pub discard: bool,
}
impl Draft {
    pub fn definition(s: &Session, id: Option<&str>, remove: bool) -> Result<Self, String> {
        let (definitions, _) = desktop_fields(s.document())?;
        let row = id
.map(|id| {
                definitions
.iter()
.find(|d| d.id == id)
.ok_or("Unknown Field ID")
            })
.transpose()?;
        if remove && row.is_none() {
            return Err("Select a field to remove".into());
        }
        let fields = (
            row.map_or_else(String::new, |d| d.id.clone()),
            row.map_or_else(String::new, |d| d.name.clone()),
);
        Ok(Self {
            state: serde_json::to_value(s.state()).map_err(|e| e.to_string())?,
            revision: s.revision(),
            kind: Kind::Definition {
                id: id.map(str::to_owned),
                remove,
            },
            id: fields.0.clone(),
            text: fields.1.clone(),
            data_type: row.map_or(DataType::Text, |d| d.data_type.clone()),
            initial_type: row.map_or(DataType::Text, |d| d.data_type.clone()),
            color: None,
            initial_color: None,
            copy: None,
            initial: fields,
            label: String::new(),
            discard: false,
        })
    }
    pub fn value(s: &Session, activity: &str, field: &str, clear: bool) -> Result<Self, String> {
        Self::value_using(s, activity, field, clear, &[])
    }
    /// `value` for a field that may be a workspace (enterprise) field the project does not hold yet.
    pub fn value_using(
        s: &Session,
        activity: &str,
        field: &str,
        clear: bool,
        workspace: &[sam_domain::activity_udf::Definition],
) -> Result<Self, String> {
        let (definitions, values) = desktop_fields(s.document())?;
        let copy = match definitions.iter().find(|d| d.id == field) {
            Some(_) => None,
            None => workspace.iter().find(|d| d.id == field).cloned(),
        };
        let definition = definitions
.iter()
.find(|d| d.id == field)
.or(copy.as_ref())
.ok_or("Unknown Field ID")?;
        if !s
.document()
.input
.activities
.iter()
.any(|a| a.id == activity)
        {
            return Err("Select an existing activity".into());
        }
        let original = values
.iter()
.find(|v| v.activity_id() == activity && v.field_id() == field)
.cloned();
        if clear && original.is_none() {
            return Err("No value to clear".into());
        }
        let text = match &original {
            Some(FieldValue::Text(v)) => v.text.clone(),
            Some(FieldValue::Integer(v)) => String::from(v.integer.clone()),
            Some(FieldValue::Number(v)) => String::from(v.number.clone()),
            Some(FieldValue::Exact(v)) => v.value.clone(),
            _ => String::new(),
        };
        let color = match &original {
            Some(FieldValue::Indicator(v)) => Some(v.color),
            _ => None,
        };
        Ok(Self {
            state: serde_json::to_value(s.state()).map_err(|e| e.to_string())?,
            revision: s.revision(),
            kind: Kind::Value {
                activity: activity.into(),
                field: field.into(),
                original,
                clear,
            },
            id: field.into(),
            initial: (field.into(), text.clone()),
            text,
            data_type: definition.data_type.clone(),
            initial_type: definition.data_type.clone(),
            color,
            initial_color: color,
            copy: copy.clone(),
            label: definition.name.clone(),
            discard: false,
        })
    }
    pub fn changed(&self) -> bool {
        match self.kind {
            Kind::Definition { remove: true, .. } | Kind::Value { clear: true, .. } => false,
            _ => {
                self.id != self.initial.0
                    || self.text != self.initial.1
                    || self.data_type != self.initial_type
                    || self.color != self.initial_color
            }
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
    /// The project's own copy of a workspace field, saved by the ordinary command before the value is set.
    pub fn prerequisite(&self) -> Option<Command> {
        let d = self.copy.as_ref()?;
        let (id, name) = (d.id.clone(), d.name.clone());
        Some(match d.data_type {
            DataType::Cost | DataType::StartDate | DataType::FinishDate => {
                Command::SaveActivityExactField { id, name, replace: false, data_type: d.data_type.clone() }
            }
            DataType::Number => Command::SaveActivityNumberField { id, name, replace: false },
            DataType::Integer => Command::SaveActivityIntegerField { id, name, replace: false },
            DataType::Indicator => Command::SaveActivityIndicatorField { id, name, replace: false },
            DataType::Text => Command::SaveActivityTextField { id, name, replace: false },
        })
    }
    pub fn command(&self, s: &Session) -> Result<Command, String> {
        desktop_fields(s.document())?;
        if self.revision != s.revision()
            || self.state != serde_json::to_value(s.state()).map_err(|e| e.to_string())?
        {
            return Err(
                "The project changed since this field opened. Cancel and open it again.".into(),
);
        }
        match &self.kind {
            Kind::Definition { id, remove } => {
                if id.as_ref().is_some_and(|id| id != &self.id) {
                    return Err("Existing Field IDs stay fixed".into());
                }
                if id.is_some() && self.data_type != self.initial_type {
                    return Err("Existing Field types stay fixed".into());
                }
                if matches!(self.data_type, DataType::Cost | DataType::StartDate | DataType::FinishDate) {
                    return Ok(if *remove {
                        Command::RemoveActivityExactField { id: self.id.clone() }
                    } else {
                        Command::SaveActivityExactField {
                            id: self.id.clone(),
                            name: self.text.clone(),
                            replace: id.is_some(),
                            data_type: self.data_type.clone(),
                        }
                    });
                }
                if self.data_type == DataType::Number {
                    return Ok(if *remove {
                        Command::RemoveActivityNumberField {
                            id: self.id.clone(),
                        }
                    } else {
                        Command::SaveActivityNumberField {
                            id: self.id.clone(),
                            name: self.text.clone(),
                            replace: id.is_some(),
                        }
                    });
                }
                if self.data_type == DataType::Integer {
                    return Ok(if *remove {
                        Command::RemoveActivityIntegerField {
                            id: self.id.clone(),
                        }
                    } else {
                        Command::SaveActivityIntegerField {
                            id: self.id.clone(),
                            name: self.text.clone(),
                            replace: id.is_some(),
                        }
                    });
                }
                if self.data_type == DataType::Indicator {
                    return Ok(if *remove {
                        Command::RemoveActivityIndicatorField {
                            id: self.id.clone(),
                        }
                    } else {
                        Command::SaveActivityIndicatorField {
                            id: self.id.clone(),
                            name: self.text.clone(),
                            replace: id.is_some(),
                        }
                    });
                }
                if *remove {
                    Ok(Command::RemoveActivityTextField {
                        id: self.id.clone(),
                    })
                } else {
                    Ok(Command::SaveActivityTextField {
                        id: self.id.clone(),
                        name: self.text.clone(),
                        replace: id.is_some(),
                    })
                }
            }
            Kind::Value {
                activity,
                field,
                original,
                clear,
            } => {
                if &self.id != field {
                    return Err("Existing activity and field references stay fixed".into());
                }
                if self.data_type != self.initial_type {
                    return Err("Existing Field types stay fixed".into());
                }
                if matches!(self.data_type, DataType::Cost | DataType::StartDate | DataType::FinishDate) {
                    return Ok(if *clear {
                        Command::ClearActivityFieldExact {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                        }
                    } else {
                        Command::SetActivityFieldExact {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                            value: self.text.clone(),
                            replace: original.is_some(),
                        }
                    });
                }
                if self.data_type == DataType::Number {
                    return Ok(if *clear {
                        Command::ClearActivityFieldNumber {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                        }
                    } else {
                        Command::SetActivityFieldNumber {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                            number: Number::try_from(self.text.clone())?,
                            replace: original.is_some(),
                        }
                    });
                }
                if self.data_type == DataType::Integer {
                    return Ok(if *clear {
                        Command::ClearActivityFieldInteger {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                        }
                    } else {
                        Command::SetActivityFieldInteger {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                            integer: Integer::try_from(self.text.clone())?,
                            replace: original.is_some(),
                        }
                    });
                }
                if self.data_type == DataType::Indicator {
                    return Ok(if *clear {
                        Command::ClearActivityFieldIndicator {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                        }
                    } else {
                        Command::SetActivityFieldIndicator {
                            activity_id: activity.clone(),
                            field_id: field.clone(),
                            color: self.color.ok_or("Select an Indicator color explicitly")?,
                            replace: original.is_some(),
                        }
                    });
                }
                if *clear {
                    Ok(Command::ClearActivityFieldText {
                        activity_id: activity.clone(),
                        field_id: field.clone(),
                    })
                } else {
                    Ok(Command::SetActivityFieldText {
                        activity_id: activity.clone(),
                        field_id: field.clone(),
                        text: self.text.clone(),
                        replace: original.is_some(),
                    })
                }
            }
        }
    }
}
#[derive(Debug, Default)]
pub struct Manager {
    /// The row chosen in the grid (its field ID; the standard Delete acts on it).
    pub chosen: Option<String>,
    /// A refusal to show once (the Add draft could not be opened).
    pub error: Option<String>,
    pub draft: Option<Draft>,
    /// Subject Area selector and the Project, WBS and Resources drafts (udf_ui.rs).
    pub subject: crate::udf_ui::State,
    /// The chosen field's Title as typed in its cell (field ID, text); edits the Title in the grid (screenblk2).
    pub title: Option<(String, String)>,
    /// The row Add started (Title, Data Type), typed in the grid as in the standard behaviour; SAM makes the field's ID from the Title
    /// when the row is kept (screenblk3).
    pub adding: Option<(String, DataType)>,
}

pub(crate) fn show_retained_fields(ui: &mut egui::Ui, report: &ActivityTextFields) {
    if report.other_definitions > 0 {
        ui.label(trs(format!("Other field definitions kept from the source file: {}", report.other_definitions)));
    }
    if report.definitions.is_empty() {
        crate::list_dialog::empty_note(ui, "No Activity Text fields in the imported source file.");
        return;
    }
    let names: std::collections::BTreeMap<_, _> = report
.definitions
.iter()
.map(|definition| (definition.source_field_id.as_str(), definition.name.as_str()))
.collect();
    crate::theme::strong(ui, tr("Fields"));
    crate::list_dialog::list_box(ui, "retained-fields", 440., 110., |ui| {
        crate::list_dialog::head_row(ui, &[("Title", 300.), ("Values", 80.)]);
        for definition in &report.definitions {
            let count = report.values.iter().filter(|v| v.source_field_id == definition.source_field_id).count();
            crate::kit::row(ui, |ui| {
                crate::list_dialog::clipped(ui, &definition.name, 300.);
                ui.label(count.to_string());
            });
        }
    });
    ui.add_space(crate::layout::SP_XS);
    crate::theme::strong(ui, tr("Values by activity"));
    crate::list_dialog::list_box(ui, "retained-values", 440., 160., |ui| {
        crate::list_dialog::head_row(ui, &[("Activity", 90.), ("Field", 140.), ("Value", 170.)]);
        if report.values.is_empty() {
            crate::list_dialog::empty_note(ui, "No values are saved yet.");
        }
        for value in &report.values {
            crate::kit::row(ui, |ui| {
                crate::list_dialog::clipped(ui, &value.source_activity_id, 90.);
                crate::list_dialog::clipped(ui, names.get(value.source_field_id.as_str()).copied().unwrap_or(&value.source_field_id), 140.);
                crate::list_dialog::clipped(ui, &value.text, 170.);
            });
        }
    });
}

impl Manager {
    pub fn request_close(&mut self) -> bool {
        self.draft.as_mut().is_none_or(Draft::request_close) && self.subject.request_close()
    }
}

fn text_summary(text: &str) -> String {
    format!("{text:?} ({} characters)", text.chars().count())
}
fn type_name(t: &DataType) -> &'static str {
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
fn color_name(c: IndicatorColor) -> &'static str {
    match c {
        IndicatorColor::Red => "Red",
        IndicatorColor::Yellow => "Yellow",
        IndicatorColor::Green => "Green",
        IndicatorColor::Blue => "Blue",
    }
}
fn value_summary(v: &FieldValue) -> String {
    match v {
        FieldValue::Text(v) => text_summary(&v.text),
        FieldValue::Indicator(v) => format!("Indicator: {}", color_name(v.color)),
        FieldValue::Integer(v) => format!("Integer: {}", String::from(v.integer.clone())),
        FieldValue::Number(v) => format!("Number: {}", String::from(v.number.clone())),
        FieldValue::Exact(v) => format!("{}: {}", type_name(&v.kind.data_type()), v.value),
    }
}

#[cfg(test)]
mod number_draft_tests {
    use super::*;

    #[test]
    fn number_draft_validates_and_rejects_stale_state() {
        let mut s = Session::new(
            sam_commands::new_document("N-UI", "Numbers", "2198-04-09 08:00").unwrap(),
)
.unwrap();
        s.execute(serde_json::from_value(serde_json::json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":1})).unwrap()).unwrap();
        let mut def = Draft::definition(&s, None, false).unwrap();
        def.id = "N".into();
        def.text = "Number".into();
        def.data_type = DataType::Number;
        s.execute(def.command(&s).unwrap()).unwrap();
        let mut draft = Draft::value(&s, "A", "N", false).unwrap();
        let before = serde_json::to_value(s.state()).unwrap();
        for invalid in ["1.234", "+1.00"] {
            draft.text = invalid.into();
            assert!(draft.command(&s).is_err());
            assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
        }
        draft.text = "-12.34".into();
        s.execute(draft.command(&s).unwrap()).unwrap();
        assert!(draft.command(&s).is_err());
        let mut replacement = Draft::value(&s, "A", "N", false).unwrap();
        assert_eq!(replacement.text, "-12.34");
        replacement.text = "0.00".into();
        s.execute(replacement.command(&s).unwrap()).unwrap();
        let clear = Draft::value(&s, "A", "N", true).unwrap();
        s.execute(clear.command(&s).unwrap()).unwrap();
        assert!(Draft::value(&s, "A", "N", true).is_err());
    }
}

impl App {
    pub(crate) fn udf_draft_changed(&self) -> bool {
        match &self.dialog {
            Some(Dialog::ActivityField { draft }) => draft.changed(),
            Some(Dialog::ActivityFields { manager }) => {
                manager.draft.as_ref().is_some_and(Draft::changed) || manager.subject.changed()
            }
            _ => false,
        }
    }
    pub(crate) fn require_modal_drafts_saved(&self) -> Result<(), String> {
        self.require_code_assignment_draft_saved()?;
        if self.udf_draft_changed() {
            Err("Save or discard the user field you are editing first.".into())
        } else {
            Ok(())
        }
    }
    pub fn udf_details(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity: &str) {
        // The standard tab has no heading naming the activity.
        if doc.source_xer.is_some() {
            if ui.add(crate::kit::cmd("View Activity Text Fields from the Source File…")).clicked() {
                self.open_dialog(Dialog::ActivityFields {
                    manager: Box::default(),
                });
            }
            return;
        }
        let lists = self.workspace_lists();
        let (definitions, values) = match desktop_fields(doc) {
            Ok(rows) => rows,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return;
            }
        };
        let definitions = merged_definitions(&lists.activity_udf_definitions, &definitions);
        if ui.add(crate::kit::cmd("Manage User Defined Fields…")).clicked() {
            self.open_dialog(Dialog::ActivityFields {
                manager: Box::default(),
            });
        }
        for d in definitions {
            ui.push_id(&d.id, |ui| {
                let value = values
.iter()
.find(|v| v.activity_id() == activity && v.field_id() == d.id);
                ui.horizontal_wrapped(|ui| {
                    crate::theme::strong(ui, format!(
                        "{} | {} | {}",
                        d.id,
                        d.name,
                        type_name(&d.data_type)
));
                    for (label, clear) in [
                        (if value.is_some() { "Replace" } else { "Set" }, false),
                        ("Clear", true),
                    ] {
                        if clear && value.is_none() {
                            continue;
                        }
                        if ui.button(format!("{label} {}…", d.id)).clicked() {
                            let result = self
.session
.as_ref()
.ok_or_else(|| "No open project".to_owned())
.and_then(|s| Draft::value_using(s, activity, &d.id, clear, &lists.activity_udf_definitions));
                            match result {
                                Ok(draft) => self.open_dialog(Dialog::ActivityField {
                                    draft: Box::new(draft),
                                }),
                                Err(e) => self.report(Err(e)),
                            }
                        }
                    }
                });
                ui.label(value.map_or_else(|| "Not set".into(), value_summary));
            });
        }
    }
    pub fn udf_manager_body(
        &mut self,
        ui: &mut egui::Ui,
        manager: &mut Manager,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "User Defined Fields");
        if let Some(draft) = &mut manager.draft {
            let (close, outcome) = self.udf_editor_body(ui, draft);
            if close {
                manager.draft = None;
            }
            if let Some(result) = outcome {
                // Successful edits return to the directory, keeping management usable.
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
        if let Some(source) = &s.document().source_xer {
            type RetainedFields = std::sync::Arc<Result<ActivityTextFields, String>>;
            let cache_id = egui::Id::unique("retained-activity-text-fields");
            let retained = ui.ctx().data_mut(|data| {
                if let Some((sha, encoding, report)) =
                    data.get_temp::<(String, String, RetainedFields)>(cache_id)
                    && sha == source.sha256 && encoding == source.encoding
                {
                    return report;
                }
                let report = std::sync::Arc::new(sam_exchange::source_activity_fields::read(source));
                data.insert_temp(cache_id, (source.sha256.clone(), source.encoding.clone(), report.clone()));
                report
            });
            ui.label(tr("Activity Text fields from the source file · Read only"));
            match retained.as_ref() {
                Ok(report) => show_retained_fields(ui, report),
                Err(error) => {
                    ui.colored_label(CRITICAL, told(error.as_str()));
                }
            }
            let close = crate::list_dialog::close_button(ui);
            crate::dialog_help::frame_column_button(ui, "dlg-dictionaries");
            crate::dialog_help::topic_text(ui, "dlg-dictionaries");
            return (close, None);
        }
        let open_draft = manager.subject.draft.is_some();
        // The standard subject area drop-down, with no caption.
        ui.add_enabled_ui(!open_draft, |ui| {
            egui::ComboBox::from_id_salt("udf-subject-area")
.width(crate::kit::within(ui, 249.))
.selected_text(told(manager.subject.area.label()))
.show_ui(ui, |ui| {
                    for area in crate::udf_ui::Area::all() {
                        ui.selectable_value(&mut manager.subject.area, area, told(area.label()));
                    }
                })
.response
.accessible_name(tr("Subject Area"));
        });
        if let Some(subject) = manager.subject.area.subject() {
            return self.subject_fields_view(ui, &mut manager.subject, subject);
        }
        // The standard window: "Display: User Defined Fields" over
        // the grid (Title, Data Type), and Close, Add, Delete and Help in one column beside it. The chosen field's Title
        // is edited in its cell (the same reviewed command as SAM's editor); Add starts a new row whose Title and Data
        // Type are typed in the grid, SAM making the field's ID from the Title; Delete asks for the removal; an
        // enterprise field changes in the workspace's list.
        let rows = desktop_fields(s.document());
        let (own_definitions, values) = match rows {
            Ok(rows) => rows,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
            }
        };
        let definitions = merged_definitions(&lists.activity_udf_definitions, &own_definitions);
        let in_workspace = |id: &str| lists.activity_udf_definitions.iter().any(|d| d.id.eq_ignore_ascii_case(id));
        if manager.chosen.as_ref().is_some_and(|c| !definitions.iter().any(|d| &d.id == c)) {
            manager.chosen = None;
        }
        // The standard behaviour opens with the first row current, so Delete is live from the start.
        if manager.chosen.is_none() {
            manager.chosen = definitions.first().map(|d| d.id.clone());
        }
        let (mut close, mut add, mut delete, mut print, mut left) = (false, false, false, false, false);
        let mut clicked: Option<String> = None;
        let mut keep_new = false;
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(335.);
                print = crate::compat_dictionary::display_menu(ui, "udf", "Display: User Defined Fields", &crate::compat_dictionary::list_items(None)) == Some(crate::compat_dictionary::DisplayAct::Print);
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_min_size(ui, egui::vec2(323., 246.));
                    egui::ScrollArea::vertical().id_salt("udf-directory").max_height(246.).show(ui, |ui| {
                        let _rows = crate::kit::ListRows::begin(ui);
                        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("udf-grid").num_columns(2).striped(true).min_col_width(90.).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Title"));
                            crate::theme::strong(ui, tr("Data Type"));
                            ui.end_row();
                            let adding = manager.adding.is_some();
                            for d in &definitions {
                                let on = manager.chosen.as_deref() == Some(d.id.as_str()) && !adding;
                                let count = values.iter().filter(|v| v.field_id() == d.id).count();
                                let hint = format!("{} ({count} values){}", d.id, if in_workspace(&d.id) { ", enterprise field" } else { "" });
                                if on && !in_workspace(&d.id) {
                                    if manager.title.as_ref().is_none_or(|(id, _)| id != &d.id) {
                                        manager.title = Some((d.id.clone(), d.name.clone()));
                                    }
                                    if let Some((_, text)) = manager.title.as_mut() {
                                        let r = ui.add(egui::TextEdit::singleline(text).cell_width(crate::kit::within(ui, 200.))).on_hover_text(told(hint)).accessible_name(tr("Title"));
                                        left |= r.lost_focus();
                                    }
                                } else if crate::file_grid::cell(ui, on, &d.name).on_hover_text(told(hint)).clicked() {
                                    clicked = Some(d.id.clone());
                                }
                                ui.label(told(type_name(&d.data_type)));
                                ui.end_row();
                            }
                            // The standard Add: a new row with its Title and Data Type cells; Enter (or choosing another row,
                            // Add or Close) keeps it.
                            if let Some((title, data_type)) = manager.adding.as_mut() {
                                let r = ui.add(egui::TextEdit::singleline(title).cell_width(crate::kit::within(ui, 200.)).hint_text(tr("(New)"))).accessible_name(tr("Title"));
                                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    keep_new = true;
                                }
                                egui::ComboBox::from_id_salt("udf-new-data-type")
.selected_text(told(type_name(data_type)))
.show_ui(ui, |ui| {
                                        for t in [DataType::Text, DataType::Indicator, DataType::Integer, DataType::Number, DataType::Cost, DataType::StartDate, DataType::FinishDate] {
                                            let text = type_name(&t);
                                            ui.selectable_value(data_type, t, told(text));
                                        }
                                    })
.response
.accessible_name(tr("Data Type"));
                                ui.end_row();
                            }
                        }))
.as_grid(ui, "User Defined Fields");
                    });
                    if definitions.is_empty() {
                        crate::list_dialog::empty_note(ui, "No Activity fields yet. Choose Add to create one.");
                    }
                });
            });
            ui.vertical(|ui| {
                let size = egui::vec2(108., 25.);
                close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
                add = crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked();
                delete = crate::dialogs::side_button(ui, manager.chosen.is_some(), crate::kit::cmd("Delete").min_size(size)).clicked();
                crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-dictionaries");
        if print {
            let table: Vec<Vec<String>> = definitions.iter().map(|d| vec![d.id.clone(), d.name.clone(), type_name(&d.data_type).to_owned(), values.iter().filter(|v| v.field_id() == d.id).count().to_string()]).collect();
            let html = crate::compat_dictionary::print_html("User Defined Fields", &["Field ID", "Title", "Data Type", "Values"], &table);
            return (false, Some(crate::compat_dictionary::write_print(&self.workspace_path, "user-defined-fields", &html)));
        }
        // The typed Title is kept as its cell is left (or another row, Add, Delete or Close is chosen).
        let mut staged: Option<Result<(Option<Command>, Command), String>> = None;
        if (left || clicked.is_some() || add || delete || close)
            && let Some((id, text)) = manager.title.clone()
            && definitions.iter().any(|d| d.id == id && d.name != text.trim())
        {
            if text.trim().is_empty() {
                manager.title = None;
            } else {
                staged = Some(Draft::definition(s, Some(&id), false).and_then(|mut d| {
                    d.text = text.trim().to_owned();
                    let command = d.command(s)?;
                    Ok((d.prerequisite(), command))
                }));
            }
        }
        // The new row: kept as a field whose ID SAM makes from the Title (the standard behaviour shows no field ID).
        let mut created: Option<Result<(Option<Command>, Command), String>> = None;
        if (keep_new || clicked.is_some() || add || delete || close)
            && let Some((title, data_type)) = manager.adding.take()
        {
            let title = title.trim().to_owned();
            if !title.is_empty() {
                let taken = |c: &str| definitions.iter().any(|d| d.id.eq_ignore_ascii_case(c));
                let id = crate::code_window::new_id(&title, "FIELD", taken);
                created = Some(Draft::definition(s, None, false).and_then(|mut d| {
                    d.id = id;
                    d.text = title;
                    d.data_type = data_type;
                    let command = d.command(s)?;
                    Ok((d.prerequisite(), command))
                }));
            }
        }
        let mut opened: Option<Result<Draft, String>> = None;
        if add && created.is_none() {
            manager.adding = Some((String::new(), DataType::Text));
            manager.title = None;
        }
        if delete && let Some(id) = manager.chosen.clone() {
            if in_workspace(&id) {
                open_workspace = true;
            } else {
                opened = Some(Draft::definition(s, Some(&id), true));
            }
        }
        if let Some(id) = clicked {
            manager.chosen = Some(id);
            manager.title = None;
        }
        let mut outcome = None;
        if let Some(created) = created {
            let result = created.and_then(|(copy, command)| {
                if let Some(copy) = copy {
                    self.apply(copy)?;
                }
                self.apply(command)
            });
            outcome = Some(result.map(|()| "User field changed. Commit saves it; Undo and Redo are available.".to_owned()));
        }
        if let Some(staged) = staged {
            manager.title = None;
            let result = staged.and_then(|(copy, command)| {
                if let Some(copy) = copy {
                    self.apply(copy)?;
                }
                self.apply(command)
            });
            outcome = Some(result.map(|()| "User field changed. Commit saves it; Undo and Redo are available.".to_owned()));
        }
        match opened {
            Some(Ok(d)) => manager.draft = Some(d),
            Some(Err(e)) => return (false, Some(Err(e))),
            None => {}
        }
        if open_workspace {
            self.open_global_dictionary(crate::global_dictionary_window::Kind::Fields);
            return (false, outcome);
        }
        (close, outcome)
    }
    pub fn udf_editor_body(
        &mut self,
        ui: &mut egui::Ui,
        d: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        let (action, edit) = match &d.kind {
            Kind::Definition { id, remove } => {
                crate::theme::strong(ui, if *remove {
                    tr("Remove field definition")
                } else if id.is_some() {
                    tr("Edit field definition")
                } else {
                    tr("Add field definition")
                });
                let l = ui.label(tr("Field ID"));
                ui.add_enabled(
                    id.is_none(),
                    egui::TextEdit::singleline(&mut d.id).desired_width(crate::kit::within(ui, 400.)),
)
.labelled_by(l.id);
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Data Type"));
                    if id.is_none() {
                        ui.selectable_value(&mut d.data_type, DataType::Text, tr("Text"));
                        ui.selectable_value(&mut d.data_type, DataType::Indicator, tr("Indicator"));
                        ui.selectable_value(&mut d.data_type, DataType::Integer, tr("Integer"));
                        ui.selectable_value(&mut d.data_type, DataType::Number, tr("Number"));
                        ui.selectable_value(&mut d.data_type, DataType::Cost, tr("Cost"));
                        ui.selectable_value(&mut d.data_type, DataType::StartDate, tr("Start date"));
                        ui.selectable_value(&mut d.data_type, DataType::FinishDate, tr("Finish date"));
                    } else {
                        ui.label(trs(format!("{} (fixed)", type_name(&d.data_type))));
                    }
                });
                if *remove {
                    ui.label(trs(format!("Title: {}", d.text)));
                    ui.label(tr("Clear every activity value before removing this field."));
                } else {
                    let l = ui.label(tr("Title"));
                    ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(crate::kit::within(ui, 400.)))
.labelled_by(l.id);
                }
                (
                    if *remove {
                        "Confirm removal"
                    } else if id.is_some() {
                        "Replace field"
                    } else {
                        "Add field"
                    },
                    !remove,
)
            }
            Kind::Value {
                activity,
                field,
                original,
                clear,
            } => {
                crate::theme::heading(ui, format!(
                    "{} Activity {}",
                    if *clear {
                        "Clear"
                    } else if original.is_some() {
                        "Replace"
                    } else {
                        "Set"
                    },
                    type_name(&d.data_type)
));
                ui.label(trs(format!("Activity: {activity}")));
                ui.label(trs(format!("Field: {field} | {}", d.label)));
                ui.label(original.as_ref().map_or_else(
                    || "Current value: Not set".into(),
                    |v| format!("Current value: {}", value_summary(v)),
));
                if !clear && d.data_type == DataType::Indicator {
                    ui.label(tr("Indicator color (required)"));
                    crate::kit::row(ui, |ui| {
                        for color in [
                            IndicatorColor::Red,
                            IndicatorColor::Yellow,
                            IndicatorColor::Green,
                            IndicatorColor::Blue,
                        ] {
                            ui.selectable_value(&mut d.color, Some(color), word(color_name(color)));
                        }
                    });
                    ui.label(d.color.map_or_else(
                        || "No color selected".into(),
                        |c| format!("Selected: {}", color_name(c)),
));
                } else if !clear && d.data_type == DataType::Number {
                    let l = ui.label(tr("Number value"));
                    ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(crate::kit::within(ui, 430.)))
.labelled_by(l.id);
                    ui.small(tr("Use two decimal places, for example 0.00 or -0.01. No leading zeros, spaces or plus sign. Nothing is rounded; Clear removes the value."));
                    ui.small(tr("Range: -92233720368547758.08 to 92233720368547758.07."));
                } else if !clear && d.data_type == DataType::Integer {
                    let l = ui.label(tr("Integer value"));
                    ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(crate::kit::within(ui, 430.)))
.labelled_by(l.id);
                    ui.small(tr("Enter a whole number without spaces, a leading + or extra zeros. Zero is a value; Clear removes it."));
                    ui.small(tr("Range: -9223372036854775808 to 9223372036854775807."));
                } else if !clear && matches!(d.data_type, DataType::Cost | DataType::StartDate | DataType::FinishDate) {
                    let caption = format!("{} value", type_name(&d.data_type));
                    let l = ui.label(told(&caption));
                    if matches!(d.data_type, DataType::StartDate | DataType::FinishDate) {
                        ui.add(crate::date_picker::DateEdit::new(&mut d.text, crate::date_picker::Kind::DateTime).name(&caption).width(260.)).labelled_by(l.id);
                    } else {
                        ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(crate::kit::within(ui, 430.)))
.labelled_by(l.id);
                    }
                    ui.small(crate::udf_ui::value_hint(match d.data_type {
                        DataType::Cost => sam_domain::subject_udf::DataType::Cost,
                        DataType::StartDate => sam_domain::subject_udf::DataType::StartDate,
                        _ => sam_domain::subject_udf::DataType::FinishDate,
                    }));
                } else if !clear {
                    let l = ui.label(tr("Text value"));
                    ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(crate::kit::within(ui, 430.)))
.labelled_by(l.id);
                    ui.label(trs(format!("Draft: {}", text_summary(&d.text))));
                    ui.small(tr("Spaces are kept. Empty text counts as a value; Clear removes it. At most 255 characters."));
                } else {
                    ui.label(tr("This removes the stored value; the field becomes Not set."));
                }
                (
                    if *clear {
                        "Confirm clear"
                    } else if matches!(d.data_type, DataType::Cost | DataType::StartDate | DataType::FinishDate) && original.is_some() {
                        "Replace value"
                    } else if matches!(d.data_type, DataType::Cost | DataType::StartDate | DataType::FinishDate) {
                        "Set value"
                    } else if d.data_type == DataType::Number && original.is_some() {
                        "Replace number"
                    } else if d.data_type == DataType::Number {
                        "Set number"
                    } else if d.data_type == DataType::Integer && original.is_some() {
                        "Replace integer"
                    } else if d.data_type == DataType::Integer {
                        "Set integer"
                    } else if d.data_type == DataType::Indicator && original.is_some() {
                        "Replace indicator"
                    } else if d.data_type == DataType::Indicator {
                        "Set indicator"
                    } else if original.is_some() {
                        "Replace text"
                    } else {
                        "Set text"
                    },
                    !clear,
)
            }
        };
        crate::kit::rule(ui);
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
                // Empty text is intentional and must remain saveable.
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
.and_then(|command| {
                    if let Some(copy) = d.prerequisite() {
                        self.apply(copy)?;
                    }
                    self.apply(command)
                })
.map(|()| {
                    "User field changed. Commit saves it; Undo and Redo are available.".into()
                });
            return (result.is_ok(), Some(result));
        }
        (close, None)
    }
}
