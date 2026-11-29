//! A project's own project, resource and role code assignments (PROJPCAT, RSRCRCAT, ROLERCAT; XER-PROFILES-2,
//! B31), read against the code types and values `enterprise_codes_xer::read` makes of the same file. The result is
//! input to the reviewed codes workflow (commands `structure_codes::request_from_xer`): nothing is saved here.
//!
//! Subjects: project codes name the file's one project, which becomes the SAM project; resource and role codes
//! name a resource or role by its numeric ID, which is matched to the SAM resource or role whose ID is the
//! short name. An assignment to a resource or role the SAM project does not hold is skipped with a warning.
use crate::XerDocument;
use crate::enterprise_codes_xer::Imported;
use sam_domain::structure_codes::{Assignment, Subject};
use std::collections::{BTreeMap, BTreeSet};

fn cell<'a>(row: &'a [String], i: usize) -> &'a str {
    row.get(i).map_or("", |v| v.trim())
}

/// numeric ID -> short name, for RSRC (rsrc_id, rsrc_short_name) or ROLES (role_id, role_short_name).
fn short_names(xer: &XerDocument, table: &str, id: &str, short: &str) -> Result<BTreeMap<String, String>, String> {
    let Ok(t) = xer.table(table) else { return Ok(BTreeMap::new()) };
    let (id_i, short_i) = (t.field(id)?, t.field(short)?);
    Ok(t.rows.iter().map(|r| (cell(r, id_i).to_string(), cell(r, short_i).to_string())).collect())
}

/// The assignments of the file's project, its resources and roles, as SAM code assignments.
pub fn assignments(
    xer: &XerDocument,
    imported: &Imported,
    project_id: &str,
    resources: &BTreeSet<String>,
    roles: &BTreeSet<String>,
) -> Result<(Vec<Assignment>, Vec<String>), String> {
    let mut out = vec![];
    let mut warnings = vec![];
    let projects: Vec<String> = match xer.table("PROJECT") {
        Ok(t) => {
            let i = t.field("proj_id")?;
            t.rows.iter().map(|r| cell(r, i).to_string()).collect()
        }
        Err(_) => vec![],
    };
    let rsrc_short = short_names(xer, "RSRC", "rsrc_id", "rsrc_short_name")?;
    let role_short = short_names(xer, "ROLES", "role_id", "role_short_name")?;
    for (subject, table, owner, value) in [
        (Subject::Project, "PROJPCAT", "proj_id", "proj_catg_id"),
        (Subject::Resource, "RSRCRCAT", "rsrc_id", "rsrc_catg_id"),
        (Subject::Role, "ROLERCAT", "role_id", "role_catg_id"),
    ] {
        let Ok(t) = xer.table(table) else { continue };
        let (owner_i, value_i) = (t.field(owner)?, t.field(value)?);
        for row in &t.rows {
            let (compat_owner, compat_value) = (cell(row, owner_i), cell(row, value_i));
            let Some((code_id, value_id)) = imported.value_ids.get(&(subject, compat_value.to_string())) else {
                return Err(format!("{table} names code value {compat_value}, which is not a {} code value of this file", subject.label()));
            };
            let subject_id = match subject {
                Subject::Project => {
                    if projects.len() != 1 || projects[0] != compat_owner {
                        warnings.push(format!("{table}: a project code of project {compat_owner} is not this file's one project; skipped"));
                        continue;
                    }
                    project_id.to_string()
                }
                Subject::Resource | Subject::Role => {
                    let (names, held) = if subject == Subject::Resource { (&rsrc_short, resources) } else { (&role_short, roles) };
                    match names.get(compat_owner).filter(|short| held.contains(*short)) {
                        Some(short) => short.clone(),
                        None => {
                            warnings.push(format!("{table}: {} {compat_owner} is not in this SAM project; its code {code_id} = {value_id} is skipped", subject.label()));
                            continue;
                        }
                    }
                }
                Subject::Assignment => continue,
            };
            out.push(Assignment { subject, subject_id, code_id: code_id.clone(), value_id: value_id.clone() });
        }
    }
    Ok((out, warnings))
}

/// One assignment code value of the file (ASGNMNTACAT) on a resource assignment (TASKRSRC), named by the activity's file code
/// (TASK.task_code) and the resource's short name; the SAM code type and value are those `enterprise_codes_xer::read` made.
pub struct AssignmentLink {
    pub task_code: String,
    pub resource: String,
    pub code_id: String,
    pub value_id: String,
}

/// The assignment code values of the file. An assignment that holds only a role has no resource and is skipped.
pub fn assignment_links(xer: &XerDocument, imported: &Imported) -> Result<Vec<AssignmentLink>, String> {
    let Some(links) = ["ASGNMNTACAT", "ASGNMNTCAT"].iter().find_map(|name| xer.table(name).ok()) else { return Ok(Vec::new()) };
    let (Ok(assignments), Ok(tasks)) = (xer.table("TASKRSRC"), xer.table("TASK")) else { return Ok(Vec::new()) };
    let rsrc_short = short_names(xer, "RSRC", "rsrc_id", "rsrc_short_name")?;
    let task_code = short_names(xer, "TASK", "task_id", "task_code")?;
    let _ = tasks;
    let (a_id, a_task, a_rsrc) = (assignments.field("taskrsrc_id")?, assignments.field("task_id")?, assignments.field("rsrc_id")?);
    let by_assignment: BTreeMap<&str, (&str, &str)> = assignments.rows.iter().map(|r| (cell(r, a_id), (cell(r, a_task), cell(r, a_rsrc)))).collect();
    let (owner_i, value_i) = (links.field("taskrsrc_id")?, links.field("asgnmnt_catg_id")?);
    let mut out = Vec::new();
    for row in &links.rows {
        let Some((code_id, value_id)) = imported.value_ids.get(&(Subject::Assignment, cell(row, value_i).to_string())) else {
            return Err(format!("The assignment code table names value {}, which is not an assignment code value of this file", cell(row, value_i)));
        };
        let Some((task, rsrc)) = by_assignment.get(cell(row, owner_i)) else { continue };
        let (Some(code), Some(short)) = (task_code.get(*task), rsrc_short.get(*rsrc)) else { continue };
        out.push(AssignmentLink { task_code: code.clone(), resource: short.clone(), code_id: code_id.clone(), value_id: value_id.clone() });
    }
    Ok(out)
}
