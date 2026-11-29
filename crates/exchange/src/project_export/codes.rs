//! Activity code tables (ACTVTYPE, ACTVCODE, TASKACTV): the project's code
//! definitions, their value hierarchies and each activity's assigned values.
//! Edited by: X-A2 and CODES-ENT. A new table adds one line to `registry.rs`.
//!
//! Source of the mapping: The 22.12 release XER mapping for these tables, not a
//! still needed). A project code type is written with scope `AS_Project` and
//! this project's ID. A colored value is refused instead of guessed, because
//! The standard color cell has not been captured. Project, resource and role codes
//! (`structure_codes`) are not written here and still refuse the export.
//!
//! (`AS_Global`, no project and no WBS, as the standard behaviour keeps a type every project shares) or EPS type (`AS_EPS`, proj_id the EPS
//! node's number: `eps_numbers`). TASKACTV rows name the activity's project whatever the type's scope. Every version
//! the export offers writes these tables unchanged, so the scope cells are the same
//! for an older-version file. The standard reading of an EPS type whose node its database does not hold is not captured.
use super::{field, Ctx, Record};
use sam_domain::activity_codes::{ActivityCode, CodeAssignment, CodeValue};
use sam_domain::global_dictionaries::CodeScope;
use std::collections::{BTreeMap, BTreeSet};

/// The proj_id each EPS node of the project's EPS copies takes in the file. An EPS node SAM keeps under the standard
/// own number (an EPS read from the standard behaviour keeps its proj_id as its ID) keeps it; another takes the next free number from 9001
/// in ID order, never this project's 1000.
pub(crate) fn eps_numbers<'a>(nodes: impl IntoIterator<Item = &'a str>) -> BTreeMap<&'a str, u64> {
    let nodes: BTreeSet<&str> = nodes.into_iter().collect();
    let numeric = |id: &str| {
        (!id.is_empty() && id.len() <= 9 && !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit()))
.then(|| id.parse::<u64>().ok())
.flatten()
.filter(|n| *n != 1000)
    };
    let mut out: BTreeMap<&str, u64> = nodes.iter().filter_map(|id| numeric(id).map(|n| (*id, n))).collect();
    let mut taken: BTreeSet<u64> = out.values().copied().collect();
    let mut next = 9001;
    for id in nodes {
        if out.contains_key(id) {
            continue;
        }
        while taken.contains(&next) {
            next += 1;
        }
        out.insert(id, next);
        taken.insert(next);
    }
    out
}

/// The scope cell and proj_id of a code type: this project's for its own, none for a Global copy, the node's number
/// for an EPS copy.
fn scope_cells(code: &ActivityCode, eps: &BTreeMap<&str, u64>) -> (&'static str, String) {
    match &code.scope {
        None => ("AS_Project", "1000".into()),
        Some(CodeScope::Global) => ("AS_Global", String::new()),
        Some(CodeScope::Eps { eps_id }) => ("AS_EPS", eps.get(eps_id.as_str()).map_or_else(String::new, u64::to_string)),
    }
}

/// The EPS nodes the project's EPS copies name.
fn eps_nodes(codes: &[ActivityCode]) -> BTreeMap<&str, u64> {
    eps_numbers(codes.iter().filter_map(|c| match &c.scope {
        Some(CodeScope::Eps { eps_id }) => Some(eps_id.as_str()),
        _ => None,
    }))
}

/// The project's code types in code ID order, checked for XER.
fn codes(ctx: &Ctx) -> Result<Vec<ActivityCode>, String> {
    sam_domain::activity_codes::validate_document(ctx.doc)?;
    let mut rows = Vec::new();
    for value in &ctx.doc.activity_code_directory {
        if !ActivityCode::recognized(value) {
            return Err("XER export cannot carry an activity code row SAM does not recognize; use SAM project (.sam.json)".into());
        }
        let code = ActivityCode::read(value)?;
        field(&code.name, 40, "XER Activity Code Type name")?;
        for v in &code.values {
            field(&v.name, 60, "XER Activity Code Value")?;
            if v.description.chars().any(char::is_control) {
                return Err(format!(
                    "Code {}: value {} has a description with control characters, which XER cannot hold",
                    code.id, v.id
));
            }
        }
        rows.push(code);
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(rows)
}

/// A value's colour as the standard behaviour writes ACTVCODE.color: six uppercase hexadecimal digits, no `#`
/// write `000000`); an uncoloured value writes an empty cell. Every XER version the standard behaviour offers has the column but 5.0 and
/// 7.0, whose layout `xer_version` keeps as the standard 25.12 one (the standard behaviour writes the same columns for every version).
pub(crate) fn xer_color(color: Option<&str>) -> String {
    color.map(|c| c.trim_start_matches('#').to_ascii_uppercase()).unwrap_or_default()
}

fn type_id(index: usize) -> usize {
    2001 + index
}

/// Values of one code, parents before children, siblings in stored order,
/// each with its position among its siblings.
fn ordered_values(code: &ActivityCode) -> Vec<(&CodeValue, usize)> {
    fn expand<'a>(
        code: &'a ActivityCode,
        parent: Option<&str>,
        out: &mut Vec<(&'a CodeValue, usize)>,
) {
        let siblings = code.values.iter().filter(|v| v.parent_id.as_deref() == parent);
        for (position, v) in siblings.enumerate() {
            out.push((v, position));
            expand(code, Some(v.id.as_str()), out);
        }
    }
    let mut out = Vec::new();
    expand(code, None, &mut out);
    out
}

pub(super) fn actvtype(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let codes = codes(ctx)?;
    let eps = eps_nodes(&codes);
    Ok(codes
.iter()
.enumerate()
.map(|(i, c)| {
            let (scope, project) = scope_cells(c, &eps);
            row![
                "actv_code_type_id"=>type_id(i),"actv_short_len"=>c.max_length,"seq_num"=>i,
                "actv_code_type"=>c.name,"proj_id"=>project,"wbs_id"=>"",
                "actv_code_type_scope"=>scope,"super_flag"=>if c.secure {"Y"} else {"N"}
            ]
        })
.collect())
}

/// Value IDs across all codes, in code order then value order, from 3001.
fn value_ids(codes: &[ActivityCode]) -> BTreeMap<(String, String), usize> {
    let mut ids = BTreeMap::new();
    let mut next = 3001;
    for c in codes {
        for (v, _) in ordered_values(c) {
            ids.insert((c.id.clone(), v.id.clone()), next);
            next += 1;
        }
    }
    ids
}

pub(super) fn actvcode(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let codes = codes(ctx)?;
    let ids = value_ids(&codes);
    let mut rows = Vec::new();
    for (i, c) in codes.iter().enumerate() {
        for (v, position) in ordered_values(c) {
            let parent = v
.parent_id
.as_ref()
.map_or(String::new(), |p| ids[&(c.id.clone(), p.clone())].to_string());
            rows.push(row![
                "actv_code_id"=>ids[&(c.id.clone(), v.id.clone())],"parent_actv_code_id"=>parent,
                "actv_code_type_id"=>type_id(i),"short_name"=>v.name,"seq_num"=>position,
                "color"=>xer_color(v.color.as_deref()),"actv_code_name"=>v.description
            ]);
        }
    }
    Ok(rows)
}

pub(super) fn taskactv(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let codes = codes(ctx)?;
    let ids = value_ids(&codes);
    let type_ids: BTreeMap<&str, usize> =
        codes.iter().enumerate().map(|(i, c)| (c.id.as_str(), type_id(i))).collect();
    let mut rows = Vec::new();
    for value in &ctx.doc.activity_code_assignments {
        if !CodeAssignment::recognized(value) {
            return Err("XER export cannot carry an activity code assignment SAM does not recognize; use SAM project (.sam.json)".into());
        }
        let a = CodeAssignment::read(value)?;
        rows.push((
            ctx.task_ids[a.activity_id.as_str()],
            type_ids[a.code_id.as_str()],
            ids[&(a.code_id.clone(), a.value_id.clone())],
));
    }
    rows.sort();
    Ok(rows
.into_iter()
.map(|(task, code_type, value)| {
            row!["task_id"=>task,"actv_code_type_id"=>code_type,"actv_code_id"=>value,"proj_id"=>1000]
        })
.collect())
}
