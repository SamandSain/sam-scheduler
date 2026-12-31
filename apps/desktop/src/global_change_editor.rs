//! New... and Modify... of Tools > Global Change as the 25.12 release's Modify Global Change window (TfrmEditGlobalChange;
//! capplan C07 c07-global-change-modify; gapsF2c): Select Subject Area and Global Change Name over three grids, If
//! (Parameter, Is, Value, High Value under the standard "(All of the following)" tree, nested groups included), Then and Else
//! (Parameter, Is, Parameter/Value, Operator, Parameter/Value), with OK, Cancel, Change, Add, Delete, Cut, Copy, Paste,
//! the four arrows and Help in the button column.
//!
//! The grids edit SAM's rule (`sam_domain::global_change::Rule`), which holds the standard If tree as nested condition groups and
//! The standard ranges (Value to High Value). A Then / Else row "Parameter = A [Operator B]" is one SAM assignment: a value is
//! Set, an empty row Clears, `[field] op value` on the row's own field is Add / Subtract / Multiply / Divide (Append /
//! Prepend for text), and anything else (a parameter on either side: The standard parameter-to-parameter) is SAM's expression
//! `A op B` with `[field]` references. A row read from a saved rule and left unchanged saves back exactly as it was. In a
//! Parameter/Value box `[field]` names a parameter; text after "=" is a SAM expression as it stands.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::grid_role::GridRole;
use eframe::egui;
use sam_domain::global_change::{
    Assignment, AssignmentOperator as Op, Condition, ConditionGroup, ConditionOperator as Is, Field, MatchMode, Rule, Subject, MAX_GROUP_DEPTH,
};

/// The standard Select Subject Area choices SAM keeps (c07-global-change-modify shows Activity Resource Assignments).
pub(crate) const SUBJECT_AREAS: [(Subject, &str); 3] =
    [(Subject::Activity, "Activities"), (Subject::Assignment, "Activity Resource Assignments"), (Subject::Expense, "Activity Expenses")];

/// The standard Is words for an If row, as SAM's operators.
pub(crate) const IS: [(Is, &str); 15] = [
    (Is::Equals, "equals"),
    (Is::NotEquals, "does not equal"),
    (Is::GreaterThan, "is greater than"),
    (Is::AtLeast, "is greater than or equal to"),
    (Is::LessThan, "is less than"),
    (Is::AtMost, "is less than or equal to"),
    (Is::Contains, "contains"),
    (Is::NotContains, "does not contain"),
    (Is::StartsWith, "starts with"),
    (Is::EndsWith, "ends with"),
    (Is::IsEmpty, "is empty"),
    (Is::IsNotEmpty, "is not empty"),
    (Is::Between, "is within range of"),
    (Is::NotBetween, "is not within range of"),
    (Is::Within, "is under"),
];

/// The standard Operator column of a Then / Else row.
pub(crate) const OPERATORS: [&str; 5] = ["", "+", "-", "*", "/"];

pub(crate) fn is_words(op: Is) -> &'static str {
    IS.iter().find(|(o, _)| *o == op).map_or("?", |(_, w)| w)
}

fn subject_words(s: Subject) -> &'static str {
    SUBJECT_AREAS.iter().find(|(x, _)| *x == s).map_or("Activities", |(_, w)| w)
}

/// An empty box is no value.
fn optional(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.trim().to_owned())
}

/// One condition row of the If grid.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cond {
    pub field: String,
    pub is: Is,
    pub value: String,
    pub high: String,
}

impl Default for Cond {
    fn default() -> Self {
        Self { field: "wbs_id".into(), is: Is::Equals, value: String::new(), high: String::new() }
    }
}

/// A row of the standard If tree: a condition or a nested group.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Cond(Cond),
    Group(Group),
}

/// An "(All of the following)" / "(Any of the following)" group of the If tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Group {
    pub any: bool,
    pub items: Vec<Item>,
}

/// One Then / Else row: Parameter = A [Operator B].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Statement {
    pub field: String,
    pub a: String,
    pub operator: String,
    pub b: String,
    /// The saved assignment this row was read from, with the boxes it showed: saved back unchanged when they are.
    original: Option<(String, String, String, String, Assignment)>,
}

impl Default for Statement {
    fn default() -> Self {
        Self { field: "activity_name".into(), a: String::new(), operator: String::new(), b: String::new(), original: None }
    }
}

fn is_param(text: &str) -> bool {
    text.len() > 2 && text.starts_with('[') && text.ends_with(']') && !text[1..text.len() - 1].contains(['[', ']'])
}

fn is_number(text: &str) -> bool {
    let t = text.strip_prefix('-').unwrap_or(text);
    !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '.') && t.chars().filter(|c| *c == '.').count() <= 1
}

/// An operand of a SAM expression: a parameter or a number as it stands, any other text quoted.
fn operand(text: &str) -> String {
    if is_param(text) || is_number(text) { text.to_owned() } else { format!("\"{text}\"") }
}

impl Statement {
    /// The row as one SAM assignment.
    pub(crate) fn assignment(&self) -> Assignment {
        let field = self.field.trim().to_owned();
        let (a, op, b) = (self.a.trim(), self.operator.trim(), self.b.trim());
        if let Some((f, a0, op0, b0, saved)) = &self.original
            && (f.as_str(), a0.as_str(), op0.as_str(), b0.as_str()) == (field.as_str(), a, op, b)
        {
            return saved.clone();
        }
        let make = |operator: Op, value: Option<String>| Assignment { field: field.clone(), operator, value };
        let target = format!("[{field}]");
        let textual = Field::parse(&field).is_ok_and(|f| f.textual());
        if op.is_empty() {
            return match a.strip_prefix('=') {
                Some(expression) => make(Op::Expression, Some(expression.trim().to_owned())),
                None if a.is_empty() => make(Op::Clear, None),
                None if is_param(a) => make(Op::Expression, Some(a.to_owned())),
                None => make(Op::Set, Some(a.to_owned())),
            };
        }
        if a == target && !b.is_empty() && !is_param(b) {
            let operator = match (op, textual) {
                ("+", true) => Op::Append,
                ("+", false) => Op::Add,
                ("-", _) => Op::Subtract,
                ("*", _) => Op::Multiply,
                _ => Op::Divide,
            };
            return make(operator, Some(b.to_owned()));
        }
        if b == target && op == "+" && textual && !a.is_empty() && !is_param(a) {
            return make(Op::Prepend, Some(a.to_owned()));
        }
        let joined = if op == "+" && textual { "||" } else { op };
        make(Op::Expression, Some(format!("{} {joined} {}", operand(a), operand(b))))
    }

    /// A saved assignment as the standard row.
    pub(crate) fn from_assignment(assignment: &Assignment) -> Self {
        let target = format!("[{}]", assignment.field);
        let value = assignment.value.clone().unwrap_or_default();
        let (a, operator, b) = match assignment.operator {
            Op::Set => (value, String::new(), String::new()),
            Op::Clear => (String::new(), String::new(), String::new()),
            Op::Add | Op::Append => (target, "+".into(), value),
            Op::Subtract => (target, "-".into(), value),
            Op::Multiply => (target, "*".into(), value),
            Op::Divide => (target, "/".into(), value),
            Op::Prepend => (value, "+".into(), target),
            Op::Expression => simple(&value).unwrap_or_else(|| (format!("={value}"), String::new(), String::new())),
        };
        let original = Some((assignment.field.clone(), a.clone(), operator.clone(), b.clone(), assignment.clone()));
        Self { field: assignment.field.clone(), a, operator, b, original }
    }
}

/// An expression the standard row can show: one operand, or two joined by one operator (`||` shown as the standard "+").
fn simple(expression: &str) -> Option<(String, String, String)> {
    let shown = |t: &str| -> Option<String> {
        let t = t.trim();
        if is_param(t) || is_number(t) {
            return Some(t.to_owned());
        }
        let inner = t.strip_prefix('"')?.strip_suffix('"')?;
        (!inner.contains('"')).then(|| inner.to_owned())
    };
    // Top-level operators only: outside [..] and "..", and not a leading minus.
    let chars: Vec<char> = expression.chars().collect();
    let mut found: Vec<(usize, usize, &str)> = vec![];
    let (mut bracket, mut quote) = (false, false);
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '[' if !quote => bracket = true,
            ']' if !quote => bracket = false,
            '"' if !bracket => quote = !quote,
            '|' if !bracket && !quote && chars.get(i + 1) == Some(&'|') => {
                found.push((i, 2, "+"));
                i += 1;
            }
            c @ ('+' | '-' | '*' | '/') if !bracket && !quote => {
                let before = chars[..i].iter().rev().find(|c| !c.is_whitespace());
                if before.is_some() {
                    found.push((i, 1, match c { '+' => "+", '-' => "-", '*' => "*", _ => "/" }));
                }
            }
            '(' | ')' if !bracket && !quote => return None,
            _ => {}
        }
        i += 1;
    }
    match found.as_slice() {
        [] => Some((shown(expression)?, String::new(), String::new())),
        [(at, width, op)] => {
            let left: String = chars[..*at].iter().collect();
            let right: String = chars[at + width..].iter().collect();
            Some((shown(&left)?, (*op).to_owned(), shown(&right)?))
        }
        _ => None,
    }
}

impl Cond {
    fn condition(&self) -> Condition {
        let takes_value = !matches!(self.is, Is::IsEmpty | Is::IsNotEmpty);
        let range = matches!(self.is, Is::Between | Is::NotBetween);
        Condition {
            field: self.field.trim().to_owned(),
            operator: self.is,
            value: if takes_value { optional(&self.value) } else { None },
            high_value: if range { optional(&self.high) } else { None },
        }
    }
    fn from_condition(c: &Condition) -> Self {
        Self { field: c.field.clone(), is: c.operator, value: c.value.clone().unwrap_or_default(), high: c.high_value.clone().unwrap_or_default() }
    }
}

impl Group {
    fn domain(&self) -> ConditionGroup {
        ConditionGroup {
            match_mode: if self.any { MatchMode::Any } else { MatchMode::All },
            conditions: self.items.iter().filter_map(|i| match i { Item::Cond(c) => Some(c.condition()), _ => None }).collect(),
            groups: self.items.iter().filter_map(|i| match i { Item::Group(g) => Some(g.domain()), _ => None }).collect(),
        }
    }
    fn from_domain(mode: MatchMode, conditions: &[Condition], groups: &[ConditionGroup]) -> Self {
        let mut items: Vec<Item> = conditions.iter().map(|c| Item::Cond(Cond::from_condition(c))).collect();
        items.extend(groups.iter().map(|g| Item::Group(Self::from_domain(g.match_mode, &g.conditions, &g.groups))));
        Self { any: mode == MatchMode::Any, items }
    }
    fn depth(&self) -> usize {
        1 + self.items.iter().map(|i| match i { Item::Group(g) => g.depth(), _ => 0 }).max().unwrap_or(0)
    }
    /// The group at `path` (the top group for an empty path); None when the path names a condition.
    fn group_mut(&mut self, path: &[usize]) -> Option<&mut Group> {
        match path.split_first() {
            None => Some(self),
            Some((first, rest)) => match self.items.get_mut(*first)? {
                Item::Group(g) => g.group_mut(rest),
                Item::Cond(_) => None,
            },
        }
    }
    fn item(&self, path: &[usize]) -> Option<&Item> {
        let (last, parents) = path.split_last()?;
        let mut group = self;
        for p in parents {
            match group.items.get(*p)? {
                Item::Group(g) => group = g,
                Item::Cond(_) => return None,
            }
        }
        group.items.get(*last)
    }
    fn item_mut(&mut self, path: &[usize]) -> Option<&mut Item> {
        let (last, parents) = path.split_last()?;
        self.group_mut(parents)?.items.get_mut(*last)
    }
}

/// One drawn If row: a group row (its path names the group; empty for the top) or a condition row.
struct Row {
    depth: usize,
    path: Vec<usize>,
    group: bool,
}

fn flatten(group: &Group, path: &[usize], depth: usize, out: &mut Vec<Row>) {
    out.push(Row { depth, path: path.to_vec(), group: true });
    for (i, item) in group.items.iter().enumerate() {
        let mut at = path.to_vec();
        at.push(i);
        match item {
            Item::Cond(_) => out.push(Row { depth: depth + 1, path: at, group: false }),
            Item::Group(g) => flatten(g, &at, depth + 1, out),
        }
    }
}

/// Which grid the buttons act on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Grid {
    #[default]
    If,
    Then,
    Else,
}

#[derive(Clone, Debug)]
pub(crate) enum Clip {
    Item(Item),
    Statement(Statement),
}

/// The window's state between frames.
#[derive(Debug)]
pub(crate) struct Editor {
    pub id: String,
    pub name: String,
    pub subject: Subject,
    pub tree: Group,
    pub then: Vec<Statement>,
    pub otherwise: Vec<Statement>,
    /// Modify... (a saved global change, its ID fixed) rather than New....
    pub replace: bool,
    focus: Grid,
    /// The chosen row: an If path (`[]` the top group row) or a Then / Else index.
    chosen_path: Option<Vec<usize>>,
    chosen_row: Option<usize>,
    clipboard: Option<Clip>,
}

/// What a frame of the window ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Open,
    Ok,
    Cancel,
}

impl Editor {
    /// New...: one empty condition and one empty Then row under the given ID.
    pub(crate) fn new_rule(id: String) -> Self {
        Self {
            id, name: String::new(), subject: Subject::Activity,
            tree: Group { any: false, items: vec![Item::Cond(Cond::default())] },
            then: vec![Statement::default()], otherwise: vec![], replace: false,
            focus: Grid::If, chosen_path: None, chosen_row: None, clipboard: None,
        }
    }

    /// Modify...: the saved rule in the standard grids.
    pub(crate) fn from_rule(rule: &Rule) -> Self {
        Self {
            id: rule.id.clone(), name: rule.name.clone(), subject: rule.subject,
            tree: Group::from_domain(rule.match_mode, &rule.conditions, &rule.groups),
            then: rule.then.iter().map(Statement::from_assignment).collect(),
            otherwise: rule.otherwise.iter().map(Statement::from_assignment).collect(),
            replace: true, focus: Grid::If, chosen_path: None, chosen_row: None, clipboard: None,
        }
    }

    /// The rule the window describes; the command layer checks every field, operator and value when it is saved.
    pub(crate) fn rule(&self) -> Rule {
        let top = self.tree.domain();
        Rule {
            id: self.id.trim().to_owned(),
            name: self.name.trim().to_owned(),
            subject: self.subject,
            match_mode: top.match_mode,
            conditions: top.conditions,
            groups: top.groups,
            then: self.then.iter().map(Statement::assignment).collect(),
            otherwise: self.otherwise.iter().map(Statement::assignment).collect(),
        }
    }

    /// Add: a new row after the chosen one (into a chosen group), in the focused grid.
    pub(crate) fn add(&mut self) {
        let rows = match self.focus { Grid::If => None, Grid::Then => Some(&mut self.then), Grid::Else => Some(&mut self.otherwise) };
        if let Some(rows) = rows {
            let at = self.chosen_row.map_or(rows.len(), |i| (i + 1).min(rows.len()));
            rows.insert(at, Statement::default());
            self.chosen_row = Some(at);
            return;
        }
        self.insert_item(Item::Cond(Cond::default()));
    }

    fn insert_item(&mut self, item: Item) {
        let chosen = self.chosen_path.clone().unwrap_or_default();
        let is_group = chosen.is_empty() || matches!(self.tree.item(&chosen), Some(Item::Group(_)));
        let (parent, at) = if is_group {
            let len = self.tree.group_mut(&chosen).map_or(0, |g| g.items.len());
            (chosen, len)
        } else {
            let (last, parent) = chosen.split_last().expect("a condition path");
            (parent.to_vec(), last + 1)
        };
        if let Some(group) = self.tree.group_mut(&parent) {
            let at = at.min(group.items.len());
            group.items.insert(at, item);
            let mut path = parent;
            path.push(at);
            self.chosen_path = Some(path);
        }
    }

    /// Delete: the chosen row (a nested group with everything in it; the top group stays).
    pub(crate) fn delete(&mut self) -> Option<Clip> {
        let rows = match self.focus { Grid::If => None, Grid::Then => Some(&mut self.then), Grid::Else => Some(&mut self.otherwise) };
        if let Some(rows) = rows {
            let i = self.chosen_row.filter(|i| *i < rows.len())?;
            let removed = rows.remove(i);
            self.chosen_row = None;
            return Some(Clip::Statement(removed));
        }
        let path = self.chosen_path.clone().filter(|p| !p.is_empty())?;
        let (last, parent) = path.split_last()?;
        let group = self.tree.group_mut(parent)?;
        if *last >= group.items.len() {
            return None;
        }
        let removed = group.items.remove(*last);
        self.chosen_path = None;
        Some(Clip::Item(removed))
    }

    /// Change: the chosen group row between "(All of the following)" and "(Any of the following)".
    pub(crate) fn change(&mut self) {
        if self.focus != Grid::If {
            return;
        }
        let path = self.chosen_path.clone().unwrap_or_default();
        if let Some(g) = self.tree.group_mut(&path) {
            g.any = !g.any;
        }
    }

    pub(crate) fn copy(&mut self) {
        let clip = match self.focus {
            Grid::If => self.chosen_path.as_ref().filter(|p| !p.is_empty()).and_then(|p| self.tree.item(p)).cloned().map(Clip::Item),
            Grid::Then => self.chosen_row.and_then(|i| self.then.get(i)).cloned().map(Clip::Statement),
            Grid::Else => self.chosen_row.and_then(|i| self.otherwise.get(i)).cloned().map(Clip::Statement),
        };
        if clip.is_some() {
            self.clipboard = clip;
        }
    }

    pub(crate) fn cut(&mut self) {
        if let Some(clip) = self.delete() {
            self.clipboard = Some(clip);
        }
    }

    pub(crate) fn paste(&mut self) {
        match (self.clipboard.clone(), self.focus) {
            (Some(Clip::Item(item)), Grid::If) => self.insert_item(item),
            (Some(Clip::Statement(row)), Grid::Then | Grid::Else) => {
                let rows = if self.focus == Grid::Then { &mut self.then } else { &mut self.otherwise };
                let at = self.chosen_row.map_or(rows.len(), |i| (i + 1).min(rows.len()));
                rows.insert(at, row);
                self.chosen_row = Some(at);
            }
            _ => {}
        }
    }

    fn can_paste(&self) -> bool {
        matches!((&self.clipboard, self.focus), (Some(Clip::Item(_)), Grid::If) | (Some(Clip::Statement(_)), Grid::Then | Grid::Else))
    }

    /// Up / Down: the chosen row among its own group (or grid).
    pub(crate) fn shift(&mut self, down: bool) {
        let rows = match self.focus { Grid::If => None, Grid::Then => Some(&mut self.then), Grid::Else => Some(&mut self.otherwise) };
        if let Some(rows) = rows {
            let Some(i) = self.chosen_row.filter(|i| *i < rows.len()) else { return };
            let j = if down { i + 1 } else { i.wrapping_sub(1) };
            if j < rows.len() {
                rows.swap(i, j);
                self.chosen_row = Some(j);
            }
            return;
        }
        let Some(path) = self.chosen_path.clone().filter(|p| !p.is_empty()) else { return };
        let (last, parent) = path.split_last().expect("nonempty");
        let Some(group) = self.tree.group_mut(parent) else { return };
        let j = if down { last + 1 } else { last.wrapping_sub(1) };
        if j < group.items.len() {
            group.items.swap(*last, j);
            let mut moved = parent.to_vec();
            moved.push(j);
            self.chosen_path = Some(moved);
        }
    }

    /// Right: the chosen row into a new group of its own (the standard indent); Left: out of its group into the one above it.
    pub(crate) fn indent(&mut self, right: bool) {
        if self.focus != Grid::If {
            return;
        }
        let Some(path) = self.chosen_path.clone().filter(|p| !p.is_empty()) else { return };
        if right {
            let mut wrapped = self.tree.clone();
            if let Some(slot) = wrapped.item_mut(&path) {
                let item = slot.clone();
                *slot = Item::Group(Group { any: false, items: vec![item] });
                if wrapped.depth() <= MAX_GROUP_DEPTH + 1 {
                    self.tree = wrapped;
                    let mut inner = path;
                    inner.push(0);
                    self.chosen_path = Some(inner);
                }
            }
            return;
        }
        if path.len() < 2 {
            return;
        }
        let (last, parent) = path.split_last().expect("two or more");
        let (group_index, grand) = parent.split_last().expect("one or more");
        let Some(group) = self.tree.group_mut(parent) else { return };
        if *last >= group.items.len() {
            return;
        }
        let item = group.items.remove(*last);
        let emptied = group.items.is_empty();
        let Some(outer) = self.tree.group_mut(grand) else { return };
        let at = group_index + 1;
        outer.items.insert(at.min(outer.items.len()), item);
        let mut moved = grand.to_vec();
        if emptied {
            outer.items.remove(*group_index);
            moved.push(*group_index);
        } else {
            moved.push(at);
        }
        self.chosen_path = Some(moved);
    }

    /// One frame of the window. `extra` draws SAM's own controls under the grids (where the change is saved).
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, idle: bool, extra: impl FnOnce(&mut egui::Ui)) -> Outcome {
        let mut outcome = Outcome::Open;
        crate::theme::heading(ui, if self.replace { "Modify Global Change" } else { "New Global Change" });
        let max_height = (ui.ctx().content_rect().height() - 240.).max(260.);
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 600.);
                crate::kit::row(ui, |ui| {
                    crate::docked_views::above(ui, "Select Subject Area", |ui| {
                        egui::ComboBox::from_id_salt("global-change-subject").selected_text(told(subject_words(self.subject))).width(crate::kit::within(ui, 260.)).show_ui(ui, |ui| {
                            for (s, words) in SUBJECT_AREAS {
                                ui.selectable_value(&mut self.subject, s, told(words));
                            }
                        }).response.accessible_name(tr("Select Subject Area"));
                    });
                    ui.add_space(40.);
                    crate::docked_views::above(ui, "Global Change Name", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).accessible_name(tr("Global Change Name"))
.on_hover_text(trs(format!("Global change ID {}", self.id)));
                    });
                });
                egui::ScrollArea::vertical().id_salt("global-change-grids").max_height(max_height).show(ui, |ui| {
                    self.if_grid(ui);
                    ui.add_space(crate::layout::SP_SM);
                    self.statement_grid(ui, Grid::Then);
                    ui.add_space(crate::layout::SP_SM);
                    self.statement_grid(ui, Grid::Else);
                });
                extra(ui);
            });
            ui.vertical(|ui| {
                let size = egui::vec2(100., 24.);
                if crate::dialogs::side_button(ui, idle, crate::kit::cmd("OK").min_size(size)).clicked() {
                    outcome = Outcome::Ok;
                }
                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked() {
                    outcome = Outcome::Cancel;
                }
                ui.add_space(crate::layout::SP_MD);
                let on_group = self.focus == Grid::If && self.chosen_path.as_ref().is_some_and(|p| p.is_empty() || matches!(self.tree.item(p), Some(Item::Group(_))));
                let chosen = match self.focus {
                    Grid::If => self.chosen_path.as_ref().is_some_and(|p| !p.is_empty()),
                    _ => self.chosen_row.is_some(),
                };
                if crate::dialogs::side_button(ui, on_group, crate::kit::cmd("Change").min_size(size)).on_hover_text(tr("All of the following / Any of the following")).clicked() {
                    self.change();
                }
                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked() {
                    self.add();
                }
                // The 25.12 release enables Delete and Copy with the top "All of the following" row picked, and Cut only on a row of
                // its own; on the top row they change nothing.
                if crate::dialogs::side_button(ui, chosen || on_group, crate::kit::cmd("Delete").min_size(size)).clicked() {
                    self.delete();
                }
                if crate::dialogs::side_button(ui, chosen, crate::kit::cmd("Cut").min_size(size)).clicked() {
                    self.cut();
                }
                if crate::dialogs::side_button(ui, chosen || on_group, crate::kit::cmd("Copy").min_size(size)).clicked() {
                    self.copy();
                }
                if crate::dialogs::side_button(ui, self.can_paste(), crate::kit::cmd("Paste").min_size(size)).clicked() {
                    self.paste();
                }
                crate::kit::row(ui, |ui| {
                    let tree = self.focus == Grid::If;
                    if ui.add_enabled(chosen && tree, crate::kit::cmd("\u{25c0}")).on_hover_text(tr("Out of its group")).accessible_name(tr("Move left")).clicked() {
                        self.indent(false);
                    }
                    ui.vertical(|ui| {
                        if ui.add_enabled(chosen, crate::kit::cmd("\u{25b2}")).accessible_name(tr("Move up")).clicked() {
                            self.shift(false);
                        }
                        if ui.add_enabled(chosen, crate::kit::cmd("\u{25bc}")).accessible_name(tr("Move down")).clicked() {
                            self.shift(true);
                        }
                    });
                    if ui.add_enabled(chosen && tree, crate::kit::cmd("\u{25b6}")).on_hover_text(tr("Into a group of its own")).accessible_name(tr("Move right")).clicked() {
                        self.indent(true);
                    }
                });
                ui.add_space(crate::layout::SP_MD);
                crate::dialog_help::column_button(ui, "dlg-global-change", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-global-change");
        outcome
    }

    fn if_grid(&mut self, ui: &mut egui::Ui) {
        let mut rows = vec![];
        flatten(&self.tree, &[], 0, &mut rows);
        let mut picked: Option<Vec<usize>> = None;
        crate::layout::group_frame(ui).show(ui, |ui| {
            crate::layout::table_grid("global-change-if").striped(true).num_columns(5).min_col_width(80.).show(ui, |ui| {
                for head in ["If", "Parameter", "Is", "Value", "High Value"] {
                    crate::theme::strong(ui, head);
                }
                ui.end_row();
                let mut number = 0;
                for row in &rows {
                    let on = self.focus == Grid::If && self.chosen_path.as_deref() == Some(row.path.as_slice());
                    let indent = "    ".repeat(row.depth);
                    let fill = crate::file_grid::RowFill::begin(ui);
                    if row.group {
                        let any = if row.path.is_empty() { self.tree.any } else { matches!(self.tree.item(&row.path), Some(Item::Group(g)) if g.any) };
                        let words = if any { "(Any of the following)" } else { "(All of the following)" };
                        if fill.cell(ui, on, format!("{indent}\u{2212}")).clicked() {
                            picked = Some(row.path.clone());
                        }
                        if fill.cell(ui, on, crate::lang::tr(words)).clicked() {
                            picked = Some(row.path.clone());
                        }
                        ui.label("");
                        ui.label("");
                        ui.label("");
                        ui.end_row();
                        continue;
                    }
                    number += 1;
                    let (last, parent) = row.path.split_last().expect("a condition path");
                    let parent_any = if parent.is_empty() { self.tree.any } else { matches!(self.tree.item(parent), Some(Item::Group(g)) if g.any) };
                    let joiner = if *last == 0 { "Where" } else if parent_any { "Or" } else { "And" };
                    if fill.cell(ui, on, format!("{indent}{joiner}")).clicked() {
                        picked = Some(row.path.clone());
                    }
                    let Some(Item::Cond(c)) = self.tree.item_mut(&row.path) else { continue };
                    crate::kit::row(ui, |ui| {
                        if ui.add(egui::TextEdit::singleline(&mut c.field).cell_width(150.)).accessible_name(trs(format!("If field {number}"))).gained_focus() {
                            picked = Some(row.path.clone());
                        }
                        crate::global_change_ui::field_picker(ui, format!("if-field-{number}"), &mut c.field);
                    });
                    egui::ComboBox::from_id_salt(("global-change-is", number)).selected_text(told(is_words(c.is))).width(crate::kit::within(ui, 150.)).show_ui(ui, |ui| {
                        for (op, words) in IS {
                            ui.selectable_value(&mut c.is, op, told(words));
                        }
                    }).response.accessible_name(trs(format!("If is {number}")));
                    let takes = !matches!(c.is, Is::IsEmpty | Is::IsNotEmpty);
                    ui.add_enabled(takes, egui::TextEdit::singleline(&mut c.value).cell_width(120.)).accessible_name(trs(format!("If value {number}")));
                    let range = matches!(c.is, Is::Between | Is::NotBetween);
                    ui.add_enabled(range, egui::TextEdit::singleline(&mut c.high).cell_width(100.)).accessible_name(trs(format!("If high value {number}")));
                    ui.end_row();
                }
            }).as_grid(ui, "If");
        });
        if let Some(path) = picked {
            self.focus = Grid::If;
            self.chosen_path = Some(path);
        }
    }

    fn statement_grid(&mut self, ui: &mut egui::Ui, grid: Grid) {
        let section = if grid == Grid::Then { "Then" } else { "Else" };
        let mut picked: Option<usize> = None;
        let focus = self.focus;
        let chosen = self.chosen_row;
        let rows = if grid == Grid::Then { &mut self.then } else { &mut self.otherwise };
        crate::layout::group_frame(ui).show(ui, |ui| {
            crate::layout::table_grid(("global-change-statements", section)).striped(true).num_columns(6).min_col_width(60.).show(ui, |ui| {
                for head in [section, "Parameter", "Is", "Parameter/Value", "Operator", "Parameter/Value"] {
                    crate::theme::strong(ui, head);
                }
                ui.end_row();
                for (i, row) in rows.iter_mut().enumerate() {
                    let n = i + 1;
                    if crate::file_grid::cell(ui, focus == grid && chosen == Some(i), format!("{n}")).clicked() {
                        picked = Some(i);
                    }
                    crate::kit::row(ui, |ui| {
                        if ui.add(egui::TextEdit::singleline(&mut row.field).cell_width(150.)).accessible_name(trs(format!("{section} field {n}"))).gained_focus() {
                            picked = Some(i);
                        }
                        crate::global_change_ui::field_picker(ui, format!("{section}-field-{n}"), &mut row.field);
                    });
                    ui.label("=");
                    operand_box(ui, &mut row.a, &format!("{section} value {n}"), &format!("{section}-a-{n}"));
                    egui::ComboBox::from_id_salt(("global-change-operator", section, n)).selected_text(word(row.operator.as_str())).width(40.).show_ui(ui, |ui| {
                        for op in OPERATORS {
                            ui.selectable_value(&mut row.operator, op.to_owned(), if op.is_empty() { tr("(none)") } else { op });
                        }
                    }).response.accessible_name(trs(format!("{section} operator {n}")));
                    operand_box(ui, &mut row.b, &format!("{section} second value {n}"), &format!("{section}-b-{n}"));
                    ui.end_row();
                }
            }).as_grid(ui, section);
        });
        if let Some(i) = picked {
            self.focus = grid;
            self.chosen_row = Some(i);
            self.chosen_path = None;
        }
    }
}

/// A Parameter/Value box: a value as typed, or a parameter `[field]` picked from "...".
fn operand_box(ui: &mut egui::Ui, text: &mut String, name: &str, salt: &str) {
    crate::kit::row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        ui.add(egui::TextEdit::singleline(text).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).accessible_name(told(name));
        let mut field = String::new();
        crate::global_change_ui::field_picker(ui, salt.to_owned(), &mut field);
        if !field.is_empty() {
            *text = format!("[{field}]");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn statement(field: &str, a: &str, op: &str, b: &str) -> Assignment {
        Statement { field: field.into(), a: a.into(), operator: op.into(), b: b.into(), original: None }.assignment()
    }

    #[test]
    fn compat_rows_become_sam_assignments_parameter_to_parameter_included() {
        let a = |op: Op, v: Option<&str>| (op, v.map(str::to_owned));
        let got = |s: Assignment| (s.operator, s.value);
        assert_eq!(got(statement("activity_name", "Done", "", "")), a(Op::Set, Some("Done")));
        assert_eq!(got(statement("activity_code:PHASE", "", "", "")), a(Op::Clear, None));
        assert_eq!(got(statement("original_duration_hours", "[original_duration_hours]", "*", "1.1")), a(Op::Multiply, Some("1.1")));
        assert_eq!(got(statement("activity_name", "[activity_name]", "+", " (late)")), a(Op::Append, Some("(late)")));
        assert_eq!(got(statement("activity_name", "New ", "+", "[activity_name]")), a(Op::Prepend, Some("New")));
        // Parameter to parameter: SAM's expression.
        assert_eq!(got(statement("original_duration_hours", "[original_duration_hours]", "+", "[udf_field:EXTRA]")),
            a(Op::Expression, Some("[original_duration_hours] + [udf_field:EXTRA]")));
        assert_eq!(got(statement("activity_name", "[activity_id]", "+", "x")), a(Op::Expression, Some("[activity_id] || \"x\"")));
        assert_eq!(got(statement("constraint_date", "=[actual_start] + 2", "", "")), a(Op::Expression, Some("[actual_start] + 2")));
    }

    #[test]
    fn saved_assignments_show_as_compat_rows_and_save_back_unchanged() {
        let saved = [
            Assignment { field: "original_duration_hours".into(), operator: Op::Divide, value: Some("2".into()) },
            Assignment { field: "activity_name".into(), operator: Op::Expression, value: Some("SubString([activity_name], 1, 3)".into()) },
            Assignment { field: "activity_name".into(), operator: Op::Expression, value: Some("[activity_id] || \"-\"".into()) },
        ];
        let rows: Vec<Statement> = saved.iter().map(Statement::from_assignment).collect();
        assert_eq!((rows[0].a.as_str(), rows[0].operator.as_str(), rows[0].b.as_str()), ("[original_duration_hours]", "/", "2"));
        assert_eq!(rows[1].a, "=SubString([activity_name], 1, 3)");
        assert_eq!((rows[2].a.as_str(), rows[2].operator.as_str(), rows[2].b.as_str()), ("[activity_id]", "+", "-"));
        for (row, original) in rows.iter().zip(&saved) {
            assert_eq!(&row.assignment(), original, "unchanged rows save back exactly");
        }
    }

    #[test]
    fn the_if_tree_round_trips_and_its_buttons_reshape_it() {
        let mut e = Editor::new_rule("GC1".into());
        e.name = "Long tasks".into();
        e.tree.items = vec![
            Item::Cond(Cond { field: "original_duration_hours".into(), is: Is::Between, value: "8".into(), high: "40".into() }),
            Item::Cond(Cond { field: "activity_name".into(), is: Is::NotContains, value: "Test".into(), high: String::new() }),
        ];
        // Right: the second condition into a group of its own; Change: that group to Any; Add: a condition into it.
        e.focus = Grid::If;
        e.chosen_path = Some(vec![1]);
        e.indent(true);
        assert_eq!(e.chosen_path.as_deref(), Some(&[1, 0][..]));
        e.chosen_path = Some(vec![1]);
        e.change();
        e.add();
        let rule = e.rule();
        assert_eq!((rule.conditions.len(), rule.groups.len(), rule.groups[0].conditions.len()), (1, 1, 2));
        assert_eq!(rule.groups[0].match_mode, MatchMode::Any);
        assert_eq!(rule.conditions[0].high_value.as_deref(), Some("40"));
        let back = Editor::from_rule(&rule).rule();
        assert_eq!(back, rule);
        // Left: the group's first condition back out; Cut / Paste and Up / Down keep every row.
        e.chosen_path = Some(vec![1, 0]);
        e.indent(false);
        let rule = e.rule();
        assert_eq!((rule.conditions.len(), rule.groups.len()), (2, 1));
        e.focus = Grid::Then;
        e.chosen_row = Some(0);
        e.copy();
        e.paste();
        e.shift(false);
        assert_eq!(e.then.len(), 2);
        e.cut();
        assert_eq!(e.then.len(), 1);
    }
}
