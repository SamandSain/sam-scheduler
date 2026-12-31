//! Tools > Reports > Batch Reports: saved batches of reports with Assign Reports and Assign Recipients; Select
//! Recipient picks from the project's members (when a shared project offers them) or takes a typed address. SAM's own
//! window from the standard help, to be confirmed by the interface inventory. A batch only STORES its reports and
//! recipients: this window sends nothing, and nothing in it connects to a mail server. Changes are reviewed (Preview),
//! then saved to the working copy (Commit), and the project's Commit keeps them.
use crate::lang::{told, tr, trs, word};
use crate::app::App;
use crate::grid_role::GridRole as _;
use eframe::egui;
use sam_domain::report_batches::{Recipient, ReportBatch};

#[derive(Debug, Default)]
pub struct Draft {
    /// The batch being edited; None: a new one.
    editing: Option<String>,
    name: String,
    batch: ReportBatch,
    /// Select Recipient: the address typed in, and its optional name.
    typed: String,
    typed_name: String,
    /// Select Recipient: project members the host could offer (name, address); empty for a standalone workspace.
    pub members: Vec<(String, String)>,
    /// The review of the change in front of the user, with the hash that binds it.
    review: Option<(Vec<String>, String)>,
    error: Option<String>,
    /// Browser only: the project's members are still being read from the server.
    #[cfg(target_arch = "wasm32")]
    members_pending: Option<String>,
}

impl Draft {
    pub fn new() -> Self { Self::default() }

    /// Browser only: ask the server for the project's members (again each frame until it answers) and fill the list
    /// exactly as the desktop does.
    #[cfg(target_arch = "wasm32")]
    fn read_members(&mut self, origin: &str, project: &str) {
        let answer = sam_lan_client::Client::from_env(origin).and_then(|c| {
            let project = project.to_owned();
            crate::dialogs::browser_call::call("report-batch-members", || async move { c.notify_members(&project).await.map_err(|e| e.to_string()) })
        });
        match answer {
            Err(e) if crate::dialogs::browser_call::is_busy(&e) => return,
            Ok(list) => self.members = list.members.into_iter().filter_map(|m| m.address.map(|a| (m.account_id, a))).collect(),
            Err(e) => self.error = Some(format!("Project members could not be read ({e}); type an address instead.")),
        }
        self.members_pending = None;
    }
}

impl App {
    pub fn open_report_batches(&mut self) {
        if self.session.is_none() { self.report(Err("Open a project to keep report batches.".into())); return; }
        let mut draft = Draft::new();
        // Select Recipient offers the shared project's members that have a sender address (the same list Issue Notify uses).
        if self.lan.active() {
            let (origin, project) = self.lan.target();
            #[cfg(not(target_arch = "wasm32"))]
            match sam_lan_client::Client::from_env(&origin).map_err(|e| e.to_string()).and_then(|c| ui_blocking!([sam_lan_client::notify::Members] c.notify_members(&project).map_err(|e| e.to_string()))) {
                Ok(list) => draft.members = list.members.into_iter().filter_map(|m| m.address.map(|a| (m.account_id, a))).collect(),
                Err(e) => draft.error = Some(format!("Project members could not be read ({e}); type an address instead.")),
            }
            // The browser asks as a job; the window finishes the list when the server answers.
            #[cfg(target_arch = "wasm32")]
            {
                draft.members_pending = Some(project.clone());
                draft.read_members(&origin, &project);
            }
        }
        self.open_dialog(crate::dialogs::Dialog::ReportBatches { draft: Box::new(draft) });
    }

    pub fn report_batches_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Batch Reports");
        #[cfg(target_arch = "wasm32")]
        if let Some(project) = draft.members_pending.clone() {
            crate::dialogs::browser_call::set_ctx(ui.ctx());
            let origin = self.lan.target().0;
            draft.read_members(&origin, &project);
        }
        let Some(session) = self.session.as_ref() else {
            ui.label(tr("Open a project to keep report batches."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        ui.label(tr("A batch lists saved reports and the people they are meant for. SAM keeps the list; it sends nothing from here."));
        let batches = session.report_batches().clone();
        let reports: Vec<String> = session.report_definitions().keys().cloned().collect();
        let mut load: Option<Option<String>> = None;
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(draft.editing.is_none(), tr("New batch")).clicked() { load = Some(None); }
            for name in batches.keys() {
                if ui.selectable_label(draft.editing.as_deref() == Some(name), word(name)).clicked() { load = Some(Some(name.clone())); }
            }
        });
        if let Some(which) = load {
            draft.editing = which.clone();
            draft.batch = which.as_ref().and_then(|n| batches.get(n).cloned()).unwrap_or_default();
            draft.name = which.unwrap_or_default();
            draft.review = None;
            draft.error = None;
        }
        crate::kit::rule(ui);
        let mut changed = false;
        // Window rule 10 (r18 walk): the batch's fields, its reports and its recipients each in a captioned box (they were
        // loose under title-sized headings, the notes in small type).
        crate::layout::section(ui, "Batch", |ui| crate::layout::form_grid("batch-name-grid").num_columns(2).show(ui, |ui| {
            let l = ui.label(tr("Batch name"));
            changed |= ui.add_enabled(draft.editing.is_none(), egui::TextEdit::singleline(&mut draft.name).desired_width(crate::kit::within(ui, 420.))).labelled_by(l.id).changed();
            ui.end_row();
            let l = ui.label(tr("Description"));
            changed |= ui.add(egui::TextEdit::singleline(&mut draft.batch.description).desired_width(crate::kit::within(ui, 420.))).labelled_by(l.id).changed();
            ui.end_row();
        }));
        crate::layout::section(ui, "Assign Reports", |ui| {
        if reports.is_empty() { ui.label(tr("This project has no saved reports yet. Create one in the Report Wizard.")); }
        crate::layout::table_grid("batch-reports").striped(true).show(ui, |ui| {
            for name in &reports {
                let mut on = draft.batch.reports.contains(name);
                if ui.checkbox(&mut on, word(name)).changed() {
                    if on { draft.batch.reports.push(name.clone()); } else { draft.batch.reports.retain(|r| r != name); }
                    changed = true;
                }
                ui.end_row();
            }
        }).as_grid(ui, "Assign Reports");
        });
        // Assign Recipients: the list, Select Recipient (members) and a typed address.
        let mut remove = None;
        crate::layout::section(ui, "Assign Recipients", |ui| {
        crate::layout::table_grid("batch-recipients").striped(true).min_col_width(170.).show(ui, |ui| {
            crate::theme::strong(ui, tr("Name")); crate::theme::strong(ui, tr("E-Mail address")); ui.end_row();
            if draft.batch.recipients.is_empty() {
                ui.weak(tr("No recipients yet")); ui.label(""); ui.end_row();
            }
            for (i, r) in draft.batch.recipients.iter().enumerate() {
                ui.label(&r.name); ui.label(&r.address);
                if ui.add(crate::kit::cmd("Remove")).on_hover_text(trs(format!("Remove {}", r.address))).clicked() { remove = Some(i); }
                ui.end_row();
            }
        }).as_grid(ui, "Assign Recipients");
            crate::theme::strong(ui, tr("Select Recipient"));
            if draft.members.is_empty() {
                ui.label(tr("No project members are offered here (a standalone workspace has none). Type an address below."));
            }
            let members = draft.members.clone();
            for (name, address) in &members {
                let held = draft.batch.recipients.iter().any(|r| r.address.eq_ignore_ascii_case(address));
                if ui.add_enabled(!held, egui::Button::new(format!("{name}  {address}"))).clicked() {
                    draft.batch.recipients.push(Recipient { address: address.clone(), name: name.clone() });
                    changed = true;
                }
            }
            crate::kit::row(ui, |ui| {
                let l = ui.label(tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut draft.typed_name).desired_width(crate::kit::within(ui, 160.))).labelled_by(l.id);
                let l = ui.label(tr("E-Mail address"));
                ui.add(egui::TextEdit::singleline(&mut draft.typed).desired_width(crate::kit::within(ui, 220.))).labelled_by(l.id);
                if ui.add(crate::kit::cmd("Add recipient")).clicked() {
                    let address = draft.typed.trim().to_owned();
                    match sam_domain::mail_settings::check_address("a recipient address", &address) {
                        Err(e) => draft.error = Some(e),
                        Ok(()) if draft.batch.recipients.iter().any(|r| r.address.eq_ignore_ascii_case(&address)) => draft.error = Some(format!("{address} is already a recipient.")),
                        Ok(()) => {
                            draft.batch.recipients.push(Recipient { address, name: draft.typed_name.trim().to_owned() });
                            draft.typed.clear();
                            draft.typed_name.clear();
                            draft.error = None;
                            changed = true;
                        }
                    }
                }
            });
        });
        if let Some(i) = remove { draft.batch.recipients.remove(i); changed = true; }
        if changed { draft.review = None; }
        if let Some(e) = &draft.error { ui.colored_label(crate::theme::CRITICAL, told(e)); }
        crate::kit::rule(ui);
        let replace = draft.editing.is_some();
        let mut outcome = None;
        let mut close = false;
        if let Some((lines, hash)) = draft.review.clone() {
            crate::theme::strong(ui, tr("Review Batch"));
            for l in &lines { ui.label(l); }
            let (confirm, cancel) = crate::dialogs::footer(ui, "Commit");
            if confirm {
                let result = self.session.as_mut().ok_or_else(|| "No open project".to_owned())
.and_then(|s| s.commit_batch_save(&draft.name, draft.batch.clone(), replace, &hash));
                match result {
                    Ok(()) => { outcome = Some(Ok(format!("Batch “{}” saved. Commit the project to keep it. Nothing was sent.", draft.name))); draft.editing = Some(draft.name.clone()); draft.review = None; draft.error = None; }
                    Err(e) => { draft.error = Some(e); draft.review = None; }
                }
            } else if cancel {
                draft.review = None;
            }
        } else {
            // Window rule 2: the commands in the window's column.
            {
                let ready = !draft.name.trim().is_empty() && !draft.batch.reports.is_empty();
                let need = crate::dialogs::column_text_width(ui, "Delete batch");
                if crate::dialogs::column_button_for(ui, need, |ui: &mut egui::Ui| ui.add_enabled(ready, crate::kit::cmd("Review Batch")).on_disabled_hover_text(tr("Name the batch and tick at least one report first"))).clicked() {
                    match self.session.as_ref().ok_or_else(|| "No open project".to_owned()).and_then(|s| s.preview_batch_save(&draft.name, &draft.batch, replace)) {
                        Ok(review) => { draft.review = Some(review); draft.error = None; }
                        Err(e) => draft.error = Some(e),
                    }
                }
                if let Some(name) = draft.editing.clone() && crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Delete batch")).clicked() {
                    match self.session.as_mut().ok_or_else(|| "No open project".to_owned()).and_then(|s| s.delete_report_batch(&name)) {
                        Ok(()) => { outcome = Some(Ok(format!("Batch “{name}” deleted."))); draft.editing = None; draft.name.clear(); draft.batch = ReportBatch::default(); }
                        Err(e) => draft.error = Some(e),
                    }
                }
                close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
            }
        }
        (close, outcome)
    }
}
