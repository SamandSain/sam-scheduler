//! (125 services, 777 endpoints; `rest-endpoints-26.tsv` holds the service, method and path).
//!
//! Each endpoint is classified (read, create, update, delete, field list, field length,
//! session, action), marked durable when it can change server state, grouped into a SAM
//! workflow family and given SAM's support state. Every endpoint carries the release gate:
//! the catalogue is release 26, and availability on 25.12 or the company's release is
//! `eppm.rest`). A durable endpoint is only ever called through the reviewed Preview → Commit
//! route (`super::review`).

use super::contract::Method;
use serde::Serialize;
use std::collections::BTreeMap;

const SOURCE: &str = include_str!("rest-endpoints-26.tsv");
pub const CATALOGUE_RELEASE: &str = "26";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Read,
    Create,
    Update,
    Delete,
    Fields,
    FieldLength,
    Session,
    /// A named operation, such as `/job/schedule` or `/project/copyProject`.
    Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Session,
    ProjectStructure,
    Activities,
    ResourcesAndAssignments,
    Calendars,
    CodesAndUserFields,
    Security,
    Jobs,
    Financial,
    ImportExport,
    Timesheets,
    RisksAndIssues,
    WebAndDocuments,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// Read and written through SAM's reviewed route and object mapping.
    Mapped,
    /// Read by SAM; changes stay with EPPM.
    ReadOnly,
    /// Listed and classified; no SAM workflow uses it yet.
    Catalogued,
}

#[derive(Clone, Debug, Serialize)]
pub struct Endpoint {
    pub service: &'static str,
    pub method: Method,
    pub path: &'static str,
    pub class: Class,
    pub durable: bool,
    pub family: Family,
    pub support: Support,
    /// Always "release 26 catalogue; 25.12 and company release unverified" until reconciled.
    pub gate: &'static str,
}

const GATE: &str = "release 26 catalogue; availability on 25.12 and the company's release unverified";

/// Services SAM reads and writes through the object mapping (`super::objects`) or the job route.
const MAPPED: &[&str] = &["Project", "WBS", "Activity", "Relationship", "Resource", "ResourceAssignment", "Calendar", "Timesheet", "Job", "Login", "Logout"];
const READ_ONLY: &[&str] = &["EPS", "TimesheetPeriod", "TimesheetDelegate", "TimesheetAudit", "ResourceHour", "User", "UserOBS", "OBS", "JobService"];

fn family(service: &str) -> Family {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| service.starts_with(prefix));
    match service {
        "Login" | "Logout" => Family::Session,
        "Job" | "JobService" | "GlobalReplace" | "SyncService" => Family::Jobs,
        "Import" | "Export" | "ImportOptionsTemplate" | "MSPTemplate" => Family::ImportExport,
        "Calendar" | "Shift" => Family::Calendars,
        "Relationship" | "LeanTask" => Family::Activities,
        "GlobalPreferences" | "ScheduleOptions" | "ScheduleCheckOption" | "UpdateBaselineOption" | "UnitOfMeasure" | "UserFieldTitle"
        | "Location" | "Currency" | "BaselineType" | "ThresholdParameter" => Family::Settings,
        "User" | "UserOBS" | "UserLicense" | "GlobalProfile" | "ProjectProfile" | "OBS" | "ResourceAccess" => Family::Security,
        "OverheadCode" | "ResourceHour" => Family::Timesheets,
        "IssueHistory" | "ProjectIssue" | "ProjectThreshold" => Family::RisksAndIssues,
        "Document" | "DocumentCategory" | "DocumentStatusCode" | "ProjectDocument" | "NotebookTopic" | "ActivityComment" | "UserInterfaceView"
        | "WbsReviewers" | "ProjectDeployment" | "ActivityNote" | "ProjectNote" | "EPSNote" => Family::WebAndDocuments,
        _ if starts(&["Timesheet"]) => Family::Timesheets,
        _ if starts(&["Risk", "ActivityRisk"]) => Family::RisksAndIssues,
        _ if starts(&["ActivityCode", "ProjectCode", "ResourceCode", "RoleCode", "ResourceAssignmentCode", "UDF", "WBSCategory", "ProjectResourceCategory"]) => {
            Family::CodesAndUserFields
        }
        _ if starts(&["Resource", "Role", "ProjectResource"]) => Family::ResourcesAndAssignments,
        _ if starts(&["CostAccount", "CBS", "Funding", "FinancialPeriod", "ExpenseCategory", "ActivityExpense", "EPSBudget", "EPSFunding", "EPSSpending", "ProjectBudget", "ProjectFunding", "ProjectSpending", "ActivityPeriodActual"]) => {
            Family::Financial
        }
        _ if starts(&["Activity"]) => Family::Activities,
        _ => Family::ProjectStructure,
    }
}

fn read_like(action: &str) -> bool {
    ["read", "get", "load", "view", "download", "is"].iter().any(|prefix| action.starts_with(prefix))
}

fn classify(method: Method, path: &str) -> (Class, bool) {
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let action = segments.get(1).copied().unwrap_or_default();
    match (method, segments.len()) {
        (Method::Post, 1) if matches!(segments[0], "login" | "logout") => (Class::Session, false),
        (Method::Get, 1) => (Class::Read, false),
        (Method::Post, 1) => (Class::Create, true),
        (Method::Put, 1) => (Class::Update, true),
        (Method::Delete, 1) => (Class::Delete, true),
        (Method::Get, _) if action == "fields" => (Class::Fields, false),
        (Method::Get, _) if action == "getFieldLength" => (Class::FieldLength, false),
        (Method::Get, _) => (Class::Read, false),
        (_, _) => (Class::Action, !read_like(action)),
    }
}

/// The whole matrix, in catalogue order (service, method, path).
pub fn matrix() -> Vec<Endpoint> {
    SOURCE
.lines()
.filter(|line| !line.starts_with('#') && !line.trim().is_empty())
.filter_map(|line| {
            let mut columns = line.split('\t');
            let service = columns.next()?;
            let method = Method::parse(columns.next()?)?;
            let path = columns.next()?;
            let (class, durable) = classify(method, path);
            let support = if MAPPED.contains(&service) {
                Support::Mapped
            } else if READ_ONLY.contains(&service) {
                Support::ReadOnly
            } else {
                Support::Catalogued
            };
            Some(Endpoint { service, method, path, class, durable, family: family(service), support, gate: GATE })
        })
.collect()
}

/// The base path of one service's objects (`/activity` for Activity), from its Read endpoint.
pub fn object_path(service: &str) -> Option<&'static str> {
    SOURCE.lines().filter(|line| !line.starts_with('#')).find_map(|line| {
        let mut columns = line.split('\t');
        let (name, method, path) = (columns.next()?, columns.next()?, columns.next()?);
        (name.eq_ignore_ascii_case(service) && method == "GET" && path.matches('/').count() == 1).then_some(path)
    })
}

/// The endpoint for a named action of a service, such as ("Job", "schedule").
pub fn action_path(service: &str, action: &str) -> Option<&'static str> {
    SOURCE.lines().filter(|line| !line.starts_with('#')).find_map(|line| {
        let mut columns = line.split('\t');
        let (name, _, path) = (columns.next()?, columns.next()?, columns.next()?);
        let last = path.rsplit('/').next()?;
        (name.eq_ignore_ascii_case(service) && path.matches('/').count() == 2 && last.eq_ignore_ascii_case(action)).then_some(path)
    })
}

#[derive(Debug, Serialize)]
pub struct Summary {
    pub catalogue_release: &'static str,
    pub services: usize,
    pub endpoints: usize,
    pub durable: usize,
    pub by_class: BTreeMap<String, usize>,
    pub by_family: BTreeMap<String, usize>,
    pub by_support: BTreeMap<String, usize>,
    pub gate: &'static str,
}

pub fn summary() -> Summary {
    let endpoints = matrix();
    let mut by_class = BTreeMap::new();
    let mut by_family = BTreeMap::new();
    let mut by_support = BTreeMap::new();
    for endpoint in &endpoints {
        *by_class.entry(name(&endpoint.class)).or_insert(0) += 1;
        *by_family.entry(name(&endpoint.family)).or_insert(0) += 1;
        *by_support.entry(name(&endpoint.support)).or_insert(0) += 1;
    }
    let mut services: Vec<&str> = endpoints.iter().map(|endpoint| endpoint.service).collect();
    services.sort_unstable();
    services.dedup();
    Summary {
        catalogue_release: CATALOGUE_RELEASE,
        services: services.len(),
        endpoints: endpoints.len(),
        durable: endpoints.iter().filter(|endpoint| endpoint.durable).count(),
        by_class,
        by_family,
        by_support,
        gate: GATE,
    }
}

/// The serde name of a unit enum value, for counting.
fn name<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_matrix_covers_every_catalogued_endpoint() {
        let summary = summary();
        assert_eq!(summary.services, 125);
        assert_eq!(summary.endpoints, 777);
        assert!(matrix().iter().all(|endpoint| endpoint.gate == GATE));
    }

    #[test]
    fn classification_marks_durable_endpoints() {
        let endpoints = matrix();
        let find = |method: Method, path: &str| endpoints.iter().find(|e| e.method == method && e.path == path).unwrap();
        assert_eq!(find(Method::Get, "/activity").class, Class::Read);
        assert!(find(Method::Put, "/activity").durable);
        assert!(find(Method::Post, "/job/schedule").durable);
        assert!(!find(Method::Post, "/job/readJobLog").durable);
        assert_eq!(find(Method::Post, "/login").class, Class::Session);
        assert_eq!(find(Method::Get, "/activity/fields").class, Class::Fields);
        assert_eq!(find(Method::Get, "/timesheet").support, Support::Mapped);
        assert_eq!(find(Method::Get, "/timesheet").family, Family::Timesheets);
    }

    #[test]
    fn paths_resolve_for_mapped_objects_and_jobs() {
        assert_eq!(object_path("Activity"), Some("/activity"));
        assert_eq!(object_path("ResourceAssignment"), Some("/resourceAssignment"));
        assert_eq!(action_path("Job", "Schedule"), Some("/job/schedule"));
        for object in super::super::objects::OBJECTS {
            assert!(object_path(object.name).is_some(), "{}", object.name);
        }
    }
}
