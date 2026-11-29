//! DD-08: values of the EPPM web and Team Member fields (catalogue `dd08.*`), projected from the
//! EPPM database through the P1 reader, for three scopes: one timesheet period, one project
//! (status updates, documents and reviews, workflows, website settings) and one user (login,
//! privileges, dashboards).
//!
//! Every binding below is SAM's reading of the PMDB schema and is unverified until an EPPM 25.12
//! capture. A field with no identified column is listed as
//! pending with the reason, never filled in. The Unifier authentication code is never read.
//! Opaque payloads (timesheet notes) are returned exactly as stored (hex for binary columns).

use crate::baseline_fields::{Subject, field_by_id};
use crate::compat_database::Provider;
use sam_storage::eppm_pmdb::{self, Reader};
use sam_storage::compat_write::Row;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "scope")]
pub enum Scope {
    /// Every timesheet of one timesheet period (TSDATES.ts_id).
    Timesheets { period: i64 },
    Project { project: i64 },
    User { name: String },
}

#[derive(Debug, Serialize)]
pub struct WebRow {
    pub subject: Subject,
    /// The record's key, such as `ts_id=3 rsrc_id=8`.
    pub key: String,
    pub values: BTreeMap<&'static str, Option<String>>,
}

#[derive(Debug, Serialize)]
pub struct WebFields {
    pub rows: Vec<WebRow>,
    /// Fields of the scope's subjects with no identified source, and why.
    pub pending: BTreeMap<&'static str, &'static str>,
}

/// Fields without an identified PMDB source.
pub const PENDING: &[(&str, &str)] = &[
    ("dd08.access_level", "document access level has no identified PMDB column"),
    ("dd08.access_time", "document access time is kept by the EPPM web tier, not an identified column"),
    ("dd08.action_name", "Exchange Data menu actions are EPPM web configuration"),
    ("dd08.workflow_approvers", "workflow task approval state has no identified column"),
    ("dd08.unifier_authentication_code", "a credential: SAM never reads it"),
    ("dd08.available_template", "report templates are BI Publisher configuration"),
    ("dd08.default_template", "report templates are BI Publisher configuration"),
    ("dd08.unifier_data_mapping", "Unifier mapping documents are EPPM web configuration"),
    ("dd08.unifier_url", "Unifier integration settings are EPPM web configuration"),
    ("dd08.workflow_due_date", "workflow task due dates have no identified column"),
    ("dd08.workflow_category", "the workflow template link has no identified column"),
    ("dd08.project_template_id", "the project template flag has no identified column"),
    ("dd08.expense_document_number", "PROJCOST.po_number is the candidate column; unconfirmed"),
];

fn key<const N: usize>(pairs: [(&str, &str); N]) -> Row {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), Some(v.to_owned()))).collect()
}

fn value(row: &Row, column: &str) -> Option<String> {
    row.get(column).cloned().flatten()
}

fn active(rows: Vec<Row>) -> Vec<Row> {
    rows.into_iter().filter(|row| row.get("delete_date").cloned().flatten().is_none_or(|date| date.is_empty())).collect()
}

fn hours(row: &Row, columns: &[&str]) -> f64 {
    columns.iter().filter_map(|column| value(row, column)?.parse::<f64>().ok()).sum()
}

fn format_hours(total: f64) -> String {
    let rounded = (total * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 { format!("{rounded:.0}") } else { rounded.to_string() }
}

struct Names<'r, 'a> {
    reader: &'r mut Reader<'a>,
    cache: BTreeMap<String, Option<String>>,
}

impl Names<'_, '_> {
    fn user(&mut self, user_id: Option<String>) -> Result<Option<String>, String> {
        let Some(id) = user_id else { return Ok(None) };
        if let Some(name) = self.cache.get(&id) {
            return Ok(name.clone());
        }
        let name = self.reader.rows("USERS", &key([("user_id", id.as_str())]))?.first().and_then(|row| value(row, "user_name"));
        self.cache.insert(id, name.clone());
        Ok(name)
    }
}

fn row(subject: Subject, key: String, pairs: Vec<(&'static str, Option<String>)>) -> WebRow {
    WebRow { subject, key, values: pairs.into_iter().collect() }
}

/// The DD-08 values of one scope, read in one rolled-back transaction.
pub fn read(provider: &dyn Provider, scope: &Scope) -> Result<WebFields, String> {
    let writer = provider.writer().ok_or("This kind of database has no transaction reader yet")?;
    let rows = eppm_pmdb::read(writer, |reader| match scope {
        Scope::Timesheets { period } => timesheets(reader, *period),
        Scope::Project { project } => project_rows(reader, *project),
        Scope::User { name } => user_rows(reader, name),
    })?;
    let subjects: BTreeSet<String> = rows.iter().map(|row| format!("{:?}", row.subject)).collect();
    let pending = PENDING
.iter()
.filter(|(id, _)| field_by_id(id).is_some_and(|field| field.subjects.iter().any(|subject| subjects.contains(&format!("{subject:?}")))))
.copied()
.collect();
    Ok(WebFields { rows, pending })
}

fn timesheets(reader: &mut Reader<'_>, period: i64) -> Result<Vec<WebRow>, String> {
    let period = period.to_string();
    let sheets = active(reader.rows("TIMESHT", &key([("ts_id", period.as_str())]))?);
    let mut out = Vec::new();
    let mut names = Names { reader, cache: BTreeMap::new() };
    for sheet in sheets {
        let resource = value(&sheet, "rsrc_id").unwrap_or_default();
        let by_sheet = key([("ts_id", period.as_str()), ("rsrc_id", resource.as_str())]);
        let resource_row = active(names.reader.rows("RSRC", &key([("rsrc_id", resource.as_str())]))?).into_iter().next();
        let manager_id = resource_row.as_ref().and_then(|row| value(row, "ts_approve_user_id"));
        let manager = names.user(manager_id.clone())?;
        let login = names.user(resource_row.as_ref().and_then(|row| value(row, "user_id")))?;
        let hours_rows = active(names.reader.rows("RSRCHOUR", &by_sheet)?);
        let total: f64 = hours_rows.iter().map(|row| hours(row, &["hr_cnt", "ot_hr_cnt"])).sum();
        let mut audits = names.reader.rows("TSAUDIT", &by_sheet)?;
        audits.sort_by_key(|audit| value(audit, "audit_date").unwrap_or_default());
        let last = audits.last();
        let delegate = match &manager_id {
            Some(manager) => {
                let delegates = active(names.reader.rows("TSDELEGATE", &key([("user_id", manager.as_str())]))?);
                let active_delegate = delegates.iter().find(|row| value(row, "active_flag").as_deref() == Some("Y")).and_then(|row| value(row, "ts_delegate_user_id"));
                names.user(active_delegate)?
            }
            None => None,
        };
        out.push(row(
            Subject::Timesheet,
            format!("ts_id={period} rsrc_id={resource}"),
            vec![
                ("dd08.timesheet_submitted_date", value(&sheet, "last_recv_date")),
                ("dd08.timesheet_reviewed_date", value(&sheet, "status_date")),
                ("dd08.timesheet_last_reviewer", last.and_then(|audit| value(audit, "user_name"))),
                ("dd08.timesheet_approval_manager", manager),
                ("dd08.timesheet_notes_history", value(&sheet, "ts_notes")),
                ("dd08.timesheet_total_hours", Some(format_hours(total))),
                ("dd08.timesheet_user_login", login),
                ("dd08.timesheet_delegate", delegate),
            ],
));
        let mut by_assignment: BTreeMap<String, f64> = BTreeMap::new();
        for hours_row in &hours_rows {
            let assignment = value(hours_row, "taskrsrc_id").unwrap_or_else(|| "overhead".into());
            *by_assignment.entry(assignment).or_insert(0.0) += hours(hours_row, &["hr_cnt", "ot_hr_cnt"]);
        }
        for (assignment, total) in by_assignment {
            out.push(row(
                Subject::Assignment,
                format!("ts_id={period} rsrc_id={resource} taskrsrc_id={assignment}"),
                vec![("dd08.timesheet_activity_total_hours", Some(format_hours(total)))],
));
        }
    }
    Ok(out)
}

fn project_rows(reader: &mut Reader<'_>, project: i64) -> Result<Vec<WebRow>, String> {
    let project = project.to_string();
    let by_project = key([("proj_id", project.as_str())]);
    let mut out = Vec::new();
    if let Some(row_found) = active(reader.rows("PROJECT", &by_project)?).into_iter().next() {
        out.push(row(
            Subject::Project,
            format!("proj_id={project}"),
            vec![("dd08.project_website_url", value(&row_found, "proj_url")), ("dd08.website_root_directory", value(&row_found, "web_local_root_path"))],
));
    }
    // Team Member status updates.
    let updates = active(reader.rows("CHGTASK", &by_project)?);
    let mut names = Names { reader, cache: BTreeMap::new() };
    for update in updates {
        let transaction = value(&update, "transaction_id").unwrap_or_default();
        let task = value(&update, "task_id").unwrap_or_default();
        let head = names.reader.rows("CHGHEAD", &key([("transaction_id", transaction.as_str())]))?.into_iter().next();
        let activity = names.reader.rows("TASK", &key([("task_id", task.as_str())]))?.into_iter().next();
        out.push(row(
            Subject::Activity,
            format!("transaction_id={transaction} task_id={task}"),
            vec![
                ("dd08.status_update_approval_date", value(&update, "approval_date")),
                ("dd08.status_update_approved_by", value(&update, "approval_user_name")),
                ("dd08.status_update_submitted_by", head.as_ref().and_then(|row| value(row, "request_user_name"))),
                ("dd08.status_update_submitted_date", head.as_ref().and_then(|row| value(row, "transaction_date"))),
                ("dd08.review_finish_date", activity.as_ref().and_then(|row| value(row, "review_end_date"))),
            ],
));
    }
    // Documents and their reviews.
    for document in active(names.reader.rows("DOCUMENT", &by_project)?) {
        let doc = value(&document, "doc_id").unwrap_or_default();
        let reviews = active(names.reader.rows("DOCREVIEW", &key([("doc_id", doc.as_str())]))?);
        let mut reviewers = Vec::new();
        for review in &reviews {
            let id = value(review, "doc_review_id").unwrap_or_default();
            let tasks = active(names.reader.rows("DOCREVIEWTASK", &key([("doc_review_id", id.as_str())]))?);
            let mut pending = Vec::new();
            for task in &tasks {
                let name = names.user(value(task, "user_id"))?.unwrap_or_default();
                if value(task, "review_date").is_none() {
                    pending.push(name.clone());
                }
                reviewers.push(name);
            }
            out.push(row(
                Subject::DocumentReview,
                format!("doc_review_id={id}"),
                vec![("dd08.document_review_due_date", value(review, "due_date")), ("dd08.pending_reviewers", Some(pending.join("\n")))],
));
        }
        reviewers.sort();
        reviewers.dedup();
        out.push(row(
            Subject::Document,
            format!("doc_id={doc}"),
            vec![
                ("dd08.document_review_status", reviews.last().and_then(|review| value(review, "status"))),
                ("dd08.document_reviewers", Some(reviewers.join("\n"))),
            ],
));
    }
    // Workflows and their reviewers.
    for workflow in active(names.reader.rows("WORKFLOW", &by_project)?) {
        let id = value(&workflow, "work_flow_id").unwrap_or_default();
        let mut reviewers = Vec::new();
        for member in active(names.reader.rows("WKFLUSER", &key([("work_flow_id", id.as_str())]))?) {
            reviewers.push(names.user(value(&member, "user_id"))?.unwrap_or_default());
        }
        out.push(row(Subject::WorkflowTask, format!("work_flow_id={id}"), vec![("dd08.workflow_reviewers", Some(reviewers.join("\n")))]));
    }
    Ok(out)
}

fn user_rows(reader: &mut Reader<'_>, name: &str) -> Result<Vec<WebRow>, String> {
    let users = active(reader.rows("USERS", &key([("user_name", name)]))?);
    let [user] = users.as_slice() else { return Err(format!("{name} is not exactly one EPPM user")) };
    let user_id = value(user, "user_id").unwrap_or_default();
    let privileges: Vec<String> = match value(user, "prof_id") {
        Some(profile) => {
            let mut granted: Vec<String> = reader
.rows("PROFPRIV", &key([("prof_id", profile.as_str())]))?
.iter()
.filter(|row| value(row, "allow_flag").as_deref() == Some("Y"))
.filter_map(|row| value(row, "priv_num"))
.map(|number| format!("privilege {number}"))
.collect();
            granted.sort();
            granted
        }
        None => Vec::new(),
    };
    let mut out = vec![row(
        Subject::User,
        format!("user_id={user_id}"),
        vec![("dd08.login_name", value(user, "user_name")), ("dd08.assigned_privileges", Some(privileges.join("\n")))],
)];
    for dashboard in active(reader.rows("DASHBOARD", &key([("user_id", user_id.as_str())]))?) {
        out.push(row(
            Subject::Dashboard,
            format!("dashboard_id={}", value(&dashboard, "dashboard_id").unwrap_or_default()),
            vec![("dd08.dashboard_title", value(&dashboard, "dashboard_name")), ("dd08.dashboard_created_by", value(&dashboard, "create_user"))],
));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline_fields::FIELDS;

    #[test]
    fn every_dd08_field_is_projected_or_pending_and_never_both() {
        let projected: BTreeSet<&str> = [
            "dd08.timesheet_submitted_date",
            "dd08.timesheet_reviewed_date",
            "dd08.timesheet_last_reviewer",
            "dd08.timesheet_approval_manager",
            "dd08.timesheet_notes_history",
            "dd08.timesheet_total_hours",
            "dd08.timesheet_user_login",
            "dd08.timesheet_delegate",
            "dd08.timesheet_activity_total_hours",
            "dd08.project_website_url",
            "dd08.website_root_directory",
            "dd08.status_update_approval_date",
            "dd08.status_update_approved_by",
            "dd08.status_update_submitted_by",
            "dd08.status_update_submitted_date",
            "dd08.review_finish_date",
            "dd08.document_review_due_date",
            "dd08.pending_reviewers",
            "dd08.document_review_status",
            "dd08.document_reviewers",
            "dd08.workflow_reviewers",
            "dd08.login_name",
            "dd08.assigned_privileges",
            "dd08.dashboard_title",
            "dd08.dashboard_created_by",
        ]
.into();
        let pending: BTreeSet<&str> = PENDING.iter().map(|(id, _)| *id).collect();
        assert!(projected.is_disjoint(&pending));
        let catalogue: BTreeSet<&str> = FIELDS.iter().map(|field| field.id).filter(|id| id.starts_with("dd08.")).collect();
        assert_eq!(catalogue.len(), 38);
        assert_eq!(projected.union(&pending).copied().collect::<BTreeSet<_>>(), catalogue);
    }

    #[test]
    fn hours_are_summed_and_shown_without_float_noise() {
        let row: Row = [("hr_cnt".to_owned(), Some("7.1".to_owned())), ("ot_hr_cnt".to_owned(), Some("0.2".to_owned()))].into();
        assert_eq!(format_hours(hours(&row, &["hr_cnt", "ot_hr_cnt"])), "7.3");
        assert_eq!(format_hours(8.0), "8");
    }
}
