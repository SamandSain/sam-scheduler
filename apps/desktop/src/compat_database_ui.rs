use crate::lang::{told, tr, trs};
use eframe::egui;
use sam_commands::compat_database::{
    self, Authentication, Preview, Provider, SqlServer, Sqlite,
};
use sam_exchange::compat_database::Catalog;
use sam_storage::{
    Workspace, connection_settings::Settings,
    compat_sql_server::DEFAULT_READ_TIMEOUT_SECONDS,
};
use std::{fmt, path::Path, sync::mpsc};

mod bring;
pub(crate) use bring::BringDatabase;

enum ReadResult {
    Catalog(Catalog),
    Project(Box<Preview>),
    Admin(Box<sam_storage::compat_admin::TableSet>),
    /// D3/D4 change panel: the current row, and a reviewed Preview or Commit (gap audit item 12).
    AdminRow(Result<compat_database::WriteRow, String>),
    /// The database's test fingerprint.
    Fingerprint(String),
    /// A reviewed write plan file's Preview or Commit.
    PlanWrite { committed: bool, plan: Box<compat_database::Plan>, result: Result<compat_database::Evaluation, String> },
    AdminWrite { committed: bool, plan: compat_database::Plan, result: Result<compat_database::Evaluation, String> },
}

/// What one background job does: a read, or one step of a reviewed D3/D4 change.
enum Read {
    Catalog,
    Project(i64),
    Admin,
    AdminRow { table: String, key: compat_database::WriteRow },
    /// A Preview when `reviewed` is None; otherwise the Commit of the Preview with that digest.
    AdminWrite { plan: compat_database::Plan, reviewed: Option<String> },
    Fingerprint,
    PlanWrite { plan: Box<compat_database::Plan>, reviewed: Option<String> },
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SourceKind {
    #[default]
    Sqlite,
    SqlServer,
}

#[derive(Default)]
pub(crate) struct OpenCompatDatabase {
    path: String,
    sqlite_timeout: String,
    kind: SourceKind,
    sql: SqlServerDraft,
    project: Option<i64>,
    catalog: Option<Catalog>,
    preview: Option<Box<Preview>>,
    admin: Option<crate::compat_admin_ui::AdminDiagnostics>,
    pending: Option<mpsc::Receiver<Result<ReadResult, String>>>,
    error: Option<String>,
    /// The workspace's D2 core-write setting; off when no workspace says otherwise.
    core_writes: sam_domain::admin_preferences::CompatCoreWrites,
    fingerprint: Option<String>,
    plan_path: String,
    /// The plan file's reviewed Preview, kept for its Commit.
    plan_review: Option<(Box<compat_database::Plan>, compat_database::Evaluation)>,
    plan_message: Option<String>,
    /// The user the integration API signed in from SAM's sign-in window, shown at the top.
    compat_user: Option<String>,
}

/// A database named by a Database Configuration alias, opened after the integration API accepted the
/// user's sign-in. SAM reads it with the alias's public login, the database account the standard behaviour
/// Professional itself connects with; the password stays in memory only, as a typed one does.
#[derive(Clone)]
pub(crate) enum Source {
    SqlServer { server: String, database: String, username: String, password: String },
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::SqlServer { server, database, username, .. } => {
                f.debug_struct("SqlServer").field("server", server).field("database", database).field("username", username).finish_non_exhaustive()
            }
        }
    }
}

#[derive(Default)]
struct SqlServerDraft {
    server: String,
    database: String,
    sql_login: bool,
    username: String,
    password: String,
    timeout: String,
    /// Optional SHA-256 of the one server certificate to trust (blank: the system trust store decides).
    pin: String,
}

impl SqlServerDraft {
    fn connection(&self, settings: Settings) -> SqlServer<'_> {
        let authentication = if self.sql_login {
            Authentication::SqlLogin {
                username: &self.username,
                password: &self.password,
            }
        } else {
            Authentication::Windows
        };
        SqlServer {
            server: &self.server,
            database: &self.database,
            authentication,
            settings,
        }
    }

    /// `simple`: what hardly anybody needs is folded away.
    fn show(&mut self, ui: &mut egui::Ui, simple: bool) -> (bool, bool) {
        let mut changed = text(ui, "Server", &mut self.server, "Host[:TCP port]");
        changed |= text(ui, "Database", &mut self.database, "");
        crate::kit::row(ui, |ui| {
            if cfg!(windows) {
                changed |= ui
.radio_value(&mut self.sql_login, false, tr("Windows authentication"))
.changed();
            }
            changed |= ui
.radio_value(&mut self.sql_login, true, tr("SQL login"))
.changed();
        });
        if self.sql_login {
            changed |= text(ui, "Login", &mut self.username, "");
            let label = ui.label(tr("Password"));
            changed |= ui
.add(egui::TextEdit::singleline(&mut self.password).password(true))
.labelled_by(label.id)
.changed();
        } else {
            self.password.clear();
        }
        advanced(ui, simple, |ui| {
            changed |= text(
                ui,
                "Read timeout (seconds)",
                &mut self.timeout,
                &DEFAULT_READ_TIMEOUT_SECONDS.to_string(),
);
            changed |= text(ui, "Certificate fingerprint (optional)", &mut self.pin, "64 hex digits; blank uses the system's trusted certificates");
            if !self.pin.trim().is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, sam_storage::connection_settings::CERTIFICATE_PIN_WARNING);
            }
        });
        let ready = !self.server.trim().is_empty()
            && !self.database.trim().is_empty()
            && (!self.sql_login || (!self.username.trim().is_empty() && !self.password.is_empty()));
        (changed, ready)
    }
}



/// Fields that hardly anybody needs: folded away where `simple`.
fn advanced(ui: &mut egui::Ui, simple: bool, show: impl FnOnce(&mut egui::Ui)) {
    if simple { ui.collapsing(tr("Advanced"), show); } else { show(ui); }
}

fn text(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) -> bool {
    let label = ui.label(told(label));
    ui.add(egui::TextEdit::singleline(value).hint_text(told(hint)))
.labelled_by(label.id)
.changed()
}

impl fmt::Debug for OpenCompatDatabase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenCompatDatabase").finish_non_exhaustive()
    }
}

impl OpenCompatDatabase {
    /// The window filled in from a signed-in alias, with the user the API accepted; List Projects reads it.
    pub(crate) fn from_source(workspace: &Path, source: Source, compat_user: String) -> Self {
        let mut draft = Self::new(workspace);
        match source {
            Source::SqlServer { server, database, username, password } => {
                draft.kind = SourceKind::SqlServer;
                draft.sql.server = server;
                draft.sql.database = database;
                draft.sql.sql_login = true;
                draft.sql.username = username;
                draft.sql.password = password;
            }
        }
        draft.compat_user = Some(compat_user);
        draft
    }

    pub(crate) fn new(workspace: &Path) -> Self {
        let mut draft = Self::default();
        draft.sql.sql_login = !cfg!(windows);
        if workspace.is_file() {
            match Workspace::open_read_only(workspace).and_then(|db| db.connection_settings()) {
                Ok(settings) => {
                    draft.sql.timeout = settings
.read_timeout_seconds
.map_or_else(String::new, |seconds| seconds.to_string());
                    draft.sql.pin = settings.trusted_certificate.map_or_else(String::new, |pin| pin.hex());
                }
                Err(error) => draft.error = Some(error),
            }
            if let Ok(preferences) = Workspace::open_read_only(workspace).and_then(|db| db.admin_preferences()) {
                draft.core_writes = preferences.settings.compat_core_writes;
            }
        }
        draft
    }

    /// Which database, and how to reach it. Answers whether it changed, which forgets what was read, and whether it can be read.
    /// `kinds`: what it can be, each with its name.
    fn connection(&mut self, ui: &mut egui::Ui, kinds: &[(SourceKind, &'static str)], simple: bool) -> (bool, bool) {
        let previous_kind = self.kind;
        crate::kit::row(ui, |ui| {
            for (kind, name) in kinds { ui.radio_value(&mut self.kind, *kind, tr(name)); }
        });
        let (changed, ready) = match self.kind {
            SourceKind::SqlServer => self.sql.show(ui, simple),
            SourceKind::Sqlite => {
                let previous_path = self.path.clone();
                crate::dialogs::path_text(ui, &mut self.path, crate::file_picker::Kind::Open);
                let mut timeout_changed = false;
                advanced(ui, simple, |ui| {
                    timeout_changed = text(
                        ui,
                        "Read timeout for locks (seconds)",
                        &mut self.sqlite_timeout,
                        "5",
);
                });
                (
                    previous_path != self.path || timeout_changed,
                    !self.path.trim().is_empty(),
)
            }
        };
        let changed = previous_kind != self.kind || changed;
        if changed {
            self.catalog = None;
            self.preview = None;
            self.admin = None;
            self.project = None;
            self.error = None;
        }
        (changed, ready)
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.receive();
        crate::theme::heading(ui, "Open Enterprise database");
        if let Some(user) = &self.compat_user {
            ui.colored_label(crate::theme::SECONDARY, trs(format!("Signed in to the enterprise database as {user} (checked by the enterprise Integration API).")));
        }
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            let (_, ready) = self.connection(ui, &[(SourceKind::Sqlite, "Standalone SQLite"), (SourceKind::SqlServer, "SQL Server")], false);
            crate::kit::row(ui, |ui| {
                if ui
.add_enabled(ready, crate::kit::cmd("List Projects"))
.clicked()
                {
                    self.start(ui.ctx(), Read::Catalog);
                }
                if ui
.add_enabled(ready, crate::kit::cmd("Security and Settings Diagnostics"))
.on_hover_text(tr("Read enterprise users, security and settings, read only"))
.clicked()
                {
                    self.start(ui.ctx(), Read::Admin);
                }
                if ui
.add_enabled(ready, crate::kit::cmd("Test Fingerprint"))
.on_hover_text(tr("The fingerprint Admin Preferences > Options > Enterprise databases marks a test database by"))
.clicked()
                {
                    self.start(ui.ctx(), Read::Fingerprint);
                }
            });
            if let Some(fingerprint) = &self.fingerprint {
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Test fingerprint:"));
                    let mut shown = fingerprint.clone();
                    ui.add(egui::TextEdit::singleline(&mut shown).desired_width(crate::kit::within(ui, 460.)));
                });
            }
            // MVP: writing into a database is off (sam_storage::compat_write::writes_enabled); the section is not shown.
            if sam_storage::compat_write::writes_enabled() { ui.collapsing(tr("Reviewed Write Plan"), |ui| {
                ui.small(tr("A file of row changes. Activities, relationships, assignments, WBS, resources and roles are written only when Admin Preferences allows enterprise writes and marks this database as a test database."));
                ui.label(if self.core_writes.enabled { tr("Enterprise core writes: on (marked test databases only)") } else { tr("Enterprise core writes: off") });
                crate::dialogs::text_field(ui, "Plan File (.json)", &mut self.plan_path);
                crate::kit::row(ui, |ui| {
                    if ui.add_enabled(ready, crate::kit::cmd("Preview Plan")).clicked() {
                        match std::fs::read_to_string(self.plan_path.trim()).map_err(|e| format!("Could not read the write plan: {e}"))
.and_then(|text| serde_json::from_str::<compat_database::Plan>(&text).map_err(|e| format!("The write plan is not valid: {e}")))
                        {
                            Ok(plan) => {
                                self.plan_review = None;
                                self.start(ui.ctx(), Read::PlanWrite { plan: Box::new(plan), reviewed: None });
                            }
                            Err(error) => self.plan_message = Some(error),
                        }
                    }
                    let reviewed = self.plan_review.as_ref().map(|(plan, evaluation)| (plan.clone(), evaluation.sha256.clone()));
                    if ui.add_enabled(ready && reviewed.is_some(), crate::kit::cmd("Commit Reviewed Plan")).clicked()
                        && let Some((plan, sha256)) = reviewed
                    {
                        self.start(ui.ctx(), Read::PlanWrite { plan, reviewed: Some(sha256) });
                    }
                });
                if let Some((_, evaluation)) = &self.plan_review {
                    for row in &evaluation.rows {
                        ui.small(format!("{:?} {} {:?}", row.operation, row.table, row.key));
                    }
                }
                if let Some(message) = &self.plan_message {
                    ui.label(told(message));
                }
            }); }
            if let Some(catalog) = &self.catalog {
                if let Some(note) = catalog.read_note {
                    ui.label(told(note));
                }
                if let Some(release) = &catalog.release {
                    ui.label(release);
                }
                let previous = self.project;
                let selected = catalog
.projects
.iter()
.find(|p| Some(p.source_id) == self.project);
                egui::ComboBox::from_id_salt("compat-sqlite-project")
.selected_text(selected.map_or("Select a project", |p| p.code.as_str()))
.show_ui(ui, |ui| {
                        for project in &catalog.projects {
                            let name = project.name.as_deref().unwrap_or(&project.code);
                            ui.selectable_value(
                                &mut self.project,
                                Some(project.source_id),
                                format!("{} · {} ({})", project.code, name, project.source_id),
);
                        }
                    }).response.accessible_name(tr("Project"));
                if previous != self.project {
                    self.preview = None;
                }
                ui.collapsing(tr("EPS"), |ui| {
                    egui::ScrollArea::vertical()
.id_salt("compat-sqlite-eps")
.max_height(120.)
.show(ui, |ui| {
                            for node in &catalog.eps {
                                ui.label(format!(
                                    "{} · {} ({})",
                                    node.code, node.name, node.source_wbs_id
));
                            }
                        });
                });
                if let Some(project) = self.project
                    && ui
.add_enabled(ready, crate::kit::cmd("Open Read-only Preview"))
.clicked()
                {
                    self.start(ui.ctx(), Read::Project(project));
                }
            }
        });
        if self.pending.is_some() {
            ui.spinner();
        }
        if let Some(error) = &self.error {
            ui.label(told(error));
        }
        let mut admin_request = None;
        if let Some(admin) = &mut self.admin {
            crate::kit::rule(ui);
            crate::theme::heading(ui, "Enterprise Security and Settings");
            admin_request = admin.show(ui, self.catalog.as_ref());
        }
        // One job at a time: a request made while another runs is dropped, and the panel asks again.
        if let Some(request) = admin_request.filter(|_| self.pending.is_none()) {
            use crate::compat_admin_ui::AdminRequest;
            let job = match request {
                AdminRequest::ReadRow { table, key } => Read::AdminRow { table, key },
                AdminRequest::Preview(plan) => Read::AdminWrite { plan, reviewed: None },
                AdminRequest::Commit(plan, reviewed) => Read::AdminWrite { plan, reviewed: Some(reviewed) },
            };
            self.start(ui.ctx(), job);
        }
        if let Some(preview) = &self.preview {
            crate::kit::rule(ui);
            crate::theme::heading(ui, &preview.projection.document.name);
            egui::ScrollArea::vertical()
.id_salt("compat-sqlite-preview")
.max_height(330.)
.show(ui, |ui| {
                    if let Some(note) = preview.source.read_note {
                        ui.label(told(note));
                    }
                    let report = &preview.projection.report;
                    ui.label(trs(format!(
                        "{} activities · {} relationships · {} linked relationships",
                        report.activities,
                        report.relationships,
                        report.interproject_relationships.len()
)));
                    let resources = &preview.projection.resources;
                    ui.label(trs(format!(
                        "{} resources · {} assignments",
                        resources.resources.len(),
                        resources.assignments.len()
)));
                    for note in &report.notes {
                        ui.label(told(note));
                    }
                    ui.collapsing(tr("Unmapped database tables"), |ui| {
                        if preview.source.unmapped_tables.is_empty() {
                            ui.label(tr("None"));
                        }
                        for table in &preview.source.unmapped_tables {
                            ui.label(table);
                        }
                    });
                    ui.collapsing(tr("Database columns SAM does not read"), |ui| {
                        if preview.source.unread_columns.values().all(|c| c.is_empty()) {
                            ui.label(tr("None"));
                        }
                        for (table, columns) in &preview.source.unread_columns {
                            if !columns.is_empty() {
                                ui.label(format!("{table}: {}", columns.join(", ")));
                            }
                        }
                    });
                });
        }
        crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
    }

    fn start(&mut self, ctx: &egui::Context, read: Read) {
        self.error = None;
        match &read {
            Read::Catalog => {
                self.preview = None;
                self.catalog = None;
                self.project = None;
            }
            Read::Project(_) => self.preview = None,
            Read::Admin => self.admin = None,
            Read::AdminRow { .. } | Read::AdminWrite { .. } | Read::Fingerprint | Read::PlanWrite { .. } => {}
        }
        let (send, receive) = mpsc::channel();
        let core_writes = self.core_writes.clone();
        let ctx = ctx.clone();
        let begun = self.with_provider("compat-database-read", move |provider| {
            let result = match read {
                Read::Project(id) => compat_database::open(provider, id)
.map(|preview| ReadResult::Project(Box::new(preview))),
                Read::Catalog => compat_database::list(provider).map(ReadResult::Catalog),
                Read::Admin => compat_database::diagnostic_tables(provider)
.map(|tables| ReadResult::Admin(Box::new(tables))),
                Read::AdminRow { table, key } => Ok(ReadResult::AdminRow(compat_database::read_row(provider, &table, &key))),
                Read::AdminWrite { plan, reviewed } => {
                    let result = match &reviewed {
                        None => compat_database::write_preview_gated(provider, &plan, &core_writes),
                        Some(digest) => compat_database::write_commit_gated(provider, &plan, digest, &core_writes),
                    };
                    Ok(ReadResult::AdminWrite { committed: reviewed.is_some(), plan, result })
                }
                Read::Fingerprint => compat_database::database_fingerprint(provider).map(ReadResult::Fingerprint),
                Read::PlanWrite { plan, reviewed } => {
                    let result = match &reviewed {
                        None => compat_database::write_preview_gated(provider, &plan, &core_writes),
                        Some(digest) => compat_database::write_commit_gated(provider, &plan, digest, &core_writes),
                    };
                    Ok(ReadResult::PlanWrite { committed: reviewed.is_some(), plan, result })
                }
            };
            let _ = send.send(result);
            ctx.request_repaint();
        });
        match begun {
            Ok(()) => self.pending = Some(receive),
            Err(error) => self.error = Some(error),
        }
    }

    /// Does `work` with the database this window names, on a thread of its own.
    fn with_provider(&self, thread: &str, work: impl FnOnce(&dyn Provider) + Send + 'static) -> Result<(), String> {
        let timeout = match self.kind {
            SourceKind::SqlServer => &self.sql.timeout,
            SourceKind::Sqlite => &self.sqlite_timeout,
        };
        let pin = if self.kind == SourceKind::SqlServer { self.sql.pin.as_str() } else { "" };
        let settings = Settings::parse_read_timeout(timeout).and_then(|value| value.with_certificate_pin(pin))?;
        let path = self.path.clone();
        let sql = (self.kind == SourceKind::SqlServer).then(|| SqlServerDraft {
            server: self.sql.server.clone(),
            database: self.sql.database.clone(),
            sql_login: self.sql.sql_login,
            username: self.sql.username.clone(),
            password: self.sql.password.clone(),
            timeout: String::new(),
            pin: String::new(),
        });
        std::thread::Builder::new()
.name(thread.into())
.spawn(move || {
                let sqlite = Sqlite {
                    path: Path::new(&path),
                    settings,
                };
                let server = sql.as_ref().map(|draft| draft.connection(settings));
                let provider: &dyn Provider = match &server {
                    Some(server) => server,
                    None => &sqlite,
                };
                work(provider);
            })
.map(|_| ())
.map_err(|error| error.to_string())
    }

    fn receive(&mut self) {
        let Some(pending) = &self.pending else { return };
        match pending.try_recv() {
            Ok(Ok(ReadResult::Catalog(catalog))) => self.catalog = Some(catalog),
            Ok(Ok(ReadResult::Project(preview))) => self.preview = Some(preview),
            Ok(Ok(ReadResult::Admin(tables))) => {
                self.admin = Some(crate::compat_admin_ui::AdminDiagnostics::new(*tables));
            }
            Ok(Ok(ReadResult::AdminRow(result))) => {
                if let Some(admin) = &mut self.admin {
                    admin.receive_row(result);
                }
            }
            Ok(Ok(ReadResult::AdminWrite { committed, plan, result })) => {
                if let Some(admin) = &mut self.admin {
                    admin.receive_write(committed, plan, result);
                }
            }
            Ok(Ok(ReadResult::Fingerprint(fingerprint))) => self.fingerprint = Some(fingerprint),
            Ok(Ok(ReadResult::PlanWrite { committed, plan, result })) => match result {
                Ok(evaluation) if committed => {
                    self.plan_review = None;
                    self.plan_message = Some(format!("Wrote {} reviewed rows ({}).", evaluation.rows.len(), evaluation.sha256));
                }
                Ok(evaluation) => {
                    self.plan_message = Some(format!(
                        "Preview: {} rows would be written ({}). Nothing has been written yet.", evaluation.rows.len(), evaluation.sha256
));
                    self.plan_review = Some((plan, evaluation));
                }
                Err(error) => {
                    self.plan_review = None;
                    self.plan_message = Some(error);
                }
            },
            Ok(Err(error)) => self.error = Some(error),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Enterprise database read ended before returning a result".into())
            }
        }
        self.pending = None;
    }
}
