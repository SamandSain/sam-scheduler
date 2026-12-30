//! Gantt chart bars, relationship lines and timescale, as pure data. The layout's saved settings
//! (sam_domain::layouts::GanttSettings) become shapes and ticks here; gantt.rs only paints them.
//! Nothing in this file reads or writes project data except `baseline_dates`, which reads.
use crate::{gantt::{display_date, Row, Rows}, shown_calendar};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use eframe::egui::Color32;
use sam_domain::layouts::{BarKind, BarLabel, BarRow, BarShape, DateBand, GanttSettings, LabelSide, LowerTier, Timescale, TimescaleInterval, TimescaleTiers};
use std::collections::BTreeMap;

/// Vertical extent of a bar row position, as offsets from the row's centre line. The middle bar is the standard: its bars are
/// 8 pixels tall in an 18-pixel row, so in SAM's
/// 28-point row they are 8 x 28 / 18, about 12 points, and print 6 points tall in the standard 13.5-point printed row
///.
pub fn lane(row: BarRow) -> (f32, f32) {
    match row {
        BarRow::Top => (-13., -6.),
        BarRow::Middle => (-6., 6.),
        BarRow::Bottom => (6., 13.),
    }
}
pub fn parse_color(hex: &str) -> Color32 {
    let v = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    Color32::from_rgb(v(1), v(3), v(5))
}
fn when(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok()
}
/// Horizontal position of a date, relative to the chart's left edge (the row's left edge).
/// `table` is the table's width, `width` the whole row's, `days` the chart's span in days.
pub fn x_of(first: NaiveDateTime, days: f32, table: f32, width: f32, at: NaiveDateTime) -> f32 {
    table + 12. + (at - first).num_minutes() as f32 / (1440. * days) * (width - table - 24.)
}

/// The chart's first moment and span in days. With no saved start or finish this is the
/// earlier builds' range; a saved start and finish are taken as given (the finish day is whole).
/// The standard relative starts and finishes (PS, PF, DD, CD, CW, CM) are resolved against the plan's earliest start and
/// latest finish, `data_date` (stored form) and today, with the week starting on Admin Preferences' first day.
pub fn chart_range(
    first: Option<NaiveDateTime>,
    last: Option<NaiveDateTime>,
    scale: &Timescale,
    zoom: f32,
    data_date: &str,
) -> (Option<NaiveDateTime>, f32) {
    let anchors = sam_domain::layouts::TimescaleAnchors {
        project_start: first.map(|f| f.date()),
        project_finish: last.map(|l| l.date()),
        data_date: crate::date_picker::read_stored(data_date).map(|(d, _)| d),
        today: crate::date_picker::local_today(),
        week_start: crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week()),
    };
    let start = scale.start_with(&anchors).and_then(|d| d.and_hms_opt(0, 0, 0));
    let finish = scale
.finish_with(&anchors)
.and_then(|d| d.succ_opt())
.and_then(|d| d.and_hms_opt(0, 0, 0));
    let first = start.or(first);
    let last = finish.or(last).or(first);
    let base = match (start, finish, first.zip(last)) {
        (Some(_), Some(_), Some((a, b))) => ((b - a).num_minutes() as f32 / 1440.).max(1.),
        // A shutdown of nine days in weeks is a column of slivers: planned in hours, it fills the chart, with room for the last name.
        (_, _, Some((a, b))) if crate::rate_display::planned_in_hours() => ((b - a).num_minutes() as f32 / 1440. + 1.) * 1.2,
        (_, _, Some((a, b))) => (b - a).num_days().max(20) as f32 + 5.,
        _ => 28.,
    };
    (first, base * zoom)
}

/// Activities screen: 28, 04, 11,... about 28 pixels apart), about 4.9 SAM points a day at SAM's text size, and does
/// month over the whole chart, with day ticks).
pub const COMPAT_WEEK_POINTS_PER_DAY: f32 = 4.9;
/// An automatic scale is weekly, except in a project planned in hours.
fn weekly(scale: &Timescale) -> bool {
    match scale.interval {
        TimescaleInterval::Auto => !crate::rate_display::planned_in_hours(),
        chosen => chosen == TimescaleInterval::Week,
    }
}
/// The screen chart's span in days: the fitted span, or at least as many days as the standard weekly density fills `chart_px`
/// with (times the zoom). A layout's own start or finish, or another interval, keeps the fitted span.
pub fn compat_span(days: f32, scale: &Timescale, chart_px: f32, zoom: f32) -> f32 {
    let weekly = weekly(scale);
    if !weekly || scale.start.is_some() || scale.finish.is_some() || chart_px <= 0. {
        return days;
    }
    days.max(chart_px * zoom / COMPAT_WEEK_POINTS_PER_DAY)
}
/// The screen chart's first moment and span with the standard weekly density: the chart starts at the beginning of the week
/// holding the first date (the 25.12 release's time scale opens on Sunday 28 March for a project starting Monday 29 March,
pub fn compat_range(first: Option<NaiveDateTime>, days: f32, scale: &Timescale, chart_px: f32, zoom: f32) -> (Option<NaiveDateTime>, f32) {
    let weekly = weekly(scale);
    let (first, days) = match first {
        Some(f) if weekly && scale.start.is_none() && scale.finish.is_none() && chart_px > 0. => {
            let back = i64::from(days_into_week(f.date()));
            let start = (f.date() - Duration::days(back)).and_hms_opt(0, 0, 0).unwrap_or(f);
            (Some(start), days + (f - start).num_minutes() as f32 / 1440.)
        }
        other => (other, days),
    };
    (first, compat_span(days, scale, chart_px, zoom))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: BarKind,
    /// Left and right edge from the row's left edge, in points; a diamond has x0 == x1.
    pub x0: f32,
    pub x1: f32,
    /// Top and bottom as offsets from the row's centre line.
    pub y0: f32,
    pub y1: f32,
    pub color: Color32,
    /// True for any marker shape (diamond, triangle, circle): x0 == x1 and the shape is `shape`.
    pub diamond: bool,
    pub shape: BarShape,
    pub rounded: bool,
    pub label: Option<(String, LabelSide)>,
    /// The standard further Bar Labels (the Bars window's Bar Labels grid), each at its own position.
    pub extra_labels: Vec<(String, LabelSide)>,
    /// Hover text: the activity, the bar's kind and its dates.
    pub tip: String,
    /// pattern) between the start and finish endpoints (endpoint shape, colour and pattern). Otherwise the bar is
    /// drawn as before (a rectangle, or the marker of `shape`).
    pub styled: bool,
    pub middle_shape: u8,
    pub pattern: u8,
    pub start: Option<(u8, Color32, u8)>,
    pub end: Option<(u8, Color32, u8)>,
    /// The activity's note for the bar's notebook topic (Bar Labels), drawn in a box of Bar Chart Options' Default
    /// Size for Notebook Items.
    pub note: Option<String>,
    /// The standard bar necking (Bar Settings > Bar Necking Settings, and Bar Chart Options > Collapsed Bars): x ranges from the
    /// row's left edge, inside the bar, where it is drawn thin (nonwork time). Empty: a plain bar.
    pub neck: Vec<(f32, f32)>,
}
fn label_text(kind: BarLabel, row: &Row, rows: &Rows) -> Option<String> {
    let text = match kind {
        BarLabel::None => return None,
        BarLabel::Id => row.id.clone(),
        BarLabel::Name => row.name.clone(),
        BarLabel::Start => display_date(&row.start, row.actual_start),
        BarLabel::Finish => display_date(&row.finish, row.actual_finish),
        BarLabel::Duration => row.duration.clone(),
        BarLabel::EstimateTimeToComplete => return row.estimate_text(sam_domain::layouts::ActivityColumn::EstimateTimeToComplete),
        BarLabel::EtcLaborUnits => return row.estimate_text(sam_domain::layouts::ActivityColumn::EtcLaborUnits),
        BarLabel::Resources => crate::task_sheet::names_text(rows.resources.get(&row.id)?),
        BarLabel::StartDay => crate::task_sheet::month_day(&row.start),
    };
    Some(text).filter(|t| !t.is_empty())
}
/// Every shape one row draws, in painting order. `x` maps a stored date text to a position.
pub fn plan_row(row: &Row, rows: &Rows, gantt: &GanttSettings, x: &dyn Fn(&str) -> Option<f32>) -> Vec<Shape> {
    let mut out = Vec::new();
    let mut push = |kind: BarKind, from: &str, to: &str, rounded: bool| {
        let set = gantt.resolved(kind);
        // A bar the layout's Bars list no longer has (the standard Delete) is not drawn.
        if !set.show || !gantt.listed(kind) || (!row.group && !set.filter.passes(row.critical, row.actual_start, row.actual_finish)) {
            return;
        }
        let (Some(a), Some(b)) = (x(from), x(to)) else { return };
        let styled = gantt.styled(kind);
        let (y0, y1) = match lane(set.row) {
            // Level of effort is a thin bar, told from work at a glance, as the reference's legend shows it.
            (y0, y1) if kind == BarKind::LevelOfEffort && !styled => crate::bar_style::middle_extent(5, y0, y1).unwrap_or((y0, y1)),
            lane => lane,
        };
        let marker = !styled && set.shape != BarShape::Bar;
        let (x0, x1) = if marker { (a, a) } else { (a, b.max(a + 3.)) };
        let color = parse_color(&set.color);
        let end_of = |e: &Option<sam_domain::layouts::BarEnd>| {
            e.as_ref().filter(|e| e.shape != 0).map(|e| (e.shape, e.color.as_deref().map_or(color, parse_color), e.pattern))
        };
        let note = set.notebook.as_ref().and_then(|topic| rows.notes.get(&(row.id.clone(), topic.clone()))).cloned();
        out.push(Shape {
            kind,
            x0,
            x1,
            y0,
            y1,
            color,
            diamond: marker,
            shape: set.shape,
            rounded: rounded && !marker,
            label: label_text(set.label, row, rows).map(|t| (t, set.label_side)),
            extra_labels: set.extra_labels.iter().filter_map(|e| label_text(e.field, row, rows).map(|t| (t, e.position))).collect(),
            tip: tip_text(kind, row, from, to, marker),
            styled,
            middle_shape: set.middle_shape,
            pattern: set.pattern,
            start: end_of(&set.start),
            end: end_of(&set.end),
            note,
            neck: {
                let spans = if marker { Vec::new() } else { neck_spans(row, rows, gantt, &set, from, to) };
                spans.iter().filter_map(|[a, b]| {
                    let (xa, xb) = (x(a)?.max(x0), x(b)?.min(x1));
                    (xb > xa).then_some((xa, xb))
                }).collect()
            },
        });
    };
    if !row.group && !row.milestone {
        // Drawn first so the activity's own bars sit on top of them.
        for (kind, spans) in [(BarKind::Baseline, Some(&rows.baselines)), (BarKind::SecondaryBaseline, rows.spans.get(&BarKind::SecondaryBaseline)), (BarKind::TertiaryBaseline, rows.spans.get(&BarKind::TertiaryBaseline)), (BarKind::Early, rows.spans.get(&BarKind::Early)), (BarKind::Late, rows.spans.get(&BarKind::Late)), (BarKind::TotalFloat, rows.spans.get(&BarKind::TotalFloat))] {
            if let Some((from, to)) = spans.and_then(|m| m.get(&row.id)) {
                push(kind, from, to, true);
            }
        }
    }
    // Bars the layout added (the standard Bars > Add): each spans the dates of the timescale it names.
    for kind in BarKind::EXTRA.into_iter().filter(|k| gantt.order.contains(k)) {
        let source = gantt.bars.get(&kind).and_then(|s| s.timescale).unwrap_or(BarKind::Planned);
        if let Some((from, to)) = extra_span(source, row, rows) {
            push(kind, &from, &to, !row.group && !row.milestone);
        }
    }
    if row.group {
        // A group heading's bar needs the span of the activities under it.
        let (from, to) = rows.summaries.get(&row.id).cloned().unwrap_or_else(|| (row.start.clone(), row.finish.clone()));
        if !from.is_empty() && !to.is_empty() {
            // Microsoft Project draws a summary of no length as a milestone, with its date.
            if gantt.task_bars && from == to {
                let mark = Row { milestone: true, group: false, start: from, finish: to, ..row.clone() };
                return plan_row(&mark, rows, gantt, x);
            }
            // The standard Bar Settings > Show bar for grouping bands: every bar marked for the bands
            // spans the band's activities; by default only the summary bar is (the standard Classic layouts: Summary summary|Y).
            for kind in gantt.bar_list().into_iter().filter(|k| gantt.resolved(*k).group_band) {
                push(kind, &from, &to, false);
            }
        }
        // The standard Bar Settings > Show bar when collapsed: a collapsed band also draws the bars
        // marked for it of the activities it hides, without their labels (the standard Classic layouts: Critical Remaining Work).
        if let Some(hidden) = rows.collapsed.get(&row.id) {
            for child in hidden.iter().filter(|r| !r.group) {
                for mut shape in plan_row(child, rows, gantt, x) {
                    if gantt.resolved(shape.kind).when_collapsed {
                        shape.label = None;
                        shape.extra_labels.clear();
                        shape.note = None;
                        out.push(shape);
                    }
                }
            }
        }
    } else if row.milestone {
        push(BarKind::Milestone, &row.start, &row.start, false);
    } else if gantt.task_bars {
        // Microsoft Project's: one bar from start to finish, and what is done drawn into it below.
        push(if rows.loe.contains(&row.id) { BarKind::LevelOfEffort } else { BarKind::Planned }, &row.start, &row.finish, false);
    } else {
        let data_date = rows.data_date.as_str();
        if row.actual_start {
            let end = if row.actual_finish { row.finish.as_str() } else { data_date };
            if when(&row.start).zip(when(end)).is_some_and(|(a, b)| b >= a) {
                push(BarKind::Actual, &row.start, end, true);
            }
        }
        if !row.actual_finish {
            let from = if row.actual_start { &row.remaining_start } else { &row.start };
            // A critical bar that is hidden leaves the activity drawn as
            // ordinary remaining work.
            let kind = if rows.loe.contains(&row.id) {
                BarKind::LevelOfEffort
            } else if row.critical && gantt.drawn(BarKind::Critical) {
                BarKind::Critical
            } else {
                BarKind::Planned
            };
            push(kind, from, &row.finish, true);
        }
    }
    if gantt.task_bars {
        task_parts(&mut out, row, rows, gantt, x);
    }
    // A layout with its own Bars list paints in that order, a later bar over an earlier one; without one
    // the order above is SAM's own (DEFAULT_BAR_ORDER).
    if !gantt.order.is_empty() {
        out.sort_by_key(|s| gantt.paint_rank(s.kind));
    }
    // One label text per row, after the bar that ends last: an in-progress activity's actual and remaining bars both
    // carry its name, and the standard behaviour shows it once, after the remaining bar.
    let mut by_end: Vec<usize> = (0..out.len()).collect();
    by_end.sort_by(|a, b| out[*b].x1.total_cmp(&out[*a].x1));
    let mut kept: Vec<String> = Vec::new();
    for i in by_end {
        if let Some((text, _)) = out[i].label.clone() {
            if kept.contains(&text) {
                out[i].label = None;
            } else {
                kept.push(text);
            }
        }
    }
    out
}
/// A necked bar's pieces, left to right: (from x, to x, thin). The bar spans x0 to x1; `neck` are the thin stretches
/// (sorted, inside the bar). With no neck the one piece is the whole bar.
pub fn neck_segments(x0: f32, x1: f32, neck: &[(f32, f32)]) -> Vec<(f32, f32, bool)> {
    let mut out = Vec::new();
    let mut at = x0;
    for &(a, b) in neck {
        let (a, b) = (a.max(at), b.min(x1));
        if b <= a {
            continue;
        }
        if a > at {
            out.push((at, a, false));
        }
        out.push((a, b, true));
        at = b;
    }
    if at < x1 || out.is_empty() {
        out.push((at, x1, false));
    }
    out
}
/// How thick a necked stretch is drawn (points): The standard behaviour draws a narrow connector between the boxes of a necked bar (probe
/// picture pic-gantt-after-necking-on.png), a fifth of the bar, not under 2.
pub fn neck_thickness(height: f32) -> f32 {
    (height / 5.).max(2.).min(height)
}
/// A necked stretch's colour: the bar's own, darkened to read as the standard outline-coloured connector.
pub fn neck_color(c: [u8; 3]) -> [u8; 3] {
    [c[0] / 2, c[1] / 2, c[2] / 2]
}
/// The nonwork stretches an activity's bar is drawn thin across (bar necking, Bars > Bar Settings > Bar Necking
/// Settings; r8 look): its calendar's non-working days (Calendar nonwork time) and its suspend to resume gap (Activity
/// nonwork intervals). A grouping band's own bar is never necked.
fn neck_spans(row: &Row, rows: &Rows, _gantt: &GanttSettings, set: &sam_domain::layouts::ResolvedBar, from: &str, to: &str) -> Vec<[String; 2]> {
    let (from, to) = (from.get(..16).unwrap_or(from), to.get(..16).unwrap_or(to));
    let calendar_days = |calendar_id: &str| -> Option<Vec<[String; 2]>> {
        let calendar = rows.nonwork_calendars.get(calendar_id)?;
        sam_engine::compat::nonwork_spans(calendar, from, to).ok()
    };
    if row.group {
        return Vec::new();
    }
    let mut out = Vec::new();
    if set.neck_calendar {
        if let Some(days) = rows.activity_calendar.get(&row.id).and_then(|id| calendar_days(id)) {
            out.extend(days);
        }
    }
    if set.neck_activity {
        if let Some((a, b)) = rows.suspended.get(&row.id) {
            let (a, b) = (a.get(..16).unwrap_or(a), b.get(..16).unwrap_or(b));
            let (a, b) = (a.max(from), b.min(to));
            if a < b {
                out.push([a.to_owned(), b.to_owned()]);
            }
        }
    }
    out.sort();
    out
}
/// What the bars of Microsoft Project have besides: the summary's bracket (a bar along the top with its two ends turned down; the whole
/// project's in a lighter grey), the line of what is done inside the bar, and the arrow at a deadline.
fn task_parts(out: &mut Vec<Shape>, row: &Row, rows: &Rows, gantt: &GanttSettings, x: &dyn Fn(&str) -> Option<f32>) {
    if row.group {
        let Some(at) = out.iter().position(|s| s.kind == BarKind::WbsSummary && !s.styled && !s.diamond) else { return };
        let bar = &mut out[at];
        if row.depth == 0 && gantt.bars.get(&BarKind::WbsSummary).and_then(|s| s.color.as_deref()) == Some(sam_domain::task_sheet::SUMMARY) {
            bar.color = parse_color(sam_domain::task_sheet::PROJECT_SUMMARY);
        }
        let (top, bottom) = (bar.y0, bar.y1);
        bar.y1 = top + 4.;
        let end = |x0: f32| Shape { x0, x1: x0 + 2., y0: top, y1: bottom, label: None, extra_labels: Vec::new(), note: None, neck: Vec::new(), ..bar.clone() };
        let ends = [end(bar.x0), end(bar.x1 - 2.)];
        out.extend(ends);
        return;
    }
    let done = rows.done.get(&row.id).copied().unwrap_or(0.).clamp(0., 1.) as f32;
    let set = gantt.resolved(BarKind::Actual);
    if done > 0.
        && set.show
        && gantt.listed(BarKind::Actual)
        && let Some(bar) = out.iter().find(|s| matches!(s.kind, BarKind::Planned | BarKind::LevelOfEffort) && !s.diamond).cloned()
    {
        out.push(Shape {
            kind: BarKind::Actual,
            x1: bar.x0 + (bar.x1 - bar.x0) * done,
            y0: -2.,
            y1: 2.,
            color: parse_color(&set.color),
            label: None,
            extra_labels: Vec::new(),
            note: None,
            neck: Vec::new(),
            styled: false,
..bar
        });
    }
    if let Some((date, at)) = rows.deadlines.get(&row.id).and_then(|date| Some((date, x(date)?))) {
        let green = parse_color(sam_domain::task_sheet::DEADLINE);
        out.push(Shape {
            kind: BarKind::Late, x0: at, x1: at, y0: -5., y1: 5., color: green, diamond: false, shape: BarShape::Bar, rounded: false, label: None, extra_labels: Vec::new(),
            tip: format!("{} {}\n{}: {}", row.id, row.name, crate::lang::tr("Deadline"), crate::task_sheet::weekday_date(date)),
            styled: true, middle_shape: 0, pattern: 0, start: Some((5, green, 0)), end: None, note: None, neck: Vec::new(),
        });
    }
}

/// The dates an added bar spans on `row` when its timescale is the one `source` names (None when the row has none).
fn extra_span(source: BarKind, row: &Row, rows: &Rows) -> Option<(String, String)> {
    let pair = |m: Option<&(String, String)>| m.cloned();
    match source {
        BarKind::Milestone => row.milestone.then(|| (row.start.clone(), row.start.clone())),
        BarKind::WbsSummary => row.group.then(|| rows.summaries.get(&row.id).cloned().unwrap_or_else(|| (row.start.clone(), row.finish.clone()))),
        _ if row.group || row.milestone => None,
        BarKind::Actual => row.actual_start.then(|| (row.start.clone(), if row.actual_finish { row.finish.clone() } else { rows.data_date.clone() })),
        BarKind::Baseline => pair(rows.baselines.get(&row.id)),
        BarKind::SecondaryBaseline | BarKind::TertiaryBaseline | BarKind::Early | BarKind::Late | BarKind::TotalFloat => {
            pair(rows.spans.get(&source).and_then(|m| m.get(&row.id)))
        }
        _ => (!row.actual_finish).then(|| (if row.actual_start { row.remaining_start.clone() } else { row.start.clone() }, row.finish.clone())),
    }
}
/// The hover text of one bar.
fn tip_text(kind: BarKind, row: &Row, from: &str, to: &str, marker: bool) -> String {
    let dates = if marker || from == to {
        display_date(from, false)
    } else {
        format!("{} to {}", display_date(from, false), display_date(to, false))
    };
    format!("{} {}\n{}: {}", row.id, row.name, kind.label(), dates).trim_start().to_owned()
}

/// A band's left and right edge on the chart (the band's last day is whole; no end means the Data Date).
pub fn band_span(band: &DateBand, data_date: &str, x: &dyn Fn(&str) -> Option<f32>) -> Option<(f32, f32)> {
    let from = x(&format!("{} 00:00", band.from))?;
    let to = match &band.to {
        Some(t) => {
            let day = NaiveDate::parse_from_str(t, "%Y-%m-%d").ok()?.succ_opt()?;
            x(&format!("{} 00:00", day.format("%Y-%m-%d")))?
        }
        None => x(data_date)?,
    };
    Some((from.min(to), from.max(to)))
}

/// How one relationship line is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineStyle {
    pub width: f32,
    pub dashed: bool,
}
/// Driving lines are heavier; a non-driving line is thin and dashed. Without the schedule's driving
/// flags (or when the layout turns the distinction off) every line keeps the earlier plain look.
pub fn line_style(rows: &Rows, gantt: &GanttSettings, pred: &str, succ: &str) -> LineStyle {
    let plain = LineStyle { width: 1., dashed: false };
    if !rows.driving_known || gantt.driving_lines == Some(false) {
        return plain;
    }
    if rows.driving.contains(&(pred.to_owned(), succ.to_owned())) {
        LineStyle { width: 1.6, dashed: false }
    } else {
        LineStyle { width: 0.8, dashed: true }
    }
}

/// One grid line in the rows and its time-scale labels. Labels never collide (DESIGN-MEMORY.md "Text never
/// collides"): a label is empty when it would not fit before the next label of its tier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tick {
    /// Minutes from the chart's first moment.
    pub at_minutes: i64,
    /// The coarser tier's label (month, quarter or year), on the first tick of its period; empty otherwise.
    pub major: String,
    /// This tick's own label (day, week start, month, quarter or year); empty when it does not fit.
    pub minor: String,
}
/// Space kept clear after every time-scale label, in the units of `span_px`.
pub const LABEL_GAP: f32 = 6.;
/// First day of the period after `d`.
fn next_boundary(d: NaiveDate, interval: TimescaleInterval) -> Option<NaiveDate> {
    match interval {
        TimescaleInterval::Day => d.succ_opt(),
        TimescaleInterval::Auto | TimescaleInterval::Week => d.checked_add_signed(Duration::days(7)),
        TimescaleInterval::Month => shown_calendar::add_months(shown_calendar::month_start(d), 1),
        TimescaleInterval::Quarter => shown_calendar::add_months(shown_calendar::quarter_start(d), 3),
        TimescaleInterval::Year => shown_calendar::add_months(shown_calendar::year_start(d), 12),
    }
}
/// Days from the week's first day (Admin Preferences > General, the standard default Sunday) to `d`: The standard week cells start on
/// Monday).
fn days_into_week(d: NaiveDate) -> u32 {
    let first = crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week());
    (d.weekday().num_days_from_monday() + 7 - first.num_days_from_monday()) % 7
}
/// The period boundary at or after `d`.
fn boundary_from(d: NaiveDate, interval: TimescaleInterval) -> Option<NaiveDate> {
    let on = match interval {
        TimescaleInterval::Day => true,
        TimescaleInterval::Auto | TimescaleInterval::Week => days_into_week(d) == 0,
        TimescaleInterval::Month => shown_calendar::month_start(d) == d,
        TimescaleInterval::Quarter => shown_calendar::quarter_start(d) == d,
        TimescaleInterval::Year => shown_calendar::year_start(d) == d,
    };
    if on {
        return Some(d);
    }
    match interval {
        TimescaleInterval::Day => Some(d),
        TimescaleInterval::Auto | TimescaleInterval::Week => d.checked_add_signed(Duration::days(i64::from(7 - days_into_week(d)))),
        _ => next_boundary(d, interval),
    }
}
/// The shortest a period of `unit` can be, in days.
fn shortest_days(unit: TimescaleInterval) -> f32 {
    match unit {
        TimescaleInterval::Day => 1.,
        TimescaleInterval::Auto | TimescaleInterval::Week => 7.,
        TimescaleInterval::Month => 28.,
        TimescaleInterval::Quarter => 90.,
        TimescaleInterval::Year => 365.,
    }
}
/// The start of the `unit` period holding `d`.
fn period_start(d: NaiveDate, unit: TimescaleInterval) -> NaiveDate {
    match unit {
        TimescaleInterval::Day => d,
        TimescaleInterval::Auto | TimescaleInterval::Week => d - Duration::days(i64::from(days_into_week(d))),
        TimescaleInterval::Month => shown_calendar::month_start(d),
        TimescaleInterval::Quarter => shown_calendar::quarter_start(d),
        TimescaleInterval::Year => shown_calendar::year_start(d),
    }
}
/// A label in `pattern`; `%q` is the quarter's number and `%L` the weekday's first letter (the standard Week/Day 1).
fn label_in(d: NaiveDateTime, pattern: &str) -> String {
    if pattern == WEEKDAY_LETTER {
        return crate::lang::dated(d.format("%a").to_string()).chars().take(1).collect();
    }
    let text = shown_calendar::format(d, pattern);
    if pattern.contains("%b") { crate::lang::day(text) } else { crate::lang::dated(text) }
}
const WEEKDAY_LETTER: &str = "%L";
/// The standard Date Interval pairs: the lower tier's label, and the upper tier with its labels from long to short.
fn pair_minor_pattern(tiers: TimescaleTiers) -> &'static str {
    match tiers {
        TimescaleTiers::YearQuarter => "Q%q",
        TimescaleTiers::YearMonth | TimescaleTiers::QuarterMonth => "%b",
        TimescaleTiers::MonthWeek | TimescaleTiers::WeekDay2 => "%d",
        TimescaleTiers::WeekDay1 => WEEKDAY_LETTER,
        // Drawn by `sub_day_and_period_ticks`; the pattern is its fallback.
        TimescaleTiers::DayShift | TimescaleTiers::DayHour => "%H",
        TimescaleTiers::YearFinancial | TimescaleTiers::QuarterFinancial | TimescaleTiers::MonthFinancial | TimescaleTiers::WeekFinancial => "%b",
    }
}
fn pair_major(tiers: TimescaleTiers) -> &'static [(TimescaleInterval, &'static [&'static str])] {
    match tiers {
        TimescaleTiers::YearQuarter | TimescaleTiers::YearMonth | TimescaleTiers::YearFinancial => &[(TimescaleInterval::Year, &["%Y"])],
        TimescaleTiers::QuarterMonth | TimescaleTiers::QuarterFinancial => &[(TimescaleInterval::Quarter, &["Q%q %Y", "Q%q"])],
        TimescaleTiers::MonthWeek | TimescaleTiers::MonthFinancial => &[(TimescaleInterval::Month, &["%B %Y", "%b %Y", "%b"])],
        TimescaleTiers::WeekDay1 | TimescaleTiers::WeekDay2 | TimescaleTiers::WeekFinancial => &[(TimescaleInterval::Week, &["%d-%b-%y", "%d %b", "%d"])],
        TimescaleTiers::DayShift | TimescaleTiers::DayHour => &[(TimescaleInterval::Day, &["%a %d-%b-%y", "%d-%b-%y", "%d %b", "%d"])],
    }
}
/// `pair_major` under a row of years: the labels leave the year out.
fn pair_major_without_year(tiers: TimescaleTiers) -> &'static [(TimescaleInterval, &'static [&'static str])] {
    match tiers.major() {
        TimescaleInterval::Quarter => &[(TimescaleInterval::Quarter, &["Q%q"])],
        TimescaleInterval::Month => &[(TimescaleInterval::Month, &["%B", "%b"])],
        TimescaleInterval::Week => &[(TimescaleInterval::Week, &["%d %b", "%d"])],
        TimescaleInterval::Day => &[(TimescaleInterval::Day, &["%a %d %b", "%d %b", "%d"])],
        TimescaleInterval::Year | TimescaleInterval::Auto => pair_major(tiers),
    }
}
/// The row of years above the other two (`Timescale::shows_years`): the minutes from the scale's start each year begins at, and
/// the year. The first is the year the scale opens in.
pub fn year_line(first: NaiveDateTime, days: f32) -> Vec<(i64, String)> {
    let end = first + Duration::minutes((days.max(0.) * 1440.) as i64);
    std::iter::once((0, label_in(first, "%Y"))).chain(period_starts(first, end, TimescaleInterval::Year).map(|d| ((d - first).num_minutes(), label_in(d, "%Y")))).collect()
}
/// What the newer Date Interval pairs read from the project: the Shift Calendar's period starts (hours of
/// the day, ascending), the Financial Period Calendar's periods (first day, last day, name) and whether hours read on a
/// 12-hour clock (User Preferences > Dates).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TickSources {
    pub shift_starts: Vec<u8>,
    pub periods: Vec<(NaiveDate, NaiveDate, String)>,
    pub twelve_hour: bool,
    /// Show Ordinal Dates: the day the ordinals count from (the project's planned start) and the ISO
    /// weekdays that count as work days (empty: Monday to Friday).
    pub ordinal_origin: Option<NaiveDate>,
    pub work_weekdays: Vec<u32>,
    /// The 25.12 release's Ordinal Date Interval: the period each ordinal number counts. Day (and Auto, the earlier
    /// builds') counts the ordinal calendar's work days; Week, Month, Quarter and Year number their periods.
    pub ordinal_unit: TimescaleInterval,
}
/// An hour's label: "8a" / "2p" on a 12-hour clock, "08" / "14" on a 24-hour one.
fn hour_label(at: NaiveDateTime, twelve: bool) -> String {
    use chrono::Timelike;
    let h = at.hour();
    if twelve {
        let (n, suffix) = match h { 0 => (12, "a"), 1..=11 => (h, "a"), 12 => (12, "p"), _ => (h - 12, "p") };
        format!("{n}{suffix}")
    } else {
        format!("{h:02}")
    }
}
/// Most ticks the newer pairs place (each is a grid line in every row).
const MAX_SUB_DAY_TICKS: usize = 4_000;
/// Day/Hour, Day/Shift and the Financial Period pairs' lower tier: the moments after `first` and before
/// `end` with their labels. Hours and shifts are thinned (every 2, 3, 4, 6 or 12 hours, every n-th shift, then whole
/// days) until a label fits its period; financial periods keep every start, their names cleared where they do not fit.
fn sub_day_and_period_ticks(
    first: NaiveDateTime,
    end: NaiveDateTime,
    px_per_day: f32,
    lower: LowerTier,
    major: TimescaleInterval,
    src: &TickSources,
    measure: &dyn Fn(&str, bool) -> f32,
) -> (String, Vec<Tick>) {
    let at_min = |d: NaiveDateTime| (d - first).num_minutes();
    let room = |hours: f32| hours / 24. * px_per_day;
    let fits = |text: &str, hours: f32| measure(text, false) + LABEL_GAP <= room(hours);
    let mut out = Vec::new();
    let opening;
    match lower {
        LowerTier::FinancialPeriod => {
            let periods: Vec<&(NaiveDate, NaiveDate, String)> = src.periods.iter().filter(|(s, e, _)| e >= &first.date() && s.and_hms_opt(0, 0, 0).is_some_and(|m| m < end)).collect();
            opening = periods.iter().find(|(s, e, _)| *s <= first.date() && first.date() <= *e).map(|p| p.2.clone()).unwrap_or_default();
            for (start, _, name) in periods.iter().take(MAX_SUB_DAY_TICKS) {
                if let Some(m) = start.and_hms_opt(0, 0, 0).filter(|m| *m > first) {
                    out.push(Tick { at_minutes: at_min(m), major: String::new(), minor: name.clone() });
                }
            }
            if periods.is_empty() {
                // No financial periods: the upper tier's period starts keep the grid and the upper labels.
                out.extend(period_starts(first, end, major).take(MAX_SUB_DAY_TICKS).map(|d| Tick { at_minutes: at_min(d), major: String::new(), minor: String::new() }));
            }
        }
        LowerTier::Hour => {
            let sample = hour_label(first.date().and_hms_opt(22, 0, 0).unwrap_or(first), src.twelve_hour);
            let stride = [1u32, 2, 3, 4, 6, 12, 24].into_iter().find(|s| fits(&sample, *s as f32));
            let step_hours = match stride {
                Some(s) => s,
                // Even a day is too narrow for a label: whole days, as many as a label needs.
                None => 24 * ((measure(&sample, false) + LABEL_GAP) / px_per_day.max(0.001)).ceil().max(1.) as u32,
            };
            opening = hour_label(first, src.twelve_hour);
            let mut at = first.date().and_hms_opt(0, 0, 0);
            while let Some(m) = at {
                if m >= end || out.len() >= MAX_SUB_DAY_TICKS {
                    break;
                }
                if m > first {
                    out.push(Tick { at_minutes: at_min(m), major: String::new(), minor: hour_label(m, src.twelve_hour) });
                }
                at = m.checked_add_signed(Duration::hours(i64::from(step_hours)));
            }
        }
        LowerTier::Shift | LowerTier::Unit(_) => {
            let starts: Vec<u8> = if src.shift_starts.is_empty() { vec![0] } else { src.shift_starts.clone() };
            // The shortest shift period, in hours, decides how many shifts one label spans.
            let shortest = starts.windows(2).map(|w| f32::from(w[1] - w[0])).chain(std::iter::once(f32::from(24 - starts[starts.len() - 1] + starts[0]))).fold(24f32, f32::min).max(1.);
            let sample = hour_label(first.date().and_hms_opt(22, 0, 0).unwrap_or(first), src.twelve_hour);
            let every = (1..=starts.len()).find(|k| fits(&sample, shortest * *k as f32));
            let day_stride = if every.is_none() { ((measure(&sample, false) + LABEL_GAP) / px_per_day.max(0.001)).ceil().max(1.) as i64 } else { 1 };
            opening = hour_label(first, src.twelve_hour);
            let mut day = first.date();
            let mut n = 0usize;
            'days: while let Some(midnight) = day.and_hms_opt(0, 0, 0) {
                if midnight >= end || out.len() >= MAX_SUB_DAY_TICKS {
                    break;
                }
                for (i, h) in starts.iter().enumerate() {
                    if every.is_none() && i > 0 {
                        break;
                    }
                    let Some(m) = day.and_hms_opt(u32::from(*h), 0, 0) else { continue };
                    if m >= end {
                        break 'days;
                    }
                    if m > first {
                        if every.is_none_or(|k| n % k == 0) {
                            out.push(Tick { at_minutes: at_min(m), major: String::new(), minor: hour_label(m, src.twelve_hour) });
                        }
                        n += 1;
                    }
                }
                let Some(next) = day.checked_add_signed(Duration::days(day_stride)) else { break };
                day = next;
            }
        }
    }
    (opening, out)
}
/// Automatic's own label for a period start: the day number for days and weeks, then "Apr", "Q2", "2027".
fn auto_pattern(unit: TimescaleInterval) -> &'static str {
    match unit {
        TimescaleInterval::Auto | TimescaleInterval::Day | TimescaleInterval::Week => "%d",
        TimescaleInterval::Month => "%b",
        TimescaleInterval::Quarter => "Q%q",
        TimescaleInterval::Year => "%Y",
    }
}
/// The coarser tier above a unit, each with its label patterns from long to short.
fn major_tiers(unit: TimescaleInterval) -> &'static [(TimescaleInterval, &'static [&'static str])] {
    match unit {
        TimescaleInterval::Auto | TimescaleInterval::Day | TimescaleInterval::Week => &[(TimescaleInterval::Month, &["%B %Y", "%b %Y", "%b"])],
        TimescaleInterval::Month => &[(TimescaleInterval::Quarter, &["Q%q %Y", "Q%q"]), (TimescaleInterval::Year, &["%Y"])],
        TimescaleInterval::Quarter => &[(TimescaleInterval::Year, &["%Y"])],
        TimescaleInterval::Year => &[],
    }
}
/// Period starts of `unit` after `first` and before `end`, at midnight.
fn period_starts(first: NaiveDateTime, end: NaiveDateTime, unit: TimescaleInterval) -> impl Iterator<Item = NaiveDateTime> {
    let mut at = boundary_from(first.date(), unit);
    std::iter::from_fn(move || loop {
        let day = at?;
        at = next_boundary(day, unit);
        let moment = day.and_hms_opt(0, 0, 0)?;
        if moment >= end {
            return None;
        }
        if moment > first {
            return Some(moment);
        }
    })
}
/// The timescale's ticks: a grid line at the chart's first moment, then one on each period start, with labels that
/// never collide. Labels are measured with `measure(text, major)` (the screen measures its fonts; print its own).
///
/// Automatic picks the finest unit whose labels all fit (day, week, month, quarter, year), with the next coarser
/// unit above it, labelled only on the first tick of each of its periods ("April 2027" over the weeks). A chosen
/// interval keeps the planner's unit and date format and thins its ticks until the labels fit. A period too narrow
/// for its label keeps its grid line and drops the label; when even years do not fit, every other one is labelled.
/// Work stays bounded by the viewport: a unit is walked only once its shortest period can hold a label.
pub fn ticks(first: NaiveDateTime, days: f32, span_px: f32, scale: &Timescale, measure: &dyn Fn(&str, bool) -> f32) -> Vec<Tick> {
    ticks_with(first, days, span_px, scale, measure, &TickSources::default())
}
/// [`ticks`] with what the newer Date Interval pairs read from the project (Day/Shift, Day/Hour, the Financial Period
pub fn ticks_with(first: NaiveDateTime, days: f32, span_px: f32, scale: &Timescale, measure: &dyn Fn(&str, bool) -> f32, src: &TickSources) -> Vec<Tick> {
    let open = Tick { at_minutes: 0, major: String::new(), minor: String::new() };
    if !(days > 0. && span_px > 0.) {
        return vec![open];
    }
    let end = first + Duration::minutes((days * 1440.) as i64);
    let px_per_day = span_px / days;
    let pair = scale.tiers;
    if let Some(p) = pair
        && !matches!(p.lower(), LowerTier::Unit(_))
    {
        let (opening, more) = sub_day_and_period_ticks(first, end, px_per_day, p.lower(), p.major(), src, measure);
        let mut out = vec![Tick { minor: opening, ..open }];
        out.extend(more);
        return finish_ticks(out, first, end, px_per_day, if scale.shows_years() { pair_major_without_year(p) } else { pair_major(p) }, measure);
    }
    let chosen = scale.interval != TimescaleInterval::Auto || pair.is_some();
    let pattern = |unit: TimescaleInterval| match pair {
        Some(p) => pair_minor_pattern(p),
        None if chosen => scale.date_format.pattern(),
        None => auto_pattern(unit),
    };
    // The minor unit and how many of its periods each labelled tick spans.
    let (unit, stride) = if chosen {
        let unit = pair.map_or(scale.interval, TimescaleTiers::minor);
        let widest = period_starts(first, end, unit).take(4).map(|d| measure(&label_in(d, pattern(unit)), false)).fold(0f32, f32::max);
        (unit, ((widest + LABEL_GAP) / (shortest_days(unit) * px_per_day)).ceil().max(1.) as usize)
    } else {
        auto_unit(first, days, span_px, measure)
    };
    let mut out = vec![open];
    out.extend(period_starts(first, end, unit).step_by(stride).map(|d| Tick { at_minutes: (d - first).num_minutes(), major: String::new(), minor: label_in(d, pattern(unit)) }));
    // The opening tick takes the label of the period it opens, when that fits before the next tick.
    out[0].minor = label_in(first, pattern(unit));
    let tiers = pair.map_or_else(|| major_tiers(unit), |p| if scale.shows_years() { pair_major_without_year(p) } else { pair_major(p) });
    finish_ticks(out, first, end, px_per_day, tiers, measure)
}
/// The automatic time scale's lower unit and how many of its periods each labelled tick spans: the finest of day,
/// week, month, quarter and year whose labels fit (ticks_with with no Date Interval and no interval chosen).
pub fn auto_unit(first: NaiveDateTime, days: f32, span_px: f32, measure: &dyn Fn(&str, bool) -> f32) -> (TimescaleInterval, usize) {
    use TimescaleInterval::{Day, Month, Quarter, Week, Year};
    if !(days > 0. && span_px > 0.) {
        return (Week, 1);
    }
    let end = first + Duration::minutes((days * 1440.) as i64);
    let px_per_day = span_px / days;
    let x = |at: NaiveDateTime| (at - first).num_minutes() as f32 / 1440. * px_per_day;
    let fits = |text: &str, major: bool, room: f32| measure(text, major) + LABEL_GAP <= room;
    let sample = |unit| match unit { Month => "May", Quarter => "Q1", Year => "2027", _ => "01" };
    let fitting = [Day, Week, Month, Quarter, Year].into_iter().find(|&unit| {
        // Too narrow even for the shortest label: skip without walking the periods.
        fits(sample(unit), false, shortest_days(unit) * px_per_day)
            && period_starts(first, end, unit).all(|d| {
                let Some(next) = next_boundary(d.date(), unit).and_then(|n| n.and_hms_opt(0, 0, 0)) else { return true };
                next > end || fits(&label_in(d, auto_pattern(unit)), false, x(next) - x(d))
            })
    });
    match fitting {
        Some(unit) => (unit, 1),
        None => (Year, ((measure("2027", false) + LABEL_GAP) / (365. * px_per_day)).ceil().max(1.) as usize),
    }
}

/// The standard name for the two tiers the automatic scale draws over `unit` (major_tiers: weeks under months, months under
/// quarters, quarters under years); days draw under months, which the standard list does not name, so they read Week/Day 2.
pub fn auto_pair(unit: TimescaleInterval) -> Option<TimescaleTiers> {
    match unit {
        TimescaleInterval::Day => Some(TimescaleTiers::WeekDay2),
        TimescaleInterval::Week | TimescaleInterval::Auto => Some(TimescaleTiers::MonthWeek),
        TimescaleInterval::Month => Some(TimescaleTiers::QuarterMonth),
        TimescaleInterval::Quarter => Some(TimescaleTiers::YearQuarter),
        TimescaleInterval::Year => None,
    }
}

/// Where the chart keeps the pair its automatic scale drew last (View > Time Scale shows it).
pub fn drawn_pair_id() -> eframe::egui::Id {
    eframe::egui::Id::new("gantt-drawn-auto-pair")
}

/// Keeps the pair a chart with no Date Interval saved drew (SAM's own interval when one is kept, else the automatic
/// choice), for View > Time Scale. Both charts call it as they draw their scale.
pub fn keep_drawn_pair(ctx: &eframe::egui::Context, first: NaiveDateTime, days: f32, span_px: f32, scale: &Timescale, measure: &dyn Fn(&str, bool) -> f32) {
    if scale.tiers.is_some() {
        return;
    }
    let unit = match scale.interval {
        TimescaleInterval::Auto => auto_unit(first, days, span_px, measure).0,
        chosen => chosen,
    };
    ctx.data_mut(|d| match auto_pair(unit) {
        Some(p) => {
            d.insert_temp(drawn_pair_id(), p);
        }
        None => d.remove::<TimescaleTiers>(drawn_pair_id()),
    });
}

/// Whether `d` is a work day of the ordinal calendar (`TickSources::work_weekdays`, Monday to Friday when empty).
fn is_work_day(d: NaiveDate, src: &TickSources) -> bool {
    let iso = d.weekday().number_from_monday();
    if src.work_weekdays.is_empty() { iso <= 5 } else { src.work_weekdays.contains(&iso) }
}
/// The standard ordinal date of `d` with Day: the work day's number counted from the origin (the origin's own work day is 1).
/// The standard help: "Ordinal dates that precede the ordinal start date display a negative number", so the work day
/// before the origin is -1, and so on back. A non-work day shows the
/// number of the work day before it.
pub fn ordinal_of(d: NaiveDate, origin: NaiveDate, src: &TickSources) -> i64 {
    let mut n = 0i64;
    if d >= origin {
        let mut day = origin;
        while day <= d {
            if is_work_day(day, src) { n += 1; }
            day = match day.succ_opt() { Some(x) => x, None => break };
        }
        n.max(1)
    } else {
        let mut day = d;
        while day < origin {
            if is_work_day(day, src) { n += 1; }
            day = match day.succ_opt() { Some(x) => x, None => break };
        }
        -n.max(1)
    }
}
/// The standard ordinal number of the `unit` period holding `d` (Week, Month, Quarter, Year): the period holding the origin
/// is 1, the next 2, and the periods before it -1, -2 and so on (the database: preceding ordinal dates are negative).
pub fn ordinal_period(d: NaiveDate, origin: NaiveDate, unit: TimescaleInterval) -> i64 {
    let (a, b) = (period_start(origin, unit), period_start(d, unit));
    let months = |x: NaiveDate| { let (year, month, _) = shown_calendar::parts(x); i64::from(year) * 12 + i64::from(month) - 1 };
    let n = match unit {
        TimescaleInterval::Month => months(b) - months(a),
        TimescaleInterval::Quarter => (months(b) - months(a)) / 3,
        TimescaleInterval::Year => i64::from(shown_calendar::parts(b).0 - shown_calendar::parts(a).0),
        // Week (and Auto, the earlier builds' weekly scale): Monday weeks, as the weekly ticks are drawn.
        _ => (b - a).num_days().div_euclid(7),
    };
    if n >= 0 { n + 1 } else { n }
}
/// the scale gets one tick per period of that interval, numbered from the period holding the Ordinal Start (1) and
/// negative before it, and no date tier (the numbers stand for the dates). The origin is the Ordinal Start (PS, the
/// project's start, by default), or the chart's first day when it resolves to none. A number that does not fit before
pub fn apply_ordinal(ticks: &mut Vec<Tick>, first: NaiveDateTime, days: f32, span_px: f32, src: &TickSources, measure: &dyn Fn(&str, bool) -> f32) {
    if !(days > 0. && span_px > 0.) {
        return;
    }
    let origin = src.ordinal_origin.unwrap_or_else(|| first.date());
    let px_per_minute = span_px / (days * 1440.);
    let unit = src.ordinal_unit;
    if !matches!(unit, TimescaleInterval::Day | TimescaleInterval::Auto) {
        let end = first + Duration::minutes((days * 1440.) as i64);
        let mut out = vec![Tick { at_minutes: 0, major: String::new(), minor: String::new() }];
        out.extend(period_starts(first, end, unit).take(MAX_SUB_DAY_TICKS).map(|d| Tick { at_minutes: (d - first).num_minutes(), major: String::new(), minor: String::new() }));
        for i in 0..out.len() {
            let at = first + Duration::minutes(out[i].at_minutes);
            let text = ordinal_period(at.date(), origin, unit).to_string();
            let room = out.get(i + 1).map_or(span_px, |n| n.at_minutes as f32 * px_per_minute) - out[i].at_minutes as f32 * px_per_minute;
            out[i].minor = if measure(&text, false) + LABEL_GAP <= room { text } else { String::new() };
        }
        *ticks = out;
        return;
    }
    for i in 0..ticks.len() {
        let at = first + Duration::minutes(ticks[i].at_minutes);
        let text = ordinal_of(at.date(), origin, src).to_string();
        let room = ticks.get(i + 1).map_or(span_px, |n| n.at_minutes as f32 * px_per_minute) - ticks[i].at_minutes as f32 * px_per_minute;
        ticks[i].minor = if measure(&text, false) + LABEL_GAP <= room { text } else { String::new() };
    }
}
/// Three Lines: the third line is each day's weekday initial under the other two, drawn
/// where a day is wide enough for it. Minutes from the chart's first moment, with the letter.
pub fn weekday_line(first: NaiveDateTime, days: f32, span_px: f32, measure: &dyn Fn(&str, bool) -> f32) -> Vec<(i64, String)> {
    if !(days > 0. && span_px > 0.) {
        return Vec::new();
    }
    let px_per_day = span_px / days;
    if measure("M", false) + LABEL_GAP > px_per_day {
        return Vec::new();
    }
    let mut day = first.date();
    let end = first + Duration::minutes((days * 1440.) as i64);
    let mut out = Vec::new();
    while out.len() < MAX_SUB_DAY_TICKS {
        let at = day.and_hms_opt(0, 0, 0).unwrap_or(first);
        if at >= end { break; }
        let letter = ["M", "T", "W", "T", "F", "S", "S"][day.weekday().num_days_from_monday() as usize];
        out.push(((at - first).num_minutes().max(0), letter.to_owned()));
        day = match day.succ_opt() { Some(x) => x, None => break };
    }
    out
}
/// The shared end of [`ticks_with`]: each minor label kept only where it fits before the next tick, then the upper tier's
/// labels on the first tick of each of its periods.
fn finish_ticks(
    mut out: Vec<Tick>,
    first: NaiveDateTime,
    end: NaiveDateTime,
    px_per_day: f32,
    tiers: &'static [(TimescaleInterval, &'static [&'static str])],
    measure: &dyn Fn(&str, bool) -> f32,
) -> Vec<Tick> {
    let x = |at: NaiveDateTime| (at - first).num_minutes() as f32 / 1440. * px_per_day;
    let fits = |text: &str, major: bool, room: f32| measure(text, major) + LABEL_GAP <= room;
    let at = |t: &Tick| first + Duration::minutes(t.at_minutes);
    let span_end = x(end);
    for i in 0..out.len() {
        let room = out.get(i + 1).map_or(span_end, |n| x(at(n))) - x(at(&out[i]));
        if !fits(&out[i].minor, false, room) {
            out[i].minor.clear();
        }
    }
    // The major tier: the first tick of each coarser period carries its label. The longest pattern whose labels fit
    // every whole period wins; otherwise the shortest, and a label that still does not fit is dropped.
    let mut chosen_major = None;
    'tiers: for &(major_unit, patterns) in tiers {
        for &p in patterns {
            let starts = major_starts(&out, first, major_unit);
            let whole = |i: usize| period_start(at(&out[starts[i]]).date(), major_unit).and_hms_opt(0, 0, 0).is_some_and(|s| s >= first)
                && starts.get(i + 1).is_some();
            if (0..starts.len()).filter(|&i| whole(i)).all(|i| {
                let room = x(at(&out[starts[i + 1]])) - x(at(&out[starts[i]]));
                fits(&label_in(period_start(at(&out[starts[i]]).date(), major_unit).and_hms_opt(0, 0, 0).unwrap_or(first), p), true, room)
            }) {
                chosen_major = Some((major_unit, p));
                break 'tiers;
            }
        }
    }
    if chosen_major.is_none()
        && let Some(&(major_unit, patterns)) = tiers.last()
    {
        chosen_major = patterns.last().map(|&p| (major_unit, p));
    }
    if let Some((major_unit, p)) = chosen_major {
        let starts = major_starts(&out, first, major_unit);
        for (n, &i) in starts.iter().enumerate() {
            let room = starts.get(n + 1).map_or(span_end, |&j| x(at(&out[j]))) - x(at(&out[i]));
            let text = label_in(period_start(at(&out[i]).date(), major_unit).and_hms_opt(0, 0, 0).unwrap_or(first), p);
            if fits(&text, true, room) {
                out[i].major = text;
            }
        }
    }
    out
}
/// Indexes of the first tick in each `unit` period.
fn major_starts(ticks: &[Tick], first: NaiveDateTime, unit: TimescaleInterval) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut last = None;
    for (i, t) in ticks.iter().enumerate() {
        let period = period_start((first + Duration::minutes(t.at_minutes)).date(), unit);
        if last != Some(period) {
            starts.push(i);
            last = Some(period);
        }
    }
    starts
}

/// The planned dates of the baseline assigned to `slot`, or the plain reason none can be drawn.
pub fn baseline_dates_for(session: &sam_commands::Session, slot: sam_domain::baselines::BaselineSlot) -> Result<BTreeMap<String, (String, String)>, String> {
    use sam_domain::baselines::BaselineSlot;
    let name = match slot {
        BaselineSlot::Project => "Project",
        BaselineSlot::Primary => "Primary",
        BaselineSlot::Secondary => "Secondary",
        BaselineSlot::Tertiary => "Tertiary",
    };
    if !session.state().baseline_assignments.contains_key(&slot) {
        return Err(format!("No baseline is assigned as the {name} baseline, so no baseline bars are drawn for it. Assign one under Project > Assign Baselines."));
    }
    let comparison = session
.compare_baseline(slot)
.map_err(|e| format!("The {name} baseline cannot be read ({e}), so no baseline bars are drawn for it."))?;
    let dates: BTreeMap<_, _> = comparison
.rows
.iter()
.filter_map(|r| Some((r.activity_id.clone(), (r.baseline.remaining_start.clone()?, r.baseline.remaining_finish.clone()?))))
.collect();
    if dates.is_empty() {
        return Err(format!("The {name} baseline holds no calculated dates, so no baseline bars are drawn for it."));
    }
    Ok(dates)
}
/// Reads the dates of every baseline bar the layout shows (Project, Secondary, Tertiary) into
/// `rows`; a bar that cannot be drawn leaves its reason in `rows.baseline_notice`.
pub fn fill_baselines(rows: &mut Rows, gantt: &GanttSettings, session: &sam_commands::Session) {
    use sam_domain::baselines::BaselineSlot;
    let mut notices = Vec::new();
    for (kind, slot) in [(BarKind::Baseline, BaselineSlot::Project), (BarKind::SecondaryBaseline, BaselineSlot::Secondary), (BarKind::TertiaryBaseline, BaselineSlot::Tertiary)] {
        if !gantt.resolved(kind).show {
            continue;
        }
        match baseline_dates_for(session, slot) {
            Ok(dates) if kind == BarKind::Baseline => rows.baselines = dates,
            Ok(dates) => {
                rows.spans.insert(kind, dates);
            }
            Err(notice) => notices.push(notice),
        }
    }
    if !notices.is_empty() {
        rows.baseline_notice = Some(notices.join(" "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::layouts::TimescaleFormat;

    /// A shutdown of nine days fills the chart in days; a project planned in days keeps the weekly scale.
    #[test]
    fn a_project_planned_in_hours_has_a_chart_in_days() {
        let project = |hours| {
            let mut session = sam_commands::Session::new(sam_commands::new_document("SHUT", "Shutdown", "2027-03-01 08:00").unwrap()).unwrap();
            session.execute(sam_commands::Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
            session.document().input.clone()
        };
        let scale = Timescale::default();
        let (from, to, measure) = (at("2027-03-01 08:00"), at("2027-03-10 08:00"), |text: &str, _: bool| text.len() as f32 * 7.);
        let shown = |hours| {
            crate::rate_display::open_project(&project(hours));
            let (first, days) = chart_range(Some(from), Some(to), &scale, 1., "2027-03-01 08:00");
            let (first, days) = compat_range(first, days, &scale, 700., 1.);
            (first.unwrap(), days, auto_unit(first.unwrap(), days, 700., &measure).0)
        };
        assert_eq!(shown(4), (from, 12., TimescaleInterval::Day));
        let (first, days, unit) = shown(40);
        assert!(first < from && days > 100. && unit == TimescaleInterval::Week, "{first} {days} {unit:?}");
    }
    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }
    fn row(id: &str, critical: bool, actual_start: bool, actual_finish: bool) -> Row {
        Row {
            estimates: Default::default(),
            id: id.into(), name: format!("Name {id}"), duration: String::new(), start: "2026-11-02 08:00".into(), finish: "2026-11-06 16:00".into(),
            group: false, depth: 0, critical, milestone: false, actual_start, actual_finish,
            remaining_start: "2026-11-02 08:00".into(), total_float: crate::gantt::FloatValue::NotCalculated,
        }
    }
    fn x_days(text: &str) -> Option<f32> {
        let d = when(text)?;
        Some((d - at("2026-11-01 00:00")).num_minutes() as f32 / 1440. * 10.)
    }
    #[test]
    fn early_late_secondary_baseline_and_loe_bars_follow_the_layout() {
        let mut rows = Rows::default();
        rows.baselines.insert("A".into(), ("2026-11-01 08:00".into(), "2026-11-04 16:00".into()));
        rows.spans.insert(BarKind::Early, [("A".to_string(), ("2026-11-02 08:00".to_string(), "2026-11-06 16:00".to_string()))].into());
        rows.spans.insert(BarKind::Late, [("A".to_string(), ("2026-11-04 08:00".to_string(), "2026-11-10 16:00".to_string()))].into());
        rows.spans.insert(BarKind::SecondaryBaseline, [("A".to_string(), ("2026-11-03 08:00".to_string(), "2026-11-05 16:00".to_string()))].into());
        let a = row("A", false, false, false);
        let kinds = |rows: &Rows, g: &GanttSettings| plan_row(&a, rows, g, &x_days).iter().map(|s| s.kind).collect::<Vec<_>>();
        // Default: only the remaining bar; early, late and the baselines are off.
        assert_eq!(kinds(&rows, &GanttSettings::default()), [BarKind::Planned]);
        let mut g = GanttSettings::default();
        for k in [BarKind::Baseline, BarKind::SecondaryBaseline, BarKind::TertiaryBaseline, BarKind::Early, BarKind::Late] {
            g.bars.entry(k).or_default().show = Some(true);
        }
        // The tertiary baseline has no dates here, so it draws nothing; the rest paint under the bar.
        assert_eq!(kinds(&rows, &g), [BarKind::Baseline, BarKind::SecondaryBaseline, BarKind::Early, BarKind::Late, BarKind::Planned]);
        // A Level of Effort activity draws as its own kind.
        rows.loe.insert("A".into());
        assert_eq!(*kinds(&rows, &GanttSettings::default()).last().unwrap(), BarKind::LevelOfEffort);
        g.bars.entry(BarKind::LevelOfEffort).or_default().show = Some(false);
        let k = kinds(&rows, &g);
        assert!(!k.contains(&BarKind::LevelOfEffort) && !k.contains(&BarKind::Planned));
    }
    #[test]
    fn per_bar_filter_shape_and_tooltip() {
        let rows = Rows::default();
        let mut g = GanttSettings::default();
        let set = g.bars.entry(BarKind::Planned).or_default();
        set.filter = Some(sam_domain::layouts::BarFilter::Critical);
        set.shape = Some(BarShape::Circle);
        assert!(plan_row(&row("A", false, false, false), &rows, &g, &x_days).is_empty());
        let shapes = plan_row(&row("B", true, false, false), &rows, &g, &x_days);
        // Critical activities draw the Critical kind, which has no filter, so use it to check the marker too.
        assert_eq!(shapes[0].kind, BarKind::Critical);
        assert!(!shapes[0].diamond);
        g.bars.entry(BarKind::Critical).or_default().shape = Some(BarShape::TriangleUp);
        let s = &plan_row(&row("B", true, false, false), &rows, &g, &x_days)[0];
        assert!(s.diamond && s.shape == BarShape::TriangleUp && s.x0 == s.x1);
        assert!(s.tip.starts_with("B Name B\nCritical remaining work: 02-Nov-26"), "{}", s.tip);
        let bar = &plan_row(&row("C", false, false, false), &rows, &GanttSettings::default(), &x_days)[0];
        assert!(bar.tip.contains(" to ") && !bar.diamond);
    }
    #[test]
    fn spotlight_and_curtain_bands_span_whole_days_and_default_to_the_data_date() {
        let band = DateBand { from: "2026-11-02".into(), to: Some("2026-11-04".into()) };
        let (l, r) = band_span(&band, "2026-11-10 08:00", &x_days).unwrap();
        assert!((l - 10.).abs() < 1e-3 && (r - 40.).abs() < 1e-3, "{l} {r}");
        let open = DateBand { from: "2026-11-02".into(), to: None };
        let (l, r) = band_span(&open, "2026-11-10 00:00", &x_days).unwrap();
        assert!((l - 10.).abs() < 1e-3 && (r - 90.).abs() < 1e-3);
        assert!(band_span(&open, "", &x_days).is_none());
    }
    #[test]
    fn line_style_follows_driving_flags_and_the_layout_switch() {
        let mut rows = Rows::default();
        let mut g = GanttSettings::default();
        assert_eq!(line_style(&rows, &g, "A", "B"), LineStyle { width: 1., dashed: false });
        rows.driving_known = true;
        rows.driving.insert(("A".into(), "B".into()));
        assert!(!line_style(&rows, &g, "A", "B").dashed);
        assert!(line_style(&rows, &g, "A", "B").width > 1.);
        assert!(line_style(&rows, &g, "A", "C").dashed);
        g.driving_lines = Some(false);
        assert_eq!(line_style(&rows, &g, "A", "C"), LineStyle { width: 1., dashed: false });
    }
    #[test]
    fn month_quarter_year_ticks_fall_on_period_starts_and_chart_range_follows_saved_dates() {
        let first = at("2026-11-19 08:00");
        let measure = |s: &str, _major: bool| s.chars().count() as f32 * 6.;
        let mut scale = Timescale { interval: TimescaleInterval::Month, date_format: TimescaleFormat::Iso, ..Timescale::default() };
        let t = ticks(first, 200., 800., &scale, &measure);
        // Opening tick, then 1 Dec 2026 and so on; stride 1 (a month is 120 points wide here).
        assert_eq!(t[0].at_minutes, 0);
        assert_eq!(t[1].minor, "2026-12-01");
        assert_eq!(t[1].at_minutes, (at("2026-12-01 00:00") - first).num_minutes());
        assert_eq!(t[2].minor, "2027-01-01");
        scale.interval = TimescaleInterval::Quarter;
        let q: Vec<_> = ticks(first, 400., 800., &scale, &measure).iter().skip(1).map(|t| t.minor.clone()).collect();
        assert_eq!(q, ["2027-01-01", "2027-04-01", "2027-07-01", "2027-10-01"]);
        scale.interval = TimescaleInterval::Year;
        let y: Vec<_> = ticks(first, 800., 800., &scale, &measure).iter().skip(1).map(|t| t.minor.clone()).collect();
        // 1 January 2029 is 27 points from the chart's end: its line stays, its label (60 points) would spill, so it goes.
        assert_eq!(y, ["2027-01-01", "2028-01-01", ""]);
        // Thinning: day labels (60 points wide here) over 800 points for 400 days keep their width and gap apart.
        scale.interval = TimescaleInterval::Day;
        let d = ticks(first, 400., 800., &scale, &measure);
        assert!(d.windows(2).skip(1).all(|w| (w[1].at_minutes - w[0].at_minutes) as f32 / 1440. * 2. >= 60. + LABEL_GAP));
        // A saved start and finish fix the range; the finish day is whole.
        let saved = Timescale { start: Some("2026-11-01".into()), finish: Some("2026-11-30".into()), ..Timescale::default() };
        let (f, days) = chart_range(Some(first), Some(at("2027-03-01 08:00")), &saved, 1., "");
        assert_eq!(f, Some(at("2026-11-01 00:00")));
        assert!((days - 30.).abs() < 1e-4, "{days}");
        // No saved range: the earlier builds' rule (at least 20 days, plus 5).
        let (f, days) = chart_range(Some(first), Some(at("2026-11-25 08:00")), &Timescale::default(), 2., "");
        assert_eq!(f, Some(first));
        assert!((days - 50.).abs() < 1e-4, "{days}");
    }

    // Labels never collide.
    fn measure(s: &str, major: bool) -> f32 {
        s.chars().count() as f32 * if major { 7. } else { 6.5 }
    }
    /// Within each tier, a label fits before the next label of that tier and before the chart's end.
    fn assert_no_collisions(t: &[Tick], days: f32, span: f32, what: &str) {
        let x = |m: i64| m as f32 / (1440. * days) * span;
        for major in [false, true] {
            let labels: Vec<(f32, &str)> = t.iter().map(|k| (x(k.at_minutes), if major { k.major.as_str() } else { k.minor.as_str() })).filter(|l| !l.1.is_empty()).collect();
            for (i, (at, text)) in labels.iter().enumerate() {
                let next = labels.get(i + 1).map_or(span, |n| n.0);
                assert!(at + measure(text, major) + LABEL_GAP <= next + 0.01, "{what}: {text:?} at {at} runs into {next} ({t:?})");
            }
        }
    }
    #[test]
    fn projects_window_at_960_labels_quarters_under_years_and_nothing_collides() {
        // The Projects window at 960x640: 21 months in about 170 points, a quarter about 24 points wide. A quarter
        // label needs 13 points and the 6-point gap, so Automatic's finest fitting unit is the quarter, with the year
        // above on each year's first quarter (months, 7 points each, do not fit). The design note expected years
        // only here; the rule it approved ("the finest unit whose labels fit") gives quarters.
        let first = at("2026-10-01 00:00");
        let days = (at("2028-07-01 00:00") - first).num_days() as f32;
        let t = ticks(first, days, 170., &Timescale::default(), &measure);
        assert_no_collisions(&t, days, 170., "projects 960");
        let minors: Vec<&str> = t.iter().map(|k| k.minor.as_str()).filter(|s| !s.is_empty()).collect();
        assert_eq!(minors, ["Q4", "Q1", "Q2", "Q3", "Q4", "Q1", "Q2"], "{t:?}");
        let majors: Vec<(&str, &str)> = t.iter().filter(|k| !k.major.is_empty()).map(|k| (k.major.as_str(), k.minor.as_str())).collect();
        assert_eq!(majors, [("2027", "Q1"), ("2028", "Q1")], "each year over its first quarter: {t:?}");
        // Narrower, quarters no longer fit and the scale falls back to years alone.
        let narrow = ticks(first, days, 120., &Timescale::default(), &measure);
        assert_no_collisions(&narrow, days, 120., "projects narrow");
        let minors: Vec<&str> = narrow.iter().map(|k| k.minor.as_str()).filter(|s| !s.is_empty()).collect();
        assert_eq!(minors, ["2027", "2028"], "{narrow:?}");
        assert!(narrow.iter().all(|k| k.major.is_empty()), "no tier above years");
    }
    #[test]
    fn activities_window_labels_weeks_under_months() {
        // batch 2) labelled with their day, the month above on its first week.
        let first = at("2027-03-29 00:00");
        let t = ticks(first, 35., 184., &Timescale::default(), &measure);
        assert_no_collisions(&t, 35., 184., "activities 960");
        let week_start = crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week());
        assert!(t.iter().skip(1).all(|k| (first + Duration::minutes(k.at_minutes)).weekday() == week_start), "{t:?}");
        assert!(t.iter().any(|k| k.major.starts_with("Apr")), "{t:?}");
        // Wide enough, the month is written out.
        let wide = ticks(first, 35., 588., &Timescale::default(), &measure);
        assert_no_collisions(&wide, 35., 588., "activities 1440");
        assert!(wide.iter().any(|k| k.major == "April 2027"), "{wide:?}");
    }
    #[test]
    fn opening_label_never_runs_into_the_first_period() {
        // A chart starting on 29 March with a monthly scale: "Mar 2027" at the start would hit April three days later.
        let first = at("2027-03-29 08:00");
        let scale = Timescale { interval: TimescaleInterval::Month, date_format: TimescaleFormat::Iso, ..Timescale::default() };
        let t = ticks(first, 120., 480., &scale, &measure);
        assert_eq!(t[0].at_minutes, 0);
        assert!(t[0].minor.is_empty(), "{t:?}");
        assert_eq!(t[1].minor, "2027-04-01");
        assert_no_collisions(&t, 120., 480., "opening");
    }
    #[test]
    fn no_tier_collides_at_any_width_or_span() {
        let first = at("2026-11-19 08:00");
        for interval in [TimescaleInterval::Auto, TimescaleInterval::Day, TimescaleInterval::Week, TimescaleInterval::Month, TimescaleInterval::Quarter, TimescaleInterval::Year] {
            for format in [TimescaleFormat::Iso, TimescaleFormat::default()] {
                let scale = Timescale { interval, date_format: format, ..Timescale::default() };
                for days in [7., 35., 120., 400., 2000., 20000.] {
                    for span in [60., 170., 184., 588., 1200.] {
                        let t = ticks(first, days, span, &scale, &measure);
                        assert!(t.len() as f32 <= span / 8. + 2., "{interval:?} {days} {span}: {} ticks", t.len());
                        assert_no_collisions(&t, days, span, &format!("{interval:?} {format:?} {days} days in {span}"));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod compat_date_interval {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn ordinal_dates_count_work_days_from_the_origin_and_three_lines_label_each_day() {
        let origin = NaiveDate::from_ymd_opt(2119, 9, 4).unwrap(); // a Monday
        let src = TickSources::default();
        assert_eq!(ordinal_of(origin, origin, &src), 1);
        assert_eq!(ordinal_of(origin + Duration::days(4), origin, &src), 5);
        assert_eq!(ordinal_of(origin + Duration::days(7), origin, &src), 6, "the weekend adds no work days");
        // the database: "Ordinal dates that precede the ordinal start date display a negative number".
        assert_eq!(ordinal_of(origin - Duration::days(3), origin, &src), -1, "the Friday before is -1");
        assert_eq!(ordinal_of(origin - Duration::days(4), origin, &src), -2);
        let all = TickSources { work_weekdays: vec![1, 2, 3, 4, 5, 6, 7], ..TickSources::default() };
        assert_eq!(ordinal_of(origin + Duration::days(7), origin, &all), 8);
        let first = origin.and_hms_opt(0, 0, 0).unwrap();
        let measure = |s: &str, _: bool| s.len() as f32 * 6.;
        let mut t = ticks_with(first, 14., 1400., &Timescale::default(), &measure, &src);
        apply_ordinal(&mut t, first, 14., 1400., &TickSources { ordinal_origin: Some(origin), ordinal_unit: TimescaleInterval::Day, ..src.clone() }, &measure);
        assert_eq!(t[0].minor, "1");
        assert!(t.iter().any(|x| x.minor == "6"), "{t:?}");
        let line = weekday_line(first, 14., 1400., &measure);
        assert_eq!(line.len(), 14);
        assert_eq!((line[0].1.as_str(), line[5].1.as_str()), ("M", "S"));
        assert!(weekday_line(first, 14., 100., &measure).is_empty(), "a day too narrow for a letter draws none");
    }
    /// The 25.12 release's Ordinal Date Interval: Month (the standard default) numbers the months from the one holding the
    /// Ordinal Start, negative before it; Week, Quarter and Year likewise; the scale ticks each period.
    #[test]
    fn ordinal_intervals_number_periods_from_the_ordinal_start() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let origin = day(2027, 1, 18);
        assert_eq!(ordinal_period(day(2027, 1, 1), origin, TimescaleInterval::Month), 1, "the start's own month");
        assert_eq!(ordinal_period(day(2027, 3, 31), origin, TimescaleInterval::Month), 3);
        assert_eq!(ordinal_period(day(2026, 12, 31), origin, TimescaleInterval::Month), -1, "the month before is negative");
        assert_eq!(ordinal_period(day(2026, 11, 2), origin, TimescaleInterval::Month), -2);
        // Weeks start on Admin Preferences' first day: the Saturday before the
        // origin's Monday is in the week before whichever day starts the week.
        assert_eq!(ordinal_period(day(2027, 1, 25), origin, TimescaleInterval::Week), 2, "the next week");
        assert_eq!(ordinal_period(day(2027, 1, 16), origin, TimescaleInterval::Week), -1);
        assert_eq!(ordinal_period(day(2027, 4, 1), origin, TimescaleInterval::Quarter), 2);
        assert_eq!(ordinal_period(day(2028, 7, 1), origin, TimescaleInterval::Year), 2);
        let first = day(2026, 12, 1).and_hms_opt(0, 0, 0).unwrap();
        let measure = |s: &str, _: bool| s.len() as f32 * 6.;
        let mut t = ticks_with(first, 120., 1200., &Timescale::default(), &measure, &TickSources::default());
        let src = TickSources { ordinal_origin: Some(origin), ordinal_unit: TimescaleInterval::Month, ..TickSources::default() };
        apply_ordinal(&mut t, first, 120., 1200., &src, &measure);
        let labels: Vec<&str> = t.iter().map(|x| x.minor.as_str()).collect();
        assert_eq!(labels, ["-1", "1", "2", "3"], "{t:?}");
        assert!(t.iter().all(|x| x.major.is_empty()), "no date tier over the numbers");
    }
    #[test]
    fn reference_pairs_set_both_tiers_and_their_labels() {
        let measure = |s: &str, _major: bool| s.chars().count() as f32 * 6.;
        // The chart opens on the week's first day: the
        // first day of the week holding.
        let week_start = crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week());
        let monday = at("2026-11-02 00:00");
        let first = monday - Duration::days(i64::from((7 + monday.weekday().num_days_from_monday() - week_start.num_days_from_monday()) % 7));
        // Week/Day 1 over three weeks, wide enough for every day: weekday letters under week starts.
        let scale = Timescale { tiers: Some(TimescaleTiers::WeekDay1), ..Timescale::default() };
        let ticks = ticks(first, 21., 2100., &scale, &measure);
        assert_eq!(ticks.len(), 21);
        let letters: Vec<String> = (0..7).map(|n| ["M", "T", "W", "T", "F", "S", "S"][((first + Duration::days(n)).weekday().num_days_from_monday()) as usize].to_owned()).collect();
        assert_eq!(ticks.iter().take(7).map(|t| t.minor.clone()).collect::<Vec<_>>(), letters);
        assert_eq!(ticks[0].major, first.format("%d-%b-%y").to_string());
        assert_eq!(ticks[7].major, (first + Duration::days(7)).format("%d-%b-%y").to_string());
        assert!(ticks[1].major.is_empty());
        // Week/Day 2: day numbers.
        let scale = Timescale { tiers: Some(TimescaleTiers::WeekDay2), ..Timescale::default() };
        assert_eq!(super::ticks(first, 21., 2100., &scale, &measure)[1].minor, (first + Duration::days(1)).format("%d").to_string());
        // Year/Month: months under years, even where quarters would fit.
        let scale = Timescale { tiers: Some(TimescaleTiers::YearMonth), ..Timescale::default() };
        let ticks = super::ticks(at("2026-11-01 00:00"), 120., 2400., &scale, &measure);
        let majors: Vec<&str> = ticks.iter().map(|t| t.major.as_str()).filter(|m| !m.is_empty()).collect();
        assert_eq!(majors, ["2026", "2027"]);
        assert_eq!(ticks.iter().map(|t| t.minor.as_str()).take(3).collect::<Vec<_>>(), ["Nov", "Dec", "Jan"]);
    }
}

#[cfg(test)]
mod uifit4a {
    use super::*;
    use sam_domain::layouts::BarEnd;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }
    fn measure(s: &str, major: bool) -> f32 {
        s.chars().count() as f32 * if major { 7. } else { 6.5 }
    }
    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn day_hour_labels_hours_under_days_and_thins_them_to_fit() {
        let first = at("2026-11-02 00:00");
        let scale = Timescale { tiers: Some(TimescaleTiers::DayHour), ..Timescale::default() };
        // Two days over 2400 points: 50 points an hour, every hour labelled on a 24-hour clock.
        let t = ticks_with(first, 2., 2400., &scale, &measure, &TickSources::default());
        assert_eq!(t.len(), 48);
        assert_eq!(t.iter().take(3).map(|k| k.minor.as_str()).collect::<Vec<_>>(), ["00", "01", "02"]);
        assert_eq!(t[0].major, "Mon 02-Nov-26");
        assert_eq!(t[24].major, "Tue 03-Nov-26");
        assert!(t[1].major.is_empty());
        // On a 12-hour clock.
        let twelve = TickSources { twelve_hour: true, ..TickSources::default() };
        let t = ticks_with(first, 2., 2400., &scale, &measure, &twelve);
        assert_eq!((t[0].minor.as_str(), t[13].minor.as_str()), ("12a", "1p"));
        // Narrower: every few hours, always dividing the day so each day starts with a tick.
        let t = ticks_with(first, 2., 400., &scale, &measure, &TickSources::default());
        let step = t[1].at_minutes - t[0].at_minutes;
        assert!(step > 60 && 1440 % step == 0, "{step}");
        assert!(t.iter().any(|k| k.at_minutes == 1440 && !k.major.is_empty()));
        // A year in 300 points stays bounded.
        assert!(ticks_with(first, 365., 300., &scale, &measure, &TickSources::default()).len() <= MAX_SUB_DAY_TICKS);
    }

    #[test]
    fn day_shift_labels_the_shift_calendars_periods() {
        let first = at("2026-11-02 00:00");
        let scale = Timescale { tiers: Some(TimescaleTiers::DayShift), ..Timescale::default() };
        let shifts = TickSources { shift_starts: vec![6, 14, 22], ..TickSources::default() };
        let t = ticks_with(first, 2., 1200., &scale, &measure, &shifts);
        let hours: Vec<i64> = t.iter().skip(1).map(|k| k.at_minutes / 60).collect();
        assert_eq!(hours, [6, 14, 22, 30, 38, 46]);
        assert_eq!(t[1].minor, "06");
        // No shifts: one period a day, at midnight.
        let t = ticks_with(first, 3., 1200., &scale, &measure, &TickSources::default());
        assert_eq!(t.iter().skip(1).map(|k| k.at_minutes / 1440).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn financial_period_pairs_name_the_calendars_periods() {
        let first = at("2026-11-01 00:00");
        let scale = Timescale { tiers: Some(TimescaleTiers::QuarterFinancial), ..Timescale::default() };
        let src = TickSources {
            periods: vec![
                (day("2026-10-26"), day("2026-11-22"), "P11".into()),
                (day("2026-11-23"), day("2026-12-27"), "P12".into()),
                (day("2026-12-28"), day("2027-01-24"), "P01".into()),
            ],
..TickSources::default()
        };
        let t = ticks_with(first, 90., 900., &scale, &measure, &src);
        assert_eq!(t.iter().map(|k| k.minor.as_str()).collect::<Vec<_>>(), ["P11", "P12", "P01"]);
        assert_eq!(t[1].at_minutes, (at("2026-11-23 00:00") - first).num_minutes());
        assert!(t[0].major.starts_with("Q4"), "{t:?}");
        // No periods: the quarters alone.
        let t = ticks_with(first, 200., 900., &scale, &measure, &TickSources::default());
        assert!(t.iter().all(|k| k.minor.is_empty()) && t.iter().any(|k| k.major.starts_with("Q1")), "{t:?}");
    }

    fn row(id: &str) -> Row {
        Row {
            estimates: Default::default(),
            id: id.into(), name: format!("Name {id}"), duration: String::new(), start: "2026-11-02 08:00".into(), finish: "2026-11-06 16:00".into(),
            group: false, depth: 0, critical: true, milestone: false, actual_start: false, actual_finish: false,
            remaining_start: "2026-11-02 08:00".into(), total_float: crate::gantt::FloatValue::NotCalculated,
        }
    }
    fn x_days(text: &str) -> Option<f32> {
        let d = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok()?;
        Some((d - at("2026-11-01 00:00")).num_minutes() as f32 / 1440. * 10.)
    }

    #[test]
    fn the_bars_list_decides_what_is_drawn_and_in_which_order_and_styled_bars_carry_their_parts() {
        let mut rows = Rows::default();
        rows.baselines.insert("A".into(), ("2026-11-01 08:00".into(), "2026-11-04 16:00".into()));
        let mut g = GanttSettings::default();
        g.bars.entry(BarKind::Baseline).or_default().show = Some(true);
        let kinds = |g: &GanttSettings, rows: &Rows| plan_row(&row("A"), rows, g, &x_days).iter().map(|s| s.kind).collect::<Vec<_>>();
        assert_eq!(kinds(&g, &rows), [BarKind::Baseline, BarKind::Critical]);
        // The standard order: the critical bar first, the baseline over it.
        g.order = vec![BarKind::Critical, BarKind::Planned, BarKind::Baseline];
        assert_eq!(kinds(&g, &rows), [BarKind::Critical, BarKind::Baseline]);
        // Deleting the critical bar leaves the activity drawn as remaining work.
        g.order = vec![BarKind::Planned, BarKind::Baseline];
        assert_eq!(kinds(&g, &rows), [BarKind::Planned, BarKind::Baseline]);
        // A styled bar carries the standard parts; an unstyled one keeps the earlier drawing.
        let s = &plan_row(&row("A"), &rows, &g, &x_days)[0];
        assert!(!s.styled && s.middle_shape == 1 && s.start.is_none());
        let set = g.bars.entry(BarKind::Planned).or_default();
        set.middle_shape = Some(4);
        set.end = Some(BarEnd { shape: 2, color: Some("#FF0000".into()), pattern: 0 });
        set.notebook = Some("Notes".into());
        rows.notes.insert(("A".into(), "Notes".into()), "Waiting on steel".into());
        let s = &plan_row(&row("A"), &rows, &g, &x_days)[0];
        assert!(s.styled && s.middle_shape == 4 && s.start.is_none());
        assert_eq!(s.end, Some((2, Color32::from_rgb(255, 0, 0), 0)));
        assert_eq!(s.note.as_deref(), Some("Waiting on steel"));
        assert!(s.x1 > s.x0, "a styled bar spans its dates");
    }
}

#[cfg(test)]
mod r8_neck {
    use super::*;

    #[test]
    fn a_necked_bar_is_cut_into_full_and_thin_pieces() {
        assert_eq!(neck_segments(0., 100., &[]), [(0., 100., false)]);
        assert_eq!(neck_segments(0., 100., &[(40., 60.)]), [(0., 40., false), (40., 60., true), (60., 100., false)]);
        assert_eq!(neck_segments(0., 100., &[(0., 20.), (80., 120.)]), [(0., 20., true), (20., 80., false), (80., 100., true)]);
        assert!(neck_thickness(10.) < 10. && neck_thickness(2.) <= 2.);
        assert_eq!(neck_color([200, 100, 50]), [100, 50, 25]);
    }

    #[test]
    fn the_chart_shades_the_project_calendars_own_days_off() {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 11, 2).unwrap().and_hms_opt(0, 0, 0).unwrap();
        let doc = sam_commands::new_document("SH", "Shade", "2026-11-02 08:00").unwrap();
        let mut calendar = doc.input.calendar.clone();
        // Monday: the first weekend is days 5 and 6, with and without the standard calendar.
        assert_eq!(super::super::gantt::nonwork_days(Some(&calendar), start, 7), [(5., 7.)]);
        assert_eq!(super::super::gantt::nonwork_days(None, start, 14), [(5., 7.), (12., 14.)]);
        // A week of Sunday to Thursday works Sunday and shades Friday and Saturday.
        calendar.working_weekdays = vec![1, 2, 3, 4, 7];
        assert_eq!(super::super::gantt::nonwork_days(Some(&calendar), start, 7), [(4., 6.)]);
    }

    #[test]
    fn calendar_nonwork_spans_are_the_weekend_days_of_the_bars_span() {
        let doc = sam_commands::new_document("NK", "Neck", "2026-11-02 08:00").unwrap();
        let calendar = doc.input.calendars().next().unwrap();
        let spans = sam_engine::compat::nonwork_spans(calendar, "2026-11-04 08:00", "2026-11-11 16:00").unwrap();
        assert_eq!(spans, [["2026-11-07 00:00".to_owned(), "2026-11-09 00:00".to_owned()]], "Saturday and Sunday, merged");
        assert!(sam_engine::compat::nonwork_spans(calendar, "2026-11-02 08:00", "2026-11-06 16:00").unwrap().is_empty());
    }
}
