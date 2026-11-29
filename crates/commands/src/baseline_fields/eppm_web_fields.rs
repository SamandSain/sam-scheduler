//! DD-08 EPPM web and Team Member fields: the 38 EPPM 22 data dictionary entries
//! for timesheet approval, Team Member status updates, dashboards, documents and reviews,
//! workflows, users and Unifier integration, registered in the shared catalogue with stable IDs.
//! All are read only: their source records change only through the reviewed EPPM routes (D7
//! views, P4/UI-08 status review, N3 timesheet approval). Values come from the EPPM adapters
//! (`crate::eppm::web_fields`), never from a SAM project. Every description is unverified until
//! an EPPM capture.

use super::catalog::{Selection, field};
use super::{Field, Metric::*, Rule::Current as now, Subject::*, Unit};

pub(super) const DD08_FIELDS: [Field; 38] = [
    field!("dd08.access_level", "Access Level", &[Document], Text, Current, now(DocumentAccessLevel), unverified_description),
    field!("dd08.access_time", "Access Time", &[Document], DateTime, Current, now(DocumentAccessTime), unverified_description),
    field!("dd08.action_name", "Action Name field", &[Exchange], Text, Current, now(ExchangeActionName), unverified_description),
    field!("dd08.status_update_approval_date", "Approval Date (Team Member Status Updates)", &[Activity], DateTime, Current, now(StatusUpdateApprovalDate), unverified_description),
    field!("dd08.status_update_approved_by", "Approved By (Team Member Status Updates)", &[Activity], Text, Current, now(StatusUpdateApprovedBy), unverified_description),
    field!("dd08.workflow_approvers", "Approvers", &[WorkflowTask], TextList, Current, now(WorkflowApprovers), unverified_description),
    field!("dd08.assigned_privileges", "Assigned Privileges", &[User], TextList, Current, now(AssignedPrivileges), unverified_description),
    field!("dd08.unifier_authentication_code", "Authentication Code", &[IntegrationSettings], Text, Current, now(UnifierAuthenticationCode), unverified_description),
    field!("dd08.available_template", "Available Template", &[ReportDefinition], TextList, Current, now(ReportAvailableTemplate), unverified_description),
    field!("dd08.workflow_category", "Category or Process (Workflows)", &[Workflow], Text, Current, now(WorkflowCategory), unverified_description),
    field!("dd08.dashboard_created_by", "Created By (Dashboards)", &[Dashboard], Text, Current, now(DashboardCreatedBy), unverified_description),
    field!("dd08.dashboard_title", "Dashboard Title", &[Dashboard], Text, Current, now(DashboardTitle), unverified_description),
    field!("dd08.unifier_data_mapping", "Data Mapping field (Unifier)", &[IntegrationSettings], Text, Current, now(UnifierDataMapping), unverified_description),
    field!("dd08.default_template", "Default Template", &[ReportDefinition], Text, Current, now(ReportDefaultTemplate), unverified_description),
    field!("dd08.timesheet_delegate", "Delegate", &[Timesheet], Text, Current, now(TimesheetDelegateLogin), unverified_description),
    field!("dd08.expense_document_number", "Document Number", &[Expense], Text, Current, now(ExpenseDocumentNumber), unverified_description),
    field!("dd08.document_review_due_date", "Due Date (Document Review)", &[DocumentReview], DateTime, Current, now(DocumentReviewDueDate), unverified_description),
    field!("dd08.workflow_due_date", "Due Date (Workflows)", &[WorkflowTask], DateTime, Current, now(WorkflowDueDate), unverified_description),
    field!("dd08.timesheet_last_reviewer", "Last Reviewer", &[Timesheet], Text, Current, now(TimesheetLastReviewer), unverified_description),
    field!("dd08.login_name", "Login Name", &[User], Text, Current, now(LoginName), unverified_description),
    field!("dd08.pending_reviewers", "Pending Reviewers", &[DocumentReview], TextList, Current, now(PendingReviewers), unverified_description),
    field!("dd08.unifier_url", "The Unifier URL", &[IntegrationSettings], Text, Current, now(UnifierUrl), unverified_description),
    field!("dd08.project_template_id", "Project Template ID", &[Project], Text, Current, now(ProjectTemplateId), unverified_description),
    field!("dd08.project_website_url", "Project Website URL", &[Project], Text, Current, now(ProjectWebsiteUrl), unverified_description),
    field!("dd08.review_finish_date", "Review Finish Date", &[Activity], DateTime, Current, now(ReviewFinishDate), unverified_description),
    field!("dd08.document_review_status", "Review Status", &[Document], Text, Current, now(DocumentReviewStatus), unverified_description),
    field!("dd08.timesheet_reviewed_date", "Reviewed Date", &[Timesheet], DateTime, Current, now(TimesheetReviewedDate), unverified_description),
    field!("dd08.document_reviewers", "Reviewers (Documents)", &[Document], TextList, Current, now(DocumentReviewers), unverified_description),
    field!("dd08.workflow_reviewers", "Reviewers (Workflows)", &[WorkflowTask], TextList, Current, now(WorkflowReviewers), unverified_description),
    field!("dd08.status_update_submitted_by", "Submitted By (Team Member Status Updates)", &[Activity], Text, Current, now(StatusUpdateSubmittedBy), unverified_description),
    field!("dd08.status_update_submitted_date", "Submitted Date (Team Member Status Updates)", &[Activity], DateTime, Current, now(StatusUpdateSubmittedDate), unverified_description),
    field!("dd08.timesheet_submitted_date", "Submitted Date (Timesheet Approval)", &[Timesheet], DateTime, Current, now(TimesheetSubmittedDate), unverified_description),
    field!("dd08.timesheet_approval_manager", "Timesheet Approval Manager", &[Resource, Timesheet], Text, Current, now(TimesheetApprovalManager), unverified_description),
    field!("dd08.timesheet_notes_history", "Timesheet Notes History", &[Timesheet], Text, Current, now(TimesheetNotesHistory), unverified_description),
    field!("dd08.timesheet_total_hours", "Total Hours (Timesheet Approval)", &[Timesheet], Hours, Current, now(TimesheetTotalHours), unverified_description),
    field!("dd08.timesheet_activity_total_hours", "Total Hours field (Timesheet Approval)", &[Timesheet, Assignment], Hours, Current, now(TimesheetActivityTotalHours), unverified_description),
    field!("dd08.timesheet_user_login", "User Login", &[Timesheet], Text, Current, now(TimesheetUserLogin), unverified_description),
    field!("dd08.website_root_directory", "Website Root Directory", &[Project], Text, Current, now(WebsiteRootDirectory), unverified_description),
];
