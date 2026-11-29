//! Read-only local resource scenario, retaining both guarded source reports.
use crate::{
    dated_costs::ExactMoney, earned_value::EarnedValueReport, planned_value::PlannedValueReport,
};
use serde::{Deserialize, Serialize};

pub const SCOPE: &str = "Local resource-only schedule indicators from explicit manual performance and frozen planned value for the same baseline and current Data Date. SV = earned minus planned; SPI = earned / planned. Exact fractions, no rounding or FX. Unknown, unmatched and stale-source values remain unavailable; zero planned value has no SPI. No total source BAC, WBS earned-value techniques, expenses, curves or compatibility. Read-only; historical snapshots and saved inputs are unchanged.";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleIndicatorRow {
    pub activity_id: String,
    pub presence: String,
    pub earned: Option<ExactMoney>,
    pub planned_value: Option<ExactMoney>,
    pub schedule_variance: Option<ExactMoney>,
    pub schedule_performance_index: Option<String>,
    pub notices: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleIndicatorReport {
    pub kind: String,
    pub scope: String,
    pub earned_cost: EarnedValueReport,
    pub planned_value: PlannedValueReport,
    pub rows: Vec<ScheduleIndicatorRow>,
}
