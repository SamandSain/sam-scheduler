//! D7 write rules for the ten EPPM workspace and view tables. The reviewed writer
//! admits these tables only for an `Authority` whose `eppm_direct` is true (the gated EPPM route in
//! `sam_commands::eppm::views`).

use crate::compat_write::{AdminTable, Operation};

const INSERT_DELETE: &[Operation] = &[Operation::Insert, Operation::Delete];
const ALL: &[Operation] = &[Operation::Insert, Operation::Update, Operation::Delete];

/// D7: what the reviewed writer may change in the ten workspace and view tables, through the
/// gated EPPM route only (`compat_write::Authority::eppm_direct`). Opaque payloads (dashboard layout
/// text, portlet settings, workspace preferences, view blobs) are never written: their columns
/// are not listed. Owners: a user changes its own dashboards and views and shares or unshares
/// them; anyone may leave a share; every other change needs an Admin Superuser. Unverified until
/// a capture: EPPM's own sharing privileges, the NEXTKEY names of
/// DASHBOARD, VIEWPREF and WORKSPACE, and whether EPPM caches these rows in its web tier.
pub const VIEW_TABLES: &[AdminTable] = &[
    AdminTable {
        name: "DASHBOARD",
        plan: "D7",
        key: "dashboard_id",
        columns: &["dashboard_name", "user_id", "table_name", "fk_id", "lock_filter_flag", "max_rows_per_portlet"],
        operations: ALL,
        own_rows: true,
        parents: &[("user_id", "USERS", "user_id")],
    },
    AdminTable {
        name: "DASHUSER",
        plan: "D7",
        key: "dashboard_id user_id",
        columns: &[],
        operations: INSERT_DELETE,
        own_rows: true,
        parents: &[("dashboard_id", "DASHBOARD", "dashboard_id"), ("user_id", "USERS", "user_id")],
    },
    AdminTable {
        name: "WORKSPACE",
        plan: "D7",
        key: "workspace_id",
        columns: &["workspace_name"],
        operations: &[Operation::Update],
        own_rows: false,
        parents: &[],
    },
    AdminTable {
        name: "USERWKSP",
        plan: "D7",
        key: "user_id workspace_id",
        columns: &["proj_id"],
        operations: INSERT_DELETE,
        own_rows: true,
        parents: &[("user_id", "USERS", "user_id"), ("workspace_id", "WORKSPACE", "workspace_id"), ("proj_id", "PROJECT", "proj_id")],
    },
    AdminTable {
        name: "TASKWKSP",
        plan: "D7",
        key: "workspace_id task_id",
        columns: &["proj_id"],
        operations: INSERT_DELETE,
        own_rows: false,
        parents: &[("workspace_id", "WORKSPACE", "workspace_id"), ("task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id")],
    },
    AdminTable {
        name: "PROJWSRPT",
        plan: "D7",
        key: "rpt_id proj_id",
        columns: &[],
        operations: INSERT_DELETE,
        own_rows: false,
        parents: &[("rpt_id", "RPT", "rpt_id"), ("proj_id", "PROJECT", "proj_id")],
    },
    AdminTable {
        name: "VIEWPREF",
        plan: "D7",
        key: "view_pref_id",
        columns: &["view_pref_name", "view_pref_type", "user_id"],
        operations: ALL,
        own_rows: true,
        parents: &[("user_id", "USERS", "user_id")],
    },
    AdminTable {
        name: "VWPREFDASH",
        plan: "D7",
        key: "dashboard_id view_pref_id",
        columns: &["seq_num"],
        operations: ALL,
        own_rows: true,
        parents: &[("dashboard_id", "DASHBOARD", "dashboard_id"), ("view_pref_id", "VIEWPREF", "view_pref_id")],
    },
    AdminTable {
        name: "VWPREFDATA",
        plan: "D7",
        key: "view_pref_id view_pref_key",
        columns: &["view_pref_value"],
        operations: ALL,
        own_rows: true,
        parents: &[("view_pref_id", "VIEWPREF", "view_pref_id")],
    },
    AdminTable {
        name: "VWPREFUSER",
        plan: "D7",
        key: "view_pref_id user_id",
        columns: &[],
        operations: INSERT_DELETE,
        own_rows: true,
        parents: &[("view_pref_id", "VIEWPREF", "view_pref_id"), ("user_id", "USERS", "user_id")],
    },
];

pub fn view_table(table: &str) -> Option<&'static AdminTable> {
    VIEW_TABLES.iter().find(|view| view.name == table)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_rules_cover_the_ten_d7_tables_in_order() {
        assert!(super::VIEW_TABLES.iter().map(|view| view.name).eq(super::super::D7_TABLES.iter().copied()));
        for view in super::VIEW_TABLES {
            assert_eq!(view.plan, "D7");
            for (column, _, _) in view.parents {
                assert!(view.key.split_whitespace().any(|key| key == *column) || view.columns.contains(column), "{}.{column}", view.name);
            }
        }
    }
}
