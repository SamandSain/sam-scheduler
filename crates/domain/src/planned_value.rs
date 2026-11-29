//! Read-only local resource planned value. No persisted derived results.
use crate::dated_costs::ExactMoney;
use serde::{Deserialize, Serialize};
pub const SCOPE: &str = "Local resource-only planned value at the explicit current Data Date. Frozen unstarted Task Dependent assignment windows, activity-calendar whole working hours and flat Labor/Nonlabor prices. Exact fractions, clamped cutoff, no rounding or FX. Unknown money/dates remain unknown, including before start. No total source BAC, expenses, curves, manual buckets, performance inference or compatibility. Historical snapshots and current state are unchanged.";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedValueRequest {
    pub baseline_id: String,
    pub expected_revision: i64,
    pub data_date: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedValueRow {
    pub activity_id: String,
    pub baseline_name: Option<String>,
    pub budget: Option<ExactMoney>,
    pub planned_value: Option<ExactMoney>,
    pub baseline_start: Option<String>,
    pub baseline_finish: Option<String>,
    pub calendar_id: String,
    pub working_hours: Option<u32>,
    pub elapsed_working_hours: Option<u32>,
    pub notices: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedValueReport {
    pub kind: String,
    pub scope: String,
    pub project_id: String,
    pub baseline_name: String,
    pub baseline_revision: i64,
    pub baseline_engine_source_sha256: Option<String>,
    pub current_revision: i64,
    pub document_sha256: String,
    pub state_sha256: String,
    pub engine_source_sha256: String,
    pub request_sha256: String,
    pub request: PlannedValueRequest,
    pub rows: Vec<PlannedValueRow>,
}

pub const WBS_SCOPE: &str = "Local resource-only budget/planned-value sums from the explicitly selected frozen baseline WBS tree. Direct and inclusive subtree scopes are separate; never add parent and child subtree totals. Known subtotals stay separated by currency. Unknown activities, mixed currencies and empty scopes have no total. No current-tree substitution, FX, expenses, total source BAC or compatibility.";
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WbsMoney {
    pub total: Option<ExactMoney>,
    /// Partial known contributions, not a complete total when unknown IDs exist.
    pub known_by_currency: Vec<ExactMoney>,
    pub unknown_activity_ids: Vec<String>,
    pub notices: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WbsAmounts {
    pub activity_count: usize,
    pub budget: WbsMoney,
    pub planned_value: WbsMoney,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WbsPlannedValueRow {
    pub wbs_id: String,
    pub parent_id: Option<String>,
    pub baseline_name: String,
    pub direct_activity_ids: Vec<String>,
    pub direct: WbsAmounts,
    pub subtree: WbsAmounts,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WbsPlannedValueReport {
    pub kind: String,
    pub scope: String,
    /// Exact guarded activity report, including snapshot/request/state/source identity.
    pub activities: PlannedValueReport,
    pub wbs: Vec<WbsPlannedValueRow>,
}
