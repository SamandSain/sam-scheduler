//! SAM's own project file,.schd, in the app: File > Export writes it, and File > Import, a file dropped on the window and a double
//! click on the file open it. Opening shows what the file holds first; the project is added when the person says so, and a project
//! that is here already is opened, never replaced. The file itself is only read (sam_commands::schd).
use crate::app::{Action, App};
use crate::dialogs::Dialog;
use crate::lang::{told, tr, trs};
use eframe::egui;
use sam_commands::schd::{self, Opened};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where the project of the file stands on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Here {
    No,
    /// Unchanged since; `missing` of the file's records are not here.
    Same { missing: usize },
    /// Another state of it; a copy would get this ID.
    Changed { copy: String },
}

/// The window that opens a.schd.
#[derive(Debug)]
pub(crate) struct OpenFile {
    path: PathBuf,
    read: Result<(Arc<Opened>, Here), String>,
}

/// What the person chose to do with the file.
#[derive(Clone, Debug)]
pub enum Add {
    /// The project, under this ID when its own is taken.
    Project(Option<String>),
    /// Only the records the project here does not have.
    Records,
}

pub(crate) enum Answer { Stay, Close, Do(Action) }

impl OpenFile {
    pub(crate) fn show(&self, ui: &mut egui::Ui) -> Answer {
        crate::kit::set_width(ui, 460.);
        crate::theme::heading(ui, "Open SAM Project");
        ui.small(self.path.display().to_string());
        ui.add_space(crate::layout::SP_SM);
        let (file, here) = match &self.read {
            Ok(read) => read,
            Err(why) => {
                ui.colored_label(crate::theme::CRITICAL, told(why.as_str()));
                ui.add_space(crate::layout::SP_SM);
                return if ui.add(crate::kit::cmd("Close")).clicked() { Answer::Close } else { Answer::Stay };
            }
        };
        ui.label(egui::RichText::new(&file.project_name).font(crate::theme::semibold(crate::theme::TITLE)));
        crate::layout::table_grid("schd-holds").num_columns(2).show(ui, |ui| {
            let mut row = |name: &str, value: String| { ui.label(told(name)); ui.label(value); ui.end_row(); };
            row("Project ID", file.project_id.clone());
            row("Data Date", crate::rate_display::date(&file.data_date));
            row("Activities", file.activities.to_string());
            if !file.counts.none() { row("With it", counted(file.counts)); }
            row("Made by", format!("{}, {}", file.contents.made_by, crate::rate_display::date(file.contents.made_at.get(..10).unwrap_or_default())));
        });
        ui.add_space(crate::layout::SP_SM);
        let act = |add: Add| Answer::Do(Action::AddSchd(Arc::clone(file), add));
        let open = || Answer::Do(Action::Open(file.project_id.clone()));
        ui.label(match here {
            Here::No => tr("Add it to your projects to work on it. The file itself stays as it is.").to_owned(),
            Here::Same { missing: 0 } => tr("This project is already on this computer, the same as in the file.").to_owned(),
            Here::Same { .. } => tr("This project is already on this computer, the same as in the file. The file also has saved work that is not here.").to_owned(),
            Here::Changed { copy } => trs(format!("{} is already on this computer, and it is not the same as in the file. Open the one here, or add the file as a new project {copy}. Neither replaces the other.", file.project_id)),
        });
        ui.add_space(crate::layout::SP_MD);
        let mut answer = Answer::Stay;
        crate::kit::row(ui, |ui| {
            let main = |ui: &mut egui::Ui, name: &str| ui.add(crate::theme::main_button(name, true)).clicked();
            match here {
                Here::No => if main(ui, "Add Project") { answer = act(Add::Project(None)); },
                Here::Same { missing: 0 } => if main(ui, "Open Project") { answer = open(); },
                Here::Same { .. } => if main(ui, "Add the Saved Work") { answer = act(Add::Records); },
                Here::Changed { copy } => {
                    if main(ui, "Open the One Here") { answer = open(); }
                    if ui.add(crate::kit::cmd("Add as a New Project")).clicked() { answer = act(Add::Project(Some(copy.clone()))); }
                }
            }
            if ui.add(crate::kit::cmd("Cancel")).clicked() { answer = Answer::Close; }
        });
        answer
    }
}

/// "saved analyses: 2, submissions: 1", in the person's language.
fn counted(counts: schd::Counts) -> String { schd::counted(counts).into_iter().map(|one| told(one).into_owned()).collect::<Vec<_>>().join(", ") }

/// The tick for what goes along, where a.schd is saved.
pub(crate) fn along(ui: &mut egui::Ui, with: &mut bool) {
    ui.add_space(crate::layout::SP_SM);
    ui.checkbox(with, tr("Include saved analyses, submission records and items marked in Schedule Health"));
    ui.small(tr("Leave them out when the file goes to someone who should not see them, such as the other side of a claim."));
}

impl App {
    /// Reads a.schd and shows what it holds.
    pub(crate) fn open_schd(&mut self, path: &Path) {
        if self.lan.active() {
            self.report(Err("Close the shared project first, then open the file again.".into()));
            return;
        }
        let window = self.schd_window(path);
        self.open_dialog(window);
    }

    pub(crate) fn schd_window(&self, path: &Path) -> Dialog {
        Dialog::OpenSchd(Box::new(OpenFile { path: path.to_owned(), read: self.read_schd(path) }))
    }

    fn read_schd(&self, path: &Path) -> Result<(Arc<Opened>, Here), String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let file = schd::open_file(path)?;
            let store = self.store.as_ref().ok_or("No workspace")?;
            let here = match self.free_import_id(&file.project_id)? {
                None => Here::No,
                // The project as it is saved here: work in the open one that is not saved yet makes it another.
                Some(copy) => {
                    let id = &file.project_id;
                    let unsaved = self.session.as_ref().is_some_and(|s| &s.document().input.project.id == id && s.dirty());
                    if !unsaved && file.same_as(&sam_commands::Session::open(store, id)?) { Here::Same { missing: file.missing_records(store.path(), id)? } } else { Here::Changed { copy } }
                }
            };
            Ok((Arc::new(file), here))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            Err("A .schd file opens in SAM Scheduler on a computer. Export an XER to bring the project into the browser.".into())
        }
    }

    /// Adds what the window showed: the project saved, with its records, and opened.
    pub(crate) fn add_schd(&mut self, file: &Opened, add: Add, ctx: &egui::Context) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let store = self.store.as_mut().ok_or("No workspace")?;
            let place = store.path().to_path_buf();
            let id = match &add {
                Add::Project(id) => {
                    let mut session = file.session(id.as_deref())?;
                    session.save(store)?;
                    session.document().input.project.id.clone()
                }
                Add::Records => file.project_id.clone(),
            };
            let records = file.add_records(&place, &id);
            self.refresh_projects()?;
            self.perform(Action::Open(id.clone()), ctx)?;
            self.view = crate::app::View::Activities;
            match records {
                Err(why) => return Err(format!("{} is added, but not all of its saved analyses, submissions and marks: {why}", file.project_name)),
                Ok(0) => self.message = format!("{} is on this computer now.", file.project_name),
                Ok(_) => self.message = trs(format!("{} is on this computer now, with {}.", file.project_name, counted(file.counts))),
            }
            self.failure = false;
            Ok(())
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (file, add, ctx);
            Err("No workspace".into())
        }
    }

    /// Writes the open project as a.schd and says what went along.
    pub(crate) fn write_schd(&self, path: &Path) -> Result<String, String> {
        let session = self.session.as_ref().ok_or("No open project")?;
        let store = if self.schd_with_records { Some(self.record_store()?) } else { None };
        let (bytes, counts) = schd::pack(session, store.as_ref(), env!("CARGO_PKG_VERSION"))?;
        #[cfg(not(target_arch = "wasm32"))]
        sam_commands::write_new(path, &bytes)?;
        #[cfg(target_arch = "wasm32")]
        crate::files::write_new(path, &bytes)?;
        Ok(if counts.none() { format!("Exported {}", path.display()) } else { trs(format!("Exported {}, with {}.", path.display(), counted(counts))) })
    }
}

/// A double click on a file while SAM is open: the new program leaves the file's name for the open window and ends, so the project
/// opens there and not in a second window. Both use files in SAM's settings folder; nothing goes over a network.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod request {
    use std::fs::File;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    /// The file this program was started with, or one another start left for it.
    static WAITING: Mutex<Option<PathBuf>> = Mutex::new(None);
    /// Held as long as this window is the one that takes files.
    static HELD: OnceLock<File> = OnceLock::new();

    fn place(name: &str) -> Option<PathBuf> { sam_storage::platform::config_file(name) }

    fn lock_file() -> Option<File> {
        let path = place("window.lock")?;
        std::fs::create_dir_all(path.parent()?).ok()?;
        File::options().create(true).truncate(false).write(true).open(path).ok()
    }

    pub(crate) fn wait_with(file: PathBuf) { *WAITING.lock().unwrap_or_else(|e| e.into_inner()) = Some(file); }

    /// The name of the file that waits, for the first window of all.
    pub(crate) fn waiting() -> Option<String> {
        WAITING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|f| Some(f.file_name()?.to_string_lossy().into_owned()))
    }

    pub(crate) fn take() -> Option<PathBuf> { WAITING.lock().unwrap_or_else(|e| e.into_inner()).take() }

    /// The first window to open takes the files of later starts.
    pub(crate) fn listen(ctx: eframe::egui::Context) {
        let Some(lock) = lock_file().filter(|f| f.try_lock().is_ok()) else { return };
        if HELD.set(lock).is_err() { return; }
        let Some(letter) = place("open-file.txt") else { return };
        let _ = std::fs::remove_file(&letter);
        let _ = std::thread::Builder::new().name("sam-open-file".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(400));
            if let Ok(text) = std::fs::read_to_string(&letter) && std::fs::remove_file(&letter).is_ok() {
                wait_with(PathBuf::from(text));
                ctx.request_repaint();
            }
        });
    }

    /// Leaves the file for the window that is open. False when there is none, or it does not take it: then this program opens it.
    pub(crate) fn hand_over(file: &Path) -> bool {
        let Some(lock) = lock_file() else { return false };
        if lock.try_lock().is_ok() { return false; }
        let (Some(letter), Some(text)) = (place("open-file.txt"), file.to_str()) else { return false };
        // Written beside it and then given its name, so the other program never reads half of it.
        let draft = letter.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&draft, text).is_err() || std::fs::rename(&draft, &letter).is_err() { return false; }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(100));
            if !letter.exists() { return true; }
        }
        std::fs::remove_file(&letter).is_err()
    }

    impl crate::app::App {
        /// Opens the file that waits, once no other window is open over the schedule.
        pub(crate) fn open_waiting_file(&mut self, ctx: &eframe::egui::Context) {
            if self.dialog.is_some() || self.lan.busy() { return; }
            if let Some(file) = take() {
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Focus);
                self.open_schd(&file);
            }
        }
    }
}
