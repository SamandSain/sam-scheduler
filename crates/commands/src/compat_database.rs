//! Read-only database commands. Providers supply one schema-checked snapshot per request.

use sam_exchange::{Table, compat_database};
use sam_storage::{connection_settings::Settings, compat_sql_server, compat_sqlite};
use serde::Serialize;
use std::{collections::BTreeMap, path::Path};

pub use compat_sql_server::{Authentication, Connection as SqlServer};
pub use sam_storage::compat_source::{ReadScope, Snapshot, Table as SourceTable};
pub use sam_storage::compat_write::{
    ADMIN_TABLES, AdminTable, Authority, CORE_TABLES, Change, CoreGate, CoreTable, Evaluation, Operation, CompatUserAuthority, Plan,
    Row as WriteRow, Writer, admin_table, core_table,
};
use sam_storage::{compat_write, compat_write_dialects::SqliteWriter};

pub trait Provider {
    fn read_snapshot(&self, scope: ReadScope) -> Result<Snapshot, String>;

    /// The reviewed writer for this database, when one is built (SQLite, SQL Server, the database).
    fn writer(&self) -> Option<&dyn Writer> {
        None
    }

    /// Where this database is, as the person connecting named it: part of its test
    /// fingerprint. Empty when the provider cannot say.
    fn identity(&self) -> String {
        String::new()
    }
}

pub struct Sqlite<'a> {
    pub path: &'a Path,
    pub settings: Settings,
}

impl Provider for Sqlite<'_> {
    fn read_snapshot(&self, scope: ReadScope) -> Result<Snapshot, String> {
        compat_sqlite::read(self.path, &self.settings, scope)
    }

    fn identity(&self) -> String {
        let path = std::fs::canonicalize(self.path).unwrap_or_else(|_| self.path.to_path_buf());
        format!("sqlite
{}", path.display())
    }

    fn writer(&self) -> Option<&dyn Writer> {
        Some(self)
    }
}

impl Writer for Sqlite<'_> {
    fn transact(&self, mode: compat_write::Mode, body: &mut compat_write::Body<'_>) -> Result<Evaluation, String> {
        SqliteWriter { path: self.path, settings: self.settings }.transact(mode, body)
    }
}

impl Provider for SqlServer<'_> {
    fn read_snapshot(&self, scope: ReadScope) -> Result<Snapshot, String> {
        compat_sql_server::read(self, scope)
    }

    fn identity(&self) -> String {
        format!("sql-server
{}
{}", self.server.trim().to_ascii_lowercase(), self.database.trim().to_ascii_lowercase())
    }

    fn writer(&self) -> Option<&dyn Writer> {
        Some(self)
    }
}


#[derive(Serialize)]
pub struct Inspection {
    pub schema_profile: &'static str,
    pub schema_sha256: String,
    pub unmapped_tables: Vec<String>,
    pub unread_columns: BTreeMap<&'static str, Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_note: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Preview {
    pub source: Snapshot,
    pub deleted_rows: BTreeMap<String, usize>,
    #[serde(flatten)]
    pub projection: compat_database::Preview,
}

pub fn inspect(provider: &dyn Provider) -> Result<Inspection, String> {
    let snapshot = provider.read_snapshot(ReadScope::Inspect)?;
    Ok(Inspection {
        schema_profile: snapshot.schema_profile,
        schema_sha256: snapshot.schema_sha256,
        unmapped_tables: snapshot.unmapped_tables,
        unread_columns: snapshot.unread_columns,
        read_note: snapshot.read_note,
    })
}

pub fn list(provider: &dyn Provider) -> Result<compat_database::Catalog, String> {
    let snapshot = provider.read_snapshot(ReadScope::Catalog)?;
    let mut catalog = compat_database::catalog(&active_tables(&snapshot).0)?;
    catalog.read_note = snapshot.read_note;
    // The connection's status names the release the schema shows; a database that cannot be probed
    // still lists its projects.
    catalog.release = release(provider).ok().map(|detection| detection.status);
    Ok(catalog)
}

/// `list` plus the ids a reviewed write plan needs: every USERS row (user_id, user_name) and the first `per_project`
/// TASK rows (task_id, task_code, wbs_id) of each of the first `projects` catalogue projects. Read only; passwords are never read.
#[derive(Serialize)]
pub struct CatalogWithIds {
    #[serde(flatten)]
    pub catalog: compat_database::Catalog,
    pub users: Vec<BTreeMap<String, Option<String>>>,
    pub tasks: Vec<BTreeMap<String, Option<String>>>,
}

fn pick(table: &SourceTable, wanted: &[&str], extra: Option<(&str, i64)>, limit: usize) -> Vec<BTreeMap<String, Option<String>>> {
    let at = |name: &str| table.fields.iter().position(|field| field == name);
    let live = |row: &Vec<Option<String>>| {
        ["delete_date", "delete_session_id"].iter().all(|name| at(name).and_then(|i| row.get(i)).is_none_or(|v| v.as_deref().is_none_or(str::is_empty)))
    };
    table
.rows
.iter()
.filter(|row| live(row))
.map(|row| {
            let mut out: BTreeMap<String, Option<String>> = wanted
.iter()
.map(|name| ((*name).to_owned(), at(name).and_then(|i| row.get(i).cloned()).flatten()))
.collect();
            if let Some((name, project)) = extra {
                out.insert(name.to_owned(), Some(project.to_string()));
            }
            out
        })
.take(limit)
.collect()
}

pub fn list_with_ids(provider: &dyn Provider, projects: usize, per_project: usize) -> Result<CatalogWithIds, String> {
    let catalog = list(provider)?;
    let admin = provider.read_snapshot(ReadScope::Admin)?;
    let users = admin
.tables
.iter()
.find(|table| table.name == "USERS")
.map(|table| pick(table, &["user_id", "user_name"], None, usize::MAX))
.unwrap_or_default();
    let mut tasks = Vec::new();
    for project in catalog.projects.iter().take(projects) {
        let snapshot = provider.read_snapshot(ReadScope::Project(project.source_id))?;
        if let Some(table) = snapshot.tables.iter().find(|table| table.name == "TASK") {
            tasks.extend(pick(table, &["task_id", "task_code", "wbs_id"], Some(("source_project_id", project.source_id)), per_project));
        }
    }
    Ok(CatalogWithIds { catalog, users, tasks })
}

/// The release of a connected database from its schema (tables and columns, `release-markers.tsv`), with the version
/// profile SAM applies for it. Nothing is written.
pub fn release(provider: &dyn Provider) -> Result<sam_storage::eppm_pmdb::ReleaseDetection, String> {
    let inspection = crate::eppm::pmdb::inspect(provider)?;
    Ok(sam_storage::eppm_pmdb::detect(&inspection.fingerprint))
}

/// `inspect` and the detected release together, for the CLI.
#[derive(Serialize)]
pub struct InspectionWithRelease {
    #[serde(flatten)]
    pub inspection: Inspection,
    pub release: Option<sam_storage::eppm_pmdb::ReleaseDetection>,
}

pub fn inspect_with_release(provider: &dyn Provider) -> Result<InspectionWithRelease, String> {
    Ok(InspectionWithRelease { inspection: inspect(provider)?, release: release(provider).ok() })
}

/// D3 and D4: read the users, security and settings tables through any merged provider (SQLite,
/// SQL Server or the database). Credential columns are never part of the snapshot.
pub fn admin_tables(provider: &dyn Provider, wanted: &[&str]) -> Result<sam_storage::compat_admin::TableSet, String> {
    let snapshot = provider.read_snapshot(ReadScope::Admin)?;
    Ok(sam_storage::compat_admin::TableSet::from_snapshot(&snapshot, wanted))
}

/// The D3 users and security tables and the D4 settings tables, as the desktop's Security and
/// Settings Diagnostics and the CLI's `enterprise-db security|settings` read them (one shared read).
pub fn diagnostic_tables(provider: &dyn Provider) -> Result<sam_storage::compat_admin::TableSet, String> {
    use sam_storage::compat_admin::{D3_TABLES, D4_TABLES};
    let wanted: Vec<&str> = D3_TABLES.iter().chain(D4_TABLES).copied().collect();
    admin_tables(provider, &wanted)
}

#[derive(Serialize)]
pub struct SecurityDiagnostics {
    pub identity: crate::compat_security::Identity,
    /// Projects (source_id and code) of the database catalogue this user may open.
    pub visible_projects: Vec<(i64, String)>,
}

/// D3 read-only diagnostics: what grants the named user, and which catalogue projects that allows.
pub fn security_diagnostics(provider: &dyn Provider, user_name: &str) -> Result<SecurityDiagnostics, String> {
    let identity = crate::compat_security::identity(&diagnostic_tables(provider)?, user_name)?;
    let visible_projects = list(provider)?
.projects
.into_iter()
.filter(|project| identity.may_see_project(project.source_id))
.map(|project| (project.source_id, project.code))
.collect();
    Ok(SecurityDiagnostics { identity, visible_projects })
}

/// D4 read-only diagnostics: The standard admin preferences, scoped settings and column labels.
pub fn settings_diagnostics(provider: &dyn Provider) -> Result<crate::compat_settings::Settings, String> {
    Ok(crate::compat_settings::project(&diagnostic_tables(provider)?))
}

/// Open as one read-only model and its source Preview. No SAM workspace is opened.
pub fn open(provider: &dyn Provider, project: i64) -> Result<Preview, String> {
    let source = provider.read_snapshot(ReadScope::Project(project))?;
    let fingerprint_input = serde_json::to_vec(&source).map_err(|error| error.to_string())?;
    let (tables, deleted_rows) = active_tables(&source);
    let mut settings = crate::default_settings("");
    settings.origin =
        "SAM defaults for schedule options outside the enterprise database Preview profile".into();
    // The project carries the release the database's schema shows; a database that cannot be probed names none.
    settings.compat_release = release(provider).ok().and_then(|detection| detection.release);
    let projection = compat_database::preview(tables, project, settings, fingerprint_input)?;
    Ok(Preview {
        source,
        deleted_rows,
        projection,
    })
}

/// The projects with their baselines, which such a database keeps as projects of their own: a file with both gives the project its baselines.
pub fn with_baselines(catalog: &compat_database::Catalog, projects: &[i64]) -> Vec<i64> {
    let of = |p: &compat_database::Project| p.baseline_of.as_deref().and_then(|id| id.trim().parse::<i64>().ok());
    projects.iter().copied().chain(catalog.projects.iter().filter(|p| of(p).is_some_and(|id| projects.contains(&id)) && !projects.contains(&p.source_id)).map(|p| p.source_id)).collect()
}

/// Projects taken out of the database as one exchange file, with what they use of the company's calendars, resources, codes and the rest; the
/// database is only read. It goes through `bring::read` like a file from a disk. Projects tied to each other by relationships are best taken
/// out together. Also said: how many cells held something that is no text and were left empty.
pub fn take_out(provider: &dyn Provider, projects: &[i64]) -> Result<(Vec<u8>, usize), String> {
    if projects.is_empty() { return Err("Choose a project first.".into()); }
    let mut unread = 0;
    let mut reads = Vec::with_capacity(projects.len());
    for project in projects {
        let mut snapshot = provider.read_snapshot(ReadScope::File(*project))?;
        for table in &mut snapshot.tables {
            for hex in std::mem::take(&mut table.hex_cells) {
                let cell = &mut table.rows[hex.row][hex.column];
                *cell = cell.as_deref().and_then(text_of_hex);
                if cell.is_none() { unread += 1; }
            }
        }
        reads.push(active_tables(&snapshot).0);
    }
    let release = release(provider).ok().and_then(|detection| detection.release).map(|release| release.to_string());
    Ok((sam_exchange::compat_file::write(reads, projects, release.as_deref())?, unread))
}

/// Text that a database keeps as bytes: notes are UTF-8 in one release and UTF-16 in another.
fn text_of_hex(hex: &str) -> Option<String> {
    let bytes: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()).collect::<Option<_>>()?;
    if bytes.len() >= 2 && bytes.len() % 2 == 0 && bytes.iter().skip(1).step_by(2).filter(|b| **b == 0).count() * 2 > bytes.len() / 2 {
        return String::from_utf16(&bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()).ok();
    }
    String::from_utf8(bytes).ok().filter(|text| !text.contains('\0'))
}

fn active_tables(snapshot: &Snapshot) -> (Vec<Table>, BTreeMap<String, usize>) {
    let mut deleted_rows = BTreeMap::new();
    let tables = snapshot
.tables
.iter()
.map(|table| {
            let lifecycle: Vec<_> = ["delete_date", "delete_session_id"]
.iter()
.filter_map(|name| table.fields.iter().position(|field| field == name))
.collect();
            let rows: Vec<_> = table
.rows
.iter()
.filter(|row| {
                    lifecycle
.iter()
.all(|&index| row[index].as_deref().is_none_or(str::is_empty))
                })
.map(|row| {
                    row.iter()
.map(|cell| cell.clone().unwrap_or_default())
.collect()
                })
.collect();
            let deleted = table.rows.len() - rows.len();
            if deleted > 0 {
                deleted_rows.insert(table.name.to_owned(), deleted);
            }
            Table {
                name: table.name.into(),
                fields: table.fields.iter().map(|field| field.clone().into()).collect(),
                rows,
            }
        })
.collect();
    (tables, deleted_rows)
}

/// Reviewed write, step 0 for an update or delete: one row of a writable table (business or the
/// D3/D4 `ADMIN_TABLES`) exactly as Commit compares it, credentials removed. Nothing is written.
pub fn read_row(provider: &dyn Provider, table: &str, key: &WriteRow) -> Result<WriteRow, String> {
    compat_write::read_row(writer(provider)?, table, key)
}

/// Reviewed write, step 1: list every row the plan would insert, update or delete.
/// Nothing is written; the transaction is rolled back.
pub fn write_preview(provider: &dyn Provider, plan: &Plan) -> Result<Evaluation, String> {
    compat_write::preview(writer(provider)?, plan, &CompatUserAuthority)
}

/// Reviewed write, step 2: apply the plan only if it still produces the reviewed Preview.
pub fn write_commit(provider: &dyn Provider, plan: &Plan, reviewed_sha256: &str) -> Result<Evaluation, String> {
    compat_write::commit(writer(provider)?, plan, &CompatUserAuthority, reviewed_sha256)
}

/// The test fingerprint of a database: where it is (provider, server and database, or
/// file) and its schema fingerprint, so another database or another version at the same address gives another
/// fingerprint. An administrator marks a disposable database as a test database in Admin Preferences by it.
pub fn database_fingerprint(provider: &dyn Provider) -> Result<String, String> {
    let identity = provider.identity();
    if identity.is_empty() {
        return Err("This kind of enterprise database has no test fingerprint, so it cannot be marked as a test database.".into());
    }
    let schema = inspect(provider)?.schema_sha256;
    Ok(sam_domain::sha256(format!("sam-compat-test-database-v1
{identity}
{schema}").as_bytes()))
}

/// Writes a small workspace file whose Admin Preferences turn core writes on and mark THIS database as a test database
/// same fingerprint `enterprise-db fingerprint` prints is computed and stored in one step. The file must not exist: nothing is
/// overwritten. Returns the fingerprint. The caller (a reviewed job) is responsible for naming only a disposable database.
pub fn write_test_workspace(provider: &dyn Provider, out: &Path, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err("The test database name must be 1 to 80 printable characters.".into());
    }
    if out.exists() {
        return Err(format!("{} already exists; nothing was overwritten.", out.display()));
    }
    let fingerprint = database_fingerprint(provider)?;
    let mut store = sam_storage::Workspace::create(out)?;
    let current = store.admin_preferences()?;
    let mut settings = current.settings.clone();
    settings.compat_core_writes = sam_domain::admin_preferences::CompatCoreWrites {
        enabled: true,
        test_databases: vec![sam_domain::admin_preferences::TestDatabase { name: name.to_owned(), fingerprint: fingerprint.clone() }],
    };
    store.apply_admin_preferences(sam_domain::admin_preferences::Change { expected_revision: current.revision, settings })?;
    Ok(fingerprint)
}

/// The D2 core-table decision for a plan: off unless the plan has core rows, the setting
/// is on and this database's fingerprint is marked. A plan with core rows on an unmarked database is refused here,
/// and the writer refuses it again when the decision says no.
pub fn core_gate(provider: &dyn Provider, plan: &Plan, setting: &sam_domain::admin_preferences::CompatCoreWrites) -> Result<CoreGate, String> {
    if !plan.changes.iter().any(|change| core_table(&change.table).is_some()) {
        return Ok(CoreGate::off());
    }
    if !setting.enabled {
        return Err("Writing source activities, relationships, assignments, WBS, resources and roles is off (Admin Preferences > Enterprise databases). Nothing was written.".into());
    }
    let fingerprint = database_fingerprint(provider)?;
    if !setting.allows(&fingerprint) {
        return Err(format!(
            "This enterprise database is not marked as a test database (its fingerprint is {fingerprint}). Core writes are allowed only on marked test databases. Nothing was written."
));
    }
    Ok(CoreGate { allowed: true, database: fingerprint })
}

/// The EPPM direct-write tables a plan names (P4 status review and comments, D7 views), if any.
pub fn direct_tables(plan: &Plan) -> Vec<String> {
    let mut names: Vec<String> = plan.changes.iter().filter(|c| sam_storage::compat_write::direct_for(&c.table, Some(c.operation)).is_some()).map(|c| c.table.clone()).collect();
    names.sort();
    names.dedup();
    names
}

fn refuse_direct_without_agreement(plan: &Plan) -> Result<(), String> {
    let names = direct_tables(plan);
    if names.is_empty() {
        return Ok(());
    }
    Err(format!(
        "This plan changes EPPM direct-write tables ({}): No service exists for them, so SAM would write the database directly. Confirm the company agreed (--company-agreed-direct-writes) first. Nothing was written.",
        names.join(", ")
))
}

/// The gate of an EPPM direct write through enterprise-db: on top of the company's agreement the database must be one an
/// administrator marked as a test database (Admin Preferences > Databases), whatever tables the plan names. Core rows still
/// need the core-write setting, which the same mark satisfies.
fn direct_gate(provider: &dyn Provider, plan: &Plan, setting: &sam_domain::admin_preferences::CompatCoreWrites) -> Result<CoreGate, String> {
    if !setting.enabled {
        return Err("EPPM direct writes through enterprise-db need the enterprise database writes setting on (Admin Preferences > Enterprise databases) and this database marked as a test database. Nothing was written.".into());
    }
    let fingerprint = database_fingerprint(provider)?;
    if !setting.allows(&fingerprint) {
        return Err(format!(
            "This enterprise database is not marked as a test database (its fingerprint is {fingerprint}). EPPM direct writes through enterprise-db are allowed only on marked test databases. Nothing was written."
));
    }
    let _ = plan;
    Ok(CoreGate { allowed: true, database: fingerprint })
}

/// Reviewed write with the D2 core-table setting: Preview.
pub fn write_preview_gated(
    provider: &dyn Provider, plan: &Plan, setting: &sam_domain::admin_preferences::CompatCoreWrites,
) -> Result<Evaluation, String> {
    refuse_direct_without_agreement(plan)?;
    let gate = core_gate(provider, plan, setting)?;
    let plan = complete_new_activities(provider, plan)?;
    compat_write::preview_gated(writer(provider)?, &plan, &CompatUserAuthority, &gate)
}

/// Reviewed write with the D2 core-table setting: Commit. The setting and the mark are read again for the Commit.
pub fn write_commit_gated(
    provider: &dyn Provider, plan: &Plan, reviewed_sha256: &str, setting: &sam_domain::admin_preferences::CompatCoreWrites,
) -> Result<Evaluation, String> {
    refuse_direct_without_agreement(plan)?;
    let gate = core_gate(provider, plan, setting)?;
    let plan = complete_new_activities(provider, plan)?;
    compat_write::commit_gated(writer(provider)?, &plan, &CompatUserAuthority, reviewed_sha256, &gate)
}

/// A plan for one project-level change (r11 dbproj), built from the database it will be reviewed against. `request`:
/// - `new-project SHORT_NAME PARENT_WBS_ID [NAME]` and `new-eps SHORT_NAME PARENT_WBS_ID|- [NAME]` (the parent is the root WBS
///   element of the EPS node it goes under)
/// - `baseline SOURCE_PROJ_ID BASE_TYPE_ID [NAME]`, `delete-project PROJ_ID [with-baselines]`
/// - `check-out PROJ_ID`, `release PROJ_ID`, `assign-baseline PROJ_ID BASELINE_PROJ_ID|-`
/// The result goes through `write_preview_gated` and `write_commit_gated` like any plan. A baseline copy that leaves child tables
/// out lists them in the error of a later review, not here; see `sam_storage::compat_write::projects::baseline_changes`.
pub fn project_plan(provider: &dyn Provider, actor: &str, stamp: &str, request: &[&str]) -> Result<Plan, String> {
    use sam_storage::compat_write::projects::{self, ProjectSpec};
    let number = |text: &str, what: &str| text.parse::<i64>().map_err(|_| format!("{what} takes a whole number"));
    let project_row = |id: &str| read_row(provider, "PROJECT", &[("proj_id".to_owned(), Some(id.to_owned()))].into_iter().collect());
    let changes = match request {
        [kind @ ("new-project" | "new-eps"), short, parent, rest @ ..] => {
            let spec = ProjectSpec {
                short_name: (*short).to_owned(),
                name: rest.first().map(|name| (*name).to_owned()),
                parent_wbs_id: (*parent != "-").then(|| (*parent).to_owned()),
..Default::default()
            };
            if *kind == "new-project" { projects::new_project_changes(&spec, 0) } else { projects::new_eps_node_changes(&spec, 0) }
        }
        ["baseline", source, base_type, rest @ ..] => {
            projects::baseline_changes(writer(provider)?, number(source, "The source project id")?, number(base_type, "The baseline type id")?, rest.first().copied(), stamp, actor)?.changes
        }
        ["delete-project", id, rest @ ..] => projects::delete_project_changes(writer(provider)?, number(id, "The project id")?, rest.first() == Some(&"with-baselines"))?,
        ["check-out", id] => {
            let users = read_row_by(provider, "USERS", "user_name", actor)?;
            vec![projects::check_out_change(project_row(id)?, &users, stamp)]
        }
        ["release", id] => vec![projects::release_change(project_row(id)?)],
        ["assign-baseline", id, baseline] => vec![projects::assign_baseline_change(project_row(id)?, (*baseline != "-").then_some(*baseline))],
        _ => return Err("project-plan: new-project SHORT PARENT_WBS [NAME] | new-eps SHORT PARENT_WBS|- [NAME] | baseline SOURCE TYPE [NAME] | delete-project ID [with-baselines] | check-out ID | release ID | assign-baseline ID BASELINE|-".into()),
    };
    Ok(Plan { actor: actor.to_owned(), stamp: stamp.to_owned(), changes })
}

/// The `user_id` of the user a plan names (a check-out names its holder).
fn read_row_by(provider: &dyn Provider, table: &str, column: &str, value: &str) -> Result<String, String> {
    let row = read_row(provider, table, &[(column.to_owned(), Some(value.to_owned()))].into_iter().collect())?;
    row.get("user_id").cloned().flatten().ok_or_else(|| format!("{table}: {value} has no user_id"))
}

/// The TASK columns the standard behaviour gives a new activity that need work-time arithmetic, which the storage writer cannot do: its Original
/// The 25.12 release Edit > Add, case rsa-addact2: target = restart and target end = reend, early and late dates empty).
const NEW_ACTIVITY_COLUMNS: [&str; 6] = ["target_drtn_hr_cnt", "remain_drtn_hr_cnt", "target_start_date", "target_end_date", "restart_date", "reend_date"];

/// A new activity in a write plan gets the duration and dates the standard behaviour gives one, filled in the plan before the
/// writer evaluates it, so the reviewed Preview shows them, Commit recomputes the same values from the same database, and an
/// assignment added in the same plan takes its units over that duration. Columns the plan gives are kept.
/// - Duration: Admin Preferences > General, Default Duration for new activities (PREFER.def_target_drtn_hr_cnt); a milestone
///   (TT_Mile, TT_FinMile, the plan's type or the project's default type) has none. Remaining Duration = Original.
/// - Dates, from the project's data date (PROJECT.last_recalc_date, else its planned start) on the activity's calendar (the
///   cases rsh-* / rsi-*): a task starts at the data date as it is, even outside working time, and finishes at the calendar
///   finish of its duration counted from there; a start milestone sits at the next working start; a finish milestone at the end
///   of that working day; a WBS summary starts at the next working time. Planned and remaining dates are those dates; early
///   and late dates stay empty for the standard next schedule.
/// NOTES Round 4-8 (f)): 40 h (the wizard's 5 d, as PREFER holds 40), start = restart = the data date 2027-04-28 08:00, end =
/// reend 2027-05-04 17:00 on the project calendar, no early or late dates; a data date of 00:00 or 19:00 and both milestone kinds
/// the project's next free one (below). A plan without a new activity is returned unchanged; a project, calendar or
/// preference row that cannot be read leaves those columns to the writer's own rules (it refuses a required one by name).
pub fn complete_new_activities(provider: &dyn Provider, plan: &Plan) -> Result<Plan, String> {
    use sam_storage::compat_write::Row;
    let is_new_task = |change: &Change| change.table == "TASK" && change.operation == Operation::Insert;
    if !plan.changes.iter().any(is_new_task) {
        return Ok(plan.clone());
    }
    let writer = writer(provider)?;
    let text = |row: &Row, name: &str| row.get(name).cloned().flatten().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let given = |change: &Change, name: &str| text(&change.values, name);
    let real = |value: Option<String>| value.filter(|v| !v.starts_with("@new:"));
    let visible = sam_storage::eppm_pmdb::probe(writer, &["TASK"])?.remove("TASK").unwrap_or_default();
    let has = |name: &str| visible.iter().any(|column| column.name == name);
    let key = |name: &str, value: Option<String>| -> Row { [(name.to_owned(), value)].into_iter().collect() };
    let projects: Vec<String> = {
        let mut ids: Vec<String> = plan.changes.iter().filter(|c| is_new_task(c)).filter_map(|c| real(given(c, "proj_id"))).collect();
        ids.sort();
        ids.dedup();
        ids
    };
    // The projects whose new activities have no Activity ID: their stored activities' IDs are read too.
    let needs_code = |change: &Change| has("task_code") && given(change, "task_code").is_none();
    let code_projects: Vec<String> =
        projects.iter().filter(|id| plan.changes.iter().any(|c| is_new_task(c) && needs_code(c) && real(given(c, "proj_id")).as_ref() == Some(*id))).cloned().collect();
    let mut reads: Vec<(&str, Row)> = vec![("PREFER", key("delete_date", None))];
    reads.extend(projects.iter().map(|id| ("PROJECT", key("proj_id", Some(id.clone())))));
    reads.extend(code_projects.iter().map(|id| ("TASK", key("proj_id", Some(id.clone())))));
    let mut tables = sam_storage::eppm_pmdb::select(writer, &reads)?.into_iter();
    let prefer = tables.next().unwrap_or_default().into_iter().next();
    let project_rows: BTreeMap<String, Row> =
        projects.iter().cloned().zip(tables.by_ref().take(projects.len()).map(|rows| rows.into_iter().next().unwrap_or_default())).collect();
    // Every Activity ID a project holds (deleted rows too, so an ID is never reused) and the ones this plan gives.
    let mut used_codes: BTreeMap<String, Vec<String>> = code_projects
.iter()
.cloned()
.zip(tables.map(|rows| rows.iter().filter_map(|row| text(row, "task_code")).collect::<Vec<_>>()))
.collect();
    for change in plan.changes.iter().filter(|c| is_new_task(c)) {
        if let (Some(project), Some(code)) = (real(given(change, "proj_id")), given(change, "task_code"))
            && let Some(codes) = used_codes.get_mut(&project)
        {
            codes.push(code);
        }
    }
    let calendar_of = |change: &Change| real(given(change, "clndr_id")).or_else(|| real(given(change, "proj_id")).and_then(|p| project_rows.get(&p).and_then(|row| text(row, "clndr_id"))));
    let calendar_ids: Vec<String> = {
        let mut ids: Vec<String> = plan.changes.iter().filter(|c| is_new_task(c)).filter_map(calendar_of).collect();
        ids.sort();
        ids.dedup();
        ids
    };
    let calendar_reads: Vec<(&str, Row)> = calendar_ids.iter().map(|id| ("CALENDAR", key("clndr_id", Some(id.clone())))).collect();
    let calendars: BTreeMap<String, Row> = if calendar_reads.is_empty() {
        BTreeMap::new()
    } else {
        calendar_ids
.iter()
.cloned()
.zip(sam_storage::eppm_pmdb::select(writer, &calendar_reads)?.into_iter().map(|rows| rows.into_iter().next().unwrap_or_default()))
.collect()
    };
    let default_hours = prefer.as_ref().and_then(|row| text(row, "def_target_drtn_hr_cnt"));
    let mut out = plan.clone();
    for change in out.changes.iter_mut().filter(|c| is_new_task(c)) {
        // No Activity ID: the project's next free one in its Activity ID sequence (Project Details > Defaults: prefix, suffix,
        // increment; the standard defaults A / 1000 / 10), as SAM numbers a new activity (`next_free_activity_id`). The 25.12 release Edit >
        // Add gave A1100, the next free ID (probe case rsa-addact2).
        if needs_code(change)
            && let Some(project_id) = real(given(change, "proj_id"))
            && let (Some(project), Some(codes)) = (project_rows.get(&project_id).filter(|row| !row.is_empty()), used_codes.get_mut(&project_id))
        {
            let numbering = sam_domain::workspace::ActivityNumbering {
                prefix: text(project, "task_code_prefix").unwrap_or_else(|| "A".into()),
                base: text(project, "task_code_base").unwrap_or_else(|| "1000".into()),
                step: text(project, "task_code_step").unwrap_or_else(|| "10".into()),
            };
            let code = crate::next_free_activity_id(&numbering, codes.iter().map(String::as_str))?;
            codes.push(code.clone());
            change.values.insert("task_code".into(), Some(code));
        }
        let missing: Vec<&str> = NEW_ACTIVITY_COLUMNS.iter().copied().filter(|name| has(name) && given(change, name).is_none()).collect();
        if missing.is_empty() {
            continue;
        }
        let project = real(given(change, "proj_id")).and_then(|p| project_rows.get(&p).cloned()).filter(|row| !row.is_empty());
        let task_type = given(change, "task_type").or_else(|| project.as_ref().and_then(|row| text(row, "def_task_type")));
        let milestone = matches!(task_type.as_deref(), Some("TT_Mile" | "TT_FinMile"));
        let hours = given(change, "target_drtn_hr_cnt").or_else(|| if milestone { Some("0".into()) } else { default_hours.clone() });
        let Some(hours) = hours else { continue };
        let minutes = match hours.parse::<f64>() {
            Ok(h) if h.is_finite() && h >= 0.0 => (h * 60.0).round() as i64,
            _ => return Err(format!("TASK.target_drtn_hr_cnt {hours:?} is not a duration in hours. Nothing was written.")),
        };
        let remaining = given(change, "remain_drtn_hr_cnt").unwrap_or_else(|| hours.clone());
        let mut values: Vec<(&str, String)> = vec![("target_drtn_hr_cnt", hours.clone()), ("remain_drtn_hr_cnt", remaining)];
        let from = project.as_ref().and_then(|row| text(row, "last_recalc_date").or_else(|| text(row, "plan_start_date")));
        let calendar = calendar_of(change).and_then(|id| calendars.get(&id).filter(|row| !row.is_empty()).map(|row| (id, row.clone())));
        if let (Some(from), Some((id, row))) = (from, calendar) {
            let data = text(&row, "clndr_data").map(|value| calendar_text(&value)).transpose()?.unwrap_or_default();
            let calendar = sam_exchange::project_import::compat_calendar_row(
                &id,
                &data,
                ["day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt"].map(|name| row.get(name).and_then(Option::as_deref)),
)?;
            let from: String = from.chars().take(16).collect();
            let kind = sam_engine::compat::NewActivityKind::of(task_type.as_deref().unwrap_or("TT_Task"));
            let (start, finish) = sam_engine::compat::new_activity_dates(&calendar, &from, minutes, kind)?;
            for name in ["target_start_date", "restart_date"] {
                values.push((name, start.clone()));
            }
            for name in ["target_end_date", "reend_date"] {
                values.push((name, finish.clone()));
            }
        }
        for (name, value) in values {
            if missing.contains(&name) {
                change.values.insert(name.to_owned(), Some(value));
            }
        }
    }
    Ok(out)
}

/// CALENDAR.clndr_data as text: the writer reads a binary column it does not write as hexadecimal bytes (SQL Server and the database
/// hold the calendar in a BLOB); the standard calendar text always holds brackets, so text that is not all hexadecimal is used as read.
fn calendar_text(value: &str) -> Result<String, String> {
    let hex = value.len() % 2 == 0 && value.bytes().all(|b| b.is_ascii_hexdigit());
    if !hex {
        return Ok(value.to_owned());
    }
    let bytes: Vec<u8> = (0..value.len()).step_by(2).map(|i| u8::from_str_radix(&value[i..i + 2], 16)).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    sam_storage::compat_write::memo_text("CALENDAR", "clndr_data", &bytes)
}

/// The same reviewed write for the EPPM direct-write tables (P4 status review and comments, D7 views): the `EppmDirectAuthority`
/// admits them. The caller states the company's agreement (the CLI flag --company-agreed-direct-writes).
pub fn write_preview_direct(
    provider: &dyn Provider, plan: &Plan, setting: &sam_domain::admin_preferences::CompatCoreWrites,
) -> Result<Evaluation, String> {
    let gate = direct_gate(provider, plan, setting)?;
    let plan = complete_new_activities(provider, plan)?;
    compat_write::preview_gated(writer(provider)?, &plan, &crate::eppm::views::EppmDirectAuthority, &gate)
}

pub fn write_commit_direct(
    provider: &dyn Provider, plan: &Plan, reviewed_sha256: &str, setting: &sam_domain::admin_preferences::CompatCoreWrites,
) -> Result<Evaluation, String> {
    let gate = direct_gate(provider, plan, setting)?;
    let plan = complete_new_activities(provider, plan)?;
    compat_write::commit_gated(writer(provider)?, &plan, &crate::eppm::views::EppmDirectAuthority, reviewed_sha256, &gate)
}

fn writer(provider: &dyn Provider) -> Result<&dyn Writer, String> {
    provider.writer().ok_or_else(|| "Writing to this kind of enterprise database is not built yet".to_owned())
}
