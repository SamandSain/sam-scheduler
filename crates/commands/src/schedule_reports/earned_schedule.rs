//! Earned schedule (Lipke), in the Baseline Variance report: how many of the baseline's working days the work done by now is worth, the
//! days that have passed, their ratio SPI(t), and the finish if the work goes on at that pace. Unlike the cost SPI it does not drift back to
//! 1 when a late project ends.
//!
//! - The work is measured by the baseline's budgeted cost; without costs by its budgeted labor and nonlabor hours; without those by planned
//!   duration. The report says which.
//! - The baseline plans each activity's work evenly over its working time. Earned = its measure times its percent complete now.
//! - The earned days are the shortest time in which the baseline had planned that much work, on the project's default calendar.
//! - Level of effort and WBS summary activities are left out: they earn with time, not work. So are activities added or deleted since.
use super::read::{Ctx, clip, round2};
use crate::Result;
use sam_domain::{assignments::ResourceAssignment, schedule::Calendar, workspace::ProjectDocument};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EarnedSchedule {
    /// "budgeted cost", "budgeted hours" or "planned duration".
    pub measured_by: String,
    /// Working days from the baseline's start to the data date, or to the actual finish of a complete project.
    pub passed_days: f64,
    /// Working days the baseline needed for the work done by now.
    pub earned_days: f64,
    /// The baseline's length in working days.
    pub baseline_days: f64,
    /// Earned days divided by passed days: under 1 is slower than planned.
    pub spi_t: f64,
    /// The baseline's length divided by SPI(t), from the baseline's start.
    pub finish_at_this_pace: String,
}

struct Item<'a> {
    start: &'a str,
    finish: &'a str,
    calendar: &'a Calendar,
    /// The activity's working minutes in the baseline.
    span: i64,
    measure: f64,
    /// 0 to 1.
    done: f64,
}

/// The baseline's measure of each activity's work, and what it is.
fn measures(doc: &ProjectDocument, calc: &sam_domain::workspace::CalculatedSchedule) -> (&'static str, BTreeMap<String, f64>) {
    if let Ok(report) = crate::baseline_controls::cost_view(doc, Some(calc)) {
        let currencies: std::collections::BTreeSet<&str> = report.lines.iter().filter_map(|l| l.planned.as_ref()).map(|m| m.currency.as_str()).collect();
        if currencies.len() == 1 && report.lines.iter().all(|l| l.planned.is_some()) {
            let mut costs = BTreeMap::new();
            for line in &report.lines {
                *costs.entry(line.activity_id.clone()).or_insert(0.0) += line.planned.as_ref().map_or(0.0, |m| amount(&m.amount));
            }
            if costs.values().any(|v| *v > 0.0) {
                return ("budgeted cost", costs);
            }
        }
    }
    let viewed = crate::resource_copy::view_detached(doc);
    let mut hours = BTreeMap::new();
    for a in &viewed.input.activities {
        for row in a.resources.iter().filter_map(|v| ResourceAssignment::read(v).ok()) {
            *hours.entry(a.id.clone()).or_insert(0.0) += amount(&row.planned_units_hours);
        }
    }
    if hours.values().any(|v| *v > 0.0) {
        return ("budgeted hours", hours);
    }
    ("planned duration", doc.input.activities.iter().map(|a| (a.id.clone(), f64::from(a.duration_hours.minutes()))).collect())
}

/// An exact amount, "12.5" or "25/2".
fn amount(text: &str) -> f64 {
    match text.split_once('/') {
        Some((n, d)) => n.parse::<f64>().unwrap_or(0.0) / d.parse::<f64>().unwrap_or(1.0),
        None => text.parse().unwrap_or(0.0),
    }
}

/// The work the baseline had planned by `at`.
fn planned(items: &[Item], at: &str) -> Result<f64> {
    let mut sum = 0.0;
    for item in items {
        sum += if item.finish <= at {
            item.measure
        } else if item.start >= at || item.span <= 0 {
            0.0
        } else {
            item.measure * sam_engine::compat::working_minutes_between(item.calendar, item.start, at)? as f64 / item.span as f64
        };
    }
    Ok(sum)
}

/// None without work done, before the baseline's start, or when nothing in the baseline can be measured.
pub(super) fn build(ctx: &Ctx) -> Result<Option<EarnedSchedule>> {
    let Some(base) = &ctx.base else { return Ok(None) };
    let (doc, calc) = (&base.document, &base.calculation);
    let (measured_by, measures) = measures(doc, calc);
    let now: BTreeMap<&str, &super::read::Act> = ctx.now.acts.iter().map(|a| (a.id.as_str(), a)).collect();
    let calendars: BTreeMap<&str, &Calendar> = std::iter::once(&doc.input.calendar).chain(&doc.input.additional_calendars).map(|c| (c.id.as_str(), c)).collect();
    let mut items = vec![];
    for (b, input) in base.view.acts.iter().zip(&doc.input.activities) {
        if !b.ordinary() || b.start.is_empty() || b.finish.is_empty() {
            continue;
        }
        let Some(current) = now.get(b.id.as_str()) else { continue };
        let calendar = calendars.get(input.calendar.as_str()).copied().unwrap_or(&doc.input.calendar);
        let (start, finish) = (clip(&b.start), clip(&b.finish));
        items.push(Item {
            start,
            finish,
            calendar,
            span: sam_engine::compat::working_minutes_between(calendar, start, finish)?,
            measure: measures.get(&b.id).copied().unwrap_or(0.0),
            done: current.percent / 100.0,
        });
    }
    let total: f64 = items.iter().map(|i| i.measure).sum();
    let earned: f64 = items.iter().map(|i| i.measure * i.done).sum();
    let Some(start) = items.iter().map(|i| i.start).min() else { return Ok(None) };
    let Some(finish) = items.iter().map(|i| i.finish).max() else { return Ok(None) };
    let complete = ctx.now.acts.iter().filter(|a| a.ordinary()).all(super::read::Act::completed);
    let actual_finish = ctx.now.acts.iter().filter(|a| a.ordinary()).map(|a| clip(&a.finish)).max().unwrap_or_default();
    let until = if complete { actual_finish } else { clip(ctx.data_date()) };
    let between = |a: &str, b: &str| sam_engine::compat::working_minutes_between(ctx.calendar, a, b);
    let (length, passed) = (between(start, finish)?, between(start, until)?);
    if total <= 0.0 || earned <= 0.0 || length <= 0 || passed <= 0 {
        return Ok(None);
    }
    // The first working minute by which the baseline had planned the work done now. The baseline's plan only grows, so halving finds it.
    let mut minutes = length;
    if !complete {
        let wanted = earned - total * 1e-9;
        let mut low = 0;
        while low < minutes {
            let middle = (low + minutes) / 2;
            if planned(&items, &sam_engine::compat::finish_after(ctx.calendar, start, middle)?)? >= wanted {
                minutes = middle;
            } else {
                low = middle + 1;
            }
        }
    }
    if minutes <= 0 {
        return Ok(None);
    }
    let spi = minutes as f64 / passed as f64;
    let finish_at_this_pace = if complete {
        until.to_owned()
    } else {
        match sam_engine::compat::finish_after(ctx.calendar, start, (length as f64 / spi).round() as i64) {
            Ok(finish) => finish,
            // Work that has barely begun gives a pace beyond any calendar: no finish is better than a made-up one.
            Err(_) => return Ok(None),
        }
    };
    Ok(Some(EarnedSchedule {
        measured_by: measured_by.to_owned(),
        passed_days: ctx.days_of(passed),
        earned_days: ctx.days_of(minutes),
        baseline_days: ctx.days_of(length),
        spi_t: round2(spi),
        finish_at_this_pace: super::read::day(&finish_at_this_pace).to_owned(),
    }))
}
