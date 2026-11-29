//! Reads a dictionary-only XER: the resources (RSRC) and roles
//! (ROLES) of a file that holds no project. It is the reading side of `project_export::export_dictionary`, and it reads
//! The standard resource-only and role-only files by the same column names. Only each row's ID, name and the resource type
//! are read; rates, calendars, shifts, curves and role links stay in the file (the reviewed route says so).
use crate::{TextEncoding, XerDocument};
use sam_domain::workspace::ResourceType;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRow {
    pub id: String,
    pub name: String,
    pub resource_type: ResourceType,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleRow {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Default)]
pub struct DictionaryFile {
    pub resources: Vec<ResourceRow>,
    pub roles: Vec<RoleRow>,
}

fn cell(table: &crate::Table, row: &[String], field: &str) -> Result<String, String> {
    let at = table.field(field).map_err(|e| format!("{}: {e}", table.name))?;
    Ok(row.get(at).cloned().unwrap_or_default().trim().to_owned())
}

/// The resources and roles of a dictionary-only XER. A file with a PROJECT table is a project file and is refused.
pub fn read(bytes: &[u8]) -> Result<DictionaryFile, String> {
    let xer = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252)?;
    if xer.table("PROJECT").is_ok() || xer.table("TASK").is_ok() {
        return Err("This file holds a project. Import it with XER File, Project.".into());
    }
    let mut file = DictionaryFile::default();
    if let Ok(table) = xer.table("RSRC") {
        for row in &table.rows {
            let id = cell(table, row, "rsrc_short_name")?;
            let name = cell(table, row, "rsrc_name")?;
            let kind = cell(table, row, "rsrc_type")?;
            let resource_type = match kind.as_str() {
                "RT_Labor" => ResourceType::Labor,
                "RT_Equip" => ResourceType::Nonlabor,
                "RT_Mat" => ResourceType::Material,
                other => return Err(format!("Resource {id}: type {other:?} is not Labor, Nonlabor or Material.")),
            };
            if id.is_empty() || name.is_empty() {
                return Err("A resource row has no ID or no name.".into());
            }
            file.resources.push(ResourceRow { id, name, resource_type });
        }
    }
    if let Ok(table) = xer.table("ROLES") {
        for row in &table.rows {
            let id = cell(table, row, "role_short_name")?;
            let name = cell(table, row, "role_name")?;
            if id.is_empty() || name.is_empty() {
                return Err("A role row has no ID or no name.".into());
            }
            file.roles.push(RoleRow { id, name });
        }
    }
    if file.resources.is_empty() && file.roles.is_empty() {
        return Err("This file has no RSRC or ROLES rows.".into());
    }
    Ok(file)
}
