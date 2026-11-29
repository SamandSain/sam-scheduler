//! Activities > Resources tab > Add Role: The standard "Assign Roles" window, the same
//! picker as Assign Resources (assign_picker.rs): Display (Current Project's Roles or all), Search, the Role ID / Role
//! Name grid and Close, Assign, Remove, Replace and Help beside it. Assign asks the activity for the role with the standard
//! default units (one an hour over the Original Duration); SAM stores that as the activity's role demand (hours by
//! the role with no resource chosen yet), one reviewed command like every other role edit. Remove takes this
//! activity's demand for the role off. Assign by Role (a resource under the role) is the Resources by Role window.
use crate::app::App;
use crate::assign_picker::{self, Picker, Row};
use eframe::egui;
use sam_domain::resource_details::{self, RoleRow};

pub(crate) struct AssignRoles {
    activity: String,
    picker: Picker,
    message: Option<Result<String, String>>,
}

/// The roles that can take a new demand on `activity`: it must be an unstarted Task Dependent activity holding no
/// demand or resource link for the role.
pub(crate) fn offered<'a>(doc: &sam_domain::workspace::ProjectDocument, roles: &'a [RoleRow], activity: &str) -> Vec<&'a RoleRow> {
    roles.iter().filter(|r| crate::role_assignment_ui::eligible_activities(doc, r).iter().any(|a| a == activity)).collect()
}

const ROLES_HELP: &str = "Choose a role and click Assign to ask the activity for it, one unit an hour over its Original Duration; change the hours in Enterprise > Roles (Resources tab), and pick a resource for it with Assign by Role. Remove takes this activity's request for the role off. Display chooses between the roles this project already uses and all roles; Search narrows the list by ID or name. A role is offered for an unstarted Task Dependent activity that does not ask for it yet.";

impl App {
    pub(crate) fn open_assign_roles(&mut self, activity: &str) {
        if let Some(s) = &self.session && let Err(e) = resource_details::editable(s.document()) {
            self.report(Err(e));
            return;
        }
        self.assign_roles = Some(AssignRoles { activity: activity.to_owned(), picker: Picker::default(), message: None });
    }

    pub(crate) fn show_assign_roles(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.assign_roles.take() else { return };
        let Some(doc) = self.session.as_ref().map(|s| s.document().clone()) else { return };
        let roles = resource_details::role_rows(&doc).unwrap_or_default();
        let list = offered(&doc, &roles, &w.activity);
        let rows: Vec<Row> = roles.iter()
.map(|r| Row { id: r.id.clone(), name: r.name.clone(), in_project: !r.demands.is_empty() || !r.links.is_empty() })
.collect();
        let selected = w.picker.selected.clone().filter(|s| roles.iter().any(|r| &r.id == s));
        let can_assign = selected.as_ref().is_some_and(|s| list.iter().any(|r| &r.id == s));
        let can_remove = selected.as_ref().is_some_and(|s| roles.iter().any(|r| &r.id == s && r.demands.iter().any(|d| d.activity_id == w.activity)));
        let mut pressed = assign_picker::Pressed::default();
        let modal = crate::theme::Modal::new(egui::Id::new("compat-assign-roles")).show(ctx, |ui| {
            ui.set_min_width(420.);
            crate::theme::heading(ui, "Assign Roles");
            pressed = assign_picker::show(ui, &mut w.picker, "Roles", "Role", &rows, [can_assign, can_remove, false],
                "Replacing an activity's role is not available in SAM: Remove it and Assign another.", ROLES_HELP);
            if let Some(m) = &w.message {
                match m {
                    Ok(t) => ui.label(t),
                    Err(t) => ui.colored_label(crate::theme::CRITICAL, t),
                };
            }
        });
        let close = pressed.close || modal.should_close();
        if pressed.assign && let Some(role) = selected.clone() {
            let hours = doc.input.activities.iter().find(|a| a.id == w.activity).map(|a| a.duration_hours.to_string()).unwrap_or_default();
            let mut draft = crate::role_assignment_ui::DemandDraft::new_demand();
            draft.activity_id.clone_from(&w.activity);
            draft.planned = hours;
            let result = draft.command(&role).and_then(|cmd| self.apply(cmd))
.map(|()| format!("Role {role} is asked for on {}. Review it, then Commit saves it; Undo and Redo are available.", w.activity));
            w.message = Some(result);
        }
        if pressed.remove && let Some(role) = selected {
            let result = self.apply(crate::role_assignment_ui::remove_demand_command(&w.activity, &role))
.map(|()| format!("Role {role} is no longer asked for on {}. Commit saves.", w.activity));
            w.message = Some(result);
        }
        if !close { self.assign_roles = Some(w); }
    }
}
