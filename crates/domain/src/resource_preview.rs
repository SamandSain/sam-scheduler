//! Separate scenario types: never deserialize these as a persisted schedule.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePreviewRequest {
    pub kind: ResourcePreviewKind,
    pub document_sha256: String,
    pub activity_id: String,
    pub rates: Vec<ResourcePreviewRate>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum ResourcePreviewKind {
    #[serde(rename = "sam_resource_dependent_preview_v1")]
    FixedUnitsPerTime,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePreviewRate {
    pub resource_id: String,
    /// Positive decimal resource-hours per calendar working hour.
    pub units_per_hour: String,
    pub drives_activity: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceWindow {
    pub resource_id: String,
    pub calendar_id: String,
    pub units_per_hour: String,
    pub planned_units_hours: String,
    pub remaining_units_hours: String,
    pub planned_work_hours: u32,
    pub remaining_work_hours: u32,
    pub start: String,
    pub planned_finish: String,
    pub remaining_finish: String,
    /// False for a nondriving assignment: its window is the activity's, not its own.
    #[serde(default = "driving_default", skip_serializing_if = "is_driving")]
    pub drives_activity: bool,
}
fn driving_default() -> bool {
    true
}
fn is_driving(v: &bool) -> bool {
    *v
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceSpan {
    pub start: String,
    pub finish: String,
    /// Civil span, not effort or persisted activity duration.
    pub elapsed_hours: i64,
    /// Activity-calendar time within the envelope, not an assignment denominator.
    pub activity_calendar_hours: i64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePreview {
    pub profile: String,
    pub project_id: String,
    pub activity_id: String,
    pub data_date: String,
    pub excluded_activity_ids: Vec<String>,
    pub assignment_windows: Vec<ResourceWindow>,
    pub planned_span: ResourceSpan,
    pub remaining_span: ResourceSpan,
    pub schedule_integrated: bool,
    #[serde(rename = "source_parity_verified")]
    pub compat_parity_verified: bool,
    pub limits: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePreviewReport {
    pub kind: String,
    pub document_sha256: String,
    pub request_sha256: String,
    pub engine_source_sha256: String,
    pub preview: ResourcePreview,
}
