//! User-defined field tables (UDFTYPE, UDFVALUE): the project's activity, project,
//! WBS and resource field definitions and every saved value.
//! Edited by: UDF-3. A new table adds one line to `registry.rs`.
//!
//! Source of the mapping: the column lists and the Text rows of the retained
//! exports, plus the 22.12 release XER mapping
//! for the other logical types (FT_INT, FT_FLOAT, FT_MONEY, FT_START_DATE,
//! FT_END_DATE). Only FT_TEXT is captured from the standard behaviour; the other type names and the
//! empty `proj_id` of a resource value are the standard mapping, not a capture
//! (reference cases is still needed). An Indicator field is refused instead of
//! guessed, because the standard indicator storage has not been captured.
//! Values are SAM's exact strings: Integer, Number and Cost go to `udf_number`
//! unchanged, dates (`YYYY-MM-DD HH:MM`, the standard XER spelling) to `udf_date`.
use super::{field, Ctx, Record};
use sam_domain::{activity_udf, subject_udf};
use std::collections::BTreeMap;

const FIRST_TYPE_ID: usize = 6001;
const MAX_LABEL: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Integer,
    Number,
    Cost,
    Start,
    Finish,
}
impl Kind {
    fn logical(self) -> &'static str {
        match self {
            Self::Text => "FT_TEXT",
            Self::Integer => "FT_INT",
            Self::Number => "FT_FLOAT",
            Self::Cost => "FT_MONEY",
            Self::Start => "FT_START_DATE",
            Self::Finish => "FT_END_DATE",
        }
    }
}

struct Type {
    table: &'static str,
    local_id: String,
    name: String,
    kind: Kind,
    /// The udf_type_id the field is written under.
    xer_id: usize,
}

fn activity_kind(t: &activity_udf::DataType) -> Option<Kind> {
    use activity_udf::DataType as D;
    Some(match t {
        D::Text => Kind::Text,
        D::Indicator => return None,
        D::Integer => Kind::Integer,
        D::Number => Kind::Number,
        D::Cost => Kind::Cost,
        D::StartDate => Kind::Start,
        D::FinishDate => Kind::Finish,
    })
}
fn subject_kind(t: subject_udf::DataType) -> Option<Kind> {
    use subject_udf::DataType as D;
    Some(match t {
        D::Text => Kind::Text,
        D::Indicator => return None,
        D::Integer => Kind::Integer,
        D::Number => Kind::Number,
        D::Cost => Kind::Cost,
        D::StartDate => Kind::Start,
        D::FinishDate => Kind::Finish,
    })
}
/// The table a subject's fields belong to. Step templates have no table in this writer, so their fields refuse the
/// export instead of being dropped. Expenses (PROJCOST), risks (PRORISK) and work products (DOCUMENT) carry theirs the way
/// The standard XML does (night pass); the table names are the ones SAM's own export writes.
fn table_name(subject: subject_udf::Subject) -> Result<&'static str, String> {
    use subject_udf::Subject as S;
    Ok(match subject {
        S::Project => "PROJECT",
        S::Wbs => "PROJWBS",
        S::Resource => "RSRC",
        S::Assignment => "TASKRSRC",
        S::Step => "TASKPROC",
        S::Issue => "PROJISSU",
        S::Expense => "PROJCOST",
        S::Risk => "PROJRISK",
        S::WorkProduct => "DOCUMENT",
        S::StepTemplate => {
            return Err(format!(
                "XER export does not write the {} table yet, so it cannot carry their user-defined fields; export SAM project (.sam.json) to keep them",
                subject.area()
));
        }
    })
}

fn refuse_indicator(label: &str, name: &str) -> String {
    format!("{label} field {name:?} is an Indicator; the indicator storage is not captured yet, so XER cannot carry it. Export SAM project (.sam.json) to keep it")
}

/// The definitions in file order: activity fields, then project, WBS and resource
/// fields, each in stored order. Their position gives the type ID.
fn types(ctx: &Ctx) -> Result<Vec<Type>, String> {
    let doc = ctx.doc;
    let mut out: Vec<Type> = Vec::new();
    activity_udf::validate_document(doc)?;
    for value in &doc.activity_udf_definitions {
        if !activity_udf::Definition::recognized(value) {
            return Err("XER export cannot carry an activity field definition SAM does not recognize; use SAM project (.sam.json)".into());
        }
        let d = activity_udf::Definition::read(value)?;
        let kind = activity_kind(&d.data_type).ok_or_else(|| refuse_indicator("Activity", &d.name))?;
        out.push(Type { table: "TASK", local_id: d.id, name: d.name, kind, xer_id: 0 });
    }
    if !doc.subject_udfs.is_empty() {
        subject_udf::validate_document(doc)?;
        if doc.subject_udfs.iter().any(|row| !subject_udf::recognized(row)) {
            return Err("XER export cannot carry a project, WBS or resource field record SAM does not recognize; use SAM project (.sam.json)".into());
        }
        let fields = subject_udf::Fields::read(doc)?;
        for subject in subject_udf::Subject::ALL {
            for d in fields.definitions.iter().filter(|d| d.subject == subject) {
                let kind = subject_kind(d.data_type).ok_or_else(|| refuse_indicator(subject.label(), &d.name))?;
                out.push(Type { table: table_name(subject)?, local_id: d.id.clone(), name: d.name.clone(), kind, xer_id: 0 });
            }
        }
    }
    for t in &out {
        field(&t.name, MAX_LABEL, "XER User Defined Field name")?;
    }
    // UDFTYPE cell of the file's row (renames in place), never a new field and a removed one. A field SAM made takes the
    // next free number: from 6001, or from 900001 beside a retained file so it cannot meet a number the file holds.
    let file_id = |t: &Type| t.local_id.strip_prefix("UDF").filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse::<usize>().ok());
    let mut taken: std::collections::BTreeSet<usize> = out.iter().filter(|t| doc.source_xer.is_some()).filter_map(file_id).collect();
    let mut next = if doc.source_xer.is_some() { 900_001 } else { FIRST_TYPE_ID };
    let ids: Vec<usize> = out.iter().map(|t| {
        if doc.source_xer.is_some() && let Some(id) = file_id(t) {
            return id;
        }
        while taken.contains(&next) {
            next += 1;
        }
        taken.insert(next);
        next
    }).collect();
    for (t, id) in out.iter_mut().zip(ids) {
        t.xer_id = id;
    }
    Ok(out)
}

pub(super) fn udftype(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(types(ctx)?
.iter()
.map(|t| {
            row![
                "udf_type_id"=>t.xer_id,"table_name"=>t.table,"udf_type_name"=>format!("user_field_{}", t.xer_id),
                "udf_type_label"=>t.name,"logical_data_type"=>t.kind.logical(),"super_flag"=>"N",
                "indicator_expression"=>"","summary_indicator_expression"=>"","export_flag"=>""
            ]
        })
.collect())
}

struct Value {
    type_id: usize,
    fk: usize,
    proj: String,
    cell: String,
}

/// One UDFVALUE row for a value of `kind`: the value goes to the cell its type uses.
fn value_row(kind: Kind, v: &Value) -> Result<Record, String> {
    if kind == Kind::Text && v.cell.is_empty() {
        return Err("XER cannot carry an empty Text field value (an empty cell reads as no value); clear the value or export SAM project (.sam.json)".into());
    }
    let (date, number, text) = match kind {
        Kind::Text => ("", "", v.cell.as_str()),
        Kind::Integer | Kind::Number | Kind::Cost => ("", v.cell.as_str(), ""),
        Kind::Start | Kind::Finish => (v.cell.as_str(), "", ""),
    };
    Ok(row![
        "udf_type_id"=>v.type_id,"fk_id"=>v.fk,"proj_id"=>v.proj,
        "udf_date"=>date,"udf_number"=>number,"udf_text"=>text,"udf_code_id"=>""
    ])
}

fn activity_cell(value: &activity_udf::FieldValue) -> String {
    use activity_udf::FieldValue as V;
    match value {
        V::Text(v) => v.text.clone(),
        V::Indicator(_) => String::new(),
        V::Integer(v) => String::from(v.integer.clone()),
        V::Number(v) => String::from(v.number.clone()),
        V::Exact(v) => v.value.clone(),
    }
}

fn missing(label: &str, id: &str) -> String {
    format!("A field value names the {label} {id:?}, which is not in the exported project")
}

pub(super) fn udfvalue(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let doc = ctx.doc;
    // An unrecognized value is refused even with no field definitions.
    if doc.activity_udf_values.iter().any(|row| !activity_udf::FieldValue::recognized(row)) {
        return Err("XER export cannot carry an activity field value SAM does not recognize; use SAM project (.sam.json)".into());
    }
    let types = types(ctx)?;
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let index: BTreeMap<(&str, &str), usize> =
        types.iter().enumerate().map(|(i, t)| ((t.table, t.local_id.as_str()), i)).collect();
    let mut values: Vec<(usize, Value)> = Vec::new();
    for row in &doc.activity_udf_values {
        if !activity_udf::FieldValue::recognized(row) {
            return Err("XER export cannot carry an activity field value SAM does not recognize; use SAM project (.sam.json)".into());
        }
        let v = activity_udf::FieldValue::read(row)?;
        let i = *index
.get(&("TASK", v.field_id()))
.ok_or_else(|| format!("Activity field value names the unknown field {:?}", v.field_id()))?;
        let task = *ctx.task_ids.get(v.activity_id()).ok_or_else(|| missing("activity", v.activity_id()))?;
        values.push((i, Value { type_id: types[i].xer_id, fk: task, proj: "1000".into(), cell: activity_cell(&v) }));
    }
    if !doc.subject_udfs.is_empty() {
        let resources: BTreeMap<&str, usize> = ctx
.resources
.resources
.iter()
.filter_map(|r| {
                let get = |k: &str| r.iter().find(|(name, _)| *name == k).map(|(_, v)| v.as_str());
                Some((get("rsrc_short_name")?, get("rsrc_id")?.parse().ok()?))
            })
.collect();
        let fields = subject_udf::Fields::read(doc)?;
        let used = |s: subject_udf::Subject| fields.values.iter().any(|v| v.subject == s);
        let steps = if used(subject_udf::Subject::Step) { super::steps::step_ids(ctx)? } else { BTreeMap::new() };
        let issues = if used(subject_udf::Subject::Issue) { super::issue_tables::issue_ids(ctx)? } else { BTreeMap::new() };
        let expenses = if used(subject_udf::Subject::Expense) { super::expenses::expense_ids(ctx)? } else { BTreeMap::new() };
        let risks = if used(subject_udf::Subject::Risk) { super::risk_tables::risk_ids(ctx)? } else { BTreeMap::new() };
        let documents = if used(subject_udf::Subject::WorkProduct) { super::document_tables::document_ids(ctx)? } else { BTreeMap::new() };
        for v in fields.values {
            let table = table_name(v.subject)?;
            let i = *index
.get(&(table, v.field_id.as_str()))
.ok_or_else(|| format!("{} field value names the unknown field {:?}", v.subject.label(), v.field_id))?;
            let (fk, proj) = match v.subject {
                subject_udf::Subject::Project => (1000, "1000".to_string()),
                subject_udf::Subject::Wbs => (
                    *ctx.wbs_ids.get(v.subject_id.as_str()).ok_or_else(|| missing("WBS", &v.subject_id))?,
                    "1000".to_string(),
),
                subject_udf::Subject::Resource => (
                    *resources.get(v.subject_id.as_str()).ok_or_else(|| missing("resource", &v.subject_id))?,
                    String::new(),
),
                subject_udf::Subject::Assignment => (
                    super::enterprise_codes::assignment_xer_id(ctx, &v.subject_id)?
.parse()
.map_err(|_| missing("resource assignment", &v.subject_id))?,
                    "1000".to_string(),
),
                subject_udf::Subject::Step => {
                    (*steps.get(&v.subject_id).ok_or_else(|| missing("activity step", &v.subject_id))?, "1000".to_string())
                }
                subject_udf::Subject::Issue => {
                    (*issues.get(&v.subject_id).ok_or_else(|| missing("issue", &v.subject_id))?, "1000".to_string())
                }
                subject_udf::Subject::Expense => {
                    (*expenses.get(&v.subject_id).ok_or_else(|| missing("expense", &v.subject_id))?, "1000".to_string())
                }
                subject_udf::Subject::Risk => {
                    (*risks.get(&v.subject_id).ok_or_else(|| missing("risk", &v.subject_id))?, "1000".to_string())
                }
                subject_udf::Subject::WorkProduct => {
                    (*documents.get(&v.subject_id).ok_or_else(|| missing("work product", &v.subject_id))?, "1000".to_string())
                }
                other => return Err(table_name(other).err().unwrap_or_default()),
            };
            values.push((i, Value { type_id: types[i].xer_id, fk, proj, cell: v.value }));
        }
    }
    values.sort_by(|a, b| (a.1.type_id, a.1.fk).cmp(&(b.1.type_id, b.1.fk)));
    values.iter().map(|(i, v)| value_row(types[*i].kind, v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_writes_its_own_cell() {
        let v = |cell: &str| Value { type_id: 6001, fk: 10001, proj: "1000".into(), cell: cell.into() };
        let cells = |kind, cell: &str| {
            value_row(kind, &v(cell)).unwrap().into_iter().map(|(_, c)| c).collect::<Vec<_>>()
        };
        assert_eq!(cells(Kind::Text, "a b"), ["6001", "10001", "1000", "", "", "a b", ""]);
        assert_eq!(cells(Kind::Cost, "12.50"), ["6001", "10001", "1000", "", "12.50", "", ""]);
        assert_eq!(cells(Kind::Integer, "-7"), ["6001", "10001", "1000", "", "-7", "", ""]);
        assert_eq!(cells(Kind::Start, "2027-03-01 08:00"), ["6001", "10001", "1000", "2027-03-01 08:00", "", "", ""]);
        assert!(value_row(Kind::Text, &v("")).is_err());
        assert_eq!(Kind::Finish.logical(), "FT_END_DATE");
    }
}
