//! The rows a layout's report shows, built the way the Activities view and File > Print draw them. The desktop and the
//! browser build both call these, so a layout reads the same in either.
use crate::gantt;

/// Drops group rows that no longer have an activity under them.
pub fn drop_empty_groups(rows: &mut Vec<gantt::Row>) {
    let keep: Vec<bool> = (0..rows.len()).map(|i| {
        if !rows[i].group { return true; }
        let depth = rows[i].depth;
        rows[i + 1..].iter().take_while(|r| r.depth > depth).any(|r| !r.group)
    }).collect();
    let mut it = keep.into_iter();
    rows.retain(|_| it.next().unwrap_or(true));
}

/// The rows a layout's report shows, built the way the Activities view builds them and File > Print draws them: the layout's
/// rows and bands, Hide if empty, Show Summaries Only, the Gantt baselines, the % Complete progress points and the chart's
/// sources. One function for the screen (`App::refresh_layout`) and for printing a named layout (the Submission Pack), so
/// the two cannot differ. What only the screen holds (Check Schedule filter, collapsed bands, Find, the critical path
/// view) is applied by `refresh_layout` after this.
pub fn rows_for_report(source: &gantt::Rows, report: &sam_commands::ActivityReport, session: &sam_commands::Session) -> gantt::Rows {
    let mut rows = gantt::layout_rows(source, report);
    // Group and Sort > Group By Options > Hide if empty (r17): bands with no activity under them are left out.
    if report.layout.group_display.hide_empty && report.layout.is_grouped() {
        drop_empty_groups(&mut rows.items);
    }
    // Group and Sort > Show Summaries Only (r17): the bands alone, no activity rows.
    if report.layout.group_display.summaries_only && report.layout.is_grouped() && !report.layout.group_display.hide_group_totals {
        rows.items.retain(|row| row.group);
    }
    crate::gantt_bars::fill_baselines(&mut rows, &report.layout.gantt, session);
    // The progress line's % Complete points: each activity's % Complete by its type.
    let options = &report.layout.gantt.options;
    if options.progress_line && options.progress_points == sam_domain::layouts::ProgressPoints::PercentComplete {
        rows.percent = session.document().input.activities.iter()
.filter_map(|a| {
                let pct = sam_domain::percent_complete::activity_percent(a).ok().flatten()?.parse::<f64>().ok()?;
                Some((a.id.clone(), pct / 100.))
            })
.collect();
    }
    let gantt = report.layout.gantt.clone();
    fill_chart_sources(&mut rows, &gantt, session);
    rows
}

/// Each activity's resources in words, with how much of each: "Crew[50%], Concrete[20 m3]".
fn fill_resources(rows: &mut gantt::Rows, doc: &sam_domain::workspace::ProjectDocument) {
    let shown = sam_commands::resource_copy::view_document(doc);
    let resources = sam_commands::typed_resources::Resources::of(&shown);
    rows.resources = shown.input.activities.iter().map(|a| (a.id.clone(), resources.written(a))).filter(|(_, text)| !text.is_empty()).collect();
}

/// What the chart reads from the project for the layout's settings: the progress line's baseline
/// (Project or Primary), the notes of a bar's notebook topic, the Shift Calendar's periods and the Financial Period
/// Calendar's periods. Each is read only when the layout uses it.
pub fn fill_chart_sources(rows: &mut gantt::Rows, gantt: &sam_domain::layouts::GanttSettings, session: &sam_commands::Session) {
    use sam_domain::layouts::{BarKind, BarLabel, LowerTier, ProgressBaseline, SightInterval};
    let doc = session.document();
    let o = &gantt.options;
    if o.progress_line {
        rows.progress_baselines = if o.progress_baseline == ProgressBaseline::Project && !rows.baselines.is_empty() {
            rows.baselines.clone()
        } else {
            crate::gantt_bars::baseline_dates_for(session, o.progress_baseline.slot()).unwrap_or_default()
        };
    }
    let topics: std::collections::BTreeSet<String> = BarKind::ALL.into_iter().filter_map(|k| gantt.resolved(k).notebook).collect();
    if !topics.is_empty() {
        rows.notes = doc
.activity_notes
.iter()
.filter_map(|v| sam_domain::activity_notebook::read_record(v).ok())
.filter(|n| topics.contains(&n.topic))
.map(|n| ((n.activity_id, n.topic), n.text))
.collect();
    }
    // A bar with its resources beside it, as they stand in the Resources column of a project from Microsoft Project: "Crew[50%]".
    if BarKind::ALL.into_iter().chain(BarKind::EXTRA).map(|k| gantt.resolved(k)).any(|b| b.label == BarLabel::Resources || b.extra_labels.iter().any(|l| l.field == BarLabel::Resources)) {
        fill_resources(rows, doc);
    }
    if gantt.task_bars {
        rows.done = doc.input.activities.iter().map(|a| (a.id.clone(), sam_commands::duration_done(a))).filter(|(_, done)| *done > 0.).collect();
        // A deadline is a Finish On or Before with its date (exchange msp_xml).
        rows.deadlines = doc.input.activities.iter().flat_map(|a| a.constraints.iter().filter_map(|c| {
            (c.get("kind")?.as_str()? == "sam_finish_on_or_before_v1").then(|| Some((a.id.clone(), c.get("date")?.as_str()?.to_owned())))?
        })).collect();
    }
    let scale = &gantt.timescale;
    let lower = scale.tiers.map(|t| t.lower());
    let shift_lines = [&o.major_columns, &o.minor_columns].into_iter().flatten().any(|v| v.interval == SightInterval::Shift);
    if lower == Some(LowerTier::Shift) || shift_lines {
        let shifts = sam_domain::shifts::catalog(doc);
        let chosen = scale.shift_calendar.as_ref().and_then(|id| shifts.iter().find(|s| &s.id == id)).or(shifts.first());
        rows.tick_sources.shift_starts = chosen.map(|s| s.period_starts.clone()).unwrap_or_default();
    }
    if lower == Some(LowerTier::FinancialPeriod) {
        use sam_domain::finance::Record;
        let records = sam_domain::finance::read(doc).unwrap_or_default();
        let calendars: Vec<&str> = records.iter().filter_map(|r| if let Record::Calendar { id, .. } = r { Some(id.as_str()) } else { None }).collect();
        let calendar = scale.financial_calendar.as_deref().filter(|id| calendars.contains(id)).or(calendars.first().copied());
        let mut periods: Vec<(chrono::NaiveDate, chrono::NaiveDate, String)> = records
.iter()
.filter_map(|r| match r {
                Record::Period { calendar_id, name, start, end, .. } if Some(calendar_id.as_str()) == calendar => {
                    Some((sam_domain::finance::date(start).ok()?, sam_domain::finance::date(end).ok()?, name.clone()))
                }
                _ => None,
            })
.collect();
        periods.sort();
        rows.tick_sources.periods = periods;
    }
    if scale.ordinal {
        let calendar = scale.ordinal_calendar.as_deref().and_then(|id| doc.input.calendars().find(|c| c.id == id)).unwrap_or(&doc.input.calendar);
        rows.tick_sources.work_weekdays = calendar.working_weekdays.clone();
        // The 25.12 release's Ordinal Start (PS by default: the project's start) and Ordinal Date Interval (Month by default).
        let day = |text: &str| chrono::NaiveDate::parse_from_str(text.get(..10).unwrap_or(""), "%Y-%m-%d").ok();
        let anchors = sam_domain::layouts::TimescaleAnchors {
            project_start: day(&doc.input.project.planned_start),
            project_finish: rows.items.iter().filter_map(|r| day(&r.finish)).max(),
            data_date: day(&doc.input.project.data_date),
            today: crate::date_picker::local_today(),
            week_start: crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week()),
        };
        rows.tick_sources.ordinal_origin = scale.ordinal_start_with(&anchors);
        rows.tick_sources.ordinal_unit = scale.ordinal_interval().interval();
    }
    if lower == Some(LowerTier::Shift) || lower == Some(LowerTier::Hour) {
        rows.tick_sources.twelve_hour = crate::rate_display::date_format().is_some_and(|d| !d.clock_24_hour);
    }
}


/// Folds the grouping bands in `collapsed_groups`: the rows under a collapsed band are taken out of the list and kept with
/// the band for the layout's Show bar when collapsed.
pub fn collapse_bands(rows: &mut gantt::Rows, collapsed_groups: &std::collections::BTreeSet<String>) {
    let mut hidden: Option<(usize, String)> = None;
    let mut collapsed: std::collections::BTreeMap<String, Vec<gantt::Row>> = std::collections::BTreeMap::new();
    rows.items.retain(|row| {
        if hidden.as_ref().is_some_and(|(depth, _)| row.depth <= *depth) { hidden = None; }
        if let Some((_, band)) = &hidden {
            collapsed.entry(band.clone()).or_default().push(row.clone());
            return false;
        }
        if row.group && collapsed_groups.contains(&row.id) { hidden = Some((row.depth, row.id.clone())); }
        true
    });
    rows.collapsed = collapsed;
}

/// What the Activities window says when no activity is shown: which filter or Find hides them all, in words.
pub fn empty_message(report: &sam_commands::ActivityReport) -> String {
    // r17: a project with activities that a filter hides all of says so, by the filter's
    // name, never "No activities in this project"; Longest Path says it is known only once the project is scheduled.
    let named: Vec<String> = report.layout.selection.keys.iter().map(|k| filter_caption(&report.layout, k)).collect();
    let filtered = !report.layout.filter.is_empty() || !named.is_empty() || report.layout.active_filter.is_some();
    let find = !report.quick_find.is_empty();
    if report.total_activity_count == 0 {
        return "No activities in this project.".into();
    }
    let what = if named.is_empty() { "the layout filter".to_owned() } else { format!("the filter {}", named.join(", ")) };
    let mut said = match (filtered, find) {
        (true, true) => format!("No activities match {what} and Find."),
        (true, false) => format!("No activities match {what}."),
        (false, true) => "No activities match Find.".to_owned(),
        (false, false) => "No activities to show.".to_owned(),
    };
    let longest = report.layout.selection.keys.iter().any(|k| k == sam_domain::layouts::LONGEST_PATH_FILTER_KEY);
    if longest && report.calculation.is_none() {
        said.push_str(" Longest Path is known once the project is scheduled: press F9 (Tools > Schedule).");
    }
    said
}

/// A filter's name as the reference shows it: a Default filter's own name ("Longest Path"), else the layout's filter name.
pub fn filter_caption(layout: &sam_domain::layouts::ActivityLayout, key: &str) -> String {
    sam_domain::layouts::default_filter(key).map_or_else(|| key.trim_start_matches('\u{001f}').to_owned(), |(name, _)| name.to_owned())
}
