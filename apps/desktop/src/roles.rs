//! Roles dialog (Enterprise > Roles...): the project's roles, which Labor and Nonlabor resources
//! are qualified for each and at what proficiency, each resource's primary role, and the activity
//! links that depend on a qualification. Every change is one `edit_resource_details` command, so
//! it takes the same reviewed route as every other resource edit: a local Apply opens the Review
//! Changes window and a shared project sends it to the server's resource Preview.
use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::{app::App, theme::*};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::Command;
use sam_domain::{
    resource_details::{self, Edit, Proficiency, Record, RoleRow},
    workspace::{ProjectDocument, ResourceType},
};

fn save(record: Record, replace: bool) -> Command {
    Command::EditResourceDetails { edit: Edit::Save { record, replace } }
}
fn remove(key: String) -> Command {
    Command::EditResourceDetails { edit: Edit::Remove { key } }
}

#[derive(Debug)]
pub struct RoleDraft {
    pub id: String,
    pub name: String,
    /// The parent role's ID; blank for a top-level role.
    pub parent: String,
    pub replace: bool,
    original: (String, String, String),
    pub discard: bool,
}
impl RoleDraft {
    pub fn new(row: Option<&RoleRow>) -> Self {
        let (id, name, parent) = row.map_or_else(Default::default, |r| (r.id.clone(), r.name.clone(), r.parent_id.clone().unwrap_or_default()));
        Self { original: (id.clone(), name.clone(), parent.clone()), id, name, parent, replace: row.is_some(), discard: false }
    }
    pub fn changed(&self) -> bool {
        (&self.id, &self.name, &self.parent) != (&self.original.0, &self.original.1, &self.original.2)
    }
    pub fn command(&self) -> Command {
        let parent = self.parent.trim();
        save(
            Record::Role {
                id: self.id.trim().to_string(),
                name: self.name.trim().to_string(),
                parent_id: (!parent.is_empty()).then(|| parent.to_string()),
            },
            self.replace,
)
    }
}

/// Qualify a resource for the selected role, or change its proficiency.
#[derive(Debug)]
pub struct QualificationDraft {
    pub resource_id: String,
    pub proficiency: Proficiency,
    pub replace: bool,
}
impl QualificationDraft {
    pub fn command(&self, role_id: &str) -> Command {
        save(
            Record::Qualification {
                resource_id: self.resource_id.clone(),
                role_id: role_id.to_string(),
                proficiency: self.proficiency.clone(),
            },
            self.replace,
)
    }
}

/// Command that makes `role_id` the resource's primary role (or replaces an existing primary).
pub fn set_primary_command(resource_id: &str, role_id: &str, replace: bool) -> Command {
    save(Record::PrimaryRole { resource_id: resource_id.into(), role_id: role_id.into() }, replace)
}
/// Command that clears the resource's primary role.
pub fn clear_primary_command(resource_id: &str) -> Command {
    remove(format!("primary-role:{resource_id}"))
}
/// Command that removes one qualification.
pub fn remove_qualification_command(resource_id: &str, role_id: &str) -> Command {
    remove(format!("qualification:{resource_id}:{role_id}"))
}
/// Command that removes a role record.
pub fn remove_role_command(role_id: &str) -> Command {
    remove(format!("role:{role_id}"))
}

/// The details tabs under the role grid (the standard General tab first).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailTab {
    #[default]
    General,
    Resources,
    Prices,
}

/// How many parents sit above a role (the grid indents a child role under its parent).
fn role_depth(rows: &[RoleRow], id: &str) -> usize {
    let mut depth = 0;
    let mut cursor = rows.iter().find(|r| r.id == id).and_then(|r| r.parent_id.as_deref());
    while let Some(parent) = cursor {
        depth += 1;
        if depth > rows.len() {
            break;
        }
        cursor = rows.iter().find(|r| r.id == parent).and_then(|r| r.parent_id.as_deref());
    }
    depth
}

#[derive(Debug, Default)]
pub struct Manager {
    pub tab: DetailTab,
    pub prices: crate::role_prices_ui::State,
    pub draft: Option<RoleDraft>,
    pub remove: Option<String>,
    pub selected: Option<String>,
    pub qualification: Option<QualificationDraft>,
    /// Role demands of the selected role (EXCHANGE-003-ROLE-ONLY-ASSIGNMENT).
    pub demands: crate::role_assignment_ui::State,
    pub demand_error: Option<String>,
    code_filter: crate::enterprise_codes_ui::CodeFilter,
}
impl Manager {
    pub fn request_close(&mut self) -> bool {
        if let Some(d) = &mut self.draft
            && d.changed()
        {
            d.discard = true;
            return false;
        }
        true
    }
}

fn resource_label(doc: &ProjectDocument, id: &str) -> String {
    doc.resource_directory
.iter()
.find(|r| r.id == id)
.map_or_else(|| id.to_string(), |r| format!("{id} | {}", r.name))
}

impl App {
    pub fn roles_body(&mut self, ui: &mut egui::Ui, m: &mut Manager) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Roles");
        ui.label(tr("Roles, resource proficiency and role demand for the open project."));
        let Some(s) = &self.session else {
            return (true, None);
        };
        let doc = s.document();
        let support = resource_details::editable(doc).map(|_| ());
        let rows = resource_details::role_rows(doc);
        if let Err(e) = &support {
            ui.colored_label(CRITICAL, told(e));
        }
        let ok = support.is_ok();
        let mut command = None;
        let mut back = false;
        let mut printed: Option<Result<String, String>> = None;
        let mut close_pressed = false;
        let listing = m.draft.is_none() && m.remove.is_none();
        if let Some(d) = &mut m.draft {
            crate::kit::rule(ui);
            crate::theme::strong(ui, if d.replace { tr("Edit role") } else { tr("Add role") });
            crate::layout::form_grid("role-fields").show(ui, |ui| {
                let l = ui.label(tr("Role ID"));
                let first = ui.add_enabled(!d.replace, egui::TextEdit::singleline(&mut d.id).cell_width(310.)).labelled_by(l.id);
                crate::kit::first_field(ui, &first);
                ui.end_row();
                let l = ui.label(tr("Role name"));
                ui.add(egui::TextEdit::singleline(&mut d.name).cell_width(310.)).labelled_by(l.id);
                ui.end_row();
                let l = ui.label(tr("Parent role ID (blank for a top-level role)"));
                ui.add(egui::TextEdit::singleline(&mut d.parent).cell_width(310.)).labelled_by(l.id);
                ui.end_row();
            });
            ui.small(tr("The ID stays fixed once saved. A role with qualifications, links or rates is removed only after they are."));
            if d.discard {
                ui.colored_label(COPPER_TEXT, tr("Discard this unsaved role draft?"));
                ui.horizontal(|ui| {
                    if ui.add(crate::kit::cmd("Discard role draft")).clicked() {
                        back = true;
                    }
                    if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                        d.discard = false;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ui.add_enabled(ok, egui::Button::new(if d.replace { tr("Replace role") } else { tr("Add role") })).clicked() {
                        command = Some(d.command());
                    }
                    if ui.add(crate::kit::cmd("Cancel edit")).clicked() {
                        if d.changed() {
                            d.discard = true;
                        } else {
                            back = true;
                        }
                    }
                });
            }
        } else if let Some(id) = m.remove.clone() {
            crate::kit::rule(ui);
            ui.label(trs(format!("Remove role {id}?")));
            let blockers = rows
.as_ref()
.ok()
.and_then(|r| r.iter().find(|r| r.id == id))
.map(|r| r.removal_blockers())
.unwrap_or_default();
            for b in &blockers {
                ui.colored_label(COPPER_TEXT, b);
            }
            // Role in Use > Select Replacement Role (UI-03): delete it and move its uses to another role.
            if ok && !blockers.is_empty() {
                let others = rows
.as_ref()
.map(|rows| crate::replacement_ui::choices(rows.iter().map(|r| (r.id.as_str(), r.name.as_str())), &id))
.unwrap_or_default();
                if let Some(replace) = crate::replacement_ui::picker(
                    ui,
                    "role",
                    "Delete and move its uses to another role",
                    "Delete role and move its uses",
                    &others,
                    |to| sam_commands::replacement::role(doc, &id, to),
                    |to, plan| Command::ReplaceRole { id: id.clone(), replacement: Some(to.to_string()), resource_ids: plan.resource_ids.clone() },
) {
                    command = Some(replace);
                }
                if let Some(delete) = crate::replacement_ui::without_replacement(
                    ui,
                    "role",
                    "Delete without a replacement",
                    "Delete role and its uses",
                    sam_commands::replacement::role_without_replacement(doc, &id),
                    |plan| Command::ReplaceRole { id: id.clone(), replacement: None, resource_ids: plan.resource_ids.clone() },
) {
                    command = Some(delete);
                }
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(ok && blockers.is_empty(), crate::kit::cmd("Remove role")).clicked() {
                    command = Some(remove_role_command(&id));
                }
                if ui.add(crate::kit::cmd("Cancel removal")).clicked() {
                    back = true;
                }
            });
        } else {
            // The standard Roles window: "Display: Current Project's Roles", the role grid, and the
            // buttons Add, Del. / Merge, Cut, Copy and Paste acting on the selected role, then the details tabs.
            // The reference's Roles window: the roles in a framed list under the Display
            // bar at the left, and the column Close | Add, Del. / Merge, Cut, Copy, Paste | Move Out, Move In | Help at the
            // right; the details tabs under the list.
            let chosen = m.selected.as_ref().and_then(|id| rows.as_ref().ok().and_then(|r| r.iter().find(|r| &r.id == id)));
            let kept = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), "roles");
            let mut act = None;
            let (mut left, mut right) = (false, false);
            // Move Out needs a parent and Move In a role above at the same level, the reference's tree rule (C03
            // c03-roles-selected: ENG.ENG.SITE, first under ENG, has Move Left but not Move Right; screens2).
            let can = match (chosen.filter(|_| ok), rows.as_ref()) {
                (Some(row), Ok(all)) => {
                    let siblings: Vec<&RoleRow> = all.iter().filter(|r| r.parent_id == row.parent_id).collect();
                    let at = siblings.iter().position(|r| r.id == row.id).unwrap_or(0);
                    crate::compat_dictionary::TreeArrows::of(row.parent_id.is_some(), at, siblings.len())
                }
                _ => crate::compat_dictionary::TreeArrows::default(),
            };
            let code_filter = m.code_filter.show(ui, doc, sam_domain::structure_codes::Subject::Role);
            let cols = [crate::kit::Col::new("Role ID", 170.), crate::kit::Col::new("Role Name", 230.)];
            let (mut add, mut del_merge) = (false, false);
            let mut pick: Option<String> = None;
            let selected_now = m.selected.clone();
            let has = chosen.is_some();
            let empty = match &rows {
                Ok(r) if r.is_empty() => Some("No roles yet. Choose Add to create the first role."),
                _ => None,
            };
            let (panel, ()) = crate::kit::list_window(
                ui,
                "roles",
                &cols,
                9,
                Some("Display: Current Project's Roles"),
                empty,
                |ui| match &rows {
                    Err(e) => {
                        ui.colored_label(CRITICAL, told(e));
                    }
                    Ok(rows) => {
                        let mut shown: Vec<_> = rows.iter().filter(|row| code_filter.as_ref().is_none_or(|codes| codes.includes(&row.id))).collect();
                        if shown.is_empty() && !rows.is_empty() {
                            ui.label(tr("No roles match the code filter."));
                        }
                        let grouped = code_filter.as_ref().filter(|codes| codes.group);
                        if let Some(codes) = grouped {
                            shown.sort_by_key(|row| codes.group_of(&row.id).0);
                        }
                        let mut previous_group = None;
                        for row in shown {
                            if let Some((rank, label)) = grouped.map(|codes| codes.group_of(&row.id))
                                && previous_group != Some(rank)
                            {
                                crate::kit::list_group_row(ui, &cols, &label, false);
                                previous_group = Some(rank);
                            }
                            let on = selected_now.as_deref() == Some(row.id.as_str());
                            let text = format!("{}{}", "    ".repeat(role_depth(rows, &row.id)), row.id);
                            if crate::kit::list_row(ui, &cols, on, Some(crate::icons::IconId::Roles), &[&text, &row.name]).clicked() {
                                pick = Some(row.id.clone());
                            }
                        }
                    }
                },
                |col| {
                    use crate::kit::Btn;
                    let why = "Choose a role in the list first.";
                    close_pressed = col.button(Btn::new("Close"));
                    col.gap();
                    add = col.button(Btn::new("&Add").enabled(ok).why("This project's roles cannot be changed here."));
                    del_merge = col.button(Btn::new("&Del. / Merge").enabled(ok && has).why(why));
                    if col.button(Btn::new("Cu&t").enabled(has).why(why)) {
                        act = Some(crate::dictionary_clipboard::Act::Cut);
                    }
                    if col.button(Btn::new("C&opy").enabled(has).why(why)) {
                        act = Some(crate::dictionary_clipboard::Act::Copy);
                    }
                    if col.button(Btn::new("&Paste").enabled(ok && kept.is_some()).why("Copy or cut a role first.")) {
                        act = Some(crate::dictionary_clipboard::Act::Paste);
                    }
                    col.gap();
                    left = col.button(Btn::new("Move &Out").enabled(can.left).why("The role has no parent to move out of.").hint("Move the role out one level"));
                    right = col.button(Btn::new("Move &In").enabled(can.right).why("There is no role above it at its level.").hint("Move the role under the role above it"));
                    col.gap();
                    crate::dialog_help::column_help(col, "dlg-dictionaries");
                },
);
            if let Some(bar) = &panel.display {
                egui::Popup::menu(bar).show(|ui| {
                    ui.add_enabled(false, egui::Button::selectable(true, tr("Current Project's Roles")));
                });
            }
            if let Some(id) = pick {
                m.selected = Some(id);
                m.qualification = None;
                m.demands = Default::default();
                m.demand_error = None;
            }
            if add {
                m.draft = Some(RoleDraft::new(None));
            }
            if del_merge {
                m.remove = m.selected.clone();
            }
            if let (Some(row), Ok(all)) = (chosen.filter(|_| left || right), rows.as_ref()) {
                let new_parent = if left {
                    row.parent_id.as_ref().map(|p| all.iter().find(|r| &r.id == p).and_then(|r| r.parent_id.clone()))
                } else {
                    let siblings: Vec<&RoleRow> = all.iter().filter(|r| r.parent_id == row.parent_id).collect();
                    siblings.iter().position(|r| r.id == row.id).and_then(|at| at.checked_sub(1)).map(|at| Some(siblings[at].id.clone()))
                };
                match new_parent {
                    Some(parent_id) => {
                        command = Some(save(Record::Role { id: row.id.clone(), name: row.name.clone(), parent_id }, true));
                    }
                    None => {
                        return (false, Some(Err(if left { format!("Role {} is already at the top level.", row.id) } else { format!("Role {} has no role above it to move under.", row.id) })));
                    }
                }
            }
            if let (Some(act), Some(row)) = (act, chosen) {
                // Copy and Cut keep the role's name and parent; Cut then removes it; Paste starts a new role from it.
                use crate::dictionary_clipboard::Act;
                if matches!(act, Act::Copy | Act::Cut) {
                    crate::dictionary_clipboard::keep(ui.ctx(), "roles", (row.name.clone(), row.parent_id.clone().unwrap_or_default()));
                }
                if act == Act::Cut {
                    m.remove = Some(row.id.clone());
                }
            }
            if act == Some(crate::dictionary_clipboard::Act::Paste)
                && let Some((name, parent)) = kept
            {
                let mut d = RoleDraft::new(None);
                d.name = name;
                d.parent = parent;
                m.draft = Some(d);
            }
            if m.selected.is_none() && rows.is_ok() {
                // The standard behaviour shows the details tabs with nothing selected: General with empty, greyed fields and buttons.
                crate::kit::rule(ui);
                ui.horizontal(|ui| {
                    if crate::theme::tab(ui, m.tab == DetailTab::General, "General").clicked() { m.tab = DetailTab::General; }
                    if crate::theme::tab(ui, m.tab == DetailTab::Resources, "Resources").clicked() { m.tab = DetailTab::Resources; }
                    if crate::theme::tab(ui, m.tab == DetailTab::Prices, "Prices").clicked() { m.tab = DetailTab::Prices; }
                });
                crate::kit::tab_body(ui, |ui| if m.tab == DetailTab::General {
                    crate::layout::form_grid("role-general-empty").num_columns(2).show(ui, |ui| {
                        for caption in ["Role ID", "Role Name"] {
                            let l = ui.label(told(caption));
                            let mut blank = String::new();
                            ui.add_enabled(false, egui::TextEdit::singleline(&mut blank).cell_width(260.)).labelled_by(l.id);
                            ui.end_row();
                        }
                    });
                    ui.horizontal(|ui| {
                        for caption in ["Modify", "Copy", "Print"] {
                            ui.add_enabled(false, crate::kit::cmd(caption)).on_disabled_hover_text(tr("Choose a role first."));
                        }
                    });
                } else {
                    crate::list_dialog::empty_note(ui, if m.tab == DetailTab::Prices { "Choose a role in the list to see and change its prices." } else { "Choose a role in the list to see its resources and the activities that need it." });
                });
            }
            if let (Some(selected), Ok(rows)) = (m.selected.clone(), &rows) {
                match rows.iter().find(|r| r.id == selected) {
                    None => m.selected = None,
                    Some(row) => {
                        crate::kit::rule(ui);
                        ui.horizontal(|ui| {
                            if crate::theme::tab(ui, m.tab == DetailTab::General, "General").clicked() { m.tab = DetailTab::General; }
                            if crate::theme::tab(ui, m.tab == DetailTab::Resources, "Resources").clicked() { m.tab = DetailTab::Resources; }
                            if crate::theme::tab(ui, m.tab == DetailTab::Prices, "Prices").clicked() { m.tab = DetailTab::Prices; }
                        });
                        crate::kit::tab_body(ui, |ui| if m.tab == DetailTab::General {
                            crate::layout::form_grid("role-general").num_columns(2).show(ui, |ui| {
                                let l = ui.label(tr("Role ID"));
                                let mut id = row.id.clone();
                                ui.add_enabled(false, egui::TextEdit::singleline(&mut id).cell_width(260.)).labelled_by(l.id);
                                ui.end_row();
                                let l = ui.label(tr("Role Name"));
                                let mut name = row.name.clone();
                                ui.add_enabled(false, egui::TextEdit::singleline(&mut name).cell_width(260.)).labelled_by(l.id);
                                ui.end_row();
                                if let Some(parent) = &row.parent_id {
                                    ui.label(tr("Parent role"));
                                    ui.label(parent);
                                    ui.end_row();
                                }
                            });
                            ui.horizontal(|ui| {
                                if ui.add_enabled(ok, crate::kit::cmd("Modify")).clicked() {
                                    m.draft = Some(RoleDraft::new(Some(row)));
                                }
                                if ui.add(crate::kit::cmd("Copy")).clicked() {
                                    ui.ctx().copy_text(format!("{}\t{}", row.id, row.name));
                                }
                                if cfg!(windows) && ui.add(crate::kit::cmd("Print")).on_hover_text(tr("Choose a printer and pages in the Windows print dialog.")).clicked() {
                                    let lines = crate::role_print::lines(row, &|id| resource_label(doc, id));
                                    let setup = crate::print::PageSetup::default();
                                    let (pdf, pages) = crate::role_print::pdf(&lines, &setup);
                                    printed = Some(crate::print::send_to_printer(&format!("Role {}", row.id), &pdf, &setup, pages)
.map(|sent| sent.map_or_else(|| "Printing cancelled.".to_string(), |n| format!("Sent {n} page(s) of role {} to the printer.", row.id))));
                                }
                            });
                        } else if m.tab == DetailTab::Prices {
                            crate::role_prices_ui::show(ui, doc, &row.id, &mut m.prices, ok, &mut command, &mut m.demand_error);
                            if let Some(e) = &m.demand_error {
                                ui.colored_label(CRITICAL, told(e));
                            }
                        } else {
                            role_resources(ui, doc, row, &mut m.qualification, ok, &mut command);
                            crate::role_assignment_ui::demands_section(ui, doc, row, &mut m.demands, ok, &mut command, &mut m.demand_error);
                            if ok {
                                replace_on_activities(ui, doc, row, rows, &mut command);
                            }
                        });
                    }
                }
            }
        }
        if back {
            m.draft = None;
            m.remove = None;
        }
        if let Some(c) = command {
            match self.apply(c) {
                Ok(()) => {
                    m.draft = None;
                    m.remove = None;
                    m.qualification = None;
                    m.demands = Default::default();
                    m.prices = Default::default();
                    m.demand_error = None;
                    self.dialog_error = None;
                    self.report(Ok("Role changed. Review it, then Commit saves it; Undo and Redo are available.".into()));
                }
                Err(e) => return (false, Some(Err(e))),
            }
        }
        // The list's column holds Close; while a role is being added, edited or removed the window keeps its Close at the foot.
        let close = if listing { close_pressed } else { crate::kit::rule(ui); crate::list_dialog::close_button(ui) };
        (close && m.request_close(), printed)
    }
}

fn role_resources(
    ui: &mut egui::Ui,
    doc: &ProjectDocument,
    row: &RoleRow,
    draft: &mut Option<QualificationDraft>,
    ok: bool,
    command: &mut Option<Command>,
) {
    crate::kit::rule(ui);
    crate::theme::strong(ui, trs(format!("Resources for {} | {}", row.id, row.name)));
    for q in &row.qualifications {
        ui.push_id(("qual", &q.resource_id), |ui| {
            crate::layout::button_strip(ui, |ui| {
                ui.label(format!(
                    "{} | {}{}",
                    resource_label(doc, &q.resource_id),
                    q.proficiency.label(),
                    if q.primary { " | Primary role" } else { "" }
));
                if ui.add_enabled(ok, egui::Button::new(trs(format!("Change {}…", q.resource_id)))).clicked() {
                    *draft = Some(QualificationDraft {
                        resource_id: q.resource_id.clone(),
                        proficiency: q.proficiency.clone(),
                        replace: true,
                    });
                }
                if q.primary {
                    if ui.add_enabled(ok, egui::Button::new(trs(format!("Clear primary {}", q.resource_id)))).clicked() {
                        *command = Some(clear_primary_command(&q.resource_id));
                    }
                } else if ui.add_enabled(ok, egui::Button::new(trs(format!("Make primary {}", q.resource_id)))).clicked() {
                    let replace = doc
.resource_details
.iter()
.any(|v| v["kind"] == "sam_resource_primary_role_v1" && v["resource_id"] == q.resource_id.as_str());
                    *command = Some(set_primary_command(&q.resource_id, &row.id, replace));
                }
                if ui.add_enabled(ok, egui::Button::new(trs(format!("Unqualify {}", q.resource_id)))).clicked() {
                    *command = Some(remove_qualification_command(&q.resource_id, &row.id));
                }
            });
        });
    }
    if row.qualifications.is_empty() {
        ui.label(tr("No resource is qualified for this role."));
    }
    let mut cancel = false;
    if let Some(d) = draft {
        ui.horizontal(|ui| {
            ui.label(tr("Resource"));
            if d.replace {
                ui.label(resource_label(doc, &d.resource_id));
            } else {
                egui::ComboBox::from_id_salt("role-qualify-resource")
.selected_text(told(if d.resource_id.is_empty() {
                        "Choose a resource".to_string()
                    } else {
                        resource_label(doc, &d.resource_id)
                    }))
.show_ui(ui, |ui| {
                        for r in doc.resource_directory.iter().filter(|r| {
                            r.resource_type != ResourceType::Material
                                && !row.qualifications.iter().any(|q| q.resource_id == r.id)
                        }) {
                            ui.selectable_value(&mut d.resource_id, r.id.clone(), format!("{} | {}", r.id, r.name));
                        }
                    }).response.accessible_name(tr("Resource"));
            }
            ui.label(tr("Proficiency"));
            egui::ComboBox::from_id_salt("role-qualify-level")
.selected_text(told(d.proficiency.label()))
.show_ui(ui, |ui| {
                    for level in Proficiency::ALL {
                        let label = level.label();
                        ui.selectable_value(&mut d.proficiency, level, told(label));
                    }
                }).response.accessible_name(tr("Proficiency"));
            let label = if d.replace { "Save proficiency" } else { "Add resource" };
            if ui.add_enabled(ok && !d.resource_id.is_empty(), crate::kit::cmd(label)).clicked() {
                *command = Some(d.command(&row.id));
            }
            if ui.add(crate::kit::cmd("Cancel")).clicked() {
                cancel = true;
            }
        });
    } else if ui.add_enabled(ok, crate::kit::cmd("Add Resource…")).clicked() {
        *draft = Some(QualificationDraft { resource_id: String::new(), proficiency: Proficiency::Skilled, replace: false });
    }
    if cancel {
        *draft = None;
    }
    if !row.links.is_empty() {
        ui.small(tr("Activity links (a link's minimum level is changed through the reviewed resource route):"));
        for l in &row.links {
            ui.small(trs(format!("{} | {} | minimum {}", l.activity_id, l.resource_id, l.minimum_proficiency.label())));
        }
    }
}

/// Replace selected role(s) with (UI-03): swap this role for another on one activity, its request and its filled link.
fn replace_on_activities(ui: &mut egui::Ui, doc: &ProjectDocument, row: &RoleRow, roles: &[RoleRow], command: &mut Option<Command>) {
    let activities: std::collections::BTreeSet<&str> =
        row.links.iter().map(|l| l.activity_id.as_str()).chain(row.demands.iter().map(|d| d.activity_id.as_str())).collect();
    if activities.is_empty() {
        return;
    }
    crate::kit::rule(ui);
    crate::theme::strong(ui, trs(format!("Replace {} on one activity", row.id)));
    let others = crate::replacement_ui::choices(roles.iter().map(|r| (r.id.as_str(), r.name.as_str())), &row.id);
    for activity in activities {
        if let Some(replace) = crate::replacement_ui::picker(
            ui,
            &format!("activity-role-{activity}-{}", row.id),
            &format!("Activity {activity}: replace {} with another role", row.id),
            "Replace role on this activity",
            &others,
            |to| sam_commands::replacement::activity_role(doc, activity, &row.id, to),
            |to, plan| Command::ReplaceActivityRole {
                activity_id: activity.to_string(),
                role_id: row.id.clone(),
                replacement: to.to_string(),
                resource_ids: plan.resource_ids.clone(),
            },
) {
            *command = Some(replace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_map_to_the_documented_keys() {
        let key = |c: Command| match c {
            Command::EditResourceDetails { edit: Edit::Remove { key } } => key,
            Command::EditResourceDetails { edit: Edit::Save { record, .. } } => record.key(),
            _ => panic!("not a resource detail edit"),
        };
        assert_eq!(key(remove_role_command("WELD")), "role:WELD");
        assert_eq!(key(remove_qualification_command("L", "WELD")), "qualification:L:WELD");
        assert_eq!(key(clear_primary_command("L")), "primary-role:L");
        assert_eq!(key(set_primary_command("L", "WELD", false)), "primary-role:L");
        assert!(!RoleDraft::new(None).changed());
        let q = QualificationDraft { resource_id: "L".into(), proficiency: Proficiency::Master, replace: false };
        assert_eq!(key(q.command("WELD")), "qualification:L:WELD");
    }
}
