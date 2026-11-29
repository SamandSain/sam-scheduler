//! Earned-value topic of the reviewed finance route: saved resource-performance inputs, the WBS
//! percent-complete techniques that derive them, and the query-only performance report. Edited
//! by the earned-value bundle only.
use crate::Session;
use sam_domain::{
    earned_value::{EarnedValueRequest, PerformanceInput},
    finance::{Record, Technique},
};
pub use sam_engine::ForecastRow;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum PerformanceEdit {
    Save {
        baseline_id: String,
        performance: Vec<PerformanceInput>,
        replace: bool,
    },
    Clear,
}

/// Weighted percent complete of a WBS from its milestones: the weights of the milestones whose
/// activity is completed over all weights, as a decimal with up to four places (half up).
/// A milestone with no activity is never done. No milestones or zero total weight refuse.
pub fn milestone_percent(rows: &[Record], wbs: &str, s: &Session) -> Result<String, String> {
    let (mut done, mut total) = (0u128, 0u128);
    for row in rows {
        if let Record::WbsMilestone { wbs_id, weight, activity_id, .. } = row
            && wbs_id == wbs
        {
            total += u128::from(*weight);
            let completed = activity_id.as_ref().is_some_and(|id| {
                s.document().input.activities.iter().any(|a| a.id == *id && a.status == "completed")
            });
            if completed {
                done += u128::from(*weight);
            }
        }
    }
    if total == 0 {
        return Err("A WBS milestone technique needs at least one weighted milestone for that WBS".into());
    }
    let scaled = (done * 100 * 10_000 * 2 + total) / (2 * total);
    let (whole, fraction) = (scaled / 10_000, scaled % 10_000);
    Ok(if fraction == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{}", format!("{fraction:04}").trim_end_matches('0'))
    })
}

fn apply_techniques(
    s: &Session,
    baseline_id: &str,
    mut inputs: Vec<PerformanceInput>,
) -> Result<Vec<PerformanceInput>, String> {
    let baseline = s.baseline(baseline_id)?;
    let rows = sam_domain::finance::read(s.document())?;
    for task in &s.document().input.activities {
        let Some(Record::WbsTechnique { technique, .. }) = rows
.iter()
.find(|r| matches!(r,Record::WbsTechnique{wbs_id,..} if *wbs_id==task.wbs))
        else {
            continue;
        };
        if matches!(technique, Technique::Manual) {
            continue;
        }
        // assignment takes its Units % Complete; any other activity keeps its entered percent, as under Manual.
        let curve = if matches!(technique, Technique::ResourceCurves) {
            match sam_domain::earned_value::curve_percent(task)? {
                None => continue,
                some => some,
            }
        } else {
            None
        };
        if inputs.iter().any(|p| p.activity_id == task.id) {
            return Err(if curve.is_some() {
                format!("Activity {}: its WBS computes performance from resource curves, so its percent is its Units % Complete; enter no percentage for it", task.id)
            } else {
                "Enter manual percentages only for manual WBS techniques; automatic technique inputs are explicit saved derivations".into()
            });
        }
        let frozen = baseline
.document
.input
.activities
.iter()
.find(|a| a.id == task.id)
.ok_or("Automatic WBS technique requires a matched baseline activity")?;
        if frozen.wbs != task.wbs {
            return Err(
                "Automatic WBS technique requires unchanged baseline/current WBS membership".into(),
);
        }
        let percent = match task.status.as_str() {
            _ if curve.is_some() => curve.clone().unwrap_or_default(),
            // The milestone technique reports the WBS's weighted percent for every activity in it.
            _ if matches!(technique, Technique::WbsMilestones) => milestone_percent(&rows, &task.wbs, s)?,
            "not_started" => "0".into(),
            "completed" => "100".into(),
            "in_progress" => match technique {
                Technique::ZeroHundred => "0".into(),
                Technique::FiftyFifty => "50".into(),
                Technique::CustomStart { percent } => percent.clone(),
                Technique::WbsMilestones => milestone_percent(&rows, &task.wbs, s)?,
                Technique::Manual | Technique::ResourceCurves => unreachable!(),
            },
            _ => return Err("Unsupported activity status for WBS technique".into()),
        };
        inputs.push(PerformanceInput {
            activity_id: task.id.clone(),
            percent: Some(percent),
        });
    }
    Ok(inputs)
}

/// Stage one performance edit (save or clear the project's saved inputs) onto `s`.
pub(super) fn apply(s: &mut Session, edit: &PerformanceEdit) -> Result<(), String> {
    match edit {
        PerformanceEdit::Clear => s.clear_performance_inputs()?,
        PerformanceEdit::Save {
            baseline_id,
            performance,
            replace,
        } => {
            let mut reviewed = Session::from_persisted_state(s.state().clone(), s.revision())?;
            let inputs = apply_techniques(&reviewed, baseline_id, performance.clone())?;
            let request = EarnedValueRequest {
                baseline_id: baseline_id.clone(),
                expected_revision: s.revision(),
                data_date: s.document().input.project.data_date.clone(),
                performance: inputs,
            };
            reviewed.stage_performance_inputs(&request, *replace)?;
            let mut next = s.state().clone();
            next.performance_inputs = reviewed.state().performance_inputs.clone();
            if crate::json(&next)? != crate::json(s.state())? {
                s.replace(next);
            }
        }
    }
    Ok(())
}

// Current-query revision/hash fields vary after Commit. Original provenance stays in full state and performance_inputs.
fn normalize(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(o) => {
            for k in ["current_revision", "expected_revision", "request_sha256"] {
                o.remove(k);
            }
            for value in o.values_mut() {
                normalize(value);
            }
        }
        serde_json::Value::Array(a) => {
            for value in a {
                normalize(value);
            }
        }
        _ => {}
    }
}

/// The report's performance and unavailable-reason fields for a reviewed copy of the session.
pub(super) fn report_fields(
    reviewed: &Session,
) -> (Option<serde_json::Value>, Option<String>, Vec<ForecastRow>) {
    if reviewed.state().performance_inputs.is_none() {
        (None, Some("No saved resource performance inputs".into()), vec![])
    } else {
        match performance_report(reviewed) {
            Ok((mut v, forecast)) => {
                normalize(&mut v);
                (Some(v), None, forecast)
            }
            Err(e) => (None, Some(e), vec![]),
        }
    }
}

/// ETC/EAC/VAC/TCPI per activity from the same saved-input indicators the report already uses.
fn forecast_rows(
    indicators: &sam_domain::schedule_indicators::ScheduleIndicatorReport,
) -> Result<Vec<ForecastRow>, String> {
    indicators
.earned_cost
.rows
.iter()
.map(|e| {
            let pv = indicators
.rows
.iter()
.find(|r| r.activity_id == e.activity_id)
.and_then(|r| r.planned_value.clone());
            if e.presence != "matched" {
                return sam_engine::earned_value_forecast(&e.activity_id, &None, &None, &None, &None);
            }
            sam_engine::earned_value_forecast(&e.activity_id, &e.budget, &pv, &e.earned, &e.actual)
        })
.collect()
}

fn performance_report(s: &Session) -> Result<(serde_json::Value, Vec<ForecastRow>), String> {
    let indicators = s.saved_wbs_schedule_indicators()?;
    let earned = &indicators.activities.earned_cost;
    let baseline = s.baseline(&earned.baseline_id)?;
    let bac_pv = s.wbs_planned_value(&sam_domain::planned_value::PlannedValueRequest {
        baseline_id: earned.baseline_id.clone(),
        expected_revision: s.revision(),
        data_date: s.document().input.project.data_date.clone(),
    })?;
    let mut actual_rows = indicators
.activities
.planned_value
.rows
.iter()
.map(|r| sam_domain::planned_value::PlannedValueRow {
            activity_id: r.activity_id.clone(),
            baseline_name: r.baseline_name.clone(),
            budget: earned
.rows
.iter()
.find(|e| e.activity_id == r.activity_id && e.presence == "matched")
.and_then(|r| r.actual.clone()),
            planned_value: None,
            baseline_start: None,
            baseline_finish: None,
            calendar_id: r.calendar_id.clone(),
            working_hours: None,
            elapsed_working_hours: None,
            notices: vec![],
        })
.collect::<Vec<_>>();
    let ac=sam_engine::wbs_planned_value(&baseline.document,&actual_rows)?.into_iter().map(|r|serde_json::json!({"wbs_id":r.wbs_id,"parent_id":r.parent_id,"direct_activity_ids":r.direct_activity_ids,"direct":r.direct.budget,"subtree":r.subtree.budget})).collect::<Vec<_>>();
    actual_rows.clear();
    let forecast = forecast_rows(&indicators.activities)?;
    Ok((
        serde_json::json!({"resource_bac_pv":bac_pv,"resource_ev_pv":indicators,"resource_ac_by_frozen_wbs":ac}),
        forecast,
))
}
