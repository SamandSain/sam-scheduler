use crate::lang::{told, tr, trs};
use eframe::egui;
use sam_storage::{
    Workspace,
    connection_settings::{CERTIFICATE_PIN_WARNING, Preview, Settings},
};
use std::path::PathBuf;

#[derive(Debug)]
pub(crate) struct ConnectionSettings {
    workspace: PathBuf,
    draft: String,
    pin: String,
    preview: Option<Preview>,
}

impl ConnectionSettings {
    pub(crate) fn new(workspace: PathBuf) -> Result<Self, String> {
        let saved = Workspace::open_read_only(&workspace)?.connection_settings()?;
        let draft = saved.read_timeout_seconds.map_or_else(String::new, |seconds| seconds.to_string());
        let pin = saved.trusted_certificate.map_or_else(String::new, |pin| pin.hex());
        Ok(Self {
            workspace,
            draft,
            pin,
            preview: None,
        })
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Database Connection Settings");
        ui.label(self.workspace.display().to_string());
        ui.small(tr("Open Enterprise database uses this workspace setting as the default for SQL Server reads."));
        let mut outcome = None;
        if let Some(preview) = &self.preview {
            ui.label(trs(format!(
                "Read Timeout  {} → {}",
                preview.before.read_timeout_label(),
                preview.after.read_timeout_label()
)));
            ui.label(trs(format!(
                "Certificate pin  {} → {}",
                preview.before.certificate_pin_label(),
                preview.after.certificate_pin_label()
)));
            if preview.after.trusted_certificate.is_some() {
                ui.colored_label(ui.visuals().warn_fg_color, told(CERTIFICATE_PIN_WARNING));
            }
            if ui.add(crate::kit::cmd("Commit")).clicked() {
                outcome = Some((|| {
                    let settings = Workspace::open(&self.workspace)?
.commit_connection_settings(preview, &preview.digest()?)?;
                    Ok(format!(
                        "Read Timeout saved. {}",
                        settings.read_timeout_label()
))
                })());
            }
            if ui.add(crate::kit::cmd("Back")).clicked() {
                self.preview = None;
            }
        } else {
            let label = ui.label(tr("Read Timeout (seconds)"));
            ui.add(egui::TextEdit::singleline(&mut self.draft).hint_text(tr("Profile default")))
.labelled_by(label.id);
            let pin_label = ui.label(tr("SQL Server certificate fingerprint (optional)"));
            ui.add(egui::TextEdit::singleline(&mut self.pin).hint_text(tr("Off: the system trust store decides")))
.labelled_by(pin_label.id);
            if !self.pin.trim().is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, told(CERTIFICATE_PIN_WARNING));
            }
            if ui.add(crate::kit::cmd("Preview")).clicked() {
                match self.preview() {
                    Ok(preview) => self.preview = Some(preview),
                    Err(error) => outcome = Some(Err(error)),
                }
            }
        }
        (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), outcome)
    }

    fn preview(&self) -> Result<Preview, String> {
        Workspace::open_read_only(&self.workspace)?
.preview_connection_settings(Settings::parse_read_timeout(&self.draft)?.with_certificate_pin(&self.pin)?)
    }
}
