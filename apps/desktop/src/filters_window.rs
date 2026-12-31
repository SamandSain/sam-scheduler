//! View > Filters... (and the toolbar funnel, View > Filter By > Customize..., the Activities Filters...) as the 25.12 release's
//! Filters window, and its
//! Filter window for New... and Modify....
//!
//! Filters: All Activities; Show activities that match All selected filters / Any selected filter; the grid of filters
//! under Default (the standard thirteen and SAM's Has External Relationships), Global (the workspace's), User Defined (the
//! user's, kept in the workspace) and Layout (the layout's own, the former Named filters), each with its Select box;
//! When applying the selected filter(s) Replace activities shown in current layout / Highlight activities in current
//! layout which match criteria; and OK, Cancel, Apply, New..., Delete, Copy, Paste, Modify..., Make Global, Copy As
//! Layout and Help in the button column. OK and Apply make the selection the Activities layout's (the preview the
//! Bars window uses; View > Layout > Save keeps it) and save the Global and User Defined filters in the workspace.
//!
//! Filter: Filter Name, the Display: Filter menu, the grid (Display all rows, Parameter, Is, Value, High Value) with
//! "(All of the following)" / "(Any of the following)" groups and their Where / And / Or rows, nested as nests
//! them, and OK, Cancel, Add, Delete, Cut, Copy, Paste, the four arrows and Help.
use crate::lang::{told, tr, word};
use crate::app::App;
use crate::dialogs::Dialog;
use crate::grid_role::GridRole;
use eframe::egui;
use sam_domain::layouts::{
    ActivityLayout, ColumnKind, DEFAULT_FILTERS, FilterCombine, FilterOperator, FilterRule, GLOBAL_FILTER_PREFIX, MAX_FILTER_DEPTH,
    MAX_FILTERS, MAX_RULES, NamedFilter, USER_FILTER_PREFIX, default_filter, filter_name,
};
use std::collections::{BTreeMap, BTreeSet};

/// The four nodes of the Filters grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Node {
    Default,
    Global,
    User,
    Layout,
}

impl Node {
    fn caption(self) -> &'static str {
        match self {
            Node::Default => "Default",
            Node::Global => "Global",
            Node::User => "User Defined",
            Node::Layout => "Layout",
        }
    }
    /// The selection key of a filter of this node named `name` (a Default filter's own key).
    pub(crate) fn key(self, name: &str) -> String {
        match self {
            Node::Default => DEFAULT_FILTERS.iter().find(|(_, n, _)| *n == name).map_or_else(|| name.to_owned(), |(k, _, _)| (*k).to_owned()),
            Node::Global => format!("{GLOBAL_FILTER_PREFIX}{name}"),
            Node::User => format!("{USER_FILTER_PREFIX}{name}"),
            Node::Layout => name.to_owned(),
        }
    }
    fn of(key: &str) -> Self {
        if default_filter(key).is_some() {
            Node::Default
        } else if key.starts_with(GLOBAL_FILTER_PREFIX) {
            Node::Global
        } else if key.starts_with(USER_FILTER_PREFIX) {
            Node::User
        } else {
            Node::Layout
        }
    }
}

/// A row of the Filter window's grid: the path of groups from the top and, for a rule, its index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowPath {
    groups: Vec<usize>,
    rule: Option<usize>,
}

/// The Filter window (New... or Modify...): what it edits and its own state.
#[derive(Clone, Debug)]
pub(crate) struct EditFilter {
    /// The node it saves into and the name it had (None for New...).
    node: Node,
    was: Option<String>,
    name: String,
    filter: NamedFilter,
    picked: Option<RowPath>,
    clipboard: Vec<FilterRule>,
    collapsed: BTreeSet<Vec<usize>>,
}

#[derive(Clone, Debug)]
pub struct Draft {
    pub layout: ActivityLayout,
    pub(crate) globals: BTreeMap<String, NamedFilter>,
    pub(crate) users: BTreeMap<String, NamedFilter>,
    revision: i64,
    stores_changed: bool,
    pub(crate) all_activities: bool,
    picked: Option<String>,
    clipboard: Option<(String, NamedFilter)>,
    closed: BTreeSet<Node>,
    pub(crate) edit: Option<EditFilter>,
}

/// A name not yet used among `taken`: `base`, else `base_1`, `base_2`... (the standard New, New_1).
pub(crate) fn unique_name(base: &str, taken: &dyn Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    (1..).map(|n| format!("{base}_{n}")).find(|name| !taken(name)).expect("a free name")
}

impl Draft {
    /// The filter a key names now, with its store's current definition.
    fn definition(&self, key: &str) -> Option<NamedFilter> {
        match Node::of(key) {
            Node::Default => default_filter(key).map(|(_, f)| f),
            Node::Global => self.globals.get(filter_name(key)).cloned(),
            Node::User => self.users.get(filter_name(key)).cloned(),
            Node::Layout => self.layout.filters.get(key).cloned(),
        }
    }

    fn names(&self, node: Node) -> Vec<String> {
        match node {
            Node::Default => DEFAULT_FILTERS.iter().map(|(_, n, _)| (*n).to_owned()).collect(),
            Node::Global => self.globals.keys().cloned().collect(),
            Node::User => self.users.keys().cloned().collect(),
            Node::Layout => self.layout.filters.keys().cloned().collect(),
        }
    }

    fn taken(&self, node: Node, name: &str) -> bool {
        match node {
            Node::Default => true,
            Node::Global => self.globals.contains_key(name),
            Node::User => self.users.contains_key(name),
            Node::Layout => self.layout.filters.contains_key(name),
        }
    }

    /// Puts `filter` under `node` as `name`, replacing `was` (Modify...); a ticked filter stays ticked under its new name.
    pub(crate) fn store(&mut self, node: Node, was: Option<&str>, name: &str, filter: NamedFilter) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
            return Err("A filter's name has 1 to 64 characters.".into());
        }
        if was != Some(name) && self.taken(node, name) {
            return Err(format!("A filter named \"{name}\" is already in {}.", node.caption()));
        }
        filter.validate()?;
        if node == Node::Layout && was.is_none() && self.layout.filters.len() >= MAX_FILTERS {
            return Err(format!("A layout keeps at most {MAX_FILTERS} filters of its own."));
        }
        if let Some(old) = was {
            self.remove(node, old);
            let old_key = node.key(old);
            let new_key = node.key(name);
            for key in &mut self.layout.selection.keys {
                if *key == old_key {
                    key.clone_from(&new_key);
                }
            }
        }
        match node {
            Node::Default => return Err("Default filters cannot be changed; copy one and paste it to make your own.".into()),
            Node::Global => { self.globals.insert(name.to_owned(), filter); self.stores_changed = true; }
            Node::User => { self.users.insert(name.to_owned(), filter); self.stores_changed = true; }
            Node::Layout => { self.layout.filters.insert(name.to_owned(), filter); }
        }
        self.picked = Some(node.key(name));
        Ok(())
    }

    fn remove(&mut self, node: Node, name: &str) {
        match node {
            Node::Default => {}
            Node::Global => { self.globals.remove(name); self.stores_changed = true; }
            Node::User => { self.users.remove(name); self.stores_changed = true; }
            Node::Layout => { self.layout.filters.remove(name); if self.layout.active_filter.as_deref() == Some(name) { self.layout.active_filter = None; } }
        }
    }

    /// Delete: the picked filter goes, with its tick.
    pub(crate) fn delete_picked(&mut self) {
        let Some(key) = self.picked.take() else { return };
        let node = Node::of(&key);
        if node == Node::Default {
            self.picked = Some(key);
            return;
        }
        self.remove(node, filter_name(&key).to_owned().as_str());
        self.layout.selection.keys.retain(|k| *k != key);
    }

    /// Paste: the copied filter as a User Defined filter under its own name (or the next free one), as pastes.
    pub(crate) fn paste(&mut self) -> Result<(), String> {
        let Some((name, filter)) = self.clipboard.clone() else { return Ok(()) };
        let name = unique_name(&name, &|n| self.users.contains_key(n));
        self.store(Node::User, None, &name, filter)
    }

    /// Make Global: the picked User Defined or Layout filter moves to Global (ticked stays ticked).
    pub(crate) fn make_global(&mut self) -> Result<(), String> {
        let Some(key) = self.picked.clone() else { return Ok(()) };
        let node = Node::of(&key);
        if !matches!(node, Node::User | Node::Layout) {
            return Ok(());
        }
        let name = filter_name(&key).to_owned();
        let filter = self.definition(&key).ok_or("The filter is gone.")?;
        let target = unique_name(&name, &|n| self.globals.contains_key(n));
        self.remove(node, &name);
        self.globals.insert(target.clone(), filter);
        self.stores_changed = true;
        let new_key = Node::Global.key(&target);
        for k in &mut self.layout.selection.keys {
            if *k == key {
                k.clone_from(&new_key);
            }
        }
        self.picked = Some(new_key);
        Ok(())
    }

    /// Copy As Layout: a copy of the picked filter becomes one of the layout's own filters.
    pub(crate) fn copy_as_layout(&mut self) -> Result<(), String> {
        let Some(key) = self.picked.clone() else { return Ok(()) };
        if Node::of(&key) == Node::Layout {
            return Ok(());
        }
        let filter = self.definition(&key).ok_or("The filter is gone.")?;
        let name = unique_name(filter_name(&key), &|n| self.layout.filters.contains_key(n));
        self.store(Node::Layout, None, &name, filter)
    }

    /// The layout OK and Apply give the Activities window: the ticks (none with All Activities), All / Any, Replace /
    /// Highlight, and a copy of each Global and User Defined filter it applies.
    pub(crate) fn applied_layout(&self) -> ActivityLayout {
        let mut layout = self.layout.clone();
        layout.active_filter = None;
        if self.all_activities {
            layout.selection.keys.clear();
        }
        layout.selection.keys.retain(|k| self.definition(k).is_some());
        layout.selection.snapshots = layout.selection.keys.iter()
.filter(|k| matches!(Node::of(k), Node::Global | Node::User))
.filter_map(|k| self.definition(k).map(|f| (k.clone(), f)))
.collect();
        layout
    }
}

fn value_hint(kind: ColumnKind) -> &'static str {
    match kind {
        ColumnKind::Text => "Text",
        ColumnKind::Hours => "Hours, for example 8",
        ColumnKind::ExactHours => "Hours, for example 7.5",
        ColumnKind::Date => "YYYY-MM-DD",
        ColumnKind::Boolean => "Yes or No",
    }
}

/// The group at `path` inside `filter`.
fn group_mut<'a>(filter: &'a mut NamedFilter, path: &[usize]) -> Option<&'a mut NamedFilter> {
    let mut at = filter;
    for &g in path {
        at = at.groups.get_mut(g)?;
    }
    Some(at)
}

impl EditFilter {
    fn new(node: Node, was: Option<String>, name: String, filter: NamedFilter) -> Self {
        Self { node, was, name, filter, picked: None, clipboard: Vec::new(), collapsed: BTreeSet::new() }
    }

    /// View > Filters > Modify... read: Add, Cut, Copy, Delete and Paste all enabled on opening).
    fn first_picked(mut self) -> Self {
        if !self.filter.rules.is_empty() {
            self.picked = Some(RowPath { groups: Vec::new(), rule: Some(0) });
        }
        self
    }

    /// Add: a new rule after the picked rule (or at the end of the picked group, or of the whole filter).
    pub(crate) fn add(&mut self) {
        let (groups, after) = match &self.picked {
            Some(RowPath { groups, rule }) => (groups.clone(), *rule),
            None => (Vec::new(), None),
        };
        let Some(group) = group_mut(&mut self.filter, &groups) else { return };
        if group.rules.len() >= MAX_RULES {
            return;
        }
        let at = after.map_or(group.rules.len(), |i| i + 1);
        group.rules.insert(at, FilterRule::new(sam_domain::layouts::ActivityColumn::Name, FilterOperator::IsNotBlank, ""));
        self.picked = Some(RowPath { groups, rule: Some(at) });
    }

    /// Delete: the picked rule, or the picked nested group with its rules.
    pub(crate) fn delete(&mut self) -> Vec<FilterRule> {
        let Some(path) = self.picked.take() else { return vec![] };
        match path.rule {
            Some(i) => {
                let Some(group) = group_mut(&mut self.filter, &path.groups) else { return vec![] };
                if i < group.rules.len() { vec![group.rules.remove(i)] } else { vec![] }
            }
            None => {
                let Some((&last, parent)) = path.groups.split_last() else { return vec![] };
                let Some(parent) = group_mut(&mut self.filter, parent) else { return vec![] };
                if last < parent.groups.len() { parent.groups.remove(last).all_rules().into_iter().cloned().collect() } else { vec![] }
            }
        }
    }

    pub(crate) fn copy(&mut self) {
        let Some(path) = &self.picked else { return };
        let mut f = self.filter.clone();
        let Some(group) = group_mut(&mut f, &path.groups) else { return };
        self.clipboard = match path.rule {
            Some(i) => group.rules.get(i).cloned().into_iter().collect(),
            None => group.all_rules().into_iter().cloned().collect(),
        };
    }

    pub(crate) fn paste(&mut self) {
        for rule in self.clipboard.clone() {
            self.add();
            if let Some(RowPath { groups, rule: Some(i) }) = self.picked.clone()
                && let Some(group) = group_mut(&mut self.filter, &groups)
            {
                group.rules[i] = rule;
            }
        }
    }

    /// Up / Down: the picked rule one place within its group.
    pub(crate) fn shift(&mut self, by: isize) {
        let Some(RowPath { groups, rule: Some(i) }) = self.picked.clone() else { return };
        let Some(group) = group_mut(&mut self.filter, &groups) else { return };
        let j = i as isize + by;
        if j < 0 || j as usize >= group.rules.len() {
            return;
        }
        group.rules.swap(i, j as usize);
        self.picked = Some(RowPath { groups, rule: Some(j as usize) });
    }

    /// Right: the picked rule moves into a new nested "(All of the following)" group in its place.
    pub(crate) fn indent(&mut self) {
        let Some(RowPath { groups, rule: Some(i) }) = self.picked.clone() else { return };
        if groups.len() + 1 >= MAX_FILTER_DEPTH {
            return;
        }
        let Some(group) = group_mut(&mut self.filter, &groups) else { return };
        let rule = group.rules.remove(i);
        group.groups.push(NamedFilter { rules: vec![rule], ..NamedFilter::default() });
        let mut path = groups;
        path.push(group.groups.len() - 1);
        self.picked = Some(RowPath { groups: path, rule: Some(0) });
    }

    /// Left: the picked rule of a nested group moves out to the group above; an emptied group goes.
    pub(crate) fn outdent(&mut self) {
        let Some(RowPath { groups, rule: Some(i) }) = self.picked.clone() else { return };
        let Some((&last, parent_path)) = groups.split_last() else { return };
        let Some(parent) = group_mut(&mut self.filter, parent_path) else { return };
        let Some(child) = parent.groups.get_mut(last) else { return };
        let rule = child.rules.remove(i);
        if child.rules.is_empty() && child.groups.is_empty() {
            parent.groups.remove(last);
        }
        parent.rules.push(rule);
        self.picked = Some(RowPath { groups: parent_path.to_vec(), rule: Some(parent.rules.len() - 1) });
    }

    /// The grid's rows of `group` at `path`: its "(All / Any of the following)" row, its rules, then its groups. Five
    /// columns: Display all rows (the tree and Where / And / Or), Parameter, Is, Value, High Value.
    fn rows(&mut self, ui: &mut egui::Ui, path: Vec<usize>, choices: &crate::column_picker::FieldChoices) {
        let depth = path.len();
        let picked_group = self.picked.as_ref().is_some_and(|p| p.groups == path && p.rule.is_none());
        let collapsed = self.collapsed.contains(&path);
        let mut pick = None;
        let mut toggle = false;
        let Some(group) = group_mut(&mut self.filter, &path) else { return };
        crate::kit::row(ui, |ui| {
            ui.add_space(depth as f32 * 16.);
            toggle = crate::theme::tree_toggle(ui, collapsed).clicked();
            if ui.add(egui::Button::selectable(picked_group, "")).on_hover_text(tr("Choose this group")).clicked() {
                pick = Some(RowPath { groups: path.clone(), rule: None });
            }
        });
        let caption = if group.combine == FilterCombine::And { "(All of the following)" } else { "(Any of the following)" };
        let mut combine = group.combine;
        egui::ComboBox::from_id_salt(("filter-group-combine", path.clone()))
.width(crate::kit::within(ui, 190.))
.selected_text(told(caption))
.show_ui(ui, |ui| {
                ui.selectable_value(&mut combine, FilterCombine::And, tr("(All of the following)"));
                ui.selectable_value(&mut combine, FilterCombine::Or, tr("(Any of the following)"));
            })
.response
.accessible_name(tr("Match all or any of the following"));
        group.combine = combine;
        for _ in 0..3 {
            ui.label("");
        }
        ui.end_row();
        let nested = if collapsed { 0 } else { group.groups.len() };
        if !collapsed {
            let join = if group.combine == FilterCombine::And { "And" } else { "Or" };
            for (i, rule) in group.rules.iter_mut().enumerate() {
                let here = RowPath { groups: path.clone(), rule: Some(i) };
                let on = self.picked.as_ref() == Some(&here);
                let lead = crate::kit::row(ui, |ui| {
                    ui.add_space(depth as f32 * 16. + 24.);
                    ui.add(egui::Button::selectable(on, if i == 0 { tr("Where") } else { join }))
                }).inner;
                if lead.clicked() {
                    pick = Some(here.clone());
                }
                crate::column_picker::rule_field_picker(ui, ("filter-parameter", path.clone(), i), rule, choices, &lead);
                let offered = crate::column_picker::rule_operators(rule);
                if !offered.contains(&rule.operator) {
                    rule.operator = offered[0];
                }
                egui::ComboBox::from_id_salt(("filter-is", path.clone(), i))
.selected_text(told(rule.operator.label()))
.show_ui(ui, |ui| {
                        for o in offered {
                            ui.selectable_value(&mut rule.operator, o, told(o.label()));
                        }
                    })
.response
.accessible_name(tr("Is"));
                let boolean = rule.field.is_none() && rule.column.kind() == ColumnKind::Boolean;
                if boolean {
                    egui::ComboBox::from_id_salt(("filter-value", path.clone(), i))
.selected_text(word(rule.value.as_str()))
.show_ui(ui, |ui| {
                            for value in ["Yes", "No"] {
                                ui.selectable_value(&mut rule.value, value.into(), word(value));
                            }
                        })
.response
.accessible_name(tr("Value"));
                } else if rule.operator.takes_value() {
                    let hint = rule.field.as_ref().map_or_else(|| value_hint(rule.column.kind()), |f| crate::column_picker::field_value_hint(f.compare));
                    ui.add(egui::TextEdit::singleline(&mut rule.value).desired_width(crate::layout::W_SHORT).hint_text(told(hint))).accessible_name(tr("Value"));
                } else {
                    rule.value.clear();
                    ui.label("");
                }
                if rule.operator.takes_high_value() {
                    ui.add(egui::TextEdit::singleline(&mut rule.high_value).desired_width(crate::layout::W_SHORT)).accessible_name(tr("To value"));
                } else {
                    rule.high_value.clear();
                    ui.label("");
                }
                ui.end_row();
            }
        }
        if toggle {
            if collapsed { self.collapsed.remove(&path); } else { self.collapsed.insert(path.clone()); }
        }
        if let Some(p) = pick {
            self.picked = Some(p);
        }
        for g in 0..nested {
            let mut child = path.clone();
            child.push(g);
            self.rows(ui, child, choices);
        }
    }
}

/// One of the Filter window's drawn arrows (no text glyph): a filled triangle in the theme's ink or disabled grey.
fn arrow(ui: &mut egui::Ui, name: &str, direction: egui::Vec2, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, egui::Button::new("").min_size(egui::vec2(26., 26.))).accessible_name(told(name));
    let colour = if enabled { crate::theme::INK } else { crate::theme::DISABLED_TEXT };
    let c = response.rect.center();
    let across = egui::vec2(-direction.y, direction.x);
    let (tip, base) = (c + direction * 3.5, c - direction * 3.5);
    ui.painter().add(egui::Shape::convex_polygon(vec![base + across * 4.5, base - across * 4.5, tip], colour, egui::Stroke::NONE));
    response.clicked()
}

impl App {
    /// Opens the standard Filters window on the layout shown now and the workspace's Global and User Defined filters.
    pub(crate) fn open_filters_window(&mut self) {
        match self.filters_dialog() {
            Some(dialog) => self.open_dialog(dialog),
            None => self.report(Err("Open a project: filters belong to its Activities layout.".into())),
        }
    }

    /// The standard Filters window on the layout shown now, or None with no project open.
    pub(crate) fn filters_dialog(&self) -> Option<Dialog> {
        self.session.as_ref()?;
        let layout = self.visible_layout();
        let stored = self.store.as_ref().and_then(|s| s.global_layouts().ok()).unwrap_or_default();
        let all_activities = layout.applied_filter().is_none();
        let mut layout = layout;
        // A layout that still applies one named filter shows it ticked.
        if layout.selection.keys.is_empty()
            && let Some(active) = layout.active_filter.clone()
        {
            layout.selection.keys.push(active);
        }
        Some(Dialog::Filters {
            draft: Box::new(Draft {
                layout,
                globals: stored.filters,
                users: stored.user_filters,
                revision: stored.revision,
                stores_changed: false,
                all_activities,
                picked: None,
                clipboard: None,
                closed: BTreeSet::new(),
                edit: None,
            }),
        })
    }

    fn apply_filters(&mut self, draft: &mut Draft) -> Result<String, String> {
        let layout = draft.applied_layout();
        layout.validate()?;
        if draft.stores_changed {
            let store = self.store.as_mut().ok_or("Global and User Defined filters are kept in a local workspace.")?;
            let saved = store.save_global_filters(draft.revision, &draft.globals, &draft.users)?;
            draft.revision = saved.revision;
            draft.stores_changed = false;
        }
        self.layout_preview = Some(layout);
        self.refresh_layout();
        Ok("Filters applied to the Activities layout. View > Layout > Save keeps them with the layout.".into())
    }

    pub(crate) fn filters_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Filters");
        if self.session.is_none() {
            return (true, None);
        }
        let local = self.store.is_some();
        let mut outcome = None;
        let mut close = false;
        let picked_node = draft.picked.as_deref().map(Node::of);
        let (mut ok, mut cancel, mut apply, mut new, mut delete, mut copy, mut paste, mut modify, mut global, mut as_layout) =
            (false, false, false, false, false, false, false, false, false, false);
        // The window follows the kit pattern (kit.rs): a list with group rows, funnel icons, a Select column and a sorted
        // Filter heading; the option group under it; the command column at the right.
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 372.);
                crate::kit::beside(ui, |ui| {
                    crate::kit::mn_checkbox(ui, &mut draft.all_activities, "&All Activities");
                    ui.add_space(crate::layout::SP_XL);
                    ui.vertical(|ui| {
                        ui.label(tr("Show activities that match"));
                        crate::kit::mn_radio(ui, &mut draft.layout.selection.combine, FilterCombine::And, "All &selected filters");
                        crate::kit::mn_radio(ui, &mut draft.layout.selection.combine, FilterCombine::Or, "Any selected &filter");
                    });
                });
                crate::kit::list_frame(ui, "filters-grid", egui::vec2(366., 282.), |ui| {
                    crate::layout::table_grid("filters-grid-rows").num_columns(2).min_col_width(60.).show(ui, |ui| {
                        let (_, sort) = crate::kit::header_row(ui, "filters-sort", &[crate::kit::Head { title: "Filter", sortable: true }, crate::kit::Head { title: "Select", sortable: false }]);
                        for node in [Node::Default, Node::Global, Node::User, Node::Layout] {
                            let mut names = draft.names(node);
                            if node == Node::Layout && names.is_empty() {
                                continue;
                            }
                            names.sort_by(|a, b| sort.order(&a.to_lowercase(), &b.to_lowercase()));
                            let mut closed = draft.closed.contains(&node);
                            if crate::kit::group_row(ui, &mut closed, None, node.caption(), 1) {
                                if closed { draft.closed.insert(node); } else { draft.closed.remove(&node); }
                            }
                            if closed {
                                continue;
                            }
                            for name in names {
                                let key = node.key(&name);
                                let on = draft.picked.as_deref() == Some(key.as_str());
                                let row = crate::kit::leaf_row(ui, 1., 250., Some(crate::icons::IconId::Filter), &name, on);
                                if row.clicked() {
                                    draft.picked = Some(key.clone());
                                }
                                if row.double_clicked() && node != Node::Default {
                                    modify = true;
                                }
                                let mut ticked = draft.layout.selection.keys.contains(&key);
                                if crate::kit::select_box(ui, &mut ticked, &name) {
                                    if ticked {
                                        draft.layout.selection.keys.push(key.clone());
                                        draft.all_activities = false;
                                    } else {
                                        draft.layout.selection.keys.retain(|k| *k != key);
                                    }
                                }
                                ui.end_row();
                            }
                        }
                    }).as_grid(ui, "Filters");
                });
                crate::kit::option_group(ui, "When applying the selected filter(s):", |ui| {
                    crate::kit::mn_radio(ui, &mut draft.layout.selection.highlight, false, "&Replace activities shown in current layout");
                    crate::kit::mn_radio(ui, &mut draft.layout.selection.highlight, true, "H&ighlight activities in current layout which match criteria");
                });
            });
            ui.add_space(crate::kit::COLUMN_GAP - crate::layout::SP_SM);
            crate::kit::command_column(ui, |col| {
                use crate::icons::IconId;
                use crate::kit::Btn;
                let own = matches!(picked_node, Some(Node::Global | Node::User | Node::Layout));
                let stored = matches!(picked_node, Some(Node::Global | Node::User));
                ok = col.button(Btn::new("OK").icon(IconId::Ok).default());
                cancel = col.button(Btn::new("Cancel").icon(IconId::Cancel));
                apply = col.button(Btn::new("Ap&ply").icon(IconId::Apply));
                new = col.button(Btn::new("&New...").icon(IconId::Add));
                let why_delete = if !own { "Pick a Global, User Defined or layout filter. The Default filters stay." } else { "Global and User Defined filters are kept in a local workspace." };
                delete = col.button(Btn::new("&Delete").icon(IconId::Delete).enabled(own && (local || !stored)).why(why_delete));
                copy = col.button(Btn::new("&Copy").icon(IconId::Copy).enabled(picked_node.is_some()).why("Pick a filter to copy."));
                let why_paste = if local { "Copy a filter first." } else { "Pasting needs a local workspace to keep the filter in." };
                paste = col.button(Btn::new("Past&e").icon(IconId::Paste).enabled(draft.clipboard.is_some() && local).why(why_paste));
                col.gap();
                modify = col.button(Btn::new("&Modify...").icon(IconId::Modify)) || (modify && own);
                col.gap();
                global = col.button(Btn::new("Make &Global").icon(IconId::MakeGlobal).enabled(local && matches!(picked_node, Some(Node::User | Node::Layout))).why("Pick a User Defined or layout filter; Global filters are kept in a local workspace."));
                col.gap();
                as_layout = col.button(Btn::new("Copy As &Layout").icon(IconId::CopyAsLayout).enabled(matches!(picked_node, Some(Node::Default | Node::Global | Node::User))).why("Pick a Default, Global or User Defined filter."));
                col.gap();
                crate::dialog_help::column_help(col, "dlg-layouts");
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-layouts");
        if new {
            let name = unique_name("New", &|n| draft.users.contains_key(n));
            let node = if local { Node::User } else { Node::Layout };
            draft.edit = Some(EditFilter::new(node, None, name, NamedFilter { rules: vec![FilterRule::new(sam_domain::layouts::ActivityColumn::Name, FilterOperator::IsNotBlank, "")], ..NamedFilter::default() }).first_picked());
        }
        // Copy As Layout greyed, Modify... enabled, and it opened Critical); with none picked it opens the first Default one.
        let target = draft.picked.clone().or_else(|| DEFAULT_FILTERS.iter().find(|(_, n, _)| *n == "Critical").map(|(k, _, _)| (*k).to_owned()));
        if modify && let Some(key) = target && let Some(filter) = draft.definition(&key) {
            let node = Node::of(&key);
            draft.edit = Some(EditFilter::new(node, Some(filter_name(&key).to_owned()), filter_name(&key).to_owned(), filter).first_picked());
        }
        if delete {
            draft.delete_picked();
        }
        if copy && let Some(key) = draft.picked.clone() && let Some(filter) = draft.definition(&key) {
            draft.clipboard = Some((filter_name(&key).to_owned(), filter));
        }
        let mut result: Result<(), String> = Ok(());
        if paste {
            result = draft.paste();
        }
        if global {
            result = result.and(draft.make_global());
        }
        if as_layout {
            result = result.and(draft.copy_as_layout());
        }
        if let Err(e) = result {
            outcome = Some(Err(e));
        }
        ok |= draft.edit.is_none() && crate::dialogs::enter_pressed(ui);
        if cancel {
            close = true;
        }
        if ok || apply {
            let applied = self.apply_filters(draft);
            close |= ok && applied.is_ok();
            outcome = Some(applied);
        }
        (close, outcome)
    }

    /// The standard Filter window (TfrmEditFilter2), its own dialog opened from the Filters window by New... or Modify...
    ///. Returns the dialog to show next (the Filters window again once OK or
    /// Cancel is pressed, with the edited filter stored on OK) and the outcome to report.
    pub(crate) fn filter_edit_body(&self, ui: &mut egui::Ui, draft: &mut Draft) -> (Option<Dialog>, Option<Result<String, String>>) {
        let outcome: Option<Result<String, String>> = None;
        let Some(mut edit) = draft.edit.take() else { return (Some(Dialog::Filters { draft: Box::new(draft.clone()) }), None) };
        let choices = self.session.as_ref().map(|s| crate::column_picker::FieldChoices::from_document(s.document())).unwrap_or_default();
        let size = egui::vec2(108., 25.);
        let mut done = None;
        {
            crate::theme::heading(ui, "Filter");
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    crate::kit::set_width(ui, 500.);
                    crate::kit::row(ui, |ui| {
                        let caption = ui.label(tr("Filter Name"));
                        let first = ui.add(egui::TextEdit::singleline(&mut edit.name).desired_width(crate::kit::within(ui, 400.))).labelled_by(caption.id);
                        crate::kit::first_field(ui, &first);
                    });
                    ui.menu_button((crate::theme::caret_atom(true), tr("Display: Filter")), |ui| {
                        if ui.add(crate::kit::cmd("Expand All")).clicked() {
                            edit.collapsed.clear();
                            ui.close();
                        }
                        if ui.add(crate::kit::cmd("Collapse All")).clicked() {
                            edit.collapsed.insert(Vec::new());
                            ui.close();
                        }
                    });
                    egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
                        crate::kit::set_width(ui, 494.);
                        ui.set_min_height(275.);
                        egui::ScrollArea::both().id_salt("filter-grid").max_height(275.).show(ui, |ui| {
                            egui::Grid::new("filter-grid-rows").num_columns(5).striped(true).spacing([6., 4.]).show(ui, |ui| {
                                for head in ["Display all rows", "Parameter", "Is", "Value", "High Value"] {
                                    crate::theme::strong(ui, head);
                                }
                                ui.end_row();
                                edit.rows(ui, Vec::new(), &choices);
                            }).as_grid(ui, "Filter criteria");
                        });
                    });
                });
                ui.vertical(|ui| {
                    if ui.add(crate::theme::primary_button("OK").min_size(size)).clicked() {
                        done = Some(true);
                    }
                    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked() {
                        done = Some(false);
                    }
                    ui.add_space(crate::layout::SP_SM);
                    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked() {
                        edit.add();
                    }
                    let picked = edit.picked.is_some();
                    if crate::dialogs::side_button(ui, picked, crate::kit::cmd("Delete").min_size(size)).clicked() {
                        edit.delete();
                    }
                    if crate::dialogs::side_button(ui, picked, crate::kit::cmd("Cut").min_size(size)).clicked() {
                        edit.clipboard = edit.delete();
                    }
                    if crate::dialogs::side_button(ui, picked, crate::kit::cmd("Copy").min_size(size)).clicked() {
                        edit.copy();
                    }
                    // The standard behaviour keeps Paste enabled with nothing copied; with nothing to paste it does nothing.
                    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Paste").min_size(size)).clicked() && !edit.clipboard.is_empty() {
                        edit.paste();
                    }
                    ui.add_space(crate::layout::SP_SM);
                    let rule = edit.picked.as_ref().and_then(|p| p.rule.map(|_| p.groups.len()));
                    crate::kit::row(ui, |ui| {
                        if arrow(ui, "Move Left", egui::vec2(-1., 0.), rule.is_some_and(|depth| depth > 0)) {
                            edit.outdent();
                        }
                        ui.vertical(|ui| {
                            if arrow(ui, "Move Up", egui::vec2(0., -1.), rule.is_some()) {
                                edit.shift(-1);
                            }
                            if arrow(ui, "Move Down", egui::vec2(0., 1.), rule.is_some()) {
                                edit.shift(1);
                            }
                        });
                        if arrow(ui, "Move Right", egui::vec2(1., 0.), rule.is_some_and(|depth| depth + 1 < MAX_FILTER_DEPTH)) {
                            edit.indent();
                        }
                    });
                    ui.add_space(crate::layout::SP_SM);
                    crate::dialog_help::column_button(ui, "dlg-layouts", size);
                });
            });
        }
        let back = |draft: &Draft| Some(Dialog::Filters { draft: Box::new(draft.clone()) });
        match done {
            Some(true) => {
                let EditFilter { node, was, name, filter, .. } = edit.clone();
                match draft.store(node, was.as_deref(), &name, filter) {
                    Ok(()) => (back(draft), None),
                    Err(e) => {
                        draft.edit = Some(edit);
                        (None, Some(Err(e)))
                    }
                }
            }
            Some(false) => (back(draft), None),
            None => {
                draft.edit = Some(edit);
                (None, outcome)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        Draft {
            layout: ActivityLayout::default(),
            globals: BTreeMap::new(),
            users: BTreeMap::new(),
            revision: 0,
            stores_changed: false,
            all_activities: true,
            picked: None,
            clipboard: None,
            closed: BTreeSet::new(),
            edit: None,
        }
    }

    #[test]
    fn new_names_follow_reference_new_new_1() {
        let taken = |n: &str| n == "New" || n == "New_1";
        assert_eq!(unique_name("New", &taken), "New_2");
        assert_eq!(unique_name("Other", &taken), "Other");
    }

    #[test]
    fn paste_make_global_and_copy_as_layout_move_filters_between_nodes_and_keep_ticks() {
        let mut d = draft();
        d.clipboard = Some(("Completed".into(), sam_domain::layouts::completed_filter()));
        d.paste().unwrap();
        assert!(d.users.contains_key("Completed"), "a pasted Default filter is the user's own");
        let user_key = Node::User.key("Completed");
        d.layout.selection.keys.push(user_key.clone());
        d.picked = Some(user_key);
        d.make_global().unwrap();
        assert!(d.globals.contains_key("Completed") && !d.users.contains_key("Completed"));
        assert_eq!(d.layout.selection.keys, [Node::Global.key("Completed")], "the tick follows the filter");
        d.copy_as_layout().unwrap();
        assert!(d.layout.filters.contains_key("Completed"));
        assert!(d.stores_changed);
    }

    #[test]
    fn the_applied_layout_keeps_copies_of_global_filters_and_all_activities_clears_the_ticks() {
        let mut d = draft();
        d.globals.insert("Late".into(), sam_domain::layouts::negative_float_filter());
        d.layout.selection.keys = vec![Node::Global.key("Late"), Node::Default.key("Critical")];
        d.all_activities = false;
        d.layout.selection.combine = FilterCombine::Or;
        let layout = d.applied_layout();
        assert!(layout.validate().is_ok());
        assert_eq!(layout.selection.snapshots.len(), 1, "a copy of the Global filter, none of the Default one");
        let applied = layout.applied_filter().unwrap();
        assert_eq!((applied.combine, applied.groups.len()), (FilterCombine::Or, 2));
        d.all_activities = true;
        assert!(d.applied_layout().applied_filter().is_none());
    }

    #[test]
    fn the_filter_window_adds_indents_outdents_and_deletes_rows() {
        let mut e = EditFilter::new(Node::User, None, "New".into(), NamedFilter::default());
        e.add();
        e.add();
        assert_eq!(e.filter.rules.len(), 2);
        e.indent();
        assert_eq!((e.filter.rules.len(), e.filter.groups.len()), (1, 1), "the rule went into a nested group");
        e.outdent();
        assert_eq!((e.filter.rules.len(), e.filter.groups.len()), (2, 0), "and came back; the empty group went");
        e.picked = Some(RowPath { groups: vec![], rule: Some(0) });
        e.copy();
        e.paste();
        assert_eq!(e.filter.rules.len(), 3);
        e.delete();
        assert_eq!(e.filter.rules.len(), 2);
    }
}
