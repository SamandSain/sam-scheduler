//! Resource / Role Codes, window class TfrmActivityCodesMulti, and its Modify... window "<Subject> Code
//! Definitions", TfrmCodeTypeGrid). One source for both places SAM opens it: a project's own codes
//! (enterprise_codes_ui.rs) and the workspace's enterprise code dictionary with no project open
//! (global_dictionary_window.rs). The workspace's Global and EPS activity codes use it too:
//! The standard Activity Codes window is the same window class, with "Display: Current Project's Values", the value grid's
//! Code Value, Description and Color, and "Activity Code Definitions - Global" from Modify....
//!
//! The standard layout, one pane:
//! - top: the code type drop-down and Modify... beside it;
//! - left: "Display: <code type>" (the standard options menu) over the value grid, "<Subject> Code Value" and "Code
//!   Description", values as a tree; the selected row is edited in place (edits the grid's cells);
//! - right, one column: Close, Add, Delete, Cut, Copy, Paste, the standard four arrows (left and right move a value up and down
//!   the tree, up and down among its siblings) and Help.
//! With no code types the empty grid carries the standard message ("No role codes are defined. Click on Modify to add a new code
//! type."). Modify... opens the definitions window over this one: "Display: <Subject> Codes" over the grid
//! "<Subject> Code", "Secure Code", "Max Code Length" (edited in place), with Close, Add, Delete, Shift up, Shift down
//! and Help in the standard order.
//!
//! In SAM a value's `name` is the standard Code Value (the type's Max Code Length applies to it) and its `description` the standard Code
//! Description; `id` is SAM's own key, made from the Code Value when a value is added. The window only reports what was
//! asked (`Edit`); the caller applies it: a project through its reviewed codes command, the workspace through its
//! dictionary draft (`apply_to`) and Preview / Commit.
use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::grid_role::GridRole;
use eframe::egui;
use sam_domain::{
    activity_codes::{CodeValue, Direction},
    structure_codes::{CodeType, Subject},
};

/// The standard sizes: the value grid 353 x 374, the button column 108 wide, buttons 25 high, the arrows
/// block 108 x 43 (tall left and right arrows, up over down between them).
const GRID: egui::Vec2 = egui::vec2(353., 374.);
const BUTTON: egui::Vec2 = egui::vec2(108., 25.);
/// SAM's default Max Code Length for a new code type (the CODES-3 default).
const NEW_TYPE_LENGTH: u16 = 20;

/// Which of the standard code windows is drawn. The standard behaviour draws its Activity Codes window with the same window classes as the other
/// code subjects (TfrmActivityCodesMulti and, from Modify..., TfrmCodeTypeGrid "Activity Code Definitions - Global";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    /// One subject's code types: Project, Resource, Role or Assignment Codes.
    Subject(Subject),
    /// Activity code types of one scope; the text is the standard scope word in the definitions title ("Global", "EPS").
    Activity(&'static str),
}

impl Of {
    /// The window's id salt (one per window, so two windows never share egui state).
    fn salt(self) -> u8 {
        match self {
            Of::Subject(s) => s as u8,
            Of::Activity(_) => 100,
        }
    }
    /// The standard noun for the codes: "Project", "Resource", "Role", "Assignment" or "Activity".
    fn noun(self) -> &'static str {
        match self {
            Of::Subject(s) => title(s),
            Of::Activity(_) => "Activity",
        }
    }
    fn value_header(self) -> String {
        match self {
            Of::Subject(s) => value_header(s),
            Of::Activity(_) => "Code Value".into(),
        }
    }
    /// The value grid's second column: "Code Description", "Description" in Activity Codes.
    fn description_header(self) -> &'static str {
        match self {
            Of::Subject(_) => "Code Description",
            Of::Activity(_) => "Description",
        }
    }
    /// Activity code values carry a color (the standard third column, Color).
    fn colors(self) -> bool {
        matches!(self, Of::Activity(_))
    }
    fn no_types_message(self) -> String {
        match self {
            Of::Subject(s) => no_types_message(s),
            Of::Activity(_) => "No activity codes are defined. Click Modify to add a code type.".into(),
        }
    }
    /// The Display: caption over the value grid: The standard Activity Codes window reads "Display: Current Project's Values";
    /// the others name the shown code type.
    fn display_caption(self, shown: Option<&CodeType>) -> String {
        match (self, shown) {
            (Of::Activity(_), _) => "Display: Current Project's Values".into(),
            (Of::Subject(_), Some(t)) => format!("Display: {}", t.name),
            (Of::Subject(_), None) => "Display: All Codes".into(),
        }
    }
    fn definitions_title(self) -> String {
        match self {
            Of::Subject(s) => format!("{} Code Definitions", title(s)),
            Of::Activity(scope) => format!("Activity Code Definitions - {scope}"),
        }
    }
}

/// `#RRGGBB` as RGB, None when it is not one.
fn rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6)?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// The selected value row's cells as typed. `id` is None for the row Add started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Cells {
    id: Option<String>,
    parent: Option<String>,
    value: String,
    description: String,
    /// The value's color as `#RRGGBB` (activity codes; None elsewhere).
    color: Option<String>,
}

/// The selected definitions row's cells as typed. `id` is None for the row Add started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TypeCells {
    id: Option<String>,
    name: String,
    max_length: u16,
    secure: bool,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The code type the drop-down shows.
    pub(crate) type_id: String,
    /// The selected value of that type.
    pub(crate) value: Option<String>,
    cells: Option<Cells>,
    /// Values whose children are folded away (the standard tree; Display: Expand All / Collapse All).
    collapsed: std::collections::BTreeSet<String>,
    /// The definitions window (Modify...) is open.
    pub(crate) definitions: bool,
    def_type: Option<String>,
    def_cells: Option<TypeCells>,
}

/// What the planner asked for; the caller applies it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    SaveValue { code_id: String, value: CodeValue, replace: bool },
    RemoveValue { code_id: String, id: String },
    MoveValue { code_id: String, id: String, direction: Direction },
    SetParent { code_id: String, id: String, parent_id: Option<String> },
    SaveType { id: String, name: String, max_length: u16, secure: bool, replace: bool },
    RemoveType { id: String },
    MoveType { id: String, direction: Direction },
}

#[derive(Debug, Default)]
pub(crate) struct Shown {
    pub(crate) edits: Vec<Edit>,
    pub(crate) close: bool,
    /// A SAM item the caller added to the Display: menu (index into its `extras`), picked this frame.
    pub(crate) extra: Option<usize>,
    pub(crate) error: Option<String>,
}

fn title(subject: Subject) -> &'static str {
    match subject {
        Subject::Project => "Project",
        Subject::Resource => "Resource",
        Subject::Role => "Role",
        Subject::Assignment => "Assignment",
    }
}

/// headers).
fn value_header(subject: Subject) -> String {
    match subject {
        Subject::Project => "Code Value".into(),
        other => format!("{} Code Value", title(other)),
    }
}

/// The standard message when the window opens with no code type.
pub(crate) fn no_types_message(subject: Subject) -> String {
    format!("No {} codes are defined. Click Modify to add a code type.", subject.label())
}

/// A key for a new value or type made from what the planner typed: ASCII letters, digits, dots, underscores and
/// hyphens (SAM's code identity rule), at most 40 characters, not taken (ignoring case).
pub(crate) fn new_id(text: &str, stem: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut base: String = text
.trim()
.chars()
.map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c.to_ascii_uppercase() } else { '_' })
.collect();
    base = base.trim_matches('_').chars().take(36).collect();
    if base.is_empty() {
        base = stem.to_owned();
    }
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|c| !taken(c)).unwrap_or(base)
}

/// The values of `t` in tree order with their depth, children under their parent in stored order.
fn tree(t: &CodeType) -> Vec<(usize, &CodeValue)> {
    crate::compat_dictionary::tree_order(&t.values, |v| v.id.as_str(), |v| v.parent_id.as_deref())
.into_iter()
.map(|(depth, i)| (depth, &t.values[i]))
.collect()
}

/// `id` and every value under it, the deepest first (the order a Delete removes them in).
pub(crate) fn subtree_deepest_first(t: &CodeType, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(t: &CodeType, id: &str, out: &mut Vec<String>, guard: usize) {
        if guard > t.values.len() {
            return;
        }
        for child in t.values.iter().filter(|v| v.parent_id.as_deref() == Some(id)) {
            walk(t, &child.id, out, guard + 1);
        }
        out.push(id.to_owned());
    }
    walk(t, id, &mut out, 0);
    out
}

/// Where the standard arrows would move value `id` of `t`: (left: the parent's parent, right: the sibling above as the new
/// parent, up: a sibling above exists, down: a sibling below exists). `left` is Some(None) for "to the top level".
#[allow(clippy::type_complexity)]
fn arrow_targets(t: &CodeType, id: &str) -> (Option<Option<String>>, Option<String>, bool, bool) {
    let Some(v) = t.values.iter().find(|v| v.id == id) else { return (None, None, false, false) };
    let siblings: Vec<&CodeValue> = t.values.iter().filter(|o| o.parent_id == v.parent_id).collect();
    let at = siblings.iter().position(|o| o.id == v.id).unwrap_or(0);
    let left = v.parent_id.as_ref().map(|p| t.values.iter().find(|o| &o.id == p).and_then(|o| o.parent_id.clone()));
    let right = at.checked_sub(1).map(|i| siblings[i].id.clone());
    (left, right, at > 0, at + 1 < siblings.len())
}

impl State {
    /// The type the drop-down shows, kept to one of `types` (the first when the shown one is gone).
    fn settle(&mut self, types: &[CodeType]) {
        if !types.iter().any(|t| t.id == self.type_id) {
            self.type_id = types.first().map(|t| t.id.clone()).unwrap_or_default();
            self.value = None;
            self.cells = None;
        }
        let shown = types.iter().find(|t| t.id == self.type_id);
        let pending_new = self.cells.as_ref().is_some_and(|c| c.id.is_none());
        if !pending_new {
            // The standard behaviour selects the first row of a list when it is shown.
            let valid = self.value.as_ref().is_some_and(|id| shown.is_some_and(|t| t.values.iter().any(|v| &v.id == id)));
            if !valid {
                self.value = shown.and_then(|t| tree(t).first().map(|(_, v)| v.id.clone()));
                self.cells = None;
            }
        }
        if self.cells.is_none()
            && let (Some(t), Some(id)) = (shown, self.value.as_ref())
            && let Some(v) = t.values.iter().find(|v| &v.id == id)
        {
            self.cells = Some(Cells { id: Some(v.id.clone()), parent: v.parent_id.clone(), value: v.name.clone(), description: v.description.clone(), color: v.color.clone() });
        }
    }

    /// The typed cells as an edit, when they differ from what is stored (a new row needs a Code Value).
    fn commit_cells(&mut self, types: &[CodeType], edits: &mut Vec<Edit>) {
        let Some(cells) = self.cells.clone() else { return };
        let Some(t) = types.iter().find(|t| t.id == self.type_id) else { return };
        let value = cells.value.trim().to_owned();
        let description = cells.description.trim().to_owned();
        match cells.id.clone() {
            Some(id) => {
                let Some(v) = t.values.iter().find(|v| v.id == id) else { return };
                if v.name == value && v.description == description && v.color == cells.color {
                    return;
                }
                if value.is_empty() {
                    // The standard behaviour refuses an empty Code Value; the stored one stays.
                    self.cells = Some(Cells { value: v.name.clone(), ..cells });
                    return;
                }
                edits.push(Edit::SaveValue {
                    code_id: t.id.clone(),
                    value: CodeValue { name: value, description, color: cells.color.clone(), ..v.clone() },
                    replace: true,
                });
            }
            None => {
                if value.is_empty() {
                    self.cells = None;
                    self.value = None;
                    return;
                }
                let id = new_id(&value, "VALUE", |c| t.values.iter().any(|v| v.id.eq_ignore_ascii_case(c)));
                edits.push(Edit::SaveValue {
                    code_id: t.id.clone(),
                    value: CodeValue { id: id.clone(), name: value.clone(), description: description.clone(), parent_id: cells.parent.clone(), color: cells.color.clone() },
                    replace: false,
                });
                self.value = Some(id.clone());
                self.cells = Some(Cells { id: Some(id), parent: cells.parent, value, description, color: cells.color });
            }
        }
    }

    fn select(&mut self, types: &[CodeType], id: &str, edits: &mut Vec<Edit>) {
        self.commit_cells(types, edits);
        self.value = Some(id.to_owned());
        self.cells = None;
    }

    fn commit_type_cells(&mut self, types: &[CodeType], edits: &mut Vec<Edit>) {
        let Some(cells) = self.def_cells.clone() else { return };
        let name = cells.name.trim().to_owned();
        match cells.id.clone() {
            Some(id) => {
                let Some(t) = types.iter().find(|t| t.id == id) else { return };
                if t.name == name && t.max_length == cells.max_length && t.secure == cells.secure {
                    return;
                }
                if name.is_empty() {
                    self.def_cells = Some(TypeCells { name: t.name.clone(), ..cells });
                    return;
                }
                edits.push(Edit::SaveType { id, name, max_length: cells.max_length, secure: cells.secure, replace: true });
            }
            None => {
                if name.is_empty() {
                    self.def_cells = None;
                    self.def_type = None;
                    return;
                }
                let id = new_id(&name, "CODE", |c| types.iter().any(|t| t.id.eq_ignore_ascii_case(c)));
                edits.push(Edit::SaveType { id: id.clone(), name: name.clone(), max_length: cells.max_length, secure: cells.secure, replace: false });
                self.def_type = Some(id.clone());
                self.def_cells = Some(TypeCells { id: Some(id.clone()), name, ..cells });
                if self.type_id.is_empty() {
                    self.type_id = id;
                }
            }
        }
    }
}

fn sized(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, crate::kit::cmd(text).min_size(BUTTON)).clicked()
}

/// The standard options menu over a grid: its captions (greyed where SAM has nothing behind them), Expand All and Collapse All,
/// then the caller's own items after a separator. Returns (expand all, collapse all, extra picked).
fn display_menu(ui: &mut egui::Ui, caption: &str, tree_items: bool, extras: &[&str]) -> (bool, bool, Option<usize>) {
    let (mut expand, mut collapse, mut extra) = (false, false, None);
    crate::kit::display_menu(ui, caption, |ui| {
        let off = |ui: &mut egui::Ui, text: &str| {
            ui.add_enabled(false, crate::kit::cmd(text)).on_disabled_hover_text(tr("Not in SAM's version of this window: the list keeps its own columns, font and order"));
        };
        if tree_items {
            off(ui, "Chart View");
            crate::kit::rule(ui);
        }
        off(ui, "Find");
        off(ui, "Find Next");
        off(ui, "Print Preview");
        if tree_items {
            crate::kit::rule(ui);
            for text in ["Arrange Children", "Align Children"] {
                off(ui, text);
            }
            crate::kit::rule(ui);
            for text in ["Columns...", "Table Font and Row...", "Chart Box Template", "Chart Font and Colors...", "Filters...", "Zoom"] {
                off(ui, text);
            }
            crate::kit::rule(ui);
            if ui.add(crate::kit::cmd("Expand All")).clicked() {
                expand = true;
                ui.close();
            }
            if ui.add(crate::kit::cmd("Collapse All")).clicked() {
                collapse = true;
                ui.close();
            }
        }
        if !extras.is_empty() {
            crate::kit::rule(ui);
            for (i, text) in extras.iter().enumerate() {
                if ui.button(told(*text)).clicked() {
                    extra = Some(i);
                    ui.close();
                }
            }
        }
    });
    (expand, collapse, extra)
}

/// Draws the code window for `subject` over `types` (that subject's code types in their order). `extras` are SAM's own
/// items, listed last in the Display: menu; `help` is the help topic of the Help button. Draws the definitions window
/// too while it is open.
pub(crate) fn show(ui: &mut egui::Ui, state: &mut State, subject: Subject, types: &[CodeType], extras: &[&str], help: &'static str) -> Shown {
    show_for(ui, state, Of::Subject(subject), types, extras, help)
}

/// The Color cell of an activity code value: a swatch, or the standard color choice on the row being edited. True when the
/// color was changed.
fn color_cell(ui: &mut egui::Ui, color: &mut Option<String>, editing: bool) -> bool {
    if editing {
        let mut c = color.as_deref().and_then(rgb).unwrap_or([255, 255, 255]);
        let r = ui.color_edit_button_srgb(&mut c).on_hover_text(tr("Color")).accessible_name(tr("Color"));
        if r.changed() {
            *color = Some(hex(c));
            return true;
        }
        return false;
    }
    match color.as_deref().and_then(rgb) {
        Some([r, g, b]) => {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(28., 14.), egui::Sense::hover());
            ui.painter().rect_filled(rect, 2., egui::Color32::from_rgb(r, g, b));
        }
        None => {
            ui.label("");
        }
    }
    false
}

/// Draws the code window `of` over `types` (its code types in their order): a subject's codes, or the activity codes
/// of one scope (the caller draws the standard Global / EPS / Project radios above it).
pub(crate) fn show_for(ui: &mut egui::Ui, state: &mut State, of: Of, types: &[CodeType], extras: &[&str], help: &'static str) -> Shown {
    let mut out = Shown::default();
    state.settle(types);
    let slot = format!("code-window-values-{of:?}");
    let shown = types.iter().find(|t| t.id == state.type_id);
    let selected = shown.and_then(|t| state.value.as_ref().and_then(|id| t.values.iter().find(|v| &v.id == id)));
    let has_children = |t: &CodeType, id: &str| t.values.iter().any(|v| v.parent_id.as_deref() == Some(id));
    let (mut add, mut delete, mut cut, mut copy, mut paste) = (false, false, false, false, false);
    let (mut left, mut right, mut up, mut down) = (false, false, false, false);
    // The standard arrangement: the code type drop-down (no caption) over
    // Display and the grid, and Modify... heading the button column, level with the drop-down.
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(GRID.x);
            ui.horizontal(|ui| {
                let before = state.type_id.clone();
                let mut picked = before.clone();
                egui::ComboBox::from_id_salt(("code-window-type", of.salt()))
.width(281.)
.selected_text(shown.map(|t| t.name.clone()).unwrap_or_else(|| if types.is_empty() { "No code types yet".into() } else { "Choose a code type".into() }))
.show_ui(ui, |ui| {
                        for t in types {
                            ui.selectable_value(&mut picked, t.id.clone(), &t.name);
                        }
                    })
.response
.on_hover_text(trs(format!("{} code", of.noun()))).accessible_name(tr("Code type"));
                if picked != before {
                    state.commit_cells(types, &mut out.edits);
                    state.type_id = picked;
                    state.value = None;
                    state.cells = None;
                }
            });
            let caption = of.display_caption(shown);
            let (expand, collapse, extra) = display_menu(ui, &caption, true, extras);
            if expand {
                state.collapsed.clear();
            }
            if collapse && let Some(t) = shown {
                state.collapsed = t.values.iter().filter(|v| has_children(t, &v.id)).map(|v| v.id.clone()).collect();
            }
            out.extra = extra;
            let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                ui.set_min_size(GRID - egui::vec2(12., 12.));
                egui::ScrollArea::vertical().id_salt(("code-window-grid", of.salt())).max_height(GRID.y - 12.).show(ui, |ui| {
                    let _rows = crate::kit::ListRows::begin(ui);
                    crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid(("code-window-values", of.salt())).num_columns(if of.colors() { 3 } else { 2 }).striped(true).min_col_width(if of.colors() { 40. } else { 150. })
.show(ui, |ui| {
                            crate::theme::strong(ui, of.value_header());
                            crate::theme::strong(ui, of.description_header());
                            if of.colors() {
                                crate::theme::strong(ui, tr("Color"));
                            }
                            ui.end_row();
                            // The empty list's note is drawn under the grid, wrapped to the list's width (window rules 3 and 8: a
                            // note inside the first column widened the list past its Display bar).
                            let Some(t) = shown else {
                                return;
                            };
                            let mut hide_below: Option<usize> = None;
                            let mut clicked: Option<String> = None;
                            for (depth, v) in tree(t) {
                                if let Some(d) = hide_below {
                                    if depth > d {
                                        continue;
                                    }
                                    hide_below = None;
                                }
                                if state.collapsed.contains(&v.id) {
                                    hide_below = Some(depth);
                                }
                                let editing = state.cells.as_ref().is_some_and(|c| c.id.as_deref() == Some(v.id.as_str()));
                                ui.horizontal(|ui| {
                                    ui.add_space(14. * depth as f32);
                                    if has_children(t, &v.id) {
                                        let shut = state.collapsed.contains(&v.id);
                                        if crate::theme::tree_toggle(ui, shut).accessible_name(format!("{} {}", if shut { "Expand" } else { "Collapse" }, v.name)).clicked() {
                                            if shut {
                                                state.collapsed.remove(&v.id);
                                            } else {
                                                state.collapsed.insert(v.id.clone());
                                            }
                                        }
                                    }
                                    if editing {
                                        if let Some(c) = state.cells.as_mut() {
                                            let r = ui.add(egui::TextEdit::singleline(&mut c.value).cell_width(130.)).accessible_name(of.value_header());
                                            if r.lost_focus() {
                                                state.commit_cells(types, &mut out.edits);
                                            }
                                        }
                                    } else if ui.selectable_label(false, &v.name).accessible_name(v.name.clone()).clicked() {
                                        clicked = Some(v.id.clone());
                                    }
                                });
                                if editing {
                                    if let Some(c) = state.cells.as_mut() {
                                        let r = ui.add(egui::TextEdit::singleline(&mut c.description).cell_width(150.)).accessible_name(of.description_header());
                                        if r.lost_focus() {
                                            state.commit_cells(types, &mut out.edits);
                                        }
                                    }
                                } else if {
                                    let cell = ui.selectable_label(false, &v.description);
                                    // A blank description has no text to read: name it by its column and value.
                                    let cell = if v.description.trim().is_empty() { cell.accessible_name(trs(format!("{} of {} (blank)", of.description_header(), v.name))) } else { cell };
                                    cell.clicked()
                                } {
                                    clicked = Some(v.id.clone());
                                }
                                if of.colors() {
                                    let changed = match state.cells.as_mut().filter(|_| editing) {
                                        Some(c) => color_cell(ui, &mut c.color, true),
                                        None => color_cell(ui, &mut v.color.clone(), false),
                                    };
                                    if changed {
                                        state.commit_cells(types, &mut out.edits);
                                    }
                                }
                                ui.end_row();
                            }
                            // The row Add started, at the foot of the grid until its Code Value is typed.
                            if state.cells.as_ref().is_some_and(|c| c.id.is_none()) {
                                if let Some(c) = state.cells.as_mut() {
                                    let r = ui.add(egui::TextEdit::singleline(&mut c.value).cell_width(150.).hint_text(tr("(New)"))).accessible_name(of.value_header());
                                    if r.lost_focus() {
                                        state.commit_cells(types, &mut out.edits);
                                    }
                                }
                                if let Some(c) = state.cells.as_mut() {
                                    let r = ui.add(egui::TextEdit::singleline(&mut c.description).cell_width(150.)).accessible_name(of.description_header());
                                    if r.lost_focus() {
                                        state.commit_cells(types, &mut out.edits);
                                    }
                                }
                                if of.colors()
                                    && let Some(c) = state.cells.as_mut()
                                {
                                    // A new row's color is kept with it when its Code Value is typed.
                                    color_cell(ui, &mut c.color, true);
                                }
                                ui.end_row();
                            }
                            if let Some(id) = clicked {
                                state.select(types, &id, &mut out.edits);
                            }
                        }))
.as_grid(ui, &crate::lang::trs(format!("{} Code Values", of.noun())));
                    let note = match shown {
                        None if types.is_empty() => Some(of.no_types_message()),
                        None => Some("Choose a code type above to see its values.".to_owned()),
                        Some(t) if t.values.is_empty() && state.cells.is_none() => Some("This code has no values yet. Choose Add to create the first one.".to_owned()),
                        Some(_) => None,
                    };
                    if let Some(note) = note {
                        crate::file_grid::empty_note(ui, &note);
                    }
                });
            });
            crate::compat_dictionary::mark_grid(ui, frame.response.rect, &format!("{} Codes", of.noun()));
        });
        ui.vertical(|ui| {
            ui.set_width(BUTTON.x);
            // drop-down; Close level with Display).
            if sized(ui, true, "Modify...") {
                state.commit_cells(types, &mut out.edits);
                state.definitions = true;
                state.def_type = shown.map(|t| t.id.clone()).or_else(|| types.first().map(|t| t.id.clone()));
                state.def_cells = None;
            }
            out.close = sized(ui, true, "Close");
            add = sized(ui, shown.is_some(), "Add");
            delete = sized(ui, selected.is_some(), "Delete");
            let kept = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), &slot);
            cut = sized(ui, selected.is_some(), "Cut");
            copy = sized(ui, selected.is_some(), "Copy");
            paste = sized(ui, shown.is_some() && kept.is_some(), "Paste");
            ui.add_space(crate::layout::SP_XS);
            let (to_left, to_right, can_up, can_down) = match (shown, selected) {
                (Some(t), Some(v)) => arrow_targets(t, &v.id),
                _ => (None, None, false, false),
            };
            let pressed = crate::list_dialog::move_buttons(ui, crate::compat_dictionary::TreeArrows { left: to_left.is_some(), right: to_right.is_some(), up: can_up, down: can_down });
            (left, up, down, right) = (pressed.left, pressed.up, pressed.down, pressed.right);
            ui.add_space(crate::layout::SP_XS);
            crate::dialog_help::column_button(ui, help, BUTTON);
        });
    });
    crate::dialog_help::topic_text(ui, help);
    if let Some(t) = shown {
        if let Some(v) = selected.cloned() {
            let (to_left, to_right, _, _) = arrow_targets(t, &v.id);
            if left || right || up || down || delete || cut {
                state.commit_cells(types, &mut out.edits);
            }
            if left && let Some(to) = to_left {
                out.edits.push(Edit::SetParent { code_id: t.id.clone(), id: v.id.clone(), parent_id: to });
            } else if right && let Some(to) = to_right {
                out.edits.push(Edit::SetParent { code_id: t.id.clone(), id: v.id.clone(), parent_id: Some(to) });
            } else if up || down {
                out.edits.push(Edit::MoveValue { code_id: t.id.clone(), id: v.id.clone(), direction: if up { Direction::Up } else { Direction::Down } });
            }
            if copy || cut {
                crate::dictionary_clipboard::keep(ui.ctx(), &slot, (v.name.clone(), v.description.clone()));
            }
            if delete || cut {
                // The standard behaviour deletes the value with the values under it.
                for id in subtree_deepest_first(t, &v.id) {
                    out.edits.push(Edit::RemoveValue { code_id: t.id.clone(), id });
                }
                state.value = None;
                state.cells = None;
            }
        }
        if add {
            state.commit_cells(types, &mut out.edits);
            // The standard Add starts a new value at the selected value's level.
            let parent = selected.and_then(|v| v.parent_id.clone());
            state.value = None;
            state.cells = Some(Cells { id: None, parent, value: String::new(), description: String::new(), color: None });
        }
        if paste && let Some((name, description)) = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), &slot) {
            state.commit_cells(types, &mut out.edits);
            let taken = |n: &str| t.values.iter().any(|v| v.name.eq_ignore_ascii_case(n));
            let mut value = name.clone();
            let mut n = 1;
            while taken(&value) {
                n += 1;
                value = format!("{name}{n}");
            }
            let id = new_id(&value, "VALUE", |c| t.values.iter().any(|v| v.id.eq_ignore_ascii_case(c)));
            let parent_id = selected.and_then(|v| v.parent_id.clone());
            out.edits.push(Edit::SaveValue { code_id: t.id.clone(), value: CodeValue { id: id.clone(), name: value, description, parent_id, color: None }, replace: false });
            state.value = Some(id);
            state.cells = None;
        }
    }
    if out.close {
        state.commit_cells(types, &mut out.edits);
    }
    if state.definitions {
        definitions(ui.ctx(), state, of, types, help, &mut out);
    }
    out
}

/// The standard "<Subject> Code Definitions" window (Modify...), over the code window.
fn definitions(ctx: &egui::Context, state: &mut State, of: Of, types: &[CodeType], help: &'static str, out: &mut Shown) {
    if state.def_cells.is_none()
        && let Some(t) = state.def_type.as_ref().and_then(|id| types.iter().find(|t| &t.id == id))
    {
        state.def_cells = Some(TypeCells { id: Some(t.id.clone()), name: t.name.clone(), max_length: t.max_length, secure: t.secure });
    }
    let picked = state.def_type.as_ref().and_then(|id| types.iter().find(|t| &t.id == id)).cloned();
    let (mut close, mut add, mut delete, mut shift_up, mut shift_down) = (false, false, false, false, false);
    let window = crate::theme::Modal::new(egui::Id::new(("code-window-definitions", of.salt()))).show(ctx, |ui| {
        ui.set_min_width(560.);
        crate::theme::heading(ui, of.definitions_title());
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(420.);
                display_menu(ui, &format!("Display: {} Codes", of.noun()), false, &[]);
                let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.set_min_size(egui::vec2(408., 300.));
                    egui::ScrollArea::vertical().id_salt(("code-window-definitions-grid", of.salt())).max_height(300.).show(ui, |ui| {
                        let _rows = crate::kit::ListRows::begin(ui);
                        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid(("code-window-definitions-rows", of.salt())).num_columns(3).striped(true)
.show(ui, |ui| {
                                crate::theme::strong(ui, trs(format!("{} Code", of.noun())));
                                crate::theme::strong(ui, tr("Secure Code"));
                                crate::theme::strong(ui, tr("Max Code Length"));
                                ui.end_row();
                                let mut clicked: Option<String> = None;
                                for t in types {
                                    let editing = state.def_cells.as_ref().is_some_and(|c| c.id.as_deref() == Some(t.id.as_str()));
                                    if editing {
                                        type_cells(ui, state, types, &mut out.edits, of);
                                    } else {
                                        if ui.selectable_label(false, &t.name).clicked() {
                                            clicked = Some(t.id.clone());
                                        }
                                        ui.add_enabled(false, egui::Checkbox::without_text(&mut t.secure.clone())).accessible_name(trs(format!("{} Secure Code", t.name))).on_disabled_hover_text(tr("Select the code to change it"));
                                        ui.label(t.max_length.to_string());
                                    }
                                    ui.end_row();
                                }
                                if state.def_cells.as_ref().is_some_and(|c| c.id.is_none()) {
                                    type_cells(ui, state, types, &mut out.edits, of);
                                    ui.end_row();
                                }
                                if let Some(id) = clicked {
                                    state.commit_type_cells(types, &mut out.edits);
                                    state.def_type = Some(id);
                                    state.def_cells = None;
                                }
                            }))
.as_grid(ui, &format!("{} Code Definitions", of.noun()));
                    });
                });
                crate::compat_dictionary::mark_grid(ui, frame.response.rect, &format!("{} Code Definitions", of.noun()));
            });
            ui.vertical(|ui| {
                ui.set_width(BUTTON.x);
                close = sized(ui, true, "Close");
                add = sized(ui, true, "Add");
                delete = sized(ui, picked.is_some(), "Delete");
                let at = picked.as_ref().and_then(|p| types.iter().position(|t| t.id == p.id));
                shift_up = sized(ui, at.is_some_and(|i| i > 0), "Shift up");
                shift_down = sized(ui, at.is_some_and(|i| i + 1 < types.len()), "Shift down");
                crate::dialog_help::column_button(ui, help, BUTTON);
            });
        });
        crate::dialog_help::topic_text(ui, help);
    });
    if add {
        state.commit_type_cells(types, &mut out.edits);
        state.def_type = None;
        state.def_cells = Some(TypeCells { id: None, name: String::new(), max_length: NEW_TYPE_LENGTH, secure: false });
    }
    if let Some(t) = &picked {
        if shift_up || shift_down {
            state.commit_type_cells(types, &mut out.edits);
            out.edits.push(Edit::MoveType { id: t.id.clone(), direction: if shift_up { Direction::Up } else { Direction::Down } });
        }
        if delete {
            // The standard behaviour deletes the code with its values.
            for root in t.values.iter().filter(|v| v.parent_id.is_none()) {
                for id in subtree_deepest_first(t, &root.id) {
                    out.edits.push(Edit::RemoveValue { code_id: t.id.clone(), id });
                }
            }
            out.edits.push(Edit::RemoveType { id: t.id.clone() });
            state.def_type = None;
            state.def_cells = None;
            if state.type_id == t.id {
                state.type_id.clear();
            }
        }
    }
    if close || crate::kit::dismissed(&window) {
        state.commit_type_cells(types, &mut out.edits);
        state.definitions = false;
        state.def_cells = None;
    }
}

/// The selected definitions row edited in place: the code's name, its Secure Code mark and its Max Code Length.
fn type_cells(ui: &mut egui::Ui, state: &mut State, types: &[CodeType], edits: &mut Vec<Edit>, of: Of) {
    let mut commit = false;
    if let Some(c) = state.def_cells.as_mut() {
        let r = ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(crate::layout::W_MEDIUM).hint_text(tr("(New)"))).accessible_name(trs(format!("{} Code", of.noun())));
        commit |= r.lost_focus();
        commit |= ui.add(egui::Checkbox::without_text(&mut c.secure)).accessible_name(tr("Secure Code")).changed();
        let r = ui.add(egui::DragValue::new(&mut c.max_length).range(1..=255)).accessible_name(tr("Max Code Length"));
        commit |= r.drag_stopped() || r.lost_focus();
    }
    if commit {
        state.commit_type_cells(types, edits);
    }
}

/// Applies one edit to the code types of a dictionary draft (the workspace's enterprise code dictionary, which holds
/// every subject's types). The rules the dictionary's Preview checks (lengths, names, parents) are left to it.
pub(crate) fn apply_to(types: &mut Vec<CodeType>, subject: Subject, edit: Edit) -> Result<(), String> {
    let find = |types: &[CodeType], id: &str| -> Result<usize, String> {
        types.iter().position(|t| t.subject == subject && t.id == id).ok_or_else(|| format!("Unknown {} code {id}", subject.label()))
    };
    match edit {
        Edit::SaveValue { code_id, value, replace } => {
            let at = find(types.as_slice(), &code_id)?;
            let t = &mut types[at];
            match (t.values.iter().position(|v| v.id == value.id), replace) {
                (Some(i), true) => t.values[i] = value,
                (None, false) => t.values.push(value),
                (Some(_), false) => return Err(format!("Code {code_id} already has a value {}", value.id)),
                (None, true) => return Err(format!("Unknown value {}", value.id)),
            }
        }
        Edit::RemoveValue { code_id, id } => {
            let at = find(types.as_slice(), &code_id)?;
            let t = &mut types[at];
            if t.values.iter().any(|v| v.parent_id.as_deref() == Some(id.as_str())) {
                return Err(format!("Remove the values under {id} first"));
            }
            t.values.retain(|v| v.id != id);
            if t.default_value_id.as_deref() == Some(id.as_str()) {
                t.default_value_id = None;
            }
        }
        Edit::MoveValue { code_id, id, direction } => {
            let at = find(types.as_slice(), &code_id)?;
            sam_domain::structure_codes::move_value(&mut types[at], &id, direction)?;
        }
        Edit::SetParent { code_id, id, parent_id } => {
            let at = find(types.as_slice(), &code_id)?;
            let t = &mut types[at];
            if let Some(p) = &parent_id
                && subtree_deepest_first(t, &id).contains(p)
            {
                return Err(format!("{id} cannot move under itself"));
            }
            let v = t.values.iter_mut().find(|v| v.id == id).ok_or_else(|| format!("Unknown value {id}"))?;
            v.parent_id = parent_id;
        }
        Edit::SaveType { id, name, max_length, secure, replace } => match (types.iter().position(|t| t.subject == subject && t.id == id), replace) {
            (Some(i), true) => {
                types[i].name = name;
                types[i].max_length = max_length;
                types[i].secure = secure;
            }
            (None, false) => types.push(CodeType { subject, id, name, max_length, values: vec![], secure, default_value_id: None }),
            (Some(_), false) => return Err(format!("There is already a {} code {id}", subject.label())),
            (None, true) => return Err(format!("Unknown {} code {id}", subject.label())),
        },
        Edit::RemoveType { id } => {
            let at = find(types.as_slice(), &id)?;
            types.remove(at);
        }
        Edit::MoveType { id, direction } => sam_domain::structure_codes::move_type(types, subject, &id, direction)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(id: &str, parent: Option<&str>) -> CodeValue {
        CodeValue { id: id.into(), name: id.to_lowercase(), description: String::new(), parent_id: parent.map(str::to_owned), color: None }
    }

    fn code() -> CodeType {
        CodeType {
            subject: Subject::Resource,
            id: "CLASS".into(),
            name: "Classification".into(),
            max_length: 7,
            values: vec![value("A", None), value("A1", Some("A")), value("A2", Some("A")), value("A11", Some("A1")), value("B", None)],
            secure: false,
            default_value_id: Some("A11".into()),
        }
    }

    #[test]
    fn new_ids_follow_the_identity_rule_and_are_not_taken() {
        assert_eq!(new_id("Civil works", "VALUE", |_| false), "CIVIL_WORKS");
        assert_eq!(new_id("  ", "VALUE", |_| false), "VALUE");
        assert_eq!(new_id("A", "VALUE", |c| c.eq_ignore_ascii_case("a")), "A-2");
        assert!(new_id(&"x".repeat(80), "VALUE", |_| false).len() <= 40);
    }

    #[test]
    fn arrows_follow_reference_tree_moves() {
        let t = code();
        // A2: left to the top, right under A1 (the sibling above), up yes, down no.
        assert_eq!(arrow_targets(&t, "A2"), (Some(None), Some("A1".into()), true, false));
        // A (first at the top): no left, no right, no up, down to B.
        assert_eq!(arrow_targets(&t, "A"), (None, None, false, true));
        assert_eq!(subtree_deepest_first(&t, "A"), vec!["A11", "A1", "A2", "A"]);
    }

    #[test]
    fn a_draft_takes_every_edit_and_keeps_other_subjects() {
        let role = CodeType { subject: Subject::Role, ..code() };
        let mut types = vec![code(), role.clone()];
        let s = Subject::Resource;
        apply_to(&mut types, s, Edit::SaveValue { code_id: "CLASS".into(), value: value("C", None), replace: false }).unwrap();
        apply_to(&mut types, s, Edit::SetParent { code_id: "CLASS".into(), id: "C".into(), parent_id: Some("B".into()) }).unwrap();
        assert!(apply_to(&mut types, s, Edit::SetParent { code_id: "CLASS".into(), id: "A".into(), parent_id: Some("A11".into()) }).is_err());
        for id in subtree_deepest_first(&types[0], "A1") {
            apply_to(&mut types, s, Edit::RemoveValue { code_id: "CLASS".into(), id }).unwrap();
        }
        assert_eq!(types[0].default_value_id, None, "the default value went with A11");
        apply_to(&mut types, s, Edit::SaveType { id: "TRADE".into(), name: "Trade".into(), max_length: 10, secure: true, replace: false }).unwrap();
        apply_to(&mut types, s, Edit::MoveType { id: "TRADE".into(), direction: Direction::Up }).unwrap();
        assert_eq!(types.iter().filter(|t| t.subject == s).map(|t| t.id.as_str()).collect::<Vec<_>>(), ["TRADE", "CLASS"]);
        apply_to(&mut types, s, Edit::RemoveType { id: "CLASS".into() }).unwrap();
        assert!(types.contains(&role), "the role codes are untouched");
    }

    #[test]
    fn a_typed_value_becomes_one_save_and_an_empty_new_row_is_dropped() {
        let types = vec![code()];
        let mut state = State { type_id: "CLASS".into(), ..State::default() };
        state.settle(&types);
        assert_eq!(state.value.as_deref(), Some("A"), "The standard behaviour selects the first row");
        let mut edits = vec![];
        if let Some(c) = state.cells.as_mut() {
            c.description = "Above ground".into();
        }
        state.commit_cells(&types, &mut edits);
        assert!(matches!(&edits[..], [Edit::SaveValue { replace: true, value, .. }] if value.id == "A" && value.description == "Above ground"));
        state.cells = Some(Cells { id: None, parent: None, value: String::new(), description: String::new(), color: None });
        let mut none = vec![];
        state.commit_cells(&types, &mut none);
        assert!(none.is_empty() && state.cells.is_none());
        state.cells = Some(Cells { id: None, parent: Some("B".into()), value: "b1".into(), description: String::new(), color: None });
        state.commit_cells(&types, &mut none);
        assert!(matches!(&none[..], [Edit::SaveValue { replace: false, value, .. }] if value.id == "B1" && value.parent_id.as_deref() == Some("B")));
    }
}
