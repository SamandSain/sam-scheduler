//! Where SAM keeps its own files, and how it asks the computer to open one. SAM runs the same on Windows and macOS:
//! every site that needs SAM's settings folder, SAM's local data folder, the user's Documents folder or "open this
//! with the system" goes through here, never through an environment variable or a program name of its own.
//!
//! - Settings (`config_folder`): Windows `%APPDATA%\SAM` (as before, so existing files stay), macOS
//!   `~/Library/Application Support/SAM`, other Unix `$XDG_CONFIG_HOME/SAM` or `~/.config/SAM`.
//! - Local data (`local_folder`): Windows `%LOCALAPPDATA%\Sam Scheduler`, macOS
//!   `~/Library/Application Support/Sam Scheduler`, other Unix `$XDG_DATA_HOME/Sam Scheduler` or
//!   `~/.local/share/Sam Scheduler`.
use std::path::{Path, PathBuf};

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The user's home folder (Windows `USERPROFILE`, elsewhere `HOME`; either is accepted on both).
pub fn home_folder() -> Option<PathBuf> {
    if cfg!(windows) {
        env_path("USERPROFILE").or_else(|| env_path("HOME"))
    } else {
        env_path("HOME").or_else(|| env_path("USERPROFILE"))
    }
}

/// The user's Documents folder, where SAM suggests new files: the Windows shell's own (a redirected Documents too), else
/// the home folder's Documents (sam_domain::check_schedule::documents_folder, the one source).
pub fn documents_folder() -> Option<PathBuf> {
    sam_domain::check_schedule::documents_folder().or_else(|| home_folder().map(|home| home.join("Documents")))
}

/// The folder under the platform's per-user settings area that holds SAM's settings files.
pub fn config_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env_path("APPDATA").map(|d| d.join("SAM"))
    }
    #[cfg(target_os = "macos")]
    {
        home_folder().map(|h| h.join("Library").join("Application Support").join("SAM"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        env_path("XDG_CONFIG_HOME").or_else(|| home_folder().map(|h| h.join(".config"))).map(|d| d.join("SAM"))
    }
}

/// A settings file by name in SAM's settings folder.
pub fn config_file(name: &str) -> Option<PathBuf> {
    config_folder().map(|folder| folder.join(name))
}

/// The folder under the platform's per-user local data area that holds SAM's workspaces, logs and alias book.
pub fn local_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env_path("LOCALAPPDATA").or_else(|| home_folder().map(|h| h.join(".local").join("share"))).map(|d| d.join("Sam Scheduler"))
    }
    #[cfg(target_os = "macos")]
    {
        let home = home_folder()?;
        let new = home.join("Library").join("Application Support").join("Sam Scheduler");
        // SAM 0.2.7 on a Mac kept its workspaces under ~/.local/share: keep using that folder until the new one exists,
        // so a tester's workspaces never disappear.
        let old = home.join(".local").join("share").join("Sam Scheduler");
        Some(if old.exists() && !new.exists() { old } else { new })
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        env_path("XDG_DATA_HOME").or_else(|| home_folder().map(|h| h.join(".local").join("share"))).map(|d| d.join("Sam Scheduler"))
    }
}

/// The program that opens a file or folder with the system: `cmd /c start` on Windows, `open` on macOS, `xdg-open`
/// elsewhere. Returns the program and the arguments before the path.
pub fn open_command() -> (&'static str, &'static [&'static str]) {
    if cfg!(windows) {
        ("cmd", &["/C", "start", ""])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    }
}

/// Open a file or folder with the system's own program for it, without waiting for that program.
pub fn open_with_system(path: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let (program, leading) = open_command();
    let mut command = Command::new(program);
    command.args(leading).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.spawn().map(|_| ()).map_err(|e| format!("Could not open {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_files_sit_in_sams_settings_folder() {
        if let Some(file) = config_file("recent-projects.json") {
            assert_eq!(file.file_name().unwrap(), "recent-projects.json");
            assert_eq!(file.parent().unwrap().file_name().unwrap(), "SAM");
        }
    }

    #[test]
    fn the_open_program_matches_the_platform() {
        let (program, _) = open_command();
        assert_eq!(program, if cfg!(windows) { "cmd" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
    }
}
