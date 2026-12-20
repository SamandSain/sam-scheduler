//! Crash reports are written to a folder on the computer; the browser has none.
use std::path::{Path, PathBuf};

pub fn folder() -> Option<PathBuf> {
    None
}

pub fn install(_program: &'static str, _version: &'static str) {}

pub fn pending_notice() -> Option<PathBuf> {
    None
}

pub fn mark_shown(_report: &Path) {}
