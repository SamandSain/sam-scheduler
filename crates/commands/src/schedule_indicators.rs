use crate::{Result, Session, json};
use sam_domain::{
    earned_value::{EarnedValueReport, EarnedValueRequest},
    planned_value::PlannedValueRequest,
    schedule_indicators::{SCOPE, ScheduleIndicatorReport},
};
use serde::Serialize;
use std::collections::BTreeMap;

/// First slice of the frozen-tree report. The original activity report is kept
/// intact so current-only activities and all source/unknown notices remain visible.
#[derive(Debug, Serialize)]
pub struct WbsIndicatorAmounts {
    pub activity_count: usize,
    pub earned: sam_domain::planned_value::WbsMoney,
    pub planned_value: sam_domain::planned_value::WbsMoney,
    pub schedule_variance: Option<sam_domain::dated_costs::ExactMoney>,
    pub schedule_performance_index: Option<String>,
    pub notices: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct WbsIndicatorRow {
    pub wbs_id: String,
    pub parent_id: Option<String>,
    pub baseline_name: String,
    pub direct_activity_ids: Vec<String>,
    pub direct: WbsIndicatorAmounts,
    pub subtree: WbsIndicatorAmounts,
}

#[derive(Debug, Serialize)]
pub struct WbsIndicatorReport {
    pub kind: String,
    pub activities: ScheduleIndicatorReport,
    pub wbs: Vec<WbsIndicatorRow>,
}

// Work only with engine-produced unsigned rational totals. Keep this projection
// outside the pinned scheduling engine so historical calculation pins stay valid.
#[derive(Clone, Copy)]
pub(crate) struct Fraction(u128, u128);
impl Fraction {
    pub(crate) fn new(mut n: u128, mut d: u128) -> Result<Self> {
        if d == 0 {
            return Err("Invalid indicator denominator".into());
        }
        let (mut a, mut b) = (n, d);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        n /= a;
        d /= a;
        Ok(Self(n, d))
    }
    fn parse(s: &str) -> Result<Self> {
        let (n, d) = s.split_once('/').unwrap_or((s, "1"));
        Self::new(
            n.parse().map_err(|_| "Invalid indicator amount")?,
            d.parse().map_err(|_| "Invalid indicator denominator")?,
)
    }
    pub(crate) fn from_amount(s: &str) -> Result<Self> {
        if !s.contains('.') {
            return Self::parse(s);
        }
        let (coefficient, scale) = sam_domain::costs::decimal(s)?;
        Self::new(coefficient, 10u128.pow(scale))
    }
    pub(crate) fn text(self) -> String {
        if self.1 == 1 {
            self.0.to_string()
        } else {
            format!("{}/{}", self.0, self.1)
        }
    }
    pub(crate) fn multiply(self, other: Self) -> Result<Self> {
        let a = Self::new(self.0, other.1)?;
        let b = Self::new(other.0, self.1)?;
        Self::new(
            a.0.checked_mul(b.0)
.ok_or("Indicator arithmetic overflow")?,
            a.1.checked_mul(b.1)
.ok_or("Indicator arithmetic overflow")?,
)
    }
    pub(crate) fn divide(self, other: Self) -> Result<Self> {
        self.multiply(Self::new(other.1, other.0)?)
    }
    fn difference(self, other: Self) -> Result<String> {
        let factors = Self::new(self.1, other.1)?;
        let a = self
.0
.checked_mul(factors.1)
.ok_or("Indicator arithmetic overflow")?;
        let b = other
.0
.checked_mul(factors.0)
.ok_or("Indicator arithmetic overflow")?;
        let d = self
.1
.checked_mul(factors.1)
.ok_or("Indicator arithmetic overflow")?;
        let magnitude = Self::new(a.abs_diff(b), d)?.text();
        Ok(if a < b {
            format!("-{magnitude}")
        } else {
            magnitude
        })
    }
}

fn renamed_amounts(value: sam_domain::planned_value::WbsAmounts) -> Result<WbsIndicatorAmounts> {
    let mut variance = None;
    let mut index = None;
    let mut notices = Vec::new();
    if let Some((ev, pv)) = value
.budget
.total
.as_ref()
.zip(value.planned_value.total.as_ref())
    {
        if ev.currency != pv.currency {
            notices.push("Schedule comparison unavailable: earned and planned currencies differ; no conversion".into());
        } else {
            let earned = Fraction::parse(&ev.amount)?;
            let planned = Fraction::parse(&pv.amount)?;
            variance = Some(sam_domain::dated_costs::ExactMoney {
                currency: ev.currency.clone(),
                amount: earned.difference(planned)?,
            });
            if planned.0 == 0 {
                notices.push("Schedule performance index undefined: planned value is zero".into());
            } else {
                index = Some(earned.multiply(Fraction(planned.1, planned.0))?.text());
            }
        }
    } else {
        notices.push("Schedule comparison unavailable: complete earned and planned totals are required; see scope evidence".into());
    }
    Ok(WbsIndicatorAmounts {
        activity_count: value.activity_count,
        earned: value.budget,
        planned_value: value.planned_value,
        schedule_variance: variance,
        schedule_performance_index: index,
        notices,
    })
}

impl Session {
    /// Read-only frozen-WBS indicator projection of explicit inputs.
    pub fn wbs_schedule_indicator_inputs(
        &self,
        request: &EarnedValueRequest,
) -> Result<WbsIndicatorReport> {
        self.project_wbs_schedule_indicators(self.schedule_indicators(request)?)
    }
    fn project_wbs_schedule_indicators(
        &self,
        activities: ScheduleIndicatorReport,
) -> Result<WbsIndicatorReport> {
        let baseline = self.baseline(&activities.earned_cost.baseline_id)?;
        let indicators: BTreeMap<_, _> = activities
.rows
.iter()
.map(|row| (row.activity_id.as_str(), row))
.collect();
        let mut projected = Vec::with_capacity(activities.planned_value.rows.len());
        for row in &activities.planned_value.rows {
            let indicator = indicators
.get(row.activity_id.as_str())
.ok_or("Missing frozen activity indicator")?;
            projected.push(sam_domain::planned_value::PlannedValueRow {
                activity_id: row.activity_id.clone(),
                baseline_name: row.baseline_name.clone(),
                budget: if indicator.presence == "matched" {
                    indicator.earned.clone()
                } else {
                    None
                },
                planned_value: row.planned_value.clone(),
                baseline_start: row.baseline_start.clone(),
                baseline_finish: row.baseline_finish.clone(),
                calendar_id: row.calendar_id.clone(),
                working_hours: row.working_hours,
                elapsed_working_hours: row.elapsed_working_hours,
                notices: row.notices.clone(),
            });
        }
        let wbs = sam_engine::wbs_planned_value(&baseline.document, &projected)?
.into_iter()
.map(|row| {
                Ok(WbsIndicatorRow {
                    wbs_id: row.wbs_id,
                    parent_id: row.parent_id,
                    baseline_name: row.baseline_name,
                    direct_activity_ids: row.direct_activity_ids,
                    direct: renamed_amounts(row.direct)?,
                    subtree: renamed_amounts(row.subtree)?,
                })
            })
.collect::<Result<Vec<_>>>()?;
        Ok(WbsIndicatorReport {
            kind: "sam_local_wbs_indicator_inputs_v1".into(),
            activities,
            wbs,
        })
    }
    pub fn saved_wbs_schedule_indicators(&self) -> Result<WbsIndicatorReport> {
        // Retain the validated saved request and source pins in the activity evidence.
        self.project_wbs_schedule_indicators(self.saved_schedule_indicators()?)
    }
    pub fn export_wbs_schedule_indicators(
        &self,
        request: &EarnedValueRequest,
        path: &std::path::Path,
) -> Result<()> {
        crate::write_new(path, &json(&self.wbs_schedule_indicator_inputs(request)?)?)
    }
    pub fn export_saved_wbs_schedule_indicators(&self, path: &std::path::Path) -> Result<()> {
        crate::write_new(path, &json(&self.saved_wbs_schedule_indicators()?)?)
    }
    fn join_schedule_indicators(
        &self,
        earned_cost: EarnedValueReport,
) -> Result<ScheduleIndicatorReport> {
        let planned_value = self.planned_value(&PlannedValueRequest {
            baseline_id: earned_cost.baseline_id.clone(),
            expected_revision: earned_cost.current_revision,
            data_date: earned_cost.request.data_date.clone(),
        })?;
        let rows = sam_engine::schedule_indicators(&earned_cost, &planned_value)?;
        Ok(ScheduleIndicatorReport {
            kind: "sam_local_resource_schedule_indicators_v1".into(),
            scope: SCOPE.into(),
            earned_cost,
            planned_value,
            rows,
        })
    }
    pub fn schedule_indicators(
        &self,
        request: &EarnedValueRequest,
) -> Result<ScheduleIndicatorReport> {
        self.join_schedule_indicators(self.earned_value(request)?)
    }
    pub fn saved_schedule_indicators(&self) -> Result<ScheduleIndicatorReport> {
        self.join_schedule_indicators(self.saved_earned_value()?)
    }
    pub fn export_schedule_indicators(
        &self,
        request: &EarnedValueRequest,
        path: &std::path::Path,
) -> Result<()> {
        crate::write_new(path, &json(&self.schedule_indicators(request)?)?)
    }
    pub fn export_saved_schedule_indicators(&self, path: &std::path::Path) -> Result<()> {
        crate::write_new(path, &json(&self.saved_schedule_indicators()?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::{
        dated_costs::ExactMoney,
        planned_value::{WbsAmounts, WbsMoney},
    };

    fn money(currency: &str, amount: &str) -> WbsMoney {
        WbsMoney {
            total: Some(ExactMoney {
                currency: currency.into(),
                amount: amount.into(),
            }),
            known_by_currency: vec![],
            unknown_activity_ids: vec![],
            notices: vec![],
        }
    }
    fn calculate(earned: WbsMoney, planned_value: WbsMoney) -> WbsIndicatorAmounts {
        renamed_amounts(WbsAmounts {
            activity_count: 1,
            budget: earned,
            planned_value,
        })
.unwrap()
    }
    #[test]
    fn reserved_exact_fraction_signs_and_unavailable_scopes() {
        for (e, p, sv, spi) in [
            ("7/30", "11/60", "1/20", "14/11"),
            ("11/60", "7/30", "-1/20", "11/14"),
            ("7/30", "7/30", "0", "1"),
        ] {
            let result = calculate(money("CAD", e), money("CAD", p));
            assert_eq!(result.schedule_variance.unwrap().amount, sv);
            assert_eq!(result.schedule_performance_index.as_deref(), Some(spi));
        }
        let zero = calculate(money("CAD", "7/30"), money("CAD", "0"));
        assert_eq!(zero.schedule_variance.unwrap().amount, "7/30");
        assert!(zero.schedule_performance_index.is_none() && zero.notices[0].contains("zero"));
        let different = calculate(money("CAD", "1"), money("USD", "1"));
        assert!(
            different.schedule_variance.is_none() && different.schedule_performance_index.is_none()
);
        let mut unknown = money("CAD", "1");
        unknown.total = None;
        unknown.unknown_activity_ids.push("removed".into());
        let result = calculate(unknown, money("CAD", "1"));
        assert!(result.schedule_variance.is_none() && result.schedule_performance_index.is_none());
        assert_eq!(result.earned.unknown_activity_ids, ["removed"]);
        assert!(
            Fraction::new(u128::MAX, 1)
.unwrap()
.difference(Fraction::new(1, 2).unwrap())
.is_err()
);
    }
}
