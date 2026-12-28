//! The SAM server as a Windows service (r25-server-setup). Windows only; elsewhere every function says so in plain
//! words. The server calls `install`, `uninstall`, `status` from its `install-service`, `uninstall-service` and
//! `service-status` commands, and `run` from `run-service`, which is the command the service itself starts.

/// The service's name for `sc.exe`, `Start-Service` and `net start`.
pub const SERVICE_NAME: &str = "SAMSchedulerServer";
/// The name shown in the Services window.
pub const DISPLAY_NAME: &str = "SAM Scheduler Server";
/// The account the service runs as: a built-in account with the least rights that still reads the settings file.
pub const ACCOUNT: &str = "NT AUTHORITY\\LocalService";

#[cfg(windows)]
mod host;
#[cfg(windows)]
pub use host::{install, run, status, uninstall};

#[cfg(not(windows))]
mod other {
    use std::{ffi::OsString, path::Path, sync::mpsc::Receiver};
    const ONLY_WINDOWS: &str = "Windows services exist only on Windows. On Linux, install the systemd unit that comes with the server (see the guide).";
    pub fn install(_exe: &Path, _arguments: &[OsString]) -> Result<String, String> { Err(ONLY_WINDOWS.into()) }
    pub fn uninstall() -> Result<String, String> { Err(ONLY_WINDOWS.into()) }
    pub fn status() -> Result<String, String> { Err(ONLY_WINDOWS.into()) }
    pub fn run(_body: fn(Receiver<()>) -> u32) -> Result<(), String> { Err(ONLY_WINDOWS.into()) }
}
#[cfg(not(windows))]
pub use other::{install, run, status, uninstall};

mod hidden;
pub use hidden::read_hidden;

mod private_file;
pub use private_file::{create_new_private, readable_by_others};
