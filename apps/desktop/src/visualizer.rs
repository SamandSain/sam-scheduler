//! The Visualizer view (INTERFACE-022, part 1): the layout's group headings become swimlanes,
//! draw the chart. `plan` and `heights` are pure; `show` only paints and reports a clicked ID.
//! Presentation only: it reads the rows the table already shows and changes no schedule input.
use crate::lang::{told, tr, trs};
use crate::gantt::{display_date, Row};
use crate::gantt_bars::{band_span, chart_range, parse_color, ticks, x_of};
use crate::theme::*;
use chrono::NaiveDateTime;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use sam_domain::layouts::{BarKind, BarLabel, CurtainFill, GanttSettings, VisualizerLaneBy, VisualizerSettings, VisualizerSort};
use std::collections::BTreeMap;

pub const LANE_WIDTH: f32 = 230.;
pub const SUMMARY_HEIGHT: f32 = 12.;
pub const LANE_PAD: f32 = 6.;
/// Height of the timescale header, in points.
pub const HEADER_HEIGHT: f32 = 34.;
pub const ONE_LANE_TITLE: &str = "All activities";

/// One bar of the Visualizer.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub id: String,
    pub name: String,
    pub label: String,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    pub critical: bool,
    pub milestone: bool,
    pub track: usize,
}
/// One swimlane.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub title: String,
    pub bars: Vec<Bar>,
    pub tracks: usize,
    pub span: (NaiveDateTime, NaiveDateTime),
}
/// Everything the view draws, before geometry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub lanes: Vec<Lane>,
    pub first: Option<NaiveDateTime>,
    pub last: Option<NaiveDateTime>,
    /// Activities left out because they have no dates yet.
    pub unscheduled: usize,
    /// Activities left out by the critical-only and hide-milestones switches.
    pub filtered_out: usize,
}
impl Plan {
    pub fn bar_count(&self) -> usize {
        self.lanes.iter().map(|l| l.bars.len()).sum()
    }
    /// A sentence about what the view leaves out, or None when nothing is left out.
    pub fn notice(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.unscheduled > 0 {
            parts.push(if self.unscheduled == 1 { "1 activity without dates".to_owned() } else { format!("{} activities without dates", self.unscheduled) });
        }
        if self.filtered_out > 0 {
            parts.push(format!("{} hidden by this layout's settings", self.filtered_out));
        }
        (!parts.is_empty()).then(|| format!("Not shown: {}.", parts.join("; ")))
    }
}

fn when(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok()
}
fn label_of(kind: BarLabel, row: &Row) -> String {
    match kind {
        BarLabel::None => String::new(),
        BarLabel::Id => row.id.clone(),
        BarLabel::Name => row.name.clone(),
        BarLabel::Start => display_date(&row.start, row.actual_start),
        BarLabel::Finish => display_date(&row.finish, row.actual_finish),
        BarLabel::Duration => row.duration.clone(),
        BarLabel::EstimateTimeToComplete => row.estimate_text(sam_domain::layouts::ActivityColumn::EstimateTimeToComplete).unwrap_or_default(),
        BarLabel::EtcLaborUnits => row.estimate_text(sam_domain::layouts::ActivityColumn::EtcLaborUnits).unwrap_or_default(),
        BarLabel::StartDay => crate::task_sheet::month_day(&row.start),
        // Offered for the Gantt chart's bars alone.
        BarLabel::Resources => String::new(),
    }
}
fn order(sort: VisualizerSort, a: &Bar, b: &Bar) -> std::cmp::Ordering {
    match sort {
        VisualizerSort::Layout => std::cmp::Ordering::Equal,
        VisualizerSort::Start => a.start.cmp(&b.start).then(a.finish.cmp(&b.finish)),
        VisualizerSort::Finish => a.finish.cmp(&b.finish).then(a.start.cmp(&b.start)),
        VisualizerSort::Id => a.id.cmp(&b.id),
        VisualizerSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    }
}
/// Give each bar the first track whose last bar has finished; milestones take no width.
fn pack(bars: &mut [Bar]) -> usize {
    let mut ends: Vec<NaiveDateTime> = Vec::new();
    for bar in bars.iter_mut() {
        match ends.iter().position(|end| *end <= bar.start) {
            Some(t) => {
                bar.track = t;
                ends[t] = bar.finish;
            }
            None => {
                bar.track = ends.len();
                ends.push(bar.finish);
            }
        }
    }
    ends.len()
}
fn close(title: String, mut bars: Vec<Bar>, sort: VisualizerSort) -> Option<Lane> {
    if bars.is_empty() {
        return None;
    }
    bars.sort_by(|a, b| order(sort, a, b));
    let tracks = pack(&mut bars);
    let first = bars.iter().map(|b| b.start).min()?;
    let last = bars.iter().map(|b| b.finish).max()?;
    Some(Lane { title, bars, tracks, span: (first, last) })
}

/// headings above it become its title prefix and those below it are folded into it. With no
pub fn plan(rows: &[Row], settings: &VisualizerSettings) -> Plan {
    if settings.gantt_view {
        let mut diagram = settings.clone();
        diagram.gantt_view = false;
        diagram.lane_by = VisualizerLaneBy::Groups;
        diagram.lane_level = Some(0);
        let mut result = plan(rows, &diagram);
        result.lanes = std::mem::take(&mut result.lanes).into_iter().flat_map(|lane| lane.bars).map(|mut bar| {
            bar.track = 0;
            let title = format!("{}  {}", bar.id, bar.name);
            Lane { title, span: (bar.start, bar.finish), tracks: 1, bars: vec![bar] }
        }).collect();
        return result;
    }
    if settings.lane_by != VisualizerLaneBy::Groups {
        return plan_by_field(rows, settings);
    }
    let headings = || rows.iter().filter(|r| r.group).map(|r| r.depth);
    let (min_depth, max_depth) = (headings().min(), headings().max());
    let lane_depth = match (settings.lane_level, min_depth, max_depth) {
        (Some(0), _, _) | (_, None, _) | (_, _, None) => None,
        (None, _, Some(max)) => Some(max),
        (Some(n), Some(min), Some(max)) => Some((min + usize::from(n) - 1).min(max)),
    };
    let kind = settings.label();
    let mut out = Plan::default();
    let mut lanes: Vec<Lane> = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut title = ONE_LANE_TITLE.to_owned();
    let mut bars: Vec<Bar> = Vec::new();
    let mut open = lane_depth.is_none();
    for row in rows {
        if row.group {
            let Some(depth) = lane_depth else { continue };
            while stack.last().is_some_and(|(d, _)| *d >= row.depth) {
                stack.pop();
            }
            stack.push((row.depth, if row.name.is_empty() { row.id.clone() } else { row.name.clone() }));
            if row.depth <= depth {
                lanes.extend(close(std::mem::take(&mut title), std::mem::take(&mut bars), settings.sort));
                title = stack.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(" / ");
                open = true;
            }
            continue;
        }
        if !open {
            continue;
        }
        let (start, finish) = (when(&row.start), when(&row.finish));
        let Some(start) = start.or(finish) else {
            out.unscheduled += 1;
            continue;
        };
        let finish = if row.milestone { start } else { finish.unwrap_or(start).max(start) };
        if (settings.critical_only && !row.critical) || (settings.hide_milestones && row.milestone) {
            out.filtered_out += 1;
            continue;
        }
        bars.push(Bar {
            id: row.id.clone(),
            name: row.name.clone(),
            label: label_of(kind, row),
            start,
            finish,
            critical: row.critical,
            milestone: row.milestone,
            track: 0,
        });
    }
    lanes.extend(close(title, bars, settings.sort));
    out.first = lanes.iter().map(|l| l.span.0).min();
    out.last = lanes.iter().map(|l| l.span.1).max();
    out.lanes = lanes;
    out
}

/// Lanes by a field the layout does not group by (INTERFACE-022 part 2): group headings are
fn plan_by_field(rows: &[Row], settings: &VisualizerSettings) -> Plan {
    let kind = settings.label();
    let titles: [&str; 2] = match settings.lane_by {
        VisualizerLaneBy::Criticality => ["Critical", "Not critical"],
        _ => ["Tasks", "Milestones"],
    };
    let mut out = Plan::default();
    let mut buckets: [Vec<Bar>; 2] = [Vec::new(), Vec::new()];
    for row in rows.iter().filter(|r| !r.group) {
        let (start, finish) = (when(&row.start), when(&row.finish));
        let Some(start) = start.or(finish) else {
            out.unscheduled += 1;
            continue;
        };
        let finish = if row.milestone { start } else { finish.unwrap_or(start).max(start) };
        if (settings.critical_only && !row.critical) || (settings.hide_milestones && row.milestone) {
            out.filtered_out += 1;
            continue;
        }
        let slot = match settings.lane_by {
            VisualizerLaneBy::Criticality => usize::from(!row.critical),
            _ => usize::from(row.milestone),
        };
        buckets[slot].push(Bar {
            id: row.id.clone(),
            name: row.name.clone(),
            label: label_of(kind, row),
            start,
            finish,
            critical: row.critical,
            milestone: row.milestone,
            track: 0,
        });
    }
    let [a, b] = buckets;
    out.lanes = [(titles[0], a), (titles[1], b)].into_iter().filter_map(|(t, bars)| close(t.to_owned(), bars, settings.sort)).collect();
    out.first = out.lanes.iter().map(|l| l.span.0).min();
    out.last = out.lanes.iter().map(|l| l.span.1).max();
    out
}

pub fn heights(plan: &Plan, settings: &VisualizerSettings) -> Vec<f32> {
    let track = settings.row_size.track_height();
    let summary = if settings.show_lane_summary() { SUMMARY_HEIGHT } else { 0. };
    plan.lanes.iter().map(|l| LANE_PAD * 2. + summary + track * l.tracks as f32).collect()
}

fn fit(text: &str, width: f32) -> String {
    let limit = ((width / 6.5) as usize).max(4);
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        text.chars().take(limit - 1).chain(std::iter::once('…')).collect()
    }
}

/// A chart-clipped band, in the same coordinate system as the plotted dates.
pub struct CurtainSpan {
    pub left: f32,
    pub right: f32,
    pub color: egui::Color32,
    pub fill: CurtainFill,
}

impl CurtainSpan {
    pub fn stripes(&self, left: f32, right: f32) -> impl Iterator<Item = f32> {
        let first = ((left.max(self.left) - self.left) / 6.).ceil();
        let last = ((right.min(self.right) - self.left) / 6.).floor();
        let count = if self.fill == CurtainFill::Stripes { (last - first + 1.).max(0.) as usize } else { 0 };
        (0..count).map(move |i| self.left + 6. * (first + i as f32))
    }
}

pub fn curtain_spans(
    settings: &VisualizerSettings,
    data_date: &str,
    chart: (f32, f32),
    x: impl Fn(NaiveDateTime) -> f32,
) -> Vec<CurtainSpan> {
    settings.curtains.iter().filter(|curtain| curtain.visible).filter_map(|curtain| {
        let (left, right) = band_span(&curtain.dates, data_date, &|date| when(date).map(&x))?;
        let (left, right) = (left.max(chart.0), right.min(chart.1));
        (left < right).then(|| CurtainSpan { left, right, color: parse_color(&curtain.color), fill: curtain.fill })
    }).collect()
}

pub fn curtain_tint(color: egui::Color32, white: u16) -> egui::Color32 {
    let tint = |v: u8| ((u16::from(v) * (100 - white) + 255 * white) / 100) as u8;
    egui::Color32::from_rgb(tint(color.r()), tint(color.g()), tint(color.b()))
}

/// Draw the Visualizer. `links` are (predecessor, successor) activity IDs. Returns the ID of a
/// bar clicked this frame.
pub fn show(
    ui: &mut egui::Ui,
    plan: &Plan,
    settings: &VisualizerSettings,
    gantt: &GanttSettings,
    links: &[(String, String)],
    data_date: &str,
    selected: &str,
    zoom: f32,
    show_links: bool,
) -> Option<String> {
    if let Some(notice) = plan.notice() {
        ui.label(told(notice));
    }
    let Some(first_moment) = plan.first else {
        ui.label(tr("Nothing to draw yet: the activities have no dates. Schedule the project (F9) and they appear here."));
        return None;
    };
    let (first, days) = chart_range(Some(first_moment), plan.last, &gantt.timescale, zoom * gantt.zoom_factor(), data_date);
    let first = first.unwrap_or(first_moment);
    let lane_heights = heights(plan, settings);
    let total: f32 = lane_heights.iter().sum::<f32>() + HEADER_HEIGHT + 12.;
    let width = ui.available_width().max(LANE_WIDTH + 330.);
    let track = settings.row_size.track_height();
    let summary_h = if settings.show_lane_summary() { SUMMARY_HEIGHT } else { 0. };
    let color = |kind: BarKind| parse_color(&gantt.resolved(kind).color);
    let mut clicked = None;
    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        let (response, painter) = ui.allocate_painter(Vec2::new(width, total.max(ui.available_height())), Sense::hover());
        let origin = response.rect.min;
        let x = |at: NaiveDateTime| origin.x + x_of(first, days, LANE_WIDTH, width, at);
        let curtains = curtain_spans(settings, data_date, (origin.x + LANE_WIDTH + 12., origin.x + width - 12.), x);
        // Labels are measured in their own font and clipped to their own period, so they never collide.
        let measure = |s: &str, _major: bool| painter.layout_no_wrap(s.to_owned(), crate::theme::font(crate::theme::CHART), INK).size().x;
        let tick_list = ticks(first, days, width - LANE_WIDTH - 24., &gantt.timescale, &measure);
        let body_bottom = origin.y + total;
        let at = |t: &crate::gantt_bars::Tick| origin.x + LANE_WIDTH + 12. + t.at_minutes as f32 / (1440. * days) * (width - LANE_WIDTH - 24.);
        for t in &tick_list {
            painter.line_segment([Pos2::new(at(t), origin.y + 14.), Pos2::new(at(t), body_bottom)], Stroke::new(1., BORDER));
        }
        for (major, y, color) in [(true, 6., SECONDARY), (false, 22., INK)] {
            let labels: Vec<(f32, &str)> = tick_list.iter().map(|t| (at(t), if major { t.major.as_str() } else { t.minor.as_str() })).filter(|l| !l.1.is_empty()).collect();
            for (i, (x0, text)) in labels.iter().enumerate() {
                let right = labels.get(i + 1).map_or(origin.x + width, |n| n.0);
                let clip = Rect::from_min_max(Pos2::new(*x0, origin.y), Pos2::new(right, origin.y + HEADER_HEIGHT)).intersect(painter.clip_rect());
                painter.with_clip_rect(clip).text(Pos2::new(x0 + 2., origin.y + y), Align2::LEFT_CENTER, *text, crate::theme::font(crate::theme::CHART), color);
            }
        }
        let mut places: BTreeMap<&str, (f32, f32, f32, bool)> = BTreeMap::new();
        let mut top = origin.y + HEADER_HEIGHT;
        for (i, (lane, height)) in plan.lanes.iter().zip(&lane_heights).enumerate() {
            let band = Rect::from_min_size(Pos2::new(origin.x, top), Vec2::new(width, *height));
            if i % 2 == 0 {
                painter.rect_filled(band, 0., PANEL.gamma_multiply(0.6));
            }
            for curtain in &curtains {
                let rect = Rect::from_min_max(Pos2::new(curtain.left, band.top()), Pos2::new(curtain.right, band.bottom()));
                let painter = painter.with_clip_rect(rect);
                painter.rect_filled(rect, 0., curtain_tint(curtain.color, 72));
                for x in curtain.stripes(painter.clip_rect().left(), painter.clip_rect().right()) {
                    painter.vline(x, rect.y_range(), Stroke::new(0.6, curtain_tint(curtain.color, 35)));
                }
            }
            painter.line_segment([band.left_bottom(), band.right_bottom()], Stroke::new(1., BORDER));
            painter.text(
                Pos2::new(origin.x + 8., top + LANE_PAD + 6.),
                Align2::LEFT_CENTER,
                fit(&lane.title, LANE_WIDTH - 16.),
                crate::theme::font(crate::theme::SMALL),
                INK,
);
            if !settings.gantt_view {
                painter.text(
                    Pos2::new(origin.x + 8., top + LANE_PAD + 22.),
                    Align2::LEFT_CENTER,
                    crate::visualizer_print::activity_count(lane.bars.len()),
                    crate::theme::font(crate::theme::CHART),
                    SECONDARY,
);
            }
            if settings.show_lane_summary() {
                let strip = Rect::from_min_max(
                    Pos2::new(x(lane.span.0), top + LANE_PAD + 2.),
                    Pos2::new(x(lane.span.1).max(x(lane.span.0) + 2.), top + LANE_PAD + SUMMARY_HEIGHT - 2.),
);
                painter.rect_filled(strip, 1., color(BarKind::WbsSummary));
            }
            for bar in &lane.bars {
                let mid = top + LANE_PAD + summary_h + track * bar.track as f32 + track / 2.;
                let (x0, x1) = (x(bar.start), x(bar.finish));
                let kind = if bar.milestone { BarKind::Milestone } else if bar.critical && gantt.resolved(BarKind::Critical).show { BarKind::Critical } else { BarKind::Planned };
                let fill = color(kind);
                let half = (track * 0.3).max(4.);
                let rect = if bar.milestone {
                    Rect::from_center_size(Pos2::new(x0, mid), Vec2::splat(half * 2.))
                } else {
                    Rect::from_min_max(Pos2::new(x0, mid - half), Pos2::new(x1.max(x0 + 3.), mid + half))
                };
                let hit = ui.interact(rect.expand(2.), ui.id().with(("viz_bar", bar.id.as_str())), Sense::click());
                if hit.clicked() {
                    clicked = Some(bar.id.clone());
                }
                if bar.milestone {
                    let c = rect.center();
                    let r = half;
                    painter.add(egui::Shape::convex_polygon(
                        vec![Pos2::new(c.x, c.y - r), Pos2::new(c.x + r, c.y), Pos2::new(c.x, c.y + r), Pos2::new(c.x - r, c.y)],
                        fill,
                        Stroke::NONE,
));
                } else {
                    painter.rect_filled(rect, 2., fill);
                }
                if bar.id == selected {
                    painter.rect_stroke(rect.expand(2.), 2., Stroke::new(2., BLUE), egui::StrokeKind::Outside);
                }
                if !bar.label.is_empty() {
                    painter.text(
                        Pos2::new(rect.right() + 4., mid),
                        Align2::LEFT_CENTER,
                        fit(&bar.label, 260.),
                        crate::theme::font(crate::theme::CHART),
                        INK,
);
                }
                places.insert(bar.id.as_str(), (x0, x1, mid, bar.critical));
            }
            top += height;
        }
        if show_links && !settings.hide_links {
            for (pred, succ) in links {
                let (Some(&(_, from_x, from_y, a)), Some(&(to_x, _, to_y, b))) = (places.get(pred.as_str()), places.get(succ.as_str())) else { continue };
                let tint = if a && b { CRITICAL } else { SECONDARY };
                let stroke = Stroke::new(1., tint);
                let (from, to) = (Pos2::new(from_x, from_y), Pos2::new(to_x, to_y));
                let mid_x = from.x + 4.;
                painter.line_segment([from, Pos2::new(mid_x, from.y)], stroke);
                painter.line_segment([Pos2::new(mid_x, from.y), Pos2::new(mid_x, to.y)], stroke);
                painter.line_segment([Pos2::new(mid_x, to.y), to], stroke);
                painter.circle_filled(to, 2., tint);
            }
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gantt::FloatValue;
    use sam_domain::layouts::VisualizerRowSize;

    fn row(id: &str, start: &str, finish: &str) -> Row {
        Row {
            estimates: Default::default(),
            id: id.into(),
            name: format!("Name {id}"),
            duration: "8h".into(),
            start: start.into(),
            finish: finish.into(),
            group: false,
            depth: 9,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: FloatValue::Hours("0".into()),
        }
    }
    fn heading(name: &str, depth: usize) -> Row {
        let mut r = row(name, "", "");
        r.group = true;
        r.depth = depth;
        r.name = name.into();
        r
    }
    fn day(d: u32) -> String {
        format!("2026-01-{d:02} 08:00")
    }
    fn end(d: u32) -> String {
        format!("2026-01-{d:02} 16:00")
    }

    #[test]
    fn headings_at_the_lane_level_become_lanes_with_the_path_above_them_as_prefix() {
        let rows = vec![
            heading("Site", 0),
            heading("Civil", 1),
            row("A", &day(5), &end(6)),
            heading("Electrical", 1),
            row("B", &day(7), &end(8)),
        ];
        let by_default = plan(&rows, &VisualizerSettings::default());
        let titles: Vec<_> = by_default.lanes.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(titles, vec!["Site / Civil", "Site / Electrical"]);
        let outer = plan(&rows, &VisualizerSettings { lane_level: Some(1), ..Default::default() });
        assert_eq!(outer.lanes.len(), 1);
        assert_eq!(outer.lanes[0].title, "Site");
        assert_eq!(outer.lanes[0].bars.len(), 2);
        let one = plan(&rows, &VisualizerSettings { lane_level: Some(0), ..Default::default() });
        assert_eq!((one.lanes.len(), one.lanes[0].title.as_str()), (1, ONE_LANE_TITLE));
    }

    #[test]
    fn no_headings_means_one_lane_and_a_lane_with_no_bars_is_dropped() {
        let plain = plan(&[row("A", &day(5), &end(5))], &VisualizerSettings::default());
        assert_eq!(plain.lanes.len(), 1);
        let rows = vec![heading("Empty", 0), heading("Full", 0), row("A", &day(5), &end(5))];
        let p = plan(&rows, &VisualizerSettings::default());
        assert_eq!(p.lanes.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(), vec!["Full"]);
        assert!(plan(&[], &VisualizerSettings::default()).lanes.is_empty());
    }

    #[test]
    fn bars_that_do_not_overlap_share_a_track() {
        let rows = vec![row("A", &day(5), &end(6)), row("B", &day(7), &end(8)), row("C", &day(6), &end(9))];
        let p = plan(&rows, &VisualizerSettings::default());
        let lane = &p.lanes[0];
        let track = |id: &str| lane.bars.iter().find(|b| b.id == id).unwrap().track;
        assert_eq!((track("A"), track("B"), track("C")), (0, 0, 1));
        assert_eq!(lane.tracks, 2);
    }

    #[test]
    fn sort_orders_bars_in_a_lane_and_layout_order_keeps_the_table_order() {
        let rows = vec![row("B", &day(9), &end(9)), row("A", &day(5), &end(6))];
        let ids = |s| plan(&rows, &VisualizerSettings { sort: s, ..Default::default() }).lanes[0].bars.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(VisualizerSort::Layout), vec!["B", "A"]);
        assert_eq!(ids(VisualizerSort::Start), vec!["A", "B"]);
        assert_eq!(ids(VisualizerSort::Id), vec!["A", "B"]);
        assert_eq!(ids(VisualizerSort::Name), vec!["A", "B"]);
        assert_eq!(ids(VisualizerSort::Finish), vec!["A", "B"]);
    }

    #[test]
    fn critical_only_and_hide_milestones_are_counted_and_undated_rows_are_noticed() {
        let mut crit = row("C", &day(5), &end(6));
        crit.critical = true;
        let mut mile = row("M", &day(5), &day(5));
        mile.milestone = true;
        let rows = vec![crit, row("N", &day(5), &end(6)), mile, row("U", "", "")];
        let only = plan(&rows, &VisualizerSettings { critical_only: true, ..Default::default() });
        assert_eq!(only.bar_count(), 1);
        assert_eq!((only.filtered_out, only.unscheduled), (2, 1));
        assert!(only.notice().unwrap().contains("1 activity without dates"));
        let no_miles = plan(&rows, &VisualizerSettings { hide_milestones: true, ..Default::default() });
        assert_eq!(no_miles.bar_count(), 2);
        assert!(plan(&[row("A", &day(5), &end(5))], &VisualizerSettings::default()).notice().is_none());
    }

    #[test]
    fn a_milestone_takes_no_width_and_a_finish_before_the_start_is_lifted_to_it() {
        let mut m = row("M", &day(5), &end(9));
        m.milestone = true;
        let odd = row("X", &day(8), &day(6));
        let p = plan(&[m, odd], &VisualizerSettings::default());
        let (m, x) = (&p.lanes[0].bars[0], &p.lanes[0].bars[1]);
        assert_eq!(m.start, m.finish);
        assert_eq!(x.start, x.finish);
    }

    #[test]
    fn labels_follow_the_setting_and_lane_height_follows_tracks_and_row_size() {
        let rows = vec![row("A", &day(5), &end(6)), row("B", &day(5), &end(6))];
        let id = plan(&rows, &VisualizerSettings { labels: Some(BarLabel::Id), ..Default::default() });
        assert_eq!(id.lanes[0].bars[0].label, "A");
        assert_eq!(plan(&rows, &VisualizerSettings::default()).lanes[0].bars[0].label, "Name A");
        assert_eq!(plan(&rows, &VisualizerSettings { labels: Some(BarLabel::None), ..Default::default() }).lanes[0].bars[0].label, "");
        let normal = heights(&id, &VisualizerSettings::default())[0];
        let tall = heights(&id, &VisualizerSettings { row_size: VisualizerRowSize::Tall, ..Default::default() })[0];
        let bare = heights(&id, &VisualizerSettings { hide_lane_summary: true, ..Default::default() })[0];
        assert_eq!(normal, LANE_PAD * 2. + SUMMARY_HEIGHT + 24. * 2.);
        assert!(tall > normal);
        assert_eq!(normal - bare, SUMMARY_HEIGHT);
    }

    #[test]
    fn lanes_by_a_field_ignore_the_headings_and_drop_empty_lanes() {
        let mut crit = row("C", &day(5), &end(6));
        crit.critical = true;
        let mut mile = row("M", &day(7), &day(7));
        mile.milestone = true;
        let rows = vec![heading("Site", 0), crit.clone(), row("N", &day(5), &end(6)), mile, row("U", "", "")];
        let by = |lane_by| plan(&rows, &VisualizerSettings { lane_by, ..Default::default() });
        let c = by(VisualizerLaneBy::Criticality);
        assert_eq!(c.lanes.iter().map(|l| (l.title.as_str(), l.bars.len())).collect::<Vec<_>>(), vec![("Critical", 1), ("Not critical", 2)]);
        assert_eq!(c.unscheduled, 1);
        let k = by(VisualizerLaneBy::Kind);
        assert_eq!(k.lanes.iter().map(|l| (l.title.as_str(), l.bars.len())).collect::<Vec<_>>(), vec![("Tasks", 2), ("Milestones", 1)]);
        let only_crit = plan(&[crit], &VisualizerSettings { lane_by: VisualizerLaneBy::Kind, ..Default::default() });
        assert_eq!(only_crit.lanes.len(), 1);
        let hidden = plan(&rows, &VisualizerSettings { lane_by: VisualizerLaneBy::Kind, hide_milestones: true, ..Default::default() });
        assert_eq!((hidden.lanes.len(), hidden.filtered_out), (1, 1));
    }
}


#[cfg(test)]
mod curtain_tests {
    use super::*;
    use sam_domain::layouts::{DateBand, VisualizerCurtain};

    #[test]
    fn both_modes_reuse_clipped_inclusive_bands_at_each_scale() {
        let first = when("2026-11-23 00:00").unwrap();
        let mut settings = VisualizerSettings {
            curtains: vec![
                VisualizerCurtain {
                    dates: DateBand { from: "2026-11-22".into(), to: Some("2026-11-23".into()) },
                    fill: CurtainFill::Stripes,
..Default::default()
                },
                VisualizerCurtain {
                    dates: DateBand { from: "2026-11-23".into(), to: None }, visible: false,
..Default::default()
                },
                VisualizerCurtain {
                    dates: DateBand { from: "2026-11-24".into(), to: None },
..Default::default()
                },
            ],
..Default::default()
        };
        for gantt in [false, true] {
            settings.gantt_view = gantt;
            for width in [72., 144.] {
                let bands = curtain_spans(&settings, "2026-11-24 12:00", (0., width),
                    |date| (date - first).num_hours() as f32 * width / 48.);
                assert_eq!(bands.len(), 2);
                assert_eq!((bands[0].left, bands[0].right), (0., width / 2.));
                assert_eq!((bands[1].left, bands[1].right), (width / 2., width * 0.75));
                assert!(bands[0].stripes(12., 24.).all(|x| (12. ..=24.).contains(&x)));
            }
        }
    }
}
