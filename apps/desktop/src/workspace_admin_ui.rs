//! Workspace > Status, Upgrade and Restore…: the open standalone workspace's schema
//! version and integrity, an upgrade that backs up first, rotated backups with retention, restoring one project
//! from a backup, and the recent workspaces. SAM's own window after the 22.12 release's database administration help.
use crate::app::App;
use eframe::egui;
use std::path::{Path, PathBuf};

/// The recent workspaces file: the user's application data folder, one path per line, newest first.
fn recent_file() -> Option<PathBuf> {
    sam_storage::platform::config_file("recent-workspaces.txt")
}

/// The recent workspaces, newest first (none when the file is missing or unreadable).
pub(crate) fn recent() -> Vec<PathBuf> {
    recent_file()
.and_then(|f| std::fs::read_to_string(f).ok())
.map(|text| text.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect())
.unwrap_or_default()
}

/// Remember an opened workspace at the top of the list (at most eight). A failure to write is ignored: the list is
/// a convenience, never a record.
pub(crate) fn remember(path: &Path) {
    let Some(file) = recent_file() else { return };
    let mut list = recent();
    list.retain(|p| p != path);
    list.insert(0, path.to_path_buf());
    list.truncate(8);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text: String = list.iter().map(|p| format!("{}\n", p.display())).collect();
    let _ = std::fs::write(file, text);
}

#[derive(Debug, Default)]
pub(crate) struct WorkspaceAdmin {
    status: Option<Result<sam_storage::admin::SchemaStatus, String>>,
    upgrade_backup: String,
    rotate_folder: String,
    keep: String,
    restore_backup: String,
    restore_projects: Vec<String>,
    restore_project: String,
    lines: Vec<String>,
}

impl WorkspaceAdmin {
    pub(crate) fn new(workspace: &Path) -> Self {
        let folder = workspace.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let stem = workspace.file_stem().and_then(|s| s.to_str()).unwrap_or("workspace");
        Self {
            upgrade_backup: workspace.with_file_name(format!("{stem}-before-upgrade.db")).display().to_string(),
            rotate_folder: folder,
            keep: "5".into(),
..Default::default()
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Workspace Status, Upgrade and Restore");
        let mut outcome = None;
        let mut open_recent: Option<PathBuf> = None;
        if app.lan.active() {
            ui.label("A shared project is open. The SAM server's database is administered on the server (see your administrator).");
        }
        match app.store.as_mut() {
            None => {
                ui.label("No workspace is open.");
            }
            Some(store) => {
                if self.status.is_none() {
                    self.status = Some(store.schema_status());
                }
                ui.label(format!("Workspace: {}", store.path().display()));
                match &self.status {
                    Some(Ok(s)) => {
                        ui.label(format!("Workspace version {} (this SAM version supports up to {}). Check: {}.", s.version, s.latest, s.integrity));
                        for line in s.plain_words() { ui.label(line); }
                        for p in &s.pending { ui.label(format!("Pending: {p}")); }
                    }
                    Some(Err(e)) => { ui.colored_label(crate::theme::CRITICAL, e); }
                    None => {}
                }
                let pending = matches!(&self.status, Some(Ok(s)) if !s.pending.is_empty());
                crate::kit::rule(ui);
                crate::theme::strong(ui, "Upgrade (optional)");
                ui.label("Backup first to (a new file)");
                ui.add(egui::TextEdit::singleline(&mut self.upgrade_backup).desired_width(f32::INFINITY)).accessible_name("Backup first to (a new file)");
                if ui.add_enabled(pending, crate::kit::cmd("Back Up and Upgrade")).on_hover_text("Older SAM builds cannot open an upgraded workspace; the backup can").clicked() {
                    let result = store.upgrade(Path::new(self.upgrade_backup.trim()));
                    self.status = None;
                    outcome = Some(result.map(|s| format!("Workspace upgraded to version {}. Backup: {}", s.version, self.upgrade_backup.trim())));
                }
                crate::kit::rule(ui);
                crate::theme::strong(ui, "Rotated backups");
                ui.label("Folder");
                crate::file_picker::path_box(ui, &mut self.rotate_folder, crate::file_picker::Kind::Folder, "Backup folder", f32::INFINITY);
                ui.horizontal(|ui| {
                    ui.label("Keep");
                    ui.add(egui::TextEdit::singleline(&mut self.keep).desired_width(40.)).accessible_name("Keep");
                    ui.label("backups");
                });
                if ui.add(crate::kit::cmd("Back Up Now")).on_hover_text("Names the backup after this workspace and the time, and removes this workspace's older backups beyond the number kept").clicked() {
                    let result = self.keep.trim().parse::<usize>().map_err(|_| "Keep is a whole number of backups.".to_string())
.and_then(|keep| store.backup_rotated_report(Path::new(self.rotate_folder.trim()), keep));
                    outcome = Some(result.map(|made| {
                        self.lines = made.removed.iter().map(|r| format!("Removed older backup {}", r.display())).collect();
                        if made.older_left_in_place > 0 {
                            self.lines.push(format!("{} older backup(s) of the same file name were left in place: they cannot be shown to belong to this workspace.", made.older_left_in_place));
                        }
                        format!("Backup verified: {}", made.backup.display())
                    }));
                }
                crate::kit::rule(ui);
                crate::theme::strong(ui, "Restore one project from a backup");
                ui.label("Backup workspace");
                ui.add(egui::TextEdit::singleline(&mut self.restore_backup).desired_width(f32::INFINITY)).accessible_name("Backup workspace");
                if ui.add(crate::kit::cmd("List Projects")).clicked() {
                    match sam_storage::Workspace::backup_projects(Path::new(self.restore_backup.trim())) {
                        Ok(list) => { self.restore_projects = list; self.lines.clear(); }
                        Err(e) => outcome = Some(Err(e)),
                    }
                }
                if !self.restore_projects.is_empty() {
                    egui::ComboBox::from_label("Project").selected_text(self.restore_project.clone()).show_ui(ui, |ui| {
                        for p in &self.restore_projects { ui.selectable_value(&mut self.restore_project, p.clone(), p); }
                    });
                    let current = store.list().ok().and_then(|l| l.into_iter().find(|s| s.id == self.restore_project)).map(|s| s.revision);
                    let words = match current {
                        Some(r) => format!("Restore as a new revision of {} (now revision {r})", self.restore_project),
                        None => format!("Restore {} as a new project", self.restore_project),
                    };
                    let open = app.session.as_ref().is_some_and(|s| s.document().input.project.id == self.restore_project);
                    if ui.add_enabled(!self.restore_project.is_empty() && !open, egui::Button::new(words)).on_disabled_hover_text("Close the project first").clicked() {
                        let result = store.restore_project_from(Path::new(self.restore_backup.trim()), &self.restore_project, current);
                        outcome = Some(result.map(|r| format!("Project {} restored from the backup at revision {r}. History keeps the earlier revisions.", self.restore_project)));
                    }
                }
            }
        }
        for line in &self.lines { ui.small(line); }
        crate::kit::rule(ui);
        crate::theme::strong(ui, "Recent workspaces");
        let recents = recent();
        if recents.is_empty() {
            ui.label("No workspaces opened yet.");
        }
        for path in recents {
            ui.horizontal(|ui| {
                ui.label(path.display().to_string());
                if ui.small_button("Open").clicked() { open_recent = Some(path.clone()); }
            });
        }
        let close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        if let Some(path) = open_recent {
            app.request(crate::app::Action::Workspace(path, false), ctx);
            return (true, outcome);
        }
        if outcome.as_ref().is_some_and(Result::is_ok) {
            let _ = app.refresh_projects();
        }
        (close, outcome)
    }
}
