//! Milestones: every milestone with its baseline date, forecast date, variance and status.
use super::{BaselineUsed, Header};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MilestoneRow {
    pub activity_id: String,
    pub name: String,
    /// start or finish.
    pub milestone: String,
    pub baseline_date: Option<String>,
    /// YYYY-MM-DD: the actual date when it happened, else the forecast.
    pub forecast_date: String,
    /// Working days, negative = later than the baseline; none without a baseline date.
    pub variance_days: Option<f64>,
    /// Done, Late, On time, Early, or No baseline.
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MilestonesReport {
    pub header: Header,
    pub baseline: Option<BaselineUsed>,
    pub rows: Vec<MilestoneRow>,
    pub late: usize,
    pub total: usize,
}

use super::read::{Ctx, day, days_text, said, said_actual, show};
use sam_lang::{tr, trs};
use crate::Result;
use crate::report_page::{Align, Cell, Column, Page, Row, Tone};

pub(super) fn build(ctx: &Ctx) -> Result<MilestonesReport> {
    let mut rows = vec![];
    let mut late = 0;
    for a in ctx.now.acts.iter().filter(|a| a.milestone()) {
        let finish_milestone = a.ty == "finish_milestone";
        let forecast = if finish_milestone { &a.finish } else { &a.start };
        if forecast.is_empty() {
            continue;
        }
        let base = ctx.base.as_ref().and_then(|b| b.view.get(&a.id)).map(|b| if finish_milestone { b.finish.clone() } else { b.start.clone() }).filter(|d| !d.is_empty());
        let variance = match &base {
            Some(b) => Some(ctx.working_days(forecast, b)?),
            None => None,
        };
        if variance.is_some_and(|v| v < 0.0) {
            late += 1;
        }
        let status = match variance {
            _ if a.completed() => "Done",
            None => "No baseline",
            Some(v) if v < 0.0 => "Late",
            Some(v) if v > 0.0 => "Early",
            Some(_) => "On time",
        };
        rows.push(MilestoneRow {
            activity_id: a.id.clone(),
            name: a.name.clone(),
            milestone: if finish_milestone { "finish" } else { "start" }.into(),
            baseline_date: base.as_deref().map(|b| day(b).to_owned()),
            forecast_date: day(forecast).to_owned(),
            variance_days: variance,
            status: status.into(),
        });
    }
    rows.sort_by(|a, b| (a.forecast_date.as_str(), a.activity_id.as_str()).cmp(&(b.forecast_date.as_str(), b.activity_id.as_str())));
    let total = rows.len();
    Ok(MilestonesReport { header: ctx.header("Milestones"), baseline: ctx.base.as_ref().map(|b| b.used.clone()), rows, late, total })
}

pub(super) fn page(report: &MilestonesReport, printed: &str) -> Page {
    let h = &report.header;
    let mut page = Page::new(&h.title, &format!("{} \u{00B7} {}", h.project_name, h.project_id), printed);
    page.meta.push(trs(format!("Data date {}", show(&h.data_date))));
    match &report.baseline {
        Some(b) => page.meta.push(trs(format!("Against Project Baseline {} ({})", b.name, show(&b.date)))),
        None => page.meta.push(tr("The project has no baseline, so there is nothing to measure against").into()),
    }
    page.meta.push(tr("Working days; negative = later than the baseline").into());
    let col = |t: &str, share: f32, align: Align| Column { title: tr(t).into(), share, align, ticks: vec![] };
    page.table.columns = vec![
        col("Activity", 5.0, Align::Left),
        col("Name", 16.0, Align::Left),
        col("Baseline", 5.5, Align::Left),
        col("Forecast", 5.5, Align::Left),
        col("Variance", 4.0, Align::Right),
        col("Status", 5.0, Align::Left),
    ];
    if report.rows.is_empty() {
        page.notes.push(tr("The project has no milestones.").into());
    }
    for r in &report.rows {
        let var = match r.variance_days {
            Some(v) if v < 0.0 => Cell::Mark { text: days_text(v), tone: Tone::Red },
            Some(v) if v > 0.0 => Cell::Mark { text: days_text(v), tone: Tone::Green },
            Some(v) => Cell::Number(days_text(v)),
            None => Cell::Empty,
        };
        let status = match r.status.as_str() {
            "Late" => Cell::Mark { text: tr("Late").into(), tone: Tone::Red },
            "Early" => Cell::Mark { text: tr("Early").into(), tone: Tone::Green },
            other => Cell::Text(tr(other).to_owned()),
        };
        page.table.rows.push(Row::Cells {
            cells: vec![
                Cell::Text(r.activity_id.clone()),
                Cell::Text(r.name.clone()),
                r.baseline_date.as_deref().map_or(Cell::Empty, |d| Cell::Date(said(d))),
                Cell::Date(said_actual(&r.forecast_date, r.status == "Done")),
                var,
                status,
            ],
        });
    }
    page
}
