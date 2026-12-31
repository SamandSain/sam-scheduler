//! Assign > Resources by Role: The standard "Assign Resources by Role" for the selected activity. Pick a role and
//! the window lists the resources qualified for it (Resource ID, Resource Name, Proficiency, Primary Role, and whether
//! the resource already works on the activity); Assign puts the chosen resource on the activity under that role. A
//! resource not yet on the activity gets its assignment first (the Planned Hours box), then the role link, as two
//! reviewed commands that stage together; a role demand the activity holds for the role is filled instead, because the
//! demand and a link are alternatives. Nothing here writes outside the reviewed resource-detail route.
use crate::lang::{told, tr, trs};
use crate::{app::App, grid_role::GridRole};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    assignments::ResourceAssignment,
    resource_details::{self, Edit, Proficiency, Record, RoleRow},
    workspace::{ProjectDocument, ResourceType},
};

/// The open window: the activity, the chosen role and resource, the hours for a new assignment and any refusal.
pub(crate) struct ByRole {
    activity: String,
    role: Option<String>,
    resource: Option<String>,
    hours: String,
    message: Option<Result<String, String>>,
}

impl ByRole {
    /// The chosen role and resource (headless checks).
    #[cfg(test)]
    pub(crate) fn chosen(&self) -> (Option<&str>, Option<&str>) {
        (self.role.as_deref(), self.resource.as_deref())
    }
}

/// Roles listed at once (the Roles dialog manages the rest).
const MAX_ROLE_ROWS: usize = 40;

/// One resource the chosen role offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub resource_id: String,
    pub name: String,
    pub proficiency: Proficiency,
    pub primary: bool,
    /// Already has hours on the activity.
    pub assigned: bool,
    /// Already linked to the activity under this role.
    pub linked: bool,
}

pub(crate) fn proficiency_label(p: &Proficiency) -> &'static str {
    p.label()
}

/// The Labor and Nonlabor resources qualified for `role`, best proficiency first, then by ID.
pub(crate) fn candidates(doc: &ProjectDocument, role: &RoleRow, activity: &str) -> Vec<Candidate> {
    let on_activity: Vec<String> = doc.input.activities.iter().find(|a| a.id == activity)
.map(|a| a.resources.iter().filter_map(|v| ResourceAssignment::read(v).ok()).map(|r| r.resource_id).collect())
.unwrap_or_default();
    let mut out: Vec<Candidate> = role.qualifications.iter().filter_map(|q| {
        let r = doc.resource_directory.iter().find(|r| r.id == q.resource_id)?;
        if r.resource_type == ResourceType::Material { return None; }
        Some(Candidate {
            resource_id: r.id.clone(),
            name: r.name.clone(),
            proficiency: q.proficiency.clone(),
            primary: q.primary,
            assigned: on_activity.contains(&r.id),
            linked: role.links.iter().any(|l| l.activity_id == activity && l.resource_id == r.id),
        })
    }).collect();
    out.sort_by(|a, b| (a.proficiency.rank(), &a.resource_id).cmp(&(b.proficiency.rank(), &b.resource_id)));
    out
}

/// The commands that put `resource` on `activity` under `role`: a new assignment when the resource has no hours there,
/// then a fill of the role's demand when the activity holds one, otherwise a role link.
pub(crate) fn assign_commands(role: &RoleRow, activity: &str, c: &Candidate, hours: &str) -> Result<Vec<Command>, String> {
    let mut out = Vec::new();
    if !c.assigned {
        let h = hours.trim();
        if h.is_empty() {
            return Err("Enter the planned hours for the new assignment".into());
        }
        out.push(Command::AddResourceAssignment {
            activity_id: activity.into(), resource_id: c.resource_id.clone(),
            planned_units_hours: h.into(), remaining_units_hours: h.into(),
        });
    }
    if role.demands.iter().any(|d| d.activity_id == activity) {
        out.push(Command::EditResourceDetails {
            edit: Edit::FillRoleDemand { activity_id: activity.into(), role_id: role.id.clone(), resource_id: c.resource_id.clone() },
        });
    } else {
        out.push(Command::EditResourceDetails {
            edit: Edit::Save {
                record: Record::RoleAssignment {
                    activity_id: activity.into(), role_id: role.id.clone(), resource_id: c.resource_id.clone(),
                    minimum_proficiency: c.proficiency.clone(),
                },
                replace: false,
            },
        });
    }
    Ok(out)
}

impl App {
    /// Assign > Resources by Role (the activity right-click Assign list, the Assign toolbar's Resources by Role).
    pub(crate) fn open_resources_by_role(&mut self) {
        let Some(activity) = self.selected_activities.iter().next().cloned().or_else(|| Some(self.selected.clone()).filter(|s| !s.is_empty())) else {
            self.report(Err("Select an activity first.".into()));
            return;
        };
        if let Some(s) = &self.session && let Err(e) = resource_details::editable(s.document()) {
            self.report(Err(e));
            return;
        }
        self.resources_by_role = Some(ByRole { activity, role: None, resource: None, hours: "8".into(), message: None });
    }

    /// Draws Resources by Role while it is open (called once a frame).
    pub(crate) fn show_resources_by_role(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.resources_by_role.take() else { return };
        let Some(doc) = self.session.as_ref().map(|s| s.document().clone()) else { return };
        let roles = resource_details::role_rows(&doc).unwrap_or_default();
        let role = w.role.as_ref().and_then(|id| roles.iter().find(|r| &r.id == id)).cloned();
        let list = role.as_ref().map(|r| candidates(&doc, r, &w.activity)).unwrap_or_default();
        let (mut close, mut assign) = (false, false);
        let modal = crate::theme::Modal::new(egui::Id::new("compat-resources-by-role")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 680.);
            crate::theme::heading(ui, "Assign Resources by Role");
            ui.label(trs(format!("Activity {}", w.activity)));
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    crate::kit::set_width(ui, 260.);
                    crate::theme::strong(ui, tr("Roles"));
                    crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_min_width(ui, 240.);
                    ui.set_min_height(120.);
                        for r in roles.iter().take(MAX_ROLE_ROWS) {
                            let resp = crate::file_grid::row(ui, w.role.as_deref() == Some(&r.id), format!("{}  {}", r.id, r.name));
                            if resp.clicked() {
                                w.role = Some(r.id.clone());
                                w.resource = None;
                                w.message = None;
                                ui.ctx().request_repaint();
                            }
                        }
                        if roles.is_empty() { ui.label(tr("The project has no roles. Add them in Enterprise > Roles.")); }
                    });
                });
                // A vertical separator in a top-aligned row fills the height the window offers, which stretched a dialog past the
                // screen: a gap instead.
                ui.add_space(crate::layout::SP_LG);
                ui.vertical(|ui| {
                    crate::theme::strong(ui, tr("Resources with the role"));
                    crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.set_min_height(120.);
                    crate::layout::table_grid("by-role-resources").striped(true).num_columns(5).show(ui, |ui| {
                        for t in ["Resource ID", "Resource Name", "Proficiency", "Primary Role", "On Activity"] { crate::theme::strong(ui, told(t)); }
                        ui.end_row();
                        for c in &list {
                            if crate::file_grid::cell(ui, w.resource.as_deref() == Some(&c.resource_id), &c.resource_id).clicked() {
                                w.resource = Some(c.resource_id.clone());
                                w.message = None;
                                ui.ctx().request_repaint();
                            }
                            ui.label(&c.name);
                            ui.label(told(proficiency_label(&c.proficiency)));
                            ui.label(if c.primary { tr("Yes") } else { "" });
                            ui.label(if c.linked { tr("Linked") } else if c.assigned { tr("Assigned") } else { "" });
                            ui.end_row();
                        }
                    }).as_grid(ui, "Resources by Role");
                    if role.is_some() && list.is_empty() { ui.label(tr("No Labor or Nonlabor resource is qualified for this role.")); }
                    if role.is_none() { ui.label(tr("Select a role.")); }
                    });
                });
            });
            let chosen = w.resource.as_ref().and_then(|id| list.iter().find(|c| &c.resource_id == id));
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Planned Hours (new assignment)"));
                ui.add_enabled(chosen.is_some_and(|c| !c.assigned), egui::TextEdit::singleline(&mut w.hours).desired_width(crate::layout::W_SHORT)).labelled_by(caption.id);
            });
            if let Some(m) = &w.message {
                match m {
                    Ok(t) => ui.label(told(t)),
                    Err(t) => ui.colored_label(crate::theme::CRITICAL, told(t)),
                };
            }
            crate::kit::rule(ui);
            crate::kit::row(ui, |ui| {
                assign = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Assign"), |ui: &mut eframe::egui::Ui| ui.add_enabled(chosen.is_some_and(|c| !c.linked), crate::kit::cmd("Assign"))).clicked();
                close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
            });
        });
        close |= crate::kit::dismissed(&modal);
        if assign && let (Some(r), Some(c)) = (role.as_ref(), w.resource.as_ref().and_then(|id| list.iter().find(|c| &c.resource_id == id))) {
            let result = assign_commands(r, &w.activity, c, &w.hours).and_then(|cmds| {
                let total = cmds.len();
                for (i, cmd) in cmds.into_iter().enumerate() {
                    self.apply(cmd)?;
                    // A reviewed command waits in Review Changes; the next one is checked against the reviewed
                    // state, so it is sent by pressing Assign again once the first is applied.
                    if self.review_staged.is_some() && i + 1 < total {
                        return Ok(format!("{} is ready on {}. Apply it in Review Changes, then press Assign again to link role {}.", c.resource_id, w.activity, r.id));
                    }
                }
                Ok(format!("{} is assigned to {} as {}. Review it, then Commit saves it; Undo and Redo are available.", c.resource_id, w.activity, r.id))
            });
            w.message = Some(result);
        }
        if !close { self.resources_by_role = Some(w); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::resource_details::{RoleDemandLink, RoleQualification};

    fn role(demand: bool) -> RoleRow {
        RoleRow {
            id: "WELD".into(), name: "Welder".into(), parent_id: None, children: vec![], rate_count: 0,
            qualifications: vec![RoleQualification { resource_id: "R1".into(), proficiency: Proficiency::Skilled, primary: true }],
            links: vec![],
            demands: if demand { vec![RoleDemandLink { activity_id: "A1".into(), planned_hours: "8".into(), remaining_hours: "8".into(), minimum_proficiency: None }] } else { vec![] },
        }
    }
    fn cand(assigned: bool) -> Candidate {
        Candidate { resource_id: "R1".into(), name: "Rae".into(), proficiency: Proficiency::Skilled, primary: true, assigned, linked: false }
    }

    #[test]
    fn a_new_resource_gets_its_assignment_then_the_role_link() {
        let cmds = assign_commands(&role(false), "A1", &cand(false), "16").unwrap();
        assert_eq!(cmds.len(), 2);
        assert!(matches!(&cmds[0], Command::AddResourceAssignment { planned_units_hours, .. } if planned_units_hours == "16"));
        assert!(matches!(&cmds[1], Command::EditResourceDetails { edit: Edit::Save { record: Record::RoleAssignment { role_id, .. }, .. } } if role_id == "WELD"));
    }

    #[test]
    fn an_assigned_resource_needs_only_the_link_and_a_demand_is_filled_not_linked() {
        assert_eq!(assign_commands(&role(false), "A1", &cand(true), "").unwrap().len(), 1);
        let filled = assign_commands(&role(true), "A1", &cand(true), "").unwrap();
        assert!(matches!(&filled[0], Command::EditResourceDetails { edit: Edit::FillRoleDemand { .. } }));
        assert!(assign_commands(&role(false), "A1", &cand(false), " ").is_err(), "a new assignment needs hours");
    }
}
