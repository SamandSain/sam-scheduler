use sam_domain::{
    activity_codes::{self, ActivityCode},
    activity_notebook, activity_udf,
    cpp::{Field, Mapping, Template},
    schedule::Activity,
    structure_codes, subject_udf,
    workspace::ProjectDocument,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct Candidate {
    pub label: String,
    pub mapping: Mapping,
    priority: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    ActivityUdf,
    GlobalCode,
    EpsCode,
    ProjectCode,
    WbsUdf,
    Notebook,
    ResourceCode,
    ResourceUdf,
    AssignmentCode,
    AssignmentUdf,
}

fn candidate(label: &str, mapping: Mapping, priority: Kind) -> Candidate {
    Candidate {
        label: label.into(),
        mapping,
        priority,
    }
}

fn retained_codes(doc: &ProjectDocument) -> Result<Vec<(String, String, Kind)>, String> {
    let Some(source) = doc
.source_xer
.as_ref()
.filter(|s| !sam_domain::legacy_names::is_xml_source_label(&s.encoding))
    else {
        return Ok(vec![]);
    };
    let (xer, owner) = crate::retained_project(source, Some(&doc.input.project.id))?;
    let Ok(table) = xer.table("ACTVTYPE") else {
        return Ok(vec![]);
    };
    let id = table.field("actv_code_type_id")?;
    let name = table.field("actv_code_type")?;
    let scope = table.field("actv_code_type_scope")?;
    let project = table.field("proj_id").ok();
    let mut seen = BTreeSet::new();
    let mut rows = vec![];
    for row in &table.rows {
        if row[id].is_empty() || !seen.insert(&row[id]) {
            return Err("CPP source has a missing or duplicate code type identity".into());
        }
        let kind = match row[scope].as_str() {
            "AS_Global" => Kind::GlobalCode,
            "AS_EPS" => Kind::EpsCode,
            "AS_Project" if project.is_some_and(|i| row[i] == owner) => Kind::ProjectCode,
            _ => return Err(format!("CPP cannot resolve code scope for {}", row[id])),
        };
        rows.push((format!("xer:{}", row[id]), row[name].clone(), kind));
    }
    Ok(rows)
}

pub fn candidates(doc: &ProjectDocument) -> Result<Vec<Candidate>, String> {
    let mut out = Vec::new();
    for raw in &doc.activity_code_directory {
        let code = ActivityCode::read(raw)?;
        out.push(candidate(
            &code.name,
            Mapping::ActivityCode {
                id: code.id,
                full_path: false,
            },
            Kind::ProjectCode,
));
    }
    for (id, name, kind) in retained_codes(doc)? {
        out.push(candidate(
            &name,
            Mapping::ActivityCode {
                id,
                full_path: false,
            },
            kind,
));
    }
    let (udfs, _) = activity_udf::edit_document(doc).or_else(|error| {
        if doc.activity_udf_definitions.is_empty() && doc.activity_udf_values.is_empty() {
            Ok((vec![], vec![]))
        } else {
            Err(error)
        }
    })?;
    for field in udfs {
        out.push(candidate(
            &field.name,
            Mapping::ActivityUdf { id: field.id },
            Kind::ActivityUdf,
));
    }
    if let Some(source) = doc
.source_xer
.as_ref()
.filter(|s| !sam_domain::legacy_names::is_xml_source_label(&s.encoding))
    {
        let fields =
            crate::source_activity_fields::read_for_project(source, &doc.input.project.id)?;
        for field in fields.definitions {
            out.push(candidate(
                &field.name,
                Mapping::ActivityUdf {
                    id: format!("xer:{}", field.source_field_id),
                },
                Kind::ActivityUdf,
));
        }
    }
    let fields = subject_udf::Fields::read(doc)?;
    for field in fields.definitions {
        let (mapping, kind) = match field.subject {
            subject_udf::Subject::Wbs => (Mapping::WbsUdf { id: field.id }, Kind::WbsUdf),
            subject_udf::Subject::Resource => {
                (Mapping::ResourceUdf { id: field.id }, Kind::ResourceUdf)
            }
            subject_udf::Subject::Assignment => {
                (Mapping::AssignmentUdf { id: field.id }, Kind::AssignmentUdf)
            }
            _ => continue,
        };
        out.push(candidate(&field.name, mapping, kind));
    }
    for code in structure_codes::Codes::read(doc)?.types {
        let (mapping, kind) = match code.subject {
            structure_codes::Subject::Resource => {
                (Mapping::ResourceCode { id: code.id }, Kind::ResourceCode)
            }
            structure_codes::Subject::Assignment => (
                Mapping::AssignmentCode { id: code.id },
                Kind::AssignmentCode,
),
            _ => continue,
        };
        out.push(candidate(&code.name, mapping, kind));
    }
    if let Some(src) = &doc.source_xer {
        let (xer, _) = crate::retained_project(src, Some(&doc.input.project.id))?;
        if let Ok(types) = xer.table("UDFTYPE") {
            let id = types.field("udf_type_id")?;
            let title = types.field("udf_type_label")?;
            let subject = types.field("table_name")?;
            let kind = types.field("logical_data_type")?;
            for row in &types.rows {
                if row[kind] != "FT_TEXT" {
                    continue;
                }
                let id = format!("xer:{}", row[id]);
                let (mapping, kind) = match row[subject].as_str() {
                    "RSRC" => (Mapping::ResourceUdf { id }, Kind::ResourceUdf),
                    "TASKRSRC" => (Mapping::AssignmentUdf { id }, Kind::AssignmentUdf),
                    _ => continue,
                };
                out.push(candidate(&row[title], mapping, kind));
            }
        }
    }
    if !doc.activity_notes.is_empty() {
        let mut topics = BTreeMap::new();
        for note in activity_notebook::edit_document(doc)? {
            if topics
.insert(note.topic_id.clone(), note.topic.clone())
.is_some_and(|name| name != note.topic)
            {
                return Err(format!(
                    "CPP topic {} has inconsistent titles",
                    note.topic_id
));
            }
        }
        for (id, name) in topics {
            out.push(candidate(&name, Mapping::Notebook { id }, Kind::Notebook));
        }
    }
    Ok(out)
}

fn priorities(field: Field) -> &'static [Kind] {
    use Kind::*;
    match field {
        Field::Description
        | Field::MilestoneLevel
        | Field::MilestoneLevelDescription
        | Field::JustificationFloatHigh
        | Field::JustificationLag => &[ActivityUdf, GlobalCode, EpsCode, ProjectCode],
        Field::Subtype | Field::RmtId | Field::HdvCiId => {
            &[GlobalCode, EpsCode, ActivityUdf, ProjectCode]
        }
        Field::WbsId | Field::JustificationWbs => {
            &[WbsUdf, ActivityUdf, GlobalCode, EpsCode, ProjectCode]
        }
        Field::Cam | Field::Evt | Field::JustificationEvt => {
            &[WbsUdf, GlobalCode, EpsCode, ActivityUdf, ProjectCode]
        }
        Field::JustificationConstraintHard
        | Field::JustificationConstraintSoft
        | Field::JustificationConstraintSecondary => {
            &[Notebook, ActivityUdf, GlobalCode, EpsCode, ProjectCode]
        }
        Field::Rpg => &[GlobalCode, EpsCode, ActivityUdf, ProjectCode, WbsUdf],
        Field::EuMinDays | Field::EuLikelyDays | Field::EuMaxDays | Field::JustificationEu => {
            &[ActivityUdf, GlobalCode, EpsCode, ProjectCode, WbsUdf]
        }
        Field::Eoc => &[ResourceCode, AssignmentCode, ResourceUdf, AssignmentUdf],
        Field::EvtJTaskId | Field::EvtJPercent => &[],
    }
}

pub fn auto_map(
    doc: &ProjectDocument,
    template: &mut Template,
    replace: bool,
) -> Result<(), String> {
    let candidates = candidates(doc)?;
    let mut fields = if replace {
        BTreeMap::new()
    } else {
        template.fields.clone()
    };
    for &field in Field::ALL {
        if fields.contains_key(&field) {
            continue;
        }
        for priority in priorities(field) {
            let mut matching = candidates.iter().filter(|c| {
                c.priority == *priority && c.label.eq_ignore_ascii_case(field.column())
            });
            if let Some(first) = matching.next() {
                if matching.next().is_some() {
                    return Err(format!(
                        "CPP Auto Map found several sources named {} at the same priority; choose one by ID",
                        field.column()
));
                }
                fields.insert(field, first.mapping.clone());
                break;
            }
        }
    }
    template.fields = fields;
    Ok(())
}

#[derive(Clone)]
struct Node {
    name: String,
    parent: Option<String>,
}

fn code_path(
    nodes: &BTreeMap<String, Node>,
    value: &str,
    full_path: bool,
) -> Result<String, String> {
    let mut current = value;
    let mut parts = vec![];
    let mut visited = BTreeSet::new();
    loop {
        if !visited.insert(current) {
            return Err(format!("CPP activity code parent cycle at {current}"));
        }
        let node = nodes
.get(current)
.ok_or_else(|| format!("Missing CPP activity code value or parent {current}"))?;
        if node.name.trim().is_empty()
            || node.name.trim() != node.name
            || node.name.chars().any(char::is_control)
            || (full_path && node.name.contains('.'))
        {
            return Err(format!("Invalid CPP code path component {:?}", node.name));
        }
        if full_path
            && nodes.iter().any(|(id, other)| {
                id != current
                    && node.parent == other.parent
                    && node.name.eq_ignore_ascii_case(&other.name)
            })
        {
            return Err(format!("Ambiguous CPP code path component {:?}", node.name));
        }
        parts.push(node.name.as_str());
        match node.parent.as_deref() {
            Some(parent) if full_path => current = parent,
            _ => break,
        }
    }
    parts.reverse();
    Ok(parts.join("."))
}

type Rows = BTreeMap<(String, String), String>;

pub(super) struct Projection<'a> {
    doc: &'a ProjectDocument,
    template: &'a Template,
    mapped: BTreeMap<Field, BTreeMap<String, String>>,
}

impl<'a> Projection<'a> {
    pub(super) fn new(doc: &'a ProjectDocument, template: &'a Template) -> Result<Self, String> {
        let mut mapped = BTreeMap::new();
        let mut built = Vec::<(Mapping, BTreeMap<String, String>)>::new();
        for (&field, source) in &template.fields {
            if field == Field::Eoc
                || matches!(
                    source,
                    Mapping::Constant { .. } | Mapping::ActivityName | Mapping::WbsId
)
            {
                continue;
            }
            let values = if let Some((_, values)) = built.iter().find(|(prior, _)| prior == source)
            {
                values.clone()
            } else {
                let values = match source {
                    Mapping::ActivityCode { id, full_path } => codes(doc, id, *full_path)?,
                    Mapping::ActivityUdf { id } => activity_values(doc, id)?,
                    Mapping::WbsUdf { id } => subject_values(doc, subject_udf::Subject::Wbs, id)?,
                    Mapping::Notebook { id } => {
                        let rows = activity_notebook::edit_document(doc)?;
                        if !rows.iter().any(|row| row.topic_id == *id) {
                            return Err(format!("Unknown CPP notebook topic {id}"));
                        }
                        rows.into_iter()
.filter(|r| &r.topic_id == id)
.map(|r| (r.activity_id, r.text))
.collect()
                    }
                    _ => return Err(format!("Invalid mapping for CPP field {}", field.column())),
                };
                built.push((source.clone(), values.clone()));
                values
            };
            mapped.insert(field, values);
        }
        Ok(Self {
            doc,
            template,
            mapped,
        })
    }

    pub(super) fn value(
        &self,
        activity: &Activity,
        field: Field,
) -> Result<Option<String>, String> {
        Ok(match self.template.fields.get(&field) {
            None => None,
            Some(Mapping::Constant { value }) => Some(value.clone()),
            Some(Mapping::ActivityName) => self.doc.activity_names.get(&activity.id).cloned(),
            Some(Mapping::WbsId) => Some(activity.wbs.clone()),
            Some(Mapping::WbsUdf { .. }) => self.mapped[&field].get(&activity.wbs).cloned(),
            Some(_) => self.mapped[&field].get(&activity.id).cloned(),
        })
    }
}

fn codes(
    doc: &ProjectDocument,
    id: &str,
    full_path: bool,
) -> Result<BTreeMap<String, String>, String> {
    let (nodes, rows): (Vec<_>, Rows) = if let Some(id) = id.strip_prefix("xer:") {
        let src = doc
.source_xer
.as_ref()
.ok_or("CPP code mapping needs retained XER data")?;
        if !retained_codes(doc)?
.iter()
.any(|(key, _, _)| key == &format!("xer:{id}"))
        {
            return Err(format!("Unknown retained CPP activity code {id}"));
        }
        let links =
            crate::source_activity_code_definitions::read_links(src, &doc.input.project.id)?;
        let rows = links
.assignments
.into_iter()
.filter(|row| row.source_code_type_id == id)
.map(|r| {
                (
                    (r.source_activity_id, r.source_code_type_id),
                    r.source_value_id,
)
            })
.collect();
        let nodes = links
.values
.into_iter()
.filter(|r| r.source_code_type_id == id)
.map(|r| {
                (
                    r.source_value_id,
                    Node {
                        name: r.short_name,
                        parent: r.parent_source_value_id,
                    },
)
            })
.collect();
        (nodes, rows)
    } else {
        let definitions = activity_codes::edit_document(doc)?;
        let definition = definitions
.into_iter()
.find(|c| c.id == id)
.ok_or_else(|| format!("Unknown CPP activity code {id}"))?;
        let rows = activity_codes::edit_assignments(doc)?
.into_iter()
.filter(|a| a.code_id == id)
.map(|a| ((a.activity_id, a.code_id), a.value_id))
.collect();
        let nodes = definition
.values
.into_iter()
.map(|v| {
                (
                    v.id,
                    Node {
                        name: v.name,
                        parent: v.parent_id,
                    },
)
            })
.collect();
        (nodes, rows)
    };
    let count = nodes.len();
    let nodes: BTreeMap<_, _> = nodes.into_iter().collect();
    if nodes.len() != count {
        return Err(format!("Repeated CPP code value ID for {id}"));
    }
    doc.input
.activities
.iter()
.filter_map(|a| {
            let key = if id.starts_with("xer:") {
                doc.activity_source_codes.get(&a.id).unwrap_or(&a.id)
            } else {
                &a.id
            };
            rows.get(&(key.clone(), id.strip_prefix("xer:").unwrap_or(id).into()))
.map(|value| code_path(&nodes, value, full_path).map(|code| (a.id.clone(), code)))
        })
.collect()
}

fn activity_values(doc: &ProjectDocument, id: &str) -> Result<BTreeMap<String, String>, String> {
    if let Some(id) = id.strip_prefix("xer:") {
        let src = doc
.source_xer
.as_ref()
.ok_or("CPP field mapping needs retained XER data")?;
        let fields = crate::source_activity_fields::read_for_project(src, &doc.input.project.id)?;
        if !fields.definitions.iter().any(|d| d.source_field_id == id) {
            return Err(format!("Unknown retained CPP activity text field {id}"));
        }
        let values: BTreeMap<_, _> = fields
.values
.into_iter()
.filter(|row| row.source_field_id == id)
.map(|row| (row.source_activity_id, row.text))
.collect();
        return Ok(doc
.input
.activities
.iter()
.filter_map(|a| {
                values
.get(doc.activity_source_codes.get(&a.id).unwrap_or(&a.id))
.map(|v| (a.id.clone(), v.clone()))
            })
.collect());
    }
    let (definitions, rows) = activity_udf::edit_document(doc)?;
    if !definitions.iter().any(|d| d.id == id) {
        return Err(format!("Unknown CPP activity field {id}"));
    }
    rows.into_iter()
.filter(|row| row.field_id() == id)
.map(|row| {
            let subject = row.activity_id().to_owned();
            let value = match row {
                activity_udf::FieldValue::Text(row) => row.text,
                activity_udf::FieldValue::Integer(row) => String::from(row.integer),
                activity_udf::FieldValue::Number(row) => String::from(row.number),
                activity_udf::FieldValue::Exact(row) => row.value,
                _ => return Err(format!("CPP cannot map indicator field {id}")),
            };
            Ok((subject, value))
        })
.collect()
}

pub(super) fn subject_values(
    doc: &ProjectDocument,
    subject: subject_udf::Subject,
    id: &str,
) -> Result<BTreeMap<String, String>, String> {
    let fields = subject_udf::Fields::read(doc)?;
    if fields.definition(subject, id).is_none() {
        return Err(format!("Unknown CPP subject field {id}"));
    }
    Ok(fields
.values
.into_iter()
.filter(|r| r.subject == subject && r.field_id == id)
.map(|row| (row.subject_id, row.value))
.collect())
}

pub(super) fn resource_codes(
    doc: &ProjectDocument,
    id: &str,
    assignment: bool,
) -> Result<BTreeMap<String, String>, String> {
    let codes = structure_codes::Codes::read(doc)?;
    let subject = if assignment {
        structure_codes::Subject::Assignment
    } else {
        structure_codes::Subject::Resource
    };
    let definition = codes
.code_type(subject, id)
.ok_or_else(|| format!("Unknown CPP resource code {id}"))?;
    codes
.assignments
.iter()
.filter(|r| r.subject == subject && r.code_id == id)
.map(|row| {
            let value = definition
.values
.iter()
.find(|v| v.id == row.value_id)
.ok_or("Missing CPP resource code value")?;
            Ok((row.subject_id.clone(), value.name.clone()))
        })
.collect()
}
