use crate::{Result, Session, json};
use sam_domain::{
    earned_value::{EarnedValueReport, EarnedValueRequest, SCOPE},
    sha256,
};
impl Session {
    /// Stage an explicit create or replacement without changing document/calculated state.
    pub fn stage_performance_inputs(
        &mut self,
        request: &EarnedValueRequest,
        replace: bool,
) -> Result<()> {
        if self.state.performance_inputs.is_some() != replace {
            return Err(if replace {
                "No saved performance inputs to replace"
            } else {
                "Performance inputs already exist; explicitly choose replace"
            }
.into());
        }
        let report = self.earned_value(request)?;
        let mut next = self.state.clone();
        next.performance_inputs = Some(sam_domain::earned_value::SavedPerformanceInputs {
            request: request.clone(),
            document_sha256: report.document_sha256,
            engine_source_sha256: report.engine_source_sha256,
        });
        sam_domain::earned_value::validate_saved(&next)?;
        if json(&next)? != json(&self.state)? {
            self.replace(next);
        }
        Ok(())
    }

    pub fn clear_performance_inputs(&mut self) -> Result<()> {
        self.require_whole()?;
        if self.state.performance_inputs.is_some() {
            let mut next = self.state.clone();
            next.performance_inputs = None;
            self.replace(next);
        }
        Ok(())
    }

    /// Reports use current revision/state pins, retaining the original request in state.
    pub fn saved_earned_value(&self) -> Result<EarnedValueReport> {
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before reporting earned cost".into());
        }
        self.saved_earned_value_of_state()
    }

    /// The saved earned value of this state whether or not it is committed yet: Summarize stores it from a staged
    /// Preview, and the committed state must give the same values.
    pub(crate) fn saved_earned_value_of_state(&self) -> Result<EarnedValueReport> {
        sam_domain::earned_value::validate_saved(self.state())?;
        let saved = self
.state
.performance_inputs
.as_ref()
.ok_or("No saved performance inputs")?;
        if saved.engine_source_sha256 != sam_engine::source_hash() {
            return Err("Saved performance inputs have an old calculation source; explicitly replace inputs against this build before reporting".into());
        }
        if saved.document_sha256 != sha256(&json(self.document())?)
            || saved.request.data_date != self.document().input.project.data_date
        {
            return Err("Saved performance inputs are stale: project inputs or Data Date changed. Inspect retained inputs and explicitly replace before reporting".into());
        }
        let mut request = saved.request.clone();
        request.expected_revision = self.revision();
        let mut report = self.earned_value_of_state(&request)?;
        report.saved_inputs = Some(saved.clone());
        Ok(report)
    }

    pub fn export_saved_earned_value(&self, path: &std::path::Path) -> Result<()> {
        crate::write_new(path, &json(&self.saved_earned_value()?)?)
    }
    /// Read-only scenario against one committed revision and exact frozen baseline bytes.
    pub fn earned_value(&self, request: &EarnedValueRequest) -> Result<EarnedValueReport> {
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before reporting earned cost".into());
        }
        self.earned_value_of_state(request)
    }

    fn earned_value_of_state(&self, request: &EarnedValueRequest) -> Result<EarnedValueReport> {
        if request.expected_revision != self.revision() {
            return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", self.revision()));
        }
        if request.data_date != self.document().input.project.data_date {
            return Err("Earned-cost request Data Date differs from the current project".into());
        }
        let baseline = self.baseline(&request.baseline_id)?;
        // An imported project is read on the assignments and resources its file holds (resource_copy::view_document), on
        // the project and on each frozen baseline of it, as the Summary and the usage views read them; the retained-source
        // refusal of the cost hub does not apply to what is only read.
        let (baseline_doc, project_doc) = (crate::resource_copy::view_detached(&baseline.document), crate::resource_copy::view_detached(self.document()));
        for doc in [&baseline_doc, &project_doc] {
            crate::validate(doc)?;
            crate::costs::require_edit(doc)?;
        }
        Ok(EarnedValueReport {
            saved_inputs: None,
            kind: "sam_manual_resource_earned_cost_v1".into(),
            scope: SCOPE.into(),
            project_id: self.document().input.project.id.clone(),
            baseline_id: request.baseline_id.clone(),
            baseline_name: baseline.name,
            baseline_revision: baseline.source_revision,
            current_revision: self.revision(),
            document_sha256: sha256(&json(self.document())?),
            state_sha256: sha256(&json(self.state())?),
            engine_source_sha256: sam_engine::source_hash(),
            request_sha256: sha256(&json(request)?),
            request: request.clone(),
            rows: sam_engine::earned_value(
                &baseline_doc,
                &project_doc,
                &request.performance,
)?,
        })
    }
    pub fn export_earned_value(
        &self,
        request: &EarnedValueRequest,
        path: &std::path::Path,
) -> Result<()> {
        crate::write_new(path, &json(&self.earned_value(request)?)?)
    }
}
