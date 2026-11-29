//! DD-12 report service detail fields.

use super::catalog::{Selection, field};
use super::{Field, Metric::*, Rule::Current as now, Subject::*, Unit};

pub(super) const DD12_FIELDS: [Field; 22] = [
    field!(
        "dd12.document_author",
        "Author",
        &[Document],
        Text,
        Current,
        now(DocumentAuthor),
        unverified_description
),
    field!(
        "dd12.available_to",
        "Available To",
        &[View, Dashboard],
        Text,
        Current,
        now(AvailableTo),
        unverified_description
),
    field!(
        "dd12.bar_type",
        "Bar Type",
        &[GanttBar],
        Text,
        Current,
        now(BarType),
        vendor_formula
),
    field!(
        "dd12.claimed_by",
        "Claimed By",
        &[WorkflowTask],
        Text,
        Current,
        now(ClaimedBy),
        unverified_description
),
    field!(
        "dd12.delivery_type",
        "Delivery Type",
        &[ReportSchedule],
        Text,
        Current,
        now(DeliveryType),
        unverified_description
),
    field!(
        "dd12.detail_initiator",
        "Initiator",
        &[Workflow, DocumentReview, ServiceRun],
        Text,
        Current,
        now(DetailInitiator),
        unverified_description
),
    field!(
        "dd12.integrated_project",
        "Integrated Project",
        &[Project],
        Text,
        Current,
        now(IntegratedProject),
        unverified_description
),
    field!(
        "dd12.last_published_on",
        "Last Published On",
        &[Project],
        DateTime,
        Current,
        now(LastPublishedOn),
        unverified_description
),
    field!(
        "dd12.last_run",
        "Last Run",
        &[ServiceDefinition],
        DateTime,
        Current,
        now(LastRun),
        unverified_description
),
    field!(
        "dd12.pending_tasks",
        "Pending Tasks",
        &[Workflow],
        Count,
        Current,
        now(PendingTasks),
        unverified_description
),
    field!(
        "dd12.private_location",
        "Private Location",
        &[Document],
        Text,
        Current,
        now(PrivateLocation),
        unverified_description
),
    field!(
        "dd12.publication_priority",
        "Publication Priority",
        &[Project],
        Count,
        Current,
        now(PublicationPriority),
        unverified_description
),
    field!(
        "dd12.document_reference_number",
        "Reference Number",
        &[Document],
        Text,
        Current,
        now(DocumentReferenceNumber),
        unverified_description
),
    field!(
        "dd12.report_location",
        "Report Location",
        &[ReportDefinition],
        Text,
        Current,
        now(ReportLocation),
        unverified_description
),
    field!(
        "dd12.report_recipients",
        "Report Recipients",
        &[ReportSchedule],
        TextList,
        Current,
        now(ReportRecipients),
        unverified_description
),
    field!(
        "dd12.schedule_sheet",
        "Schedule Sheet field",
        &[IntegrationSettings],
        Text,
        Current,
        now(ScheduleSheet),
        unverified_description
),
    field!(
        "dd12.select_column",
        "Select Column field",
        &[DataUsageItem],
        Boolean,
        Current,
        now(SelectColumn),
        unverified_description
),
    field!(
        "dd12.service_type",
        "Service",
        &[ServiceDefinition],
        Text,
        Current,
        now(ServiceType),
        unverified_description
),
    field!(
        "dd12.threshold_severity",
        "Severity",
        &[RiskThreshold],
        Text,
        Current,
        now(ThresholdSeverity),
        unverified_description
),
    field!(
        "dd12.workflow_stage",
        "Stage",
        &[Workflow],
        Text,
        Current,
        now(WorkflowStage),
        unverified_description
),
    field!(
        "dd12.exchange_submitted",
        "Submitted (Import/Export)",
        &[Exchange],
        DateTime,
        Current,
        now(ExchangeSubmitted),
        unverified_description
),
    field!(
        "dd12.service_submitted",
        "Submitted (Services)",
        &[ServiceRun],
        DateTime,
        Current,
        now(ServiceSubmitted),
        unverified_description
),
];

use super::{Cell, Row, Values, row};
use sam_domain::{
    activity_details::Record,
    baselines::BaselineSlot,
    layouts::{BarKind, GanttSettings},
};

pub(super) fn add_bar_rows(rows: &mut Vec<Row>, gantt: &GanttSettings, slot: BaselineSlot) {
    for kind in BarKind::ALL {
        if gantt.resolved(kind).show {
            let mut values = Values::default();
            values.put(BarType, Some(Cell::Text(kind.label().into())));
            let mut row = row(GanttBar, kind.label(), None, None, Some(values));
            row.resolve_fields(slot, None, false);
            rows.push(row);
        }
    }
}

pub(super) fn add_document_rows(rows: &mut Vec<Row>, details: &[Record], slot: BaselineSlot) {
    for record in details {
        if let Record::Document {
            id,
            author,
            reference_number,
..
        } = record
        {
            let mut values = Values::default();
            values.put(DocumentAuthor, author.clone().map(Cell::Text));
            values.put(
                DocumentReferenceNumber,
                reference_number.clone().map(Cell::Text),
);
            let mut row = row(Document, id, None, None, Some(values));
            row.resolve_fields(slot, None, false);
            rows.push(row);
        }
    }
}

/// The server calls this after authorizing an administrator on the service definitions route.
pub fn service_definition_row(id: &str, kind: &str, last_run: Option<&str>) -> Row {
    let mut values = Values::default();
    values.put(ServiceType, Some(Cell::Text(kind.into())));
    values.put(LastRun, last_run.map(|stamp| Cell::DateTime(stamp.into())));
    let mut row = row(ServiceDefinition, id, None, None, Some(values));
    row.resolve_fields(BaselineSlot::Project, None, false);
    row
}

/// Run timestamps and the admitted actor come from the job log, including failed or queued runs.
pub fn service_run_row(id: &str, submitted: &str, initiator: Option<&str>) -> Row {
    let mut values = Values::default();
    values.put(ServiceSubmitted, Some(Cell::DateTime(submitted.into())));
    values.put(
        DetailInitiator,
        initiator.map(|actor| Cell::Text(actor.into())),
);
    let mut row = row(ServiceRun, id, None, None, Some(values));
    row.resolve_fields(BaselineSlot::Project, None, false);
    row
}

/// Only layouts already admitted by the shared-layouts list may reach this projection.
pub fn shared_view_row(record: &crate::shared_layouts::Record) -> Row {
    use crate::shared_layouts::Scope;
    let (prefix, audience) = match record.scope {
        Scope::User => ("user", "User"),
        Scope::Project => ("project", "Project members"),
    };
    let mut values = Values::default();
    values.put(AvailableTo, Some(Cell::Text(audience.into())));
    let id = format!("{prefix}/{}", record.name);
    let mut row = row(View, &id, None, None, Some(values));
    row.resolve_fields(BaselineSlot::Project, None, false);
    row
}
