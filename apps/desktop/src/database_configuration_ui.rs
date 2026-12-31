//! Database Configuration and the sign-in window, working as the 25.12 release's do, in
//!
//! Database Configuration (the standard.Launcher.DBConfig.exe): the alias list (Add, select to Modify, Delete), then
//! Select Driver Type (Database Alias, Driver Type, and per driver: new or existing standalone database; SQL Server or
//! the database Connection String, Enable Project Checker, Enable SQL Logging, Keystore), then for a new standalone database
//! Login Name, Personal Name, the password twice and Base Currency, then File Name and Load sample data; for SQL
//! Server and the database the public login. Test, then Save when it passes.
//!
//! The sign-in window (the standard LoginNameInput, PasswordInput, AliasInput, ConnectButton) opens before the main window
//! when SAM starts from the Start menu; with no database set up yet SAM opens Database Configuration first, as
//! needs one before first use. Signing in to a SQL Server or database goes through Professional
//! Integration API: the API checks the user's Login Name and password, and only
//! when it accepts does SAM open the database (Open Database, with the alias's public login). Without an API set up
//! for the alias, and for a standalone file (the API supports only the database and SQL Server), the sign-in is refused.
//! `sam-desktop --database-configuration /name=value...` runs the standard command line (sam_commands::database_configuration).
//! The logic and checks are sam_storage's and sam_commands' database_configuration; this file draws them.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use eframe::egui::{self, RichText};
use sam_commands::database_configuration as actions;
use sam_storage::database_configuration::{
    self as dbc, Alias, Book, Driver, Keystore, NewStandalone, Sealed, SignIn, StandaloneKind,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

use crate::theme::{BLUE_DEEP, BORDER, SECONDARY};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// screen A: the alias list.
    Aliases,
    /// Screen B: Select Driver Type.
    DriverType,
    /// Screen C: the new standalone database's login and base currency.
    NewLogin,
    /// Screen D: the new standalone database's file and sample data.
    NewFile,
    /// Screen D': an existing standalone database's file.
    ExistingFile,
    /// Screen E: SQL Server or the database public login.
    PublicLogin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standalone {
    New,
    Existing,
}

/// The entries of the alias being added or modified. Passwords live only here and in a running Test or Save.
struct Draft {
    /// The alias's name before Modify, so it can be renamed.
    replacing: Option<String>,
    name: String,
    driver: Driver,
    standalone: Standalone,
    new: NewStandalone,
    existing_file: String,
    connection: String,
    project_checker: bool,
    sql_logging: bool,
    keystore: Keystore,
    public_user: String,
    public_password: String,
    /// The sealed password kept from before Modify; kept unless a new password is typed.
    kept_password: Sealed,
    public_group: String,
}

impl Draft {
    fn add(book: &Book, drivers: &[Driver]) -> Self {
        let name = if book.get(dbc::DEFAULT_ALIAS).is_none() { dbc::DEFAULT_ALIAS.to_owned() } else { String::new() };
        Self {
            replacing: None,
            name,
            driver: drivers.first().copied().unwrap_or(Driver::Standalone),
            standalone: Standalone::New,
            new: NewStandalone { file: dbc::suggested_new_file().display().to_string(), ..NewStandalone::default() },
            existing_file: String::new(),
            connection: String::new(),
            project_checker: false,
            sql_logging: false,
            keystore: Keystore::default(),
            public_user: String::new(),
            public_password: String::new(),
            kept_password: Sealed::default(),
            public_group: "1".into(),
        }
    }

    fn modify(alias: &Alias) -> Self {
        let mut draft = Self::add(&Book::default(), &[alias.driver]);
        draft.replacing = Some(alias.name.clone());
        draft.name = alias.name.clone();
        draft.driver = alias.driver;
        // A saved standalone alias is a connection to its file now (the standard behaviour: Modifying a Connection).
        draft.standalone = Standalone::Existing;
        if alias.driver == Driver::Standalone {
            draft.existing_file = alias.connection.clone();
        } else {
            draft.connection = alias.connection.clone();
        }
        draft.project_checker = alias.project_checker;
        draft.sql_logging = alias.sql_logging;
        draft.keystore = alias.keystore.clone();
        draft.public_user = alias.public_user.clone();
        draft.kept_password = alias.public_password.clone();
        draft.public_group = alias.public_group_id.to_string();
        draft
    }

    /// The alias these entries make; the public password is sealed separately by Save.
    fn alias(&self, connection: String, sealed: Sealed) -> Result<Alias, String> {
        let mut alias = Alias::standalone(self.name.trim(), Path::new(""));
        alias.driver = self.driver;
        alias.connection = connection;
        if self.driver != Driver::Standalone {
            alias.project_checker = self.project_checker;
            alias.sql_logging = self.sql_logging;
            alias.keystore = self.keystore.clone();
            alias.public_user = self.public_user.trim().to_owned();
            alias.public_password = sealed;
            alias.public_group_id = self.public_group.trim().parse().map_err(|_| "The public group ID is a whole number from 1.".to_owned())?;
        }
        alias.check()?;
        Ok(alias)
    }

    /// Next on Select Driver Type: the alias name is free and the connection string is in the standard form.
    fn check_driver_page(&self, book: &Book) -> Result<(), String> {
        dbc::check_alias_name(self.name.trim())?;
        let clash = book.aliases.iter().any(|other| {
            other.name.eq_ignore_ascii_case(self.name.trim())
                && !self.replacing.as_deref().is_some_and(|old| old.eq_ignore_ascii_case(&other.name))
        });
        if clash {
            return Err(format!("The Database Alias {} is already used. Choose another name.", self.name.trim()));
        }
        match self.driver {
            Driver::Standalone => Ok(()),
            Driver::SqlServer => dbc::parse_sql_server(&self.connection).map(|_| ()),
        }?;
        if self.driver != Driver::Standalone && !self.keystore.use_default && self.keystore.file.trim().is_empty() {
            return Err("Choose the keystore file, or use the default database keystore.".into());
        }
        Ok(())
    }
}

/// A finished background job: a Test's sentence, a Save's alias, or Test sign-in's sentence.
enum Job {
    Test(Result<String, String>),
    Saved(Result<(Alias, String), String>),
}

/// The Database Configuration window.
pub(crate) struct DatabaseConfiguration {
    book_path: PathBuf,
    book: Book,
    drivers: Vec<Driver>,
    page: Page,
    selected: Option<String>,
    draft: Draft,
    /// The last Test's answer for the current entries; any edit clears it, and Save needs a passed Test (the standard behaviour: Test, then
    /// Save when the connection is successful).
    test: Option<Result<String, String>>,
    /// The last Test sign-in's answer (the Integration API's instances); separate from Test, and Save does not need it.
    error: Option<String>,
    notice: Option<String>,
    confirm_delete: Option<String>,
    job: Option<mpsc::Receiver<Job>>,
    /// Opened at first run with no database: the first page is Start.
    pub(crate) first_run: bool,
    /// Start was pressed: the database being made is opened as soon as it is there.
    starting: bool,
    /// The database Start made, for the caller to open.
    pub(crate) started: Option<PathBuf>,
}

pub(crate) fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default()
}

impl DatabaseConfiguration {
    pub(crate) fn open(book_path: PathBuf) -> Self {
        let (book, error) = match Book::load(&book_path) {
            Ok(book) => (book, None),
            Err(e) => (Book::default(), Some(e)),
        };
        let drivers = book.offered_drivers(&exe_dir());
        let draft = Draft::add(&book, &drivers);
        Self {
            book_path,
            first_run: book.aliases.is_empty(),
            book,
            drivers,
            page: Page::Aliases,
            selected: None,
            draft,
            test: None,
            error,
            notice: None,
            confirm_delete: None,
            job: None,
            starting: false,
            started: None,
        }
    }

    pub(crate) fn book(&self) -> &Book {
        &self.book
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn receive(&mut self) {
        let Some(job) = &self.job else { return };
        let Ok(done) = job.try_recv() else { return };
        self.job = None;
        match done {
            Job::Test(result) => self.test = Some(result),
            Job::Saved(Ok((alias, sentence))) => {
                let replacing = self.draft.replacing.clone();
                match self.book.upsert(alias.clone(), replacing.as_deref()).and_then(|()| self.book.save(&self.book_path)) {
                    Ok(()) => {
                        if std::mem::take(&mut self.starting) { self.started = Some(PathBuf::from(&alias.connection)); }
                        self.selected = Some(alias.name.clone());
                        self.notice = Some(sentence);
                        self.page = Page::Aliases;
                        self.draft = Draft::add(&self.book, &self.drivers);
                        self.test = None;
                    }
                    Err(e) => { self.starting = false; self.error = Some(e); }
                }
            }
            Job::Saved(Err(e)) => { self.starting = false; self.error = Some(e); }
        }
    }

    fn spawn(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Job + Send + 'static) {
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        let started = std::thread::Builder::new().name("database-configuration".into()).spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        });
        match started {
            Ok(_) => self.job = Some(receive),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Draw the window. True when Close was clicked on the alias list.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.receive();
        if self.started.is_some() {
            return true;
        }
        let title = match self.page {
            Page::Aliases if self.at_start() => "Welcome to SAM Scheduler",
            Page::Aliases => "Database Configuration",
            Page::DriverType => "Database Configuration: Select Driver Type",
            Page::NewLogin | Page::NewFile => "Database Configuration: New Standalone Database",
            Page::ExistingFile => "Database Configuration: Existing Standalone Database",
            Page::PublicLogin => "Database Configuration: Public Login",
        };
        title_row(ui, title);
        ui.add_space(crate::layout::SP_XS);
        let mut closed = false;
        ui.add_enabled_ui(!self.busy(), |ui| match self.page {
            Page::Aliases if self.at_start() => closed = self.start_page(ui),
            Page::Aliases => closed = self.aliases_page(ui),
            Page::DriverType => self.driver_page(ui),
            Page::NewLogin => self.new_login_page(ui),
            Page::NewFile => self.new_file_page(ui),
            Page::ExistingFile => self.existing_file_page(ui),
            Page::PublicLogin => self.public_login_page(ui),
        });
        if self.busy() {
            crate::kit::row(ui, |ui| {
                ui.spinner();
                ui.label(tr("Working..."));
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        closed
    }

    #[cfg(all(test, feature = "headless-qa"))]
    pub(crate) fn first_file_for_test(&mut self, file: &Path) {
        self.draft.new.file = file.display().to_string();
    }

    /// Nothing is set up on this computer yet.
    fn at_start(&self) -> bool {
        self.first_run && self.book.aliases.is_empty()
    }

    /// The first start: one button. The whole set-up (a login name and password, another folder, a database that is
    /// already there) stays one press away (24 Dec: a new user met eight steps and a password before the first window).
    fn start_page(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label(RichText::new(tr("SAM keeps your projects in one file on this computer. No account and no password.")).font(crate::theme::semibold(crate::theme::BODY)));
        ui.add_space(crate::layout::SP_SM);
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("File"));
            crate::file_picker::path_box(ui, &mut self.draft.new.file, crate::file_picker::Kind::Save, "Your projects file", 430.).labelled_by(label.id);
        });
        ui.checkbox(&mut self.draft.new.load_sample, tr("Add two sample projects"))
.on_hover_text(tr("An office fit-out and a warehouse shelving upgrade, to look around in. You can delete them."));
        ui.add_space(crate::layout::SP_MD);
        // SAM was started with a double click on a project file.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(file) = crate::schd_ui::request::waiting() {
            ui.label(trs(format!("{} opens right after this step.", file)));
            ui.add_space(crate::layout::SP_SM);
        }
        if ui.add_sized([crate::kit::within(ui, 160.), 34.], crate::theme::main_button("Start SAM", true)).clicked() {
            let (file, samples) = (self.draft.new.file.trim().to_owned(), self.draft.new.load_sample);
            self.error = None;
            self.starting = true;
            self.spawn(ui.ctx(), move || Job::Saved(actions::save_first_database(&file, samples)));
        }
        ui.add_space(crate::layout::SP_LG);
        ui.colored_label(SECONDARY, tr("Want a password, or do you have a database already?"));
        if ui.add(crate::kit::cmd("Set Up a Database...")).clicked() {
            self.error = None;
            self.first_run = false;
        }
        footer(ui, &[("Close", true, false)]).first().copied().unwrap_or(false)
    }

    fn aliases_page(&mut self, ui: &mut egui::Ui) -> bool {
        if self.book.aliases.is_empty() {
            ui.label(RichText::new(tr("No database is set up yet. SAM Scheduler needs one before it can open.")).font(crate::theme::semibold(crate::theme::BODY)));
            ui.colored_label(SECONDARY, tr("Click Add to create a new standalone database or to connect to an existing database."));
        } else {
            ui.colored_label(SECONDARY, tr("Each alias names a database SAM Scheduler can open. Add one, or select one to modify it."));
        }
        ui.add_space(crate::layout::SP_SM);
        egui::Frame::new().stroke(egui::Stroke::new(1., BORDER)).inner_margin(4.).show(ui, |ui| {
            crate::layout::table_grid("database-aliases").num_columns(3).striped(true).min_col_width(120.).show(ui, |ui| {
                for header in ["Alias", "Driver type", "Database"] {
                    ui.label(RichText::new(told(header)).font(crate::theme::semibold(crate::theme::BODY)));
                }
                ui.end_row();
                for alias in &self.book.aliases {
                    let selected = self.selected.as_deref().is_some_and(|name| name.eq_ignore_ascii_case(&alias.name));
                    if crate::file_grid::cell(ui, selected, &alias.name).clicked() {
                        self.selected = Some(alias.name.clone());
                        self.confirm_delete = None;
                    }
                    ui.label(told(alias.driver.label()));
                    ui.label(&alias.connection);
                    ui.end_row();
                }
            });
        });
        ui.add_space(crate::layout::SP_SM);
        let selected = self.selected.clone().filter(|name| self.book.get(name).is_some());
        crate::kit::row(ui, |ui| {
            let add = if self.book.aliases.is_empty() { primary(ui, "Add...", true) } else { ui.add(crate::kit::cmd("Add...")).clicked() };
            if add {
                self.draft = Draft::add(&self.book, &self.drivers);
                self.test = None;
                self.error = None;
                self.notice = None;
                self.page = Page::DriverType;
            }
            if ui.add_enabled(selected.is_some(), crate::kit::cmd("Modify...")).clicked()
                && let Some(alias) = selected.as_deref().and_then(|name| self.book.get(name))
            {
                self.draft = Draft::modify(alias);
                self.test = None;
                self.error = None;
                self.notice = None;
                self.page = Page::DriverType;
            }
            if ui.add_enabled(selected.is_some(), crate::kit::cmd("Delete")).clicked() {
                self.confirm_delete = selected.clone();
            }
        });
        if let Some(name) = self.confirm_delete.clone() {
            crate::kit::row(ui, |ui| {
                ui.label(trs(format!("Delete the alias {name}? The database itself is not deleted.")));
                if ui.add(crate::kit::cmd("Delete alias")).clicked() {
                    self.book.remove(&name);
                    match self.book.save(&self.book_path) {
                        Ok(()) => self.notice = Some(format!("The alias {name} was deleted.")),
                        Err(e) => self.error = Some(e),
                    }
                    self.selected = None;
                    self.confirm_delete = None;
                }
                if ui.add(crate::kit::cmd("Keep")).clicked() {
                    self.confirm_delete = None;
                }
            });
        }
        if let Some(notice) = &self.notice {
            crate::theme::chip(ui, notice, crate::theme::Chip::Green);
        }
        footer(ui, &[("Close", true, false)]).first().copied().unwrap_or(false)
    }

    fn driver_page(&mut self, ui: &mut egui::Ui) {
        let before = (self.draft.name.clone(), self.draft.driver, self.draft.standalone, self.draft.connection.clone());
        crate::layout::form_grid("driver-type").num_columns(2).show(ui, |ui| {
            labelled_text(ui, "Database Alias", &mut self.draft.name, "", false, 300.);
            ui.end_row();
            let label = ui.label(tr("Driver Type"));
            egui::ComboBox::from_id_salt("driver-type-list")
.selected_text(told(self.draft.driver.label()))
.width(crate::kit::within(ui, 300.))
.show_ui(ui, |ui| {
                    // Only the installed drivers (the installer's Drivers branch); Modify keeps the alias's own type.
                    for driver in &self.drivers {
                        ui.selectable_value(&mut self.draft.driver, *driver, told(driver.label()));
                    }
                })
.response
.labelled_by(label.id);
            ui.end_row();
        });
        ui.add_space(crate::layout::SP_SM);
        match self.draft.driver {
            Driver::Standalone => {
                ui.add_enabled_ui(self.draft.replacing.is_none(), |ui| {
                    ui.radio_value(&mut self.draft.standalone, Standalone::New, tr("Add a new standalone database and connection"));
                });
                ui.radio_value(&mut self.draft.standalone, Standalone::Existing, tr("Add a connection to an existing standalone database"));
            }
            Driver::SqlServer => {
                crate::layout::form_grid("sql-server-connection").num_columns(2).show(ui, |ui| {
                    labelled_text(ui, "Connection String", &mut self.draft.connection, "server,port/database", false, 300.);
                    ui.end_row();
                });
                ui.colored_label(SECONDARY, tr("server,port/database, or server\\instance/database for a named instance."));
                ui.checkbox(&mut self.draft.project_checker, tr("Enable Project Checker"))
.on_hover_text(tr("Lets Admin Superusers and Project Superusers run Tools > Project Checker."));
                ui.checkbox(&mut self.draft.sql_logging, tr("Enable SQL Logging"))
.on_hover_text(tr("Logs the SQL that SAM sends to this database, for testing and analysis."));
                keystore(ui, &mut self.draft.keystore);
            }
        }
        if before != (self.draft.name.clone(), self.draft.driver, self.draft.standalone, self.draft.connection.clone()) {
            self.error = None;
        }
        let pressed = page_footer(ui, &[("Back", false, false), ("Next", true, true), ("Cancel", true, false)]);
        if pressed[1] {
            match self.draft.check_driver_page(&self.book) {
                Ok(()) => {
                    self.error = None;
                    self.test = None;
                    self.page = match (self.draft.driver, self.draft.standalone) {
                        (Driver::Standalone, Standalone::New) => Page::NewLogin,
                        (Driver::Standalone, Standalone::Existing) => Page::ExistingFile,
                        _ => Page::PublicLogin,
                    };
                }
                Err(e) => self.error = Some(e),
            }
        }
        if pressed[2] {
            self.cancel();
        }
    }

    fn new_login_page(&mut self, ui: &mut egui::Ui) {
        let new = &mut self.draft.new;
        crate::layout::form_grid("new-login").num_columns(2).show(ui, |ui| {
            labelled_text(ui, "Login Name", &mut new.login_name, "", false, 300.);
            ui.end_row();
            labelled_text(ui, "Personal Name", &mut new.personal_name, "", false, 300.);
            ui.end_row();
            labelled_text(ui, "Enter new password", &mut new.password, "", true, 300.);
            ui.end_row();
            labelled_text(ui, "Confirm new password", &mut new.confirm, "", true, 300.);
            ui.end_row();
        });
        ui.add_space(crate::layout::SP_SM);
        ui.label(RichText::new(tr("Base Currency")).font(crate::theme::semibold(crate::theme::BODY)).color(BLUE_DEEP));
        ui.indent("base-currency", |ui| {
            crate::layout::form_grid("base-currency-grid").num_columns(2).show(ui, |ui| {
                labelled_text(ui, "Abbreviation", &mut new.currency_abbreviation, "USD", false, 120.);
                ui.end_row();
                labelled_text(ui, "Name", &mut new.currency_name, "US Dollar", false, 300.);
                ui.end_row();
                labelled_text(ui, "Symbol", &mut new.currency_symbol, "$", false, 120.);
                ui.end_row();
            });
        });
        let pressed = page_footer(ui, &[("Back", true, false), ("Next", true, true), ("Cancel", true, false)]);
        if pressed[0] {
            self.error = None;
            self.page = Page::DriverType;
        }
        if pressed[1] {
            match self.draft.new.check_login() {
                Ok(()) => {
                    self.error = None;
                    self.page = Page::NewFile;
                }
                Err(e) => self.error = Some(e),
            }
        }
        if pressed[2] {
            self.cancel();
        }
    }

    fn new_file_page(&mut self, ui: &mut egui::Ui) {
        let before = (self.draft.new.file.clone(), self.draft.new.load_sample);
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("File Name"));
            crate::file_picker::path_box(ui, &mut self.draft.new.file, crate::file_picker::Kind::Save, "New standalone database", 330.)
.labelled_by(label.id);
        });
        ui.checkbox(&mut self.draft.new.load_sample, tr("Load sample data"))
.on_hover_text(tr("Adds SAM's two sample projects (an office fit-out and a warehouse shelving upgrade)."));
        if before != (self.draft.new.file.clone(), self.draft.new.load_sample) {
            self.test = None;
        }
        self.test_result(ui);
        let passed = matches!(self.test, Some(Ok(_)));
        let pressed = page_footer(ui, &[("Back", true, false), ("Test", true, false), ("Save", passed, true), ("Cancel", true, false)]);
        if pressed[0] {
            self.page = Page::NewLogin;
            self.test = None;
        }
        if pressed[1] {
            self.error = None;
            self.test = Some(self.draft.new.test());
        }
        if pressed[2] {
            let new = self.draft.new.clone();
            let name = self.draft.name.trim().to_owned();
            self.error = None;
            self.spawn(ui.ctx(), move || Job::Saved(actions::save_new_standalone(&name, &new)));
        }
        if pressed[3] {
            self.cancel();
        }
    }

    fn existing_file_page(&mut self, ui: &mut egui::Ui) {
        let before = self.draft.existing_file.clone();
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("File Name"));
            crate::file_picker::path_box(ui, &mut self.draft.existing_file, crate::file_picker::Kind::Open, "Existing standalone database", 330.)
.labelled_by(label.id);
        });
        if before != self.draft.existing_file {
            self.test = None;
        }
        self.test_result(ui);
        let passed = matches!(self.test, Some(Ok(_)));
        let pressed = page_footer(ui, &[("Back", true, false), ("Test", true, false), ("Save", passed, true), ("Cancel", true, false)]);
        if pressed[0] {
            self.page = Page::DriverType;
            self.test = None;
        }
        if pressed[1] {
            self.error = None;
            self.test = Some(dbc::test_existing_standalone(Path::new(self.draft.existing_file.trim())));
        }
        if pressed[2] {
            let file = PathBuf::from(self.draft.existing_file.trim());
            let result = self.draft.alias(file.display().to_string(), Sealed::default())
.map(|alias| (alias, format!("Saved the alias {} for {}.", self.draft.name.trim(), file.display())));
            self.job = None;
            let (send, receive) = mpsc::channel();
            let _ = send.send(Job::Saved(result));
            self.job = Some(receive);
        }
        if pressed[3] {
            self.cancel();
        }
    }

    fn public_login_page(&mut self, ui: &mut egui::Ui) {
        let before = (self.draft.public_user.clone(), self.draft.public_password.clone(), self.draft.public_group.clone());
        ui.label(RichText::new(tr("Enter public login information")).font(crate::theme::semibold(crate::theme::BODY)).color(BLUE_DEEP));
        let kept = !self.draft.kept_password.is_empty();
        crate::layout::form_grid("public-login").num_columns(2).show(ui, |ui| {
            labelled_text(ui, "Public User Name", &mut self.draft.public_user, "", false, 260.);
            ui.end_row();
            labelled_text(ui, "Public Password", &mut self.draft.public_password, if kept { "kept; type to change" } else { "" }, true, 260.);
            ui.end_row();
            labelled_text(ui, "Public Group ID", &mut self.draft.public_group, "1", false, 80.);
            ui.end_row();
        });
        ui.colored_label(SECONDARY, tr("The password is kept sealed for your Windows account; it is never written as plain text."));
        if before != (self.draft.public_user.clone(), self.draft.public_password.clone(), self.draft.public_group.clone()) {
            self.test = None;
        }
        self.test_result(ui);
        let passed = matches!(self.test, Some(Ok(_)));
        let pressed = page_footer(ui, &[("Back", true, false), ("Test", true, false), ("Save", passed, true), ("Cancel", true, false)]);
        if pressed[0] {
            self.page = Page::DriverType;
            self.test = None;
        }
        if pressed[1] {
            self.error = None;
            let alias = self.draft.alias(self.draft.connection.trim().to_owned(), self.draft.kept_password.clone());
            let password = self.draft.public_password.clone();
            match alias {
                Ok(alias) => self.spawn(ui.ctx(), move || Job::Test(actions::test_alias(&alias, &password))),
                Err(e) => self.test = Some(Err(e)),
            }
        }
        if pressed[2] {
            let password = self.draft.public_password.clone();
            let kept = self.draft.kept_password.clone();
            let draft_alias = self.draft.alias(self.draft.connection.trim().to_owned(), Sealed::default());
            let name = self.draft.name.trim().to_owned();
            self.spawn(ui.ctx(), move || {
                Job::Saved(draft_alias.and_then(|mut alias| {
                    alias.public_password = if password.is_empty() { kept } else { Sealed::seal(&password)? };
                    Ok((alias, format!("Saved the alias {name}.")))
                }))
            });
        }
        if pressed[3] {
            self.cancel();
        }
    }


    fn test_result(&self, ui: &mut egui::Ui) {
        match &self.test {
            Some(Ok(sentence)) => {
                ui.add_space(crate::layout::SP_XS);
                crate::theme::chip(ui, sentence, crate::theme::Chip::Green);
            }
            Some(Err(e)) => {
                ui.add_space(crate::layout::SP_XS);
                ui.colored_label(crate::theme::CRITICAL, trs(format!("Test failed: {e}")));
            }
            None => {
                ui.add_space(crate::layout::SP_XS);
                ui.colored_label(SECONDARY, tr("Click Test. Save is available once the test passes."));
            }
        }
    }

    fn cancel(&mut self) {
        self.page = Page::Aliases;
        self.test = None;
        self.error = None;
        self.draft = Draft::add(&self.book, &self.drivers);
    }
}

fn title_row(ui: &mut egui::Ui, title: &str) {
    crate::kit::row(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(22., 22.), egui::Sense::hover());
        crate::icons::paint(ui.painter(), rect, crate::icons::IconId::AppMark, true);
        ui.label(RichText::new(told(title)).font(crate::theme::semibold(crate::theme::HEADING)).color(BLUE_DEEP));
    });
    crate::kit::rule(ui);
}

fn labelled_text(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str, password: bool, width: f32) {
    let label = ui.label(told(label));
    ui.add(egui::TextEdit::singleline(value).password(password).hint_text(told(hint)).desired_width(crate::kit::within(ui, width))).labelled_by(label.id);
}

fn keystore(ui: &mut egui::Ui, keystore: &mut Keystore) {
    ui.add_space(crate::layout::SP_XS);
    ui.label(RichText::new(tr("Keystore")).font(crate::theme::semibold(crate::theme::BODY)).color(BLUE_DEEP));
    ui.indent("keystore", |ui| {
        ui.checkbox(&mut keystore.use_default, tr("Use default database keystore"));
        ui.add_enabled_ui(!keystore.use_default, |ui| {
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("Keystore file"));
                crate::file_picker::path_box(ui, &mut keystore.file, crate::file_picker::Kind::Open, "Keystore file", 250.).labelled_by(label.id);
            });
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("Key Name"));
                ui.add(egui::TextEdit::singleline(&mut keystore.key_name).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(label.id);
            });
        });
    });
}

fn primary(ui: &mut egui::Ui, caption: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, crate::theme::main_button(caption, enabled))
.clicked()
}

/// The bottom row of a page of the set-up: at the window's foot, so the buttons stay where they are from page to page.
fn page_footer(ui: &mut egui::Ui, buttons: &[(&str, bool, bool)]) -> Vec<bool> {
    // Its own line and buttons, and a line for "Working..." or an error under them.
    let foot = crate::layout::SP_MD + crate::dialogs::COLUMN_BUTTON.y + ui.spacing().interact_size.y + 6. * ui.spacing().item_spacing.y;
    ui.add_space((ui.clip_rect().bottom() - foot - ui.cursor().top()).max(0.));
    footer(ui, buttons)
}

/// A row of buttons under a line: (caption, enabled, primary) from left to right, right-aligned. Returns which were clicked.
fn footer(ui: &mut egui::Ui, buttons: &[(&str, bool, bool)]) -> Vec<bool> {
    ui.add_space(crate::layout::SP_MD);
    crate::kit::rule(ui);
    let mut clicked = vec![false; buttons.len()];
    // Every button the size of every other window's: the dialog column's width, wider for a longer label (r13-uiwalk2).
    let width = buttons.iter().map(|(caption, ..)| crate::dialogs::column_text_width(ui, caption)).fold(crate::dialogs::COLUMN_BUTTON.x, f32::max);
    let size = egui::vec2(width, crate::dialogs::COLUMN_BUTTON.y);
    // The row is as high as its buttons: taking the whole room below, it drew them in the middle of the empty part.
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), size.y), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        for (i, (caption, enabled, is_primary)) in buttons.iter().enumerate().rev() {
            clicked[i] = if *is_primary {
                ui.add_enabled(*enabled, crate::theme::main_button(caption, *enabled).min_size(size)).clicked()
            } else {
                ui.add_enabled(*enabled, crate::kit::cmd(*caption).min_size(size)).clicked()
            };
        }
    });
    clicked
}

/// What the sign-in window opens.
#[derive(Clone, Debug)]
pub(crate) enum Start {
    /// A SAM standalone database in the main window.
    Workspace(PathBuf),
    /// A database whose user the integration API accepted: Open Database on it, beside
    /// SAM's own standalone database, showing who signed in.
    Compat { workspace: PathBuf, source: crate::compat_database_ui::Source, user: String },
}

/// A sign-in being checked by the integration API on a background thread.
type Checking = mpsc::Receiver<Result<Start, String>>;

/// The sign-in window (the standard behaviour: Login Name, Password, Database and Connect), with Database Configuration behind its button.
pub(crate) struct SignInWindow {
    book_path: PathBuf,
    book: Book,
    login: String,
    password: String,
    alias: String,
    error: Option<String>,
    configuration: Option<DatabaseConfiguration>,
    /// The running sign-in check and the alias it is for.
    checking: Option<(String, Checking)>,
}

impl SignInWindow {
    pub(crate) fn open(book_path: PathBuf) -> Self {
        let mut book = Book::load(&book_path).unwrap_or_default();
        // SAM 0.1 opened %LOCALAPPDATA%\Sam Scheduler\workspaces\sam-scheduler.db from the Start menu: keep opening it,
        // as alias PMDB, as configures PMDB for a migrated standalone database.
        let mut error = None;
        // A test must not find the one of the computer it runs on.
        if let Some(legacy) = if cfg!(test) { None } else { dbc::legacy_workspace() }
            && book.adopt_legacy(&legacy)
            && let Err(e) = book.save(&book_path)
        {
            error = Some(e);
        }
        let alias = book.preferred().map(|alias| alias.name.clone()).unwrap_or_default();
        let configuration = book.aliases.is_empty().then(|| {
            let mut configuration = DatabaseConfiguration::open(book_path.clone());
            configuration.first_run = true;
            configuration
        });
        Self { book_path, book, login: String::new(), password: String::new(), alias, error, configuration, checking: None }
    }

    #[cfg(all(test, feature = "headless-qa"))]
    pub(crate) fn configuration_for_test(&mut self) -> Option<&mut DatabaseConfiguration> {
        self.configuration.as_mut()
    }

    /// One database on this computer, and it has no login: there is nothing to choose or type, so SAM opens it.
    pub(crate) fn nothing_to_ask(&mut self) -> Option<Start> {
        let [alias] = self.book.aliases.as_slice() else { return None };
        if alias.driver != Driver::Standalone || self.error.is_some() {
            return None;
        }
        let alias = alias.clone();
        let path = PathBuf::from(&alias.connection);
        let workspace = sam_storage::Workspace::open_read_only(&path).ok()?;
        let open = matches!(workspace.verify_standalone_login("", ""), Ok(SignIn::NoLogin));
        drop(workspace);
        open.then(|| self.signed_in(&alias.name, Start::Workspace(path)))
    }

    /// Draw the window. Some(Ok(start)) after Connect succeeds; Some(Err) when the person cancels.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> Option<Result<Start, ()>> {
        if let Some((alias, checking)) = &self.checking
            && let Ok(result) = checking.try_recv()
        {
            let alias = alias.clone();
            self.checking = None;
            match result {
                Ok(start) => return Some(Ok(self.signed_in(&alias, start))),
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(configuration) = &mut self.configuration {
            if configuration.show(ui) {
                self.book = configuration.book().clone();
                let started = configuration.started.take();
                self.configuration = None;
                if let Some(path) = started {
                    return Some(Ok(self.signed_in(dbc::DEFAULT_ALIAS, Start::Workspace(path))));
                }
                if self.book.aliases.is_empty() {
                    // Closed with no database: nothing can open (needs one before first use).
                    return Some(Err(()));
                }
                if self.book.get(&self.alias).is_none() {
                    self.alias = self.book.preferred().map(|alias| alias.name.clone()).unwrap_or_default();
                }
            }
            return None;
        }
        title_row(ui, "Sign in");
        let alias = self.book.get(&self.alias).cloned();
        let hide_configuration = self.book.hide_configuration;
        let checking = self.checking.is_some();
        ui.add_enabled_ui(!checking, |ui| crate::layout::form_grid("sign-in").num_columns(2).show(ui, |ui| {
            let label = ui.label(tr("Login Name"));
            ui.add(egui::TextEdit::singleline(&mut self.login).cell_width(crate::kit::within(ui, 250.))).labelled_by(label.id);
            ui.end_row();
            let label = ui.label(tr("Password"));
            ui.add(egui::TextEdit::singleline(&mut self.password).password(true).cell_width(crate::kit::within(ui, 250.))).labelled_by(label.id);
            ui.end_row();
            let label = ui.label(tr("Database"));
            egui::ComboBox::from_id_salt("sign-in-database")
.selected_text(word(self.alias.as_str()))
.width(crate::kit::within(ui, 250.))
.show_ui(ui, |ui| {
                    for alias in &self.book.aliases {
                        ui.selectable_value(&mut self.alias, alias.name.clone(), &alias.name);
                    }
                })
.response
.labelled_by(label.id);
            ui.end_row();
            // /hidedbconfig=Yes hides the way into Database Configuration (the standard launcher does the same).
            if !hide_configuration {
                ui.label("");
                if ui.add(crate::kit::cmd("Database Configuration...")).clicked() {
                    self.configuration = Some(DatabaseConfiguration::open(self.book_path.clone()));
                }
                ui.end_row();
            }
        }));
        if checking {
            crate::kit::row(ui, |ui| {
                ui.spinner();
                ui.label(tr("the enterprise Integration API is checking the Login Name and password..."));
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        let pressed = footer(ui, &[("Connect", alias.is_some() && !checking, true), ("Cancel", !checking, false)]);
        if pressed[1] {
            return Some(Err(()));
        }
        if pressed[0]
            && let Some(alias) = alias
        {
            self.error = None;
            if alias.driver == Driver::Standalone {
                match self.connect_standalone(&alias) {
                    Ok(start) => return Some(Ok(self.signed_in(&alias.name, start))),
                    Err(e) => self.error = Some(e),
                }
            } else {
                self.check_compat(ui.ctx(), alias);
            }
        }
        None
    }

    /// Connect went through: forget the password, remember the alias for next time.
    fn signed_in(&mut self, alias: &str, start: Start) -> Start {
        self.password.clear();
        self.book.last = Some(alias.to_owned());
        let _ = self.book.save(&self.book_path);
        start
    }

    fn connect_standalone(&self, alias: &Alias) -> Result<Start, String> {
        let path = PathBuf::from(&alias.connection);
        match dbc::inspect_standalone(&path)? {
            StandaloneKind::Sam { .. } => {
                let workspace = sam_storage::Workspace::open_read_only(&path)?;
                match workspace.verify_standalone_login(&self.login, &self.password)? {
                    SignIn::Accepted | SignIn::NoLogin => Ok(Start::Workspace(path)),
                    SignIn::Refused => Err("The Login Name or password is incorrect.".into()),
                }
            }
            StandaloneKind::Compat => Err(STANDALONE_REFUSED.into()),
        }
    }


    /// Enterprise databases are not signed in to in this build.
    fn check_compat(&mut self, _ctx: &egui::Context, _alias: Alias) {
        self.error = Some("Signing in to an enterprise database is not available in this build.".into());
    }

    /// SAM's own standalone database beside a database: the first standalone alias that is a SAM database, else
    /// SAM 0.1's default place.
    fn own_workspace(&self) -> PathBuf {
        self.book
.aliases
.iter()
.filter(|alias| alias.driver == Driver::Standalone)
.map(|alias| PathBuf::from(&alias.connection))
.find(|path| matches!(dbc::inspect_standalone(path), Ok(StandaloneKind::Sam { .. })))
.or_else(dbc::legacy_workspace)
.unwrap_or_else(|| PathBuf::from("sam-scheduler.db"))
    }
}

/// The database an alias names, read with the alias's public login (the database account itself
/// connects with), once the integration API has accepted the user.
const STANDALONE_REFUSED: &str = "Signing in to an enterprise standalone database is not available in this build.";

fn compat_source(alias: &Alias) -> Result<crate::compat_database_ui::Source, String> {
    use crate::compat_database_ui::Source;
    if !alias.keystore.use_default {
        return Err(actions::KEYSTORE_BLOCKED.into());
    }
    match alias.driver {
        Driver::SqlServer => {
            let target = dbc::parse_sql_server(&alias.connection)?;
            Ok(Source::SqlServer {
                server: target.server()?,
                database: target.database,
                username: alias.public_user.clone(),
                password: alias.public_password.unseal()?,
            })
        }
        Driver::Standalone => Err(STANDALONE_REFUSED.into()),
    }
}

/// The small window SAM shows before its main window: the sign-in, or Database Configuration alone.
enum Launcher {
    SignIn(SignInWindow),
    Configuration(DatabaseConfiguration),
}

struct LauncherApp {
    launcher: Launcher,
    result: std::rc::Rc<std::cell::RefCell<Option<Start>>>,
}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _drawing = sam_storage::run_log::drawing();
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let close = match &mut self.launcher {
                    Launcher::SignIn(window) => match window.show(ui) {
                        Some(Ok(start)) => {
                            *self.result.borrow_mut() = Some(start);
                            true
                        }
                        Some(Err(())) => true,
                        None => false,
                    },
                    Launcher::Configuration(configuration) => {
                        let close = configuration.show(ui);
                        if let Some(path) = configuration.started.take() {
                            *self.result.borrow_mut() = Some(Start::Workspace(path));
                        }
                        close
                    }
                };
                if close {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}

/// `sam-desktop --database-configuration` (the Start menu's Database Configuration and the installer's Next Steps).
/// `notice` is the outcome of a command line run without /runsilent=Yes, shown above the alias list.
pub(crate) fn run_configuration(notice: Option<String>) -> eframe::Result {
    let book = Book::default_path().ok_or_else(|| eframe::Error::AppCreation("No local application data folder.".into()))?;
    let result: std::rc::Rc<std::cell::RefCell<Option<Start>>> = Default::default();
    crate::renderer::launch_small("Database Configuration", [700., 600.], &mut |_| {
        let mut configuration = DatabaseConfiguration::open(book.clone());
        configuration.notice = notice.clone();
        Box::new(LauncherApp { launcher: Launcher::Configuration(configuration), result: std::rc::Rc::clone(&result) })
    })?;
    // Start on the first page (the installer's last page opens this window): straight on to the main window.
    let started = result.borrow_mut().take();
    match started {
        Some(Start::Workspace(path)) => crate::renderer::launch(&path),
        _ => Ok(()),
    }
}

/// `sam-desktop --database-configuration /name=value...`: The standard command line. The run is logged (passwords hidden) to
/// /logfile or %TEMP%\SAM.DatabaseConfiguration.log. With /runsilent=Yes nothing opens and the exit code is the answer
/// (0 done, 1 failed, 2 parameters not understood); otherwise Database Configuration opens showing the outcome.
pub(crate) fn run_command_line(args: &[String]) -> eframe::Result {
    let book = Book::default_path().ok_or_else(|| eframe::Error::AppCreation("No local application data folder.".into()))?;
    let (log, silent, outcome, code) = match actions::parse(args) {
        Ok(line) => {
            let outcome = actions::run(&line, &book, &exe_dir());
            let code = if outcome.ok { 0 } else { 1 };
            (line.log_file.clone().unwrap_or_else(actions::default_log), line.run_silent, outcome, code)
        }
        Err(e) => {
            let silent = args.iter().any(|arg| arg.eq_ignore_ascii_case("/runsilent=yes") || arg.eq_ignore_ascii_case("/runsilent=\"yes\""));
            (actions::default_log(), silent, actions::Outcome { ok: false, lines: vec![e] }, 2)
        }
    };
    let _ = actions::write_log(&log, args, &outcome);
    if silent {
        std::process::exit(code);
    }
    let summary = outcome.lines.join(" ");
    run_configuration(Some(if outcome.ok { summary } else { format!("The command line failed: {summary}") }))?;
    std::process::exit(code)
}

/// SAM started with no workspace named (the Start menu): sign in, or set up a database first, then open it.
pub(crate) fn run_sign_in() -> eframe::Result<Option<Start>> {
    let book = Book::default_path().ok_or_else(|| eframe::Error::AppCreation("No local application data folder.".into()))?;
    if let Some(start) = SignInWindow::open(book.clone()).nothing_to_ask() {
        return Ok(Some(start));
    }
    let result: std::rc::Rc<std::cell::RefCell<Option<Start>>> = Default::default();
    crate::renderer::launch_small("SAM Scheduler", [700., 600.], &mut |_| {
        Box::new(LauncherApp { launcher: Launcher::SignIn(SignInWindow::open(book.clone())), result: std::rc::Rc::clone(&result) })
    })?;
    let start = result.borrow_mut().take();
    Ok(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_alias_starts_with_reference_defaults() {
        let draft = Draft::add(&Book::default(), &Driver::ALL);
        assert_eq!(draft.name, dbc::DEFAULT_ALIAS);
        assert_eq!(draft.driver, Driver::Standalone);
        assert_eq!(draft.standalone, Standalone::New);
        assert_eq!(draft.public_group, "1");
        assert!(draft.keystore.use_default);
        assert!(draft.new.load_sample);
        assert!(draft.new.file.ends_with(dbc::DEFAULT_FILE_NAME) || draft.new.file.contains("SAMStandalone ("));
        let mut book = Book::default();
        book.aliases.push(Alias::standalone(dbc::DEFAULT_ALIAS, Path::new("x.db")));
        assert_eq!(Draft::add(&book, &Driver::ALL).name, "", "PMDB is taken, so the name starts blank");
        assert_eq!(Draft::add(&Book::default(), &[Driver::SqlServer]).driver, Driver::SqlServer, "only installed drivers are offered");
    }

    #[test]
    fn select_driver_type_checks_name_and_connection_before_next() {
        let mut book = Book::default();
        book.aliases.push(Alias::standalone("PMDB", Path::new("x.db")));
        let mut draft = Draft::add(&book, &Driver::ALL);
        draft.name = "pmdb".into();
        assert!(draft.check_driver_page(&book).unwrap_err().contains("already used"));
        draft.name = "COMPAT-SITE".into();
        draft.driver = Driver::SqlServer;
        draft.connection = "refserver".into();
        assert!(draft.check_driver_page(&book).is_err());
        draft.connection = "refserver,1433/PMDB".into();
        assert!(draft.check_driver_page(&book).is_ok());
        let modify = Draft::modify(&book.aliases[0]);
        assert!(modify.check_driver_page(&book).is_ok(), "Modify may keep its own name");
        assert_eq!(modify.standalone, Standalone::Existing);
    }

    #[test]
    fn a_kept_public_password_stays_sealed_through_modify() {
        let mut alias = Alias::standalone("COMPAT-SITE", Path::new(""));
        alias.driver = Driver::SqlServer;
        alias.connection = "refserver,1433/PMDB".into();
        alias.public_user = "pubuser".into();
        alias.public_group_id = 3;
        let draft = Draft::modify(&alias);
        assert_eq!(draft.public_group, "3");
        assert!(draft.public_password.is_empty(), "the password is never shown again");
        let rebuilt = draft.alias(draft.connection.clone(), Sealed::default()).unwrap();
        assert_eq!(rebuilt.public_user, "pubuser");
        assert_eq!(rebuilt.public_group_id, 3);
    }
}
