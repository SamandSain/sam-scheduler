//! users, security and settings diagnostics (plan D3 and D4), shown inside the Open the standard behaviour
//! Database dialog. Everything shown is read through the shared providers with
//! `ReadScope::Admin`; stored passwords are never part of the snapshot. The "Change a
//! security or settings row" panel (gap audit item 12) changes one row through the reviewed
//! writer: read the current row, Preview every row it would write, then Commit exactly that
use crate::lang::{told, tr, trs, word};
use eframe::egui;
use sam_commands::compat_database::{self, Change, Evaluation, Operation, Plan, WriteRow};
use sam_commands::{compat_security, compat_settings};
use sam_exchange::compat_database::Catalog;
use sam_storage::compat_admin::TableSet;
use std::collections::BTreeMap;

/// What the change panel asks the dialog's worker to do against the open database.
pub(crate) enum AdminRequest {
    ReadRow { table: String, key: WriteRow },
    Preview(Plan),
    Commit(Plan, String),
}

const WRITE_UNVERIFIED: &[&str] = &[
    "Only the Admin Superuser profile (PROFILE.superuser_flag Y) may change security and settings rows, plus a user's own settings rows; some of these are also granted through global privileges SAM does not map.",
    "The enterprise user named here is checked and stamped, not signed in: SAM never reads stored passwords, so the database login is the real authority.",
    "Deleting a row that has delete_date marks it deleted for its other tables.",
    "Project access (UACCESS, OBSPROJ) is recomputed from OBS assignments by the database itself; SAM does not write those tables.",
    "Which settings namespaces are read, and whether a changed value needs a restart.",
    "The write time is UTC unless you enter the database server's local time; the database stamps its own server time.",
    "The dialogs may allow less than the stored limits for type, length and required values.",
];

struct Editor {
    table: usize,
    operation: Operation,
    key: BTreeMap<String, String>,
    column: usize,
    value: String,
    empty: bool,
    stamp: String,
    base: Option<WriteRow>,
    reviewed: Option<(Plan, Evaluation)>,
    done: Option<String>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            table: 0,
            operation: compat_database::ADMIN_TABLES[0].operations[0],
            key: BTreeMap::new(),
            column: 0,
            value: String::new(),
            empty: false,
            stamp: utc_now(),
            base: None,
            reviewed: None,
            done: None,
        }
    }
}

/// Now as `YYYY-MM-DD HH:MM:SS` in UTC, the default write time of a reviewed change.
fn utc_now() -> String {
    let seconds = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

fn keys(key: &WriteRow) -> String {
    key.iter().map(|(name, value)| format!("{name}={}", value.as_deref().unwrap_or(""))).collect::<Vec<_>>().join(", ")
}

fn shown(value: Option<&Option<String>>) -> String {
    match value {
        Some(Some(value)) => value.clone(),
        _ => "(empty)".into(),
    }
}

fn operation_label(operation: Operation) -> &'static str {
    match operation {
        Operation::Insert => "Add",
        Operation::Update => "Change",
        Operation::Delete => "Delete",
    }
}

pub(crate) struct AdminDiagnostics {
    tables: TableSet,
    settings: compat_settings::Settings,
    user_name: String,
    identity: Option<Result<compat_security::Identity, String>>,
    editor: Editor,
}

impl AdminDiagnostics {
    pub(crate) fn new(tables: TableSet) -> Self {
        let settings = compat_settings::project(&tables);
        Self { tables, settings, user_name: String::new(), identity: None, editor: Editor::default() }
    }

    /// Draws the diagnostics; returns a request for the dialog's worker when the change panel asks for one.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, catalog: Option<&Catalog>) -> Option<AdminRequest> {
        ui.label(tr("Read from the open database. Stored passwords are never read. Changes are made only through Preview and Commit below."));
        if !self.tables.missing.is_empty() {
            ui.label(trs(format!("Not in this database: {}", self.tables.missing.join(", "))));
        }
        ui.collapsing(tr("Enterprise user access"), |ui| self.show_identity(ui, catalog));
        ui.collapsing(tr("Source settings"), |ui| show_settings(ui, &self.settings));
        let mut request = None;
        // MVP: writing into a database is off (sam_storage::compat_write::writes_enabled).
        if sam_storage::compat_write::writes_enabled() {
            ui.collapsing(tr("Change an enterprise security or settings row"), |ui| request = self.show_editor(ui));
        }
        request
    }

    /// The worker's answer to `AdminRequest::ReadRow`.
    pub(crate) fn receive_row(&mut self, result: Result<WriteRow, String>) {
        match result {
            Ok(row) => {
                self.editor.base = Some(row);
                self.editor.done = None;
            }
            Err(error) => self.editor.done = Some(error),
        }
    }

    /// The worker's answer to a Preview (`committed` false) or a Commit.
    pub(crate) fn receive_write(&mut self, committed: bool, plan: Plan, result: Result<Evaluation, String>) {
        match (committed, result) {
            (false, Ok(evaluation)) => {
                self.editor.done = None;
                self.editor.reviewed = Some((plan, evaluation));
            }
            (true, Ok(evaluation)) => {
                self.editor.done = Some(format!(
                    "Committed {} row(s). Choose Security and Settings Diagnostics again to read the result.",
                    evaluation.rows.len()
));
                self.editor.reviewed = None;
                self.editor.base = None;
                self.editor.stamp = utc_now();
            }
            (_, Err(error)) => {
                self.editor.done = Some(error);
                self.editor.reviewed = None;
            }
        }
    }

    fn show_editor(&mut self, ui: &mut egui::Ui) -> Option<AdminRequest> {
        let tables = compat_database::ADMIN_TABLES;
        ui.small(tr("One row at a time. Read the current row, Preview what would be written, then Commit exactly that preview. The enterprise user name above writes the change and must hold the Admin Superuser profile, except for its own settings rows."));
        let editor = &mut self.editor;
        let mut changed = false;
        let before = editor.table;
        egui::ComboBox::from_label(tr("Table"))
.selected_text(format!("{} ({})", tables[editor.table].name, tables[editor.table].plan))
.show_ui(ui, |ui| {
                for (index, table) in tables.iter().enumerate() {
                    ui.selectable_value(&mut editor.table, index, format!("{} ({})", table.name, table.plan));
                }
            });
        let table = &tables[editor.table];
        if before != editor.table {
            editor.operation = table.operations[0];
            editor.key.clear();
            editor.column = 0;
            editor.value.clear();
            changed = true;
        }
        crate::kit::row(ui, |ui| {
            for operation in table.operations {
                changed |= ui.radio_value(&mut editor.operation, *operation, told(operation_label(*operation))).changed();
            }
        });
        let key_columns: Vec<&str> = table.key.split_whitespace().collect();
        crate::layout::form_grid("compat-admin-change-key").show(ui, |ui| {
            for column in &key_columns {
                ui.label(*column);
                changed |= ui.text_edit_singleline(editor.key.entry((*column).to_owned()).or_default()).changed();
                ui.end_row();
            }
            if editor.operation != Operation::Delete && !table.columns.is_empty() {
                ui.label(tr("Column"));
                let mut column = editor.column.min(table.columns.len() - 1);
                egui::ComboBox::from_id_salt("compat-admin-change-column")
.selected_text(word(table.columns[column]))
.show_ui(ui, |ui| {
                        for (index, name) in table.columns.iter().enumerate() {
                            ui.selectable_value(&mut column, index, word(*name));
                        }
                    }).response.accessible_name(tr("Column"));
                changed |= column != editor.column;
                editor.column = column;
                ui.end_row();
                ui.label(tr("New value"));
                crate::kit::row(ui, |ui| {
                    changed |= ui.add_enabled(!editor.empty, egui::TextEdit::singleline(&mut editor.value)).changed();
                    changed |= ui.checkbox(&mut editor.empty, tr("Empty")).changed();
                });
                ui.end_row();
            }
            let caption = ui.label(tr("Write time"));
            changed |= ui.add(crate::date_picker::DateEdit::new(&mut editor.stamp, crate::date_picker::Kind::DateTimeSeconds).name("Write time")).labelled_by(caption.id).changed();
            ui.end_row();
        });
        if changed {
            editor.reviewed = None;
            editor.done = None;
            if before != editor.table || editor.operation == Operation::Insert {
                editor.base = None;
            }
        }
        let key_complete = key_columns.iter().all(|column| editor.key.get(*column).is_some_and(|value| !value.trim().is_empty()));
        let key: WriteRow = key_columns
.iter()
.map(|column| ((*column).to_owned(), editor.key.get(*column).map(|value| value.trim().to_owned())))
.collect();
        let needs_base = editor.operation != Operation::Insert;
        let base_matches = editor.base.as_ref().is_some_and(|base| key.iter().all(|(name, value)| base.get(name) == Some(value)));
        let actor = self.user_name.trim().to_owned();
        let mut request = None;
        crate::kit::row(ui, |ui| {
            if needs_base && ui.add_enabled(key_complete, crate::kit::cmd("Read Current Row")).clicked() {
                editor.reviewed = None;
                request = Some(AdminRequest::ReadRow { table: table.name.to_owned(), key: key.clone() });
            }
            let ready = key_complete && !actor.is_empty() && (!needs_base || base_matches);
            if ui
.add_enabled(ready, crate::kit::cmd("Preview"))
.on_disabled_hover_text(tr("Enter the enterprise user name above and the complete key, and read the current row first."))
.clicked()
            {
                let mut values = WriteRow::new();
                if editor.operation != Operation::Delete && !table.columns.is_empty() {
                    let column = table.columns[editor.column.min(table.columns.len() - 1)];
                    values.insert(column.to_owned(), (!editor.empty).then(|| editor.value.clone()));
                }
                let change = Change {
                    table: table.name.to_owned(),
                    operation: editor.operation,
                    key: key.clone(),
                    values,
                    base: if needs_base { editor.base.clone() } else { None },
                };
                request = Some(AdminRequest::Preview(Plan { actor: actor.clone(), stamp: editor.stamp.trim().to_owned(), changes: vec![change] }));
            }
        });
        if let Some(base) = editor.base.as_ref().filter(|_| needs_base && base_matches) {
            egui::ScrollArea::vertical().id_salt("compat-admin-change-base").max_height(120.).show(ui, |ui| {
                crate::layout::table_grid("compat-admin-change-base-grid").striped(true).show(ui, |ui| {
                    for (name, value) in base {
                        ui.label(name.as_str());
                        ui.label(value.as_deref().unwrap_or("(empty)"));
                        ui.end_row();
                    }
                });
            });
        }
        if let Some((plan, evaluation)) = &editor.reviewed {
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Preview: every row this change writes"));
            for row in &evaluation.rows {
                ui.label(format!("{} {} {}", operation_label(row.operation), row.table, keys(&row.key)));
                let empty = WriteRow::new();
                let (before, after) = (row.before.as_ref().unwrap_or(&empty), row.after.as_ref().unwrap_or(&empty));
                for (name, value) in after {
                    if before.get(name) != Some(value) {
                        ui.small(format!("  {name}: {} \u{2192} {}", shown(before.get(name)), shown(Some(value))));
                    }
                }
                if row.after.is_none() {
                    ui.small(tr("  removed"));
                } else if row.soft_delete {
                    ui.small(tr("  marked deleted"));
                }
            }
            if ui.add(crate::kit::cmd("Commit")).on_hover_text(tr("Writes exactly this Preview, or nothing if anything changed since.")).clicked() {
                request = Some(AdminRequest::Commit(plan.clone(), evaluation.sha256.clone()));
            }
        }
        if let Some(done) = &editor.done {
            ui.label(told(done.as_str()));
        }
        unverified(ui, WRITE_UNVERIFIED);
        request
    }

    fn show_identity(&mut self, ui: &mut egui::Ui, catalog: Option<&Catalog>) {
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Enterprise user name"));
            let edited = ui.add(egui::TextEdit::singleline(&mut self.user_name)).labelled_by(label.id).changed();
            if edited {
                self.identity = None;
            }
            if ui.add_enabled(!self.user_name.trim().is_empty(), crate::kit::cmd("Show Access")).clicked() {
                self.identity = Some(compat_security::identity(&self.tables, self.user_name.trim()));
            }
        });
        match &self.identity {
            None => {}
            Some(Err(error)) => {
                ui.label(told(error));
            }
            Some(Ok(identity)) => {
                ui.label(trs(format!(
                    "{} (user {}) · security profile {} · all resources: {}",
                    identity.user_name,
                    identity.user_id,
                    identity.profile_id.map_or_else(|| "none".to_owned(), |id| id.to_string()),
                    if identity.all_resources { "yes" } else { "no" }
)));
                let allowed = identity.global_privileges.values().filter(|allowed| **allowed).count();
                ui.label(trs(format!(
                    "Global privileges: {} read, {allowed} allowed. SAM maps no privilege numbers yet: only the Admin Superuser profile may change security and settings rows here, and project writes check the user and its grants.",
                    identity.global_privileges.len()
)));
                if let Some(catalog) = catalog {
                    let visible: Vec<&str> = catalog
.projects
.iter()
.filter(|project| identity.may_see_project(project.source_id))
.map(|project| project.code.as_str())
.collect();
                    ui.label(trs(format!(
                        "Listed projects this user may open: {}",
                        if visible.is_empty() { "none".to_owned() } else { visible.join(", ") }
)));
                }
                egui::ScrollArea::vertical().id_salt("compat-admin-grants").max_height(140.).show(ui, |ui| {
                    crate::layout::table_grid("compat-admin-grant-grid").striped(true).show(ui, |ui| {
                        crate::theme::strong(ui, tr("Project"));
                        crate::theme::strong(ui, tr("WBS"));
                        crate::theme::strong(ui, tr("Access"));
                        crate::theme::strong(ui, tr("OBS owners"));
                        ui.end_row();
                        for grant in &identity.grants {
                            ui.label(grant.proj_id.to_string());
                            ui.label(grant.wbs_id.map_or_else(|| "whole project".to_owned(), |id| id.to_string()));
                            ui.label(if grant.allowed { tr("allowed") } else { tr("refused") });
                            let owners = identity
.obs_by_project
.get(&grant.proj_id)
.map(|ids| ids.iter().map(i64::to_string).collect::<Vec<_>>().join(", "))
.unwrap_or_default();
                            ui.label(owners);
                            ui.end_row();
                        }
                    });
                });
                if !identity.resource_roots.is_empty() {
                    let roots: Vec<String> = identity.resource_roots.iter().map(i64::to_string).collect();
                    ui.label(trs(format!("Resource security roots: {}", roots.join(", "))));
                }
                unverified(ui, identity.unverified.as_slice());
            }
        }
    }
}

fn effect(effect: compat_settings::Effect) -> &'static str {
    match effect {
        compat_settings::Effect::Data => "changes data",
        compat_settings::Effect::Display => "display only",
        compat_settings::Effect::Unsupported => "not supported (kept as read)",
    }
}

fn show_settings(ui: &mut egui::Ui, settings: &compat_settings::Settings) {
    ui.label(trs(format!("Settings version {}", settings.revision)));
    egui::ScrollArea::vertical().id_salt("compat-admin-settings").max_height(220.).show(ui, |ui| {
        crate::layout::table_grid("compat-admin-prefs").striped(true).show(ui, |ui| {
            crate::theme::strong(ui, tr("Admin preference"));
            crate::theme::strong(ui, tr("Value"));
            crate::theme::strong(ui, tr("Effect"));
            ui.end_row();
            for preference in &settings.admin {
                ui.label(preference.name.as_str());
                ui.label(preference.value.as_deref().unwrap_or(""));
                ui.label(effect(preference.effect));
                ui.end_row();
            }
        });
        if !settings.scoped.is_empty() {
            crate::kit::rule(ui);
            crate::layout::table_grid("compat-admin-scoped").striped(true).show(ui, |ui| {
                crate::theme::strong(ui, tr("Scope"));
                crate::theme::strong(ui, tr("Namespace"));
                crate::theme::strong(ui, tr("Setting"));
                crate::theme::strong(ui, tr("Value"));
                ui.end_row();
                for scoped in &settings.scoped {
                    ui.label(scoped.user_id.map_or_else(|| "global".to_owned(), |id| format!("user {id}")));
                    ui.label(scoped.namespace.as_str());
                    ui.label(scoped.name.as_str());
                    let value = match (&scoped.value, scoped.blob_hex_len) {
                        (_, Some(bytes)) => format!("stored blob, {bytes} bytes (kept, not decoded)"),
                        (Some(value), None) => value.clone(),
                        (None, None) => String::new(),
                    };
                    ui.label(value);
                    ui.end_row();
                }
            });
        }
        if !settings.labels.is_empty() {
            crate::kit::rule(ui);
            for label in &settings.labels {
                ui.label(trs(format!("{}.{} is labelled \"{}\"", label.table, label.column, label.label)));
            }
        }
        for term in &settings.industry_terms {
            ui.label(format!("{}: {}", term.name, term.value.as_deref().unwrap_or("")));
        }
        for (table, rows) in &settings.retained_rows {
            ui.label(trs(format!("{table}: {rows} rows kept as read")));
        }
    });
    unverified(ui, settings.unverified.as_slice());
}

fn unverified(ui: &mut egui::Ui, notes: &[&str]) {
    ui.collapsing(tr("Rules not yet confirmed"), |ui| {
        for note in notes {
            ui.label(told(*note));
        }
    });
}
