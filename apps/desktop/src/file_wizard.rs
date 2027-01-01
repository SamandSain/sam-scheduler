//! File > Import and File > Export as expected: one wizard window with a format
//! page (the radio choices, the standard PM version list, the Microsoft Project type list), a page for what is
//! exchanged (Project, Resource Only, Role Only), for an export the page of projects (Export, Project ID, Project
//! Name), and a page for the file. Prev, Next, Finish and Cancel behave as the standard: Prev is off on the first page and
//! Finish is on only on the last page. The last button hands over to SAM's own page for the chosen format, which
//! does its work at once (App::wizard_finishes): an export writes its file, an import shows what the file holds, and the
//! button says which. Options... opens that same page for the choices most files do not need. The engines underneath,
//! their previews and refusals, are the ones SAM already has and no exported byte changes. Formats SAM builds that the standard list does not have (Sam project, the schedule table CSV and
//! SDEF) follow the standard radios.

use crate::lang::{told, tr};
use crate::{
    app::App,
    dialogs::{Dialog, FileAction},
    exchange_formats_ui::{Format, Page},
    import_export_wizards::Direction,
};
use eframe::egui;
use sam_exchange::msp_xml::MspVersion;

/// One radio choice of the format page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    PmXer,
    ContractorXer,
    CompatXml,
    Xlsx,
    Msp,
    Uncefact,
    Ipmdar,
    Cpp,
    Sam,
    Csv,
    Sdef,
}

impl Choice {
    /// The standard caption (SAM's own entries use SAM's names).
    fn caption(self) -> &'static str {
        match self {
            Self::PmXer => "XER File",
            Self::ContractorXer => "XER for older versions",
            Self::CompatXml => "XML File",
            Self::Xlsx => "Spreadsheet - (XLSX)",
            Self::Msp => "Microsoft Project",
            Self::Uncefact => "UN/CEFACT Format 6 - (XML)",
            Self::Ipmdar => "IPMDAR Format",
            Self::Cpp => "CPP Format",
            Self::Sam => "SAM project (.schd)",
            Self::Csv => "Schedule table (.csv)",
            Self::Sdef => "SDEF (.sdef)",
        }
    }
}

/// What the second page asks to exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Project,
    ResourceOnly,
    RoleOnly,
}

/// The standard Contractor version list (its disabled drop-down beside the radio).
const CONTRACTOR_VERSIONS: [&str; 2] = ["6.1 or later", "5.0"];

#[derive(Debug)]
pub(crate) struct Wizard {
    direction: Direction,
    /// 1-based page: 1 format, 2 type, then for an export 3 projects and 4 file, for an import 3 file.
    page: u8,
    choice: Choice,
    /// The standard PM version (the standard first drop-down); the list is SAM's `xer_version::VERSIONS`.
    xer_version: String,
    contractor_version: String,
    /// The Microsoft Project type: an index into `msp_types` of the direction.
    msp_type: usize,
    kind: Kind,
    /// Whether the open project is ticked in the page of projects.
    export_current: bool,
    path: String,
    /// What an XER is written in, as Import's own page takes it (xer_letters.rs).
    encoding: String,
    suggested_path: String,
    /// The wizard's last refusal, shown under the page.
    error: Option<String>,
}

impl Wizard {
    /// Whether this wizard exports (the Help topic differs).
    pub(crate) fn is_export(&self) -> bool {
        self.direction == Direction::Export
    }

    pub(crate) fn new(direction: Direction, workspace: &std::path::Path) -> Self {
        let file = match direction {
            Direction::Import => FileAction::Import,
            Direction::Export => FileAction::ExportXer,
        };
        let path = match Dialog::file(file, workspace) {
            Dialog::File { path, .. } => path,
            _ => String::new(),
        };
        Self {
            direction,
            page: 1,
            choice: Choice::PmXer,
            xer_version: sam_exchange::xer_version::DEFAULT.to_owned(),
            contractor_version: CONTRACTOR_VERSIONS[0].to_owned(),
            msp_type: 0,
            kind: Kind::Project,
            export_current: true,
            suggested_path: path.clone(),
            path,
            encoding: crate::xer_letters::CHOICES[0].to_owned(),
            error: None,
        }
    }

    pub(crate) fn direction(&self) -> Direction {
        self.direction
    }

    fn last_page(&self) -> u8 {
        match self.direction {
            Direction::Import => 3,
            Direction::Export => 4,
        }
    }

    /// The last button, named for what it does: an export is finished by it, an import is shown before it is added.
    fn last_button(&self) -> &'static str {
        match (self.direction, self.choice) {
            // This format needs one of the workspace's templates, chosen on its own page.
            (Direction::Export, Choice::Cpp) => "Continue",
            (Direction::Export, _) => "Finish",
            // SAM's own file says in a window of its own what it holds (an older.sam.json is opened as it is), and the browser try-out reads these straight into its one project.
            (Direction::Import, Choice::Sam) => "Import",
            (Direction::Import, Choice::PmXer | Choice::CompatXml) if crate::app::in_tryout() => "Import",
            (Direction::Import, _) if self.kind != Kind::Project => "Preview",
            (Direction::Import, _) => "Preview Import",
        }
    }

    /// Whether the format's own page has choices beyond the file.
    fn has_options(&self) -> bool {
        !matches!((self.direction, self.choice), (Direction::Import, Choice::Sam) | (Direction::Export, Choice::Sam | Choice::Csv | Choice::Cpp))
    }

    fn title(&self) -> &'static str {
        match self.direction {
            Direction::Import => "Import",
            Direction::Export => "Export",
        }
    }

    /// The choices of the format page in the standard order, then SAM's own.
    fn choices(&self) -> &'static [Choice] {
        // The browser try-out has no workspace file to bring in or write out: no SAM project file choice there.
        if crate::app::in_tryout() {
            return match self.direction {
                Direction::Import => &[Choice::PmXer, Choice::CompatXml, Choice::Xlsx, Choice::Msp, Choice::Sdef],
                Direction::Export => &[
                    Choice::PmXer, Choice::ContractorXer, Choice::CompatXml, Choice::Xlsx, Choice::Msp, Choice::Uncefact, Choice::Ipmdar,
                    Choice::Cpp, Choice::Csv, Choice::Sdef,
                ],
            };
        }
        match self.direction {
            Direction::Import => &[Choice::PmXer, Choice::CompatXml, Choice::Xlsx, Choice::Msp, Choice::Sam, Choice::Sdef],
            Direction::Export => &[
                Choice::PmXer, Choice::ContractorXer, Choice::CompatXml, Choice::Xlsx, Choice::Msp, Choice::Uncefact, Choice::Ipmdar,
                Choice::Cpp, Choice::Sam, Choice::Csv, Choice::Sdef,
            ],
        }
    }

    /// The refusal for a choice SAM does not build, in the words of the wizard table, or None.
    fn refusal(&self) -> Option<String> {
        if self.kind != Kind::Project {
            let what = if self.kind == Kind::ResourceOnly { "resources" } else { "roles" };
            return match self.direction {
                // Export: the dictionary tables of the open project, as XER.
                Direction::Export if self.choice == Choice::PmXer => None,
                Direction::Export if self.choice == Choice::ContractorXer => Some(format!("SAM exports {what} only as XER File; the older-version XER takes Project here.")),
                Direction::Export => Some(format!("SAM exports {what} only as XER File; choose that format or Project.")),
                Direction::Import if self.choice == Choice::PmXer => None,
                Direction::Import => Some(format!("SAM reads {what} only from XER File; choose that format or Project.")),
            };
        }
        None
    }

    /// The SAM page this wizard hands over to.
    fn target(&self, workspace: &std::path::Path) -> Result<Dialog, String> {
        if let Some(why) = self.refusal() {
            return Err(why);
        }
        let suggested = self.direction == Direction::Export && self.path == self.suggested_path;
        let path = if suggested {
            let Dialog::File { path, .. } = Dialog::file(FileAction::ExportXer, workspace) else { unreachable!() };
            path
        } else {
            self.path.trim().to_owned()
        };
        let direction = self.direction;
        let page = |format: Format| Dialog::Formats(Box::new(Page::new(direction, format, &path)));
        let with_path = |mut dialog: Dialog| {
            if let Dialog::File { path: shown, .. } = &mut dialog {
                if !suggested && !path.is_empty() {
                    *shown = path.clone();
                }
            }
            dialog
        };
        Ok(match (direction, self.choice) {
            (Direction::Import, Choice::PmXer) if self.kind != Kind::Project => {
                let action = if self.kind == Kind::ResourceOnly { FileAction::ImportResourcesXer } else { FileAction::ImportRolesXer };
                with_path(Dialog::file(action, workspace))
            }
            (Direction::Import, Choice::PmXer) => Dialog::ImportXer {
                path: path.clone(),
                encoding: self.encoding.clone(),
                context: crate::exchange_formats_ui::default_context(),
                manager_policy: None,
                globals: Default::default(),
            },
            (Direction::Import, Choice::CompatXml) => Dialog::ImportXml {
                path: path.clone(),
                context: crate::exchange_formats_ui::default_context(),
            },
            (Direction::Import, Choice::Xlsx) => page(Format::Xlsx),
            (Direction::Import, Choice::Msp) => match crate::exchange_formats_ui::msp_types(Direction::Import).get(self.msp_type) {
                Some((_, format, _)) => page(*format),
                None => page(Format::MspXml),
            },
            (Direction::Import, Choice::Sam) => with_path(Dialog::file(FileAction::Import, workspace)),
            (Direction::Import, Choice::Sdef) => page(Format::Sdef),
            (Direction::Import, _) => return Err("SAM has no import for that choice.".into()),
            (Direction::Export, Choice::PmXer) if self.kind != Kind::Project => {
                let action = if self.kind == Kind::ResourceOnly { FileAction::ExportResourcesXer } else { FileAction::ExportRolesXer };
                with_path(Dialog::file(action, workspace))
            }
            (Direction::Export, Choice::PmXer | Choice::ContractorXer) => with_path(Dialog::file(FileAction::ExportXer, workspace)),
            (Direction::Export, Choice::CompatXml) => with_path(Dialog::file(FileAction::ExportXml, workspace)),
            (Direction::Export, Choice::Xlsx) => page(Format::Xlsx),
            (Direction::Export, Choice::Msp) => match crate::exchange_formats_ui::msp_types(Direction::Export).get(self.msp_type) {
                Some((_, format, version)) => Dialog::Formats(Box::new(Page::new(direction, *format, &path).with_msp_version(version.unwrap_or(MspVersion::Xml2002_3)))),
                None => page(Format::Mpp),
            },
            (Direction::Export, Choice::Uncefact) => page(Format::Uncefact),
            (Direction::Export, Choice::Ipmdar) => page(Format::IpmdarSpd),
            (Direction::Export, Choice::Cpp) => page(Format::Cpp),
            (Direction::Export, Choice::Sam) => with_path(Dialog::file(FileAction::ExportSam, workspace)),
            (Direction::Export, Choice::Csv) => with_path(Dialog::file(FileAction::ExportCsv, workspace)),
            (Direction::Export, Choice::Sdef) => page(Format::Sdef),
        })
    }

    /// Use the same file names on both pages. Going back to change the format
    /// updates an untouched suggestion and leaves a typed name alone.
    fn suggest_export_path(&mut self, workspace: &std::path::Path) {
        if self.direction != Direction::Export || self.path != self.suggested_path {
            return;
        }
        self.path = match self.target(workspace) {
            Ok(Dialog::File { path, .. }) => path,
            Ok(Dialog::Formats(page)) => page.path().to_owned(),
            _ => return,
        };
        self.suggested_path.clone_from(&self.path);
    }

    /// Draws the wizard. Returns whether to close, and the dialog to show in its place.
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Dialog>) {
        crate::theme::heading(ui, self.title());
        crate::kit::rule(ui);
        let mut options = false;
        let export = self.direction == Direction::Export;
        crate::dialogs::wizard_pages(ui, self.title(), usize::from(self.last_page()), usize::from(self.page) - 1, |ui, page| {
            match page {
                0 => self.format_page(ui),
                1 => self.kind_page(ui),
                2 if export => self.projects_page(app, ui),
                _ => options |= self.file_page(ui, &mut app.schd_with_records),
            }
            if let Some(error) = &self.error {
                ui.colored_label(crate::theme::CRITICAL, told(error));
            }
        });
        ui.add_space(crate::layout::SP_MD);
        crate::kit::rule(ui);
        let last = self.page == self.last_page();
        let mut close = false;
        let mut replacement = None;
        let can_finish = last && (self.direction == Direction::Import || self.export_current) && !self.path.trim().is_empty();
        let can_next = !last && !(self.direction == Direction::Export && self.page == 3 && !self.export_current);
        let clicks = crate::dialogs::wizard_footer(ui, ("Prev", self.page > 1), can_next, Some((self.last_button(), can_finish)), Some("Cancel"));
        if clicks.cancel {
            close = true;
        }
        if clicks.back {
            self.page -= 1;
            self.error = None;
        }
        if clicks.next {
            let refused = if self.page == 2 && self.kind != Kind::Project { self.refusal() } else { None };
            if let Some(why) = refused {
                self.error = Some(why);
            } else {
                self.page += 1;
                if self.page == self.last_page() { self.suggest_export_path(&app.workspace_path); }
                self.error = None;
            }
        }
        if clicks.finish || options {
            match self.target(&app.workspace_path) {
                Ok(dialog) => {
                    if matches!(&dialog, Dialog::File { action: FileAction::ExportXer, .. }) {
                        if self.choice == Choice::ContractorXer {
                            let version = if self.contractor_version == CONTRACTOR_VERSIONS[0] { "6.1" } else { self.contractor_version.as_str() };
                            app.xer_export_version = version.to_owned();
                            app.xer_version_notice = false;
                        } else {
                            app.xer_export_version = if self.xer_version == sam_exchange::xer_version::DEFAULT { String::new() } else { self.xer_version.clone() };
                            app.xer_version_notice = !app.xer_export_version.is_empty();
                        }
                    }
                    replacement = Some(dialog);
                    app.wizard_finishes = !options && self.choice != Choice::Cpp;
                    ui.ctx().request_repaint();
                }
                Err(why) => self.error = Some(why),
            }
        }
        // The standard Import and Export wizards have no Help.
        (close, replacement)
    }

    fn format_page(&mut self, ui: &mut egui::Ui) {
        let export = self.direction == Direction::Export;
        // r18: the reference's page (r16-atlas captures\file-export): its title and sentence, then each format with its
        // version or file type on the same line in one column beside the radios, live while that format is chosen. The
        // boxes sat above or under their radio with their own "XER version" captions.
        ui.label(egui::RichText::new(if export { tr("Export Format") } else { tr("Import Format") }).font(crate::theme::semibold(crate::theme::TITLE)));
        ui.label(if export { tr("Select the export format.") } else { tr("Select the import format.") });
        ui.add_space(crate::layout::SP_SM);
        egui::Grid::new("file-wizard-formats").num_columns(2).spacing([24., 6.]).show(ui, |ui| {
            for choice in self.choices().iter().copied() {
                ui.radio_value(&mut self.choice, choice, told(choice.caption()));
                let on = self.choice == choice;
                match choice {
                    Choice::PmXer if export => {
                        ui.add_enabled_ui(on, |ui| {
                            egui::ComboBox::from_id_salt("file-wizard-xer-version").width(crate::kit::within(ui, 120.)).selected_text(self.xer_version.clone()).show_ui(ui, |ui| {
                                for version in sam_exchange::xer_version::VERSIONS {
                                    ui.selectable_value(&mut self.xer_version, version.to_owned(), version);
                                }
                            }).response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Project Manager version")));
                        });
                    }
                    Choice::ContractorXer => {
                        ui.add_enabled_ui(on, |ui| {
                            egui::ComboBox::from_id_salt("file-wizard-contractor-version").width(crate::kit::within(ui, 120.)).selected_text(self.contractor_version.clone()).show_ui(ui, |ui| {
                                for version in CONTRACTOR_VERSIONS {
                                    ui.selectable_value(&mut self.contractor_version, version.to_owned(), version);
                                }
                            }).response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Older XER version")));
                        });
                    }
                    Choice::Msp => {
                        let types = crate::exchange_formats_ui::msp_types(self.direction);
                        self.msp_type = self.msp_type.min(types.len().saturating_sub(1));
                        ui.add_enabled_ui(on, |ui| {
                            egui::ComboBox::from_id_salt("file-wizard-msp-type")
.width(crate::kit::within(ui, 120.))
.selected_text(types.get(self.msp_type).map_or("", |t| t.0))
.show_ui(ui, |ui| {
                                    for (i, (label, _, _)) in types.iter().enumerate() {
                                        ui.selectable_value(&mut self.msp_type, i, told(*label));
                                    }
                                }).response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Microsoft Project type")));
                        });
                    }
                    _ => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
    }

    fn kind_page(&mut self, ui: &mut egui::Ui) {
        ui.radio_value(&mut self.kind, Kind::Project, tr("Project"));
        ui.radio_value(&mut self.kind, Kind::ResourceOnly, tr("Resource Only"));
        ui.radio_value(&mut self.kind, Kind::RoleOnly, tr("Role Only"));
    }

    /// The standard grid of the projects an export can take: Export (a box), Project ID and Project Name.
    fn projects_page(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let open: Vec<(String, String)> = app.session.iter().map(|s| (s.document().input.project.id.clone(), s.document().name.clone())).collect();
        let frame = crate::layout::group_frame(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width().min(520.));
            crate::layout::table_grid("file-wizard-projects").striped(true).num_columns(3).show(ui, |ui| {
                crate::theme::strong(ui, tr("Export"));
                crate::theme::strong(ui, tr("Project ID"));
                crate::theme::strong(ui, tr("Project Name"));
                ui.end_row();
                for (id, name) in &open {
                    ui.checkbox(&mut self.export_current, "").on_hover_text(tr("SAM exports the open project"));
                    ui.label(id.as_str());
                    ui.label(name.as_str());
                    ui.end_row();
                }
            });
        });
        crate::file_grid::mark(ui, "file-wizard-projects", "Projects", frame.response.rect);
        if open.is_empty() {
            ui.label(tr("Please open a project before performing this kind of export."));
        }
    }

    /// The file, and whether Options... was pressed.
    fn file_page(&mut self, ui: &mut egui::Ui, along: &mut bool) -> bool {
        let kind = match self.direction {
            Direction::Import => crate::file_picker::Kind::Open,
            Direction::Export => crate::file_picker::Kind::Save,
        };
        crate::dialogs::path_text(ui, &mut self.path, kind);
        if (self.direction, self.choice, self.kind) == (Direction::Import, Choice::PmXer, Kind::Project) { crate::xer_letters::ask(ui, self.path.trim(), &mut self.encoding); }
        if self.choice == Choice::Sam && self.direction == Direction::Export { crate::schd_ui::along(ui, along); }
        if !self.has_options() { return false; }
        ui.add_space(crate::layout::SP_SM);
        ui.add(crate::kit::cmd("Options...")).clicked()
    }
}

impl Wizard {
    /// File > Import opened by a file dropped on the window (r23-import, C12): the format by the file's ending (.xer and
    ///.zip are XER,.xml is XML,.mpp and.mpx are Microsoft Project's) and the file chosen, on the last page so its button is ready.
    pub(crate) fn for_dropped(workspace: &std::path::Path, file: &std::path::Path) -> Option<Self> {
        let ending = file.extension()?.to_str()?.to_ascii_lowercase();
        let choice = match ending.as_str() {
            "xer" | "zip" => Choice::PmXer,
            "xml" => Choice::CompatXml,
            "mpp" | "mpx" => Choice::Msp,
            "xlsx" => Choice::Xlsx,
            "sdef" => Choice::Sdef,
            _ => return None,
        };
        let mut wizard = Self::new(Direction::Import, workspace);
        wizard.msp_type = crate::exchange_formats_ui::msp_types(Direction::Import).iter().position(|(name, _, _)| name.eq_ignore_ascii_case(&ending)).unwrap_or(0);
        wizard.choice = choice;
        wizard.path = file.display().to_string();
        wizard.page = wizard.last_page();
        Some(wizard)
    }
}

/// The browser's file chooser of "Open your own file" (file_picker.rs keeps what was chosen under this number).
#[cfg(target_arch = "wasm32")]
pub(crate) const OWN_FILE: u64 = 0x4f57_4e46_494c_45;

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// A file dropped on the page whose bytes are read, by its virtual path, until the next frame opens File > Import.
    static DROPPED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

impl App {
    /// A.xer,.xml or.zip file dropped on the window opens File > Import with that file chosen (r23-import, C12).
    /// Anything else dropped is left alone; nothing is read or changed until the person finishes the wizard.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn accept_dropped_files(&mut self, ctx: &egui::Context) {
        // A page is given the file, not its place: its bytes are read first. The try-out opens an XER at once; anything else opens
        // File > Import with the file chosen, as on the desktop.
        if let Some(path) = DROPPED.with(|d| d.borrow_mut().take())
            && let Some(wizard) = Wizard::for_dropped(&self.workspace_path, std::path::Path::new(&path))
        {
            self.open_dialog(Dialog::FileWizard(Box::new(wizard)));
        }
        self.open_own_file(ctx);
        let Some(file) = ctx.input(|i| i.raw.dropped_files.iter().find(|f| Wizard::for_dropped(std::path::Path::new(""), f.path()).is_some()).cloned()) else { return };
        if self.lan.active() || self.dialog.is_some() {
            return;
        }
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let name = file.path().display().to_string();
            if let Ok(bytes) = file.bytes_async().await {
                if crate::tryout::active() && crate::tryout::opens_at_once(&name) {
                    crate::tryout::bring(name, bytes);
                } else {
                    let path = crate::files::keep_upload(&name, bytes);
                    DROPPED.with(|d| *d.borrow_mut() = Some(path));
                }
                ctx.request_repaint();
            }
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn accept_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if dropped.is_empty() || self.lan.active() || self.dialog.is_some() {
            return;
        }
        if let Some(file) = dropped.iter().find(|file| sam_commands::schd::is_schd(file)) {
            self.open_schd(file);
        } else if let Some(wizard) = dropped.iter().find_map(|file| Wizard::for_dropped(&self.workspace_path, file)) {
            self.open_dialog(Dialog::FileWizard(Box::new(wizard)));
        }
    }

    /// "Open your own file" over the sample: the file chosen opens as a dropped one does; one whose ending says nothing asks what it is.
    #[cfg(target_arch = "wasm32")]
    fn open_own_file(&mut self, ctx: &egui::Context) {
        if let Some(note) = crate::file_picker::upload_status(OWN_FILE) { self.message = note; }
        let Some(path) = crate::file_picker::take_upload(OWN_FILE) else { return };
        let name = path.strip_prefix("upload/").unwrap_or(&path).to_owned();
        match (crate::tryout::opens_at_once(&name), crate::files::read(&path), Wizard::for_dropped(&self.workspace_path, std::path::Path::new(&path))) {
            (true, Ok(bytes), _) => crate::tryout::bring(name, bytes),
            (_, _, Some(wizard)) => self.open_dialog(Dialog::FileWizard(Box::new(wizard))),
            _ => self.open_file_wizard(Direction::Import),
        }
        ctx.request_repaint();
    }

    /// File > Import and File > Export: The standard wizard.
    pub(crate) fn open_file_wizard(&mut self, direction: Direction) {
        let wizard = Wizard::new(direction, &self.workspace_path);
        self.open_dialog(Dialog::FileWizard(Box::new(wizard)));
    }
}

#[test]
fn export_suggests_the_selected_format_before_finish_and_keeps_typed_names() {
    let workspace = std::path::Path::new("work.db");
    let mut wizard = Wizard::new(Direction::Export, workspace);
    assert_eq!(wizard.path, "project.xer");
    wizard.choice = Choice::Xlsx;
    wizard.suggest_export_path(workspace);
    assert_eq!(wizard.path, "project.xlsx");
    wizard.choice = Choice::Csv;
    wizard.suggest_export_path(workspace);
    assert_eq!(wizard.path, "schedule.csv");
    wizard.path = "my-plan.csv".into();
    wizard.suggest_export_path(workspace);
    assert_eq!(wizard.path, "my-plan.csv");
}
