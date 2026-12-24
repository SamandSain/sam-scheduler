//! SAM's log on this computer, and the report a person can email to us after a crash or a stall.
//! Every run writes `<SAM local data folder>\logs\run-<date>-<time>-<process>.log`: the version and system, the names of
//! the commands and windows used, errors, and every moment SAM did not answer. Names of projects, activities, files and
//! folders are left out (`without_names`). Nothing is sent from here.
//!
//! A run holds a `.running` file beside its log, locked while it runs and taken away when it closes. A `.running` file
//! nobody holds is a run that ended without closing (`earlier_end`).
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock, atomic::{AtomicBool, AtomicU64, Ordering}},
    time::{Duration, Instant, SystemTime},
};

/// How many logs stay.
pub const KEEP_LOGS: usize = 10;
/// SAM has stalled when one picture of its window takes this long.
pub const STALL_SECONDS: u64 = 10;
/// A log stops growing here, so a repeating error can never fill the disk.
const MAX_BYTES: u64 = 2_000_000;
const NOT_ANSWERING: &str = "SAM is not answering";
const ANSWERS_AGAIN: &str = "SAM answers again";

struct Run { file: File, path: PathBuf, written: u64, marker: PathBuf, _held: File, last: String, again: usize }

static RUN: Mutex<Option<Run>> = Mutex::new(None);
/// Milliseconds since `clock` when the picture being drawn was begun; 0 while SAM waits for the person.
static DRAWING: AtomicU64 = AtomicU64::new(0);
/// A system window (choosing a file) is open: the time belongs to the person.
static WAITING: AtomicBool = AtomicBool::new(false);
/// The length of the last stall, until it is told (`take_stall`).
static STALL: AtomicU64 = AtomicU64::new(0);

fn run() -> MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    u64::try_from(START.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX - 1) + 1
}

/// `<SAM local data folder>\logs`.
pub fn folder() -> Option<PathBuf> {
    crate::platform::local_folder().map(|d| d.join("logs"))
}

/// Begin this run's log and watch for stalls. Returns how the run before ended, when it ended without closing.
pub fn start(program: &str, version: &str) -> Option<Earlier> {
    let folder = folder()?;
    let earlier = earlier_end(&folder, computer_started());
    if start_in(&folder, program, version).is_err() {
        return earlier;
    }
    if let Some(earlier) = &earlier {
        line(match earlier.end { End::Stalled => "The run before this one ended while SAM was not answering.", End::NotClosed => "The run before this one ended without closing." });
    }
    let _ = std::thread::Builder::new().name("watch".into()).spawn(|| {
        let mut told = (0, 0);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let began = DRAWING.load(Ordering::Relaxed);
            if began == 0 || WAITING.load(Ordering::Relaxed) { continue; }
            let seconds = clock().saturating_sub(began) / 1000;
            // Said at ten seconds, then once a minute: a person who closes SAM by force leaves the last line behind.
            if seconds >= STALL_SECONDS && (told.0 != began || seconds >= told.1 + 60) {
                told = (began, seconds);
                line(&format!("{NOT_ANSWERING} ({seconds} seconds so far)."));
            }
        }
    });
    earlier
}

fn start_in(folder: &Path, program: &str, version: &str) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    fs::create_dir_all(folder).map_err(text)?;
    let stem = format!("run-{}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"), std::process::id());
    let path = folder.join(format!("{stem}.log"));
    let marker = folder.join(format!("{stem}.running"));
    let held = File::create(&marker).map_err(text)?;
    held.try_lock().map_err(|e| e.to_string())?;
    let file = OpenOptions::new().create(true).append(true).open(&path).map_err(text)?;
    *run() = Some(Run { file, path, written: 0, marker, _held: held, last: String::new(), again: 0 });
    line(&format!("{program} {version} started on {} {}.", std::env::consts::OS, std::env::consts::ARCH));
    for old in logs(folder).into_iter().skip(KEEP_LOGS) {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

/// One line of the log: the time and `text`. Does nothing before `start`.
pub fn line(text: &str) {
    let mut guard = run();
    let Some(run) = guard.as_mut() else { return };
    if run.written >= MAX_BYTES { return; }
    let text = text.trim().replace(['\r', '\n'], " | ");
    // The same line many times over (a warning at every picture) is one line and a count.
    if text == run.last { run.again += 1; return; }
    let again = std::mem::take(&mut run.again);
    let mut line = if again > 0 { format!("         ({again} more like it)\r\n") } else { String::new() };
    line.push_str(&format!("{} {text}\r\n", chrono::Local::now().format("%H:%M:%S")));
    run.last = text;
    if run.file.write_all(line.as_bytes()).is_ok() {
        run.written += line.len() as u64;
        if run.written >= MAX_BYTES { let _ = run.file.write_all(b"The log is full; the rest of this run is not written.\r\n"); }
    }
}

/// This run's log.
pub fn path() -> Option<PathBuf> {
    run().as_ref().map(|run| run.path.clone())
}

/// This run ends here (closed, or a crash that was already reported): the next start has nothing to ask about it.
pub fn finish(text: &str) {
    line(text);
    if let Some(run) = run().take() {
        let Run { marker, _held, .. } = run;
        drop(_held);
        let _ = fs::remove_file(marker);
    }
}

/// How an earlier run ended without closing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End { Stalled, NotClosed }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier { pub end: End, pub log: PathBuf }

/// The newest run that ended without closing, once: its `.running` file is taken away. A run that ended because the
/// computer was shut down is no news (`computer_started` is after its last line), unless SAM was not answering then.
fn earlier_end(folder: &Path, computer_started: Option<SystemTime>) -> Option<Earlier> {
    let mut left: Vec<PathBuf> = fs::read_dir(folder).ok()?.flatten().map(|e| e.path())
.filter(|p| p.extension().is_some_and(|e| e == "running")).collect();
    left.sort();
    let mut newest = None;
    for marker in left {
        // Held: that SAM is still open.
        let Ok(file) = File::open(&marker) else { continue };
        if file.try_lock().is_err() { continue; }
        drop(file);
        let _ = fs::remove_file(&marker);
        let log = marker.with_extension("log");
        let Ok(text) = fs::read_to_string(&log) else { continue };
        let stalled = text.rfind(NOT_ANSWERING).is_some_and(|at| !text[at..].contains(ANSWERS_AGAIN));
        let shut_down = matches!((computer_started, fs::metadata(&log).and_then(|m| m.modified())), (Some(started), Ok(last)) if started > last);
        if stalled || !shut_down {
            newest = Some(Earlier { end: if stalled { End::Stalled } else { End::NotClosed }, log });
        }
    }
    newest
}

/// When this computer was last started, where it can be read without asking the system (Windows writes this file as it starts).
fn computer_started() -> Option<SystemTime> {
    if !cfg!(windows) { return None; }
    let windows = std::env::var_os("SystemRoot")?;
    fs::metadata(Path::new(&windows).join("bootstat.dat")).ok()?.modified().ok()
}

/// The logs in `folder`, newest first.
pub fn logs(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder).map(|entries| entries.flatten().map(|e| e.path())
.filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("run-") && n.ends_with(".log"))).collect()).unwrap_or_default();
    found.sort();
    found.reverse();
    found
}

/// One picture of the window is being drawn, until the value is dropped.
#[must_use]
pub struct Drawing(());

pub fn drawing() -> Drawing {
    DRAWING.store(clock(), Ordering::Relaxed);
    Drawing(())
}

impl Drop for Drawing {
    fn drop(&mut self) {
        let began = DRAWING.swap(0, Ordering::Relaxed);
        if began == 0 || std::thread::panicking() { return; }
        let ms = clock().saturating_sub(began);
        if ms >= STALL_SECONDS * 1000 {
            STALL.store(ms / 1000, Ordering::Relaxed);
            line(&format!("{ANSWERS_AGAIN} after {} seconds.", ms / 1000));
        } else if ms >= 2000 {
            line(&format!("Slow: {}.{} seconds.", ms / 1000, ms % 1000 / 100));
        }
    }
}

/// A system window is open on SAM's own thread (choosing a file), until the value is dropped: no stall.
#[must_use]
pub struct Waiting(());

pub fn waiting_for_person() -> Waiting {
    WAITING.store(true, Ordering::Relaxed);
    Waiting(())
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if DRAWING.load(Ordering::Relaxed) != 0 { DRAWING.store(clock(), Ordering::Relaxed); }
        WAITING.store(false, Ordering::Relaxed);
    }
}

/// The seconds SAM did not answer, once after each stall.
pub fn take_stall() -> Option<u64> {
    Some(STALL.swap(0, Ordering::Relaxed)).filter(|seconds| *seconds > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sam-run-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_run_that_did_not_close_is_told_once_and_a_shut_down_is_not() {
        let dir = dir("ends");
        let leave = |stem: &str, text: &str| {
            fs::write(dir.join(format!("{stem}.log")), text).unwrap();
            fs::write(dir.join(format!("{stem}.running")), "").unwrap();
        };
        leave("run-1", "10:00:00 SAM Scheduler started\r\n");
        assert_eq!(earlier_end(&dir, None).unwrap().end, End::NotClosed);
        assert_eq!(earlier_end(&dir, None), None, "told once");
        let later = SystemTime::now() + Duration::from_secs(60);
        leave("run-2", "10:00:00 SAM Scheduler started\r\n");
        assert_eq!(earlier_end(&dir, Some(later)), None, "the computer was shut down");
        leave("run-3", "10:00:00 SAM is not answering (10 seconds so far).\r\n");
        assert_eq!(earlier_end(&dir, Some(later)).unwrap().end, End::Stalled);
        leave("run-4", "10:00:00 SAM is not answering (10 seconds so far).\r\n10:00:20 SAM answers again after 20 seconds.\r\n");
        assert_eq!(earlier_end(&dir, None).unwrap().end, End::NotClosed);
        // An open SAM holds its file.
        leave("run-5", "10:00:00 SAM Scheduler started\r\n");
        let held = File::open(dir.join("run-5.running")).unwrap();
        held.try_lock().unwrap();
        assert_eq!(earlier_end(&dir, None), None);
        assert!(dir.join("run-5.running").exists());
        drop(held);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_writes_its_log_notices_a_stall_and_closes() {
        let dir = dir("run");
        for i in 0..14 { fs::write(dir.join(format!("run-2020010{i:02}-000000-1.log")), "old").unwrap(); }
        start_in(&dir, "SAM Scheduler", "9.9.9").unwrap();
        line("Command: Schedule");
        for _ in 0..500 { line("WARN from the drawing library"); }
        let log = path().unwrap();
        assert_eq!(logs(&dir).len(), KEEP_LOGS);
        assert_eq!(earlier_end(&dir, None), None, "this run is open");
        // A stall is what the drawing took; the time a person chooses a file does not count.
        clock();
        let picture = drawing();
        DRAWING.store(1, Ordering::Relaxed);
        while clock() < 5 { std::thread::sleep(Duration::from_millis(1)); }
        drop(waiting_for_person());
        assert!(DRAWING.load(Ordering::Relaxed) > 1);
        drop(picture);
        assert_eq!(take_stall(), None);
        STALL.store(12, Ordering::Relaxed);
        assert_eq!((take_stall(), take_stall()), (Some(12), None));
        finish("Closed.");
        assert_eq!(earlier_end(&dir, None), None);
        let text = fs::read_to_string(log).unwrap();
        assert!(text.contains("Command: Schedule") && text.contains("Closed.") && text.contains("(499 more like it)"), "{text}");
        assert!(text.lines().count() < 10, "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
