//! Admin > EPPM Connections: named EPPM aliases (database, REST or
//! SOAP) kept in SAM's settings folder (eppm-aliases.json) without secrets, and their diagnostics: the
//! database fingerprint and table classification, one user's access, a REST or SOAP sign-in test,
//! and the REST operation matrix and Web Services registry summaries, and (D7) the user's
//! dashboards, workspaces and views with reviewed share, rename and leave changes. Passwords and
//! tokens are typed for each action and never saved.

use crate::lang::{told, tr, trs, word};
use eframe::egui;
use sam_commands::eppm::{
    Filter, Literal, ProviderKind, ReadRequest, Remote,
    alias::{Alias, AliasBook, AuthMode, Hosting},
    pmdb::{self, Access, Inspection},
    rest::RestSession,
    rest_catalog,
    views::{self, DirectWrites, UserViews, ViewChange},
};
use sam_commands::compat_database::{Authentication, Evaluation, Plan, Provider, SqlServer, Sqlite};
use sam_lan_client::eppm::{DEFAULT_TIMEOUT, HttpsTransport};
use sam_storage::connection_settings::Settings;
use std::{fmt, path::PathBuf, sync::mpsc};

pub(crate) fn alias_book_path() -> Option<PathBuf> {
    sam_storage::platform::config_file("eppm-aliases.json")
}

/// Runs `f` with the database an alias names; `secret` is its password when it needs one.
pub(crate) fn with_database<T>(alias: &Alias, secret: &str, f: impl FnOnce(&dyn Provider) -> Result<T, String>) -> Result<T, String> {
    let settings = Settings::default();
    let database = alias.database.clone().unwrap_or_default();
    match alias.auth {
        AuthMode::SqliteFile => f(&Sqlite { path: std::path::Path::new(&alias.endpoint), settings }),
        AuthMode::Windows => f(&SqlServer { server: &alias.endpoint, database: &database, authentication: Authentication::Windows, settings }),
        AuthMode::SqlLogin => f(&SqlServer {
            server: &alias.endpoint,
            database: &database,
            authentication: Authentication::SqlLogin { username: &alias.user, password: secret },
            settings,
        }),
        _ => Err(format!("{} is not a database alias", alias.name)),
    }
}

/// Opens a REST or SOAP alias with the typed secret (password or OAuth token).
pub(crate) fn open_remote(alias: &Alias, secret: &str) -> Result<Box<dyn Remote>, String> {
    let transport = HttpsTransport::new(DEFAULT_TIMEOUT)?;
    Ok(match (alias.provider, alias.auth) {
        (ProviderKind::Rest, AuthMode::Session) => {
            Box::new(RestSession::login(transport, &alias.endpoint, alias.database.as_deref().unwrap_or_default(), &alias.user, secret)?)
        }
        (ProviderKind::Rest, AuthMode::OAuthToken) => Box::new(RestSession::with_token(transport, &alias.endpoint, &alias.user, secret)?),
        _ => return Err(format!("{} is not a REST or SOAP alias", alias.name)),
    })
}

fn needs_secret(alias: &Alias) -> Option<&'static str> {
    match alias.auth {
        AuthMode::SqliteFile | AuthMode::Windows => None,
        AuthMode::OAuthToken => Some("OAuth access token"),
        _ => Some("Password"),
    }
}

enum Outcome {
    Inspection(Box<Inspection>),
    Access(Box<Access>),
    SignedIn(String),
    Views(Box<UserViews>),
    ViewWrite { committed: bool, plan: Plan, result: Result<Evaluation, String> },
}

/// Now as `YYYY-MM-DD HH:MM:SS` in UTC, the write time stamped on a reviewed D7 change.
fn utc_now() -> String {
    let seconds = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

#[derive(Clone)]
struct Draft {
    name: String,
    provider: ProviderKind,
    endpoint: String,
    database: String,
    user: String,
    auth: AuthMode,
    hosting: Hosting,
    release: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            provider: ProviderKind::Rest,
            endpoint: String::new(),
            database: String::new(),
            user: String::new(),
            auth: AuthMode::Session,
            hosting: Hosting::OnPremises,
            release: "25.12".into(),
        }
    }
}

impl Draft {
    fn from(alias: &Alias) -> Self {
        Self {
            name: alias.name.clone(),
            provider: alias.provider,
            endpoint: alias.endpoint.clone(),
            database: alias.database.clone().unwrap_or_default(),
            user: alias.user.clone(),
            auth: alias.auth,
            hosting: alias.hosting,
            release: alias.release.clone().unwrap_or_default(),
        }
    }

    fn alias(&self) -> Alias {
        let optional = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_owned());
        Alias {
            name: self.name.trim().to_owned(),
            provider: self.provider,
            endpoint: self.endpoint.trim().to_owned(),
            database: optional(&self.database),
            user: self.user.trim().to_owned(),
            auth: self.auth,
            hosting: self.hosting,
            release: optional(&self.release),
        }
    }
}

fn modes(provider: ProviderKind) -> &'static [(AuthMode, &'static str)] {
    match provider {
        ProviderKind::Rest => &[(AuthMode::Session, "Session (database, user, password)"), (AuthMode::OAuthToken, "OAuth token")],
        ProviderKind::Database => &[
            (AuthMode::SqlLogin, "SQL Server login"),
            (AuthMode::Windows, "SQL Server, Windows authentication"),
            (AuthMode::SqliteFile, "SQLite file"),
        ],
    }
}

#[derive(Default)]
pub(crate) struct EppmConnections {
    path: Option<PathBuf>,
    book: AliasBook,
    selected: Option<String>,
    draft: Draft,
    secret: String,
    user_name: String,
    pending: Option<mpsc::Receiver<Result<Outcome, String>>>,
    outcome: Option<Outcome>,
    views: Option<Box<UserViews>>,
    /// The person confirmed the company agreed to direct EPPM database writes (D7).
    agreed: bool,
    new_name: String,
    share_user: String,
    reviewed: Option<(Plan, Evaluation)>,
    error: Option<String>,
    message: Option<String>,
}

impl fmt::Debug for EppmConnections {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EppmConnections").finish_non_exhaustive()
    }
}

impl EppmConnections {
    pub(crate) fn new() -> Self {
        let path = alias_book_path();
        let mut dialog = Self { path: path.clone(), ..Self::default() };
        match path.as_deref().map(AliasBook::load) {
            Some(Ok(book)) => dialog.book = book,
            Some(Err(error)) => dialog.error = Some(error),
            None => dialog.error = Some("SAM's settings folder could not be found, so aliases cannot be saved on this computer.".into()),
        }
        dialog
    }

    fn save(&mut self) {
        let alias = self.draft.alias();
        let mut book = self.book.clone();
        let result = book.put(alias.clone()).and_then(|()| {
            let path = self.path.clone().ok_or("SAM's settings folder could not be found")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
            }
            book.save(&path)
        });
        match result {
            Ok(()) => {
                self.book = book;
                self.selected = Some(alias.name.clone());
                self.message = Some(format!("Saved {}.", alias.name));
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn remove(&mut self, name: &str) {
        let mut book = self.book.clone();
        if !book.remove(name) {
            return;
        }
        match self.path.clone().ok_or_else(|| "SAM's settings folder could not be found".to_owned()).and_then(|path| book.save(&path)) {
            Ok(()) => {
                self.book = book;
                self.selected = None;
                self.draft = Draft::default();
                self.message = Some(format!("Removed {name}."));
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.receive();
        crate::theme::heading(ui, "EPPM Connections");
        ui.label(tr("Named connections to an enterprise database, REST API or Web Services. Passwords and tokens are never saved."));
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    crate::kit::set_width(ui, 200.);
                    crate::theme::strong(ui, tr("Aliases"));
                    let names: Vec<String> = self.book.aliases.iter().map(|alias| alias.name.clone()).collect();
                    if names.is_empty() {
                        crate::file_grid::empty_note(ui, "No connections yet. Press New to add one.");
                    }
                    for name in names {
                        let selected = self.selected.as_deref() == Some(name.as_str());
                        if crate::file_grid::row(ui, selected, &name).clicked() {
                            if let Some(alias) = self.book.find(&name) {
                                self.draft = Draft::from(alias);
                            }
                            self.selected = Some(name);
                            self.secret.clear();
                            self.outcome = None;
                        }
                    }
                    if ui.add(crate::kit::cmd("New")).clicked() {
                        self.selected = None;
                        self.draft = Draft::default();
                        self.secret.clear();
                        self.outcome = None;
                    }
                });
                // A vertical separator in a top-aligned row fills the height the window offers, which stretched a dialog past the
                // screen: a gap instead.
                ui.add_space(crate::layout::SP_LG);
                ui.vertical(|ui| self.form(ui));
            });
        });
        if self.pending.is_some() {
            ui.spinner();
        }
        if let Some(message) = &self.message {
            ui.label(told(message));
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, told(error));
        }
        self.results(ui);
        crate::kit::rule(ui);
        ui.collapsing(tr("REST operation matrix (release 26)"), |ui| {
            let summary = rest_catalog::summary();
            ui.label(trs(format!("{} services, {} endpoints, {} change data on the server.", summary.services, summary.endpoints, summary.durable)));
            for (family, count) in &summary.by_family {
                ui.label(format!("{family}: {count}"));
            }
            ui.small(summary.gate);
        });
        
        crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
    }

    fn form(&mut self, ui: &mut egui::Ui) {
        let draft = &mut self.draft;
        crate::layout::form_grid("eppm-alias-form").num_columns(2).show(ui, |ui| {
            ui.label(tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut draft.name)).accessible_name(tr("Name"));
            ui.end_row();
            ui.label(tr("Connects to"));
            crate::kit::row(ui, |ui| {
                for (kind, label) in [(ProviderKind::Rest, "REST API"), (ProviderKind::Database, "Database")] {
                    if ui.radio_value(&mut draft.provider, kind, told(label)).changed() {
                        draft.auth = modes(kind)[0].0;
                    }
                }
            });
            ui.end_row();
            ui.label(tr("Address"));
            let hint = match draft.provider {
                ProviderKind::Rest => "https://host/refws/restapi",
                ProviderKind::Database => "SQL Server host[:port] or SQLite file",
            };
            ui.add(egui::TextEdit::singleline(&mut draft.endpoint).hint_text(told(hint))).accessible_name(tr("Address"));
            ui.end_row();
            ui.label(tr("Database"));
            let hint = match draft.provider {
                ProviderKind::Rest => "EPPM database name",
                ProviderKind::Database => "SQL Server database",
            };
            ui.add(egui::TextEdit::singleline(&mut draft.database).hint_text(told(hint))).accessible_name(tr("Database"));
            ui.end_row();
            ui.label(tr("Login"));
            ui.add(egui::TextEdit::singleline(&mut draft.user)).accessible_name(tr("Login"));
            ui.end_row();
            ui.label(tr("Sign-in"));
            let current = modes(draft.provider).iter().find(|(mode, _)| *mode == draft.auth).map_or("Choose", |(_, label)| *label);
            egui::ComboBox::from_id_salt("eppm-alias-auth").selected_text(word(current)).show_ui(ui, |ui| {
                for (mode, label) in modes(draft.provider) {
                    ui.selectable_value(&mut draft.auth, *mode, told(*label));
                }
            }).response.accessible_name(tr("Sign-in"));
            ui.end_row();
            ui.label(tr("Hosting"));
            crate::kit::row(ui, |ui| {
                ui.radio_value(&mut draft.hosting, Hosting::OnPremises, tr("On-premises"));
                ui.radio_value(&mut draft.hosting, Hosting::Cloud, tr("Cloud"));
            });
            ui.end_row();
            ui.label(tr("EPPM release"));
            ui.add(egui::TextEdit::singleline(&mut draft.release).hint_text("25.12")).accessible_name(tr("EPPM release"));
            ui.end_row();
        });
        crate::kit::row(ui, |ui| {
            if ui.add(crate::kit::cmd("Save Alias")).clicked() {
                self.save();
            }
            if let Some(name) = self.selected.clone()
                && ui.add(crate::kit::cmd("Remove")).clicked()
            {
                self.remove(&name);
            }
        });
        let Some(alias) = self.selected.as_deref().and_then(|name| self.book.find(name)).cloned() else {
            ui.small(tr("Save the alias to use it."));
            return;
        };
        crate::kit::rule(ui);
        if let Some(label) = needs_secret(&alias) {
            crate::kit::row(ui, |ui| {
                let label = ui.label(told(label));
                let _ = ui.add(egui::TextEdit::singleline(&mut self.secret).password(true)).labelled_by(label.id);
                ui.small(tr("not saved"));
            });
        }
        let ready = needs_secret(&alias).is_none() || !self.secret.is_empty();
        match alias.provider {
            ProviderKind::Database => {
                crate::kit::row(ui, |ui| {
                    if ui.add_enabled(ready, crate::kit::cmd("Inspect EPPM Database")).on_hover_text(tr("Release fingerprint and the 347-table classification, read only")).clicked() {
                        self.start(ui.ctx(), alias.clone(), Job::Inspect);
                    }
                });
                crate::kit::row(ui, |ui| {
                    let label = ui.label(tr("EPPM user"));
                    let _ = ui.text_edit_singleline(&mut self.user_name).labelled_by(label.id);
                    if ui.add_enabled(ready && !self.user_name.trim().is_empty(), crate::kit::cmd("User Access")).clicked() {
                        self.start(ui.ctx(), alias.clone(), Job::Access(self.user_name.trim().to_owned()));
                    }
                    if ui
.add_enabled(ready && !self.user_name.trim().is_empty(), crate::kit::cmd("Workspaces and Views"))
.on_hover_text(tr("Dashboards, project workspaces and saved views this user may use (D7)"))
.clicked()
                    {
                        self.start(ui.ctx(), alias.clone(), Job::Views(self.user_name.trim().to_owned()));
                    }
                });
                if let Some(change) = self.views_panel(ui) {
                    let plan = views::plan(self.user_name.trim(), &utc_now(), &[change]);
                    self.reviewed = None;
                    self.start(ui.ctx(), alias.clone(), Job::ViewPreview(plan));
                }
                if let Some((plan, evaluation)) = &self.reviewed {
                    let (plan, digest) = (plan.clone(), evaluation.sha256.clone());
                    ui.label(trs(format!("Preview: {} row(s) change.", evaluation.rows.len())));
                    for row in &evaluation.rows {
                        ui.small(format!("{:?} {} {:?}", row.operation, row.table, row.key));
                    }
                    if ui.add_enabled(self.agreed, crate::kit::cmd("Commit")).on_hover_text(tr("Writes exactly this Preview, or nothing")).clicked() {
                        self.start(ui.ctx(), alias.clone(), Job::ViewCommit(plan, digest));
                    }
                }
            }
            ProviderKind::Rest => {
                if ui.add_enabled(ready, crate::kit::cmd("Test Sign-in")).on_hover_text(tr("Signs in and reads your own EPPM user")).clicked() {
                    self.start(ui.ctx(), alias.clone(), Job::SignIn);
                }
            }
        }
    }

    /// D7: the loaded dashboards, views and workspaces, and the change a button asks for.
    fn views_panel(&mut self, ui: &mut egui::Ui) -> Option<ViewChange> {
        let views = self.views.as_ref()?;
        let mut request = None;
        crate::kit::rule(ui);
        crate::theme::strong(ui, trs(format!("Workspaces and views of {}", views.user_name)));
        if !views.missing_tables.is_empty() {
            ui.small(trs(format!("Not in this database: {}", views.missing_tables.join(", "))));
        }
        ui.checkbox(&mut self.agreed, tr("The company agreed to direct EPPM database writes"))
.on_hover_text(tr("Changes to dashboards, workspaces and views are written straight to the database"));
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("New name"));
            let _ = ui.text_edit_singleline(&mut self.new_name).labelled_by(label.id);
            let label = ui.label(tr("Share with user ID"));
            let _ = ui.text_edit_singleline(&mut self.share_user).labelled_by(label.id);
        });
        let name = self.new_name.trim().to_owned();
        let share: Option<i64> = self.share_user.trim().parse().ok();
        let me = views.user_id;
        ui.collapsing(trs(format!("Dashboards ({})", views.dashboards.len())), |ui| {
            for dashboard in &views.dashboards {
                crate::kit::row(ui, |ui| {
                    ui.label(trs(format!("{} · {:?} · shared with {} · {} views", dashboard.name, dashboard.access, dashboard.shared_with.len(), dashboard.views.len())));
                    let owned = dashboard.owner == Some(me) || views.admin_superuser;
                    if owned && ui.add_enabled(!name.is_empty(), crate::kit::cmd("Rename")).clicked() {
                        request = Some(ViewChange::RenameDashboard { dashboard: dashboard.id, name: name.clone(), base: dashboard.row.clone() });
                    }
                    if owned && let Some(user) = share && ui.add(crate::kit::cmd("Share")).clicked() {
                        request = Some(ViewChange::ShareDashboard { dashboard: dashboard.id, user });
                    }
                    for row in &dashboard.shares {
                        let user = row.get("user_id").cloned().flatten().and_then(|id| id.parse::<i64>().ok());
                        if let Some(user) = user
                            && (owned || user == me)
                            && ui.button(trs(format!("Unshare {user}"))).clicked()
                        {
                            request = Some(ViewChange::UnshareDashboard { dashboard: dashboard.id, user, base: row.clone() });
                        }
                    }
                });
            }
        });
        ui.collapsing(trs(format!("Views ({})", views.views.len())), |ui| {
            for view in &views.views {
                crate::kit::row(ui, |ui| {
                    ui.label(trs(format!("{} · {} · {:?} · {} settings", view.name, view.kind, view.access, view.data.len())));
                    let owned = view.owner == Some(me) || views.admin_superuser;
                    if owned && ui.add_enabled(!name.is_empty(), crate::kit::cmd("Rename")).clicked() {
                        request = Some(ViewChange::RenameView { view: view.id, name: name.clone(), base: view.row.clone() });
                    }
                    if owned && let Some(user) = share && ui.add(crate::kit::cmd("Share")).clicked() {
                        request = Some(ViewChange::ShareView { view: view.id, user });
                    }
                    for row in &view.shares {
                        let user = row.get("user_id").cloned().flatten().and_then(|id| id.parse::<i64>().ok());
                        if let Some(user) = user
                            && (owned || user == me)
                            && ui.button(trs(format!("Unshare {user}"))).clicked()
                        {
                            request = Some(ViewChange::UnshareView { view: view.id, user, base: row.clone() });
                        }
                    }
                });
            }
        });
        ui.collapsing(trs(format!("Workspaces ({})", views.workspaces.len())), |ui| {
            for workspace in &views.workspaces {
                crate::kit::row(ui, |ui| {
                    ui.label(trs(format!(
                        "{} · project {} · {} members · {} activities · {} reports",
                        workspace.name,
                        workspace.project,
                        workspace.members.len(),
                        workspace.activities.len(),
                        workspace.reports.len()
)));
                    let mine = workspace.memberships.iter().find(|row| row.get("user_id").cloned().flatten() == Some(me.to_string()));
                    if let Some(row) = mine
                        && ui.add(crate::kit::cmd("Leave")).clicked()
                    {
                        request = Some(ViewChange::LeaveWorkspace { workspace: workspace.id, user: me, base: row.clone() });
                    }
                });
            }
        });
        request
    }

    fn results(&self, ui: &mut egui::Ui) {
        match &self.outcome {
            Some(Outcome::SignedIn(text)) => {
                ui.label(told(text));
            }
            Some(Outcome::Inspection(inspection)) => {
                let print = &inspection.fingerprint;
                ui.label(trs(format!(
                    "Database: {:?}. Possible releases: {}.",
                    print.kind,
                    if print.candidate_releases.is_empty() { "none matched".to_owned() } else { print.candidate_releases.join(", ") }
)));
                ui.small(print.note);
                ui.collapsing(tr("Fingerprint evidence"), |ui| {
                    for line in &print.evidence {
                        ui.label(told(line));
                    }
                });
                ui.label(
                    inspection.classes.iter().map(|(class, count)| format!("{class}: {count}")).collect::<Vec<_>>().join(" · "),
);
                ui.label(trs(format!(
                    "{} catalogue tables missing; {} tables not in the 26.4 catalogue.",
                    print.catalogue_tables_missing.len(),
                    print.tables_not_in_catalogue.len()
)));
                ui.collapsing(tr("Tables"), |ui| {
                    egui::ScrollArea::vertical().id_salt("eppm-tables").max_height(240.).show(ui, |ui| {
                        crate::layout::table_grid("eppm-table-grid").striped(true).show(ui, |ui| {
                            for table in &inspection.tables {
                                ui.label(table.name);
                                ui.label(format!("{:?}", table.class));
                                ui.label(if table.present { trs(format!("{} of {} columns", table.visible_columns, table.catalogue_columns)) } else { "not visible".into() });
                                ui.end_row();
                            }
                        });
                    });
                });
                ui.small(inspection.writes);
            }
            Some(Outcome::Access(access)) => {
                ui.label(trs(format!(
                    "Admin Superuser: {}. OBS grants: {}. Projects by OBS: {}. Visible projects: {}.",
                    if access.admin_superuser { "yes" } else { "no" },
                    access.obs_grants.len(),
                    access.obs_projects.len(),
                    access.visible_projects.len()
)));
                if !access.publication_differences.is_empty() {
                    ui.label(trs(format!(
                        "The published access copy differs for projects {}: EPPM's publication service has not caught up.",
                        access.publication_differences.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")
)));
                }
            }
            Some(Outcome::ViewWrite { committed, result, .. }) => match result {
                Ok(evaluation) if *committed => {
                    ui.label(trs(format!("Committed {} row(s). Load Workspaces and Views again to see them.", evaluation.rows.len())));
                }
                Ok(_) => {}
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, told(error));
                }
            },
            Some(Outcome::Views(_)) | None => {}
        }
    }

    fn start(&mut self, ctx: &egui::Context, alias: Alias, job: Job) {
        self.error = None;
        self.message = None;
        self.outcome = None;
        let secret = self.secret.clone();
        let agreement = if self.agreed { DirectWrites::CompanyAgreed } else { DirectWrites::NotAgreed };
        let task = crate::jobs::spawn("eppm-diagnostics", ctx, crate::jobs::job!(move {
            let result = match job {
                Job::Inspect => with_database(&alias, &secret, |provider| pmdb::inspect(provider)).map(|inspection| Outcome::Inspection(Box::new(inspection))),
                Job::Access(user) => with_database(&alias, &secret, |provider| pmdb::access(provider, &user)).map(|access| Outcome::Access(Box::new(access))),
                Job::Views(user) => with_database(&alias, &secret, |provider| views::user_views(provider, &user)).map(|views| Outcome::Views(Box::new(views))),
                Job::ViewPreview(plan) => with_database(&alias, &secret, |provider| {
                    Ok(Outcome::ViewWrite { committed: false, result: views::preview(provider, &plan, agreement), plan: plan.clone() })
                }),
                Job::ViewCommit(plan, reviewed) => with_database(&alias, &secret, |provider| {
                    Ok(Outcome::ViewWrite { committed: true, result: views::commit(provider, &plan, &reviewed, agreement), plan: plan.clone() })
                }),
                Job::SignIn => open_remote(&alias, &secret).and_then(|mut remote| {
                    let rows = remote.read(&ReadRequest {
                        object: "User".into(),
                        fields: vec!["ObjectId".into(), "Name".into(), "PersonalName".into()],
                        filter: Some(Filter::eq("Name", Literal::Text(alias.user.clone()))),
                        order_by: None,
                    })?;
                    let row = rows.first().ok_or("Signed in, but EPPM returned no User row for this login")?;
                    let value = |field: &str| row.get(field).cloned().flatten().unwrap_or_default();
                    Ok(Outcome::SignedIn(format!("Signed in to {} as {} ({}), user ObjectId {}.", alias.name, value("Name"), value("PersonalName"), value("ObjectId"))))
                }),
            };
            result
        }));
        match task {
            Ok(receive) => self.pending = Some(receive),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn receive(&mut self) {
        let Some(pending) = &self.pending else { return };
        match pending.try_recv() {
            Ok(Ok(Outcome::Views(views))) => {
                self.views = Some(views);
                self.reviewed = None;
            }
            Ok(Ok(Outcome::ViewWrite { committed: false, plan, result: Ok(evaluation) })) => self.reviewed = Some((plan, evaluation)),
            Ok(Ok(outcome @ Outcome::ViewWrite { .. })) => {
                self.reviewed = None;
                self.outcome = Some(outcome);
            }
            Ok(Ok(outcome)) => self.outcome = Some(outcome),
            Ok(Err(error)) => self.error = Some(error),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => self.error = Some("The EPPM request ended before returning a result".into()),
        }
        self.pending = None;
    }
}

enum Job {
    Inspect,
    Access(String),
    SignIn,
    Views(String),
    ViewPreview(Plan),
    ViewCommit(Plan, String),
}
