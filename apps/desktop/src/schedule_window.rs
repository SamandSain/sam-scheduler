//! The 25.12 release's Schedule window (Tools > Schedule, F9), the parts the one-project and the open-projects Schedule share
//!: Project(s) to schedule, the
//! data-date choice ("All Projects use their own data date" or "Apply selected data date to all open projects" with
//! its date), Project Forecast Start Date and its check box (greyed, as the standard behaviour shows them without a forecast start), and
//! the schedule log: Log to file, As Html, the log file with "...", Overwrite existing or Append to existing, and
//! View Log. The buttons are the standard: Cancel, Schedule, View Log, Help and Options....
//!
//! The log is SAM's Scheduling/Leveling Report (sam_commands::schedule_log), written when a Schedule is confirmed, as
//! The standard behaviour writes its log when it schedules: text (UTF-8 with a byte-order mark and CRLF as expected) or, with As Html, the same
//! report as an HTML page. Overwrite existing replaces the file; Append to existing adds the new report after it.
//! View Log opens the file with the program Windows uses for it as expected.
use crate::lang::tr;
use eframe::egui;
use std::io::Write;
use std::path::Path;

/// The log choices of the Schedule window. The standard behaviour keeps them for the user between Schedules; SAM keeps them for the
/// session (egui memory), so a reopened Schedule window shows the last choices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogOptions {
    /// Log to file.
    pub on: bool,
    /// As Html.
    pub html: bool,
    /// The log file.
    pub path: String,
    /// Append to existing; false is the standard default, Overwrite existing.
    pub append: bool,
}

const LOG_KEY: &str = "sam-schedule-window-log";
const OWN_KEY: &str = "sam-schedule-window-own-data-date";

/// The log choices in force: the session's last ones, else the standard for a user who never logged (Log to file off, the log
pub(crate) fn log_options(ctx: &egui::Context) -> LogOptions {
    ctx.data(|d| d.get_temp::<LogOptions>(egui::Id::unique(LOG_KEY)))
.unwrap_or_else(|| LogOptions { path: default_log_path(), ..LogOptions::default() })
}

/// The standard default log file: SchedLog.txt in the user's Documents folder.
pub(crate) fn default_log_path() -> String {
    documents_file("SchedLog.txt")
}

/// `name` in the user's Documents folder, where the standard behaviour puts its default files (the schedule log, the Project Checker
/// report). Off Windows, the home folder's Documents.
pub(crate) fn documents_file(name: &str) -> String {
    match sam_storage::platform::documents_folder() {
        Some(folder) => folder.join(name).display().to_string(),
        None => name.to_owned(),
    }
}

pub(crate) fn set_log_options(ctx: &egui::Context, options: LogOptions) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(LOG_KEY), options));
}

/// The data-date choice: true is "All Projects use their own data date", the standard default.
pub(crate) fn own_data_date(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::unique(OWN_KEY))).unwrap_or(true)
}

pub(crate) fn set_own_data_date(ctx: &egui::Context, own: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(OWN_KEY), own));
}

/// Project(s) to schedule, the two data-date choices with the selected date, and Project Forecast Start Date with
/// its check box. The date box is always enabled as expected; it is applied only with "Apply selected data date
/// to all open projects" chosen.
pub(crate) fn data_date_section(ui: &mut egui::Ui, projects: usize, own: &mut bool, date: &mut String) {
    crate::layout::form_grid("schedule-window-dates").num_columns(2).show(ui, |ui| {
        let caption = ui.label(tr("Project(s) to schedule"));
        crate::compat_fields::greyed_field(ui, &projects.to_string(), "Project(s) to schedule", 137.).labelled_by(caption.id);
        ui.end_row();
        ui.radio_value(own, true, tr("All Projects use their own data date"));
        ui.end_row();
        ui.radio_value(own, false, tr("Apply selected data date to all open projects"));
        // The 25.12 release and 22.12 report the date box enabled with either choice,
        // so it is always typeable; the date is used only with "Apply selected data date to all open projects".
        ui.add(crate::date_picker::DateEdit::new(date, crate::date_picker::Kind::DateTime).name("Current Data Date").width(160.));
        ui.end_row();
        let caption = ui.label(tr("Project Forecast Start Date"));
        crate::compat_fields::greyed_field(ui, "", "Project Forecast Start Date", 137.).labelled_by(caption.id);
        ui.end_row();
    });
    // SAM keeps no project forecast start, so the standard check box stays greyed as the standard behaviour shows it without one.
    let mut set_forecast = false;
    ui.add_enabled(false, egui::Checkbox::new(&mut set_forecast, tr("Set Data Date and Planned Start to Project Forecast Start during scheduling")))
.on_disabled_hover_text(tr("The project has no Project Forecast Start Date."));
}

/// The log file box with its "...", shared by the Schedule and Level Resources windows: The standard behaviour keeps the box typeable with
/// enabled too, C07 c07-level-resources, screens2).
pub(crate) fn log_file_row(ui: &mut egui::Ui, log: &mut LogOptions, width: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        ui.add(egui::TextEdit::singleline(&mut log.path).desired_width(width)).accessible_name(tr("Log file"));
        if crate::compat_fields::lookup_button(ui, "Select Log File", log.on)
            && let Some(chosen) = crate::file_picker::pick(crate::file_picker::Kind::Save, "Log file", &log.path)
        {
            log.path = chosen;
        }
    });
    if crate::app::in_tryout() {
        ui.small(tr("In the browser the log is downloaded as a file with this name."));
    }
}

/// Log to file, As Html, the log file with "...", and Overwrite existing / Append to existing.
pub(crate) fn log_section(ui: &mut egui::Ui, log: &mut LogOptions) {
    crate::kit::rule(ui);
    ui.horizontal(|ui| {
        ui.checkbox(&mut log.on, tr("Log to file"));
        ui.add_space(crate::layout::SP_XL);
        ui.add_enabled(log.on, egui::Checkbox::new(&mut log.html, tr("As Html")));
    });
    log_file_row(ui, log, 330.);
    ui.add_enabled_ui(log.on, |ui| {
        ui.horizontal(|ui| {
            ui.radio_value(&mut log.append, false, tr("Overwrite existing"));
            ui.radio_value(&mut log.append, true, tr("Append to existing"));
        });
    });
}

/// The report as an HTML page (As Html): the same lines, kept in their columns.
pub(crate) fn report_html(text: &str) -> String {
    let escaped = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>Scheduling/Leveling Report</title>\n</head>\n<body>\n<pre>\n{escaped}</pre>\n</body>\n</html>\n"
)
}

/// The bytes one report adds to the log file: text as the standard behaviour writes it (byte-order mark and CRLF only at the start of a
/// file), or the HTML page.
pub(crate) fn report_bytes(text: &str, html: bool, starts_file: bool) -> Vec<u8> {
    let body = if html { report_html(text) } else { text.to_owned() };
    let bytes = sam_commands::schedule_log::to_file_bytes(&body);
    if starts_file { bytes } else { bytes[3..].to_vec() }
}

/// The last log the browser try-out made: its file name and bytes. The browser has no folder to write to, so the log is
/// downloaded as a file; the last one is kept here for Append to existing and for View Log.
static TRYOUT_LOG: std::sync::Mutex<Option<(String, Vec<u8>)>> = std::sync::Mutex::new(None);

/// The file name of a log path (the part after the last slash), or SchedLog.txt when the box holds none.
fn tryout_log_name(path: &str) -> String {
    let name = path.replace('\\', "/");
    let name = name.rsplit('/').next().unwrap_or("").trim().to_owned();
    if name.is_empty() { "SchedLog.txt".to_owned() } else { name }
}

/// The browser try-out's log: made in memory and downloaded as a file named as the log box says.
fn write_log_tryout(log: &LogOptions, text: &str) -> Result<String, String> {
    let name = tryout_log_name(log.path.trim());
    let mut last = TRYOUT_LOG.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let bytes = match last.as_ref() {
        Some((previous_name, previous)) if log.append && *previous_name == name => {
            let mut all = previous.clone();
            all.extend_from_slice(b"\r\n");
            all.extend_from_slice(&report_bytes(text, log.html, false));
            all
        }
        _ => report_bytes(text, log.html, true),
    };
    crate::files::write_new(Path::new(&name), &bytes)?;
    *last = Some((name.clone(), bytes));
    Ok(format!("Scheduling log downloaded as {name}."))
}

/// Writes `text` to the log file as the options say. Returns what the status bar reports.
pub(crate) fn write_log(log: &LogOptions, text: &str) -> Result<String, String> {
    let path = log.path.trim();
    if path.is_empty() {
        return Err("Enter the log file, or turn Log to file off.".into());
    }
    if crate::app::in_tryout() {
        return write_log_tryout(log, text);
    }
    let path = Path::new(path);
    let existing = path.is_file() && std::fs::metadata(path).is_ok_and(|m| m.len() > 0);
    if log.append && existing {
        let mut file = std::fs::OpenOptions::new().append(true).open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        file.write_all(b"\r\n").and_then(|()| file.write_all(&report_bytes(text, log.html, false)))
.map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!("Scheduling log added to {}.", path.display()))
    } else {
        std::fs::write(path, report_bytes(text, log.html, true)).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!("Scheduling log written to {}.", path.display()))
    }
}

/// View Log: the log file opened with the program Windows uses for it (a text editor, or the browser for HTML).
pub(crate) fn view_log(ctx: &egui::Context, log: &LogOptions) -> Result<String, String> {
    if crate::app::in_tryout() {
        // The browser has no log file to open: the last log is downloaded again.
        let last = TRYOUT_LOG.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        return match last {
            Some((name, bytes)) => {
                crate::files::write_new(Path::new(&name), &bytes)?;
                Ok(format!("The last log was downloaded again as {name}."))
            }
            None => Err("No log has been made yet. Turn Log to file on and schedule: the log downloads as a file.".into()),
        };
    }
    let path = log.path.trim();
    if path.is_empty() || !Path::new(path).is_file() {
        return Err(if path.is_empty() {
            "There is no log file to view. Turn Log to file on and schedule first.".into()
        } else {
            format!("The log file {path} does not exist yet. Schedule with Log to file on to write it.")
        });
    }
    let absolute = std::fs::canonicalize(path).map_err(|e| format!("Cannot open {path}: {e}"))?;
    let shown = absolute.display().to_string();
    let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown).replace('\\', "/");
    ctx.open_url(egui::OpenUrl::new_tab(format!("file:///{shown}")));
    Ok(format!("Opened the log {path}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_html_log_keeps_the_report_lines_escaped() {
        let html = report_html("\tDefault Project....MOC3\nA < B & C\n");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<pre>\n\tDefault Project....MOC3\nA &lt; B &amp; C\n</pre>"));
    }

    #[test]
    fn a_new_file_starts_with_the_bom_and_an_appended_report_does_not() {
        assert_eq!(report_bytes("a\n", false, true), b"\xEF\xBB\xBFa\r\n".to_vec());
        assert_eq!(report_bytes("a\n", false, false), b"a\r\n".to_vec());
    }

    #[test]
    fn overwrite_replaces_and_append_adds_after_the_existing_log() {
        let dir = crate::test_dir::TestDir::new();
        let path = dir.join("schedule.log");
        let mut log = LogOptions { on: true, html: false, path: path.display().to_string(), append: false };
        write_log(&log, "first\n").unwrap();
        write_log(&log, "second\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBFsecond\r\n".to_vec(), "Overwrite existing");
        log.append = true;
        write_log(&log, "third\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBFsecond\r\n\r\nthird\r\n".to_vec(), "Append to existing");
        log.path.clear();
        assert!(write_log(&log, "x\n").is_err());
    }
}
