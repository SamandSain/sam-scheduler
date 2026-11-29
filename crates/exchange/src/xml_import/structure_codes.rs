//! XML project and resource codes (B30 follow-up (i)).
//!
//! Source of the element names: The 22.12 release XML schema (`refapibo.xsd`; copy in
//! `ResourceCode` at the top of the file (ProjectCodeTypeType, ProjectCodeType, ResourceCodeTypeType,
//! ResourceCodeType), assigned by a `Code` child of the Project or a Resource (CodeAssignmentType) or by top-level
//! `ProjectCodeAssignment` / `ResourceCodeAssignment` records. They are written into the XER-shaped source as
//! PCATTYPE, PCATVAL, PROJPCAT, RCATTYPE, RCATVAL and RSRCRCAT with the columns the XER code readers use
//! (`enterprise_codes_xer`, `structure_codes_xer`), so an XML-origin project's codes go through the same reviewed
//! codes workflow as an XER's.
use super::{Result, Scope, at};
use crate::xml::CompatXmlDocument;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Spec {
    pub what: &'static str,
    pub type_element: &'static str,
    pub value_element: &'static str,
    pub assignment_element: &'static str,
    pub type_table: &'static str,
    pub value_table: &'static str,
    pub link_table: &'static str,
    pub type_fields: &'static [&'static str],
    pub value_fields: &'static [&'static str],
    pub link_fields: &'static [&'static str],
    type_known: &'static [&'static str],
    value_known: &'static [&'static str],
    assignment_known: &'static [&'static str],
    owner: &'static str,
    owner_kind: &'static str,
    assignment_type: &'static str,
    assignment_value: &'static str,
}

pub(super) static PROJECT: Spec = Spec {
    what: "project",
    type_element: "ProjectCodeType",
    value_element: "ProjectCode",
    assignment_element: "ProjectCodeAssignment",
    type_table: "PCATTYPE",
    value_table: "PCATVAL",
    link_table: "PROJPCAT",
    type_fields: &["proj_catg_type_id", "seq_num", "proj_catg_short_len", "proj_catg_type", "super_flag"],
    value_fields: &["proj_catg_id", "proj_catg_type_id", "seq_num", "proj_catg_short_name", "parent_proj_catg_id", "proj_catg_name"],
    link_fields: &["proj_id", "proj_catg_type_id", "proj_catg_id"],
    type_known: &[
        "CreateDate", "CreateUser", "IsSecureCode", "LastUpdateDate", "LastUpdateUser", "Length", "MaxCodeValueWeight", "Name", "ObjectId",
        "SequenceNumber", "Weight",
    ],
    value_known: &[
        "CodeTypeName", "CodeTypeObjectId", "CodeValue", "CreateDate", "CreateUser", "Description", "LastUpdateDate", "LastUpdateUser",
        "ObjectId", "ParentObjectId", "SequenceNumber", "Weight",
    ],
    assignment_known: &[
        "CreateDate", "CreateUser", "IsBaseline", "IsTemplate", "LastUpdateDate", "LastUpdateUser", "ProjectCodeDescription",
        "ProjectCodeObjectId", "ProjectCodeTypeName", "ProjectCodeTypeObjectId", "ProjectCodeValue", "ProjectId", "ProjectName",
        "ProjectObjectId",
    ],
    owner: "ProjectObjectId",
    owner_kind: "Project",
    assignment_type: "ProjectCodeTypeObjectId",
    assignment_value: "ProjectCodeObjectId",
};

pub(super) static RESOURCE: Spec = Spec {
    what: "resource",
    type_element: "ResourceCodeType",
    value_element: "ResourceCode",
    assignment_element: "ResourceCodeAssignment",
    type_table: "RCATTYPE",
    value_table: "RCATVAL",
    link_table: "RSRCRCAT",
    type_fields: &["rsrc_catg_type_id", "seq_num", "rsrc_catg_short_len", "rsrc_catg_type", "super_flag"],
    value_fields: &["rsrc_catg_id", "rsrc_catg_type_id", "seq_num", "rsrc_catg_short_name", "parent_rsrc_catg_id", "rsrc_catg_name"],
    link_fields: &["rsrc_id", "rsrc_catg_type_id", "rsrc_catg_id"],
    type_known: &[
        "CreateDate", "CreateUser", "IsSecureCode", "LastUpdateDate", "LastUpdateUser", "Length", "Name", "ObjectId", "SequenceNumber",
    ],
    value_known: &[
        "CodeTypeName", "CodeTypeObjectId", "CodeValue", "CreateDate", "CreateUser", "Description", "LastUpdateDate", "LastUpdateUser",
        "ObjectId", "ParentObjectId", "SequenceNumber",
    ],
    assignment_known: &[
        "CreateDate", "CreateUser", "LastUpdateDate", "LastUpdateUser", "ResourceCodeDescription", "ResourceCodeObjectId",
        "ResourceCodeTypeName", "ResourceCodeTypeObjectId", "ResourceCodeValue", "ResourceId", "ResourceName", "ResourceObjectId",
    ],
    owner: "ResourceObjectId",
    owner_kind: "Resource",
    assignment_type: "ResourceCodeTypeObjectId",
    assignment_value: "ResourceCodeObjectId",
};

const CODE_ASSIGNMENT: &[&str] = &["TypeObjectId", "ValueObjectId"];

/// One subject's code records, gathered from the file.
pub(super) struct Codes {
    pub spec: &'static Spec,
    pub types: Vec<usize>,
    pub values: Vec<usize>,
    pub assignments: Vec<usize>,
    /// (Code child node, owner ObjectId).
    pub children: Vec<(usize, String)>,
}
impl Codes {
    pub fn new(spec: &'static Spec) -> Self {
        Self { spec, types: vec![], values: vec![], assignments: vec![], children: vec![] }
    }
    /// Takes a top-level element if it is one of this subject's records.
    pub fn take(&mut self, name: &str, node: usize) -> bool {
        let s = self.spec;
        let list = if name == s.type_element {
            &mut self.types
        } else if name == s.value_element {
            &mut self.values
        } else if name == s.assignment_element {
            &mut self.assignments
        } else {
            return false;
        };
        list.push(node);
        true
    }
}

#[derive(Default)]
pub(super) struct Rows {
    pub types: Vec<Vec<String>>,
    pub values: Vec<Vec<String>>,
    pub links: Vec<Vec<String>>,
}

fn account(s: &Scope, path: &str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) {
    for r in s.retained() {
        *kept.entry(format!("{path}/{r}")).or_default() += 1;
    }
    used.extend(s.used.iter().map(|u| format!("{path}/{u}")));
}

fn opt_number(s: &mut Scope, name: &'static str) -> Result<String> {
    if s.opt(name)?.is_none() {
        return Ok(String::new());
    }
    s.number(name)
}

/// Reads one subject's code types, values and assignments. `owners` are the ObjectIds codes may be assigned to.
pub(super) fn read(doc: &CompatXmlDocument, c: &Codes, owners: &BTreeSet<String>, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) -> Result<Rows> {
    let spec = c.spec;
    let mut rows = Rows::default();
    let mut type_ids = BTreeSet::new();
    for &n in &c.types {
        let mut s = Scope::new(doc, n, spec.type_element, spec.type_known, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("{} {id}", spec.type_element);
        if !type_ids.insert(id.clone()) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let secure = match s.opt("IsSecureCode")?.as_deref() {
            None | Some("0") | Some("false") => "N",
            Some("1") | Some("true") => "Y",
            Some(v) => return Err(at(doc, s.map["IsSecureCode"], &format!("{}: element IsSecureCode {v:?} is not 0 or 1", s.what))),
        };
        let row = vec![id, opt_number(&mut s, "SequenceNumber")?, opt_number(&mut s, "Length")?, s.req("Name")?, secure.into()];
        rows.types.push(row);
        account(&s, spec.type_element, kept, used);
    }
    let mut value_type: BTreeMap<String, String> = BTreeMap::new();
    let mut value_nodes = vec![];
    for &n in &c.values {
        let mut s = Scope::new(doc, n, spec.value_element, spec.value_known, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("{} {id}", spec.value_element);
        let code_type = s.number("CodeTypeObjectId")?;
        if !type_ids.contains(&code_type) {
            return Err(at(doc, n, &format!("{}: CodeTypeObjectId {code_type} names no {} in the file", s.what, spec.type_element)));
        }
        if value_type.insert(id.clone(), code_type.clone()).is_some() {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let row = vec![
            id, code_type, opt_number(&mut s, "SequenceNumber")?, s.req("CodeValue")?, opt_number(&mut s, "ParentObjectId")?,
            s.opt("Description")?.unwrap_or_default(),
        ];
        rows.values.push(row);
        value_nodes.push(n);
        account(&s, spec.value_element, kept, used);
    }
    for (v, &n) in rows.values.iter().zip(&value_nodes) {
        if !v[4].is_empty() && value_type.get(&v[4]) != Some(&v[1]) {
            return Err(at(doc, n, &format!("{} {}: ParentObjectId {} names no value of the same code type", spec.value_element, v[0], v[4])));
        }
    }
    let mut linked = BTreeSet::new();
    let mut link = |n: usize, owner: String, code_type: String, value: String, what: &str| -> Result<()> {
        if !owners.contains(&owner) {
            return Err(at(doc, n, &format!("{what}: {} {owner} is not in the file", spec.owner_kind)));
        }
        if value_type.get(&value) != Some(&code_type) {
            return Err(at(doc, n, &format!("{what}: value {value} is not a value of {} {code_type} in the file", spec.type_element)));
        }
        if !linked.insert((owner.clone(), code_type.clone())) {
            return Err(at(doc, n, &format!("{what}: two values of {} {code_type} on {} {owner}", spec.type_element, spec.owner_kind)));
        }
        rows.links.push(vec![owner, code_type, value]);
        Ok(())
    };
    for (n, owner) in &c.children {
        let mut s = Scope::new(doc, *n, &format!("{} {owner} Code", spec.owner_kind), CODE_ASSIGNMENT, &[])?;
        let (code_type, value) = (s.number("TypeObjectId")?, s.number("ValueObjectId")?);
        let what = s.what.clone();
        link(*n, owner.clone(), code_type, value, &what)?;
        account(&s, &format!("{}/Code", spec.owner_kind), kept, used);
    }
    for &n in &c.assignments {
        let mut s = Scope::new(doc, n, spec.assignment_element, spec.assignment_known, &[])?;
        let owner = s.number(spec.owner)?;
        let (code_type, value) = (s.number(spec.assignment_type)?, s.number(spec.assignment_value)?);
        s.what = format!("{} ({owner}, {value})", spec.assignment_element);
        let what = s.what.clone();
        link(n, owner, code_type, value, &what)?;
        account(&s, spec.assignment_element, kept, used);
    }
    let _ = spec.what;
    Ok(rows)
}
