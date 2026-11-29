//! Submit the table page plan through the Windows Forms print dialog and spooler.
use crate::print::PageSetup;
use serde_json::json;
use std::{io::Write, os::windows::process::CommandExt, process::{Command, Stdio}};

/// renderer (Windows.Data.Pdf) and the same Windows Forms print dialog and spooler.
const WINDOWS_PDF_PRINT: &str = include_str!("windows-print-pdf.ps1");
/// The resolution each PDF page is drawn at for the printer (SAM's choice; unverified against the standard output).
const PDF_PRINT_DPI: u32 = 300;

/// Send a rendered PDF printout to a printer chosen in the Windows print dialog. The PDF goes to a new private file
/// in the temporary folder for Windows' PDF renderer and is removed afterwards. None when the dialog is cancelled.
pub(crate) fn submit_pdf(title: &str, pdf: &[u8], setup: &PageSetup, pages: usize) -> Result<Option<usize>, String> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!("sam-print-{}-{stamp}.pdf", std::process::id()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&path).and_then(|mut file| file.write_all(pdf))
.map_err(|e| format!("The printout could not be prepared for Windows printing: {e}"))?;
    let (width, height) = setup.page_pt();
    let bytes = serde_json::to_vec(&json!({
        "title": title, "path": path.display().to_string(), "paper": sam_domain::compat_page_setup::paper_number(setup.paper),
        "landscape": setup.landscape, "width": width, "height": height, "dpi": PDF_PRINT_DPI,
        "printer": crate::print_setup::chosen(),
    })).map_err(|e| e.to_string());
    let result = bytes.and_then(|bytes| run(WINDOWS_PDF_PRINT, &bytes, pages));
    let _ = std::fs::remove_file(&path);
    result
}

/// Run one of the fixed, embedded print scripts with the job on stdin; its receipt is "Cancel" or "Printed:N".
fn run(script: &str, bytes: &[u8], pages: usize) -> Result<Option<usize>, String> {
    // r19: the test and headless builds never open Windows' Print box (the window walk pressed Print and the real box
    if cfg!(any(feature = "headless-qa", test)) {
        let _ = (script, bytes, pages);
        return Err("Windows printing is not started in this build.".into());
    }
    // Data goes through stdin. The script is fixed and included in the application.
    let mut child = Command::new("powershell.exe")
.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-STA", "-Command", script])
.creation_flags(0x0800_0000) // CREATE_NO_WINDOW: the Forms dialog has its own window.
.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
.spawn().map_err(|e| format!("Windows printing could not start: {e}"))?;
    let sent = child.stdin.take().ok_or("Windows printing could not open its input.")?.write_all(bytes);
    let output = child.wait_with_output().map_err(|e| format!("Windows printing did not return: {e}"))?;
    if !output.status.success() {
        return Err(format!("Windows printing failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    sent.map_err(|e| format!("Windows printing did not receive the page plan: {e}"))?;
    let receipt = std::str::from_utf8(&output.stdout).map_err(|e| e.to_string())?.trim();
    if receipt == "Cancel" { return Ok(None); }
    let pages = receipt.strip_prefix("Printed:").and_then(|value| value.parse::<usize>().ok())
.filter(|count| *count > 0 && *count <= pages)
.ok_or("Windows printing returned an unrecognized receipt.")?;
    Ok(Some(pages))
}
