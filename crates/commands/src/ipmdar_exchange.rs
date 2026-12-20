//! IPMDAR Schedule Performance Dataset export (EXCHANGE-008 part 1): the project's schedule as
//! the IPMDAR file format's ZIP of JSON tables. Reads the saved, current
//! calculation and the project baseline; writes only the new file.
use crate::{Result, Session, current, write_new};
use sam_domain::{baselines::BaselineSlot, planned_value::PlannedValueRequest};
use sam_exchange::ipmdar::{self, BaselineInput, Metadata, Report, Request, Units};
use sam_exchange::ipmdar_cpd::{self, CpdActivity, CpdReport, CpdRequest};
use std::path::Path;

impl Session {
    /// Write the Schedule Performance Dataset to a new file. Refuses an unscheduled or stale project.
    pub fn export_ipmdar_spd(&self, path: &Path, units: Units, metadata: &Metadata) -> Result<Report> {
        self.export_ipmdar_spd_with_obs(path, units, metadata, None)
    }
    /// The same export with the enterprise OBS, so each task names its responsible OBS element (the standard OBSElementID).
    pub fn export_ipmdar_spd_with_obs(&self, path: &Path, units: Units, metadata: &Metadata, obs: Option<&sam_domain::obs::Directory>) -> Result<Report> {
        let (bytes, report) = self.export_ipmdar_spd_bytes(units, metadata, obs)?;
        write_new(path, &bytes)?;
        Ok(report)
    }
    /// The Schedule Performance Dataset as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_ipmdar_spd_bytes(&self, units: Units, metadata: &Metadata, obs: Option<&sam_domain::obs::Directory>) -> Result<(Vec<u8>, Report)> {
        let doc = self.document();
        let calc = match &self.state.calculation {
            Some(calc) if current(doc, calc)? => calc,
            Some(_) => return Err(format!("Project {} has to be scheduled and summarised to be exported in IPMDAR format.", doc.input.project.id)),
            None => return Err(format!("Project {} has to be scheduled and summarised to be exported in IPMDAR format.", doc.input.project.id)),
        };
        let baseline = match self.state.baseline_assignments.get(&BaselineSlot::Project) {
            Some(id) => Some(self.baseline(id)?),
            None => None,
        };
        let input = baseline.as_ref().map(|b| BaselineInput { document: &b.document, calculation: b.calculation.as_ref() });
        let export = ipmdar::export(&Request { document: doc, calculation: Some(calc), baseline: input, units, metadata, obs })?;
        Ok((export.bytes, export.report))
    }

    /// Write the Contract Performance Dataset (EXCHANGE-008 part 2) to a new file from the saved
    /// performance inputs (earned value), the same baseline's planned value and the budget-rate
    /// estimate at completion. Refuses a project with no saved or stale inputs; writes nothing then.
    pub fn export_ipmdar_cpd(&self, path: &Path, metadata: &Metadata) -> Result<CpdReport> {
        self.export_ipmdar_cpd_with_obs(path, metadata, None)
    }
    /// The same export with the enterprise OBS, so control accounts point to their responsible managers (STRUCTURE-004).
    pub fn export_ipmdar_cpd_with_obs(&self, path: &Path, metadata: &Metadata, obs: Option<&sam_domain::obs::Directory>) -> Result<CpdReport> {
        let (bytes, report) = self.export_ipmdar_cpd_bytes(metadata, obs)?;
        write_new(path, &bytes)?;
        Ok(report)
    }
    /// The Contract Performance Dataset as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_ipmdar_cpd_bytes(&self, metadata: &Metadata, obs: Option<&sam_domain::obs::Directory>) -> Result<(Vec<u8>, CpdReport)> {
        let earned = self.saved_earned_value()?;
        let planned = self.planned_value(&PlannedValueRequest {
            baseline_id: earned.baseline_id.clone(),
            expected_revision: self.revision(),
            data_date: earned.request.data_date.clone(),
        })?;
        let calculation = match &self.state.calculation {
            Some(calc) if current(self.document(), calc)? => Some(calc),
            _ => None,
        };
        let mut activities = Vec::new();
        for row in earned.rows.iter().filter(|r| r.presence == "matched") {
            let pv = planned.rows.iter().find(|p| p.activity_id == row.activity_id);
            let planned_value = pv.and_then(|p| p.planned_value.clone());
            let forecast = sam_engine::earned_value_forecast(&row.activity_id, &row.budget, &planned_value, &row.earned, &row.actual)?;
            activities.push(CpdActivity {
                activity_id: row.activity_id.clone(),
                budget: row.budget.clone(),
                planned: planned_value,
                earned: row.earned.clone(),
                actual: row.actual.clone(),
                at_completion: forecast.forecasts.iter().find(|f| f.technique == "budget_rate").and_then(|f| f.estimate_at_completion.clone()),
                baseline_start: pv.and_then(|p| p.baseline_start.clone()),
                baseline_finish: pv.and_then(|p| p.baseline_finish.clone()),
            });
        }
        let export = ipmdar_cpd::export(&CpdRequest { document: self.document(), calculation, activities: &activities, metadata, obs })?;
        Ok((export.bytes, export.report))
    }
}
