//! Reviewed project finance and existing resource-only baseline performance. The report and the
//! reviewed route stay here; each finance topic has its own module beside this file (see
//! the project documentation): funding, budget, periods and earned_value.
use crate::{Session, lan::ProjectRevision, resource_network};
use sam_domain::{
    costs::Money,
    earned_value::SavedPerformanceInputs,
    finance::Record,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod budget;
mod budget_log;
mod earned_value;
mod funding;
mod periods;
pub(crate) mod period_admission;
pub(crate) mod budget_admission;
pub use budget::BudgetRow;
pub use budget_log::{LogCurrency, LogRow, SpreadPart, SpreadRow};
pub(crate) use earned_value::milestone_percent;
pub use earned_value::{ForecastRow, PerformanceEdit};
pub use funding::FundingRow;
pub use periods::{DatedTotal, ExpensePeriod, PeriodTotal, StoredPeriod};
pub(crate) use periods::require_history_edit;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    #[serde(default)]
    pub changes: Vec<resource_network::Change>,
    #[serde(default)]
    pub schedule: bool,
    pub data_date: Option<String>,
    pub capture_baseline: Option<String>,
    pub performance: Option<PerformanceEdit>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct MoneyTotal {
    pub item_count: usize,
    pub known_by_currency: Vec<Money>,
    pub total: Option<Money>,
    pub currency_conflict: bool,
}
#[derive(Serialize, Deserialize)]
pub struct FinanceReport {
    pub records: Vec<Record>,
    pub funding: Vec<FundingRow>,
    pub project_funding: MoneyTotal,
    /// Sum of the allocation shares in percent; absent when no allocation carries a share.
    #[serde(default)]
    pub project_share_percent: Option<String>,
    pub budgets: Vec<BudgetRow>,
    /// Budget change log totals per scope (RESOURCES-013).
    #[serde(default)]
    pub budget_log: Vec<LogRow>,
    /// Current budgets spread over financial periods (RESOURCES-013).
    #[serde(default)]
    pub budget_spreads: Vec<SpreadRow>,
    pub spending: MoneyTotal,
    pub spending_by_date: Vec<DatedTotal>,
    pub spending_by_period: Vec<PeriodTotal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planned_expenses_by_period: Vec<ExpensePeriod>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planned_expenses_unavailable: Vec<String>,
    #[serde(default)]
    pub stored_periods: Vec<StoredPeriod>,
    /// Warnings the standard behaviour shows (a gap between financial periods).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Report {
    pub finance: FinanceReport,
    pub performance_inputs: Option<SavedPerformanceInputs>,
    pub performance: Option<serde_json::Value>,
    pub performance_unavailable: Option<String>,
    /// Exact ETC/EAC/VAC/TCPI per activity (RESOURCES-016); empty when no saved inputs report.
    #[serde(default)]
    pub forecast: Vec<ForecastRow>,
    pub baselines: serde_json::Value,
    pub disclosure: String,
}
#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub finance_report: Report,
    pub preview_sha256: String,
}
fn money_total(values: Vec<Money>) -> Result<MoneyTotal, String> {
    let item_count = values.len();
    let mut groups: BTreeMap<String, String> = BTreeMap::new();
    for m in values {
        let v = groups.entry(m.currency).or_insert_with(|| "0".into());
        *v = sam_domain::costs::sum(v, &m.amount)?;
    }
    let known_by_currency = groups
.into_iter()
.map(|(currency, amount)| Money { currency, amount })
.collect::<Vec<_>>();
    let total = if known_by_currency.len() == 1 {
        Some(known_by_currency[0].clone())
    } else {
        None
    };
    Ok(MoneyTotal {
        item_count,
        total,
        currency_conflict: known_by_currency.len() > 1,
        known_by_currency,
    })
}
pub fn finance_report(s: &Session) -> Result<FinanceReport, String> {
    sam_domain::finance::validate(s.document())?;
    let rows = sam_domain::finance::read(s.document())?;
    let funding = funding::rows(&rows)?;
    let budgets = budget::rows(&rows)?;
    let budget_log = budget_log::log_rows(&rows)?;
    let budget_spreads = budget_log::spread_rows(&rows)?;
    let project_funding = funding::project_total(&rows)?;
    let project_share_percent = sam_domain::finance_funding::total_text(&rows)?;
    let spending = budget::spending_total(&rows)?;
    let spending_by_date = periods::spending_by_date(&rows)?;
    let spending_by_period = periods::spending_by_period(&rows)?;
    let stored_periods = periods::stored_periods(&rows)?;
    let (planned_expenses_by_period, planned_expenses_unavailable) = periods::expense_period_plan(s, &rows)
.unwrap_or_else(|error| (vec![], vec![error]));
    let notices = if sam_domain::finance_periods::has_gaps(&rows) { vec![sam_domain::finance_periods::GAPS.to_string()] } else { vec![] };
    Ok(FinanceReport {
        notices,
        records: rows,
        funding,
        project_funding,
        project_share_percent,
        budgets,
        budget_log,
        budget_spreads,
        spending,
        spending_by_date,
        spending_by_period,
        planned_expenses_by_period,
        planned_expenses_unavailable,
        stored_periods,
    })
}
pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session, String> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty()
        && r.capture_baseline.is_none()
        && r.performance.is_none()
        && !r.schedule
    {
        return Err(
            "Enter a finance change, Schedule, baseline capture or performance operation".into(),
);
    }
    if r.capture_baseline.is_some()
        && (!r.changes.is_empty() || r.schedule || r.data_date.is_some() || r.performance.is_some())
    {
        return Err(
            "Capture a baseline in a separate reviewed operation after committed Schedule".into(),
);
    }
    if r.data_date.is_some() && !r.schedule {
        return Err("Finance Data Date changes require explicit Schedule".into());
    }
    let mut s = if r.changes.is_empty() {
        let session = Session::from_persisted_state(current.state, current.revision)?;
        if session.dirty() {
            return Err("Save current state before finance editing".into());
        }
        if !session.document().interproject_relationships.is_empty() {
            return Err(
                "Finance editing of linked projects requires a reviewed group workflow".into(),
);
        }
        session
    } else {
        resource_network::stage(
            current,
            &resource_network::Request {
                expected_revision: r.expected_revision,
                changes: r.changes.clone(),
                schedule: false,
            },
)?
    };
    if r.schedule {
        s.schedule_at(
            r.data_date
.as_deref()
.unwrap_or(&s.document().input.project.data_date.clone()),
)?;
    }
    if let Some(label) = &r.capture_baseline {
        s.capture_baseline(label)?;
    }
    if let Some(edit) = &r.performance {
        earned_value::apply(&mut s, edit)?;
    }
    Ok(s)
}
pub fn report(s: &Session) -> Result<Report, String> {
    let finance = finance_report(s)?;
    let reviewed = Session::from_persisted_state(s.state().clone(), s.revision())?;
    let (performance, performance_unavailable, forecast) = earned_value::report_fields(&reviewed);
    Ok(Report{finance,performance_inputs:s.state().performance_inputs.clone(),performance,performance_unavailable,forecast,baselines:serde_json::to_value(reviewed.list_baselines()).map_err(|e|e.to_string())?,disclosure:"Native project-local funding, explicit original/current budgets and dated spending; financial period calendars use inclusive civil dates and explicit spending links. No enterprise defaults, automatic budget changes (a budget log only reports the current budget its approved entries imply; a budget spread is derived output), automatic period posting (a period is stored only by an explicit store_period edit), FX, EPS budget distribution, earned expenses/materials or full compatibility. WBS techniques save explicit derived resource-performance inputs; old snapshots stay immutable. Financial calendars do not edit working calendars.".into()})
}
pub fn preview(s: &Session) -> Result<Preview, String> {
    let finance_report = report(s)?;
    let preview_sha256 = sam_domain::sha256(
        &serde_json::to_vec(&(s.revision(), s.state(), &finance_report))
.map_err(|e| e.to_string())?,
);
    Ok(Preview {
        project: ProjectRevision {
            revision: s.revision(),
            state: s.state().clone(),
        },
        finance_report,
        preview_sha256,
    })
}
