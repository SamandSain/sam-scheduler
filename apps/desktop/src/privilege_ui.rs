//! Desktop side of SAM access items (ADMINISTRATION-002 part 3, SAM-only; not global or project security
//! profiles, no parity). Three small things, all fed by `sam_commands::privilege_templates`:
//!
//! * Module gating: in a shared session whose server said what the account's profile holds, the menu and tool
//!   commands of a module the profile hides are unavailable (`allows`). This is a convenience: the server
//!   refuses and redacts regardless, and an older server that sends no access list gates nothing.
//! * The template picker and effects panel on the Profiles page of the SAM Accounts window.
//! * The redaction notice shown in the status bar (`lan.rs::description`) and under a reader's screens.
use crate::menus::{Cmd, Pane};
use eframe::egui;
use sam_commands::privilege_templates::{self as templates, Module, ReaderAccess, TEMPLATES};

/// The module a command belongs to, when a profile can hide it.
pub(crate) fn module_of(cmd: Cmd) -> Option<Module> {
    match cmd {
        Cmd::Go(Pane::Resources, _) | Cmd::AssignmentsWindow | Cmd::AssignResources | Cmd::AssignRoles | Cmd::Roles | Cmd::LevelResources => Some(Module::Resources),
        Cmd::CostAccounts | Cmd::EarnedCost | Cmd::ExpenseReport | Cmd::AdminCategories | Cmd::Finance(_) => Some(Module::Costs),
        _ => None,
    }
}

/// False only when the server said this account's profile hides the command's module.
pub(crate) fn allows(access: Option<&ReaderAccess>, cmd: Cmd) -> bool {
    match (access, module_of(cmd)) {
        (Some(access), Some(module)) => access.sees(module),
        _ => true,
    }
}

/// Why a command is unavailable, for a tooltip or a status line; None when it is available.
pub(crate) fn refusal(access: Option<&ReaderAccess>, cmd: Cmd) -> Option<String> {
    let module = module_of(cmd)?;
    let access = access?;
    if access.sees(module) {
        None
    } else {
        Some(format!("Your profile does not include seeing {}, so {} is not available.", module.hides(), module.name()))
    }
}

/// The ids ticked in a checklist whose boxes follow `catalog`.
pub(crate) fn ticked(catalog: &[(String, String)], checks: &[bool]) -> Vec<String> {
    catalog.iter().zip(checks).filter(|(_, on)| **on).map(|((id, _), _)| id.clone()).collect()
}

/// Tick exactly the template's ids among the catalog the server offered. Returns the words to show about ids the
/// server did not offer (an older server), or None when the template fit entirely.
pub(crate) fn apply_template(template: &templates::Template, catalog: &[(String, String)], checks: &mut [bool]) -> Option<String> {
    let offered: Vec<String> = catalog.iter().map(|(id, _)| id.clone()).collect();
    let applied = templates::apply(template, &offered);
    for ((id, _), on) in catalog.iter().zip(checks.iter_mut()) {
        *on = applied.chosen.contains(id);
    }
    if applied.not_offered.is_empty() {
        None
    } else {
        Some(format!("This server does not offer: {}. They were left out.", applied.not_offered.join(", ")))
    }
}

/// The lines of the effects panel for the ticked ids: what the profile shows, hides and lets an account change,
/// then anything the server would refuse and any combination that leaves the account working blind.
pub(crate) fn effect_lines(ids: &[String]) -> Vec<String> {
    let effects = templates::effects(ids);
    let list = |items: &[&str]| if items.is_empty() { "nothing".to_owned() } else { items.join(", ") };
    let mut lines = vec![
        format!("Shows: {}.", list(&effects.shows)),
        format!("Hides: {}.", list(&effects.hides)),
        format!("Can change: {}.", list(&effects.changes)),
    ];
    lines.extend(templates::problems(ids).into_iter().map(|p| format!("The server will not allow this: {p}")));
    lines.extend(templates::cautions(ids));
    lines
}

/// The template picker and effects panel under the Profiles page's checkboxes. `selected` is the picked template
/// index (None before a pick) and `note` keeps the last "not offered" words.
pub(crate) fn picker(ui: &mut egui::Ui, catalog: &[(String, String)], checks: &mut [bool], selected: &mut Option<usize>, note: &mut Option<String>) {
    egui::ComboBox::from_label("Start from template")
.selected_text(selected.map_or("Choose a template", |i| TEMPLATES[i].name))
.show_ui(ui, |ui| {
            for (index, template) in TEMPLATES.iter().enumerate() {
                if ui.selectable_label(*selected == Some(index), template.name).clicked() {
                    *selected = Some(index);
                    *note = apply_template(template, catalog, checks);
                }
            }
        });
    if let Some(index) = *selected {
        ui.label(TEMPLATES[index].purpose);
    }
    if let Some(note) = note.as_ref() {
        ui.label(note.as_str());
    }
}

pub(crate) fn effects_panel(ui: &mut egui::Ui, catalog: &[(String, String)], checks: &[bool]) {
    crate::kit::rule(ui);
    ui.label("What this profile gives an account");
    for line in effect_lines(&ticked(catalog, checks)) {
        ui.label(line);
    }
}

/// The page of what stays unbuilt, shown at the foot of the Profiles page so an administrator is not left to assume
/// The standard global profiles, superusers or an audit log exist.
pub(crate) fn not_built_lines() -> Vec<String> {
    std::iter::once("Not part of SAM security profiles:".to_owned())
.chain(templates::NOT_BUILT.iter().map(|line| format!("  {line}")))
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Vec<(String, String)> {
        ["view", "edit_activities", "edit_costs", "see_costs", "see_resources"].iter().map(|id| ((*id).to_owned(), (*id).to_owned())).collect()
    }

    #[test]
    fn a_hidden_module_removes_its_commands_and_nothing_else() {
        let access = ReaderAccess::from_headers("view,edit_activities,see_costs", None).unwrap();
        assert!(!allows(Some(&access), Cmd::Go(Pane::Resources, true)));
        assert!(!allows(Some(&access), Cmd::AssignResources));
        assert!(allows(Some(&access), Cmd::Finance(0)) && allows(Some(&access), Cmd::CostAccounts));
        assert!(allows(Some(&access), Cmd::Go(Pane::Activities, false)) && allows(Some(&access), Cmd::Refresh));
        assert!(refusal(Some(&access), Cmd::Roles).unwrap().contains("resources, their assignments and details"));
        assert!(refusal(Some(&access), Cmd::Finance(1)).is_none());
    }

    #[test]
    fn no_access_information_gates_nothing() {
        assert!(allows(None, Cmd::Go(Pane::Resources, true)) && allows(None, Cmd::Finance(0)));
        assert!(refusal(None, Cmd::Roles).is_none());
    }

    #[test]
    fn a_template_ticks_what_the_server_offered_and_says_what_it_lacks() {
        let catalog = catalog();
        let mut checks = vec![true; catalog.len()];
        let note = apply_template(templates::template("scheduler").unwrap(), &catalog, &mut checks).unwrap();
        assert_eq!(ticked(&catalog, &checks), vec!["view", "edit_activities", "see_resources"]);
        assert!(note.contains("schedule") && note.contains("edit_baselines"));
        let mut checks = vec![false; catalog.len()];
        assert!(apply_template(templates::template("cost_controller").unwrap(), &catalog, &mut checks).is_some());
        assert_eq!(ticked(&catalog, &checks), vec!["view", "edit_costs", "see_costs", "see_resources"]);
    }

    #[test]
    fn effect_lines_name_refusals_and_blind_combinations() {
        let lines = effect_lines(&["edit_costs".to_owned()]);
        assert!(lines.iter().any(|l| l == "Shows: nothing."));
        assert!(lines.iter().any(|l| l.starts_with("The server will not allow this: A profile must include view")));
        assert!(lines.iter().any(|l| l.contains("Can edit costs and finance but not see them")));
        assert!(not_built_lines().iter().any(|l| l.contains("Per-field privileges")));
    }
}
