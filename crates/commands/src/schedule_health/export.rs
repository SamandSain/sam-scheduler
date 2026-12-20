//! Exports of a Schedule Health report: JSON (the report itself, the same data the command line and the agent operation
//! return), one HTML page, and an Excel workbook (the summary sheet, then one sheet per failed check). PDF goes through the
//! shared report page writer (crate::printed_pages). The three Contents switches drop the items behind each
//! failed check, how to fix each, and the review items with the deliberate marks; the 14 results, the project, its data
//! date, the thresholds and targets and the SAM version are always included.
use super::report::*;
use crate::Result;
use sam_exchange::xlsx_table::{SheetData, workbook_sheets};
use std::fmt::Write as _;
use std::path::Path;

/// The format a file name asks for (.json,.html,.htm,.xlsx,.pdf).
pub fn format_for_path(path: &Path) -> Result<ExportFormat> {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "json" => Ok(ExportFormat::Json),
        "html" | "htm" => Ok(ExportFormat::Html),
        "xlsx" => Ok(ExportFormat::Xlsx),
        "pdf" => Ok(ExportFormat::Pdf),
        _ => Err(format!("{}: choose a file ending in .json, .html, .xlsx or .pdf.", path.display())),
    }
}

/// The report with only the contents asked for.
pub fn apply_contents(report: &Report, contents: &Contents) -> Report {
    let mut r = report.clone();
    if !contents.items {
        for c in &mut r.checks {
            c.activities.clear();
            c.relationships.clear();
            c.items_note.clear();
        }
        r.critical_path_test.rows.clear();
        r.critical_path_test.rows_note.clear();
    }
    if !contents.how_to_fix {
        for c in &mut r.checks {
            c.how_to_fix.clear();
        }
        r.critical_path_test.how_to_fix.clear();
        r.critical_path_length_index.how_to_fix.clear();
    }
    if !contents.review_and_deliberate {
        r.review_items.clear();
        r.deliberate.clear();
        r.deliberate_line.clear();
        for c in &mut r.checks {
            c.deliberate_count = 0;
            c.activities.iter_mut().for_each(|i| i.deliberate = None);
            c.relationships.iter_mut().for_each(|i| i.deliberate = None);
        }
    }
    r
}

/// The report as JSON: the same data the command line and the agent operation return.
pub fn to_json(report: &Report, contents: &Contents) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(&apply_contents(report, contents)).map_err(|e| e.to_string())
}

/// The bytes of an export in `format`; PDF through the report page writer (crate::printed_pages::health_pages).
pub fn to_bytes(report: &Report, format: ExportFormat, contents: &Contents) -> Result<Vec<u8>> {
    match format {
        ExportFormat::Json => to_json(report, contents),
        ExportFormat::Html => Ok(to_html(report, contents).into_bytes()),
        ExportFormat::Xlsx => to_xlsx(report, contents),
        // The report's pages through the one report page writer (A3 landscape), as the Submission Pack prints them.
        ExportFormat::Pdf => {
            let pages = crate::printed_pages::health_pages(report, *contents);
            let marks = crate::report_page::lay_out(&pages, crate::report_page::Paper::default());
            Ok(crate::report_page::pdf(&marks, &format!("{} Schedule Health", report.project.id)))
        }
    }
}

/// Write the report to a new file in `format`; never overwrites.
pub fn write(report: &Report, format: ExportFormat, contents: Contents, path: &Path) -> Result<()> {
    let bytes = to_bytes(report, format, &contents)?;
    crate::write_new(path, &bytes)
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn chip(check: &Check) -> String {
    let class = match check.state {
        State::Pass => "pass",
        State::Fail => "fail",
        State::NotCounted => "na",
    };
    format!("<span class=\"chip {class}\">{}</span>", esc(&check.state_text))
}

fn deliberate_cell(note: &Option<DeliberateNote>) -> String {
    match note {
        Some(n) => format!("<span class=\"deliberate\">deliberate: {}</span>", esc(&n.reason)),
        None => String::new(),
    }
}

/// One page: project line, summary, fix first, the 14 checks, each failed check's detail and items, review items,
/// deliberate items with their reasons, thresholds and targets, project, data date and SAM version.
pub fn to_html(report: &Report, contents: &Contents) -> String {
    let r = apply_contents(report, contents);
    let mut h = String::new();
    let _ = write!(
        h,
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>Schedule Health: {id} {name}</title>\n<style>\
:root{{--ink:#17252f;--muted:#5a6d7b;--line:#d5e0e7;--pass:#1b7a43;--fail:#b3261e;--na:#6b7a86;--rev:#8a5a00;--bg:#ffffff;--band:#f6f9fb}}\
@media (prefers-color-scheme: dark){{:root{{--ink:#e6eef3;--muted:#9fb0bc;--line:#34444f;--pass:#58c27d;--fail:#ff8a80;--na:#9fb0bc;--rev:#e5b45c;--bg:#14202a;--band:#1b2a35}}}}\
body{{font:14px/1.5 system-ui,Segoe UI,Arial,sans-serif;color:var(--ink);background:var(--bg);margin:0;padding:24px 16px}}\
main{{max-width:1100px;margin:0 auto}}h1{{font-size:22px;margin:0 0 4px}}h2{{font-size:17px;margin:28px 0 8px}}h3{{font-size:15px;margin:20px 0 6px}}\
.muted{{color:var(--muted)}}table{{border-collapse:collapse;width:100%;margin:8px 0}}th,td{{border-bottom:1px solid var(--line);padding:5px 8px;text-align:left;vertical-align:top}}\
th{{font-weight:600}}td.num,th.num{{text-align:right;white-space:nowrap}}tr:nth-child(even) td{{background:var(--band)}}\
.chip{{display:inline-block;border-radius:10px;padding:1px 9px;font-size:12px;font-weight:600;border:1px solid currentColor}}\
.chip.pass{{color:var(--pass)}}.chip.fail{{color:var(--fail)}}.chip.na{{color:var(--na)}}.chip.rvw{{color:var(--rev)}}\
.deliberate{{color:var(--rev);font-size:12px}}.bad{{color:var(--fail);font-weight:600}}.sum span{{margin-right:10px}}\
@media (max-width:640px){{table{{font-size:12px}}}}\
</style></head><body><main>\n",
        id = esc(&r.project.id),
        name = esc(&r.project.name)
);
    let _ = write!(h, "<h1>Schedule Health: {} {}</h1>\n", esc(&r.project.id), esc(&r.project.name));
    let _ = write!(
        h,
        "<p class=\"muted\">Data date {} · {} activities, {} relationships · calculated by {} {} on {} UTC · {} · thresholds and targets from {}</p>\n",
        esc(&r.project.data_date_text),
        r.project.activities,
        r.project.relationships,
        esc(&r.calculated.by),
        esc(&r.calculated.sam_version),
        esc(&r.calculated.at),
        esc(&r.calculated.basis),
        esc(&r.settings.source)
);
    let _ = write!(h, "<p class=\"sum\"><span class=\"chip pass\">{}</span><span class=\"chip fail\">{}</span>", esc(&r.summary.pass_text), esc(&r.summary.fail_text));
    if !r.summary.not_counted_text.is_empty() {
        let _ = write!(h, "<span class=\"chip na\">{}</span>", esc(&r.summary.not_counted_text));
    }
    let _ = write!(h, "<strong>{}</strong></p>\n", esc(&r.summary.line));
    if !r.fix_first.text.is_empty() {
        let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&r.fix_first.text));
    }
    h.push_str("<table><thead><tr><th class=\"num\">No.</th><th>Check</th><th>What is counted</th><th class=\"num\">Counted</th><th class=\"num\">Result</th><th class=\"num\">Target</th><th></th></tr></thead><tbody>\n");
    for c in &r.checks {
        let _ = write!(
            h,
            "<tr><td class=\"num\">{}</td><td>{}</td><td class=\"muted\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num muted\">{}</td><td>{}</td></tr>\n",
            c.number,
            esc(&c.name),
            esc(&c.what_counted),
            esc(&c.counted_text),
            esc(&c.result_text),
            esc(&c.target_text),
            chip(c)
);
    }
    h.push_str("</tbody></table>\n");
    if contents.review_and_deliberate && !r.review_items.is_empty() {
        h.push_str("<h2>Review items, not counted in the 14</h2>\n<p class=\"muted\">A reviewer will ask about these.</p>\n<table><tbody>\n");
        for item in &r.review_items {
            let _ = write!(h, "<tr><td>{}</td><td class=\"num\">{}</td><td><span class=\"chip rvw\">Review</span></td></tr>\n", esc(&item.title), esc(&item.count_text));
        }
        h.push_str("</tbody></table>\n");
        for item in r.review_items.iter().filter(|i| i.count > 0) {
            let _ = write!(h, "<h3>{}</h3>\n", esc(&item.title));
            if item.unit == "relationships" {
                relationship_table(&mut h, &item.relationships);
            } else {
                activity_table(&mut h, &item.activities, "Detail");
            }
        }
    }
    if contents.review_and_deliberate && !r.deliberate.is_empty() {
        h.push_str("<h2>Items marked deliberate</h2>\n<p class=\"muted\">Still counted above; the planner says each is right on purpose.</p>\n<table><thead><tr><th>Check</th><th>Item</th><th>Reason</th><th>By</th><th>Status</th></tr></thead><tbody>\n");
        for d in &r.deliberate {
            let _ = write!(
                h,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{} {}</td><td>{}</td></tr>\n",
                esc(&d.check_text),
                esc(&d.item_text),
                esc(&d.mark.reason),
                esc(&d.mark.by),
                esc(&d.mark.at),
                esc(&d.status_text)
);
        }
        h.push_str("</tbody></table>\n");
    }
    let failed: Vec<&Check> = r.checks.iter().filter(|c| c.state == State::Fail).collect();
    if !failed.is_empty() {
        h.push_str("<h2>Failed checks</h2>\n");
    }
    for c in failed {
        let _ = write!(h, "<h3>{}</h3>\n<p>{}</p>\n", esc(&c.headline), esc(&c.means));
        if contents.how_to_fix {
            let _ = write!(h, "<p><strong>How to fix.</strong> {}</p>\n", esc(&c.how_to_fix));
        }
        if c.number == 12 {
            let t = &r.critical_path_test;
            let _ = write!(h, "<p>{}</p>\n", esc(&t.explanation));
            if contents.items && !t.rows.is_empty() {
                h.push_str("<table><thead><tr><th>Activity</th><th>Activity name</th><th>Held by</th><th>Finish before</th><th class=\"num\">Moved by</th></tr></thead><tbody>\n");
                for row in &t.rows {
                    let class = if row.is_break { " class=\"bad\"" } else { "" };
                    let _ = write!(
                        h,
                        "<tr><td{class}>{}</td><td{class}>{}</td><td>{}</td><td>{}</td><td class=\"num\"{class}>{}</td></tr>\n",
                        esc(&row.id),
                        esc(&row.name),
                        esc(row.note.as_deref().unwrap_or("")),
                        esc(&row.finish_before_text),
                        esc(&row.moved_text)
);
                }
                h.push_str("</tbody></table>\n");
                let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&t.rows_note));
            }
        } else if !c.relationships.is_empty() {
            relationship_table(&mut h, &c.relationships);
            let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&c.items_note));
        } else if !c.activities.is_empty() {
            activity_table(&mut h, &c.activities, "Value");
            let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&c.items_note));
        }
    }
    // Checks 13 and not-counted checks are explained too.
    for c in r.checks.iter().filter(|c| c.state != State::Fail && (c.number == 13 || c.state == State::NotCounted)) {
        if c.state == State::NotCounted || c.number == 13 {
            let _ = write!(h, "<h3>{}</h3>\n<p>{}</p>\n", esc(&c.headline), esc(&c.means));
            if c.number == 13 && c.state != State::NotCounted {
                let i = &r.critical_path_length_index;
                let _ = write!(
                    h,
                    "<p>Path length {} days ({}); float to the target {} days ({}); index {} = {}.</p>\n",
                    i.path_length_days.map_or(String::new(), |v| super::texts::days(v)),
                    esc(&i.from_to_text),
                    i.float_days.map_or(String::new(), |v| super::texts::days(v)),
                    esc(&i.float_note),
                    esc(&i.index_text),
                    esc(&i.sum_text)
);
            }
            if contents.how_to_fix && c.state == State::NotCounted {
                let _ = write!(h, "<p><strong>How to fix.</strong> {}</p>\n", esc(&c.how_to_fix));
            }
        }
    }
    h.push_str("<h2>Thresholds and targets used</h2>\n<table><thead><tr><th class=\"num\">No.</th><th>Check</th><th>Target</th></tr></thead><tbody>\n");
    for t in &r.settings.targets {
        let _ = write!(h, "<tr><td class=\"num\">{}</td><td>{}</td><td>{}</td></tr>\n", t.number, esc(&t.name), esc(&t.text));
    }
    h.push_str("</tbody></table>\n");
    let _ = write!(
        h,
        "<p class=\"muted\">High float over {} working days ({}); high duration over {} working days ({}); the critical path test adds {} working days; a working day is {} hours on calendar {}.</p>\n",
        super::texts::days(r.settings.large_float_days),
        esc(&r.settings.large_float),
        super::texts::days(r.settings.large_duration_days),
        esc(&r.settings.large_duration),
        r.settings.test_days,
        super::texts::days(r.project.hours_per_day),
        esc(&r.project.calendar)
);
    let _ = write!(h, "<p class=\"muted\">{} · SAM Scheduler {}</p>\n</main></body></html>\n", esc(&r.footer), esc(&r.calculated.sam_version));
    h
}

fn activity_table(h: &mut String, items: &[ActivityItem], value_title: &str) {
    let _ = write!(h, "<table><thead><tr><th>Activity</th><th>Activity name</th><th>{}</th><th></th></tr></thead><tbody>\n", esc(value_title));
    for i in items {
        let _ = write!(h, "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n", esc(&i.id), esc(&i.name), esc(&i.value), deliberate_cell(&i.deliberate));
    }
    h.push_str("</tbody></table>\n");
}

fn relationship_table(h: &mut String, items: &[RelationshipItem]) {
    h.push_str("<table><thead><tr><th>Pred.</th><th>Predecessor name</th><th>Succ.</th><th>Successor name</th><th>Type</th><th class=\"num\">Lag</th><th></th></tr></thead><tbody>\n");
    for i in items {
        let _ = write!(
            h,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"num\">{}</td><td>{}</td></tr>\n",
            esc(&i.predecessor),
            esc(&i.predecessor_name),
            esc(&i.successor),
            esc(&i.successor_name),
            esc(&i.relationship_type),
            esc(&i.lag),
            deliberate_cell(&i.deliberate)
);
    }
    h.push_str("</tbody></table>\n");
}

fn sheet_name(check: &Check) -> String {
    let clean: String = format!("{} {}", check.number, check.name).chars().filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\')).collect();
    clean.chars().take(31).collect()
}

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|c| (*c).to_owned()).collect()
}

/// The workbook: the summary sheet, then one sheet per failed check.
pub fn to_xlsx(report: &Report, contents: &Contents) -> Result<Vec<u8>> {
    let r = apply_contents(report, contents);
    let mut summary: Vec<Vec<String>> = Vec::new();
    for c in &r.checks {
        summary.push(vec![
            c.number.to_string(),
            c.name.clone(),
            c.what_counted.clone(),
            c.counted_text.clone(),
            c.result_text.clone(),
            c.target_text.clone(),
            c.state_text.clone(),
            c.not_counted_reason.clone().unwrap_or_default(),
        ]);
    }
    summary.push(vec![]);
    summary.push(row(&["Project", &format!("{} {}", r.project.id, r.project.name)]));
    summary.push(row(&["Data date", &r.project.data_date_text]));
    summary.push(row(&["Activities", &r.project.activities.to_string()]));
    summary.push(row(&["Relationships", &r.project.relationships.to_string()]));
    summary.push(row(&["Result", &r.summary.line]));
    if !r.fix_first.text.is_empty() {
        summary.push(row(&["Fix first", &r.fix_first.text]));
    }
    summary.push(row(&["Calculated", &format!("{} {} on {} UTC; {}", r.calculated.by, r.calculated.sam_version, r.calculated.at, r.calculated.basis)]));
    summary.push(row(&["Thresholds and targets from", &r.settings.source]));
    summary.push(row(&["High float over", &format!("{} working days ({})", super::texts::days(r.settings.large_float_days), r.settings.large_float)]));
    summary.push(row(&["High duration over", &format!("{} working days ({})", super::texts::days(r.settings.large_duration_days), r.settings.large_duration)]));
    if contents.review_and_deliberate {
        if !r.review_items.is_empty() {
            summary.push(vec![]);
            summary.push(row(&["Review items, not counted in the 14"]));
            for item in &r.review_items {
                summary.push(row(&[&item.title, &item.count_text]));
            }
        }
        if !r.deliberate.is_empty() {
            summary.push(vec![]);
            summary.push(row(&["Items marked deliberate", "Check", "Reason", "By", "Status"]));
            for d in &r.deliberate {
                summary.push(row(&[&d.item_text, &d.check_text, &d.mark.reason, &d.mark.by, &d.status_text]));
            }
        }
    }
    summary.push(vec![]);
    summary.push(row(&[&r.footer]));
    let mut sheets = vec![SheetData {
        name: "Summary".into(),
        headers: row(&["No.", "Check", "What is counted", "Counted", "Result", "Target", "Status", "Why not counted"]),
        rows: summary,
    }];
    for c in r.checks.iter().filter(|c| c.state == State::Fail) {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut headers = row(&["Activity", "Activity name", "Value"]);
        if c.number == 12 {
            headers = row(&["Activity", "Activity name", "Held by", "Finish before", "Moved by", "Where it breaks"]);
            for p in &r.critical_path_test.rows {
                rows.push(vec![p.id.clone(), p.name.clone(), p.note.clone().unwrap_or_default(), p.finish_before_text.clone(), p.moved_text.clone(), if p.is_break { "Yes".into() } else { String::new() }]);
            }
        } else if !c.relationships.is_empty() {
            headers = row(&["Predecessor", "Predecessor name", "Successor", "Successor name", "Type", "Lag", "Deliberate"]);
            for i in &c.relationships {
                rows.push(vec![
                    i.predecessor.clone(),
                    i.predecessor_name.clone(),
                    i.successor.clone(),
                    i.successor_name.clone(),
                    i.relationship_type.clone(),
                    i.lag.clone(),
                    i.deliberate.as_ref().map(|d| d.reason.clone()).unwrap_or_default(),
                ]);
            }
        } else {
            headers.push("Deliberate".into());
            for i in &c.activities {
                rows.push(vec![i.id.clone(), i.name.clone(), i.value.clone(), i.deliberate.as_ref().map(|d| d.reason.clone()).unwrap_or_default()]);
            }
        }
        if contents.how_to_fix || !c.means.is_empty() {
            rows.push(vec![]);
            rows.push(row(&["What it means", &c.means]));
            if contents.how_to_fix {
                rows.push(row(&["How to fix", &c.how_to_fix]));
            }
        }
        sheets.push(SheetData { name: sheet_name(c), headers, rows });
    }
    workbook_sheets(&sheets)
}
