//! First-install and operations commands of the shared server (r25-server-setup): `setup`, `check-settings`,
//! `new-certificate`, the scheduled backup job named by SAM_BACKUP_AT, and the health probe. Plain words throughout:
//! the reader is a company's IT.
use crate::{error::Failure, logging, passwords, settings, store::Store};
use std::{fs, io::{BufRead, IsTerminal}, path::{Path, PathBuf}};

/// The job the settings file's SAM_BACKUP_AT keeps.
pub(crate) const BACKUP_JOB_ID: &str = "nightly-backup";
const BACKUP_JOB_OWNER: &str = "settings file";

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

// ---------------------------------------------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------------------------------------------

impl Store {
    /// True when the database answers a trivial question within five seconds (the /health check).
    pub(crate) async fn answers(&self) -> bool {
        let ask = async {
            let client = self.pool().get().await.ok()?;
            client.query_one("SELECT 1", &[]).await.ok()
        };
        matches!(tokio::time::timeout(std::time::Duration::from_secs(5), ask).await, Ok(Some(_)))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The scheduled backup named by the settings file
// ---------------------------------------------------------------------------------------------------------------

/// SAM_BACKUP_AT as the HH:MM the job uses.
pub(crate) fn parse_backup_at(text: &str) -> Result<String, String> {
    chrono::NaiveTime::parse_from_str(text.trim(), "%H:%M")
.map(|time| time.format("%H:%M").to_string())
.map_err(|_| format!("SAM_BACKUP_AT must be a time of day written HH:MM in the 24-hour clock, such as 02:00, not {text:?}."))
}

/// Makes the nightly backup the settings file asks for (SAM_BACKUP_AT and SAM_BACKUP_DIR), once, and keeps its time in
/// step with the file while an administrator has not edited the job in the Admin > Job Services window. Returns the
/// sentence to print, or None when SAM_BACKUP_AT is not set.
pub(crate) async fn ensure_backup_schedule(store: &Store) -> Result<Option<String>, Failure> {
    let Some(at) = settings::var("SAM_BACKUP_AT") else { return Ok(None) };
    let at = parse_backup_at(&at).map_err(Failure::Invalid)?;
    let Some(dir) = settings::var_os("SAM_BACKUP_DIR") else {
        return Err(invalid("SAM_BACKUP_AT is set but SAM_BACKUP_DIR is not. Name the folder the backups are written to."));
    };
    fs::create_dir_all(&dir).map_err(|error| invalid(format!("The backup folder {} could not be created: {error}", Path::new(&dir).display())))?;
    let recurrence = serde_json::json!({ "every": "daily", "at": at });
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
    let zone = crate::jobs::configured_zone(&*tx).await?;
    let current = tx.query_opt("SELECT updated_by, recurrence FROM sam_job_definitions WHERE job_id = $1 FOR UPDATE", &[&BACKUP_JOB_ID]).await?;
    let note = match current {
        None => {
            if tx.query_opt("SELECT 1 FROM sam_job_runs WHERE job_id = $1 LIMIT 1", &[&BACKUP_JOB_ID]).await?.is_some() {
                return Ok(Some(format!("The job {BACKUP_JOB_ID} was deleted by an administrator and is not made again. Create a backup job in Admin > Job Services.")));
            }
            tx.execute(
                "INSERT INTO sam_job_definitions (job_id, name, kind, interval_seconds, enabled, max_attempts, retry_seconds, revision, next_due, updated_by, recurrence, schedule_version, time_zone)
                 VALUES ($1, 'Nightly backup', 'shared-backup', 86400, true, 3, 600, 1, sam_job_next_due($2, $3, transaction_timestamp()), $4, $2, 2, $3)",
                &[&BACKUP_JOB_ID, &recurrence, &zone, &BACKUP_JOB_OWNER],
).await?;
            format!("Scheduled the nightly backup at {at} ({zone}) as the job {BACKUP_JOB_ID}.")
        }
        Some(row) => {
            let owner: String = row.get(0);
            let before: Option<serde_json::Value> = row.get(1);
            if owner != BACKUP_JOB_OWNER {
                format!("The job {BACKUP_JOB_ID} was changed by {owner}; the settings file no longer changes it. Its time is set in Admin > Job Services.")
            } else if before.as_ref() == Some(&recurrence) {
                format!("The nightly backup runs at {at} ({zone}).")
            } else {
                tx.execute(
                    "UPDATE sam_job_definitions SET recurrence = $2, time_zone = $3, schedule_version = 2, enabled = true, revision = revision + 1,
                         next_due = sam_job_next_due($2, $3, transaction_timestamp()), updated_at = statement_timestamp() WHERE job_id = $1",
                    &[&BACKUP_JOB_ID, &recurrence, &zone],
).await?;
                format!("Moved the nightly backup to {at} ({zone}), as the settings file now says.")
            }
        }
    };
    tx.commit().await?;
    Ok(Some(note))
}

// ---------------------------------------------------------------------------------------------------------------
// setup
// ---------------------------------------------------------------------------------------------------------------

pub(crate) struct SetupArguments {
    pub(crate) administrator: String,
    pub(crate) password_file: Option<PathBuf>,
}

/// `setup ADMIN-NAME [--password-file FILE]`. A password is never taken from the command line.
pub(crate) fn parse_setup_arguments(args: &[&str]) -> Result<SetupArguments, String> {
    let mut administrator = None;
    let mut password_file = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--password-file" => {
                let file = args.get(index + 1).ok_or("--password-file needs the name of a file that holds the password.")?;
                if password_file.replace(PathBuf::from(file)).is_some() { return Err("Give --password-file once.".into()); }
                index += 2;
            }
            "--password" | "-p" => return Err("A password is not accepted on the command line, where other people on the computer could read it. Put it in a file and give --password-file FILE, or leave it out and type it when asked (or pipe it in).".into()),
            other if other.starts_with("--password=") => return Err("A password is not accepted on the command line, where other people on the computer could read it. Put it in a file and give --password-file FILE.".into()),
            other if other.starts_with('-') => return Err(format!("setup does not know the option {other}. Use: sam-server setup ADMIN-NAME [--password-file FILE]")),
            name => {
                if administrator.replace(name.to_string()).is_some() { return Err("setup takes one administrator name. Use: sam-server setup ADMIN-NAME [--password-file FILE]".into()); }
                index += 1;
            }
        }
    }
    let administrator = administrator.ok_or("Say which account to make the first administrator. Use: sam-server setup ADMIN-NAME [--password-file FILE]")?;
    if !crate::accounts::valid_name(&administrator) {
        return Err("An account name is 1 to 64 letters, digits, dot, dash, underscore or at sign and starts with a letter or digit.".into());
    }
    Ok(SetupArguments { administrator, password_file })
}

/// The password of `account` from the file (without its final line break) or, with no file, typed at the terminal without showing
/// it, or from one line of standard input when that is not a terminal.
pub(crate) fn read_password(file: Option<&Path>, account: &str) -> Result<String, String> {
    let text = match file {
        // The shared reader accepts UTF-8 and UTF-16 with a byte-order mark (Windows PowerShell writes both).
        Some(file) => {
            let bytes = fs::read(file).map_err(|error| format!("The password file {} could not be read: {error}", file.display()))?;
            sam_domain::text_input::text(&bytes).map_err(|why| format!("The password file {}: {why}", file.display()))?
        }
        None => {
            let input = std::io::stdin();
            if input.is_terminal() { return typed_password(account, sam_service_host::read_hidden); }
            let mut line = String::new();
            input.lock().read_line(&mut line).map_err(|error| format!("The password could not be read from standard input: {error}"))?;
            line
        }
    };
    accepted(&text)
}

/// Asks for a new password at the terminal: twice, because nothing is shown, and again when the two differ or it is too short.
fn typed_password(account: &str, mut ask: impl FnMut(&str) -> std::io::Result<String>) -> Result<String, String> {
    let mut ask = |prompt: &str| ask(prompt).map_err(|error| format!("The password could not be read from the terminal: {error}"));
    let mut wrong = String::new();
    for _ in 0..3 {
        if !wrong.is_empty() { eprintln!("{wrong}"); }
        match accepted(&ask(&format!("New password for {account}, at least 15 characters (nothing is shown as you type): "))?) {
            Err(why) => wrong = why,
            Ok(password) if ask("The same password once more: ")? == password => return Ok(password),
            Ok(_) => wrong = "The two passwords are not the same.".into(),
        }
    }
    Err(wrong)
}

fn accepted(text: &str) -> Result<String, String> {
    // A leading byte-order mark (Windows PowerShell 5.1 writes one with -Encoding UTF8) is not part of the password.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let password = text.strip_suffix('\n').unwrap_or(text);
    let password = password.strip_suffix('\r').unwrap_or(password);
    if password.is_empty() { return Err("The password is empty.".into()); }
    passwords::check_length(password).map_err(|failure| failure.to_string())?;
    Ok(password.to_string())
}

/// What a person at the server must still do, from the settings in force (no database needed).
pub(crate) fn what_is_left() -> Vec<String> {
    let mut left = Vec::new();
    let listen = settings::var("SAM_LISTEN").and_then(|text| text.parse::<std::net::SocketAddr>().ok());
    let remote = listen.is_some_and(|address| !address.ip().is_loopback());
    let has_certificate = settings::var_os("SAM_TLS_CERT_PEM").is_some() && settings::var_os("SAM_TLS_KEY_PEM").is_some();
    match (listen, has_certificate) {
        (None, _) => left.push("Set SAM_LISTEN (for example 0.0.0.0:8443) so other computers can reach the server. Today it listens on this computer only.".to_string()),
        (Some(_), false) if remote => left.push("Certificate: name SAM_TLS_CERT_PEM and SAM_TLS_KEY_PEM. A company uses a certificate from its own certificate authority; for a trial, sam-server new-certificate makes a self-signed one.".to_string()),
        (Some(_), true) if remote => {
            let missing: Vec<String> = ["SAM_TLS_CERT_PEM", "SAM_TLS_KEY_PEM"].iter()
.filter_map(|name| settings::var_os(name).map(PathBuf::from)).filter(|file| !file.exists()).map(|file| file.display().to_string()).collect();
            if !missing.is_empty() {
                let (noun, verb) = if missing.len() == 1 { ("file", "does") } else { ("files", "do") };
                left.push(format!("Certificate: the {noun} named in the settings {verb} not exist yet: {}. Make them with sam-server new-certificate (a trial; the key file is made locked down) or save the ones from your certificate authority there and lock the key file down (sam-server check-settings tells you the command).", missing.join(", ")));
            }
        }
        _ => {}
    }
    if remote || listen.is_none() {
        let port = listen.map_or(8443, |address| address.port());
        left.push(format!("Firewall: allow incoming TCP port {port} from the schedulers' computers only."));
    }
    if settings::var_os("SAM_BACKUP_DIR").is_none() {
        left.push("Backups: set SAM_BACKUP_DIR and SAM_BACKUP_AT (for example 02:00), SAM_BACKUP_KEEP and, if you can, SAM_BACKUP_COPY_DIR on another disk.".to_string());
    } else if settings::var_os("SAM_BACKUP_AT").is_none() {
        left.push("Backups: set SAM_BACKUP_AT (for example 02:00) so a backup is made every night.".to_string());
    }
    left.push("Service: on Windows run sam-server install-service from an administrator prompt; on Linux install the systemd unit from the release.".to_string());
    left.push("Restore test: run sam-server verify-backup on a finished backup folder, and practise restore-backup on a test machine (see the guide).".to_string());
    left
}

/// Opens the database, with a message IT can act on when it cannot.
async fn connect_checked() -> Result<Store, Failure> {
    let url = settings::var("SAM_DATABASE_URL").ok_or_else(|| invalid(
        "SAM_DATABASE_URL is not set. Add a line like SAM_DATABASE_URL=postgres://sam_server:PASSWORD@127.0.0.1:5432/sam to the settings file (see the guide), or set it in the environment."))?;
    let config: tokio_postgres::Config = url.parse().map_err(|_| invalid(
        "SAM_DATABASE_URL is not a valid PostgreSQL connection string. It looks like postgres://USER:PASSWORD@127.0.0.1:5432/DATABASE (a password with symbols such as @ or / must be written with %40 or %2F)."))?;
    let hosts: Vec<String> = config.get_hosts().iter().map(|host| match host { tokio_postgres::config::Host::Tcp(name) => name.clone(), #[cfg(unix)] tokio_postgres::config::Host::Unix(path) => path.display().to_string() }).collect();
    let where_ = format!("{} port {}, database \"{}\", login \"{}\"",
        hosts.first().map_or("(no host)", String::as_str), config.get_ports().first().copied().unwrap_or(5432),
        config.get_dbname().unwrap_or("(none)"), config.get_user().unwrap_or("(none)"));
    let store = crate::configured_store()?;
    let reached = {
        let client = store.pool().get().await.map_err(|error| error.to_string());
        match client { Ok(client) => client.query_one("SELECT 1", &[]).await.map(|_| ()).map_err(|error| error.to_string()), Err(error) => Err(error) }
    };
    reached.map_err(|detail| invalid(format!(
        "SAM could not reach PostgreSQL at {where_}. Check that PostgreSQL is running on this computer, that the database and the login exist, that the password in SAM_DATABASE_URL is right, and that PostgreSQL accepts this login from 127.0.0.1 (pg_hba.conf). The database must be on this computer. PostgreSQL said: {detail}")))?;
    Ok(store)
}

async fn administrator_exists(store: &Store) -> Result<Option<String>, Failure> {
    let client = store.pool().get().await?;
    Ok(client.query_opt("SELECT a.account_id FROM sam_admins a JOIN sam_accounts c ON c.account_id = a.account_id WHERE c.deleted_at IS NULL ORDER BY a.account_id LIMIT 1", &[]).await?.map(|row| row.get(0)))
}

async fn create_first_administrator(store: &Store, name: &str, password: String) -> Result<bool, Failure> {
    let hash = store.passwords.prepare(password).await?;
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
    if tx.query_opt("SELECT 1 FROM sam_admins a JOIN sam_accounts c ON c.account_id = a.account_id WHERE c.deleted_at IS NULL LIMIT 1", &[]).await?.is_some() {
        return Ok(false);
    }
    if tx.query_opt("SELECT 1 FROM sam_accounts WHERE lower(account_id) = lower($1)", &[&name]).await?.is_some() {
        return Err(invalid(format!("An account named {name} (or one that differs only in letter case) already exists but is not an administrator. Choose another name, or make it one with: sam-server admin {name} grant")));
    }
    tx.execute("INSERT INTO sam_accounts (account_id) VALUES ($1)", &[&name]).await?;
    hash.save(&tx, name).await?;
    tx.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&name]).await?;
    crate::team_access::account(&tx, name).await?;
    tx.execute("UPDATE sam_accounts SET revision = revision + 1 WHERE account_id = $1", &[&name]).await?;
    let revision: i64 = tx.query_one("SELECT revision FROM sam_accounts WHERE account_id = $1", &[&name]).await?.get(0);
    crate::identity::record_audit(&tx, "setup", name, "create-first-administrator", 0, revision,
        "Created the first administrator with a password (sam-server setup).").await?;
    tx.commit().await?;
    Ok(true)
}

/// `sam-server set-password`: a new password for one account, by whoever runs the server. For an administrator who forgot theirs,
/// and after restoring a backup with a new secret key or away from Sam&Sain Cloud, when nobody can sign in any more.
pub(crate) async fn set_password(name: &str, file: Option<&Path>) -> Result<(), Failure> {
    let store = connect_checked().await?;
    store.check_schema().await?;
    let (id, disabled) = {
        let client = store.pool().get().await?;
        let row = client.query_opt("SELECT account_id, disabled FROM sam_accounts WHERE lower(account_id) = lower($1) AND deleted_at IS NULL", &[&name]).await?;
        match row {
            Some(row) => (row.get::<_, String>(0), row.get::<_, bool>(1)),
            None => {
                let rows = client.query("SELECT account_id FROM sam_accounts WHERE deleted_at IS NULL ORDER BY account_id LIMIT 50", &[]).await?;
                let names: Vec<String> = rows.iter().map(|row| row.get(0)).collect();
                return Err(invalid(format!("There is no account named {name}. The accounts here: {}.", if names.is_empty() { "none".into() } else { names.join(", ") })));
            }
        }
    };
    let hash = store.passwords.prepare(read_password(file, &id).map_err(Failure::Invalid)?).await?;
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
    hash.save(&tx, &id).await?;
    tx.execute("DELETE FROM sam_password_sessions WHERE account_id = $1", &[&id]).await?;
    let revision: i64 = tx.query_one("UPDATE sam_accounts SET revision = revision + 1 WHERE account_id = $1 RETURNING revision", &[&id]).await?.get(0);
    crate::identity::record_audit(&tx, "setup", &id, "set-password", revision - 1, revision,
        "Set the password from the server computer (sam-server set-password).").await?;
    tx.commit().await?;
    println!("Saved the new password for {id}. Its other password sign-ins have ended.");
    if disabled { println!("The account is disabled: an administrator enables it in Admin > SAM Accounts."); }
    Ok(())
}

/// `sam-server setup`: safe to run again. Prints what is ready and what is left.
pub(crate) async fn setup(arguments: SetupArguments) -> Result<(), Failure> {
    // What can be refused without a database is refused first.
    // A file that cannot be used is refused only when a password is needed: on a server that already has an administrator
    // setup reads no password, so it says it is already set up.
    let password = arguments.password_file.as_deref().map(|file| read_password(Some(file), &arguments.administrator));
    println!("SAM server setup");
    match settings::file_used() {
        Some(file) => println!("  Settings file: {}", file.display()),
        None => println!("  Settings file: none (the environment is used). The default place is {}.", settings::default_path().display()),
    }
    if let Some(key_file) = settings::var_os(crate::sealing::KEY_ENV) {
        let key_file = PathBuf::from(key_file);
        if key_file.exists() {
            println!("  Secret key file: already there ({}); not changed.", key_file.display());
        } else {
            if let Some(parent) = key_file.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent).map_err(|error| invalid(format!("The folder for the secret key file could not be created: {error}")))?;
            }
            let id = crate::sealing::write_new_key(&key_file).map_err(Failure::Invalid)?;
            println!("  Secret key file: made {} (key {id}). Keep a copy somewhere safe and out of the backup folders: without it the stored E-Mail passwords cannot be opened.", key_file.display());
        }
    } else {
        println!("  Secret key file: SAM_SECRET_KEY_FILE is not set, so E-Mail passwords cannot be saved. Set it and run setup again to make the key.");
    }
    let store = connect_checked().await?;
    println!("  Database: reached.");
    let sealed = store.migrate().await?;
    println!("  Database tables: up to date.{}", if sealed > 0 { format!(" Encrypted {sealed} stored E-Mail password(s).") } else { String::new() });
    match administrator_exists(&store).await? {
        Some(existing) => println!("  First administrator: already set up ({existing}). Nothing was changed; no password was read."),
        None => {
            let password = match password { Some(password) => password.map_err(Failure::Invalid)?, None => read_password(None, &arguments.administrator).map_err(Failure::Invalid)? };
            if create_first_administrator(&store, &arguments.administrator, password).await? {
                println!("  First administrator: made the account {} with the password you gave. Sign in with it from the desktop (File > Open Shared Project...).", arguments.administrator);
            } else {
                println!("  First administrator: another administrator was made at the same moment. Nothing was changed.");
            }
        }
    }
    if let Some(note) = ensure_backup_schedule(&store).await? { println!("  Backups: {note}"); }
    let left = what_is_left();
    println!("Ready: the database and the first administrator.");
    println!("Still to do:");
    for item in &left { println!("  - {item}"); }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// check-settings
// ---------------------------------------------------------------------------------------------------------------

/// The value shown for a setting: the password inside a connection string is hidden.
pub(crate) fn shown(name: &str, value: &str) -> String {
    if name != "SAM_DATABASE_URL" { return value.to_string(); }
    match (value.find("://"), value.rfind('@')) {
        (Some(scheme), Some(at)) if at > scheme + 3 => {
            let credentials = &value[scheme + 3..at];
            let user = credentials.split(':').next().unwrap_or("");
            format!("{}{user}:*****{}", &value[..scheme + 3], &value[at..])
        }
        _ => value.to_string(),
    }
}

/// A plain-words problem with `SAM_XER_EXPORT_DATE`, for `sam-server check-settings` and `serve` (one check for both, as for the
/// time zone); `None` when it is not set or is a date written YYYY-MM-DD.
pub(crate) fn export_date_problem() -> Option<String> {
    export_date_problem_of(&settings::var("SAM_XER_EXPORT_DATE")?)
}

/// A plain-words problem with `SAM_XER_EXPORT_CURRENCY`: a three-letter uppercase code such as USD, the rule the XER
/// export itself applies; `None` when it is not set or is one.
pub(crate) fn export_currency_problem() -> Option<String> {
    export_currency_problem_of(&settings::var("SAM_XER_EXPORT_CURRENCY")?)
}

fn export_currency_problem_of(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    let valid = value.len() == 3 && value.bytes().all(|c| c.is_ascii_uppercase());
    (!valid).then(|| format!("SAM_XER_EXPORT_CURRENCY must be a three-letter uppercase currency code such as USD; {value:?} is not."))
}

fn export_date_problem_of(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    let valid = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok_and(|date| date.format("%Y-%m-%d").to_string() == value);
    (!valid).then(|| format!("SAM_XER_EXPORT_DATE must be a date written YYYY-MM-DD (for example 2027-03-01); {value:?} is not a date."))
}

/// `sam-server check-settings`: lists every setting in force and where it comes from, and checks what can be checked
/// without a database (the listener, the certificate and key, the secret key, the backup settings).
pub(crate) async fn check_settings() -> Result<(), Failure> {
    match settings::file_used() {
        Some(file) => println!("Settings file: {}", file.display()),
        None => println!("Settings file: none was found (looked for {}). Only the environment is used.", settings::default_path().display()),
    }
    for (name, _, _) in settings::SETTINGS {
        match settings::var(name) {
            Some(value) => println!("  {name} = {}   ({})", shown(name, &value), settings::source(name)),
            None => println!("  {name} is not set"),
        }
    }
    let mut problems = Vec::new();
    if settings::var("SAM_DATABASE_URL").is_none() { problems.push("SAM_DATABASE_URL is not set.".to_string()); }
    match crate::Listen::from_settings() {
        Ok(listen) => {
            if let Some((certificate, key)) = &listen.tls {
                if let Err(error) = axum_server::tls_rustls::RustlsConfig::from_pem_file(certificate, key).await {
                    problems.push(format!("The certificate {} and key {} could not be loaded for HTTPS: {error}. Both must be PEM files and the key must belong to the certificate.", certificate.display(), key.display()));
                }
            }
        }
        Err(error) => problems.push(error.to_string()),
    }
    if let Err(error) = crate::sealing::SecretKey::from_env() { problems.push(error.to_string()); }
    let mut secret_files: Vec<(&str, PathBuf)> = Vec::new();
    for (name, what) in [("SAM_TLS_KEY_PEM", "The private key file"), ("SAM_SECRET_KEY_FILE", "The secret key file")] {
        if let Some(file) = settings::var_os(name) { secret_files.push((what, PathBuf::from(file))); }
    }
    for (what, file) in &secret_files {
        if let Some(problem) = open_secret_file_problem(what, file) { problems.push(problem); }
    }
    if let Some(problem) = export_date_problem() { problems.push(problem); }
    if let Some(problem) = export_currency_problem() { problems.push(problem); }
    if let Some(at) = settings::var("SAM_BACKUP_AT") {
        if let Err(error) = parse_backup_at(&at) { problems.push(error); }
        if settings::var_os("SAM_BACKUP_DIR").is_none() { problems.push("SAM_BACKUP_AT is set but SAM_BACKUP_DIR is not.".into()); }
    }
    if let Some(keep) = settings::var("SAM_BACKUP_KEEP") {
        if keep.trim().parse::<usize>().ok().filter(|k| *k >= 1).is_none() { problems.push(format!("SAM_BACKUP_KEEP must be a whole number of 1 or more, not {keep:?}.")); }
    }
    if let Some(tick) = settings::var("SAM_JOB_TICK_MS") {
        if tick.trim().parse::<u64>().is_err() { problems.push(format!("SAM_JOB_TICK_MS must be a whole number of milliseconds, not {tick:?}.")); }
    }
    // The time zone is only known to the database (its list of names), so a set SAM_JOB_TIME_ZONE is checked with the same
    // function `serve` uses; when the database cannot be asked, the check says so instead of calling the zone good.
    let mut zone_unchecked = false;
    if settings::var_os("SAM_JOB_TIME_ZONE").is_some() && settings::var("SAM_DATABASE_URL").is_some() {
        match crate::configured_store() {
            Ok(store) => match crate::jobs::check_server_zone(&store).await {
                Ok(_) => {}
                Err(error) if matches!(error, Failure::Invalid(_)) => problems.push(error.to_string()),
                Err(_) => zone_unchecked = true,
            },
            Err(_) => zone_unchecked = true,
        }
    }
    if problems.is_empty() {
        if zone_unchecked {
            println!("The settings are consistent. SAM_JOB_TIME_ZONE could not be checked because the database could not be reached; start the server (or run check-settings again once the database is up) to confirm it. (Everything else was checked without connecting to the database.)");
        } else if settings::var_os("SAM_JOB_TIME_ZONE").is_some() {
            println!("The settings are consistent, and the database knows the time zone in SAM_JOB_TIME_ZONE.");
        } else {
            println!("The settings are consistent. (This check does not connect to the database.)");
        }
        Ok(())
    } else {
        Err(invalid(format!("Problems found:\n  - {}", problems.join("\n  - "))))
    }
}

/// The one command that limits a secret file to its owner and the server (the same lock-down the program gives the
/// files it makes itself).
pub(crate) fn lock_down_command(file: &Path) -> String {
    if cfg!(windows) {
        format!("icacls \"{}\" /inheritance:r /grant:r \"SYSTEM:F\" \"Administrators:F\" \"NT AUTHORITY\\LOCAL SERVICE:R\"", file.display())
    } else {
        format!("chmod 600 \"{}\"   (if the server runs as another user: chown THAT-USER \"{}\" first, or chmod 640 with the server's group)", file.display(), file.display())
    }
}

/// A plain-words problem when a secret file that exists can be read or changed by other users; None when it is fine,
/// does not exist yet (another check says so) or cannot be examined.
pub(crate) fn open_secret_file_problem(what: &str, file: &Path) -> Option<String> {
    let who = sam_service_host::readable_by_others(file).ok()?;
    if who.is_empty() { return None; }
    Some(format!("{what} {} can be read by {}. It holds secrets, so only the server and the administrators should be able to. Fix it with:  {}", file.display(), who.join(", "), lock_down_command(file)))
}

// ---------------------------------------------------------------------------------------------------------------
// new-certificate
// ---------------------------------------------------------------------------------------------------------------

/// A self-signed certificate for the host names (or IP addresses) and its private key, as PEM text. Valid for one year
/// from yesterday. For a trial only.
pub(crate) fn self_signed_pem(hosts: &[&str], now_seconds: u64) -> Result<(String, String), String> {
    use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, Ia5String, KeyPair, SanType};
    if hosts.is_empty() { return Err("Give at least one host name or IP address the certificate is for, for example: sam-server new-certificate cert.pem key.pem sam.example.com 10.0.0.5".into()); }
    let mut names = Vec::new();
    for host in hosts {
        let name = host.trim();
        if name.is_empty() || name.contains(char::is_whitespace) { return Err(format!("{host:?} is not a host name or IP address.")); }
        names.push(match name.parse::<std::net::IpAddr>() {
            Ok(ip) => SanType::IpAddress(ip),
            Err(_) => SanType::DnsName(Ia5String::try_from(name.to_string()).map_err(|_| format!("{name:?} is not a host name or IP address."))?),
        });
    }
    let ymd = |seconds: u64| -> (i32, u8, u8) {
        let (date, _) = logging::utc_parts(seconds);
        let mut parts = date.split('-').map(|part| part.parse::<i32>().unwrap_or(1));
        (parts.next().unwrap_or(2026), parts.next().unwrap_or(1) as u8, parts.next().unwrap_or(1) as u8)
    };
    let (start, end) = (ymd(now_seconds.saturating_sub(86_400)), ymd(now_seconds + 365 * 86_400));
    let mut params = CertificateParams::default();
    params.subject_alt_names = names;
    params.distinguished_name.push(DnType::CommonName, hosts[0].trim().to_string());
    params.distinguished_name.push(DnType::OrganizationName, "SAM Scheduler Server (self-signed, trial)".to_string());
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.not_before = rcgen::date_time_ymd(start.0, start.1, start.2);
    params.not_after = rcgen::date_time_ymd(end.0, end.1, end.2);
    let key = KeyPair::generate().map_err(|error| format!("SAM could not make a key pair: {error}"))?;
    let certificate = params.self_signed(&key).map_err(|error| format!("SAM could not make the certificate: {error}"))?;
    Ok((certificate.pem(), key.serialize_pem()))
}

fn write_new(path: &Path, text: &str, private: bool) -> Result<(), String> {
    if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty() && !folder.exists()) {
        fs::create_dir_all(folder).map_err(|error| format!("The folder {} for {} does not exist and could not be made: {error}", folder.display(), path.display()))?;
    }
    // The shared safe writer (sam_domain::safe_files): a temporary name beside the file, then the final name; an existing file is
    // never replaced. A private file is made already locked down (see sam_service_host::create_new_private): no moment where
    // other users can read it, and the final name is the same file.
    if private {
        sam_domain::safe_files::write_new_with(path, text.as_bytes(), sam_service_host::create_new_private)
    } else {
        sam_domain::safe_files::write_new(path, text.as_bytes())
    }
}

/// `sam-server new-certificate CERT.pem KEY.pem HOST...`
pub(crate) fn new_certificate(certificate: &Path, key: &Path, hosts: &[&str]) -> Result<(), Failure> {
    if certificate == key { return Err(invalid("The certificate file and the key file must be two different files.")); }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (certificate_pem, key_pem) = self_signed_pem(hosts, now).map_err(Failure::Invalid)?;
    write_new(certificate, &certificate_pem, false).map_err(Failure::Invalid)?;
    if let Err(error) = write_new(key, &key_pem, true) {
        let _ = fs::remove_file(certificate);
        return Err(Failure::Invalid(error));
    }
    println!("Wrote a self-signed certificate to {} and its private key to {}, for: {}.", certificate.display(), key.display(), hosts.join(", "));
    println!("It is valid for one year and is for a TRIAL only. A company should use a certificate from its own certificate authority (or a public one) instead.");
    println!("To use it: set SAM_TLS_CERT_PEM and SAM_TLS_KEY_PEM to these two files. The key file was made locked down: only administrators, the account that ran this command and the service account can read it. See it with icacls (Windows) or ls -l (Linux).");
    println!("Each desktop must trust the certificate: install {} in the computer's Trusted Root Certification Authorities store (Windows: certutil -addstore -f Root FILE, from an administrator prompt).", certificate.display());
    Ok(())
}

#[cfg(test)]
mod password_file_tests {
    use super::{read_password, typed_password};

    /// A password file saved with a UTF-8 byte-order mark (Windows PowerShell 5.1 -Encoding UTF8), with Windows line ends, a
    /// plain line end or none, gives the password as typed.
    #[test]
    fn a_byte_order_mark_is_not_part_of_the_password() {
        let file = std::env::temp_dir().join(format!("sam-server-password-bom-{}.txt", std::process::id()));
        for (bytes, label) in [(&b"\xff\xfeB\0o\0m\0A\0d\0m\0i\0n\0P\0a\0s\0s\0w\0o\0r\0d\0-\0R\03\0-\0l\0o\0n\0g\0\r\0\n\0"[..], "UTF-16 with BOM and CRLF"), (&b"\xef\xbb\xbfBomAdminPassword-R3-long\r\n"[..], "BOM and CRLF"), (b"\xef\xbb\xbfBomAdminPassword-R3-long", "BOM, no line end"), (b"BomAdminPassword-R3-long\n", "no BOM")] {
            std::fs::write(&file, bytes).unwrap();
            assert_eq!(read_password(Some(&file), "admin").unwrap(), "BomAdminPassword-R3-long", "{label}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    /// A password file that is missing, too short or empty is refused in words (setup reads it only when a first
    #[test]
    fn a_missing_short_or_empty_password_file_is_refused_in_words() {
        let dir = std::env::temp_dir().join(format!("sam-server-password-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.txt");
        assert!(read_password(Some(&missing), "admin").unwrap_err().contains("could not be read"));
        let short = dir.join("short.txt");
        std::fs::write(&short, b"too short\n").unwrap();
        assert!(read_password(Some(&short), "admin").unwrap_err().contains("at least 15 characters"));
        let empty = dir.join("empty.txt");
        std::fs::write(&empty, b"\n").unwrap();
        assert!(read_password(Some(&empty), "admin").unwrap_err().contains("password is empty"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_typed_password_is_asked_for_twice_and_a_slip_is_asked_again() {
        let answers = |typed: &[&str]| {
            let (mut typed, mut asked) = (typed.iter().map(ToString::to_string).collect::<std::collections::VecDeque<_>>(), Vec::new());
            let got = typed_password("maria", |prompt| { asked.push(prompt.to_owned()); Ok(typed.pop_front().expect("no more questions than answers")) });
            (got, asked)
        };
        let good = "a password of one's own";
        let (got, asked) = answers(&[good, good]);
        assert_eq!((got.as_deref(), asked.len()), (Ok(good), 2));
        assert!(asked[0].contains("maria"), "{asked:?}");
        assert_eq!(answers(&["too short", good, "a passwort of one's own", good, good]).0.as_deref(), Ok(good));
        assert!(answers(&[good, "", good, "b", good, "c"]).0.unwrap_err().contains("not the same"), "three tries");
        assert!(answers(&["", "", ""]).0.unwrap_err().contains("empty"));
    }
}

#[cfg(test)]
mod export_date_tests {
    use super::{export_currency_problem_of, export_date_problem_of};

    /// Round 6: SAM_XER_EXPORT_CURRENCY is checked with the date, for `check-settings` and `serve` alike.
    #[test]
    fn a_bad_xer_export_currency_is_a_problem_and_a_good_one_is_not() {
        for good in ["", "USD", "EUR"] {
            assert_eq!(export_currency_problem_of(good), None, "{good:?}");
        }
        for bad in ["usd", "USDX", "12", "US D", "US", "\u{00c9}UR"] {
            let problem = export_currency_problem_of(bad).unwrap_or_default();
            assert!(problem.contains("SAM_XER_EXPORT_CURRENCY") && problem.contains("USD"), "{bad:?}: {problem}");
        }
    }

    #[test]
    fn a_bad_xer_export_date_is_a_problem_and_a_good_one_is_not() {
        for good in ["", "2027-03-01", "2028-02-29"] {
            assert_eq!(export_date_problem_of(good), None, "{good:?}");
        }
        for bad in ["notadate", "2027-02-30", "2027-3-1", "01/03/2027", "2027-03-01 "] {
            let problem = export_date_problem_of(bad).unwrap_or_default();
            assert!(problem.contains("SAM_XER_EXPORT_DATE") && problem.contains("YYYY-MM-DD"), "{bad:?}: {problem}");
        }
    }
}
