//! The Windows service commands of the server (r25-server-setup): `install-service`, `uninstall-service`,
//! `service-status` and the hidden `run-service` that Windows itself starts. The Windows plumbing is in the
//! sam-service-host crate; this file decides what the service runs and prepares its folders.
use crate::{logging, settings};
use std::{ffi::OsString, path::{Path, PathBuf}, process::ExitCode};

/// The folder of the server's logs when the service runs and SAM_LOG_DIR is not set.
pub(crate) fn default_log_dir() -> PathBuf {
    settings::default_path().parent().map(|dir| dir.join("logs")).unwrap_or_else(|| PathBuf::from("logs"))
}

/// The settings file the service will use: the one named by --config, or the default file; it must exist.
fn settings_for_service() -> Result<PathBuf, String> {
    match settings::file_used() {
        Some(file) => Ok(std::fs::canonicalize(file).map(strip_verbatim).unwrap_or_else(|_| file.to_path_buf())),
        None => Err(format!("There is no settings file. The service reads its settings from a file: make {} (see server.conf.example and the guide), or name another with sam-server --config FILE install-service.", settings::default_path().display())),
    }
}

/// Windows paths from `canonicalize` start with a double backslash, a question mark and a backslash (and a network share with
/// UNC after that); the service's command line is clearer without it.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") { return PathBuf::from(format!(r"\\{rest}")); }
    match text.strip_prefix(r"\\?\") { Some(rest) => PathBuf::from(rest), None => path }
}

/// Lets the service account write into a folder (made when missing). Returns the sentence to print.
fn allow_service_account(folder: &Path) -> String {
    if let Err(error) = std::fs::create_dir_all(folder) { return format!("  {}: could not be created ({error}). Create it and give {} Modify rights.", folder.display(), sam_service_host::ACCOUNT); }
    let grant = format!("{}:(OI)(CI)M", sam_service_host::ACCOUNT.replace("LocalService", "LOCAL SERVICE"));
    match std::process::Command::new("icacls").arg(folder).arg("/grant").arg(&grant).output() {
        Ok(output) if output.status.success() => format!("  {}: the service account can write here.", folder.display()),
        _ => format!("  {}: give the service account write rights by hand:  icacls \"{}\" /grant \"{grant}\"", folder.display(), folder.display()),
    }
}

pub(crate) fn install() -> Result<String, String> {
    let settings_file = settings_for_service()?;
    let exe = std::env::current_exe().map_err(|error| format!("The server's own program file could not be found: {error}"))?;
    let arguments = [OsString::from("--config"), settings_file.clone().into_os_string(), OsString::from("run-service")];
    let mut report = sam_service_host::install(&exe, &arguments)?;
    report.push_str(&format!("\nIt runs {} with the settings file {}.", exe.display(), settings_file.display()));
    report.push_str("\nFolders the service must write to:");
    let log_dir = settings::var_os("SAM_LOG_DIR").map(PathBuf::from).unwrap_or_else(default_log_dir);
    report.push_str(&format!("\n{}", allow_service_account(&log_dir)));
    for name in ["SAM_BACKUP_DIR", "SAM_BACKUP_COPY_DIR", "SAM_XER_EXPORT_DIR", "SAM_REPORT_EXPORT_DIR"] {
        if let Some(folder) = settings::var_os(name) { report.push_str(&format!("\n{}", allow_service_account(Path::new(&folder)))); }
    }
    report.push_str(&format!("\nThe key and secret key files that new-certificate, setup and new-secret-key make are locked down by the program itself: only SYSTEM, the administrators, the account that made them and the {} account can read them (see it with icacls FILE). For files from elsewhere (a key from your certificate authority, the settings file), lock them down with icacls FILE /inheritance:r /grant:r \"SYSTEM:F\" \"Administrators:F\" \"NT AUTHORITY\\LOCAL SERVICE:R\" (sam-server check-settings names any key file that is open). If you run the service under another account, give that account read access: icacls FILE /grant \"DOMAIN\\ACCOUNT:R\".", sam_service_host::ACCOUNT));
    Ok(report)
}

pub(crate) fn uninstall() -> Result<String, String> { sam_service_host::uninstall() }

pub(crate) fn status() -> Result<String, String> { sam_service_host::status() }

/// What Windows runs for the service: serve until told to stop. The result is the service's exit code, so a failed
/// start is reported to Windows and the service's restart-after-failure setting applies.
fn service_body(stop: std::sync::mpsc::Receiver<()>) -> u32 {
    let log_dir = settings::var_os("SAM_LOG_DIR").map(PathBuf::from).unwrap_or_else(default_log_dir);
    if let Err(message) = logging::start(&log_dir) { eprintln!("{message}"); }
    logging::line("SAM server service starting.");
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => { logging::problem(&format!("The server could not start its runtime: {error}")); return 1; }
    };
    let (stopped, wait) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || { let _ = stop.recv(); let _ = stopped.send(()); });
    let result = runtime.block_on(crate::serve_command(async move { let _ = wait.await; }));
    match result {
        Ok(()) => { logging::line("SAM server service stopped."); 0 }
        Err(error) => { logging::problem(&format!("SAM server service stopped because: {error}")); 1 }
    }
}

pub(crate) fn run_as_service() -> ExitCode {
    match sam_service_host::run(service_body) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => { eprintln!("{message}"); ExitCode::FAILURE }
    }
}

#[cfg(test)]
mod tests {
    use super::strip_verbatim;
    use std::path::PathBuf;

    #[test]
    fn the_verbatim_prefix_is_removed_from_drive_and_share_paths() {
        assert_eq!(strip_verbatim(PathBuf::from(r"\\?\C:\ProgramData\SAM Scheduler Server\server.conf")), PathBuf::from(r"C:\ProgramData\SAM Scheduler Server\server.conf"));
        assert_eq!(strip_verbatim(PathBuf::from(r"\\?\UNC\host\share\server.conf")), PathBuf::from(r"\\host\share\server.conf"));
        assert_eq!(strip_verbatim(PathBuf::from(r"C:\plain\server.conf")), PathBuf::from(r"C:\plain\server.conf"));
    }
}
