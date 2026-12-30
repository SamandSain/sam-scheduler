//! The server's log (r25-server-setup): every line goes to the console, and also to one file a day in the log folder
//! when there is one (SAM_LOG_DIR, or the Windows service's own folder). The newest 30 files are kept. File names and
//! the time at the start of each line are in UTC.
use std::{fs, io::Write, path::{Path, PathBuf}, sync::Mutex, time::{SystemTime, UNIX_EPOCH}};

const KEEP_FILES: usize = 30;

struct Log { dir: PathBuf, day: String, file: Option<fs::File> }

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// The calendar date and time (UTC) of a count of seconds since 1970 (civil-from-days).
pub(crate) fn utc_parts(seconds: u64) -> (String, String) {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (format!("{year:04}-{month:02}-{day:02}"), format!("{:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60))
}

/// The names of the log files to remove so only the newest `keep` remain (names sort by date).
pub(crate) fn expired(mut names: Vec<String>, keep: usize) -> Vec<String> {
    names.retain(|name| name.starts_with("server-") && name.ends_with(".log"));
    names.sort();
    let drop = names.len().saturating_sub(keep);
    names.truncate(drop);
    names
}

/// Starts writing the log into `dir` (made when missing). Returns a message when the folder cannot be used.
pub(crate) fn start(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| format!("The log folder {} could not be created: {error}", dir.display()))?;
    if let Ok(mut log) = LOG.lock() { *log = Some(Log { dir: dir.to_path_buf(), day: String::new(), file: None }); }
    Ok(())
}

fn write_to_file(text: &str) {
    let Ok(mut guard) = LOG.lock() else { return };
    let Some(log) = guard.as_mut() else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (date, time) = utc_parts(now);
    if log.day != date || log.file.is_none() {
        log.file = fs::OpenOptions::new().create(true).append(true).open(log.dir.join(format!("server-{date}.log"))).ok();
        log.day = date.clone();
        let names = fs::read_dir(&log.dir).map(|entries| entries.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
        for name in expired(names, KEEP_FILES) { let _ = fs::remove_file(log.dir.join(name)); }
    }
    if let Some(file) = log.file.as_mut() {
        for line in text.lines() { let _ = writeln!(file, "{date}T{time}Z {line}"); }
    }
}

/// A line of the log (console and file).
pub(crate) fn line(text: &str) {
    println!("{text}");
    write_to_file(text);
}

/// From now on an error that ends a piece of the server's work is written to the log with its place in the program; the
/// server itself goes on. Without it a Windows service left no trace of one.
pub(crate) fn keep_errors() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if sam_domain::problem_report::is_expected() { return; }
            write_to_file(&format!("SAM server {} error: {info}", env!("CARGO_PKG_VERSION")));
            previous(info);
        }));
    });
}

/// A line of the log that reports a problem (error output and file).
pub(crate) fn problem(text: &str) {
    eprintln!("{text}");
    write_to_file(text);
}
