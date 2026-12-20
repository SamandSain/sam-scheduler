//! Recipients, Select Recipient). A batch names saved reports and the people who would receive them. SAM's own
//! specification from the standard help, to be confirmed by the interface inventory. The batch only STORES the list:
//! the exact message.
use crate::mail_settings::check_address;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_BATCHES: usize = 32;
pub const MAX_BATCH_REPORTS: usize = 64;
pub const MAX_RECIPIENTS: usize = 50;
pub const MAX_NAME: usize = 100;
pub const MAX_DESCRIPTION: usize = 500;

/// One person a batch is meant for: a valid address, and the name shown beside it (a project member's account, or
/// whatever the planner typed; may be empty).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Recipient {
    pub address: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReportBatch {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub reports: Vec<String>,
    #[serde(default)]
    pub recipients: Vec<Recipient>,
}

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.trim() != name || name.chars().count() > MAX_NAME || name.chars().any(crate::safe_files::is_disguising) {
        return Err(format!("Batch names need 1 to {MAX_NAME} characters without outer spaces, control characters or hidden text-direction characters."));
    }
    Ok(())
}

impl ReportBatch {
    /// Whether the batch can be kept: reports exist and are listed once, addresses are valid and listed once (in any
    /// letter case), and the counts are within the limits.
    pub fn validate(&self, report_exists: impl Fn(&str) -> bool) -> Result<(), String> {
        if self.description.chars().count() > MAX_DESCRIPTION || self.description.chars().any(|c| c.is_control() && c != '\n') {
            return Err(format!("A batch description may not be longer than {MAX_DESCRIPTION} characters or hold control characters."));
        }
        if self.reports.len() > MAX_BATCH_REPORTS {
            return Err(format!("A batch holds at most {MAX_BATCH_REPORTS} reports."));
        }
        for (i, report) in self.reports.iter().enumerate() {
            if !report_exists(report) {
                return Err(format!("Report {report:?} is not a saved report."));
            }
            if self.reports[..i].contains(report) {
                return Err(format!("Report {report:?} is listed twice."));
            }
        }
        if self.recipients.len() > MAX_RECIPIENTS {
            return Err(format!("A batch holds at most {MAX_RECIPIENTS} recipients."));
        }
        for (i, r) in self.recipients.iter().enumerate() {
            check_address("a recipient address", &r.address).map_err(|e| format!("{e} ({:?})", r.address))?;
            if r.name.chars().count() > MAX_NAME || r.name.chars().any(char::is_control) {
                return Err(format!("The name beside {:?} is too long or holds control characters.", r.address));
            }
            if self.recipients[..i].iter().any(|o| o.address.eq_ignore_ascii_case(&r.address)) {
                return Err(format!("{:?} is listed twice.", r.address));
            }
        }
        Ok(())
    }

    /// Plain-words lines naming what differs from `before` (None: a new batch), for the review before Commit.
    pub fn lines_against(&self, name: &str, before: Option<&ReportBatch>) -> Vec<String> {
        let Some(old) = before else {
            return vec![format!("New batch {name:?}: {} report(s), {} recipient(s). Nothing is sent.", self.reports.len(), self.recipients.len())];
        };
        let mut lines = Vec::new();
        if old.description != self.description {
            lines.push(format!("Description of {name:?} changes."));
        }
        for r in self.reports.iter().filter(|r| !old.reports.contains(r)) { lines.push(format!("{name:?}: report {r:?} is added.")); }
        for r in old.reports.iter().filter(|r| !self.reports.contains(r)) { lines.push(format!("{name:?}: report {r:?} is removed.")); }
        if old.reports != self.reports && self.reports.len() == old.reports.len() && self.reports.iter().all(|r| old.reports.contains(r)) {
            lines.push(format!("{name:?}: the order of the reports changes."));
        }
        let has = |list: &[Recipient], a: &str| list.iter().any(|r| r.address.eq_ignore_ascii_case(a));
        for r in self.recipients.iter().filter(|r| !has(&old.recipients, &r.address)) { lines.push(format!("{name:?}: recipient {} is added.", r.address)); }
        for r in old.recipients.iter().filter(|r| !has(&self.recipients, &r.address)) { lines.push(format!("{name:?}: recipient {} is removed.", r.address)); }
        lines
    }
}

/// Every batch of a project, by name.
pub fn validate_all(batches: &BTreeMap<String, ReportBatch>, report_exists: impl Fn(&str) -> bool + Copy) -> Result<(), String> {
    if batches.len() > MAX_BATCHES {
        return Err(format!("A project holds at most {MAX_BATCHES} report batches."));
    }
    for (name, batch) in batches {
        validate_name(name)?;
        batch.validate(report_exists).map_err(|e| format!("Batch {name:?}: {e}"))?;
    }
    Ok(())
}
