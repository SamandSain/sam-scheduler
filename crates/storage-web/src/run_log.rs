//! SAM's log in the browser: kept in the page (there is no folder), with the names of `sam_storage::run_log`.
use std::{path::PathBuf, sync::{Mutex, MutexGuard, atomic::{AtomicU64, Ordering}}};

/// How many lines the page keeps.
const KEEP_LINES: usize = 400;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static DRAWING: Mutex<Option<sam_domain::clock::Instant>> = Mutex::new(None);
static STALL: AtomicU64 = AtomicU64::new(0);

fn held<T>(what: &'static Mutex<T>) -> MutexGuard<'static, T> {
    what.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End { Stalled, NotClosed }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier { pub end: End, pub log: PathBuf }

pub fn start(program: &str, version: &str) -> Option<Earlier> {
    line(&format!("{program} {version} started in a browser."));
    None
}

pub fn line(text: &str) {
    let mut lines = held(&LINES);
    if lines.len() >= KEEP_LINES { lines.remove(1); }
    lines.push(format!("{} {}", chrono::Local::now().format("%H:%M:%S"), text.trim().replace(['\r', '\n'], " | ")));
}

/// The log so far.
pub fn text() -> String {
    held(&LINES).join("\r\n")
}

pub fn path() -> Option<PathBuf> {
    None
}

pub fn finish(text: &str) {
    line(text);
}

#[must_use]
pub struct Drawing(());

pub fn drawing() -> Drawing {
    *held(&DRAWING) = Some(sam_domain::clock::Instant::now());
    Drawing(())
}

impl Drop for Drawing {
    fn drop(&mut self) {
        let Some(began) = held(&DRAWING).take() else { return };
        let seconds = began.elapsed().as_secs();
        if seconds >= 10 {
            STALL.store(seconds, Ordering::Relaxed);
            line(&format!("SAM answers again after {seconds} seconds."));
        } else if seconds >= 2 {
            line(&format!("Slow: {seconds} seconds."));
        }
    }
}

pub fn take_stall() -> Option<u64> {
    Some(STALL.swap(0, Ordering::Relaxed)).filter(|seconds| *seconds > 0)
}
