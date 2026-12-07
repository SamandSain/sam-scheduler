//! Custom Activities table fields in a report (INTERFACE-007, INTERFACE-014, INTERFACE-015): the
//! values of activity codes, activity fields, project codes and resource codes as table columns,
//! filter rule inputs and group levels, and the checks that a layout names only what the project
//! holds. Read-only over the project document.
use crate::Result;
use sam_domain::{
    activity_codes::{ActivityCode, CodeAssignment, CodeValue},
    activity_udf::{DataType, Definition, FieldValue},
    layout_fields::{compare_of, CustomField, FieldCompare, FieldSource},
    layouts::{ActivityLayout, GroupBy},
    schedule::Activity,
    structure_codes::{Codes, Subject},
    workspace::ProjectDocument,
};
use std::collections::BTreeMap;

/// One code type as the layout reads it: its name and its values (name and parent by ID).
#[derive(Default)]
struct Type {
    name: String,
    values: BTreeMap<String, (String, Option<String>)>,
}
impl Type {
    fn of(name: &str, values: &[CodeValue]) -> Self {
        Self { name: name.into(), values: values.iter().map(|v| (v.id.clone(), (v.name.clone(), v.parent_id.clone()))).collect() }
    }
    /// The value ID followed by its ancestors' IDs, joined by U+0001 (what "is within" reads).
    fn path(&self, value: &str) -> String {
        let mut out = vec![value.to_owned()];
        let mut at = self.values.get(value).and_then(|v| v.1.clone());
        while let Some(parent) = at {
            if out.len() > 64 {
                break;
            }
            at = self.values.get(&parent).and_then(|v| v.1.clone());
            out.push(parent);
        }
        out.join("\u{1}")
    }
}

/// Everything the custom fields read, gathered once per report.
pub(crate) struct FieldData {
    project_id: String,
    activity_codes: BTreeMap<String, Type>,
    activity_values: BTreeMap<(String, String), String>,
    udfs: BTreeMap<String, (String, DataType)>,
    udf_values: BTreeMap<(String, String), (DataType, String)>,
    project_codes: BTreeMap<String, Type>,
    resource_codes: BTreeMap<String, Type>,
    /// (subject, subject ID, code type ID) to the assigned value ID.
    structure_values: BTreeMap<(Subject, String, String), String>,
    resources: BTreeMap<String, String>,
    /// Project, WBS and resource fields (LAYOUTS-3): (subject, field ID) to name and data type.
    subject_udfs: BTreeMap<(sam_domain::subject_udf::Subject, String), (String, sam_domain::subject_udf::DataType)>,
    /// (subject, subject ID, field ID) to the value.
    subject_values: BTreeMap<(sam_domain::subject_udf::Subject, String, String), String>,
}

fn udf_text(value: &FieldValue) -> String {
    match value {
        FieldValue::Text(v) => v.text.clone(),
        FieldValue::Indicator(v) => serde_json::to_value(&v.color).ok().and_then(|c| c.as_str().map(str::to_owned)).unwrap_or_default(),
        FieldValue::Integer(v) => String::from(v.integer.clone()),
        FieldValue::Number(v) => String::from(v.number.clone()),
        FieldValue::Exact(v) => v.value.clone(),
    }
}
/// Sort key of an exact number: sorts as the number does.
fn number_key(text: &str) -> String {
    match sam_domain::layout_fields::exact_number(text) {
        Some(n) => format!("{:041}", n + 10i128.pow(30)),
        None => text.to_owned(),
    }
}
fn capitalised(word: &str) -> String {
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A group level's value for one activity: (order flag, sort key, raw key, label). Order flag 1
/// (No value) sorts after every value.
pub(crate) type Level = (u8, Vec<String>, String, String);

impl FieldData {
    pub(crate) fn new(d: &ProjectDocument) -> Self {
        // An imported project's codes, fields and resources are the ones its file holds (resource_copy::view_document).
        let shown = crate::resource_copy::view_document(d);
        Self::from_shown(&shown)
    }
    /// `new` for a document already shown through `view_document` (a report reads it once, not once per use).
    pub(crate) fn from_shown(d: &ProjectDocument) -> Self {
        // A code value typed from a file is `V<number>` with the standard short name as its name and the standard description as its
        // description: The standard behaviour shows the short name as the code value, so a layout reads, tests and groups on that (a value SAM
        // made keeps its own ID as the standard short name, as its export writes it).
        let from_file = d.has_compat_source();
        let short = |v: &CodeValue| -> CodeValue {
            if !from_file { return v.clone(); }
            CodeValue { id: v.name.clone(), name: if v.description.is_empty() { v.name.clone() } else { v.description.clone() }, description: String::new(), parent_id: None, color: None }
        };
        let activity_types: Vec<ActivityCode> = d
.activity_code_directory
.iter()
.filter(|v| ActivityCode::recognized(v))
.filter_map(|v| ActivityCode::read(v).ok())
.collect();
        let activity_codes = activity_types
.iter()
.map(|c| {
                let by_id: BTreeMap<&str, &CodeValue> = c.values.iter().map(|v| (v.id.as_str(), v)).collect();
                let values: Vec<CodeValue> = c.values.iter().map(|v| {
                    let mut value = short(v);
                    value.parent_id = v.parent_id.as_deref().and_then(|p| by_id.get(p)).map(|p| short(p).id).or_else(|| if from_file { None } else { v.parent_id.clone() });
                    value
                }).collect();
                (c.id.clone(), Type::of(&c.name, &values))
            })
.collect();
        let activity_values = d
.activity_code_assignments
.iter()
.filter(|v| CodeAssignment::recognized(v))
.filter_map(|v| CodeAssignment::read(v).ok())
.map(|r| {
                let shown = activity_types.iter().find(|c| c.id == r.code_id).and_then(|c| c.values.iter().find(|v| v.id == r.value_id)).map_or(r.value_id.clone(), |v| short(v).id);
                ((r.activity_id, r.code_id), shown)
            })
.collect();
        let udfs = d
.activity_udf_definitions
.iter()
.filter(|v| Definition::recognized(v))
.filter_map(|v| Definition::read(v).ok())
.map(|f| (f.id, (f.name, f.data_type)))
.collect::<BTreeMap<_, _>>();
        let udf_values = d
.activity_udf_values
.iter()
.filter(|v| FieldValue::recognized(v))
.filter_map(|v| FieldValue::read(v).ok())
.map(|v| ((v.activity_id().to_owned(), v.field_id().to_owned()), (v.data_type(), udf_text(&v))))
.collect();
        let codes = Codes::read(d).unwrap_or_default();
        let types_of = |subject| {
            codes
.types
.iter()
.filter(|t| t.subject == subject)
.map(|t| (t.id.clone(), Type::of(&t.name, &t.values)))
.collect::<BTreeMap<_, _>>()
        };
        Self {
            project_id: d.input.project.id.clone(),
            activity_codes,
            activity_values,
            udfs,
            udf_values,
            project_codes: types_of(Subject::Project),
            resource_codes: types_of(Subject::Resource),
            structure_values: codes.assignments.iter().map(|a| ((a.subject, a.subject_id.clone(), a.code_id.clone()), a.value_id.clone())).collect(),
            resources: d.resource_directory.iter().map(|r| (r.id.clone(), r.name.clone())).collect(),
            subject_udfs: sam_domain::subject_udf::Fields::read(d)
.map(|f| f.definitions.into_iter().map(|def| ((def.subject, def.id), (def.name, def.data_type))).collect())
.unwrap_or_default(),
            subject_values: sam_domain::subject_udf::Fields::read(d)
.map(|f| f.values.into_iter().map(|v| ((v.subject, v.subject_id, v.field_id), v.value)).collect())
.unwrap_or_default(),
        }
    }
    /// The subject a project, WBS or resource field source reads for one activity.
    fn udf_subject(&self, a: &Activity, source: FieldSource) -> Option<(sam_domain::subject_udf::Subject, String)> {
        use sam_domain::subject_udf::Subject as S;
        match source {
            FieldSource::ProjectUdf => Some((S::Project, self.project_id.clone())),
            FieldSource::WbsUdf => Some((S::Wbs, a.wbs.clone())),
            FieldSource::ResourceUdf => Some((S::Resource, self.primary(a)?)),
            _ => None,
        }
    }
    fn subject_of(source: FieldSource) -> Option<sam_domain::subject_udf::Subject> {
        use sam_domain::subject_udf::Subject as S;
        match source {
            FieldSource::ProjectUdf => Some(S::Project),
            FieldSource::WbsUdf => Some(S::Wbs),
            FieldSource::ResourceUdf => Some(S::Resource),
            _ => None,
        }
    }

    fn primary(&self, a: &Activity) -> Option<String> {
        sam_domain::primary_resource::primary_of(a).ok().flatten()
    }
    /// The assigned value ID and its code type, for a code source.
    fn code_value(&self, a: &Activity, source: FieldSource, id: &str) -> Option<(&Type, String)> {
        match source {
            FieldSource::ActivityCode => {
                let t = self.activity_codes.get(id)?;
                Some((t, self.activity_values.get(&(a.id.clone(), id.to_owned()))?.clone()))
            }
            FieldSource::ProjectCode => {
                let t = self.project_codes.get(id)?;
                Some((t, self.structure_values.get(&(Subject::Project, self.project_id.clone(), id.to_owned()))?.clone()))
            }
            FieldSource::ResourceCode => {
                let t = self.resource_codes.get(id)?;
                Some((t, self.structure_values.get(&(Subject::Resource, self.primary(a)?, id.to_owned()))?.clone()))
            }
            FieldSource::ActivityUdf | FieldSource::ProjectUdf | FieldSource::WbsUdf | FieldSource::ResourceUdf => None,
        }
    }
    /// The cell text of a custom column for one activity, none when it has no value.
    pub(crate) fn cell(&self, a: &Activity, field: &CustomField) -> Option<String> {
        match field.source {
            FieldSource::ActivityUdf => self.udf_values.get(&(a.id.clone(), field.id.clone())).map(|v| v.1.clone()).filter(|v| !v.is_empty()),
            FieldSource::ProjectUdf | FieldSource::WbsUdf | FieldSource::ResourceUdf => {
                let (subject, id) = self.udf_subject(a, field.source)?;
                self.subject_values.get(&(subject, id, field.id.clone())).cloned().filter(|v| !v.is_empty())
            }
            source => self.code_value(a, source, &field.id).map(|v| v.1),
        }
    }
    /// What a filter rule reads: the cell, or for "is within" the value with its ancestors.
    pub(crate) fn rule_value(&self, a: &Activity, field: &CustomField, within: bool) -> Option<String> {
        if within && !field.source.is_udf() {
            return self.code_value(a, field.source, &field.id).map(|(t, v)| t.path(&v));
        }
        self.cell(a, field)
    }
    /// The heading of a custom column.
    pub(crate) fn label(&self, field: &CustomField) -> String {
        let name = match field.source {
            FieldSource::ActivityCode => self.activity_codes.get(&field.id).map(|t| t.name.clone()),
            FieldSource::ActivityUdf => self.udfs.get(&field.id).map(|f| f.0.clone()),
            FieldSource::ProjectCode => self.project_codes.get(&field.id).map(|t| t.name.clone()),
            FieldSource::ResourceCode => self.resource_codes.get(&field.id).map(|t| t.name.clone()),
            source => Self::subject_of(source).and_then(|s| self.subject_udfs.get(&(s, field.id.clone()))).map(|f| f.0.clone()),
        };
        match name {
            Some(n) if !n.is_empty() && n != field.id => format!("{n} ({})", field.id),
            _ => field.id.clone(),
        }
    }
    /// A group level of one of the custom-field kinds, for one activity.
    pub(crate) fn level(&self, a: &Activity, by: GroupBy, id: &str) -> Level {
        let none = || (1, Vec::new(), String::new(), "No value".to_owned());
        match by {
            GroupBy::PrimaryResource => match self.primary(a) {
                Some(r) => {
                    let name = self.resources.get(&r).cloned().unwrap_or_default();
                    let label = if name.is_empty() { r.clone() } else { format!("{name} ({r})") };
                    (0, vec![r.to_lowercase(), r.clone()], r, label)
                }
                None => none(),
            },
            GroupBy::Udf => match self.udf_values.get(&(a.id.clone(), id.to_owned())) {
                Some((data_type, text)) if !text.is_empty() => {
                    let key = match compare_of(data_type) {
                        FieldCompare::Number => number_key(text),
                        _ => text.to_lowercase(),
                    };
                    let label = if *data_type == DataType::Indicator { capitalised(text) } else { text.clone() };
                    (0, vec![key, text.clone()], text.clone(), label)
                }
                _ => none(),
            },
            GroupBy::ProjectCode | GroupBy::ResourceCode => {
                let source = if by == GroupBy::ProjectCode { FieldSource::ProjectCode } else { FieldSource::ResourceCode };
                match self.code_value(a, source, id) {
                    Some((t, value)) => {
                        let name = t.values.get(&value).map(|v| v.0.clone()).unwrap_or_else(|| value.clone());
                        (0, vec![name.to_lowercase(), value.clone()], value, name)
                    }
                    None => none(),
                }
            }
            _ => none(),
        }
    }
}

/// A layout may name only codes, fields and code types the project holds, at save and at report.
/// An activity field must keep the data type the rule or column was built for.
pub(crate) fn check_fields(layout: &ActivityLayout, d: &ProjectDocument) -> Result<()> {
    check_fields_with(layout, &FieldData::new(d))
}
pub(crate) fn check_fields_with(layout: &ActivityLayout, data: &FieldData) -> Result<()> {
    let check = |field: &CustomField| -> Result<()> {
        let missing = |what: &str| -> Result<()> {
            Err(format!("The layout uses {what} \"{}\", which this project does not have. Choose one the project holds.", field.id).into())
        };
        match field.source {
            FieldSource::ActivityCode if !data.activity_codes.contains_key(&field.id) => missing("activity code"),
            FieldSource::ProjectCode if !data.project_codes.contains_key(&field.id) => missing("project code type"),
            FieldSource::ResourceCode if !data.resource_codes.contains_key(&field.id) => missing("resource code type"),
            FieldSource::ActivityUdf => match data.udfs.get(&field.id) {
                None => missing("activity field"),
                Some((_, t)) if compare_of(t) != field.compare => Err(format!(
                    "Activity field \"{}\" compares as {:?} in this project, not {:?}. Rebuild the column or rule from the field.",
                    field.id,
                    compare_of(t),
                    field.compare
)
.into()),
                Some(_) => Ok(()),
            },
            source @ (FieldSource::ProjectUdf | FieldSource::WbsUdf | FieldSource::ResourceUdf) => {
                let subject = FieldData::subject_of(source).expect("a field source");
                match data.subject_udfs.get(&(subject, field.id.clone())) {
                    None => missing(&format!("{} field", subject.label())),
                    Some((_, t)) if sam_domain::layout_fields::compare_of_subject(*t) != field.compare => Err(format!(
                        "{} field \"{}\" compares as {:?} in this project, not {:?}. Rebuild the column or rule from the field.",
                        source.label(),
                        field.id,
                        sam_domain::layout_fields::compare_of_subject(*t),
                        field.compare
)
.into()),
                    Some(_) => Ok(()),
                }
            }
            _ => Ok(()),
        }
    };
    layout.custom_columns.iter().try_for_each(&check)?;
    for filter in layout.filters.values() {
        for rule in filter.all_rules() {
            if let Some(field) = &rule.field {
                check(field)?;
            }
        }
    }
    for level in &layout.group_by {
        let Some(id) = &level.code else { continue };
        let field = match level.by {
            GroupBy::Udf => {
                let compare = data.udfs.get(id).map(|f| compare_of(&f.1)).unwrap_or_default();
                CustomField::new(FieldSource::ActivityUdf, id.clone(), compare)
            }
            GroupBy::ProjectCode => CustomField::new(FieldSource::ProjectCode, id.clone(), FieldCompare::Text),
            GroupBy::ResourceCode => CustomField::new(FieldSource::ResourceCode, id.clone(), FieldCompare::Text),
            _ => continue,
        };
        check(&field)?;
    }
    Ok(())
}
