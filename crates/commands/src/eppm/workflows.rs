//!
//! - Timesheet approval in EPPM: a manager approves or rejects a submitted timesheet, or adds a
//!   note, through the reviewed REST or SOAP route (`super::review`), which reads the timesheet
//!   by its two-part key, checks the status and LastUpdateDate it was read with, and writes only
//!   the reviewed Status or Notes. Status values are the ones the Web Services reference lists.
//! - Timesheet approval delegates: EPPM publishes TimesheetDelegate read-only, so assigning,
//!   activating, deactivating and removing a delegate writes TSDELEGATE through the reviewed
//!   writer, only with the company's agreement to direct database writes, and only by the approver
//!   the row names (or an Admin Superuser).
//! - Status review (`super::status_review`, UI-08), dashboards and workspaces (`super::views`,
//!   D7) are the other built workflows; Unifier schedule-sheet links are not built.
//!
//! Unverified until an EPPM 25.12 capture: that Status and
//! Notes are writable through REST/SOAP Timesheet update, which status a one- or two-level
//! approval should send (the manager chooses; EPPM's approval levels are server settings), how
//! EPPM records the audit row of an Integration API decision, and the company's hosting mode,
//! release and the workflows it actually uses.

use super::contract::{Change, ObjectRow, Operation, Plan};
use super::views::{DirectWrites, EppmDirectAuthority};
use crate::compat_database::Provider;
use sam_storage::eppm_pmdb;
use sam_storage::compat_write::{self, Evaluation, Row};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Built {
    Built,
    Gated,
    NotBuilt,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Workflow {
    pub name: &'static str,
    pub route: &'static str,
    pub state: Built,
    pub note: &'static str,
}

/// The P4 candidate workflows and how SAM serves each. The company's actual selection is not
/// known; every row stays unverified until it is.
pub const WORKFLOWS: &[Workflow] = &[
    Workflow { name: "Timesheet approval, rejection and notes", route: "REST or SOAP Timesheet update (reviewed)", state: Built::Built, note: "Status values from the Web Services reference; writability unverified" },
    Workflow { name: "Timesheet approval delegates", route: "EPPM database TSDELEGATE (reviewed, company agreement)", state: Built::Built, note: "TimesheetDelegate is read-only in REST" },
    Workflow { name: "Timesheet entry and submission", route: "REST or SOAP Timesheet and ResourceHour (reviewed)", state: Built::Gated, note: "Team Member enters time; SAM reads it. Entry on behalf of a resource needs the company's confirmation of the workflow" },
    Workflow { name: "Team Member status update review", route: "EPPM database (reviewed, company agreement; UI-08)", state: Built::Built, note: "25.12 workflow; 26.10 changes gated" },
    Workflow { name: "Dashboards, workspaces and views", route: "EPPM database (reviewed, company agreement; D7)", state: Built::Built, note: "Workspace creation not built" },
    Workflow { name: "Unifier schedule sheet links", route: "none", state: Built::NotBuilt, note: "Deprecated in 25.4; needs evidence that the company relies on it" },
];

/// The timesheet statuses the Web Services reference lists.
pub const TIMESHEET_STATUSES: &[&str] = &[
    "Submitted",
    "Approved",
    "Resource Manager Approved",
    "Project Manager Approved",
    "Active",
    "Rejected",
    "Not Started",
    "Resubmitted",
    "Reopened",
    "Submitted for RM",
    "Resubmitted for RM",
];

/// Statuses a manager may decide on.
const AWAITING: &[&str] = &["Submitted", "Resubmitted", "Submitted for RM", "Resubmitted for RM", "Resource Manager Approved", "Project Manager Approved"];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "decision")]
pub enum TimesheetDecision {
    /// Approve to the status the manager chooses: Approved, Resource Manager Approved or Project
    /// Manager Approved (one or two approval levels are EPPM server settings).
    Approve { to: String },
    Reject,
    AddNote { text: String },
}

/// The reviewed REST/SOAP plan for one decision on a timesheet as read (its TimesheetPeriodObjectId,
/// ResourceObjectId, Status, LastUpdateDate and, for a note, Notes).
pub fn timesheet_plan(sheet: &ObjectRow, decision: &TimesheetDecision) -> Result<Plan, String> {
    let get = |field: &str| sheet.get(field).cloned().flatten();
    let status = get("Status").ok_or("The timesheet was read without its Status")?;
    let mut base: ObjectRow = ["Status", "LastUpdateDate"].iter().map(|field| ((*field).to_owned(), get(field))).collect();
    let key: ObjectRow = ["TimesheetPeriodObjectId", "ResourceObjectId"]
.iter()
.map(|field| get(field).map(|value| ((*field).to_owned(), Some(value))).ok_or_else(|| format!("The timesheet was read without its {field}")))
.collect::<Result<_, String>>()?;
    let values: ObjectRow = match decision {
        TimesheetDecision::Approve { to } => {
            if !matches!(to.as_str(), "Approved" | "Resource Manager Approved" | "Project Manager Approved") {
                return Err(format!("{to} is not an approval status"));
            }
            if !AWAITING.contains(&status.as_str()) {
                return Err(format!("A {status} timesheet is not awaiting approval. Nothing was written."));
            }
            [("Status".to_owned(), Some(to.clone()))].into()
        }
        TimesheetDecision::Reject => {
            if !AWAITING.contains(&status.as_str()) {
                return Err(format!("A {status} timesheet is not awaiting approval. Nothing was written."));
            }
            [("Status".to_owned(), Some("Rejected".to_owned()))].into()
        }
        TimesheetDecision::AddNote { text } => {
            let text = text.trim();
            if text.is_empty() {
                return Err("Type the note".into());
            }
            let notes = get("Notes");
            base.insert("Notes".into(), notes.clone());
            let joined = match notes.filter(|existing| !existing.trim().is_empty()) {
                Some(existing) => format!("{existing}\n{text}"),
                None => text.to_owned(),
            };
            [("Notes".to_owned(), Some(joined))].into()
        }
    };
    Ok(Plan { object: "Timesheet".into(), operation: Operation::Update, changes: vec![Change { object_id: None, key, values, base: Some(base) }] })
}

/// One delegate change. Activate, deactivate and remove carry the TSDELEGATE row as read.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "change")]
pub enum DelegateChange {
    /// Assign a delegate for the approver (USERS.user_id), for one project (project manager
    /// delegate) or none (resource manager delegate). Assigned inactive, as the standard help describes
    /// assigning first and activating later.
    Assign { approver: i64, delegate: i64, project: Option<i64> },
    Activate { row: Row },
    Deactivate { row: Row },
    Remove { row: Row },
}

fn key_of(row: &Row) -> Result<Row, String> {
    let id = row.get("ts_delegate_id").cloned().flatten().ok_or("The delegate row was read without ts_delegate_id")?;
    Ok([("ts_delegate_id".to_owned(), Some(id))].into())
}

/// The reviewed-writer plan for delegate changes.
pub fn delegate_plan(actor: &str, stamp: &str, changes: &[DelegateChange]) -> Result<compat_write::Plan, String> {
    let mut out = Vec::new();
    for change in changes {
        out.push(match change {
            DelegateChange::Assign { approver, delegate, project } => {
                if approver == delegate {
                    return Err("An approver cannot delegate to itself".into());
                }
                compat_write::Change {
                    table: "TSDELEGATE".into(),
                    operation: compat_write::Operation::Insert,
                    key: Row::new(),
                    values: [
                        ("user_id".to_owned(), Some(approver.to_string())),
                        ("ts_delegate_user_id".to_owned(), Some(delegate.to_string())),
                        ("proj_id".to_owned(), project.map(|p| p.to_string())),
                        ("active_flag".to_owned(), Some("N".into())),
                    ]
.into(),
                    base: None,
                }
            }
            DelegateChange::Activate { row } | DelegateChange::Deactivate { row } => compat_write::Change {
                table: "TSDELEGATE".into(),
                operation: compat_write::Operation::Update,
                key: key_of(row)?,
                values: [("active_flag".to_owned(), Some(if matches!(change, DelegateChange::Activate { .. }) { "Y" } else { "N" }.to_owned()))].into(),
                base: Some(row.clone()),
            },
            DelegateChange::Remove { row } => {
                compat_write::Change { table: "TSDELEGATE".into(), operation: compat_write::Operation::Delete, key: key_of(row)?, values: Row::new(), base: Some(row.clone()) }
            }
        });
    }
    Ok(compat_write::Plan { actor: actor.to_owned(), stamp: stamp.to_owned(), changes: out })
}

/// The approver's delegate rows (TSDELEGATE.user_id), read only.
pub fn delegates(provider: &dyn Provider, approver: i64) -> Result<Vec<Row>, String> {
    let writer = provider.writer().ok_or("This kind of database has no transaction reader yet")?;
    let rows = eppm_pmdb::select(writer, &[("TSDELEGATE", [("user_id".to_owned(), Some(approver.to_string()))].into())])?;
    Ok(rows.into_iter().flatten().filter(|row| row.get("delete_date").cloned().flatten().is_none_or(|d| d.is_empty())).collect())
}

fn only_delegates(plan: &compat_write::Plan, agreement: DirectWrites) -> Result<(), String> {
    if agreement != DirectWrites::CompanyAgreed {
        return Err("EPPM publishes no service that changes timesheet delegates, so SAM would write the database directly. Confirm the company agreed to direct EPPM database writes first. Nothing was written.".into());
    }
    match plan.changes.iter().find(|change| change.table != "TSDELEGATE") {
        Some(change) => Err(format!("{} is not the delegate table. Nothing was written.", change.table)),
        None => Ok(()),
    }
}

pub fn delegate_preview(provider: &dyn Provider, plan: &compat_write::Plan, agreement: DirectWrites) -> Result<Evaluation, String> {
    only_delegates(plan, agreement)?;
    let writer = provider.writer().ok_or("Writing to this kind of database is not built yet")?;
    compat_write::preview(writer, plan, &EppmDirectAuthority)
}

pub fn delegate_commit(provider: &dyn Provider, plan: &compat_write::Plan, reviewed_sha256: &str, agreement: DirectWrites) -> Result<Evaluation, String> {
    only_delegates(plan, agreement)?;
    let writer = provider.writer().ok_or("Writing to this kind of database is not built yet")?;
    compat_write::commit(writer, plan, &EppmDirectAuthority, reviewed_sha256)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(status: &str) -> ObjectRow {
        [
            ("TimesheetPeriodObjectId", Some("3")),
            ("ResourceObjectId", Some("8")),
            ("Status", Some(status)),
            ("LastUpdateDate", Some("2026-11-03T09:00:00")),
            ("Notes", None),
        ]
.into_iter()
.map(|(k, v)| (k.to_owned(), v.map(str::to_owned)))
.collect()
    }

    #[test]
    fn timesheet_decisions_send_only_the_reviewed_status_or_note() {
        let plan = timesheet_plan(&sheet("Submitted"), &TimesheetDecision::Approve { to: "Approved".into() }).unwrap();
        let change = &plan.changes[0];
        assert_eq!(change.key.len(), 2);
        assert_eq!(change.values["Status"].as_deref(), Some("Approved"));
        assert!(change.base.as_ref().unwrap().contains_key("LastUpdateDate"));
        assert!(timesheet_plan(&sheet("Approved"), &TimesheetDecision::Reject).is_err());
        assert!(timesheet_plan(&sheet("Submitted"), &TimesheetDecision::Approve { to: "Active".into() }).is_err());
        let note = timesheet_plan(&sheet("Approved"), &TimesheetDecision::AddNote { text: "Checked".into() }).unwrap();
        assert_eq!(note.changes[0].values["Notes"].as_deref(), Some("Checked"));
        assert!(TIMESHEET_STATUSES.iter().all(|status| !status.is_empty()));
    }

    #[test]
    fn delegates_are_assigned_inactive_and_changed_by_row() {
        let plan = delegate_plan("mgr", "2026-11-21 12:00:00", &[DelegateChange::Assign { approver: 5, delegate: 6, project: Some(9) }]).unwrap();
        assert_eq!(plan.changes[0].values["active_flag"].as_deref(), Some("N"));
        assert!(delegate_plan("mgr", "2026-11-21 12:00:00", &[DelegateChange::Assign { approver: 5, delegate: 5, project: None }]).is_err());
        let row: Row = [("ts_delegate_id".to_owned(), Some("11".to_owned())), ("active_flag".to_owned(), Some("N".to_owned()))].into();
        let activate = delegate_plan("mgr", "2026-11-21 12:00:00", &[DelegateChange::Activate { row }]).unwrap();
        assert_eq!(activate.changes[0].values["active_flag"].as_deref(), Some("Y"));
        assert!(only_delegates(&activate, DirectWrites::NotAgreed).is_err());
    }
}
