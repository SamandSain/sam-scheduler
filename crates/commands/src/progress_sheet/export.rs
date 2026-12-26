//! Export: the unfinished work as an Excel workbook the field fills in (XP-EXPORT, XP-SHEET).
//!
//! One sheet per WBS element (or one sheet), the columns Activity, Activity Name, Planned Start, Planned Finish, then
//! the shaded, unlocked cells to fill: Actual Start, Actual Finish, Remaining (days), and when chosen % Complete and
//! Notes. The sheets are protected without a password so everything else stays as it is. A heading says what to fill,
//! the last row names the project, and a hidden sheet "SAM" holds the fingerprint (project ID and name, data date,
//! revision, export time and the column map). Cells SAM already knows (an actual start, remaining days) are filled in,
//! so a sheet handed back untouched changes nothing. Dates are real Excel dates formatted dd-mmm-yy. Reads the project;
//! writes only the new file.
use super::common::*;
use super::types::*;
use chrono::{Duration, NaiveDate};
use rust_xlsxwriter::{Color, DocProperties, ExcelDateTime, Format, Workbook, Worksheet};
use sam_domain::workspace::ProjectState;
use serde_json::json;
use std::collections::BTreeSet;

const FILL: u32 = 0xFFF2CC;
const HEAD: u32 = 0xD9E2F3;

fn xe(e: rust_xlsxwriter::XlsxError) -> String {
    format!("The workbook could not be written: {e}")
}

/// The activities a choice covers, as indexes into the project's activities (project order).
pub(super) fn select(state: &ProjectState, choice: &ActivityChoice) -> Result<Vec<usize>> {
    let doc = &state.document;
    let unfinished = |a: &sam_domain::schedule::Activity| a.status != "completed" && !derived_type(&a.activity_type);
    match choice {
        ActivityChoice::AllUnfinished => Ok(doc.input.activities.iter().enumerate().filter(|(_, a)| unfinished(a)).map(|(i, _)| i).collect()),
        ActivityChoice::StartingBy { date } => {
            let limit = iso_date(date).ok_or_else(|| format!("{date} is not a date. Give the date as YYYY-MM-DD."))?;
            let dates = current_dates(state);
            Ok(doc
.input
.activities
.iter()
.enumerate()
.filter(|(_, a)| unfinished(a))
.filter(|(_, a)| dates.get(&a.id).and_then(|d| d.start.as_deref()).and_then(iso_date).is_none_or(|start| start <= limit))
.map(|(i, _)| i)
.collect())
        }
        ActivityChoice::Given { ids } => {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for id in ids {
                let index = doc
.input
.activities
.iter()
.position(|a| &a.id == id)
.ok_or_else(|| format!("Activity {id} is not in this project. Nothing was exported."))?;
                if seen.insert(index) {
                    out.push(index);
                }
            }
            out.sort_unstable();
            Ok(out)
        }
    }
}

/// The worksheets for these activities.
struct Plan {
    sheets: Vec<(SheetPlan, Vec<usize>)>,
}

fn plan(state: &ProjectState, picked: &[usize], per_wbs: bool) -> Plan {
    let doc = &state.document;
    if !per_wbs {
        let sheet = SheetPlan { name: "Progress".into(), wbs_id: String::new(), wbs_name: String::new(), activities: picked.len() };
        return Plan { sheets: vec![(sheet, picked.to_vec())] };
    }
    // WBS elements in the project's own order; an activity under an unknown element follows them.
    let mut order: Vec<String> = doc.input.wbs.iter().map(|w| w.id.clone()).collect();
    for &i in picked {
        let wbs = &doc.input.activities[i].wbs;
        if !order.contains(wbs) {
            order.push(wbs.clone());
        }
    }
    let mut taken: Vec<String> = Vec::new();
    let mut sheets = Vec::new();
    for wbs in order {
        let members: Vec<usize> = picked.iter().copied().filter(|&i| doc.input.activities[i].wbs == wbs).collect();
        if members.is_empty() {
            continue;
        }
        let label = wbs_label(doc, &wbs);
        let name = sheet_name(&label, &taken);
        taken.push(name.clone());
        let wbs_name = doc.wbs_names.get(&wbs).cloned().unwrap_or_default();
        sheets.push((SheetPlan { name, wbs_id: wbs, wbs_name, activities: members.len() }, members));
    }
    Plan { sheets }
}

fn file_safe(name: &str) -> String {
    let text: String = name.chars().map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { ' ' } else { c }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the export window shows: the three counts, the default date and file name, and (given options) the worksheets
/// that would be written. `selected` are the activities chosen in Activities (the third choice).
pub fn summary(state: &ProjectState, selected: &[String], options: Option<&ExportOptions>) -> Result<ExportSummary> {
    let doc = &state.document;
    let data_date = doc.input.project.data_date.clone();
    let base = iso_date(&data_date).ok_or("The project's data date is not a date.")?;
    let default = base + Duration::days(21);
    let default_iso = default.format("%Y-%m-%d").to_string();
    let default_text = date_text(default);
    let count = |choice: &ActivityChoice| select(state, choice).map(|v| v.len());
    let given = if selected.is_empty() { 0 } else { count(&ActivityChoice::Given { ids: selected.to_vec() }).unwrap_or(0) };
    let by_date = count(&ActivityChoice::StartingBy { date: default_iso.clone() })?;
    let all = count(&ActivityChoice::AllUnfinished)?;
    let choices = vec![
        ChoiceCount { choice: "starting_by".into(), label: format!("Unfinished work starting by {default_text} (the next three weeks)"), count: by_date, text: activities_text(by_date) },
        ChoiceCount { choice: "all_unfinished".into(), label: "All unfinished work".into(), count: all, text: activities_text(all) },
        ChoiceCount {
            choice: "given".into(),
            label: "The activities chosen in Activities".into(),
            count: given,
            text: if given == 0 { "none chosen".into() } else { activities_text(given) },
        },
    ];
    let (activities, sheets) = match options {
        Some(options) => {
            let picked = select(state, &options.activities)?;
            let plan = plan(state, &picked, options.one_sheet_per_wbs);
            (picked.len(), plan.sheets.into_iter().map(|(s, _)| s).collect())
        }
        None => (0, Vec::new()),
    };
    Ok(ExportSummary {
        project_id: doc.input.project.id.clone(),
        project_name: doc.name.clone(),
        data_date,
        default_date: default_iso,
        default_file_name: format!("{} progress to {default_text}.xlsx", file_safe(&doc.name)),
        default_date_text: default_text,
        choices,
        activities,
        sheets,
        note: "The sheet carries this project's fingerprint and data date, so bringing it back checks it belongs here. Only the shaded cells are read back.".into(),
    })
}

fn heading(state: &ProjectState, options: &ExportOptions, label: &str) -> String {
    let name = &state.document.name;
    let what = match &options.activities {
        ActivityChoice::StartingBy { date } => match iso_date(date) {
            Some(d) => format!("progress for the weeks to {}", date_text(d)),
            None => "progress".into(),
        },
        ActivityChoice::AllUnfinished => "progress of all unfinished work".into(),
        ActivityChoice::Given { .. } => "progress of the chosen activities".into(),
    };
    if label.is_empty() { format!("{name}: {what}") } else { format!("{name}: {what} \u{b7} {label}") }
}

fn excel_date(date: NaiveDate) -> Result<ExcelDateTime> {
    use chrono::Datelike;
    ExcelDateTime::from_ymd(u16::try_from(date.year()).map_err(|_| "A date is outside Excel's range.".to_owned())?, date.month() as u8, date.day() as u8).map_err(xe)
}

/// The column keys the options give, in order.
fn columns(options: &ExportOptions) -> Vec<&'static str> {
    let mut keys = vec![COL_ACTIVITY, COL_NAME, COL_PLANNED_START, COL_PLANNED_FINISH];
    if options.columns.actuals {
        keys.extend([COL_ACTUAL_START, COL_ACTUAL_FINISH, COL_REMAINING]);
    }
    if options.columns.percent_complete {
        keys.push(COL_PERCENT);
    }
    if options.columns.notes {
        keys.push(COL_NOTES);
    }
    keys
}

/// The workbook's bytes and what it holds. `revision` and `exported_at` go into the fingerprint (the caller names the
/// time, so the same inputs give the same bytes).
pub fn build(state: &ProjectState, revision: i64, options: &ExportOptions, exported_at: &str) -> Result<(Vec<u8>, ExportReport)> {
    let doc = &state.document;
    let picked = select(state, &options.activities)?;
    if picked.is_empty() {
        return Err("No activity matches that choice, so there is nothing to put on a sheet. Nothing was exported.".into());
    }
    if !options.columns.actuals && !options.columns.percent_complete && !options.columns.notes {
        return Err("Choose at least one thing to fill in: the actuals, % Complete or a notes column. Nothing was exported.".into());
    }
    let plan = plan(state, &picked, options.one_sheet_per_wbs);
    let dates = current_dates(state);
    let day = day_minutes(doc)?;
    let keys = columns(options);
    let fill_start = keys.iter().position(|k| *k == COL_ACTUAL_START || *k == COL_PERCENT || *k == COL_NOTES).unwrap_or(keys.len());

    let mut book = Workbook::new();
    // A fixed creation time, so the same project gives the same bytes.
    book.set_properties(&DocProperties::new().set_creation_datetime(&ExcelDateTime::from_ymd(2000, 1, 1).map_err(xe)?));
    let title = Format::new().set_bold().set_font_size(14);
    let bold_head = Format::new().set_bold().set_background_color(Color::RGB(HEAD)).set_border_bottom(rust_xlsxwriter::FormatBorder::Thin);
    let fill_head = Format::new().set_bold().set_background_color(Color::RGB(FILL)).set_border_bottom(rust_xlsxwriter::FormatBorder::Thin);
    let date_locked = Format::new().set_num_format("dd-mmm-yy");
    let date_fill = Format::new().set_num_format("dd-mmm-yy").set_background_color(Color::RGB(FILL)).set_unlocked();
    let number_fill = Format::new().set_background_color(Color::RGB(FILL)).set_unlocked();
    let text_fill = Format::new().set_background_color(Color::RGB(FILL)).set_unlocked().set_text_wrap();
    let last_row_format = Format::new().set_italic();

    for (sheet, members) in &plan.sheets {
        let ws: &mut Worksheet = book.add_worksheet();
        ws.set_name(&sheet.name).map_err(xe)?;
        let label = if options.one_sheet_per_wbs { wbs_label(doc, &sheet.wbs_id) } else { String::new() };
        ws.write_string_with_format(0, 0, heading(state, options, &label), &title).map_err(xe)?;
        ws.write_string(1, 0, "Fill the shaded cells (dates as dd-mmm-yy, remaining duration in working days). Leave everything else as it is; the last row says which project this belongs to.").map_err(xe)?;
        for (c, key) in keys.iter().enumerate() {
            let format = if c >= fill_start { &fill_head } else { &bold_head };
            ws.write_string_with_format(2, c as u16, column_title(key), format).map_err(xe)?;
        }
        let mut row = 3u32;
        for &i in members {
            let a = &doc.input.activities[i];
            let now = dates.get(&a.id).cloned().unwrap_or_default();
            for (c, key) in keys.iter().enumerate() {
                let c = c as u16;
                match *key {
                    COL_ACTIVITY => {
                        ws.write_string(row, c, &a.id).map_err(xe)?;
                    }
                    COL_NAME => {
                        ws.write_string(row, c, doc.activity_names.get(&a.id).map_or("", String::as_str)).map_err(xe)?;
                    }
                    COL_PLANNED_START | COL_PLANNED_FINISH => {
                        let text = if *key == COL_PLANNED_START { &now.start } else { &now.finish };
                        if let Some(date) = text.as_deref().and_then(iso_date) {
                            ws.write_datetime_with_format(row, c, excel_date(date)?, &date_locked).map_err(xe)?;
                        }
                    }
                    COL_ACTUAL_START | COL_ACTUAL_FINISH => {
                        let actual = if *key == COL_ACTUAL_START { &a.actual_start } else { &a.actual_finish };
                        match actual.as_deref().and_then(iso_date) {
                            Some(date) => ws.write_datetime_with_format(row, c, excel_date(date)?, &date_fill).map_err(xe)?,
                            None => ws.write_blank(row, c, &date_fill).map_err(xe)?,
                        };
                    }
                    COL_REMAINING => {
                        if a.status == "not_started" {
                            ws.write_blank(row, c, &number_fill).map_err(xe)?;
                        } else {
                            let minutes = a.remaining_duration_hours.map_or(0, |h| i64::from(h.minutes()));
                            ws.write_number_with_format(row, c, minutes as f64 / day as f64, &number_fill).map_err(xe)?;
                        }
                    }
                    COL_PERCENT => {
                        match a.physical_percent_complete.as_deref().and_then(|p| p.trim().parse::<f64>().ok()).filter(|p| *p != 0.0) {
                            Some(p) => ws.write_number_with_format(row, c, p, &number_fill).map_err(xe)?,
                            None => ws.write_blank(row, c, &number_fill).map_err(xe)?,
                        };
                    }
                    COL_NOTES => {
                        ws.write_blank(row, c, &text_fill).map_err(xe)?;
                    }
                    _ => {}
                }
            }
            row += 1;
        }
        ws.write_string_with_format(row + 1, 0, format!("{LAST_ROW}{}: {}.", doc.input.project.id, doc.name), &last_row_format).map_err(xe)?;
        for (c, key) in keys.iter().enumerate() {
            let width = match *key {
                COL_ACTIVITY => 12.0,
                COL_NAME => 38.0,
                COL_NOTES => 36.0,
                COL_REMAINING => 17.0,
                _ => 14.0,
            };
            ws.set_column_width(c as u16, width).map_err(xe)?;
        }
        ws.set_freeze_panes(3, 2).map_err(xe)?;
        // Printed for the site (end test pass, 4 Dec 2026: Excel printed it portrait with the shaded columns on a page of their
        // own, 12 pages for 4 sheets): landscape, every column on one page across, the headings again on every page.
        ws.set_landscape();
        ws.set_print_fit_to_pages(1, 0);
        ws.set_repeat_rows(0, 2).map_err(xe)?;
        // Protected without a password: the planned cells and headings stay as they are; the shaded cells are unlocked.
        ws.protect();
    }

    // The fingerprint.
    let ws = book.add_worksheet();
    ws.set_name(FINGERPRINT_SHEET).map_err(xe)?;
    let column_map: Vec<_> = keys.iter().enumerate().map(|(c, k)| json!({"key": k, "title": column_title(k), "column": c})).collect();
    let mut facts: Vec<(&str, String, String)> = vec![
        ("format", FORMAT.into(), String::new()),
        ("project_id", doc.input.project.id.clone(), String::new()),
        ("project_name", doc.name.clone(), String::new()),
        ("data_date", doc.input.project.data_date.clone(), String::new()),
        ("progress_to", match &options.activities { ActivityChoice::StartingBy { date } => date.clone(), _ => String::new() }, String::new()),
        ("revision", revision.to_string(), String::new()),
        ("exported_at", exported_at.to_owned(), String::new()),
        ("day_minutes", day.to_string(), String::new()),
        ("header_row", "3".into(), String::new()),
        ("columns", serde_json::to_string(&column_map).map_err(|e| e.to_string())?, String::new()),
    ];
    for (sheet, _) in &plan.sheets {
        facts.push(("sheet", sheet.name.clone(), sheet.wbs_id.clone()));
    }
    for (r, (key, value, extra)) in facts.iter().enumerate() {
        ws.write_string(r as u32, 0, *key).map_err(xe)?;
        ws.write_string(r as u32, 1, value).map_err(xe)?;
        if !extra.is_empty() {
            ws.write_string(r as u32, 2, extra).map_err(xe)?;
        }
    }
    ws.set_hidden(true);
    ws.protect();

    let bytes = book.save_to_buffer().map_err(xe)?;
    let sheets: Vec<SheetPlan> = plan.sheets.into_iter().map(|(s, _)| s).collect();
    let report = ExportReport {
        file: options.file.clone(),
        project_id: doc.input.project.id.clone(),
        activities: picked.len(),
        columns: keys.iter().map(|k| column_title(k).to_owned()).collect(),
        bytes: bytes.len(),
        sha256: sam_domain::sha256(&bytes),
        text: format!(
            "{} on {} saved to {}.",
            activities_text(picked.len()),
            if sheets.len() == 1 { "1 sheet".to_owned() } else { format!("{} sheets", sheets.len()) },
            options.file
),
        sheets,
    };
    Ok((bytes, report))
}

/// The workbook for the new file `options.file` names, as bytes (the name must end in.xlsx), and what it holds: what
/// `write_new` makes before it writes, for a caller with no file system (the browser downloads the bytes).
pub fn build_new(state: &ProjectState, revision: i64, options: &ExportOptions, exported_at: &str) -> Result<(Vec<u8>, ExportReport)> {
    let path = std::path::Path::new(&options.file);
    if path.extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("xlsx")) {
        return Err("Name the file with .xlsx at the end. Nothing was exported.".into());
    }
    build(state, revision, options, exported_at)
}

/// Builds the workbook and writes it to the new file (an existing file is never replaced).
pub fn write_new(state: &ProjectState, revision: i64, options: &ExportOptions, exported_at: &str) -> Result<ExportReport> {
    let path = std::path::Path::new(&options.file);
    let (bytes, report) = build_new(state, revision, options, exported_at)?;
    sam_domain::safe_files::write_new(path, &bytes)?;
    Ok(report)
}

/// The time to write into a new sheet's fingerprint: now, "YYYY-MM-DD HH:MM".
pub fn exported_now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}
