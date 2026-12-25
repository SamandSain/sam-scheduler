use crate::lang::{told, tr, trs, word};
use std::{collections::BTreeMap, path::PathBuf};

use eframe::egui;
use sam_commands::lan::{EpsPreview, EpsRequest, ManagedEps, PreviewCommit};
use sam_domain::eps::{Change, Directory, Node, Shift};
use sam_lan_client::RequestError;

use crate::{app::App, dialogs::Dialog, gantt::Row};

pub(crate) fn arrange(rows: &mut Vec<Row>, directory: &Directory) {
    if directory.nodes.is_empty() || rows.is_empty() {
        return;
    }
    let root = rows.remove(0);
    // Siblings in the directory's display order (the saved order, then by ID).
    let mut children: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (id, node) in &directory.nodes {
        children.entry(node.parent_source_id.as_deref()).or_default().push((id, node));
    }
    for (parent, list) in &mut children {
        let order = directory.children(*parent);
        list.sort_by_key(|(id, _)| order.iter().position(|o| o == *id));
    }
    let mut projects: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for row in rows.drain(..) {
        projects.entry(directory.placements.get(&row.id).map(String::as_str))
.or_default().push(row);
    }
    let mut stack: Vec<_> = children.remove(&None).unwrap_or_default()
.into_iter().rev().map(|(id, node)| (1, id, node)).collect();
    rows.push(root.clone());
    rows.extend(projects.remove(&None).unwrap_or_default());
    while let Some((depth, id, node)) = stack.pop() {
        rows.push(Row {
            id: id.clone(), name: node.name.clone(), depth,
            start: String::new(), finish: String::new(), ..root.clone()
        });
        if let Some(placed) = projects.remove(&Some(id.as_str())) {
            rows.extend(placed.into_iter().map(|mut row| {
                row.depth = depth + 1;
                row
            }));
        }
        if let Some(nested) = children.remove(&Some(id.as_str())) {
            stack.extend(nested.into_iter().rev().map(|(id, node)| (depth + 1, id, node)));
        }
    }
}

#[derive(Debug)]
pub(crate) struct Draft {
    workspace: PathBuf,
    editor: Editor,
}

#[derive(Debug)]
struct Editor {
    saved: Directory,
    mode: Mode,
    /// Node IDs the last change meant to create (the shared Preview checks them).
    created: Vec<String>,
    /// The OBS, for the Responsible Manager picker.
    obs: Option<sam_domain::obs::Directory>,
    /// Select Responsible Manager while it is open: the OBS element chosen so far.
    picker: Option<Option<String>>,
    /// The manager the picker chose for an EPS node (None: removed), for the dialog to save.
    manager_set: Option<(String, Option<String>)>,
    /// row), for the dialog to save through the workspace's root rename.
    root_rename: Option<(String, String)>,
    /// The root's row takes typing (the local workspace's dialog; a shared directory's root is the server's).
    root_editable: bool,
    /// The last change kept a new row as it was left (another row, Add again): the chosen row stays chosen.
    keep_choice: bool,
}

#[derive(Debug)]
enum Mode {
    /// The standard Enterprise Project Structure (EPS) dialog: the tree, the selected node's EPS ID and EPS Name, and Add,
    /// Delete, Cut, Copy, Paste and the four arrows.
    Node {
        selected: Option<String>,
        /// A node Add put in the tree and the user is naming: sent once its EPS Name is entered.
        pending: Option<Pending>,
        /// Cut (true) or Copy (false), waiting for Paste.
        clip: Option<(String, bool)>,
        /// Delete asked the standard question and waits for Yes or No.
        confirm_delete: bool,
    },
    Placement { project: String, target: Option<String> },
}

#[derive(Debug, Clone)]
struct Pending {
    id: String,
    name: String,
    parent: Option<String>,
}

impl App {
    /// Project Placement for `project` with `target` (an EPS node ID) chosen when it is one: the Projects window's
    /// Cut then Paste.
    pub(crate) fn open_eps_placement(&mut self, project: String, target: Option<String>) {
        let result = (|| {
            let store = self.store.as_ref().ok_or("Open a local workspace.")?;
            let saved = store.eps_directory()?;
            let mut editor = Editor::new(saved, Some(project));
            if let Mode::Placement { target: chosen, .. } = &mut editor.mode
                && let Some(node) = target.filter(|t| editor.saved.nodes.contains_key(t))
            {
                *chosen = Some(node);
            }
            Ok::<_, String>(Draft { workspace: store.path().to_path_buf(), editor })
        })();
        match result {
            Ok(draft) => self.open_dialog(Dialog::Eps(draft)),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(crate) fn open_eps(&mut self, project: Option<String>) {
        let result = (|| {
            let store = self.store.as_ref().ok_or("Open a local workspace.")?;
            let saved = store.eps_directory()?;
            let mut editor = Editor::new(saved, project);
            editor.obs = store.obs().ok();
            editor.root_editable = true;
            Ok(Draft { workspace: store.path().to_path_buf(), editor })
        })();
        match result {
            Ok(draft) => self.open_dialog(Dialog::Eps(draft)),
            Err(error) => self.report(Err(error)),
        }
    }
}

impl Editor {
    fn new(saved: Directory, project: Option<String>) -> Self {
        let mode = Mode::for_project(&saved, project);
        Self { saved, mode, created: Vec::new(), obs: None, picker: None, manager_set: None, root_rename: None, root_editable: false, keep_choice: false }
    }
}

impl Mode {
    fn for_project(directory: &Directory, project: Option<String>) -> Self {
        match project {
            Some(project) => Self::Placement { target: directory.placements.get(&project).cloned(), project },
            None => Self::Node { selected: None, pending: None, clip: None, confirm_delete: false },
        }
    }
}

fn labelled_edit(ui: &mut egui::Ui, caption: &str, value: &mut String, enabled: bool) {
    ui.horizontal(|ui| {
        let label = ui.label(told(caption));
        ui.add_enabled(enabled, egui::TextEdit::singleline(value)).labelled_by(label.id);
    });
}

/// What the EPS window's buttons, its "Display: EPS" menu and a row's right-click menu do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EpsAct {
    Add,
    Delete,
    Cut,
    Copy,
    Paste,
}

/// The standard EPS grid menu, in its order
/// and groups: Cut, Copy, Paste and Add, Delete act as the buttons do. Details, Chart View, Fill Down, Columns, Table
/// Font and Row, Chart Box Template, Chart Font and Colors and Zoom are the standard too; SAM's EPS window always shows the
/// selected node's details under the tree and has no chart, so they are shown greyed.
/// Why an EPS menu entry is greyed (r13-uiwalk3): the EPS window is a table of the structure, with no chart, find or print view of its own.
const EPS_GREYED: &str = "Not offered in the EPS window, which is a table of the structure; add, cut, copy, paste and delete are on the rows and buttons.";

fn eps_menu(ui: &mut egui::Ui, on: bool, can_paste: bool, act: &mut Option<EpsAct>) {
    let greyed = |ui: &mut egui::Ui, label: &str| {
        ui.add_enabled(false, crate::kit::cmd(label)).on_disabled_hover_text(told(EPS_GREYED));
    };
    greyed(ui, "Details");
    greyed(ui, "Chart View");
    crate::kit::rule(ui);
    for (label, keys, enabled, what) in [("Cut", "Ctrl+X", on, EpsAct::Cut), ("Copy", "Ctrl+C", on, EpsAct::Copy), ("Paste", "Ctrl+V", can_paste, EpsAct::Paste)] {
        if ui.add_enabled(enabled, crate::kit::cmd(label).shortcut_text(crate::menus::key_label(keys))).clicked() {
            *act = Some(what);
            ui.close();
        }
    }
    greyed(ui, "Fill Down");
    crate::kit::rule(ui);
    for (label, keys, enabled, what) in [("Add", "Ins", true, EpsAct::Add), ("Delete", "Del", on, EpsAct::Delete)] {
        if ui.add_enabled(enabled, crate::kit::cmd(label).shortcut_text(crate::menus::key_label(keys))).clicked() {
            *act = Some(what);
            ui.close();
        }
    }
    crate::kit::rule(ui);
    for label in ["Columns", "Table Font and Row...", "Chart Box Template", "Chart Font and Colors..."] {
        greyed(ui, label);
    }
    crate::kit::rule(ui);
    greyed(ui, "Zoom");
}

/// Next, Print Preview, Arrange Children, Align Children, Columns, Table Font and Row..., Chart Box Template, Chart
/// Font and Colors..., Zoom). SAM's EPS window is a plain table, so the items are shown greyed; the editing
/// commands stay on the buttons and the rows' right-click menu.
fn eps_display_menu(ui: &mut egui::Ui) {
    let groups: [&[&str]; 6] = [
        &["Details", "Chart View"],
        &["Find", "Find Next"],
        &["Print Preview"],
        &["Arrange Children", "Align Children"],
        &["Columns", "Table Font and Row...", "Chart Box Template", "Chart Font and Colors..."],
        &["Zoom"],
    ];
    for (i, group) in groups.iter().enumerate() {
        if i > 0 { crate::kit::rule(ui); }
        for label in *group {
            let shortcut = match *label { "Find" => "Ctrl+F", _ => "" };
            // No shortcut text when there is none: an empty one leaves a trailing space in the item's name.
            let button = crate::kit::cmd(*label);
            ui.add_enabled(false, if shortcut.is_empty() { button } else { button.shortcut_text(crate::menus::key_label(shortcut)) }).on_disabled_hover_text(told(EPS_GREYED));
        }
    }
}

/// The EPS in tree order (the saved sibling order, EPS-3), each node with its depth.
fn tree(directory: &Directory, exclude: Option<&str>) -> Vec<(usize, String)> {
    let mut rows: Vec<(usize, String)> = Vec::new();
    let mut stack: Vec<(usize, String)> = directory.children(None).into_iter().rev().map(|id| (0, id)).collect();
    while let Some((depth, id)) = stack.pop() {
        if exclude == Some(id.as_str()) {
            continue;
        }
        stack.extend(directory.children(Some(&id)).into_iter().rev().map(|child| (depth + 1, child)));
        rows.push((depth, id));
    }
    rows
}

/// An EPS node's name as the windows show it: a blank name, or one with no letter or digit in it, is "(no name)", never
/// empty or bare punctuation.
pub(crate) fn eps_name(name: &str) -> String {
    if name.chars().any(char::is_alphanumeric) { name.trim().to_owned() } else { "(no name)".to_owned() }
}
fn eps_name_text(name: &str) -> egui::RichText {
    if name.chars().any(char::is_alphanumeric) { egui::RichText::new(name) } else { egui::RichText::new(tr("(no name)")).color(crate::theme::SECONDARY) }
}
/// "Name (ID)" for an EPS node in a group band or a drop-down; the ID is left out when it is blank.
pub(crate) fn eps_label(name: &str, id: &str) -> String {
    if id.trim().is_empty() { eps_name(name) } else { format!("{} ({})", eps_name(name), id.trim()) }
}

fn choose_node(
    ui: &mut egui::Ui, caption: &str, empty: &str, selected: &mut Option<String>,
    directory: &Directory, exclude: Option<&str>,
) {
    let display = selected.as_ref().and_then(|id| directory.nodes.get(id)
.map(|node| format!("{} · {}", id, eps_name(&node.name)))).unwrap_or_else(|| empty.into());
    // The EPS as an indented tree in its saved sibling order (EPS-3); a node being moved and its branch are
    // left out, so it cannot be placed under itself.
    let rows = tree(directory, exclude);
    egui::ComboBox::from_label(told(caption)).selected_text(word(display)).height(320.).show_ui(ui, |ui| {
        ui.selectable_value(selected, None, told(empty));
        for (depth, id) in rows {
            let name = directory.nodes.get(&id).map_or_else(|| eps_name(""), |n| eps_name(&n.name));
            // The tree's depth is shown by indentation; the item's accessible name is the node without it.
            ui.selectable_value(selected, Some(id.clone()), format!("{}{} · {}", "    ".repeat(depth), id, name))
.accessible_name(format!("{id} · {name}"));
        }
    });
}

/// `id` and every node under it.
fn branch(directory: &Directory, id: &str) -> Vec<String> {
    let mut walk = vec![id.to_owned()];
    let mut at = 0;
    while at < walk.len() {
        let kids = directory.children(Some(walk[at].as_str()));
        walk.extend(kids);
        at += 1;
    }
    walk
}

/// The first free ID of the standard new node, NEWEPS, then NEWEPS1, NEWEPS2..., `besides` one that is about to be saved.
fn new_id(directory: &Directory, besides: Option<&str>) -> String {
    (0..).map(|n| if n == 0 { "NEWEPS".to_owned() } else { format!("NEWEPS{n}") })
.find(|id| !directory.nodes.contains_key(id) && besides != Some(id.as_str()))
.unwrap_or_default()
}

/// The change that saves a row Add put in the tree, with the ID it makes.
fn add_row(saved: &Directory, row: &Pending) -> Result<(Change, Vec<String>), String> {
    if row.id.is_empty() {
        return Err("Enter an EPS ID for the new EPS.".into());
    }
    if saved.nodes.contains_key(&row.id) {
        return Err(format!("EPS ID {} is already used.", row.id));
    }
    let mut change = empty(saved);
    change.nodes.insert(row.id.clone(), Node { name: row.name.clone(), parent_source_id: row.parent.clone() });
    Ok((change, vec![row.id.clone()]))
}

/// `id` under `parent` (`None`: the top level), keeping its name; refused under itself or its own branch.
fn reparent(saved: &Directory, id: &str, parent: Option<String>) -> Result<Change, String> {
    let node = saved.nodes.get(id).ok_or_else(|| format!("EPS node {id} does not exist."))?;
    if let Some(p) = &parent
        && branch(saved, id).contains(p)
    {
        return Err(format!("EPS node {id} cannot be placed under itself or a node below it."));
    }
    let mut change = empty(saved);
    change.nodes.insert(id.to_owned(), Node { name: node.name.clone(), parent_source_id: parent });
    Ok(change)
}

/// EPS ID typed over a saved node's: the node under its new ID with its children and projects, the old ID removed.
fn rename(saved: &Directory, old: &str, new: &str) -> Result<(Change, Vec<String>), String> {
    let new = new.trim();
    if new.is_empty() {
        return Err("Enter an EPS ID.".into());
    }
    if saved.nodes.contains_key(new) {
        return Err(format!("EPS ID {new} is already used."));
    }
    let node = saved.nodes.get(old).ok_or_else(|| format!("EPS node {old} does not exist."))?;
    let mut change = empty(saved);
    change.nodes.insert(new.to_owned(), node.clone());
    for child in saved.children(Some(old)) {
        let mut moved = saved.nodes[&child].clone();
        moved.parent_source_id = Some(new.to_owned());
        change.nodes.insert(child, moved);
    }
    for (project, at) in &saved.placements {
        if at == old {
            change.placements.insert(project.clone(), new.to_owned());
        }
    }
    change.remove_nodes.push(old.to_owned());
    Ok((change, vec![new.to_owned()]))
}

impl Editor {
    fn draw(&mut self, ui: &mut egui::Ui, show_heading: bool) -> (bool, Option<Result<Change, String>>) {
        self.created.clear();
        self.keep_choice = false;
        let saved = &self.saved;
        match &mut self.mode {
            Mode::Node { selected, pending, clip, confirm_delete } => {
                if show_heading { crate::theme::heading(ui, "Enterprise Project Structure (EPS)"); }
                let mut outcome: Option<Result<(Change, Vec<String>), String>> = None;
                let mut close = false;
                // The row Add made, as the last frame left it, and the one Add makes next when pressed again.
                let had_row = pending.is_some();
                let mut leave = false;
                let mut next: Option<Pending> = None;
                // One action for the buttons, the standard "Display: EPS" menu and the rows' right-click menu.
                let mut act: Option<EpsAct> = None;
                // The standard behaviour opens with a row current, so Cut, Copy, Delete and the ID and Name boxes are live from the start.
                // with every node under it.
                let root_id = saved.root_id().to_owned();
                if selected.is_none() && pending.is_none() { *selected = Some(root_id.clone()); }
                let root_chosen = selected.as_deref() == Some(root_id.as_str()) && !saved.nodes.contains_key(&root_id);
                // Where Add, Paste and a move put a node: under the chosen node, or at the top level under the root.
                let under = selected.clone().filter(|id| saved.nodes.contains_key(id));
                let on = selected.is_some() && pending.is_none();
                let can_paste = clip.is_some() && pending.is_none();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        crate::kit::display_menu(ui, "Display: EPS", eps_display_menu);
                        // The tree: EPS ID and EPS Name, indented by level; a row click selects it. As wide as the column
                        // (the fields under it), as the reference's (r18 walk: the list stopped short of its Display bar and fields).
                        let list_w = crate::kit::column_fill(ui, 420. + 2. * crate::layout::SP_SM + 3.) - 2. * crate::layout::SP_SM - 3.;
                        let tree_frame = crate::layout::group_frame(ui).show(ui, |ui| {
                            ui.set_width(list_w);
                            ui.horizontal(|ui| {
                                crate::theme::left_cell(ui, [150., 18.], egui::Label::new(egui::RichText::new(tr("EPS ID")).family(crate::theme::semibold_family())));
                                ui.label(egui::RichText::new(tr("EPS Name")).family(crate::theme::semibold_family()));
                            });
                            egui::ScrollArea::vertical().id_salt("eps-tree").max_height(260.).show(ui, |ui| {
                                let root_on = root_chosen && pending.is_none();
                                let root_name = saved.root_name().to_owned();
                                let root_row = crate::file_grid::columns_row(ui, root_on, &format!("{root_id} · {root_name}"), |ui| {
                                    crate::theme::left_cell(ui, [150., 18.], egui::Label::new(root_id.as_str()).selectable(false));
                                    ui.add(egui::Label::new(eps_name_text(root_name.as_str())).selectable(false));
                                });
                                if root_row.clicked() || root_row.secondary_clicked() {
                                    *selected = Some(root_id.clone());
                                    leave = true;
                                    *confirm_delete = false;
                                }
                                root_row.context_menu(|ui| eps_menu(ui, true, clip.is_some(), &mut act));
                                for (depth, id) in tree(saved, None).into_iter().map(|(depth, id)| (depth + 1, id)) {
                                    let name = saved.nodes.get(&id).map_or("", |n| n.name.as_str());
                                    let text = format!("{}{id}", "    ".repeat(depth));
                                    let on = selected.as_deref() == Some(id.as_str()) && pending.is_none();
                                    let row = crate::file_grid::columns_row(ui, on, &format!("{id} · {name}"), |ui| {
                                        crate::theme::left_cell(ui, [150., 18.], egui::Label::new(told(text.as_str())).selectable(false));
                                        ui.add(egui::Label::new(eps_name_text(name)).selectable(false));
                                    });
                                    if row.clicked() || row.secondary_clicked() {
                                        *selected = Some(id.clone());
                                        leave = true;
                                        *confirm_delete = false;
                                    }
                                    row.context_menu(|ui| eps_menu(ui, true, clip.is_some(), &mut act));
                                }
                                if let Some(p) = pending.as_ref() {
                                    let _ = crate::file_grid::columns_row(ui, true, &format!("{} · {}", p.id, p.name), |ui| {
                                        crate::theme::left_cell(ui, [150., 18.], egui::Label::new(p.id.as_str()).selectable(false));
                                        ui.add(egui::Label::new(p.name.as_str()).selectable(false));
                                    });
                                }
                            });
                        });
                        crate::compat_dictionary::mark_grid(ui, tree_frame.response.rect, "EPS");
                        // The selected node's fields under the tree, edited in place.
                        let node = selected.as_ref().and_then(|id| saved.nodes.get(id).map(|n| (id.clone(), n.clone())));
                        ui.horizontal(|ui| {
                            ui.label(tr("EPS ID"));
                            match (pending.as_mut(), &node) {
                                (Some(p), _) => {
                                    if let Some(typed) = crate::compat_fields::commit_field(ui, ("eps-pending-id", p.parent.clone()), &p.id, "EPS ID", 110., true) {
                                        p.id = typed.trim().to_owned();
                                    }
                                }
                                (None, Some((id, _))) => {
                                    if let Some(typed) = crate::compat_fields::commit_field(ui, ("eps-id", id.as_str()), id, "EPS ID", 110., true) {
                                        outcome = Some(rename(saved, id, &typed));
                                    }
                                }
                                (None, None) if root_chosen => {
                                    let name = saved.root_name().to_owned();
                                    if let Some(typed) = crate::compat_fields::commit_field(ui, ("eps-root-id", root_id.as_str()), &root_id, "EPS ID", 110., self.root_editable) {
                                        self.root_rename = Some((typed.trim().to_owned(), name));
                                    }
                                }
                                (None, None) => {
                                    crate::compat_fields::shown_field(ui, "", "EPS ID", 110.);
                                }
                            }
                            ui.label(tr("EPS Name"));
                            match (pending.as_mut(), &node) {
                                (Some(p), _) => {
                                    if let Some(typed) = crate::compat_fields::commit_field(ui, ("eps-pending-name", p.parent.clone()), &p.name, "EPS Name", 260., true) {
                                        p.name = typed.trim().to_owned();
                                        // The new node is sent once it has its name (the standard behaviour writes it as the row is left).
                                        outcome = Some(add_row(saved, p));
                                    }
                                }
                                (None, Some((id, n))) => {
                                    if let Some(typed) = crate::compat_fields::commit_field(ui, ("eps-name", id.as_str()), &n.name, "EPS Name", 260., true) {
                                        let mut change = empty(saved);
                                        change.nodes.insert(id.clone(), Node { name: typed.trim().to_owned(), parent_source_id: n.parent_source_id.clone() });
                                        outcome = Some(Ok((change, Vec::new())));
                                    }
                                }
                                (None, None) if root_chosen => {
                                    let name = saved.root_name().to_owned();
                                    if let Some(typed) = crate::compat_fields::commit_field(ui, ("eps-root-name", root_id.as_str()), &name, "EPS Name", 260., self.root_editable) {
                                        self.root_rename = Some((root_id.clone(), typed.trim().to_owned()));
                                    }
                                }
                                (None, None) => {
                                    crate::compat_fields::shown_field(ui, "", "EPS Name", 260.);
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr("Responsible Manager"));
                            // The OBS element chosen for this node (the OBS dialog's EPS responsible managers).
                            // The root's manager is kept under the OBS's root key, as Projects > Details keeps it.
                            let manager_key = if root_chosen { Some(sam_domain::eps::ROOT_KEY.to_owned()) } else { selected.clone() };
                            let current = manager_key.as_ref().and_then(|id| self.obs.as_ref().and_then(|o| o.eps_managers.get(id).map(|m| o.path(m)))).unwrap_or_default();
                            crate::compat_fields::shown_field(ui, &current, "Responsible Manager", 300.);
                            // The standard "..." button beside the box opens Select Responsible Manager.
                            let can = selected.is_some() && pending.is_none() && self.obs.is_some() && self.picker.is_none();
                            if ui.add_enabled(can, egui::Button::new("...")).accessible_name(tr("Select Responsible Manager")).clicked() {
                                // The standard lookup opens with a row current (the node's manager, else the OBS's first element), so
                                let current = manager_key.as_ref().and_then(|id| self.obs.as_ref().and_then(|o| o.eps_managers.get(id).cloned()));
                                let first = self.obs.as_ref().and_then(|o| o.tree().into_iter().next().map(|(_, id)| id));
                                self.picker = Some(current.or(first));
                            }
                        });
                        if let (Some(choice), Some(obs)) = (self.picker.as_mut(), self.obs.as_ref()) {
                            // The standard Select Responsible Manager: a window of its own
                            // over the EPS window, "Display: Current EPS/Projects" over a find box and the OBS tree, and
                            // three small buttons in a toolbar beside the tree: Select, Cancel and Help. Double-clicking an
                            // element selects it. SAM's Remove Manager (an EPS node may have none) is in the Display: menu.
                            let mut done = None;
                            let find_key = egui::Id::new("eps-manager-find");
                            let mut find = ui.ctx().data(|d| d.get_temp::<String>(find_key)).unwrap_or_default();
                            let help_key = egui::Id::new("eps-manager-help");
                            let mut help = ui.ctx().data(|d| d.get_temp::<bool>(help_key)).unwrap_or(false);
                            let window = crate::theme::Modal::new(egui::Id::new("eps-select-manager")).show(ui.ctx(), |ui| {
                                ui.set_min_width(300.);
                                crate::theme::heading(ui, "Select Responsible Manager");
                                crate::kit::display_menu(ui, "Display: Current EPS/Projects", |ui| {
                                    for off in ["Columns", "Table Font and Row...", "Filter By", "Expand All", "Collapse All"] {
                                        ui.add_enabled(false, egui::Button::new(off)).on_disabled_hover_text(tr("Not in SAM's version of this window: the list keeps its own columns, font and order"));
                                    }
                                    crate::kit::rule(ui);
                                    if ui.add(crate::kit::cmd("Remove Manager")).clicked() {
                                        *choice = None;
                                        done = Some(true);
                                        ui.close();
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.add_space(70.);
                                    let typed = ui.add(egui::TextEdit::singleline(&mut find).desired_width(crate::layout::W_MEDIUM)).on_hover_text(tr("Type to find an OBS element"));
                                    if typed.changed() && !find.trim().is_empty() {
                                        let word = find.trim().to_lowercase();
                                        if let Some((_, id)) = obs.tree().into_iter().find(|(_, id)| obs.nodes.get(id).is_some_and(|n| n.name.to_lowercase().contains(&word))) {
                                            *choice = Some(id);
                                        }
                                    }
                                });
                                ui.horizontal_top(|ui| {
                                    let tree = crate::theme::group_box(ui, |ui| {
                                        ui.set_min_size(egui::vec2(238., 208.));
                                        crate::theme::strong(ui, tr("OBS Name"));
                                        egui::ScrollArea::vertical().id_salt("eps-manager-tree").max_height(190.).show(ui, |ui| {
                                            for (depth, id) in obs.tree() {
                                                let name = obs.nodes.get(&id).map_or("", |n| n.name.as_str());
                                                let on = choice.as_deref() == Some(id.as_str());
                                                let row = crate::file_grid::row(ui, on, format!("{}{name}", "    ".repeat(depth))).accessible_name(format!("{name} ({id})"));
                                                if row.clicked() {
                                                    *choice = Some(id.clone());
                                                }
                                                if row.double_clicked() {
                                                    *choice = Some(id.clone());
                                                    done = Some(true);
                                                }
                                            }
                                            if obs.nodes.is_empty() {
                                                ui.label(tr("The OBS is empty: add elements in Enterprise > OBS."));
                                            }
                                        });
                                    });
                                    crate::compat_dictionary::mark_grid(ui, tree.response.rect, "Current EPS/Projects");
                                    // The standard toolbar beside the tree: three 24 x 22 icon buttons, drawn with the Depth icons.
                                    ui.vertical(|ui| {
                                        let size = egui::vec2(24., 22.);
                                        ui.add_space(crate::layout::SP_XS);
                                        if ui.add_enabled(choice.is_some(), egui::Button::new(crate::icons::atom(crate::icons::IconId::Ok, 16.)).min_size(size)).on_hover_text(tr("Select")).accessible_name(tr("Select")).clicked() {
                                            done = Some(true);
                                        }
                                        if ui.add(egui::Button::new(crate::icons::atom(crate::icons::IconId::Cancel, 16.)).min_size(size)).on_hover_text(tr("Cancel")).accessible_name(tr("Cancel")).clicked() {
                                            done = Some(false);
                                        }
                                        if ui.add(egui::Button::new(crate::icons::atom(crate::icons::IconId::Help, 16.)).min_size(size)).on_hover_text(tr("Help")).accessible_name(tr("Help")).clicked() {
                                            help = !help;
                                        }
                                    });
                                });
                                if help {
                                    let t = crate::dialog_help::topic("dlg-dictionaries");
                                    ui.small(told(t.title));
                                    ui.small(t.body);
                                }
                            });
                            if done.is_none() && crate::kit::dismissed(&window) {
                                done = Some(false);
                            }
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(find_key, if done.is_some() { String::new() } else { find });
                                d.insert_temp(help_key, help);
                            });
                            if let Some(chose) = done {
                                let key = if root_chosen { Some(sam_domain::eps::ROOT_KEY.to_owned()) } else { selected.clone() };
                                if chose && let Some(id) = key {
                                    self.manager_set = Some((id, choice.clone()));
                                }
                                self.picker = None;
                            }
                        }
                        if *confirm_delete && let Some((id, n)) = &node {
                            // asks before it deletes.
                            ui.horizontal(|ui| {
                                ui.label(trs(format!("Delete EPS node {id} ({}) and everything under it?", n.name)));
                                // Enter answers Yes, the standard default button of the question.
                                if ui.add(crate::kit::cmd("Yes")).clicked() || crate::dialogs::enter_pressed(ui) {
                                    let mut change = empty(saved);
                                    change.remove_nodes = branch(saved, id);
                                    outcome = Some(Ok((change, Vec::new())));
                                    *confirm_delete = false;
                                }
                                if ui.add(crate::kit::cmd("No")).clicked() {
                                    *confirm_delete = false;
                                }
                            });
                        }
                    });
                    // The standard buttons: Close, Add, Delete, Cut, Copy, Paste, then the four arrows.
                    ui.vertical(|ui| {
                        let size = egui::vec2(108., 25.);
                        close = ui.add(crate::kit::cmd("Close").min_size(size)).clicked();
                        for (label, enabled, what) in [("Add", true, EpsAct::Add), ("Delete", on, EpsAct::Delete), ("Cut", on, EpsAct::Cut), ("Copy", on, EpsAct::Copy), ("Paste", can_paste, EpsAct::Paste)] {
                            if ui.add_enabled(enabled, crate::kit::cmd(label).min_size(size)).clicked() {
                                act = Some(what);
                            }
                        }
                        match act.take() {
                            Some(EpsAct::Add) => {
                                let made = Pending { id: new_id(saved, pending.as_ref().map(|p| p.id.as_str())), name: "(New EPS)".into(), parent: under.clone() };
                                if pending.is_some() { next = Some(made); } else { *pending = Some(made); }
                                *confirm_delete = false;
                            }
                            // The root holds every node and project: it stays (the standard behaviour keeps Delete, Cut and Copy live on it).
                            Some(EpsAct::Delete | EpsAct::Cut | EpsAct::Copy) if on && root_chosen => {
                                outcome = Some(Err(format!("The root EPS {root_id} holds the whole EPS: it cannot be deleted, cut or copied.")));
                            }
                            Some(EpsAct::Delete) if on => *confirm_delete = true,
                            Some(EpsAct::Cut) if on => *clip = selected.clone().map(|id| (id, true)),
                            Some(EpsAct::Copy) if on => *clip = selected.clone().map(|id| (id, false)),
                            Some(EpsAct::Paste) => act = Some(EpsAct::Paste),
                            _ => {}
                        }
                        if act.take() == Some(EpsAct::Paste)
                            && pending.is_none()
                            && let Some((source, cut)) = clip.clone()
                        {
                            outcome = Some(if cut {
                                reparent(saved, &source, under.clone()).map(|c| (c, Vec::new()))
                            } else {
                                saved.copy_subtree(&source, under.as_deref())
                            });
                            if cut {
                                *clip = None;
                            }
                        }
                        ui.add_space(crate::layout::SP_SM);
                        // The standard arrows follow the node's place in the tree (the shared rule of its dictionary trees,
                        // C03 c03-funding / c03-roles-selected; screens2).
                        let can = selected.as_ref().filter(|_| on && !root_chosen).map_or_else(crate::compat_dictionary::TreeArrows::default, |id| {
                            let parent = saved.nodes.get(id).and_then(|n| n.parent_source_id.clone());
                            let siblings = saved.children(parent.as_deref());
                            let at = siblings.iter().position(|s| s == id).unwrap_or(0);
                            crate::compat_dictionary::TreeArrows::of(parent.is_some(), at, siblings.len())
                        });
                        let crate::compat_dictionary::ArrowPress { left, up, down, right } = crate::compat_dictionary::arrow_pad(ui, can);
                        // SAM's frame drew it at the window's top right).
                        ui.add_space(crate::layout::SP_SM);
                        crate::dialog_help::column_button(ui, "dlg-dictionaries", crate::compat_dictionary::COLUMN_BUTTON);
                        if let Some(id) = selected.clone().filter(|_| on && !root_chosen) {
                            let parent = saved.nodes.get(&id).and_then(|n| n.parent_source_id.clone());
                            if up || down {
                                outcome = Some(saved.move_sibling(&id, if up { Shift::Up } else { Shift::Down }).map(|c| (c, Vec::new())));
                            } else if left {
                                // Out one level: under the parent's parent.
                                // The standard behaviour puts it right after its old parent among the new siblings (EPS-ORDER-COPY-1).
                                outcome = Some(match &parent {
                                    None => Err(format!("EPS node {id} is already at the top level.")),
                                    Some(_) => saved.move_out(&id).map(|c| (c, Vec::new())),
                                });
                            } else if right {
                                // In one level: under the sibling above it.
                                let siblings = saved.children(parent.as_deref());
                                let above = siblings.iter().position(|s| *s == id).and_then(|at| at.checked_sub(1)).map(|at| siblings[at].clone());
                                outcome = Some(match above {
                                    None => Err(format!("EPS node {id} has no node above it to move under.")),
                                    Some(above) => reparent(saved, &id, Some(above)).map(|c| (c, Vec::new())),
                                });
                            }
                        }
                    });
                });
                crate::dialog_help::topic_text(ui, "dlg-dictionaries");
                // A row Add made is kept however it is left: by Close, by choosing another row, or by Add again. It used to
                // vanish without a word unless its name was typed (24 Dec, a first-time user's walk).
                if had_row && let Some(row) = pending.as_ref() {
                    if outcome.is_none() && (close || leave || next.is_some()) {
                        outcome = Some(add_row(saved, row));
                    }
                    match &outcome {
                        // The server's Preview comes first there, so that window stays.
                        Some(Ok(_)) => { self.keep_choice = leave || next.is_some(); close &= show_heading; }
                        Some(Err(_)) => close = false,
                        None => {}
                    }
                }
                if matches!(outcome, Some(Ok(_))) {
                    *pending = next;
                }
                let change = outcome.map(|result| result.map(|(change, created)| {
                    self.created = created;
                    change
                }));
                (close, change)
            }
            Mode::Placement { project, target } => {
                if show_heading { crate::theme::heading(ui, "Project Placement"); }
                ui.label(trs(format!("Project {project}")));
                choose_node(ui, "EPS destination", "Unplaced", target, saved, None);
                let (save, cancel) = crate::dialogs::footer(ui, "Save Placement");
                let mut change = empty(saved);
                if save {
                    if let Some(node) = target {
                        change.placements.insert(project.clone(), node.clone());
                    } else if saved.placements.contains_key(project) {
                        change.remove_placements.push(project.clone());
                    }
                }
                (cancel, save.then_some(Ok(change)))
            }
        }
    }
}

fn empty(saved: &Directory) -> Change {
    Change {
        expected_revision: saved.revision,
        nodes: BTreeMap::new(), placements: BTreeMap::new(),
        remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
    }
}

impl Draft {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        let (cancel, change) = self.editor.draw(ui, true);
        // Select Responsible Manager's choice is saved through the OBS directory's reviewed change (EPS managers).
        let manager = self.editor.manager_set.take().map(|(eps, manager)| {
            let store = app.store.as_mut().ok_or("The local workspace is closed.")?;
            let obs = store.obs()?;
            let mut eps_managers = BTreeMap::new();
            eps_managers.insert(eps.clone(), manager);
            let saved = store.apply_obs(&sam_domain::obs::Change { expected_revision: obs.revision, upsert: BTreeMap::new(), remove: Vec::new(), eps_managers })?;
            self.editor.obs = Some(saved);
            Ok::<_, String>(format!("Responsible Manager of EPS node {eps} saved."))
        });
        if let Some(Err(e)) = &manager {
            return (cancel, Some(Err(e.clone())));
        }
        // The root's EPS ID or EPS Name typed on its row: the workspace's root rename (as Projects > Details does).
        if let Some((id, name)) = self.editor.root_rename.take() {
            let result = (|| {
                let store = app.store.as_mut().ok_or("The local workspace is closed.")?;
                if store.path() != self.workspace || app.lan.active() {
                    return Err("The workspace changed. Reopen the EPS dialog.".to_owned());
                }
                let saved = store.rename_eps_root(self.editor.saved.revision, &id, &name)?;
                let root = saved.root_id().to_owned();
                self.editor.saved = saved;
                if let Mode::Node { selected, .. } = &mut self.editor.mode {
                    *selected = Some(root.clone());
                }
                let message = format!("Root EPS saved as {root} ({}).", self.editor.saved.root_name());
                Ok(match app.refresh_projects() {
                    Ok(()) => message,
                    Err(error) => format!("{message} Projects refresh failed: {error}"),
                })
            })();
            return (cancel, Some(result));
        }
        let result = change.map(|change| {
            let change = change?;
            let store = app.store.as_mut().ok_or("The local workspace is closed.")?;
            if store.path() != self.workspace || app.lan.active() {
                return Err("The workspace changed. Reopen the EPS dialog.".into());
            }
            let saved = store.apply_eps(change)?;
            let message = "EPS directory saved.".to_string();
            // The standard EPS dialog stays open across edits: the editor carries on from the saved directory,
            // with a node just made (or renamed) selected and a removed one no longer.
            self.editor.saved = saved;
            if let Mode::Node { selected, .. } = &mut self.editor.mode {
                if let Some(made) = self.editor.created.first().filter(|_| !self.editor.keep_choice) {
                    *selected = Some(made.clone());
                } else if selected.as_ref().is_some_and(|id| !self.editor.saved.nodes.contains_key(id)) {
                    *selected = None;
                }
            }
            match app.refresh_projects() {
                Ok(()) => Ok(message),
                Err(error) => Ok(format!("{message} Projects refresh failed: {error}")),
            }
        });
        (cancel, result.or(manager))
    }
}

#[derive(Debug)]
pub(crate) struct Shared {
    origin: String,
    namespaces: Option<Vec<String>>,
    namespace: Option<String>,
    directory: Option<Editor>,
    projects: Vec<String>,
    project: Option<String>,
    /// The request last sent for review, and the server's Preview of it awaiting Confirm.
    sent: Option<EpsRequest>,
    review: Option<(EpsRequest, EpsPreview)>,
    /// A re-selection started from the project catalog: find, open, then place this project.
    want: Option<Want>,
}

#[derive(Debug)]
struct Want {
    namespace: Option<String>,
    project: Option<String>,
    step: Step,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Discover,
    Pick,
    Open,
    Opened,
}

pub(crate) enum Operation {
    Discover,
    Open(String),
    Preview(String, EpsRequest),
    Save(String, PreviewCommit<EpsRequest>),
}

pub(crate) enum Response {
    Namespaces(Result<Vec<String>, RequestError>),
    Open(Result<ManagedEps, RequestError>),
    Preview(Result<EpsPreview, RequestError>),
    Save(Result<ManagedEps, RequestError>),
    ConnectionError(String),
}

impl Shared {
    pub(crate) fn new(origin: String) -> Self {
        Self {
            origin, namespaces: None, namespace: None, directory: None, projects: Vec::new(), project: None,
            sent: None, review: None, want: None,
        }
    }

    /// The shared EPS manager as Enterprise > EPS opens it: finds the namespaces this account manages and opens the
    /// directory straight away when there is only one.
    pub(crate) fn opened(origin: String) -> Self {
        let mut shared = Self::new(origin);
        shared.want = Some(Want { namespace: None, project: None, step: Step::Discover });
        shared
    }

    /// Re-select one shared project's EPS node from the catalog: the same review as the node editor.
    pub(crate) fn for_project(origin: String, namespace: Option<String>, project: String) -> Self {
        let mut shared = Self::new(origin);
        shared.want = Some(Want { namespace, project: Some(project), step: Step::Discover });
        shared
    }

    /// Open one managed namespace's directory straight away.
    pub(crate) fn for_namespace(origin: String, namespace: String) -> Self {
        let mut shared = Self::new(origin);
        shared.want = Some(Want { namespace: Some(namespace), project: None, step: Step::Discover });
        shared
    }

    pub(crate) fn reset_directory(&mut self) {
        self.review = None;
        self.sent = None;
        self.want = None;
        self.directory = None;
        self.projects.clear();
        self.project = None;
    }

    pub(crate) fn receive(&mut self, response: Response) -> Result<String, String> {
        let (result, message) = match response {
            Response::ConnectionError(error) => {
                self.reset_directory();
                return Err(error);
            }
            Response::Namespaces(namespaces) => {
                let namespaces = namespaces.map_err(|e| e.to_string());
                if let Some(want) = &mut self.want {
                    match &namespaces {
                        Ok(list) => {
                            let pick = want.namespace.clone().filter(|n| list.contains(n))
.or_else(|| (want.namespace.is_none() && list.len() == 1).then(|| list[0].clone()));
                            if let Some(pick) = pick {
                                self.namespace = Some(pick);
                                want.step = Step::Open;
                            } else {
                                want.step = Step::Pick;
                            }
                        }
                        Err(_) => self.want = None,
                    }
                }
                self.namespaces = Some(namespaces?);
                return Ok("Managed EPS namespaces loaded.".into());
            }
            Response::Preview(result) => {
                return match result {
                    Ok(preview) => {
                        let Some(request) = self.sent.take() else {
                            return Err("The Preview arrived without its request. Review the change again.".into());
                        };
                        self.review = Some((request, preview));
                        Ok("Review the changes, then Confirm to save them.".into())
                    }
                    Err(error) => {
                        self.sent = None;
                        self.after_failure(&error);
                        Err(error.to_string())
                    }
                };
            }
            Response::Open(result) => (result, "Shared EPS directory opened"),
            Response::Save(result) => (result, "Shared EPS directory saved"),
        };
        match result {
            Ok(result) => {
                let revision = result.directory.revision;
                self.review = None;
                self.projects = result.projects;
                let mut note = String::new();
                if let Some(want) = self.want.take().filter(|w| w.step == Step::Opened) {
                    match want.project {
                        Some(project) if self.projects.contains(&project) => self.project = Some(project),
                        Some(project) => note = format!(" Project {project} is not mapped in this EPS namespace."),
                        None => {}
                    }
                }
                self.directory = Some(Editor::new(result.directory, self.project.clone()));
                Ok(format!("{message} at revision {revision}.{note}"))
            }
            Err(error) => {
                self.after_failure(&error);
                Err(error.to_string())
            }
        }
    }

    fn after_failure(&mut self, error: &RequestError) {
        match error.status {
            Some(401 | 403) => {
                self.reset_directory();
                self.namespace = None;
                self.namespaces = None;
            }
            Some(422) => {}
            _ => self.reset_directory(),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Manage Shared EPS");
        self.origin = crate::sign_in_ui::fixed_origin(std::mem::take(&mut self.origin));
        crate::sign_in_ui::status(ui, &self.origin);
        if app.lan.busy() {
            ui.label(tr("Contacting the SAM server…"));
            return (false, None);
        }
        if let Some((request, preview)) = &self.review {
            return self.show_review(app, ui, ctx, request.clone(), preview.clone());
        }
        // The browser's server is the page's own address: shown, not editable.
        let origin = self.origin.clone();
        labelled_edit(ui, "SAM Server", &mut self.origin, cfg!(not(target_arch = "wasm32")));
        if self.origin != origin {
            *self = Self::new(self.origin.clone());
        }
        let mut operation = None;
        if let Some(want) = &mut self.want {
            match want.step {
                Step::Discover => {
                    want.step = Step::Pick;
                    operation = Some(Operation::Discover);
                }
                Step::Open => {
                    want.step = Step::Opened;
                    operation = self.namespace.clone().map(Operation::Open);
                }
                Step::Pick | Step::Opened => {}
            }
        }
        if operation.is_none()
            && ui.add_enabled(!self.origin.trim().is_empty(), crate::kit::cmd("Find Managed Namespaces")).clicked() {
            self.reset_directory();
            self.namespaces = None;
            self.namespace = None;
            operation = Some(Operation::Discover);
        }
        if let Some(namespaces) = &self.namespaces {
            if namespaces.is_empty() {
                ui.label(tr("This account has no EPS management grants."));
            } else {
                let previous = self.namespace.clone();
                egui::ComboBox::from_label(tr("EPS namespace"))
.selected_text(self.namespace.as_deref().unwrap_or("Select namespace"))
.show_ui(ui, |ui| {
                        for namespace in namespaces {
                            ui.selectable_value(&mut self.namespace, Some(namespace.clone()), namespace);
                        }
                    });
                if previous != self.namespace { self.reset_directory(); }
                if let Some(namespace) = &self.namespace
                    && ui.add(crate::kit::cmd("Open Directory")).clicked() {
                    operation = Some(Operation::Open(namespace.clone()));
                    self.reset_directory();
                }
            }
        }
        let close;
        if let Some(editor) = &mut self.directory {
            let previous = self.project.clone();
            egui::ComboBox::from_label(tr("EPS operation"))
.selected_text(self.project.as_deref().unwrap_or("Edit nodes"))
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.project, None, tr("Edit nodes"));
                    for project in &self.projects {
                        ui.selectable_value(&mut self.project, Some(project.clone()), trs(format!("Place {project}")));
                    }
                });
            if self.project != previous {
                editor.mode = Mode::for_project(&editor.saved, self.project.clone());
            }
            let (cancel, change) = editor.draw(ui, false);
            close = cancel;
            match change {
                Some(Ok(change)) => {
                    if change.nodes.is_empty() && change.placements.is_empty()
                        && change.remove_nodes.is_empty() && change.remove_placements.is_empty()
                        && change.order.is_none()
                    {
                        app.report(Ok("Project placement is unchanged.".into()));
                    } else if let Some(namespace) = &self.namespace {
                        let request = EpsRequest { change, new_nodes: editor.created.clone() };
                        self.sent = Some(request.clone());
                        operation = Some(Operation::Preview(namespace.clone(), request));
                    }
                }
                Some(Err(error)) => return (false, Some(Err(error))),
                None => {}
            }
        } else {
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        }
        let result = operation.and_then(|operation| {
            app.start_shared_eps(self.origin.trim().into(), operation, ctx).err().map(Err)
        });
        (close, result)
    }
}

impl Shared {
    /// Review Changes: the server's exact Preview. Confirm commits that Preview; Cancel sends nothing.
    fn show_review(
        &mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, request: EpsRequest, preview: EpsPreview,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Review Changes");
        ui.label(trs(format!("Shared EPS namespace {}", preview.namespace)));
        for line in &preview.lines {
            ui.label(told(line));
        }
        let (confirm, cancel) = crate::dialogs::footer(ui, "Confirm");
        if cancel {
            self.review = None;
            return (false, Some(Ok("Nothing was saved.".into())));
        }
        if !confirm {
            return (false, None);
        }
        self.review = None;
        let approval = PreviewCommit { request, preview_sha256: preview.preview_sha256 };
        let result = app.start_shared_eps(self.origin.trim().into(), Operation::Save(preview.namespace, approval), ctx)
.err().map(Err);
        (false, result)
    }
}
