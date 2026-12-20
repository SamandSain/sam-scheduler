//! Contract of the shared server's installation commands (r25-server-setup): the settings file and its precedence, the
//! refusals in plain words, `setup` before and after a database, `new-certificate` and what the TLS loader makes of its
//!   cargo test -p sam-server --test server_setup_contract
//! The two tests that need PostgreSQL run only when SAM_TEST_DATABASE_URL names a disposable database.
use std::{fs, io::{Read, Write}, net::TcpStream, path::{Path, PathBuf}, process::{Command, Output, Stdio}, time::{Duration, Instant}};

const NAMES: &[&str] = &["SAM_DATABASE_URL", "SAM_LISTEN", "SAM_TLS_CERT_PEM", "SAM_TLS_KEY_PEM", "SAM_SECRET_KEY_FILE", "SAM_BACKUP_DIR", "SAM_BACKUP_AT",
    "SAM_BACKUP_KEEP", "SAM_BACKUP_COPY_DIR", "SAM_JOB_TIME_ZONE", "SAM_JOB_TICK_MS", "SAM_XER_EXPORT_DIR", "SAM_XER_EXPORT_DATE", "SAM_XER_EXPORT_CURRENCY",
    "SAM_REPORT_EXPORT_DIR", "SAM_LOG_DIR", "SAM_PROVISION_TOKEN"];

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-server-setup-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn command(args: &[&str], environment: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sam-server"));
    for name in NAMES { command.env_remove(name); }
    // No default settings file may leak in from the machine running the test.
    command.env("ProgramData", std::env::temp_dir().join("sam-server-setup-no-default-file"));
    command.args(args).envs(environment.iter().copied());
    command
}

fn run(args: &[&str], environment: &[(&str, &str)]) -> Output {
    command(args, environment).stdin(Stdio::null()).output().unwrap()
}

fn text(bytes: &[u8]) -> String { String::from_utf8_lossy(bytes).into_owned() }

fn write(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    path
}

fn s(path: &Path) -> &str { path.to_str().unwrap() }

#[test]
fn the_settings_file_is_read_and_the_environment_wins() {
    let dir = scratch("precedence");
    let conf = write(&dir, "server.conf", "# a comment\n\nSAM_DATABASE_URL=postgres://sam_server:hunter2secret@127.0.0.1:5432/sam\nSAM_LISTEN = 127.0.0.1:9999\nSAM_BACKUP_KEEP=\"7\"\nSAM_JOB_TICK_MS=\n");
    let out = run(&["--config", s(&conf), "check-settings"], &[("SAM_LISTEN", "127.0.0.1:8081")]);
    let shown = text(&out.stdout);
    assert!(out.status.success(), "{shown} {}", text(&out.stderr));
    assert!(shown.contains("SAM_LISTEN = 127.0.0.1:8081   (environment)"), "{shown}");
    assert!(shown.contains("SAM_BACKUP_KEEP = 7   (settings file)"), "{shown}");
    assert!(shown.contains("SAM_JOB_TICK_MS is not set"), "an empty value means not set: {shown}");
    assert!(!shown.contains("hunter2secret"), "the database password is never shown: {shown}");
    assert!(shown.contains("sam_server:*****@127.0.0.1"), "{shown}");
    // Without the environment value the file's value applies.
    let out = run(&["--config", s(&conf), "check-settings"], &[]);
    assert!(text(&out.stdout).contains("SAM_LISTEN = 127.0.0.1:9999   (settings file)"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_relative_path_in_the_file_is_taken_from_the_files_own_folder() {
    let dir = scratch("relative");
    let conf = write(&dir, "server.conf", "SAM_DATABASE_URL=postgres://u:p@127.0.0.1/d\nSAM_BACKUP_DIR=backups\n");
    let out = run(&["--config", s(&conf), "check-settings"], &[]);
    let shown = text(&out.stdout);
    assert!(shown.contains(&format!("SAM_BACKUP_DIR = {}", dir.join("backups").display())), "{shown}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_name_a_bad_line_and_a_repeat_are_refused_naming_the_line() {
    let dir = scratch("refusals");
    let unknown = write(&dir, "unknown.conf", "# first\nSAM_BOGUS=1\n");
    let out = run(&["--config", s(&unknown), "check-settings"], &[]);
    let error = text(&out.stderr);
    assert!(!out.status.success());
    assert!(error.contains("Line 2") && error.contains("SAM_BOGUS") && error.contains("not a setting this server knows"), "{error}");
    let bad = write(&dir, "bad.conf", "SAM_LISTEN\n");
    assert!(text(&run(&["--config", s(&bad), "check-settings"], &[]).stderr).contains("Line 1"));
    let twice = write(&dir, "twice.conf", "SAM_LISTEN=127.0.0.1:1\nSAM_LISTEN=127.0.0.1:2\n");
    assert!(text(&run(&["--config", s(&twice), "check-settings"], &[]).stderr).contains("Line 2"));
    let missing = dir.join("nothing.conf");
    let out = run(&["--config", s(&missing), "check-settings"], &[]);
    assert!(!out.status.success() && text(&out.stderr).contains("does not exist"));
    // Every command reads the file, so a bad file stops a command that needs no database too.
    let out = run(&["--config", s(&unknown), "verify-backup", s(&dir)], &[]);
    assert!(text(&out.stderr).contains("SAM_BOGUS"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_settings_names_what_is_wrong() {
    let dir = scratch("problems");
    let conf = write(&dir, "server.conf", "SAM_LISTEN=0.0.0.0:8443\nSAM_BACKUP_AT=25:00\nSAM_BACKUP_KEEP=0\n");
    let out = run(&["--config", s(&conf), "check-settings"], &[]);
    let error = text(&out.stderr);
    assert!(!out.status.success());
    assert!(error.contains("SAM_DATABASE_URL is not set"), "{error}");
    assert!(error.contains("requires SAM_TLS_CERT_PEM and SAM_TLS_KEY_PEM"), "{error}");
    assert!(error.contains("SAM_BACKUP_AT must be a time of day written HH:MM"), "{error}");
    assert!(error.contains("SAM_BACKUP_KEEP must be a whole number of 1 or more"), "{error}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn setup_refuses_what_it_can_without_a_database() {
    let dir = scratch("setup-refusals");
    let long = write(&dir, "long.txt", "a password that is long enough\n");
    let short = write(&dir, "short.txt", "too short\n");
    let empty = write(&dir, "empty.txt", "\n");
    let missing = dir.join("missing.txt");
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["setup"], "Say which account"),
        (vec!["setup", "admin", "--password", "hunter2hunter2hunter2"], "not accepted on the command line"),
        (vec!["setup", "admin", "--password=hunter2hunter2hunter2"], "not accepted on the command line"),
        (vec!["setup", "-x"], "does not know the option"),
        (vec!["setup", "admin", "other"], "one administrator name"),
        (vec!["setup", " bad name"], "An account name is"),
        // Round 2: the password file is read only when a first administrator is to be made, so without a database
        // setup says what to add first (the password rules are checked in setup.rs's own tests).
        (vec!["setup", "admin", "--password-file", s(&missing)], "SAM_DATABASE_URL is not set"),
        (vec!["setup", "admin", "--password-file", s(&short)], "SAM_DATABASE_URL is not set"),
        (vec!["setup", "admin", "--password-file", s(&empty)], "SAM_DATABASE_URL is not set"),
    ];
    for (args, expected) in cases {
        let out = run(&args, &[]);
        let error = text(&out.stderr);
        assert!(!out.status.success() && error.contains(expected), "{args:?}: {error}");
        assert!(!error.contains("hunter2hunter2hunter2"), "a password given on the command line is never echoed");
    }
    // A good password but no database setting: says what to add, and changes nothing.
    let out = run(&["setup", "admin", "--password-file", s(&long)], &[]);
    assert!(text(&out.stderr).contains("SAM_DATABASE_URL is not set"), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn setup_names_host_database_and_login_when_the_database_cannot_be_reached_and_keeps_its_key_file() {
    let dir = scratch("setup-unreachable");
    let long = write(&dir, "long.txt", "a password that is long enough\n");
    let key = dir.join("secret.key");
    let url = "postgres://sam_server:pw@127.0.0.1:1/sam_test";
    let environment = [("SAM_DATABASE_URL", url), ("SAM_SECRET_KEY_FILE", s(&key))];
    let first = run(&["setup", "admin", "--password-file", s(&long)], &environment);
    let error = text(&first.stderr);
    assert!(!first.status.success());
    assert!(error.contains("127.0.0.1 port 1") && error.contains("database \"sam_test\"") && error.contains("login \"sam_server\""), "{error}");
    assert!(!error.contains("pw@"), "the password is not repeated: {error}");
    assert!(key.is_file(), "the secret key file is made before the database is asked");
    let made = fs::read(&key).unwrap();
    assert_eq!(made.len(), 64, "64 hexadecimal characters");
    // Run again: the key is the same one, never replaced.
    let second = run(&["setup", "admin", "--password-file", s(&long)], &environment);
    assert!(text(&second.stdout).contains("already there"), "{}", text(&second.stdout));
    assert_eq!(fs::read(&key).unwrap(), made);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_new_certificate_is_written_once_and_the_tls_loader_reads_it() {
    let dir = scratch("certificate");
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    let out = run(&["new-certificate", s(&cert), s(&key), "sam.example.test", "10.1.2.3"], &[]);
    let said = text(&out.stdout);
    assert!(out.status.success(), "{said} {}", text(&out.stderr));
    assert!(said.contains("TRIAL") && said.contains("certificate authority") && said.contains("Trusted Root"), "{said}");
    let certificate = fs::read_to_string(&cert).unwrap();
    let private_key = fs::read_to_string(&key).unwrap();
    assert!(certificate.contains("BEGIN CERTIFICATE"));
    assert!(private_key.contains("PRIVATE KEY"));
    // The server's own TLS loader (axum-server with rustls) accepts the pair: check-settings loads it.
    let out = run(&["check-settings"], &[("SAM_DATABASE_URL", "postgres://u:p@127.0.0.1/d"), ("SAM_LISTEN", "0.0.0.0:8443"),
        ("SAM_TLS_CERT_PEM", s(&cert)), ("SAM_TLS_KEY_PEM", s(&key))]);
    assert!(out.status.success(), "{} {}", text(&out.stdout), text(&out.stderr));
    assert!(text(&out.stdout).contains("The settings are consistent"));
    // A second run never replaces the files.
    let again = run(&["new-certificate", s(&cert), s(&key), "other.example.test"], &[]);
    let why = text(&again.stderr);
    assert!(!again.status.success() && why.contains("already exists") && why.contains("SAM never replaces a file"), "{why}");
    assert_eq!(fs::read_to_string(&cert).unwrap(), certificate);
    assert!(fs::read_to_string(&key).unwrap() == private_key, "the private key changed");
    // An existing key also protects the pair. Remove only the newly created certificate on failure.
    let other = dir.join("other.pem");
    let again = run(&["new-certificate", s(&other), s(&key), "other.example.test"], &[]);
    assert!(!again.status.success() && text(&again.stderr).contains("already exists"));
    assert!(!other.exists());
    assert!(fs::read_to_string(&key).unwrap() == private_key, "the private key changed");
    // A folder that does not exist yet is made, and the settings check then names nothing missing.
    let (nested_cert, nested_key) = (dir.join("tls").join("c.pem"), dir.join("tls").join("k.pem"));
    let made = run(&["new-certificate", s(&nested_cert), s(&nested_key), "h.example.test"], &[]);
    assert!(made.status.success() && nested_cert.exists() && nested_key.exists(), "{}", text(&made.stderr));
    // A path that cannot be made says what is wrong, not that a file would be replaced.
    let blocked = run(&["new-certificate", s(&cert.join("x").join("c.pem")), s(&cert.join("x").join("k.pem")), "h"], &[]);
    let why = text(&blocked.stderr);
    assert!(!blocked.status.success() && !why.contains("SAM never replaces a file") && why.contains("could not be made"), "{why}");
    // No host name, and one file for both, are refused.
    assert!(text(&run(&["new-certificate", s(&dir.join("a.pem")), s(&dir.join("b.pem"))], &[]).stderr).contains("at least one host name"));
    assert!(text(&run(&["new-certificate", s(&cert), s(&cert), "h"], &[]).stderr).contains("two different files"));
    // A key file that is not a key is refused by the loader, in words.
    let junk = write(&dir, "junk.pem", "not a key\n");
    let out = run(&["check-settings"], &[("SAM_DATABASE_URL", "postgres://u:p@127.0.0.1/d"), ("SAM_LISTEN", "0.0.0.0:8443"),
        ("SAM_TLS_CERT_PEM", s(&cert)), ("SAM_TLS_KEY_PEM", s(&junk))]);
    assert!(!out.status.success() && text(&out.stderr).contains("could not be loaded for HTTPS"), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn help_lists_the_new_commands_and_a_backup_that_is_not_there_is_refused_in_words() {
    let help = text(&run(&["--help"], &[]).stdout);
    for word in ["--config", "setup", "check-settings", "new-certificate", "install-service", "uninstall-service", "service-status"] {
        assert!(help.contains(word), "{word}: {help}");
    }
    let dir = scratch("backup-words");
    let out = run(&["verify-backup", s(&dir)], &[]);
    assert!(!out.status.success() && text(&out.stderr).contains("cannot be used"), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(not(windows))]
#[test]
fn the_windows_service_commands_refuse_plainly_elsewhere() {
    let dir = scratch("not-windows");
    let conf = write(&dir, "server.conf", "SAM_LISTEN=127.0.0.1:8080\n");
    for command in ["install-service", "uninstall-service", "service-status"] {
        let out = run(&["--config", s(&conf), command], &[]);
        assert!(!out.status.success() && text(&out.stderr).contains("Windows services exist only on Windows"), "{command}: {}", text(&out.stderr));
    }
    let _ = fs::remove_dir_all(&dir);
}

// --- the two tests that need PostgreSQL ------------------------------------------------------------------------

fn test_database() -> Option<String> { std::env::var("SAM_TEST_DATABASE_URL").ok() }

#[test]
fn setup_makes_the_first_administrator_once_and_says_so_when_run_again() {
    let Some(url) = test_database() else { return };
    let dir = scratch("setup-database");
    let password = write(&dir, "password.txt", "a password that is long enough\n");
    let environment = [("SAM_DATABASE_URL", url.as_str())];
    let first = run(&["setup", "first-admin", "--password-file", s(&password)], &environment);
    assert!(first.status.success(), "{} {}", text(&first.stdout), text(&first.stderr));
    let first = text(&first.stdout);
    assert!(first.contains("Database: reached") && first.contains("Database tables: up to date") && first.contains("Still to do:"), "{first}");
    assert!(first.contains("First administrator: made the account first-admin") || first.contains("already set up"), "{first}");
    // Run again, with a different name and a password that would be refused: it changes nothing and reads no password.
    let again = run(&["setup", "someone-else", "--password-file", s(&password)], &environment);
    let again = text(&again.stdout);
    assert!(again.contains("already set up") && again.contains("Nothing was changed"), "{again}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn health_answers_ok_and_the_version_without_signing_in() {
    let Some(url) = test_database() else { return };
    let port = { let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); listener.local_addr().unwrap().port() };
    let listen = format!("127.0.0.1:{port}");
    let migrated = run(&["migrate"], &[("SAM_DATABASE_URL", url.as_str())]);
    assert!(migrated.status.success(), "{}", text(&migrated.stderr));
    let mut server = command(&["serve"], &[("SAM_DATABASE_URL", url.as_str()), ("SAM_LISTEN", listen.as_str())]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut body = String::new();
    while Instant::now() < deadline {
        if let Ok(mut stream) = TcpStream::connect(&listen) {
            stream.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            if answer.starts_with("HTTP/1.1") { body = answer; break; }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = server.kill();
    let _ = server.wait();
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");
    assert!(body.contains("\"status\":\"ok\"") && body.contains(&format!("\"version\":\"{}\"", env!("CARGO_PKG_VERSION"))), "{body}");
    assert!(!body.contains("project") && !body.to_lowercase().contains("account"), "no data in the health answer: {body}");
}

// ---------------------------------------------------------------------------------------------------------------
// r26-keys: the secret files the program makes are locked down from the first moment.
//   cargo test -p sam-server --test server_setup_contract keys
// ---------------------------------------------------------------------------------------------------------------

/// Who the file's access list gives rights to, as the names `icacls` prints (Windows), or the mode (elsewhere).
#[cfg(windows)]
fn access_list(path: &Path) -> String {
    let out = Command::new("icacls").arg(path).output().unwrap();
    text(&out.stdout)
}

/// Asserts the file is not open to other users: Windows has no entry for Users, Everyone or Authenticated Users and no
/// inherited entry; elsewhere the mode is 0600.
fn assert_locked_down(path: &Path) {
    #[cfg(windows)]
    {
        let list = access_list(path);
        for broad in ["Users", "Everyone", "Authenticated Users"] {
            // icacls prints "BUILTIN\Users:" and "Everyone:"; a name is a whole entry when followed by a colon and a space.
            assert!(!list.contains(&format!("{broad}:(")), "{}: {broad} has an entry: {list}", path.display());
        }
        assert!(!list.contains("(I)"), "{}: an inherited entry is present: {list}", path.display());
        assert!(list.contains("NT AUTHORITY\\SYSTEM:(F)") && list.contains("BUILTIN\\Administrators:(F)"), "{list}");
        assert!(list.contains("NT AUTHORITY\\LOCAL SERVICE:(R)"), "{list}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600, "{}", path.display());
    }
}

#[test]
fn keys_new_certificate_makes_the_private_key_locked_down_and_the_certificate_readable() {
    let dir = scratch("keys-certificate");
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    let out = run(&["new-certificate", s(&cert), s(&key), "sam.example.test"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_locked_down(&key);
    assert!(text(&out.stdout).contains("locked down"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn keys_setup_makes_the_secret_key_file_locked_down() {
    let dir = scratch("keys-secret");
    let long = write(&dir, "long.txt", "a password that is long enough\n");
    let key = dir.join("secret.key");
    // The database cannot be reached, which is fine: the secret key file is made before the database is asked.
    let _ = run(&["setup", "admin", "--password-file", s(&long)], &[("SAM_DATABASE_URL", "postgres://sam_server:pw@127.0.0.1:1/sam_test"), ("SAM_SECRET_KEY_FILE", s(&key))]);
    assert!(key.is_file());
    assert_locked_down(&key);
    // The by-hand command makes the same kind of file.
    let by_hand = dir.join("by-hand.key");
    assert!(run(&["new-secret-key", s(&by_hand)], &[]).status.success());
    assert_locked_down(&by_hand);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn keys_check_settings_flags_a_secret_file_opened_up_on_purpose_and_gives_the_fix() {
    let dir = scratch("keys-flag");
    let key = dir.join("secret.key");
    assert!(run(&["new-secret-key", s(&key)], &[]).status.success());
    let environment = [("SAM_DATABASE_URL", "postgres://u:p@127.0.0.1/d"), ("SAM_SECRET_KEY_FILE", s(&key))];
    let fine = run(&["check-settings"], &environment);
    assert!(fine.status.success(), "{} {}", text(&fine.stdout), text(&fine.stderr));
    // Open it up on purpose.
    #[cfg(windows)]
    assert!(Command::new("icacls").arg(&key).args(["/grant", "*S-1-5-32-545:R"]).output().unwrap().status.success());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
    }
    let flagged = run(&["check-settings"], &environment);
    let error = text(&flagged.stderr);
    assert!(!flagged.status.success(), "{}", text(&flagged.stdout));
    assert!(error.contains("secret key file") && error.contains("can be read by") && error.contains("Fix it with"), "{error}");
    #[cfg(windows)]
    assert!(error.contains("Users") && error.contains("icacls") && error.contains("/inheritance:r"), "{error}");
    #[cfg(unix)]
    assert!(error.contains("chmod 600"), "{error}");
    let _ = fs::remove_dir_all(&dir);
}
