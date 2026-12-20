//! The App half of the Gantt drag (the drawing and planning moved to sam-ui-kit, so the browser build shares it).
pub use sam_ui_kit::gantt_drag::*;
use crate::app::App;
use eframe::egui;

impl App {
    /// Turn a finished Gantt drag into a staged change: the command goes through `apply`, so a
    /// standalone project opens Review Changes and a shared one reads the server's Preview.
    pub(crate) fn finish_gantt_drag(&mut self, ctx: &egui::Context) {
        let Some(drop) = take_dropped(ctx) else { return };
        let result = (|| {
            let Some(row) = self.rows.items.iter().find(|r| r.id == drop.id && !r.group) else {
                return Err("That activity is no longer shown. Nothing was changed.".to_string());
            };
            let session = self.session.as_ref().ok_or("No project is open. Nothing was changed.")?;
            let subject = subject_of(session.document(), &drop.id, &row.start, &row.finish)?;
            match plan(&subject, drop.grab, drop.days)? {
                None => Ok(None),
                Some(p) => {
                    self.apply(p.command)?;
                    Ok(Some(p.summary))
                }
            }
        })();
        match result {
            Ok(Some(summary)) => self.report(Ok(format!("{summary}."))),
            Ok(None) => {}
            Err(e) => self.report(Err(e)),
        }
    }
}
