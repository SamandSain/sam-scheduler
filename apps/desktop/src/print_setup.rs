//! File > Print Setup. On Windows (r17) it is Windows' own Print Setup box, as the reference opens it (windows-print-setup.ps1:
//! comdlg32 PrintDlg with PD_PRINTSETUP): the printer and its Properties..., paper size and source, portrait or landscape.
//! SAM keeps the printer chosen there for its Print buttons and puts the paper and orientation into the layout's Page Setup,
//! which the reference keeps in step with the printer's. Elsewhere (macOS, and the window tests) SAM's own window lists the printers
//!. SAM's window lists the printers
//! Windows has, marks the default, and keeps the chosen printer for the Windows print dialog the Print buttons open
//! (windows_print.rs passes it to both print scripts, which pre-select it). Paper and orientation stay in Page Setup,
//! which SAM keeps per layout. The choice is a convenience file in the user's application data folder, never a record.
use crate::lang::{told, tr};
use crate::app::App;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

/// The open Print Setup window: the printers (while the lookup runs, None), the default one and the pick.
pub(crate) struct PrintSetup {
    /// Windows' own box, while it is open in its own process: its answer (None: cancelled).
    #[allow(dead_code)]
    native: Option<Receiver<Result<Option<NativeChoice>, String>>>,
    lookup: Option<Receiver<Result<Printers, String>>>,
    printers: Option<Result<Printers, String>>,
    chosen: Option<String>,
}

/// Whether Windows lists a printer: 0 not asked yet, 1 asking, 2 yes, 3 none.
static PRINTER_STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The standard behaviour greys File > Page Setup, Print Setup, Print Preview and Print and the Print toolbar when Windows has no printer
///. Some(false) once
/// Windows has answered that it lists none; None while unknown, unreadable or in a headless build, when SAM leaves
/// them on. The list is read once in the background (the Print Setup window refreshes it).
pub(crate) fn printer_installed() -> Option<bool> {
    use std::sync::atomic::Ordering::Relaxed;
    if cfg!(any(not(windows), test)) {
        return None;
    }
    match PRINTER_STATE.load(Relaxed) {
        2 => Some(true),
        3 => Some(false),
        0 if PRINTER_STATE.compare_exchange(0, 1, Relaxed, Relaxed).is_ok() => {
            std::thread::spawn(|| note_printers(&list_printers()));
            None
        }
        _ => None,
    }
}

/// Keep what a printer lookup found for `printer_installed` (an unreadable list leaves printing on).
fn note_printers(found: &Result<Printers, String>) {
    let state = match found {
        Ok(p) if p.names.is_empty() => 3,
        _ => 2,
    };
    PRINTER_STATE.store(state, std::sync::atomic::Ordering::Relaxed);
}

/// The printers Windows lists and its default printer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Printers {
    pub names: Vec<String>,
    pub default: Option<String>,
}

fn choice_file() -> Option<PathBuf> {
    sam_storage::platform::config_file("print-setup.txt")
}

/// The printer the user chose in Print Setup (None: Windows' own default).
pub(crate) fn chosen() -> Option<String> {
    let text = std::fs::read_to_string(choice_file()?).ok()?;
    parse_choice(&text)
}

pub(crate) fn parse_choice(text: &str) -> Option<String> {
    text.lines().next().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned)
}

pub(crate) fn save_choice(name: Option<&str>) {
    let Some(file) = choice_file() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, name.map(|n| format!("{n}\n")).unwrap_or_default());
}

/// Reads Windows' printer list from the fixed script's JSON output.
pub(crate) fn parse_printers(json: &str) -> Result<Printers, String> {
    let value: serde_json::Value = serde_json::from_str(json.trim()).map_err(|e| format!("The printer list could not be read: {e}"))?;
    let names = match value.get("names") {
        Some(serde_json::Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        Some(serde_json::Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    };
    let default = value.get("default").and_then(|v| v.as_str()).filter(|d| !d.is_empty()).map(str::to_owned);
    Ok(Printers { names, default })
}

#[cfg(windows)]
fn list_printers() -> Result<Printers, String> {
    use std::os::windows::process::CommandExt;
    const SCRIPT: &str = "Add-Type -AssemblyName System.Drawing; $s = New-Object System.Drawing.Printing.PrinterSettings; \
        $n = @([System.Drawing.Printing.PrinterSettings]::InstalledPrinters); \
        [Console]::Out.Write((ConvertTo-Json -Compress @{ names = $n; default = $(if ($s.IsDefaultPrinter) { $s.PrinterName } else { '' }) }))";
    let out = std::process::Command::new("powershell.exe")
.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
.creation_flags(0x0800_0000)
.output().map_err(|e| format!("Windows printers could not be listed: {e}"))?;
    if !out.status.success() {
        return Err(format!("Windows printers could not be listed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    parse_printers(&String::from_utf8_lossy(&out.stdout))
}
#[cfg(not(windows))]
fn list_printers() -> Result<Printers, String> {
    Ok(Printers::default())
}

/// What Windows' Print Setup box answered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NativeChoice {
    pub printer: String,
    pub landscape: bool,
    /// The Windows paper number (DMPAPER_*).
    pub paper: u32,
}

/// Reads the box's answer: "Cancel", or its JSON.
pub(crate) fn parse_native(text: &str) -> Result<Option<NativeChoice>, String> {
    let text = text.trim();
    if text == "Cancel" {
        return Ok(None);
    }
    let v: serde_json::Value = serde_json::from_str(text).map_err(|_| "Windows' Print Setup returned an unrecognized answer.".to_string())?;
    let printer = v.get("printer").and_then(|p| p.as_str()).filter(|p| !p.is_empty()).ok_or("Windows' Print Setup returned no printer.")?;
    Ok(Some(NativeChoice {
        printer: printer.to_owned(),
        landscape: v.get("landscape").and_then(serde_json::Value::as_bool).unwrap_or(false),
        paper: v.get("paper").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32,
    }))
}

/// Opens Windows' own Print Setup box in its own process and waits for the answer (the fixed, embedded script; the job on stdin).
#[cfg(windows)]
#[allow(dead_code)]
fn native_print_setup(job: &serde_json::Value) -> Result<Option<NativeChoice>, String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const SCRIPT: &str = include_str!("windows-print-setup.ps1");
    let mut child = std::process::Command::new("powershell.exe")
.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-STA", "-Command", SCRIPT])
.creation_flags(0x0800_0000)
.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
.spawn().map_err(|e| format!("it could not start: {e}"))?;
    let bytes = serde_json::to_vec(job).map_err(|e| e.to_string())?;
    let sent = child.stdin.take().ok_or("its input could not be opened")?.write_all(&bytes);
    let out = child.wait_with_output().map_err(|e| format!("it did not return: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect());
    }
    sent.map_err(|e| e.to_string())?;
    parse_native(&String::from_utf8_lossy(&out.stdout))
}

impl App {
    /// File > Print Setup: Windows' own box on Windows, SAM's window elsewhere.
    pub(crate) fn open_print_setup(&mut self) {
        #[cfg(all(windows, not(test)))]
        {
            let page = self.layout_page_setup();
            let job = serde_json::json!({
                "printer": chosen(),
                "landscape": page.landscape,
                "paper": sam_domain::compat_page_setup::paper_number(page.paper),
            });
            let (tx, rx) = channel();
            std::thread::spawn(move || { let _ = tx.send(native_print_setup(&job)); });
            self.print_setup = Some(PrintSetup { native: Some(rx), lookup: None, printers: None, chosen: chosen() });
            return;
        }
        #[allow(unreachable_code)]
        self.open_print_setup_window();
    }

    /// SAM's own Print Setup window (the printers Windows lists).
    fn open_print_setup_window(&mut self) {
        let (tx, rx) = channel();
        // The headless build never asks Windows (a hidden PowerShell that outlasts the walk's frames): the window says so.
        if cfg!(test) {
            let _ = tx.send(Err("The printer list is not read in this build.".to_owned()));
        } else {
            // The browser starts no thread (and lists no printers): the answer is sent here.
            #[cfg(target_arch = "wasm32")]
            let _ = tx.send(list_printers());
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::spawn(move || { let _ = tx.send(list_printers()); });
        }
        self.print_setup = Some(PrintSetup { native: None, lookup: Some(rx), printers: None, chosen: chosen() });
    }

    /// Draws Print Setup while it is open (called once a frame).
    pub(crate) fn show_print_setup(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.print_setup.take() else { return };
        // Windows' own box: wait for its answer, then keep the printer and bring paper and orientation into Page Setup.
        if let Some(rx) = &w.native {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    self.print_setup = Some(w);
                }
                Ok(Ok(None)) => {}
                Ok(Ok(Some(c))) => {
                    save_choice(Some(&c.printer));
                    let mut said = format!("Printing uses {}.", c.printer);
                    if self.session.is_some() {
                        let mut page = self.layout_page_setup();
                        let before = page.clone();
                        page.landscape = c.landscape;
                        if let Some(paper) = crate::print::Paper::ALL.iter().copied().find(|p| u32::from(sam_domain::compat_page_setup::paper_number(*p)) == c.paper) {
                            page.paper = paper;
                        }
                        if page != before {
                            match self.apply_page_setup(&page) {
                                Ok(_) => said.push_str(" Page Setup takes its paper and orientation."),
                                Err(e) => said.push_str(&format!(" Page Setup kept its own paper and orientation: {e}")),
                            }
                        }
                    }
                    self.report(Ok(said));
                }
                Ok(Err(e)) => {
                    // Windows' box could not open: SAM's own window instead, with the reason.
                    self.report(Err(format!("Windows' Print Setup could not open ({e}); SAM's printer list is shown instead.")));
                    self.open_print_setup_window();
                }
                Err(_) => self.open_print_setup_window(),
            }
            return;
        }
        if let Some(rx) = &w.lookup {
            match rx.try_recv() {
                Ok(found) => { note_printers(&found); w.printers = Some(found); w.lookup = None; }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(_) => { w.printers = Some(Err("The printer list did not arrive.".into())); w.lookup = None; }
            }
        }
        let (mut ok, mut cancel) = (false, false);
        let shown = crate::theme::Modal::new(egui::Id::new("compat-print-setup")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 420.);
            crate::theme::heading(ui, "Print Setup");
            match &w.printers {
                None => { crate::kit::row(ui, |ui| { ui.spinner(); ui.label(tr("Looking for the printers installed on this computer…")); }); }
                Some(Err(e)) => { ui.colored_label(crate::theme::CRITICAL, told(e)); }
                Some(Ok(p)) if p.names.is_empty() => { ui.label(tr("No printer is installed in Windows. Save PDF still works from the Print window.")); }
                Some(Ok(p)) => {
                    let current = w.chosen.clone().or_else(|| p.default.clone());
                    let caption = ui.label(tr("Name"));
                    egui::ComboBox::from_id_salt("print-setup-printer").width(crate::kit::within(ui, 300.))
.selected_text(current.clone().unwrap_or_else(|| "Windows default printer".into()))
.show_ui(ui, |ui| {
                            for name in &p.names {
                                let label = if p.default.as_deref() == Some(name) { format!("{name} (default)") } else { name.clone() };
                                if ui.selectable_label(current.as_deref() == Some(name), told(label)).clicked() {
                                    w.chosen = Some(name.clone());
                                }
                            }
                        }).response.labelled_by(caption.id);
                    ui.weak(tr("Paper size and orientation are set in Page Setup for each layout."));
                }
            }
            crate::kit::rule(ui);
            (ok, cancel) = crate::dialogs::button_row(ui, "OK", w.printers.is_some());
        });
        cancel |= crate::kit::dismissed(&shown);
        if ok {
            save_choice(w.chosen.as_deref());
            self.report(Ok(match &w.chosen {
                Some(n) => format!("Printing uses {n}."),
                None => "Printing uses the Windows default printer.".into(),
            }));
        } else if !cancel {
            self.print_setup = Some(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_printer_list_reads_one_several_and_none() {
        assert_eq!(parse_printers(r#"{"names":["A","B"],"default":"B"}"#).unwrap(), Printers { names: vec!["A".into(), "B".into()], default: Some("B".into()) });
        assert_eq!(parse_printers(r#"{"names":"Only","default":""}"#).unwrap(), Printers { names: vec!["Only".into()], default: None });
        assert_eq!(parse_printers(r#"{"names":[],"default":""}"#).unwrap(), Printers::default());
        assert!(parse_printers("not json").is_err());
    }

    #[test]
    fn windows_print_setup_answers_are_read() {
        assert_eq!(parse_native("Cancel").unwrap(), None);
        assert_eq!(
            parse_native(r#"{"printer":"HP LaserJet","landscape":true,"paper":9,"paperName":"A4"}"#).unwrap(),
            Some(NativeChoice { printer: "HP LaserJet".into(), landscape: true, paper: 9 })
);
        assert!(parse_native("not json").is_err());
        assert!(parse_native(r#"{"printer":""}"#).is_err());
    }

    #[test]
    fn the_saved_choice_is_its_first_nonblank_line() {
        assert_eq!(parse_choice("HP LaserJet\n"), Some("HP LaserJet".into()));
        assert_eq!(parse_choice(""), None);
        assert_eq!(parse_choice("  \n"), None);
    }
}
