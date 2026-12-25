//! (or Roles) button that also offers all of them, a Search box, the ID / Name grid, and beside it, top to bottom,
//! Close, Assign, Remove, Replace and Help. The standard behaviour draws the side buttons as icons; SAM draws them with its own look.
//! Assign adds the selected resource to the activity at once with the standard default units (one unit an hour over the
//! Original Duration), and the window stays open for the next one; Remove takes an assigned one off. Every change is
//! the same reviewed command the Resources tab sends.
use crate::lang::{told, tr, trs};
use crate::{app::App, grid_role::GridRole};
use eframe::egui;
use sam_domain::{assignments::ResourceAssignment, workspace::ResourceType};
use std::collections::BTreeSet;

/// Which rows the Display button shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Those the open project already uses (the standard default).
    #[default]
    CurrentProject,
    All,
}

/// The picker's own state: the Display choice, the Search text, the selected row and whether Help is shown.
#[derive(Debug, Default)]
pub(crate) struct Picker {
    pub scope: Scope,
    pub search: String,
    pub selected: Option<String>,
    /// The row chosen just before `selected`: Replace reads it as the assignment to swap out.
    pub previous: Option<String>,
    pub help: bool,
}

/// One row of the grid; `in_project` decides whether "Current Project's" shows it.
pub(crate) struct Row {
    pub id: String,
    pub name: String,
    pub in_project: bool,
}

/// The side buttons pressed this frame.
#[derive(Debug, Default)]
pub(crate) struct Pressed {
    pub close: bool,
    pub assign: bool,
    pub remove: bool,
    pub replace: bool,
}

/// The rows the Display choice and the Search text leave, in `rows` order.
pub(crate) fn visible<'a>(rows: &'a [Row], scope: Scope, search: &str) -> Vec<&'a Row> {
    let needle = search.trim().to_lowercase();
    rows.iter()
.filter(|r| scope == Scope::All || r.in_project)
.filter(|r| needle.is_empty() || r.id.to_lowercase().contains(&needle) || r.name.to_lowercase().contains(&needle))
.collect()
}

/// The standard Display menu over an Assign window's list: Columns, Table Font
/// and Row..., Filter By (Current Project's / All, which the caption names), Group and Sort By, Expand All and Collapse
/// All. SAM's picker lists ID and Name only and keeps one table font and order, so those items say so; Expand All and
pub(crate) fn display_menu(ui: &mut egui::Ui, p: &mut Picker, noun: &str, one: &str) {
    let caption = display_caption(p, noun);
    crate::kit::display_menu(ui, &caption, |ui| display_items(ui, p, noun, one));
}

/// The Display bar's caption: the rows it shows.
fn display_caption(p: &Picker, noun: &str) -> String {
    match p.scope {
        Scope::CurrentProject => format!("Display: Current Project's {noun}"),
        Scope::All => format!("Display: All {noun}"),
    }
}

/// The Display menu's items.
fn display_items(ui: &mut egui::Ui, p: &mut Picker, noun: &str, one: &str) {
    ui.menu_button(tr("Columns"), |ui| {
        for column in [format!("{one} ID"), format!("{one} Name")] {
            let mut on = true;
            ui.add_enabled(false, egui::Checkbox::new(&mut on, column)).on_disabled_hover_text(tr("SAM's Assign windows list these two columns."));
        }
    });
    ui.add_enabled(false, crate::kit::cmd("Table Font and Row...")).on_disabled_hover_text(tr("SAM's lists keep one font and row height."));
    crate::kit::rule(ui);
    ui.menu_button(tr("Filter By"), |ui| {
        for (scope, label) in [(Scope::CurrentProject, format!("Current Project's {noun}")), (Scope::All, format!("All {noun}"))] {
            if ui.selectable_label(p.scope == scope, told(label)).clicked() {
                p.scope = scope;
                ui.close();
            }
        }
    });
    ui.menu_button(tr("Group and Sort By"), |ui| {
        ui.add_enabled(false, crate::kit::cmd("Default")).on_disabled_hover_text(tr("SAM lists them by ID."));
    });
    crate::kit::rule(ui);
    let flat = "SAM lists them in one level: nothing to expand or collapse";
    ui.add_enabled(false, crate::kit::cmd("Expand All").shortcut_text(crate::menus::key_label("Ctrl+Num +"))).on_disabled_hover_text(flat);
    ui.add_enabled(false, crate::kit::cmd("Collapse All").shortcut_text(crate::menus::key_label("Ctrl+Num -"))).on_disabled_hover_text(flat);
}

/// Draws the picker: `noun` is "Resources" or "Roles", `one` "Resource" or "Role"; `enabled` is Assign, Remove and
/// Replace; `help` is SAM's own text for the Help button.
pub(crate) fn show(ui: &mut egui::Ui, p: &mut Picker, noun: &str, one: &str, rows: &[Row], enabled: [bool; 3], replace_hint: &str, help: &str) -> Pressed {
    show_buttons(ui, p, noun, one, rows, enabled, Some(replace_hint), help)
}

/// The picker as the reference draws it: one framed panel with the Display bar along
/// its top (its menu), the Search box, the headings and the rows (each with its icon), and beside it the command column
/// Close | Assign, Remove, Replace (when `replace_hint` is given) | Help.
pub(crate) fn show_buttons(ui: &mut egui::Ui, p: &mut Picker, noun: &str, one: &str, rows: &[Row], enabled: [bool; 3], replace_hint: Option<&str>, help: &str) -> Pressed {
    let mut out = Pressed::default();
    let (id_title, name_title) = (format!("{one} ID"), format!("{one} Name"));
    let cols = [crate::kit::Col::new(&id_title, 130.), crate::kit::Col::new(&name_title, 190.)];
    let width = crate::kit::panel_width(ui, &cols);
    let icon = match noun {
        "Roles" => crate::icons::IconId::Roles,
        "Resources" => crate::icons::IconId::Resources,
        _ => crate::icons::IconId::RowActivity,
    };
    let shown: Vec<(String, String)> = visible(rows, p.scope, &p.search).into_iter().map(|r| (r.id.clone(), r.name.clone())).collect();
    let empty = if p.search.trim().is_empty() {
        format!("There are no {noun} to show here. Choose another view from the Display menu.")
    } else {
        "Nothing matches the search. Clear the Search box to see them all.".to_owned()
    };
    let mut pick: Option<String> = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = crate::kit::COLUMN_GAP;
        egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.;
                let bar = crate::kit::display_bar(ui, &display_caption(p, noun), width);
                egui::Popup::menu(&bar).show(|ui| display_items(ui, p, noun, one));
                ui.add_space(crate::layout::SP_XS);
                ui.horizontal(|ui| {
                    ui.add_space(crate::layout::SP_SM);
                    let caption = ui.label(tr("Search"));
                    let first = ui.add(egui::TextEdit::singleline(&mut p.search).desired_width(width - 80.)).labelled_by(caption.id);
                    crate::kit::first_field(ui, &first);
                });
                ui.add_space(crate::layout::SP_XS);
                let selected = p.selected.clone();
                let empty = shown.is_empty().then_some(empty.as_str());
                crate::kit::list_panel(ui, ("assign-picker", noun), &cols, crate::kit::ROW_H * 9., None, empty, |ui| {
                    for (id, name) in &shown {
                        if crate::kit::list_row(ui, &cols, selected.as_deref() == Some(id.as_str()), Some(icon), &[id, name]).clicked() {
                            pick = Some(id.clone());
                        }
                    }
                });
            });
        });
        // The picker's own Help is the window's one Help: inside the dialog frame (Assign Predecessors and Successors) the
        // frame then adds none.
        crate::dialog_help::mark_own_help(ui);
        crate::kit::command_column(ui, |col| {
            use crate::kit::Btn;
            let why = format!("Choose a {} in the list first.", one.to_lowercase());
            out.close = col.button(Btn::new("Close"));
            col.gap();
            out.assign = col.button(Btn::new("&Assign").enabled(enabled[0]).why(&why));
            out.remove = col.button(Btn::new("&Remove").enabled(enabled[1]).why(&why));
            if let Some(hint) = replace_hint {
                out.replace = col.button(Btn::new("R&eplace").icon(crate::icons::IconId::Replace).enabled(enabled[2]).why(hint));
            }
            col.gap();
            if col.button(Btn::new("&Help")) {
                p.help = !p.help;
            }
        });
    });
    if let Some(id) = pick {
        if p.selected.as_ref() != Some(&id) {
            p.previous = p.selected.take();
        }
        p.selected = Some(id);
    }
    if p.help {
        ui.add_space(crate::layout::SP_SM);
        ui.weak(help);
    }
    out
}

/// The standard Assign Resources window over one activity.
#[derive(Debug)]
pub(crate) struct AssignResources {
    activity: String,
    picker: Picker,
    message: Option<Result<String, String>>,
    /// Replace asked which Units/Time and overtime factor the new resource takes (the user's Calculations preference
    /// says to ask): the resource being replaced and the one coming in, waiting for the answer.
    ask: Option<(String, String)>,
}

const RESOURCES_HELP: &str = "Choose a resource and click Assign to add it to the activity with one unit an hour over its Original Duration; change the units in the Resources tab. Remove takes an assigned resource off the activity. Replace swaps one for another and keeps the assignment's work: click the assigned resource (or choose it in the Resources tab first), then click the new one and press Replace. Display chooses between the resources this project already uses and all resources; Search narrows the list by ID or name. Material resources are added with Add Material Assignment.";

impl App {
    /// Activities > Resources tab > Add Resource, and Assign > Resources: The standard Assign Resources window.
    pub(crate) fn open_assign_resources(&mut self, activity: &str) {
        // The window opens for every activity; one that cannot take assignments shows a plain reason in it with
        // Assign and Remove greyed (r14-winfix1: a command that opens nothing and only scolds in the status line).
        let found = self.session.as_ref().is_some_and(|s| s.document().input.activities.iter().any(|a| a.id == activity));
        if !found {
            self.report(Err("Select an activity first, then choose Assign > Resources.".into()));
            return;
        }
        self.assign_resources = Some(AssignResources { activity: activity.to_owned(), picker: Picker::default(), message: None, ask: None });
    }

    /// The plain reason an activity cannot take resource assignments, if it cannot.
    fn assignment_refusal(doc: &sam_domain::workspace::ProjectDocument, activity: &sam_domain::schedule::Activity) -> Option<String> {
        let error = sam_commands::require_assignment_edit(doc, &activity.id).err()?;
        Some(match activity.activity_type.as_str() {
            "start_milestone" | "finish_milestone" => "A milestone has no duration, so it takes no resources.".to_owned(),
            "level_of_effort" => "A level-of-effort activity takes its dates from the activities it spans, so it takes no resources here.".to_owned(),
            "wbs_summary" => "A WBS summary activity takes its dates from its WBS, so it takes no resources here.".to_owned(),
            "resource_dependent" => "A resource-dependent activity takes resources only with Fixed Units/Time. Change its duration type first.".to_owned(),
            _ if error.contains("manual assignment distributions") => "Clear this activity's manual hour-by-hour plan first.".to_owned(),
            _ => error,
        })
    }

    pub(crate) fn show_assign_resources(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.assign_resources.take() else { return };
        let Some(doc) = self.session.as_ref().map(|s| sam_commands::resource_copy::view_document(s.document()).into_owned()) else { return };
        let Some(activity) = doc.input.activities.iter().find(|a| a.id == w.activity).cloned() else { return };
        let assigned: BTreeSet<String> = activity.resources.iter().filter_map(|v| ResourceAssignment::read(v).ok()).map(|r| r.resource_id).collect();
        let used: BTreeSet<String> = doc.input.activities.iter()
.flat_map(|a| a.resources.iter().filter_map(|v| ResourceAssignment::read(v).ok()).map(|r| r.resource_id))
.collect();
        // Labor and Nonlabor resources take hours here; Material ones go through Add Material Assignment.
        let rows: Vec<Row> = doc.resource_directory.iter()
.filter(|r| r.resource_type != ResourceType::Material)
.map(|r| Row { id: r.id.clone(), name: r.name.clone(), in_project: used.contains(&r.id) })
.collect();
        let refusal = Self::assignment_refusal(&doc, &activity);
        let guard: Result<(), String> = match &refusal { Some(r) => Err(r.clone()), None => Ok(()) };
        let estimates = guard.is_ok() && activity.status == "not_started";
        let selected = w.picker.selected.clone().filter(|s| rows.iter().any(|r| &r.id == s));
        let can_assign = estimates && selected.as_ref().is_some_and(|s| !assigned.contains(s));
        let can_remove = guard.is_ok() && selected.as_ref().is_some_and(|s| assigned.contains(s));
        // Replace swaps the resource on one assignment and keeps its work. The one to swap out is the assigned row clicked
        // just before the new one, else the one chosen in the Resources tab, else the activity's only assignment.
        let from = w.picker.previous.clone().filter(|p| assigned.contains(p))
.or_else(|| self.selected_assignment.split_once('\n').filter(|(a, _)| *a == activity.id).map(|(_, r)| r.to_owned()).filter(|r| assigned.contains(r)))
.or_else(|| (assigned.len() == 1).then(|| assigned.iter().next().cloned()).flatten());
        let new_one = selected.clone().filter(|s| !assigned.contains(s));
        let replace_why = if let Some(why) = &refusal {
            why.clone()
        } else if activity.status != "not_started" {
            "This activity has started: its assignments keep the work done, so a resource is replaced only on a Not Started activity.".to_owned()
        } else if assigned.is_empty() {
            "This activity has no resources to replace. Assign one first.".to_owned()
        } else if new_one.is_none() {
            "Click the resource to bring in, one that is not on this activity yet.".to_owned()
        } else if from.is_none() {
            "Click the assigned resource to replace first (or choose it in the Resources tab), then click the new one.".to_owned()
        } else {
            String::new()
        };
        let can_replace = replace_why.is_empty();
        let mut pressed = Pressed::default();
        let mut answer: Option<Option<sam_domain::user_preferences::ReplaceBasis>> = None;
        let modal = crate::theme::Modal::new(egui::Id::new("compat-assign-resources")).show(ctx, |ui| {
            crate::theme::heading(ui, "Assign Resources");
            pressed = show(ui, &mut w.picker, "Resources", "Resource", &rows, [can_assign, can_remove, can_replace], &replace_why, RESOURCES_HELP);
            if let Some(why) = &refusal {
                ui.label(told(why));
            }
            if let Some((old, new)) = &w.ask {
                use sam_domain::user_preferences::ReplaceBasis;
                ui.add_space(crate::layout::SP_SM);
                ui.label(trs(format!("Replace {old} with {new}: which Units/Time and overtime factor does the assignment take?")));
                ui.horizontal(|ui| {
                    if ui.add(crate::kit::cmd("Keep the assignment's")).clicked() { answer = Some(Some(ReplaceBasis::Current)); }
                    if ui.add(crate::kit::cmd("Take the new resource's")).clicked() { answer = Some(Some(ReplaceBasis::NewResource)); }
                    if ui.add(crate::kit::cmd("Cancel")).clicked() { answer = Some(None); }
                });
            }
            if let Some(m) = &w.message {
                match m {
                    Ok(t) => ui.label(told(t)),
                    Err(t) => ui.colored_label(crate::theme::CRITICAL, told(t)),
                };
            }
        });
        let close = pressed.close || crate::kit::dismissed(&modal);
        if pressed.assign && let Some(resource) = selected.clone() {
            // The standard default units: one unit an hour over the Original Duration (Remaining the same before progress).
            let hours = activity.duration_hours.to_string();
            let command = crate::assignments::add_command(&activity.id, &resource, hours.clone(), hours);
            w.message = Some(self.apply(command).map(|()| format!("Resource {resource} assigned to {}. Review it, then Commit saves.", activity.id)));
        }
        if pressed.remove && let Some(resource) = selected {
            let command = crate::assignments::remove_command(&activity.id, &resource);
            w.message = Some(self.apply(command).map(|()| format!("Resource {resource} removed from {}. Commit saves.", activity.id)));
        }
        if pressed.replace && can_replace && let (Some(old), Some(new)) = (from.clone(), new_one.clone()) {
            use sam_domain::user_preferences::ReplaceBasis;
            let saved = crate::rate_display::assignment_calculations().replace_resource;
            if saved == ReplaceBasis::Prompt {
                w.ask = Some((old, new));
                w.message = None;
            } else {
                answer = Some(Some(saved));
                w.ask = Some((old, new));
            }
        }
        if let Some(choice) = answer && let Some((old, new)) = w.ask.take() {
            if let Some(basis) = choice {
                let command = crate::assignments::replace_command(&activity.id, &old, &new, basis);
                w.message = Some(self.apply(command).map(|()| format!("Resource {old} replaced by {new} on {}; the assignment's work stays. Review it, then Commit saves.", activity.id)));
                w.picker.selected = None;
                w.picker.previous = None;
            }
        }
        if !close {
            self.assign_resources = Some(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, in_project: bool) -> Row {
        Row { id: id.into(), name: name.into(), in_project }
    }

    /// Not run yet.
    #[test]
    fn display_and_search_narrow_the_rows_like_compat() {
        let rows = [row("RES1", "Res 1", true), row("EXC", "Excavator", false), row("RES2", "Crane", true)];
        let ids = |v: Vec<&Row>| v.into_iter().map(|r| r.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(visible(&rows, Scope::CurrentProject, "")), ["RES1", "RES2"]);
        assert_eq!(ids(visible(&rows, Scope::All, "")), ["RES1", "EXC", "RES2"]);
        assert_eq!(ids(visible(&rows, Scope::All, "cra")), ["RES2"], "Search reads names");
        assert_eq!(ids(visible(&rows, Scope::All, " exc ")), ["EXC"], "Search reads IDs, any case, trimmed");
        assert!(visible(&rows, Scope::CurrentProject, "exc").is_empty());
    }
}
