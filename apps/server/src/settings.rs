//! The server's settings file (r25-server-setup). Plain `NAME=value` lines with the same names as the environment
//! variables the server has always read, `#` comments, and a variable set in the process environment wins over the
//! file. `sam-server --config FILE COMMAND` names the file; without it the default file is read when it exists
//! (`%ProgramData%\SAM Scheduler Server\server.conf` on Windows, `/etc/sam-server/server.conf` elsewhere).
//! Every place that used to read an environment variable now asks this module, so every command sees the file.
use std::{collections::BTreeMap, ffi::OsString, path::{Path, PathBuf}, sync::OnceLock};

/// Every setting the server reads: its name, what it does in plain words, and whether it names a file or folder
/// (a relative path in the file is taken relative to the folder the file is in).
pub(crate) const SETTINGS: &[(&str, &str, bool)] = &[
    ("SAM_DATABASE_URL", "How the server reaches PostgreSQL, for example postgres://sam_server:PASSWORD@127.0.0.1:5432/sam. The database must be on this computer (a loopback address such as 127.0.0.1).", false),
    ("SAM_LISTEN", "The address and port the server listens on, for example 0.0.0.0:8443. The default is 127.0.0.1:8080 (this computer only, no encryption).", false),
    ("SAM_TLS_CERT_PEM", "The certificate file (PEM) for HTTPS. Required with SAM_TLS_KEY_PEM when the server listens beyond this computer.", true),
    ("SAM_TLS_KEY_PEM", "The private key file (PEM) that belongs to the certificate.", true),
    ("SAM_SECRET_KEY_FILE", "A file holding the key that encrypts stored secrets (the E-Mail passwords). setup creates it when it does not exist yet.", true),
    ("SAM_BACKUP_DIR", "The folder the nightly backup writes into. Without it no backup can run.", true),
    ("SAM_BACKUP_AT", "The time of day the nightly backup runs, written HH:MM in the 24-hour clock (for example 02:00), in the SAM_JOB_TIME_ZONE zone. The server creates and keeps the job \"nightly-backup\" for it.", false),
    ("SAM_BACKUP_KEEP", "How many backups to keep in each backup folder (a whole number of 1 or more). Older ones are removed after each backup.", false),
    ("SAM_BACKUP_COPY_DIR", "A second folder (another disk or a mounted share) each finished backup is copied to and checked.", true),
    ("SAM_JOB_TIME_ZONE", "The time zone the scheduled jobs use, an IANA name such as America/Toronto. Without it the database's own time zone is used.", false),
    ("SAM_JOB_TICK_MS", "How often the job runner looks for due jobs, in milliseconds. The default 1000 is right for almost every server.", false),
    ("SAM_XER_EXPORT_DIR", "The folder the scheduled XER export job writes into.", true),
    ("SAM_XER_EXPORT_DATE", "The date the scheduled XER export is made as of.", false),
    ("SAM_XER_EXPORT_CURRENCY", "The currency the scheduled XER export is made in.", false),
    ("SAM_REPORT_EXPORT_DIR", "The folder the scheduled report export job writes into.", true),
    ("SAM_MAX_EDITORS", "The most editor accounts this server allows (a whole number, 0 or more). Without it there is no limit. Accounts named in SAM_SEAT_EXEMPT are not counted. A lower number does not remove anyone; it only stops new editors.", false),
    ("SAM_SEAT_EXEMPT", "Account names, separated by commas, that do not count toward SAM_MAX_EDITORS (for example a service account that only manages accounts).", false),
    ("SAM_TEAM_ACCESS", "Set to on to let every account open every project: an editor seat can change them, a viewer seat can only look. A role given on purpose still wins. Without it an account opens only the projects it was given a role on.", false),
    ("SAM_ADMINISTRATORS_OPEN_ALL", "Set to on to let every administrator open every project while the others open only the ones they made or were given. It changes nothing while SAM_TEAM_ACCESS is on.", false),
    ("SAM_DOOR", "Only where something else starts the server for the first visitor and stops it when nobody is there, such as a systemd socket: the address visitors come to. While the server brings projects in, it opens a connection there once a minute, so that it is not stopped in the middle.", false),
    ("SAM_EDITORS_ADD_PROJECTS", "Set to on to let every editor seat make projects and bring them in from files. Without it only an administrator does (and an EPS manager in its own EPS). Replacing or deleting a project stays with the administrators.", false),
    ("SAM_CLASS", "For the server of a class: the name of the school and of the course with | between them, for example Riverside College | Project Planning. Its administrators are the teachers and open every project, the students do the exercises, and the parts for companies (approvals, crews over all jobs, the client's page, tables for Excel) are off. Leave it out on a company's server.", false),
    ("SAM_SHARE_OUTSIDE", "Set to on to let projects be shared with people who have no account on this server: by email address (they sign in with Sam&Sain Cloud, so SAM_CLOUD_SIGNIN_KEYS is needed) and by a link anyone can open. Without it a project is shared only with accounts on this server.", false),
    ("SAM_CLOUD_SIGNIN_KEYS", "The public key of the Sam&Sain Cloud site that may sign people in to this server (64 hexadecimal characters; two, separated by a comma, while the site changes its key). Without it only this server's own sign-in works. Servers run by Sam&Sain Cloud set it.", false),
    ("SAM_CLOUD_SIGNIN_ADDRESS", "This server's own address, for example https://acme.cloud.samandsain.com. A sign-in made for any other address is refused. Required with SAM_CLOUD_SIGNIN_KEYS.", false),
    ("SAM_CLOUD_SIGNIN_SITE", "The address of the cloud site. The default is https://cloud.samandsain.com.", false),
    ("SAM_TRUSTED_PROXY", "Set to loopback when a web server on this same computer passes requests to this server (a reverse proxy that does HTTPS). The server then reads the sign-in address from the proxy's X-Forwarded-For header, only for connections that come from this computer. Without it that header is ignored.", false),
    ("SAM_WEB_DIR", "The folder that holds SAM's browser app (its index.html and the files it loads). When it is set, the server also serves the browser app at its own address: index.html at / and the other files at /web/. Without it the server serves the API only.", true),
    ("SAM_LOG_DIR", "A folder the server also writes its log into, one file a day (the newest 30 are kept). The Windows service uses %ProgramData%\\SAM Scheduler Server\\logs when this is not set.", true),
];

static FILE_VALUES: OnceLock<BTreeMap<String, String>> = OnceLock::new();
static FILE_USED: OnceLock<Option<PathBuf>> = OnceLock::new();

/// The settings file used when `--config` is not given.
pub(crate) fn default_path() -> PathBuf {
    if cfg!(windows) {
        let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        base.join("SAM Scheduler Server").join("server.conf")
    } else {
        PathBuf::from("/etc/sam-server/server.conf")
    }
}

/// The text of a settings file as name and value pairs. `origin` names the file in the messages.
pub(crate) fn parse(text: &str, origin: &str) -> Result<BTreeMap<String, String>, String> {
    let mut found = BTreeMap::new();
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let line = raw.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let Some((name, value)) = line.split_once('=') else {
            return Err(format!("Line {number} of {origin} is \"{line}\". Each line is NAME=value, or starts with # to be a comment."));
        };
        let name = name.trim();
        if !SETTINGS.iter().any(|(known, _, _)| *known == name) {
            let names: Vec<&str> = SETTINGS.iter().map(|(known, _, _)| *known).collect();
            return Err(format!("Line {number} of {origin} names \"{name}\", which is not a setting this server knows. The settings are: {}. (Check the spelling, and that the line is not meant to be a # comment.)", names.join(", ")));
        }
        let mut value = value.trim();
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') { value = &value[1..value.len() - 1]; }
        if found.contains_key(name) {
            return Err(format!("Line {number} of {origin} sets {name} a second time. Keep one line for each setting."));
        }
        // An empty value means the setting is not set, so the example file can list every name.
        if !value.is_empty() { found.insert(name.to_string(), value.to_string()); }
    }
    Ok(found)
}

/// The value of `name`: the process environment first, then the settings file's value (None when neither has it).
pub(crate) fn resolve(file: &BTreeMap<String, String>, name: &str, environment: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    environment(name).filter(|value| !value.is_empty()).or_else(|| file.get(name).map(OsString::from))
}

/// Reads the settings file and keeps it for the rest of the run. `explicit` is the `--config` file, which must
/// exist; without it the default file is read when it exists. Returns the file that was read, if any.
pub(crate) fn load(explicit: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let (path, required) = match explicit {
        Some(path) => (path.to_path_buf(), true),
        None => (default_path(), false),
    };
    let mut values = BTreeMap::new();
    let mut used = None;
    if path.is_file() {
        let text = std::fs::read_to_string(&path).map_err(|error| format!("The settings file {} could not be read: {error}", path.display()))?;
        values = parse(&text, &path.display().to_string())?;
        let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
        for (name, value) in values.iter_mut() {
            if SETTINGS.iter().any(|(known, _, is_path)| known == &name.as_str() && *is_path) && Path::new(value.as_str()).is_relative() {
                *value = folder.join(&value).display().to_string();
            }
        }
        used = Some(path);
    } else if required {
        return Err(format!("The settings file {} does not exist. Check the path given after --config.", path.display()));
    }
    let _ = FILE_VALUES.set(values);
    let _ = FILE_USED.set(used.clone());
    Ok(used)
}

/// The settings file that was read, if any.
pub(crate) fn file_used() -> Option<&'static Path> {
    FILE_USED.get().and_then(|used| used.as_deref())
}

pub(crate) fn var_os(name: &str) -> Option<OsString> {
    static EMPTY: BTreeMap<String, String> = BTreeMap::new();
    resolve(FILE_VALUES.get().unwrap_or(&EMPTY), name, |n| std::env::var_os(n))
}

pub(crate) fn var(name: &str) -> Option<String> {
    var_os(name).and_then(|value| value.into_string().ok())
}

/// Where a setting's value comes from, for `show-settings`.
pub(crate) fn source(name: &str) -> &'static str {
    if std::env::var_os(name).is_some_and(|v| !v.is_empty()) { "environment" }
    else if FILE_VALUES.get().is_some_and(|values| values.contains_key(name)) { "settings file" }
    else { "not set" }
}
