//! Reading an XER file's project, resource and role code dictionaries (PCATTYPE and PCATVAL, RCATTYPE and RCATVAL,
//! ROLECATTYPE and ROLECATVAL) into SAM's enterprise code dictionary (STRUCTURE-005/006/007, part 2 of 3).
//!
//! The file only proposes a change: `change_from_xer` returns the whole-dictionary `Change` for the reviewed
//! enterprise Preview and Commit, so nothing is saved here. Types the file names replace SAM's type of the same
//! subject and ID, new ones are added, and types the file does not name are kept. code names are free text, SAM IDs
//! are 1-40 ASCII letters, digits, dots, underscores and hyphens, so an ID is made from the name (other characters
//! become underscores; a repeated ID gets -2, -3...) and each such change is reported. The assignment tables
//! (PROJPCAT, RSRCRCAT, ROLERCAT) are not read here: a project's own assignments need its project import.
//! Columns are the installed the 22.12 release schema's (see `project_export/enterprise_codes.rs`); acceptance of a file
//! this reads is behaviour.
use crate::XerDocument;
use sam_domain::{
    activity_codes::CodeValue,
    enterprise_codes::{self, Change, Saved},
    structure_codes::{CodeType, Subject},
};
use std::collections::{BTreeMap, BTreeSet};

/// What one file holds, and how it was mapped.
#[derive(Debug, Default)]
pub struct Imported {
    pub types: Vec<CodeType>,
    pub warnings: Vec<String>,
    /// Per subject and value ID (PCATVAL.proj_catg_id and the others): the SAM code type ID and value ID it
    /// became (B31), so the assignment tables can be read against it.
    pub value_ids: BTreeMap<(Subject, String), (String, String)>,
    /// Per subject and SAM code type ID: the code type ID it came from (PCATTYPE.proj_catg_type_id and the others;
    pub type_ids: BTreeMap<(Subject, String), String>,
}

struct Tables {
    subject: Subject,
    types: &'static str,
    values: &'static str,
    type_id: &'static str,
    short_len: &'static str,
    type_name: &'static str,
    value_id: &'static str,
    short_name: &'static str,
    parent: &'static str,
    long_name: &'static str,
}
const TABLES: [Tables; 4] = [
    Tables {
        subject: Subject::Project, types: "PCATTYPE", values: "PCATVAL", type_id: "proj_catg_type_id",
        short_len: "proj_catg_short_len", type_name: "proj_catg_type", value_id: "proj_catg_id",
        short_name: "proj_catg_short_name", parent: "parent_proj_catg_id", long_name: "proj_catg_name",
    },
    Tables {
        subject: Subject::Resource, types: "RCATTYPE", values: "RCATVAL", type_id: "rsrc_catg_type_id",
        short_len: "rsrc_catg_short_len", type_name: "rsrc_catg_type", value_id: "rsrc_catg_id",
        short_name: "rsrc_catg_short_name", parent: "parent_rsrc_catg_id", long_name: "rsrc_catg_name",
    },
    Tables {
        subject: Subject::Role, types: "ROLECATTYPE", values: "ROLECATVAL", type_id: "role_catg_type_id",
        short_len: "role_catg_short_len", type_name: "role_catg_type", value_id: "role_catg_id",
        short_name: "role_catg_short_name", parent: "parent_role_catg_id", long_name: "role_catg_name",
    },
    Tables {
        subject: Subject::Assignment, types: "ASGNMNTCATTYPE", values: "ASGNMNTCATVAL", type_id: "asgnmnt_catg_type_id",
        short_len: "asgnmnt_catg_short_len", type_name: "asgnmnt_catg_type", value_id: "asgnmnt_catg_id",
        short_name: "asgnmnt_catg_short_name", parent: "parent_asgnmnt_catg_id", long_name: "asgnmnt_catg_name",
    },
];

/// A SAM ID from a name, unique (ignoring case) among `used`.
fn make_id(name: &str, used: &mut BTreeSet<String>) -> String {
    let mut base: String = name
.chars()
.map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
.take(40)
.collect();
    if base.is_empty() {
        base = "X".into();
    }
    let mut id = base.clone();
    let mut n = 2;
    while !used.insert(id.to_ascii_lowercase()) {
        let suffix = format!("-{n}");
        id = format!("{}{suffix}", base.chars().take(40 - suffix.len()).collect::<String>());
        n += 1;
    }
    id
}

fn sort_key(row: &[String], seq: Option<usize>, index: usize) -> (i64, usize) {
    let n = seq.and_then(|i| row.get(i)).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(i64::MAX);
    (n, index)
}

fn cell<'a>(row: &'a [String], i: usize) -> &'a str {
    row.get(i).map_or("", |v| v.as_str())
}

fn read_subject(xer: &XerDocument, t: &Tables, out: &mut Imported) -> Result<(), String> {
    let Ok(types) = xer.table(t.types) else { return Ok(()) };
    let label = t.subject.label();
    let (id_i, len_i, name_i) = (types.field(t.type_id)?, types.field(t.short_len)?, types.field(t.type_name)?);
    let (seq_i, super_i) = (types.field("seq_num").ok(), types.field("super_flag").ok());
    let values = xer.table(t.values).ok();
    let mut order: Vec<usize> = (0..types.rows.len()).collect();
    order.sort_by_key(|&i| sort_key(&types.rows[i], seq_i, i));
    let mut used_types = BTreeSet::new();
    let mut by_compat_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut result: Vec<CodeType> = vec![];
    for i in order {
        let row = &types.rows[i];
        let name = cell(row, name_i).trim().to_string();
        let compat_id = cell(row, id_i).trim().to_string();
        if name.is_empty() || compat_id.is_empty() || by_compat_id.contains_key(&compat_id) {
            return Err(format!("{} has a {label} code type with an empty name or an empty or repeated ID", t.types));
        }
        let max_length: u16 = cell(row, len_i)
.trim()
.parse()
.map_err(|_| format!("{} code type \"{name}\": the maximum value length is not a whole number", t.types))?;
        let id = make_id(&name, &mut used_types);
        if id != name {
            out.warnings.push(format!("{label} code type \"{name}\" is kept as ID {id}"));
        }
        let secure = super_i.is_some_and(|s| cell(row, s).trim() == "Y");
        out.type_ids.insert((t.subject, id.clone()), compat_id.clone());
        by_compat_id.insert(compat_id, result.len());
        result.push(CodeType { subject: t.subject, id, name, max_length, values: vec![], secure, default_value_id: None });
    }
    if let Some(values) = values {
        let (vid_i, vtype_i, short_i) = (values.field(t.value_id)?, values.field(t.type_id)?, values.field(t.short_name)?);
        let (parent_i, long_i, vseq_i) = (values.field(t.parent).ok(), values.field(t.long_name).ok(), values.field("seq_num").ok());
        let mut order: Vec<usize> = (0..values.rows.len()).collect();
        order.sort_by_key(|&i| sort_key(&values.rows[i], vseq_i, i));
        // Per type: value ID -> position among the type's values, and each value's SAM ID.
        let mut ids: Vec<BTreeMap<String, usize>> = vec![BTreeMap::new(); result.len()];
        let mut used: Vec<BTreeSet<String>> = vec![BTreeSet::new(); result.len()];
        let mut rows: Vec<Vec<(String, String, String, String)>> = vec![vec![]; result.len()];
        for i in order {
            let row = &values.rows[i];
            let Some(&ti) = by_compat_id.get(cell(row, vtype_i).trim()) else {
                return Err(format!("{} names a code type ID that {} does not hold", t.values, t.types));
            };
            let compat_id = cell(row, vid_i).trim().to_string();
            let name = cell(row, short_i).trim().to_string();
            if name.is_empty() || compat_id.is_empty() || ids[ti].contains_key(&compat_id) {
                return Err(format!("{} has a {label} code value with an empty name or an empty or repeated ID", t.values));
            }
            let sam_id = make_id(&name, &mut used[ti]);
            if sam_id != name {
                out.warnings.push(format!("{label} code type {} value \"{name}\" is kept as ID {sam_id}", result[ti].id));
            }
            out.value_ids.insert((t.subject, compat_id.clone()), (result[ti].id.clone(), sam_id.clone()));
            ids[ti].insert(compat_id, rows[ti].len());
            let parent = parent_i.map_or("", |p| cell(row, p)).trim().to_string();
            rows[ti].push((sam_id, name, long_i.map_or("", |l| cell(row, l)).trim().to_string(), parent));
        }
        for ti in 0..result.len() {
            let flat = &rows[ti];
            let mut resolved: Vec<Option<String>> = vec![];
            for (_, name, _, parent) in flat {
                resolved.push(if parent.is_empty() {
                    None
                } else {
                    let Some(&p) = ids[ti].get(parent) else {
                        return Err(format!("{} value \"{name}\" names a parent that is not a value of its code type", t.values));
                    };
                    Some(flat[p].0.clone())
                });
            }
            // Parents before children, siblings in file order.
            fn expand(flat: &[(String, String, String, String)], resolved: &[Option<String>], parent: Option<&str>, out: &mut Vec<CodeValue>, depth: usize) -> Result<(), String> {
                if depth > flat.len() {
                    return Err("A code value hierarchy repeats itself".into());
                }
                for (i, (id, name, description, _)) in flat.iter().enumerate() {
                    if resolved[i].as_deref() == parent {
                        out.push(CodeValue { id: id.clone(), name: name.clone(), description: description.clone(), parent_id: parent.map(str::to_string), color: None });
                        expand(flat, resolved, Some(id), out, depth + 1)?;
                    }
                }
                Ok(())
            }
            let mut ordered = vec![];
            expand(flat, &resolved, None, &mut ordered, 0)?;
            if ordered.len() != flat.len() {
                return Err(format!("{} holds a code value hierarchy that loops back on itself", t.values));
            }
            result[ti].values = ordered;
        }
    }
    out.types.extend(result);
    Ok(())
}

/// The project, resource and role code types and values an XER file holds. Absent tables contribute nothing.
pub fn read(xer: &XerDocument) -> Result<Imported, String> {
    let mut out = Imported::default();
    for t in &TABLES {
        read_subject(xer, t, &mut out)?;
    }
    enterprise_codes::validate_types(&out.types)?;
    Ok(out)
}

/// The whole-dictionary change that adds the file's code types to `saved`, replacing a type of the same subject
/// and ID. It is checked with the enterprise dictionary's own rules; review it with the enterprise Preview.
pub fn change_from_xer(xer: &XerDocument, saved: &Saved) -> Result<(Change, Imported), String> {
    let imported = read(xer)?;
    if imported.types.is_empty() {
        return Err("The XER file holds no project, resource or role code types (PCATTYPE, RCATTYPE or ROLECATTYPE)".into());
    }
    let mut types = saved.types.clone();
    for new in &imported.types {
        // The XER holds no SAM IDs (they are rebuilt from names), so a file type matches the saved type of the
        // same ID, or else the one of the same name ignoring case, as matches code types by name; the saved ID
        // is kept.
        let at = types.iter().position(|t| t.subject == new.subject && t.id == new.id)
.or_else(|| types.iter().position(|t| t.subject == new.subject && t.name.eq_ignore_ascii_case(&new.name)));
        match at {
            Some(i) => {
                let id = types[i].id.clone();
                types[i] = new.clone();
                types[i].id = id;
            }
            None => types.push(new.clone()),
        }
    }
    enterprise_codes::validate_types(&types)?;
    Ok((Change { expected_revision: saved.revision, types }, imported))
}
