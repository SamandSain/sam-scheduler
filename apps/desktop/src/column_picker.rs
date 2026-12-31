//! The layout dialog's custom columns and field pickers (INTERFACE-007, INTERFACE-014,
//! INTERFACE-015): activity code, activity field, project code and resource code columns, the
//! field choice of a filter rule and the ID choice of a group level. Edits the draft only.
use crate::lang::{told, tr, word};
use crate::theme::HintResponse;
use eframe::egui;
use sam_domain::{
    activity_codes::ActivityCode,
    activity_udf::Definition,
    layout_fields::{compare_of, CustomField, FieldCompare, FieldSource, MAX_CUSTOM_COLUMNS},
    layouts::{FilterOperator, FilterRule, GroupBy},
    structure_codes::{Codes, Subject},
    workspace::ProjectDocument,
};
use std::sync::Arc;

/// What the open project offers as custom fields, built when the dialog opens its editors.
#[derive(Clone, Debug, Default)]
pub struct FieldChoices {
    /// Every offered field with the text the pickers show for it.
    pub fields: Vec<(CustomField, String)>,
    /// UI-02 Select Code: each code field's values (value ID, "ID | name"), in the code's own order, for the
    /// value picker of a filter rule. A rule on a code compares the value ID.
    pub values: Vec<(FieldSource, String, Vec<(String, String)>)>,
}
impl FieldChoices {
    /// The values a filter rule on `field` can pick; empty for fields that are not codes.
    pub fn code_values(&self, field: &CustomField) -> &[(String, String)] {
        self.values.iter().find(|(s, id, _)| *s == field.source && *id == field.id).map_or(&[], |(_, _, v)| v.as_slice())
    }
    pub fn from_document(d: &ProjectDocument) -> Self {
        let mut values = Vec::new();
        let shown = |id: &str, name: &str| if name.is_empty() || name == id { id.to_owned() } else { format!("{id} | {name}") };
        for c in d.activity_code_directory.iter().filter(|v| ActivityCode::recognized(v)).filter_map(|v| ActivityCode::read(v).ok()) {
            values.push((FieldSource::ActivityCode, c.id.clone(), c.values.iter().map(|v| (v.id.clone(), shown(&v.id, &v.name))).collect()));
        }
        for t in &Codes::read(d).unwrap_or_default().types {
            let source = match t.subject {
                Subject::Project => FieldSource::ProjectCode,
                Subject::Resource => FieldSource::ResourceCode,
                _ => continue,
            };
            values.push((source, t.id.clone(), t.values.iter().map(|v| (v.id.clone(), shown(&v.id, &v.name))).collect()));
        }
        let mut fields = Vec::new();
        let mut add = |source: FieldSource, id: String, name: &str, compare: FieldCompare| {
            let shown = if name.is_empty() || name == id { format!("{}: {id}", source.label()) } else { format!("{}: {name} ({id})", source.label()) };
            fields.push((CustomField::new(source, id, compare), shown));
        };
        for c in d.activity_code_directory.iter().filter(|v| ActivityCode::recognized(v)).filter_map(|v| ActivityCode::read(v).ok()) {
            add(FieldSource::ActivityCode, c.id, &c.name, FieldCompare::Text);
        }
        for f in d.activity_udf_definitions.iter().filter(|v| Definition::recognized(v)).filter_map(|v| Definition::read(v).ok()) {
            add(FieldSource::ActivityUdf, f.id, &f.name, compare_of(&f.data_type));
        }
        let codes = Codes::read(d).unwrap_or_default();
        for t in &codes.types {
            match t.subject {
                Subject::Project => add(FieldSource::ProjectCode, t.id.clone(), &t.name, FieldCompare::Text),
                Subject::Resource => add(FieldSource::ResourceCode, t.id.clone(), &t.name, FieldCompare::Text),
                _ => {}
            }
        }
        // Project, WBS (the activity's WBS element) and resource (the primary resource) fields (LAYOUTS-3).
        use sam_domain::subject_udf::Subject as U;
        for f in sam_domain::subject_udf::Fields::read(d).map(|f| f.definitions).unwrap_or_default() {
            let source = match f.subject {
                U::Project => FieldSource::ProjectUdf,
                U::Wbs => FieldSource::WbsUdf,
                U::Resource => FieldSource::ResourceUdf,
                _ => continue,
            };
            add(source, f.id, &f.name, sam_domain::layout_fields::compare_of_subject(f.data_type));
        }
        Self { fields, values }
    }
    /// The text for a field, or its plain description when the project no longer offers it.
    pub fn shown(&self, field: &CustomField) -> String {
        self.fields.iter().find(|(f, _)| f.source == field.source && f.id == field.id).map_or_else(|| field.describe(), |(_, s)| s.clone())
    }
    /// The IDs a group level of this kind can name, with their names.
    pub fn level_ids(&self, by: GroupBy) -> Vec<(String, String)> {
        let source = match by {
            GroupBy::Code => FieldSource::ActivityCode,
            GroupBy::Udf => FieldSource::ActivityUdf,
            GroupBy::ProjectCode => FieldSource::ProjectCode,
            GroupBy::ResourceCode => FieldSource::ResourceCode,
            _ => return Vec::new(),
        };
        self.fields.iter().filter(|(f, _)| f.source == source).map(|(f, s)| (f.id.clone(), s.clone())).collect()
    }
    fn stash_id() -> egui::Id {
        egui::Id::new("layout-field-choices")
    }
    /// Keep the choices for the editors drawn after this call in the same frame.
    pub fn stash(self, ui: &egui::Ui) {
        ui.data_mut(|d| d.insert_temp(Self::stash_id(), Arc::new(self)));
    }
    pub fn stashed(ui: &egui::Ui) -> Arc<Self> {
        ui.data(|d| d.get_temp::<Arc<Self>>(Self::stash_id())).unwrap_or_default()
    }
}

/// The hint inside a rule's value box.
pub fn field_value_hint(compare: FieldCompare) -> &'static str {
    match compare {
        FieldCompare::Text => "Text, any capitalisation",
        FieldCompare::Number => "A number, for example 12 or 12.50",
        FieldCompare::Date => "YYYY-MM-DD or YYYY-MM-DD HH:MM",
    }
}

/// The operators a rule offers: its custom field's, else its catalog column's.
pub fn rule_operators(rule: &FilterRule) -> Vec<FilterOperator> {
    match &rule.field {
        Some(f) => f.operators(),
        None => FilterOperator::offered_for_column(rule.column),
    }
}

/// The field picker of a filter rule: the catalog columns, then the project's codes and fields.
pub fn rule_field_picker(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, rule: &mut FilterRule, choices: &FieldChoices, label: &egui::Response) {
    let shown = rule.field.as_ref().map_or_else(|| rule.column.label().to_owned(), |f| choices.shown(f));
    egui::ComboBox::from_id_salt(salt)
.selected_text(word(shown))
.show_ui(ui, |ui| {
            for c in sam_domain::layouts::ActivityColumn::ALL {
                if ui.selectable_label(rule.field.is_none() && rule.column == c, told(c.label())).clicked() {
                    rule.column = c;
                    rule.field = None;
                }
            }
            if !choices.fields.is_empty() {
                crate::kit::rule(ui);
            }
            for (f, text) in &choices.fields {
                let on = rule.field.as_ref().is_some_and(|r| r.source == f.source && r.id == f.id);
                if ui.selectable_label(on, told(text)).clicked() && !on {
                    rule.field = Some(f.clone());
                    rule.value.clear();
                    rule.high_value.clear();
                }
            }
        })
.response
.labelled_by(label.id);
}

/// The custom columns of the layout dialog: reorder, remove and add. Returns after editing the
/// draft's list; nothing is saved until the layout is.
pub fn custom_columns_editor(ui: &mut egui::Ui, columns: &mut Vec<CustomField>, choices: &FieldChoices) {
    egui::CollapsingHeader::new(tr("Code and field columns")).id_salt("layout-custom-columns").default_open(!columns.is_empty()).show(ui, |ui| {
        let mut swap = None;
        let mut remove = None;
        let count = columns.len();
        for (i, f) in columns.iter().enumerate() {
            crate::kit::row(ui, |ui| {
                ui.label(choices.shown(f));
                if ui.add_enabled(i > 0, crate::kit::cmd("Up")).with_hint(format!("Move {} up", f.describe())).clicked() {
                    swap = Some((i, i - 1));
                }
                if ui.add_enabled(i + 1 < count, crate::kit::cmd("Down")).with_hint(format!("Move {} down", f.describe())).clicked() {
                    swap = Some((i, i + 1));
                }
                if ui.add(crate::kit::cmd("Remove")).with_hint(format!("Remove {}", f.describe())).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some((a, b)) = swap {
            columns.swap(a, b);
        }
        if let Some(i) = remove {
            columns.remove(i);
        }
        let label = ui.label(tr("Add code or field column"));
        egui::ComboBox::from_id_salt("add-custom-column")
.selected_text(tr("Choose…"))
.show_ui(ui, |ui| {
                for (f, text) in &choices.fields {
                    let shown = columns.iter().any(|c| c.source == f.source && c.id == f.id);
                    if !shown && columns.len() < MAX_CUSTOM_COLUMNS && ui.selectable_label(false, told(text)).clicked() {
                        columns.push(f.clone());
                    }
                }
            })
.response
.labelled_by(label.id);
        if choices.fields.is_empty() {
            ui.small(tr("This project has no activity codes, activity fields, project codes or resource codes yet."));
        } else {
            ui.small(tr("Each column shows the value the activity has: its code value, its field value, the project's code value, or the code value of its primary resource. A blank cell means it has none. These columns come after the standard columns, are not totalled in group headings and cannot be sorted on."));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn operators_follow_the_field_and_the_choice_text_names_the_field() {
        let udf = CustomField::new(FieldSource::ActivityUdf, "Budget", FieldCompare::Number);
        let rule = FilterRule::on_field(udf.clone(), FilterOperator::Equals, "1");
        assert!(rule_operators(&rule).contains(&FilterOperator::IsBetween));
        assert!(!rule_operators(&rule).contains(&FilterOperator::Contains));
        let choices = FieldChoices { fields: vec![(udf.clone(), "Activity Field: Budget (Budget)".into())], values: Vec::new() };
        assert_eq!(choices.shown(&udf), "Activity Field: Budget (Budget)");
        assert_eq!(choices.level_ids(GroupBy::Udf).len(), 1);
        assert!(choices.level_ids(GroupBy::Wbs).is_empty());
    }

    #[test]
    fn select_code_offers_the_values_of_that_code_only() {
        let area = CustomField::new(FieldSource::ActivityCode, "AREA", FieldCompare::Text);
        let same_id_project = CustomField::new(FieldSource::ProjectCode, "AREA", FieldCompare::Text);
        let udf = CustomField::new(FieldSource::ActivityUdf, "AREA", FieldCompare::Text);
        let choices = FieldChoices {
            fields: Vec::new(),
            values: vec![
                (FieldSource::ActivityCode, "AREA".into(), vec![("N".into(), "N | North".into()), ("S".into(), "S | South".into())]),
                (FieldSource::ProjectCode, "AREA".into(), vec![("P1".into(), "P1".into())]),
            ],
        };
        let ids: Vec<&str> = choices.code_values(&area).iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["N", "S"]);
        assert_eq!(choices.code_values(&same_id_project).len(), 1);
        assert!(choices.code_values(&udf).is_empty());
    }

    #[test]
    fn code_values_come_from_the_project_activity_codes() {
        let mut s = sam_commands::Session::new(sam_commands::new_document("P", "Codes", "2152-01-01 08:00").unwrap()).unwrap();
        use sam_commands::Command;
        s.execute(Command::SaveActivityCodeDefinition { id: "AREA".into(), name: "Area".into(), max_length: 10, replace: false }).unwrap();
        let value = sam_domain::activity_codes::CodeValue { id: "N".into(), name: "North".into(), description: String::new(), parent_id: None, color: None };
        s.execute(Command::SaveActivityCodeValue { code_id: "AREA".into(), value, replace: false }).unwrap();
        let choices = FieldChoices::from_document(s.document());
        let area = CustomField::new(FieldSource::ActivityCode, "AREA", FieldCompare::Text);
        assert_eq!(choices.code_values(&area), [("N".to_owned(), "N | North".to_owned())]);
    }
}
