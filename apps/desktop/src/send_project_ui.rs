//! File > Send Project... (EXCHANGE-016): an unsent email draft with the open project's XER attached and the project's
//! name as the subject. The rules (draft, subject, attachment, create-only file, mail-program check) are
//! `sam_commands::send_project`; the project documentation. SAM never sends the message: the planner finishes and sends it in
//! the mail program, and cancelling here writes nothing.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_commands::send_project;
use std::path::PathBuf;

#[derive(Debug)]
pub(crate) struct SendProject {
    to: String,
    folder: String,
    export_date: String,
    currency: String,
    how_to_open: bool,
    status: Option<String>,
}

impl SendProject {
    pub(crate) fn new(app: &App) -> Self {
        let folder = app.workspace_path.parent().unwrap_or(std::path::Path::new(".")).display().to_string();
        Self { to: String::new(), folder, export_date: String::new(), currency: String::new(), how_to_open: true, status: None }
    }

    /// Build the draft, save it and hand it to the mail program. Err keeps the window open; a saved draft stays on disk.
    fn create(&mut self, app: &App) -> Result<String, String> {
        let session = app.session.as_ref().ok_or("Open a project first: Send Project needs an open project.")?;
        if app.issue_draft_changed() {
            return Err("Save or discard the issue you are editing before exporting.".into());
        }
        let native = session.document().source_xer.is_none();
        let (date, currency) = (self.export_date.trim(), self.currency.trim());
        let (date, currency) = if native { (Some(date).filter(|d| !d.is_empty()), Some(currency).filter(|c| !c.is_empty())) } else { (None, None) };
        let draft = send_project::build(session, &self.to, date, currency, self.how_to_open)?;
        let id = session.document().input.project.id.clone();
        let path = send_project::write_draft(&PathBuf::from(self.folder.trim()), &id, &draft)?;
        if cfg!(test) {
            // A test build keeps the draft and starts no mail program.
            let message = format!("Email saved at {} (mail program not started).", path.display());
            self.status = Some(message.clone());
            return Ok(message);
        }
        send_project::open_in_mail_program(&path)?;
        let message = format!("Email opened in your mail program with {} ({} bytes) attached, subject \"{}\". Nothing is sent until you send it there. A copy of the email is saved at {}.", draft.attachment_name, draft.attachment_bytes, draft.subject, path.display());
        self.status = Some(message.clone());
        Ok(message)
    }

    pub(crate) fn show(&mut self, app: &App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Send Project");
        let mut outcome = None;
        let Some(session) = app.session.as_ref() else {
            ui.label(tr("Open a project first. Send Project works on the open project."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        ui.label(trs(format!("Project: {} ({})", session.document().name, session.document().input.project.id)));
        ui.label(tr("Creates an email with this project's XER attached and the project name as the subject, and opens it in your mail program. Nothing is sent by SAM."));
        let native = session.document().source_xer.is_none();
        let label = ui.label(tr("To (optional, one address)"));
        ui.add(egui::TextEdit::singleline(&mut self.to)).labelled_by(label.id);
        let label = ui.label(tr("Save the email in this folder"));
        crate::file_picker::path_box(ui, &mut self.folder, crate::file_picker::Kind::Folder, "Save the email in this folder", f32::INFINITY).labelled_by(label.id);
        if native {
            let label = ui.label(tr("Export date (YYYY-MM-DD)"));
            ui.add(crate::date_picker::DateEdit::new(&mut self.export_date, crate::date_picker::Kind::Date).name("Export date (YYYY-MM-DD)")).labelled_by(label.id);
            let label = ui.label(tr("Currency (three capital letters)"));
            ui.add(egui::TextEdit::singleline(&mut self.currency)).labelled_by(label.id);
        }
        ui.checkbox(&mut self.how_to_open, tr("Say in the email how to look at the file without SAM"));
        if let Some(status) = &self.status { ui.label(told(status.as_str())); }
        let mut close = false;
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Create Email"), crate::kit::cmd("Create Email")).clicked() { outcome = Some(self.create(app)); }
            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() { close = true; }
        });
        (close, outcome)
    }
}
