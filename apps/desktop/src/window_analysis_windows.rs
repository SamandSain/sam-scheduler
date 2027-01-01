//! Window Analysis's windows: Window Analyses (WA-LIST), the New Window
//! Analysis wizard (WA-UPD, WA-UPD-EMPTY, WA-UPD-ERROR, WA-WIN, WA-SET) with Update Checks (WA-CHECKS) and Running
//! (WA-RUN), and Export Window Analysis (WA-EXPORT). The engine (`sam_commands::window_analysis`) reads, checks, runs,
//! saves and exports; these windows only ask and show. The updates are never written.
use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::app::{App, View};
use crate::dialogs::Dialog;
use crate::kit::{self, Btn, Col};
use crate::layout::{SP_LG, SP_SM};
use crate::theme;
use eframe::egui::{self, Color32};
use sam_commands::window_analysis::report::{Basis, CheckResult, Source, Unit};
use sam_commands::window_analysis::{self as wa, Request, RequestSettings, Step, UpdateRead, UpdateRef, UpdateRequest};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

/// Tools > Window Analysis...: the saved analyses when the workspace has any, else a new one.
pub(crate) fn open_command(app: &mut App) {
    let listed = wa::saved::list_in(&sam_commands::shared_records::RecordStore::local(&app.workspace_path)).unwrap_or_default();
    if listed.is_empty() {
        app.open_dialog(Dialog::WindowAnalysisWizard(Box::new(WaWizard::new(app, None))));
    } else {
        app.open_dialog(Dialog::WindowAnalyses(Box::new(WaList { listed, chosen: 0, deleting: false, next: None })));
    }
}

/// The view's Export...: the export window for the open analysis.
pub(crate) fn open_export(app: &mut App) {
    let Some(report) = app.window_analysis.report.as_ref() else { return };
    let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem: String = report.name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == ' ' { c } else { '-' }).collect();
    let stem = if stem.trim().is_empty() { "Window Analysis".to_owned() } else { format!("{} Window Analysis", stem.trim()) };
    app.open_dialog(Dialog::WindowAnalysisExport(Box::new(WaExport { format: Format::Html, folder, stem, path: String::new() })));
}

fn source_words(source: &Source) -> String {
    match source {
        Source::File { path } => Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone()),
        Source::Revision { project_id, revision: Some(r) } => format!("{project_id} revision {r}"),
        Source::Revision { project_id, revision: None } => format!("{project_id} as it is now"),
        Source::Baseline { project_id, baseline_id } => format!("{project_id} baseline {baseline_id}"),
    }
}

thread_local! {
    /// The browser try-out: the updates listed when New Window Analysis was last open, so closing the window and opening
    /// it again does not empty the list.
    static KEPT_UPDATES: std::cell::RefCell<Vec<Row>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The key the Add Files chooser answers to (a number of its own, so no path box shares it).
const ADD_FILES_KEY: u64 = 0x5741_4144_4446;

/// Puts an analysis in the main window's Window Analysis view.
fn show_in_view(app: &mut App, report: wa::report::Report, saved: Option<String>) {
    app.window_analysis = crate::window_analysis_ui::WaState { report: Some(report), chosen: 0, tab: 0, saved, unsaved_notes: false };
    app.open_docked(View::WindowAnalysis);
}

// ------------------------------------------------------------------------------------------------------- WA-LIST

/// Window Analyses: the analyses saved in this workspace.
#[derive(Debug)]
pub(crate) struct WaList {
    listed: Vec<wa::saved::Listed>,
    chosen: usize,
    deleting: bool,
    /// The window that takes this one's place (the wizard, for New... or a saved analysis not yet run): the dialog frame
    /// opens it once this one closes (Dialog's replacement), as a window opened from inside `show` would be put back over.
    pub(crate) next: Option<Dialog>,
}

impl WaList {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        theme::heading(ui, "Window Analyses");
        let rows: Vec<[String; 5]> = self.listed.iter().map(|l| [
            l.name.clone(), l.project_id.clone(), l.updates.to_string(), l.windows.to_string(), crate::rate_display::date(&crate::rate_display::moment_day(&l.last_run)),
        ]).collect();
        let heads = ["Analysis", "Project", "Updates", "Windows", "Last run"];
        let cols: Vec<Col> = heads.iter().enumerate().map(|(i, h)| Col::fit(ui, h, rows.iter().map(|r| r[i].as_str()))).collect();
        let chosen = self.chosen.min(self.listed.len().saturating_sub(1));
        let empty = self.listed.is_empty().then_some(crate::app::words_for("There are no window analyses in this workspace yet. New... compares a project's schedule updates one period at a time.", "There are no window analyses yet. New... compares a project's schedule updates one period at a time."));
        let mut open = false;
        let (_, (do_open, do_new, do_delete, do_copy)) = kit::list_window(ui, "wa-list", &cols, 8, Some("All Analyses"), empty, |ui| {
            for (i, r) in rows.iter().enumerate() {
                let cells: Vec<&str> = r.iter().map(String::as_str).collect();
                let response = kit::list_row(ui, &cols, i == chosen, None, &cells);
                if response.clicked() {
                    self.chosen = i;
                }
                if response.double_clicked() {
                    self.chosen = i;
                    open = true;
                }
            }
        }, |col| {
            let any = !self.listed.is_empty();
            let o = col.button(Btn::new("&Open").default().enabled(any).why("Choose an analysis in the list."));
            if col.button(Btn::new("&Close")) {
                close = true;
            }
            col.gap();
            let n = col.button(Btn::new("&New..."));
            let d = col.button(Btn::new("&Delete").enabled(any).why("Choose an analysis in the list."));
            let c = col.button(Btn::new("Cop&y").enabled(any).why("Choose an analysis in the list."));
            col.gap();
            crate::dialog_help::column_help(col, "dlg-window-analysis");
            (o, n, d, c)
        });
        if self.listed.get(chosen).is_some() {
            ui.label(egui::RichText::new(crate::app::words_for("Kept in this workspace; a backup of the workspace carries it.", "Kept in this browser while you work.")).color(theme::SECONDARY));
        }
        if (open || do_open) && let Some(l) = self.listed.get(chosen).cloned() {
            match wa::saved::load_in(&sam_commands::shared_records::RecordStore::local(&app.workspace_path), &l.name, Some(app.workspace_path.as_path())) {
                Ok((request, Some(mut report), changed)) => {
                    for (id, note) in &request.notes {
                        if let Some(w) = report.windows.iter_mut().find(|w| &w.id == id) {
                            w.note = Some(note.clone());
                        }
                    }
                    show_in_view(app, report, Some(l.name.clone()));
                    let message = if changed.is_empty() {
                        format!("Opened {}.", l.name)
                    } else {
                        let list: Vec<String> = changed.iter().map(|c| format!("{} ({})", c.label, c.reason)).collect();
                        format!("Opened {} as it was last run. Changed since then: {}. New... runs it again with the files as they are now.", l.name, list.join("; "))
                    };
                    outcome = Some(Ok(message));
                    close = true;
                }
                Ok((request, None, _)) => {
                    self.next = Some(Dialog::WindowAnalysisWizard(Box::new(WaWizard::new(app, Some((request, Some(l.name.clone())))))));
                    return (true, None);
                }
                Err(e) => outcome = Some(Err(format!("Could not open {}: {e}", l.name))),
            }
        }
        if do_new {
            self.next = Some(Dialog::WindowAnalysisWizard(Box::new(WaWizard::new(app, None))));
            return (true, None);
        }
        if do_copy && let Some(l) = self.listed.get(chosen) {
            outcome = Some(wa::saved::copy_in(&sam_commands::shared_records::RecordStore::local(&app.workspace_path), &l.name).map(|copied| format!("Copied {} to {copied}.", l.name)).map_err(|e| format!("Could not copy {}: {e}", l.name)));
            self.listed = wa::saved::list_in(&sam_commands::shared_records::RecordStore::local(&app.workspace_path)).unwrap_or_default();
        }
        if do_delete {
            self.deleting = true;
        }
        if self.deleting && let Some(l) = self.listed.get(chosen).cloned() {
            use crate::compat_dictionary::Answer;
            match crate::compat_dictionary::message_box(ctx, "wa-delete", "Confirmation", &format!("Delete the window analysis {}? The update files are not touched.", l.name), &[Answer::Yes, Answer::No]) {
                Some(Answer::Yes) => {
                    self.deleting = false;
                    outcome = Some(wa::saved::delete_in(&sam_commands::shared_records::RecordStore::local(&app.workspace_path), &l.name).map(|_| format!("Deleted {}.", l.name)).map_err(|e| format!("Could not delete {}: {e}", l.name)));
                    self.listed = wa::saved::list_in(&sam_commands::shared_records::RecordStore::local(&app.workspace_path)).unwrap_or_default();
                    self.chosen = self.chosen.min(self.listed.len().saturating_sub(1));
                }
                Some(_) => self.deleting = false,
                None => {}
            }
        }
        (close, outcome)
    }
}

// --------------------------------------------------------------------------------------------- the wizard (WA-UPD...)

/// One update on page 1: what was asked, and what reading it found.
#[derive(Debug, Clone)]
struct Row {
    request: UpdateRequest,
    read: Option<UpdateRead>,
}

impl Row {
    fn data_date(&self) -> Option<&str> {
        self.read.as_ref().and_then(|r| r.row.as_ref()).map(|r| r.data_date.as_str())
    }
    fn refusal(&self) -> Option<&str> {
        self.read.as_ref().and_then(|r| r.refusal.as_deref())
    }
    fn usable(&self) -> bool {
        self.read.as_ref().is_some_and(|r| r.row.is_some() && r.refusal.is_none())
    }
}

enum Msg {
    Read(Vec<UpdateRead>),
    Step(Step),
    Done(Result<wa::report::Report, String>),
}

#[derive(Debug)]
struct Running {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    steps: Vec<Step>,
}

impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("window analysis message")
    }
}

/// New Window Analysis: page 1 the updates, page 2 the windows and measures, page 3 the calculation; Finish runs it.
#[derive(Debug)]
pub(crate) struct WaWizard {
    page: usize,
    rows: Vec<Row>,
    chosen: usize,
    name: String,
    settings: RequestSettings,
    /// The name this analysis was saved under (re-running a saved one keeps it).
    saved: Option<String>,
    notes: Vec<(String, wa::report::AnalystNote)>,
    reading: Option<Receiver<Msg>>,
    running: Option<Running>,
    checks: Option<(usize, bool, String)>,
    from_workspace: Option<FromWorkspace>,
    /// The open project's recorded submissions, read once when the window first draws (a shared project's come from the
    /// server, so not every frame).
    submissions: Option<Vec<sam_commands::submission_pack::record::Record>>,
    new_end: String,
    new_milestone: String,
    problem: Option<String>,
}

#[derive(Debug)]
struct FromWorkspace {
    project: String,
    revisions: Vec<i64>,
    picked: std::collections::BTreeSet<Option<i64>>,
    /// The project's saved baselines (ID, the words shown), each one an update as it was baselined.
    baselines: Vec<(String, String)>,
    picked_baselines: std::collections::BTreeSet<String>,
}

impl FromWorkspace {
    fn of(app: &App, project: String) -> Self {
        let revisions = app.store.as_ref().and_then(|s| s.history(&project).ok()).unwrap_or_default();
        let baselines = baselines_of(app, &project);
        Self { project, revisions, picked: Default::default(), baselines, picked_baselines: Default::default() }
    }
}

/// The project's baselines as saved in the workspace (the analysis reads them from there), oldest data date first.
fn baselines_of(app: &App, project: &str) -> Vec<(String, String)> {
    let Some(store) = app.store.as_ref() else { return Vec::new() };
    let Ok(session) = sam_commands::Session::open(store, project) else { return Vec::new() };
    let mut listed: Vec<_> = session.list_baselines().into_iter().filter(|b| b.read_error.is_none()).collect();
    listed.sort_by(|a, b| a.data_date.cmp(&b.data_date).then_with(|| a.name.cmp(&b.name)));
    listed.into_iter().map(|b| {
        let date = b.data_date.as_deref().map(crate::rate_display::date).unwrap_or_default();
        let shown = if date.is_empty() { format!("Baseline {}", b.name) } else { format!("Baseline {} (data date {date})", b.name) };
        (b.id, shown)
    }).collect()
}

impl WaWizard {
    pub(crate) fn new(app: &App, again: Option<(Request, Option<String>)>) -> Self {
        let fresh = again.is_none();
        let (request, saved) = again.map_or((None, None), |(r, p)| (Some(r), p));
        let name = request.as_ref().and_then(|r| r.name.clone()).unwrap_or_else(|| {
            app.session.as_ref().map(|s| format!("{} updates", s.document().input.project.id)).unwrap_or_default()
        });
        let mut wizard = Self {
            page: 0,
            rows: request.as_ref().map(|r| r.updates.iter().map(|u| Row { request: u.clone(), read: None }).collect()).unwrap_or_default(),
            chosen: 0,
            name,
            settings: request.as_ref().map(|r| r.settings.clone()).unwrap_or_default(),
            saved,
            notes: request.map(|r| r.notes).unwrap_or_default(),
            reading: None,
            running: None,
            checks: None,
            from_workspace: None,
            submissions: None,
            new_end: String::new(),
            new_milestone: String::new(),
            problem: None,
        };
        // The browser try-out keeps the list the person made when the window closes.
        if fresh && crate::app::in_tryout() {
            wizard.rows = KEPT_UPDATES.with(|kept| kept.borrow().iter().map(|r| Row { request: r.request.clone(), read: None }).collect());
        }
        if !wizard.rows.is_empty() {
            wizard.read_all(app);
        }
        wizard
    }

    /// Reads every listed update again on a worker thread (the page keeps its shape meanwhile).
    fn read_all(&mut self, app: &App) {
        let refs: Vec<UpdateRef> = self.rows.iter().map(|r| UpdateRef { source: r.request.source.clone(), label: r.request.label.clone() }).collect();
        let workspace = app.workspace_path.clone();
        let (tx, rx) = mpsc::channel();
        // The page repaints every 80 ms while it waits, so the job needs no repaint of its own.
        let _ = crate::jobs::spawn("sam-window-analysis-read", &egui::Context::default(), crate::jobs::job!(move {
            let _ = tx.send(Msg::Read(wa::read_updates(&refs, Some(workspace.as_path()))));
        }));
        self.reading = Some(rx);
    }

    fn take_reads(&mut self) {
        let Some(rx) = &self.reading else { return };
        match rx.try_recv() {
            Ok(Msg::Read(reads)) => {
                for (row, read) in self.rows.iter_mut().zip(reads) {
                    row.read = Some(read);
                }
                // Oldest first, by data date; an update that could not be read goes last.
                self.rows.sort_by(|a, b| match (a.data_date(), b.data_date()) {
                    (Some(x), Some(y)) => x.cmp(y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                });
                // An analysis is saved by its name: with none typed yet, it takes the project's (the planner can change it on step 3).
                if self.name.trim().is_empty()
                    && let Some(project) = self.rows.iter().find_map(|r| r.read.as_ref().and_then(|x| x.row.as_ref()).map(|x| x.project_id.clone()))
                {
                    self.name = format!("{project} updates");
                }
                self.reading = None;
            }
            Ok(_) | Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.reading = None;
                self.problem = Some("Reading the updates stopped. Remove the last file added and add it again.".into());
            }
        }
    }

    fn usable_count(&self) -> usize {
        self.rows.iter().filter(|r| r.request.included && r.usable()).count()
    }
    fn refused(&self) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.refusal().is_some() || (r.read.as_ref().is_some_and(|x| x.row.is_none()))).collect()
    }
    /// Why the analysis cannot go on yet, in plain words; None when it can.
    fn blocked(&self) -> Option<String> {
        if self.reading.is_some() {
            return Some("The updates are still being read.".into());
        }
        if self.page == 2 && self.name.trim().is_empty() {
            return Some(crate::app::words_for("Name the analysis: it is saved with the workspace under its name.", "Name the analysis: it is kept in this browser under its name.").into());
        }
        let refused = self.refused().len();
        if refused > 0 {
            return Some(format!("Remove the {} that cannot be used first.", crate::window_analysis_ui::count(refused, "file", "files")));
        }
        if self.usable_count() < 2 {
            return Some("Add two or more updates first.".into());
        }
        None
    }

    fn request(&self) -> Request {
        Request {
            name: Some(self.name.trim().to_owned()).filter(|n| !n.is_empty()),
            updates: self.rows.iter().map(|r| r.request.clone()).collect(),
            settings: self.settings.clone(),
            notes: self.notes.clone(),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        self.take_reads();
        if self.reading.is_some() || self.running.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        theme::heading(ui, "New Window Analysis");
        let words = |page: usize| match page {
            0 => ("Updates", "Step 1 of 3 \u{b7} The schedule updates to compare, oldest first"),
            1 => ("Windows and measures", "Step 2 of 3 \u{b7} Where each window starts and ends, and which finish is measured"),
            _ => ("Calculation", "Step 3 of 3 \u{b7} How each update is calculated and how each window is split"),
        };
        crate::dialogs::wizard_pages(ui, "window-analysis", 3, self.page, |ui, page| {
            let (title, step) = words(page);
            ui.label(egui::RichText::new(told(title)).font(theme::semibold(theme::TITLE)));
            ui.label(egui::RichText::new(told(step)).color(theme::SECONDARY));
            ui.add_space(SP_SM);
            match page {
                0 => self.page_updates(app, ui),
                1 => self.page_windows(ui),
                _ => self.page_calculation(ui),
            }
            if let Some(p) = &self.problem {
                ui.label(egui::RichText::new(told(p)).color(theme::LATE_TEXT));
            }
        });
        ui.add_space(SP_SM);
        let blocked = self.blocked();
        let clicks = crate::dialogs::wizard_footer(ui, ("Back", self.page > 0), self.page < 2 && blocked.is_none(), Some(("Finish", blocked.is_none())), Some("Cancel"));
        let mut close = false;
        let mut outcome = None;
        if clicks.cancel {
            close = true;
        }
        if clicks.back && self.page > 0 {
            self.page -= 1;
        }
        if clicks.next && self.page < 2 {
            self.page += 1;
        }
        if clicks.finish && blocked.is_none() {
            self.start(app);
        }
        if crate::app::in_tryout() {
            KEPT_UPDATES.with(|kept| *kept.borrow_mut() = self.rows.clone());
        }
        self.checks_window(ctx);
        self.from_workspace_window(app, ctx);
        if let Some(done) = self.running_window(ctx) {
            match done {
                Ok(report) => {
                    let request = self.request();
                    let keep_as = self.saved.clone().unwrap_or_else(|| self.name.clone());
                    let store = sam_commands::shared_records::RecordStore::local(&app.workspace_path);
                    // Re-running a saved analysis keeps its name; a new one never replaces another of the same name.
                    let saved = if self.saved.is_none() && wa::saved::exists_in(&store, &keep_as).unwrap_or(false) {
                        Err(format!("a saved Window Analysis named \"{keep_as}\" already exists, so nothing was replaced. Run the analysis again under another name, or open that one to run it again"))
                    } else {
                        wa::saved::save_in(&store, &keep_as, &request, Some(&report))
                    };
                    let name = report.name.clone();
                    match saved {
                        Ok(p) => {
                            show_in_view(app, report, Some(p));
                            outcome = Some(Ok(if crate::app::in_tryout() { format!("{name}: the analysis is ready and kept in this browser.") } else { format!("{name}: the analysis is ready and saved with the workspace.") }));
                        }
                        Err(e) => {
                            show_in_view(app, report, None);
                            outcome = Some(Err(format!("{name} is shown but could not be saved: {e}")));
                        }
                    }
                    close = true;
                }
                Err(e) if e == wa::CANCELLED => self.problem = Some(e),
                Err(e) => self.problem = Some(format!("The analysis could not be made: {e}")),
            }
        }
        (close, outcome)
    }

    fn start(&mut self, app: &App) {
        let request = self.request();
        let workspace = app.workspace_path.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = mpsc::channel();
        // The page repaints every 80 ms while it waits, so the job needs no repaint of its own.
        let _ = crate::jobs::spawn("sam-window-analysis", &egui::Context::default(), crate::jobs::job!(move {
            let step_tx = tx.clone();
            let result = wa::run(&request, Some(workspace.as_path()), &mut |s| { let _ = step_tx.send(Msg::Step(s)); }, &stop);
            let _ = tx.send(Msg::Done(result));
        }));
        self.problem = None;
        self.running = Some(Running { rx, cancel, steps: Vec::new() });
    }

    // ---- page 1 (WA-UPD, WA-UPD-EMPTY, WA-UPD-ERROR)
    fn page_updates(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let rows: Vec<[String; 6]> = self.rows.iter().map(|r| {
            let row = r.read.as_ref().and_then(|x| x.row.as_ref());
            let label = r.read.as_ref().map(|x| x.label.clone()).or_else(|| r.request.label.clone()).unwrap_or_default();
            let checks = if let Some(refusal) = r.refusal() {
                refusal.to_owned()
            } else if r.read.is_none() {
                "Reading\u{2026}".into()
            } else if !r.request.included {
                format!("Left out: {}", r.request.left_out_reason.clone().unwrap_or_default())
            } else if let Some(row) = row {
                let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
                match (row.warnings, row.differences) {
                    (0, 0) => "OK".into(),
                    (w, 0) => count(w, "warning", "warnings"),
                    (0, d) => count(d, "difference", "differences"),
                    (w, d) => format!("{}, {}", count(w, "warning", "warnings"), count(d, "difference", "differences")),
                }
            } else {
                "Cannot be read".into()
            };
            [
                if r.usable() { label } else { "Not used".into() },
                row.map(|x| crate::rate_display::date(&x.data_date)).unwrap_or_default(),
                source_words(&r.request.source),
                row.and_then(|x| x.sam_finish.as_deref()).map(crate::rate_display::date).unwrap_or_default(),
                row.and_then(|x| x.file_finish.as_deref()).map(crate::rate_display::date).unwrap_or_default(),
                checks,
            ]
        }).collect();
        let heads = ["Update", "Data date", "Source", "Finish", "File's finish", "Checks"];
        let cols: Vec<Col> = heads.iter().enumerate().map(|(i, h)| {
            let col = Col::fit(ui, h, rows.iter().map(|r| r[i].as_str()));
            if i == 5 { Col { width: col.width.max(140.).min(320.), ..col } } else { col }
        }).collect();
        let chosen = self.chosen.min(self.rows.len().saturating_sub(1));
        let empty = self.rows.is_empty().then_some(
            crate::app::words_for("No updates yet. Add two or more schedule updates of the same project: MPP, XER or XML files, or the project's saved revisions in this workspace. Each pair of updates next to each other in time becomes one window.", "No updates yet. Add two or more schedule updates of the same project: MPP, XER or XML files (the samples are under File > Samples), or the open project as it is now. Each pair of updates next to each other in time becomes one window."),
);
        let any = !self.rows.is_empty();
        // 0.4: the open project's recorded Submission Packs, each as the update it submitted (the pack's own XER copy).
        // The team's recorded submissions on a shared project (the server's records), the workspace's files otherwise.
        if self.submissions.is_none() {
            // web: blocking server call on the UI thread
            self.submissions = Some(match (app.session.as_ref(), app.record_store()) {
                (Some(s), Ok(store)) => sam_commands::submission_pack::record::list_in(&store, &s.document().input.project.id).unwrap_or_default(),
                _ => Vec::new(),
            });
        }
        let submissions = self.submissions.clone().unwrap_or_default();
        let (_, (add_files, add_samples, add_ws, add_subs, remove, check)) = kit::list_window(ui, "wa-updates", &cols, 8, None, empty, |ui| {
            for (i, (r, row)) in rows.iter().zip(&self.rows).enumerate() {
                let tone = if row.refusal().is_some() || (row.read.is_some() && !row.usable()) { theme::LATE_TEXT } else if row.read.as_ref().and_then(|x| x.row.as_ref()).is_some_and(|x| x.warnings + x.differences > 0) { theme::COPPER_TEXT } else { theme::INK };
                let cells: Vec<(&str, Color32)> = r.iter().enumerate().map(|(c, t)| (t.as_str(), if c == 5 { tone } else { theme::INK })).collect();
                if kit::list_row_tinted(ui, &cols, i == chosen, None, &cells).clicked() {
                    self.chosen = i;
                }
            }
        }, |col| {
            let f = col.button(Btn::new("Add &Files..."));
            // The browser try-out's visitor has no sample files on their disk: both samples are offered here.
            let m = crate::app::in_tryout() && col.button(Btn::new("Add &Samples"));
            // The browser try-out has no saved revisions to choose from: the open project, as it is now, is the one to add.
            let w = if crate::app::in_tryout() {
                col.button(Btn::new("Add &Open Project").enabled(app.session.is_some()).why("Open a project first."))
            } else {
                col.button(Btn::new("Add &Revisions...").enabled(app.store.is_some()).why("Open a workspace first."))
            };
            let s = col.button(Btn::new("Add Su&bmissions").enabled(!submissions.is_empty()).why("The open project has no recorded Submission Pack."));
            col.gap();
            let r = col.button(Btn::new("&Remove").enabled(any).why("Choose an update in the list."));
            let c = col.button(Btn::new("&Check...").enabled(self.rows.get(chosen).is_some_and(Row::usable)).why("Choose an update that could be read."));
            col.gap();
            crate::dialog_help::column_help(col, "dlg-window-analysis");
            (f, m, w, s, r, c)
        });
        let refused = self.refused();
        if !refused.is_empty() {
            let names: Vec<String> = refused.iter().map(|r| format!("{} ({})", source_words(&r.request.source), r.refusal().unwrap_or("it cannot be read"))).collect();
            ui.add(egui::Label::new(egui::RichText::new(trs(format!(
                "{} cannot be used: {}. Remove them, or add updates of the same project at other data dates.",
                crate::window_analysis_ui::count(refused.len(), "file", "files"), names.join("; ")
))).color(theme::LATE_TEXT)).wrap());
        } else if let Some(first) = self.rows.iter().find_map(|r| r.read.as_ref().and_then(|x| x.row.as_ref())) {
            let usable = self.usable_count();
            ui.label(egui::RichText::new(trs(format!(
                "Project {} {} \u{b7} {} make {} \u{b7} sorted by data date",
                first.project_id,
                first.name,
                sam_commands::window_analysis::counted(usable, "update", "updates"),
                sam_commands::window_analysis::counted(usable.saturating_sub(1), "window", "windows")
))).color(theme::SECONDARY));
        } else if self.rows.is_empty() {
            ui.label(egui::RichText::new(tr("Next stays off until two updates are listed.")).color(theme::SECONDARY));
        }
        if crate::app::in_tryout() {
            // The browser's chooser answers on a later frame: the file brought in becomes the next row.
            if add_files {
                crate::file_picker::choose_upload(ui.ctx(), ADD_FILES_KEY);
            }
            if let Some(path) = crate::file_picker::take_upload(ADD_FILES_KEY) {
                if !self.rows.iter().any(|r| matches!(&r.request.source, Source::File { path: listed } if *listed == path)) {
                    self.rows.push(Row { request: UpdateRequest::file(&path), read: None });
                }
                self.read_all(app);
            }
            if let Some(note) = crate::file_picker::upload_status(ADD_FILES_KEY) {
                ui.label(egui::RichText::new(told(note)).color(theme::SECONDARY));
            }
            if add_samples {
                // The samples exist only in the browser try-out (and its unit tests).
                #[cfg(any(target_arch = "wasm32", test))]
                for sample in &crate::tryout::SAMPLES {
                    let path = format!("upload/{}", sample.file);
                    let mut request = UpdateRequest::file(&path);
                    request.label = Some(sample.name.to_owned());
                    if !self.rows.iter().any(|r| matches!(&r.request.source, Source::File { path: listed } if *listed == path)) {
                        self.rows.push(Row { request, read: None });
                    }
                }
                self.read_all(app);
            }
        } else if add_files && let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Open, "Add a schedule update (MPP, XER or XML)", "") {
            self.rows.push(Row { request: UpdateRequest::file(&path), read: None });
            self.read_all(app);
        }
        if add_subs {
            // Each submission once, oldest first, named as it was submitted; one already listed is not added again.
            // Each submitted schedule is the workspace's (or the server's) kept copy, written out again as a file beside the
            // workspace so the analysis can read it as an update; the workspace stays the only place the record lives.
            // web: blocking server call on the UI thread
            let store = app.record_store().ok();
            let folder = app.workspace_path.parent().map(|p| p.join(if app.lan.active() { "Shared Submissions" } else { "Submission Schedule Copies" })).unwrap_or_default();
            for record in submissions.iter().rev() {
                let copy = match &store {
                    Some(store) => match sam_commands::submission_pack::record::xer_copy_file_in(store, record, &folder) {
                        Ok(path) => path.display().to_string(),
                        Err(e) => {
                            app.report(Err(e));
                            continue;
                        }
                    },
                    None => continue,
                };
                let listed = self.rows.iter().any(|r| matches!(&r.request.source, Source::File { path } if *path == copy));
                if !listed && std::path::Path::new(&copy).is_file() {
                    let mut request = UpdateRequest::file(&copy);
                    request.label = Some(record.name.clone());
                    self.rows.push(Row { request, read: None });
                }
            }
            self.read_all(app);
        }
        if add_ws && crate::app::in_tryout() {
            if let Some(session) = app.session.as_ref() {
                let source = Source::Revision { project_id: session.document().input.project.id.clone(), revision: None };
                if !self.rows.iter().any(|r| r.request.source == source) {
                    self.rows.push(Row { request: UpdateRequest::of(source), read: None });
                    self.read_all(app);
                }
            }
        } else if add_ws && let Some(store) = app.store.as_ref() {
            let project = app.session.as_ref().map(|s| s.document().input.project.id.clone())
.or_else(|| store.list().ok().and_then(|l| l.first().map(|p| p.id.clone()))).unwrap_or_default();
            self.from_workspace = Some(FromWorkspace::of(app, project));
        }
        if remove && chosen < self.rows.len() {
            self.rows.remove(chosen);
            self.chosen = chosen.saturating_sub(1);
            if !self.rows.is_empty() {
                self.read_all(app);
            }
        }
        if check && let Some(r) = self.rows.get(chosen) {
            self.checks = Some((chosen, r.request.included, r.request.left_out_reason.clone().unwrap_or_default()));
        }
    }

    // ---- page 2 (WA-WIN)
    fn page_windows(&mut self, ui: &mut egui::Ui) {
        kit::option_group(ui, "Windows", |ui| {
            let usable = self.usable_count();
            let mut chosen = self.settings.windows == "chosen";
            let between = ui.radio_value(&mut chosen, false, trs(format!("Between each pair of updates next to each other in time ({})", sam_commands::window_analysis::counted(usable.saturating_sub(1), "window", "windows")))).changed();
            let at = ui.radio_value(&mut chosen, true, tr("At chosen dates and milestones")).changed();
            if between || at {
                self.settings.windows = if chosen { "chosen".into() } else { "consecutive".into() };
            }
            ui.add_enabled_ui(chosen, |ui| {
                crate::kit::row(ui, |ui| {
                    ui.add_space(SP_LG);
                    let caption = ui.label(tr("Window ends"));
                    ui.add(egui::TextEdit::singleline(&mut self.new_end).hint_text(tr("A date (2027-04-30) or a milestone's activity ID")).desired_width(crate::kit::within(ui, 260.))).labelled_by(caption.id);
                    if ui.add(kit::cmd("Add")).clicked() && !self.new_end.trim().is_empty() {
                        self.settings.window_ends.push(self.new_end.trim().to_owned());
                        self.new_end.clear();
                    }
                });
                let mut drop = None;
                for (i, end) in self.settings.window_ends.iter().enumerate() {
                    crate::kit::row(ui, |ui| {
                        ui.add_space(SP_LG * 2.);
                        ui.label(told(end));
                        if ui.small_button(tr("Remove")).clicked() {
                            drop = Some(i);
                        }
                    });
                }
                if let Some(i) = drop {
                    self.settings.window_ends.remove(i);
                }
            });
        });
        ui.add_space(SP_SM);
        kit::option_group(ui, "Measure the finish of", |ui| {
            let mut always = true;
            ui.add_enabled(false, egui::Checkbox::new(&mut always, tr("Project finish (always measured)")));
            let mut drop = None;
            for (i, id) in self.settings.milestones.iter().enumerate() {
                crate::kit::row(ui, |ui| {
                    let mut on = true;
                    if ui.checkbox(&mut on, id.as_str()).changed() && !on {
                        drop = Some(i);
                    }
                });
            }
            if let Some(i) = drop {
                self.settings.milestones.remove(i);
            }
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Milestone"));
                ui.add(egui::TextEdit::singleline(&mut self.new_milestone).hint_text(tr("Its activity ID")).desired_width(crate::kit::within(ui, 200.))).labelled_by(caption.id);
                if ui.add(kit::cmd("Add Milestone")).clicked() && !self.new_milestone.trim().is_empty() {
                    let id = self.new_milestone.trim().to_owned();
                    if !self.settings.milestones.contains(&id) {
                        self.settings.milestones.push(id);
                    }
                    self.new_milestone.clear();
                }
            });
            ui.label(egui::RichText::new(tr("A milestone missing from an update is named on Checks.")).color(theme::SECONDARY));
        });
        ui.add_space(SP_SM);
        kit::option_group(ui, "Units", |ui| {
            crate::layout::form_grid("wa-units").show(ui, |ui| {
                // Each drop-down is named by its caption, for a screen reader (the window walk's accessibility check).
                let caption = kit::label_cell(ui, "Count in");
                egui::ComboBox::from_id_salt("wa-unit").selected_text(match self.settings.unit { Unit::WorkingDays => tr("Working days"), Unit::CalendarDays => tr("Calendar days") }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.settings.unit, Unit::WorkingDays, tr("Working days"));
                    ui.selectable_value(&mut self.settings.unit, Unit::CalendarDays, tr("Calendar days"));
                }).response.labelled_by(caption.id);
                ui.end_row();
                let caption = kit::label_cell(ui, "Calendar");
                let mut calendars: Vec<String> = self.rows.iter().filter_map(|r| r.read.as_ref().and_then(|x| x.row.as_ref())).map(|r| r.calendar.id.clone()).collect();
                calendars.sort();
                calendars.dedup();
                let shown = self.settings.calendar.clone().unwrap_or_else(|| "Each update's project calendar".into());
                ui.add_enabled_ui(self.settings.unit == Unit::WorkingDays, |ui| {
                    egui::ComboBox::from_id_salt("wa-calendar").selected_text(word(shown)).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.settings.calendar, None, tr("Each update's project calendar"));
                        for c in calendars {
                            ui.selectable_value(&mut self.settings.calendar, Some(c.clone()), c);
                        }
                    }).response.labelled_by(caption.id);
                });
                ui.end_row();
            });
        });
    }

    // ---- page 3 (WA-SET)
    fn page_calculation(&mut self, ui: &mut egui::Ui) {
        crate::layout::form_grid("wa-name").show(ui, |ui| {
            let caption = kit::label_cell(ui, "Analysis name");
            let w = crate::layout::Width::Long.points(ui);
            let first = ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(crate::kit::within(ui, w))).labelled_by(caption.id);
            crate::kit::first_field(ui, &first);
            ui.end_row();
        });
        ui.add_space(SP_SM);
        kit::option_group(ui, "Calculation of each update", |ui| {
            ui.radio_value(&mut self.settings.basis, Basis::SamRecalculation, tr("SAM recalculates every update at its own data date, with its own saved schedule options"));
            ui.label(egui::RichText::new(tr("      The file's own dates are kept beside SAM's; any difference is listed on Checks.")).color(theme::SECONDARY));
            ui.radio_value(&mut self.settings.basis, Basis::FileDates, tr("Use each file's own dates as they are, without recalculating"));
            ui.label(egui::RichText::new(tr("      The numbers are then only as good as each file's last calculation.")).color(theme::SECONDARY));
        });
        ui.add_space(SP_SM);
        kit::option_group(ui, "Split each window", |ui| {
            let can = self.settings.basis == Basis::SamRecalculation;
            ui.add_enabled(can, egui::Checkbox::new(&mut self.settings.half_step, tr("Half-step: separate the effect of progress from the effect of revisions")))
.on_disabled_hover_text(tr("The split needs SAM's recalculation of every update."));
            ui.label(egui::RichText::new(tr("      The half-step keeps the earlier update's logic and durations and takes the later update's progress.")).color(theme::SECONDARY));
        });
        ui.add_space(SP_SM);
        kit::option_group(ui, "Driving path", |ui| {
            crate::layout::form_grid("wa-path").show(ui, |ui| {
                kit::label_cell(ui, "Path");
                ui.label(tr("Longest path"));
                ui.end_row();
                let caption = kit::label_cell(ui, "Near the path within");
                ui.add(egui::DragValue::new(&mut self.settings.near_days).range(0..=365).suffix("d")).labelled_by(caption.id);
                ui.end_row();
            });
        });
        ui.add_space(SP_SM);
        let usable = self.usable_count();
        let half = if self.settings.half_step && self.settings.basis == Basis::SamRecalculation { format!(" and {} half-step schedules", usable.saturating_sub(1)) } else { String::new() };
        let calc = if self.settings.basis == Basis::SamRecalculation { format!("Finish calculates {usable} updates{half}") } else { format!("Finish reads {usable} updates' own dates") };
        ui.label(trs(format!("{calc}, then opens the Window Analysis view. The updates are not changed.")));
    }

    // ---- WA-CHECKS
    fn checks_window(&mut self, ctx: &egui::Context) {
        let Some((i, mut include, mut reason)) = self.checks.clone() else { return };
        let Some(row) = self.rows.get(i).and_then(|r| r.read.as_ref()).and_then(|r| r.row.clone()) else {
            self.checks = None;
            return;
        };
        let (mut ok, mut cancel) = (false, false);
        let modal = theme::Modal::new(egui::Id::new("wa-checks")).show(ctx, |ui| {
            theme::heading(ui, format!("Update Checks: {}", row.label));
            ui.label(egui::RichText::new(trs(format!(
                "{} \u{b7} data date {} \u{b7} {} activities \u{b7} {}, {}",
                source_words(&row.source), crate::rate_display::date(&row.data_date), row.activity_count,
                crate::window_analysis_ui::count(row.warnings, "warning", "warnings"), crate::window_analysis_ui::count(row.differences, "difference", "differences")
))).color(theme::SECONDARY));
            crate::kit::beside(ui, |ui| {
                ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
                ui.vertical(|ui| {
                    crate::kit::set_max_width(ui, 560.);
                    kit::tab_table(ui, ("wa-checks", i), "Update Checks", &["Check", "Result", "What was found"], kit::ROW_H * 4., |ui| {
                        for c in &row.checks {
                            ui.label(told(&c.title));
                            let (words, colour) = match c.result {
                                CheckResult::Pass => ("OK", theme::GREEN_TEXT),
                                CheckResult::Warning => ("Warning", theme::COPPER_TEXT),
                                CheckResult::Difference => ("Difference", theme::COPPER_TEXT),
                                CheckResult::NotChecked => ("Not checked", theme::SECONDARY),
                                CheckResult::Error => ("Could not calculate", theme::LATE_TEXT),
                            };
                            ui.label(egui::RichText::new(told(words)).color(colour));
                            ui.label(told(&c.what));
                            ui.end_row();
                        }
                    });
                    ui.add_space(SP_SM);
                    kit::option_group(ui, "Use of this update", |ui| {
                        ui.radio_value(&mut include, true, tr("Include it as it is; the warnings go into the report"));
                        ui.radio_value(&mut include, false, tr("Leave it out of the analysis"));
                        ui.add_enabled_ui(!include, |ui| {
                            crate::kit::row(ui, |ui| {
                                ui.add_space(SP_LG);
                                let caption = ui.label(tr("Reason"));
                                ui.add(egui::TextEdit::singleline(&mut reason).hint_text(tr("Required when the update is left out")).desired_width(crate::kit::within(ui, 320.))).labelled_by(caption.id);
                            });
                        });
                    });
                });
                kit::command_column(ui, |col| {
                    ok = col.button(Btn::new("&OK").default().enabled(include || !reason.trim().is_empty()).why("Give the reason for leaving the update out."));
                    cancel = col.button(Btn::new("Cancel"));
                    col.gap();
                    crate::dialog_help::column_help(col, "dlg-window-analysis");
                });
            });
        });
        cancel |= crate::kit::dismissed(&modal);
        if ok {
            if let Some(r) = self.rows.get_mut(i) {
                r.request.included = include;
                r.request.left_out_reason = if include { None } else { Some(reason.trim().to_owned()) };
            }
            self.checks = None;
        } else if cancel {
            self.checks = None;
        } else {
            self.checks = Some((i, include, reason));
        }
    }

    // ---- From Workspace (page 1)
    fn from_workspace_window(&mut self, app: &mut App, ctx: &egui::Context) {
        let Some(pick) = self.from_workspace.as_mut() else { return };
        let projects = app.store.as_ref().and_then(|s| s.list().ok()).unwrap_or_default();
        let (mut ok, mut cancel) = (false, false);
        let mut switch = None;
        let modal = theme::Modal::new(egui::Id::new("wa-from-workspace")).show(ctx, |ui| {
            theme::heading(ui, "Updates from the Workspace");
            crate::layout::form_grid("wa-ws").show(ui, |ui| {
                let caption = kit::label_cell(ui, "Project");
                let shown = projects.iter().find(|p| p.id == pick.project).map(|p| format!("{} {}", p.id, p.name)).unwrap_or_else(|| pick.project.clone());
                egui::ComboBox::from_id_salt("wa-ws-project").selected_text(word(shown)).show_ui(ui, |ui| {
                    for p in &projects {
                        if ui.selectable_label(p.id == pick.project, format!("{} {}", p.id, p.name)).clicked() {
                            switch = Some(p.id.clone());
                        }
                    }
                }).response.labelled_by(caption.id);
                ui.end_row();
            });
            ui.label(egui::RichText::new(tr("Each saved revision or baseline of the project is one update; tick the ones to compare.")).color(theme::SECONDARY));
            let mut now = pick.picked.contains(&None);
            if ui.checkbox(&mut now, tr("The project as it is now")).changed() {
                if now { pick.picked.insert(None); } else { pick.picked.remove(&None); }
            }
            egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                for (id, shown) in &pick.baselines {
                    let mut on = pick.picked_baselines.contains(id);
                    if ui.checkbox(&mut on, shown.as_str()).changed() {
                        if on { pick.picked_baselines.insert(id.clone()); } else { pick.picked_baselines.remove(id); }
                    }
                }
                for r in pick.revisions.iter().rev() {
                    let mut on = pick.picked.contains(&Some(*r));
                    if ui.checkbox(&mut on, trs(format!("Revision {r}"))).changed() {
                        if on { pick.picked.insert(Some(*r)); } else { pick.picked.remove(&Some(*r)); }
                    }
                }
            });
            (ok, cancel) = crate::dialogs::button_row(ui, "Add", !pick.picked.is_empty() || !pick.picked_baselines.is_empty());
        });
        cancel |= crate::kit::dismissed(&modal);
        if let Some(id) = switch {
            *pick = FromWorkspace::of(app, id);
        }
        if ok {
            let project = pick.project.clone();
            let picked: Vec<Option<i64>> = pick.picked.iter().copied().collect();
            for baseline_id in pick.picked_baselines.iter().cloned().collect::<Vec<_>>() {
                self.rows.push(Row { request: UpdateRequest::of(Source::Baseline { project_id: project.clone(), baseline_id }), read: None });
            }
            for revision in picked {
                self.rows.push(Row { request: UpdateRequest::of(Source::Revision { project_id: project.clone(), revision }), read: None });
            }
            self.from_workspace = None;
            self.read_all(app);
        } else if cancel {
            self.from_workspace = None;
        }
    }

    // ---- WA-RUN
    fn running_window(&mut self, ctx: &egui::Context) -> Option<Result<wa::report::Report, String>> {
        let running = self.running.as_mut()?;
        let mut done = None;
        loop {
            match running.rx.try_recv() {
                Ok(Msg::Step(step)) => {
                    if let Some(last) = running.steps.iter_mut().find(|s| s.stage == step.stage) {
                        *last = step;
                    } else {
                        running.steps.push(step);
                    }
                }
                Ok(Msg::Done(result)) => {
                    done = Some(result);
                    break;
                }
                Ok(Msg::Read(_)) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = Some(Err("The analysis stopped before it finished.".into()));
                    break;
                }
            }
        }
        if done.is_some() {
            self.running = None;
            return done;
        }
        let name = self.name.clone();
        let stages = [("read", "Read the updates"), ("check", "Check them"), ("calculate", "Calculate each update"), ("half_step", "Half-step schedules"), ("measure", "Measure the windows")];
        let mut cancel = false;
        let _ = theme::Modal::new(egui::Id::new("wa-running")).show(ctx, |ui| {
            theme::heading(ui, format!("Window Analysis: {name}"));
            let mut total = 0usize;
            let mut finished = 0usize;
            for (stage, words) in stages {
                let step = running.steps.iter().find(|s| s.stage == stage);
                // The step's state is a painted mark (no text glyph stands in for an icon): done, running, waiting.
                #[derive(Clone, Copy)]
                enum Mark { Done, Running, Waiting }
                let (mark, counts, label) = match step {
                    Some(s) if s.done >= s.of && s.of > 0 => (Mark::Done, format!("{} of {}", s.done, s.of), String::new()),
                    Some(s) => (Mark::Running, format!("{} of {}", s.done, s.of), s.label.clone()),
                    None => (Mark::Waiting, String::new(), String::new()),
                };
                if let Some(s) = step {
                    total += s.of;
                    finished += s.done.min(s.of);
                }
                crate::kit::row(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(12., 12.), egui::Sense::hover());
                    let (c, r) = (rect.center(), 5.);
                    match mark {
                        Mark::Done => {
                            ui.painter().circle_filled(c, r, theme::GREEN_TEXT);
                            ui.painter().line_segment([c + egui::vec2(-2.5, 0.), c + egui::vec2(-0.5, 2.)], egui::Stroke::new(1.5, theme::CANVAS));
                            ui.painter().line_segment([c + egui::vec2(-0.5, 2.), c + egui::vec2(2.5, -2.)], egui::Stroke::new(1.5, theme::CANVAS));
                        }
                        Mark::Running => {
                            ui.painter().circle_stroke(c, r, egui::Stroke::new(2., theme::BLUE_BRIGHT));
                        }
                        Mark::Waiting => {
                            ui.painter().circle_stroke(c, r - 0.5, egui::Stroke::new(1., theme::DISABLED_TEXT));
                        }
                    }
                    let text = if label.is_empty() { words.to_owned() } else { format!("{words}: {label}") };
                    ui.label(if step.is_some() { egui::RichText::new(told(text)) } else { egui::RichText::new(told(text)).color(theme::DISABLED_TEXT) });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(told(counts)).color(theme::SECONDARY));
                    });
                });
            }
            let fraction = if total == 0 { 0. } else { finished as f32 / total as f32 };
            ui.add(egui::ProgressBar::new(fraction).desired_width(crate::kit::within(ui, 420.)));
            crate::kit::row(ui, |ui| {
                ui.label(egui::RichText::new(tr("Cancel stops here and saves nothing.")).color(theme::SECONDARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(kit::cmd("Cancel")).clicked();
                });
            });
        });
        if cancel {
            running.cancel.store(true, Ordering::Relaxed);
        }
        None
    }
}

// --------------------------------------------------------------------------------------------------------- WA-EXPORT

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Html,
    Xlsx,
    Json,
    /// 0.4: printed through the report page writer, as Schedule Health and the Submission Pack print.
    Pdf,
}

impl Format {
    fn suffix(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Xlsx => "xlsx",
            Format::Json => "json",
            Format::Pdf => "pdf",
        }
    }
}

/// Export Window Analysis: the open analysis as an HTML page, an Excel workbook or JSON (the same data the command line and
/// MCP return). Every file carries the update files with their fingerprints, data dates, calendar and settings.
#[derive(Debug)]
pub(crate) struct WaExport {
    format: Format,
    folder: PathBuf,
    stem: String,
    path: String,
}

impl WaExport {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        if self.path.is_empty() {
            self.path = self.folder.join(format!("{}.{}", self.stem, self.format.suffix())).display().to_string();
        }
        theme::heading(ui, "Export Window Analysis");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                kit::option_group(ui, "Format", |ui| {
                    let before = self.format;
                    ui.radio_value(&mut self.format, Format::Html, tr("HTML page: the window table, the chart and every window's detail"));
                    ui.radio_value(&mut self.format, Format::Xlsx, tr("Excel workbook (.xlsx), one sheet per section"));
                    ui.radio_value(&mut self.format, Format::Json, tr("JSON, the same data the command line and MCP return"));
                    ui.radio_value(&mut self.format, Format::Pdf, tr("PDF: the windows table, then each window's driving path"));
                    if before != self.format {
                        let p = PathBuf::from(&self.path);
                        self.path = p.with_extension(self.format.suffix()).display().to_string();
                    }
                });
                ui.add_space(SP_SM);
                ui.label(egui::RichText::new(tr("Every export names the update files with their fingerprints, data dates, calendar and settings, so the result can be reproduced.")).color(theme::SECONDARY));
                ui.add_space(SP_SM);
                crate::kit::row(ui, |ui| {
                    let caption = ui.label(tr("File"));
                    let w = crate::layout::Width::Long.points(ui);
                    crate::file_picker::path_box(ui, &mut self.path, crate::file_picker::Kind::Save, "Export Window Analysis", w).labelled_by(caption.id);
                });
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Save").default().enabled(!self.path.trim().is_empty()).why("Name the file to write.")) {
                    let Some(report) = app.window_analysis.report.as_ref() else { return };
                    let path = PathBuf::from(self.path.trim());
                    let written = match self.format {
                        Format::Html => crate::files::write_new(&path, wa::export::to_html(report).as_bytes()),
                        Format::Xlsx => wa::export::to_xlsx(report).and_then(|bytes| crate::files::write_new(&path, &bytes)),
                        Format::Json => wa::export::to_json(report).and_then(|bytes| crate::files::write_new(&path, &bytes)),
                        Format::Pdf => {
                            let pages = sam_commands::printed_pages::window_analysis_pages(report);
                            let marks = sam_commands::report_page::lay_out(&pages, sam_commands::report_page::Paper::default());
                            crate::files::write_io(&path, &sam_commands::report_page::pdf(&marks, "Window Analysis")).map_err(|e| e.to_string().into())
                        }
                    };
                    outcome = Some(written.map(|_| format!("Wrote {}.", path.display())).map_err(|e| format!("Could not write {}: {e}", path.display())));
                    close = true;
                }
                if col.button(Btn::new("Cancel")) {
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-window-analysis");
            });
        });
        (close, outcome)
    }
}
