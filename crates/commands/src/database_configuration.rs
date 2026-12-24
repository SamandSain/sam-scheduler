//! Database Configuration actions shared by the window and the command line: Test for an
//! alias, Save for a new standalone database, and the standard command line (the standard.Launcher.DBConfig.exe's parameters,
//! release 25 Installation and Configuration Guide (Standalone), pages 13 to 17). The data and checks are
//! sam_storage::database_configuration's.
use crate::compat_database::{self, Authentication, SqlServer};
use sam_storage::{
    connection_settings::Settings,
    database_configuration::{self as dbc, Alias, Book, Driver, Keystore, NewStandalone, Sealed},
    sql_log,
};
use std::{
    fmt,
    path::{Path, PathBuf},
};

/// Why a custom keystore cannot be used: the database documents only how to export the key (its KeyStoreInstaller) and
/// that release uses AES for stored database and integration passwords (release 25 Security Guide, pages 9 and
pub const KEYSTORE_BLOCKED: &str = "SAM cannot use a custom database keystore: the keystore format is not documented by the database vendor. Use the default database keystore.";

/// Test (the standard behaviour: Test, then Save when it passes). A standalone alias opens its file; a SQL Server or the database alias
/// connects with its public login and lists the projects, as SAM's Open Database does. `typed_password` is a
/// password just typed; empty uses the alias's sealed one, opened only for this test. With Enable SQL Logging on,
/// the statements go to the alias's SQL log.
pub fn test_alias(alias: &Alias, typed_password: &str) -> Result<String, String> {
    if alias.driver == Driver::Standalone {
        return dbc::test_existing_standalone(Path::new(alias.connection.trim()));
    }
    let user = alias.public_user.trim();
    if user.is_empty() {
        return Err("Enter the public login's user name.".into());
    }
    if alias.public_group_id == 0 {
        return Err("The public group ID is a whole number from 1.".into());
    }
    if !alias.keystore.use_default {
        return Err(KEYSTORE_BLOCKED.into());
    }
    let password = if typed_password.is_empty() { alias.public_password.unseal()? } else { typed_password.to_owned() };
    if password.is_empty() {
        return Err("Enter the public login's password.".into());
    }
    let settings = Settings::default();
    let log = if alias.sql_logging { sql_log::alias_log(&alias.name) } else { None };
    sql_log::with_sql_log(log.as_deref(), || match alias.driver {
        Driver::SqlServer => {
            let target = dbc::parse_sql_server(&alias.connection)?;
            let server = target.server()?;
            let provider = SqlServer {
                server: &server,
                database: &target.database,
                authentication: Authentication::SqlLogin { username: user, password: &password },
                settings,
            };
            let catalog = compat_database::list(&provider)?;
            Ok(format!("Test passed: connected to {} on {server}; {} projects.", target.database, catalog.projects.len()))
        }
        Driver::Standalone => unreachable!("handled above"),
    })
}

/// Save for a new standalone database: create it (login, base currency), load the sample projects when asked, and
/// name it in an alias. A failure removes the half-made file.
pub fn save_new_standalone(name: &str, new: &NewStandalone) -> Result<(Alias, String), String> {
    let path = new.check_file()?;
    fill_new(name, &path, dbc::create_standalone(new)?, new.load_sample)
}

/// The first start: a new standalone database with no login, under the default alias.
pub fn save_first_database(file: &str, load_sample: bool) -> Result<(Alias, String), String> {
    let workspace = dbc::create_without_login(file)?;
    fill_new(dbc::DEFAULT_ALIAS, std::path::Path::new(file.trim()), workspace, load_sample)
}

fn fill_new(name: &str, path: &std::path::Path, mut workspace: sam_storage::Workspace, load_sample: bool) -> Result<(Alias, String), String> {
    let samples = if load_sample {
        match crate::sample_projects::load_sample_projects(&mut workspace) {
            Ok(count) => count,
            Err(e) => {
                drop(workspace);
                dbc::remove_database_files(path);
                return Err(format!("The sample projects could not be loaded, so nothing was created: {e}"));
            }
        }
    } else {
        0
    };
    drop(workspace);
    let alias = Alias::standalone(name, path);
    alias.check()?;
    let samples = if samples > 0 { format!(" with {samples} sample projects") } else { String::new() };
    Ok((alias, format!("Created {}{samples} and saved the alias {name}.", path.display())))
}

/// /action: Add (the default), Edit, Delete, AddorEdit or DeleteDriver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Add,
    Edit,
    Delete,
    AddOrEdit,
    DeleteDriver,
}

/// /dbtype: SQLServer, CloudServer or SQLite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbType {
    SqlServer,
    CloudServer,
    Sqlite,
}

impl DbType {
    fn driver(self) -> Result<Driver, String> {
        match self {
            DbType::SqlServer => Ok(Driver::SqlServer),
            DbType::Sqlite => Ok(Driver::Standalone),
            DbType::CloudServer => Err("SAM has no Cloud Connect service. Use /dbtype=SQLServer or SQLite.".into()),
        }
    }
}

/// The standard Database Configuration command line, parsed. Debug output never shows the passwords.
#[derive(Clone, Default)]
pub struct CommandLine {
    pub action: Option<Action>,
    pub alias: Option<String>,
    pub dbtype: Option<DbType>,
    pub connection_string: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub currency_name: Option<String>,
    pub currency_abbreviation: Option<String>,
    pub currency_symbol: Option<String>,
    pub load_sample_data: Option<bool>,
    pub group_id: Option<u32>,
    pub public_user: Option<String>,
    pub public_password: Option<String>,
    pub keypath: Option<String>,
    pub project_checker: Option<bool>,
    pub hide_configuration: Option<bool>,
    pub run_test: bool,
    pub run_silent: bool,
    pub log_file: Option<PathBuf>,
    pub read_timeout: Option<u32>,
    pub use_local_repository: Option<bool>,
    pub use_saml: Option<bool>,
}

impl fmt::Debug for CommandLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandLine")
.field("action", &self.action)
.field("alias", &self.alias)
.field("dbtype", &self.dbtype)
.field("connection_string", &self.connection_string)
.field("username", &self.username)
.field("public_user", &self.public_user)
.field("run_silent", &self.run_silent)
.finish_non_exhaustive()
    }
}

fn yes_no(name: &str, value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(format!("/{name} is Yes or No.")),
    }
}

/// Parse the standard parameters: `/name=value` each, in any order, names case-sensitive, Yes and No in any case
/// (/projectCheckerEnabled takes true or false). Surrounding double quotes are removed.
pub fn parse(args: &[String]) -> Result<CommandLine, String> {
    let mut line = CommandLine::default();
    for arg in args {
        let (name, value) = arg
.strip_prefix('/')
.and_then(|rest| rest.split_once('='))
.ok_or_else(|| format!("{} is not a parameter. Write each as /name=value with no space around =.", shown(arg)))?;
        let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value).to_owned();
        let text = || (!value.is_empty()).then(|| value.clone());
        match name {
            "action" => {
                line.action = Some(match value.to_ascii_lowercase().as_str() {
                    "add" => Action::Add,
                    "edit" => Action::Edit,
                    "delete" => Action::Delete,
                    "addoredit" => Action::AddOrEdit,
                    "deletedriver" => Action::DeleteDriver,
                    _ => return Err("/action is Add, Edit, Delete, AddorEdit or DeleteDriver.".into()),
                })
            }
            "alias" => line.alias = text(),
            "dbtype" => {
                line.dbtype = Some(match value.to_ascii_lowercase().as_str() {
                    "sqlserver" => DbType::SqlServer,
                    "cloudserver" => DbType::CloudServer,
                    "sqlite" => DbType::Sqlite,
                    _ => return Err("/dbtype is SQLServer, CloudServer or SQLite.".into()),
                })
            }
            "connectionString" => line.connection_string = text(),
            "username" => line.username = text(),
            "password" => line.password = Some(value.clone()),
            "bcurrname" => line.currency_name = Some(value.clone()),
            "bcurrshortname" => line.currency_abbreviation = Some(value.clone()),
            "bcurrsymbol" => line.currency_symbol = Some(value.clone()),
            "loadsampledata" => line.load_sample_data = Some(yes_no(name, &value)?),
            "groupid" => {
                line.group_id = Some(value.parse().ok().filter(|group| *group >= 1).ok_or("/groupid is a whole number from 1.")?)
            }
            "pusername" => line.public_user = text(),
            "puserpwd" => line.public_password = Some(value.clone()),
            "keypath" => line.keypath = Some(value.clone()),
            "projectCheckerEnabled" => {
                line.project_checker = Some(match value.to_ascii_lowercase().as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err("/projectCheckerEnabled is true or false.".into()),
                })
            }
            "hidedbconfig" => line.hide_configuration = Some(yes_no(name, &value)?),
            "runtest" => line.run_test = yes_no(name, &value)?,
            "runsilent" => line.run_silent = yes_no(name, &value)?,
            "logfile" => line.log_file = text().map(PathBuf::from),
            "readtimeout" => {
                line.read_timeout = Some(value.parse().ok().filter(|seconds| *seconds >= 1).ok_or("/readtimeout is a whole number of seconds.")?)
            }
            "uselocalrepository" => line.use_local_repository = Some(yes_no(name, &value)?),
            "usesaml" => line.use_saml = Some(yes_no(name, &value)?),
            _ => return Err(format!("/{name} is not a Database Configuration parameter (names are case-sensitive).")),
        }
    }
    Ok(line)
}

/// An argument as it may be written to the log: password values are hidden.
fn shown(arg: &str) -> String {
    for secret in ["/password=", "/puserpwd="] {
        if arg.starts_with(secret) {
            return format!("{secret}<hidden>");
        }
    }
    arg.to_owned()
}

/// The arguments for the log, passwords hidden.
pub fn redacted(args: &[String]) -> String {
    args.iter().map(|arg| shown(arg)).collect::<Vec<_>>().join(" ")
}

/// The standard behaviour writes the standard.Launcher.DBConfig.log in the user's %TEMP% folder; SAM writes SAM.DatabaseConfiguration.log.
pub fn default_log() -> PathBuf {
    std::env::temp_dir().join("SAM.DatabaseConfiguration.log")
}

/// What a command-line run did, one sentence per line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    pub lines: Vec<String>,
}

/// Append a run to the log: the time, the arguments with passwords hidden, and the outcome.
pub fn write_log(log: &Path, args: &[String], outcome: &Outcome) -> Result<(), String> {
    use std::io::Write as _;
    if let Some(folder) = log.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let stamp = chrono::DateTime::<chrono::Utc>::from(sam_domain::clock::system_time_now()).format("%Y-%m-%dT%H:%M:%SZ");
    let mut text = format!("{stamp} SAM Scheduler Database Configuration {}\n", redacted(args));
    for line in &outcome.lines {
        text.push_str("  ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(if outcome.ok { "  Result: done\n" } else { "  Result: failed\n" });
    file.write_all(text.as_bytes()).map_err(|e| format!("{}: {e}", log.display()))
}

/// Carry out a parsed command line against the alias book at `book_path`. `exe_dir` holds the installed driver markers.
pub fn run(line: &CommandLine, book_path: &Path, exe_dir: &Path) -> Outcome {
    let mut lines = Vec::new();
    let result = run_inner(line, book_path, exe_dir, &mut lines);
    match result {
        Ok(()) => Outcome { ok: true, lines },
        Err(e) => {
            lines.push(e);
            Outcome { ok: false, lines }
        }
    }
}

fn run_inner(line: &CommandLine, book_path: &Path, exe_dir: &Path, notes: &mut Vec<String>) -> Result<(), String> {
    let mut book = Book::load(book_path)?;
    if line.read_timeout.is_some() || line.use_local_repository.is_some() || line.use_saml.is_some() {
        notes.push("/readtimeout, /uselocalrepository and /usesaml apply to Cloud Connect only; SAM has no Cloud Connect, so they were not used.".into());
    }
    match line.action.unwrap_or(Action::Add) {
        Action::DeleteDriver => {
            let dbtype = line.dbtype.ok_or("/action=DeleteDriver needs /dbtype.")?;
            match dbtype.driver() {
                Ok(driver) => {
                    if !book.excluded_drivers.contains(&driver) {
                        book.excluded_drivers.push(driver);
                    }
                    notes.push(format!("The {} driver is no longer offered to this Windows user.", driver.label()));
                }
                Err(_) => notes.push("SAM has no Cloud Connect driver; nothing to remove.".into()),
            }
        }
        Action::Delete => {
            let name = line.alias.as_deref().ok_or("/alias is required.")?;
            if !book.remove(name) {
                return Err(format!("There is no alias {name}."));
            }
            notes.push(format!("Deleted the alias {name}. The database itself was not deleted."));
        }
        action @ (Action::Add | Action::Edit | Action::AddOrEdit) => {
            let name = line.alias.as_deref().ok_or("/alias is required.")?.trim().to_owned();
            dbc::check_alias_name(&name)?;
            let driver = line.dbtype.ok_or("/dbtype is required.")?.driver()?;
            if !book.offered_drivers(exe_dir).contains(&driver) {
                return Err(format!("The {} driver is not installed, or was removed with /action=DeleteDriver.", driver.label()));
            }
            let existing = book.get(&name).cloned();
            match (action, &existing) {
                (Action::Add, Some(_)) => return Err(format!("The alias {name} already exists. Use /action=Edit or AddorEdit.")),
                (Action::Edit, None) => return Err(format!("There is no alias {name} to edit.")),
                _ => {}
            }
            let alias = match driver {
                Driver::Standalone => standalone_alias(line, &name, existing.as_ref(), notes)?,
                Driver::SqlServer => server_alias(line, &name, driver, existing.as_ref(), notes)?,
            };
            book.upsert(alias, existing.as_ref().map(|old| old.name.as_str()))?;
            notes.push(format!("Saved the alias {name}."));
        }
    }
    if let Some(hide) = line.hide_configuration {
        book.hide_configuration = hide;
        notes.push(if hide { "The sign-in window no longer offers Database Configuration." } else { "The sign-in window offers Database Configuration." }.into());
    }
    book.save(book_path)
}

fn standalone_alias(line: &CommandLine, name: &str, existing: Option<&Alias>, notes: &mut Vec<String>) -> Result<Alias, String> {
    let file = line
.connection_string
.clone()
.or_else(|| existing.map(|alias| alias.connection.clone()))
.ok_or("/connectionString is required: the database file.")?;
    let path = PathBuf::from(file.trim());
    if path.exists() {
        if line.username.is_some() || line.password.is_some() {
            notes.push("The database file already exists, so /username and /password were not used.".into());
        }
        notes.push(dbc::test_existing_standalone(&path)?);
        return Ok(Alias::standalone(name, &path));
    }
    if existing.is_some() {
        return Err(format!("{} does not exist.", path.display()));
    }
    let defaults = NewStandalone::default();
    let new = NewStandalone {
        login_name: line.username.clone().ok_or("/username is required to create a new standalone database.")?,
        personal_name: line.username.clone().unwrap_or_default(),
        password: line.password.clone().ok_or("/password is required to create a new standalone database.")?,
        confirm: line.password.clone().unwrap_or_default(),
        currency_abbreviation: line.currency_abbreviation.clone().unwrap_or(defaults.currency_abbreviation),
        currency_name: line.currency_name.clone().unwrap_or(defaults.currency_name),
        currency_symbol: line.currency_symbol.clone().unwrap_or(defaults.currency_symbol),
        file: path.display().to_string(),
        load_sample: line.load_sample_data.unwrap_or(true),
    };
    let (alias, sentence) = save_new_standalone(name, &new)?;
    notes.push(sentence);
    Ok(alias)
}

fn server_alias(line: &CommandLine, name: &str, driver: Driver, existing: Option<&Alias>, notes: &mut Vec<String>) -> Result<Alias, String> {
    let mut alias = existing.cloned().filter(|alias| alias.driver == driver).unwrap_or_else(|| {
        let mut alias = Alias::standalone(name, Path::new(""));
        alias.driver = driver;
        alias.connection.clear();
        alias
    });
    alias.name = name.to_owned();
    if let Some(connection) = &line.connection_string {
        alias.connection = connection.trim().to_owned();
    }
    if alias.connection.is_empty() {
        return Err("/connectionString is required.".into());
    }
    if let Some(user) = &line.public_user {
        alias.public_user = user.trim().to_owned();
    }
    if alias.public_user.is_empty() {
        return Err("/pusername is required for SQLServer.".into());
    }
    match &line.public_password {
        Some(password) if !password.is_empty() => alias.public_password = Sealed::seal(password)?,
        _ if alias.public_password.is_empty() => return Err("/puserpwd is required for SQLServer.".into()),
        _ => {}
    }
    if let Some(group) = line.group_id {
        alias.public_group_id = group;
    }
    if let Some(keypath) = &line.keypath {
        alias.keystore = Keystore::from_keypath(keypath)?;
    }
    if let Some(enabled) = line.project_checker {
        alias.project_checker = enabled;
    }
    alias.check()?;
    if line.run_test {
        let sentence = test_alias(&alias, line.public_password.as_deref().unwrap_or("")).map_err(|e| format!("Test failed, so the alias was not saved: {e}"))?;
        notes.push(sentence);
    }
    Ok(alias)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &[&str]) -> Vec<String> {
        text.iter().map(|s| (*s).to_owned()).collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sam-dbconfig-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_reference_parameters_and_never_shows_passwords() {
        let line = parse(&args(&[
            "/runsilent=Yes", "/dbtype=SQLite", "/alias=MyStandaloneAlias", r#"/connectionString="C:\My Database\MyStandaloneDatabase.db""#,
            "/username=myuser", "/password=mypassword", "/bcurrshortname=EUR", "/bcurrname=Euro", "/bcurrsymbol=\u{20ac}", "/loadsampledata=No",
        ]))
.unwrap();
        assert_eq!(line.dbtype, Some(DbType::Sqlite));
        assert!(line.run_silent && line.load_sample_data == Some(false));
        assert_eq!(line.connection_string.as_deref(), Some(r"C:\My Database\MyStandaloneDatabase.db"));
        assert!(!format!("{line:?}").contains("mypassword"));
        assert_eq!(redacted(&args(&["/password=mypassword", "/puserpwd=pub", "/alias=A"])), "/password=<hidden> /puserpwd=<hidden> /alias=A");
        assert!(parse(&args(&["/Alias=x"])).unwrap_err().contains("case-sensitive"));
        assert!(parse(&args(&["/alias x"])).is_err());
        assert!(parse(&args(&["/projectCheckerEnabled=yes"])).is_err(), "true or false only");
        assert_eq!(parse(&args(&["/action=AddorEdit"])).unwrap().action, Some(Action::AddOrEdit));
        assert!(parse(&args(&["/groupid=0"])).is_err());
        assert!(parse(&args(&["/runtest=maybe"])).is_err());
    }

    #[test]
    fn creates_a_new_standalone_database_and_edits_deletes_and_removes_drivers() {
        let dir = scratch("standalone");
        let book_path = dir.join("databases.json");
        let file = dir.join("My Database").join("MyStandaloneDatabase.db");
        let make = format!("/connectionString={}", file.display());
        let line = parse(&args(&["/runsilent=Yes", "/dbtype=SQLite", "/alias=MyStandaloneAlias", &make, "/username=myuser", "/password=mypassword", "/bcurrshortname=EUR", "/bcurrname=Euro", "/bcurrsymbol=E", "/loadsampledata=No"])).unwrap();
        let outcome = run(&line, &book_path, &dir);
        assert!(outcome.ok, "{outcome:?}");
        let book = Book::load(&book_path).unwrap();
        assert_eq!(book.get("MyStandaloneAlias").map(|a| a.driver), Some(Driver::Standalone));
        let workspace = sam_storage::Workspace::open_read_only(&file).unwrap();
        assert_eq!(workspace.verify_standalone_login("myuser", "mypassword").unwrap(), dbc::SignIn::Accepted);
        assert_eq!(workspace.currency_dictionary().unwrap().dictionary.base, "EUR");
        drop(workspace);
        assert!(!run(&line, &book_path, &dir).ok, "Add refuses an existing alias");
        let edit = parse(&args(&["/action=Edit", "/dbtype=SQLite", "/alias=MyStandaloneAlias", "/hidedbconfig=Yes"])).unwrap();
        assert!(run(&edit, &book_path, &dir).ok);
        assert!(Book::load(&book_path).unwrap().hide_configuration);
        let drop_driver = parse(&args(&["/action=DeleteDriver", "/dbtype=SQLite"])).unwrap();
        assert!(run(&drop_driver, &book_path, &dir).ok);
        assert!(Book::load(&book_path).unwrap().excluded_drivers.contains(&Driver::Standalone));
        let again = parse(&args(&["/action=AddorEdit", "/dbtype=SQLite", "/alias=Other", &make])).unwrap();
        assert!(run(&again, &book_path, &dir).lines.last().unwrap().contains("not installed"), "a removed driver is not offered");
        let delete = parse(&args(&["/action=Delete", "/dbtype=SQLite", "/alias=MyStandaloneAlias"])).unwrap();
        assert!(run(&delete, &book_path, &dir).ok);
        assert!(Book::load(&book_path).unwrap().get("MyStandaloneAlias").is_none());
        assert!(file.exists(), "Delete removes only the alias");
        let log = dir.join("log.txt");
        write_log(&log, &args(&["/password=mypassword", "/alias=A"]), &Outcome { ok: true, lines: vec!["x".into()] }).unwrap();
        assert!(!std::fs::read_to_string(&log).unwrap().contains("mypassword"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn server_aliases_need_their_public_login_and_refuse_cloud_and_custom_keystores_at_test() {
        let dir = scratch("server");
        let book_path = dir.join("databases.json");
        let no_login = parse(&args(&["/dbtype=SQLServer", "/alias=the standard behaviour", "/connectionString=refserver,1433/PMDB"])).unwrap();
        assert!(run(&no_login, &book_path, &dir).lines.last().unwrap().contains("/pusername"));
        let cloud = parse(&args(&["/dbtype=CloudServer", "/alias=C", "/connectionString=x"])).unwrap();
        assert!(run(&cloud, &book_path, &dir).lines.last().unwrap().contains("Cloud Connect"));
        let mut alias = Alias::standalone("The standard behaviour", Path::new(""));
        alias.driver = Driver::SqlServer;
        alias.connection = "refserver,1433/PMDB".into();
        alias.public_user = "pubuser".into();
        alias.keystore = Keystore::from_keypath(r"key@C:\compat.key").unwrap();
        assert_eq!(test_alias(&alias, "x").unwrap_err(), KEYSTORE_BLOCKED);
        let _ = std::fs::remove_dir_all(dir);
    }
}
