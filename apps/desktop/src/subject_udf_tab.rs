//! The "User Defined Fields" details tab of the Resources, Resource Assignments, Risks and Project Issues windows (
//! gapsF2b: one grid with User Defined Field, Data Type and Value columns, then a "Customize User Defined Fields" button
//! and a "Hide empty rows" check box under it). Values are edited through the reviewed field drafts of
//! udf_ui.rs, in the same dialog the Subject Area picker opens (one command, `EditSubjectUdfs`), so the tab adds no
//! second save route.
use crate::lang::{told, tr, trs};
use crate::{app::App, dialogs::Dialog, udf_ui};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_domain::{
    subject_udf::{Fields, Subject},
    workspace::ProjectDocument,
};

impl App {
    /// Draw the tab for one subject (`subject_id` as `sam_domain::subject_udf::subjects` names it).
    pub(crate) fn subject_udf_tab(&mut self, ui: &mut egui::Ui, subject: Subject, subject_id: &str) {
        let Some(s) = &self.session else { return };
        let doc: &ProjectDocument = s.document();
        let hide_key = ui.make_persistent_id(("subject-udf-hide-empty", subject.label()));
        let mut hide: bool = ui.data_mut(|d| d.get_temp::<bool>(hide_key)).unwrap_or(false);
        let mut open_manager = false;
        let mut open_value: Option<String> = None;
        match Fields::read(doc) {
            Err(e) => {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
            Ok(fields) => {
                let definitions: Vec<_> = fields.definitions.iter().filter(|d| d.subject == subject).collect();
                ui.add_enabled_ui(!subject_id.is_empty(), |ui| {
crate::layout::table_grid(("subject-udf-rows", subject.label())).num_columns(4).striped(true).min_col_width(140.).show(ui, |ui| {
                        for head in ["User Defined Field", "Data Type", "Value"] {
                            crate::theme::strong(ui, head);
                        }
                        ui.end_row();
                        for d in definitions {
                            let value = fields.values.iter().find(|v| v.subject == subject && v.subject_id == subject_id && v.field_id == d.id);
                            if hide && value.is_none() {
                                continue;
                            }
                            ui.label(&d.name);
                            ui.label(told(udf_ui::type_name(d.data_type)));
                            ui.label(value.map_or("", |v| v.value.as_str()));
                            // SAM's own: the value is edited in the reviewed field draft (edits the cell in place).
                            if !subject_id.is_empty() && ui.small_button(trs(format!("Edit {}", d.name))).clicked() {
                                open_value = Some(d.id.clone());
                            }
                            ui.end_row();
                        }
                    }).as_grid(ui, "User Defined Fields");
});
            }
        }
        crate::kit::row(ui, |ui| {
            if ui.add(crate::kit::cmd("Customize User Defined Fields")).clicked() {
                open_manager = true;
            }
            ui.add_space(60.);
            ui.checkbox(&mut hide, tr("Hide empty rows"));
        });
        ui.data_mut(|d| d.insert_temp(hide_key, hide));
        if open_manager || open_value.is_some() {
            let mut manager = crate::activity_udf_ui::Manager::default();
            manager.subject.area = udf_ui::Area::Subject(subject);
            manager.subject.selected = subject_id.to_owned();
            let draft = match (open_value, &self.session) {
                (Some(field), Some(s)) => Some(udf_ui::Draft::value(s, subject, subject_id, &field, false)),
                _ => None,
            };
            match draft {
                Some(Ok(draft)) => manager.subject.draft = Some(draft),
                Some(Err(e)) => {
                    self.report(Err(e));
                    return;
                }
                None => {}
            }
            self.open_dialog(Dialog::ActivityFields { manager: Box::new(manager) });
        }
    }
}
