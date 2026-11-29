//! Complete cost review using existing Session expense/rate calculations.
use crate::{Session, lan::ProjectRevision, resource_network};
pub use resource_network::{Request, stage};
use sam_domain::{
    cost_accounts::{AccountAssignment, CostAccount},
    costs::{AssignmentCosts, Money},
    dated_costs::{DatedCostReport, ExactMoney},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Serialize, Deserialize)]
pub struct CostLine {
    pub source: String,
    pub activity_id: String,
    pub account_id: Option<String>,
    pub planned: Option<ExactMoney>,
    pub actual: Option<ExactMoney>,
    pub remaining: Option<ExactMoney>,
    pub at_completion: Option<ExactMoney>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct AmountSummary {
    pub total: Option<ExactMoney>,
    pub known_by_currency: Vec<ExactMoney>,
    pub unknown_items: usize,
    pub currency_conflict: bool,
    pub item_count: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Totals {
    pub planned: AmountSummary,
    pub actual: AmountSummary,
    pub remaining: AmountSummary,
    pub at_completion: AmountSummary,
}
#[derive(Serialize, Deserialize)]
pub struct AccountRollup {
    pub account: CostAccount,
    pub direct: Totals,
    pub including_descendants: Totals,
}
#[derive(Serialize, Deserialize)]
pub struct Report {
    pub expenses: serde_json::Value,
    pub dated_costs: DatedCostReport,
    pub resources: resource_network::Report,
    pub lines: Vec<CostLine>,
    pub accounts: Vec<AccountRollup>,
    pub unassigned: Totals,
    pub disclosure: String,
}
#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub cost_report: Report,
    pub preview_sha256: String,
}
fn exact(m: &Money) -> ExactMoney {
    ExactMoney {
        currency: m.currency.clone(),
        amount: m.amount.clone(),
    }
}
fn summarize(values: Vec<Option<ExactMoney>>) -> Result<AmountSummary, String> {
    let item_count = values.len();
    let unknown_items = values.iter().filter(|v| v.is_none()).count();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for money in values.into_iter().flatten() {
        groups.entry(money.currency).or_default().push(money.amount);
    }
    let known_by_currency = groups
.into_iter()
.map(|(currency, values)| {
            Ok(ExactMoney {
                currency,
                amount: sam_engine::sum_exact_cost_amounts(&values)?,
            })
        })
.collect::<Result<Vec<_>, String>>()?;
    let currency_conflict = known_by_currency.len() > 1;
    let total = if unknown_items == 0 && known_by_currency.len() == 1 {
        Some(known_by_currency[0].clone())
    } else {
        None
    };
    Ok(AmountSummary {
        total,
        known_by_currency,
        unknown_items,
        currency_conflict,
        item_count,
    })
}
fn totals(rows: &[&CostLine]) -> Result<Totals, String> {
    Ok(Totals {
        planned: summarize(rows.iter().map(|r| r.planned.clone()).collect())?,
        actual: summarize(rows.iter().map(|r| r.actual.clone()).collect())?,
        remaining: summarize(rows.iter().map(|r| r.remaining.clone()).collect())?,
        at_completion: summarize(rows.iter().map(|r| r.at_completion.clone()).collect())?,
    })
}
pub fn report(s: &Session) -> Result<Report, String> {
    crate::validate(s.document())?;
    let expense_report = s.expense_report_for_review()?;
    let resources = resource_network::report(s)?;
    let links = sam_domain::resource_cost_accounts::read(s.document())?;
    let mut lines = vec![];
    for row in &expense_report.rows {
        let account_id = match &row.input.cost_account {
            Some(AccountAssignment::Account { id }) => Some(id.clone()),
            _ => None,
        };
        lines.push(CostLine {
            source: format!("expense:{}", row.input.id),
            activity_id:row.input.activity_id.clone(),
            account_id,
            planned: row.planned.as_ref().map(exact),
            actual: row.input.actual_cost.as_ref().map(exact),
            remaining: row.input.remaining_cost.as_ref().map(exact),
            at_completion: row.at_completion.as_ref().map(exact),
        });
    }
    // An imported project reads the assignments and resources its file holds (resource_copy::view_document) until SAM
    // types them: the same cost lines from the same rates, with no calculation to read them from (the file's assignments
    // are not in the schedule SAM calculated), so each activity's costs are made from the viewed assignments here.
    let viewed = crate::resource_copy::file_view(s.document()).is_some();
    let shown = crate::resource_copy::view_document(s.document());
    let dated_costs = if viewed {
        let assignments = sam_engine::dated_resource_costs(&shown.input, &shown.settings, &shown.resource_directory).unwrap_or_default();
        DatedCostReport {
            kind: "sam_dated_remaining_costs_v1".into(),
            document_sha256: String::new(),
            engine_source_sha256: String::new(),
            project_id: shown.input.project.id.clone(),
            data_date: shown.input.project.data_date.clone(),
            scope: sam_domain::dated_costs::SCOPE.into(),
            assignments,
        }
    } else {
        crate::costs::dated_costs(s.document())?
    };
    let viewed_costs: BTreeMap<String, Vec<AssignmentCosts>> = if viewed {
        let mut results: Vec<sam_domain::ActivityResult> = shown.input.activities.iter().filter(|a| !a.resources.is_empty())
.map(|a| sam_domain::ActivityResult {
                key: sam_domain::ActivityKey { project: shown.input.project.id.clone(), activity: a.id.clone() },
                values: BTreeMap::new(),
            }).collect();
        // An assignment whose cost the engine cannot make (an unknown resource, a currency it refuses) leaves its
        // activity's lines unknown rather than the whole review unread.
        let _ = sam_engine::attach_costs(&shown.input, &shown.resource_directory, &mut results);
        results.into_iter().filter_map(|r| {
            let rows: Vec<AssignmentCosts> = serde_json::from_str(r.values.get(sam_domain::costs::RESULT_FIELD)?).ok()?;
            Some((r.key.activity, rows))
        }).collect()
    } else {
        BTreeMap::new()
    };
    for activity in &shown.input.activities {
        for assignment in &activity.resources {
            let assignment = sam_domain::assignments::ResourceAssignment::read(assignment)?;
            let resource = shown
.resource_directory
.iter()
.find(|r| r.id == assignment.resource_id)
.ok_or("Unknown cost resource")?;
            let account_id = links
.iter()
.find(|r| r.activity_id == activity.id && r.resource_id == resource.id)
.map(|r| r.account_id.clone());
            let (planned, actual, remaining, at_completion) = if !resource.dated_prices.is_empty() {
                let dated = dated_costs
.assignments
.iter()
.find(|r| r.activity_id == activity.id && r.resource_id == resource.id);
                let dated = match dated {
                    Some(dated) => dated,
                    // A viewed file whose dated prices the engine cannot place: unknown, as the review leaves it.
                    None if viewed => {
                        lines.push(CostLine {
                            source: format!("resource:{}:{}", activity.id, resource.id),
                            activity_id: activity.id.clone(),
                            account_id,
                            planned: None,
                            actual: assignment.actual_cost.as_ref().map(exact),
                            remaining: None,
                            at_completion: None,
                        });
                        continue;
                    }
                    None => return Err("Missing dated assignment cost".into()),
                };
                (
                    None,
                    dated.actual.as_ref().map(exact),
                    dated.remaining.clone(),
                    dated.at_completion.clone(),
)
            } else if viewed {
                let row = viewed_costs.get(&activity.id).and_then(|rows| rows.iter().find(|r| r.resource_id == resource.id));
                match row {
                    Some(row) => (
                        row.planned.as_ref().map(exact),
                        row.actual.as_ref().map(exact),
                        row.remaining.as_ref().map(exact),
                        row.at_completion.as_ref().map(exact),
),
                    None => (None, None, None, None),
                }
            } else {
                let calc = s
.state()
.calculation
.as_ref()
.filter(|c| crate::current(s.document(), c).unwrap_or(false))
.ok_or("Schedule before reviewing hourly cost-account rollups")?;
                let result = calc
.activities
.iter()
.find(|a| {
                        a.key.activity == activity.id
                            && a.key.project == s.document().input.project.id
                    })
.ok_or("Missing hourly cost result")?;
                let rows: Vec<AssignmentCosts> = serde_json::from_str(
                    result
.values
.get(sam_domain::costs::RESULT_FIELD)
.ok_or("Missing hourly cost result")?,
)
.map_err(|e| e.to_string())?;
                let row = rows
.iter()
.find(|r| r.resource_id == resource.id)
.ok_or("Missing hourly cost assignment")?;
                (
                    row.planned.as_ref().map(exact),
                    row.actual.as_ref().map(exact),
                    row.remaining.as_ref().map(exact),
                    row.at_completion.as_ref().map(exact),
)
            };
            lines.push(CostLine {
                source: format!("resource:{}:{}", activity.id, resource.id),
                activity_id:activity.id.clone(),
                account_id,
                planned,
                actual,
                remaining,
                at_completion,
            });
        }
    }
    for row in &resources.details.materials {
        let account_id = links
.iter()
.find(|r| r.activity_id == row.activity_id && r.resource_id == row.resource_id)
.map(|r| r.account_id.clone());
        lines.push(CostLine {
            source: format!("material:{}:{}", row.activity_id, row.resource_id),
            activity_id:row.activity_id.clone(),
            account_id,
            planned: row.planned_cost.as_ref().map(exact),
            actual: row.actual_cost.as_ref().map(exact),
            remaining: row.remaining_cost.as_ref().map(exact),
            at_completion: row.at_completion_cost.as_ref().map(exact),
        });
    }
    use sam_domain::resource_details::Record;
    let role_rates: BTreeMap<_, _> = resources.details.records.iter().filter_map(|record| match record {
        Record::RoleRates { role_id, rates } => Some((role_id.as_str(), rates.as_slice())),
        _ => None,
    }).collect();
    let data_date = &s.document().input.project.data_date;
    for record in &resources.details.records {
        if let Record::RoleDemand { activity_id, role_id, planned_hours, remaining_hours, .. } = record {
            let rates = role_rates.get(role_id.as_str()).copied().unwrap_or_default();
            let estimate = |hours| crate::role_demand_cost(rates, data_date, hours).map(|cost| cost.as_ref().map(exact));
            let remaining = estimate(remaining_hours)?;
            lines.push(CostLine {
                source: format!("role-demand:{activity_id}:{role_id}"),
                activity_id: activity_id.clone(),
                account_id: None,
                planned: estimate(planned_hours)?,
                actual: None,
                at_completion: None,
                remaining,
            });
        }
    }
    let parents: BTreeMap<_, _> = expense_report
.cost_accounts
.iter()
.map(|a| (a.id.as_str(), a.parent_id.as_deref()))
.collect();
    let mut accounts = vec![];
    for account in &expense_report.cost_accounts {
        let direct = lines
.iter()
.filter(|r| r.account_id.as_deref() == Some(account.id.as_str()))
.collect::<Vec<_>>();
        let descendants = lines
.iter()
.filter(|r| {
                let mut at = r.account_id.as_deref();
                while let Some(id) = at {
                    if id == account.id {
                        return true;
                    }
                    at = parents.get(id).copied().flatten();
                }
                false
            })
.collect::<Vec<_>>();
        accounts.push(AccountRollup {
            account: account.clone(),
            direct: totals(&direct)?,
            including_descendants: totals(&descendants)?,
        });
    }
    let unassigned = totals(
        &lines
.iter()
.filter(|r| r.account_id.is_none())
.collect::<Vec<_>>(),
)?;
    let mut expenses = serde_json::to_value(&expense_report).map_err(|e| e.to_string())?;
    expenses.as_object_mut().unwrap().remove("current_revision");
    Ok(Report{expenses,dated_costs,resources,lines,accounts,unassigned,disclosure:"Native project-local cost review. Account totals count each directly linked expense/resource once per ancestor. Missing amounts stay unknown; mixed currencies have separate known subtotals and no combined total. No FX, rounding, financial periods, historical posting, default propagation, account merge, resource identity changes or native source cost parity inferred. Calendar definitions/binding are separate. Material costs remain separate lines; no implicit hour conversion.".into()})
}
pub fn preview(s: &Session) -> Result<Preview, String> {
    let cost_report = report(s)?;
    let preview_sha256 = sam_domain::sha256(
        &serde_json::to_vec(&(s.revision(), s.state(), &cost_report)).map_err(|e| e.to_string())?,
);
    Ok(Preview {
        project: ProjectRevision {
            revision: s.revision(),
            state: s.state().clone(),
        },
        cost_report,
        preview_sha256,
    })
}
