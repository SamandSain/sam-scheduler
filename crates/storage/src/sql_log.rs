//! Enable SQL Logging: The standard Database Configuration option that logs the SQL queries sent to
//! a SQL Server or the database database "for testing and analysis purposes" (help 26, Database
//! Configuration dialog box, page 570). SAM's SQL Server and the database readers and writers record each statement's
//! text here while a caller has turned logging on for its thread ([`with_sql_log`]); the reads run on the calling
//! thread (current-thread runtimes), so one operation's statements land in its alias's log. Only statement text is
//! written: never parameter values, logins or passwords (SAM never puts those in statement text).
use std::{
    cell::RefCell,
    io::Write as _,
    path::{Path, PathBuf},
};

thread_local! {
    static SINK: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Run `operation` with SQL logging to `log` on this thread (none: logging off), then restore the previous setting.
pub fn with_sql_log<R>(log: Option<&Path>, operation: impl FnOnce() -> R) -> R {
    let previous = SINK.with(|sink| sink.replace(log.map(Path::to_path_buf)));
    if let Some(log) = log {
        append(log, "-- SAM Scheduler: SQL logging on");
    }
    let result = operation();
    SINK.with(|sink| *sink.borrow_mut() = previous);
    result
}

/// Record one statement's text when this thread logs SQL. A log that cannot be written never fails the read.
pub(crate) fn record(sql: &str) {
    SINK.with(|sink| {
        if let Some(log) = sink.borrow().as_deref() {
            append(log, &sql.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    });
}

fn append(log: &Path, line: &str) {
    if let Some(folder) = log.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let stamp = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).format("%Y-%m-%dT%H:%M:%S%.3fZ");
        let _ = writeln!(file, "{stamp}\t{line}");
    }
}

/// The SQL log of one Database Configuration alias: %LOCALAPPDATA%\Sam Scheduler\logs\sql-<alias>.log.
pub fn alias_log(alias: &str) -> Option<PathBuf> {
    let name: String = alias.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    crate::database_configuration::sam_local_folder().map(|folder| folder.join("logs").join(format!("sql-{name}.log")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_are_logged_only_while_on_and_only_as_text() {
        let dir = std::env::temp_dir().join(format!("sam-sql-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = dir.join("sql-PMDB.log");
        record("SELECT 1");
        assert!(!log.exists(), "logging is off by default");
        with_sql_log(Some(&log), || {
            record("SELECT proj_id\n  FROM PROJECT");
            with_sql_log(None, || record("SELECT 'not logged'"));
            record("SELECT 2");
        });
        record("SELECT 3");
        let text = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[1].ends_with("\tSELECT proj_id FROM PROJECT"));
        assert!(lines[2].ends_with("\tSELECT 2"));
        assert!(!text.contains("not logged") && !text.contains("SELECT 3"));
        assert!(alias_log("Site/1").is_none_or(|path| path.ends_with("sql-COMPAT_Site_1.log")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
