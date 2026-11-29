//! Hypothetical finish-by windows, separate from persisted schedule results.
use crate::resource_preview::{ResourcePreview, ResourcePreviewRequest};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceDeadlineRequest {
    pub kind: ResourceDeadlineKind,
    pub scenario: ResourcePreviewRequest,
    pub finish_by: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum ResourceDeadlineKind {
    #[serde(rename = "sam_resource_deadline_request_v1")]
    FinishBy,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceDeadlineWindow {
    pub latest_start: String,
    pub latest_finish: String,
    /// Signed working hours on this resource calendar, NOT activity float.
    pub start_margin_hours: i64,
    pub meets_finish_by: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceDeadlineAssignment {
    pub resource_id: String,
    pub calendar_id: String,
    pub planned: ResourceDeadlineWindow,
    pub remaining: ResourceDeadlineWindow,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceDeadlineAnalysis {
    pub profile: String,
    pub finish_by: String,
    pub assignment_windows: Vec<ResourceDeadlineAssignment>,
    pub planned_meets_finish_by: bool,
    pub remaining_meets_finish_by: bool,
    pub limits: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceDeadlineReport {
    pub kind: String,
    pub document_sha256: String,
    pub request_sha256: String,
    pub engine_source_sha256: String,
    /// The unchanged independent forward scenario, with its own scope disclosure.
    pub preview: ResourcePreview,
    pub deadline: ResourceDeadlineAnalysis,
}
