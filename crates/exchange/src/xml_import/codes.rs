//! XML activity codes and user fields (B30 follow-up (e)).
//!
//! Source of the element names, nesting and value labels: The 22.12 release XML schema
//!:
//! `ActivityCodeTypeType`, `ActivityCodeType`, `CodeAssignmentType` (Activity/Code), `UDFTypeType` and
//! `UDFAssignmentType` (the UDF child of Project, WBS, Activity, Resource and ResourceAssignment).
//! The records are written into the XER-shaped source as ACTVTYPE, ACTVCODE, TASKACTV, UDFTYPE and UDFVALUE,
//! the tables an XER import keeps, so the reviewed code and field routes read an XML-origin project exactly as
//! they read an XER one. A code value's Color (`#RRGGBB`) becomes ACTVCODE.color as the standard behaviour writes it (`RRGGBB`; xchgacct,
//! Kept in the original bytes only: Indicator and Code field types and their values (their XER storage has not been
//! captured), and fields of subject areas SAM does not import.
use super::{Result, Scope, at, date_cell};
use crate::xml::CompatXmlDocument;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const ACTVTYPE_FIELDS: &[&str] =
    &["actv_code_type_id", "actv_short_len", "seq_num", "actv_code_type", "proj_id", "wbs_id", "actv_code_type_scope", "super_flag"];
pub(super) const ACTVCODE_FIELDS: &[&str] =
    &["actv_code_id", "parent_actv_code_id", "actv_code_type_id", "actv_code_name", "short_name", "seq_num", "color"];
pub(super) const TASKACTV_FIELDS: &[&str] = &["task_id", "actv_code_type_id", "actv_code_id", "proj_id"];
pub(super) const UDFTYPE_FIELDS: &[&str] = &["udf_type_id", "table_name", "udf_type_label", "logical_data_type", "super_flag"];
pub(super) const UDFVALUE_FIELDS: &[&str] =
    &["udf_type_id", "fk_id", "proj_id", "udf_date", "udf_number", "udf_text", "udf_code_id"];

const CODE_TYPE: &[&str] = &[
    "CreateDate", "CreateUser", "EPSObjectId", "IsBaseline", "IsSecureCode", "IsTemplate", "LastUpdateDate", "LastUpdateUser",
    "Length", "Name", "ObjectId", "ProjectObjectId", "RefProjectObjectIds", "Scope", "SequenceNumber",
];
const CODE_VALUE: &[&str] = &[
    "CodeTypeName", "CodeTypeObjectId", "CodeTypeScope", "CodeValue", "Color", "CreateDate", "CreateUser", "Description",
    "LastUpdateDate", "LastUpdateUser", "ObjectId", "ParentObjectId", "ProjectObjectId", "SequenceNumber",
];
const CODE_ASSIGNMENT: &[&str] = &["TypeObjectId", "ValueObjectId"];
const UDF_TYPE: &[&str] = &[
    "CreateDate", "CreateUser", "DataType", "IsCalculated", "IsConditional", "IsSecureCode", "LastUpdateDate", "LastUpdateUser",
    "ObjectId", "SubjectArea", "Title",
];
const UDF_VALUE: &[&str] = &[
    "TypeObjectId", "CodeObjectId", "CostValue", "IntegerValue", "IndicatorValue", "DoubleValue", "TextValue", "StartDateValue",
    "FinishDateValue",
];
/// The value elements of a UDF child (every UDF_VALUE element but TypeObjectId).
const UDF_CELLS: &[&str] =
    &["CodeObjectId", "CostValue", "IntegerValue", "IndicatorValue", "DoubleValue", "TextValue", "StartDateValue", "FinishDateValue"];
const SCOPES: &[(&str, &str)] = &[("Global", "AS_Global"), ("EPS", "AS_EPS"), ("Project", "AS_Project")];
/// The schema's SubjectArea labels, mapped to their XER table (night pass: expenses, steps, issues, risks and documents too);
/// only the step template item has none and stays in the original bytes.
const SUBJECTS: &[(&str, &str)] = &[
    ("Activity", "TASK"), ("Project", "PROJECT"), ("WBS", "PROJWBS"), ("Resource", "RSRC"), ("Resource Assignment", "TASKRSRC"),
    ("Activity Expense", "PROJCOST"), ("Activity Step", "TASKPROC"), ("Project Issue", "PROJISSU"), ("Project Risk", "PROJRISK"),
    ("Work Products and Documents", "DOCUMENT"),
    ("Activity Step Template Item", ""),
];
/// The schema's DataType labels with the XER logical type (as SAM's XER export names them) and the UDF child's
/// value element. Indicator and Code have no captured XER storage and are kept in the bytes only.
const DATA_TYPES: &[(&str, &str, &str)] = &[
    ("Text", "FT_TEXT", "TextValue"), ("Start Date", "FT_START_DATE", "StartDateValue"),
    ("Finish Date", "FT_END_DATE", "FinishDateValue"), ("Cost", "FT_MONEY", "CostValue"), ("Double", "FT_FLOAT", "DoubleValue"),
    ("Integer", "FT_INT", "IntegerValue"), ("Indicator", "", "IndicatorValue"), ("Code", "", "CodeObjectId"),
];

struct Pending {
    node: usize,
    table: &'static str,
    owner: String,
    what: String,
    path: &'static str,
}

#[derive(Default)]
pub(super) struct Tables {
    pub types: Vec<Vec<String>>,
    pub values: Vec<Vec<String>>,
    pub links: Vec<Vec<String>>,
    pub udf_types: Vec<Vec<String>>,
    pub udf_values: Vec<Vec<String>>,
    value_nodes: Vec<usize>,
    pending_links: Vec<Pending>,
    pending_fields: Vec<Pending>,
    /// UDF type ObjectId -> (XER table, value element) for the imported fields.
    fields: BTreeMap<String, (&'static str, &'static str)>,
    /// UDF types kept in the original bytes only.
    kept_fields: BTreeSet<String>,
}

fn account(s: &Scope, path: &str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) {
    for r in s.retained() {
        *kept.entry(format!("{path}/{r}")).or_default() += 1;
    }
    used.extend(s.used.iter().map(|u| format!("{path}/{u}")));
}

/// An optional whole number; empty when absent or nil.
fn opt_number(s: &mut Scope, name: &'static str) -> Result<String> {
    if s.opt(name)?.is_none() {
        return Ok(String::new());
    }
    s.number(name)
}

/// An xsd:boolean as an XER flag: absent, 0 or false is N; 1 or true is Y.
fn boolean(s: &mut Scope, name: &'static str) -> Result<String> {
    Ok(match s.opt(name)?.as_deref() {
        None | Some("0") | Some("false") => "N",
        Some("1") | Some("true") => "Y",
        Some(v) => return Err(at(s.doc, s.map[name], &format!("{}: element {name} {v:?} is not 0, 1, false or true", s.what))),
    }
.into())
}

/// A decimal as the standard behaviour writes xsd:int and xsd:double values: an optional minus sign, digits and, unless `whole`,
/// an optional fraction. Exponent forms are refused rather than read approximately.
fn decimal(v: &str, whole: bool) -> bool {
    let body = v.strip_prefix('-').unwrap_or(v);
    let (w, f) = body.split_once('.').unwrap_or((body, ""));
    !w.is_empty()
        && w.bytes().all(|b| b.is_ascii_digit())
        && f.bytes().all(|b| b.is_ascii_digit())
        && !(body.contains('.') && (whole || f.is_empty()))
}

impl Tables {
    pub fn any(&self) -> bool {
        !self.types.is_empty() || !self.udf_types.is_empty()
    }

    /// An ActivityCodeType, at the top of the file (global and EPS code types) or in the Project.
    pub fn code_type(&mut self, doc: &CompatXmlDocument, n: usize, pid: &str, path: &'static str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) -> Result<()> {
        let mut s = Scope::new(doc, n, "ActivityCodeType", CODE_TYPE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ActivityCodeType {id}");
        if self.types.iter().any(|t| t[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let scope = s.pick("Scope", SCOPES)?;
        let owner = match scope.as_str() {
            "AS_Project" => {
                let owner = s.number("ProjectObjectId")?;
                if owner != pid {
                    return Err(at(doc, n, &format!("{}: a project code type of another project", s.what)));
                }
                owner
            }
            "AS_EPS" => s.number("EPSObjectId")?,
            _ => String::new(),
        };
        let row = vec![
            id, opt_number(&mut s, "Length")?, opt_number(&mut s, "SequenceNumber")?, s.req("Name")?, owner, String::new(), scope,
            boolean(&mut s, "IsSecureCode")?,
        ];
        self.types.push(row);
        account(&s, path, kept, used);
        Ok(())
    }

    /// An ActivityCode (a code value), at the top of the file or in the Project.
    pub fn code_value(&mut self, doc: &CompatXmlDocument, n: usize, path: &'static str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) -> Result<()> {
        let mut s = Scope::new(doc, n, "ActivityCode", CODE_VALUE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ActivityCode {id}");
        let row = vec![
            id, opt_number(&mut s, "ParentObjectId")?, s.number("CodeTypeObjectId")?, s.opt("Description")?.unwrap_or_default(),
            s.req("CodeValue")?, opt_number(&mut s, "SequenceNumber")?,
            // The standard `#RRGGBB` as the XER's `RRGGBB`; any other text is left in the original bytes (never a refusal).
            match s.opt("Color")? {
                Some(c) if c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()) => c[1..].to_ascii_uppercase(),
                _ => String::new(),
            },
        ];
        self.values.push(row);
        self.value_nodes.push(n);
        account(&s, path, kept, used);
        Ok(())
    }

    /// A UDFType (user field definition), at the top of the file.
    pub fn field_type(&mut self, doc: &CompatXmlDocument, n: usize, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) -> Result<()> {
        let mut s = Scope::new(doc, n, "UDFType", UDF_TYPE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("UDFType {id}");
        if self.fields.contains_key(&id) || self.kept_fields.contains(&id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let subject = s.req("SubjectArea")?;
        let table = SUBJECTS.iter().find(|(k, _)| *k == subject).map(|(_, t)| *t).ok_or_else(|| {
            at(doc, s.map["SubjectArea"], &format!("{}: element SubjectArea {subject:?} is not a source subject area", s.what))
        })?;
        let data = s.req("DataType")?;
        let &(_, logical, element) = DATA_TYPES.iter().find(|(k, _, _)| *k == data).ok_or_else(|| {
            at(doc, s.map["DataType"], &format!("{}: element DataType {data:?} is not a source field type", s.what))
        })?;
        let title = s.req("Title")?;
        if table.is_empty() || logical.is_empty() {
            self.kept_fields.insert(id);
            *kept.entry(format!("UDFType ({subject}, {data})")).or_default() += 1;
            return Ok(());
        }
        let secure = boolean(&mut s, "IsSecureCode")?;
        self.fields.insert(id.clone(), (table, element));
        self.udf_types.push(vec![id, table.into(), title, logical.into(), secure]);
        account(&s, "UDFType", kept, used);
        Ok(())
    }

    /// An Activity's Code child, read once every code type and value is known.
    pub fn link(&mut self, node: usize, activity: &str, what: &str) {
        self.pending_links.push(Pending { node, table: "TASK", owner: activity.into(), what: what.into(), path: "Project/Activity/Code" });
    }

    /// A UDF child of the Project, a WBS node, an Activity, a Resource or a ResourceAssignment.
    pub fn field(&mut self, node: usize, table: &'static str, owner: &str, what: &str, path: &'static str) {
        self.pending_fields.push(Pending { node, table, owner: owner.into(), what: what.into(), path });
    }

    /// Checks every reference and writes the code links and field values.
    pub fn finish(&mut self, doc: &CompatXmlDocument, pid: &str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) -> Result<()> {
        let type_ids: BTreeSet<String> = self.types.iter().map(|t| t[0].clone()).collect();
        let mut value_type: BTreeMap<String, String> = BTreeMap::new();
        for (v, &n) in self.values.iter().zip(&self.value_nodes) {
            if !type_ids.contains(&v[2]) {
                return Err(at(doc, n, &format!("ActivityCode {}: CodeTypeObjectId {} names no ActivityCodeType in the file", v[0], v[2])));
            }
            if value_type.insert(v[0].clone(), v[2].clone()).is_some() {
                return Err(at(doc, n, &format!("ActivityCode {}: the ObjectId appears twice", v[0])));
            }
        }
        for (v, &n) in self.values.iter().zip(&self.value_nodes) {
            if !v[1].is_empty() && value_type.get(&v[1]) != Some(&v[2]) {
                return Err(at(doc, n, &format!("ActivityCode {}: ParentObjectId {} names no value of the same code type", v[0], v[1])));
            }
        }
        let mut linked = BTreeSet::new();
        for p in std::mem::take(&mut self.pending_links) {
            let mut s = Scope::new(doc, p.node, &format!("{} Code", p.what), CODE_ASSIGNMENT, &[])?;
            let (code_type, value) = (s.number("TypeObjectId")?, s.number("ValueObjectId")?);
            if value_type.get(&value) != Some(&code_type) {
                return Err(at(doc, p.node, &format!("{}: ValueObjectId {value} is not a value of ActivityCodeType {code_type} in the file", s.what)));
            }
            if !linked.insert((p.owner.clone(), code_type.clone())) {
                return Err(at(doc, p.node, &format!("{}: two values of ActivityCodeType {code_type}", p.what)));
            }
            self.links.push(vec![p.owner, code_type, value, pid.to_owned()]);
            account(&s, p.path, kept, used);
        }
        let mut valued = BTreeSet::new();
        for p in std::mem::take(&mut self.pending_fields) {
            let mut s = Scope::new(doc, p.node, &format!("{} UDF", p.what), UDF_VALUE, &[])?;
            let field = s.number("TypeObjectId")?;
            s.what = format!("{} UDF {field}", p.what);
            if self.kept_fields.contains(&field) {
                *kept.entry(p.path.to_owned()).or_default() += 1;
                continue;
            }
            let Some(&(table, element)) = self.fields.get(&field) else {
                return Err(at(doc, p.node, &format!("{}: TypeObjectId {field} names no UDFType in the file", s.what)));
            };
            if table != p.table {
                return Err(at(doc, p.node, &format!("{}: field {field} belongs to {table} records, not {}", s.what, p.table)));
            }
            for &other in UDF_CELLS {
                if other != element && s.opt(other)?.is_some() {
                    return Err(at(doc, s.map[other], &format!("{}: element {other} does not match the field's type ({element} expected)", s.what)));
                }
            }
            let Some(v) = s.opt(element)? else {
                return Err(at(doc, p.node, &format!("{}: element {element} is missing", s.what)));
            };
            let (date, number, text) = match element {
                "TextValue" => (String::new(), String::new(), v),
                "StartDateValue" | "FinishDateValue" => {
                    let d = date_cell(&v).map_err(|e| at(doc, s.map[element], &format!("{}: element {element} {e}", s.what)))?;
                    (d, String::new(), String::new())
                }
                _ => {
                    if !decimal(&v, element == "IntegerValue") {
                        return Err(at(doc, s.map[element], &format!("{}: element {element} {v:?} is not a plain decimal number", s.what)));
                    }
                    (String::new(), v, String::new())
                }
            };
            if !valued.insert((field.clone(), p.table, p.owner.clone())) {
                return Err(at(doc, p.node, &format!("{}: two values of the same field", s.what)));
            }
            // A resource's value has no project (the standard XER mapping, as SAM's XER export writes it).
            let proj = if p.table == "RSRC" { String::new() } else { pid.to_owned() };
            self.udf_values.push(vec![field, p.owner, proj, date, number, text, String::new()]);
            account(&s, p.path, kept, used);
        }
        Ok(())
    }
}

/// The text of an element's ObjectId child (already checked by the record's own reader).
pub(super) fn object_id(doc: &CompatXmlDocument, n: usize) -> String {
    doc.kids(n).iter().find(|&&k| doc.compat_name(k) == Some("ObjectId")).map(|&k| doc.text_of(k).to_owned()).unwrap_or_default()
}
