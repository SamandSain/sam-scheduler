//! Baseline Variance: the finish against the baseline first, then every activity's start and finish variance, largest
//! finish slip first. Without a project baseline the report says so and stops.
use super::Header;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VarianceFigures {
    pub baseline_finish: String,
    pub forecast_finish: String,
    /// Working days, negative = later than the baseline.
    pub finish_variance_days: f64,
    pub milestones_late: usize,
    pub milestones_total: usize,
    /// Absent before any work is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earned_schedule: Option<super::earned_schedule::EarnedSchedule>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VarianceRow {
    pub activity_id: String,
    pub name: String,
    pub baseline_start: String,
    pub start: String,
    /// Working days, negative = later than the baseline.
    pub start_variance_days: f64,
    pub baseline_finish: String,
    pub finish: String,
    pub finish_variance_days: f64,
    /// not_started, in_progress or completed: whether the start and finish are actual dates.
    #[serde(default)]
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VarianceReport {
    pub header: Header,
    /// Set when the project has no baseline: the plain-words reason the report stops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figures: Option<VarianceFigures>,
    pub rows: Vec<VarianceRow>,
}

use super::read::{Ctx, day, days_text, length_text, said, said_actual, show, started};
use sam_lang::{tr, trs};
use super::Options;
use crate::Result;
use crate::report_page::{Align, Cell, Column, Figure, Page, Row, Tone};

pub(super) fn build(ctx: &Ctx, opts: &Options) -> Result<VarianceReport> {
    let header = ctx.header("Baseline Variance");
    let Some(base) = &ctx.base else {
        return Ok(VarianceReport {
            header,
            message: Some("This project has no baseline, so there is nothing to measure the schedule against. Assign the approved schedule as the project baseline (Project > Assign Baselines...) and run the report again.".into()),
            figures: None,
            rows: vec![],
        });
    };
    let mut rows = vec![];
    for a in &ctx.now.acts {
        if !a.ordinary() || (opts.only_unfinished && a.completed()) || a.start.is_empty() || a.finish.is_empty() {
            continue;
        }
        let Some(b) = base.view.get(&a.id) else { continue };
        if b.start.is_empty() || b.finish.is_empty() {
            continue;
        }
        rows.push(VarianceRow {
            activity_id: a.id.clone(),
            name: a.name.clone(),
            baseline_start: day(&b.start).to_owned(),
            start: day(&a.start).to_owned(),
            start_variance_days: ctx.working_days(&a.start, &b.start)?,
            baseline_finish: day(&b.finish).to_owned(),
            finish: day(&a.finish).to_owned(),
            finish_variance_days: ctx.working_days(&a.finish, &b.finish)?,
            status: a.status.clone(),
        });
    }
    // The largest finish slip first (the most negative variance), then the largest start slip, then the Activity ID.
    rows.sort_by(|a, b| {
        a.finish_variance_days
.partial_cmp(&b.finish_variance_days)
.unwrap_or(std::cmp::Ordering::Equal)
.then(a.start_variance_days.partial_cmp(&b.start_variance_days).unwrap_or(std::cmp::Ordering::Equal))
.then(a.activity_id.cmp(&b.activity_id))
    });
    let milestones = super::milestones::build(ctx)?;
    let (baseline_finish, forecast_finish) = match (&base.view.finish, &ctx.now.finish) {
        (Some(b), Some(f)) => (b.clone(), f.clone()),
        _ => return Err("The project finish could not be read from the calculation or the baseline.".into()),
    };
    let figures = VarianceFigures {
        finish_variance_days: ctx.working_days(&forecast_finish, &baseline_finish)?,
        baseline_finish: day(&baseline_finish).to_owned(),
        forecast_finish: day(&forecast_finish).to_owned(),
        milestones_late: milestones.late,
        milestones_total: milestones.total,
        earned_schedule: super::earned_schedule::build(ctx)?,
    };
    Ok(VarianceReport { header, message: None, figures: Some(figures), rows })
}

fn var_cell(v: f64) -> Cell {
    if v < 0.0 {
        Cell::Mark { text: days_text(v), tone: Tone::Red }
    } else if v > 0.0 {
        Cell::Mark { text: days_text(v), tone: Tone::Green }
    } else {
        Cell::Number(days_text(v))
    }
}

pub(super) fn page(report: &VarianceReport, printed: &str) -> Page {
    let h = &report.header;
    let mut page = Page::new(&h.title, &format!("{} \u{00B7} {}", h.project_name, h.project_id), printed);
    page.meta.push(trs(format!("Data date {}", show(&h.data_date))));
    if let Some(b) = &h.baseline {
        page.meta.push(trs(format!("Against Project Baseline {} ({})", b.name, show(&b.date))));
        page.meta.push(tr("Largest finish slip first, working days").into());
    }
    if let Some(message) = &report.message {
        page.notes.push(tr(message).into());
        return page;
    }
    if let Some(f) = &report.figures {
        let tone = |v: f64| if v < 0.0 { Tone::Red } else if v > 0.0 { Tone::Green } else { Tone::Plain };
        page.figures = vec![
            Figure { label: tr("Project finish, baseline").into(), value: said(&f.baseline_finish), note: None, tone: Tone::Plain },
            Figure { label: tr("Forecast finish").into(), value: said(&f.forecast_finish), note: None, tone: tone(f.finish_variance_days) },
            Figure { label: tr("Finish variance").into(), value: days_text(f.finish_variance_days), note: None, tone: tone(f.finish_variance_days) },
            Figure { label: tr("Milestones late").into(), value: trs(format!("{} of {}", f.milestones_late, f.milestones_total)), note: None, tone: Tone::Plain },
        ];
        if let Some(e) = &f.earned_schedule {
            let pace = if e.spi_t < 1.0 { Tone::Red } else if e.spi_t > 1.0 { Tone::Green } else { Tone::Plain };
            page.figures.push(Figure { label: tr("Finish at this pace").into(), value: said(&e.finish_at_this_pace), note: None, tone: pace });
            page.notes.push(trs(format!(
                "Earned schedule: {} working days have passed; the work done is what the baseline had planned after {}. SPI(t) {:.2}.",
                length_text(e.passed_days).trim_end_matches('d'),
                length_text(e.earned_days).trim_end_matches('d'),
                e.spi_t
)));
            page.notes.push(trs(format!("Work is measured by {}. Finish at this pace = the baseline's length divided by SPI(t).", e.measured_by)));
        }
    }
    let col = |t: &str, share: f32, align: Align| Column { title: tr(t).into(), share, align, ticks: vec![] };
    page.table.columns = vec![
        col("Activity", 5.0, Align::Left),
        col("Name", 15.0, Align::Left),
        col("BL start", 6.0, Align::Left),
        col("Start", 6.0, Align::Left),
        col("Var.", 3.5, Align::Right),
        col("BL finish", 6.0, Align::Left),
        col("Finish", 6.0, Align::Left),
        col("Var.", 3.5, Align::Right),
    ];
    for r in &report.rows {
        page.table.rows.push(Row::Cells {
            cells: vec![
                Cell::Text(r.activity_id.clone()),
                Cell::Text(r.name.clone()),
                Cell::Date(said(&r.baseline_start)),
                Cell::Date(said_actual(&r.start, started(&r.status))),
                var_cell(r.start_variance_days),
                Cell::Date(said(&r.baseline_finish)),
                Cell::Date(said_actual(&r.finish, r.status == "completed")),
                var_cell(r.finish_variance_days),
            ],
        });
    }
    page
}
