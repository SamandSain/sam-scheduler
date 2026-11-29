//! The Progress tab: what the earlier update planned to start, finish or progress between the two data dates, against what
//! the later update says happened.
use super::measure::{CalcView, Measure, day_part};
use super::report::{ProgressResult, ProgressRow, ProgressSummary};
use sam_domain::{schedule::Activity, workspace::ProjectDocument};
use std::collections::BTreeMap;

/// Percent complete by duration of an activity (0 to 100).
pub(super) fn percent(a: &Activity) -> u32 {
    match a.status.as_str() {
        "completed" => 100,
        "not_started" => 0,
        _ => {
            let original = i64::from(a.duration_hours.minutes());
            let remaining = a.remaining_duration_hours.map_or(original, |r| i64::from(r.minutes()));
            if original <= 0 { 0 } else { (((original - remaining.min(original)).max(0) * 100) / original) as u32 }
        }
    }
}

/// The share of the activity's planned working time that has passed by `date`, 0 to 100.
fn planned_percent(doc: &ProjectDocument, a: &Activity, start: &str, finish: &str, date: &str, measure: &Measure) -> u32 {
    if date <= start {
        return 0;
    }
    if date >= finish {
        return 100;
    }
    let calendar = doc.input.calendar_by_id(&a.calendar).or(measure.calendar.as_ref());
    let Some(calendar) = calendar else { return 0 };
    let clip = |d: &str| d.get(..16).unwrap_or(d).to_owned();
    let total = sam_engine::compat::working_minutes_between(calendar, &clip(start), &clip(finish)).unwrap_or(0);
    let done = sam_engine::compat::working_minutes_between(calendar, &clip(start), &clip(date)).unwrap_or(0);
    if total <= 0 { 0 } else { ((done.clamp(0, total) * 100) / total) as u32 }
}

pub(super) fn rows(a: &ProjectDocument, b: &ProjectDocument, va: &CalcView, vb: &CalcView, measure: &Measure) -> (Vec<ProgressRow>, ProgressSummary) {
    let (dd_a, dd_b) = (a.input.project.data_date.as_str(), b.input.project.data_date.as_str());
    let in_b: BTreeMap<&str, &Activity> = b.input.activities.iter().map(|x| (x.id.as_str(), x)).collect();
    let mut out = vec![];
    let mut summary = ProgressSummary::default();
    for act in &a.input.activities {
        if act.status == "completed" || matches!(act.activity_type.as_str(), "level_of_effort" | "wbs_summary") {
            continue;
        }
        let Some(calc) = va.acts.get(&act.id) else { continue };
        let (Some(ps), Some(pf)) = (calc.start.as_deref(), calc.finish.as_deref()) else { continue };
        if !(pf > dd_a && ps <= dd_b) {
            continue;
        }
        let planned = planned_percent(a, act, ps, pf, dd_b, measure);
        let name = a.activity_names.get(&act.id).cloned().unwrap_or_default();
        let on_path = calc.on_path;
        let (result, actual_start, actual_finish, pct) = match in_b.get(act.id.as_str()) {
            None => (ProgressResult::Removed, None, None, 0),
            Some(later) => {
                let pct = percent(later);
                let result = match later.status.as_str() {
                    "completed" => match later.actual_finish.as_deref().map(day_part) {
                        Some(f) if f < day_part(pf) => ProgressResult::Early,
                        Some(f) if f == day_part(pf) => ProgressResult::OnPlan,
                        Some(_) => ProgressResult::Behind,
                        None => ProgressResult::OnPlan,
                    },
                    "not_started" => {
                        if ps < dd_b { ProgressResult::Behind } else { ProgressResult::NotStarted }
                    }
                    _ => match pct.cmp(&planned) {
                        std::cmp::Ordering::Greater => ProgressResult::Early,
                        std::cmp::Ordering::Equal => ProgressResult::OnPlan,
                        std::cmp::Ordering::Less => ProgressResult::Behind,
                    },
                };
                (result, later.actual_start.clone(), later.actual_finish.clone(), pct)
            }
        };
        let finish_movement = if result == ProgressResult::Behind {
            match (calc.finish.as_deref(), vb.acts.get(&act.id).and_then(|c| c.finish.as_deref())) {
                (Some(x), Some(y)) => measure.amount(x, y).ok(),
                _ => None,
            }
        } else {
            None
        };
        summary.planned += 1;
        match result {
            ProgressResult::OnPlan => summary.on_plan += 1,
            ProgressResult::Behind => {
                summary.behind += 1;
                if on_path {
                    summary.behind_on_path += 1;
                }
            }
            ProgressResult::Early => summary.early += 1,
            ProgressResult::NotStarted => summary.not_started += 1,
            ProgressResult::Removed => summary.removed += 1,
        }
        out.push(ProgressRow {
            id: act.id.clone(),
            name,
            planned_start: Some(ps.to_owned()),
            planned_finish: Some(pf.to_owned()),
            planned_percent: planned,
            actual_start,
            actual_finish,
            percent_complete: pct,
            result,
            on_path,
            finish_movement,
        });
    }
    out.sort_by(|x, y| y.on_path.cmp(&x.on_path).then_with(|| x.planned_start.cmp(&y.planned_start)).then_with(|| x.id.cmp(&y.id)));
    (out, summary)
}
