//! Project, resource and role code tables: PCATTYPE, PCATVAL and PROJPCAT (project codes), RCATTYPE, RCATVAL and
//! RSRCRCAT (resource codes), ROLECATTYPE, ROLECATVAL and ROLERCAT (role codes).
//! Edited by: CODES-ENT-2 (STRUCTURE-005/006/007, part 2 of 3). A new table adds one line to `registry.rs`.
//!
//! The standard behaviour keeps one enterprise-wide dictionary per subject. The XER carries SAM's enterprise dictionary (the
//! workspace's, passed to `export_with_enterprise_codes`) together with the project's own code types, and the
//! project's, resources' and roles' assigned values. A project type that is not in the enterprise dictionary is
//! written as one more type (the standard behaviour has no project-only types). A project type with the ID of an enterprise type must
//! equal it exactly, and two types of one subject may not share a name; otherwise the export refuses in plain
//! words instead of choosing a side. Colors are refused (values have none in this profile).
//!
//! Source of the columns and lengths: the installed the 22.12 release database schema (ppmSchema.xml in the retained
//! acceptance and re-export of these tables are open (reference cases). Column order here is the schema's own
//! order for the columns written; the standard behaviour reads XER columns by name. The role assignment table is ROLERCAT as in the
//! installed schema.
use super::{field, Ctx, Record};
use sam_domain::structure_codes::{CodeType, Codes, Subject};
use std::collections::BTreeMap;

/// Column names and lengths of one subject's three tables.
struct Keys {
    type_id: &'static str,
    short_len: &'static str,
    type_name: &'static str,
    value_id: &'static str,
    short_name: &'static str,
    parent: &'static str,
    long_name: &'static str,
    subject_id: &'static str,
    type_max: usize,
    short_max: usize,
    type_base: usize,
    value_base: usize,
}
const LONG_MAX: usize = 100;

fn keys(subject: Subject) -> Keys {
    match subject {
        Subject::Project => Keys {
            type_id: "proj_catg_type_id", short_len: "proj_catg_short_len", type_name: "proj_catg_type",
            value_id: "proj_catg_id", short_name: "proj_catg_short_name", parent: "parent_proj_catg_id",
            long_name: "proj_catg_name", subject_id: "proj_id", type_max: 60, short_max: 60,
            type_base: 6001, value_base: 60001,
        },
        Subject::Resource => Keys {
            type_id: "rsrc_catg_type_id", short_len: "rsrc_catg_short_len", type_name: "rsrc_catg_type",
            value_id: "rsrc_catg_id", short_name: "rsrc_catg_short_name", parent: "parent_rsrc_catg_id",
            long_name: "rsrc_catg_name", subject_id: "rsrc_id", type_max: 40, short_max: 32,
            type_base: 7001, value_base: 70001,
        },
        Subject::Role => Keys {
            type_id: "role_catg_type_id", short_len: "role_catg_short_len", type_name: "role_catg_type",
            value_id: "role_catg_id", short_name: "role_catg_short_name", parent: "parent_role_catg_id",
            long_name: "role_catg_name", subject_id: "role_id", type_max: 60, short_max: 60,
            type_base: 8001, value_base: 80001,
        },
        Subject::Assignment => Keys {
            type_id: "asgnmnt_catg_type_id", short_len: "asgnmnt_catg_short_len", type_name: "asgnmnt_catg_type",
            value_id: "asgnmnt_catg_id", short_name: "asgnmnt_catg_short_name", parent: "parent_asgnmnt_catg_id",
            long_name: "asgnmnt_catg_name", subject_id: "taskrsrc_id", type_max: 60, short_max: 60,
            type_base: 9001, value_base: 90001,
        },
    }
}

/// The same code type with its values in ID order, so two copies compare by content and not by stored order.
fn normalized(code: &CodeType) -> CodeType {
    let mut copy = code.clone();
    copy.values.sort_by(|a, b| a.id.cmp(&b.id));
    copy
}

/// The subject's code types as the XER carries them, checked against the standard lengths: the enterprise types in the
/// dictionary's order, then the project's own types in their stored order (CODES-3), so seq_num follows the order
/// the dialogs show.
fn resolved(ctx: &Ctx, subject: Subject) -> Result<Vec<CodeType>, String> {
    let own = Codes::read(ctx.doc)?;
    let label = subject.label();
    let mut rows: Vec<CodeType> = ctx.enterprise.iter().filter(|t| t.subject == subject).cloned().collect();
    for code in own.types.iter().filter(|t| t.subject == subject) {
        match rows.iter().find(|row| row.id == code.id) {
            Some(enterprise) if normalized(enterprise) == normalized(code) => {}
            Some(_) => {
                return Err(format!(
                    "The project's {label} code type {} differs from the enterprise dictionary's type of that ID, and XER carries one dictionary. Copy the enterprise type into the project (use_enterprise_code_type) or give the project's type another ID and name before export.",
                    code.id
))
            }
            None => rows.push(code.clone()),
        }
    }
    let k = keys(subject);
    sam_domain::activity_codes::validate_dictionary(
        &format!("XER {label} code"),
        rows.iter().map(|row| (row.id.as_str(), row.name.as_str(), row.max_length, row.values.as_slice())),
)?;
    for row in &rows {
        field(&row.name, k.type_max, &format!("XER {} Code Type name", capitalized(label)))?;
        if usize::from(row.max_length) > k.short_max {
            return Err(format!(
                "{label} code type {}: maximum value length {} is over the {} characters XER holds for a {label} code value",
                row.id, row.max_length, k.short_max
));
        }
        for v in &row.values {
            field(&v.name, k.short_max, &format!("XER {} Code Value", capitalized(label)))?;
            if v.description.chars().count() > LONG_MAX || v.description.chars().any(char::is_control) {
                return Err(format!(
                    "{label} code type {}: value {} has a description over {LONG_MAX} characters or with control characters, which XER cannot hold",
                    row.id, v.id
));
            }
            if v.color.is_some() {
                return Err(format!("{label} code type {}: value {} has a color; code values have none in this profile", row.id, v.id));
            }
        }
    }
    Ok(rows)
}
fn capitalized(label: &str) -> String {
    let mut chars = label.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

/// Values of one type, parents before children, siblings in stored order, each with its position among siblings.
fn ordered_values(code: &CodeType) -> Vec<(&sam_domain::activity_codes::CodeValue, usize)> {
    fn expand<'a>(
        code: &'a CodeType, parent: Option<&str>, out: &mut Vec<(&'a sam_domain::activity_codes::CodeValue, usize)>,
) {
        for (position, v) in code.values.iter().filter(|v| v.parent_id.as_deref() == parent).enumerate() {
            out.push((v, position));
            expand(code, Some(v.id.as_str()), out);
        }
    }
    let mut out = Vec::new();
    expand(code, None, &mut out);
    out
}

fn type_id(k: &Keys, index: usize) -> usize {
    k.type_base + index
}
/// Value IDs across the subject's types, in type order then value order.
fn value_ids(k: &Keys, codes: &[CodeType]) -> BTreeMap<(String, String), usize> {
    let mut ids = BTreeMap::new();
    let mut next = k.value_base;
    for c in codes {
        for (v, _) in ordered_values(c) {
            ids.insert((c.id.clone(), v.id.clone()), next);
            next += 1;
        }
    }
    ids
}

fn type_rows(ctx: &Ctx, subject: Subject) -> Result<Vec<Record>, String> {
    let k = keys(subject);
    Ok(resolved(ctx, subject)?
.iter()
.enumerate()
.map(|(i, c)| {
            vec![
                (k.type_id, type_id(&k, i).to_string()),
                ("seq_num", i.to_string()),
                (k.short_len, c.max_length.to_string()),
                (k.type_name, c.name.clone()),
                ("super_flag", if c.secure { "Y" } else { "N" }.to_string()),
            ]
        })
.collect())
}

fn value_rows(ctx: &Ctx, subject: Subject) -> Result<Vec<Record>, String> {
    let k = keys(subject);
    let codes = resolved(ctx, subject)?;
    let ids = value_ids(&k, &codes);
    let mut rows = Vec::new();
    for (i, c) in codes.iter().enumerate() {
        for (v, position) in ordered_values(c) {
            let parent = v.parent_id.as_ref().map_or(String::new(), |p| ids[&(c.id.clone(), p.clone())].to_string());
            rows.push(vec![
                (k.value_id, ids[&(c.id.clone(), v.id.clone())].to_string()),
                (k.type_id, type_id(&k, i).to_string()),
                ("seq_num", position.to_string()),
                (k.short_name, v.name.clone()),
                (k.parent, parent),
                (k.long_name, v.description.clone()),
            ]);
        }
    }
    Ok(rows)
}

/// The XER ID of the project, resource or role an assignment names.
fn subject_xer_id(ctx: &Ctx, subject: Subject, id: &str) -> Result<String, String> {
    let (rows, short, key) = match subject {
        Subject::Project => return Ok("1000".into()),
        Subject::Assignment => return assignment_xer_id(ctx, id),
        Subject::Resource => (&ctx.resources.resources, "rsrc_short_name", "rsrc_id"),
        Subject::Role => (&ctx.resources.roles, "role_short_name", "role_id"),
    };
    rows.iter()
.find(|row| row.iter().any(|(k, v)| *k == short && v == id))
.and_then(|row| row.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()))
.ok_or_else(|| format!("{} {id} holds code values but is not in the exported resource tables", subject.label()))
}

/// The TASKRSRC ID of the assignment `<activity ID>/<resource ID>`: the exported assignment row of that
/// activity's task and that resource.
pub(super) fn assignment_xer_id(ctx: &Ctx, id: &str) -> Result<String, String> {
    let (activity_id, resource_id) =
        sam_domain::assignment_codes::split(id).ok_or_else(|| format!("assignment {id} is not named <activity ID>/<resource ID>"))?;
    let task = ctx.task_ids.get(activity_id).ok_or_else(|| format!("assignment {id}: activity {activity_id} is not in the exported tasks"))?.to_string();
    let resource = subject_xer_id(ctx, Subject::Resource, resource_id)?;
    let cell = |row: &Record, name: &str| row.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone());
    ctx.resources
.assignments
.iter()
.find(|row| cell(row, "task_id").as_deref() == Some(task.as_str()) && cell(row, "rsrc_id").as_deref() == Some(resource.as_str()))
.and_then(|row| cell(row, "taskrsrc_id"))
.ok_or_else(|| format!("assignment {id} holds code or field values but is not in the exported TASKRSRC rows"))
}

fn assignment_rows(ctx: &Ctx, subject: Subject) -> Result<Vec<Record>, String> {
    let k = keys(subject);
    let codes = resolved(ctx, subject)?;
    let ids = value_ids(&k, &codes);
    let type_ids: BTreeMap<&str, usize> = codes.iter().enumerate().map(|(i, c)| (c.id.as_str(), type_id(&k, i))).collect();
    let mut rows: Vec<(String, usize, usize)> = Vec::new();
    for a in Codes::read(ctx.doc)?.assignments.iter().filter(|a| a.subject == subject) {
        let (Some(t), Some(v)) = (type_ids.get(a.code_id.as_str()), ids.get(&(a.code_id.clone(), a.value_id.clone()))) else {
            return Err(format!("{} {} is assigned code {} value {}, which the exported dictionary lacks", subject.label(), a.subject_id, a.code_id, a.value_id));
        };
        rows.push((subject_xer_id(ctx, subject, &a.subject_id)?, *t, *v));
    }
    rows.sort_by(|a, b| (a.0.len(), &a.0, a.1, a.2).cmp(&(b.0.len(), &b.0, b.1, b.2)));
    Ok(rows
.into_iter()
.map(|(subject_id, t, v)| {
            let mut row = vec![(k.subject_id, subject_id), (k.type_id, t.to_string()), (k.value_id, v.to_string())];
            if subject == Subject::Assignment {
                row.push(("proj_id", "1000".to_string()));
            }
            row
        })
.collect())
}

pub(super) fn pcattype(ctx: &Ctx) -> Result<Vec<Record>, String> { type_rows(ctx, Subject::Project) }
pub(super) fn pcatval(ctx: &Ctx) -> Result<Vec<Record>, String> { value_rows(ctx, Subject::Project) }
pub(super) fn projpcat(ctx: &Ctx) -> Result<Vec<Record>, String> { assignment_rows(ctx, Subject::Project) }
pub(super) fn rcattype(ctx: &Ctx) -> Result<Vec<Record>, String> { type_rows(ctx, Subject::Resource) }
pub(super) fn rcatval(ctx: &Ctx) -> Result<Vec<Record>, String> { value_rows(ctx, Subject::Resource) }
pub(super) fn rsrcrcat(ctx: &Ctx) -> Result<Vec<Record>, String> { assignment_rows(ctx, Subject::Resource) }
pub(super) fn rolecattype(ctx: &Ctx) -> Result<Vec<Record>, String> { type_rows(ctx, Subject::Role) }
pub(super) fn rolecatval(ctx: &Ctx) -> Result<Vec<Record>, String> { value_rows(ctx, Subject::Role) }
pub(super) fn rolercat(ctx: &Ctx) -> Result<Vec<Record>, String> { assignment_rows(ctx, Subject::Role) }
pub(super) fn asgnmntcattype(ctx: &Ctx) -> Result<Vec<Record>, String> { type_rows(ctx, Subject::Assignment) }
pub(super) fn asgnmntcatval(ctx: &Ctx) -> Result<Vec<Record>, String> { value_rows(ctx, Subject::Assignment) }
pub(super) fn asgnmntacat(ctx: &Ctx) -> Result<Vec<Record>, String> { assignment_rows(ctx, Subject::Assignment) }
