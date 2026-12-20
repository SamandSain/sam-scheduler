//! Drawing the Gantt's options: line styles, sight lines, the legend and the progress line. The window that sets them
//! stays in the desktop app.
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use eframe::egui::{self, Painter, Pos2, Shape, Stroke};
use sam_domain::layouts::{BarChartOptions, GanttSettings, LineStyle, ProgressBaseline, ProgressPoints, SightInterval, TimescaleAnchors, VerticalLines};

// ------------------------------------------------------------------ drawing

/// A line in one of the standard styles.
pub fn stroke_line(painter: &Painter, points: &[Pos2], style: LineStyle, stroke: Stroke) {
    if points.len() < 2 {
        return;
    }
    let w = stroke.width.max(1.);
    match style {
        LineStyle::Solid => {
            painter.add(Shape::line(points.to_vec(), stroke));
        }
        LineStyle::Dash => painter.extend(Shape::dashed_line(points, stroke, 6. * w, 4. * w)),
        LineStyle::Dot => painter.extend(Shape::dotted_line(points, stroke.color, 3. * w, w / 2. + 0.3)),
        LineStyle::DashDot => painter.extend(Shape::dashed_line_with_offset(points, stroke, &[6. * w, w], &[3. * w, 3. * w], 0.)),
        LineStyle::DashDotDot => {
            painter.extend(Shape::dashed_line_with_offset(points, stroke, &[6. * w, w, w], &[3. * w, 3. * w, 3. * w], 0.))
        }
    }
}

/// A bar label cut to the layout's Limit text label characters.
pub fn limit_label(text: &str, options: &BarChartOptions) -> String {
    match options.label_limit {
        Some(n) if text.chars().count() > usize::from(n) => text.chars().take(usize::from(n)).collect(),
        _ => text.to_owned(),
    }
}

fn step(d: NaiveDate, interval: SightInterval, n: u16) -> Option<NaiveDate> {
    let n = u32::from(n.max(1));
    match interval {
        SightInterval::Day | SightInterval::Shift | SightInterval::Hour => d.checked_add_signed(Duration::days(i64::from(n))),
        SightInterval::Week => d.checked_add_signed(Duration::days(7 * i64::from(n))),
        SightInterval::Month | SightInterval::Quarter | SightInterval::Year => {
            let months = match interval {
                SightInterval::Month => n,
                SightInterval::Quarter => 3 * n,
                _ => 12 * n,
            };
            let total = d.year() as i64 * 12 + i64::from(d.month0()) + i64::from(months);
            NaiveDate::from_ymd_opt((total / 12) as i32, (total % 12) as u32 + 1, d.day().min(28))
        }
    }
}

/// The moment after `at` that is `n` hours or `n` shift periods on. Shift periods start at `shift_starts` (hours of the
/// day, ascending; none means one period a day, at midnight).
fn step_within_day(at: NaiveDateTime, interval: SightInterval, n: u16, shift_starts: &[u8]) -> Option<NaiveDateTime> {
    let n = u32::from(n.max(1));
    match interval {
        SightInterval::Hour => at.checked_add_signed(Duration::hours(i64::from(n))),
        _ => {
            let starts: &[u8] = if shift_starts.is_empty() { &[0] } else { shift_starts };
            let mut moment = at;
            for _ in 0..n {
                let hour = moment.hour() as u8;
                moment = match starts.iter().find(|h| **h > hour) {
                    Some(h) => moment.date().and_hms_opt(u32::from(*h), 0, 0)?,
                    None => moment.date().succ_opt()?.and_hms_opt(u32::from(starts[0]), 0, 0)?,
                };
            }
            Some(moment)
        }
    }
}

/// Most vertical sight lines one chart draws (a denser setting draws none rather than a solid block).
pub const MAX_VERTICAL_LINES: usize = 2_000;

/// [`vertical_lines_with`] for a project with no shifts (a Shift period is the day).
#[cfg(any(test, feature = "test-state"))]
pub fn vertical_lines(options: &BarChartOptions, first: NaiveDateTime, days: f32, anchors: &TimescaleAnchors) -> Vec<(i64, bool, LineStyle)> {
    vertical_lines_with(options, first, days, anchors, &[])
}

/// The vertical sight lines inside the chart (`first` and `days` long): minutes from `first`, major or not, and style.
/// A major line takes the place of a minor line at the same moment. Hour lines fall on the hour from the start day's
/// midnight; Shift lines on the shift periods' starts (`shift_starts`, hours of the day).
pub fn vertical_lines_with(options: &BarChartOptions, first: NaiveDateTime, days: f32, anchors: &TimescaleAnchors, shift_starts: &[u8]) -> Vec<(i64, bool, LineStyle)> {
    let end = first + Duration::minutes((days * 1440.) as i64);
    let mut out: Vec<(i64, bool, LineStyle)> = Vec::new();
    for (lines, major) in [(&options.minor_columns, false), (&options.major_columns, true)] {
        let Some(v) = lines else { continue };
        let start = sam_domain::layouts::timescale_day(v.from.trim(), false, anchors).unwrap_or(first.date());
        let mut found = Vec::new();
        if matches!(v.interval, SightInterval::Hour | SightInterval::Shift) {
            // Sub-day periods: from the start day's first period start, n periods at a time.
            let starts: &[u8] = if shift_starts.is_empty() { &[0] } else { shift_starts };
            let open = if v.interval == SightInterval::Hour { 0 } else { u32::from(starts[0]) };
            let mut at = start.and_hms_opt(open, 0, 0);
            // A start far before the chart: jump towards the chart's first day in whole cycles of the cadence rather than
            // walk every hour (n hours; for shifts, the days after which n periods fall on the same start again).
            if let Some(a) = at
                && a < first
            {
                let n = i64::from(v.every.max(1));
                at = if v.interval == SightInterval::Hour {
                    a.checked_add_signed(Duration::hours((first - a).num_hours() / n * n))
                } else {
                    let per_day = starts.len() as i64;
                    let gcd = |mut x: i64, mut y: i64| {
                        while y != 0 {
                            (x, y) = (y, x % y);
                        }
                        x
                    };
                    let cycle = n / gcd(n, per_day).max(1);
                    let skip = (first.date() - a.date()).num_days().max(0) / cycle * cycle;
                    a.checked_add_signed(Duration::days(skip))
                };
            }
            while let Some(moment) = at {
                if moment >= end {
                    break;
                }
                if moment >= first {
                    found.push((moment - first).num_minutes());
                    if found.len() > MAX_VERTICAL_LINES {
                        found.clear();
                        break;
                    }
                }
                at = step_within_day(moment, v.interval, v.every, shift_starts);
            }
        } else {
            let mut at = Some(start);
            while let Some(day) = at {
                let Some(moment) = day.and_hms_opt(0, 0, 0) else { break };
                if moment >= end {
                    break;
                }
                if moment >= first {
                    found.push((moment - first).num_minutes());
                    if found.len() > MAX_VERTICAL_LINES {
                        found.clear();
                        break;
                    }
                }
                at = step(day, v.interval, v.every);
            }
        }
        for m in found {
            out.retain(|(x, _, _)| !(major && *x == m));
            out.push((m, major, v.style));
        }
    }
    out.sort_by_key(|(m, major, _)| (*m, *major));
    out
}

/// The legend's entries: every bar the layout draws, in its Bars list order.
pub fn legend_entries(gantt: &GanttSettings) -> Vec<(sam_domain::layouts::BarKind, sam_domain::layouts::ResolvedBar)> {
    gantt.bar_list().into_iter().filter(|k| gantt.drawn(*k)).map(|k| (k, gantt.resolved(k))).collect()
}

/// One bar's picture in its style, across `rect` (the legend and the Bars list draw it).
pub fn paint_bar_sample(painter: &Painter, rect: egui::Rect, r: &sam_domain::layouts::ResolvedBar) {
    let color = crate::gantt_bars::parse_color(&r.color);
    let c = rect.center();
    let (left, right) = (rect.left() + 6., rect.right() - 6.);
    if let Some((a, b)) = crate::bar_style::middle_extent(r.middle_shape, -5., 5.) {
        crate::bar_style::fill(painter, egui::Rect::from_min_max(Pos2::new(left, c.y + a), Pos2::new(right, c.y + b)), 0., r.pattern, color);
    }
    for (end, x) in [(&r.start, left), (&r.end, right)] {
        if let Some(e) = end.as_ref().filter(|e| e.shape != 0) {
            let ec = e.color.as_deref().map_or(color, crate::gantt_bars::parse_color);
            crate::bar_style::end_shape(painter, Pos2::new(x, c.y), 5., 6., e.shape, ec, e.pattern);
        }
    }
}

/// The standard legend: a box at the bottom left of `area` listing each drawn bar's picture and name in rows that wrap, so no
/// two entries overlap. Returns the box, or None when nothing is drawn or the area is too small.
pub fn paint_legend(painter: &Painter, area: egui::Rect, entries: &[(sam_domain::layouts::BarKind, sam_domain::layouts::ResolvedBar)]) -> Option<egui::Rect> {
    const SAMPLE: f32 = 30.;
    const ROW: f32 = 18.;
    const PAD: f32 = 6.;
    if entries.is_empty() || area.width() < 120. || area.height() < ROW + 2. * PAD {
        return None;
    }
    let font = crate::theme::font(crate::theme::CHART);
    let galleys: Vec<_> = entries.iter().map(|(_, r)| painter.layout_no_wrap(r.name.clone(), font.clone(), crate::theme::INK)).collect();
    let room = area.width() - 2. * PAD;
    // Rows of (entry index, x offset).
    let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
    let mut x = 0.;
    let mut widest: f32 = 0.;
    for (i, g) in galleys.iter().enumerate() {
        let w = SAMPLE + 4. + g.size().x.min(room - SAMPLE - 4.) + 14.;
        if x > 0. && x + w > room {
            rows.push(Vec::new());
            x = 0.;
        }
        rows.last_mut().expect("a row").push((i, x));
        x += w;
        widest = widest.max(x);
    }
    let height = (rows.len() as f32 * ROW + 2. * PAD).min(area.height());
    let frame = egui::Rect::from_min_size(Pos2::new(area.left() + 4., area.bottom() - height - 4.), egui::vec2(widest.min(room) + 2. * PAD, height));
    let clip = painter.with_clip_rect(painter.clip_rect().intersect(frame));
    clip.rect_filled(frame, 3., crate::theme::CANVAS);
    clip.rect_stroke(frame, 3., Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
    for (n, row) in rows.iter().enumerate() {
        let y = frame.top() + PAD + n as f32 * ROW + ROW / 2.;
        for &(i, x) in row {
            let left = frame.left() + PAD + x;
            paint_bar_sample(&clip, egui::Rect::from_center_size(Pos2::new(left + SAMPLE / 2., y), egui::vec2(SAMPLE, 14.)), &entries[i].1);
            let text_left = left + SAMPLE + 4.;
            let text_clip = clip.with_clip_rect(clip.clip_rect().intersect(egui::Rect::from_min_max(Pos2::new(text_left, y - ROW / 2.), Pos2::new(frame.right() - PAD, y + ROW / 2.))));
            text_clip.galley(Pos2::new(text_left, y - galleys[i].size().y / 2.), galleys[i].clone(), crate::theme::INK);
        }
    }
    Some(frame)
}

/// What the progress line knows of one activity row.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProgressInput {
    pub start: Option<NaiveDateTime>,
    pub finish: Option<NaiveDateTime>,
    pub remaining_start: Option<NaiveDateTime>,
    pub baseline: Option<(NaiveDateTime, NaiveDateTime)>,
    /// % Complete as a fraction (0 to 1).
    pub percent: Option<f64>,
    pub finished: bool,
}

/// Where the progress line turns for an activity, or None when it passes the activity at the data date: an activity
/// that has started or should have (its start on or before the data date) and is not finished. By the baseline, the
/// point is the data date moved by how far the current start (or finish) lies before the baseline's; by the activity,
/// it is the point along its bar its % Complete reaches, or where its remaining duration begins.
pub fn progress_point(points: ProgressPoints, a: &ProgressInput, data_date: NaiveDateTime) -> Option<NaiveDateTime> {
    let start = a.start?;
    if a.finished || start > data_date {
        return None;
    }
    match points {
        ProgressPoints::BaselineStart => a.baseline.map(|(b, _)| data_date + (b - start)),
        ProgressPoints::BaselineFinish => {
            let finish = a.finish?;
            a.baseline.map(|(_, b)| data_date + (b - finish))
        }
        ProgressPoints::PercentComplete => {
            let finish = a.finish?;
            let pct = a.percent?.clamp(0., 1.);
            Some(start + Duration::minutes(((finish - start).num_minutes() as f64 * pct).round() as i64))
        }
        ProgressPoints::RemainingDuration => a.remaining_start.or(Some(data_date)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }
    fn anchors() -> TimescaleAnchors {
        TimescaleAnchors {
            project_start: NaiveDate::from_ymd_opt(2026, 11, 2),
            project_finish: NaiveDate::from_ymd_opt(2027, 3, 31),
            data_date: NaiveDate::from_ymd_opt(2026, 12, 1),
            today: NaiveDate::from_ymd_opt(2026, 11, 21).unwrap(),
            week_start: chrono::Weekday::Sun,
        }
    }

    #[test]
    fn vertical_lines_step_from_their_start_and_a_major_line_replaces_a_minor_one() {
        let mut o = BarChartOptions::default(); // minor every 1 month from PS, dotted
        let first = at("2026-11-01 00:00");
        let lines = vertical_lines(&o, first, 120., &anchors());
        let days: Vec<i64> = lines.iter().map(|(m, _, _)| m / 1440).collect();
        // From PS, every month:, 2 Dec, 2 Jan, 2 Feb (1 Mar is past 120 days).
        assert_eq!(days, [1, 31, 62, 93]);
        assert!(lines.iter().all(|(_, major, style)| !major && *style == LineStyle::Dot), "{lines:?}");
        o.major_columns = Some(VerticalLines { every: 1, interval: SightInterval::Quarter, style: LineStyle::Dash, from: "2026-11-02".into() });
        let lines = vertical_lines(&o, first, 120., &anchors());
        assert_eq!(lines.len(), 4, "2 Nov and 2 Feb are major, not drawn twice");
        assert_eq!(lines.iter().filter(|l| l.1).map(|l| l.0 / 1440).collect::<Vec<_>>(), [1, 93]);
        o.minor_columns = Some(VerticalLines { every: 1, interval: SightInterval::Day, style: LineStyle::Dot, from: "PS".into() });
        assert!(vertical_lines(&o, first, 36_000., &anchors()).iter().all(|l| l.1), "too dense minor lines are not drawn");
    }

    #[test]
    fn hour_shift_and_year_lines_follow_reference_periods() {
        let first = at("2026-11-02 00:00");
        let mut o = BarChartOptions::default();
        o.minor_columns = Some(VerticalLines { every: 6, interval: SightInterval::Hour, style: LineStyle::Dot, from: "PS".into() });
        // Every six hours over two days (PS): 00, 06, 12, 18 each day.
        let hours: Vec<i64> = vertical_lines(&o, first, 2., &anchors()).iter().map(|l| l.0 / 60).collect();
        assert_eq!(hours, [0, 6, 12, 18, 24, 30, 36, 42]);
        // Shifts starting at 06:00 and 14:00 and 22:00: every shift period.
        o.minor_columns = Some(VerticalLines { every: 1, interval: SightInterval::Shift, style: LineStyle::Solid, from: "PS".into() });
        let shifts: Vec<i64> = vertical_lines_with(&o, first, 2., &anchors(), &[6, 14, 22]).iter().map(|l| l.0 / 60).collect();
        assert_eq!(shifts, [6, 14, 22, 30, 38, 46]);
        // Every second shift keeps its cadence across midnight.
        o.minor_columns.as_mut().unwrap().every = 2;
        let every_other: Vec<i64> = vertical_lines_with(&o, first, 2., &anchors(), &[6, 14, 22]).iter().map(|l| l.0 / 60).collect();
        assert_eq!(every_other, [6, 22, 38]);
        // With no shifts a shift is the day.
        let days: Vec<i64> = vertical_lines(&o, first, 6., &anchors()).iter().map(|l| l.0 / 1440).collect();
        assert_eq!(days, [0, 2, 4]);
        // A started-long-ago hour cadence stays on its phase.
        o.minor_columns = Some(VerticalLines { every: 5, interval: SightInterval::Hour, style: LineStyle::Solid, from: "2026-10-01".into() });
        let lines = vertical_lines(&o, first, 1., &anchors());
        let back = (first - at("2026-10-01 00:00")).num_hours();
        assert!(lines.iter().all(|l| (back + l.0 / 60) % 5 == 0), "{lines:?}");
        // Year major lines.
        o.minor_columns = None;
        o.major_columns = Some(VerticalLines { every: 1, interval: SightInterval::Year, style: LineStyle::Solid, from: "2027-01-01".into() });
        let years: Vec<i64> = vertical_lines(&o, first, 700., &anchors()).iter().map(|l| l.0 / 1440).collect();
        assert_eq!(years, [(at("2027-01-01 00:00") - first).num_days(), (at("2028-01-01 00:00") - first).num_days()]);
    }

    #[test]
    fn the_legend_lists_the_drawn_bars_in_list_order() {
        let mut g = GanttSettings::default();
        let names: Vec<String> = legend_entries(&g).into_iter().map(|(_, r)| r.name).collect();
        assert_eq!(names, ["Actual Work", "Remaining Work", "Critical Remaining Work", "Remaining Level of Effort", "Milestone", "Summary"]);
        g.bars.entry(sam_domain::layouts::BarKind::Baseline).or_default().show = Some(true);
        g.bars.entry(sam_domain::layouts::BarKind::Planned).or_default().name = Some("Remaining Work".into());
        g.order = vec![sam_domain::layouts::BarKind::Planned, sam_domain::layouts::BarKind::Baseline];
        let names: Vec<String> = legend_entries(&g).into_iter().map(|(_, r)| r.name).collect();
        // The standard name for the baseline bar, as the Bars list shows it.
        assert_eq!(names, ["Remaining Work", "Primary Baseline"]);
    }

    #[test]
    fn progress_points_follow_reference_four_choices() {
        let dd = at("2026-12-01 08:00");
        let a = ProgressInput {
            start: Some(at("2026-11-20 08:00")),
            finish: Some(at("2026-12-10 17:00")),
            remaining_start: Some(at("2026-12-01 08:00")),
            baseline: Some((at("2026-11-18 08:00"), at("2026-12-08 17:00"))),
            percent: Some(0.5),
            finished: false,
        };
        // Started two days after its baseline start: the line bends two days left of the data date.
        assert_eq!(progress_point(ProgressPoints::BaselineStart, &a, dd), Some(at("2026-11-29 08:00")));
        assert_eq!(progress_point(ProgressPoints::BaselineFinish, &a, dd), Some(at("2026-11-29 08:00")));
        let half = at("2026-11-20 08:00") + (at("2026-12-10 17:00") - at("2026-11-20 08:00")) / 2;
        assert_eq!(progress_point(ProgressPoints::PercentComplete, &a, dd), Some(half));
        assert_eq!(progress_point(ProgressPoints::RemainingDuration, &a, dd), Some(dd));
        // Not started yet, finished, or with no baseline: the line passes at the data date.
        let later = ProgressInput { start: Some(at("2026-12-05 08:00")), ..a };
        assert_eq!(progress_point(ProgressPoints::BaselineFinish, &later, dd), None);
        assert_eq!(progress_point(ProgressPoints::BaselineFinish, &ProgressInput { finished: true, ..a }, dd), None);
        assert_eq!(progress_point(ProgressPoints::BaselineStart, &ProgressInput { baseline: None, ..a }, dd), None);
    }

}
