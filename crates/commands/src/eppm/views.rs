//! from the ten PMDB tables (DASHBOARD, DASHUSER, WORKSPACE, USERWKSP, TASKWKSP, PROJWSRPT,
//! VIEWPREF, VWPREFDASH, VWPREFDATA, VWPREFUSER), and their reviewed changes.
//!
//! Reads run in one rolled-back transaction. Every object carries its stable ID, why the user may
//! see it (owned, shared with the user, workspace membership, or Admin Superuser) and its links:
//! dashboard to views in order, view to its key/value data, workspace to its activities and the
//! project's workspace reports. Layout text, portlet settings, workspace preferences and view
//! blobs are kept exactly as read (opaque), never interpreted or written.
//!
//! Changes go through the reviewed writer (`sam_storage::compat_write`) with the D7 table rules in
//! `sam_storage::eppm_pmdb::VIEW_TABLES`, and only when the person confirms the company agreed to
//! direct EPPM database writes (`DirectWrites::CompanyAgreed`): EPPM's published APIs have no
//! dashboard, workspace or view service, so there is no the database-documented write route.
//! Unverified until a capture: visibility of portfolio and
//! global views beyond owner/share/superuser, EPPM's own sharing privileges, the NEXTKEY names,
//! soft-delete of a dashboard leaving its share and view links, and web-tier caching.

use crate::compat_database::Provider;
use sam_storage::eppm_pmdb::{self, Reader};
use sam_storage::compat_write::{self, Authority, Change, Evaluation, Operation, CompatUserAuthority, Plan, Row, Tx};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn key<const N: usize>(pairs: [(&str, &str); N]) -> Row {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), Some(v.to_owned()))).collect()
}

fn value<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row.get(column).and_then(Option::as_deref)
}

fn id(row: &Row, column: &str) -> Option<i64> {
    value(row, column)?.parse().ok()
}

fn active(rows: Vec<Row>) -> Vec<Row> {
    rows.into_iter().filter(|row| value(row, "delete_date").is_none_or(str::is_empty)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Owned,
    SharedWithUser,
    WorkspaceMember,
    AdminSuperuser,
}

#[derive(Debug, Serialize)]
pub struct Dashboard {
    pub id: i64,
    pub name: String,
    pub owner: Option<i64>,
    pub access: Access,
    pub shared_with: Vec<i64>,
    /// The DASHUSER rows as read (the base of an unshare).
    pub shares: Vec<Row>,
    /// The object the dashboard belongs to (DASHBOARD.table_name and fk_id), when set.
    pub association: Option<(String, Option<i64>)>,
    pub lock_filter: bool,
    pub max_rows_per_portlet: Option<i64>,
    /// View IDs in portlet order (VWPREFDASH.seq_num).
    pub views: Vec<i64>,
    /// Opaque, exactly as stored.
    pub layout: Option<String>,
    pub portlet_settings: Option<String>,
    /// The row as read, for the base of a reviewed change.
    pub row: Row,
}

#[derive(Debug, Serialize)]
pub struct ViewData {
    pub key: String,
    pub value: Option<String>,
    /// Opaque, exactly as stored.
    pub blob: Option<String>,
    pub row: Row,
}

#[derive(Debug, Serialize)]
pub struct View {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub owner: Option<i64>,
    pub access: Access,
    pub shared_with: Vec<i64>,
    /// The VWPREFUSER rows as read (the base of an unshare).
    pub shares: Vec<Row>,
    pub data: Vec<ViewData>,
    pub row: Row,
}

#[derive(Debug, Serialize)]
pub struct Workspace {
    pub id: i64,
    pub project: i64,
    pub name: String,
    pub kind: String,
    pub access: Access,
    pub members: Vec<i64>,
    /// The USERWKSP rows as read (the base of leaving the workspace).
    pub memberships: Vec<Row>,
    pub activities: Vec<i64>,
    /// Report IDs linked to the workspace's project (PROJWSRPT).
    pub reports: Vec<i64>,
    /// Opaque, exactly as stored.
    pub preferences: Option<String>,
    pub row: Row,
}

#[derive(Debug, Serialize)]
pub struct UserViews {
    pub user_id: i64,
    pub user_name: String,
    pub admin_superuser: bool,
    pub dashboards: Vec<Dashboard>,
    pub views: Vec<View>,
    pub workspaces: Vec<Workspace>,
    /// Missing tables (a Professional database has none of these).
    pub missing_tables: Vec<&'static str>,
}

fn ids(rows: &[Row], column: &str) -> Vec<i64> {
    let set: BTreeSet<i64> = rows.iter().filter_map(|row| id(row, column)).collect();
    set.into_iter().collect()
}

/// Everything the user may see, read in one rolled-back transaction.
pub fn user_views(provider: &dyn Provider, user_name: &str) -> Result<UserViews, String> {
    let writer = provider.writer().ok_or("This kind of database has no transaction reader yet")?;
    eppm_pmdb::read(writer, |reader: &mut Reader<'_>| collect(reader, user_name))
}

fn collect(reader: &mut Reader<'_>, user_name: &str) -> Result<UserViews, String> {
    let missing_tables: Vec<&'static str> = eppm_pmdb::D7_TABLES.iter().copied().filter(|table| !reader.visible(table)).collect();
    let users = active(reader.rows("USERS", &key([("user_name", user_name)]))?);
    let [user] = users.as_slice() else { return Err(format!("{user_name} is not exactly one EPPM user")) };
    let user_id = id(user, "user_id").ok_or("USERS.user_id is empty")?;
    let me = user_id.to_string();
    let admin_superuser = match value(user, "prof_id") {
        Some(profile) => active(reader.rows("PROFILE", &key([("prof_id", profile)]))?).iter().any(|row| value(row, "superuser_flag") == Some("Y")),
        None => false,
    };
    if missing_tables.len() == eppm_pmdb::D7_TABLES.len() {
        return Ok(UserViews { user_id, user_name: user_name.into(), admin_superuser, dashboards: Vec::new(), views: Vec::new(), workspaces: Vec::new(), missing_tables });
    }
    let rows = |reader: &mut Reader<'_>, table: &str, column: &str, value: &str| -> Result<Vec<Row>, String> {
        if reader.visible(table) { reader.rows(table, &key([(column, value)])).map(active) } else { Ok(Vec::new()) }
    };

    // Dashboards: owned, then shared with the user.
    let mut dashboards = Vec::new();
    let owned = rows(reader, "DASHBOARD", "user_id", &me)?;
    let shared_ids: Vec<i64> = ids(&rows(reader, "DASHUSER", "user_id", &me)?, "dashboard_id");
    let mut seen = BTreeSet::new();
    let mut candidates: Vec<(Row, Access)> = owned.into_iter().map(|row| (row, Access::Owned)).collect();
    for dashboard in shared_ids {
        candidates.extend(rows(reader, "DASHBOARD", "dashboard_id", &dashboard.to_string())?.into_iter().map(|row| (row, Access::SharedWithUser)));
    }
    for (row, access) in candidates {
        let Some(dashboard) = id(&row, "dashboard_id") else { continue };
        if !seen.insert(dashboard) {
            continue;
        }
        let text = dashboard.to_string();
        let shares = rows(reader, "DASHUSER", "dashboard_id", &text)?;
        let shared_with = ids(&shares, "user_id");
        let mut links = rows(reader, "VWPREFDASH", "dashboard_id", &text)?;
        links.sort_by_key(|link| (id(link, "seq_num").unwrap_or(i64::MAX), id(link, "view_pref_id")));
        dashboards.push(Dashboard {
            id: dashboard,
            name: value(&row, "dashboard_name").unwrap_or_default().to_owned(),
            owner: id(&row, "user_id"),
            access,
            shared_with,
            shares,
            association: value(&row, "table_name").filter(|t| !t.is_empty()).map(|table| (table.to_owned(), id(&row, "fk_id"))),
            lock_filter: value(&row, "lock_filter_flag") == Some("Y"),
            max_rows_per_portlet: id(&row, "max_rows_per_portlet"),
            views: links.iter().filter_map(|link| id(link, "view_pref_id")).collect(),
            layout: value(&row, "dashboard_layout_data").map(str::to_owned),
            portlet_settings: value(&row, "portlet_settings_data").map(str::to_owned),
            row,
        });
    }

    // Views: owned, shared with the user, and those on the dashboards above.
    let mut wanted: Vec<(i64, Access)> = ids(&rows(reader, "VIEWPREF", "user_id", &me)?, "view_pref_id").into_iter().map(|v| (v, Access::Owned)).collect();
    wanted.extend(ids(&rows(reader, "VWPREFUSER", "user_id", &me)?, "view_pref_id").into_iter().map(|v| (v, Access::SharedWithUser)));
    for dashboard in &dashboards {
        wanted.extend(dashboard.views.iter().map(|v| (*v, dashboard.access)));
    }
    let mut views = Vec::new();
    let mut seen = BTreeSet::new();
    for (view, access) in wanted {
        if !seen.insert(view) {
            continue;
        }
        let text = view.to_string();
        let Some(row) = rows(reader, "VIEWPREF", "view_pref_id", &text)?.into_iter().next() else { continue };
        let owner = id(&row, "user_id");
        let access = if owner == Some(user_id) { Access::Owned } else { access };
        let shares = rows(reader, "VWPREFUSER", "view_pref_id", &text)?;
        let data = rows(reader, "VWPREFDATA", "view_pref_id", &text)?
.into_iter()
.map(|data| ViewData {
                key: value(&data, "view_pref_key").unwrap_or_default().to_owned(),
                value: value(&data, "view_pref_value").map(str::to_owned),
                blob: value(&data, "view_pref_value_blob").map(str::to_owned),
                row: data,
            })
.collect();
        views.push(View {
            id: view,
            name: value(&row, "view_pref_name").unwrap_or_default().to_owned(),
            kind: value(&row, "view_pref_type").unwrap_or_default().to_owned(),
            owner,
            access,
            shared_with: ids(&shares, "user_id"),
            shares,
            data,
            row,
        });
    }

    // Workspaces the user belongs to.
    let mut workspaces = Vec::new();
    let mut reports_by_project: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for workspace in ids(&rows(reader, "USERWKSP", "user_id", &me)?, "workspace_id") {
        let text = workspace.to_string();
        let Some(row) = rows(reader, "WORKSPACE", "workspace_id", &text)?.into_iter().next() else { continue };
        let project = id(&row, "proj_id").unwrap_or_default();
        let memberships = rows(reader, "USERWKSP", "workspace_id", &text)?;
        if let std::collections::btree_map::Entry::Vacant(entry) = reports_by_project.entry(project) {
            entry.insert(ids(&rows(reader, "PROJWSRPT", "proj_id", &project.to_string())?, "rpt_id"));
        }
        workspaces.push(Workspace {
            id: workspace,
            project,
            name: value(&row, "workspace_name").unwrap_or_default().to_owned(),
            kind: value(&row, "workspace_type").unwrap_or_default().to_owned(),
            access: Access::WorkspaceMember,
            members: ids(&memberships, "user_id"),
            memberships,
            activities: ids(&rows(reader, "TASKWKSP", "workspace_id", &text)?, "task_id"),
            reports: reports_by_project[&project].clone(),
            preferences: value(&row, "workspace_prefs").map(str::to_owned),
            row,
        });
    }
    Ok(UserViews { user_id, user_name: user_name.into(), admin_superuser, dashboards, views, workspaces, missing_tables })
}

/// The person's confirmation that the company agreed to direct EPPM database writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectWrites {
    NotAgreed,
    CompanyAgreed,
}

/// One D7 change. Update, unshare and delete changes carry the row as it was read (`base`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "change")]
pub enum ViewChange {
    CreateDashboard { name: String, owner: i64 },
    RenameDashboard { dashboard: i64, name: String, base: Row },
    AssociateDashboard { dashboard: i64, table_name: Option<String>, fk_id: Option<i64>, base: Row },
    DeleteDashboard { dashboard: i64, base: Row },
    ShareDashboard { dashboard: i64, user: i64 },
    UnshareDashboard { dashboard: i64, user: i64, base: Row },
    AddViewToDashboard { dashboard: i64, view: i64, seq_num: i64 },
    RemoveViewFromDashboard { dashboard: i64, view: i64, base: Row },
    RenameView { view: i64, name: String, base: Row },
    SetViewValue { view: i64, key: String, value: Option<String>, base: Option<Row> },
    DeleteView { view: i64, base: Row },
    ShareView { view: i64, user: i64 },
    UnshareView { view: i64, user: i64, base: Row },
    JoinWorkspace { workspace: i64, user: i64, project: i64 },
    LeaveWorkspace { workspace: i64, user: i64, base: Row },
    RenameWorkspace { workspace: i64, name: String, base: Row },
    LinkActivity { workspace: i64, activity: i64, project: i64 },
    UnlinkActivity { workspace: i64, activity: i64, base: Row },
    LinkReport { report: i64, project: i64 },
    UnlinkReport { report: i64, project: i64, base: Row },
}

fn change(table: &str, operation: Operation, key: Row, values: Row, base: Option<Row>) -> Change {
    Change { table: table.into(), operation, key, values, base }
}

fn n(value: i64) -> String {
    value.to_string()
}

impl ViewChange {
    pub fn to_change(&self) -> Change {
        use Operation::{Delete, Insert, Update};
        use ViewChange::*;
        let k = |pairs: &[(&str, i64)]| -> Row { pairs.iter().map(|(k, v)| ((*k).to_owned(), Some(n(*v)))).collect() };
        let v = |pairs: &[(&str, Option<String>)]| -> Row { pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect() };
        match self {
            CreateDashboard { name, owner } => change("DASHBOARD", Insert, Row::new(), v(&[("dashboard_name", Some(name.clone())), ("user_id", Some(n(*owner))), ("lock_filter_flag", Some("N".into()))]), None),
            RenameDashboard { dashboard, name, base } => change("DASHBOARD", Update, k(&[("dashboard_id", *dashboard)]), v(&[("dashboard_name", Some(name.clone()))]), Some(base.clone())),
            AssociateDashboard { dashboard, table_name, fk_id, base } => {
                change("DASHBOARD", Update, k(&[("dashboard_id", *dashboard)]), v(&[("table_name", table_name.clone()), ("fk_id", fk_id.map(n))]), Some(base.clone()))
            }
            DeleteDashboard { dashboard, base } => change("DASHBOARD", Delete, k(&[("dashboard_id", *dashboard)]), Row::new(), Some(base.clone())),
            ShareDashboard { dashboard, user } => change("DASHUSER", Insert, k(&[("dashboard_id", *dashboard), ("user_id", *user)]), Row::new(), None),
            UnshareDashboard { dashboard, user, base } => change("DASHUSER", Delete, k(&[("dashboard_id", *dashboard), ("user_id", *user)]), Row::new(), Some(base.clone())),
            AddViewToDashboard { dashboard, view, seq_num } => {
                change("VWPREFDASH", Insert, k(&[("dashboard_id", *dashboard), ("view_pref_id", *view)]), v(&[("seq_num", Some(n(*seq_num)))]), None)
            }
            RemoveViewFromDashboard { dashboard, view, base } => change("VWPREFDASH", Delete, k(&[("dashboard_id", *dashboard), ("view_pref_id", *view)]), Row::new(), Some(base.clone())),
            RenameView { view, name, base } => change("VIEWPREF", Update, k(&[("view_pref_id", *view)]), v(&[("view_pref_name", Some(name.clone()))]), Some(base.clone())),
            SetViewValue { view, key, value, base } => {
                let row_key: Row = [("view_pref_id".to_owned(), Some(n(*view))), ("view_pref_key".to_owned(), Some(key.clone()))].into();
                match base {
                    Some(base) => change("VWPREFDATA", Update, row_key, v(&[("view_pref_value", value.clone())]), Some(base.clone())),
                    None => change("VWPREFDATA", Insert, row_key, v(&[("view_pref_value", value.clone())]), None),
                }
            }
            DeleteView { view, base } => change("VIEWPREF", Delete, k(&[("view_pref_id", *view)]), Row::new(), Some(base.clone())),
            ShareView { view, user } => change("VWPREFUSER", Insert, k(&[("view_pref_id", *view), ("user_id", *user)]), Row::new(), None),
            UnshareView { view, user, base } => change("VWPREFUSER", Delete, k(&[("view_pref_id", *view), ("user_id", *user)]), Row::new(), Some(base.clone())),
            JoinWorkspace { workspace, user, project } => change("USERWKSP", Insert, k(&[("user_id", *user), ("workspace_id", *workspace)]), v(&[("proj_id", Some(n(*project)))]), None),
            LeaveWorkspace { workspace, user, base } => change("USERWKSP", Delete, k(&[("user_id", *user), ("workspace_id", *workspace)]), Row::new(), Some(base.clone())),
            RenameWorkspace { workspace, name, base } => change("WORKSPACE", Update, k(&[("workspace_id", *workspace)]), v(&[("workspace_name", Some(name.clone()))]), Some(base.clone())),
            LinkActivity { workspace, activity, project } => change("TASKWKSP", Insert, k(&[("workspace_id", *workspace), ("task_id", *activity)]), v(&[("proj_id", Some(n(*project)))]), None),
            UnlinkActivity { workspace, activity, base } => change("TASKWKSP", Delete, k(&[("workspace_id", *workspace), ("task_id", *activity)]), Row::new(), Some(base.clone())),
            LinkReport { report, project } => change("PROJWSRPT", Insert, k(&[("rpt_id", *report), ("proj_id", *project)]), Row::new(), None),
            UnlinkReport { report, project, base } => change("PROJWSRPT", Delete, k(&[("rpt_id", *report), ("proj_id", *project)]), Row::new(), Some(base.clone())),
        }
    }
}

/// The reviewed-writer plan for a list of D7 changes.
pub fn plan(actor: &str, stamp: &str, changes: &[ViewChange]) -> Plan {
    Plan { actor: actor.to_owned(), stamp: stamp.to_owned(), changes: changes.iter().map(ViewChange::to_change).collect() }
}

/// The user check of the D1 writers, with the EPPM direct-write tables admitted.
pub struct EppmDirectAuthority;

impl Authority for EppmDirectAuthority {
    fn authorize(&self, tx: &mut dyn Tx, actor: &str, projects: &BTreeSet<i64>) -> Result<String, String> {
        CompatUserAuthority.authorize(tx, actor, projects)
    }

    fn eppm_direct(&self) -> bool {
        true
    }
}

fn agreed(agreement: DirectWrites) -> Result<(), String> {
    match agreement {
        DirectWrites::CompanyAgreed => Ok(()),
        DirectWrites::NotAgreed => Err(
            "EPPM has no published service for dashboards, workspaces and views, so SAM would write the database directly. Confirm the company agreed to direct EPPM database writes first. Nothing was written."
.into(),
),
    }
}

fn writer(provider: &dyn Provider) -> Result<&dyn compat_write::Writer, String> {
    provider.writer().ok_or_else(|| "Writing to this kind of database is not built yet".to_owned())
}

/// Reviewed change, step 1: every row it would insert, update or delete. Nothing is written.
pub fn preview(provider: &dyn Provider, plan: &Plan, agreement: DirectWrites) -> Result<Evaluation, String> {
    agreed(agreement)?;
    only_views(plan)?;
    compat_write::preview(writer(provider)?, plan, &EppmDirectAuthority)
}

/// Reviewed change, step 2: applies only the reviewed Preview, or writes nothing.
pub fn commit(provider: &dyn Provider, plan: &Plan, reviewed_sha256: &str, agreement: DirectWrites) -> Result<Evaluation, String> {
    agreed(agreement)?;
    only_views(plan)?;
    compat_write::commit(writer(provider)?, plan, &EppmDirectAuthority, reviewed_sha256)
}

fn only_views(plan: &Plan) -> Result<(), String> {
    match plan.changes.iter().find(|change| eppm_pmdb::view_table(&change.table).is_none()) {
        Some(change) => Err(format!("{} is not a D7 workspace or view table. Nothing was written.", change.table)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_change_maps_to_a_d7_table_with_its_documented_key() {
        let base: Row = [("update_date".to_owned(), None)].into();
        let changes = vec![
            ViewChange::CreateDashboard { name: "Mine".into(), owner: 1 },
            ViewChange::ShareDashboard { dashboard: 2, user: 3 },
            ViewChange::UnshareDashboard { dashboard: 2, user: 3, base: base.clone() },
            ViewChange::AddViewToDashboard { dashboard: 2, view: 4, seq_num: 1 },
            ViewChange::SetViewValue { view: 4, key: "columns".into(), value: Some("a,b".into()), base: None },
            ViewChange::JoinWorkspace { workspace: 5, user: 3, project: 9 },
            ViewChange::LinkActivity { workspace: 5, activity: 6, project: 9 },
            ViewChange::LinkReport { report: 7, project: 9 },
            ViewChange::RenameWorkspace { workspace: 5, name: "W".into(), base },
        ];
        let plan = plan("ann", "2026-11-21 12:00:00", &changes);
        for change in &plan.changes {
            let table = eppm_pmdb::view_table(&change.table).unwrap();
            let key: BTreeSet<&str> = table.key.split_whitespace().collect();
            if !(change.operation == Operation::Insert && key.len() == 1) {
                assert_eq!(change.key.keys().map(String::as_str).collect::<BTreeSet<_>>(), key, "{}", change.table);
            }
            assert!(table.operations.contains(&change.operation), "{}", change.table);
            for column in change.values.keys() {
                assert!(table.columns.contains(&column.as_str()), "{}.{column}", change.table);
            }
        }
        assert!(only_views(&plan).is_ok());
    }

    #[test]
    fn direct_writes_need_the_company_agreement_and_d7_tables_only() {
        assert!(agreed(DirectWrites::NotAgreed).is_err());
        let mut plan = plan("ann", "2026-11-21 12:00:00", &[ViewChange::ShareView { view: 1, user: 2 }]);
        plan.changes[0].table = "TASK".into();
        assert!(only_views(&plan).is_err());
    }
}
