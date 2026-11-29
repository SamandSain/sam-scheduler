//! Batch Reports with their recipients: saved beside the project's reports, staged like them (Commit keeps
//! them). A save is previewed first: the review lines and a hash that binds the exact change and revision, and the save
//! refuses a hash that no longer matches. A refused save writes nothing. Nothing here sends anything.
use crate::{json, Result, Session};
use sam_domain::report_batches::{validate_name, ReportBatch, MAX_BATCHES};
use std::collections::BTreeMap;

impl Session {
    pub fn report_batches(&self) -> &BTreeMap<String, ReportBatch> {
        &self.state.activity_layouts.batches
    }

    /// The review lines and the hash that binds this change to this revision. Read-only.
    pub fn preview_batch_save(&self, name: &str, batch: &ReportBatch, replace: bool) -> Result<(Vec<String>, String)> {
        let mut staged = Session::from_persisted_state(self.state.clone(), self.revision())?;
        staged.save_report_batch(name, batch.clone(), replace)?;
        let lines = batch.lines_against(name, self.report_batches().get(name));
        if lines.is_empty() {
            return Err("Nothing changed. Nothing was saved.".into());
        }
        let hash = sam_domain::sha256(&json(&(
            "sam_report_batch_save_v1", &self.document().input.project.id, self.revision(), name, batch, replace, &lines, staged.state(),
))?);
        Ok((lines, hash))
    }

    /// Save with the hash the preview gave: refuses when the project moved or the batch differs from what was reviewed.
    pub fn commit_batch_save(&mut self, name: &str, batch: ReportBatch, replace: bool, approval: &str) -> Result<()> {
        if self.preview_batch_save(name, &batch, replace)?.1 != approval {
            return Err("The batch or the project changed since the review. Review it again; nothing was saved.".into());
        }
        self.save_report_batch(name, batch, replace)
    }

    /// Create is distinct from replacement, as for reports. Staged in the working copy; Commit keeps it.
    pub fn save_report_batch(&mut self, name: &str, batch: ReportBatch, replace: bool) -> Result<()> {
        self.require_whole()?;
        validate_name(name)?;
        let exists = self.report_batches().contains_key(name);
        if exists != replace {
            return Err(if exists { "Batch already exists; explicitly choose replace" } else { "Cannot replace an unknown batch; choose create" }.into());
        }
        if !exists && self.report_batches().len() >= MAX_BATCHES {
            return Err(format!("A project holds at most {MAX_BATCHES} report batches."));
        }
        let mut next = self.state.clone();
        next.activity_layouts.batches.insert(name.into(), batch);
        next.activity_layouts.validate()?;
        if json(&next)? != json(&self.state)? {
            self.replace(next);
        }
        Ok(())
    }

    pub fn delete_report_batch(&mut self, name: &str) -> Result<()> {
        self.require_whole()?;
        let mut next = self.state.clone();
        if next.activity_layouts.batches.remove(name).is_none() {
            return Err("Unknown batch".into());
        }
        self.replace(next);
        Ok(())
    }
}
