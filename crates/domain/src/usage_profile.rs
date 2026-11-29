//! Resource and activity usage profiles: one subject's time-phased units over calendar buckets (INTERFACE-011).
use crate::usage_grid::Timescale;
use serde::{Deserialize, Serialize};
pub const KIND: &str = "sam_usage_profile_v1";
pub const SCOPE: &str = "Read-only profile of one resource (all its activities) or one activity (all its resources): whole-hour Labor/Nonlabor planned or remaining units per calendar bucket, with the running total. Built from the usage spreadsheet, so buckets, windows and bounds are the same (weeks start Monday). Exact values are kept; the display column rounds each cell half-up to a whole unit as the spreadsheet does, independently, so displayed cells may not add to the displayed total. SAM's own specification; no limit line, cost or native chart parity.";
pub const DISPLAY_NOTE: &str = "Display cells are rounded half-up to whole units one by one (source spreadsheet rule); exact values are authoritative.";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Subject {
    Resource { resource_id: String },
    Activity { activity_id: String },
    /// A role: the demand of the resources whose primary role it is.
    Role { role_id: String },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure { Planned, Remaining }
impl Measure {
    pub fn name(self) -> &'static str { match self { Self::Planned => "planned", Self::Remaining => "remaining" } }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRequest {
    pub subject: Subject,
    pub measure: Measure,
    pub timescale: Timescale,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
}
impl ProfileRequest {
    pub fn new(subject: Subject, measure: Measure, timescale: Timescale) -> Self { Self { subject, measure, timescale, from: None, to: None } }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub start: String,
    /// Exclusive.
    pub finish: String,
    pub label: String,
    /// Exact reduced value (integer or n/d) of this bucket.
    pub units_hours: String,
    /// Exact running total up to and including this bucket.
    pub cumulative_units_hours: String,
    /// Half-up whole-unit display of `units_hours`.
    pub display: String,
    /// Half-up whole-unit display of the running total.
    pub cumulative_display: String,
}
/// One part of the subject's total: an activity of a resource profile, or a resource of an activity profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contributor {
    pub id: String,
    pub total_units_hours: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub kind: String,
    pub document_sha256: String,
    pub engine_source_sha256: String,
    pub project_id: String,
    pub data_date: String,
    pub scope: String,
    pub subject: Subject,
    pub measure: Measure,
    pub timescale: Timescale,
    pub from: Option<String>,
    pub to: Option<String>,
    pub points: Vec<Point>,
    pub total_units_hours: String,
    pub total_display: String,
    pub display_note: String,
    pub contributors: Vec<Contributor>,
    /// Role profiles only: the role's limit in hours per bucket (None where the capacity is unavailable), from the
    /// role limit source the caller named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_hours: Option<Vec<Option<String>>>,
    /// Role profiles only: per bucket, whether the demand is above the limit (false where the limit is unavailable).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub over_limit: Vec<bool>,
}
