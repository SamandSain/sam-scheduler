//! Critical Activities: the longest path in order, then activities with total float of the chosen days or less, by total
//! float.
use super::Header;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CriticalRow {
    pub activity_id: String,
    pub name: String,
    pub wbs: String,
    pub status: String,
    pub start: String,
    pub finish: String,
    pub remaining_days: f64,
    pub total_float_days: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CriticalReport {
    pub header: Header,
    /// The longest path from the start to the finish, in path order: by the relationships between its activities, ties by the earlier remaining start, finish and Activity ID.
    pub longest_path: Vec<CriticalRow>,
    /// Not on the longest path, with total float of `float_limit_days` or less, least float first.
    pub low_float: Vec<CriticalRow>,
    pub float_limit_days: u32,
    /// How the path was found: "the longest path of the last Schedule" or "activities with no total float".
    pub path_basis: String,
}

use super::read::{Act, Ctx, day, length_text, said_actual, show, started};
use sam_lang::{tr, trs};
use super::Options;
use crate::Result;
use crate::report_page::{Align, Cell, Column, Page, Row, Tone};

fn row_of(ctx: &Ctx, a: &Act) -> CriticalRow {
    CriticalRow {
        activity_id: a.id.clone(),
        name: a.name.clone(),
        wbs: a.wbs.clone(),
        status: a.status.clone(),
        start: day(&a.start).to_owned(),
        finish: day(&a.finish).to_owned(),
        remaining_days: ctx.days_of(a.remaining_minutes),
        total_float_days: a.total_float.map(|t| ctx.days_of(t)),
    }
}

pub(super) fn build(ctx: &Ctx, opts: &Options) -> Result<CriticalReport> {
    let limit = i64::from(opts.critical_float_days) * ctx.per_day;
    let path: Vec<&Act> = ctx.now.acts.iter().filter(|a| a.ordinary() && a.on_path && !a.completed()).collect();
    let path = ctx.in_path_order(path);
    let mut low: Vec<&Act> = ctx.now.acts.iter().filter(|a| a.ordinary() && !a.on_path && !a.completed() && a.total_float.is_some_and(|t| t <= limit)).collect();
    low.sort_by(|a, b| (a.total_float, a.start.as_str(), a.id.as_str()).cmp(&(b.total_float, b.start.as_str(), b.id.as_str())));
    let longest = ctx.now.acts.iter().any(|a| a.on_path);
    Ok(CriticalReport {
        header: ctx.header("Critical Activities"),
        longest_path: path.into_iter().map(|a| row_of(ctx, a)).collect(),
        low_float: low.into_iter().map(|a| row_of(ctx, a)).collect(),
        float_limit_days: opts.critical_float_days,
        path_basis: if longest { "the longest path of the last Schedule".into() } else { "activities with no total float".into() },
    })
}

pub(super) fn page(report: &CriticalReport, printed: &str) -> Page {
    let h = &report.header;
    let mut page = Page::new(&h.title, &format!("{} \u{00B7} {}", h.project_name, h.project_id), printed);
    page.meta.push(trs(format!("Data date {}", show(&h.data_date))));
    page.meta.push(trs(format!("The longest path, then total float of {} working days or less", report.float_limit_days)));
    let col = |t: &str, share: f32, align: Align| Column { title: tr(t).into(), share, align, ticks: vec![] };
    page.table.columns = vec![
        col("Activity", 5.0, Align::Left),
        col("Name", 16.0, Align::Left),
        col("Status", 5.0, Align::Left),
        col("Start", 5.5, Align::Left),
        col("Finish", 5.5, Align::Left),
        col("Remaining", 4.0, Align::Right),
        col("Total float", 4.0, Align::Right),
    ];
    let mut section = |label: String, rows: &[CriticalRow], none: &str| {
        page.table.rows.push(Row::Band { label });
        if rows.is_empty() {
            page.table.rows.push(Row::Cells { cells: vec![Cell::Empty, Cell::Note(tr(none).to_owned())] });
        }
        for r in rows {
            let float = match r.total_float_days {
                Some(f) if f < 0.0 => Cell::Mark { text: length_text(f), tone: Tone::Red },
                Some(f) => Cell::Number(length_text(f)),
                None => Cell::Empty,
            };
            page.table.rows.push(Row::Cells {
                cells: vec![
                    Cell::Text(r.activity_id.clone()),
                    Cell::Text(r.name.clone()),
                    Cell::Text(tr(status_words(&r.status)).into()),
                    Cell::Date(said_actual(&r.start, started(&r.status))),
                    Cell::Date(said_actual(&r.finish, r.status == "completed")),
                    Cell::Number(length_text(r.remaining_days)),
                    float,
                ],
            });
        }
    };
    section(trs(format!("The longest path, in order ({})", report.longest_path.len())), &report.longest_path, "No activity is on the longest path.");
    section(trs(format!("Total float of {} working days or less, least float first ({})", report.float_limit_days, report.low_float.len())), &report.low_float, "No other activity has so little float.");
    page
}

pub(super) fn status_words(status: &str) -> &'static str {
    match status {
        "in_progress" => "In progress",
        "completed" => "Complete",
        _ => "Not started",
    }
}
