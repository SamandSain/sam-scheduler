// Memory comes from mimalloc and not from the system. Several people's changes are worked out at the same time, and the system's
// heap on Linux lets them wait for each other unless every thread gets a heap of its own, which takes far more memory
// (measured 26 Dec 2026, five people in schedules of 3,000 activities on two processors: a change in 6.2 s, and 0.6 s with this).
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
#[cfg(feature = "fault-injection")]
mod fault;
#[cfg(feature = "fault-injection")]
macro_rules! fault_point { ($point:expr) => { crate::fault::hit($point) }; }
#[cfg(not(feature = "fault-injection"))]
macro_rules! fault_point { ($point:expr) => { Ok::<(), crate::error::Failure>(()) }; }
mod accounts;
mod seats;
mod sharing;
mod exercises;
mod class;
mod week;
mod progress_links;
mod bring;
mod live;
mod live_steps;
mod open_answers;
mod team_access;
mod client_address;
mod passwords;
mod admin_preferences;
mod cpp;
mod user_preferences;
mod mail;
mod notify;
mod api;
mod agents;
mod backup;
mod categories;
mod authz;
mod command_privileges;
mod checkout;
mod history;
mod codes;
mod currencies;
mod discussions;
mod enterprise_codes;
mod finance_dictionary;
mod error;
mod identity;
mod jobs;
mod layouts;
mod planner_profiles;
mod offline;
/// LDAP sign-in, OFF by default.
mod ldap;
/// Sign-in with a Sam&Sain Cloud account, OFF by default.
mod cloud_sign_in;
mod company_home;
mod night;
mod organization;
mod outside;
mod pool;
mod right_now;
mod standards;
mod updates;
/// Record-level merging of concurrent shared edits.
mod record_merge;
mod profiles;
mod sealing;
mod store;
mod summarize_job;
mod xer_export_job;
mod report_export_job;
mod visibility;
mod web;
mod portfolios;
mod obs;
mod global_security;
mod exchange_templates;
mod timesheet_approvals;
mod project_jobs;
/// The settings file, the log, the setup and certificate commands, the Windows service commands (r25-server-setup).
mod settings;
mod logging;
mod setup;
mod service;
#[cfg(test)]
mod write_safety_tests;
#[cfg(test)]
mod integration_admin_server;

use axum_server::tls_rustls::RustlsConfig;
use error::Failure;
use sam_domain::workspace::ProjectState;
use std::{env, fs, net::SocketAddr, path::PathBuf, process::ExitCode, time::Duration};
use store::{Store, builtin_profile_for_role, token_digest};
use tokio::{net::TcpListener, signal};

const USAGE: &str = "sam-server [--config <settings-file>] [serve | setup <admin-name> [--password-file <file>] | set-password <account-id> [--password-file <file>] | check-settings | new-certificate <cert.pem> <key.pem> <host name>... | install-service | uninstall-service | service-status | migrate | seed <state.json> | apply-migration <reviewed-batch.json> [<preview-sha256>] | show-migration-eps <source-namespace> | company-calendars <source-namespace> | preview-company-calendar <reviewed-calendar.json> | commit-company-calendar <reviewed-calendar.json> <preview-sha256> | preview-company-resource <reviewed-resource.json> | commit-company-resource <reviewed-resource.json> <preview-sha256> | apply-company-object <reviewed-object.json> | check-company-fields <reviewed-fields.json> | apply-company-fields <reviewed-fields.json> | account <account-id> | \
role <project-id> <account-id> <viewer|editor> | profile <project-id> <account-id> <profile-name> | admin <account-id> <grant|revoke> | backup-now | verify-backup <backup-folder> | restore-backup <backup-folder> | restore-project <backup-folder> <project-id> [revision] | prune-backups <folder> <keep> | preview-migration <reviewed-batch.json> | table-digests | eps-manager <source-namespace> <account-id> <grant|revoke> | new-secret-key <file>]";

fn main() -> ExitCode {
    let raw: Vec<String> = env::args().skip(1).collect();
    let (config, args) = match split_config(raw) {
        Ok(parts) => parts,
        Err(message) => { eprintln!("{message}"); return ExitCode::FAILURE; }
    };
    if matches!(args.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), ["--help" | "-h"]) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if matches!(args.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), ["--version" | "-V"]) {
        println!("sam-server {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if let Err(message) = settings::load(config.as_deref()) {
        eprintln!("{message}");
        return ExitCode::FAILURE;
    }
    // The Windows service entry point must not start inside a runtime of ours: Windows calls back on its own thread.
    if args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() == ["run-service"] {
        return service::run_as_service();
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => { eprintln!("The server could not start its runtime: {error}"); return ExitCode::FAILURE; }
    };
    match runtime.block_on(run(args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Takes `--config FILE` (before the command) out of the arguments.
fn split_config(mut args: Vec<String>) -> Result<(Option<PathBuf>, Vec<String>), String> {
    if args.first().map(String::as_str) != Some("--config") { return Ok((None, args)); }
    if args.len() < 2 { return Err("--config needs the name of the settings file. Use: sam-server --config FILE COMMAND".into()); }
    let file = PathBuf::from(args.remove(1));
    args.remove(0);
    Ok((Some(file), args))
}

async fn run(args: Vec<String>) -> Result<(), Failure> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["serve"] => serve_command(async { wait_for_interrupt().await }).await?,
        ["check-settings"] => setup::check_settings().await?,
        ["setup", rest @ ..] => {
            let arguments = setup::parse_setup_arguments(rest).map_err(Failure::Invalid)?;
            setup::setup(arguments).await?;
        }
        ["set-password", account] => setup::set_password(account, None).await?,
        ["set-password", account, "--password-file", file] => setup::set_password(account, Some(std::path::Path::new(file))).await?,
        ["new-certificate", certificate, key, hosts @ ..] => {
            setup::new_certificate(std::path::Path::new(certificate), std::path::Path::new(key), hosts)?;
        }
        ["new-certificate", ..] => return Err(Failure::Invalid("Use: sam-server new-certificate CERT.pem KEY.pem HOST-NAME... (at least one host name or IP address the desktops will use to reach the server).".into())),
        ["install-service"] => println!("{}", service::install().map_err(Failure::Invalid)?),
        ["uninstall-service"] => println!("{}", service::uninstall().map_err(Failure::Invalid)?),
        ["service-status"] => println!("{}", service::status().map_err(Failure::Invalid)?),
        ["migrate"] => {
            let sealed = configured_store()?.migrate().await?;
            println!("SAM database schema is ready.");
            if sealed > 0 { println!("Encrypted {sealed} stored E-Mail password(s) that were kept as plain text."); }
        }
        ["new-secret-key", file] => {
            let id = sealing::write_new_key(std::path::Path::new(file)).map_err(Failure::Invalid)?;
            println!("Wrote the new secret key {id} to {file}. Set {} to this file for every sam-server command. Keep the file \
                      out of the backup folders and keep a copy somewhere safe: without it the stored E-Mail passwords cannot \
                      be opened and each account must enter its password again.", sealing::KEY_ENV);
        }
        ["seed", file] => {
            let state: ProjectState =
                serde_json::from_slice(&fs::read(file).map_err(Failure::internal)?)?;
            if state.document.native_compat == Some(sam_domain::workspace::NativeCompat::Created) {
                return Err(Failure::Invalid("Create a new native project with preview-migration and apply-migration using the Preview SHA-256.".into()));
            }
            let project = configured_store()?.seed(state).await?;
            println!("Provisioned {project} at revision 1.");
        }
        ["apply-migration", file] | ["apply-migration", file, _] => {
            let request = read_migration(file)?;
            let result = configured_store()?.apply_migration(&request, args.get(2).copied()).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["company-calendars", namespace] => {
            let result=configured_store()?.company_calendars(None, namespace).await?;
            println!("{}",serde_json::to_string_pretty(&result)?);
        }
        ["preview-company-calendar", file] => {
            let request = fs::read(file).map_err(Failure::internal)?;
            let result = configured_store()?.preview_company_calendar(None, &request).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["commit-company-calendar", file, approval] => {
            let request = fs::read(file).map_err(Failure::internal)?;
            let result = configured_store()?.commit_company_calendar(None, &request, approval).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["preview-company-resource", file] => {
            let request = fs::read(file).map_err(Failure::internal)?;
            let result = configured_store()?.preview_company_resource(None, &request).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["commit-company-resource", file, approval] => {
            let request = fs::read(file).map_err(Failure::internal)?;
            let result = configured_store()?.commit_company_resource(None, &request, approval).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["apply-company-object", file] => {
            let request = fs::read(file).map_err(Failure::internal)?;
            let result = configured_store()?.apply_company_object(&request).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["apply-company-fields", file] => {
            let request = fs::read(file).map_err(Failure::internal)?;
            let result = configured_store()?.apply_company_fields(&request).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["check-company-fields", file] => {
            let request = fs::read(file).map_err(Failure::internal)?;
            configured_store()?.check_company_fields(&request).await?;
            println!("Reviewed company field targets match.");
        }
        ["show-migration-eps", namespace] => {
            let snapshot = configured_store()?.read_migration_eps(namespace).await?;
            println!("{}", serde_json::to_string_pretty(&snapshot)?);
        }
        ["account", id] => {
            let token = require_env("SAM_PROVISION_TOKEN")?;
            let digest = token_digest(&token).ok_or_else(|| {
                Failure::Invalid(
                    "SAM_PROVISION_TOKEN must contain 64 lowercase hex characters.".into(),
)
            })?;
            configured_store()?.provision_account(id, digest).await?;
            println!("Saved credentials for {id}.");
        }
        ["role", project, account, role] => {
            let profile = builtin_profile_for_role(role).ok_or_else(|| {
                Failure::Invalid("The project role must be viewer or editor. Use the profile command for another profile.".into())
            })?;
            configured_store()?.set_profile(project, account, profile).await?;
            println!("Saved {role} access for {account} on {project}.");
        }
        ["profile", project, account, profile] => {
            configured_store()?.set_profile(project, account, profile).await?;
            println!("Saved profile {profile} for {account} on {project}.");
        }
        ["admin", account, action @ ("grant" | "revoke")] => {
            configured_store()?.set_admin(account, *action == "grant").await?;
            println!("Saved administrator {action} for {account}.");
        }
        ["backup-now"] => {
            // The same backup the nightly job writes (same folder, copy and retention), checked before it is reported.
            // The folder is the only thing written to standard output; notes go to standard error.
            let dir = settings::var_os("SAM_BACKUP_DIR").map(PathBuf::from)
.ok_or_else(|| Failure::Invalid("SAM_BACKUP_DIR is not set. Name the folder the backups are written to.".into()))?;
            let store = configured_store()?;
            store.check_schema().await?;
            let name = backup::write_backup(&store, &dir, backup::MANUAL_RUN).await.map_err(|error| match error {
                backup::BackupError::Failed(message) => Failure::Invalid(message),
                backup::BackupError::Cancelled => Failure::Invalid("The backup was cancelled.".into()),
            })?;
            let folder = dir.join(&name);
            backup::verify_backup(&folder).map_err(|reason| Failure::Invalid(format!("The backup {} was written but did not verify: {reason}", folder.display())))?;
            let note = backup::after_backup(&dir, &name).map_err(Failure::Invalid)?;
            eprintln!("Backup written and verified: {note}");
            println!("{}", folder.display());
        }
        ["verify-backup", folder] => {
            let tables = backup::verify_backup(std::path::Path::new(folder))
.map_err(|reason| Failure::Invalid(format!("The backup {folder} cannot be used: {reason}")))?;
            println!("The backup {folder} is complete and intact: {} tables, {} rows, {} bytes. Every file matches its manifest.", tables.len(), tables.iter().map(|t| t.rows).sum::<u64>(), tables.iter().map(|t| t.bytes).sum::<u64>());
            println!("It can be restored with: sam-server restore-backup \"{folder}\"  (into a new, empty database), or one project with: sam-server restore-project \"{folder}\" PROJECT-ID");
            for table in &tables { println!("  {:<40} {:>10} rows", table.table, table.rows); }
        }
        ["restore-backup", folder] => {
            let tables = backup::restore(&configured_store()?, std::path::Path::new(folder)).await?;
            println!("Restored the backup {folder} into the database named by SAM_DATABASE_URL: {} tables, {} rows, each checked against the backup. Nothing was overwritten (a database that already holds SAM data is always refused).", tables.len(), tables.iter().map(|t| t.rows).sum::<u64>());
            println!("Next: run sam-server check-settings, start the server, and sign in from a desktop to look at a project. sam-server table-digests prints the same counts for comparison.");
        }
        ["restore-project", folder, project] | ["restore-project", folder, project, _] => {
            let revision = match args.get(3) {
                Some(text) => Some(text.parse::<i64>().ok().filter(|n| *n > 0).ok_or_else(|| Failure::Invalid("The revision is a whole number of 1 or more.".into()))?),
                None => None,
            };
            let (from, head) = backup::restore_project(&configured_store()?, std::path::Path::new(folder), project, revision).await?;
            println!("Restored revision {from} of {project} from the backup as new revision {head}. The earlier revisions are kept and nothing else in the database was touched. Open the project from a desktop to check it.");
        }
        ["prune-backups", folder, keep] => {
            let keep = keep.parse::<usize>().map_err(|_| Failure::Invalid("Keep is a whole number of 1 or more.".into()))?;
            let removed = backup::prune(std::path::Path::new(folder), keep).map_err(Failure::Invalid)?;
            println!("Kept the newest {keep}; removed {}.", removed.len());
            for name in removed { println!("  {name}"); }
        }
        ["preview-migration", file] => {
            let request = read_migration(file)?;
            let result = configured_store()?.preview_migration(&request).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["table-digests"] => {
            println!("{}", serde_json::to_string_pretty(&backup::table_digests(&configured_store()?).await?)?);
        }
        ["eps-manager", namespace, account, action @ ("grant" | "revoke")] => {
            configured_store()?.set_eps_manager(namespace, account, *action == "grant").await?;
            println!("Saved EPS manager {action} for {account} in {namespace}.");
        }
        _ => return Err(Failure::Invalid(USAGE.into())),
    }
    Ok(())
}

fn read_migration(file: &str) -> Result<Vec<u8>, Failure> {
    use std::io::Read;
    // The reviewed file carries typed projects and base64 of retained XER.
    const MAX_MIGRATION_BYTES: u64 = 384 * 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(file).map_err(Failure::internal)?
.take(MAX_MIGRATION_BYTES + 1)
.read_to_end(&mut bytes).map_err(Failure::internal)?;
    if bytes.len() as u64 > MAX_MIGRATION_BYTES {
        return Err(Failure::Invalid("Reviewed migration exceeds the 384 MiB file limit. Split it into smaller reviewed batches.".into()));
    }
    Ok(bytes)
}

/// The store for every command, holding the secret key when SAM_SECRET_KEY_FILE names one (a set but unusable key
/// file stops the command).
pub(crate) fn configured_store() -> Result<Store, Failure> {
    let url = settings::var("SAM_DATABASE_URL").ok_or_else(|| Failure::Invalid(
        "SAM_DATABASE_URL is not set. Put it in the settings file (--config FILE, or the default file) or in the process environment.".into()))?;
    Ok(Store::connect(&url)?.with_secret_key(sealing::SecretKey::from_env()?))
}

/// A secret that is never read from the settings file: the one-time token of the `account` command.
fn require_env(name: &str) -> Result<String, Failure> {
    env::var(name).map_err(|_| Failure::Invalid(format!("Set {name} in the process environment.")))
}

pub(crate) struct Listen {
    pub(crate) address: SocketAddr,
    pub(crate) tls: Option<(PathBuf, PathBuf)>,
}

impl Listen {
    pub(crate) fn from_settings() -> Result<Self, Failure> {
        let address = settings::var("SAM_LISTEN")
.unwrap_or_else(|| "127.0.0.1:8080".into())
.parse::<SocketAddr>()
.map_err(|_| Failure::Invalid("SAM_LISTEN must be an IP address and port.".into()))?;
        if let Some(problem) = client_address::settings_problem().or_else(seats::settings_problem).or_else(team_access::settings_problem).or_else(sharing::settings_problem).or_else(class::settings_problem).or_else(web::settings_problem).or_else(cloud_sign_in::settings_problem) {
            return Err(Failure::Invalid(problem));
        }
        let certificate = settings::var_os("SAM_TLS_CERT_PEM");
        let key = settings::var_os("SAM_TLS_KEY_PEM");
        let tls = match (certificate, key) {
            (Some(certificate), Some(key)) => Some((certificate.into(), key.into())),
            (None, None) if address.ip().is_loopback() => None,
            _ => {
                return Err(Failure::Invalid(
                    "A LAN listener requires SAM_TLS_CERT_PEM and SAM_TLS_KEY_PEM for HTTPS."
.into(),
));
            }
        };
        Ok(Self { address, tls })
    }
}

/// This computer's memory in bytes, where the system says it in a file (Linux); 0 elsewhere, and the usual room is used.
fn memory() -> usize {
    let told = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    told.lines().find_map(|line| line.strip_prefix("MemTotal:")?.trim().strip_suffix("kB")?.trim().parse::<usize>().ok()).map_or(0, |kb| kb * 1024)
}

/// Checks the database's tables. After the computer started, or its updates did, SAM and PostgreSQL come up together: a database
/// that is not there yet gets a minute before SAM gives up (30 Dec 2026: Ubuntu's updates restarted both, and SAM stayed down).
async fn wait_for_database(store: &Store) -> Result<(), Failure> {
    let mut waited = 0;
    loop {
        match store.check_schema().await {
            Err(error) if error.database_not_up() && waited < 60 => {
                if waited == 0 { logging::line("SAM server waits up to a minute for the database."); }
                waited += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            other => return other,
        }
    }
}

/// The `serve` command: checks the database, starts the job runner and serves until `shutdown` finishes. Used by the
/// console (Ctrl+C) and by the Windows service (the stop request).
pub(crate) async fn serve_command(shutdown: impl std::future::Future<Output = ()> + Send + 'static) -> Result<(), Failure> {
    if let Some(dir) = settings::var_os("SAM_LOG_DIR") { logging::start(std::path::Path::new(&dir)).map_err(Failure::Invalid)?; }
    logging::keep_errors();
    match settings::file_used() {
        Some(file) => logging::line(&format!("SAM server settings file: {}", file.display())),
        None => logging::line("SAM server settings file: none (the environment is used)"),
    }
    let listen = Listen::from_settings()?;
    if let Some(problem) = setup::export_date_problem() { return Err(Failure::Invalid(problem)); }
    if let Some(problem) = setup::export_currency_problem() { return Err(Failure::Invalid(problem)); }
    sam_domain::recent::room(memory() / 64);
    let store = configured_store()?;
    wait_for_database(&store).await?;
    store.repair_project_ids().await?;
    let job_zone = jobs::check_server_zone(&store).await?;
    logging::line(&format!("SAM server job time zone: {job_zone}"));
    match store.secret_key() {
        Some(key) => logging::line(&format!("SAM server secret key: {}", key.id())),
        None => logging::line(&format!("SAM server secret key: none ({} is not set; E-Mail passwords cannot be saved)", sealing::KEY_ENV)),
    }
    if let Some(note) = mail::check_stored_passwords(&store).await? { logging::line(&note); }
    let backup_dir = settings::var_os("SAM_BACKUP_DIR").map(PathBuf::from);
    if let Some(dir) = &backup_dir {
        for removed in backup::remove_partials(dir) { logging::line(&format!("Removed an unfinished backup folder: {}", removed.display())); }
    }
    if let Some(note) = setup::ensure_backup_schedule(&store).await? { logging::line(&format!("SAM server backups: {note}")); }
    if team_access::apply(&store).await? { logging::line(if team_access::on() { "SAM server team access: every account opens every project (SAM_TEAM_ACCESS)" } else { "SAM server: administrators open every project (SAM_ADMINISTRATORS_OPEN_ALL)" }); }
    let interrupted = jobs::recover_interrupted(&store).await?;
    if interrupted > 0 { logging::line(&format!("Marked {interrupted} interrupted job run(s) failed.")); }
    let tick = settings::var("SAM_JOB_TICK_MS").and_then(|v| v.parse::<u64>().ok()).unwrap_or(1000).max(50);
    tokio::spawn(jobs::Runner { store: store.clone(), backup_dir, xer_export_dir: settings::var_os("SAM_XER_EXPORT_DIR").map(PathBuf::from), report_export_dir: settings::var_os("SAM_REPORT_EXPORT_DIR").map(PathBuf::from), tick: Duration::from_millis(tick) }.run());
    serve(store, listen, shutdown).await
}

async fn serve(store: Store, listen: Listen, shutdown: impl std::future::Future<Output = ()> + Send + 'static) -> Result<(), Failure> {
    let listener = TcpListener::bind(listen.address)
.await
.map_err(|error| Failure::Invalid(format!("The server could not listen on {}: {error}. Check that no other program uses that port and that SAM_LISTEN is an address of this computer.", listen.address)))?;
    let address = listener.local_addr().map_err(Failure::internal)?;
    tokio::spawn(live::watch(store.clone()));
    tokio::spawn(bring::work(store.clone()));
    let open_projects = store.live.clone();
    let shutdown = async move {
        shutdown.await;
        open_projects.close();
    };
    let app = web::serve_from_settings(api::router(store))
.layer(axum::middleware::from_fn(agents::cloud_return));
    if let Some((certificate, key)) = listen.tls {
        let tls = RustlsConfig::from_pem_file(&certificate, &key)
.await
.map_err(|error| Failure::Invalid(format!("The certificate {} and key {} could not be loaded for HTTPS: {error}. Both must be PEM files and the key must belong to the certificate (sam-server check-settings tests this).", certificate.display(), key.display())))?;
        let listener = listener.into_std().map_err(Failure::internal)?;
        let server = axum_server::from_tcp_rustls(listener, tls).map_err(Failure::internal)?;
        let handle = axum_server::Handle::new();
        let on_shutdown = handle.clone();
        tokio::spawn(async move {
            shutdown.await;
            on_shutdown.graceful_shutdown(Some(Duration::from_secs(10)));
        });
        logging::line(&format!("SAM LAN listening on https://{address}"));
        server
.handle(handle)
.serve(app.into_make_service_with_connect_info::<SocketAddr>())
.await
.map_err(Failure::internal)?;
    } else {
        logging::line(&format!("SAM local test listener on http://{address}"));
        axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
.with_graceful_shutdown(shutdown)
.await
.map_err(Failure::internal)?;
    }
    Ok(())
}

async fn wait_for_interrupt() {
    if let Err(error) = signal::ctrl_c().await {
        eprintln!("Could not listen for Ctrl+C: {error}");
        std::future::pending::<()>().await;
    }
}
