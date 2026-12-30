//! Crash reports (r23-import, B3). A panic hook writes a plain text report (the time, the SAM version, the panic
//! message and place and a backtrace) to `<SAM local data folder>\crash-reports\` and sends nothing anywhere; the report
//! stays on this computer until the person sends it. The newest 20 stay. The desktop app offers to email it as soon as SAM
//! has stopped (`install_then`), or on the next start (`pending_notice`, then `mark_shown`); the command line says where it is.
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

/// `install`, and `then` runs with the written report, on the thread that stopped.
pub fn install_then(program: &'static str, version: &'static str, then: impl Fn(&Path) + Send + Sync + 'static) {
    install_hook(program, version, folder(), then);
}

/// `install` writing to `folder` (None writes nothing).
pub fn install_into(program: &'static str, version: &'static str, folder: Option<PathBuf>) {
    install_hook(program, version, folder, |_| {});
}

fn install_hook(program: &'static str, version: &'static str, folder: Option<PathBuf>, then: impl Fn(&Path) + Send + Sync + 'static) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if sam_domain::problem_report::is_expected() { return; }
        // A closed output pipe or console is a normal end, not a crash: no report.
        if let Some(folder) = folder.as_ref().filter(|_| !is_closed_output(&panic_message(info))) {
            crate::run_log::line(&format!("{program} stopped unexpectedly: {}", sam_domain::problem_report::crash_message(&panic_message(info))));
            if let Ok(path) = write_report(folder, program, version, info) { then(&path); }
        }
        previous(info);
    }));
}

/// True for the message Rust's print macros panic with when the reader of the output has gone away (a pipe closed by
/// `head`, a closed console).
pub fn is_closed_output(message: &str) -> bool {
    message.starts_with("failed printing to stdout") || message.starts_with("failed printing to stderr")
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    if let Some(text) = info.payload().downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = info.payload().downcast_ref::<String>() {
        text.clone()
    } else {
        "(no message)".to_owned()
    }
}

/// Write one report for `info` into `folder` and prune to the newest 20. Returns the report's path.
pub fn write_report(folder: &Path, program: &str, version: &str, info: &std::panic::PanicHookInfo<'_>) -> Result<PathBuf, String> {
    let message = sam_domain::problem_report::crash_message(&panic_message(info));
    let place = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "(unknown place)".into());
    let thread = std::thread::current().name().unwrap_or("(unnamed)").to_owned();
    let backtrace = std::backtrace::Backtrace::force_capture();
    // With the addresses, and where SAM itself was loaded: the installed program carries no function names, so the places are
    // looked up in the build that was released.
    let text = format!("SAM loaded at: {:p}\r\n{backtrace:#}", write_report as *const ());
    write_text(folder, program, version, &message, &place, &thread, &text)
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
         This report stays on this computer until you send it to us.\r\n\r\nBacktrace:\r\n{backtrace}\r\n",
        when.format("%Y-%m-%d %H:%M:%S"),
);
    sam_domain::safe_files::write_replace(&path, text.as_bytes())?;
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

/// The newest report the person has not been told about yet, if any: the app offers to email it, then `mark_shown`.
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
        // A panic hook belongs to the entire process. Keep other tests' panics and
        // the test harness's own hook out of both the crash and closed-pipe cases.
        const CHILD: &str = "SAM_CRASH_REPORT_TEST_DIR";
        if let Some(dir) = std::env::var_os(CHILD) {
            let dir = PathBuf::from(dir);
            install_into("SAM Scheduler", "9.9.9", Some(dir.clone()));
            let pipe = std::panic::catch_unwind(|| panic!("{}", String::from("failed printing to stdout: Broken pipe (os error 32)")));
            assert!(pipe.is_err());
            assert!(reports(&dir).is_empty(), "no report for a closed pipe");
            assert!(std::panic::catch_unwind(|| panic!("the test panic")).is_err());
            return;
        }
        let dir = std::env::temp_dir().join(format!("sam-crash-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let child = std::process::Command::new(std::env::current_exe().unwrap())
.args(["--exact", "crash_report::tests::the_hook_writes_a_report_and_keeps_the_newest_twenty"])
.env(CHILD, &dir)
.output().unwrap();
        assert!(child.status.success(), "{}{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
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

    #[test]
    fn a_closed_output_pipe_is_recognized() {
        assert!(is_closed_output("failed printing to stdout: Broken pipe (os error 32)"));
        assert!(is_closed_output("failed printing to stderr: The pipe is being closed. (os error 232)"));
        assert!(!is_closed_output("index out of bounds"));
    }
}
