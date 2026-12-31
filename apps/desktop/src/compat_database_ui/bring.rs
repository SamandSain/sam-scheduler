//! File > Import from a Database: the projects of a scheduling program's database, ticked in a list and sent to SAM Cloud, or saved as files.
//! The database is only read. What arrives in SAM Cloud is a set of files like any other: the import page there lists them, asks who may open
//! them, and sets each finish beside SAM's (apps/server/src/bring.rs).
use super::*;
use sam_exchange::compat_database::Project;
use sam_lan_client::{Client, RequestError, cloud_app::{self, Company}};
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf, sync::{Arc, atomic::{AtomicUsize, Ordering}}};

/// Where the projects go.
#[derive(Clone, Debug)]
enum To { Cloud(Company), Folder(PathBuf) }

/// What became of it: how many projects went, and which did not, with the reason.
struct Went { projects: usize, not: Vec<(String, String)>, to: To }

struct Work { done: Arc<AtomicUsize>, of: usize, answer: mpsc::Receiver<Result<Went, String>> }

/// One file: a project, or the ones that relationships tie together, with their baselines.
struct Parcel { name: String, projects: usize, ids: Vec<i64> }

#[derive(Default)]
pub(crate) struct BringDatabase {
    source: OpenCompatDatabase,
    ticked: BTreeSet<i64>,
    find: String,
    to: usize,
    folder: String,
    work: Option<Work>,
    went: Option<Went>,
    error: Option<String>,
}

impl fmt::Debug for BringDatabase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.debug_struct("BringDatabase").field("ticked", &self.ticked.len()).finish_non_exhaustive() }
}

/// A project's own name, and the name of a file for it.
fn named(project: &Project) -> &str { project.name.as_deref().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(&project.code) }
fn file_name(text: &str) -> String {
    let name: String = text.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).take(80).collect();
    let name = name.trim().trim_end_matches('.').to_owned();
    if name.is_empty() { "project".into() } else { name }
}

/// The ticked projects as files. A project tied to one that stays behind goes alone: its file says what it was tied to.
fn parcels(catalog: &Catalog, ticked: &BTreeSet<i64>) -> Vec<Parcel> {
    let ids: Vec<i64> = ticked.iter().copied().collect();
    let by: BTreeMap<i64, &Project> = catalog.projects.iter().map(|p| (p.source_id, p)).collect();
    let mut names = BTreeSet::new();
    sam_exchange::compat_file::tied(&ids, &catalog.ties).into_iter().filter_map(|group| {
        let first = by.get(group.first()?)?;
        let base = file_name(&first.code);
        let mut name = base.clone();
        for n in 2.. { if names.insert(name.to_lowercase()) { break; } name = format!("{base} ({n})"); }
        Some(Parcel { name, projects: group.len(), ids: compat_database::with_baselines(catalog, &group) })
    }).collect()
}

fn plain(error: RequestError) -> String {
    if error.status == Some(404) || error.status == Some(405) { "This server has an older version of SAM, which cannot take several projects at once. Save them as files instead.".into() } else { error.plain().to_owned() }
}

/// One question to a company's server, signed in with this computer's sign-in.
type Asked<'a> = &'a mut dyn FnMut(&Client) -> Result<(), RequestError>;
fn signed_in(address: &str, call: Asked) -> Result<(), String> { cloud_app::with_server(address, |client| call(client)) }

/// Takes the parcels out one after the other. One that cannot be read is named, and the others go on.
fn send(provider: &dyn Provider, parcels: Vec<Parcel>, from: &str, to: To, done: &AtomicUsize, with_server: &dyn Fn(&str, Asked) -> Result<(), String>) -> Result<Went, String> {
    let mut went = Went { projects: 0, not: vec![], to: to.clone() };
    let mut bring = None;
    for parcel in parcels {
        let file = compat_database::take_out(provider, &parcel.ids).map(|(bytes, _)| bytes);
        let gone = file.and_then(|bytes| match &to {
            To::Folder(folder) => {
                let mut path = folder.join(format!("{}.xer", parcel.name));
                for n in 2.. { if !path.exists() { break; } path = folder.join(format!("{} ({n}).xer", parcel.name)); }
                std::fs::write(&path, bytes).map_err(|error| format!("{}: {error}", path.display()))
            }
            To::Cloud(company) => with_server(&company.address, &mut |client| {
                let mut one = || {
                    let id = match bring { Some(id) => id, None => *bring.insert(client.begin_bring()?) };
                    client.bring_file(id, &format!("{from}/{}.xer", parcel.name), bytes.clone())
                };
                one().map_err(|error: RequestError| RequestError::new(error.status, None, plain(error)))
            }),
        });
        match gone {
            Ok(()) => went.projects += parcel.projects,
            // Nothing can go to a server that does not answer or does not know how.
            Err(why) if bring.is_none() && matches!(to, To::Cloud(_)) => return Err(why),
            Err(why) => went.not.push((parcel.name, why)),
        }
        done.fetch_add(1, Ordering::Relaxed);
    }
    if let (To::Cloud(company), Some(id), true) = (&to, bring, went.projects > 0) {
        with_server(&company.address, &mut |client| client.read_bring(id))?;
    }
    Ok(went)
}

impl BringDatabase {
    pub(crate) fn new(workspace: &Path) -> Self { Self { source: OpenCompatDatabase::new(workspace), ..Self::default() } }

    #[cfg(test)]
    pub(crate) fn of_file(path: &str, folder: &str) -> Self { Self { source: OpenCompatDatabase { path: path.into(), ..OpenCompatDatabase::default() }, folder: folder.into(), ..Self::default() } }

    /// Every project of a database file, sent to a server with the token of somebody's sign-in there: how many went, and which did not.
    #[cfg(test)]
    pub(crate) fn sent(path: &str, origin: &str, token: &str) -> Result<(usize, Vec<(String, String)>), String> {
        let window = Self::of_file(path, "");
        let (from, token) = (window.from(), token.to_owned());
        let company = Company { slug: "test".into(), name: "Test".into(), address: origin.into(), closed: None };
        let (answer, answered) = mpsc::channel();
        window.source.with_provider("sam-bring-database", move |provider| {
            let went = compat_database::list(provider).and_then(|catalog| {
                let ticked = catalog.projects.iter().filter(|p| p.baseline_of.is_none()).map(|p| p.source_id).collect();
                send(provider, parcels(&catalog, &ticked), &from, To::Cloud(company), &AtomicUsize::new(0), &|address, call| call(&Client::with_token(address, &token)?).map_err(|error| error.plain().to_owned()))
            });
            let _ = answer.send(went.map(|went| (went.projects, went.not)));
        })?;
        answered.recv().map_err(|error| error.to_string())?
    }

    /// The name the projects' folder gets in the list of the import page: the database's.
    fn from(&self) -> String {
        let name = match self.source.kind {
            SourceKind::Sqlite => Path::new(self.source.path.trim()).file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            SourceKind::SqlServer => self.source.sql.database.trim().to_owned(),
        };
        file_name(&name)
    }

    fn begin(&mut self, ctx: &egui::Context, to: To) {
        self.error = None;
        let Some(catalog) = &self.source.catalog else { return };
        let parcels = parcels(catalog, &self.ticked);
        let (done, of, from) = (Arc::new(AtomicUsize::new(0)), parcels.len(), self.from());
        let (send_answer, answer) = mpsc::channel();
        let (ctx, count) = (ctx.clone(), done.clone());
        match self.source.with_provider("sam-bring-database", move |provider| {
            let _ = send_answer.send(send(provider, parcels, &from, to, &count, &signed_in));
            ctx.request_repaint();
        }) {
            Ok(()) => self.work = Some(Work { done, of, answer }),
            Err(error) => self.error = Some(error),
        }
    }

    fn hear(&mut self, ctx: &egui::Context) {
        let Some(work) = &self.work else { return };
        let answer = match work.answer.try_recv() {
            Ok(answer) => answer,
            Err(mpsc::TryRecvError::Empty) => { ctx.request_repaint_after(std::time::Duration::from_millis(300)); return }
            Err(mpsc::TryRecvError::Disconnected) => Err("Enterprise database read ended before returning a result".into()),
        };
        self.work = None;
        match answer {
            Ok(went) => {
                // The rest is chosen where the projects are: on the import page of the company, in the browser.
                if let (To::Cloud(company), true) = (&went.to, went.projects > 0) { ctx.open_url(egui::OpenUrl::new_tab(format!("https://cloud.samandsain.com/c/{}/import", company.slug))); }
                self.went = Some(went);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.source.receive();
        self.hear(ui.ctx());
        crate::theme::heading(ui, "Import from a Database");
        if let Some(went) = &self.went {
            ui.label(trs(match &went.to {
                To::Cloud(company) => format!("Projects sent to {}: {}. Choose there which ones to import.", company.name, went.projects),
                To::Folder(folder) => format!("Projects saved in {}: {}", folder.display(), went.projects),
            }));
            if !went.not.is_empty() {
                ui.label(trs(format!("Could not be read: {}", went.not.len())));
                egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| for (name, why) in &went.not { ui.label(format!("{name}: {}", told(why))); });
            }
            if ui.add(crate::kit::cmd("Back to the list")).clicked() { self.went = None; }
            return crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        }
        ui.label(tr("SAM only reads the database. Nothing in it changes."));
        let busy = self.source.pending.is_some() || self.work.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            let (changed, ready) = self.source.connection(ui, &[(SourceKind::Sqlite, "Database file"), (SourceKind::SqlServer, "SQL Server")], true);
            if changed { self.ticked.clear(); }
            if ui.add_enabled(ready, crate::kit::cmd("List Projects")).clicked() {
                self.ticked.clear();
                self.source.start(ui.ctx(), Read::Catalog);
            }
            self.list(ui);
        });
        if let Some(work) = &self.work {
            let done = work.done.load(Ordering::Relaxed);
            ui.add(egui::ProgressBar::new(done as f32 / work.of.max(1) as f32).text(trs(format!("{done} of {}", work.of))));
        } else if busy { ui.spinner(); }
        for error in [&self.source.error, &self.error].into_iter().flatten() {
            // What is missing in a database that is none of a scheduling program says nothing to the person; it is there under the pointer.
            if error.contains("Unsupported enterprise") { ui.label(tr("SAM does not know this kind of database. Choose the database of your scheduling program.")).on_hover_text(error); }
                else if error.contains("existing enterprise SQLite file") { ui.label(tr("There is no such file.")); }
                else { ui.label(told(error)); }
        }
        crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
    }

    /// The projects with a box each, and where they go.
    fn list(&mut self, ui: &mut egui::Ui) {
        let Some(catalog) = &self.source.catalog else { return };
        if let Some(note) = catalog.read_note { ui.label(told(note)); }
        crate::kit::rule(ui);
        let words = self.find.trim().to_lowercase();
        // A baseline comes with its project and is no line of its own.
        let mut shown: Vec<&Project> = catalog.projects.iter().filter(|p| p.baseline_of.is_none() && (named(p).to_lowercase().contains(&words) || p.code.to_lowercase().contains(&words))).collect();
        shown.sort_by_cached_key(|p| named(p).to_lowercase());
        let all = !shown.is_empty() && shown.iter().all(|p| self.ticked.contains(&p.source_id));
        crate::kit::row(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.find).hint_text(tr("Find a project")).desired_width(crate::kit::within(ui, 220.))).accessible_name(tr("Find a project"));
            if ui.button(tr(if all { "Clear selection" } else { "Select All" })).clicked() {
                for p in &shown { if all { self.ticked.remove(&p.source_id); } else { self.ticked.insert(p.source_id); } }
            }
        });
        const WIDTHS: [f32; 4] = [250., 70., 90., 90.];
        let height = ui.spacing().interact_size.y;
        let cell = |ui: &mut egui::Ui, width: f32, text: egui::RichText| ui.allocate_ui_with_layout(egui::vec2(width, height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            crate::kit::set_min_width(ui, width);
            ui.add(egui::Label::new(text).truncate());
        });
        crate::kit::row(ui, |ui| {
            // As wide as the box in front of each row.
            ui.add_space(ui.spacing().icon_width + ui.spacing().item_spacing.x);
            for (title, width) in ["Project", "Activities", "Finish", "Last changed"].into_iter().zip(WIDTHS) { cell(ui, width, egui::RichText::new(tr(title)).strong()); }
        });
        let ticked = &mut self.ticked;
        egui::ScrollArea::vertical().id_salt("bring-database-projects").max_height(260.).auto_shrink([false, true]).show_rows(ui, height, shown.len(), |ui, rows| for p in &shown[rows] {
            crate::kit::row(ui, |ui| {
                let mut on = ticked.contains(&p.source_id);
                if ui.checkbox(&mut on, "").accessible_name(named(p)).changed() { if on { ticked.insert(p.source_id); } else { ticked.remove(&p.source_id); } }
                let day = |text: &Option<String>| text.as_deref().map(|text| crate::gantt::display_date(text, false)).unwrap_or_default();
                let name = if named(p) == p.code { p.code.clone() } else { format!("{} ({})", named(p), p.code) };
                for (text, width) in [name, p.activities.map(|n| n.to_string()).unwrap_or_default(), day(&p.finish), day(&p.changed)].into_iter().zip(WIDTHS) { cell(ui, width, egui::RichText::new(text)); }
            });
        });
        ui.label(trs(format!("Projects selected: {}", self.ticked.len())));
        crate::kit::rule(ui);
        let companies: Vec<Company> = cloud_app::known().map(|places| places.companies.into_iter().filter(|company| company.closed.is_none()).collect()).unwrap_or_default();
        let mut to = None;
        if companies.is_empty() { ui.label(tr("To send them to SAM Cloud, open the SAM Cloud program and sign in.")); } else { crate::kit::row(ui, |ui| {
            self.to = self.to.min(companies.len().saturating_sub(1));
            if let Some(company) = companies.get(self.to) {
                if ui.add_enabled(!self.ticked.is_empty(), crate::kit::cmd("Send to SAM Cloud")).clicked() { to = Some(To::Cloud(company.clone())); }
                if companies.len() > 1 {
                    egui::ComboBox::from_id_salt("bring-database-company").selected_text(&company.name)
.show_ui(ui, |ui| for (n, company) in companies.iter().enumerate() { ui.selectable_value(&mut self.to, n, &company.name); }).response.accessible_name(tr("Company"));
                } else { ui.label(&company.name); }
            }
        }); }
        ui.collapsing(tr("Save as files instead"), |ui| {
            crate::dialogs::path_text(ui, &mut self.folder, crate::file_picker::Kind::Folder);
            let folder = PathBuf::from(self.folder.trim());
            if ui.add_enabled(!self.ticked.is_empty() && folder.is_dir(), crate::kit::cmd("Save the files")).clicked() { to = Some(To::Folder(folder)); }
        });
        if let Some(to) = to { self.begin(ui.ctx(), to); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_a_name_every_system_takes() {
        assert_eq!([file_name("A/B: phase 2?"), file_name(".. "), file_name("Road")], ["A-B- phase 2-", "project", "Road"].map(str::to_owned));
    }
}
