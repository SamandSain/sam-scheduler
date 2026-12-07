//! Crash reports (r23-import, B3). A panic hook writes a plain text report (the time, the SAM version, the panic
//! message and place and a backtrace) to `<SAM local data folder>\crash-reports\` and sends nothing anywhere; the report
//! stays on this computer. The newest 20 stay. On the next start the app shows a one-line notice naming the report
//! (`pending_notice`, then `mark_shown`). The desktop app and the command line install the same hook.
use std::path::{Path, PathBuf};

/// How many crash reports stay.
pub const KEEP_CRASH_REPORTS: usize = 20;
const SHOWN: &str = "shown.txt";

/// `<SAM local data folder>\crash-reports`.
pub fn folder() -> Option<PathBuf> {
    crate::platform::local_folder().map(|d| d.join("crash-reports"))
}

/// Install the hook: the report is written first, then the previous hook runs (the standard message). Safe to call once at start.
pub fn install(program: &'static str, version: &'static str) {
    install_into(program, version, folder());
}

/// `install` writing to `folder` (None writes nothing).
pub fn install_into(program: &'static str, version: &'static str, folder: Option<PathBuf>) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(folder) = &folder {
            let _ = write_report(folder, program, version, info);
        }
        previous(info);
    }));
}

/// Write one report for `info` into `folder` and prune to the newest 20. Returns the report's path.
pub fn write_report(folder: &Path, program: &str, version: &str, info: &std::panic::PanicHookInfo<'_>) -> Result<PathBuf, String> {
    let message = if let Some(text) = info.payload().downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = info.payload().downcast_ref::<String>() {
        text.clone()
    } else {
        "(no message)".to_owned()
    };
    let place = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "(unknown place)".into());
    let thread = std::thread::current().name().unwrap_or("(unnamed)").to_owned();
    let backtrace = std::backtrace::Backtrace::force_capture();
    write_text(folder, program, version, &message, &place, &thread, &backtrace.to_string())
}

fn write_text(folder: &Path, program: &str, version: &str, message: &str, place: &str, thread: &str, backtrace: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    let when = chrono::DateTime::from_timestamp(i64::try_from(now).map_err(|e| e.to_string())?, 0).ok_or("The current time is out of range")?;
    let stamp = when.format("%Y%m%d-%H%M%S").to_string();
    let mut path = folder.join(format!("crash-{stamp}.txt"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("crash-{stamp}-{n}.txt"));
        n += 1;
    }
    let text = format!(
        "{program} {version} stopped unexpectedly.\r\nTime (UTC): {}\r\nThread: {thread}\r\nMessage: {message}\r\nPlace: {place}\r\n\r\n\
         This report stays on this computer; SAM sends nothing anywhere. Send it to support only if you choose to.\r\n\r\nBacktrace:\r\n{backtrace}\r\n",
        when.format("%Y-%m-%d %H:%M:%S"),
);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    prune(folder);
    Ok(path)
}

/// The crash reports in `folder`, newest first.
pub fn reports(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
.map(|entries| {
            entries
.filter_map(|e| e.ok().map(|e| e.path()))
.filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt")))
.collect()
        })
.unwrap_or_default();
    // The stamp in the name sorts by time; "-2" suffixes (two in one second) follow their first.
    found.sort_by_key(|p| p.file_stem().map(|s| s.to_os_string()));
    found.reverse();
    found
}

fn prune(folder: &Path) {
    for old in reports(folder).into_iter().skip(KEEP_CRASH_REPORTS) {
        let _ = std::fs::remove_file(old);
    }
}

/// The newest report the person has not been told about yet, if any: the app shows one line naming it, then `mark_shown`.
pub fn pending_notice() -> Option<PathBuf> {
    pending_in(&folder()?)
}

pub fn pending_in(folder: &Path) -> Option<PathBuf> {
    let newest = reports(folder).into_iter().next()?;
    let shown = std::fs::read_to_string(folder.join(SHOWN)).unwrap_or_default();
    (newest.file_name()?.to_str()? != shown.trim()).then_some(newest)
}

/// Remember that the notice for `report` was shown, so the next start does not show it again.
pub fn mark_shown(report: &Path) {
    if let (Some(folder), Some(name)) = (report.parent(), report.file_name().and_then(|n| n.to_str())) {
        let _ = std::fs::write(folder.join(SHOWN), name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crash report is written by the hook (time, version, message, place, backtrace), nothing else is sent, the
    /// notice shows once, and only the newest 20 stay.
    #[test]
    fn the_hook_writes_a_report_and_keeps_the_newest_twenty() {
        let dir = std::env::temp_dir().join(format!("sam-crash-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        install_into("SAM Scheduler", "9.9.9", Some(dir.clone()));
        let caught = std::panic::catch_unwind(|| panic!("the test panic"));
        assert!(caught.is_err());
        let _ = std::panic::take_hook();
        let written = reports(&dir);
        assert_eq!(written.len(), 1);
        let text = std::fs::read_to_string(&written[0]).unwrap();
        assert!(text.contains("SAM Scheduler 9.9.9") && text.contains("the test panic") && text.contains("Place:") && text.contains("Backtrace:"));
        assert_eq!(pending_in(&dir), Some(written[0].clone()));
        mark_shown(&written[0]);
        assert_eq!(pending_in(&dir), None);
        for i in 0..25 {
            write_text(&dir, "SAM Scheduler", "9.9.9", "again", "x", "t", &format!("{i}")).unwrap();
        }
        assert_eq!(reports(&dir).len(), KEEP_CRASH_REPORTS);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
