//! Shared read-only field catalogue and projection for baseline comparison and project reports.
mod account_detail_fields;
mod amounts;
mod catalog;
mod cost_unit_fields;
mod count_summary_fields;
mod date_duration_fields;
mod earned_value;
mod eppm_web_fields;
mod finance_detail_fields;
mod project_detail_fields;
mod projection;
pub mod reference_sources;
mod report_service_detail_fields;
mod resource_assignment_fields;
mod risk_issue_fields;
mod time_estimates;

pub use account_detail_fields::{checkout_row, project_security_profile_row, user_row};
pub use catalog::{FIELDS, Field, Metric, Rule, Subject, Unit, ValueType, field_by_id};
pub(crate) use catalog::match_field_for_column;
pub use count_summary_fields::{ActivityCountPopulation, ActivityCountScope};
pub use finance_detail_fields::currency_rows;
pub use report_service_detail_fields::{service_definition_row, service_run_row, shared_view_row};
pub use risk_issue_fields::IssueOrigin;
pub(crate) use projection::{activity_estimates, planned_shares, schedule_percents, summary_values};
use sam_domain::{
    baselines::BaselineSlot,
    dated_costs::ExactMoney,
    schedule::Calendar,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Cell {
    Text(String),
    TextList(Vec<String>),
    DateTime(String),
    Date(String),
    Integer(i64),
    Boolean(bool),
    Exact(String),
    Money(ExactMoney),
    Quantity { amount: String, unit: String },
}

impl Cell {
    pub fn display(&self, unit: Unit) -> String {
        match self {
            Self::Text(value) | Self::DateTime(value) | Self::Date(value) => value.clone(),
            Self::TextList(values) => values.join(", "),
            Self::Integer(value) if unit == Unit::WorkingMinutes => format!("{value} min"),
            Self::Integer(value) if unit == Unit::CalendarDays => format!("{value} d"),
            Self::Integer(value) if unit == Unit::ClockHour => format!("{value:02}:00"),
            Self::Integer(value) => value.to_string(),
            Self::Boolean(value) => if *value { "Yes" } else { "No" }.into(),
            Self::Exact(value) if unit == Unit::Hours => format!("{value} h"),
            Self::Exact(value) if unit == Unit::ExactWorkingMinutes => format!("{value} min"),
            Self::Exact(value) if unit == Unit::Percent => format!("{value}%"),
            Self::Exact(value) if unit == Unit::UnitsPerHour => format!("{value} h/h"),
            Self::Exact(value) => value.clone(),
            Self::Money(value) => format!("{} {}", value.currency, value.amount),
            Self::Quantity { amount, unit } => format!("{amount} {unit}"),
        }
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(transparent)]
pub struct Values(BTreeMap<Metric, Cell>);

impl Values {
    fn put(&mut self, metric: Metric, value: Option<Cell>) {
        if let Some(value) = value {
            self.0.insert(metric, value);
        }
    }

    pub fn get(&self, metric: Metric) -> Option<&Cell> {
        self.0.get(&metric)
    }

    fn integer(&self, metric: Metric) -> Option<i64> {
        match self.get(metric)? {
            Cell::Integer(value) => Some(*value),
            _ => None,
        }
    }

    fn exact(&self, metric: Metric) -> Option<&str> {
        match self.get(metric)? {
            Cell::Exact(v) => Some(v),
            _ => None,
        }
    }

    fn money(&self, metric: Metric) -> Option<&ExactMoney> {
        match self.get(metric)? {
            Cell::Money(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub subject: Subject,
    pub id: String,
    /// The owning activity of an assignment or expense. Other subjects use project-scoped IDs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    /// Resource and role-demand IDs are distinct namespaces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignment_kind: Option<&'static str>,
    pub baseline: Option<Values>,
    pub current: Option<Values>,
    /// Only fields applicable to this subject and slot are listed. Null means unavailable.
    pub fields: BTreeMap<&'static str, Option<Cell>>,
    /// Explicitly historical inputs from the attached source, even after Schedule.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub retained_date_inputs: BTreeMap<&'static str, Cell>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub date_provenance: BTreeMap<&'static str, &'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_count_population: Option<ActivityCountPopulation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_origin: Option<IssueOrigin>,
}

impl Row {
    pub fn cell(&self, field: &Field) -> Option<&Cell> {
        self.fields.get(field.id)?.as_ref()
    }

    pub fn count_members<'a>(
        &'a self,
        field: &Field,
) -> Option<impl Iterator<Item = (&'a str, &'a str)>> {
        self.cell(field)?;
        self.activity_count_population.as_ref()?.members(field)
    }

    pub fn labor_cell(&self, field: &Field) -> Option<&Cell> {
        self.fields.contains_key(field.id).then_some(())?;
        self.current.as_ref()?.get(field.labor_variant?.metric)
    }

    pub fn operands(&self, field: &Field) -> (Option<&Cell>, Option<&Cell>) {
        let before = |metric| self.baseline.as_ref().and_then(|side| side.get(metric));
        let after = |metric| self.current.as_ref().and_then(|side| side.get(metric));
        match field.rule {
            Rule::Baseline(metric) => (before(metric), after(metric)),
            Rule::Current(_) => (None, None),
            Rule::Variance { baseline, current } => (before(baseline), after(current)),
        }
    }

    fn mark_dates(&mut self, origin: &'static str, metrics: &[Metric]) {
        for field in FIELDS
.iter()
.filter(|f| f.id.starts_with("dd04.") || f.id.starts_with("dd06."))
        {
            if matches!(field.rule, Rule::Current(metric) if metrics.contains(&metric))
                && self.cell(field).is_some()
            {
                self.date_provenance.insert(field.id, origin);
            }
        }
    }

    fn resolve_fields(
        &mut self,
        slot: BaselineSlot,
        calendar: Option<&Calendar>,
        comparable: bool,
) {
        self.fields = FIELDS
.iter()
.filter(|f| f.applies(self.subject, slot))
.map(|field| {
                let value = match field.rule {
                    Rule::Baseline(metric) => self
.baseline
.as_ref()
.and_then(|side| side.get(metric))
.cloned(),
                    Rule::Current(metric) => self
.current
.as_ref()
.and_then(|side| side.get(metric))
.cloned(),
                    Rule::Variance { baseline, current } if comparable => self
.baseline
.as_ref()
.and_then(|before| before.get(baseline))
.zip(self.current.as_ref().and_then(|after| after.get(current)))
.and_then(|(before, after)| difference(before, after, calendar)),
                    Rule::Variance { .. } => None,
                };
                (field.id, value)
            })
.collect();
    }
}

fn difference(before: &Cell, after: &Cell, calendar: Option<&Calendar>) -> Option<Cell> {
    match (before, after) {
        (Cell::DateTime(before), Cell::DateTime(after)) => {
            Some(Cell::Integer(working_delta(calendar?, before, after)?))
        }
        (Cell::Integer(before), Cell::Integer(after)) => {
            before.checked_sub(*after).map(Cell::Integer)
        }
        (Cell::Exact(before), Cell::Exact(after)) => {
            crate::baseline_controls::exact_difference(before, after)
.ok()
.map(Cell::Exact)
        }
        (Cell::Money(before), Cell::Money(after)) => {
            amounts::money_difference(before, after).map(Cell::Money)
        }
        _ => None,
    }
}

fn working_delta(calendar: &Calendar, before: &str, after: &str) -> Option<i64> {
    if before <= after {
        sam_engine::compat::actual_duration_minutes(calendar, before, after).ok()
    } else {
        sam_engine::compat::actual_duration_minutes(calendar, after, before)
.ok()?
.checked_neg()
    }
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub slot: BaselineSlot,
    pub baseline_id: Option<String>,
    pub earned_value_project_baseline_id: Option<String>,
    pub earned_value_primary_baseline_id: Option<String>,
    pub baseline_name: Option<String>,
    pub baseline_revision: Option<i64>,
    pub project_id: String,
    pub current_revision: i64,
    pub current_dirty: bool,
    pub current_data_date: String,
    pub baseline_engine: Option<String>,
    pub current_engine: Option<String>,
    pub baseline_profile: Option<String>,
    pub current_profile: Option<String>,
    pub visible_activity_ids: Option<BTreeSet<String>>,
    pub catalogue: &'static [Field],
    pub notices: Vec<String>,
    pub rows: Vec<Row>,
}

impl Report {
    pub fn export(&self, path: &std::path::Path) -> crate::Result<()> {
        crate::write_new(path, &crate::json(self)?)
    }

    /// Project reports for an already authorized EPS scope. Each report must represent
    /// its complete saved project. The caller supplies membership and project access.
    pub fn eps_row(id: &str, projects: &[&Self]) -> crate::Result<Row> {
        projection::eps_row(id, projects)
    }

    /// One row per current subject and applicable performance field, with raw exact values.
    pub fn performance_csv(&self) -> crate::Result<String> {
        use crate::reports::{csv_line, spreadsheet_risky};
        let mut csv = String::new();
        csv_line(&mut csv, ["Subject", "ID", "Activity ID", "Assignment kind", "Field", "Unit", "Value"].into_iter());
        for row in self.rows.iter().filter(|r| r.current.is_some()) {
            let subject = match row.subject {
                Subject::Activity => "activity", Subject::Assignment => "assignment",
                Subject::Project => "project", Subject::Wbs => "wbs",
                _ => continue,
            };
            let activity = row.activity_id.as_deref().unwrap_or_default();
            if [&*row.id, activity].into_iter().any(spreadsheet_risky) {
                return Err("CSV export refused a potentially spreadsheet-interpreted ID. Use JSON for unchanged IDs.".into());
            }
            for field in FIELDS.iter().filter(|f| f.id.starts_with("current.") && f.applies(row.subject, self.slot)) {
                let unit = match field.unit {
                    Unit::Hours => "h", Unit::WorkingMinutes => "min", Unit::Percent => "%",
                    _ => "",
                };
                let value = match row.cell(field) {
                    Some(Cell::Integer(value)) => value.to_string(),
                    Some(Cell::Exact(value) | Cell::DateTime(value)) => value.clone(),
                    _ => String::new(),
                };
                csv_line(&mut csv, [subject, &row.id, activity, row.assignment_kind.unwrap_or_default(), field.label, unit, &value].into_iter());
            }
        }
        Ok(csv)
    }
}

#[derive(Serialize)]
pub struct EpsReport {
    pub schema: &'static str,
    pub eps_revision: i64,
    pub projects: Vec<EpsProject>,
    pub catalogue: &'static [Field],
    pub row: Row,
}

#[derive(Serialize)]
pub struct EpsProject {
    pub id: String,
    pub revision: i64,
    pub data_date: String,
}

/// Read one subtree of a standalone workspace using its saved EPS placements and one
/// project-group snapshot. LAN callers need their own enterprise and cost access checks.
#[cfg(feature = "local-store")]
pub fn eps_fields_in_workspace(
    store: &sam_storage::Workspace,
    id: &str,
) -> crate::Result<EpsReport> {
    let eps = store.eps_directory()?;
    if !eps.nodes.contains_key(id) {
        return Err(format!("Unknown EPS node: {id}"));
    }
    let mut nodes = BTreeSet::from([id.to_owned()]);
    let mut remaining = vec![id.to_owned()];
    while let Some(parent) = remaining.pop() {
        let children = eps.children(Some(&parent));
        nodes.extend(children.iter().cloned());
        remaining.extend(children);
    }
    let ids = eps
.placements
.iter()
.filter(|(_, node)| nodes.contains(*node))
.map(|(project, _)| project.as_str())
.collect::<Vec<_>>();
    let loaded = store.load_project_group(&ids)?;
    if store.eps_directory()?.revision != eps.revision {
        return Err(
            "EPS placements changed while reading the project group. Read the report again.".into(),
);
    }
    let dictionary = store.finance_dictionary()?;
    let budget = dictionary
.dictionary
.eps_budgets
.iter()
.find(|budget| budget.node_id == id)
.and_then(|budget| budget.current.as_ref());
    let mut child_budgets = Vec::new();
    if budget.is_some() {
        for child in eps.children(Some(id)) {
            child_budgets.push(
                dictionary
.dictionary
.eps_budgets
.iter()
.find(|budget| budget.node_id == child)
.and_then(|budget| budget.current.as_ref())
.map(cost_unit_fields::exact_money),
);
        }
        for snapshot in &loaded {
            let doc = &snapshot.state.document;
            if eps
.placements
.get(&doc.input.project.id)
.is_some_and(|node| node == id)
            {
                let current = crate::finance_dictionary::project_finance(doc, None).current_budget;
                child_budgets.push(current.as_ref().map(cost_unit_fields::exact_money));
            }
        }
    }
    let reports = loaded
.into_iter()
.map(|snapshot| {
            crate::Session::from_persisted_state(snapshot.state, snapshot.revision)?
.baseline_fields(BaselineSlot::Project, None)
        })
.collect::<crate::Result<Vec<_>>>()?;
    let mut row = Report::eps_row(id, &reports.iter().collect::<Vec<_>>())?;
    if let (Some(budget), Some(values)) = (budget, row.current.as_mut()) {
        if store.finance_dictionary()?.revision != dictionary.revision {
            return Err(
                "EPS budgets changed while reading the project group. Read the report again."
.into(),
);
        }
        cost_unit_fields::distribute_budget(
            values,
            budget,
            child_budgets.iter().map(Option::as_ref),
            Metric::EpsUnallocatedBudget,
);
        row.resolve_fields(BaselineSlot::Project, None, false);
    }
    Ok(EpsReport {
        schema: "sam_eps_fields_v1",
        eps_revision: eps.revision,
        projects: reports
.into_iter()
.map(|p| EpsProject {
                id: p.project_id,
                revision: p.current_revision,
                data_date: p.current_data_date,
            })
.collect(),
        catalogue: FIELDS,
        row,
    })
}

fn row(
    subject: Subject,
    id: &str,
    activity_id: Option<&str>,
    baseline: Option<Values>,
    current: Option<Values>,
) -> Row {
    Row {
        subject,
        id: id.into(),
        activity_id: activity_id.map(str::to_owned),
        assignment_kind: None,
        baseline,
        current,
        fields: BTreeMap::new(),
        retained_date_inputs: BTreeMap::new(),
        date_provenance: BTreeMap::new(),
        activity_count_population: None,
        issue_origin: None,
    }
}

fn calculation(doc: &ProjectDocument, calc: &CalculatedSchedule) -> bool {
    crate::current(doc, calc).unwrap_or(false)
}

impl crate::Session {
    /// Unassigned slots have no frozen operand in this projection. Existing live self-comparisons
    /// remain available through compare_baseline.
    pub fn baseline_fields(
        &self,
        slot: BaselineSlot,
        visible_ids: Option<&BTreeSet<String>>,
) -> crate::Result<Report> {
        projection::report(self, slot, visible_ids)
    }

    pub fn export_baseline_fields(
        &self,
        slot: BaselineSlot,
        path: &std::path::Path,
) -> crate::Result<()> {
        self.baseline_fields(slot, None)?.export(path)
    }
}
