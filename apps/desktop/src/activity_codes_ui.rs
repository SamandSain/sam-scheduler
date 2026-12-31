use crate::lang::{told, tr, trs, word};
use crate::{app::App, theme::*};
use crate::grid_role::GridRole;
use eframe::egui;
use sam_commands::Command;
use sam_domain::activity_codes::{ActivityCode, CodeValue};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Fields {
    pub id: String,
    pub name: String,
    pub length: String,
    pub description: String,
    parent_id: Option<String>,
    pub color: String,
}
#[derive(Debug)]
pub struct Draft {
    pub fields: Fields,
    original: Fields,
    pub code_id: Option<String>,
    pub replace: bool,
    pub discard: bool,
    move_parent: bool,
    set_color: bool,
}
impl Draft {
    pub fn definition(row: Option<&ActivityCode>) -> Self {
        let fields = Fields {
            id: row.map_or_else(String::new, |r| r.id.clone()),
            name: row.map_or_else(String::new, |r| r.name.clone()),
            length: row.map_or_else(String::new, |r| r.max_length.to_string()),
            description: String::new(),
            parent_id: None,
            color: String::new(),
        };
        Self {
            original: fields.clone(),
            fields,
            code_id: None,
            replace: row.is_some(),
            discard: false,
            move_parent: false,
            set_color: false,
        }
    }
    pub fn value(code_id: String, row: Option<&CodeValue>) -> Self {
        let fields = Fields {
            id: row.map_or_else(String::new, |r| r.id.clone()),
            name: row.map_or_else(String::new, |r| r.name.clone()),
            length: String::new(),
            description: row.map_or_else(String::new, |r| r.description.clone()),
            parent_id: row.and_then(|r| r.parent_id.clone()),
            color: row.and_then(|r| r.color.clone()).unwrap_or_default(),
        };
        Self {
            original: fields.clone(),
            fields,
            code_id: Some(code_id),
            replace: row.is_some(),
            discard: false,
            move_parent: false,
            set_color: false,
        }
    }
    fn color(code_id: String, row: &CodeValue) -> Self {
        let mut draft = Self::value(code_id, Some(row));
        draft.set_color = true;
        draft
    }
    fn move_parent(code_id: String, row: &CodeValue) -> Self {
        let mut draft = Self::value(code_id, Some(row));
        draft.move_parent = true;
        draft
    }
    pub fn changed(&self) -> bool {
        self.fields != self.original
    }
    pub fn command(&self) -> Result<Command, String> {
        if self.replace && self.fields.id != self.original.id {
            return Err("Code and value IDs stay fixed during replacement".into());
        }
        Ok(if let Some(code_id) = &self.code_id {
            if self.set_color {
                let typed = self.fields.color.trim().to_uppercase();
                Command::SetActivityCodeValueColor {
                    code_id: code_id.clone(),
                    id: self.fields.id.clone(),
                    color: if typed.is_empty() {
                        None
                    } else if typed.starts_with('#') {
                        Some(typed)
                    } else {
                        Some(format!("#{typed}"))
                    },
                }
            } else if self.move_parent {
                Command::SetActivityCodeValueParent {
                    code_id: code_id.clone(),
                    id: self.fields.id.clone(),
                    parent_id: self.fields.parent_id.clone(),
                }
            } else {
                Command::SaveActivityCodeValue {
                    code_id: code_id.clone(),
                    value: CodeValue {
                        id: self.fields.id.clone(),
                        name: self.fields.name.clone(),
                        description: self.fields.description.clone(),
                        parent_id: if self.replace {
                            None
                        } else {
                            self.fields.parent_id.clone()
                        },
                        // A replacement keeps the saved color; Color changes it.
                        color: None,
                    },
                    replace: self.replace,
                }
            }
        } else {
            if self.fields.length.is_empty()
                || !self.fields.length.bytes().all(|c| c.is_ascii_digit())
            {
                return Err("Enter a maximum value length from 1 to 255".into());
            }
            Command::SaveActivityCodeDefinition {
                id: self.fields.id.clone(),
                name: self.fields.name.clone(),
                max_length: self
.fields
.length
.parse()
.map_err(|_| "Enter a maximum value length from 1 to 255")?,
                replace: self.replace,
            }
        })
    }
}
/// The standard three scope radios: which activity codes the dialog lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    Global,
    Eps,
    #[default]
    Project,
}

#[derive(Debug, Default)]
pub struct Manager {
    /// Global and EPS list the workspace's saved code types beside the project's own (standalone); Project edits them.
    pub scope: Scope,
    pub selected: String,
    pub modify: bool,
    pub draft: Option<Draft>,
    pub remove: Option<(String, Option<String>)>,
    /// The code value picked in the list; the toolbar's Copy, Cut and Delete act on it (the standard toolbar).
    pub value: Option<String>,
    /// Set when the Global or EPS scope was picked; the dialog host then opens the company codes dialog.
    pub open_company: bool,
    /// The reference's code window over the project's own code types (r18, code_window.rs).
    pub codes: crate::code_window::State,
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
/// The swatch of a saved `#RRGGBB` value color.
fn swatch(color: &str) -> Option<egui::Color32> {
    if !sam_domain::activity_codes::valid_color(color) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&color[at..at + 2], 16).ok();
    Some(egui::Color32::from_rgb(channel(1)?, channel(3)?, channel(5)?))
}
fn field(ui: &mut egui::Ui, label: &str, value: &mut String, enabled: bool) {
    let l = ui.label(told(label));
    ui.add_enabled(
        enabled,
        egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, crate::layout::W_LONG)),
)
.labelled_by(l.id);
    ui.end_row();
}

fn value_tree(values: &[CodeValue]) -> Vec<(usize, &CodeValue)> {
    let mut children = BTreeMap::<Option<&str>, Vec<&CodeValue>>::new();
    for value in values {
        children
.entry(value.parent_id.as_deref())
.or_default()
.push(value);
    }
    let mut pending = Vec::new();
    if let Some(roots) = children.get(&None) {
        pending.extend(roots.iter().rev().map(|&value| (0, value)));
    }
    let mut tree = Vec::with_capacity(values.len());
    while let Some((depth, value)) = pending.pop() {
        tree.push((depth, value));
        if let Some(branch) = children.get(&Some(value.id.as_str())) {
            pending.extend(branch.iter().rev().map(|&child| (depth + 1, child)));
        }
    }
    tree
}

fn parent_choice(ui: &mut egui::Ui, code: &ActivityCode, draft: &mut Draft) {
    let tree = value_tree(&code.values);
    let mut excluded = BTreeSet::new();
    if draft.replace
        && let Some(start) = tree.iter().position(|(_, row)| row.id == draft.fields.id)
    {
        let (depth, row) = tree[start];
        excluded.insert(row.id.as_str());
        excluded.extend(
            tree[start + 1..]
.iter()
.take_while(|(n, _)| *n > depth)
.map(|(_, child)| child.id.as_str()),
);
    }
    let current = draft.fields.parent_id.as_deref().map_or_else(
        || "Root (no parent)".to_owned(),
        |id| {
            code.values.iter().find(|value| value.id == id).map_or_else(
                || id.to_owned(),
                |value| format!("{} | {}", value.id, value.name),
)
        },
);
    let label = ui.label(tr("Parent value"));
    egui::ComboBox::from_id_salt("activity-code-parent")
.width(crate::kit::within(ui, 280.))
.selected_text(word(current))
.show_ui(ui, |ui| {
            ui.selectable_value(&mut draft.fields.parent_id, None, tr("Root (no parent)"));
            for (depth, value) in tree {
                if !excluded.contains(value.id.as_str()) {
                    crate::kit::row(ui, |ui| {
                        ui.add_space(depth.min(8) as f32 * 12.);
                        ui.selectable_value(
                            &mut draft.fields.parent_id,
                            Some(value.id.clone()),
                            format!("{} | {}", value.id, value.name),
);
                    });
                }
            }
        })
.response
.labelled_by(label.id);
    ui.end_row();
}
impl App {
    /// The Global or EPS scope with a project open: the workspace's saved code types of that scope (EPS ones only for
    /// nodes above this project), next to a note of which the project already holds. A project takes a copy only
    /// through its own reviewed command (SaveActivityCodeDirectoryEntry); the types themselves are edited in the
    /// workspace window.
    fn activity_scope_view(&mut self, ui: &mut egui::Ui, m: &mut Manager) -> (bool, Option<Result<String, String>>) {
        use sam_domain::global_dictionaries::ProjectScope;
        let mut copy: Option<(sam_domain::activity_codes::ActivityCode, bool)> = None;
        let mut edit = false;
        {
            let (Some(store), Some(session)) = (&self.store, &self.session) else {
                // The browser try-out has no workspace of company-wide code types to show here.
                return (true, crate::app::tryout_locked("Using the company's shared code types").map(Ok));
            };
            let doc = session.document();
            let loaded = sam_commands::global_dictionaries::workspace_view(store).and_then(|view| store.eps_directory().map(|eps| (view, eps)));
            let (view, eps) = match loaded {
                Ok(pair) => pair,
                Err(e) => {
                    ui.colored_label(CRITICAL, told(e));
                    return (crate::list_dialog::close_button(ui), None);
                }
            };
            let own = sam_commands::activity_code_directory(doc).unwrap_or_default();
            let rows = sam_domain::global_dictionaries::project_activity_codes(&view.lists, &eps, &doc.input.project.id, &own);
            let want_eps = m.scope == Scope::Eps;
            let shown: Vec<_> = rows
.iter()
.filter(|r| match &r.scope {
                    ProjectScope::Global => !want_eps,
                    ProjectScope::Eps(_) => want_eps,
                    ProjectScope::Project => false,
                })
.collect();
            ui.small(if want_eps {
                tr("EPS activity codes of the workspace for the nodes this project sits under.")
            } else {
                tr("Global activity codes of the workspace.")
            });
            egui::ScrollArea::vertical().id_salt("activity-code-scope").max_height(260.).show(ui, |ui| {
                if shown.is_empty() {
                    // The standard message box when no global activity code exists.
                    ui.label(if want_eps {
                        tr("No EPS activity codes have been defined. Please click on the Modify button to add EPS activity codes, or select the Project option to view project activity codes.")
                    } else {
                        tr("No global activity codes have been defined. Please click on the Modify button to add global activity codes, or select the Project option to view project activity codes.")
                    });
                }
                for row in &shown {
                    let code = row.definition;
                    let held = own.iter().find(|c| c.id.eq_ignore_ascii_case(&code.id));
                    ui.push_id(&code.id, |ui| {
                        let scope = match &row.scope {
                            ProjectScope::Eps(node) => format!(" | EPS {node}"),
                            _ => String::new(),
                        };
                        crate::theme::strong(ui, trs(format!("{} | {} | Maximum length: {}{scope}", code.id, code.name, code.max_length)));
                        ui.label(told(if code.values.is_empty() {
                            "No values.".to_owned()
                        } else {
                            code.values.iter().map(|v| format!("{} | {}", v.id, v.name)).collect::<Vec<_>>().join(", ")
                        }));
                        crate::kit::row(ui, |ui| {
                            let caption = if held.is_some() { "Replace project copy" } else { "Copy to project" };
                            if ui.button(told(caption)).clicked() {
                                // The copy names its Global or EPS scope, so the project's files write it as
                                // The standard Global or EPS type.
                                let scope = match &row.scope {
                                    ProjectScope::Global => Some(sam_domain::global_dictionaries::CodeScope::Global),
                                    ProjectScope::Eps(node) => Some(sam_domain::global_dictionaries::CodeScope::Eps { eps_id: node.clone() }),
                                    ProjectScope::Project => None,
                                };
                                copy = Some((sam_domain::activity_codes::ActivityCode { scope, ..code.clone() }, held.is_some()));
                            }
                            if held.is_some() {
                                ui.small(tr("This project holds a copy."));
                            }
                        });
                        crate::kit::rule(ui);
                    });
                }
            });
            if ui.add(crate::kit::cmd("Modify...")).on_hover_text(tr("Open the workspace's Global and EPS activity codes")).clicked() {
                edit = true;
            }
        }
        if let Some((code, replace)) = copy {
            let id = code.id.clone();
            let result = self.apply(Command::SaveActivityCodeDirectoryEntry { code, replace });
            self.report(result.map(|()| format!("Activity code {id} copied into this project. Commit to keep it.")));
        }
        if edit && m.request_close() {
            m.open_company = true;
        }
        crate::kit::rule(ui);
        (crate::list_dialog::close_button(ui) && m.request_close(), None)
    }
    pub fn activity_codes_body(
        &mut self,
        ui: &mut egui::Ui,
        m: &mut Manager,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Activity Codes");
        crate::kit::row(ui, |ui| {
            // Standalone, Global and EPS list the workspace's saved code types beside the project's own, as the standard behaviour shows every
            // scope. On a shared server they are the company dictionaries (Enterprise > Company Codes): picking one opens
            // that dialog, which reads and saves them through its own reviewed route.
            let shared = self.lan.active();
            for (scope, label) in [(Scope::Global, "Global"), (Scope::Eps, "EPS")] {
                let on = !shared && m.scope == scope;
                if ui.add(egui::RadioButton::new(on, told(label))).clicked() && m.request_close() {
                    if shared {
                        m.open_company = true;
                    } else {
                        m.scope = scope;
                    }
                }
            }
            if ui.add(egui::RadioButton::new(shared || m.scope == Scope::Project, tr("Project"))).clicked() {
                m.scope = Scope::Project;
            }
        });
        if m.scope != Scope::Project && !self.lan.active() {
            return self.activity_scope_view(ui, m);
        }
        let Some(s) = &self.session else {
            return (true, None);
        };
        let rows = sam_commands::activity_code_directory(s.document());
        if let Err(e) = &rows {
            ui.colored_label(CRITICAL, told(e));
        }
        let supported = rows.is_ok();
        let rows = rows.unwrap_or_default();
        // r18: the project's Activity Codes in the reference's code window (code_window.rs), as Project, Resource and Role
        // Codes and the workspace's Activity Codes show theirs: the code type drop-down and Modify..., "Display: Current
        // Project's Values" over Code Value, Description and Color, and Close, Add, Delete, Cut, Copy, Paste, the four arrows
        // and Help. Each edit is one command, with Undo. (Before: the window shrank to a line with no grid until a code type was
        // chosen, and each value carried its own Edit, Up, Down and Color buttons.)
        if supported && m.draft.is_none() && m.remove.is_none() {
            let types: Vec<sam_domain::structure_codes::CodeType> = rows
.iter()
.map(|c| sam_domain::structure_codes::CodeType {
                    subject: sam_domain::structure_codes::Subject::Project,
                    id: c.id.clone(),
                    name: c.name.clone(),
                    max_length: c.max_length,
                    values: c.values.clone(),
                    secure: c.secure,
                    default_value_id: None,
                })
.collect();
            let shown = crate::code_window::show_for(ui, &mut m.codes, crate::code_window::Of::Activity("Project"), &types, &[], "dlg-dictionaries");
            let mut said: Option<Result<String, String>> = shown.error.map(Err);
            for edit in shown.edits {
                use crate::code_window::Edit;
                let mut commands = Vec::new();
                match edit {
                    Edit::SaveValue { code_id, value, replace } => commands.push(Command::SaveActivityCodeValue { code_id, value, replace }),
                    Edit::RemoveValue { code_id, id } => commands.push(Command::RemoveActivityCodeValue { code_id, id }),
                    Edit::MoveValue { code_id, id, direction } => commands.push(Command::MoveActivityCodeValue { code_id, id, direction }),
                    Edit::SetParent { code_id, id, parent_id } => commands.push(Command::SetActivityCodeValueParent { code_id, id, parent_id }),
                    Edit::SaveType { id, name, max_length, secure, replace } => {
                        let was_secure = rows.iter().find(|r| r.id == id).is_some_and(|r| r.secure);
                        commands.push(Command::SaveActivityCodeDefinition { id: id.clone(), name, max_length, replace });
                        if secure != was_secure {
                            commands.push(Command::SetActivityCodeSecure { id, secure });
                        }
                    }
                    Edit::RemoveType { id } => commands.push(Command::RemoveActivityCodeDefinition { id }),
                    Edit::MoveType { .. } => {
                        said = Some(Err("SAM keeps a project's activity code types in the order they were added.".into()));
                    }
                }
                for c in commands {
                    match self.apply(c) {
                        Ok(()) => {
                            said = Some(Ok(if self.lan.active() {
                                "Reading the shared Preview. Review Changes opens next; Confirm commits it.".into()
                            } else {
                                "Code changed. Commit saves it; Undo and Redo are available.".into()
                            }));
                        }
                        Err(e) => {
                            said = Some(Err(e));
                            break;
                        }
                    }
                }
            }
            return (shown.close && m.request_close(), said);
        }
        let selected = rows.iter().find(|r| r.id == m.selected);
        let mut command: Option<Result<Command, String>> = None;
        let mut back = false;
        if let Some(d) = &mut m.draft {
            crate::kit::rule(ui);
            if let Some(id) = &d.code_id {
                ui.label(trs(format!("Values for code {id}")));
            }
            crate::theme::strong(ui, if d.set_color {
                tr("Value color")
            } else if d.move_parent {
                tr("Move code value")
            } else {
                match (d.code_id.is_some(), d.replace) {
                    (false, false) => tr("Add code definition"),
                    (false, true) => tr("Edit code definition"),
                    (true, false) => tr("Add code value"),
                    (true, true) => tr("Edit code value"),
                }
            });
            crate::layout::form_grid("activity-code-fields")
.show(ui, |ui| {
                    if d.set_color {
                        ui.label(tr("Code value"));
                        ui.label(format!("{} | {}", d.fields.id, d.fields.name));
                        ui.end_row();
                        field(ui, "Color (#RRGGBB, blank for none)", &mut d.fields.color, true);
                        return;
                    }
                    if d.move_parent {
                        ui.label(tr("Code value"));
                        ui.label(format!("{} | {}", d.fields.id, d.fields.name));
                        ui.end_row();
                        if let Some(code) =
                            rows.iter().find(|row| Some(&row.id) == d.code_id.as_ref())
                        {
                            parent_choice(ui, code, d);
                        }
                        return;
                    }
                    field(
                        ui,
                        if d.code_id.is_some() {
                            "Value ID"
                        } else {
                            "Code ID"
                        },
                        &mut d.fields.id,
                        !d.replace,
);
                    field(
                        ui,
                        if d.code_id.is_some() {
                            "Code value"
                        } else {
                            "Code name"
                        },
                        &mut d.fields.name,
                        true,
);
                    if d.code_id.is_some() {
                        field(ui, "Description", &mut d.fields.description, true);
                        if !d.replace
                            && let Some(code) =
                                rows.iter().find(|row| Some(&row.id) == d.code_id.as_ref())
                        {
                            parent_choice(ui, code, d);
                        }
                    } else {
                        field(ui, "Maximum value length", &mut d.fields.length, true);
                    }
                });
            if d.code_id.is_none() {
                ui.small(tr("Local maximum: 1–255 characters."));
            }
            if d.discard {
                ui.colored_label(COPPER_TEXT, tr("Discard this unsaved code?"));
                crate::kit::row(ui, |ui| {
                    if ui.add(crate::kit::cmd("Discard code draft")).clicked() {
                        back = true;
                    }
                    if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                        d.discard = false;
                    }
                });
            } else {
                crate::kit::row(ui, |ui| {
                    let label = if d.set_color {
                        "Set color"
                    } else if d.move_parent {
                        "Move value"
                    } else {
                        match (d.code_id.is_some(), d.replace) {
                            (false, false) => "Add code",
                            (false, true) => "Replace code",
                            (true, false) => "Add value",
                            (true, true) => "Replace value",
                        }
                    };
                    if ui
.add_enabled(
                            supported && ((!d.move_parent && !d.set_color) || d.changed()),
                            crate::kit::cmd(label),
)
.clicked()
                    {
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
        } else if let Some((code, value)) = &m.remove {
            crate::kit::rule(ui);
            ui.label(if let Some(id) = value {
                trs(format!("Remove value {id} from code {code}?"))
            } else {
                trs(format!("Remove code {code}? Its values must be removed explicitly first."))
            });
            crate::kit::row(ui, |ui| {
                if ui
.add_enabled(supported, crate::kit::cmd("Confirm removal"))
.clicked()
                {
                    command = Some(Ok(if let Some(id) = value {
                        Command::RemoveActivityCodeValue {
                            code_id: code.clone(),
                            id: id.clone(),
                        }
                    } else {
                        Command::RemoveActivityCodeDefinition { id: code.clone() }
                    }));
                }
                if ui.add(crate::kit::cmd("Cancel removal")).clicked() {
                    back = true;
                }
            });
        } else if m.modify {
            crate::theme::strong(ui, tr("Project code definitions"));
            crate::kit::row(ui, |ui| {
                if ui
.add_enabled(supported, crate::kit::cmd("Add Code…"))
.clicked()
                {
                    m.draft = Some(Draft::definition(None));
                }
                // The standard Paste: a new code definition from the copied one (name and length), its ID still to be typed.
                let kept = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), "activity-code-definition");
                if ui.add_enabled(supported && kept.is_some(), crate::kit::cmd("Paste")).clicked() {
                    if let Some((name, length)) = kept {
                        let mut d = Draft::definition(None);
                        d.fields.name = name;
                        d.fields.length = length;
                        m.draft = Some(d);
                    }
                }
                if ui.add(crate::kit::cmd("Back to values")).clicked() {
                    m.modify = false;
                }
            });
            egui::ScrollArea::vertical()
.id_salt("activity-code-definitions")
.max_height(230.)
.show(ui, |ui| {
                    crate::layout::table_grid("activity-code-definitions-grid").num_columns(1).min_col_width(240.).show(ui, |ui| {
                        for row in &rows {
                            ui.push_id(&row.id, |ui| {
                                ui.label(trs(format!(
                                    "{} | {} | Maximum length: {}{}",
                                    row.id, row.name, row.max_length, if row.secure { " | Secure" } else { "" }
)));
                                crate::kit::row(ui, |ui| {
                                    // Marking or lifting needs the access item edit_secure_codes; the server says so when it is missing.
                                    let (label, secure) = if row.secure {
                                        (format!("Lift secure mark of {}", row.id), false)
                                    } else {
                                        (format!("Make code {} secure", row.id), true)
                                    };
                                    if ui.button(told(label)).clicked() {
                                        command = Some(Ok(Command::SetActivityCodeSecure { id: row.id.clone(), secure }));
                                    }
                                    if ui.button(trs(format!("Edit code {}…", row.id))).clicked() {
                                        m.draft = Some(Draft::definition(Some(row)));
                                    }
                                    if ui.button(trs(format!("Remove code {}…", row.id))).clicked() {
                                        m.remove = Some((row.id.clone(), None));
                                    }
                                    if ui.add(crate::kit::cmd("Copy")).clicked() {
                                        crate::dictionary_clipboard::keep(ui.ctx(), "activity-code-definition", (row.name.clone(), row.max_length.to_string()));
                                    }
                                    if ui.add(crate::kit::cmd("Cut")).clicked() {
                                        crate::dictionary_clipboard::keep(ui.ctx(), "activity-code-definition", (row.name.clone(), row.max_length.to_string()));
                                        m.remove = Some((row.id.clone(), None));
                                    }
                                });
                            crate::kit::rule(ui);
                        });
                        ui.end_row();
                        }
                    })
.as_grid(ui, "Activity Code Definitions - Global");
                });
        } else {
            crate::kit::row(ui, |ui| {
                let l = ui.label(tr("Activity Code"));
                egui::ComboBox::from_id_salt("activity-code-choice")
.width(crate::kit::within(ui, 280.))
.selected_text(selected.map_or_else(
                        || "Select a code".into(),
                        |r| format!("{} | {}", r.id, r.name),
))
.show_ui(ui, |ui| {
                        for row in &rows {
                            ui.selectable_value(
                                &mut m.selected,
                                row.id.clone(),
                                format!("{} | {}", row.id, row.name),
);
                        }
                    })
.response
.labelled_by(l.id);
                if ui
.add_enabled(supported, crate::kit::cmd("Modify…"))
.clicked()
                {
                    m.modify = true;
                }
            });
            if let Some(row) = rows.iter().find(|r| r.id == m.selected) {
                if row.secure {
                    ui.small(tr("Secure code type: changing it needs the edit secure codes access item."));
                }
                // The standard toolbar over the values list: Add, Copy, Cut, Paste, Delete (Copy, Cut and Delete act on the picked
                // value) and the Display menu (SAM shows the current project's values only).
                let picked = m.value.as_ref().and_then(|id| row.values.iter().find(|v| &v.id == id));
                let kept = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), "activity-code-value");
                crate::layout::button_strip(ui, |ui| {
                    if crate::layout::strip_button(ui, "Add").on_hover_text(tr("Add a code value")).clicked() {
                        m.draft = Some(Draft::value(row.id.clone(), None));
                    }
                    if crate::dialogs::side_button(ui, picked.is_some(), crate::kit::cmd("Copy").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                        if let Some(v) = picked {
                            crate::dictionary_clipboard::keep(ui.ctx(), "activity-code-value", (v.name.clone(), v.description.clone()));
                        }
                    }
                    if crate::dialogs::side_button(ui, picked.is_some(), crate::kit::cmd("Cut").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                        if let Some(v) = picked {
                            crate::dictionary_clipboard::keep(ui.ctx(), "activity-code-value", (v.name.clone(), v.description.clone()));
                            m.remove = Some((row.id.clone(), Some(v.id.clone())));
                        }
                    }
                    // The standard Paste: a new value from the copied one (name and description), its ID still to be typed.
                    if crate::dialogs::side_button(ui, kept.is_some(), crate::kit::cmd("Paste").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                        if let Some((name, description)) = kept {
                            let mut d = Draft::value(row.id.clone(), None);
                            d.fields.name = name;
                            d.fields.description = description;
                            m.draft = Some(d);
                        }
                    }
                    if crate::dialogs::side_button(ui, picked.is_some(), crate::kit::cmd("Delete").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                        if let Some(v) = picked {
                            m.remove = Some((row.id.clone(), Some(v.id.clone())));
                        }
                    }
                    crate::kit::display_caption(ui, "Current Project's Values");
                });
                egui::ScrollArea::vertical()
.id_salt("activity-code-values")
.max_height(300.)
.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
.show(ui, |ui| {
                        if row.values.is_empty() {
                            crate::list_dialog::empty_note(ui, "This code has no values yet. Choose Add to create the first one.");
                        }
                        for (depth, v) in value_tree(&row.values) {
                            let fill = crate::file_grid::RowFill::begin(ui);
                            ui.push_id(&v.id, |ui| {
                                crate::kit::row(ui, |ui| {
                                    ui.add_space(depth.min(8) as f32 * 16.);
                                    ui.vertical(|ui| {
                                        crate::kit::row(ui, |ui| {
                                            if let Some(color) = v.color.as_deref().and_then(swatch) {
                                                let (rect, _) = ui.allocate_exact_size(egui::vec2(14., 14.), egui::Sense::hover());
                                                ui.painter().rect_filled(rect, 2., color);
                                            }
                                            let is_picked = m.value.as_deref() == Some(v.id.as_str());
                                            if fill.cell(ui, is_picked, format!("{} | {}", v.id, v.name)).clicked() {
                                                m.value = Some(v.id.clone());
                                            }
                                        });
                                        if let Some(parent) = &v.parent_id {
                                            ui.small(trs(format!("Under {parent}")));
                                        }
                                        if !v.description.is_empty() {
                                            ui.label(&v.description);
                                        }
                                        crate::kit::row(ui, |ui| {
                                            if ui.add(crate::kit::cmd("Edit…")).accessible_name(trs(format!("Edit value {}…", v.id))).on_hover_text(tr("Edit this value")).clicked()
                                            {
                                                m.draft =
                                                    Some(Draft::value(row.id.clone(), Some(v)));
                                            }
                                            if ui.add(crate::kit::cmd("Move…")).accessible_name(trs(format!("Move value {}…", v.id))).on_hover_text(tr("Move this value under another value")).clicked()
                                            {
                                                m.draft =
                                                    Some(Draft::move_parent(row.id.clone(), v));
                                            }
                                            if ui.add(crate::kit::cmd("Up")).accessible_name(trs(format!("Move value {} up", v.id))).on_hover_text(tr("Move this value up")).clicked() {
                                                command = Some(Ok(Command::MoveActivityCodeValue {
                                                    code_id: row.id.clone(),
                                                    id: v.id.clone(),
                                                    direction: sam_domain::activity_codes::Direction::Up,
                                                }));
                                            }
                                            if ui.add(crate::kit::cmd("Down")).accessible_name(trs(format!("Move value {} down", v.id))).on_hover_text(tr("Move this value down")).clicked() {
                                                command = Some(Ok(Command::MoveActivityCodeValue {
                                                    code_id: row.id.clone(),
                                                    id: v.id.clone(),
                                                    direction: sam_domain::activity_codes::Direction::Down,
                                                }));
                                            }
                                            if ui.add(crate::kit::cmd("Color…")).accessible_name(trs(format!("Color {}…", v.id))).on_hover_text(tr("Choose this value's color")).clicked() {
                                                m.draft = Some(Draft::color(row.id.clone(), v));
                                            }
                                            if ui
.button(tr("Remove…"))
.accessible_name(trs(format!("Remove value {}…", v.id)))
.on_hover_text(tr("Remove this value"))
.clicked()
                                            {
                                                m.remove =
                                                    Some((row.id.clone(), Some(v.id.clone())));
                                            }
                                        });
                                    });
                                });
                                crate::kit::rule(ui);
                            });
                        }
                    });
            } else if supported {
                ui.label(tr("Select an activity code, or choose Modify to add one."));
            }
        }
        if back {
            m.draft = None;
            m.remove = None;
            self.dialog_error = None;
        }
        if let Some(c) = command {
            match c.and_then(|c| self.apply(c)) {
                Ok(()) => {
                    m.draft = None;
                    m.remove = None;
                    self.dialog_error = None;
                    self.report(Ok(if self.lan.active() {
                        "Reading the shared Preview. Review Changes opens next; Confirm commits it.".into()
                    } else {
                        "Code changed. Commit saves it; Undo and Redo are available.".into()
                    }));
                }
                Err(e) => return (false, Some(Err(e))),
            }
        }
        crate::kit::rule(ui);
        (crate::list_dialog::close_button(ui) && m.request_close(), None)
    }
}
