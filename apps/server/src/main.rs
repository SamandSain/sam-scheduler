#[cfg(feature = "fault-injection")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
mod fault;
#[cfg(feature = "fault-injection")]
macro_rules! fault_point { ($point:expr) => { crate::fault::hit($point) }; }
#[cfg(not(feature = "fault-injection"))]
macro_rules! fault_point { ($point:expr) => { Ok::<(), crate::error::Failure>(()) }; }
mod accounts;
mod passwords;
mod admin_preferences;
mod cpp;
mod user_preferences;
mod mail;
mod notify;
mod api;
mod backup;
mod categories;
mod authz;
mod command_privileges;
mod checkout;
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
/// Record-level merging of concurrent shared edits.
mod record_merge;
mod profiles;
mod sealing;
mod store;
mod summarize_job;
mod xer_export_job;
mod report_export_job;
mod visibility;
mod portfolios;
mod obs;
mod global_security;
mod exchange_templates;
mod timesheet_approvals;
mod project_jobs;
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

const USAGE: &str = "sam-server [serve | migrate | seed <state.json> | apply-migration <reviewed-batch.json> [<preview-sha256>] | show-migration-eps <source-namespace> | company-calendars <source-namespace> | preview-company-calendar <reviewed-calendar.json> | commit-company-calendar <reviewed-calendar.json> <preview-sha256> | preview-company-resource <reviewed-resource.json> | commit-company-resource <reviewed-resource.json> <preview-sha256> | apply-company-object <reviewed-object.json> | check-company-fields <reviewed-fields.json> | apply-company-fields <reviewed-fields.json> | account <account-id> | \
role <project-id> <account-id> <viewer|editor> | profile <project-id> <account-id> <profile-name> | admin <account-id> <grant|revoke> | verify-backup <backup-folder> | restore-backup <backup-folder> | restore-project <backup-folder> <project-id> [revision] | prune-backups <folder> <keep> | preview-migration <reviewed-batch.json> | table-digests | eps-manager <source-namespace> <account-id> <grant|revoke> | new-secret-key <file>]";

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Failure> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if matches!(args.as_slice(), ["--help" | "-h"]) {
        println!("{USAGE}");
        return Ok(());
    }
    if matches!(args.as_slice(), ["--version" | "-V"]) {
        println!("sam-server {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    match args.as_slice() {
        [] | ["serve"] => {
            let listen = Listen::from_env()?;
            let store = configured_store()?;
            store.check_schema().await?;
            let job_zone = jobs::check_server_zone(&store).await?;
            println!("SAM server job time zone: {job_zone}");
            match store.secret_key() {
                Some(key) => println!("SAM server secret key: {}", key.id()),
                None => println!("SAM server secret key: none ({} is not set; E-Mail passwords cannot be saved)", sealing::KEY_ENV),
            }
            if let Some(note) = mail::check_stored_passwords(&store).await? { println!("{note}"); }
            let backup_dir = env::var_os("SAM_BACKUP_DIR").map(PathBuf::from);
            if let Some(dir) = &backup_dir {
                for removed in backup::remove_partials(dir) { println!("Removed an unfinished backup folder: {}", removed.display()); }
            }
            let interrupted = jobs::recover_interrupted(&store).await?;
            if interrupted > 0 { println!("Marked {interrupted} interrupted job run(s) failed."); }
            let tick = env::var("SAM_JOB_TICK_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(1000).max(50);
            tokio::spawn(jobs::Runner { store: store.clone(), backup_dir, xer_export_dir: env::var_os("SAM_XER_EXPORT_DIR").map(PathBuf::from), report_export_dir: env::var_os("SAM_REPORT_EXPORT_DIR").map(PathBuf::from), tick: Duration::from_millis(tick) }.run());
            serve(store, listen).await?;
        }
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
        ["verify-backup", folder] => {
            let tables = backup::verify_backup(std::path::Path::new(folder)).map_err(Failure::Invalid)?;
            println!("{}", serde_json::to_string_pretty(&tables)?);
        }
        ["restore-backup", folder] => {
            let tables = backup::restore(&configured_store()?, std::path::Path::new(folder)).await?;
            println!("{}", serde_json::to_string_pretty(&tables)?);
        }
        ["restore-project", folder, project] | ["restore-project", folder, project, _] => {
            let revision = match args.get(3) {
                Some(text) => Some(text.parse::<i64>().ok().filter(|n| *n > 0).ok_or_else(|| Failure::Invalid("The revision is a whole number of 1 or more.".into()))?),
                None => None,
            };
            let (from, head) = backup::restore_project(&configured_store()?, std::path::Path::new(folder), project, revision).await?;
            println!("Restored revision {from} of {project} from the backup as new revision {head}. The earlier revisions are kept.");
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
fn configured_store() -> Result<Store, Failure> {
    Ok(Store::connect(&require_env("SAM_DATABASE_URL")?)?.with_secret_key(sealing::SecretKey::from_env()?))
}

fn require_env(name: &str) -> Result<String, Failure> {
    env::var(name).map_err(|_| Failure::Invalid(format!("Set {name} in the process environment.")))
}

struct Listen {
    address: SocketAddr,
    tls: Option<(PathBuf, PathBuf)>,
}

impl Listen {
    fn from_env() -> Result<Self, Failure> {
        let address = env::var("SAM_LISTEN")
.unwrap_or_else(|_| "127.0.0.1:8080".into())
.parse::<SocketAddr>()
.map_err(|_| Failure::Invalid("SAM_LISTEN must be an IP address and port.".into()))?;
        let certificate = env::var_os("SAM_TLS_CERT_PEM");
        let key = env::var_os("SAM_TLS_KEY_PEM");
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

async fn serve(store: Store, listen: Listen) -> Result<(), Failure> {
    let listener = TcpListener::bind(listen.address)
.await
.map_err(Failure::internal)?;
    let address = listener.local_addr().map_err(Failure::internal)?;
    let app = api::router(store);
    if let Some((certificate, key)) = listen.tls {
        let tls = RustlsConfig::from_pem_file(certificate, key)
.await
.map_err(Failure::internal)?;
        let listener = listener.into_std().map_err(Failure::internal)?;
        let server = axum_server::from_tcp_rustls(listener, tls).map_err(Failure::internal)?;
        let handle = axum_server::Handle::new();
        let on_shutdown = handle.clone();
        tokio::spawn(async move {
            wait_for_interrupt().await;
            on_shutdown.graceful_shutdown(Some(Duration::from_secs(10)));
        });
        println!("SAM LAN listening on https://{address}");
        server
.handle(handle)
.serve(app.into_make_service())
.await
.map_err(Failure::internal)?;
    } else {
        println!("SAM local test listener on http://{address}");
        axum::serve(listener, app)
.with_graceful_shutdown(wait_for_interrupt())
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
