//! Activity Details > Risks: The standard tab lists the risks assigned to the selected activity (Risk ID, Risk
//! Name, Risk Category, Risk Type, Risk Status, Risk Owner) with Assign and Remove under the list. SAM keeps a
//! risk's activity links in its own register (`ProjectRisk::activity_ids`), so the tab reads them from there and
//! assigns or removes through the same reviewed SaveRisk command the Project Risks window uses.
use crate::lang::{told, tr};
use crate::app::App;
use eframe::egui;
use sam_commands::Command;
use sam_domain::{risk, workspace::ProjectDocument};

impl App {
    pub(crate) fn risks_details(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity_id: &str) {
        let records = match risk::risks_of(doc) {
            Ok(records) => records,
            Err(error) => {
                ui.colored_label(crate::theme::CRITICAL, told(error));
                return;
            }
        };
        let editable = self.can_edit_project();
        let pick_key = egui::Id::new(("activity-risk-pick", activity_id));
        let mut picked: Option<String> = ui.data(|d| d.get_temp::<String>(pick_key));
        if picked.as_ref().is_some_and(|id| !records.iter().any(|r| &r.id == id && r.activity_ids.iter().any(|a| a == activity_id))) {
            picked = None;
        }
        let owner_name = |id: &Option<String>| {
            id.as_ref()
.map(|id| doc.resource_directory.iter().find(|r| &r.id == id).map_or(id.clone(), |r| r.name.clone()))
.unwrap_or_default()
        };
        let mut change: Option<(risk::ProjectRisk, bool)> = None;
        crate::kit::tab_table(ui, "activity-risks", "Risks", &["Risk ID", "Risk Name", "Risk Category", "Risk Type", "Risk Status", "Risk Owner"], 110., |ui| {
            for r in records.iter().filter(|r| r.activity_ids.iter().any(|a| a == activity_id)) {
                let on = picked.as_ref() == Some(&r.id);
                if crate::file_grid::cell(ui, on, &r.id).clicked() {
                    picked = Some(r.id.clone());
                }
                ui.label(&r.name);
                ui.label(r.category.as_deref().unwrap_or(""));
                ui.label(r.compat.as_ref().and_then(|p| p.mapped.get("risk_type")).map(String::as_str).unwrap_or(""));
                ui.label(told(r.status.label()));
                ui.label(owner_name(&r.owner_resource_id));
                ui.end_row();
            }
        });
        let open: Vec<&risk::ProjectRisk> = records.iter().filter(|r| !r.activity_ids.iter().any(|a| a == activity_id)).collect();
        crate::kit::row(ui, |ui| {
            ui.add_enabled_ui(editable && !open.is_empty(), |ui| {
                ui.menu_button(tr("Assign"), |ui| {
                    for r in &open {
                        if ui.button(format!("{}  {}", r.id, r.name)).clicked() {
                            let mut next = (*r).clone();
                            next.activity_ids.push(activity_id.to_owned());
                            change = Some((next, true));
                            ui.close();
                        }
                    }
                });
            });
            let selected = picked.as_ref().and_then(|id| records.iter().find(|r| &r.id == id));
            if ui.add_enabled(editable && selected.is_some(), crate::kit::cmd("Remove")).on_hover_text(tr("Unassign the picked risk from the activity")).clicked() {
                if let Some(r) = selected {
                    let mut next = r.clone();
                    next.activity_ids.retain(|a| a != activity_id);
                    change = Some((next, false));
                }
            }
        });
        match &picked {
            Some(id) => { ui.data_mut(|d| d.insert_temp(pick_key, id.clone())); }
            None => { ui.data_mut(|d| d.remove::<String>(pick_key)); }
        }
        if let Some((risk, assigned)) = change {
            let id = risk.id.clone();
            let result = self.apply(Command::SaveRisk { risk, replace: true });
            let verb = if assigned { "assigned to" } else { "removed from" };
            self.report(result.map(|()| format!("Risk {id} {verb} {activity_id}.")));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::menus::{Body, ACTIVITY_TABS};

    #[test]
    fn the_activity_details_tabs_follow_reference_order_then_sams_own() {
        let captions: Vec<&str> = ACTIVITY_TABS.iter().map(|t| t.caption).collect();
        assert_eq!(
            captions,
            ["General", "Status", "Resources", "Codes", "Relationships", "Notebook", "Steps", "Feedback", "WPs & Docs", "Risks", "Expenses", "Summary", "User Defined Fields", "Discussion", "Changes"]
);
    }

    #[test]
    fn every_body_has_one_tab_and_the_risks_tab_is_there() {
        let mut bodies: Vec<String> = ACTIVITY_TABS.iter().map(|t| format!("{:?}", t.body)).collect();
        let total = bodies.len();
        bodies.sort();
        bodies.dedup();
        assert_eq!(bodies.len(), total, "no body appears on two tabs");
        assert!(ACTIVITY_TABS.iter().any(|t| t.body == Body::Risks && t.caption == "Risks"));
        assert!(ACTIVITY_TABS.iter().any(|t| t.body == Body::Documents && t.caption == "WPs & Docs"));
    }
}
