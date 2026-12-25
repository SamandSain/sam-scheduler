//! Progress This Period: activities that started, finished or progressed between the period's start (the last recorded
//! submission's data date, else from / to) and the data date.
use super::{Group, Header};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Started,
    Finished,
    Progressed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgressRow {
    pub activity_id: String,
    pub name: String,
    pub wbs: String,
    pub change: Change,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    /// 0 to 100.
    pub percent_complete: f64,
    pub remaining_days: f64,
    /// "Started 12-Apr-27", "Finished 30-Apr-27", "Now 60% complete" in plain words.
    pub what_changed: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgressReport {
    pub header: Header,
    /// Where the period's start came from: "the last submission (UP03)" or "the date you gave".
    pub start_source: String,
    pub groups: Vec<Group<ProgressRow>>,
    /// Activities whose actual start falls in the period (one that also finished in it counts here too).
    pub started: usize,
    /// Activities whose actual finish falls in the period (one that also started in it counts here too).
    pub finished: usize,
    /// Activities already under way before the period that moved on without finishing in it.
    pub progressed: usize,
}

use super::read::{Ctx, day, group_rows, last_submission, length_text, parse_day, said, show};
use sam_lang::{tr, trs};
use super::{Options, Period, PeriodUsed};
use crate::Result;
use crate::report_page::{Align, Cell, Column, Page, Row};

/// The period's start and where it came from: the last recorded submission's data date, else the date given. The last
/// submission's data date is the day that submission already reported, so the period begins after it; a date given with
/// `from` is the period's first day, so the day itself counts (r38: starts and finishes on it were left out). The
/// last value says which: true when the start day is counted.
fn resolve(ctx: &Ctx, opts: &Options) -> Result<(String, String, String, bool)> {
    let data_date = day(ctx.data_date()).to_owned();
    let (from_given, to_given) = match &opts.period {
        Some(Period::FromTo { from, to }) => (from.clone(), to.clone()),
        _ => (None, None),
    };
    let to = match to_given {
        Some(t) => day(&t).to_owned(),
        None => data_date,
    };
    parse_day(&to)?;
    let (from, source, from_counts) = match from_given {
        Some(f) => {
            parse_day(&f)?;
            (day(&f).to_owned(), "the date you gave (that day included)".to_owned(), true)
        }
        None => match last_submission(ctx.workspace, ctx.records, &ctx.doc.input.project.id) {
            Some((date, pack)) => (date, format!("the last submission ({pack})"), false),
            None => return Err("There is no recorded submission to start from. Give the period's start (from a date).".into()),
        },
    };
    if to < from {
        return Err(format!("The period ends ({}) before it starts ({}). Swap the two dates.", show(&to), show(&from)));
    }
    Ok((from, to, source, from_counts))
}

pub(super) fn build(ctx: &Ctx, opts: &Options) -> Result<ProgressReport> {
    let (from, to, source, from_counts) = resolve(ctx, opts)?;
    let within = |d: &str| -> bool {
        !d.is_empty() && (day(d) > from.as_str() || (from_counts && day(d) == from.as_str())) && day(d) <= to.as_str()
    };
    let mut rows: Vec<(String, ProgressRow)> = vec![];
    let (mut started, mut finished, mut progressed) = (0, 0, 0);
    for act in &ctx.doc.input.activities {
        let Some(a) = ctx.now.get(&act.id) else { continue };
        if !a.ordinary() {
            continue;
        }
        let start = act.actual_start.as_deref().unwrap_or("");
        let finish = act.actual_finish.as_deref().unwrap_or("");
        let (started_in, finished_in) = (within(start), within(finish));
        // Each kind of event is counted on its own: an activity that started and finished in the period is one start
        // and one finish. Its row still shows the single most advanced change.
        started += usize::from(started_in);
        finished += usize::from(finished_in);
        let change = if finished_in {
            Change::Finished
        } else if started_in {
            Change::Started
        } else if a.status == "in_progress" && !start.is_empty() && day(start) <= from.as_str() {
            progressed += 1;
            Change::Progressed
        } else {
            continue;
        };
        let what = match change {
            Change::Finished if started_in => format!("Started {}, finished {}", show(start), show(finish)),
            Change::Finished => format!("Finished {}", show(finish)),
            Change::Started => format!("Started {}", show(start)),
            Change::Progressed => format!("Now {}% complete", a.percent.round() as i64),
        };
        rows.push((
            a.wbs.clone(),
            ProgressRow {
                activity_id: a.id.clone(),
                name: a.name.clone(),
                wbs: a.wbs.clone(),
                change,
                actual_start: (!start.is_empty()).then(|| day(start).to_owned()),
                actual_finish: (!finish.is_empty()).then(|| day(finish).to_owned()),
                percent_complete: a.percent.round(),
                remaining_days: ctx.days_of(a.remaining_minutes),
                what_changed: what,
            },
));
    }
    let mut header = ctx.header("Progress This Period");
    header.period = Some(PeriodUsed { from, to });
    Ok(ProgressReport { header, start_source: source, groups: group_rows(ctx, rows, opts.group_by_wbs), started, finished, progressed })
}

pub(super) fn page(report: &ProgressReport, opts: &Options, printed: &str) -> Page {
    let h = &report.header;
    let mut page = Page::new(&h.title, &format!("{} \u{00B7} {}", h.project_name, h.project_id), printed);
    page.meta.push(trs(format!("Data date {}", show(&h.data_date))));
    if let Some(p) = &h.period {
        page.meta.push(trs(format!("Period {} to {}", show(&p.from), show(&p.to))));
        page.meta.push(trs(format!("Starts from {}", report.start_source)));
    }
    let (started, finished, moved) = (report.started, report.finished, report.progressed);
    page.meta.push(trs(if opts.group_by_wbs {
        format!("{started} started, {finished} finished, {moved} moved on, by WBS")
    } else {
        format!("{started} started, {finished} finished, {moved} moved on")
    }));
    page.meta.push(tr("An activity that started and finished in the period counts as both a start and a finish.").into());
    let col = |t: &str, share: f32, align: Align| Column { title: tr(t).into(), share, align, ticks: vec![] };
    page.table.columns = vec![
        col("Activity", 5.0, Align::Left),
        col("Name", 14.0, Align::Left),
        col("Actual start", 5.5, Align::Left),
        col("Actual finish", 5.5, Align::Left),
        col("% complete", 4.0, Align::Right),
        col("Remaining", 4.0, Align::Right),
        col("What changed", 12.0, Align::Left),
    ];
    if report.groups.iter().all(|g| g.rows.is_empty()) {
        page.notes.push(tr("No activity started, finished or moved on in this period.").into());
    }
    for g in &report.groups {
        if g.rows.is_empty() {
            continue;
        }
        if !(g.wbs_code.is_empty() && g.wbs_name.is_empty()) {
            page.table.rows.push(Row::Band { label: format!("{} {}", g.wbs_code, g.wbs_name).trim().to_owned() });
        }
        for r in &g.rows {
            page.table.rows.push(Row::Cells {
                cells: vec![
                    Cell::Text(r.activity_id.clone()),
                    Cell::Text(r.name.clone()),
                    r.actual_start.as_deref().map_or(Cell::Empty, |d| Cell::Date(said(d))),
                    r.actual_finish.as_deref().map_or(Cell::Empty, |d| Cell::Date(said(d))),
                    Cell::Number(format!("{}%", r.percent_complete as i64)),
                    Cell::Number(length_text(r.remaining_days)),
                    Cell::Text(trs(r.what_changed.clone())),
                ],
            });
        }
    }
    page
}
