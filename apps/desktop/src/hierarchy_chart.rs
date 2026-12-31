//! Hierarchy chart views (INTERFACE-032): the Projects (EPS), Work Breakdown Structure and
//! Resources windows can show their rows as a tree of boxes. `parents_from_depths` builds the tree
//! from the rows the table already shows, `place` applies Arrange Children and Align Children, and
//! `show` draws it. Presentation only: nothing here changes a schedule input.
use crate::lang::{told, tr, trs};
use crate::app::{App, View};
use crate::chart_boxes::*;
use crate::menus::Cmd;
use crate::gantt::Row;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};

const GAP_X: f32 = 16.;
const GAP_Y: f32 = 28.;
const INDENT: f32 = 28.;
const MARGIN: f32 = 16.;
const PAD: f32 = 6.;

/// One row of a chart: its ID, name, a second line and its depth in the hierarchy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub depth: usize,
    /// A project, WBS element or resource (an EPS heading or the Resources heading is not).
    pub selectable: bool,
}

/// Nodes from table rows. `only_groups` keeps heading rows only (the WBS window).
pub fn nodes_from_rows(rows: &[Row], only_groups: bool) -> Vec<Node> {
    rows.iter()
.filter(|r| !only_groups || r.group)
.map(|r| Node {
            id: r.id.clone(),
            name: r.name.clone(),
            detail: match (r.start.is_empty(), r.finish.is_empty()) {
                (true, true) => String::new(),
                // The user's Dates format (fmtsweep).
                (false, true) => crate::rate_display::date(&r.start),
                (true, false) => crate::rate_display::date(&r.finish),
                (false, false) => format!("{} to {}", crate::rate_display::date(&r.start), crate::rate_display::date(&r.finish)),
            },
            depth: r.depth,
            selectable: only_groups || !r.group,
        })
.collect()
}

/// The Resources chart: the resource directory is a flat list, so it hangs under one heading.
pub fn nodes_from_resources(resources: &[(String, String, String)]) -> Vec<Node> {
    let mut nodes = vec![Node { id: String::new(), name: "Resources".into(), detail: String::new(), depth: 0, selectable: false }];
    nodes.extend(resources.iter().map(|(id, name, kind)| Node {
        id: id.clone(),
        name: name.clone(),
        detail: kind.clone(),
        depth: 1,
        selectable: true,
    }));
    nodes
}

/// The parent of each node, by index, from the depths in display order: the nearest earlier node
/// that is shallower. A node with none (a root, or a jump past a missing level) has no parent.
pub fn parents_from_depths(depths: &[usize]) -> Vec<Option<usize>> {
    let mut stack: Vec<usize> = Vec::new();
    let mut out = Vec::with_capacity(depths.len());
    for (i, &d) in depths.iter().enumerate() {
        while stack.last().is_some_and(|&top| depths[top] >= d) {
            stack.pop();
        }
        out.push(stack.last().copied());
        stack.push(i);
    }
    out
}

struct Sub {
    w: f32,
    h: f32,
    items: Vec<(usize, f32, f32)>,
}

fn shift(items: &mut [(usize, f32, f32)], dx: f32, dy: f32) {
    for item in items {
        item.1 += dx;
        item.2 += dy;
    }
}

/// Top-left position of every box (by node index), all boxes `size`. Several roots sit side by
/// side. `how` gives the arrangement of a box's children by node index.
pub fn place(parents: &[Option<usize>], size: Vec2, how: &dyn Fn(usize) -> (Arrange, Align)) -> Vec<Pos2> {
    let n = parents.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots = Vec::new();
    for (i, p) in parents.iter().enumerate() {
        match p {
            Some(p) if *p < i => children[*p].push(i),
            _ => roots.push(i),
        }
    }
    let mut subs: Vec<Option<Sub>> = (0..n).map(|_| None).collect();
    // A parent always has a smaller index than its children, so walking back finishes children first.
    for i in (0..n).rev() {
        let kids: Vec<Sub> = children[i].iter().map(|&c| subs[c].take().expect("child placed first")).collect();
        let (bw, bh) = (size.x, size.y);
        if kids.is_empty() {
            subs[i] = Some(Sub { w: bw, h: bh, items: vec![(i, 0., 0.)] });
            continue;
        }
        let (arrange, align) = how(i);
        let mut items: Vec<(usize, f32, f32)> = Vec::new();
        let (w, h);
        match arrange {
            Arrange::Horizontal => {
                let mut x = 0.;
                let mut tallest = 0f32;
                let mut placed: Vec<(Sub, f32)> = Vec::new();
                for k in kids {
                    tallest = tallest.max(k.h);
                    let at = x;
                    x += k.w + GAP_X;
                    placed.push((k, at));
                }
                let cw = x - GAP_X;
                w = bw.max(cw);
                let (parent_x, kids_x) = match align {
                    Align::Left => (0., 0.),
                    Align::Center => ((w - bw) / 2., (w - cw) / 2.),
                    Align::Right => (w - bw, w - cw),
                };
                items.push((i, parent_x, 0.));
                for (mut k, at) in placed {
                    shift(&mut k.items, kids_x + at, bh + GAP_Y);
                    items.extend(k.items);
                }
                h = bh + GAP_Y + tallest;
            }
            Arrange::Vertical => {
                let cw = kids.iter().map(|k| k.w).fold(0., f32::max);
                let col_x = match align {
                    Align::Left => INDENT,
                    Align::Center => (bw - cw) / 2.,
                    Align::Right => bw - cw - INDENT,
                };
                let mut y = bh + GAP_Y;
                let mut placed: Vec<Sub> = Vec::new();
                for mut k in kids {
                    let dx = match align {
                        Align::Left => 0.,
                        Align::Center => (cw - k.w) / 2.,
                        Align::Right => cw - k.w,
                    };
                    shift(&mut k.items, col_x + dx, y);
                    y += k.h + GAP_Y / 2.;
                    placed.push(k);
                }
                let min_x = 0f32.min(col_x);
                let max_x = bw.max(col_x + cw);
                items.push((i, 0., 0.));
                for k in placed {
                    items.extend(k.items);
                }
                shift(&mut items, -min_x, 0.);
                w = max_x - min_x;
                h = y - GAP_Y / 2.;
            }
        }
        subs[i] = Some(Sub { w, h, items });
    }
    // Roots side by side, left aligned.
    let mut out = vec![Pos2::ZERO; n];
    let mut x = MARGIN;
    for r in roots {
        let sub = subs[r].take().expect("root placed");
        for (i, dx, dy) in sub.items {
            out[i] = Pos2::new(x + dx, MARGIN + dy);
        }
        x += sub.w + GAP_X * 2.;
    }
    out
}

/// A box size that fits the longest line at the chart's font size.
pub fn box_size(lines: &[Vec<String>], font: f32) -> Vec2 {
    let longest = lines.iter().flatten().map(|l| l.chars().count()).max().unwrap_or(4).clamp(8, 36);
    let most = lines.iter().map(Vec::len).max().unwrap_or(1);
    Vec2::new(longest as f32 * font * 0.58 + PAD * 4., most as f32 * (font + 4.) + PAD * 2.)
}

fn fit(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        text.chars().take(limit.saturating_sub(1)).chain(std::iter::once('…')).collect()
    }
}

fn color(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A box with an ID can be clicked: that picks it for Arrange and Align Children; a project, WBS
/// element or resource also becomes the window's selected row (the flag says which).
pub fn show(ui: &mut egui::Ui, kind: ChartKind, state: &ChartState, nodes: &[Node]) -> Option<(String, bool)> {
    if nodes.is_empty() {
        ui.label(match kind {
            ChartKind::Projects => tr("No projects to show in the chart."),
            ChartKind::Wbs => tr("No WBS elements to show in the chart."),
            ChartKind::Resources => tr("No resources to show in the chart."),
        });
        return None;
    }
    let settings = &state.settings[kind.index()];
    let template = state.template(kind);
    let look = &settings.look;
    let lines: Vec<Vec<String>> = nodes.iter().map(|n| template.lines(&n.id, &n.name, &n.detail)).collect();
    let size = box_size(&lines, look.font_size);
    let depths: Vec<usize> = nodes.iter().map(|n| n.depth).collect();
    let parents = parents_from_depths(&depths);
    let how = |i: usize| state.effective(kind, &nodes[i].id);
    let pos = place(&parents, size, &how);
    let mut extent = Vec2::splat(MARGIN * 2.);
    for p in &pos {
        extent.x = extent.x.max(p.x + size.x + MARGIN);
        extent.y = extent.y.max(p.y + size.y + MARGIN);
    }
    let mut clicked: Option<(String, bool)> = None;
    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        let (response, painter) = ui.allocate_painter(extent.max(ui.available_size()), Sense::hover());
        let origin = response.rect.min.to_vec2();
        let line = Stroke::new(1., color(look.line));
        let mut trunk_left = vec![f32::MAX; nodes.len()];
        let mut trunk_right = vec![f32::MIN; nodes.len()];
        for (i, parent) in parents.iter().enumerate() {
            if let Some(p) = parent {
                trunk_left[*p] = trunk_left[*p].min(pos[i].x + origin.x - 8.);
                trunk_right[*p] = trunk_right[*p].max(pos[i].x + origin.x + size.x + 8.);
            }
        }
        for (i, parent) in parents.iter().enumerate() {
            let Some(p) = parent else { continue };
            let (arrange, align) = how(*p);
            let from = Rect::from_min_size(pos[*p] + origin, size);
            let to = Rect::from_min_size(pos[i] + origin, size);
            match arrange {
                Arrange::Horizontal => {
                    let mid = from.bottom() + GAP_Y / 2.;
                    painter.line_segment([Pos2::new(from.center().x, from.bottom()), Pos2::new(from.center().x, mid)], line);
                    painter.line_segment([Pos2::new(from.center().x, mid), Pos2::new(to.center().x, mid)], line);
                    painter.line_segment([Pos2::new(to.center().x, mid), Pos2::new(to.center().x, to.top())], line);
                }
                Arrange::Vertical => {
                    let (trunk, edge) = match align {
                        Align::Right => (trunk_right[*p], to.right()),
                        _ => (trunk_left[*p], to.left()),
                    };
                    let start = trunk.clamp(from.left(), from.right());
                    let bend = from.bottom() + GAP_Y / 2.;
                    painter.line_segment([Pos2::new(start, from.bottom()), Pos2::new(start, bend)], line);
                    painter.line_segment([Pos2::new(start, bend), Pos2::new(trunk, bend)], line);
                    painter.line_segment([Pos2::new(trunk, bend), Pos2::new(trunk, to.center().y)], line);
                    painter.line_segment([Pos2::new(trunk, to.center().y), Pos2::new(edge, to.center().y)], line);
                }
            }
        }
        for (i, node) in nodes.iter().enumerate() {
            let rect = Rect::from_min_size(pos[i] + origin, size);
            let is_selected = !node.id.is_empty() && node.id == state.selected[kind.index()];
            painter.rect_filled(rect, 4., color(look.fill));
            painter.rect_stroke(
                rect,
                4.,
                if is_selected { Stroke::new(2.5, crate::theme::BLUE) } else { line },
                egui::StrokeKind::Inside,
);
            let limit = ((size.x - PAD * 2.) / (look.font_size * 0.58)) as usize;
            for (row, text) in lines[i].iter().enumerate() {
                painter.text(
                    Pos2::new(rect.left() + PAD, rect.top() + PAD + row as f32 * (look.font_size + 4.)),
                    Align2::LEFT_TOP,
                    fit(text, limit),
                    crate::theme::font(look.font_size),
                    color(look.text),
);
            }
            if !node.id.is_empty() {
                let r = ui.interact(rect, egui::Id::new(("hierarchy-box", kind.index(), i)), Sense::click());
                if r.clicked() {
                    clicked = Some((node.id.clone(), node.selectable));
                }
            }
        }
    });
    clicked
}

/// The small windows over the chart: Chart Box Template > Customize, and Chart Font and Colors.
/// Returns a refusal in words, if applying was refused.
pub fn dialogs(ctx: &egui::Context, kind: ChartKind, state: &mut ChartState) -> Option<String> {
    let mut dialog = state.dialog.take()?;
    let mut keep = true;
    let mut refusal = None;
    match &mut dialog {
        ChartDialog::Template(draft) => {
            let shown = egui::Window::new(tr("Chart Box Template")).collapsible(false).show(ctx, |ui| crate::theme::window_body(ui, |ui| {
                ui.label(trs(format!("Reusable chart box for the {} window.", kind.title())));
                crate::kit::row(ui, |ui| {
                    let label = ui.label(tr("Name"));
                    ui.text_edit_singleline(&mut draft.name).labelled_by(label.id);
                });
                for field in BoxField::ALL {
                    let mut on = draft.fields.contains(&field);
                    if ui.checkbox(&mut on, told(field.label())).changed() {
                        if on {
                            draft.fields.push(field);
                        } else {
                            draft.fields.retain(|f| *f != field);
                        }
                    }
                }
                ui.small(tr("Fields show in the order they were ticked."));
                crate::kit::row(ui, |ui| {
                    if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Save and use"), crate::kit::cmd("Save and use")).clicked() {
                        match state.save_template(kind, draft.clone()) {
                            Ok(()) => keep = false,
                            Err(e) => refusal = Some(e),
                        }
                    }
                    if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                        keep = false;
                    }
                });
            }));
            // Escape closes it, as the standard dialogs close.
            if shown.is_some_and(|s| crate::compat_behaviour::escape_closes(ctx, s.response.layer_id)) {
                keep = false;
            }
        }
        ChartDialog::FontAndColors(look) => {
            let shown = egui::Window::new(tr("Chart Font and Colors")).collapsible(false).show(ctx, |ui| crate::theme::window_body(ui, |ui| {
                // The standard Edit Font & Color box for the box text (the Font dialog offers the sizes the chart draws), then
                // the Color dialog for the box fill and the lines.
                let mut font = crate::compat_pickers::FontChoice { size: look.font_size.round() as u8, color: look.text, ..Default::default() };
                let support = crate::compat_pickers::FontSupport { sizes: (MIN_FONT as u8, MAX_FONT as u8), bold: false, italic: false, effects: false, color: true, faces: false };
                if crate::compat_pickers::edit_font_and_color(ui, "chart-font-color", &mut font, support) {
                    look.font_size = f32::from(font.size).clamp(MIN_FONT, MAX_FONT);
                    look.text = font.color;
                }
                crate::layout::form_grid("chart-colors").num_columns(2).show(ui, |ui| {
                    ui.label(tr("Box fill"));
                    crate::compat_pickers::color_button(ui, "chart-fill", "Box fill", &mut look.fill);
                    ui.end_row();
                    ui.label(tr("Lines"));
                    crate::compat_pickers::color_button(ui, "chart-lines", "Lines", &mut look.line);
                    ui.end_row();
                });
                crate::kit::row(ui, |ui| {
                    if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Apply"), crate::kit::cmd("Apply")).clicked() {
                        state.set_look(kind, look.clone());
                        keep = false;
                    }
                    if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Reset"), crate::kit::cmd("Reset")).clicked() {
                        *look = Look::default();
                    }
                    if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                        keep = false;
                    }
                });
            }));
            if shown.is_some_and(|s| crate::compat_behaviour::escape_closes(ctx, s.response.layer_id)) {
                keep = false;
            }
        }
    }
    if keep || refusal.is_some() {
        state.dialog = Some(dialog);
    }
    refusal
}

impl App {
    /// The chart window the current view is, if it has a chart (Activities does not).
    pub fn chart_kind(&self) -> Option<ChartKind> {
        match self.view {
            View::Projects => Some(ChartKind::Projects),
            View::Wbs => Some(ChartKind::Wbs),
            View::Resources => Some(ChartKind::Resources),
            View::Activities | View::Assignments | View::Risks | View::Issues | View::Thresholds | View::Tracking | View::Reports | View::WindowAnalysis => None,
        }
    }

    /// Whether a chart command is the current setting (its menu check mark).
    pub fn chart_checked(&self, cmd: Cmd) -> Option<bool> {
        let kind = self.chart_kind()?;
        if !self.charts.is_on(kind) {
            return Some(false);
        }
        let (arrange, align) = self.charts.effective(kind, self.charts.picked(kind).unwrap_or(""));
        let template = self.charts.settings[kind.index()].template;
        Some(match cmd {
            Cmd::ChartArrange(n) => Arrange::from_number(n) == Some(arrange),
            Cmd::ChartAlign(n) => Align::from_number(n) == Some(align),
            Cmd::ChartTemplate(n) => n as usize == template,
            _ => false,
        })
    }

    pub fn toggle_chart(&mut self) {
        let Some(kind) = self.chart_kind() else { return };
        let on = !self.charts.is_on(kind);
        self.charts.set_on(kind, on);
    }

    pub fn chart_arrange(&mut self, n: u8) {
        let Some(kind) = self.chart_kind().filter(|k| self.charts.is_on(*k)) else { return };
        let picked = self.charts.picked(kind).map(str::to_owned);
        let current = self.charts.effective(kind, picked.as_deref().unwrap_or("")).0;
        let how = Arrange::from_number(n).unwrap_or(match current {
            Arrange::Horizontal => Arrange::Vertical,
            Arrange::Vertical => Arrange::Horizontal,
        });
        self.charts.arrange(kind, picked.as_deref(), how);
        self.message = format!("Children {} {}", how.label().to_lowercase(), match picked { Some(id) => format!("under {id}"), None => "everywhere".into() });
    }

    pub fn chart_align(&mut self, n: u8) {
        let Some(kind) = self.chart_kind().filter(|k| self.charts.is_on(*k)) else { return };
        let picked = self.charts.picked(kind).map(str::to_owned);
        let current = self.charts.effective(kind, picked.as_deref().unwrap_or("")).1;
        let how = Align::from_number(n).unwrap_or(match current {
            Align::Left => Align::Center,
            Align::Center => Align::Right,
            Align::Right => Align::Left,
        });
        self.charts.align(kind, picked.as_deref(), how);
        self.message = format!("Children aligned {} {}", how.label().to_lowercase(), match picked { Some(id) => format!("under {id}"), None => "everywhere".into() });
    }

    pub fn chart_template(&mut self, n: u8) {
        let Some(kind) = self.chart_kind().filter(|k| self.charts.is_on(*k)) else { return };
        let index = if n == 255 { self.charts.next_template(kind) } else { n as usize };
        match self.charts.choose_template(kind, index) {
            Ok(()) => self.message = format!("Chart box template: {}", self.charts.template(kind).name),
            Err(e) => self.message = e,
        }
    }

    pub fn chart_customize(&mut self) {
        let Some(kind) = self.chart_kind().filter(|k| self.charts.is_on(*k)) else { return };
        let mut draft = self.charts.template(kind);
        if self.charts.settings[kind.index()].template < BUILTIN_COUNT {
            draft.name = format!("{} copy", draft.name);
        }
        self.charts.dialog = Some(ChartDialog::Template(draft));
    }

    pub fn chart_font_colors(&mut self) {
        let Some(kind) = self.chart_kind().filter(|k| self.charts.is_on(*k)) else { return };
        self.charts.dialog = Some(ChartDialog::FontAndColors(self.charts.settings[kind.index()].look.clone()));
    }

    /// The chart in the central pane of Projects, WBS or Resources.
    pub fn hierarchy_chart_pane(&mut self, ui: &mut egui::Ui) {
        let Some(kind) = self.chart_kind() else { return };
        let nodes = match kind {
            ChartKind::Projects => nodes_from_rows(&self.projects.items, false),
            ChartKind::Wbs => nodes_from_rows(&self.rows.items, true),
            ChartKind::Resources => {
                let list: Vec<(String, String, String)> = self
.session
.as_ref()
.map(|s| sam_commands::resource_copy::view_directory(s.document()).iter().map(|r| (r.id.clone(), r.name.clone(), r.resource_type.label().to_owned())).collect())
.unwrap_or_default();
                nodes_from_resources(&list)
            }
        };
        if let Some((id, selectable)) = show(ui, kind, &self.charts, &nodes) {
            self.charts.selected[kind.index()] = id.clone();
            if selectable {
                match kind {
                    ChartKind::Projects => self.selected_project = id,
                    ChartKind::Wbs => self.selected_wbs = id,
                    ChartKind::Resources => self.selected_resource = id,
                }
            }
        }
        if let Some(refusal) = dialogs(ui.ctx(), kind, &mut self.charts) {
            self.message = refusal;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(_: usize) -> (Arrange, Align) {
        (Arrange::Horizontal, Align::Center)
    }

    #[test]
    fn parents_follow_depths_and_a_jump_gives_a_root() {
        assert_eq!(parents_from_depths(&[0, 1, 2, 1, 0, 1]), vec![None, Some(0), Some(1), Some(0), None, Some(4)]);
        assert_eq!(parents_from_depths(&[2, 3]), vec![None, Some(0)]);
        assert!(parents_from_depths(&[]).is_empty());
    }

    #[test]
    fn horizontal_children_sit_side_by_side_under_a_centered_parent() {
        let parents = vec![None, Some(0), Some(0)];
        let size = Vec2::new(100., 40.);
        let pos = place(&parents, size, &flat);
        assert_eq!(pos[1].y, pos[2].y);
        assert!(pos[1].y > pos[0].y);
        assert!(pos[2].x > pos[1].x + 100.);
        let mid = (pos[1].x + pos[2].x + 100.) / 2.;
        assert!((pos[0].x + 50. - mid).abs() < 0.01);
    }

    #[test]
    fn align_left_and_right_move_the_parent_over_the_children() {
        let parents = vec![None, Some(0), Some(0)];
        let size = Vec2::new(100., 40.);
        let left = place(&parents, size, &|_| (Arrange::Horizontal, Align::Left));
        let right = place(&parents, size, &|_| (Arrange::Horizontal, Align::Right));
        assert_eq!(left[0].x, left[1].x);
        assert_eq!(right[0].x + 100., right[2].x + 100.);
    }

    #[test]
    fn vertical_children_stack_in_one_column_and_never_overlap() {
        let parents = vec![None, Some(0), Some(0), Some(1)];
        let size = Vec2::new(100., 40.);
        for align in Align::ALL {
            let pos = place(&parents, size, &|_| (Arrange::Vertical, align));
            assert!(pos[2].y > pos[1].y);
            let rects: Vec<Rect> = pos.iter().map(|p| Rect::from_min_size(*p, size)).collect();
            for a in 0..rects.len() {
                for b in a + 1..rects.len() {
                    assert!(!rects[a].intersects(rects[b]), "{align:?}: boxes {a} and {b} overlap");
                }
            }
            assert!(pos.iter().all(|p| p.x >= 0. && p.y >= 0.));
        }
    }

    #[test]
    fn several_roots_sit_side_by_side_and_one_box_is_placed() {
        let pos = place(&[None, None], Vec2::new(50., 20.), &flat);
        assert_eq!(pos[0].y, pos[1].y);
        assert!(pos[1].x > pos[0].x + 50.);
        assert_eq!(place(&[None], Vec2::new(50., 20.), &flat).len(), 1);
        assert!(place(&[], Vec2::new(50., 20.), &flat).is_empty());
    }

    #[test]
    fn resources_hang_under_one_heading() {
        let nodes = nodes_from_resources(&[("R1".into(), "Ann".into(), "Labor".into())]);
        assert_eq!(nodes.len(), 2);
        assert_eq!(parents_from_depths(&nodes.iter().map(|n| n.depth).collect::<Vec<_>>()), vec![None, Some(0)]);
        assert!(!nodes[0].selectable && nodes[1].selectable);
    }
}
