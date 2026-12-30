//! Activity Details > Summary tab values (INTERFACE-035): Units, Cost and Dates for one activity,
//! read from the saved inputs and the current calculation. Nothing here writes. Exact decimal text
//! throughout, no rounding; a value that cannot be known is `None` with a note saying why.
use crate::{Result, Session};
use sam_domain::{
    assignments::ResourceAssignment, baselines::BaselineSlot, costs, dated_costs::ExactMoney,
    workspace::ResourceType,
};
use serde::Serialize;
use std::collections::BTreeMap;

pub const SCOPE: &str = "Budgeted is the planned amount, At Completion is Actual plus Remaining, Variance is Budgeted minus At Completion and Percent Complete is Actual over At Completion truncated to 0.01%. Hours come from the activity's resource assignments; Actual hours not entered count as zero. Costs come from the Cost review lines (resource, material and expense), so an unknown amount makes that figure unknown rather than zero. Original dates are the project baseline's calculated dates.";

/// One line of the Units or Cost option.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    pub label: String,
    pub budgeted: Option<String>,
    pub actual: Option<String>,
    pub remaining: Option<String>,
    pub at_completion: Option<String>,
    pub variance: Option<String>,
    /// Percent with two decimals, for example "85.71"; none when At Completion is zero or unknown.
    pub percent_complete: Option<String>,
}

/// One date family of the Dates option.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DateRow {
    pub label: String,
    pub start: Option<String>,
    pub finish: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActivitySummary {
    pub activity_id: String,
    pub units: Vec<Row>,
    pub cost: Vec<Row>,
    pub dates: Vec<DateRow>,
    pub notes: Vec<String>,
}

/// Actual over total as a percentage truncated to 0.01, exact.
pub fn percent(actual: &str, total: &str) -> Option<String> {
    let (a, sa) = costs::decimal(actual).ok()?;
    let (b, sb) = costs::decimal(total).ok()?;
    if b == 0 {
        return None;
    }
    let scale = sa.max(sb);
    let lift = |n: u128, s: u32| 10u128.checked_pow(scale - s).and_then(|p| n.checked_mul(p));
    let basis = lift(a, sa)?.checked_mul(10_000)? / lift(b, sb)?;
    Some(format!("{}.{:02}", basis / 100, basis % 100))
}

struct Hours {
    planned: String,
    actual: String,
    remaining: String,
}

impl Hours {
    fn new() -> Self {
        Self { planned: "0".into(), actual: "0".into(), remaining: "0".into() }
    }
    fn row(&self, label: String) -> Row {
        let at = costs::sum(&self.actual, &self.remaining).ok();
        Row {
            label,
            budgeted: Some(self.planned.clone()),
            actual: Some(self.actual.clone()),
            remaining: Some(self.remaining.clone()),
            variance: at.as_ref().and_then(|a| costs::difference(&self.planned, a).ok()),
            percent_complete: at.as_ref().and_then(|a| percent(&self.actual, a)),
            at_completion: at,
        }
    }
}

/// Sum of cost amounts: none when any is unknown, the currencies differ or the sum is out of range.
pub(crate) fn total(values: &[Option<ExactMoney>]) -> Option<ExactMoney> {
    let mut currency: Option<&str> = None;
    let mut amounts = vec![];
    for v in values {
        let v = v.as_ref()?;
        if currency.is_some_and(|c| c != v.currency) {
            return None;
        }
        currency = Some(&v.currency);
        amounts.push(v.amount.clone());
    }
    let amount = if amounts.is_empty() { "0".to_string() } else { sam_engine::sum_exact_cost_amounts(&amounts).ok()? };
    Some(ExactMoney { currency: currency.unwrap_or("").into(), amount })
}

pub(crate) fn text(m: &Option<ExactMoney>) -> Option<String> {
    m.as_ref().map(|m| if m.currency.is_empty() { m.amount.clone() } else { format!("{} {}", m.currency, m.amount) })
}

fn cost_row(label: &str, lines: &[&crate::cost_network::CostLine]) -> Row {
    let pick = |f: fn(&crate::cost_network::CostLine) -> Option<ExactMoney>| total(&lines.iter().map(|l| f(l)).collect::<Vec<_>>());
    let (budgeted, actual) = (pick(|l| l.planned.clone()), pick(|l| l.actual.clone()));
    let (remaining, at) = (pick(|l| l.remaining.clone()), pick(|l| l.at_completion.clone()));
    let variance = budgeted.as_ref().zip(at.as_ref()).and_then(|(b, a)| {
        if b.currency != a.currency {
            return None;
        }
        let d = costs::difference(&b.amount, &a.amount).ok()?;
        Some(if b.currency.is_empty() { d } else { format!("{} {d}", b.currency) })
    });
    Row {
        label: label.into(),
        percent_complete: actual.as_ref().zip(at.as_ref()).and_then(|(a, t)| percent(&a.amount, &t.amount)),
        budgeted: text(&budgeted),
        actual: text(&actual),
        remaining: text(&remaining),
        at_completion: text(&at),
        variance,
    }
}

/// the menu: Labor Units, Nonlabor Units, Labor Cost, Nonlabor Cost, Material Cost). Units are hours from the
/// assignments as the Summary tab reads them; costs are the activity's cost review lines by resource type, unknown
/// (None) when a line's amount is unknown or the cost report cannot be read.
pub fn status_rows(s: &Session, activity_id: &str) -> Result<Vec<Row>> {
    let summary = activity_summary(s, activity_id)?;
    let units = |from: &str, to: &str| {
        let mut row = summary.units.iter().find(|r| r.label == from).cloned().unwrap_or_else(|| Hours::new().row(String::new()));
        row.label = to.into();
        row
    };
    let doc = &*crate::resource_copy::view_document(s.document());
    let prefix = format!("resource:{activity_id}:");
    let kind = |line: &crate::cost_network::CostLine| {
        if line.source.starts_with("role-demand:") { return Some(ResourceType::Labor); }
        line.source.strip_prefix(&prefix).and_then(|id| doc.resource_directory.iter().find(|r| r.id == id)).map(|r| r.resource_type)
    };
    let costs = match crate::cost_network::report(s) {
        Ok(report) => {
            let mine: Vec<&crate::cost_network::CostLine> = report.lines.iter().filter(|l| l.activity_id == activity_id).collect();
            let typed = |t: ResourceType| mine.iter().copied().filter(|l| kind(l) == Some(t)).collect::<Vec<_>>();
            let material = mine.iter().copied().filter(|l| l.source.starts_with("material:")).collect::<Vec<_>>();
            vec![cost_row("Labor Cost", &typed(ResourceType::Labor)), cost_row("Nonlabor Cost", &typed(ResourceType::Nonlabor)), cost_row("Material Cost", &material)]
        }
        Err(_) => ["Labor Cost", "Nonlabor Cost", "Material Cost"]
.into_iter()
.map(|label| Row { label: label.into(), budgeted: None, actual: None, remaining: None, at_completion: None, variance: None, percent_complete: None })
.collect(),
    };
    let mut rows = vec![units("Labor (h)", "Labor Units"), units("Nonlabor (h)", "Nonlabor Units")];
    rows.extend(costs);
    Ok(rows)
}

fn dates(label: &str, start: Option<&str>, finish: Option<&str>) -> DateRow {
    DateRow { label: label.into(), start: start.map(str::to_owned), finish: finish.map(str::to_owned) }
}

pub fn activity_summary(s: &Session, activity_id: &str) -> Result<ActivitySummary> {
    let doc = s.document();
    // An imported project's units are read from the assignments its file holds (resource_copy::view_document), as
    // the Resource Assignments window and the usage views read them, until SAM types them.
    let shown = crate::resource_copy::view_document(doc);
    let activity = doc
.input
.activities
.iter()
.find(|a| a.id == activity_id)
.ok_or_else(|| format!("Unknown activity {activity_id}"))?;
    let viewed_activity = shown.input.activities.iter().find(|a| a.id == activity_id).unwrap_or(activity);
    let mut notes = vec![];

    // Units: Labor and Nonlabor hours from the assignments, Material quantities per base unit.
    let (mut labor, mut nonlabor) = (Hours::new(), Hours::new());
    let mut without_actual = 0usize;
    for v in &viewed_activity.resources {
        let row = ResourceAssignment::read(v)?;
        let resource = shown
.resource_directory
.iter()
.find(|r| r.id == row.resource_id)
.ok_or_else(|| format!("Activity {activity_id} names resource {} that is not in the directory", row.resource_id))?;
        let into = match resource.resource_type {
            ResourceType::Labor => &mut labor,
            ResourceType::Nonlabor => &mut nonlabor,
            ResourceType::Material => continue,
        };
        into.planned = costs::sum(&into.planned, &row.planned_units_hours)?;
        into.remaining = costs::sum(&into.remaining, &row.remaining_units_hours)?;
        match &row.actual_units_hours {
            Some(a) => into.actual = costs::sum(&into.actual, a)?,
            None => without_actual += 1,
        }
    }
    if without_actual > 0 {
        notes.push(format!("{without_actual} assignment(s) have no Actual hours entered; they count as zero."));
    }
    let mut units = vec![labor.row("Labor (h)".into()), nonlabor.row("Nonlabor (h)".into())];
    let mut material: BTreeMap<String, [String; 3]> = BTreeMap::new();
    match sam_domain::resource_details::report(&shown) {
        Ok(r) => {
            for m in r.materials.iter().filter(|m| m.activity_id == activity_id) {
                let e = material.entry(m.base_unit.clone()).or_insert_with(|| ["0".into(), "0".into(), "0".into()]);
                e[0] = costs::sum(&e[0], &m.planned_base_quantity)?;
                e[1] = costs::sum(&e[1], &m.actual_base_quantity)?;
                e[2] = costs::sum(&e[2], &m.remaining_base_quantity)?;
            }
        }
        Err(e) => notes.push(format!("Material quantities unavailable: {e}")),
    }
    for (unit, [p, a, r]) in material {
        units.push(Hours { planned: p, actual: a, remaining: r }.row(format!("Material ({unit})")));
    }

    // Cost: the cost review lines of this activity, by source.
    let cost = match crate::cost_network::report(s) {
        Ok(report) => {
            let mine: Vec<&crate::cost_network::CostLine> = report.lines.iter().filter(|l| l.activity_id == activity_id).collect();
            let of = |prefix: &str| mine.iter().copied().filter(|l| l.source.starts_with(prefix)).collect::<Vec<_>>();
            vec![
                cost_row("Resources", &mine.iter().copied().filter(|l| ["resource:", "role-demand:"].iter().any(|p| l.source.starts_with(p))).collect::<Vec<_>>()),
                cost_row("Material", &of("material:")),
                cost_row("Expenses", &of("expense:")),
                cost_row("Total", &mine),
            ]
        }
        Err(e) => {
            notes.push(format!("Costs unavailable: {e}"));
            vec![]
        }
    };

    // Dates: Current, Original (project baseline), Actual, Remaining and Calculated (early/late).
    let calc = s.state().calculation.as_ref().filter(|c| crate::current(doc, c).unwrap_or(false));
    let project = doc.input.project.id.as_str();
    let values_of = |c: &sam_domain::workspace::CalculatedSchedule, owner: &str| {
        let rows: Vec<_> = c.activities.iter().filter(|r| r.key.project == owner && r.key.activity == activity_id).collect();
        (rows.len() == 1).then(|| rows[0].values.clone())
    };
    let saved = calc.and_then(|c| values_of(c, project));
    let get = |key: &str| saved.as_ref().and_then(|v| v.get(key)).filter(|v| !v.is_empty()).cloned();
    if saved.is_none() {
        notes.push("Remaining, Calculated and Current dates for an unstarted activity need a current schedule; run Schedule.".into());
    }
    let (es, ef, ls, lf) = (get("early_start_date"), get("early_end_date"), get("late_start_date"), get("late_end_date"));
    let started = activity.status != "not_started";
    let finished = activity.status == "completed";
    let actual_start = activity.actual_start.clone().filter(|_| started);
    let actual_finish = activity.actual_finish.clone().filter(|_| finished);
    let current_start = if started { actual_start.clone() } else { es.clone() };
    let current_finish = if finished { actual_finish.clone() } else { ef.clone() };
    let original = s.state().baseline_assignments.get(&BaselineSlot::Project).and_then(|id| s.baseline(id).ok()).and_then(|b| {
        let owner = b.document.input.project.id.clone();
        b.calculation.as_ref().and_then(|c| values_of(c, &owner)).map(|v| {
            let g = |k: &str| v.get(k).filter(|x| !x.is_empty()).cloned();
            (g("early_start_date"), g("early_end_date"))
        })
    });
    if original.is_none() {
        notes.push("Original dates need a project baseline that holds a calculation; none is assigned or it has no row for this activity.".into());
    }
    let (os, of) = original.unwrap_or((None, None));
    let rows = vec![
        dates("Current", current_start.as_deref(), current_finish.as_deref()),
        dates("Original", os.as_deref(), of.as_deref()),
        dates("Actual", actual_start.as_deref(), actual_finish.as_deref()),
        dates("Remaining", es.as_deref().filter(|_| !finished), ef.as_deref().filter(|_| !finished)),
        dates("Calculated early", es.as_deref(), ef.as_deref()),
        dates("Calculated late", ls.as_deref(), lf.as_deref()),
    ];
    Ok(ActivitySummary { activity_id: activity_id.into(), units, cost, dates: rows, notes })
}

#[cfg(test)]
mod tests {
    use super::percent;
    #[test]
    fn percent_is_exact_and_truncated() {
        assert_eq!(percent("6", "7").as_deref(), Some("85.71"));
        assert_eq!(percent("0", "8").as_deref(), Some("0.00"));
        assert_eq!(percent("8", "8").as_deref(), Some("100.00"));
        assert_eq!(percent("1", "0"), None);
        assert_eq!(percent("0.5", "2").as_deref(), Some("25.00"));
    }
}
