//! Look-Ahead: unfinished activities that start or are in progress by the period's end, grouped by WBS when chosen, with
//! daily bars across the period's working days.
use super::{Group, Header};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookAheadRow {
    pub activity_id: String,
    pub name: String,
    pub wbs: String,
    /// not_started or in_progress.
    pub status: String,
    /// Remaining duration in working days of the project's default calendar.
    pub remaining_days: f64,
    /// YYYY-MM-DD: the actual start when started, else the calculated early start.
    pub start: String,
    pub finish: String,
    /// Working days; none when the activity has no calculated float.
    pub total_float_days: Option<f64>,
    pub critical: bool,
    /// The done share, 0 to 1.
    pub done: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_finish: Option<String>,
    /// The activity's first and last day inside the period, as day numbers of `days` (0 = the period's first day); none
    /// when it lies wholly outside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_day: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_day: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookAheadReport {
    pub header: Header,
    /// The working days of the period (YYYY-MM-DD), which the bars run across.
    pub days: Vec<String>,
    pub groups: Vec<Group<LookAheadRow>>,
    pub activities: usize,
}

use super::read::{Ctx, group_rows, length_text, parse_day, said_actual, show, started};
use sam_lang::{tr, trs};
use super::{Options, Period, PeriodUsed};
use crate::Result;
use crate::report_page::{Align, Bar, Cell, Column, Page, Row, Span, Tone};
use chrono::{Duration, NaiveDate};

/// The look-ahead's first and last day: the next 3 or 6 weeks from the data date (ending on the last working day), or the
/// days given.
pub(super) fn resolve_period(ctx: &Ctx, opts: &Options) -> Result<(NaiveDate, NaiveDate)> {
    let data_date = parse_day(ctx.data_date())?;
    let weeks = |from: NaiveDate, weeks: i64| -> Result<NaiveDate> {
        let mut to = from + Duration::days(7 * weeks - 1);
        while to > from && ctx.working_day_list(to, to)?.is_empty() {
            to -= Duration::days(1);
        }
        Ok(to)
    };
    match &opts.period {
        None | Some(Period::Next3Weeks) | Some(Period::SinceLastSubmission) => Ok((data_date, weeks(data_date, 3)?)),
        Some(Period::Next6Weeks) => Ok((data_date, weeks(data_date, 6)?)),
        Some(Period::FromTo { from, to }) => {
            let from = from.as_deref().map(parse_day).transpose()?.unwrap_or(data_date);
            let to = match to.as_deref() {
                Some(t) => parse_day(t)?,
                None => weeks(from, 3)?,
            };
            if to < from {
                return Err(format!("The period ends ({}) before it starts ({}). Swap the two dates.", show(&to.to_string()), show(&from.to_string())));
            }
            Ok((from, to))
        }
    }
}

fn title_of(opts: &Options) -> &'static str {
    match &opts.period {
        None | Some(Period::Next3Weeks) | Some(Period::SinceLastSubmission) => "Three-Week Look-Ahead",
        Some(Period::Next6Weeks) => "Six-Week Look-Ahead",
        Some(Period::FromTo { .. }) => "Look-Ahead",
    }
}

pub(super) fn build(ctx: &Ctx, opts: &Options) -> Result<LookAheadReport> {
    let (from, to) = resolve_period(ctx, opts)?;
    let dates = ctx.working_day_list(from, to)?;
    let days: Vec<String> = dates.iter().map(|d| d.format("%Y-%m-%d").to_string()).collect();
    // The first and last working day of the period an activity covers.
    let span = |start: NaiveDate, finish: NaiveDate| -> Option<(usize, usize)> {
        let first = dates.partition_point(|d| *d < start);
        let after = dates.partition_point(|d| *d <= finish);
        (after > 0 && first < after).then_some((first, after - 1))
    };
    let mut rows: Vec<(String, LookAheadRow)> = vec![];
    for a in &ctx.now.acts {
        if !a.ordinary() || a.start.is_empty() || a.finish.is_empty() {
            continue;
        }
        if a.completed() && opts.only_unfinished {
            continue;
        }
        let (start, finish) = (parse_day(&a.start)?, parse_day(&a.finish)?);
        // Unfinished work counts when it starts or is in progress by the period's end; finished work (only when asked
        // for) when it overlaps the period.
        if start > to || (a.completed() && finish < from) {
            continue;
        }
        let (first_day, last_day) = match span(start, finish) {
            Some((f, l)) => (Some(f), Some(l)),
            None => (None, None),
        };
        let base = ctx.base.as_ref().and_then(|b| b.view.get(&a.id));
        rows.push((
            a.wbs.clone(),
            LookAheadRow {
                activity_id: a.id.clone(),
                name: a.name.clone(),
                wbs: a.wbs.clone(),
                status: a.status.clone(),
                remaining_days: ctx.days_of(a.remaining_minutes),
                start: a.start.get(..10).unwrap_or(&a.start).to_owned(),
                finish: a.finish.get(..10).unwrap_or(&a.finish).to_owned(),
                total_float_days: a.total_float.map(|t| ctx.days_of(t)),
                // Critical as the screens colour it: on the longest path, or with no float left (zero or negative
                // total float); a constraint can hold zero-float work off the longest path (0.4 end-of-build finding).
                critical: !a.completed() && (a.on_path || a.total_float.is_some_and(|t| t <= 0)),
                done: if a.completed() { 1.0 } else { a.percent / 100.0 },
                baseline_start: base.filter(|b| !b.start.is_empty()).map(|b| b.start.get(..10).unwrap_or(&b.start).to_owned()),
                baseline_finish: base.filter(|b| !b.finish.is_empty()).map(|b| b.finish.get(..10).unwrap_or(&b.finish).to_owned()),
                first_day,
                last_day,
            },
));
    }
    rows.sort_by(|a, b| (a.1.start.as_str(), a.1.activity_id.as_str()).cmp(&(b.1.start.as_str(), b.1.activity_id.as_str())));
    let activities = rows.len();
    let mut header = ctx.header(title_of(opts));
    header.period = Some(PeriodUsed { from: from.format("%Y-%m-%d").to_string(), to: to.format("%Y-%m-%d").to_string() });
    Ok(LookAheadReport { header, days, groups: group_rows(ctx, rows, opts.group_by_wbs), activities })
}

pub(super) fn page(report: &LookAheadReport, opts: &Options, printed: &str) -> Page {
    let h = &report.header;
    let mut page = Page::new(&h.title, &format!("{} \u{00B7} {}", h.project_name, h.project_id), printed);
    page.meta.push(trs(format!("Data date {}", show(&h.data_date))));
    if let Some(p) = &h.period {
        page.meta.push(trs(format!("Period {} to {}", show(&p.from), show(&p.to))));
    }
    page.meta.push(
        tr(match (opts.only_unfinished, opts.group_by_wbs) {
            (true, true) => "Unfinished work by WBS",
            (true, false) => "Unfinished work",
            (false, true) => "All work in the period by WBS",
            (false, false) => "All work in the period",
        })
.into(),
);
    let col = |t: &str, share: f32, align: Align| Column { title: tr(t).into(), share, align, ticks: vec![] };
    let mut columns = vec![
        col("Activity", 4.6, Align::Left),
        col("Name", 14.0, Align::Left),
        col("Rem.", 3.2, Align::Right),
        col("Start", 5.2, Align::Left),
        col("Finish", 5.2, Align::Left),
        col("Float", 3.4, Align::Right),
    ];
    if opts.bars {
        columns.push(Column { title: String::new(), share: 22.0, align: Align::Left, ticks: report.days.iter().map(|d| d.get(8..10).unwrap_or(d).to_owned()).collect() });
    }
    page.table.columns = columns;
    if report.groups.iter().all(|g| g.rows.is_empty()) {
        page.notes.push(tr("No unfinished work starts or runs in this period.").into());
    }
    let of_days = report.days.len();
    for g in &report.groups {
        if g.rows.is_empty() {
            continue;
        }
        if !(g.wbs_code.is_empty() && g.wbs_name.is_empty()) {
            page.table.rows.push(Row::Band { label: format!("{} {}", g.wbs_code, g.wbs_name).trim().to_owned() });
        }
        for r in &g.rows {
            let float = match r.total_float_days {
                Some(f) if f < 0.0 => Cell::Mark { text: length_text(f), tone: Tone::Red },
                Some(f) => Cell::Number(length_text(f)),
                None => Cell::Empty,
            };
            let mut cells = vec![
                Cell::Text(r.activity_id.clone()),
                Cell::Text(r.name.clone()),
                Cell::Number(length_text(r.remaining_days)),
                Cell::Date(said_actual(&r.start, started(&r.status))),
                Cell::Date(said_actual(&r.finish, r.status == "completed")),
                float,
            ];
            if opts.bars {
                cells.push(match (r.first_day, r.last_day) {
                    (Some(f), Some(l)) => {
                        let baseline = if opts.baseline_bars { baseline_span(report, r) } else { None };
                        Cell::Bar(Bar { first_day: f, days: l - f + 1, of_days, critical: r.critical, done: r.done as f32, baseline })
                    }
                    _ => Cell::Note(tr("before this period").into()),
                });
            }
            page.table.rows.push(Row::Cells { cells });
        }
    }
    page
}

fn baseline_span(report: &LookAheadReport, r: &LookAheadRow) -> Option<Span> {
    let (bs, bf) = (r.baseline_start.as_deref()?, r.baseline_finish.as_deref()?);
    let first = report.days.iter().position(|d| d.as_str() >= bs)?;
    let last = report.days.iter().rposition(|d| d.as_str() <= bf)?;
    (first <= last).then_some(Span { first_day: first, days: last - first + 1 })
}
