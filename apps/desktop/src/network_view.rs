//! The Activity Network view: each activity is a box, laid out in columns by logic (an
//! activity sits one column right of its furthest predecessor), with a line per relationship.
//! Presentation only: it reads the rows the table already shows and changes no schedule input.
use crate::lang::tr;
use crate::gantt::Row;
use crate::theme::*;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use sam_domain::layouts::{NetworkField, NetworkSettings};
use std::collections::BTreeMap;

pub const BOX_WIDTH: f32 = 200.;
pub const LINE_HEIGHT: f32 = 16.;
const PAD: f32 = 6.;
const MARGIN: f32 = 16.;

/// One relationship line: predecessor, successor and the short label ("FS", "SS +8h").
pub type Link = (String, String, String);

/// A placed activity box.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: String,
    pub column: usize,
    pub rect: Rect,
    pub lines: Vec<String>,
    pub critical: bool,
    pub milestone: bool,
    /// The box shows the standard box template (the layout names no fields of its own): `lines` holds the template's texts in
    /// COMPAT_BOX_TEMPLATE's order.
    pub template: bool,
}

/// What the network draws beside the rows: each activity's Remaining Duration as the table shows it (the standard box
/// template has a cell for it), and which relationships drive their successor (dashed lines for the others, as
/// The standard behaviour draws them; every line solid when the schedule does not say).
#[derive(Clone, Copy)]
pub struct Extras<'a> {
    pub remaining: &'a BTreeMap<String, String>,
    pub driving: &'a std::collections::BTreeSet<(String, String)>,
    pub driving_known: bool,
    /// The window is a phone's (phone.rs).
    pub phone: bool,
}

/// The column of each activity: 0 with no predecessor, else one past its furthest predecessor.
/// Links to unknown IDs are ignored. Activities caught in a loop keep the column reached before
/// the loop closed, so a loop never hangs the view.
pub fn columns(ids: &[String], links: &[Link]) -> BTreeMap<String, usize> {
    let index: BTreeMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
    let mut successors = vec![Vec::new(); ids.len()];
    let mut waiting = vec![0usize; ids.len()];
    for (pred, succ, _) in links {
        if let (Some(&p), Some(&s)) = (index.get(pred.as_str()), index.get(succ.as_str())) {
            if p != s {
                successors[p].push(s);
                waiting[s] += 1;
            }
        }
    }
    let mut level = vec![0usize; ids.len()];
    let mut queue: Vec<usize> = (0..ids.len()).filter(|&i| waiting[i] == 0).collect();
    let mut next = 0;
    while next < queue.len() {
        let n = queue[next];
        next += 1;
        for &s in &successors[n] {
            level[s] = level[s].max(level[n] + 1);
            waiting[s] -= 1;
            if waiting[s] == 0 {
                queue.push(s);
            }
        }
    }
    ids.iter().cloned().zip(level).collect()
}

fn field_text(row: &Row, field: NetworkField, span: Option<[i64; 4]>) -> String {
    match field {
        NetworkField::Id => row.id.clone(),
        NetworkField::Name => row.name.clone(),
        NetworkField::Duration => row.duration.clone(),
        // The user's Dates format, as the table shows them (fmtsweep).
        NetworkField::Start => crate::gantt::display_date(&row.start, row.actual_start),
        NetworkField::Finish => crate::gantt::display_date(&row.finish, row.actual_finish),
        // The activity's calendar sizes a day when Admin Preferences say "use assigned calendar" (fmtsweep, F11-1).
        NetworkField::TotalFloat => row.total_float.text_with(span),
        NetworkField::EstimateTimeToComplete => row.estimate_text(sam_domain::layouts::ActivityColumn::EstimateTimeToComplete).unwrap_or_default(),
        NetworkField::EtcLaborUnits => row.estimate_text(sam_domain::layouts::ActivityColumn::EtcLaborUnits).unwrap_or_default(),
    }
}

/// A group band of the network (the standard behaviour draws the layout's grouping, WBS by default, as bands across the network, each
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub id: String,
    /// The WBS code (or group value) the WBS pane lists.
    pub code: String,
    /// The band's title: the WBS name (or group value).
    pub title: String,
    pub depth: usize,
    pub rect: Rect,
}
/// The network laid out: boxes, bands and the drawing size at scale 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub placed: Vec<Placed>,
    pub bands: Vec<Band>,
    pub size: Vec2,
}

/// A band's title strip.
pub const BAND_HEAD: f32 = 18.;
/// How far each nested band starts right of its parent (the standard behaviour draws the parent's colour down its left side).
pub const BAND_INSET: f32 = 8.;
const BAND_PAD: f32 = 8.;
/// The smallest scale the network shrinks to when fitting its pane (the standard behaviour opens the network zoomed out to fit).
const MIN_SCALE: f32 = 0.3;
/// A band's colour and its words' colour per group level when the layout keeps none: SAM's blues, deepest first, with white
/// words on the two dark ones and ink on the light ones (the same set as the Projects window's EPS bands,
pub const COMPAT_LEVELS: [([u8; 3], [u8; 3]); 5] = [
    ([21, 74, 98], [255, 255, 255]),
    ([30, 99, 130], [255, 255, 255]),
    ([212, 219, 226], [34, 55, 70]),
    ([230, 234, 238], [34, 55, 70]),
    ([242, 244, 246], [34, 55, 70]),
];

/// A group heading's code and title: a WBS row's code and name, or a layout group's value from its heading text
/// ("<by>: <value> (<n> activities)").
fn band_names(row: &Row) -> (String, String) {
    match row.id.strip_prefix(crate::gantt::GROUP_ROW_PREFIX) {
        Some(rest) => {
            let key = rest.split_once(':').map_or(rest, |(_, k)| k);
            let label = row.name.split_once(": ").map_or(row.name.as_str(), |(_, l)| l);
            let label = label.rsplit_once(" (").map_or(label, |(l, _)| l);
            (key.rsplit('/').next().unwrap_or(key).to_owned(), label.to_owned())
        }
        None => (row.id.clone(), row.name.clone()),
    }
}

/// Place every activity row (group headings are left out) under the saved settings.
#[cfg(test)]
pub fn place(rows: &[Row], links: &[Link], settings: &NetworkSettings) -> Vec<Placed> {
    plan(rows, links, settings, &BTreeMap::new(), &BTreeMap::new()).placed
}

/// The texts of the standard box template for one row, in COMPAT_BOX_TEMPLATE's order.
fn template_texts(row: &Row, span: Option<[i64; 4]>, remaining: &BTreeMap<String, String>) -> Vec<String> {
    use crate::chart_boxes::CompatBoxField as F;
    crate::chart_boxes::COMPAT_BOX_TEMPLATE
.iter()
.map(|(field, _, _)| crate::chart_boxes::default_box_text(*field, match field {
            F::Id => row.id.clone(),
            F::TotalFloat => row.total_float.text_with(span),
            F::Name => row.name.clone(),
            F::OriginalDuration => row.duration.clone(),
            F::RemainingDuration => remaining.get(&row.id).cloned().unwrap_or_default(),
            F::Start => crate::gantt::display_date(&row.start, row.actual_start),
            F::Finish => crate::gantt::display_date(&row.finish, row.actual_finish),
        }))
.collect()
}

/// The network as lays it out: the boxes in columns by logic (one column for every activity, whatever its band),
/// and the layout's group headings as bands from top to bottom in the table's order, each band holding the boxes of
/// its own activities, stacked per column, with its nested bands below them.
///
/// A layout that names no box fields shows the standard box template (chart_boxes::COMPAT_BOX_TEMPLATE, 170 wide, four lines;
pub fn plan(rows: &[Row], links: &[Link], settings: &NetworkSettings, spans: &BTreeMap<String, [i64; 4]>, remaining: &BTreeMap<String, String>) -> Plan {
    let ids: Vec<String> = rows.iter().filter(|r| !r.group).map(|r| r.id.clone()).collect();
    let column_of = columns(&ids, links);
    let fields = settings.shown_fields();
    let template = settings.fields.is_empty();
    let (gap_x, gap_y) = settings.spacing.gaps();
    let (box_width, height) = if template {
        let lines = crate::chart_boxes::template_lines(&crate::chart_boxes::place_template(&crate::chart_boxes::COMPAT_BOX_TEMPLATE));
        (crate::chart_boxes::COMPAT_BOX_WIDTH, crate::chart_boxes::COMPAT_BOX_LINE * lines as f32 + 2.)
    } else {
        (BOX_WIDTH, PAD * 2. + LINE_HEIGHT * fields.len() as f32)
    };
    let depths: Vec<usize> = rows.iter().filter(|r| r.group).map(|r| r.depth).collect();
    let (min_depth, max_depth) = (depths.iter().copied().min().unwrap_or(0), depths.iter().copied().max().unwrap_or(0));
    let left = if depths.is_empty() { MARGIN } else { MARGIN + (max_depth - min_depth + 1) as f32 * BAND_INSET + BAND_PAD };
    let mut placed = Vec::with_capacity(ids.len());
    let mut bands: Vec<Band> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    // The next free y in each column of the run of activities being placed (empty between runs).
    let mut lane: BTreeMap<usize, f32> = BTreeMap::new();
    let mut cursor = MARGIN;
    let end_run = |lane: &mut BTreeMap<usize, f32>, cursor: &mut f32| {
        if let Some(bottom) = lane.values().copied().reduce(f32::max) {
            *cursor = bottom - gap_y + BAND_PAD;
        }
        lane.clear();
    };
    for row in rows {
        if row.group {
            end_run(&mut lane, &mut cursor);
            while let Some(&b) = open.last() {
                if bands[b].depth < row.depth {
                    break;
                }
                bands[b].rect.max.y = cursor;
                cursor += BAND_PAD / 2.;
                open.pop();
            }
            let (code, title) = band_names(row);
            let x = MARGIN + row.depth.saturating_sub(min_depth) as f32 * BAND_INSET;
            open.push(bands.len());
            bands.push(Band { id: row.id.clone(), code, title, depth: row.depth, rect: Rect::from_min_max(Pos2::new(x, cursor), Pos2::new(x, cursor)) });
            cursor += BAND_HEAD + BAND_PAD;
            continue;
        }
        let column = column_of.get(&row.id).copied().unwrap_or(0);
        let y = lane.entry(column).or_insert(cursor);
        let x = left + column as f32 * (box_width + gap_x);
        let span = spans.get(row.id.as_str()).copied();
        placed.push(Placed {
            id: row.id.clone(),
            column,
            rect: Rect::from_min_size(Pos2::new(x, *y), Vec2::new(box_width, height)),
            lines: if template { template_texts(row, span, remaining) } else { fields.iter().map(|f| field_text(row, *f, span)).collect() },
            critical: row.critical,
            milestone: row.milestone,
            template,
        });
        *y += height + gap_y;
    }
    end_run(&mut lane, &mut cursor);
    while let Some(b) = open.pop() {
        bands[b].rect.max.y = cursor;
        cursor += BAND_PAD / 2.;
    }
    // Bands run across the whole network as expected.
    let right = placed.iter().map(|p| p.rect.right()).fold(left + box_width, f32::max) + BAND_PAD;
    for b in &mut bands {
        b.rect.max.x = right;
    }
    let bottom = placed.iter().map(|p| p.rect.bottom()).fold(cursor, f32::max);
    Plan { placed, bands, size: Vec2::new(right + MARGIN, bottom + MARGIN) }
}

/// The scale that fits a drawing of `size` into `area`: at most 1 (never enlarged), at least MIN_SCALE (the view
/// scrolls beyond that).
pub fn fit_scale(size: Vec2, area: Vec2) -> f32 {
    if size.x <= 0. || size.y <= 0. {
        return 1.;
    }
    (area.x / size.x).min(area.y / size.y).clamp(MIN_SCALE, 1.)
}

/// How large the network is drawn. It opens zoomed out to fit its pane; the magnifiers, Ctrl and the wheel, two fingers and the row under the
/// chart make it larger or smaller, and dragging moves it.
#[derive(Clone, Debug, Default)]
pub struct Zoom {
    /// None: as large as fits.
    scale: Option<f32>,
    /// What the last frame drew: its scale, and how far it was scrolled.
    shown: f32,
    offset: Vec2,
    /// A place in the pane that keeps what it shows while the scale changes; none: the chosen box, else the middle.
    hold: Option<Vec2>,
}

/// The largest scale: a box is about 500 points wide.
const LARGEST: f32 = 4.;

impl Zoom {
    /// One press of a magnifier.
    pub fn step(&mut self, larger: bool) {
        self.by(if larger { 1.25 } else { 0.8 }, None);
    }
    pub fn fit(&mut self) {
        self.scale = None;
    }
    fn by(&mut self, factor: f32, hold: Option<Vec2>) {
        let now = if self.shown > 0. { self.shown } else { 1. };
        self.scale = Some((now * factor).clamp(MIN_SCALE, LARGEST));
        self.hold = hold;
    }
    /// The scale the last frame drew.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> f32 {
        self.shown
    }
    /// How far the chart has to be scrolled so that what stands at `keep` in the pane still stands there at the scale `to`.
    fn scrolled(&self, keep: Vec2, to: f32) -> Vec2 {
        ((self.offset + keep) * (to / self.shown.max(0.01)) - keep).max(Vec2::ZERO)
    }
}

/// The row under the chart.
const ZOOM_ROW: f32 = 32.;

fn fit(text: &str, width: f32) -> String {
    let limit = ((width / 6.5) as usize).max(4);
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        text.chars().take(limit - 1).chain(std::iter::once('…')).collect()
    }
}

/// A band's colour and text colour: the layout's own for the level (the standard Levels, `look`), else the standard default.
fn level_look(look: &[(Option<[u8; 3]>, Option<[u8; 3]>)], depth: usize) -> (egui::Color32, egui::Color32) {
    let (back, ink) = COMPAT_LEVELS[depth.min(COMPAT_LEVELS.len() - 1)];
    let (b, i) = look.get(depth).copied().unwrap_or((None, None));
    (crate::compat_pickers::rgb(b.unwrap_or(back)), crate::compat_pickers::rgb(i.unwrap_or(ink)))
}

/// The standard WBS pane beside the network: the bands' codes and names as a tree.
fn wbs_pane(ui: &mut egui::Ui, bands: &[Band]) {
    use crate::grid_role::GridRole;
    let min_depth = bands.iter().map(|b| b.depth).min().unwrap_or(0);
    egui::ScrollArea::both().id_salt("network-wbs-pane").auto_shrink([false, false]).show(ui, |ui| {
        crate::layout::table_grid("network-wbs").striped(true).num_columns(2)
.show(ui, |ui| {
                crate::theme::strong(ui, tr("WBS Code"));
                crate::theme::strong(ui, tr("WBS Name"));
                ui.end_row();
                for b in bands {
                    ui.push_id(&b.id, |ui| {
                        crate::kit::row(ui, |ui| {
                            ui.add_space((b.depth - min_depth) as f32 * 12.);
                            ui.label(&b.code);
                        })
                    });
                    ui.label(&b.title);
                    ui.end_row();
                }
            })
.as_grid(ui, "WBS");
    });
}

/// Draw the network: The standard WBS pane on the left when the layout groups its activities, the network in its group bands
/// on the right, zoomed out to fit the pane. `band_look` is the layout's band
/// and text colour per level (the standard Levels), when it keeps them. Returns the ID of a box clicked this frame.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    rows: &[Row],
    links: &[Link],
    settings: &NetworkSettings,
    selected: &str,
    show_lines: bool,
    spans: &BTreeMap<String, [i64; 4]>,
    band_look: &[(Option<[u8; 3]>, Option<[u8; 3]>)],
    extras: Extras<'_>,
    zoom: &mut Zoom,
) -> Option<String> {
    let plan = plan(rows, links, settings, spans, extras.remaining);
    let cells = crate::chart_boxes::place_template(&crate::chart_boxes::COMPAT_BOX_TEMPLATE);
    if plan.placed.is_empty() {
        ui.label(tr("No activities to show in the network."));
        return None;
    }
    let full = ui.available_rect_before_wrap();
    // A phone has no room for the WBS beside the chart; the bands name it there.
    let pane_w = if plan.bands.is_empty() || extras.phone { 0. } else { (full.width() * 0.25).clamp(150., 260.) };
    if pane_w > 0. {
        let pane = Rect::from_min_size(full.min, Vec2::new(pane_w, full.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| wbs_pane(ui, &plan.bands));
    }
    let area = Rect::from_min_max(Pos2::new(full.min.x + if pane_w > 0. { pane_w + 4. } else { 0. }, full.min.y), full.max - Vec2::new(0., ZOOM_ROW));
    let row = Rect::from_min_max(Pos2::new(area.min.x, area.max.y + 4.), full.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        if ui.add_enabled(zoom.shown > MIN_SCALE, crate::kit::cmd("Zoom out").small()).clicked() { zoom.step(false); }
        ui.label(format!("{:.0}%", zoom.shown * 100.));
        if ui.add_enabled(zoom.shown < LARGEST, crate::kit::cmd("Zoom in").small()).clicked() { zoom.step(true); }
        if ui.add_enabled(zoom.scale.is_some(), crate::kit::cmd("Show All").small()).clicked() { zoom.fit(); }
    });
    // Ctrl and the wheel, or two fingers: what is under the pointer stays there.
    if let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p) && ui.rect_contains_pointer(area)) {
        let factor = ui.input(|i| i.zoom_delta());
        if factor.is_finite() && factor > 0. && (factor - 1.).abs() > f32::EPSILON { zoom.by(factor, Some(at - area.min)); }
    }
    let by_id: BTreeMap<&str, &Placed> = plan.placed.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut clicked = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        // On a phone the whole network would be too small to read: it opens at its beginning, large enough, and Show All shows it whole.
        if extras.phone && zoom.shown == 0. { zoom.scale = Some(fit_scale(plan.size, area.size()).max(0.9)); }
        let s = zoom.scale.unwrap_or_else(|| fit_scale(plan.size, area.size()));
        let mut chart = egui::ScrollArea::both().id_salt("network-chart").auto_shrink([false, false])
.scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() });
        if zoom.shown > 0. && (s - zoom.shown).abs() > 1e-4 {
            let chosen = by_id.get(selected).map(|p| p.rect.center().to_vec2() * zoom.shown - zoom.offset).filter(|at| Rect::from_min_size(Pos2::ZERO, area.size()).contains(at.to_pos2()));
            let keep = zoom.hold.take().or(chosen).unwrap_or(area.size() / 2.);
            chart = chart.scroll_offset(zoom.scrolled(keep, s));
        }
        let drawn = chart.show(ui, |ui| {
            let (response, painter) = ui.allocate_painter((plan.size * s).max(ui.available_size()), Sense::hover());
            let o = response.rect.min;
            let at = |p: Pos2| o + p.to_vec2() * s;
            let map = |r: Rect| Rect::from_min_max(at(r.min), at(r.max));
            for b in &plan.bands {
                let (back, ink) = level_look(band_look, b.depth);
                let r = map(b.rect);
                let head = Rect::from_min_max(r.min, Pos2::new(r.max.x, r.min.y + BAND_HEAD * s));
                painter.rect_filled(head, 0., back);
                painter.rect_filled(Rect::from_min_max(Pos2::new(r.min.x, head.max.y), Pos2::new(r.min.x + BAND_INSET * s * 0.75, r.max.y)), 0., back);
                painter.rect_stroke(r, 0., Stroke::new(1., back), egui::StrokeKind::Inside);
                // The band's name stays in sight when its beginning is scrolled away.
                let name = Pos2::new(head.left().max(area.left()) + 4. * s, head.center().y);
                painter.with_clip_rect(head).text(name, Align2::LEFT_CENTER, &b.title, crate::theme::font((11. * s).max(5.)), ink);
            }
            if show_lines {
                for (pred, succ, label) in links {
                    let (Some(a), Some(b)) = (by_id.get(pred.as_str()), by_id.get(succ.as_str())) else { continue };
                    let from = at(Pos2::new(a.rect.right(), a.rect.center().y));
                    let to = at(Pos2::new(b.rect.left(), b.rect.center().y));
                    let critical = a.critical && b.critical;
                    let color = if critical { egui::Color32::from_rgb(255, 0, 0) } else { egui::Color32::BLACK };
                    let driving = !extras.driving_known || extras.driving.contains(&(pred.clone(), succ.clone()));
                    let mid = (from.x + to.x) / 2.;
                    // The standard relationship line, shared with Trace Logic.
                    crate::chart_boxes::paint_relationship(&painter, &[from, Pos2::new(mid, from.y), Pos2::new(mid, to.y), to], critical, driving, s);
                    if settings.link_labels && !label.is_empty() {
                        painter.text(Pos2::new(mid + 3., (from.y + to.y) / 2.), Align2::LEFT_CENTER, label, crate::theme::font((10. * s).max(5.)), color);
                    }
                }
            }
            for p in &plan.placed {
                let rect = map(p.rect);
                let hit = ui.interact(rect, ui.id().with(("network_box", p.id.as_str())), Sense::click());
                // The box is painted, so name it for a screen reader by its Activity ID.
                hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, p.id.clone()));
                if hit.clicked() {
                    clicked = Some(p.id.clone());
                }
                let chosen = p.id == selected;
                // The standard box look, shared with Trace Logic.
                crate::chart_boxes::paint_activity_box(&painter, rect, p.critical, chosen, p.milestone);
                if p.template {
                    let texts = &p.lines;
                    let index = |f| crate::chart_boxes::COMPAT_BOX_TEMPLATE.iter().position(|(g, _, _)| *g == f);
                    crate::chart_boxes::paint_template_text(&painter, rect, &cells, |f| index(f).and_then(|i| texts.get(i)).cloned().unwrap_or_default(), s);
                    continue;
                }
                let text = painter.with_clip_rect(rect.shrink(1.));
                for (i, line) in p.lines.iter().enumerate() {
                    text.text(
                        at(p.rect.min + Vec2::new(PAD, PAD + LINE_HEIGHT * i as f32 + LINE_HEIGHT / 2.)),
                        Align2::LEFT_CENTER,
                        fit(line, BOX_WIDTH - PAD * 2.),
                        crate::theme::font((12. * s).max(4.)),
                        INK,
);
                }
            }
        });
        (zoom.shown, zoom.offset) = (s, drawn.state.offset());
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gantt::FloatValue;

    fn row(id: &str) -> Row {
        Row {
            estimates: Default::default(),
            id: id.into(),
            name: format!("Name {id}"),
            duration: "8h".into(),
            start: "2026-01-05 08:00".into(),
            finish: "2026-01-05 16:00".into(),
            group: false,
            depth: 1,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: FloatValue::Hours("0".into()),
        }
    }
    fn link(a: &str, b: &str) -> Link {
        (a.into(), b.into(), "FS".into())
    }

    #[test]
    fn zooming_keeps_what_is_looked_at_and_stays_within_its_limits() {
        let mut z = Zoom { shown: 0.5, offset: Vec2::new(100., 40.), ..Zoom::default() };
        // A point 200 right and 60 down in the pane shows (300, 100) of the half-size chart, which is (600, 200) of it at full size.
        let keep = Vec2::new(200., 60.);
        assert_eq!(z.scrolled(keep, 1.), Vec2::new(400., 140.));
        assert_eq!(z.scrolled(keep, 0.25), Vec2::ZERO, "it never scrolls past the corner");
        for _ in 0..40 { z.step(true); z.shown = z.scale.unwrap(); }
        assert_eq!(z.shown, LARGEST);
        for _ in 0..40 { z.step(false); z.shown = z.scale.unwrap(); }
        assert_eq!(z.shown, MIN_SCALE);
        z.fit();
        assert!(z.scale.is_none());
    }

    #[test]
    fn column_is_one_past_the_furthest_predecessor() {
        let ids: Vec<String> = ["A", "B", "C", "D"].iter().map(|s| s.to_string()).collect();
        let c = columns(&ids, &[link("A", "B"), link("B", "C"), link("A", "C"), link("A", "D")]);
        assert_eq!((c["A"], c["B"], c["C"], c["D"]), (0, 1, 2, 1));
    }

    #[test]
    fn a_loop_and_unknown_ids_do_not_hang_or_panic() {
        let ids: Vec<String> = ["A", "B", "C"].iter().map(|s| s.to_string()).collect();
        let c = columns(&ids, &[link("A", "B"), link("B", "C"), link("C", "B"), link("X", "A"), link("A", "A")]);
        assert_eq!(c["A"], 0);
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn boxes_follow_the_saved_fields_and_skip_group_headings() {
        let mut group = row("G");
        group.group = true;
        let rows = vec![group, row("A"), row("B")];
        let default = place(&rows, &[link("A", "B")], &NetworkSettings::default());
        assert_eq!(default.len(), 2);
        // No fields of its own: the default box (170 wide) fills every cell it has a value for (chart_boxes::default_box_text).
        assert!(default[0].template && default[0].lines.len() == 7);
        assert_eq!((default[0].lines[0].as_str(), default[0].lines[2].as_str()), ("A", "Name A"));
        let rest: Vec<&str> = [1, 3, 4, 5, 6].iter().map(|&i| default[0].lines[i].as_str()).collect();
        assert_eq!(rest, ["0h", "8h", "", "05-Jan-26 08:00", "05-Jan-26 16:00"], "float, original duration, Start and Finish; no remaining duration is known here");
        assert_eq!(default[0].rect.width(), crate::chart_boxes::COMPAT_BOX_WIDTH);
        assert!(default[1].rect.left() > default[0].rect.right());
        let settings = NetworkSettings { fields: vec![NetworkField::Duration, NetworkField::Id], ..Default::default() };
        let custom = place(&rows, &[], &settings);
        assert_eq!(custom[0].lines, vec!["8h", "A"]);
        assert!(!custom[0].template);
        assert_eq!(custom[0].column, 0);
        assert_eq!(custom[1].column, 0);
        assert!(custom[1].rect.top() > custom[0].rect.bottom());
    }

    #[test]
    fn wider_spacing_moves_columns_apart() {
        let rows = vec![row("A"), row("B")];
        let gap = |s| {
            let settings = NetworkSettings { spacing: s, ..Default::default() };
            let p = place(&rows, &[link("A", "B")], &settings);
            p[1].rect.left() - p[0].rect.right()
        };
        use sam_domain::layouts::NetworkSpacing::*;
        assert!(gap(Compact) < gap(Normal) && gap(Normal) < gap(Wide));
    }

    /// The standard network draws the layout's WBS grouping as bands: each heading opens a band below the boxes before it,
    /// its activities sit inside it in their logic columns, a nested band starts further right and inside its parent
    ///.
    #[test]
    fn group_headings_become_bands_holding_their_activities() {
        let heading = |id: &str, depth: usize| {
            let mut r = row(id);
            r.group = true;
            r.depth = depth;
            r.name = format!("Band {id}");
            r
        };
        let rows = vec![heading("P", 0), row("A"), heading("D", 1), row("B"), row("C"), heading("S", 2), row("E")];
        let p = plan(&rows, &[link("A", "B"), link("B", "C"), link("C", "E")], &NetworkSettings::default(), &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(p.bands.iter().map(|b| (b.id.as_str(), b.depth)).collect::<Vec<_>>(), [("P", 0), ("D", 1), ("S", 2)]);
        let band = |id: &str| p.bands.iter().find(|b| b.id == id).unwrap().rect;
        let boxed = |id: &str| p.placed.iter().find(|b| b.id == id).unwrap().rect;
        assert!(band("P").contains_rect(band("D")) && band("D").contains_rect(band("S")));
        assert!(band("D").left() > band("P").left() && band("S").left() > band("D").left());
        assert!(band("D").contains_rect(boxed("B")) && band("D").contains_rect(boxed("C")) && !band("D").contains_rect(boxed("A")));
        assert!(band("S").contains_rect(boxed("E")) && boxed("E").top() > boxed("C").bottom());
        // Columns by logic across bands: E is one column right of C although it sits in another band.
        assert!(boxed("E").left() > boxed("C").right());
        assert_eq!(p.bands[0].title, "Band P");
        assert!(fit_scale(p.size, p.size * 0.5) < 1. && fit_scale(p.size, p.size * 2.) == 1. && fit_scale(p.size, p.size * 0.01) >= 0.3);
    }
}
