//! Help > Report a Problem, and what SAM offers by itself after a crash or a stall.
//!
//! SAM keeps a log on this computer (`sam_storage::run_log`). A crash opens a small window of its own straight away
//! (`--problem-report`), because the program that crashed is gone; a stall, and a run that ended without closing, are offered
//! in a strip under the toolbars. The person writes what they were doing, can read the whole file, and sends it from their
//! own email program. SAM sends nothing by itself.
use crate::app::App;
use crate::lang::{told, tr, trs};
use eframe::egui;
use sam_domain::problem_report::About;
use std::path::PathBuf;

/// Where reports go, and the words the mailbox is searched for.
const ADDRESS: &str = "hello@samandsain.com";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a report is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The person chose Help > Report a Problem.
    Asked,
    Crashed,
    /// An error in work beside the window: SAM itself goes on.
    Background,
    /// SAM did not answer for these seconds and then went on.
    Stalled(u64),
    /// The run before ended while SAM was not answering.
    EndedStalled,
    /// The run before ended without closing.
    NotClosed,
    /// SAM could not open its window.
    NoWindow,
}

impl Reason {
    /// One sentence for the person, and for the report.
    pub(crate) fn sentence(&self) -> String {
        match self {
            Reason::Asked => "Tell us what went wrong and we will look into it.".into(),
            Reason::Crashed => "SAM closed because of an error.".into(),
            Reason::Background => "Something in SAM ended with an error.".into(),
            Reason::Stalled(seconds) => format!("SAM did not answer for {seconds} seconds."),
            Reason::EndedStalled => "SAM was not answering the last time it was open.".into(),
            Reason::NotClosed => "SAM did not close normally the last time it was open.".into(),
            Reason::NoWindow => "SAM could not open its window.".into(),
        }
    }
}

/// The report was written; what the person does next.
#[derive(Clone, Debug)]
struct Written {
    file: PathBuf,
    /// The email already holds the file.
    attached: bool,
    /// Only saved: no email was asked for.
    saved_only: bool,
}

#[derive(Debug)]
pub(crate) struct ProblemReport {
    reason: Reason,
    words: String,
    crash: Option<PathBuf>,
    logs: Vec<PathBuf>,
    /// The whole file is shown.
    shown: bool,
    written: Option<Result<Written, String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer { Close, OpenSam }

impl ProblemReport {
    pub(crate) fn new(reason: Reason, crash: Option<PathBuf>, logs: Vec<PathBuf>) -> Self {
        Self { reason, words: String::new(), crash, logs, shown: false, written: None }
    }

    /// The file's whole text, as it will be sent.
    fn text(&self) -> String {
        let read = |path: &PathBuf| std::fs::read_to_string(path).ok();
        #[cfg(not(target_arch = "wasm32"))]
        let (crash, logs) = (self.crash.as_ref().and_then(read), self.logs.iter().filter_map(read).collect());
        #[cfg(target_arch = "wasm32")]
        let (crash, logs) = { let _ = read; (page::crash(), vec![sam_storage::run_log::text()]) };
        sam_domain::problem_report::report(&About {
            program: format!("SAM Scheduler {VERSION} ({})", system()),
            written: chrono::Local::now().format("%Y-%m-%d %H:%M (UTC%:z)").to_string(),
            happened: if self.reason == Reason::Asked { "Sent from Help > Report a Problem.".into() } else { self.reason.sentence() },
            words: self.words.clone(),
            crash,
            logs,
        })
    }

    /// Write the file and, with `email`, open an email to us for it.
    fn write(&mut self, ctx: &egui::Context, email: bool) {
        let name = report_name();
        let text = self.text();
        self.written = Some(hand_over(ctx, &name, &text, email));
        if self.written.as_ref().is_some_and(Result::is_ok) {
            sam_storage::run_log::line("A problem report was written.");
        }
    }

    /// The window's body. `alone`: SAM itself is gone, so the window offers to open it again.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, alone: bool) -> Option<Answer> {
        crate::kit::set_width(ui, 520.);
        crate::theme::heading(ui, "Report a Problem");
        ui.label(told(self.reason.sentence()));
        if alone { ui.label(tr("Work you saved is safe. You can open SAM again now.")); }
        ui.add_space(crate::layout::SP_SM);
        let label = ui.label(tr("What were you doing when it happened? (optional)"));
        let words = ui.add(egui::TextEdit::multiline(&mut self.words).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(label.id);
        crate::kit::first_field(ui, &words);
        ui.add_space(crate::layout::SP_SM);
        ui.label(tr("SAM puts its log in a file and you email it to us. The log holds the version, your type of computer, the commands you used and the error. It leaves out your schedule and the names of projects, activities and files."));
        ui.checkbox(&mut self.shown, tr("Show the whole file"));
        if self.shown {
            let mut text = self.text();
            egui::ScrollArea::vertical().id_salt("problem-report-file").max_height(200.).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text).desired_width(f32::INFINITY).interactive(true)).accessible_name(tr("The whole file"));
            });
        }
        ui.add_space(crate::layout::SP_SM);
        let mut answer = None;
        let mut press = None;
        crate::kit::row(ui, |ui| {
            if ui.add(crate::theme::main_button("Email the Report", true)).clicked() { press = Some(true); }
            if ui.add(crate::kit::cmd("Save the File")).clicked() { press = Some(false); }
            if alone && ui.add(crate::kit::cmd("Open SAM Again")).clicked() { answer = Some(Answer::OpenSam); }
            if ui.add(crate::kit::cmd("Close")).clicked() { answer = Some(Answer::Close); }
        });
        if let Some(email) = press { self.write(ui.ctx(), email); }
        match &self.written {
            None => {}
            Some(Err(why)) => { ui.colored_label(crate::theme::CRITICAL, told(why.as_str())); }
            Some(Ok(done)) => {
                crate::kit::rule(ui);
                let name = done.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if done.saved_only {
                    ui.label(trs(format!("Saved: {name}. You can email it to {ADDRESS}.")));
                } else if done.attached {
                    ui.label(trs(format!("An email to {ADDRESS} with the file attached is opening. Press Send there.")));
                } else {
                    ui.label(trs(format!("An email to {ADDRESS} is opening. Drag this file into it, then press Send:")));
                    crate::theme::strong(ui, name);
                }
                if !crate::menus::browser() && ui.add(crate::kit::cmd("Show the File")).clicked() { show_in_folder(&done.file); }
            }
        }
        answer
    }
}

fn report_name() -> String {
    format!("SAM problem report {}.txt", chrono::Local::now().format("%Y-%m-%d %H.%M.%S"))
}

/// "Windows", "Mac", "Linux" or "browser", as the mailbox is searched for.
fn system() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        "linux" => "Linux",
        _ => "browser",
    }
}

fn subject() -> String {
    format!("SAM Scheduler problem report {VERSION} ({})", system())
}

/// The email's own text. What the person wrote is in the file only: the mailbox reads some everyday words in an email as a
/// request not to be written to again.
fn body(file: &str, attached: bool) -> String {
    if attached {
        "The report is attached.".into()
    } else {
        format!("Please attach the file \"{file}\" here. SAM saved it on your computer and has opened its folder.")
    }
}

/// The address of a new email to us, for the program that handles email on this computer.
fn mail_address(file: &str) -> String {
    let coded = |text: &str| text.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') { char::from(b).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    format!("mailto:{ADDRESS}?subject={}&body={}", coded(&subject()), coded(&body(file, false)))
}

#[cfg(not(target_arch = "wasm32"))]
fn hand_over(_ctx: &egui::Context, name: &str, text: &str, email: bool) -> Result<Written, String> {
    // A test keeps to its own folder and starts no other program.
    let folder = if cfg!(test) { Some(std::env::temp_dir()) } else { sam_storage::platform::documents_folder().filter(|f| f.is_dir()).or_else(sam_storage::platform::local_folder) };
    let folder = folder.ok_or("There is no folder to save the report in.")?;
    let file = folder.join(name);
    std::fs::write(&file, text).map_err(|e| format!("The report could not be saved: {e}"))?;
    if cfg!(test) { return Ok(Written { file, attached: false, saved_only: !email }); }
    if !email {
        show_in_folder(&file);
        return Ok(Written { file, attached: false, saved_only: true });
    }
    let attached = outlook_opens_email() && {
        let short = "SAM problem report.txt";
        let message = sam_commands::send_project::message(&subject(), ADDRESS, &body(short, true), short, text.as_bytes(), "sam-problem-report-5d0c7f3a91");
        let draft = std::env::temp_dir().join(format!("sam-problem-report-{}.eml", std::process::id()));
        std::fs::write(&draft, message).is_ok() && sam_storage::platform::open_with_system(&draft).is_ok()
    };
    if !attached {
        show_in_folder(&file);
        open_mail(&mail_address(name))?;
    }
    Ok(Written { file, attached, saved_only: false })
}

#[cfg(target_arch = "wasm32")]
fn hand_over(ctx: &egui::Context, name: &str, text: &str, email: bool) -> Result<Written, String> {
    crate::files::write_aside(name, text.as_bytes())?;
    page::forget();
    if email { ctx.open_url(egui::OpenUrl::same_tab(mail_address(name))); }
    Ok(Written { file: name.into(), attached: false, saved_only: !email })
}

#[cfg(not(target_arch = "wasm32"))]
fn start(program: &mut std::process::Command) -> Result<(), String> {
    use std::process::Stdio;
    program.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Whether email on this computer is the Outlook program that opens an unsent email with its attachment. The newer Outlook
/// app, a mail website and other programs get a new email and the file beside it instead.
#[cfg(windows)]
fn outlook_opens_email() -> bool {
    use std::os::windows::process::CommandExt;
    let value = |key: &str, name: &[&str]| {
        std::process::Command::new("reg").arg("query").arg(key).args(name).creation_flags(0x0800_0000).output()
.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    value(r"HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\mailto\UserChoice", &["/v", "ProgId"]).contains("Outlook.URL.mailto")
        && value(r"HKCR\.eml", &["/ve"]).contains("Outlook.File.eml")
}

#[cfg(all(not(windows), not(target_arch = "wasm32")))]
fn outlook_opens_email() -> bool {
    false
}

/// A new email in the program or website this computer uses for email.
#[cfg(not(target_arch = "wasm32"))]
fn open_mail(address: &str) -> Result<(), String> {
    use std::process::Command;
    let result = if cfg!(windows) {
        start(Command::new("rundll32.exe").arg("url.dll,FileProtocolHandler").arg(address))
    } else if cfg!(target_os = "macos") {
        start(Command::new("open").arg(address))
    } else {
        start(Command::new("xdg-open").arg(address))
    };
    result.map_err(|_| format!("Your email program could not be opened. The report is saved; please email it to {ADDRESS}."))
}

/// The file's folder, with the file chosen in it.
fn show_in_folder(file: &std::path::Path) {
    if cfg!(test) { return; }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = start(std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", file.display())));
    }
    #[cfg(target_os = "macos")]
    let _ = start(std::process::Command::new("open").arg("-R").arg(file));
    #[cfg(all(not(windows), not(target_os = "macos")))]
    if let Some(folder) = file.parent() { let _ = sam_storage::platform::open_with_system(folder); }
}

/// The first word of a value's debug text: the name of a command or window without anything it holds.
fn kind_of(value: &impl std::fmt::Debug) -> String {
    struct First(String);
    impl std::fmt::Write for First {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            for c in text.chars() {
                if !c.is_alphanumeric() && c != '_' { return Err(std::fmt::Error); }
                self.0.push(c);
            }
            Ok(())
        }
    }
    let mut first = First(String::new());
    let _ = std::fmt::Write::write_fmt(&mut first, format_args!("{value:?}"));
    first.0
}

/// The log's line for changes made to the project: their kinds, and how many of each, never their values.
pub(crate) fn log_changes(commands: &[sam_commands::Command]) {
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for command in commands {
        let kind = kind_of(command);
        match kinds.last_mut() {
            Some((last, n)) if *last == kind => *n += 1,
            _ => kinds.push((kind, 1)),
        }
        if kinds.len() > 20 { break; }
    }
    let text: Vec<String> = kinds.into_iter().map(|(kind, n)| if n > 1 { format!("{kind} x{n}") } else { kind }).collect();
    sam_storage::run_log::line(&format!("Change: {}", text.join(", ")));
}

/// What the log follows in the window, and the strip's own reason and files while it is shown.
#[derive(Default)]
pub(crate) struct Watch {
    pub(crate) offer: Option<(Reason, Option<PathBuf>, Vec<PathBuf>)>,
    dialog: Option<std::mem::Discriminant<crate::dialogs::Dialog>>,
    message: String,
    view: &'static str,
    project: Option<(String, usize, usize)>,
}

impl App {
    /// The lines the log needs to follow what happened: windows opened and closed, the view, the size of the project, errors.
    pub(crate) fn follow_in_log(&mut self) {
        use sam_storage::run_log::line;
        let dialog = self.dialog.as_ref().map(std::mem::discriminant);
        if dialog != self.problem.dialog {
            match &self.dialog { Some(dialog) => line(&format!("Window: {}", kind_of(dialog))), None => line("Window closed.") }
            self.problem.dialog = dialog;
        }
        let view = self.view_name();
        if view != self.problem.view {
            line(&format!("View: {view}"));
            self.problem.view = view;
        }
        let input = self.session.as_ref().map(|s| &s.document().input);
        let same = match (&self.problem.project, input) {
            (Some((id, activities, links)), Some(input)) => *id == input.project.id && *activities == input.activities.len() && *links == input.relationships.len(),
            (None, None) => true,
            _ => false,
        };
        if !same {
            match input {
                Some(input) => line(&format!("Project: {} activities, {} relationships.", input.activities.len(), input.relationships.len())),
                None => line("No project open."),
            }
            self.problem.project = input.map(|input| (input.project.id.clone(), input.activities.len(), input.relationships.len()));
        }
        if self.failure && self.message != self.problem.message {
            line(&format!("Error: {}", sam_domain::problem_report::without_names(&self.message, self.known_names())));
            self.problem.message.clone_from(&self.message);
        } else if !self.failure && !self.problem.message.is_empty() {
            self.problem.message.clear();
        }
        if let Some(seconds) = sam_storage::run_log::take_stall() {
            self.problem.offer = Some((Reason::Stalled(seconds), None, this_run()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(crash) = take_background() {
            self.problem.offer = Some((Reason::Background, Some(crash), this_run()));
        }
    }

    /// The names on the screen's rows and the open project's own, for `without_names`.
    fn known_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.session.iter().flat_map(|s| [s.document().name.as_str(), s.document().input.project.id.as_str()]).collect();
        for rows in [&self.projects, &self.rows] {
            names.extend(rows.items.iter().flat_map(|row| [row.id.as_str(), row.name.as_str()]));
        }
        names
    }

    /// Help > Report a Problem.
    pub(crate) fn report_problem(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        let crash = recent_crash();
        #[cfg(target_arch = "wasm32")]
        let crash = None;
        self.open_dialog(crate::dialogs::Dialog::ProblemReport(Box::new(ProblemReport::new(Reason::Asked, crash, this_run()))));
    }

    /// The strip under the toolbars after a stall, or after a run that ended without closing.
    pub(crate) fn problem_strip(&mut self, ui: &mut egui::Ui) {
        let Some((reason, _, _)) = &self.problem.offer else { return };
        let text = reason.sentence();
        let (mut report, mut leave) = (false, false);
        egui::Panel::top("problem")
.frame(egui::Frame::NONE.fill(crate::theme::COPPER_TINT).inner_margin(egui::Margin::symmetric(6, 3)))
.show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(crate::theme::COPPER_TEXT, told(text));
                    report = ui.add(crate::kit::cmd("Report a Problem...")).clicked();
                    leave = ui.add(crate::kit::cmd("Not Now")).clicked();
                });
            });
        #[cfg(target_arch = "wasm32")]
        if leave { page::forget(); }
        if (report || leave) && let Some((reason, crash, logs)) = self.problem.offer.take() && report {
            self.open_dialog(crate::dialogs::Dialog::ProblemReport(Box::new(ProblemReport::new(reason, crash, logs))));
        }
    }
}

/// This run's log, and the one before it: people often open SAM again before they write to us.
#[cfg(not(target_arch = "wasm32"))]
fn this_run() -> Vec<PathBuf> {
    let Some(path) = sam_storage::run_log::path() else { return Vec::new() };
    let mut logs = path.parent().map(sam_storage::run_log::logs).unwrap_or_default();
    logs.retain(|log| *log < path);
    logs.truncate(1);
    logs.insert(0, path);
    logs
}

#[cfg(target_arch = "wasm32")]
fn this_run() -> Vec<PathBuf> {
    Vec::new()
}

/// The newest crash report, when it is not older than a week.
#[cfg(not(target_arch = "wasm32"))]
fn recent_crash() -> Option<PathBuf> {
    if cfg!(test) { return None; }
    let newest = sam_storage::crash_report::reports(&sam_storage::crash_report::folder()?).into_iter().next()?;
    let age = std::fs::metadata(&newest).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    (age.as_secs() < 7 * 86_400).then_some(newest)
}

#[cfg(not(target_arch = "wasm32"))]
static BACKGROUND: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
fn take_background() -> Option<PathBuf> {
    BACKGROUND.lock().ok()?.take()
}

/// SAM's log and crash window, set up as the program starts. An error on the program's own thread ends SAM: a second SAM
/// opens with only the report window. Elsewhere SAM goes on and offers the report in the strip.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn begin() {
    sam_storage::crash_report::install_then("SAM Scheduler", VERSION, |crash| {
        if std::thread::current().name() != Some("main") {
            if let Ok(mut background) = BACKGROUND.lock() { *background = Some(crash.to_owned()); }
            return;
        }
        let log = sam_storage::run_log::path();
        sam_storage::run_log::finish("SAM ends here because of the error.");
        if let Ok(program) = std::env::current_exe() {
            let _ = start(std::process::Command::new(program).arg("--problem-report").arg(crash).args(log));
        }
    });
    let earlier = sam_storage::run_log::start("SAM Scheduler", VERSION);
    if let Ok(mut kept) = EARLIER.lock() { *kept = earlier; }
}

/// How the run before ended, from the program's start until the main window opens.
#[cfg(not(target_arch = "wasm32"))]
static EARLIER: std::sync::Mutex<Option<sam_storage::run_log::Earlier>> = std::sync::Mutex::new(None);

/// What to offer as the main window opens: a crash nobody was told about, or how the run before ended.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn offer_at_start(app: &mut App) {
    use sam_storage::run_log::End;
    let earlier = EARLIER.lock().ok().and_then(|mut kept| kept.take());
    if let Some(crash) = sam_storage::crash_report::pending_notice() {
        sam_storage::crash_report::mark_shown(&crash);
        let logs = this_run().into_iter().skip(1).collect();
        app.problem.offer = Some((Reason::Crashed, Some(crash), logs));
    } else if let Some(earlier) = earlier {
        let reason = match earlier.end { End::Stalled => Reason::EndedStalled, End::NotClosed => Reason::NotClosed };
        app.problem.offer = Some((reason, None, vec![earlier.log]));
    }
}

/// SAM could not open any window (a graphics driver, most often): the report goes to Documents and opens as a text file that says
/// what to do with it. Without it nothing at all would happen on the screen.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn without_a_window() {
    let report = ProblemReport::new(Reason::NoWindow, None, this_run());
    let text = format!("SAM Scheduler could not open its window on this computer.\r\nPlease email this file to {ADDRESS} and we will look into it.\r\n\r\n{}", report.text());
    let folder = sam_storage::platform::documents_folder().filter(|f| f.is_dir()).or_else(sam_storage::platform::local_folder);
    if let Some(folder) = folder {
        let file = folder.join(report_name());
        if std::fs::write(&file, text).is_ok() { let _ = sam_storage::platform::open_with_system(&file); }
    }
}

/// `sam-desktop --problem-report CRASH [LOG]`: the report window alone, after SAM has closed because of an error.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run_alone(files: &[String]) -> eframe::Result {
    struct Alone { report: ProblemReport, open_sam: std::rc::Rc<std::cell::Cell<bool>> }
    impl eframe::App for Alone {
        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(answer) = self.report.show(ui, true) {
                        self.open_sam.set(answer == Answer::OpenSam);
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        }
    }
    let crash = files.first().map(PathBuf::from);
    if let Some(crash) = &crash { sam_storage::crash_report::mark_shown(crash); }
    let logs: Vec<PathBuf> = files.iter().skip(1).map(PathBuf::from).collect();
    let open_sam = std::rc::Rc::new(std::cell::Cell::new(false));
    crate::renderer::launch_small("SAM Scheduler", [580., 520.], &mut |_| {
        Box::new(Alone { report: ProblemReport::new(Reason::Crashed, crash.clone(), logs.clone()), open_sam: std::rc::Rc::clone(&open_sam) })
    })?;
    if open_sam.get() && let Ok(program) = std::env::current_exe() {
        let _ = start(&mut std::process::Command::new(program));
    }
    Ok(())
}

/// The browser: the page that crashed cannot draw a window, so the error is kept for the next time the page opens.
#[cfg(target_arch = "wasm32")]
pub(crate) mod page {
    use super::*;
    const KEY: &str = "problem";

    pub(crate) fn begin(app: &mut App) {
        let _ = sam_storage::run_log::start("SAM Scheduler", VERSION);
        if crash().is_some() { app.problem.offer = Some((Reason::Crashed, None, Vec::new())); }
    }

    pub(crate) fn keep(info: &std::panic::PanicHookInfo<'_>) {
        let place = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        let message = info.payload().downcast_ref::<String>().map(String::as_str).or_else(|| info.payload().downcast_ref::<&str>().copied()).unwrap_or("(no message)");
        let text = format!("SAM Scheduler {VERSION}\r\nMessage: {}\r\nPlace: {place}\r\n\r\nThe log until then:\r\n{}", sam_domain::problem_report::crash_message(message), sam_storage::run_log::text());
        let _ = crate::browser_storage::set(KEY, &text);
    }

    /// The error kept from the last time; it goes when a report was written or "Not Now" was chosen for it.
    pub(crate) fn crash() -> Option<String> {
        crate::browser_storage::get(KEY)
    }

    pub(crate) fn forget() {
        crate::browser_storage::remove(KEY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_email_names_the_version_and_uses_no_word_the_mailbox_reads_as_a_no() {
        let address = mail_address("SAM problem report 2026-12-24 13.05.09.txt");
        assert!(address.starts_with("mailto:hello@samandsain.com?subject=SAM%20Scheduler%20problem%20report%20"), "{address}");
        assert!(address.contains("&body=Please%20attach") && !address.contains([' ', '"', '\'']), "{address}");
        for text in [subject(), body("x.txt", true), body("x.txt", false)] {
            for word in ["stop", "unsubscribe", "remove"] { assert!(!text.to_lowercase().contains(word), "{text}"); }
        }
    }

    #[test]
    fn a_change_is_named_by_its_kind_alone() {
        assert_eq!(kind_of(&crate::menus::Cmd::Finance(2)), "Finance");
        assert_eq!(kind_of(&Some("Harbour Tower")), "Some");
        assert_eq!(kind_of(&Reason::Stalled(12)), "Stalled");
    }

    #[test]
    fn a_report_holds_the_words_and_the_error() {
        let dir = crate::test_dir::TestDir::new();
        let crash = dir.join("crash.txt");
        std::fs::write(&crash, "Message: the test error").unwrap();
        let mut report = ProblemReport::new(Reason::Crashed, Some(crash), vec![dir.join("none.log")]);
        report.words = "I pressed F9".into();
        let text = report.text();
        for part in ["SAM closed because of an error.", "I pressed F9", "the test error", VERSION] { assert!(text.contains(part), "{part}: {text}"); }
    }
}
