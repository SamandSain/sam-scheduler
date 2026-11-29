//! CLI for the EPPM connectors.
//!
//! Remote work (REST and SOAP) goes through a named alias from an alias book (JSON, no
//! secrets); passwords and OAuth tokens are asked for at the console for each run and never
//! stored. Every durable change is a reviewed Preview, then a Commit of exactly that Preview.

use sam_commands::eppm::{
    self, JobPlan, ObjectRow, Plan, ProviderKind, ReadRequest, Remote,
    alias::{Alias, AliasBook, AuthMode},
    pmdb::{self, PmdbRemote},
    status_review,
    views::{self, DirectWrites},
    web_fields,
    workflows::{self, DelegateChange, TimesheetDecision},
    rest::RestSession,
    review, rest_catalog,
};
use sam_commands::compat_database::{Authentication, Provider, SqlServer, Sqlite};
use sam_storage::connection_settings::Settings;
use sam_lan_client::eppm::{DEFAULT_TIMEOUT, HttpsTransport};
use std::path::Path;

pub const HELP: &str = "  eppm rest-matrix [SERVICE]
The enterprise REST operation matrix (125 services, 777 endpoints of release 26: class, durable, workflow family, SAM
support, release gate) and the Web Services registry (124 services: WSDL, namespace, key, operations).
  eppm aliases BOOK.json list | add ALIAS.json | remove NAME
Named EPPM connections (database, REST or SOAP; address, database, login, sign-in mode). The book holds no secrets.
  eppm read BOOK.json ALIAS READ.json
  eppm preview BOOK.json ALIAS PLAN.json | eppm commit BOOK.json ALIAS PLAN.json REVIEWED_SHA256
  eppm job-preview BOOK.json ALIAS JOB.json | eppm job-commit BOOK.json ALIAS JOB.json REVIEWED_SHA256
  eppm compare BOOK.json ALIAS_A ALIAS_B OBJECT OBJECT_ID
Reads and reviewed changes through a REST or SOAP alias. Commit re-reads everything and writes nothing unless it still
matches the reviewed Preview, then reads every object back; a lost answer is reported as indeterminate. Passwords and
OAuth tokens are asked for at the console. Release 26 catalogue; behavior on the company's release is unverified.
  eppm db inspect DATABASE | access DATABASE USER | read DATABASE READ.json
DATABASE is sqlite FILE | sql-server HOST[:PORT] DATABASE windows|sql-login LOGIN | alias BOOK.json
NAME. inspect fingerprints the EPPM release from the schema and classifies all 347 PMDB 26.4 tables; access lists one
user's OBS grants, derived and published project access; read reads mapped objects (a filter on a mapped field is
required). Database reads are read only; business-object changes go through a REST or SOAP alias.
  eppm db views DATABASE USER | views-preview DATABASE PLAN.json --company-agreed-direct-writes
  eppm db views-commit DATABASE PLAN.json REVIEWED_SHA256 --company-agreed-direct-writes
D7: the dashboards, workspaces and views the EPPM user may use (owned, shared, member), with opaque layouts kept as
read. PLAN.json holds actor, stamp (YYYY-MM-DD HH:MM:SS) and changes, each tagged by change (share_dashboard, ...). EPPM
publishes no service for these tables, so changes are direct database writes: they need the flag confirming the
company agreed, an owner or Admin Superuser, and the reviewed Preview.
  eppm db web-fields DATABASE SCOPE.json
DD-08: the EPPM web and Team Member field values (catalogue dd08.*) for one scope: {\"scope\": \"timesheets\", \"period\": ID},
{\"scope\": \"project\", \"project\": ID} or {\"scope\": \"user\", \"name\": LOGIN}. Fields with no identified column are listed as
pending with the reason; the Unifier authentication code is never read.
  eppm db status-updates DATABASE PROJECT_IDS
  eppm db status-preview DATABASE DECISION.json PLAN_OUT.json --company-agreed-direct-writes [--core-writes-from WORKSPACE]
  eppm db status-commit DATABASE PLAN.json REVIEWED_SHA256 --company-agreed-direct-writes [--core-writes-from WORKSPACE]
P4/UI-08: Team Member status updates of the projects (comma-separated proj_id) with their state, changed fields,
reviewers and discussion. DECISION.json holds reviewer, stamp, projects, updates ([transaction_id, task_id] pairs) and
decision (approve, reject with an optional reason, hold, remove_hold, or override with values by field label). The
Preview writes the reviewed plan to PLAN_OUT.json; Commit applies exactly that plan or nothing. Release 25.12 workflow.
An approve also writes the activity (TASK), an enterprise core table: it needs --core-writes-from naming a workspace whose Admin
Preferences turn enterprise core writes on and mark this database as a test database (as enterprise-db writes do); otherwise refused.
  eppm workflows
P4: the EPPM web workflows and how SAM serves each (built, gated or not built).
  eppm timesheet-preview BOOK.json ALIAS PERIOD_OBJECT_ID RESOURCE_OBJECT_ID DECISION.json PLAN_OUT.json
Reads the timesheet through a REST or SOAP alias and previews the decision (approve to Approved, Resource Manager
Approved or Project Manager Approved; reject; or add_note with text); commit PLAN_OUT.json with eppm commit.
  eppm db delegates DATABASE APPROVER_LOGIN | delegate-preview DATABASE PLAN.json --company-agreed-direct-writes
  eppm db delegate-commit DATABASE PLAN.json REVIEWED_SHA256 --company-agreed-direct-writes
Timesheet approval delegates (TSDELEGATE): assign (inactive), activate, deactivate or remove, by the approver only.";

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["rest-matrix"] => super::print_json(&rest_catalog::summary())?,
        ["rest-matrix", service] => {
            let rows: Vec<_> = rest_catalog::matrix().into_iter().filter(|endpoint| endpoint.service.eq_ignore_ascii_case(service)).collect();
            if rows.is_empty() {
                return Err(format!("{service} is not an enterprise REST service"));
            }
            super::print_json(&rows)?;
        }
        ["aliases", book, "list"] => super::print_json(&AliasBook::load(Path::new(book))?)?,
        ["aliases", book, "add", alias] => {
            let alias: Alias = serde_json::from_str(&read(alias)?).map_err(|error| format!("The alias is not valid: {error}"))?;
            let path = Path::new(book);
            let mut aliases = AliasBook::load(path)?;
            aliases.put(alias)?;
            aliases.save(path)?;
        }
        ["aliases", book, "remove", name] => {
            let path = Path::new(book);
            let mut aliases = AliasBook::load(path)?;
            if !aliases.remove(name) {
                return Err(format!("No alias is named {name}"));
            }
            aliases.save(path)?;
        }
        ["read", book, alias, request] => {
            let request: ReadRequest = parse(request)?;
            let mut remote = open(book, alias)?;
            super::print_json(&remote.read(&request)?)?;
        }
        ["preview", book, alias, plan] => {
            let plan: Plan = parse(plan)?;
            let mut remote = open(book, alias)?;
            super::print_json(&review::preview(remote.as_mut(), &plan)?)?;
        }
        ["commit", book, alias, plan, reviewed] => {
            let plan: Plan = parse(plan)?;
            let mut remote = open(book, alias)?;
            let receipt = review::commit(remote.as_mut(), &plan, reviewed)?;
            super::print_json(&receipt)?;
            if receipt.outcome != review::Outcome::Applied {
                return Ok(3);
            }
        }
        ["job-preview", book, alias, job] => {
            let job: JobPlan = parse(job)?;
            let mut remote = open(book, alias)?;
            super::print_json(&review::preview_job(remote.as_mut(), &job)?)?;
        }
        ["job-commit", book, alias, job, reviewed] => {
            let job: JobPlan = parse(job)?;
            let mut remote = open(book, alias)?;
            let commit = review::commit_job(remote.as_mut(), &job, reviewed)?;
            super::print_json(&commit)?;
            if commit.receipt.is_none() {
                return Ok(3);
            }
        }
        ["compare", book, left, right, object, id] => {
            let mapped = eppm::objects::object(object).ok_or_else(|| format!("SAM does not map the EPPM object {object}"))?;
            let id: i64 = id.parse().map_err(|_| "Use the object's whole-number ObjectId")?;
            let request = ReadRequest {
                object: mapped.name.into(),
                fields: mapped.api_fields(),
                filter: Some(eppm::Filter::In { field: "ObjectId".into(), values: vec![id] }),
                order_by: None,
            };
            let a = read_through(book, left, &request)?;
            let b = read_through(book, right, &request)?;
            let (Some(a), Some(b)) = (a.first(), b.first()) else {
                return Err(format!("{object} {id} is not visible through both aliases"));
            };
            super::print_json(&eppm::objects::compare(a, b, &request.fields))?;
        }
        ["db", action, rest @ ..] => return database(action, rest),
        ["workflows"] => super::print_json(&workflows::WORKFLOWS)?,
        ["timesheet-preview", book, alias, period, resource, decision, plan_out] => {
            let decision: TimesheetDecision = parse(decision)?;
            let (period, resource): (i64, i64) = (
                period.parse().map_err(|_| "Use the timesheet period ObjectId")?,
                resource.parse().map_err(|_| "Use the resource ObjectId")?,
);
            let mut remote = open(book, alias)?;
            let rows = remote.read(&ReadRequest {
                object: "Timesheet".into(),
                fields: ["TimesheetPeriodObjectId", "ResourceObjectId", "Status", "LastUpdateDate", "Notes"].map(str::to_owned).to_vec(),
                filter: Some(eppm::Filter::And {
                    all: vec![
                        eppm::Filter::eq("TimesheetPeriodObjectId", eppm::Literal::Integer(period)),
                        eppm::Filter::eq("ResourceObjectId", eppm::Literal::Integer(resource)),
                    ],
                }),
                order_by: None,
            })?;
            let [sheet] = rows.as_slice() else {
                return Err(format!("Timesheet period {period}, resource {resource} is not exactly one visible timesheet"));
            };
            let plan = workflows::timesheet_plan(sheet, &decision)?;
            let preview = review::preview(remote.as_mut(), &plan)?;
            super::write_new(Path::new(plan_out), &serde_json::to_vec_pretty(&plan).map_err(|e| e.to_string())?)?;
            super::print_json(&preview)?;
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}

/// Runs `f` with the database a command line or a database alias names; the rest of the
/// arguments are returned to `f`.
pub(crate) fn with_database<T>(args: &[&str], f: impl FnOnce(&dyn Provider, &[&str]) -> Result<T, String>) -> Result<T, String> {
    let settings = Settings::default();
    match args {
        ["sqlite", file, rest @ ..] => f(&Sqlite { path: Path::new(file), settings }, rest),
        ["sql-server", server, database, "windows", rest @ ..] => {
            f(&SqlServer { server, database, authentication: Authentication::Windows, settings }, rest)
        }
        ["sql-server", server, database, "sql-login", username, rest @ ..] => {
            let password = super::lan_passwords::read_password("SQL Server password")?;
            f(&SqlServer { server, database, authentication: Authentication::SqlLogin { username, password: &password }, settings }, rest)
        }
        ["alias", book, name, rest @ ..] => with_alias_database(&alias(book, name)?, |provider| f(provider, rest)),
        _ => Err(HELP.into()),
    }
}

/// Runs `f` with the database of a database alias, asking for its password at the console.
pub(crate) fn with_alias_database<T>(alias: &Alias, f: impl FnOnce(&dyn Provider) -> Result<T, String>) -> Result<T, String> {
    if alias.provider != ProviderKind::Database {
        return Err(format!("{} is not a database alias", alias.name));
    }
    let settings = Settings::default();
    let database = alias.database.clone().unwrap_or_default();
    match alias.auth {
        AuthMode::SqliteFile => f(&Sqlite { path: Path::new(&alias.endpoint), settings }),
        AuthMode::Windows => f(&SqlServer { server: &alias.endpoint, database: &database, authentication: Authentication::Windows, settings }),
        AuthMode::SqlLogin => {
            let password = super::lan_passwords::read_password("SQL Server password")?;
            f(&SqlServer { server: &alias.endpoint, database: &database, authentication: Authentication::SqlLogin { username: &alias.user, password: &password }, settings })
        }
        _ => Err(format!("{}: this sign-in mode is not a database login", alias.name)),
    }
}

fn database(action: &str, args: &[&str]) -> Result<u8, String> {
    with_database(args, |provider, rest| {
        match (action, rest) {
            ("inspect", []) => super::print_json(&pmdb::inspect(provider)?)?,
            ("access", [user]) => super::print_json(&pmdb::access(provider, user)?)?,
            ("views", [user]) => super::print_json(&views::user_views(provider, user)?)?,
            ("status-updates", [projects]) => super::print_json(&status_review::queue(provider, &project_ids(projects)?)?)?,
            ("status-preview", [decision, plan_out, "--company-agreed-direct-writes", core @ ..]) => {
                let request: StatusDecision = parse(decision)?;
                let plan = status_plan(provider, &request)?;
                let evaluation = status_review::preview(provider, &plan, DirectWrites::CompanyAgreed, &core_writes(core)?)?;
                super::write_new(Path::new(plan_out), &serde_json::to_vec_pretty(&plan).map_err(|e| e.to_string())?)?;
                super::print_json(&evaluation)?;
            }
            ("status-commit", [plan, reviewed, "--company-agreed-direct-writes", core @ ..]) => {
                let plan: sam_commands::compat_database::Plan = parse(plan)?;
                super::print_json(&status_review::commit(provider, &plan, reviewed, DirectWrites::CompanyAgreed, &core_writes(core)?)?)?;
            }
            ("status-preview" | "status-commit", _) => {
                return Err("Status decisions write the EPPM database directly: add --company-agreed-direct-writes once the company agreed. Nothing was written.".into());
            }
            ("delegates", [approver]) => {
                let approver = status_review::user_id(provider, approver)?;
                super::print_json(&workflows::delegates(provider, approver)?)?;
            }
            ("delegate-preview", [plan, "--company-agreed-direct-writes"]) => {
                let plan = delegate_plan(plan)?;
                super::print_json(&workflows::delegate_preview(provider, &plan, DirectWrites::CompanyAgreed)?)?;
            }
            ("delegate-commit", [plan, reviewed, "--company-agreed-direct-writes"]) => {
                let plan = delegate_plan(plan)?;
                super::print_json(&workflows::delegate_commit(provider, &plan, reviewed, DirectWrites::CompanyAgreed)?)?;
            }
            ("delegate-preview" | "delegate-commit", _) => {
                return Err("Delegate changes write the EPPM database directly: add --company-agreed-direct-writes once the company agreed. Nothing was written.".into());
            }
            ("web-fields", [scope]) => {
                let scope: web_fields::Scope = parse(scope)?;
                super::print_json(&web_fields::read(provider, &scope)?)?;
            }
            ("views-preview", [plan, "--company-agreed-direct-writes"]) => {
                super::print_json(&views::preview(provider, &view_plan(plan)?, DirectWrites::CompanyAgreed)?)?;
            }
            ("views-commit", [plan, reviewed, "--company-agreed-direct-writes"]) => {
                super::print_json(&views::commit(provider, &view_plan(plan)?, reviewed, DirectWrites::CompanyAgreed)?)?;
            }
            ("views-preview" | "views-commit", _) => {
                return Err("D7 changes write the EPPM database directly: add --company-agreed-direct-writes once the company agreed. Nothing was written.".into());
            }
            ("read", [request]) => {
                let request: ReadRequest = parse(request)?;
                let mut remote = PmdbRemote { provider, login: String::new() };
                super::print_json(&remote.read(&request)?)?;
            }
            _ => return Err(HELP.into()),
        }
        Ok(0)
    })
}

/// A status-review decision on chosen updates (P4, UI-08).
#[derive(serde::Deserialize)]
struct StatusDecision {
    reviewer: String,
    stamp: String,
    projects: Vec<i64>,
    /// (transaction_id, task_id) of each chosen update.
    updates: Vec<(i64, i64)>,
    decision: status_review::Decision,
}

/// The core-table setting from `--core-writes-from WORKSPACE`; off without it.
fn core_writes(args: &[&str]) -> Result<sam_domain::admin_preferences::CompatCoreWrites, String> {
    match args {
        [] => Ok(Default::default()),
        ["--core-writes-from", workspace] => Ok(sam_storage::Workspace::open_read_only(Path::new(workspace))?.admin_preferences()?.settings.compat_core_writes),
        _ => Err(HELP.into()),
    }
}

fn project_ids(list: &str) -> Result<Vec<i64>, String> {
    list.split(',').map(|id| id.trim().parse::<i64>().map_err(|_| format!("{id} is not a project ID"))).collect()
}

fn status_plan(provider: &dyn Provider, request: &StatusDecision) -> Result<sam_commands::compat_database::Plan, String> {
    let queue = status_review::queue(provider, &request.projects)?;
    let chosen: Vec<&status_review::StatusUpdate> = request
.updates
.iter()
.map(|(transaction, task)| {
            queue.iter().find(|u| u.transaction_id == *transaction && u.task_id == *task).ok_or_else(|| format!("Status update {transaction} for activity {task} is not in these projects"))
        })
.collect::<Result<_, _>>()?;
    let reviewer = status_review::user_id(provider, &request.reviewer)?;
    status_review::plan(&request.reviewer, reviewer, &request.stamp, &chosen, &request.decision)
}

#[derive(serde::Deserialize)]
struct DelegatePlan {
    actor: String,
    stamp: String,
    changes: Vec<DelegateChange>,
}

fn delegate_plan(path: &str) -> Result<sam_commands::compat_database::Plan, String> {
    let plan: DelegatePlan = parse(path)?;
    workflows::delegate_plan(&plan.actor, &plan.stamp, &plan.changes)
}

#[derive(serde::Deserialize)]
struct ViewPlan {
    actor: String,
    stamp: String,
    changes: Vec<views::ViewChange>,
}

fn view_plan(path: &str) -> Result<sam_commands::compat_database::Plan, String> {
    let plan: ViewPlan = parse(path)?;
    Ok(views::plan(&plan.actor, &plan.stamp, &plan.changes))
}

/// One read through any alias: REST, SOAP or a database.
fn read_through(book: &str, name: &str, request: &ReadRequest) -> Result<Vec<ObjectRow>, String> {
    let named = alias(book, name)?;
    if named.provider == ProviderKind::Database {
        return with_alias_database(&named, |provider| Ok(PmdbRemote { provider, login: named.user.clone() }.read(request)?));
    }
    Ok(open(book, name)?.read(request)?)
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("Could not read {path}: {error}"))
}

fn parse<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, String> {
    serde_json::from_str(&read(path)?).map_err(|error| format!("{path} is not valid: {error}"))
}

pub(crate) fn alias(book: &str, name: &str) -> Result<Alias, String> {
    let aliases = AliasBook::load(Path::new(book))?;
    aliases.find(name).cloned().ok_or_else(|| format!("No alias is named {name} in {book}"))
}

/// Opens a REST or SOAP alias, asking for its secret at the console.
fn open(book: &str, name: &str) -> Result<Box<dyn Remote>, String> {
    let alias = alias(book, name)?;
    let transport = HttpsTransport::new(DEFAULT_TIMEOUT)?;
    let secret = |prompt: &str| super::lan_passwords::read_password(prompt);
    Ok(match (alias.provider, alias.auth) {
        (ProviderKind::Rest, AuthMode::Session) => {
            let password = secret("EPPM password")?;
            Box::new(RestSession::login(transport, &alias.endpoint, alias.database.as_deref().unwrap_or_default(), &alias.user, &password)?)
        }
        (ProviderKind::Rest, AuthMode::OAuthToken) => Box::new(RestSession::with_token(transport, &alias.endpoint, &alias.user, &secret("OAuth access token")?)?),
        (ProviderKind::Database, _) => return Err(format!("{name} is a database alias: use eppm db (see eppm --help)")),
        _ => return Err(format!("{name}: this sign-in mode is not available for its provider")),
    })
}
