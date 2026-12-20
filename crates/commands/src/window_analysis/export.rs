//! Exports of a Window Analysis report: JSON (the report itself), one HTML page (window table, the step chart drawn as
//! inline SVG to scale, per-window detail) and XLSX (one sheet per section). PDF is the desktop's print pipeline.
use super::measure::parse_day;
use super::report::*;
use crate::Result;
use sam_exchange::xlsx_table::{SheetData, workbook_sheets};
use std::fmt::Write as _;
use std::path::Path;

/// The report as JSON: the same data the command line and the agent operation return.
pub fn to_json(report: &Report) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(report).map_err(|e| e.to_string())
}

/// Write the report to a new file; the format follows the extension (.json,.html,.xlsx). Never overwrites.
pub fn write(report: &Report, path: &Path) -> Result<()> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "json" => to_json(report)?,
        "html" | "htm" => to_html(report).into_bytes(),
        "xlsx" => to_xlsx(report)?,
        _ => return Err(format!("{}: choose a file ending in .json, .html or .xlsx (the PDF report is made by the desktop).", path.display())),
    };
    crate::write_new(path, &bytes)
}

fn days(a: &Amount) -> String {
    if a.days.fract() == 0.0 { format!("{:+}d", a.days as i64) } else { format!("{:+.2}d", a.days) }
}
fn opt_days(a: &Option<Amount>) -> String {
    a.as_ref().map(days).unwrap_or_default()
}
fn span(s: &Option<Span>) -> String {
    s.as_ref().map(|s| if s.days.fract() == 0.0 { format!("{}d", s.days as i64) } else { format!("{:.2}d", s.days) }).unwrap_or_default()
}
fn text(v: &Option<String>) -> String {
    v.clone().unwrap_or_default()
}
fn yes_no(v: bool) -> &'static str {
    if v { "Yes" } else { "No" }
}
fn result_word(r: ProgressResult) -> &'static str {
    match r {
        ProgressResult::OnPlan => "On plan",
        ProgressResult::Behind => "Behind",
        ProgressResult::Early => "Early",
        ProgressResult::NotStarted => "Not started",
        ProgressResult::Removed => "Removed",
    }
}
fn check_word(r: CheckResult) -> &'static str {
    match r {
        CheckResult::Pass => "OK",
        CheckResult::Warning => "Warning",
        CheckResult::Difference => "Difference",
        CheckResult::NotChecked => "Not checked",
        CheckResult::Error => "Error",
    }
}
fn kind_word(k: RevisionKind) -> &'static str {
    match k {
        RevisionKind::ActivityAdded => "Added",
        RevisionKind::ActivityDeleted => "Deleted",
        RevisionKind::Duration => "Duration",
        RevisionKind::Relationship => "Relationship",
        RevisionKind::Lag => "Lag",
        RevisionKind::Constraint => "Constraint",
        RevisionKind::Calendar => "Calendar",
        RevisionKind::Wbs => "WBS",
        RevisionKind::ActivityType => "Activity type",
        RevisionKind::Settings => "Schedule options",
        RevisionKind::Other => "Other",
    }
}
fn source_text(s: &Source) -> String {
    match s {
        Source::File { path } => path.clone(),
        Source::Revision { project_id, revision } => format!("Workspace project {project_id}, revision {}", revision.map_or("current".to_owned(), |r| r.to_string())),
        Source::Baseline { project_id, baseline_id } => format!("Workspace project {project_id}, baseline {baseline_id}"),
    }
}

// ---------- XLSX ----------

fn sheet(name: &str, headers: &[&str], rows: Vec<Vec<String>>) -> SheetData {
    SheetData { name: name.to_owned(), headers: headers.iter().map(|h| (*h).to_owned()).collect(), rows }
}

pub fn to_xlsx(r: &Report) -> Result<Vec<u8>> {
    let s = &r.summary;
    let mut sheets = vec![];
    let mut summary = vec![
        vec!["Analysis".into(), r.name.clone()],
        vec!["Project".into(), format!("{} {}", r.project_id, r.project_name)],
        vec!["Updates".into(), s.updates.to_string()],
        vec!["Windows".into(), s.windows.to_string()],
        vec!["First forecast finish".into(), text(&s.first_finish)],
        vec!["Last forecast finish".into(), text(&s.last_finish)],
        vec!["Movement".into(), opt_days(&s.total_movement)],
        vec!["From progress".into(), opt_days(&s.total_progress_effect)],
        vec!["From revisions".into(), opt_days(&s.total_revision_effect)],
        vec!["Windows where the path moved".into(), s.path_moved_in.join(", ")],
        vec!["Warnings".into(), s.warnings.to_string()],
        vec!["Differences against the files".into(), s.differences.to_string()],
    ];
    for n in &r.notes {
        summary.push(vec!["Note".into(), n.clone()]);
    }
    sheets.push(sheet("Summary", &["Item", "Value"], summary));
    sheets.push(sheet(
        "Windows",
        &["Window", "From update", "To update", "From data date", "To data date", "Calendar", "Finish at start", "Finish at end", "Moved", "Cumulative", "Half-step finish", "Progress effect", "Revision effect", "Split adds up", "Driving activity", "Path moved", "Cause code", "Analyst note", "Problems"],
        r.windows
.iter()
.map(|w| {
                vec![
                    w.id.clone(), w.from_update.clone(), w.to_update.clone(), w.from_data_date.clone(), w.to_data_date.clone(), w.calendar.id.clone(),
                    text(&w.finish_at_start), text(&w.finish_at_end), opt_days(&w.movement), opt_days(&w.cumulative), text(&w.half_step_finish),
                    opt_days(&w.progress_effect), opt_days(&w.revision_effect), w.split_adds_up.map(|v| yes_no(v).to_owned()).unwrap_or_default(),
                    w.driving_activity.as_ref().map(|d| format!("{} {}", d.id, d.name)).unwrap_or_default(), yes_no(w.path_moved).into(),
                    w.note.as_ref().map(|n| n.code.clone()).unwrap_or_default(), w.note.as_ref().map(|n| n.text.clone()).unwrap_or_default(), w.problems.join(" "),
                ]
            })
.collect(),
));
    let mut path_rows = vec![];
    for w in &r.windows {
        for (which, rows) in [("Start", &w.driving_path_start), ("End", &w.driving_path_end), ("Near", &w.near_path)] {
            for p in rows {
                path_rows.push(vec![w.id.clone(), which.into(), p.id.clone(), p.name.clone(), yes_no(p.on_path_at_start).into(), yes_no(p.on_path_at_end).into(), text(&p.finish_at_start), text(&p.finish_at_end), opt_days(&p.moved), span(&p.total_float_at_start), span(&p.total_float_at_end), p.why.clone()]);
            }
        }
    }
    sheets.push(sheet("Driving path", &["Window", "List", "Activity ID", "Activity Name", "On path at start", "On path at end", "Finish at start", "Finish at end", "Moved", "Total float at start", "Total float at end", "Why it moved"], path_rows));
    let mut rows = vec![];
    for w in &r.windows {
        for p in &w.progress {
            rows.push(vec![w.id.clone(), p.id.clone(), p.name.clone(), text(&p.planned_start), text(&p.planned_finish), format!("{}%", p.planned_percent), text(&p.actual_start), text(&p.actual_finish), format!("{}%", p.percent_complete), result_word(p.result).into(), yes_no(p.on_path).into(), opt_days(&p.finish_movement)]);
        }
    }
    sheets.push(sheet("Progress", &["Window", "Activity ID", "Activity Name", "Planned start", "Planned finish", "Planned by the later data date", "Actual start", "Actual finish", "% complete", "Result", "On path", "Finish movement"], rows));
    let mut rows = vec![];
    for w in &r.windows {
        for v in &w.revisions {
            rows.push(vec![w.id.clone(), kind_word(v.kind).into(), v.activity_id.clone(), v.name.clone(), text(&v.related_activity_id), text(&v.field), text(&v.in_start), text(&v.in_end), yes_no(v.on_path).into(), opt_days(&v.effect)]);
        }
    }
    sheets.push(sheet("Revisions", &["Window", "Change", "Activity ID", "Activity Name", "Related activity", "Field", "In the earlier update", "In the later update", "On path", "Effect on the finish"], rows));
    let mut rows = vec![];
    for w in &r.windows {
        for h in &w.schedules {
            rows.push(vec![w.id.clone(), h.name.clone(), h.data_date.clone(), h.logic_from.clone(), h.progress_from.clone(), text(&h.finish), h.left_out_added.to_string(), h.kept_deleted.to_string(), h.progress_applied.to_string()]);
        }
    }
    sheets.push(sheet("Half-step", &["Window", "Schedule", "Data date", "Logic and durations", "Progress", "Finish", "Added activities left out", "Deleted activities kept", "Activities that took progress"], rows));
    let mut rows = vec![];
    for u in &r.updates {
        for c in &u.checks {
            rows.push(vec![u.label.clone(), c.title.clone(), check_word(c.result).into(), c.what.clone(), c.activities.join(", ")]);
        }
    }
    sheets.push(sheet("Checks", &["Update", "Check", "Result", "What was found", "Activities"], rows));
    let mut rows = vec![];
    for u in &r.updates {
        rows.push(vec![u.label.clone(), u.data_date.clone(), source_text(&u.source), u.source_sha256.clone(), u.source_bytes.to_string(), u.activity_count.to_string(), text(&u.sam_finish), text(&u.file_finish), yes_no(u.included).into(), text(&u.left_out_reason), u.calendar.id.clone(), u.options.critical_method.clone(), u.options.progress_mode.clone()]);
    }
    sheets.push(sheet("Updates", &["Update", "Data date", "Source", "SHA-256", "Bytes", "Activities", "SAM finish", "File's own finish", "Included", "Reason left out", "Calendar", "Critical method", "Progress mode"], rows));
    sheets.push(sheet(
        "Settings",
        &["Setting", "Value"],
        vec![
            vec!["Basis".into(), format!("{:?}", r.settings.basis)],
            vec!["Unit".into(), format!("{:?}", r.settings.unit)],
            vec!["Calendar".into(), r.settings.calendar.clone().unwrap_or_else(|| "Project default".into())],
            vec!["Half-step".into(), yes_no(r.settings.half_step).into()],
            vec!["Near the path within (days)".into(), r.settings.near_days.to_string()],
            vec!["Measured milestones".into(), r.settings.milestones.join(", ")],
            vec!["Windows".into(), r.settings.windows.clone()],
        ],
));
    workbook_sheets(&sheets)
}

// ---------- HTML ----------

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn table(out: &mut String, headers: &[&str], rows: &[Vec<String>]) {
    out.push_str("<table><thead><tr>");
    for h in headers {
        let _ = write!(out, "<th>{}</th>", esc(h));
    }
    out.push_str("</tr></thead><tbody>");
    for r in rows {
        out.push_str("<tr>");
        for c in r {
            let _ = write!(out, "<td>{}</td>", esc(c));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
}

/// The forecast-finish step chart as an inline SVG drawn to scale: data dates across, forecast finish up (later is
/// higher); each window's rise is drawn in two parts, the progress effect then the revision effect.
pub fn chart_svg(r: &Report) -> String {
    let points: Vec<(i64, i64)> = r
.windows
.iter()
.flat_map(|w| [(&w.from_data_date, &w.finish_at_start), (&w.to_data_date, &w.finish_at_end)])
.filter_map(|(d, f)| Some((parse_day(d).ok()?.num_days_from_ce() as i64, parse_day(f.as_ref()?).ok()?.num_days_from_ce() as i64)))
.collect();
    if points.len() < 2 {
        return String::new();
    }
    let (x0, x1) = (points.iter().map(|p| p.0).min().unwrap_or(0), points.iter().map(|p| p.0).max().unwrap_or(1));
    let halves: Vec<i64> = r.windows.iter().filter_map(|w| parse_day(w.half_step_finish.as_ref()?).ok().map(|d| d.num_days_from_ce() as i64)).collect();
    let (y0, y1) = (points.iter().map(|p| p.1).chain(halves.iter().copied()).min().unwrap_or(0) - 3, points.iter().map(|p| p.1).chain(halves.iter().copied()).max().unwrap_or(1) + 3);
    let (w, h, left, right, top, bottom) = (900.0, 320.0, 70.0, 20.0, 20.0, 40.0);
    let x = |d: i64| left + (d - x0) as f64 / ((x1 - x0).max(1)) as f64 * (w - left - right);
    let y = |d: i64| h - bottom - (d - y0) as f64 / ((y1 - y0).max(1)) as f64 * (h - top - bottom);
    let mut s = String::new();
    let _ = write!(s, "<svg viewBox=\"0 0 {w} {h}\" width=\"100%\" role=\"img\" aria-label=\"Forecast finish by update\">");
    let _ = write!(s, "<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>");
    let _ = write!(s, "<line x1=\"{left}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#888\"/>", h - bottom, w - right, h - bottom);
    let _ = write!(s, "<line x1=\"{left}\" y1=\"{top}\" x2=\"{left}\" y2=\"{}\" stroke=\"#888\"/>", h - bottom);
    for w_ in &r.windows {
        let (Ok(da), Ok(db)) = (parse_day(&w_.from_data_date), parse_day(&w_.to_data_date)) else { continue };
        let (da, db) = (da.num_days_from_ce() as i64, db.num_days_from_ce() as i64);
        let (Some(fa), Some(fb)) = (w_.finish_at_start.as_deref().and_then(|d| parse_day(d).ok()), w_.finish_at_end.as_deref().and_then(|d| parse_day(d).ok())) else { continue };
        let (fa, fb) = (fa.num_days_from_ce() as i64, fb.num_days_from_ce() as i64);
        let half = w_.half_step_finish.as_deref().and_then(|d| parse_day(d).ok()).map_or(fa, |d| d.num_days_from_ce() as i64);
        // The finish holds until the next update, then steps: progress part, then revision part.
        let _ = write!(s, "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#333\" stroke-width=\"2\"/>", x(da), y(fa), x(db), y(fa));
        let _ = write!(s, "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#c0392b\" stroke-width=\"4\"/>", x(db), y(fa), x(db), y(half));
        let _ = write!(s, "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#2471a3\" stroke-width=\"4\"/>", x(db), y(half), x(db), y(fb));
        let _ = write!(s, "<text x=\"{:.1}\" y=\"{}\" font-size=\"11\" text-anchor=\"middle\">{}</text>", (x(da) + x(db)) / 2.0, h - bottom + 16.0, esc(&w_.id));
        let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" text-anchor=\"end\">{}</text>", left - 4.0, y(fa) + 3.0, esc(w_.finish_at_start.as_deref().and_then(|d| d.get(..10)).unwrap_or("")));
    }
    if let Some(last) = r.windows.last()
        && let Some(f) = last.finish_at_end.as_deref().and_then(|d| parse_day(d).ok())
    {
        let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" text-anchor=\"end\">{}</text>", left - 4.0, y(f.num_days_from_ce() as i64) + 3.0, esc(last.finish_at_end.as_deref().and_then(|d| d.get(..10)).unwrap_or("")));
    }
    let _ = write!(s, "<text x=\"{left}\" y=\"{}\" font-size=\"11\" fill=\"#c0392b\">Progress effect</text><text x=\"{}\" y=\"{}\" font-size=\"11\" fill=\"#2471a3\">Revision effect</text>", h - 6.0, left + 110.0, h - 6.0);
    s.push_str("</svg>");
    s
}

use chrono::Datelike;

pub fn to_html(r: &Report) -> String {
    let mut o = String::new();
    let title = if r.name.is_empty() { format!("Window Analysis: {}", r.project_name) } else { format!("Window Analysis: {}", r.name) };
    let _ = write!(
        o,
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><style>body{{font-family:Segoe UI,Arial,sans-serif;margin:24px;color:#1b1b1b}}table{{border-collapse:collapse;margin:8px 0 18px;font-size:13px}}th,td{{border:1px solid #bbb;padding:3px 7px;text-align:left}}th{{background:#e8ecf1}}h1{{font-size:22px}}h2{{font-size:17px;margin-top:26px}}h3{{font-size:14px}}.note{{color:#444;font-size:13px}}</style></head><body><h1>{}</h1>",
        esc(&title),
        esc(&title)
);
    let s = &r.summary;
    let _ = write!(
        o,
        "<p>{} {} &middot; {}, {} &middot; counted in {}</p>",
        esc(&r.project_id),
        esc(&r.project_name),
        super::counted(s.updates, "update", "updates"),
        super::counted(s.windows, "window", "windows"),
        match r.settings.unit {
            Unit::WorkingDays => "working days",
            Unit::CalendarDays => "calendar days",
        }
);
    let _ = write!(
        o,
        "<h2>Summary</h2><p>The forecast finish moved {} ({} calendar days) from {} to {}: {} from progress and {} from revisions. Driving path moved in: {}.</p>",
        esc(&opt_days(&s.total_movement)),
        s.total_movement.as_ref().map_or(0, |m| m.calendar_days),
        esc(&text(&s.first_finish)),
        esc(&text(&s.last_finish)),
        esc(&opt_days(&s.total_progress_effect)),
        esc(&opt_days(&s.total_revision_effect)),
        if s.path_moved_in.is_empty() { "none".to_owned() } else { esc(&s.path_moved_in.join(", ")) }
);
    o.push_str("<h2>Windows</h2>");
    table(
        &mut o,
        &["Window", "From update", "To update", "Finish at start", "Finish at end", "Moved", "Total", "Progress", "Revisions", "Driving activity", "Path moved"],
        &r.windows
.iter()
.map(|w| {
                vec![
                    w.id.clone(), w.from_update.clone(), w.to_update.clone(), text(&w.finish_at_start), text(&w.finish_at_end), opt_days(&w.movement), opt_days(&w.cumulative), opt_days(&w.progress_effect), opt_days(&w.revision_effect),
                    w.driving_activity.as_ref().map(|d| format!("{} {}", d.id, d.name)).unwrap_or_default(), yes_no(w.path_moved).into(),
                ]
            })
.collect::<Vec<_>>(),
);
    o.push_str("<h2>Forecast finish by update</h2>");
    o.push_str(&chart_svg(r));
    o.push_str("<h2>Updates</h2>");
    table(
        &mut o,
        &["Update", "Data date", "Source", "SHA-256", "SAM finish", "File's own finish", "Warnings", "Included"],
        &r.updates.iter().map(|u| vec![u.label.clone(), u.data_date.clone(), source_text(&u.source), u.source_sha256.clone(), text(&u.sam_finish), text(&u.file_finish), u.warnings.to_string(), if u.included { "Yes".into() } else { format!("No: {}", text(&u.left_out_reason)) }]).collect::<Vec<_>>(),
);
    o.push_str("<h2>Update checks</h2>");
    let mut rows = vec![];
    for u in &r.updates {
        for c in u.checks.iter().filter(|c| !matches!(c.result, CheckResult::Pass)) {
            rows.push(vec![u.label.clone(), c.title.clone(), check_word(c.result).into(), c.what.clone()]);
        }
    }
    table(&mut o, &["Update", "Check", "Result", "What was found"], &rows);
    o.push_str("<h2>Each window</h2>");
    for w in &r.windows {
        let _ = write!(o, "<h3>{} &middot; {} ({}) to {} ({}): moved {}", esc(&w.id), esc(&w.from_update), esc(w.from_data_date.get(..10).unwrap_or("")), esc(&w.to_update), esc(w.to_data_date.get(..10).unwrap_or("")), esc(&opt_days(&w.movement)));
        if w.progress_effect.is_some() {
            let _ = write!(o, " (progress {}, revisions {})", esc(&opt_days(&w.progress_effect)), esc(&opt_days(&w.revision_effect)));
        }
        o.push_str("</h3>");
        for p in &w.problems {
            let _ = write!(o, "<p class=\"note\">{}</p>", esc(p));
        }
        if let Some(n) = &w.note {
            let _ = write!(o, "<p class=\"note\">Analyst: {} {}</p>", esc(&n.code), esc(&n.text));
        }
        if let Some(d) = &w.driving_activity {
            let _ = write!(o, "<p>Driving activity: {} {} introduced {} (its own move {}, inherited {}).</p>", esc(&d.id), esc(&d.name), esc(&days(&d.introduced)), esc(&days(&d.moved)), esc(&days(&d.inherited)));
        }
        if w.path_moved {
            let _ = write!(o, "<p>The driving path moved: {}</p>", esc(w.path_moved_reason.as_deref().unwrap_or("")));
        }
        o.push_str("<p>Driving path at the window's end</p>");
        table(&mut o, &["Activity ID", "Activity Name", "On path at start", "Finish at start", "Finish at end", "Moved", "Total float", "Why it moved"], &w.driving_path_end.iter().map(|p| vec![p.id.clone(), p.name.clone(), yes_no(p.on_path_at_start).into(), text(&p.finish_at_start), text(&p.finish_at_end), opt_days(&p.moved), span(&p.total_float_at_end), p.why.clone()]).collect::<Vec<_>>());
        if !w.revisions.is_empty() {
            o.push_str("<p>Revisions</p>");
            table(&mut o, &["Change", "Activity ID", "Activity Name", "In the earlier update", "In the later update", "On path", "Effect"], &w.revisions.iter().map(|v| vec![kind_word(v.kind).into(), v.activity_id.clone(), v.name.clone(), text(&v.in_start), text(&v.in_end), yes_no(v.on_path).into(), opt_days(&v.effect)]).collect::<Vec<_>>());
        }
        if !w.progress.is_empty() {
            let _ = write!(o, "<p>Progress: {} planned, {} on plan, {} behind, {} early, {} not started</p>", w.progress_summary.planned, w.progress_summary.on_plan, w.progress_summary.behind, w.progress_summary.early, w.progress_summary.not_started);
            table(&mut o, &["Activity ID", "Activity Name", "Planned start", "Planned finish", "Planned by", "Actual start", "Actual finish", "% complete", "Result", "On path"], &w.progress.iter().map(|p| vec![p.id.clone(), p.name.clone(), text(&p.planned_start), text(&p.planned_finish), format!("{}%", p.planned_percent), text(&p.actual_start), text(&p.actual_finish), format!("{}%", p.percent_complete), result_word(p.result).into(), yes_no(p.on_path).into()]).collect::<Vec<_>>());
        }
        if !w.schedules.is_empty() {
            o.push_str("<p>The three schedules behind the split</p>");
            table(&mut o, &["Schedule", "Data date", "Logic and durations", "Progress", "Finish"], &w.schedules.iter().map(|h| vec![h.name.clone(), h.data_date.clone(), h.logic_from.clone(), h.progress_from.clone(), text(&h.finish)]).collect::<Vec<_>>());
        }
    }
    o.push_str("<h2>What the numbers rest on</h2><ul>");
    for n in &r.notes {
        let _ = write!(o, "<li>{}</li>", esc(n));
    }
    o.push_str("</ul></body></html>");
    o
}

/// Write the report as JSON to a new file.
pub fn json(report: &Report, path: &Path) -> Result<()> {
    crate::write_new(path, &to_json(report)?)
}

/// Write the report as one HTML page to a new file.
pub fn html(report: &Report, path: &Path) -> Result<()> {
    crate::write_new(path, to_html(report).as_bytes())
}

/// Write the report as a workbook, one sheet per section, to a new file.
pub fn xlsx(report: &Report, path: &Path) -> Result<()> {
    crate::write_new(path, &to_xlsx(report)?)
}
