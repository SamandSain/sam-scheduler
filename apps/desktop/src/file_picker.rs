//! for files"). A path box is a text box with a "Browse..." button beside it: Open for a file to read, Save for a new
//! file to write, Folder for a folder. A cancelled picker leaves the box as it was; the box stays typeable (and
//! pasteable) where no picker is available.
use crate::lang::{told, tr};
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
    let button_room = 90.;
    // On a phone the box stays on the screen: as wide as its room, the button in the next line where both do not fit beside each other.
    let room = if crate::kit::in_bar(ui) { crate::kit::within(ui, f32::INFINITY) } else { f32::INFINITY };
    let under = room < 260.;
    let add = |ui: &mut egui::Ui| {
        let width = if width.is_finite() {
            // Long paths keep their file name visible: the box grows to the text, up to 520 points.
            let font = egui::TextStyle::Body.resolve(ui.style());
            let text_width = ui.painter().layout_no_wrap(value.clone(), font, egui::Color32::WHITE).size().x + 14.;
            width.max(text_width.min(520.))
        } else {
            (ui.available_width() - button_room).max(120.)
        };
        let width = width.min(if under { room - 16. } else { room - button_room - 16. });
        // The picker title names the box for a screen reader.
        let hint = if kind == Kind::Open { "Choose a file with Browse..." } else { "" };
        #[cfg(target_arch = "wasm32")]
        let hint = match kind {
            Kind::Open => "Choose a file with Browse...",
            Kind::Save => "A file name",
            Kind::Folder => "",
        };
        // The browser names a file to download, not a place on a disk: no "./" in front of it.
        #[cfg(target_arch = "wasm32")]
        if kind != Kind::Open && let Some(rest) = value.strip_prefix("./") {
            *value = rest.to_owned();
        }
        let response = ui.add(egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, width)).hint_text(told(hint))).accessible_name(told(title));
        #[cfg(not(target_arch = "wasm32"))]
        if ui.add(crate::kit::cmd("Browse...")).on_hover_text(tr("Choose with this computer's file picker")).clicked() {
            if let Some(chosen) = pick(kind, title, value) {
                *value = chosen;
            }
        }
        // The browser has no file system. Open: Browse... brings a file from this computer into the page; the box then
        // shows its name under upload/. Save and Folder: the box holds a file name, and the file downloads to the
        // browser's download folder, so there is nothing to browse.
        #[cfg(target_arch = "wasm32")]
        {
            let key = response.id.value();
            if let Some(chosen) = browser::take_chosen(key) {
                *value = chosen;
            }
            match kind {
                Kind::Open => {
                    if ui.add(crate::kit::cmd("Browse...")).on_hover_text(tr("Choose a file on this computer to bring into the browser")).clicked() {
                        browser::choose_file(ui.ctx(), key);
                    }
                    if let Some(note) = browser::status(key) {
                        ui.label(egui::RichText::new(told(note)));
                    }
                }
                Kind::Save => {
                    ui.label(egui::RichText::new(tr("Downloads to the browser's download folder.")).weak());
                }
                Kind::Folder => {
                    ui.label(egui::RichText::new(tr("Each file downloads to the browser's download folder.")).weak());
                }
            }
        }
        response
    };
    if under { ui.vertical(add) } else { crate::kit::row(ui, add) }.inner
}

/// The browser's side of the file box: the file chooser and the answer it leaves for the box to take on the next frame.
#[cfg(target_arch = "wasm32")]
mod browser {
    use eframe::egui;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use wasm_bindgen::{closure::Closure, JsCast};

    thread_local! {
        /// The virtual path of a file read for the box with this id, until the box takes it.
        static CHOSEN: RefCell<HashMap<u64, String>> = RefCell::new(HashMap::new());
        /// What each box last said about its file (reading, too large, not read).
        static STATUS: RefCell<HashMap<u64, String>> = RefCell::new(HashMap::new());
    }

    pub(super) fn take_chosen(key: u64) -> Option<String> {
        CHOSEN.with(|c| c.borrow_mut().remove(&key))
    }

    pub(super) fn status(key: u64) -> Option<String> {
        STATUS.with(|s| s.borrow().get(&key).cloned())
    }

    fn say(key: u64, text: impl Into<String>) {
        STATUS.with(|s| s.borrow_mut().insert(key, text.into()));
    }

    /// Opens the browser's own file chooser. The input is made and clicked inside the click handler, so the browser
    /// allows it; the file's bytes are read when the person has chosen, and kept for the page.
    pub(super) fn choose_file(ctx: &egui::Context, key: u64) {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            say(key, "The browser would not open its file chooser.");
            return;
        };
        let Some(input) = document.create_element("input").ok().and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok()) else {
            say(key, "The browser would not open its file chooser.");
            return;
        };
        input.set_type("file");
        let ctx = ctx.clone();
        let reader = input.clone();
        let on_change = Closure::<dyn FnMut(web_sys::Event)>::new(move |_event: web_sys::Event| {
            let Some(file) = reader.files().and_then(|files| files.get(0)) else { return };
            let name = file.name();
            if file.size() > crate::files::MAX_UPLOAD_BYTES as f64 {
                say(key, format!("{name} is larger than {} MiB.", crate::files::MAX_UPLOAD_BYTES / 1024 / 1024));
                ctx.request_repaint();
                return;
            }
            // Only a file that takes a moment: the words make the window wider, and a small file is there at once.
            if file.size() > 4e6 { say(key, format!("Reading {name}\u{2026}")); }
            ctx.request_repaint();
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                    Ok(buffer) => {
                        let bytes = web_sys::js_sys::Uint8Array::new(&buffer).to_vec();
                        let path = crate::files::keep_upload(&name, bytes);
                        STATUS.with(|s| s.borrow_mut().remove(&key));
                        CHOSEN.with(|c| c.borrow_mut().insert(key, path));
                    }
                    Err(_) => say(key, format!("The browser could not read {name}.")),
                }
                ctx.request_repaint();
            });
        });
        let _ = input.add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref());
        // The closure lives as long as the page: a handful of small allocations per file chosen.
        on_change.forget();
        input.click();
    }
}

/// The browser: opens its file chooser for a window that has no path box of its own (an Add Files button). The file read is
/// kept for the page, and `take_upload(key)` gives its virtual path on a later frame. On the desktop this does nothing.
#[allow(unused_variables)]
pub(crate) fn choose_upload(ctx: &egui::Context, key: u64) {
    #[cfg(target_arch = "wasm32")]
    browser::choose_file(ctx, key);
}

/// The virtual path of the file the browser's chooser brought in for `key` (once), or None.
pub(crate) fn take_upload(key: u64) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        browser::take_chosen(key)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = key;
        None
    }
}

/// What the chooser last said for `key` (reading, too large, not read), or None.
pub(crate) fn upload_status(key: u64) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        browser::status(key)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = key;
        None
    }
}

/// The picker's start folder: the folder of what is typed, or the typed folder itself.
#[cfg_attr(any(test, target_arch = "wasm32"), allow(dead_code))]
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
    // The window waits for the person here, which is no stall.
    let _waiting = sam_storage::run_log::waiting_for_person();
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
#[cfg(all(not(windows), not(test), not(target_arch = "wasm32")))]
pub fn pick(kind: Kind, title: &str, current: &str) -> Option<String> {
    // The window waits for the person here, which is no stall.
    let _waiting = sam_storage::run_log::waiting_for_person();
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

/// The browser has no system picker. Save: the suggested file name stands for the choice, and what is written then
/// downloads under that name. Open and Folder choose nothing here (a file is brought in with a path box's Browse...).
#[cfg(all(target_arch = "wasm32", not(test)))]
pub fn pick(kind: Kind, _title: &str, current: &str) -> Option<String> {
    if kind != Kind::Save {
        return None;
    }
    let name = current.replace('\\', "/");
    let name = name.rsplit('/').next().unwrap_or("").trim().to_owned();
    (!name.is_empty()).then_some(name)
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

/// The browser reads the page's clock (chrono's browser clock is on).
#[cfg(target_arch = "wasm32")]
fn local_date() -> (u16, u16, u16) {
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    (today.year() as u16, today.month() as u16, today.day() as u16)
}

#[cfg(all(not(windows), not(test), not(target_arch = "wasm32")))]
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

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn utc_date() -> (u16, u16, u16) {
    let secs = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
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
