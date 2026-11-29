//! Time-bucketed usage spreadsheet (resource by activity, planned/remaining hours per bucket).
use serde::{Deserialize, Serialize};
pub const KIND: &str = "sam_usage_grid_v1";
pub const SCOPE: &str = "Read-only bucketed view of whole-hour Labor/Nonlabor planned and remaining units on the current project. Buckets follow the Data Date window with SAM's own calendar-date boundaries (weeks start Monday). Distribution plans, when attached, supply their own hourly values; other assignments use the ordinary uniform allocation. No cost, actual, earned or limit columns; no native numeric compatibility.";
/// Hard upper bound on columns so a request can never build an unbounded grid.
pub const MAX_BUCKETS: usize = 4000;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timescale { Day, Week, Month, Quarter, Year }
impl Timescale {
    pub const ALL: [Timescale; 5] = [Self::Day, Self::Week, Self::Month, Self::Quarter, Self::Year];
    pub fn name(self) -> &'static str {
        match self { Self::Day => "day", Self::Week => "week", Self::Month => "month", Self::Quarter => "quarter", Self::Year => "year" }
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::ALL.into_iter().find(|t| t.name() == text.trim().to_ascii_lowercase()).ok_or_else(|| "Timescale must be day, week, month, quarter or year".to_string())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub timescale: Timescale,
    /// Optional inclusive first calendar date (YYYY-MM-DD); hours before it are left out of the grid.
    #[serde(default)]
    pub from: Option<String>,
    /// Optional inclusive last calendar date (YYYY-MM-DD); hours after it are left out of the grid.
    #[serde(default)]
    pub to: Option<String>,
    /// Show running totals across buckets instead of per-bucket values.
    #[serde(default)]
    pub cumulative: bool,
}
impl Request {
    pub fn new(timescale: Timescale) -> Self { Self { timescale, from: None, to: None, cumulative: false } }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bucket {
    /// First calendar date in the bucket (YYYY-MM-DD).
    pub start: String,
    /// First calendar date after the bucket (YYYY-MM-DD), exclusive.
    pub finish: String,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub resource_id: String,
    /// None for the resource total row; Some for one activity assignment under it.
    pub activity_id: Option<String>,
    /// Exact reduced values (integer or n/d), one per bucket.
    pub planned_units_hours: Vec<String>,
    pub remaining_units_hours: Vec<String>,
    /// Totals over the window (never cumulative-adjusted).
    pub total_planned_units_hours: String,
    pub total_remaining_units_hours: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageGrid {
    pub kind: String,
    pub document_sha256: String,
    pub engine_source_sha256: String,
    pub project_id: String,
    pub data_date: String,
    pub scope: String,
    pub timescale: Timescale,
    pub cumulative: bool,
    pub from: Option<String>,
    pub to: Option<String>,
    pub buckets: Vec<Bucket>,
    pub rows: Vec<Row>,
}
