//! for files"). A path box is a text box with a "Browse..." button beside it: Open for a file to read, Save for a new
//! file to write, Folder for a folder. A cancelled picker leaves the box as it was; the box stays typeable (and
//! pasteable) where no picker is available.
use eframe::egui;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An existing file to read.
    Open,
    /// A new file to write (SAM never replaces an existing file, so the picker does not ask to overwrite).
    Save,
    /// A folder.
    Folder,
}

/// A text box for a path with a "Browse..." button that fills it from the system picker. `width` is the text box's
/// width (`f32::INFINITY` takes the rest of the row less the button).
pub fn path_box(ui: &mut egui::Ui, value: &mut String, kind: Kind, title: &str, width: f32) -> egui::Response {
    ui.horizontal(|ui| {
        let button_room = 90.;
        let width = if width.is_finite() {
            // Long paths keep their file name visible: the box grows to the text, up to 520 points.
            let font = egui::TextStyle::Body.resolve(ui.style());
            let text_width = ui.painter().layout_no_wrap(value.clone(), font, egui::Color32::WHITE).size().x + 14.;
            width.max(text_width.min(520.))
        } else {
            (ui.available_width() - button_room).max(120.)
        };
        // The picker title names the box for a screen reader.
        let response = ui.add(egui::TextEdit::singleline(value).desired_width(width).hint_text(if kind == Kind::Open { "Choose a file with Browse..." } else { "" })).accessible_name(title);
        if ui.add(crate::kit::cmd("Browse...")).on_hover_text("Choose with this computer's file picker").clicked() {
            if let Some(chosen) = pick(kind, title, value) {
                *value = chosen;
            }
        }
        response
    })
.inner
}

/// The picker's start folder: the folder of what is typed, or the typed folder itself.
#[cfg_attr(test, allow(dead_code))]
fn start_folder(current: &str) -> String {
    let typed = Path::new(current.trim());
    if typed.is_dir() {
        return typed.display().to_string();
    }
    typed.parent().filter(|p| p.is_dir()).map(|p| p.display().to_string()).unwrap_or_default()
}

/// The Windows pickers, through a PowerShell child with no console window (the dialog is the only window). The
/// title, start folder and suggested name travel as environment variables, never as script text. Test builds never
/// open it (see the cfg(test) version below).
#[cfg(all(windows, not(test)))]
pub fn pick(kind: Kind, title: &str, current: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = match kind {
        Kind::Open => "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; \
            $d.Title = $env:SAM_PICK_TITLE; $d.Filter = 'All files (*.*)|*.*'; \
            if ($env:SAM_PICK_DIR) { $d.InitialDirectory = $env:SAM_PICK_DIR }; \
            if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write($d.FileName) }",
        Kind::Save => "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.SaveFileDialog; \
            $d.Title = $env:SAM_PICK_TITLE; $d.Filter = 'All files (*.*)|*.*'; $d.OverwritePrompt = $false; \
            if ($env:SAM_PICK_DIR) { $d.InitialDirectory = $env:SAM_PICK_DIR }; $d.FileName = $env:SAM_PICK_NAME; \
            if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write($d.FileName) }",
        Kind::Folder => "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
            $d.Description = $env:SAM_PICK_TITLE; $d.ShowNewFolderButton = $true; \
            if ($env:SAM_PICK_DIR) { $d.SelectedPath = $env:SAM_PICK_DIR }; \
            if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write($d.SelectedPath) }",
    };
    let name = Path::new(current.trim()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let output = std::process::Command::new("powershell.exe")
.args(["-NoProfile", "-NonInteractive", "-STA", "-WindowStyle", "Hidden", "-Command", script])
.env("SAM_PICK_TITLE", title)
.env("SAM_PICK_DIR", start_folder(current))
.env("SAM_PICK_NAME", if kind == Kind::Save { name } else { String::new() })
.creation_flags(CREATE_NO_WINDOW)
.output()
.ok()?;
    let chosen = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !chosen.is_empty()).then_some(chosen)
}

/// The macOS and Linux pickers: Finder's own chooser through `osascript`, or `zenity` / `kdialog` where one is
/// installed. The title and start folder travel as script arguments, never as script text. A cancelled or missing
/// picker leaves the box as it was, and the box stays typeable.
#[cfg(all(not(windows), not(test)))]
pub fn pick(kind: Kind, title: &str, current: &str) -> Option<String> {
    use std::process::{Command, Stdio};
    let folder = start_folder(current);
    let name = Path::new(current.trim()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let output = if cfg!(target_os = "macos") {
        let lines: [&str; 12] = [
            "on run argv",
            "set t to item 1 of argv",
            "set d to item 2 of argv",
            "set n to item 3 of argv",
            "set k to item 4 of argv",
            "if d is \"\" then set d to POSIX path of (path to home folder)",
            "if k is \"open\" then return POSIX path of (choose file with prompt t default location (POSIX file d))",
            "if k is \"folder\" then return POSIX path of (choose folder with prompt t default location (POSIX file d))",
            "if n is \"\" then set n to \"untitled\"",
            "return POSIX path of (choose file name with prompt t default name n default location (POSIX file d))",
            "end run",
            "",
        ];
        let mut command = Command::new("osascript");
        for line in lines.iter().filter(|l| !l.is_empty()) {
            command.arg("-e").arg(line);
        }
        let k = match kind { Kind::Open => "open", Kind::Save => "save", Kind::Folder => "folder" };
        command.arg(title).arg(&folder).arg(if kind == Kind::Save { name.as_str() } else { "" }).arg(k)
.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?
    } else {
        let start = if kind == Kind::Save && !folder.is_empty() { format!("{folder}/{name}") } else { folder.clone() };
        let mut zenity = Command::new("zenity");
        zenity.arg("--file-selection").arg(format!("--title={title}"));
        match kind { Kind::Save => { zenity.arg("--save"); } Kind::Folder => { zenity.arg("--directory"); } Kind::Open => {} }
        if !start.is_empty() { zenity.arg(format!("--filename={start}")); }
        match zenity.stdin(Stdio::null()).stderr(Stdio::null()).output() {
            Ok(done) => done,
            Err(_) => {
                let mut kdialog = Command::new("kdialog");
                kdialog.arg(match kind { Kind::Open => "--getopenfilename", Kind::Save => "--getsavefilename", Kind::Folder => "--getexistingdirectory" });
                kdialog.arg(if start.is_empty() { ".".to_owned() } else { start }).arg("--title").arg(title);
                kdialog.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?
            }
        }
    };
    let chosen = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let chosen = if chosen.len() > 1 { chosen.trim_end_matches('/').to_owned() } else { chosen };
    (output.status.success() && !chosen.is_empty()).then_some(chosen)
}

/// Test builds never open a real picker: a headless walkthrough (or H6's screen dump, which presses every "Browse..."
/// button) must not open a dialog and wait on it; a cancelled picker behaves the same way.
#[cfg(test)]
pub fn pick(_kind: Kind, _title: &str, _current: &str) -> Option<String> {
    TEST_CHOICE.with(|c| c.borrow().clone())
}
#[cfg(test)]
thread_local! {
    static TEST_CHOICE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
/// Test-only (r19): the file a press of a Browse... / Export... button chooses, as a user would pick it in the system's
/// box (which test builds never open). None, the default, is a cancelled picker.
#[cfg(test)]
pub fn set_test_choice(path: Option<&str>) {
    TEST_CHOICE.with(|c| *c.borrow_mut() = path.map(str::to_owned));
}

/// Today's date at 08:00 on this computer's clock, as "YYYY-MM-DD 08:00": the New Project form shows it filled in,
/// manually put in the date"). The wizard requires confirmation on its dates step.
pub fn today_at_eight() -> String {
    let (y, m, d) = local_date();
    format!("{y:04}-{m:02}-{d:02} 08:00")
}

/// This computer's local date, read through a hidden PowerShell child (the crate forbids unsafe code, and the date
/// library is built without a clock). Falls back to the UTC date.
#[cfg(windows)]
fn local_date() -> (u16, u16, u16) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let local = std::process::Command::new("powershell.exe")
.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", "[Console]::Out.Write((Get-Date).ToString('yyyy-MM-dd'))"])
.creation_flags(CREATE_NO_WINDOW)
.output()
.ok()
.and_then(|o| chrono::NaiveDate::parse_from_str(String::from_utf8_lossy(&o.stdout).trim(), "%Y-%m-%d").ok());
    local.map(|d| { use chrono::Datelike; (d.year() as u16, d.month() as u16, d.day() as u16) }).unwrap_or_else(utc_date)
}

#[cfg(all(not(windows), not(test)))]
fn local_date() -> (u16, u16, u16) {
    let local = std::process::Command::new("date")
.arg("+%Y-%m-%d")
.output()
.ok()
.and_then(|o| chrono::NaiveDate::parse_from_str(String::from_utf8_lossy(&o.stdout).trim(), "%Y-%m-%d").ok());
    local.map(|d| { use chrono::Datelike; (d.year() as u16, d.month() as u16, d.day() as u16) }).unwrap_or_else(utc_date)
}

#[cfg(all(not(windows), test))]
fn local_date() -> (u16, u16, u16) {
    utc_date()
}

fn utc_date() -> (u16, u16, u16) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let date = chrono::DateTime::from_timestamp(secs as i64, 0).map(|t| t.date_naive()).unwrap_or_default();
    use chrono::Datelike;
    (date.year() as u16, date.month() as u16, date.day() as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_is_a_planned_start_new_document_accepts() {
        let today = today_at_eight();
        assert_eq!(today.len(), 16);
        assert!(today.ends_with(" 08:00"));
        assert!(sam_commands::new_document("T", "T", &today).is_ok(), "{today}");
    }
}
