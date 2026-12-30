//! Exports of a Schedule Health report: JSON (the report itself, the same data the command line and the agent operation
//! return), one HTML page, and an Excel workbook (the summary sheet, then one sheet per failed check). PDF goes through the
//! shared report page writer (crate::printed_pages). The three Contents switches drop the items behind each
//! failed check, how to fix each, and the review items with the deliberate marks; the 14 results, the project, its data
//! date, the thresholds and targets and the SAM version are always included.
use super::{report::*, said};
use crate::Result;
use sam_exchange::xlsx_table::{SheetData, workbook_sheets};
use std::fmt::Write as _;
use sam_lang::{told, tr, trs};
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
            Ok(crate::report_page::pdf(&marks, &trs(format!("{} Schedule Health", report.project.id))))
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
    format!("<span class=\"chip {class}\">{}</span>", esc(tr(&check.state_text)))
}

fn deliberate_cell(note: &Option<DeliberateNote>) -> String {
    match note {
        Some(n) => format!("<span class=\"deliberate\">{}</span>", esc(&trs(format!("deliberate: {}", n.reason)))),
        None => String::new(),
    }
}

/// One page: project line, summary, fix first, the 14 checks, each failed check's detail and items, review items,
/// deliberate items with their reasons, thresholds and targets, project, data date and SAM version.
pub fn to_html(report: &Report, contents: &Contents) -> String {
    let r = apply_contents(report, contents);
    let mut h = String::new();
    let title = trs(format!("Schedule Health: {} {}", r.project.id, r.project.name));
    let _ = write!(
        h,
        "<!doctype html>\n<html {lang}><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n<style>\
:root{{--ink:#17252f;--muted:#5a6d7b;--line:#d5e0e7;--pass:#1b7a43;--fail:#b3261e;--na:#6b7a86;--rev:#8a5a00;--bg:#ffffff;--band:#f6f9fb}}\
@media (prefers-color-scheme: dark){{:root{{--ink:#e6eef3;--muted:#9fb0bc;--line:#34444f;--pass:#58c27d;--fail:#ff8a80;--na:#9fb0bc;--rev:#e5b45c;--bg:#14202a;--band:#1b2a35}}}}\
body{{font:14px/1.5 system-ui,Segoe UI,Arial,sans-serif;color:var(--ink);background:var(--bg);margin:0;padding:24px 16px}}\
main{{max-width:1100px;margin:0 auto}}h1{{font-size:22px;margin:0 0 4px}}h2{{font-size:17px;margin:28px 0 8px}}h3{{font-size:15px;margin:20px 0 6px}}\
.muted{{color:var(--muted)}}table{{border-collapse:collapse;width:100%;margin:8px 0}}th,td{{border-bottom:1px solid var(--line);padding:5px 8px;text-align:start;vertical-align:top}}\
th{{font-weight:600}}td.num,th.num{{text-align:end;white-space:nowrap}}tr:nth-child(even) td{{background:var(--band)}}\
.chip{{display:inline-block;border-radius:10px;padding:1px 9px;font-size:12px;font-weight:600;border:1px solid currentColor}}\
.chip.pass{{color:var(--pass)}}.chip.fail{{color:var(--fail)}}.chip.na{{color:var(--na)}}.chip.rvw{{color:var(--rev)}}\
.deliberate{{color:var(--rev);font-size:12px}}.bad{{color:var(--fail);font-weight:600}}.sum span{{margin-inline-end:10px}}\
@media (max-width:640px){{table{{font-size:12px}}}}\
</style></head><body><main>\n",
        lang = sam_lang::html_language(),
        title = esc(&title)
);
    let _ = write!(h, "<h1>{}</h1>\n", esc(&title));
    let about = [
        trs(format!("Data date {}", r.project.data_date_text)),
        trs(format!("{} activities, {} relationships", r.project.activities, r.project.relationships)),
        trs(format!("calculated by {} {} on {}", r.calculated.by, r.calculated.sam_version, r.calculated.at)),
        told(&r.calculated.basis).into(),
        trs(format!("thresholds and targets from {}", r.settings.source)),
    ];
    let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&about.join(" \u{b7} ")));
    let _ = write!(h, "<p class=\"sum\"><span class=\"chip pass\">{}</span><span class=\"chip fail\">{}</span>", esc(&trs(r.summary.pass_text.clone())), esc(&trs(r.summary.fail_text.clone())));
    if !r.summary.not_counted_text.is_empty() {
        let _ = write!(h, "<span class=\"chip na\">{}</span>", esc(&trs(r.summary.not_counted_text.clone())));
    }
    let _ = write!(h, "<strong>{}</strong></p>\n", esc(&trs(r.summary.line.clone())));
    if !r.fix_first.text.is_empty() {
        let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&said::fix_first(&r.fix_first)));
    }
    head(&mut h, &["No.", "Check", "What is counted", "Counted", "Result", "Target", ""], &[0, 3, 4, 5]);
    for c in &r.checks {
        let _ = write!(
            h,
            "<tr><td class=\"num\">{}</td><td>{}</td><td class=\"muted\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num muted\">{}</td><td>{}</td></tr>\n",
            c.number,
            esc(&told(&c.name)),
            esc(&said::counted(c)),
            esc(&said::value(&c.counted_text)),
            esc(&said::value(&c.result_text)),
            esc(&said::value(&c.target_text)),
            chip(c)
);
    }
    h.push_str("</tbody></table>\n");
    if contents.review_and_deliberate && !r.review_items.is_empty() {
        h2(&mut h, "Review items, not counted in the 14");
        muted(&mut h, "A reviewer will ask about these.");
        h.push_str("<table><tbody>\n");
        for item in &r.review_items {
            let _ = write!(h, "<tr><td>{}</td><td class=\"num\">{}</td><td><span class=\"chip rvw\">{}</span></td></tr>\n", esc(&told(&item.title)), esc(&trs(item.count_text.clone())), esc(tr("Review")));
        }
        h.push_str("</tbody></table>\n");
        for item in r.review_items.iter().filter(|i| i.count > 0) {
            let _ = write!(h, "<h3>{}</h3>\n", esc(&told(&item.title)));
            if item.unit == "relationships" {
                relationship_table(&mut h, &item.relationships);
            } else {
                activity_table(&mut h, &item.activities, "Detail");
            }
        }
    }
    if contents.review_and_deliberate && !r.deliberate.is_empty() {
        h2(&mut h, "Items marked deliberate");
        muted(&mut h, "Still counted above; the planner says each is right on purpose.");
        head(&mut h, &["Check", "Item", "Reason", "By", "Status"], &[]);
        for d in &r.deliberate {
            let _ = write!(
                h,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{} {}</td><td>{}</td></tr>\n",
                esc(&told(&d.check_text)),
                esc(&d.item_text),
                esc(&d.mark.reason),
                esc(&d.mark.by),
                esc(&d.mark.at),
                esc(&told(&d.status_text))
);
        }
        h.push_str("</tbody></table>\n");
    }
    let failed: Vec<&Check> = r.checks.iter().filter(|c| c.state == State::Fail).collect();
    if !failed.is_empty() {
        h2(&mut h, "Failed checks");
    }
    for c in failed {
        let _ = write!(h, "<h3>{}</h3>\n<p>{}</p>\n", esc(&said::headline(c)), esc(&told(&c.means)));
        if contents.how_to_fix {
            let _ = write!(h, "<p><strong>{}</strong> {}</p>\n", esc(tr("How to fix.")), esc(&told(&c.how_to_fix)));
        }
        if c.number == 12 {
            let t = &r.critical_path_test;
            let _ = write!(h, "<p>{}</p>\n", esc(&told(&t.explanation)));
            if contents.items && !t.rows.is_empty() {
                head(&mut h, &["Activity", "Activity name", "What holds it", "Finish before", "Moved by"], &[4]);
                for row in &t.rows {
                    let class = if row.is_break { " class=\"bad\"" } else { "" };
                    let _ = write!(
                        h,
                        "<tr><td{class}>{}</td><td{class}>{}</td><td>{}</td><td>{}</td><td class=\"num\"{class}>{}</td></tr>\n",
                        esc(&row.id),
                        esc(&row.name),
                        esc(&told(row.note.as_deref().unwrap_or(""))),
                        esc(&sam_lang::day(row.finish_before_text.clone())),
                        esc(&row.moved_text)
);
                }
                h.push_str("</tbody></table>\n");
                let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&told(&t.rows_note)));
            }
        } else if !c.relationships.is_empty() {
            relationship_table(&mut h, &c.relationships);
            let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&said::items_note(&c.items_note, true)));
        } else if !c.activities.is_empty() {
            activity_table(&mut h, &c.activities, "Value");
            let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&said::items_note(&c.items_note, true)));
        }
    }
    // Checks 13 and not-counted checks are explained too.
    for c in r.checks.iter().filter(|c| c.state != State::Fail && (c.number == 13 || c.state == State::NotCounted)) {
        if c.state == State::NotCounted || c.number == 13 {
            let _ = write!(h, "<h3>{}</h3>\n<p>{}</p>\n", esc(&said::headline(c)), esc(&told(&c.means)));
            if c.number == 13 && c.state != State::NotCounted {
                let i = &r.critical_path_length_index;
                let line = trs(format!(
                    "Path length {} days ({}); float to the target {} days ({}); index {} = {}.",
                    i.path_length_days.map_or(String::new(), super::texts::days),
                    said::from_to(&i.from_to_text),
                    i.float_days.map_or(String::new(), super::texts::days),
                    said::item(&i.float_note),
                    i.index_text,
                    i.sum_text
));
                let _ = write!(h, "<p>{}</p>\n", esc(&line));
            }
            if contents.how_to_fix && c.state == State::NotCounted {
                let _ = write!(h, "<p><strong>{}</strong> {}</p>\n", esc(tr("How to fix.")), esc(&told(&c.how_to_fix)));
            }
        }
    }
    h2(&mut h, "Thresholds and targets used");
    head(&mut h, &["No.", "Check", "Target"], &[0]);
    for t in &r.settings.targets {
        let _ = write!(h, "<tr><td class=\"num\">{}</td><td>{}</td><td>{}</td></tr>\n", t.number, esc(tr(&t.name)), esc(&said::value(&t.text)));
    }
    h.push_str("</tbody></table>\n");
    let used = [
        trs(format!("High float over {} working days ({}).", super::texts::days(r.settings.large_float_days), r.settings.large_float)),
        trs(format!("High duration over {} working days ({}).", super::texts::days(r.settings.large_duration_days), r.settings.large_duration)),
        trs(format!("The critical path test adds {} working days.", r.settings.test_days)),
        trs(format!("A working day is {} hours on calendar {}.", super::texts::days(r.project.hours_per_day), r.project.calendar)),
    ];
    let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(&used.join(" ")));
    let _ = write!(h, "<p class=\"muted\">{} · SAM Scheduler {}</p>\n</main></body></html>\n", esc(&told(&r.footer)), esc(&r.calculated.sam_version));
    sam_lang::signed_html(h)
}

/// The start of a table with SAM's headings; `numbers` are the columns that hold numbers.
fn head(h: &mut String, headings: &[&str], numbers: &[usize]) {
    h.push_str("<table><thead><tr>");
    for (n, heading) in headings.iter().enumerate() {
        let class = if numbers.contains(&n) { " class=\"num\"" } else { "" };
        let _ = write!(h, "<th{class}>{}</th>", esc(tr(heading)));
    }
    h.push_str("</tr></thead><tbody>\n");
}

fn h2(h: &mut String, heading: &str) {
    let _ = write!(h, "<h2>{}</h2>\n", esc(tr(heading)));
}

fn muted(h: &mut String, sentence: &str) {
    let _ = write!(h, "<p class=\"muted\">{}</p>\n", esc(tr(sentence)));
}

fn activity_table(h: &mut String, items: &[ActivityItem], value_title: &str) {
    head(h, &["Activity", "Activity name", value_title, ""], &[]);
    for i in items {
        let _ = write!(h, "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n", esc(&i.id), esc(&i.name), esc(&said::item(&i.value)), deliberate_cell(&i.deliberate));
    }
    h.push_str("</tbody></table>\n");
}

fn relationship_table(h: &mut String, items: &[RelationshipItem]) {
    head(h, &["Pred.", "Predecessor name", "Succ.", "Successor name", "Type", "Lag", ""], &[5]);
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
    crate::report_page::sheet_title(&format!("{} {}", check.number, told(&check.name)))
}

/// A row whose words are SAM's: headings, or an item and what SAM says of it.
fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|c| told(*c).into()).collect()
}

/// An item of the summary with a value that is a name or is said already.
fn item(name: &str, value: String) -> Vec<String> {
    vec![tr(name).into(), value]
}

/// The workbook: the summary sheet, then one sheet per failed check.
pub fn to_xlsx(report: &Report, contents: &Contents) -> Result<Vec<u8>> {
    let r = apply_contents(report, contents);
    let mut summary: Vec<Vec<String>> = Vec::new();
    for c in &r.checks {
        summary.push(vec![
            c.number.to_string(),
            told(&c.name).into(),
            said::counted(c),
            said::value(&c.counted_text),
            said::value(&c.result_text),
            said::value(&c.target_text),
            told(&c.state_text).into(),
            c.not_counted_reason.as_deref().map(|why| told(why).into()).unwrap_or_default(),
        ]);
    }
    summary.push(vec![]);
    summary.push(item("Project", format!("{} {}", r.project.id, r.project.name)));
    summary.push(item("Data date", sam_lang::day(r.project.data_date_text.clone())));
    summary.push(row(&["Activities", &r.project.activities.to_string()]));
    summary.push(row(&["Relationships", &r.project.relationships.to_string()]));
    summary.push(item("Result", trs(r.summary.line.clone())));
    if !r.fix_first.text.is_empty() {
        summary.push(item("Fix first", said::fix_first(&r.fix_first)));
    }
    summary.push(item("Calculated", format!("{}; {}", trs(format!("by {} {} on {}", r.calculated.by, r.calculated.sam_version, r.calculated.at)), told(&r.calculated.basis))));
    summary.push(item("Thresholds and targets from", told(&r.settings.source).into()));
    summary.push(item("High float over", trs(format!("{} working days ({})", super::texts::days(r.settings.large_float_days), told(&r.settings.large_float)))));
    summary.push(item("High duration over", trs(format!("{} working days ({})", super::texts::days(r.settings.large_duration_days), told(&r.settings.large_duration)))));
    if contents.review_and_deliberate {
        if !r.review_items.is_empty() {
            summary.push(vec![]);
            summary.push(row(&["Review items, not counted in the 14"]));
            for item in &r.review_items {
                summary.push(vec![told(&item.title).into(), trs(item.count_text.clone())]);
            }
        }
        if !r.deliberate.is_empty() {
            summary.push(vec![]);
            summary.push(row(&["Items marked deliberate", "Check", "Reason", "By", "Status"]));
            for d in &r.deliberate {
                summary.push(vec![d.item_text.clone(), told(&d.check_text).into(), d.mark.reason.clone(), d.mark.by.clone(), told(&d.status_text).into()]);
            }
        }
    }
    summary.push(vec![]);
    summary.push(row(&[&r.footer]));
    let mut sheets = vec![SheetData {
        name: crate::report_page::sheet_title(tr("Summary")),
        headers: row(&["No.", "Check", "What is counted", "Counted", "Result", "Target", "Status", "Why not counted"]),
        rows: summary,
    }];
    for c in r.checks.iter().filter(|c| c.state == State::Fail) {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut headers = row(&["Activity", "Activity name", "Value"]);
        if c.number == 12 {
            headers = row(&["Activity", "Activity name", "What holds it", "Finish before", "Moved by", "Where it breaks"]);
            for p in &r.critical_path_test.rows {
                rows.push(vec![p.id.clone(), p.name.clone(), p.note.as_deref().map(|n| told(n).into()).unwrap_or_default(), sam_lang::day(p.finish_before_text.clone()), p.moved_text.clone(), if p.is_break { tr("Yes").into() } else { String::new() }]);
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
            headers.push(tr("Deliberate").into());
            for i in &c.activities {
                rows.push(vec![i.id.clone(), i.name.clone(), said::item(&i.value), i.deliberate.as_ref().map(|d| d.reason.clone()).unwrap_or_default()]);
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
