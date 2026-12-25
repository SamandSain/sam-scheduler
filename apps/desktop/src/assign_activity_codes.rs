//! The standard Assign Activity Codes window: Edit > Assign > Activity Codes, the Assign Activity Codes toolbar button,
//! the activity context menu's Assign > Activity Codes and Activity Details > Codes > Assign open it. The 25.12 release behaviour:
//! TfrmP3eVQAssign, the Assign Resources window's class) and the C03 Activity Codes pictures
//!. Top to bottom: the Global, EPS and Project radios, the
//! "Display: Current Project's Values" menu, Search, and the Code Value / Description grid with one "Activity Code:
//! <name>" band per code type over its value tree (a child value shown with its parents, "ZA.ZA1" as expected);
//! beside the grid, top to bottom, Close, Assign, Remove, Add and Help (the standard behaviour draws them as icons; Assign and Remove are
//! greyed until a value is picked).
//!
//! Assign gives the picked value to every activity that was selected when the window opened, in one step, replacing
//! the value of that code type an activity already had. A Global or EPS type of the workspace is assigned through the
//! project's copy of it (`sam_commands::activity_code_assignment_command`): the first assignment of such a type, or one
//! after the workspace changed it, also takes or refreshes the copy and is shown in Review Changes; later ones apply at
//! once. EPS lists only the types of the EPS nodes this project sits under. Remove takes the picked value (or, on a band,
//! any value of that type) off the selected activities that carry it. Add opens Enterprise > Activity Codes on the
//! chosen scope with the picked type, where values are added. On a shared project the Global and EPS types are the
//! server's company activity codes, so those radios list only what the project holds, and Assign and Remove act on the
//! first selected activity, through the shared activity-codes route.
use crate::lang::{told, tr};
use crate::{app::App, grid_role::GridRole};
use eframe::egui;
use sam_commands::Command;
use sam_domain::activity_codes::{ActivityCode, CodeValue};
use sam_domain::global_dictionaries::{self as gd, GlobalDictionaries, ProjectScope};
use std::collections::{BTreeMap, BTreeSet};

/// The standard three scope radios.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Radio {
    #[default]
    Global,
    Eps,
    Project,
}

/// The Display menu's Filter By choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    /// The standard default: of the Global and EPS types, only the values this project's activities carry (with their parent
    /// values). A Project type's values all belong to this project, so all of them show.
    #[default]
    CurrentProject,
    All,
}

/// The picked grid row: a value, or a code type's band (`value_id` none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pick {
    pub code_id: String,
    pub value_id: Option<String>,
}

/// One row of the grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Band { code_id: String, name: String, collapsed: bool },
    Value { code_id: String, value_id: String, path: String, description: String, depth: usize },
}

/// The window's own state while it is open.
#[derive(Debug)]
pub(crate) struct AssignActivityCodes {
    /// The activities selected when the window opened (Assign and Remove act on them).
    pub(crate) activities: Vec<String>,
    pub(crate) radio: Radio,
    pub(crate) filter: Filter,
    pub(crate) search: String,
    pub(crate) picked: Option<Pick>,
    /// Code types whose band is collapsed (lowercase IDs).
    pub(crate) collapsed: BTreeSet<String>,
    help: bool,
    message: Option<Result<String, String>>,
    /// Set until the first frame reads the radio and Display choice the window last used.
    fresh: bool,
    /// The workspace's Global and EPS list and EPS directory as they stood when the window opened (empty on a shared
    /// project or with no workspace).
    lists: GlobalDictionaries,
    eps: sam_domain::eps::Directory,
}

/// The side buttons pressed this frame.
#[derive(Debug, Default)]
struct Pressed {
    close: bool,
    assign: bool,
    remove: bool,
    add: bool,
}

const HELP: &str = "Choose Global, EPS or Project to list that scope's activity code types; EPS lists the types of the EPS nodes this project sits under. Pick a code value and click Assign to give it to the selected activities (an activity's earlier value of that code type is replaced); Remove takes the picked value, or on an Activity Code band any value of that type, off them. A Global or EPS type is kept in the project as a copy: its first assignment is shown in Review Changes. Display > Filter By chooses between the Global and EPS values this project uses and all values; Search narrows the list by code value or description. Add opens Activity Codes, where values are added. Commit saves.";

/// The remembered radio and Display choice (the standard behaviour keeps the last ones the window used).
fn memory_id() -> egui::Id {
    egui::Id::new("compat-assign-activity-codes-choice")
}

/// A code type's values, parents before children and siblings in stored order, each with its depth and its path of
/// value names from the top ("ZA.ZA1", as the standard behaviour shows a child value).
pub(crate) fn value_tree(code: &ActivityCode) -> Vec<(&CodeValue, usize, String)> {
    fn expand<'a>(code: &'a ActivityCode, parent: Option<&str>, depth: usize, prefix: &str, out: &mut Vec<(&'a CodeValue, usize, String)>, seen: &mut BTreeSet<&'a str>) {
        for v in code.values.iter().filter(|v| v.parent_id.as_deref() == parent) {
            if !seen.insert(v.id.as_str()) {
                continue;
            }
            let path = if prefix.is_empty() { v.name.clone() } else { format!("{prefix}.{}", v.name) };
            out.push((v, depth, path.clone()));
            expand(code, Some(v.id.as_str()), depth + 1, &path, out, seen);
        }
    }
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    expand(code, None, 0, "", &mut out, &mut seen);
    out
}

/// The grid's rows for `codes`. `filtered` keeps only the values in `used` ((lowercase code ID, value ID) pairs the
/// project's activities carry) and their parents; `search` keeps the values whose code value, name or description holds
/// it (ignoring case) and their parents. A type with no value left is left out when either narrows the list; otherwise
/// its band shows even with no values. A collapsed band hides its values.
pub(crate) fn lines(codes: &[&ActivityCode], filtered: bool, used: &BTreeSet<(String, String)>, search: &str, collapsed: &BTreeSet<String>) -> Vec<Line> {
    let needle = search.trim().to_lowercase();
    let mut out = vec![];
    for code in codes {
        let key = code.id.to_ascii_lowercase();
        let parents: BTreeMap<&str, Option<&str>> = code.values.iter().map(|v| (v.id.as_str(), v.parent_id.as_deref())).collect();
        let with_parents = |ids: Vec<&str>| {
            let mut kept = BTreeSet::new();
            for id in ids {
                let mut cursor = Some(id);
                while let Some(at) = cursor {
                    if !kept.insert(at.to_owned()) {
                        break;
                    }
                    cursor = parents.get(at).copied().flatten();
                }
            }
            kept
        };
        let all: BTreeSet<String> = code.values.iter().map(|v| v.id.clone()).collect();
        let mut kept = if filtered {
            with_parents(code.values.iter().filter(|v| used.contains(&(key.clone(), v.id.clone()))).map(|v| v.id.as_str()).collect())
        } else {
            all
        };
        if !needle.is_empty() {
            let found = with_parents(
                code.values
.iter()
.filter(|v| [&v.id, &v.name, &v.description].iter().any(|t| t.to_lowercase().contains(&needle)))
.map(|v| v.id.as_str())
.collect(),
);
            kept = kept.intersection(&found).cloned().collect();
        }
        if kept.is_empty() && (filtered || !needle.is_empty()) {
            continue;
        }
        let shut = collapsed.contains(&key);
        out.push(Line::Band { code_id: code.id.clone(), name: code.name.clone(), collapsed: shut });
        if shut {
            continue;
        }
        for (v, depth, path) in value_tree(code) {
            if kept.contains(&v.id) {
                out.push(Line::Value { code_id: code.id.clone(), value_id: v.id.clone(), path, description: v.description.clone(), depth });
            }
        }
    }
    out
}

/// Whether a project code type listed with this scope belongs under this radio.
fn under(scope: &ProjectScope, radio: Radio) -> bool {
    matches!((scope, radio), (ProjectScope::Global, Radio::Global) | (ProjectScope::Eps(_), Radio::Eps) | (ProjectScope::Project, Radio::Project))
}

impl App {
    /// The activities Assign acts on: the selection when the primary activity is part of it, else the primary one.
    pub(crate) fn assign_targets(&self) -> Vec<String> {
        if !self.selected.is_empty() && self.selected_activities.contains(&self.selected) {
            self.selected_activities.iter().cloned().collect()
        } else if self.selected.is_empty() {
            vec![]
        } else {
            vec![self.selected.clone()]
        }
    }

    /// Opens the standard Assign Activity Codes window over `activities`.
    pub(crate) fn open_assign_activity_codes(&mut self, activities: Vec<String>) {
        let opened = (|| -> Result<AssignActivityCodes, String> {
            let session = self.session.as_ref().ok_or("No open project")?;
            // A project whose codes SAM cannot edit (a retained source) says so here, as the Codes tab does.
            sam_commands::activity_code_directory(session.document())?;
            if activities.is_empty() {
                return Err("Select the activities to assign codes to first.".into());
            }
            let (lists, eps) = match (&self.store, self.lan.active()) {
                (Some(store), false) => (store.global_dictionaries()?, store.eps_directory()?),
                _ => (GlobalDictionaries::default(), sam_domain::eps::Directory::default()),
            };
            Ok(AssignActivityCodes {
                activities,
                radio: Radio::default(),
                filter: Filter::default(),
                search: String::new(),
                picked: None,
                collapsed: BTreeSet::new(),
                help: false,
                message: None,
                fresh: true,
                lists,
                eps,
            })
        })();
        match opened {
            Ok(w) => self.assign_activity_codes = Some(w),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(crate) fn show_assign_activity_codes(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.assign_activity_codes.take() else { return };
        let Some(doc) = self.session.as_ref().map(|s| s.document().clone()) else { return };
        if std::mem::take(&mut w.fresh)
            && let Some((radio, filter)) = ctx.data(|d| d.get_temp::<(u8, u8)>(memory_id()))
        {
            w.radio = match radio {
                1 => Radio::Eps,
                2 => Radio::Project,
                _ => Radio::Global,
            };
            w.filter = if filter == 1 { Filter::All } else { Filter::CurrentProject };
        }
        w.activities.retain(|id| doc.input.activities.iter().any(|a| &a.id == id));
        let own = sam_commands::activity_code_directory(&doc);
        let assigned = sam_commands::activity_code_assignments(&doc).unwrap_or_default();
        let own_rows = own.as_ref().map(Vec::as_slice).unwrap_or_default();
        let listed = gd::project_activity_codes(&w.lists, &w.eps, &doc.input.project.id, own_rows);
        let codes: Vec<&ActivityCode> = listed.iter().filter(|r| under(&r.scope, w.radio)).map(|r| r.definition).collect();
        let used: BTreeSet<(String, String)> = assigned.iter().map(|a| (a.code_id.to_ascii_lowercase(), a.value_id.clone())).collect();
        let filtered = w.filter == Filter::CurrentProject && w.radio != Radio::Project;
        let rows = lines(&codes, filtered, &used, &w.search, &w.collapsed);
        let type_keys: Vec<String> = codes.iter().map(|c| c.id.to_ascii_lowercase()).collect();
        if w.picked.as_ref().is_some_and(|p| {
            !rows.iter().any(|l| match l {
                Line::Band { code_id, .. } => p.value_id.is_none() && code_id == &p.code_id,
                Line::Value { code_id, value_id, .. } => code_id == &p.code_id && p.value_id.as_ref() == Some(value_id),
            })
        }) {
            w.picked = None;
        }
        let shared = self.lan.active();
        let carried = |p: &Pick| {
            assigned.iter().any(|a| {
                w.activities.contains(&a.activity_id)
                    && a.code_id.eq_ignore_ascii_case(&p.code_id)
                    && p.value_id.as_ref().is_none_or(|v| &a.value_id == v)
            })
        };
        let can_assign = own.is_ok() && !w.activities.is_empty() && w.picked.as_ref().is_some_and(|p| p.value_id.is_some());
        let can_remove = own.is_ok() && w.picked.as_ref().is_some_and(carried);
        let mut pressed = Pressed::default();
        let modal = crate::theme::Modal::new(egui::Id::new("compat-assign-activity-codes")).show(ctx, |ui| {
            crate::theme::heading(ui, "Assign Activity Codes");
            ui.horizontal(|ui| {
                for (radio, label) in [(Radio::Global, "Global"), (Radio::Eps, "EPS"), (Radio::Project, "Project")] {
                    if ui.add(egui::RadioButton::new(w.radio == radio, told(label))).clicked() && w.radio != radio {
                        w.radio = radio;
                        w.picked = None;
                    }
                }
            });
            // The reference's panel: the Display bar with its menu, Search, then
            // the code types as coloured bands with their values under them, each value with its icon; the command column
            // Close | Assign, Remove | Add | Help beside it.
            let cols = [crate::kit::Col::new("Code Value", 170.), crate::kit::Col::new("Description", 190.)];
            let width = crate::kit::panel_width(ui, &cols);
            let empty = if w.search.trim().is_empty() {
                "There are no activity code values to show here. Choose another view from the Display menu, or press Add to create one.".to_owned()
            } else {
                "Nothing matches the search. Clear the Search box to see them all.".to_owned()
            };
            let mut fold: Option<String> = None;
            let mut pick: Option<Pick> = None;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = crate::kit::COLUMN_GAP;
                egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 0.;
                        let bar = crate::kit::display_bar(ui, display_caption(&w), width);
                        egui::Popup::menu(&bar).show(|ui| display_items(ui, &mut w, &type_keys));
                        ui.add_space(crate::layout::SP_XS);
                        ui.horizontal(|ui| {
                            ui.add_space(crate::layout::SP_SM);
                            let caption = ui.label(tr("Search"));
                            let first = ui.add(egui::TextEdit::singleline(&mut w.search).desired_width(width - 80.)).labelled_by(caption.id);
                            crate::kit::first_field(ui, &first);
                        });
                        ui.add_space(crate::layout::SP_XS);
                        let picked = w.picked.clone();
                        let empty = rows.is_empty().then_some(empty.as_str());
                        crate::kit::list_panel(ui, "assign-activity-codes", &cols, crate::kit::ROW_H * 11., None, empty, |ui| {
                            for line in &rows {
                                match line {
                                    Line::Band { code_id, name, collapsed } => {
                                        if crate::kit::list_group_row(ui, &cols, &format!("Activity Code: {name}"), *collapsed).clicked() {
                                            fold = Some(code_id.to_ascii_lowercase());
                                            pick = Some(Pick { code_id: code_id.clone(), value_id: None });
                                        }
                                    }
                                    Line::Value { code_id, value_id, path, description, depth } => {
                                        let on = picked.as_ref().is_some_and(|p| &p.code_id == code_id && p.value_id.as_ref() == Some(value_id));
                                        let shown = format!("{}{path}", "   ".repeat((*depth).min(8) + 1));
                                        if crate::kit::list_row(ui, &cols, on, Some(crate::icons::IconId::CodesActivity), &[&shown, description]).clicked() {
                                            pick = Some(Pick { code_id: code_id.clone(), value_id: Some(value_id.clone()) });
                                        }
                                    }
                                }
                            }
                        });
                    });
                });
                crate::kit::command_column(ui, |col| {
                    use crate::kit::Btn;
                    let why = "Choose a code value in the list first.";
                    pressed.close = col.button(Btn::new("Close"));
                    col.gap();
                    pressed.assign = col.button(Btn::new("&Assign").enabled(can_assign).why(why));
                    pressed.remove = col.button(Btn::new("&Remove").enabled(can_remove).why("Choose a value the selected activities carry."));
                    col.gap();
                    pressed.add = col.button(Btn::new("A&dd").hint("Open Activity Codes to add a code value"));
                    col.gap();
                    if col.button(Btn::new("&Help")) {
                        w.help = !w.help;
                    }
                });
            });
            if let Some(key) = fold
                && !w.collapsed.remove(&key)
            {
                w.collapsed.insert(key);
            }
            if pick.is_some() {
                w.picked = pick;
            }
            if w.help {
                crate::kit::rule(ui);
                ui.label(told(HELP));
            }
            if let Err(e) = &own {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
            if let Some(m) = &w.message {
                match m {
                    Ok(t) => ui.label(told(t)),
                    Err(t) => ui.colored_label(crate::theme::CRITICAL, told(t)),
                };
            }
        });
        let close = pressed.close || crate::kit::dismissed(&modal);
        let choice = (
            match w.radio {
                Radio::Global => 0u8,
                Radio::Eps => 1,
                Radio::Project => 2,
            },
            u8::from(w.filter == Filter::All),
);
        ctx.data_mut(|d| d.insert_temp(memory_id(), choice));
        if pressed.assign && let Some(Pick { code_id, value_id: Some(value_id) }) = w.picked.clone() {
            let count = w.activities.len();
            let result = if shared {
                // The shared activity-codes route takes one activity at a time.
                let activity = w.activities.first().cloned().unwrap_or_default();
                let held = own_rows.iter().find(|c| c.id.eq_ignore_ascii_case(&code_id)).map_or(code_id.clone(), |c| c.id.clone());
                let replace = assigned.iter().any(|a| a.activity_id == activity && a.code_id == held);
                self.apply(Command::AssignActivityCode { activity_id: activity.clone(), code_id: held, value_id: value_id.clone(), replace })
.map(|()| format!("Value {value_id} of code type {code_id} sent for activity {activity}; Review Changes shows the shared Preview."))
            } else {
                let path = gd::eps_path(&w.eps, &doc.input.project.id);
                let reviewed_before = self.review_staged.is_some();
                sam_commands::activity_code_assignment_command(&doc, &w.lists, &path, w.activities.clone(), &code_id, &value_id)
.and_then(|command| self.apply(command))
.map(|()| {
                        if !reviewed_before && self.review_staged.is_some() {
                            if count == 1 { format!("The project takes a copy of code type {code_id} to assign value {value_id}: Review Changes shows it; Confirm assigns it to 1 activity.") } else { format!("The project takes a copy of code type {code_id} to assign value {value_id}: Review Changes shows it; Confirm assigns it to {count} activities.") }
                        } else {
                            if count == 1 { format!("Value {value_id} of code type {code_id} assigned to 1 activity. Commit saves it; Undo and Redo are available.") } else { format!("Value {value_id} of code type {code_id} assigned to {count} activities. Commit saves it; Undo and Redo are available.") }
                        }
                    })
            };
            w.message = Some(result);
        }
        if pressed.remove && let Some(pick) = w.picked.clone() {
            let result = if shared {
                let activity = w.activities.iter().find(|id| assigned.iter().any(|a| &a.activity_id == *id && a.code_id.eq_ignore_ascii_case(&pick.code_id))).cloned().unwrap_or_default();
                let held = assigned.iter().find(|a| a.activity_id == activity && a.code_id.eq_ignore_ascii_case(&pick.code_id)).map(|a| a.code_id.clone()).unwrap_or_default();
                self.apply(Command::ClearActivityCode { activity_id: activity.clone(), code_id: held })
.map(|()| format!("Code type {} sent for removal from activity {activity}; Review Changes shows the shared Preview.", pick.code_id))
            } else {
                self.apply(Command::ClearActivityCodeValue { activity_ids: w.activities.clone(), code_id: pick.code_id.clone(), value_id: pick.value_id.clone() })
.map(|()| format!("Code type {} removed from the selected activities. Commit saves it; Undo and Redo are available.", pick.code_id))
            };
            w.message = Some(result);
        }
        if pressed.add {
            // Activity Codes (the dictionary) on this scope with the picked type: values are added there.
            let mut manager = crate::activity_codes_ui::Manager::default();
            manager.scope = match w.radio {
                Radio::Global => crate::activity_codes_ui::Scope::Global,
                Radio::Eps => crate::activity_codes_ui::Scope::Eps,
                Radio::Project => crate::activity_codes_ui::Scope::Project,
            };
            if let Some(p) = &w.picked {
                manager.selected.clone_from(&p.code_id);
            }
            self.open_dialog(crate::dialogs::Dialog::ActivityCodes { manager: Box::new(manager) });
            return;
        }
        if !close {
            self.assign_activity_codes = Some(w);
        }
    }
}

/// The standard Display menu over the list: Columns, Table Font and Row...,
/// Filter By (Current Project's Values or All Values, which the caption names), Group and Sort By, Expand All and
/// Collapse All. SAM's grid shows Code Value and Description in one font and the standard order, so those items say so.
fn display_caption(w: &AssignActivityCodes) -> &'static str {
    match w.filter {
        Filter::CurrentProject => "Display: Current Project's Values",
        Filter::All => "Display: All Values",
    }
}

fn display_items(ui: &mut egui::Ui, w: &mut AssignActivityCodes, type_keys: &[String]) {
    {
        ui.menu_button(tr("Columns"), |ui| {
            for column in ["Code Value", "Description"] {
                let mut on = true;
                ui.add_enabled(false, egui::Checkbox::new(&mut on, column)).on_disabled_hover_text(tr("SAM's Assign windows list these two columns."));
            }
        });
        ui.add_enabled(false, crate::kit::cmd("Table Font and Row...")).on_disabled_hover_text(tr("SAM's lists keep one font and row height."));
        crate::kit::rule(ui);
        ui.menu_button(tr("Filter By"), |ui| {
            for (filter, label) in [(Filter::CurrentProject, "Current Project's Values"), (Filter::All, "All Values")] {
                if ui.selectable_label(w.filter == filter, told(label)).clicked() {
                    w.filter = filter;
                    ui.close();
                }
            }
        });
        ui.menu_button(tr("Group and Sort By"), |ui| {
            ui.add_enabled(false, crate::kit::cmd("Default")).on_disabled_hover_text(tr("SAM lists the code types and their values in their standard order."));
        });
        crate::kit::rule(ui);
        if ui.add(crate::kit::cmd("Expand All")).clicked() {
            w.collapsed.clear();
            ui.close();
        }
        if ui.add(crate::kit::cmd("Collapse All")).clicked() {
            w.collapsed.extend(type_keys.iter().cloned());
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::activity_codes::CodeKind;

    fn value(id: &str, name: &str, parent: Option<&str>) -> CodeValue {
        CodeValue { id: id.into(), name: name.into(), description: format!("{name} description"), parent_id: parent.map(Into::into), color: None }
    }

    fn area() -> ActivityCode {
        ActivityCode {
            kind: CodeKind::Local,
            id: "AREA".into(),
            name: "Area".into(),
            max_length: 8,
            values: vec![value("ZA", "ZA", None), value("ZB", "ZB", None), value("ZA1", "ZA1", Some("ZA"))],
            secure: false,
            scope: None,
        }
    }

    #[test]
    fn the_grid_shows_reference_band_and_value_paths_and_narrows_like_compat() {
        let code = area();
        let all = lines(&[&code], false, &BTreeSet::new(), "", &BTreeSet::new());
        let shown: Vec<String> = all
.iter()
.map(|l| match l {
                Line::Band { name, .. } => format!("Activity Code: {name}"),
                Line::Value { path, depth, .. } => format!("{depth}:{path}"),
            })
.collect();
        assert_eq!(shown, ["Activity Code: Area", "0:ZA", "1:ZA.ZA1", "0:ZB"], "parents before children, the standard ZA.ZA1 path");
        // Current Project's Values: only what the project carries, with its parent.
        let used: BTreeSet<(String, String)> = [("area".to_string(), "ZA1".to_string())].into();
        let current = lines(&[&code], true, &used, "", &BTreeSet::new());
        assert_eq!(current.len(), 3, "band, ZA (parent) and ZA.ZA1: {current:?}");
        // Nothing carried: the type is left out under that filter.
        assert!(lines(&[&code], true, &BTreeSet::new(), "", &BTreeSet::new()).is_empty());
        // Search reads the value and its description, any case, and keeps the parents.
        let found = lines(&[&code], false, &BTreeSet::new(), " za1 ", &BTreeSet::new());
        assert_eq!(found.len(), 3);
        assert!(lines(&[&code], false, &BTreeSet::new(), "nothing", &BTreeSet::new()).is_empty());
        // A collapsed band hides its values.
        let shut: BTreeSet<String> = ["area".to_string()].into();
        assert_eq!(lines(&[&code], false, &BTreeSet::new(), "", &shut), vec![Line::Band { code_id: "AREA".into(), name: "Area".into(), collapsed: true }]);
        // A type with no values still shows its band when nothing narrows the list.
        let empty = ActivityCode { values: vec![], ..area() };
        assert_eq!(lines(&[&empty], false, &BTreeSet::new(), "", &BTreeSet::new()).len(), 1);
    }
}
