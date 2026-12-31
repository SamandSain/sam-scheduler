//! Role demands in the Roles dialog (EXCHANGE-003-ROLE-ONLY-ASSIGNMENT): hours asked of a role on an
//! activity before any resource is chosen, the record an XER assignment by role without a resource
//! becomes. Add, change, remove and fill a demand here; every change is one `edit_resource_details`
//! command, so it takes the same reviewed route as every other role edit (a local Apply opens the
//! Review Changes window; a shared project previews it on the server first). Schedule, the resource
//! reports and the cost reports ignore a demand: it carries no resource.
use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::theme::*;
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    resource_details::{Edit, Proficiency, Record, RoleDemandLink, RoleRow},
    workspace::ProjectDocument,
};

/// Command that saves (adds or replaces) a role demand.
pub fn save_demand_command(
    activity_id: &str,
    role_id: &str,
    planned_hours: &str,
    remaining_hours: &str,
    minimum_proficiency: Option<Proficiency>,
    replace: bool,
) -> Command {
    Command::EditResourceDetails {
        edit: Edit::Save {
            record: Record::RoleDemand {
                activity_id: activity_id.trim().into(),
                role_id: role_id.trim().into(),
                planned_hours: planned_hours.trim().into(),
                remaining_hours: remaining_hours.trim().into(),
                minimum_proficiency,
                actual_hours: None,
                actual_cost: None,
                actual_start: None,
                actual_finish: None,
            },
            replace,
        },
    }
}
/// Command that removes one role demand.
pub fn remove_demand_command(activity_id: &str, role_id: &str) -> Command {
    Command::EditResourceDetails { edit: Edit::Remove { key: format!("role-demand:{activity_id}:{role_id}") } }
}
/// Command that fills a demand with a resource that holds the role.
pub fn fill_demand_command(activity_id: &str, role_id: &str, resource_id: &str) -> Command {
    Command::EditResourceDetails {
        edit: Edit::FillRoleDemand {
            activity_id: activity_id.into(),
            role_id: role_id.into(),
            resource_id: resource_id.into(),
        },
    }
}

/// Unstarted Task Dependent activities that can take a new demand for this role: not already holding a
/// demand or a resource link for it (the two are alternatives).
pub fn eligible_activities(doc: &ProjectDocument, row: &RoleRow) -> Vec<String> {
    let mut ids: Vec<String> = doc
.input
.activities
.iter()
.filter(|a| a.activity_type == "task_dependent" && a.status == "not_started")
.filter(|a| !row.demands.iter().any(|d| d.activity_id == a.id) && !row.links.iter().any(|l| l.activity_id == a.id))
.map(|a| a.id.clone())
.collect();
    ids.sort();
    ids
}

/// Resources qualified for the role whose proficiency meets the demand's minimum (all when it states none).
/// The command still refuses a resource with no hours on the activity, in plain words.
pub fn fill_candidates(row: &RoleRow, demand: &RoleDemandLink) -> Vec<String> {
    row.qualifications
.iter()
.filter(|q| demand.minimum_proficiency.as_ref().is_none_or(|m| q.proficiency.rank() <= m.rank()))
.map(|q| q.resource_id.clone())
.collect()
}

#[derive(Debug)]
pub struct DemandDraft {
    pub activity_id: String,
    pub planned: String,
    pub remaining: String,
    pub minimum: Option<Proficiency>,
    pub replace: bool,
}
impl DemandDraft {
    pub fn new_demand() -> Self {
        Self { activity_id: String::new(), planned: String::new(), remaining: String::new(), minimum: None, replace: false }
    }
    pub fn from_demand(d: &RoleDemandLink) -> Self {
        Self {
            activity_id: d.activity_id.clone(),
            planned: d.planned_hours.clone(),
            remaining: d.remaining_hours.clone(),
            minimum: d.minimum_proficiency.clone(),
            replace: true,
        }
    }
    /// The command, or the plain-words reason the form is not ready (the shared rules still check the rest).
    pub fn command(&self, role_id: &str) -> Result<Command, String> {
        if self.activity_id.trim().is_empty() {
            return Err("Choose an activity".into());
        }
        if self.planned.trim().is_empty() {
            return Err("Enter the planned hours".into());
        }
        // Remaining hours left blank follow the planned hours (nothing worked on an unstarted activity).
        let remaining = if self.remaining.trim().is_empty() { self.planned.as_str() } else { self.remaining.as_str() };
        Ok(save_demand_command(&self.activity_id, role_id, &self.planned, remaining, self.minimum.clone(), self.replace))
    }
}

#[derive(Debug)]
pub struct FillDraft {
    pub activity_id: String,
    pub resource_id: String,
}

#[derive(Debug, Default)]
pub struct State {
    pub draft: Option<DemandDraft>,
    pub fill: Option<FillDraft>,
}

/// The "Role demand" part of a role's panel in the Roles dialog. A chosen action leaves in `command`.
pub fn demands_section(
    ui: &mut egui::Ui,
    doc: &ProjectDocument,
    row: &RoleRow,
    state: &mut State,
    ok: bool,
    command: &mut Option<Command>,
    error: &mut Option<String>,
) {
    crate::kit::rule(ui);
    crate::theme::strong(ui, trs(format!("Role demand for {} | {}", row.id, row.name)));
    ui.small(tr("Role-only estimates use the primary rate at the project Data Date."));
    let rates = sam_domain::resource_details::read(doc).unwrap_or_default().into_iter().find_map(|record| match record {
        Record::RoleRates { role_id, rates } if role_id == row.id => Some(rates),
        _ => None,
    }).unwrap_or_default();
    for d in &row.demands {
        ui.push_id(("demand", &d.activity_id), |ui| {
            crate::layout::button_strip(ui, |ui| {
                ui.label(trs(format!(
                    "{} | planned {} | remaining {} | minimum {}",
                    d.activity_id,
                    crate::rate_display::units(&d.planned_hours),
                    crate::rate_display::units(&d.remaining_hours),
                    d.minimum_proficiency.as_ref().map_or("none", Proficiency::label)
)));
                if !rates.is_empty() {
                    let estimate = |hours: &str| sam_commands::role_demand_cost(&rates, &doc.input.project.data_date, hours)
.ok().flatten().map_or_else(|| "Unavailable".into(), |m| crate::rate_display::money(&m.currency, &m.amount));
                    ui.label(trs(format!("Estimated cost: planned {}, remaining {}", estimate(&d.planned_hours), estimate(&d.remaining_hours))));
                }
                if ui.add_enabled(ok, egui::Button::new(trs(format!("Change demand {}…", d.activity_id)))).clicked() {
                    state.draft = Some(DemandDraft::from_demand(d));
                    state.fill = None;
                }
                if ui.add_enabled(ok, egui::Button::new(trs(format!("Fill demand {}…", d.activity_id)))).clicked() {
                    state.fill = Some(FillDraft { activity_id: d.activity_id.clone(), resource_id: String::new() });
                    state.draft = None;
                }
                if ui.add_enabled(ok, egui::Button::new(trs(format!("Remove demand {}", d.activity_id)))).clicked() {
                    *command = Some(remove_demand_command(&d.activity_id, &row.id));
                }
            });
        });
    }
    if row.demands.is_empty() {
        ui.label(tr("No activity asks this role for hours."));
    }
    let mut cancel = false;
    if let Some(f) = &mut state.fill {
        match row.demands.iter().find(|d| d.activity_id == f.activity_id) {
            None => cancel = true,
            Some(d) => {
                let candidates = fill_candidates(row, d);
                crate::layout::button_strip(ui, |ui| {
                    ui.label(trs(format!("Fill {} with", f.activity_id)));
                    egui::ComboBox::from_id_salt("role-demand-fill-resource")
.selected_text(told(if f.resource_id.is_empty() { "Choose a resource".to_string() } else { f.resource_id.clone() }))
.show_ui(ui, |ui| {
                            for id in &candidates {
                                ui.selectable_value(&mut f.resource_id, id.clone(), id);
                            }
                        }).response.accessible_name(tr("Resource to fill the demand with"));
                    if crate::dialogs::side_button(ui, ok && !f.resource_id.is_empty(), crate::kit::cmd("Fill demand").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                        *command = Some(fill_demand_command(&f.activity_id, &row.id, &f.resource_id));
                    }
                    if crate::layout::strip_button(ui, "Cancel fill").clicked() {
                        cancel = true;
                    }
                });
                if candidates.is_empty() {
                    ui.small(tr("No resource holds this role at the demand's minimum level; qualify one first."));
                } else {
                    ui.small(tr("The resource must already have hours on the activity. The demand becomes a role link; the link keeps the demand's minimum, or the resource's own level when none is stated."));
                }
            }
        }
    }
    if let Some(d) = &mut state.draft {
        let eligible = eligible_activities(doc, row);
        crate::layout::form_grid("role-demand-fields").show(ui, |ui| {
            ui.label(tr("Activity"));
            if d.replace {
                ui.label(&d.activity_id);
            } else {
                egui::ComboBox::from_id_salt("role-demand-activity")
.selected_text(told(if d.activity_id.is_empty() { "Choose an activity".to_string() } else { d.activity_id.clone() }))
.show_ui(ui, |ui| {
                        for id in &eligible {
                            ui.selectable_value(&mut d.activity_id, id.clone(), id);
                        }
                    }).response.accessible_name(tr("Activity"));
            }
            ui.end_row();
            let l = ui.label(tr("Planned hours"));
            ui.add(egui::TextEdit::singleline(&mut d.planned).cell_width(120.)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tr("Remaining hours"));
            ui.add(egui::TextEdit::singleline(&mut d.remaining).cell_width(120.).hint_text(tr("same as planned"))).labelled_by(l.id);
            ui.end_row();
            ui.label(tr("Minimum proficiency"));
            egui::ComboBox::from_id_salt("role-demand-minimum")
.selected_text(d.minimum.as_ref().map_or("None", Proficiency::label))
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.minimum, None, tr("None"));
                    for level in Proficiency::ALL {
                        let label = level.label();
                        ui.selectable_value(&mut d.minimum, Some(level), told(label));
                    }
                }).response.accessible_name(tr("Minimum proficiency"));
            ui.end_row();
        });
        if !d.replace && eligible.is_empty() {
            ui.small(tr("No unstarted Task Dependent activity is free of a demand or resource link for this role."));
        }
        crate::kit::row(ui, |ui| {
            let label = if d.replace { "Save demand" } else { "Add demand" };
            if ui.add_enabled(ok, crate::kit::cmd(label)).clicked() {
                match d.command(&row.id) {
                    Ok(c) => *command = Some(c),
                    Err(e) => *error = Some(e),
                }
            }
            if ui.add(crate::kit::cmd("Cancel demand")).clicked() {
                cancel = true;
            }
        });
    } else if state.fill.is_none() && ui.add_enabled(ok, crate::kit::cmd("Add Demand…")).clicked() {
        state.draft = Some(DemandDraft::new_demand());
    }
    if cancel {
        state.draft = None;
        state.fill = None;
    }
    if let Some(e) = error {
        ui.colored_label(CRITICAL, told(e.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::resource_details::RoleQualification;

    fn key(c: Command) -> String {
        match c {
            Command::EditResourceDetails { edit: Edit::Remove { key } } => key,
            Command::EditResourceDetails { edit: Edit::Save { record, .. } } => record.key(),
            Command::EditResourceDetails { edit: Edit::FillRoleDemand { activity_id, role_id, .. } } => {
                format!("fill:{activity_id}:{role_id}")
            }
            _ => panic!("not a resource detail edit"),
        }
    }

    #[test]
    fn commands_map_to_the_documented_keys() {
        assert_eq!(key(remove_demand_command("A1000", "WELD")), "role-demand:A1000:WELD");
        assert_eq!(key(fill_demand_command("A1000", "WELD", "L1")), "fill:A1000:WELD");
        let d = DemandDraft { activity_id: "A1000".into(), planned: "16".into(), remaining: "".into(), minimum: None, replace: false };
        assert_eq!(key(d.command("WELD").unwrap()), "role-demand:A1000:WELD");
    }

    #[test]
    fn blank_remaining_follows_planned_and_an_unready_form_says_why() {
        let d = DemandDraft { activity_id: "A1".into(), planned: " 8 ".into(), remaining: " ".into(), minimum: Some(Proficiency::Expert), replace: true };
        match d.command("R").unwrap() {
            Command::EditResourceDetails {
                edit: Edit::Save { record: Record::RoleDemand { planned_hours, remaining_hours, minimum_proficiency, .. }, replace },
            } => {
                assert_eq!((planned_hours.as_str(), remaining_hours.as_str()), ("8", "8"));
                assert_eq!(minimum_proficiency, Some(Proficiency::Expert));
                assert!(replace);
            }
            _ => panic!("expected a role demand save"),
        }
        assert_eq!(DemandDraft::new_demand().command("R").unwrap_err(), "Choose an activity");
        let mut d = DemandDraft::new_demand();
        d.activity_id = "A1".into();
        assert_eq!(d.command("R").unwrap_err(), "Enter the planned hours");
    }

    fn row_with(quals: &[(&str, Proficiency)]) -> RoleRow {
        RoleRow {
            id: "WELD".into(),
            name: "Welder".into(),
            rate_count: 0,
            qualifications: quals
.iter()
.map(|(r, p)| RoleQualification { resource_id: (*r).into(), proficiency: p.clone(), primary: false })
.collect(),
            links: Vec::new(),
            demands: Vec::new(),
            parent_id: None,
            children: Vec::new(),
        }
    }

    #[test]
    fn fill_candidates_respect_the_demands_minimum() {
        let row = row_with(&[("L1", Proficiency::Master), ("L2", Proficiency::Skilled), ("L3", Proficiency::Inexperienced)]);
        let demand = |m: Option<Proficiency>| RoleDemandLink {
            activity_id: "A1".into(),
            planned_hours: "8".into(),
            remaining_hours: "8".into(),
            minimum_proficiency: m,
        };
        assert_eq!(fill_candidates(&row, &demand(None)), ["L1", "L2", "L3"]);
        assert_eq!(fill_candidates(&row, &demand(Some(Proficiency::Skilled))), ["L1", "L2"]);
        assert_eq!(fill_candidates(&row, &demand(Some(Proficiency::Master))), ["L1"]);
    }
}
