//! Read-only Project Checker: The 25.12 release's catalog of 271 checks (project_checker_compat.rs) run over each project's XER view.
//! Schedule quality lives in check_schedule.
use sam_domain::workspace::ProjectState;
use serde::{Deserialize, Serialize};
use crate::project_checker_compat;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    BusinessRules,
    ForeignKey,
    UniqueKey,
}

impl Category {
    pub const ALL: [Self; 3] = [Self::BusinessRules, Self::ForeignKey, Self::UniqueKey];
    pub fn label(self) -> &'static str {
        match self {
            Self::BusinessRules => "Business Rules",
            Self::ForeignKey => "Foreign Keys",
            Self::UniqueKey => "Unique Keys",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Important,
    Significant,
    Moderate,
    Low,
}

impl Severity {
    pub const ALL: [Self; 4] = [
        Self::Important,
        Self::Significant,
        Self::Moderate,
        Self::Low,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Important => "Important",
            Self::Significant => "Significant",
            Self::Moderate => "Moderate",
            Self::Low => "Low",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub categories: BTreeSet<Category>,
    pub severities: BTreeSet<Severity>,
    pub priority_only: bool,
    pub errors_only: bool,
    pub group_by_options: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            categories: Category::ALL.into_iter().collect(),
            severities: Severity::ALL.into_iter().collect(),
            priority_only: false,
            errors_only: false,
            group_by_options: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub projects: Vec<String>,
    #[serde(default)]
    pub options: Options,
}
impl Request {
    pub fn validate(&self) -> Result<(), String> {
        let distinct: BTreeSet<_> = self.projects.iter().collect();
        if distinct.len() != self.projects.len()
            || self.projects.is_empty()
            || self.projects.len() > 32
            || self
.projects
.iter()
.any(|id| id.is_empty() || id.len() > 255 || id.trim() != id)
        {
            return Err("Choose 1 to 32 distinct project IDs.".into());
        }
        self.options.validate()
    }
}
impl Options {
    pub fn validate(&self) -> Result<(), String> {
        if self.categories.is_empty() || !Severity::ALL.into_iter().any(|s| self.includes(s)) {
            return Err("Choose at least one check category and severity.".into());
        }
        Ok(())
    }

    fn includes(&self, severity: Severity) -> bool {
        self.severities.contains(&severity)
            && (!self.priority_only || severity <= Severity::Significant)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub project: String,
    pub record: String,
    /// The violation row's cells, under the check's `columns`.
    #[serde(default)]
    pub cells: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    pub category: Category,
    pub severity: Severity,
    pub findings: Vec<Finding>,
    /// The violation table's column names (the standard select aliases).
    #[serde(default)]
    pub columns: Vec<String>,
    /// Whether SAM evaluated the check; one it has no evaluation for is written as OK.
    #[serde(default)]
    pub evaluated: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub revisions: BTreeMap<String, i64>,
    pub checks: Vec<Check>,
    pub group_by_options: bool,
    /// The project ids the checks' SQL names (the standard behaviour writes its database ids).
    #[serde(default)]
    pub sql_ids: String,
}
impl Report {
    pub fn count(&self, category: Category, severity: Severity) -> usize {
        self.checks
.iter()
.filter(|check| check.category == category && check.severity == severity)
.map(|check| check.findings.len())
.sum()
    }
}

/// Call with revisions read from the authorized scope. Reject a partial or unexpected selection.
pub fn run(request: &Request, states: &[(i64, ProjectState)]) -> Result<Report, String> {
    request.validate()?;
    let revisions: BTreeMap<_, _> = states
.iter()
.map(|(revision, state)| (state.document.input.project.id.clone(), *revision))
.collect();
    if states.len() != request.projects.len()
        || revisions.len() != request.projects.len()
        || !request.projects.iter().all(|id| revisions.contains_key(id))
    {
        return Err("Project Checker did not receive the complete selected project scope.".into());
    }
    let mut docs = Vec::new();
    let mut ids = Vec::new();
    for (_, state) in states {
        if let Ok(xer) = project_xer(state) {
            if let Ok(parsed) = project_checker_compat::parse(&xer) {
                ids.push(project_checker_compat::project_numeric_id(&parsed));
                docs.push((state.document.input.project.id.clone(), parsed));
            }
        }
    }
    let mut checks = Vec::new();
    for entry in project_checker_compat::catalog().iter() {
        let severity = match entry.severity {
            "IMPORTANT" => Severity::Important,
            "SIGNIFICANT" => Severity::Significant,
            "MODERATE" => Severity::Moderate,
            _ => Severity::Low,
        };
        let category = match entry.code {
            "BRC" => Category::BusinessRules,
            "FKC" => Category::ForeignKey,
            _ => Category::UniqueKey,
        };
        if !request.options.categories.contains(&category) || !request.options.includes(severity) {
            continue;
        }
        let evaluation = project_checker_compat::evaluate(entry.sql, &docs);
        let (columns, findings, evaluated) = match evaluation {
            Some((columns, rows)) => {
                let findings = rows
.into_iter()
.map(|cells| Finding {
                        project: if columns.first().map(String::as_str) == Some("ProjectIdName") { cells.first().cloned().unwrap_or_default() } else { request.projects[0].clone() },
                        record: cells.join(" | "),
                        cells,
                    })
.collect();
                (columns, findings, true)
            }
            None => (Vec::new(), Vec::new(), false),
        };
        if request.options.errors_only && findings.is_empty() {
            continue;
        }
        checks.push(Check { id: entry.id(), title: entry.name.to_owned(), category, severity, findings, columns, evaluated });
    }
    Ok(Report { revisions, checks, group_by_options: request.options.group_by_options, sql_ids: ids.join(",") })
}

/// The project's XER view the checks read (its saved calculation when current; none otherwise).
fn project_xer(state: &ProjectState) -> Result<Vec<u8>, String> {
    let doc = &state.document;
    let export = if doc.source_xer.is_some() {
        let calc = state.calculation.as_ref().filter(|c| crate::current(doc, c).unwrap_or(false));
        sam_exchange::source_schedule::export(doc, calc)?
    } else {
        sam_exchange::project_export::export(doc, &chrono::Utc::now().format("%Y-%m-%d").to_string(), "USD")?
    };
    Ok(export.bytes)
}

#[cfg(feature = "local-store")]
pub fn read_workspace(
    workspace: &sam_storage::Workspace,
    request: &Request,
) -> Result<Report, String> {
    request.validate()?;
    run(
        request,
        &workspace.read_project_checker_inputs(&request.projects)?,
)
}

/// The standard page for the report (the catalog's SQL and layout; see project_checker_compat).
pub fn html(report: &Report) -> String {
    project_checker_compat::render(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Session, new_document};

    #[test]
    fn the_report_carries_reference_271_checks_and_filters_them() {
        let mut s = Session::new(new_document("FIRST", "First", "2026-11-23 08:00").unwrap()).unwrap();
        s.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        let states = [(2, s.state().clone())];
        let mut request = Request { projects: vec!["FIRST".into()], options: Options::default() };
        let report = run(&request, &states).unwrap();
        assert_eq!(report.checks.len(), 271);
        let page = html(&report);
        assert!(page.contains("Project Check Report generated for") && page.contains("Show Sql"));
        request.options.errors_only = true;
        let errors = run(&request, &states).unwrap();
        assert!(errors.checks.iter().all(|c| !c.findings.is_empty()));
        request.options.severities = [Severity::Important].into_iter().collect();
        assert!(run(&request, &states).unwrap().checks.iter().all(|c| c.severity == Severity::Important));
        assert!(run(&request, &[]).is_err());
    }
}
