//! Database Configuration: SAM's counterpart of the standard Database Configuration
//! (the standard.Launcher.DBConfig.exe and its PrmBootStrapV2.xml). The screens, fields, defaults and order are the standard;
//!
//! - [`Book`]: the database aliases, kept per Windows user in %LOCALAPPDATA%\Sam Scheduler\databases.json.
//! - [`Driver`] types, offered only when installed ([`installed_drivers`], the installer's Drivers branch).
//! - The standard connection strings: [`parse_sql_server`] (`server,port/database`, `server\instance/database`) and
//!   [`parse_vendor`] (`//server:port/service`, or a TNSNAMES name).
//! - [`NewStandalone`]: the new standalone database's Login Name, Personal Name, password, Base Currency, File Name
//!   and Load sample data, with the standard defaults, checked by Test and created by [`create_standalone`].
//! - The standalone login, kept in the workspace ([`Workspace::standalone_login`], [`Workspace::verify_standalone_login`]).
//!
//! Passwords are never written as plain text: the standalone password is kept only as a PBKDF2-HMAC-SHA256 verifier
//! (the scheme of SAM's server accounts), and a public login password is sealed by Windows DPAPI for the current
//! Windows user ([`Sealed`]) before it reaches the alias file. Debug output never shows either.
use crate::{Workspace, error};
use base64::Engine as _;
use ring::{
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{OpenFlags, OptionalExtension, params};
use sam_domain::currencies::{Change, Currency, Dictionary};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    num::NonZeroU32,
    path::{Path, PathBuf},
};

/// The standard default standalone alias (G-SA page 9), used for the database earlier SAM versions opened.
pub const DEFAULT_ALIAS: &str = "PMDB";
/// The new standalone file's default name, as the standard CompatStandalone.db (G-SA page 18).
pub const DEFAULT_FILE_NAME: &str = "SAMStandalone.db";
const BOOK_VERSION: u32 = 1;
const ALGORITHM: &str = "pbkdf2-hmac-sha256";
const ITERATIONS: u32 = 600_000;
const MAX_PASSWORD_BYTES: usize = 1024;

/// The standard driver types, in SAM's words (the standard behaviour: Standalone (SQLite), Microsoft SQL Server/SQL Express, the database; SAM has
/// no cloud service).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Driver {
    Standalone,
    SqlServer,
}

impl Driver {
    pub const ALL: [Driver; 2] = [Driver::Standalone, Driver::SqlServer];

    pub fn label(self) -> &'static str {
        match self {
            Driver::Standalone => "SAM Standalone (SQLite)",
            Driver::SqlServer => "Microsoft SQL Server/SQL Express",
        }
    }

    /// The marker file the installer's Drivers feature puts in `<install folder>\drivers`.
    pub fn marker(self) -> &'static str {
        match self {
            Driver::Standalone => "sqlite.driver",
            Driver::SqlServer => "sqlserver.driver",
        }
    }
}

/// The driver types this installation offers (the standard behaviour: clearing a driver in the installer's Drivers branch removes it from
/// Database Configuration). A missing `drivers` folder, as in a developer or ZIP build, offers every type.
pub fn installed_drivers(exe_dir: &Path) -> Vec<Driver> {
    let folder = exe_dir.join("drivers");
    if !folder.is_dir() {
        return Driver::ALL.to_vec();
    }
    Driver::ALL.into_iter().filter(|driver| folder.join(driver.marker()).is_file()).collect()
}

/// A secret sealed by Windows DPAPI for the current Windows user, as base64. Only the user who sealed it, on this
/// computer, can open it. Debug output shows only whether one is kept.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sealed(String);

impl fmt::Debug for Sealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "Sealed(none)" } else { "Sealed(kept)" })
    }
}

impl Sealed {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn seal(secret: &str) -> Result<Self, String> {
        if secret.is_empty() {
            return Ok(Self::default());
        }
        let sealed = dpapi("seal", secret)?;
        base64::engine::general_purpose::STANDARD.decode(sealed.trim()).map_err(|_| dpapi_error())?;
        Ok(Self(sealed.trim().to_owned()))
    }

    pub fn unseal(&self) -> Result<String, String> {
        if self.0.is_empty() {
            return Ok(String::new());
        }
        dpapi("unseal", &self.0)
    }
}

fn dpapi_error() -> String {
    "The password could not be sealed or opened with this Windows account's protection (DPAPI).".into()
}

/// DPAPI through Windows PowerShell, as SAM's sign-in store does (crates/lan-client/src/sign_in_store.rs): the secret
/// travels on standard input only, never on a command line, in an environment variable or in a file.
#[cfg(windows)]
fn dpapi(operation: &str, input: &str) -> Result<String, String> {
    use std::{io::Write, os::windows::process::CommandExt, process::{Command, Stdio}};
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
$entropy = [Text.Encoding]::UTF8.GetBytes('SAM Scheduler Database Configuration')
$user = [Security.Cryptography.DataProtectionScope]::CurrentUser
$text = [Console]::In.ReadToEnd()
if ($env:SAM_DPAPI_OPERATION -eq 'seal') {
    $sealed = [Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes($text), $entropy, $user)
    [Console]::Write([Convert]::ToBase64String($sealed))
} else {
    $plain = [Security.Cryptography.ProtectedData]::Unprotect([Convert]::FromBase64String($text), $entropy, $user)
    [Console]::Out.Write([Text.Encoding]::UTF8.GetString($plain))
}
"#;
    let windows = std::env::var_os("SystemRoot").ok_or_else(dpapi_error)?;
    let powershell = PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(powershell)
.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
.env("SAM_DPAPI_OPERATION", operation)
.creation_flags(0x08000000)
.stdin(Stdio::piped())
.stdout(Stdio::piped())
.stderr(Stdio::null())
.spawn()
.map_err(|_| dpapi_error())?;
    child.stdin.take().ok_or_else(dpapi_error)?.write_all(input.as_bytes()).map_err(|_| dpapi_error())?;
    let output = child.wait_with_output().map_err(|_| dpapi_error())?;
    if !output.status.success() {
        return Err(dpapi_error());
    }
    String::from_utf8(output.stdout).map_err(|_| dpapi_error())
}

#[cfg(not(windows))]
fn dpapi(_operation: &str, _input: &str) -> Result<String, String> {
    Err("Keeping a public login password needs Windows (DPAPI). Leave the password blank on this platform.".into())
}

/// The standard Keystore section (SQL Server and the database): the default database keystore, or a key file and key name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keystore {
    pub use_default: bool,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub key_name: String,
}

impl Default for Keystore {
    fn default() -> Self {
        Self { use_default: true, file: String::new(), key_name: String::new() }
    }
}

fn default_group() -> u32 {
    1
}

fn is_default_group(group: &u32) -> bool {
    *group == 1
}

/// One database alias (the standard behaviour: one PrmBootStrapV2.xml database entry).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alias {
    pub name: String,
    pub driver: Driver,
    /// Standalone: the database file. SQL Server: `server,port/database` or `server\instance/database`. the database:
    /// `//server:port/service` or a TNSNAMES name.
    pub connection: String,
    #[serde(default)]
    pub project_checker: bool,
    #[serde(default)]
    pub sql_logging: bool,
    #[serde(default)]
    pub keystore: Keystore,
    #[serde(default)]
    pub public_user: String,
    #[serde(default)]
    pub public_password: Sealed,
    #[serde(default = "default_group", skip_serializing_if = "is_default_group")]
    pub public_group_id: u32,
}

impl Alias {
    pub fn standalone(name: &str, file: &Path) -> Self {
        Self {
            name: name.into(),
            driver: Driver::Standalone,
            connection: file.display().to_string(),
            project_checker: false,
            sql_logging: false,
            keystore: Keystore::default(),
            public_user: String::new(),
            public_password: Sealed::default(),
            public_group_id: 1,
        }
    }

    pub fn check(&self) -> Result<(), String> {
        check_alias_name(&self.name)?;
        match self.driver {
            Driver::Standalone => {
                if self.connection.trim().is_empty() {
                    return Err("Enter the database File Name.".into());
                }
            }
            Driver::SqlServer => {
                parse_sql_server(&self.connection)?;
            }
        }
        if self.driver != Driver::Standalone {
            if self.public_user.trim().is_empty() {
                return Err("Enter the public login's user name.".into());
            }
            if self.public_group_id == 0 {
                return Err("The public group ID is a whole number from 1.".into());
            }
            if !self.keystore.use_default && self.keystore.file.trim().is_empty() {
                return Err("Choose the keystore file, or use the default database keystore.".into());
            }
        }
        Ok(())
    }
}

/// Alias names: 1 to 64 letters, digits, spaces, dots, underscores or hyphens, with no space at either end.
pub fn check_alias_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 || name.trim() != name
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c))
    {
        return Err("A Database Alias is 1 to 64 letters, digits, spaces, dots, underscores or hyphens.".into());
    }
    Ok(())
}

/// The aliases one Windows user has set up, and the one used last (the sign-in window's Database).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub version: u32,
    pub aliases: Vec<Alias>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// Driver types taken out for this user by the command line's /action=DeleteDriver (removes them from its
    /// bootstrap file).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_drivers: Vec<Driver>,
    /// /hidedbconfig=Yes: the sign-in window offers no way into Database Configuration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_configuration: bool,
}

impl Default for Book {
    fn default() -> Self {
        Self { version: BOOK_VERSION, aliases: Vec::new(), last: None, excluded_drivers: Vec::new(), hide_configuration: false }
    }
}

/// SAM's local data folder: %LOCALAPPDATA%\Sam Scheduler on Windows (the 0.1 Start-menu shortcut kept its workspace
/// there), the platform's own folder elsewhere (crate::platform).
pub fn sam_local_folder() -> Option<PathBuf> {
    crate::platform::local_folder()
}

/// The workspace SAM 0.1's Start-menu shortcut opened.
pub fn legacy_workspace() -> Option<PathBuf> {
    sam_local_folder().map(|folder| folder.join("workspaces").join("sam-scheduler.db"))
}

/// The new standalone database's suggested File Name: Documents\SAMStandalone.db, numbered when that file exists.
pub fn suggested_new_file() -> PathBuf {
    let folder = crate::platform::documents_folder().unwrap_or_default();
    let mut path = folder.join(DEFAULT_FILE_NAME);
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("SAMStandalone ({n}).db"));
        n += 1;
    }
    path
}

impl Book {
    pub fn default_path() -> Option<PathBuf> {
        sam_local_folder().map(|folder| folder.join("databases.json"))
    }

    /// The saved aliases; no file yet is an empty book.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read(path) {
            Ok(bytes) => sam_domain::text_input::text(&bytes).map_err(|e| format!("{}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let book: Book = serde_json::from_str(&text)
.map_err(|e| format!("The database aliases in {} could not be read: {e}", path.display()))?;
        if book.version != BOOK_VERSION {
            return Err(format!("{} was written by a newer SAM Scheduler (version {}).", path.display(), book.version));
        }
        book.check()?;
        Ok(book)
    }

    /// Write the aliases through a temporary file, so a failed write leaves the previous file whole.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.check()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(error)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(error)?;
        sam_domain::safe_files::write_replace(path, text.as_bytes())
    }

    pub fn check(&self) -> Result<(), String> {
        for (i, alias) in self.aliases.iter().enumerate() {
            alias.check().map_err(|e| format!("{}: {e}", alias.name))?;
            if self.aliases[..i].iter().any(|other| other.name.eq_ignore_ascii_case(&alias.name)) {
                return Err(format!("The Database Alias {} is used twice.", alias.name));
            }
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Alias> {
        self.aliases.iter().find(|alias| alias.name.eq_ignore_ascii_case(name))
    }

    /// Add an alias, or replace `replacing` (Modify, which may rename it). A name another alias uses is refused.
    pub fn upsert(&mut self, alias: Alias, replacing: Option<&str>) -> Result<(), String> {
        alias.check()?;
        let clash = self.aliases.iter().any(|other| {
            other.name.eq_ignore_ascii_case(&alias.name) && !replacing.is_some_and(|old| other.name.eq_ignore_ascii_case(old))
        });
        if clash {
            return Err(format!("The Database Alias {} is already used. Choose another name.", alias.name));
        }
        match replacing.and_then(|old| self.aliases.iter().position(|other| other.name.eq_ignore_ascii_case(old))) {
            Some(i) => {
                if self.last.as_deref().is_some_and(|last| last.eq_ignore_ascii_case(&self.aliases[i].name)) {
                    self.last = Some(alias.name.clone());
                }
                self.aliases[i] = alias;
            }
            None => self.aliases.push(alias),
        }
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.aliases.len();
        self.aliases.retain(|alias| !alias.name.eq_ignore_ascii_case(name));
        if self.last.as_deref().is_some_and(|last| last.eq_ignore_ascii_case(name)) {
            self.last = None;
        }
        self.aliases.len() != before
    }

    /// The alias the sign-in window shows first: the last one used, else the first.
    pub fn preferred(&self) -> Option<&Alias> {
        self.last.as_deref().and_then(|name| self.get(name)).or_else(|| self.aliases.first())
    }

    /// First run after an upgrade from SAM 0.1: an empty book takes the workspace 0.1 opened, under the standard default alias
    /// PMDB (likewise configures PMDB for a migrated standalone file, G-SA page 18). Returns whether it did.
    /// The driver types this user is offered: the installed ones less any DeleteDriver took out.
    pub fn offered_drivers(&self, exe_dir: &Path) -> Vec<Driver> {
        installed_drivers(exe_dir).into_iter().filter(|driver| !self.excluded_drivers.contains(driver)).collect()
    }

    pub fn adopt_legacy(&mut self, legacy: &Path) -> bool {
        if !self.aliases.is_empty() || !legacy.is_file() {
            return false;
        }
        self.aliases.push(Alias::standalone(DEFAULT_ALIAS, legacy));
        self.last = Some(DEFAULT_ALIAS.into());
        true
    }
}

/// A SQL Server Connection String in the standard form: `server,port/database`, `server\instance/database`, or
/// `server/database` for the default port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlServerTarget {
    pub host: String,
    pub port: Option<u16>,
    pub instance: Option<String>,
    pub database: String,
}

impl SqlServerTarget {
    /// The server for SAM's SQL Server reader, `host[:port]` (1433 when no port is given). A named instance is found
    /// through SQL Server Browser, as the SQL Server client the standard behaviour uses finds it ([`browser_port`]).
    pub fn server(&self) -> Result<String, String> {
        self.server_with(|host, instance| browser_port(host, instance, BROWSER_TIMEOUT))
    }

    fn server_with(&self, resolve: impl FnOnce(&str, &str) -> Result<u16, String>) -> Result<String, String> {
        match (self.port, &self.instance) {
            (Some(port), _) => Ok(format!("{}:{port}", self.host)),
            (None, Some(instance)) => Ok(format!("{}:{}", self.host, resolve(&self.host, instance)?)),
            (None, None) => Ok(self.host.clone()),
        }
    }
}

const BROWSER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// The TCP port of a named SQL Server instance, from the SQL Server Browser service on UDP 1434 of `host`: Microsoft's
/// SQL Server Resolution Protocol ([MC-SQLR]), CLNT_UCAST_INST request, SVR_RESP answer.
pub fn browser_port(host: &str, instance: &str, timeout: std::time::Duration) -> Result<u16, String> {
    use std::net::ToSocketAddrs;
    let address = (host, 1434)
.to_socket_addrs()
.map_err(|_| format!("The SQL Server host {host} could not be found."))?
.next()
.ok_or_else(|| format!("The SQL Server host {host} could not be found."))?;
    browser_port_at(address, instance, timeout)
}

fn browser_port_at(address: std::net::SocketAddr, instance: &str, timeout: std::time::Duration) -> Result<u16, String> {
    let unreachable = || {
        format!(
            "SQL Server Browser on {} did not answer for the instance {instance}. Start the SQL Server Browser service, or enter the instance's port (server,port/database).",
            address.ip()
)
    };
    let local = if address.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = std::net::UdpSocket::bind(local).map_err(|_| unreachable())?;
    socket.set_read_timeout(Some(timeout)).map_err(|_| unreachable())?;
    socket.connect(address).map_err(|_| unreachable())?;
    let mut request = vec![0x04];
    request.extend_from_slice(instance.as_bytes());
    request.push(0);
    socket.send(&request).map_err(|_| unreachable())?;
    let mut reply = vec![0u8; 65_535];
    let size = socket.recv(&mut reply).map_err(|_| unreachable())?;
    parse_browser_reply(&reply[..size], instance)
}

/// SVR_RESP: 0x05, a little-endian u16 size, then `ServerName;..;InstanceName;..;..;tcp;<port>;..;;` per instance.
pub fn parse_browser_reply(reply: &[u8], instance: &str) -> Result<u16, String> {
    let invalid = || "SQL Server Browser's answer could not be read.".to_owned();
    if reply.len() < 3 || reply[0] != 0x05 {
        return Err(invalid());
    }
    let size = usize::from(u16::from_le_bytes([reply[1], reply[2]]));
    let data = String::from_utf8_lossy(&reply[3..reply.len().min(3 + size)]);
    for record in data.split(";;") {
        let fields: Vec<&str> = record.split(';').collect();
        let value = |key: &str| {
            fields.chunks(2).find(|pair| pair[0].eq_ignore_ascii_case(key)).and_then(|pair| pair.get(1).copied())
        };
        if value("InstanceName").is_some_and(|name| name.eq_ignore_ascii_case(instance)) {
            return value("tcp")
.and_then(|port| port.parse::<u16>().ok())
.filter(|port| *port > 0)
.ok_or_else(|| format!("The SQL Server instance {instance} does not accept TCP connections. Turn TCP/IP on for it."));
        }
    }
    Err(format!("SQL Server Browser does not know the instance {instance}."))
}

fn name_part(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "._-$".contains(c))
}

pub fn parse_sql_server(text: &str) -> Result<SqlServerTarget, String> {
    const FORM: &str = "Enter the Connection String as server,port/database, or server\\instance/database for a named instance.";
    let text = text.trim();
    let (server, database) = text.rsplit_once('/').ok_or(FORM)?;
    if !name_part(database) {
        return Err(FORM.into());
    }
    let (host, port, instance) = if let Some((host, instance)) = server.split_once('\\') {
        if !name_part(instance) {
            return Err(FORM.into());
        }
        (host, None, Some(instance.to_owned()))
    } else if let Some((host, port)) = server.split_once(',') {
        let port: u16 = port.trim().parse().ok().filter(|port| *port > 0).ok_or("The port is a number from 1 to 65535.")?;
        (host, Some(port), None)
    } else {
        (server, None, None)
    };
    if !name_part(host) {
        return Err(FORM.into());
    }
    Ok(SqlServerTarget { host: host.into(), port, instance, database: database.into() })
}







/// Who may run Tools > Project Checker, as decides (help 26, Project Checker, page 453): on a
/// standalone (SQLite) database any user; on the database and SQL Server only when the alias's Enable Project Checker is on,
/// and then only Admin Superusers and Project Superusers (a Project Superuser for the projects they are superuser of).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Superuser {
    Admin,
    Project,
    Neither,
}

pub fn project_checker_available(driver: Driver, enabled: bool, superuser: Superuser) -> bool {
    match driver {
        Driver::Standalone => true,
        Driver::SqlServer => enabled && superuser != Superuser::Neither,
    }
}

impl Keystore {
    /// The command line's /keypath: `<Key Name>@<Key Store File Path>`, or empty for the default database keystore.
    pub fn from_keypath(value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.is_empty() {
            return Ok(Self::default());
        }
        let (key_name, file) = value
.split_once('@')
.filter(|(key, file)| !key.trim().is_empty() && !file.trim().is_empty())
.ok_or("Give /keypath as <Key Name>@<Key Store File Path>, or an empty value for the default database keystore.")?;
        Ok(Self { use_default: false, file: file.trim().to_owned(), key_name: key_name.trim().to_owned() })
    }
}


/// The new standalone database's entries (screens C and D). Debug output never shows the passwords.
#[derive(Clone, PartialEq, Eq)]
pub struct NewStandalone {
    pub login_name: String,
    pub personal_name: String,
    pub password: String,
    pub confirm: String,
    pub currency_abbreviation: String,
    pub currency_name: String,
    pub currency_symbol: String,
    pub file: String,
    pub load_sample: bool,
}

impl fmt::Debug for NewStandalone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewStandalone")
.field("login_name", &self.login_name)
.field("personal_name", &self.personal_name)
.field("currency", &self.currency_abbreviation)
.field("file", &self.file)
.field("load_sample", &self.load_sample)
.finish_non_exhaustive()
    }
}

impl Default for NewStandalone {
    /// The standard defaults: base currency USD, US Dollar, $ and Load sample data on (G-SA pages 14 and 15).
    fn default() -> Self {
        Self {
            login_name: String::new(),
            personal_name: String::new(),
            password: String::new(),
            confirm: String::new(),
            currency_abbreviation: "USD".into(),
            currency_name: "US Dollar".into(),
            currency_symbol: "$".into(),
            file: String::new(),
            load_sample: true,
        }
    }
}

fn check_login_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.len() > 255 || name.trim() != name || name.chars().any(char::is_control) {
        return Err("Enter a Login Name of up to 255 characters, with no space at either end.".into());
    }
    Ok(())
}

fn check_password(password: &str) -> Result<(), String> {
    if password.is_empty() {
        return Err("Enter the new password.".into());
    }
    if password.len() > MAX_PASSWORD_BYTES || password.chars().any(char::is_control) {
        return Err("The password is at most 1,024 bytes, with no control characters.".into());
    }
    Ok(())
}

impl NewStandalone {
    /// Screen C: Login Name, Personal Name, the password twice, and the Base Currency.
    pub fn check_login(&self) -> Result<(), String> {
        check_login_name(&self.login_name)?;
        if self.personal_name.len() > 255 || self.personal_name.chars().any(char::is_control) {
            return Err("The Personal Name is at most 255 characters.".into());
        }
        check_password(&self.password)?;
        if self.password != self.confirm {
            return Err("The new password and its confirmation are different.".into());
        }
        self.dictionary().validate()
    }

    /// The base currency as SAM's currency dictionary (Admin > Currencies), at exchange rate 1.
    pub fn dictionary(&self) -> Dictionary {
        let id = self.currency_abbreviation.trim();
        Dictionary {
            base: id.into(),
            currencies: vec![Currency::new(id, self.currency_name.trim(), self.currency_symbol.trim(), "1")],
            units: Vec::new(),
        }
    }

    /// Screen D: the File Name must be new, in a folder that exists or can be made.
    pub fn check_file(&self) -> Result<PathBuf, String> {
        let file = self.file.trim();
        if file.is_empty() {
            return Err("Enter the File Name of the new database.".into());
        }
        let path = PathBuf::from(file);
        if !path.is_absolute() {
            return Err("Enter the full File Name, with its drive and folder.".into());
        }
        if path.exists() {
            return Err(format!("{} already exists. Choose a new File Name, or add a connection to the existing database instead.", path.display()));
        }
        let parent = path.parent().ok_or("Enter the File Name with its folder.")?;
        let mut ancestor = parent;
        while !ancestor.exists() {
            ancestor = ancestor.parent().ok_or_else(|| format!("{} is not on a drive this computer has.", path.display()))?;
        }
        if !ancestor.is_dir() {
            return Err(format!("{} is a file, not a folder.", ancestor.display()));
        }
        Ok(path)
    }

    /// Test (the standard behaviour: Test, then Save when it passes): every entry is complete and the file can be created.
    pub fn test(&self) -> Result<String, String> {
        self.check_login()?;
        let path = self.check_file()?;
        Ok(format!("Test passed: a new standalone database can be created as {}.", path.display()))
    }
}

/// Save for a new standalone database: create the SAM workspace, its login and base currency. A failure removes the
/// half-made file. Sample projects are loaded by the caller (sam-commands' sample projects) into the returned workspace.
pub fn create_standalone(new: &NewStandalone) -> Result<Workspace, String> {
    new.check_login()?;
    let path = new.check_file()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut workspace = Workspace::create(&path)?;
    let filled = (|| {
        workspace.set_standalone_login(&new.login_name, &new.personal_name, &new.password)?;
        let dictionary = new.dictionary();
        if dictionary != Dictionary::default() {
            // A new workspace already holds the standard 17 currencies as revision 1 (Workspace::create): replace that saved dictionary.
            let expected_revision = workspace.currency_dictionary()?.revision;
            workspace.apply_currency_dictionary(Change { expected_revision, dictionary })?;
        }
        Ok::<(), String>(())
    })();
    if let Err(e) = filled {
        drop(workspace);
        remove_database_files(&path);
        return Err(e);
    }
    Ok(workspace)
}

/// The first start's database: a SAM workspace with no login, so SAM opens it without asking for one.
pub fn create_without_login(file: &str) -> Result<Workspace, String> {
    let path = NewStandalone { file: file.to_owned(), ..NewStandalone::default() }.check_file()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    Workspace::create(&path)
}

/// Remove a database file this configuration made and could not finish, with SQLite's side files.
pub fn remove_database_files(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(name));
    }
}

/// What an existing standalone database file is (screen D', Test).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StandaloneKind {
    /// A SAM Scheduler database: it opens in the main window.
    Sam { projects: usize, login: Option<String> },
    /// A standalone (SQLite) database: SAM reads it through Open Database.
    Compat,
}

pub fn inspect_standalone(path: &Path) -> Result<StandaloneKind, String> {
    if !path.is_file() {
        return Err(format!("{} does not exist. Browse to the existing database file.", path.display()));
    }
    if let Ok(workspace) = Workspace::open_read_only(path) {
        let projects = workspace.list()?.len();
        let login = workspace.standalone_login()?.map(|login| login.login_name);
        return Ok(StandaloneKind::Sam { projects, login });
    }
    let connection = rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
.map_err(|_| format!("{} is not a database SAM Scheduler can open.", path.display()))?;
    let compat_tables: i64 = connection
.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND upper(name) IN ('PROJECT','TASK','USERS','PROJWBS')",
            [],
            |row| row.get(0),
)
.map_err(|_| format!("{} is not a database SAM Scheduler can open.", path.display()))?;
    if compat_tables == 4 {
        Ok(StandaloneKind::Compat)
    } else {
        Err(format!("{} is neither a SAM Scheduler nor an enterprise standalone database.", path.display()))
    }
}

/// Test for an existing standalone database (screen D').
pub fn test_existing_standalone(path: &Path) -> Result<String, String> {
    Ok(match inspect_standalone(path)? {
        StandaloneKind::Sam { projects, login: Some(login) } => {
            format!("Test passed: SAM Scheduler standalone database with {projects} project(s); login {login}.")
        }
        StandaloneKind::Sam { projects, login: None } => {
            format!("Test passed: SAM Scheduler standalone database with {projects} project(s); it has no login yet and opens without a password.")
        }
        StandaloneKind::Compat => "Test passed: standalone database. SAM opens it read-only through Open Enterprise database.".into(),
    })
}

/// The standalone database's login (the standard behaviour: the standalone Admin Superuser).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandaloneLogin {
    pub login_name: String,
    pub personal_name: String,
}

/// The sign-in window's answer for a standalone database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    Accepted,
    Refused,
    /// A database made before SAM had logins (SAM 0.1): it opens without a password.
    NoLogin,
}

fn login_table_exists(connection: &rusqlite::Connection) -> Result<bool, String> {
    connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='standalone_login')", [], |row| row.get(0))
.map_err(error)
}

impl Workspace {
    pub fn standalone_login(&self) -> Result<Option<StandaloneLogin>, String> {
        if !login_table_exists(&self.connection)? {
            return Ok(None);
        }
        self.connection
.query_row("SELECT login_name, personal_name FROM standalone_login WHERE only_row=1", [], |row| {
                Ok(StandaloneLogin { login_name: row.get(0)?, personal_name: row.get(1)? })
            })
.optional()
.map_err(error)
    }

    /// Keep the login with a PBKDF2 verifier of the password; the password itself is never stored.
    pub fn set_standalone_login(&mut self, login_name: &str, personal_name: &str, password: &str) -> Result<(), String> {
        check_login_name(login_name)?;
        check_password(password)?;
        let mut salt = [0u8; 32];
        SystemRandom::new().fill(&mut salt).map_err(|_| "SAM could not make secure random bytes.".to_owned())?;
        let mut verifier = [0u8; 32];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(ITERATIONS).expect("non-zero"), &salt, password.as_bytes(), &mut verifier);
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS standalone_login (
                only_row INTEGER PRIMARY KEY CHECK (only_row=1),
                login_name TEXT NOT NULL,
                personal_name TEXT NOT NULL,
                algorithm TEXT NOT NULL,
                iterations INTEGER NOT NULL,
                salt BLOB NOT NULL,
                verifier BLOB NOT NULL
) STRICT;",
)
.map_err(error)?;
        tx.execute(
            "INSERT INTO standalone_login(only_row, login_name, personal_name, algorithm, iterations, salt, verifier)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(only_row) DO UPDATE SET login_name=excluded.login_name, personal_name=excluded.personal_name,
             algorithm=excluded.algorithm, iterations=excluded.iterations, salt=excluded.salt, verifier=excluded.verifier",
            params![login_name, personal_name.trim(), ALGORITHM, ITERATIONS as i64, salt.to_vec(), verifier.to_vec()],
)
.map_err(error)?;
        tx.commit().map_err(error)
    }

    /// The sign-in check: the Login Name ignores letter case, the password does not.
    pub fn verify_standalone_login(&self, login_name: &str, password: &str) -> Result<SignIn, String> {
        if !login_table_exists(&self.connection)? {
            return Ok(SignIn::NoLogin);
        }
        let stored: Option<(String, String, i64, Vec<u8>, Vec<u8>)> = self
.connection
.query_row(
                "SELECT login_name, algorithm, iterations, salt, verifier FROM standalone_login WHERE only_row=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
)
.optional()
.map_err(error)?;
        let Some((name, algorithm, iterations, salt, verifier)) = stored else {
            return Ok(SignIn::NoLogin);
        };
        let iterations = u32::try_from(iterations).ok().and_then(NonZeroU32::new);
        let Some(iterations) = iterations.filter(|_| algorithm == ALGORITHM && salt.len() == 32 && verifier.len() == 32) else {
            return Err("The database's login record is damaged. Set the login again in Database Configuration.".into());
        };
        let accepted = name.eq_ignore_ascii_case(login_name.trim())
            && pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, iterations, &salt, password.as_bytes(), &verifier).is_ok();
        Ok(if accepted { SignIn::Accepted } else { SignIn::Refused })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sam-dbconfig-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn new_entries(file: &Path) -> NewStandalone {
        NewStandalone {
            login_name: "admin".into(),
            personal_name: "Pat Planner".into(),
            password: "Correct horse 1".into(),
            confirm: "Correct horse 1".into(),
            file: file.display().to_string(),
..NewStandalone::default()
        }
    }

    #[test]
    fn defaults_are_reference() {
        let new = NewStandalone::default();
        assert_eq!((new.currency_abbreviation.as_str(), new.currency_name.as_str(), new.currency_symbol.as_str()), ("USD", "US Dollar", "$"));
        assert!(new.load_sample);
        assert_eq!(new.dictionary(), Dictionary::default(), "The standard default base currency is SAM's built-in dictionary");
        assert_eq!(Keystore::default(), Keystore { use_default: true, file: String::new(), key_name: String::new() });
    }

    #[test]
    fn sql_server_connection_strings_follow_compat() {
        let t = parse_sql_server("refserver.example.com,1433/PMDB").unwrap();
        assert_eq!((t.host.as_str(), t.port, t.instance.as_deref(), t.database.as_str()), ("refserver.example.com", Some(1433), None, "PMDB"));
        assert_eq!(t.server().unwrap(), "refserver.example.com:1433");
        let named = parse_sql_server(r"refserver\standard/PMDB").unwrap();
        assert_eq!(named.instance.as_deref(), Some("standard"));
        assert_eq!(named.server_with(|host, instance| { assert_eq!((host, instance), ("refserver", "standard")); Ok(50123) }).unwrap(), "refserver:50123");
        assert!(named.server_with(|_, _| Err("no browser".into())).is_err());
        assert_eq!(parse_sql_server("localhost/PMDB").unwrap().server().unwrap(), "localhost");
        for bad in ["", "refserver", "refserver,0/PMDB", "refserver,99999/PMDB", "compat server,1433/PMDB", "refserver,1433/", ",1433/PMDB"] {
            assert!(parse_sql_server(bad).is_err(), "{bad} should be refused");
        }
    }


    #[test]
    fn new_standalone_checks_its_entries() {
        let dir = scratch("checks");
        let file = dir.join("New.db");
        assert!(new_entries(&file).test().unwrap().starts_with("Test passed"));
        let mut new = new_entries(&file);
        new.confirm = "different".into();
        assert!(new.test().unwrap_err().contains("confirmation"));
        let mut new = new_entries(&file);
        new.login_name = " admin".into();
        assert!(new.test().is_err());
        let mut new = new_entries(&file);
        new.password.clear();
        new.confirm.clear();
        assert!(new.test().unwrap_err().contains("password"));
        let mut new = new_entries(&file);
        new.currency_abbreviation.clear();
        assert!(new.test().is_err(), "the base currency needs an abbreviation");
        let mut new = new_entries(&file);
        new.file = "relative.db".into();
        assert!(new.test().is_err());
        std::fs::write(&file, b"taken").unwrap();
        assert!(new_entries(&file).test().unwrap_err().contains("already exists"));
        let debug = format!("{:?}", new_entries(&file));
        assert!(!debug.contains("Correct horse"), "Debug output never shows the password: {debug}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn create_standalone_keeps_login_currency_and_no_plain_password() {
        let dir = scratch("create");
        let file = dir.join("sub folder").join("Fit-out.db");
        let mut new = new_entries(&file);
        new.currency_abbreviation = "EUR".into();
        new.currency_name = "Euro".into();
        new.currency_symbol = "\u{20ac}".into();
        let workspace = create_standalone(&new).unwrap();
        assert_eq!(
            workspace.standalone_login().unwrap(),
            Some(StandaloneLogin { login_name: "admin".into(), personal_name: "Pat Planner".into() })
);
        assert_eq!(workspace.verify_standalone_login("ADMIN", "Correct horse 1").unwrap(), SignIn::Accepted);
        assert_eq!(workspace.verify_standalone_login("admin", "correct horse 1").unwrap(), SignIn::Refused);
        assert_eq!(workspace.verify_standalone_login("someone", "Correct horse 1").unwrap(), SignIn::Refused);
        let saved = workspace.currency_dictionary().unwrap().dictionary;
        assert_eq!(saved.base, "EUR");
        assert_eq!(saved.get("EUR").map(|c| c.symbol.as_str()), Some("\u{20ac}"));
        drop(workspace);
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(b"Correct horse 1".len()).any(|w| w == b"Correct horse 1"), "the password is not in the file");
        assert!(matches!(inspect_standalone(&file).unwrap(), StandaloneKind::Sam { projects: 0, login: Some(ref login) } if login == "admin"));
        assert!(create_standalone(&new).err().expect("refused").contains("already exists"), "Save never replaces a file");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_create_leaves_no_file() {
        let dir = scratch("failed");
        let file = dir.join("Bad.db");
        let mut new = new_entries(&file);
        new.currency_symbol = "\u{7}".into();
        assert!(create_standalone(&new).err().expect("refused").contains("Currency Symbol"));
        assert!(!file.exists(), "a refused Save makes no file");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn older_workspaces_open_without_a_login_and_foreign_files_are_refused() {
        let dir = scratch("legacy");
        let legacy = dir.join("sam-scheduler.db");
        drop(Workspace::create(&legacy).unwrap());
        let workspace = Workspace::open(&legacy).unwrap();
        assert_eq!(workspace.verify_standalone_login("anyone", "").unwrap(), SignIn::NoLogin);
        assert!(test_existing_standalone(&legacy).unwrap().contains("no login yet"));
        let compat = dir.join("compat.db");
        let c = rusqlite::Connection::open(&compat).unwrap();
        c.execute_batch("CREATE TABLE PROJECT(proj_id); CREATE TABLE TASK(task_id); CREATE TABLE USERS(user_id); CREATE TABLE PROJWBS(wbs_id);").unwrap();
        drop(c);
        assert_eq!(inspect_standalone(&compat).unwrap(), StandaloneKind::Compat);
        let other = dir.join("other.db");
        rusqlite::Connection::open(&other).unwrap().execute_batch("CREATE TABLE notes(x);").unwrap();
        assert!(inspect_standalone(&other).is_err());
        assert!(inspect_standalone(&dir.join("missing.db")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_book_round_trips_refuses_clashes_and_adopts_sam_0_1s_workspace() {
        let dir = scratch("book");
        let path = dir.join("Sam Scheduler").join("databases.json");
        let mut book = Book::load(&path).unwrap();
        assert!(book.aliases.is_empty(), "no file yet is an empty book");
        let legacy = dir.join("sam-scheduler.db");
        assert!(!book.adopt_legacy(&legacy), "nothing to adopt when 0.1 left no workspace");
        drop(Workspace::create(&legacy).unwrap());
        assert!(book.adopt_legacy(&legacy));
        assert_eq!(book.preferred().map(|a| (a.name.as_str(), a.driver)), Some((DEFAULT_ALIAS, Driver::Standalone)));
        assert!(!book.adopt_legacy(&legacy), "only an empty book adopts");
        let mut sql = Alias::standalone("COMPAT-SITE", Path::new("x"));
        sql.driver = Driver::SqlServer;
        sql.connection = "refserver,1433/PMDB".into();
        assert!(book.upsert(sql.clone(), None).unwrap_err().contains("public login"));
        sql.public_user = "pubuser".into();
        book.upsert(sql.clone(), None).unwrap();
        assert!(book.upsert(Alias::standalone("pmdb", &legacy), None).unwrap_err().contains("already used"));
        let mut renamed = sql.clone();
        renamed.name = "Site".into();
        book.upsert(renamed, Some("COMPAT-SITE")).unwrap();
        assert!(book.get("compat-site").is_none() && book.get("SITE").is_some());
        book.save(&path).unwrap();
        assert_eq!(Book::load(&path).unwrap(), book);
        assert!(book.remove("pmdb"));
        assert_eq!(book.last, None);
        std::fs::write(&path, r#"{"version":1,"aliases":[],"extra":true}"#).unwrap();
        assert!(Book::load(&path).is_err(), "unknown fields are refused");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sql_server_browser_answers_are_read_as_mc_sqlr_describes() {
        let data = "ServerName;REFSERVER;InstanceName;MSSQLSERVER;IsClustered;No;Version;16.0.1000.6;tcp;1433;;ServerName;REFSERVER;InstanceName;STANDARD;IsClustered;No;Version;16.0.1000.6;tcp;50123;np;\\\\REFSERVER\\pipe\\MSSQL$STANDARD\\sql\\query;;";
        let mut reply = vec![0x05];
        reply.extend_from_slice(&(data.len() as u16).to_le_bytes());
        reply.extend_from_slice(data.as_bytes());
        assert_eq!(parse_browser_reply(&reply, "standard").unwrap(), 50123);
        assert_eq!(parse_browser_reply(&reply, "MSSQLSERVER").unwrap(), 1433);
        assert!(parse_browser_reply(&reply, "OTHER").unwrap_err().contains("does not know"));
        assert!(parse_browser_reply(&[0x01, 0, 0], "STANDARD").is_err());
        let no_tcp = b"\x05\x30\x00ServerName;S;InstanceName;NP;IsClustered;No;Version;1;np;x;;";
        assert!(parse_browser_reply(no_tcp, "NP").unwrap_err().contains("TCP"));
    }

    #[test]
    fn a_named_instance_is_resolved_through_sql_server_browser() {
        let browser = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = browser.local_addr().unwrap();
        let answer = std::thread::spawn(move || {
            let mut request = [0u8; 64];
            let (size, from) = browser.recv_from(&mut request).unwrap();
            assert_eq!(&request[..size], b"\x04REFERENCE\x00", "CLNT_UCAST_INST with the instance name");
            let data = b"ServerName;H;InstanceName;STANDARD;IsClustered;No;Version;16.0;tcp;50123;;";
            let mut reply = vec![0x05];
            reply.extend_from_slice(&(data.len() as u16).to_le_bytes());
            reply.extend_from_slice(data);
            browser.send_to(&reply, from).unwrap();
        });
        assert_eq!(browser_port_at(address, "STANDARD", std::time::Duration::from_secs(5)).unwrap(), 50123);
        answer.join().unwrap();
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let error = browser_port_at(silent.local_addr().unwrap(), "STANDARD", std::time::Duration::from_millis(200)).unwrap_err();
        assert!(error.contains("did not answer"), "{error}");
    }


    #[test]
    fn project_checker_follows_reference_rule_and_keypath_reads_reference_form() {
        assert!(project_checker_available(Driver::Standalone, false, Superuser::Neither), "on SQLite any user");
        assert!(!project_checker_available(Driver::SqlServer, false, Superuser::Admin), "off unless the alias enables it");
        assert!(project_checker_available(Driver::SqlServer, true, Superuser::Project));
        assert!(!project_checker_available(Driver::SqlServer, true, Superuser::Neither), "superusers only");
        assert_eq!(Keystore::from_keypath("").unwrap(), Keystore::default());
        assert_eq!(
            Keystore::from_keypath(r"mykey@C:\database key file\compat.key").unwrap(),
            Keystore { use_default: false, file: r"C:\database key file\compat.key".into(), key_name: "mykey".into() }
);
        assert!(Keystore::from_keypath("mykey").is_err() && Keystore::from_keypath("@x").is_err());
        let mut book = Book::default();
        book.excluded_drivers.push(Driver::Standalone);
        let dir = scratch("offered");
        assert_eq!(book.offered_drivers(&dir), vec![Driver::SqlServer]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn installed_drivers_follow_the_marker_files() {
        let dir = scratch("drivers");
        assert_eq!(installed_drivers(&dir), Driver::ALL.to_vec(), "no drivers folder offers every type");
        std::fs::create_dir_all(dir.join("drivers")).unwrap();
        std::fs::write(dir.join("drivers").join("sqlite.driver"), "x").unwrap();
        std::fs::write(dir.join("drivers").join("sqlserver.driver"), "x").unwrap();
        assert_eq!(installed_drivers(&dir), vec![Driver::Standalone, Driver::SqlServer]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn alias_names_and_public_login_rules() {
        assert!(check_alias_name("PMDB").is_ok() && check_alias_name("Source Site_2-a.b").is_ok());
        for bad in ["", " PMDB", "PMDB ", "PM/DB", &"x".repeat(65)] {
            assert!(check_alias_name(bad).is_err(), "{bad:?}");
        }
        let mut remote = Alias::standalone("ORA", Path::new("x"));
        remote.driver = Driver::SqlServer;
        remote.connection = "db,1433/PMDB".into();
        remote.public_user = "pubuser".into();
        assert!(remote.check().is_ok());
        remote.public_group_id = 0;
        assert!(remote.check().is_err());
        remote.public_group_id = 1;
        remote.keystore.use_default = false;
        assert!(remote.check().unwrap_err().contains("keystore"));
    }

    #[cfg(windows)]
    #[test]
    fn public_passwords_are_sealed_for_the_windows_user() {
        let sealed = Sealed::seal("pub-pass 1").unwrap();
        assert!(!sealed.is_empty());
        assert!(!sealed.0.contains("pub-pass"));
        assert_eq!(format!("{sealed:?}"), "Sealed(kept)");
        assert_eq!(sealed.unseal().unwrap(), "pub-pass 1");
        let mut alias = Alias::standalone("ORA", Path::new("x"));
        alias.driver = Driver::SqlServer;
        alias.connection = "db,1433/PMDB".into();
        alias.public_user = "pubuser".into();
        alias.public_password = sealed;
        let text = serde_json::to_string(&Book { aliases: vec![alias], ..Book::default() }).unwrap();
        assert!(!text.contains("pub-pass"), "the alias file never holds the password: {text}");
        assert_eq!(Sealed::seal("").unwrap(), Sealed::default());
    }
}
