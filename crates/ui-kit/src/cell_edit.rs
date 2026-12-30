//! In-cell editing for the planner tables (Activities, WBS, Projects, Resources, Resource Assignments), the way
//! edits its tables. The 25.12 release help: "Change activity information in the Activity Table" (double-click the
//! information you want to change), "Edit a work breakdown structure element" (edit WBS information in the WBS
//! table by double-clicking it), "Projects window" (the Project Table defines project information), "Resources
//! window" (columns in the resource table define resource properties), "Resource Assignments window" (fill data
//! down from an editable cell), "Quickly enter the same text in multiple table rows" (Edit > Fill Down, Ctrl+E)
//! and "Copy and paste a range of cells" (Range Copy Shift+Ctrl+C, Range Paste Shift+Ctrl+V; read-only cells are
//!
//! One layer for every table. A table calls [`Grid::on_table`] with its rows and columns each frame, [`click`] for
//! a click on a row, [`outline`] for the current cell and [`editor`] for the open editor. The table pushes what the
//! user did into [`Grid::outbox`]; the App then says which editor a cell takes (`App::cell_spec`) and turns a
//! committed value into the very Command the details tab or dialog sends (`App::commit_cell`, through
//! `App::apply`), so a cell keeps their rules, their Undo and, on a shared project, their Preview and commit.
use crate::lang::{told, trs};
use crate::date_picker::{DateEdit, Kind};
use crate::theme::{BLUE_SELECT_EDGE, BORDER, INK};
use eframe::egui::{self, Event, Key, Modifiers, Rect, Stroke, StrokeKind};

/// The table a cell belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    Activities,
    Wbs,
    Projects,
    Resources,
    Assignments,
}

/// What a table column is, so the App can find its editor and its command. Each table names its own columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Column {
    /// An Activities catalog column.
    Activity(sam_domain::layouts::ActivityColumn),
    /// An Activities code or field column (INTERFACE-007).
    Custom(sam_domain::layout_fields::CustomField),
    /// A column of a planner layout (Projects, WBS or Resource Assignments).
    Planner(sam_domain::planner_profiles::Column),
    /// Columns of the Projects and WBS windows without a planner layout.
    ProjectId,
    ProjectName,
    ProjectLock,
    ProjectPlannedStart,
    ProjectFinish,
    WbsCode,
    WbsName,
    /// A calculated value shown in the WBS window (duration, dates, float).
    Calculated,
    /// Resources window columns.
    ResourceCodeValue,
    ResourceId,
    ResourceName,
    ResourceType,
}

/// The editor a cell opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Editor {
    Text,
    Number,
    /// A duration in the units the cell shows (hours today; the shared duration field reads units when merged).
    Duration,
    /// A drop-down list: (stored value, label), in the standard order.
    Choice(Vec<(String, String)>),
    Date(Kind),
}

/// The editor a cell opens and the value it starts with (stored form for dates, the value for a list).
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub editor: Editor,
    pub value: String,
}

/// Where the current cell goes after a commit or a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Stay,
    Up,
    Down,
    Left,
    Right,
    /// Tab: the next column, then the next row's first column.
    Next,
    /// Shift+Tab: the previous column, then the previous row's last column.
    Previous,
}

/// What the user did in a table, for the App to carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum CellEvent {
    /// Open the editor (F2, typing, a click on the current cell, a double-click). Typing replaces the value with `seed`.
    Begin { row: String, col: usize, seed: Option<String>, double: bool },
    /// The editor's value, to save; then move.
    Commit { row: String, col: usize, text: String, then: Move },
    /// Escape: close the editor, nothing saved.
    Cancel,
    /// Move the current cell (arrows, Enter, Tab without an editor open).
    Move(Move),
    /// Edit > Fill Down (Ctrl+E): the first selected row's value to the other selected rows, in the current column.
    FillDown,
    /// Range Copy (Shift+Ctrl+C) and Range Paste (Shift+Ctrl+V).
    RangeCopy,
    RangePaste,
}

/// The open editor.
#[derive(Clone, Debug, PartialEq)]
pub struct Editing {
    pub row: String,
    pub col: usize,
    pub editor: Editor,
    pub text: String,
    pub original: String,
    /// The first frame takes the keyboard focus (and selects the text unless typing began the edit).
    pub fresh: bool,
    pub select_all: bool,
    /// A list's highlighted entry.
    pub cursor: usize,
}

impl Editing {
    pub fn new(row: String, col: usize, mut spec: Spec, seed: Option<String>) -> Self {
        // A choice shows its caption in the language SAM speaks and hands back its own key.
        if let Editor::Choice(options) = &mut spec.editor {
            for (_, caption) in options.iter_mut() {
                *caption = crate::lang::word(std::mem::take(caption)).into_owned();
            }
        }
        let cursor = match &spec.editor {
            Editor::Choice(options) => options.iter().position(|(value, _)| *value == spec.value).unwrap_or(0),
            _ => 0,
        };
        let mut editing = Self {
            row,
            col,
            select_all: seed.is_none(),
            text: spec.value.clone(),
            original: spec.value,
            editor: spec.editor,
            fresh: true,
            cursor,
        };
        if let Some(seed) = seed {
            match &editing.editor {
                // Typing in a list cell jumps to the first entry that starts with what was typed.
                Editor::Choice(options) => {
                    if let Some(i) = jump(options, editing.cursor, &seed) {
                        editing.cursor = i;
                    }
                }
                _ => editing.text = seed,
            }
        }
        editing
    }
    /// The value the editor holds now (a list's highlighted entry's stored value).
    pub fn value(&self) -> String {
        match &self.editor {
            Editor::Choice(options) => options.get(self.cursor).map_or_else(String::new, |(value, _)| value.clone()),
            _ => self.text.clone(),
        }
    }
}

/// The current cell, the open editor and what the table drew last.
#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub table: Option<Table>,
    pub row: String,
    pub col: usize,
    pub editing: Option<Editing>,
    /// The rows (keys) and columns the table drew last, for the keys that move the current cell.
    pub rows: Vec<String>,
    /// The line number of each of `rows` in the table, its bands counted (the activity table fills it).
    pub numbers: Vec<usize>,
    /// Which set of rows `rows` was listed from (`on_table_keyed`), so an unchanged set is not listed again.
    pub rows_key: Option<(u64, bool)>,
    pub columns: Vec<Column>,
    pub outbox: Vec<CellEvent>,
    /// Range Copy's values (one per row), for Range Paste.
    pub range: Vec<String>,
    /// The row the table should scroll into view (after a key moved the current cell).
    pub scroll_to: Option<String>,
    /// A table key or a key that ended an edit was handled this frame: at the frame's end no widget keeps the
    /// keyboard focus (egui gives Tab to the first focusable widget when nothing has the focus).
    pub drop_focus: bool,
    /// The egui pass the table was last drawn in: its keys work only while it is on screen.
    pub drawn: u64,
    /// The row a plain click (no Ctrl or Shift) selected: Fill Down copies from it (the standard behaviour: "from the first row you select").
    pub first: String,
}

/// One grid per table, so a table in a window (Resource Assignments) keeps its own current cell beside the main one.
#[derive(Clone, Debug, Default)]
pub struct Cells {
    grids: [Grid; 5],
}

impl Cells {
    pub fn get(&self, table: Table) -> &Grid {
        &self.grids[table as usize]
    }
    pub fn get_mut(&mut self, table: Table) -> &mut Grid {
        &mut self.grids[table as usize]
    }
    /// Whether a table was drawn in the last pass or this one.
    pub fn shown(&self, table: Table, pass: u64) -> bool {
        let drawn = self.get(table).drawn;
        drawn > 0 && drawn + 1 >= pass
    }
}

impl Grid {
    /// The row on a numbered line of the table; none for a band's.
    pub fn on_line(&self, number: usize) -> Option<&String> {
        self.rows.get(self.numbers.binary_search(&number).ok()?)
    }
    /// Each frame, before its rows: the table, its row keys and its columns. Another table drops the current cell.
    pub fn on_table(&mut self, table: Table, rows: Vec<String>, columns: Vec<Column>, pass: u64) {
        self.rows_key = None;
        self.on_table_rows(table, rows, columns, pass);
    }
    /// As `on_table`, with a `key` for the rows (the table's rows being the same set as when the key was last given): the
    /// keys are listed only when the key is new or the table changed, not every frame (r23-speed).
    pub fn on_table_keyed(&mut self, table: Table, key: Option<(u64, bool)>, rows: impl FnOnce() -> Vec<String>, columns: Vec<Column>, pass: u64) {
        match key {
            Some(key) if self.rows_key == Some(key) && self.table == Some(table) => {
                self.drawn = pass.max(1);
                self.columns = columns;
            }
            _ => {
                self.on_table_rows(table, rows(), columns, pass);
                self.rows_key = key;
            }
        }
    }
    fn on_table_rows(&mut self, table: Table, rows: Vec<String>, columns: Vec<Column>, pass: u64) {
        self.drawn = pass.max(1);
        if self.table != Some(table) {
            self.table = Some(table);
            self.row.clear();
            self.col = 0;
            self.editing = None;
        }
        if self.editing.as_ref().is_some_and(|e| !rows.contains(&e.row)) {
            self.editing = None;
        }
        self.rows = rows;
        self.columns = columns;
    }
    pub fn is_current(&self, table: Table, row: &str, col: usize) -> bool {
        self.table == Some(table) && self.row == row && self.col == col
    }
    pub fn editing_at(&self, table: Table, row: &str, col: usize) -> bool {
        self.table == Some(table) && self.editing.as_ref().is_some_and(|e| e.row == row && e.col == col)
    }
    /// Where a move takes the current cell, among the rows and columns drawn last.
    pub fn target(&self, step: Move) -> Option<(String, usize)> {
        let rows = &self.rows;
        let cols = self.columns.len();
        if rows.is_empty() || cols == 0 {
            return None;
        }
        let at = rows.iter().position(|r| *r == self.row);
        let col = self.col.min(cols - 1);
        let (row, col) = match (step, at) {
            (_, None) => (0, col),
            (Move::Stay, Some(i)) => (i, col),
            (Move::Down, Some(i)) => ((i + 1).min(rows.len() - 1), col),
            (Move::Up, Some(i)) => (i.saturating_sub(1), col),
            (Move::Right, Some(i)) => (i, (col + 1).min(cols - 1)),
            (Move::Left, Some(i)) => (i, col.saturating_sub(1)),
            (Move::Next, Some(i)) if col + 1 < cols => (i, col + 1),
            (Move::Next, Some(i)) if i + 1 < rows.len() => (i + 1, 0),
            (Move::Next, Some(i)) => (i, col),
            (Move::Previous, Some(i)) if col > 0 => (i, col - 1),
            (Move::Previous, Some(i)) if i > 0 => (i - 1, cols - 1),
            (Move::Previous, Some(i)) => (i, col),
        };
        Some((rows[row].clone(), col))
    }
    /// Move the current cell; the row it lands on, for the App to select.
    pub fn go(&mut self, step: Move) -> Option<String> {
        let (row, col) = self.target(step)?;
        let moved = row != self.row;
        self.row.clone_from(&row);
        self.col = col;
        self.scroll_to = moved.then(|| row.clone());
        Some(row)
    }
    /// Open the editor on a cell.
    pub fn begin(&mut self, row: String, col: usize, spec: Spec, seed: Option<String>) {
        self.row.clone_from(&row);
        self.col = col;
        self.editing = Some(Editing::new(row, col, spec, seed));
    }
}

/// The column a pointer position falls in: `cols` are the columns' left edges after `left`, then the table's right.
pub fn column_at(cols: &[f32], left: f32, x: f32) -> Option<usize> {
    (0..cols.len().saturating_sub(1)).find(|&i| x >= left + cols[i] && x < left + cols[i + 1])
}

/// A click on a table row at column `col`. A click makes the cell current; a click on the current cell, or a
/// double-click, opens its editor (the standard behaviour). A click while another cell is being edited only moves (the editor commits
/// when it loses the focus).
pub fn click(grid: &mut Grid, table: Table, row: &str, col: usize, double: bool) {
    if grid.editing_at(table, row, col) {
        return;
    }
    let again = grid.is_current(table, row, col);
    grid.table = Some(table);
    grid.row = row.to_owned();
    grid.col = col;
    if (again || double) && grid.editing.is_none() {
        grid.outbox.push(CellEvent::Begin { row: row.to_owned(), col, seed: None, double });
    }
}

/// The current cell's outline.
pub fn outline(ui: &egui::Ui, cell: Rect) {
    ui.painter().rect_stroke(cell.shrink(0.5), 0., Stroke::new(1.5, BLUE_SELECT_EDGE), StrokeKind::Inside);
}

/// Take a key press with exactly these modifiers (egui's `consume_key` ignores extra Shift and Alt, so Tab would
/// also take Shift+Tab and Down would take Alt+Down, which opens a date's calendar).
fn take(input: &mut egui::InputState, modifiers: Modifiers, key: Key) -> bool {
    let before = input.events.len();
    // r19: matched as the platform reports the keys (Windows sends Ctrl as ctrl and command together, a Mac Cmd as mac_cmd
    // and command): an exact comparison with COMMAND alone never matched there, so Ctrl+E (Fill Down) and Shift+Ctrl+C / V
    // (range copy and paste) did nothing outside the tests.
    input.events.retain(|e| !matches!(e, Event::Key { key: k, pressed: true, modifiers: m, .. } if *k == key && m.matches_exact(modifiers)));
    input.events.len() != before
}

/// The table's keys while no editor is open and no text field has the focus: F2 and typing open the editor;
/// arrows, Enter and Tab move the current cell; Ctrl+E fills down; Shift+Ctrl+C and Shift+Ctrl+V copy and paste a
/// range. Taken from the input so no other shortcut sees them. Returns what to do, in order.
pub fn keys(ctx: &egui::Context, grid: &Grid) -> Vec<CellEvent> {
    let mut out = Vec::new();
    if grid.table.is_none() || grid.row.is_empty() || grid.editing.is_some() {
        return out;
    }
    let (row, col) = (grid.row.clone(), grid.col);
    ctx.input_mut(|i| {
        let shift_ctrl = Modifiers::COMMAND | Modifiers::SHIFT;
        if take(i, shift_ctrl, Key::C) {
            out.push(CellEvent::RangeCopy);
        }
        if take(i, shift_ctrl, Key::V) {
            out.push(CellEvent::RangePaste);
        }
        // Ctrl+D fills down in Excel and Microsoft Project.
        if take(i, Modifiers::COMMAND, Key::E) || take(i, Modifiers::COMMAND, Key::D) {
            out.push(CellEvent::FillDown);
        }
        for (modifiers, key, step) in [
            (Modifiers::NONE, Key::ArrowDown, Move::Down),
            (Modifiers::NONE, Key::ArrowUp, Move::Up),
            (Modifiers::NONE, Key::ArrowRight, Move::Right),
            (Modifiers::NONE, Key::ArrowLeft, Move::Left),
            (Modifiers::NONE, Key::Enter, Move::Down),
            (Modifiers::SHIFT, Key::Enter, Move::Up),
            (Modifiers::NONE, Key::Tab, Move::Next),
            (Modifiers::SHIFT, Key::Tab, Move::Previous),
        ] {
            if take(i, modifiers, key) {
                out.push(CellEvent::Move(step));
            }
        }
        if take(i, Modifiers::NONE, Key::F2) {
            out.push(CellEvent::Begin { row: row.clone(), col, seed: None, double: false });
        }
        let typed: String = i
.events
.iter()
.filter_map(|e| match e {
                Event::Text(text) => Some(text.as_str()),
                _ => None,
            })
.collect();
        if !typed.is_empty() && !i.modifiers.command && !i.modifiers.alt {
            i.events.retain(|e| !matches!(e, Event::Text(_)));
            out.push(CellEvent::Begin { row: row.clone(), col, seed: Some(typed), double: false });
        }
    });
    out
}

/// The entry after `from` whose label starts with `typed` (ignoring case), wrapping; the standard lists jump this way.
pub fn jump(options: &[(String, String)], from: usize, typed: &str) -> Option<usize> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() || options.is_empty() {
        return None;
    }
    let n = options.len();
    (1..=n).map(|k| (from + k) % n).find(|&i| options[i].1.to_lowercase().starts_with(&typed))
}

/// Keys that end an edit (read before the editor widget sees them): Escape cancels; Enter, Shift+Enter, Tab and
/// Shift+Tab save and move; Up and Down save and move in a text cell. In a list they move the highlight instead.
fn ending(input: &mut egui::InputState, editing: &mut Editing) -> Option<Result<Move, ()>> {
    if take(input, Modifiers::NONE, Key::Escape) {
        return Some(Err(()));
    }
    for (modifiers, key, step) in [
        (Modifiers::NONE, Key::Enter, Move::Down),
        (Modifiers::SHIFT, Key::Enter, Move::Up),
        (Modifiers::NONE, Key::Tab, Move::Next),
        (Modifiers::SHIFT, Key::Tab, Move::Previous),
    ] {
        if take(input, modifiers, key) {
            return Some(Ok(step));
        }
    }
    if let Editor::Choice(options) = &editing.editor {
        let last = options.len().saturating_sub(1);
        if take(input, Modifiers::NONE, Key::ArrowDown) {
            editing.cursor = (editing.cursor + 1).min(last);
        }
        if take(input, Modifiers::NONE, Key::ArrowUp) {
            editing.cursor = editing.cursor.saturating_sub(1);
        }
        if take(input, Modifiers::NONE, Key::Home) {
            editing.cursor = 0;
        }
        if take(input, Modifiers::NONE, Key::End) {
            editing.cursor = last;
        }
        let typed: String = input.events.iter().filter_map(|e| match e { Event::Text(t) => Some(t.as_str()), _ => None }).collect();
        if !typed.is_empty() {
            input.events.retain(|e| !matches!(e, Event::Text(_)));
            if let Some(i) = jump(options, editing.cursor, &typed) {
                editing.cursor = i;
            }
        }
        return None;
    }
    if take(input, Modifiers::NONE, Key::ArrowDown) {
        return Some(Ok(Move::Down));
    }
    if take(input, Modifiers::NONE, Key::ArrowUp) {
        return Some(Ok(Move::Up));
    }
    None
}

/// The id of the open editor's text box (stable for one edit).
fn editor_id(table: Option<Table>, editing: &Editing) -> egui::Id {
    egui::Id::unique(("sam-cell-editor", table, editing.row.as_str(), editing.col))
}

/// The open editor, drawn over its cell. Pushes Commit or Cancel to the outbox when the edit ends.
pub fn editor(ui: &mut egui::Ui, grid: &mut Grid, cell: Rect, name: &str) {
    let table = grid.table;
    let Some(editing) = grid.editing.as_mut() else { return };
    let id = editor_id(table, editing);
    let ctx = ui.ctx().clone();
    // A date's open calendar keeps its own keys (arrows, Enter, Escape).
    let calendar_open = matches!(editing.editor, Editor::Date(_)) && egui::Popup::is_any_open(&ctx);
    let mut end = if calendar_open { None } else { ui.input_mut(|i| ending(i, editing)) };
    ui.painter().rect_filled(cell, 0., crate::theme::CANVAS);
    let mut focus_left = false;
    match editing.editor.clone() {
        Editor::Text | Editor::Number | Editor::Duration => {
            if editing.fresh {
                if editing.select_all {
                    let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::select_all_str(&editing.text)));
                    state.store(&ctx, id);
                }
                ui.memory_mut(|m| m.request_focus(id));
            }
            // The cell keeps Tab, the arrows and Escape (read above), so egui moves no focus away on them.
            let keep = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
            let mut edit = egui::TextEdit::singleline(&mut editing.text)
.id(id)
.event_filter(keep)
.margin(egui::vec2(4., 2.))
.desired_width(cell.width() - 10.)
.text_color(INK);
            if matches!(editing.editor, Editor::Number | Editor::Duration) {
                edit = edit.align(egui::Align2::RIGHT_CENTER);
            }
            let response = ui.put(cell.shrink(1.), edit).accessible_name(told(name.to_owned()));
            focus_left = response.lost_focus() && !editing.fresh;
        }
        Editor::Date(kind) => {
            let (response, text_id) = ui
.scope_builder(
                    egui::UiBuilder::new().max_rect(cell.shrink(1.)).id_salt(id).layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        let text_id = ui.next_auto_id().with("sam-date").with("text");
                        if editing.fresh {
                            if editing.select_all {
                                // The box shows the date in the user's format: select all of that, so typing replaces it.
                                let shown = crate::date_picker::shown(&editing.text, kind, crate::rate_display::date_format().as_ref());
                                let mut state = egui::text_edit::TextEditState::load(ui.ctx(), text_id).unwrap_or_default();
                                state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::select_all_str(&shown)));
                                state.store(ui.ctx(), text_id);
                            }
                            ui.memory_mut(|m| m.request_focus(text_id));
                        }
                        let width = (cell.width() - ui.spacing().interact_size.y - 4.).max(40.);
                        (ui.add(DateEdit::new(&mut editing.text, kind).width(width).name(name)), text_id)
                    },
)
.inner;
            // Leaving the box for the calendar is not leaving the cell.
            focus_left = response.lost_focus() && !editing.fresh && !egui::Popup::is_any_open(&ctx)
                && !ui.memory(|m| m.has_focus(text_id));
        }
        Editor::Choice(options) => {
            let label = options.get(editing.cursor).map_or_else(String::new, |(_, label)| label.clone());
            // The choice, then the drop-down's caret drawn at the cell's right (theme::paint_caret, never a glyph).
            let painter = ui.painter().with_clip_rect(cell);
            painter.text(cell.left_center() + egui::vec2(6., 0.), egui::Align2::LEFT_CENTER, label, crate::theme::font(crate::theme::BODY), INK);
            crate::theme::paint_caret(&painter, egui::pos2(cell.right() - 9., cell.center().y), true, crate::theme::SECONDARY);
            let popup_id = id.with("list");
            let mut picked = None;
            let shown = egui::Popup::new(popup_id, ctx.clone(), cell, ui.layer_id())
.open(true)
.align(egui::RectAlign::BOTTOM_START)
.align_alternatives(&[egui::RectAlign::TOP_START])
.gap(1.)
.width(cell.width().max(170.))
.accessible_name(trs(format!("{name} list")))
.frame(egui::Frame::popup(ui.style()).fill(crate::theme::CANVAS).stroke(Stroke::new(1., BORDER)).inner_margin(egui::Margin::same(3)))
.show(|ui| {
                    egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                        for (i, (_, label)) in options.iter().enumerate() {
                            let response = crate::file_grid::row(ui, i == editing.cursor, label);
                            if editing.fresh && i == editing.cursor {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                picked = Some(i);
                            }
                        }
                    });
                });
            if let Some(i) = picked {
                editing.cursor = i;
                end = Some(Ok(Move::Stay));
            } else if !editing.fresh && ui.input(|i| i.pointer.any_pressed()) {
                // A press outside the list and the cell keeps the highlighted entry, as leaving a list does.
                let inside = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                    cell.contains(p) || shown.as_ref().is_some_and(|s| s.response.rect.contains(p))
                });
                focus_left = !inside;
            }
        }
    }
    outline(ui, cell);
    editing.fresh = false;
    if end.is_some() {
        grid.drop_focus = true;
    }
    let event = match end {
        Some(Err(())) => Some(CellEvent::Cancel),
        Some(Ok(then)) => Some(CellEvent::Commit { row: editing.row.clone(), col: editing.col, text: editing.value(), then }),
        None if focus_left => Some(CellEvent::Commit { row: editing.row.clone(), col: editing.col, text: editing.value(), then: Move::Stay }),
        None => None,
    };
    if let Some(event) = event {
        grid.outbox.push(event);
    }
}

/// The open editor gives up the keyboard focus (it has closed).
pub fn release_focus(ctx: &egui::Context, grid: &Grid) {
    if let Some(editing) = &grid.editing {
        let id = editor_id(grid.table, editing);
        ctx.memory_mut(|m| m.surrender_focus(id));
        if matches!(editing.editor, Editor::Choice(_)) {
            egui::Popup::close_id(ctx, id.with("list"));
        }
    }
}

/// A typed duration read as the standard behaviour reads a duration cell, exactly as the dialogs' duration fields read it
/// (`sam_domain::user_preferences::parse_duration` through `rate_display`): "5d", "40h", "2w", "1.5m", or a number
/// alone in the user's Time Units; the activity's calendar sizes a day when Admin Preferences say so.
pub fn duration_hours(text: &str, calendar: Option<&sam_domain::schedule::Calendar>) -> Result<sam_domain::schedule::Hours, String> {
    let (scale, units) = crate::rate_display::duration_reading(calendar);
    duration_hours_with(text, &scale, &units)
}
fn duration_hours_with(text: &str, scale: &UnitScale, units: &TimeUnits) -> Result<sam_domain::schedule::Hours, String> {
    let minutes = sam_domain::user_preferences::parse_duration(text, scale, units)?;
    u32::try_from(minutes).map(sam_domain::schedule::Hours::from_minutes).map_err(|_| "The duration is out of range.".into())
}

/// A stored duration as its cell starts it: in the user's Time Units with the unit label, as the dialogs show a
/// duration for editing ("40h", "5d"). Where the user's decimal places would round the value, more places are shown
/// (up to four, then minutes), so the text reads back to the same value: Fill Down and Range Copy carry it exactly.
pub fn duration_text(hours: sam_domain::schedule::Hours, calendar: Option<&sam_domain::schedule::Calendar>) -> String {
    let (scale, units) = crate::rate_display::duration_reading(calendar);
    duration_text_with(hours, &scale, &units)
}
fn duration_text_with(hours: sam_domain::schedule::Hours, scale: &UnitScale, units: &TimeUnits) -> String {
    let minutes = i64::from(hours.minutes());
    let mut shown = units.clone();
    shown.show_label = true;
    for places in units.decimal_places.min(4)..=4 {
        shown.decimal_places = places;
        if let Ok(text) = sam_domain::user_preferences::format_duration(minutes, scale, &shown)
            && sam_domain::user_preferences::parse_duration(&text, scale, &shown) == Ok(minutes)
        {
            return text;
        }
    }
    format!("{minutes} min")
}
use sam_domain::user_preferences::{TimeUnits, UnitScale};

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&str], cols: usize) -> Grid {
        let mut g = Grid::default();
        g.on_table(Table::Activities, rows.iter().map(|r| (*r).to_owned()).collect(), vec![Column::Calculated; cols], 1);
        g
    }

    #[test]
    fn a_click_makes_the_cell_current_and_a_second_click_or_double_click_opens_it() {
        let mut g = grid(&["A", "B"], 3);
        click(&mut g, Table::Activities, "A", 1, false);
        assert!(g.is_current(Table::Activities, "A", 1));
        assert!(g.outbox.is_empty(), "the first click only selects");
        click(&mut g, Table::Activities, "A", 1, false);
        assert_eq!(g.outbox, [CellEvent::Begin { row: "A".into(), col: 1, seed: None, double: false }]);
        g.outbox.clear();
        click(&mut g, Table::Activities, "B", 2, true);
        assert_eq!(g.outbox, [CellEvent::Begin { row: "B".into(), col: 2, seed: None, double: true }]);
    }

    #[test]
    fn keys_move_the_current_cell_within_the_drawn_rows_and_columns() {
        let mut g = grid(&["A", "B", "C"], 3);
        g.row = "A".into();
        assert_eq!(g.go(Move::Down).as_deref(), Some("B"));
        assert_eq!(g.go(Move::Down).as_deref(), Some("C"));
        assert_eq!(g.go(Move::Down).as_deref(), Some("C"), "the last row stays");
        g.go(Move::Right);
        g.go(Move::Right);
        g.go(Move::Right);
        assert_eq!(g.col, 2, "the last column stays");
        assert_eq!(g.target(Move::Next), Some(("C".into(), 2)), "Tab at the very last cell stays");
        g.row = "B".into();
        assert_eq!(g.target(Move::Next), Some(("C".into(), 0)), "Tab after the last column goes to the next row");
        g.col = 0;
        assert_eq!(g.target(Move::Previous), Some(("A".into(), 2)), "Shift+Tab before the first column goes back a row");
        assert_eq!(g.target(Move::Up), Some(("A".into(), 0)));
    }

    #[test]
    fn another_table_drops_the_current_cell_and_a_vanished_row_closes_its_editor() {
        let mut g = grid(&["A"], 2);
        g.begin("A".into(), 1, Spec { editor: Editor::Text, value: "x".into() }, None);
        g.on_table(Table::Activities, vec!["B".into()], vec![Column::Calculated; 2], 2);
        assert!(g.editing.is_none());
        g.row = "B".into();
        g.on_table(Table::Wbs, vec!["B".into()], vec![Column::Calculated], 3);
        assert!(g.row.is_empty() && g.table == Some(Table::Wbs));
    }

    #[test]
    fn typing_replaces_a_text_value_and_jumps_in_a_list() {
        let e = Editing::new("A".into(), 0, Spec { editor: Editor::Text, value: "Old".into() }, Some("N".into()));
        assert_eq!((e.text.as_str(), e.select_all), ("N", false));
        let e = Editing::new("A".into(), 0, Spec { editor: Editor::Text, value: "Old".into() }, None);
        assert!(e.select_all && e.text == "Old");
        let options = vec![
            ("task_dependent".to_owned(), "Task Dependent".to_owned()),
            ("start_milestone".to_owned(), "Start Milestone".to_owned()),
            ("finish_milestone".to_owned(), "Finish Milestone".to_owned()),
        ];
        let e = Editing::new("A".into(), 0, Spec { editor: Editor::Choice(options.clone()), value: "task_dependent".into() }, Some("f".into()));
        assert_eq!(e.value(), "finish_milestone");
        assert_eq!(jump(&options, 1, "s"), Some(1), "wraps to the only match");
        assert_eq!(jump(&options, 0, "x"), None);
        let e = Editing::new("A".into(), 0, Spec { editor: Editor::Choice(options), value: "start_milestone".into() }, None);
        assert_eq!(e.cursor, 1, "a list opens on the current value");
    }

    #[test]
    fn columns_are_found_from_the_pointer() {
        let cols = [0., 100., 250., 300.];
        assert_eq!(column_at(&cols, 10., 15.), Some(0));
        assert_eq!(column_at(&cols, 10., 255.), Some(1));
        assert_eq!(column_at(&cols, 10., 260.), Some(2), "a column starts at its left edge");
        assert_eq!(column_at(&cols, 10., 309.), Some(2));
        assert_eq!(column_at(&cols, 10., 400.), None, "the Gantt chart is no column");
    }

    #[test]
    fn durations_read_like_the_activity_dialog() {
        // SAM's defaults, as `rate_display` falls back to them: Admin Preferences' time periods (8 h a day, 40 h a
        // week, labels n h d w m y) and the user's Time Units in hours.
        let scale = UnitScale::from_admin(&sam_domain::admin_preferences::Settings::default().time_periods);
        let hours = sam_domain::user_preferences::Settings::default().time_units;
        let duration_hours = |text: &str| duration_hours_with(text, &scale, &hours);
        assert_eq!(duration_hours("40").unwrap().to_string(), "40");
        assert_eq!(duration_hours("12.5h").unwrap().to_string(), "12.5");
        assert_eq!(duration_hours(" 8 hours ").unwrap().to_string(), "8");
        assert_eq!(duration_hours("5d").unwrap().to_string(), "40");
        assert_eq!(duration_hours("2w").unwrap().to_string(), "80");
        assert_eq!(duration_hours("40h").unwrap().to_string(), "40");
        // A number alone is in the user's unit: with Days chosen, "5" is five days.
        let days = TimeUnits { unit: sam_domain::user_preferences::TimeUnit::Day, decimal_places: 2, show_label: true, sub_unit: false };
        assert_eq!(duration_hours_with("5", &scale, &days).unwrap().to_string(), "40");
        // A cell starts with the value in the user's unit, labelled, and reads back to the same value.
        let h = |text: &str| sam_domain::schedule::Hours::parse(text).unwrap();
        assert_eq!(duration_text_with(h("40"), &scale, &hours), "40h");
        assert_eq!(duration_text_with(h("12.5"), &scale, &hours), "12.5h", "the user's 0 places would round 12.5 h");
        assert_eq!(duration_text_with(h("40"), &scale, &days), "5.00d");
        for value in ["12.5", "0", "7.25", "1000"] {
            for units in [&hours, &days] {
                let text = duration_text_with(h(value), &scale, units);
                assert_eq!(duration_hours_with(&text, &scale, units).unwrap(), h(value), "{text}");
            }
        }
        assert!(duration_hours("five").is_err());
        assert!(duration_hours("-1").is_err());
    }

    #[test]
    fn table_keys_are_read_with_exact_modifiers() {
        let ctx = egui::Context::default();
        let mut g = grid(&["A", "B"], 2);
        g.row = "A".into();
        let press = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let mut input = egui::RawInput::default();
        input.events = vec![
            press(Key::Tab, Modifiers::SHIFT),
            press(Key::E, Modifiers::COMMAND),
            press(Key::C, Modifiers::COMMAND | Modifiers::SHIFT),
            press(Key::F2, Modifiers::NONE),
            Event::Text("z".into()),
        ];
        let mut seen = Vec::new();
        let mut output = ctx.run_ui(input, |ui| seen = keys(ui.ctx(), &g));
        output.textures_delta.clear();
        assert_eq!(seen, [
            CellEvent::RangeCopy,
            CellEvent::FillDown,
            CellEvent::Move(Move::Previous),
            CellEvent::Begin { row: "A".into(), col: 0, seed: None, double: false },
            CellEvent::Begin { row: "A".into(), col: 0, seed: Some("z".into()), double: false },
        ]);
    }
}
