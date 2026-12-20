//! The App half of the Gantt link (the drawing and planning moved to sam-ui-kit, so the browser build shares it).
pub use sam_ui_kit::gantt_link::*;
use crate::app::App;
use eframe::egui;
use sam_commands::Command;

impl App {
    /// After the frame: a finished link drag becomes a staged change, a double-clicked line opens Edit Relationship, and
    /// gathered wheel zoom runs View > Zoom In / Zoom Out.
    pub(crate) fn finish_gantt_link(&mut self, ctx: &egui::Context) {
        if let Some((predecessor, successor)) = ctx.data_mut(|d| {
            let v = d.get_temp::<(String, String)>(line_key());
            d.remove_temp::<(String, String)>(line_key());
            v
        }) {
            self.open_relationship_dialog(&predecessor, &successor, true);
        }
        let steps = ctx.data_mut(|d| {
            let v = d.get_temp::<i32>(zoom_key().with("steps")).unwrap_or(0);
            d.remove_temp::<i32>(zoom_key().with("steps"));
            v
        });
        for _ in 0..steps.unsigned_abs().min(4) {
            self.run(if steps > 0 { crate::menus::Cmd::ZoomIn } else { crate::menus::Cmd::ZoomOut }, ctx);
        }
        let Some((from, from_end, to, to_end)) = ctx.data_mut(|d| {
            let v = d.get_temp::<(String, End, String, End)>(done_key());
            d.remove_temp::<(String, End, String, End)>(done_key());
            v
        }) else {
            return;
        };
        let kind = relationship_type(from_end, to_end);
        let command = Command::AddRelationship { predecessor: from.clone(), successor: to.clone(), relationship_type: kind.into(), lag_hours: 0 };
        match self.apply(command) {
            Ok(_) => self.report(Ok(format!("{from} linked to {to}, {}.", words(kind)))),
            Err(e) => self.report(Err(e)),
        }
    }
}
