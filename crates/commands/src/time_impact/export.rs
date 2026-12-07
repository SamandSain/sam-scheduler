//! Exports of a Time Impact Analysis report: JSON (the report itself), one HTML page (figures, milestones, the driving
//! path, the fragment, notes) and XLSX. PDF is written through the shared report page writer by the desktop; the PDF
//! arm here returns a plain error until that is wired.
use super::report::*;
use crate::Result;
use sam_exchange::xlsx_table::{SheetData, workbook_sheets};
use std::fmt::Write as _;
use std::path::Path;

/// The report as JSON: the same data the command line and the agent operation return.
pub fn to_json(report: &Report) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(report).map_err(|e| e.to_string())
}

/// Write the report to a new file; the format follows the extension (.json,.html,.xlsx,.pdf). Never overwrites.
pub fn write(report: &Report, path: &Path) -> Result<()> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "json" => to_json(report)?,
        "html" | "htm" => to_html(report).into_bytes(),
        "xlsx" => to_xlsx(report)?,
        "pdf" => return pdf(report, path),
        _ => return Err(format!("{}: choose a file ending in .json, .html, .xlsx or .pdf.", path.display())),
    };
    crate::write_new(path, &bytes)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// `2027-05-03 08:00` as `03-May-27`; text that is not a date is returned as it is.
pub fn date(v: &Option<String>) -> String {
    let Some(v) = v else { return String::new() };
    chrono::NaiveDate::parse_from_str(v.get(..10).unwrap_or(v), "%Y-%m-%d").map(|d| d.format("%d-%b-%y").to_string()).unwrap_or_else(|_| v.clone())
}

fn number(d: f64) -> String {
    if d.fract() == 0.0 { format!("{}", d as i64) } else { format!("{d:.2}") }
}

fn signed(d: f64) -> String {
    if d.fract() == 0.0 { format!("{:+}", d as i64) } else { format!("{d:+.2}") }
}

fn moved(m: &Option<crate::window_analysis::report::Amount>) -> String {
    m.map(|m| if m.minutes == 0 { "0d".to_owned() } else { format!("{}d", signed(m.days)) }).unwrap_or_default()
}

fn plural(d: f64) -> &'static str {
    if (d - 1.0).abs() < 1e-9 { "day" } else { "days" }
}

/// The four figures of the result, in the screen's words: (label, value).
pub fn figures(r: &Report) -> Vec<(String, String)> {
    let delay = r.delay.map(|d| format!("{} working days", signed(d.days))).unwrap_or_default();
    let used = r.float_used.map(|u| format!("{} {}", number(u.days), plural(u.days))).unwrap_or_default();
    vec![
        ("Forecast finish without the event".into(), date(&r.finish_without)),
        ("With the event".into(), date(&r.finish_with)),
        ("Delay to the finish".into(), delay),
        ("Float the fragment used".into(), format!("{used} of {} {} added", number(r.added.days), plural(r.added.days))),
    ]
}

/// The title line under the heading ("... inserted into NYPS-U04 (data date 03-May-27)...").
pub fn subtitle(r: &Report) -> String {
    format!(
        "{} \u{b7} inserted into {} (data date {}) \u{b7} calculated by SAM on a copy",
        r.event,
        r.update.label,
        date(&Some(r.update.data_date.clone()))
)
}

/// The driving path in the screen's words: IDs and names joined by arrows.
pub fn path_text(r: &Report) -> String {
    r.path.iter().map(|p| format!("{} {}", p.activity_id, p.name).trim().to_owned()).collect::<Vec<_>>().join(" \u{2192} ")
}

pub fn to_html(r: &Report) -> String {
    let mut o = String::new();
    let title = format!("Time Impact Analysis: {}", r.event);
    let _ = write!(
        o,
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><style>body{{font-family:Segoe UI,Arial,sans-serif;margin:24px;color:#1b1b1b}}table{{border-collapse:collapse;margin:8px 0 18px;font-size:13px}}th,td{{border:1px solid #bbb;padding:3px 7px;text-align:left}}th{{background:#e8ecf1}}h1{{font-size:22px}}h2{{font-size:17px;margin-top:26px}}.note{{color:#444;font-size:13px}}.figs{{display:flex;gap:14px;flex-wrap:wrap}}.fig{{border:1px solid #bbb;padding:8px 14px;min-width:180px}}.fig b{{display:block;font-size:20px}}.bad{{color:#b3261e}}.frag{{font-weight:bold}}</style></head><body><h1>{}</h1><p class=\"note\">{}</p>",
        esc(&title),
        esc(&title),
        esc(&subtitle(r))
);
    if !r.refusals.is_empty() {
        o.push_str("<h2>Not calculated</h2><ul>");
        for x in &r.refusals {
            let _ = write!(o, "<li>{}</li>", esc(x));
        }
        o.push_str("</ul>");
    } else {
        o.push_str("<div class=\"figs\">");
        for (i, (label, value)) in figures(r).iter().enumerate() {
            let class = if i == 1 || i == 2 { if r.delay.is_some_and(|d| d.minutes > 0) { " class=\"bad\"" } else { "" } } else { "" };
            let _ = write!(o, "<div class=\"fig\"><span class=\"note\">{}</span><b{class}>{}</b></div>", esc(label), esc(value));
        }
        o.push_str("</div>");
        o.push_str("<h2>Milestones</h2><table><tr><th>Milestone</th><th>Without</th><th>With</th><th>Moved</th></tr>");
        for m in &r.milestones {
            let _ = write!(o, "<tr><td>{} {}</td><td>{}</td><td>{}</td><td>{}</td></tr>", esc(&m.activity_id), esc(&m.name), esc(&date(&m.without)), esc(&date(&m.with)), esc(&moved(&m.moved)));
        }
        o.push_str("</table><h2>The driving path through the event</h2><p>");
        let parts: Vec<String> = r.path.iter().map(|p| {
            let t = esc(format!("{} {}", p.activity_id, p.name).trim());
            if p.fragment { format!("<span class=\"frag\">{t}</span>") } else { t }
        }).collect();
        o.push_str(&parts.join(" \u{2192} "));
        o.push_str("</p>");
    }
    o.push_str("<h2>The fragment</h2><table><tr><th>ID</th><th>Name</th><th>Duration</th><th>Calendar</th></tr>");
    for a in &r.activities {
        let _ = write!(o, "<tr><td>{}</td><td>{}</td><td>{}d</td><td>{}</td></tr>", esc(&a.id), esc(&a.name), number(a.duration.days), esc(&a.calendar));
    }
    o.push_str("</table><table><tr><th>Predecessor</th><th>Successor</th><th>Type</th><th>Lag</th></tr>");
    for t in &r.ties {
        let _ = write!(
            o,
            "<tr><td>{} {}</td><td>{} {}</td><td>{}</td><td>{}d</td></tr>",
            esc(&t.predecessor), esc(&t.predecessor_name), esc(&t.successor), esc(&t.successor_name), esc(&t.tie_type), number(t.lag.days)
);
    }
    o.push_str("</table>");
    if !r.notes.is_empty() || !r.analyst_notes.is_empty() {
        o.push_str("<h2>Notes</h2><ul>");
        for n in &r.notes {
            let _ = write!(o, "<li>{}</li>", esc(n));
        }
        for n in &r.analyst_notes {
            let _ = write!(o, "<li>{}</li>", esc(&n.text));
        }
        o.push_str("</ul>");
    }
    let u = &r.update;
    let fingerprint = match u.revision {
        Some(n) => format!("revision {n} of {}", u.project_id),
        None => format!("SHA-256 {}", u.source_sha256),
    };
    let _ = write!(
        o,
        "<p class=\"note\">Update: {} ({}), data date {}, {}. Notice given {}. Counted in working days of the calendar {} ({} hours a day). Options used: critical path by {}, progress {}, total float {}. Calculated by SAM Scheduler on a copy; the update was not changed.</p></body></html>",
        esc(&u.label),
        esc(&u.name),
        esc(&date(&Some(u.data_date.clone()))),
        esc(&fingerprint),
        esc(&date(&Some(r.notice_date.clone()))),
        esc(&r.settings.calendar.id),
        number(r.settings.calendar.hours_per_day),
        esc(&r.settings.options.critical_method),
        esc(&r.settings.options.progress_mode),
        esc(&r.settings.options.total_float_method)
);
    o
}

pub fn to_xlsx(r: &Report) -> Result<Vec<u8>> {
    let s = |v: &str| v.to_owned();
    let mut result: Vec<Vec<String>> = vec![
        vec![s("Event"), r.event.clone()],
        vec![s("Notice given"), date(&Some(r.notice_date.clone()))],
        vec![s("Update"), r.update.label.clone()],
        vec![s("Data date"), date(&Some(r.update.data_date.clone()))],
        vec![s("Update fingerprint"), r.update.revision.map_or_else(|| r.update.source_sha256.clone(), |n| format!("revision {n} of {}", r.update.project_id))],
    ];
    for (k, v) in figures(r) {
        result.push(vec![k, v]);
    }
    for x in &r.refusals {
        result.push(vec![s("Not calculated"), x.clone()]);
    }
    let sheets = vec![
        SheetData { name: "Result".into(), headers: vec![s("Item"), s("Value")], rows: result },
        SheetData {
            name: "Milestones".into(),
            headers: vec![s("ID"), s("Milestone"), s("Without"), s("With"), s("Moved")],
            rows: r.milestones.iter().map(|m| vec![m.activity_id.clone(), m.name.clone(), date(&m.without), date(&m.with), moved(&m.moved)]).collect(),
        },
        SheetData {
            name: "Driving path".into(),
            headers: vec![s("Order"), s("ID"), s("Name"), s("In the fragment"), s("Start"), s("Finish")],
            rows: r.path.iter().enumerate().map(|(i, p)| vec![(i + 1).to_string(), p.activity_id.clone(), p.name.clone(), if p.fragment { "Yes".into() } else { "No".into() }, date(&p.start), date(&p.finish)]).collect(),
        },
        SheetData {
            name: "Fragment".into(),
            headers: vec![s("ID"), s("Name"), s("Duration (days)"), s("Calendar")],
            rows: r.activities.iter().map(|a| vec![a.id.clone(), a.name.clone(), number(a.duration.days), a.calendar.clone()]).collect(),
        },
        SheetData {
            name: "Ties".into(),
            headers: vec![s("Predecessor"), s("Predecessor name"), s("Successor"), s("Successor name"), s("Type"), s("Lag (days)")],
            rows: r.ties.iter().map(|t| vec![t.predecessor.clone(), t.predecessor_name.clone(), t.successor.clone(), t.successor_name.clone(), t.tie_type.clone(), number(t.lag.days)]).collect(),
        },
        SheetData {
            name: "Notes".into(),
            headers: vec![s("Note")],
            rows: r.notes.iter().cloned().chain(r.analyst_notes.iter().map(|n| n.text.clone())).map(|n| vec![n]).collect(),
        },
    ];
    workbook_sheets(&sheets)
}

/// Write the report as JSON to a new file.
pub fn json(report: &Report, path: &Path) -> Result<()> {
    crate::write_new(path, &to_json(report)?)
}
/// Write the report as one HTML page to a new file.
pub fn html(report: &Report, path: &Path) -> Result<()> {
    crate::write_new(path, to_html(report).as_bytes())
}
/// Write the report as a workbook to a new file.
pub fn xlsx(report: &Report, path: &Path) -> Result<()> {
    crate::write_new(path, &to_xlsx(report)?)
}
/// The figures, milestones, fragment and driving path as printed pages (crate::printed_pages::time_impact_pages) through
/// the one report page writer, A3 landscape; never overwrites.
pub fn pdf(report: &Report, path: &Path) -> Result<()> {
    let pages = crate::printed_pages::time_impact_pages(report);
    let marks = crate::report_page::lay_out(&pages, crate::report_page::Paper::default());
    crate::write_new(path, &crate::report_page::pdf(&marks, &format!("Time Impact Analysis: {}", report.event)))
}
