//! Unattended XER import and export from one batch file (EXCHANGE-015): `sam-scheduler batch CONFIG.json NEW_LOG.json`.
//! The rules, the file format and the log are in `sam_commands::xer_batch`.
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler batch CONFIG.json NEW_LOG.json\nRuns the XER import and export jobs in CONFIG.json against its SQLite workspace and writes a create-only JSON log of every job with file digests and project revisions. Exit: 0 every job succeeded; 2 the batch file, log path or workspace cannot be used (nothing ran); 4 at least one job failed (the log says which).";

pub fn run(args: &[&str]) -> Result<u8, String> {
    let [config_path, log_path] = args else { return Err(format!("Use:\n{HELP}")) };
    let config_path = Path::new(config_path);
    let log_path = Path::new(log_path);
    if log_path.exists() {
        return Err(format!("{}: the log already exists; choose a new log filename.", log_path.display()));
    }
    let bytes = sam_compare::read_json_bytes(config_path)?;
    let config = sam_commands::xer_batch::parse(&bytes)?;
    let base = config_path.parent().unwrap_or(Path::new("."));
    let workspace = if Path::new(&config.workspace).is_absolute() { Path::new(&config.workspace).to_path_buf() } else { base.join(&config.workspace) };
    if !workspace.is_file() {
        return Err(format!("{}: the workspace file does not exist. Create it with workspace create.", workspace.display()));
    }
    let mut store = Workspace::open(&workspace)?;
    let report = sam_commands::xer_batch::run(&config, &bytes, base, &mut store);
    let json = serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?;
    super::write_new(log_path, &json).map_err(|e| format!("{e}; the jobs ran: {} succeeded, {} failed, {} skipped", report.succeeded, report.failed, report.skipped))?;
    println!("Batch log written: {}. {} succeeded, {} failed, {} skipped.", log_path.display(), report.succeeded, report.failed, report.skipped);
    Ok(report.exit_code)
}
