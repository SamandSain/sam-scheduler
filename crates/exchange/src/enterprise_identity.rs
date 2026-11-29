//! The identity of every enterprise object an imported project's retained file holds.
//!
//! The standard behaviour keeps resources, roles, project / resource / role code types and values, Global and EPS activity code types and
//! values and user defined field types once, in its one database; every project that uses one sees the same object.
//! SAM types each imported project's copy from its own retained file (`sam_commands::adopt`), so two projects imported
//! from one database hold two copies of the same object. This reads, for each object the file holds, the identity it
//! came from, keyed by the SAM ID SAM's typing gives it:
//! - the source database: the ERMHDR database name (7th header cell);
//! - the object's number in that database (RSRC.rsrc_id, ROLES.role_id, PCATTYPE / RCATTYPE / ROLECATTYPE type IDs and
//!   their value IDs, ACTVTYPE.actv_code_type_id and ACTVCODE.actv_code_id of Global and EPS types, UDFTYPE.udf_type_id);
//! - its short name (a resource's or role's ID, a code type's or field's name, a value's short name under its type).
//!
//! Two copies are one object (`Identity::same`) when both files name the same database and the object's number is the
//! same; otherwise (a blank database name, the standard `dbxDatabaseNoName`, which every standalone database and SAM's own
//! export writes, or two different databases) when their short names are the same, as the standard import matches a resource,
//! role, code or field of a file to the database's own by its ID or name.
//!
//! The record of where each typed object came from is the retained file itself (kept byte for byte in the document)
//! and the SAM ID typing gives the object, which SAM never changes for a typed object: resources and roles keep their
//! short names (their renames are refused on imported projects), code types and values keep the IDs typing made
//! from their names (a rename changes the name, not the ID), Global and EPS activity code types and values carry their
//! numbers (`AC<actv_code_type_id>`, `V<actv_code_id>`), and fields theirs (`UDF<udf_type_id>`).
use crate::XerDocument;
use sam_domain::structure_codes::Subject;
use std::collections::BTreeMap;

/// The ERMHDR database name of a database that has none (the standard standalone database; SAM's own export).
pub const UNNAMED_DATABASE: &str = "dbxDatabaseNoName";

/// What kind of enterprise object an identity names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Resource,
    Role,
    /// A project, resource or role code type (PCATTYPE / RCATTYPE / ROLECATTYPE).
    CodeType(Subject),
    /// One value of such a type; its SAM key is `value_key(type ID, value ID)`.
    CodeValue(Subject),
    /// A Global or EPS activity code type (ACTVTYPE AS_Global / AS_EPS), SAM ID `AC<actv_code_type_id>`.
    ActivityCodeType,
    /// One value of such a type; its SAM key is `value_key("AC<type>", "V<actv_code_id>")`.
    ActivityCodeValue,
    /// A user defined field type of projects, WBS elements or resources (UDFTYPE), SAM ID `UDF<udf_type_id>`.
    Field,
}

/// One enterprise object as knows it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identity {
    pub kind: Kind,
    /// The file's database name; None when it is blank or the standard unnamed database.
    pub database: Option<String>,
    /// The object's number in that database.
    pub object: String,
    /// The object's short name in the file (a value's under its type: `Region/North`).
    pub short_name: String,
}

impl Identity {
    /// The same object: in one named database by its number, otherwise by its short name.
    pub fn same(&self, other: &Identity) -> bool {
        if self.kind != other.kind {
            return false;
        }
        match (&self.database, &other.database) {
            (Some(a), Some(b)) if a == b => self.object == other.object,
            _ => self.short_name == other.short_name,
        }
    }
}

/// The SAM key of a code value: its type's SAM ID and its own.
pub fn value_key(type_id: &str, value_id: &str) -> String {
    format!("{type_id}\u{1f}{value_id}")
}

/// Every enterprise object one retained file holds, by kind and SAM key.
#[derive(Clone, Debug, Default)]
pub struct FileIdentities {
    pub database: Option<String>,
    pub objects: BTreeMap<(Kind, String), Identity>,
}

impl FileIdentities {
    pub fn get(&self, kind: Kind, key: &str) -> Option<&Identity> {
        self.objects.get(&(kind, key.to_owned()))
    }

    /// The SAM key under which this file holds the object `identity` names, if it holds it.
    pub fn find(&self, identity: &Identity) -> Option<&str> {
        // A number in the same named database is exact; otherwise the short name decides (`Identity::same`).
        self.objects
.iter()
.find(|((kind, _), own)| *kind == identity.kind && own.same(identity))
.map(|((_, key), _)| key.as_str())
    }
}

/// The identities of the enterprise objects `source` holds. A table the file lacks, or cannot be read as SAM types it,
/// contributes nothing (SAM types nothing from it either).
pub fn read(source: &sam_domain::workspace::XerSource) -> Result<FileIdentities, String> {
    let xer = crate::retained_packet(source)?;
    Ok(from_packet(&xer))
}

/// `read` of an already parsed packet.
pub fn from_packet(xer: &XerDocument) -> FileIdentities {
    let database = xer
.header
.get(6)
.map(|d| d.trim().to_owned())
.filter(|d| !d.is_empty() && d != UNNAMED_DATABASE);
    let mut objects = BTreeMap::new();
    let mut put = |kind: Kind, key: String, object: String, short_name: String| {
        objects.insert((kind, key), Identity { kind, database: database.clone(), object, short_name });
    };
    // Resources and roles: SAM names each by its short name.
    for (table, id, short, kind) in [("RSRC", "rsrc_id", "rsrc_short_name", Kind::Resource), ("ROLES", "role_id", "role_short_name", Kind::Role)] {
        let Ok(t) = xer.table(table) else { continue };
        let (Ok(i), Ok(s)) = (t.field(id), t.field(short)) else { continue };
        for row in &t.rows {
            let name = row[s].trim();
            if !name.is_empty() && !row[i].trim().is_empty() {
                put(kind, name.to_owned(), row[i].trim().to_owned(), name.to_owned());
            }
        }
    }
    // Project, resource and role code types and values, with the SAM IDs `enterprise_codes_xer::read` gives them.
    if let Ok(imported) = crate::enterprise_codes_xer::read(xer) {
        for code in imported.types.iter().filter(|t| t.subject != Subject::Assignment) {
            let Some(compat_type) = imported.type_ids.get(&(code.subject, code.id.clone())) else { continue };
            put(Kind::CodeType(code.subject), code.id.clone(), compat_type.clone(), code.name.clone());
        }
        for ((subject, compat_value), (type_id, value_id)) in &imported.value_ids {
            if *subject == Subject::Assignment {
                continue;
            }
            let Some(code) = imported.types.iter().find(|t| t.subject == *subject && &t.id == type_id) else { continue };
            let Some(value) = code.values.iter().find(|v| &v.id == value_id) else { continue };
            put(Kind::CodeValue(*subject), value_key(type_id, value_id), compat_value.clone(), format!("{}/{}", code.name, value.name));
        }
    }
    // Global and EPS activity code types and their values (SAM IDs carry the numbers; adopt/activity_codes.rs).
    let mut activity_types: BTreeMap<String, String> = BTreeMap::new();
    if let Ok(t) = xer.table("ACTVTYPE") {
        if let (Ok(i), Ok(n), Ok(s)) = (t.field("actv_code_type_id"), t.field("actv_code_type"), t.field("actv_code_type_scope")) {
            for row in &t.rows {
                let scope = match row[s].trim() {
                    "AS_Global" => "Global",
                    "AS_EPS" => "EPS",
                    _ => continue,
                };
                let short = format!("{scope}/{}", row[n].trim());
                activity_types.insert(row[i].trim().to_owned(), short.clone());
                put(Kind::ActivityCodeType, format!("AC{}", row[i].trim()), row[i].trim().to_owned(), short);
            }
        }
    }
    if let Ok(t) = xer.table("ACTVCODE") {
        if let (Ok(i), Ok(ty), Ok(s)) = (t.field("actv_code_id"), t.field("actv_code_type_id"), t.field("short_name")) {
            for row in &t.rows {
                let Some(type_short) = activity_types.get(row[ty].trim()) else { continue };
                put(
                    Kind::ActivityCodeValue,
                    value_key(&format!("AC{}", row[ty].trim()), &format!("V{}", row[i].trim())),
                    row[i].trim().to_owned(),
                    format!("{type_short}/{}", row[s].trim()),
);
            }
        }
    }
    // Field types of projects, WBS elements and resources.
    if let Ok(t) = xer.table("UDFTYPE") {
        if let (Ok(i), Ok(table), Ok(label)) = (t.field("udf_type_id"), t.field("table_name"), t.field("udf_type_label")) {
            for row in &t.rows {
                if !matches!(row[table].trim(), "PROJECT" | "PROJWBS" | "RSRC") {
                    continue;
                }
                put(Kind::Field, format!("UDF{}", row[i].trim()), row[i].trim().to_owned(), format!("{}/{}", row[table].trim(), row[label].trim()));
            }
        }
    }
    FileIdentities { database, objects }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(database: Option<&str>, object: &str, short: &str) -> Identity {
        Identity { kind: Kind::Resource, database: database.map(str::to_owned), object: object.into(), short_name: short.into() }
    }

    #[test]
    fn one_named_database_matches_by_number_and_others_by_short_name() {
        // Same database: the number decides, even after a rename in between the two exports.
        assert!(identity(Some("PMDB"), "12", "ENG").same(&identity(Some("PMDB"), "12", "ENGINEER")));
        assert!(!identity(Some("PMDB"), "12", "ENG").same(&identity(Some("PMDB"), "13", "ENG")));
        // Unknown or different databases: the short name decides, as the standard import matches by ID.
        assert!(identity(None, "12", "ENG").same(&identity(None, "99", "ENG")));
        assert!(identity(Some("A"), "12", "ENG").same(&identity(Some("B"), "40", "ENG")));
        assert!(!identity(None, "12", "ENG").same(&identity(None, "12", "PM")));
    }
}
