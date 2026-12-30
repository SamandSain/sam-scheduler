//! Exports of a Window Analysis report: JSON (the report itself), one HTML page (window table, the step chart drawn as
//! inline SVG to scale, per-window detail) and XLSX (one sheet per section). PDF is the desktop's print pipeline.
use super::measure::parse_day;
use super::report::*;
use crate::time_impact::export::option_word;
use crate::Result;
use sam_exchange::xlsx_table::{SheetData, workbook_sheets};
use std::fmt::Write as _;
use sam_lang::{told, tr, trs};
use std::path::Path;

/// The report as JSON: the same data the command line and the agent operation return.
pub fn to_json(report: &Report) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(&without_folders(report)?).map_err(|e| e.to_string())
}

/// The name of a file without its folders: a report goes to other people, and where a file lies on somebody's computer is not theirs.
fn file_name(path: &str) -> String { path.rsplit(['/', '\\']).next().filter(|name| !name.is_empty()).unwrap_or(path).to_owned() }

/// A report (a window analysis or a time impact analysis) as it leaves SAM, in a file or as an answer: files by name, without their folders.
pub fn without_folders(report: &impl serde::Serialize) -> Result<serde_json::Value> {
    fn names_only(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("kind").and_then(|k| k.as_str()) == Some("file") && let Some(serde_json::Value::String(path)) = map.get_mut("path") { *path = file_name(path); }
                map.values_mut().for_each(names_only);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(names_only),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(report).map_err(|e| e.to_string())?;
    names_only(&mut value);
    Ok(value)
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
/// What a revision was and became: a constraint with its date, a choice of SAM's, or a number.
fn revision_said(kind: RevisionKind, v: &Option<String>) -> String {
    match kind {
        // A name or a WBS a person chose.
        RevisionKind::Other | RevisionKind::Wbs => text(v),
        _ => v.as_deref().map(|v| sam_lang::with_date(v).into_owned()).unwrap_or_default(),
    }
}
/// The activity a revision is of; the project's own calendar stands there by SAM's word for it.
fn revised(id: &str) -> String {
    if id == "Default calendar" { tr(id).into() } else { id.to_owned() }
}
fn yes_no(v: bool) -> String {
    tr(if v { "Yes" } else { "No" }).to_owned()
}
fn result_word(r: ProgressResult) -> String {
    tr(match r {
        ProgressResult::OnPlan => "On plan",
        ProgressResult::Behind => "Behind",
        ProgressResult::Early => "Early",
        ProgressResult::NotStarted => "Not started",
        ProgressResult::Removed => "Removed",
    })
.to_owned()
}
fn check_word(r: CheckResult) -> String {
    tr(match r {
        CheckResult::Pass => "OK",
        CheckResult::Warning => "Warning",
        CheckResult::Difference => "Difference",
        CheckResult::NotChecked => "Not checked",
        CheckResult::Error => "Error",
    })
.to_owned()
}
fn kind_word(k: RevisionKind) -> String {
    tr(match k {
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
    })
.to_owned()
}
fn basis_word(basis: Basis) -> &'static str {
    match basis {
        Basis::SamRecalculation => "SAM's recalculation of every update",
        Basis::FileDates => "Each file's own dates",
    }
}
fn unit_word(unit: Unit) -> &'static str {
    match unit {
        Unit::WorkingDays => "Working days",
        Unit::CalendarDays => "Calendar days",
    }
}
fn source_text(s: &Source) -> String {
    match s {
        Source::File { path } => file_name(path),
        Source::Revision { project_id, revision } => match revision {
            Some(revision) => trs(format!("Workspace project {project_id}, revision {revision}")),
            None => trs(format!("Workspace project {project_id}, as it is now")),
        },
        Source::Baseline { project_id, baseline_id } => trs(format!("Workspace project {project_id}, baseline {baseline_id}")),
    }
}

// ---------- XLSX ----------

fn sheet(name: &str, headers: &[&str], rows: Vec<Vec<String>>) -> SheetData {
    SheetData { name: crate::report_page::sheet_title(tr(name)), headers: headers.iter().map(|h| tr(h).to_owned()).collect(), rows: crate::report_page::dated_cells(rows) }
}

/// The first column of a list of items holds SAM's words.
fn items_said(rows: &mut [Vec<String>]) {
    for item in rows.iter_mut().filter_map(|row| row.first_mut()) {
        *item = tr(item).to_owned();
    }
}

pub fn to_xlsx(r: &Report) -> Result<Vec<u8>> {
    let s = &r.summary;
    let mut sheets = vec![];
    let mut summary = vec![
        vec!["Analysis".into(), r.name.clone()],
        vec!["Project".into(), format!("{} {}", r.project_id, r.project_name)],
        vec!["Updates".into(), s.updates.to_string()],
        vec!["Analysis windows".into(), s.windows.to_string()],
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
        summary.push(vec!["Note".into(), told(n).into()]);
    }
    items_said(&mut summary);
    sheets.push(sheet("Summary", &["Item", "Value"], summary));
    sheets.push(sheet(
        "Analysis windows",
        &["Window", "From update", "To update", "From data date", "To data date", "Calendar", "Finish at start", "Finish at end", "Moved", "Cumulative", "Half-step finish", "Progress effect", "Revision effect", "Split adds up", "Driving activity", "Path moved", "Cause code", "Analyst note", "Problems"],
        r.windows
.iter()
.map(|w| {
                vec![
                    w.id.clone(), w.from_update.clone(), w.to_update.clone(), w.from_data_date.clone(), w.to_data_date.clone(), w.calendar.id.clone(),
                    text(&w.finish_at_start), text(&w.finish_at_end), opt_days(&w.movement), opt_days(&w.cumulative), text(&w.half_step_finish),
                    opt_days(&w.progress_effect), opt_days(&w.revision_effect), w.split_adds_up.map(|v| yes_no(v)).unwrap_or_default(),
                    w.driving_activity.as_ref().map(|d| format!("{} {}", d.id, d.name)).unwrap_or_default(), yes_no(w.path_moved),
                    w.note.as_ref().map(|n| n.code.clone()).unwrap_or_default(), w.note.as_ref().map(|n| n.text.clone()).unwrap_or_default(), w.problems.iter().map(|p| told(p)).collect::<Vec<_>>().join(" "),
                ]
            })
.collect(),
));
    let mut path_rows = vec![];
    for w in &r.windows {
        for (which, rows) in [("Start", &w.driving_path_start), ("End", &w.driving_path_end), ("Near", &w.near_path)] {
            for p in rows {
                path_rows.push(vec![w.id.clone(), tr(which).into(), p.id.clone(), p.name.clone(), yes_no(p.on_path_at_start), yes_no(p.on_path_at_end), text(&p.finish_at_start), text(&p.finish_at_end), opt_days(&p.moved), span(&p.total_float_at_start), span(&p.total_float_at_end), told(&p.why).into()]);
            }
        }
    }
    sheets.push(sheet("Driving path", &["Window", "List", "Activity ID", "Activity Name", "On path at start", "On path at end", "Finish at start", "Finish at end", "Moved", "Total float at start", "Total float at end", "Why it moved"], path_rows));
    let mut rows = vec![];
    for w in &r.windows {
        for p in &w.progress {
            rows.push(vec![w.id.clone(), p.id.clone(), p.name.clone(), text(&p.planned_start), text(&p.planned_finish), format!("{}%", p.planned_percent), text(&p.actual_start), text(&p.actual_finish), format!("{}%", p.percent_complete), result_word(p.result), yes_no(p.on_path), opt_days(&p.finish_movement)]);
        }
    }
    sheets.push(sheet("Progress", &["Window", "Activity ID", "Activity Name", "Planned start", "Planned finish", "Planned by the later data date", "Actual start", "Actual finish", "% complete", "Result", "On path", "Finish movement"], rows));
    let mut rows = vec![];
    for w in &r.windows {
        for v in &w.revisions {
            rows.push(vec![w.id.clone(), kind_word(v.kind), revised(&v.activity_id), revised(&v.name), text(&v.related_activity_id), v.field.as_deref().map(|f| told(super::revisions::field_words(f)).into()).unwrap_or_default(), revision_said(v.kind, &v.in_start), revision_said(v.kind, &v.in_end), yes_no(v.on_path), opt_days(&v.effect)]);
        }
    }
    sheets.push(sheet("Revisions", &["Window", "Change", "Activity ID", "Activity Name", "Related activity", "Field", "In the earlier update", "In the later update", "On path", "Effect on the finish"], rows));
    let mut rows = vec![];
    for w in &r.windows {
        for h in &w.schedules {
            rows.push(vec![w.id.clone(), trs(h.name.clone()), h.data_date.clone(), told(&h.logic_from).into(), told(&h.progress_from).into(), text(&h.finish), h.left_out_added.to_string(), h.kept_deleted.to_string(), h.progress_applied.to_string()]);
        }
    }
    sheets.push(sheet("Half-step", &["Window", "Schedule name", "Data date", "Logic and durations", "Progress", "Finish", "Added activities left out", "Deleted activities kept", "Activities that took progress"], rows));
    let mut rows = vec![];
    for u in &r.updates {
        for c in &u.checks {
            rows.push(vec![u.label.clone(), told(&c.title).into(), check_word(c.result), told(&c.what).into(), c.activities.join(", ")]);
        }
    }
    sheets.push(sheet("Checks", &["Schedule update", "Check", "Result", "What was found", "Activities"], rows));
    let mut rows = vec![];
    for u in &r.updates {
        rows.push(vec![u.label.clone(), u.data_date.clone(), source_text(&u.source), u.source_sha256.clone(), u.source_bytes.to_string(), u.activity_count.to_string(), text(&u.sam_finish), text(&u.file_finish), yes_no(u.included), u.left_out_reason.as_deref().map(|why| told(why).into()).unwrap_or_default(), u.calendar.id.clone(), tr(option_word(&u.options.critical_method)).into(), tr(option_word(&u.options.progress_mode)).into()]);
    }
    sheets.push(sheet("Updates", &["Schedule update", "Data date", "Source", "SHA-256", "Bytes", "Activities", "SAM finish", "File's own finish", "Included", "Reason left out", "Calendar", "Critical method", "Progress mode"], rows));
    let mut settings = vec![
            vec!["Basis".into(), tr(basis_word(r.settings.basis)).into()],
            vec!["Unit".into(), tr(unit_word(r.settings.unit)).into()],
            vec!["Calendar".into(), r.settings.calendar.clone().unwrap_or_else(|| tr("Project default").into())],
            vec!["Half-step".into(), yes_no(r.settings.half_step)],
            vec!["Near the path within (days)".into(), r.settings.near_days.to_string()],
            vec!["Measured milestones".into(), r.settings.milestones.join(", ")],
            vec!["Analysis windows".into(), tr(match r.settings.windows.as_str() { "consecutive" => "Between each update and the next", "chosen" => "At chosen dates and milestones", other => other }).into()],
        ];
    items_said(&mut settings);
    sheets.push(sheet("Settings", &["Setting", "Value"], settings));
    workbook_sheets(&sheets)
}

// ---------- HTML ----------

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn table(out: &mut String, headers: &[&str], rows: &[Vec<String>]) {
    out.push_str("<table><thead><tr>");
    for h in headers {
        let _ = write!(out, "<th>{}</th>", esc(tr(h)));
    }
    out.push_str("</tr></thead><tbody>");
    for r in rows {
        out.push_str("<tr>");
        for c in r {
            let _ = write!(out, "<td>{}</td>", esc(&sam_lang::stored(c)));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
}

fn h2(out: &mut String, heading: &str) {
    let _ = write!(out, "<h2>{}</h2>", esc(tr(heading)));
}

fn note(out: &mut String, sentence: &str) {
    let _ = write!(out, "<p class=\"note\">{}</p>", esc(sentence));
}

fn sentence(out: &mut String, sentence: &str) {
    let _ = write!(out, "<p>{}</p>", esc(sentence));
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
    let _ = write!(s, "<svg viewBox=\"0 0 {w} {h}\" width=\"100%\" role=\"img\" aria-label=\"{}\">", esc(tr("Forecast finish by update")));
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
        let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" text-anchor=\"end\">{}</text>", left - 4.0, y(fa) + 3.0, esc(&sam_lang::stored(w_.finish_at_start.as_deref().and_then(|d| d.get(..10)).unwrap_or(""))));
    }
    if let Some(last) = r.windows.last()
        && let Some(f) = last.finish_at_end.as_deref().and_then(|d| parse_day(d).ok())
    {
        let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" text-anchor=\"end\">{}</text>", left - 4.0, y(f.num_days_from_ce() as i64) + 3.0, esc(&sam_lang::stored(last.finish_at_end.as_deref().and_then(|d| d.get(..10)).unwrap_or(""))));
    }
    let _ = write!(s, "<text x=\"{left}\" y=\"{}\" font-size=\"11\" fill=\"#c0392b\">{}</text><text x=\"{}\" y=\"{}\" font-size=\"11\" fill=\"#2471a3\">{}</text>", h - 6.0, esc(tr("Progress effect")), left + 180.0, h - 6.0, esc(tr("Revision effect")));
    s.push_str("</svg>");
    s
}

use chrono::Datelike;

pub fn to_html(r: &Report) -> String {
    let mut o = String::new();
    let title = trs(format!("Window Analysis: {}", if r.name.is_empty() { &r.project_name } else { &r.name }));
    let _ = write!(
        o,
        "<!doctype html><html {}><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><style>body{{font-family:Segoe UI,Arial,sans-serif;margin:24px;color:#1b1b1b}}table{{border-collapse:collapse;margin:8px 0 18px;font-size:13px}}th,td{{border:1px solid #bbb;padding:3px 7px;text-align:start}}svg{{direction:ltr}}th{{background:#e8ecf1}}h1{{font-size:22px}}h2{{font-size:17px;margin-top:26px}}h3{{font-size:14px}}.note{{color:#444;font-size:13px}}</style></head><body><h1>{}</h1>",
        sam_lang::html_language(),
        esc(&title),
        esc(&title)
);
    let s = &r.summary;
    let _ = write!(
        o,
        "<p>{} {} &middot; {}, {} &middot; {}</p>",
        esc(&r.project_id),
        esc(&r.project_name),
        esc(&trs(super::counted(s.updates, "update", "updates"))),
        esc(&trs(super::counted(s.windows, "window", "windows"))),
        esc(tr(match r.settings.unit {
            Unit::WorkingDays => "counted in working days",
            Unit::CalendarDays => "counted in calendar days",
        }))
);
    h2(&mut o, "Summary");
    let moved = trs(format!(
        "The forecast finish moved {} ({} calendar days) from {} to {}: {} from progress and {} from revisions.",
        opt_days(&s.total_movement),
        s.total_movement.as_ref().map_or(0, |m| m.calendar_days),
        text(&s.first_finish),
        text(&s.last_finish),
        opt_days(&s.total_progress_effect),
        opt_days(&s.total_revision_effect)
));
    let path = if s.path_moved_in.is_empty() { tr("The driving path did not move.").to_owned() } else { trs(format!("Driving path moved in: {}.", s.path_moved_in.join(", "))) };
    let _ = write!(o, "<p>{} {}</p>", esc(&moved), esc(&path));
    h2(&mut o, "Analysis windows");
    table(
        &mut o,
        &["Window", "From update", "To update", "Finish at start", "Finish at end", "Moved", "Total", "Progress", "Revisions", "Driving activity", "Path moved"],
        &r.windows
.iter()
.map(|w| {
                vec![
                    w.id.clone(), w.from_update.clone(), w.to_update.clone(), text(&w.finish_at_start), text(&w.finish_at_end), opt_days(&w.movement), opt_days(&w.cumulative), opt_days(&w.progress_effect), opt_days(&w.revision_effect),
                    w.driving_activity.as_ref().map(|d| format!("{} {}", d.id, d.name)).unwrap_or_default(), yes_no(w.path_moved),
                ]
            })
.collect::<Vec<_>>(),
);
    h2(&mut o, "Forecast finish by update");
    o.push_str(&chart_svg(r));
    h2(&mut o, "Updates");
    table(
        &mut o,
        &["Schedule update", "Data date", "Source", "SHA-256", "SAM finish", "File's own finish", "Warnings", "Included"],
        &r.updates.iter().map(|u| vec![u.label.clone(), u.data_date.clone(), source_text(&u.source), u.source_sha256.clone(), text(&u.sam_finish), text(&u.file_finish), u.warnings.to_string(), if u.included { yes_no(true) } else { trs(format!("No: {}", text(&u.left_out_reason))) }]).collect::<Vec<_>>(),
);
    h2(&mut o, "Update checks");
    let mut rows = vec![];
    for u in &r.updates {
        for c in u.checks.iter().filter(|c| !matches!(c.result, CheckResult::Pass)) {
            rows.push(vec![u.label.clone(), told(&c.title).into(), check_word(c.result), told(&c.what).into()]);
        }
    }
    table(&mut o, &["Schedule update", "Check", "Result", "What was found"], &rows);
    h2(&mut o, "Each window");
    for w in &r.windows {
        let day = |date: &str| date.get(..10).unwrap_or("").to_owned();
        let mut title = trs(format!("{} \u{b7} {} ({}) to {} ({}): moved {}", w.id, w.from_update, day(&w.from_data_date), w.to_update, day(&w.to_data_date), opt_days(&w.movement)));
        if w.progress_effect.is_some() {
            title.push(' ');
            title.push_str(&trs(format!("(progress {}, revisions {})", opt_days(&w.progress_effect), opt_days(&w.revision_effect))));
        }
        let _ = write!(o, "<h3>{}</h3>", esc(&title));
        for p in &w.problems {
            note(&mut o, &told(p));
        }
        if let Some(n) = &w.note {
            note(&mut o, &trs(format!("Analyst: {} {}", n.code, n.text)));
        }
        if let Some(d) = &w.driving_activity {
            sentence(&mut o, &trs(format!("Driving activity: {} {} introduced {} (its own move {}, inherited {}).", d.id, d.name, days(&d.introduced), days(&d.moved), days(&d.inherited))));
        }
        if w.path_moved {
            sentence(&mut o, &trs(format!("The driving path moved: {}", told(w.path_moved_reason.as_deref().unwrap_or("")))));
        }
        sentence(&mut o, tr("Driving path at the window's end"));
        table(&mut o, &["Activity ID", "Activity Name", "On path at start", "Finish at start", "Finish at end", "Moved", "Total float", "Why it moved"], &w.driving_path_end.iter().map(|p| vec![p.id.clone(), p.name.clone(), yes_no(p.on_path_at_start), text(&p.finish_at_start), text(&p.finish_at_end), opt_days(&p.moved), span(&p.total_float_at_end), told(&p.why).into()]).collect::<Vec<_>>());
        if !w.revisions.is_empty() {
            sentence(&mut o, tr("Revisions"));
            table(&mut o, &["Change", "Activity ID", "Activity Name", "In the earlier update", "In the later update", "On path", "Effect"], &w.revisions.iter().map(|v| vec![kind_word(v.kind), revised(&v.activity_id), revised(&v.name), revision_said(v.kind, &v.in_start), revision_said(v.kind, &v.in_end), yes_no(v.on_path), opt_days(&v.effect)]).collect::<Vec<_>>());
        }
        if !w.progress.is_empty() {
            let p = &w.progress_summary;
            sentence(&mut o, &trs(format!("Progress: {} planned, {} on plan, {} behind, {} early, {} not started", p.planned, p.on_plan, p.behind, p.early, p.not_started)));
            table(&mut o, &["Activity ID", "Activity Name", "Planned start", "Planned finish", "Planned by the later data date", "Actual start", "Actual finish", "% complete", "Result", "On path"], &w.progress.iter().map(|p| vec![p.id.clone(), p.name.clone(), text(&p.planned_start), text(&p.planned_finish), format!("{}%", p.planned_percent), text(&p.actual_start), text(&p.actual_finish), format!("{}%", p.percent_complete), result_word(p.result), yes_no(p.on_path)]).collect::<Vec<_>>());
        }
        if !w.schedules.is_empty() {
            sentence(&mut o, tr("The three schedules behind the split"));
            table(&mut o, &["Schedule name", "Data date", "Logic and durations", "Progress", "Finish"], &w.schedules.iter().map(|h| vec![trs(h.name.clone()), h.data_date.clone(), told(&h.logic_from).into(), told(&h.progress_from).into(), text(&h.finish)]).collect::<Vec<_>>());
        }
    }
    h2(&mut o, "What the numbers rest on");
    o.push_str("<ul>");
    for n in &r.notes {
        let _ = write!(o, "<li>{}</li>", esc(&told(n)));
    }
    o.push_str("</ul></body></html>");
    sam_lang::signed_html(o)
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_report_names_the_file_and_not_where_it_lies() {
        for (path, name) in [("C:\\Users\\Ann\\Claims\\June.xer", "June.xer"), ("/home/ann/June.xer", "June.xer"), ("June.xer", "June.xer"), ("D:\\", "D:\\")] { assert_eq!(super::file_name(path), name); }
        let source = serde_json::json!({"updates": [{"source": {"kind": "file", "path": "C:\\Users\\Ann\\June.xer"}}], "path": [1]});
        assert_eq!(super::without_folders(&source).unwrap(), serde_json::json!({"updates": [{"source": {"kind": "file", "path": "June.xer"}}], "path": [1]}));
    }
}
