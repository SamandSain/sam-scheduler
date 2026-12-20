use crate::{Result, Session, current, json};
use sam_domain::{
    planned_value::{PlannedValueReport, PlannedValueRequest, SCOPE},
    sha256,
};
impl Session {
    pub fn wbs_planned_value(
        &self,
        request: &PlannedValueRequest,
) -> Result<sam_domain::planned_value::WbsPlannedValueReport> {
        let activities = self.planned_value(request)?;
        let baseline = self.baseline(&request.baseline_id)?;
        let wbs = sam_engine::wbs_planned_value(&baseline.document, &activities.rows)?;
        Ok(sam_domain::planned_value::WbsPlannedValueReport {
            kind: "sam_local_wbs_resource_planned_value_v1".into(),
            scope: sam_domain::planned_value::WBS_SCOPE.into(),
            activities,
            wbs,
        })
    }
    pub fn export_wbs_planned_value(
        &self,
        request: &PlannedValueRequest,
        path: &std::path::Path,
) -> Result<()> {
        crate::write_new(path, &json(&self.wbs_planned_value(request)?)?)
    }
    /// Read-only report over one exact baseline capsule; no current dates substituted.
    pub fn planned_value(&self, request: &PlannedValueRequest) -> Result<PlannedValueReport> {
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before reporting planned value".into());
        }
        self.planned_value_of_state(request)
    }
    pub(crate) fn planned_value_of_state(&self, request: &PlannedValueRequest) -> Result<PlannedValueReport> {
        if request.expected_revision != self.revision() {
            return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", self.revision()));
        }
        if request.data_date != self.document().input.project.data_date {
            return Err("Planned-value request Data Date differs from the current project".into());
        }
        let mut baseline = self.baseline(&request.baseline_id)?;
        // An imported project is read on the assignments and resources its file holds, on the project and on its frozen
        // baseline (resource_copy::view_detached), as earned cost reads them.
        baseline.document = crate::resource_copy::view_detached(&baseline.document);
        let project = crate::resource_copy::view_detached(self.document());
        for doc in [&baseline.document, &project] {
            crate::validate(doc)?;
            crate::costs::require_edit(doc)?;
        }
        let unavailable = match baseline.calculation.as_ref() {
            None => Some("Baseline has no independent calculation"),
            Some(c) if !current(&baseline.document, c)? => Some(
                "Frozen calculation source, profile or input pins differ; historical bytes remain unchanged. Capture a new baseline explicitly after Schedule for this build",
),
            _ => None,
        };
        Ok(PlannedValueReport {
            kind: "sam_local_resource_planned_value_v1".into(),
            scope: SCOPE.into(),
            project_id: self.document().input.project.id.clone(),
            baseline_name: baseline.name.clone(),
            baseline_revision: baseline.source_revision,
            baseline_engine_source_sha256: baseline
.calculation
.as_ref()
.map(|c| c.engine_source_sha256.clone()),
            current_revision: self.revision(),
            document_sha256: sha256(&json(self.document())?),
            state_sha256: sha256(&json(self.state())?),
            engine_source_sha256: sam_engine::source_hash(),
            request_sha256: sha256(&json(request)?),
            request: request.clone(),
            rows: sam_engine::baseline_planned_value(&baseline, &request.data_date, unavailable)?,
        })
    }
    pub fn export_planned_value(
        &self,
        request: &PlannedValueRequest,
        path: &std::path::Path,
) -> Result<()> {
        crate::write_new(path, &json(&self.planned_value(request)?)?)
    }
}
