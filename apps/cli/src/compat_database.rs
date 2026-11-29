//! CLI for the read-only database readers.

use sam_commands::compat_database::{self, Authentication, Plan, Provider, SqlServer, Sqlite};
use sam_storage::{Workspace, connection_settings::Settings};
use std::path::Path;

pub const HELP: &str = "  enterprise-db write-preview sqlite FILE PLAN.json | write-preview sql-server ... PLAN.json
  enterprise-db write-commit sqlite FILE PLAN.json REVIEWED_SHA256 | write-commit sql-server ... PLAN.json REVIEWED_SHA256
  enterprise-db project-plan sqlite FILE ACTOR STAMP new-project|new-eps|baseline|delete-project|check-out|release|assign-baseline ... OUT.json
  (builds the plan for a project, EPS node, baseline or check-out; review it with write-preview, the same gate as every core write)
  enterprise-db row sqlite FILE TABLE KEY.json | row sql-server ... TABLE KEY.json
Writes list every row first and commit only the reviewed Preview. `row` prints one row as Commit compares it: use it as
the base of an update or delete. Besides business tables, a plan may change enterprise security and settings rows (PREFER,
USERCOL, SETTINGS, USERSET, USERS, PROFILE, PROFPRIV, USEROBS, RSRCSEC; listed columns only) when the plan's enterprise user
holds the Admin Superuser profile, or its own settings rows. Stored passwords are never read or written.
  enterprise-db fingerprint sqlite FILE | fingerprint sql-server ...
  enterprise-db mark-test sqlite FILE WORKSPACE_OUT NAME | mark-test sql-server ... WORKSPACE_OUT NAME
  (writes a NEW workspace file that turns core writes on and marks this one database as a test database; scripted proofs only)
... write-preview|write-commit ... --core-writes-from WORKSPACE
Core tables (TASK, TASKPRED, TASKRSRC, PROJWBS: activities, relationships, assignments, WBS) are written only with
--core-writes-from naming a workspace whose Admin Preferences turn enterprise core writes on and list this database's test
fingerprint (from `fingerprint`); otherwise a plan touching them is refused and nothing is written. Every core rule
is unverified until a capture of on a disposable database: mark only a disposable test database.
  enterprise-db inspect|list sqlite FILE [--read-timeout SECONDS]\n  enterprise-db open sqlite FILE PROJECT_SOURCE_ID [--read-timeout SECONDS]\n  enterprise-db inspect|list sql-server HOST[:PORT] DATABASE windows|sql-login [USER] [--read-timeout SECONDS | --connection-settings-from WORKSPACE] [--trust-certificate-sha256 SHA256_HEX]\n  enterprise-db open sql-server HOST[:PORT] DATABASE windows|sql-login [USER] PROJECT_SOURCE_ID [--read-timeout SECONDS | --connection-settings-from WORKSPACE]\n  enterprise-db inspect|list database EASY_CONNECT USER [--read-timeout SECONDS | --connection-settings-from WORKSPACE]\n  enterprise-db open database EASY_CONNECT USER PROJECT_SOURCE_ID [--read-timeout SECONDS | --connection-settings-from WORKSPACE]\nSQL login and the database prompt for a password at the Windows console. Use the instance's TCP port.\nEASY_CONNECT is [tcps://]HOST[:PORT][/SERVICE_NAME]; the database needs the database Instant Client 19c or later at run time.\nRead-only enterprise database Preview.\n  enterprise-db security sqlite FILE USER_NAME | security sql-server ... USER_NAME | security database ... USER_NAME\n  enterprise-db settings sqlite FILE | settings sql-server ... | settings database ...\nRead-only enterprise users, security and settings diagnostics (the desktop's Security and Settings Diagnostics). Stored passwords are never read.";

pub fn run(args: &[&str]) -> Result<u8, String> {
    // EPPM direct writes (the P4 comment and status rows, the D7 views): the company's agreement is stated on the command line
    //.
    let (args, direct) = match args {
        [head @ .., "--company-agreed-direct-writes"] => (head, true),
        _ => (args, false),
    };
    // One run's certificate pin for a SQL Server whose certificate no trusted authority signed (off unless given).
    let (args, pin) = match args {
        [head @ .., "--trust-certificate-sha256", hex] => (head, Some(*hex)),
        _ => (args, None),
    };
    let (args, core) = match args {
        [head @ .., "--core-writes-from", workspace] => (
            head,
            Workspace::open_read_only(Path::new(workspace))?.admin_preferences()?.settings.compat_core_writes,
),
        _ => (args, Default::default()),
    };
    let (args, settings) = match args {
        [head @ .., "--read-timeout", value] => (head, Settings::parse_read_timeout(value)?),
        [head @ .., "--connection-settings-from", workspace]
            if matches!(head.get(1), Some(&"sql-server")) =>
        {
            (
                head,
                Workspace::open_read_only(Path::new(workspace))?.connection_settings()?,
)
        }
        _ => (args, Settings::default()),
    };
    let settings = match pin {
        Some(hex) => {
            eprintln!("Warning: {}", sam_storage::connection_settings::CERTIFICATE_PIN_WARNING);
            settings.with_certificate_pin(hex)?
        }
        None => {
            if let Some(saved) = settings.trusted_certificate {
                eprintln!("Warning: SAM trusts only the SQL Server certificate {}. {}", saved.hex(), sam_storage::connection_settings::CERTIFICATE_PIN_WARNING);
            }
            settings
        }
    };
    let [action, kind, rest @ ..] = args else {
        return Err(HELP.into());
    };
    match (*kind, rest) {
        ("sqlite", [file, rest @ ..]) => {
            let provider = Sqlite {
                path: Path::new(file),
                settings,
            };
            dispatch(operation(action, rest)?, &provider, &core, direct)
        }
        ("sql-server", [server, database, "windows", rest @ ..]) => {
            let provider = SqlServer {
                server,
                database,
                authentication: Authentication::Windows,
                settings,
            };
            dispatch(operation(action, rest)?, &provider, &core, direct)
        }
        ("sql-server", [server, database, "sql-login", username, rest @ ..]) => {
            let operation = operation(action, rest)?;
            let password = super::lan_passwords::read_password("SQL Server password")?;
            let provider = SqlServer {
                server,
                database,
                authentication: Authentication::SqlLogin {
                    username,
                    password: &password,
                },
                settings,
            };
            dispatch(operation, &provider, &core, direct)
        }
        _ => Err(HELP.into()),
    }
}

enum Operation {
    Inspect,
    List,
    Open(i64),
    Security(String),
    Settings,
    WritePreview(Plan),
    ProjectPlan(String, String, Vec<String>, String),
    WriteCommit(Plan, String),
    Row(String, compat_database::WriteRow),
    Fingerprint,
    MarkTest(String, String),
}

fn operation(action: &str, args: &[&str]) -> Result<Operation, String> {
    match (action, args) {
        ("row", [table, key]) => {
            let text = std::fs::read_to_string(key).map_err(|error| format!("Could not read the row key: {error}"))?;
            let key = serde_json::from_str(&text).map_err(|error| format!("The row key is not valid: {error}"))?;
            Ok(Operation::Row((*table).to_owned(), key))
        }
        ("inspect", []) => Ok(Operation::Inspect),
        ("list", []) => Ok(Operation::List),
        ("security", [user]) => Ok(Operation::Security((*user).to_owned())),
        ("settings", []) => Ok(Operation::Settings),
        ("fingerprint", []) => Ok(Operation::Fingerprint),
        ("mark-test", [out, name]) => Ok(Operation::MarkTest((*out).to_owned(), (*name).to_owned())),
        ("write-preview", [plan]) => read_plan(plan).map(Operation::WritePreview),
        // r11 dbproj: ["project-plan", ACTOR, STAMP, KIND, ARGS..., OUT.json] writes the plan for review (see compat_database::project_plan).
        ("project-plan", [actor, stamp, request @ .., out]) if !request.is_empty() => {
            Ok(Operation::ProjectPlan((*actor).to_owned(), (*stamp).to_owned(), request.iter().map(|part| (*part).to_owned()).collect(), (*out).to_owned()))
        }
        ("write-commit", [plan, reviewed]) => Ok(Operation::WriteCommit(read_plan(plan)?, (*reviewed).to_owned())),
        ("open", [id]) => id
.parse()
.map(Operation::Open)
.map_err(|_| "Use the integer source_id from enterprise-db list".into()),
        _ => Err(HELP.into()),
    }
}

fn read_plan(path: &str) -> Result<Plan, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("Could not read the write plan: {error}"))?;
    serde_json::from_str(&text).map_err(|error| format!("The write plan is not valid: {error}"))
}

fn dispatch(
    operation: Operation, provider: &dyn Provider, core: &sam_domain::admin_preferences::CompatCoreWrites, direct: bool,
) -> Result<u8, String> {
    match operation {
        Operation::Inspect => super::print_json(&compat_database::inspect_with_release(provider)?)?,
        Operation::List => {
            let mut value = serde_json::to_value(compat_database::list(provider)?).map_err(|error| error.to_string())?;
            // Read-only extra for the SQL Server proof: the first 20 TASK rows of each of the first 3 projects and
            // every live USERS row, so a plan can name real ids. A failure here never fails the list.
            let ids: Vec<i64> = value["projects"].as_array().map_or_else(Vec::new, |projects| {
                projects.iter().filter_map(|project| project["source_id"].as_i64()).take(3).collect()
            });
            if let Some(writer) = provider.writer() {
                let mut reads: Vec<(&str, sam_storage::compat_write::Row)> = ids
.iter()
.map(|id| ("TASK", [("proj_id".to_owned(), Some(id.to_string()))].into_iter().collect()))
.collect();
                reads.push(("USERS", [("delete_date".to_owned(), None)].into_iter().collect()));
                // The notebook topics (MEMOTYPE), for a TASKMEMO write plan.
                reads.push(("MEMOTYPE", [("delete_date".to_owned(), None)].into_iter().collect()));
                // The first project's root WBS row in full (its obs_id and the other NOT NULL values a new WBS row needs).
                let root: Option<String> = value["projects"][0]["root_wbs_id"].as_str().map(str::to_owned);
                if let Some(root) = &root {
                    reads.push(("PROJWBS", [("wbs_id".to_owned(), Some(root.clone()))].into_iter().collect()));
                }
                match sam_storage::eppm_pmdb::select(writer, &reads) {
                    Ok(mut tables) => {
                        if root.is_some() {
                            let rows = tables.pop().unwrap_or_default();
                            value["root_wbs_row"] = serde_json::json!(rows);
                        }
                        let memo_types = tables.pop().unwrap_or_default();
                        let users = tables.pop().unwrap_or_default();
                        let pick = |row: &sam_storage::compat_write::Row, names: &[&str]| -> serde_json::Value {
                            names.iter().map(|name| ((*name).to_owned(), serde_json::json!(row.get(*name).cloned().flatten()))).collect::<serde_json::Map<_, _>>().into()
                        };
                        value["tasks"] = ids
.iter()
.zip(tables)
.map(|(id, rows)| (id.to_string(), rows.iter().take(20).map(|row| pick(row, &["task_id", "task_code", "wbs_id"])).collect::<Vec<_>>().into()))
.collect::<serde_json::Map<String, serde_json::Value>>()
.into();
                        value["memo_types"] = memo_types.iter().map(|row| pick(row, &["memo_type_id", "memo_type"])).collect::<Vec<_>>().into();
                        value["users"] = users.iter().map(|row| pick(row, &["user_id", "user_name"])).collect::<Vec<_>>().into();
                    }
                    Err(error) => value["extra_error"] = error.into(),
                }
                // Read-only extra for the resource write proof: the newest live resources, prices and roles and
                // the newest assignments of the first project in full, and the global calendars marked Default, so a plan names
                // real ids and a committed resource and assignment are read back in a new session. Its own read: a table this
                // database lacks fails only this part.
                let mut reads: Vec<(&str, sam_storage::compat_write::Row)> = vec![
                    ("RSRC", [("delete_date".to_owned(), None)].into_iter().collect()),
                    ("RSRCRATE", [("delete_date".to_owned(), None)].into_iter().collect()),
                    ("ROLES", [("delete_date".to_owned(), None)].into_iter().collect()),
                    ("CALENDAR", [("default_flag".to_owned(), Some("Y".to_owned()))].into_iter().collect()),
                ];
                if let Some(first) = ids.first() {
                    reads.push(("TASKRSRC", [("proj_id".to_owned(), Some(first.to_string()))].into_iter().collect()));
                    // The new-activity proof: the first project's activities in full (the newest read back), its PROJECT row
                    // (data date, calendar, default type) and the Admin Preferences row (default duration for new activities).
                    reads.push(("TASK", [("proj_id".to_owned(), Some(first.to_string()))].into_iter().collect()));
                    reads.push(("PROJECT", [("proj_id".to_owned(), Some(first.to_string()))].into_iter().collect()));
                    reads.push(("PREFER", [("delete_date".to_owned(), None)].into_iter().collect()));
                }
                match sam_storage::eppm_pmdb::select(writer, &reads) {
                    Ok(tables) => {
                        let newest = |rows: &[sam_storage::compat_write::Row], id: &str, count: usize| -> serde_json::Value {
                            let mut rows: Vec<&sam_storage::compat_write::Row> =
                                rows.iter().filter(|row| row.get("delete_date").cloned().flatten().is_none_or(|d| d.is_empty())).collect();
                            rows.sort_by_key(|row| std::cmp::Reverse(row.get(id).cloned().flatten().and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(i64::MIN)));
                            serde_json::json!(rows.into_iter().take(count).collect::<Vec<_>>())
                        };
                        let mut tables = tables.into_iter();
                        let mut next = || tables.next().unwrap_or_default();
                        value["resources_newest"] = newest(&next(), "rsrc_id", 20);
                        value["resource_rates_newest"] = newest(&next(), "rsrc_rate_id", 10);
                        value["roles_newest"] = newest(&next(), "role_id", 10);
                        value["default_calendars"] = newest(&next(), "clndr_id", 10);
                        if ids.first().is_some() {
                            value["assignments_newest"] = newest(&next(), "taskrsrc_id", 10);
                            value["tasks_newest"] = newest(&next(), "task_id", 5);
                            let pick = |rows: Vec<sam_storage::compat_write::Row>, names: &[&str]| -> serde_json::Value {
                                rows.first()
.map(|row| names.iter().map(|name| ((*name).to_owned(), serde_json::json!(row.get(*name).cloned().flatten()))).collect::<serde_json::Map<_, _>>().into())
.unwrap_or(serde_json::Value::Null)
                            };
                            value["first_project"] = pick(next(), &["proj_id", "last_recalc_date", "plan_start_date", "clndr_id", "def_task_type", "def_duration_type", "task_code_prefix", "task_code_base", "task_code_step"]);
                            value["prefer_defaults"] = pick(next(), &["def_target_drtn_hr_cnt", "day_hr_cnt"]);
                        }
                    }
                    Err(error) => value["resource_extra_error"] = error.into(),
                }
            }
            super::print_json(&value)?
        }
        Operation::Open(id) => super::print_json(&compat_database::open(provider, id)?)?,
        Operation::Security(user) => super::print_json(&compat_database::security_diagnostics(provider, &user)?)?,
        Operation::Settings => super::print_json(&compat_database::settings_diagnostics(provider)?)?,
        // --company-agreed-direct-writes selects the EPPM-direct authority (and the test-database mark it needs); without it a
        // plan that names a direct-write table is refused by write_*_gated with a message that names the flag.
        Operation::WritePreview(plan) => {
            let evaluation = if direct { compat_database::write_preview_direct(provider, &plan, core)? } else { compat_database::write_preview_gated(provider, &plan, core)? };
            super::print_json(&evaluation)?
        }
        Operation::WriteCommit(plan, reviewed) => {
            let evaluation = if direct { compat_database::write_commit_direct(provider, &plan, &reviewed, core)? } else { compat_database::write_commit_gated(provider, &plan, &reviewed, core)? };
            super::print_json(&evaluation)?;
        }
        Operation::ProjectPlan(actor, stamp, request, out) => {
            let parts: Vec<&str> = request.iter().map(String::as_str).collect();
            let plan = compat_database::project_plan(provider, &actor, &stamp, &parts)?;
            let text = serde_json::to_string_pretty(&plan).map_err(|error| error.to_string())?;
            std::fs::write(&out, text).map_err(|error| format!("Could not write the plan: {error}"))?;
            println!("{} change(s) written to {out}; review it with write-preview", plan.changes.len());
        }
        Operation::Fingerprint => println!("{}", compat_database::database_fingerprint(provider)?),
        Operation::MarkTest(out, name) => println!("{}", compat_database::write_test_workspace(provider, Path::new(&out), &name)?),
        Operation::Row(table, key) => super::print_json(&compat_database::read_row(provider, &table, &key)?)?,
    }
    Ok(0)
}
