//! Hierarchy chart state (INTERFACE-032): the settings for the chart views of the Projects (EPS),
//! Work Breakdown Structure and Resources windows, and the reusable chart box templates.
//! Pure data and rules; `hierarchy_chart.rs` places and draws. The state lives for the session:
//! it is a presentation choice and changes no schedule input.
use std::collections::BTreeMap;

/// The three windows that have a chart view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Projects,
    Wbs,
    Resources,
}

impl ChartKind {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn title(self) -> &'static str {
        match self {
            ChartKind::Projects => "Projects",
            ChartKind::Wbs => "Work Breakdown Structure",
            ChartKind::Resources => "Resources",
        }
    }
}

/// Arrange Children: the children of a box sit side by side below it, or stacked one under another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    Horizontal,
    Vertical,
}

/// Align Children: left, center or right of the box they hang from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Arrange {
    pub const ALL: [Arrange; 2] = [Arrange::Horizontal, Arrange::Vertical];
    pub fn label(self) -> &'static str {
        match self {
            Arrange::Horizontal => "Horizontal",
            Arrange::Vertical => "Vertical",
        }
    }
    /// The command number (Cmd::ChartArrange): 0 horizontal, 1 vertical.
    pub fn from_number(n: u8) -> Option<Arrange> {
        Self::ALL.get(n as usize).copied()
    }
}

impl Align {
    pub const ALL: [Align; 3] = [Align::Left, Align::Center, Align::Right];
    pub fn label(self) -> &'static str {
        match self {
            Align::Left => "Left",
            Align::Center => "Center",
            Align::Right => "Right",
        }
    }
    /// The command number (Cmd::ChartAlign): 0 left, 1 center, 2 right.
    pub fn from_number(n: u8) -> Option<Align> {
        Self::ALL.get(n as usize).copied()
    }
}

/// What one line of a chart box shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxField {
    Id,
    Name,
    /// The row's second line: dates for a project, the resource type for a resource.
    Detail,
}

impl BoxField {
    pub const ALL: [BoxField; 3] = [BoxField::Id, BoxField::Name, BoxField::Detail];
    pub fn label(self) -> &'static str {
        match self {
            BoxField::Id => "ID",
            BoxField::Name => "Name",
            BoxField::Detail => "Detail",
        }
    }
}

/// A reusable chart box: which fields it shows, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    pub fields: Vec<BoxField>,
}

/// The templates every user has. Index 0 is the default.
pub fn builtin_templates() -> Vec<Template> {
    let t = |name: &str, fields: &[BoxField]| Template { name: name.to_owned(), fields: fields.to_vec() };
    vec![
        t("Standard", &[BoxField::Id, BoxField::Name]),
        t("Name Only", &[BoxField::Name]),
        t("ID Only", &[BoxField::Id]),
        t("Detailed", &[BoxField::Id, BoxField::Name, BoxField::Detail]),
    ]
}

/// Number of built-in templates (Cmd::ChartTemplate numbers 0..BUILTIN_COUNT).
pub const BUILTIN_COUNT: usize = 4;

impl Template {
    /// The lines of a box for a row: the fields in order, blank detail left out, never empty.
    pub fn lines(&self, id: &str, name: &str, detail: &str) -> Vec<String> {
        let mut lines: Vec<String> = self
.fields
.iter()
.filter_map(|f| match f {
                BoxField::Id => Some(id.to_owned()),
                BoxField::Name => Some(name.to_owned()),
                BoxField::Detail => (!detail.is_empty()).then(|| detail.to_owned()),
            })
.collect();
        if lines.is_empty() {
            lines.push(if id.is_empty() { name.to_owned() } else { id.to_owned() });
        }
        lines
    }
    /// A template needs a name and at least one field.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Name the chart box template.".into());
        }
        if self.fields.is_empty() {
            return Err("Choose at least one field for the chart box.".into());
        }
        Ok(())
    }
}

/// Chart Font and Colors.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub font_size: f32,
    pub fill: [u8; 3],
    pub text: [u8; 3],
    pub line: [u8; 3],
}

pub const MIN_FONT: f32 = 8.;
pub const MAX_FONT: f32 = 24.;

impl Default for Look {
    fn default() -> Self {
        Look { font_size: 12., fill: [255, 255, 255], text: [34, 55, 70], line: [90, 109, 123] }
    }
}

impl Look {
    pub fn clamped(mut self) -> Look {
        self.font_size = self.font_size.clamp(MIN_FONT, MAX_FONT);
        self
    }
}

/// One window's chart settings.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSettings {
    pub arrange: Arrange,
    pub align: Align,
    /// Index into built-in templates followed by the user's own (`ChartState::template`).
    pub template: usize,
    pub look: Look,
    /// Arrange and Align set on one box's children, by row ID.
    pub overrides: BTreeMap<String, (Arrange, Align)>,
}

impl Default for ChartSettings {
    fn default() -> Self {
        ChartSettings { arrange: Arrange::Horizontal, align: Align::Center, template: 0, look: Look::default(), overrides: BTreeMap::new() }
    }
}

/// Which small window is open over the chart.
#[derive(Clone, Debug, PartialEq)]
pub enum ChartDialog {
    /// Chart Box Template > Customize: the draft being edited.
    Template(Template),
    FontAndColors(Look),
}

/// Chart state for the whole application.
#[derive(Clone, Debug)]
pub struct ChartState {
    pub on: [bool; 3],
    pub settings: [ChartSettings; 3],
    pub customs: Vec<Template>,
    pub dialog: Option<ChartDialog>,
    /// The box picked in each window's chart (row ID; empty is none).
    pub selected: [String; 3],
}

impl Default for ChartState {
    fn default() -> Self {
        ChartState { on: [false; 3], settings: Default::default(), customs: Vec::new(), dialog: None, selected: Default::default() }
    }
}

impl ChartState {
    pub fn is_on(&self, kind: ChartKind) -> bool {
        self.on[kind.index()]
    }
    /// Show the chart (true) or go back to the table (false) in one window.
    pub fn set_on(&mut self, kind: ChartKind, on: bool) {
        self.on[kind.index()] = on;
        if !on {
            self.dialog = None;
        }
    }
    /// The picked box, if any: the scope of Arrange and Align Children.
    pub fn picked(&self, kind: ChartKind) -> Option<&str> {
        Some(self.selected[kind.index()].as_str()).filter(|s| !s.is_empty())
    }
    /// Built-in templates, then the user's own.
    pub fn templates(&self) -> Vec<Template> {
        let mut all = builtin_templates();
        all.extend(self.customs.iter().cloned());
        all
    }
    /// The template a window uses; a missing index falls back to Standard.
    pub fn template(&self, kind: ChartKind) -> Template {
        let all = self.templates();
        all.get(self.settings[kind.index()].template).cloned().unwrap_or_else(|| all[0].clone())
    }
    /// Arrange Children. With a box selected it sets that box's children; with none it sets the
    /// whole chart and forgets the per-box choices. Returns the words the status line can show.
    pub fn arrange(&mut self, kind: ChartKind, selected: Option<&str>, how: Arrange) {
        let s = &mut self.settings[kind.index()];
        match selected {
            Some(id) => {
                let align = s.overrides.get(id).map(|o| o.1).unwrap_or(s.align);
                s.overrides.insert(id.to_owned(), (how, align));
            }
            None => {
                s.arrange = how;
                s.overrides.clear();
            }
        }
    }
    /// Align Children, scoped like `arrange`.
    pub fn align(&mut self, kind: ChartKind, selected: Option<&str>, how: Align) {
        let s = &mut self.settings[kind.index()];
        match selected {
            Some(id) => {
                let arrange = s.overrides.get(id).map(|o| o.0).unwrap_or(s.arrange);
                s.overrides.insert(id.to_owned(), (arrange, how));
            }
            None => {
                s.align = how;
                s.overrides.clear();
            }
        }
    }
    /// The arrangement now in force for a box's children.
    pub fn effective(&self, kind: ChartKind, id: &str) -> (Arrange, Align) {
        let s = &self.settings[kind.index()];
        s.overrides.get(id).copied().unwrap_or((s.arrange, s.align))
    }
    /// Choose a template by index. Refuses an index that names no template.
    pub fn choose_template(&mut self, kind: ChartKind, index: usize) -> Result<(), String> {
        if index >= self.templates().len() {
            return Err("That chart box template does not exist.".into());
        }
        self.settings[kind.index()].template = index;
        Ok(())
    }
    /// Save a customised template: a new name adds one, an existing own name replaces it; a
    /// built-in name is refused. The window then uses it.
    pub fn save_template(&mut self, kind: ChartKind, template: Template) -> Result<(), String> {
        template.validate()?;
        if builtin_templates().iter().any(|b| b.name.eq_ignore_ascii_case(template.name.trim())) {
            return Err("A built-in template has that name. Choose another name.".into());
        }
        let name = template.name.trim().to_owned();
        let template = Template { name: name.clone(), ..template };
        match self.customs.iter().position(|c| c.name.eq_ignore_ascii_case(&name)) {
            Some(i) => self.customs[i] = template,
            None => self.customs.push(template),
        }
        let index = BUILTIN_COUNT + self.customs.iter().position(|c| c.name == name).unwrap_or(0);
        self.settings[kind.index()].template = index;
        Ok(())
    }
    /// Apply Chart Font and Colors to one window.
    pub fn set_look(&mut self, kind: ChartKind, look: Look) {
        self.settings[kind.index()].look = look.clamped();
    }
    /// The next template number for a toolbar button that cycles.
    pub fn next_template(&self, kind: ChartKind) -> usize {
        (self.settings[kind.index()].template + 1) % self.templates().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_template_shows_id_and_name_and_detail_only_when_asked() {
        let all = builtin_templates();
        assert_eq!(all[0].lines("A", "Alpha", "d"), vec!["A", "Alpha"]);
        assert_eq!(all[3].lines("A", "Alpha", "d"), vec!["A", "Alpha", "d"]);
        assert_eq!(all[3].lines("A", "Alpha", ""), vec!["A", "Alpha"]);
        assert_eq!(all[1].lines("A", "Alpha", "d"), vec!["Alpha"]);
    }

    #[test]
    fn template_without_a_name_or_field_is_refused() {
        assert!(Template { name: " ".into(), fields: vec![BoxField::Id] }.validate().is_err());
        assert!(Template { name: "X".into(), fields: vec![] }.validate().is_err());
        let mut state = ChartState::default();
        assert!(state.save_template(ChartKind::Wbs, Template { name: "standard".into(), fields: vec![BoxField::Id] }).is_err());
    }

    #[test]
    fn saved_template_is_used_and_replaced_by_name() {
        let mut state = ChartState::default();
        state.save_template(ChartKind::Projects, Template { name: "Mine".into(), fields: vec![BoxField::Name] }).unwrap();
        assert_eq!(state.template(ChartKind::Projects).name, "Mine");
        assert_eq!(state.settings[ChartKind::Wbs.index()].template, 0);
        state.save_template(ChartKind::Wbs, Template { name: "mine".into(), fields: vec![BoxField::Id] }).unwrap();
        assert_eq!(state.customs.len(), 1);
        assert_eq!(state.template(ChartKind::Wbs).fields, vec![BoxField::Id]);
        assert!(state.choose_template(ChartKind::Wbs, 99).is_err());
    }

    #[test]
    fn arrange_and_align_scope_to_a_selected_box_or_the_whole_chart() {
        let mut state = ChartState::default();
        state.arrange(ChartKind::Wbs, Some("W1"), Arrange::Vertical);
        assert_eq!(state.effective(ChartKind::Wbs, "W1"), (Arrange::Vertical, Align::Center));
        assert_eq!(state.effective(ChartKind::Wbs, "W2"), (Arrange::Horizontal, Align::Center));
        state.align(ChartKind::Wbs, Some("W1"), Align::Left);
        assert_eq!(state.effective(ChartKind::Wbs, "W1"), (Arrange::Vertical, Align::Left));
        state.align(ChartKind::Wbs, None, Align::Right);
        assert_eq!(state.effective(ChartKind::Wbs, "W1"), (Arrange::Horizontal, Align::Right));
        assert_eq!(state.effective(ChartKind::Projects, "W1"), (Arrange::Horizontal, Align::Center));
    }

    #[test]
    fn font_size_is_kept_in_range() {
        let mut state = ChartState::default();
        state.set_look(ChartKind::Resources, Look { font_size: 90., ..Look::default() });
        assert_eq!(state.settings[2].look.font_size, MAX_FONT);
    }
}

/// An activity box of the Activity Network and Trace Logic, drawn one way for both: a white card with a thin Sam-blue
/// outline (red when the activity is critical), a soft shadow 2 points right and below, and a bright-blue ring inside the
/// are "garish"; the boxes and bands take SAM's palette, theme.rs.)
pub(crate) fn paint_activity_box(painter: &eframe::egui::Painter, rect: eframe::egui::Rect, critical: bool, selected: bool, milestone: bool) {
    use eframe::egui::{Color32, Stroke, StrokeKind, Vec2};
    use crate::theme::{BLUE, BLUE_BRIGHT, CANVAS, CRITICAL};
    let round = if milestone { 8. } else { 2. };
    painter.rect_filled(rect.translate(Vec2::splat(2.)), round, Color32::from_black_alpha(36));
    let outline = if critical { CRITICAL } else { BLUE };
    painter.rect(rect, round, CANVAS, Stroke::new(1., outline), StrokeKind::Inside);
    if selected {
        painter.rect_stroke(rect.shrink(1.), round, Stroke::new(2., BLUE_BRIGHT), StrokeKind::Inside);
    }
}

/// The lines between the cells of a box template.
pub(crate) const COMPAT_CELL_LINE: eframe::egui::Color32 = crate::theme::BORDER;

/// A field of the standard activity box template (Activity Network and Trace Logic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompatBoxField {
    Id,
    TotalFloat,
    Name,
    OriginalDuration,
    RemainingDuration,
    Start,
    Finish,
}

/// The standard box template (PertSettings > DiagramTemplate of its built-in Activities layouts, the same in the 22.12 seed
/// and in the 25.12 release's export of Classic Schedule Layout): each field with its width, in percent of the box, and its
/// height in lines: Activity ID 80 | Total Float 20; Activity Name 80 over two lines beside Original and Remaining
/// Duration 20 each; Start 50 | Finish 50. Its box is 170 pixels wide.
pub(crate) const COMPAT_BOX_TEMPLATE: [(CompatBoxField, u8, u8); 7] = [
    (CompatBoxField::Id, 80, 1),
    (CompatBoxField::TotalFloat, 20, 1),
    (CompatBoxField::Name, 80, 2),
    (CompatBoxField::OriginalDuration, 20, 1),
    (CompatBoxField::RemainingDuration, 20, 1),
    (CompatBoxField::Start, 50, 1),
    (CompatBoxField::Finish, 50, 1),
];
/// What the default box fills: every cell of the template, Total Float, Original and Remaining Duration, Start and Finish
/// beside the Activity ID and the name. The reference's capture (the 25.12 release, row 97: A1020 showing only its ID and name)
/// was followed until the r28 walk: a box with empty cells gives the planner nothing to read, and the logic review in a
/// delay analysis needs the dates and float at a glance (Decided 7 Dec 2026, FINDINGS M1). A missing value stays blank.
pub(crate) fn default_box_text(_field: CompatBoxField, text: String) -> String {
    text
}
/// The standard box width (DiagramTemplate width 170), in points at zoom 100%.
pub(crate) const COMPAT_BOX_WIDTH: f32 = 170.;
/// One template line, in points at zoom 100% (the standard 8-point box text; SAM draws it at 11 points, DECISIONS).
pub(crate) const COMPAT_BOX_LINE: f32 = 14.;

/// A placed template cell: its field, left edge and width in percent of the box, first line and number of lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CompatBoxCell {
    pub field: CompatBoxField,
    pub left: u8,
    pub width: u8,
    pub line: usize,
    pub lines: usize,
}

/// Place a box template's cells as the standard behaviour fills its box: each cell takes the first place, line by line and left to right,
/// with room for its width and its lines (Activity Name's two lines leave the right fifth of lines 2 and 3 to the
/// two durations).
pub(crate) fn place_template(template: &[(CompatBoxField, u8, u8)]) -> Vec<CompatBoxCell> {
    let mut used: Vec<[bool; 100]> = Vec::new();
    let mut cells = Vec::with_capacity(template.len());
    for &(field, width, lines) in template {
        let (width, lines) = (usize::from(width.clamp(1, 100)), usize::from(lines.max(1)));
        let mut line = 0;
        let left = 'search: loop {
            while used.len() < line + lines {
                used.push([false; 100]);
            }
            for left in 0..=100 - width {
                if (line..line + lines).all(|l| used[l][left..left + width].iter().all(|u| !u)) {
                    break 'search left;
                }
            }
            line += 1;
        };
        for row in &mut used[line..line + lines] {
            row[left..left + width].iter_mut().for_each(|u| *u = true);
        }
        cells.push(CompatBoxCell { field, left: left as u8, width: width as u8, line, lines });
    }
    cells
}

/// The number of lines a placed template takes.
pub(crate) fn template_lines(cells: &[CompatBoxCell]) -> usize {
    cells.iter().map(|c| c.line + c.lines).max().unwrap_or(1)
}

/// Write a placed box template into an activity box already painted by paint_activity_box: an olive line between
/// cells, each cell's text in black from its left (the name wrapped over its lines), cut to its cell. `scale` is the
/// zoom (1 at 100%).
pub(crate) fn paint_template_text(painter: &eframe::egui::Painter, rect: eframe::egui::Rect, cells: &[CompatBoxCell], text: impl Fn(CompatBoxField) -> String, scale: f32) {
    use eframe::egui::{Align2, Color32, FontId, Pos2, Rect, Stroke};
    let lines = template_lines(cells) as f32;
    let inner = rect.shrink(1.);
    let line_h = inner.height() / lines;
    let edge = Stroke::new(1., COMPAT_CELL_LINE);
    let font = crate::theme::font((11. * scale).max(4.));
    let char_w = (11. * scale).max(4.) * 0.55;
    for c in cells {
        let x0 = inner.left() + inner.width() * f32::from(c.left) / 100.;
        let x1 = inner.left() + inner.width() * f32::from(c.left + c.width) / 100.;
        let y0 = inner.top() + line_h * c.line as f32;
        let y1 = y0 + line_h * c.lines as f32;
        let cell = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
        if x1 < inner.right() - 0.5 {
            painter.line_segment([Pos2::new(x1, y0), Pos2::new(x1, y1)], edge);
        }
        if y1 < inner.bottom() - 0.5 {
            painter.line_segment([Pos2::new(x0, y1), Pos2::new(x1, y1)], edge);
        }
        let value = text(c.field);
        if value.is_empty() || scale < 0.25 {
            continue;
        }
        let fits = (((x1 - x0) - 4. * scale.max(0.5)) / char_w).floor().max(1.) as usize;
        let clip = painter.with_clip_rect(cell.shrink(0.5));
        for (i, part) in wrap(&value, fits, c.lines).iter().enumerate() {
            clip.text(Pos2::new(x0 + 2. * scale.max(0.5), y0 + line_h * (i as f32 + 0.5)), Align2::LEFT_CENTER, part, font.clone(), Color32::BLACK);
        }
    }
}

/// Text cut into at most `lines` lines of `width` characters, at spaces where it can; the last line ends in "…" when
/// the text does not fit.
fn wrap(text: &str, width: usize, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() && out.len() < lines {
        if rest.chars().count() <= width {
            out.push(rest.to_owned());
            rest = "";
            break;
        }
        let cut = rest.char_indices().nth(width).map_or(rest.len(), |(i, _)| i);
        let at = if out.len() + 1 < lines { rest[..cut].rfind(' ').filter(|&i| i > 0).unwrap_or(cut) } else { cut };
        out.push(rest[..at].trim_end().to_owned());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        if let Some(last) = out.last_mut() {
            let keep: String = last.chars().take(width.saturating_sub(1)).collect();
            *last = format!("{keep}…");
        }
    }
    out
}

/// One relationship line of the Activity Network and Trace Logic, drawn one way for both: black,
/// red when it is critical, dashed when it does not drive its successor, with the standard filled arrowhead where it meets
/// the successor (C07 Trace Logic and Activity Network). `points` run from the predecessor to the successor.
pub(crate) fn paint_relationship(painter: &eframe::egui::Painter, points: &[eframe::egui::Pos2], critical: bool, driving: bool, scale: f32) {
    use eframe::egui::{Color32, Shape, Stroke};
    if points.len() < 2 {
        return;
    }
    let color = if critical { Color32::from_rgb(255, 0, 0) } else { Color32::BLACK };
    let stroke = Stroke::new(1., color);
    if driving {
        painter.add(Shape::line(points.to_vec(), stroke));
    } else {
        painter.extend(Shape::dashed_line(points, stroke, 4. * scale.max(0.5), 3. * scale.max(0.5)));
    }
    let (from, to) = (points[points.len() - 2], points[points.len() - 1]);
    let along = (to - from).normalized();
    if along.x.is_finite() && along.length() > 0. {
        let size = (7. * scale).clamp(4., 10.);
        let back = to - along * size;
        let side = eframe::egui::Vec2::new(-along.y, along.x) * (size * 0.45);
        painter.add(Shape::convex_polygon(vec![to, back + side, back - side], color, Stroke::NONE));
    }
}

#[cfg(test)]
mod compat_box_template_tests {
    use super::*;

    /// The standard box template fills its box line by line: ID and Total Float on line 1, the name's two lines beside the two
    /// durations, Start and Finish on line 4.
    #[test]
    fn the_compat_template_places_its_cells_as_compat_fills_the_box() {
        let cells = place_template(&COMPAT_BOX_TEMPLATE);
        let at = |f: CompatBoxField| cells.iter().find(|c| c.field == f).map(|c| (c.left, c.width, c.line, c.lines)).unwrap();
        assert_eq!(at(CompatBoxField::Id), (0, 80, 0, 1));
        assert_eq!(at(CompatBoxField::TotalFloat), (80, 20, 0, 1));
        assert_eq!(at(CompatBoxField::Name), (0, 80, 1, 2));
        assert_eq!(at(CompatBoxField::OriginalDuration), (80, 20, 1, 1));
        assert_eq!(at(CompatBoxField::RemainingDuration), (80, 20, 2, 1));
        assert_eq!(at(CompatBoxField::Start), (0, 50, 3, 1));
        assert_eq!(at(CompatBoxField::Finish), (50, 50, 3, 1));
        assert_eq!(template_lines(&cells), 4);
    }

    /// The default box fills every cell (r28 walk M1; the reference's capture showed only the ID and the name).
    #[test]
    fn the_default_box_fills_every_cell() {
        for f in [CompatBoxField::Id, CompatBoxField::Name, CompatBoxField::TotalFloat, CompatBoxField::OriginalDuration, CompatBoxField::RemainingDuration, CompatBoxField::Start, CompatBoxField::Finish] {
            assert!(!default_box_text(f, "x".into()).is_empty(), "{f:?}");
        }
    }

    #[test]
    fn a_long_name_wraps_at_spaces_and_ends_in_an_ellipsis_when_cut() {
        assert_eq!(wrap("Resource dependent work", 12, 2), vec!["Resource", "dependent w…"]);
        assert_eq!(wrap("Work 1", 12, 2), vec!["Work 1"]);
    }
}
