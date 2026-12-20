//! SAM's own folders and "open with the system": the browser has none of them.
use std::path::{Path, PathBuf};

pub fn home_folder() -> Option<PathBuf> {
    None
}

pub fn documents_folder() -> Option<PathBuf> {
    None
}

pub fn config_folder() -> Option<PathBuf> {
    None
}

pub fn config_file(_name: &str) -> Option<PathBuf> {
    None
}

pub fn local_folder() -> Option<PathBuf> {
    None
}

pub fn open_with_system(_path: &Path) -> Result<(), String> {
    Err("Opening a file with another program is not available in the browser.".into())
}
