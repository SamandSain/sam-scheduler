//! Read-only access to the users, security and settings tables (plan D3, D4) and the
//! registry of tables and columns manages itself (plan D6).
//!
//! The readers here never write. Reviewed changes to the D3/D4 tables go only through the
//! reviewed writer (`compat_write::ADMIN_TABLES`: listed tables, operations and columns, Admin
//! Superuser rule); the D6 tables below are never written. Stored passwords are never read: the
//! shared provider mapping (BusinessScope::Admin) leaves credential columns out of every snapshot,
//! and the writer removes them from every row it reads.

use crate::compat_source::Snapshot;
use std::collections::BTreeMap;

/// D3 tables, from the scope manifest. USERENG, PUBUSER and the consent table are read as rows only.
pub const D3_TABLES: &[&str] = &[
    "USERS", "PROFPRIV", "OBSPROJ", "UACCESS", "RSRCSEC", "PCATUSER", "PUBUSER", "USERENG",
    "USER_ACCEPTANCE_CONSENTNORMAL",
];
/// D4 tables, from the scope manifest.
pub const D4_TABLES: &[&str] = &["PREFER", "SETTINGS", "USERDATA", "USERCOL", "USERSET", "ADMIN_CONFIG"];

/// Columns never read: they hold stored credentials, which are not a login route for SAM.
const NEVER_READ: &[&str] = &["passwd", "email_srv_passwd"];

#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub fields: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
}

impl Grid {
    pub fn column(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|field| field == name)
    }

    /// Value of a column in one row. None when the column is absent or the cell is null/empty.
    pub fn get<'a>(&'a self, row: &'a [Option<String>], name: &str) -> Option<&'a str> {
        let index = self.column(name)?;
        row.get(index)?.as_deref().filter(|value| !value.is_empty())
    }

    /// Rows the standard behaviour has not logically deleted (delete_date and delete_session_id empty).
    pub fn active(&self) -> Vec<&Vec<Option<String>>> {
        let lifecycle: Vec<usize> = ["delete_date", "delete_session_id"]
.iter()
.filter_map(|name| self.column(name))
.collect();
        self.rows
.iter()
.filter(|row| lifecycle.iter().all(|&i| row.get(i).and_then(|c| c.as_deref()).is_none_or(str::is_empty)))
.collect()
    }
}

/// Tables read from one database, keyed by upper-case name. A missing table is absent.
#[derive(Clone, Debug, Default)]
pub struct TableSet {
    pub tables: BTreeMap<String, Grid>,
    /// Requested tables the database does not have, so callers can say what was not available.
    pub missing: Vec<String>,
}

impl TableSet {
    pub fn grid(&self, name: &str) -> Option<&Grid> {
        self.tables.get(name)
    }
}

impl TableSet {
    /// Turn a provider snapshot (SQLite, SQL Server or the database, read with ReadScope::Admin) into the
    /// tables the D3 and D4 readers use. A wanted table the snapshot lacks is listed in `missing`.
    pub fn from_snapshot(snapshot: &Snapshot, wanted: &[&str]) -> TableSet {
        let mut set = TableSet::default();
        for &name in wanted {
            match snapshot.tables.iter().find(|table| table.name.eq_ignore_ascii_case(name)) {
                Some(table) => {
                    set.tables.insert(
                        name.to_owned(),
                        Grid { fields: table.fields.clone(), rows: table.rows.clone() },
);
                }
                None => set.missing.push(name.to_owned()),
            }
        }
        set
    }
}

// ---------------------------------------------------------------------------------------
// D6: tables and columns manages itself.
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Records of deleted rows kept for clients to refresh from.
    DeletedKeys,
    /// Key and project-mapping work areas used by import, copy and bulk operations.
    KeyWorkArea,
    Audit,
    Queue,
    SessionMap,
    /// Cached query definitions and results.
    QueryCache,
    Log,
    /// Registries of rules, events, releases and external applications.
    Registry,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Managed {
    pub table: &'static str,
    pub role: Role,
    pub responsibility: &'static str,
    /// Diagnostics may read the table; SAM never writes it.
    pub readable: bool,
}

const fn m(table: &'static str, role: Role, responsibility: &'static str) -> Managed {
    Managed { table, role, responsibility, readable: true }
}

pub const MANAGED: &[Managed] = &[
    m("DLTACCT", Role::DeletedKeys, "deleted cost account keys"),
    m("DLTACTV", Role::DeletedKeys, "deleted activity code keys"),
    m("DLTOBS", Role::DeletedKeys, "deleted OBS keys"),
    m("DLTROLE", Role::DeletedKeys, "deleted role keys"),
    m("DLTRSRC", Role::DeletedKeys, "deleted resource keys"),
    m("DLTRSRL", Role::DeletedKeys, "deleted resource rate keys"),
    m("DLTUSER", Role::DeletedKeys, "deleted user keys"),
    m("TEMPKEYS", Role::KeyWorkArea, "temporary key pairs for bulk operations"),
    m("TPROJMAP", Role::KeyWorkArea, "temporary project key mapping"),
    m("PKXREF", Role::KeyWorkArea, "primary key cross reference"),
    m("UPKLIST", Role::KeyWorkArea, "unique primary key list"),
    m("PRMAUDIT", Role::Audit, "The audit trail written by the database triggers"),
    m("SPIDMAP", Role::SessionMap, "database session to source session map"),
    m("REFRDEL", Role::DeletedKeys, "refresh deletions"),
    m("PRMQUEUE", Role::Queue, "The message queue"),
    m("HQUERY", Role::QueryCache, "hierarchy query cache"),
    m("HQDATA", Role::QueryCache, "hierarchy query data"),
    m("QUERYLIB", Role::QueryCache, "query library"),
    m("BGPLOG", Role::Log, "background process log"),
    m("BRE_REGISTRY", Role::Registry, "business rule registry"),
    m("UEVNTREG", Role::Registry, "user event registry"),
    m("RELEASE", Role::Registry, "Source release record"),
    m("EXTAPP", Role::Registry, "registered external applications"),
];

/// Columns the standard behaviour stamps on every row. SAM never supplies them.
pub const MANAGED_COLUMNS: &[&str] = &[
    "create_date", "create_user", "update_date", "update_user", "delete_date", "delete_session_id",
];

/// Credentials: never read, never written.
pub const PROTECTED_COLUMNS: &[&str] = NEVER_READ;

pub fn managed(table: &str) -> Option<&'static Managed> {
    MANAGED.iter().find(|entry| entry.table.eq_ignore_ascii_case(table))
}

/// Every provider and writer calls this with the tables and columns a write would touch.
/// It refuses the whole write, with no partial result, when any entry belongs to the standard behaviour.
pub fn refuse_internal_write<'a>(
    tables: impl IntoIterator<Item = &'a str>,
    columns: impl IntoIterator<Item = &'a str>,
) -> Result<(), String> {
    let tables: Vec<String> = tables
.into_iter()
.filter(|table| managed(table).is_some())
.map(str::to_ascii_uppercase)
.collect();
    if !tables.is_empty() {
        return Err(format!("The database manages {} itself; SAM does not write it", tables.join(", ")));
    }
    let columns: Vec<String> = columns
.into_iter()
.filter(|column| {
            MANAGED_COLUMNS.iter().chain(PROTECTED_COLUMNS).any(|name| name.eq_ignore_ascii_case(column))
        })
.map(str::to_ascii_lowercase)
.collect();
    if !columns.is_empty() {
        return Err(format!("The database manages column {} itself; SAM does not write it", columns.join(", ")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_the_23_manifest_tables_once() {
        let names: std::collections::BTreeSet<_> = MANAGED.iter().map(|entry| entry.table).collect();
        assert_eq!(MANAGED.len(), 23);
        assert_eq!(names.len(), 23);
    }

    #[test]
    fn guard_refuses_internal_tables_and_stamp_columns() {
        assert!(refuse_internal_write(["TASK"], ["task_name"]).is_ok());
        assert!(refuse_internal_write(["task", "prmqueue"], []).unwrap_err().contains("PRMQUEUE"));
        assert!(refuse_internal_write(["TASK"], ["Update_Date"]).unwrap_err().contains("update_date"));
        assert!(refuse_internal_write(["USERS"], ["passwd"]).is_err());
    }
}
