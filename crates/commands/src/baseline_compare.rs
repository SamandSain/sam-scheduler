//! Read-only comparison of frozen and current CPM and planned labor inputs.
use crate::{Result, Session, current, json};
use sam_domain::{
    assignments::ResourceAssignment,
    baselines::{BaselineSlot, MatchMode},
    costs::{self, Money},
    schedule::Activity,
    workspace::{CalculatedSchedule, LocalResource, ProjectDocument, ResourceType},
};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Serialize)]
pub struct BaselineComparison {
    pub project_id: String,
    pub project_name: String,
    pub slot: BaselineSlot,
    pub baseline_id: Option<String>,
    pub baseline_name: String,
    pub baseline_revision: i64,
    pub current_revision: i64,
    pub current_dirty: bool,
    pub baseline_data_date: String,
    pub current_data_date: String,
    pub baseline_engine: Option<String>,
    pub current_engine: Option<String>,
    pub baseline_profile: Option<String>,
    pub current_profile: Option<String>,
    pub notices: Vec<String>,
    pub rows: Vec<BaselineComparisonRow>,
}
#[derive(Debug, Serialize)]
pub struct BaselineComparisonRow {
    pub activity_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_activity_id: Option<String>,
    pub baseline_name: Option<String>,
    pub current_name: Option<String>,
    pub presence: &'static str,
    pub baseline_status: Option<String>,
    pub current_status: Option<String>,
    /// Original input hours, independent of schedule and progress.
    pub baseline_planned_duration_hours: Option<sam_domain::schedule::Hours>,
    pub current_planned_duration_hours: Option<sam_domain::schedule::Hours>,
    pub planned_duration_delta_hours: Option<sam_domain::schedule::SignedHours>,
    pub baseline_planned_labor: Option<PlannedLabor>,
    pub current_planned_labor: Option<PlannedLabor>,
    pub planned_labor_units_delta_hours: Option<String>,
    pub planned_labor_cost_delta: Option<PlannedLaborCostDelta>,
    pub planned_labor_cost_delta_unavailable: Option<&'static str>,
    pub baseline: ComparisonValues,
    pub current: ComparisonValues,
    pub start_delta_elapsed_minutes: Option<i64>,
    pub finish_delta_elapsed_minutes: Option<i64>,
    pub total_float_delta_hours: Option<i64>,
    pub delta_unavailable: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PlannedLabor {
    pub units_hours: Option<String>,
    pub cost: Option<Money>,
    pub units_unavailable: Option<&'static str>,
    pub cost_unavailable: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct PlannedLaborCostDelta {
    pub currency: String,
    pub amount: String,
}

fn labor_assignments<'a>(
    activity: &Activity, resources: &HashMap<&str, &'a LocalResource>,
) -> Result<Vec<(ResourceAssignment, &'a LocalResource)>> {
    let mut seen = BTreeSet::new();
    let mut labor = Vec::new();
    for value in &activity.resources {
        let assignment = ResourceAssignment::read(value)?;
        let resource = resources.get(assignment.resource_id.as_str()).copied()
.ok_or("Resource assignment has no saved directory entry")?;
        if !seen.insert(assignment.resource_id.clone()) {
            return Err("Duplicate saved resource assignment".into());
        }
        if resource.resource_type == ResourceType::Labor {
            labor.push((assignment, resource));
        }
    }
    Ok(labor)
}

fn planned_labor(
    doc: &ProjectDocument, resources: &HashMap<&str, &LocalResource>, activity: &Activity,
) -> PlannedLabor {
    let unavailable = |reason| PlannedLabor {
        units_hours: None, cost: None, units_unavailable: Some(reason), cost_unavailable: Some(reason),
    };
    if doc.source_xer.is_some() {
        return unavailable("Retained XER resource assignments require reviewed admission.");
    }
    let Ok(assignments) = labor_assignments(activity, resources) else {
        return unavailable("Saved resource assignments are incomplete or unsupported.");
    };
    let units = assignments.iter().try_fold("0".to_string(), |total, (row, _)| {
        costs::sum(&total, &row.planned_units_hours)
    });
    let cost = planned_labor_cost(&assignments);
    PlannedLabor {
        units_unavailable: units.as_ref().err().map(|_| "Planned labor units exceed the exact decimal range."),
        cost_unavailable: cost.as_ref().err().copied(),
        units_hours: units.ok(),
        cost: cost.ok(),
    }
}

fn planned_labor_cost(assignments: &[(ResourceAssignment, &LocalResource)]) -> std::result::Result<Money, &'static str> {
    let mut total: Option<Money> = None;
    for (row, resource) in assignments {
        if !resource.dated_prices.is_empty() {
            return Err("Planned cost for dated labor rates is unavailable.");
        }
        let price = resource.flat_price_per_hour.as_ref().ok_or("Labor has no saved flat price.")?;
        price.validate().map_err(|_| "Saved labor price is invalid.")?;
        let cost = costs::product(&row.planned_units_hours, &price.amount)
.map_err(|_| "Planned labor cost exceeds the exact decimal range.")?;
        match &mut total {
            Some(money) if money.currency != price.currency => {
                return Err("Planned labor assignments use different currencies.");
            }
            Some(money) => {
                money.amount = costs::sum(&money.amount, &cost)
.map_err(|_| "Planned labor cost exceeds the exact decimal range.")?;
            }
            None => total = Some(Money { currency: price.currency.clone(), amount: cost }),
        }
    }
    total.ok_or("No labor assignments determine a cost currency.")
}

fn planned_labor_cost_delta(
    baseline: Option<&PlannedLabor>, current: Option<&PlannedLabor>,
) -> std::result::Result<PlannedLaborCostDelta, &'static str> {
    let (before, after) = baseline.and_then(|side| side.cost.as_ref())
.zip(current.and_then(|side| side.cost.as_ref()))
.ok_or("Both planned labor costs are required for a delta.")?;
    if before.currency != after.currency {
        return Err("Baseline and current labor costs use different currencies.");
    }
    let amount = costs::difference(&after.amount, &before.amount)
.map_err(|_| "Planned labor cost delta exceeds the exact decimal range.")?;
    Ok(PlannedLaborCostDelta { currency: before.currency.clone(), amount })
}
#[derive(Debug, Default, Serialize)]
pub struct ComparisonValues {
    pub remaining_start: Option<String>,
    pub remaining_finish: Option<String>,
    pub total_float_hours: Option<String>,
}
fn index<'a>(
    calc: Option<&'a CalculatedSchedule>,
    owner: &str,
) -> HashMap<&'a str, Option<&'a sam_domain::ActivityResult>> {
    let mut result = HashMap::new();
    for row in calc
.into_iter()
.flat_map(|c| &c.activities)
.filter(|r| r.key.project == owner)
    {
        result
.entry(row.key.activity.as_str())
.and_modify(|v| *v = None)
.or_insert(Some(row));
    }
    result
}
fn values(row: Option<&&sam_domain::ActivityResult>) -> ComparisonValues {
    let Some(row) = row else {
        return ComparisonValues::default();
    };
    let get = |key: &str| row.values.get(key).filter(|v| !v.is_empty()).cloned();
    ComparisonValues {
        remaining_start: get("early_start_date"),
        remaining_finish: get("early_end_date"),
        total_float_hours: get("total_float_hr_cnt"),
    }
}
fn delta(before: &Option<String>, after: &Option<String>) -> Option<i64> {
    let parse = |s: &str| {
        let d = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").ok()?;
        (d.format("%Y-%m-%d %H:%M").to_string() == s).then_some(d)
    };
    Some((parse(after.as_deref()?)? - parse(before.as_deref()?)?).num_minutes())
}
fn float_delta(before: &Option<String>, after: &Option<String>) -> Option<i64> {
    let parse = |s: &str| {
        let n: i64 = s.parse().ok()?;
        (n.to_string() == s).then_some(n)
    };
    parse(after.as_deref()?)?.checked_sub(parse(before.as_deref()?)?)
}
#[cfg(test)]
mod float_delta_tests {
    use super::float_delta;
    fn value(s: &str) -> Option<String> {
        Some(s.into())
    }
    #[test]
    fn exact_integer_and_overflow_guards() {
        assert_eq!(float_delta(&value("-3"), &value("5")), Some(8));
        assert_eq!(float_delta(&value("5"), &value("-3")), Some(-8));
        for s in ["01", "+1", "-0", "1.0", "", " 1"] {
            assert_eq!(float_delta(&value(s), &value("1")), None);
        }
        assert_eq!(
            float_delta(
                &value("-9223372036854775808"),
                &value("9223372036854775807")
),
            None
);
        assert_eq!(float_delta(&None, &value("0")), None);
    }
}
impl Session {
    /// Export exactly the same local comparison as the read-only view, without replacing files.
    pub fn export_baseline_comparison(
        &self,
        slot: BaselineSlot,
        path: &std::path::Path,
) -> Result<()> {
        crate::write_new(path, &json(&self.compare_baseline(slot)?)?)
    }

    pub fn compare_baseline(&self, slot: BaselineSlot) -> Result<BaselineComparison> {
        let id = self.state.baseline_assignments.get(&slot);
        let frozen = id.map(|id| self.baseline(id)).transpose()?;
        let live = self.document();
        let old = frozen.as_ref().map_or(live, |b| &b.document);
        let mut old_settings = old.settings.clone();
        if id.and_then(|id| self.state.baselines.get(id)).is_some_and(|capsule| {
            // A snapshot captured under another Project ID: restored from another project, converted from one, or
            // captured before this project's ID changed.
            let captured = Some(old.input.project.id.as_str());
            (capsule.inherited_from.as_deref().or(capsule.converted_from.as_deref()) == captured)
                || capsule.captured_as.as_deref() == captured
        })
            && old_settings.default_project == old.input.project.id
        {
            old_settings.default_project.clone_from(&live.input.project.id);
        }
        // A project leveled on the standard rules compares its leveled dates, as its baselines hold them.
        let dated_now = self.output_calculation()?;
        let new_calc = dated_now.as_ref().filter(|c| current(live, c).unwrap_or(false));
        let old_calc = frozen.as_ref().map_or(new_calc, |b| b.calculation.as_ref());
        let mut notices = vec!["Dates and total float use saved ordinary CPM. Float delta is current minus baseline in whole hours when comparable.".into()];
        if id.is_none() {
            notices.push("Current project selected: live self-view, not a frozen capture.".into());
        }
        if self.state.accepted_leveling.is_some() && self.compat_leveled_calculation()?.is_none() {
            notices.push(
                "Accepted leveling is excluded; paired current dates are ordinary CPM.".into(),
);
        }
        let compatible = match (old_calc, new_calc) {
            (None, _) if id.is_none() => {
                Some("Current project has no valid calculation; Schedule first")
            }
            (None, _) => Some("Baseline has no independent calculation"),
            (_, None) => Some("Current project has no valid calculation; Schedule first"),
            (Some(a), Some(b))
                if a.engine_source_sha256 != b.engine_source_sha256 || a.profile != b.profile =>
            {
                Some("Historical/current engine or profile differs")
            }
            _ if json(&old_settings)? != json(&live.settings)? => {
                Some("Historical/current scheduling settings differ")
            }
            _ if json(&old.input.calendar)? != json(&live.input.calendar)?
                || json(&old.input.additional_calendars)?
                    != json(&live.input.additional_calendars)? =>
            {
                Some("Historical/current calendars differ")
            }
            _ => None,
        };
        if let Some(reason) = compatible {
            notices.push(format!(
                "Date and total float deltas unavailable: {reason}. Paired values remain visible."
));
        }
        use crate::baseline_match::{Match, Matcher};
        let mode = if frozen.is_some() { self.baseline_match_mode() } else { MatchMode::ActivityId };
        let matcher = Matcher::new(live, old, mode);
        if mode == MatchMode::Guid {
            notices.push("Activities are paired by unique GUID. Missing and ambiguous GUIDs have no inferred match.".into());
        }
        let mut paired_baseline = BTreeSet::new();
        let mut ids = Vec::new();
        for activity in &live.input.activities {
            let current = activity.id.as_str();
            let baseline = match matcher.get(current) {
                Match::Matched(id) => {
                    paired_baseline.insert(id);
                    Some(id)
                }
                _ => None,
            };
            ids.push((current, baseline, Some(current)));
        }
        ids.extend(old.input.activities.iter().map(|a| a.id.as_str())
.filter(|id| !paired_baseline.contains(id)).map(|id| (id, Some(id), None)));
        ids.sort_unstable();
        let old_activities: HashMap<_, _> = old
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a))
.collect();
        let new_activities: HashMap<_, _> = live
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a))
.collect();
        let old_results = index(old_calc, &old.input.project.id);
        let new_results = index(new_calc, &live.input.project.id);
        // An imported project's planned labor is read on the assignments its file holds (resource_copy::view_detached),
        // on the project and on its frozen baseline.
        let (old_view, live_view) = (crate::resource_copy::view_detached(old), crate::resource_copy::view_detached(live));
        let old_resources: HashMap<_, _> = old_view.resource_directory.iter().map(|row| (row.id.as_str(), row)).collect();
        let live_resources: HashMap<_, _> = live_view.resource_directory.iter().map(|row| (row.id.as_str(), row)).collect();
        let old_view_activities: HashMap<_, _> = old_view.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
        let live_view_activities: HashMap<_, _> = live_view.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
        let mut rows = vec![];
        for (aid, old_id, new_id) in ids {
            let before = old_id.and_then(|id| old_activities.get(id));
            let after = new_id.and_then(|id| new_activities.get(id));
            let presence = match (before, after) {
                (Some(_), Some(_)) => "matched",
                (None, _) => "added",
                _ => "removed",
            };
            let a = if before.is_some() {
                values(old_id.and_then(|id| old_results.get(id)).and_then(Option::as_ref))
            } else {
                ComparisonValues::default()
            };
            let b = if after.is_some() {
                values(new_id.and_then(|id| new_results.get(id)).and_then(Option::as_ref))
            } else {
                ComparisonValues::default()
            };
            let reason = compatible.or_else(|| match (before, after) {
                (Some(a), Some(b))
                    if a.calendar != b.calendar
                        || a.activity_type != b.activity_type
                        || a.status != b.status =>
                {
                    Some("Activity calendar, type or status differs")
                }
                (Some(a), Some(b)) if a.status == "completed" || b.status == "completed" => {
                    Some("Remaining dates are not applicable to completed activities")
                }
                (Some(_), Some(_)) => None,
                _ => Some("No matching activity exists under the selected identity rule"),
            });
            let start = reason
.is_none()
.then(|| delta(&a.remaining_start, &b.remaining_start))
.flatten();
            let finish = reason
.is_none()
.then(|| delta(&a.remaining_finish, &b.remaining_finish))
.flatten();
            let baseline_duration = before.map(|a| a.duration_hours);
            let current_duration = after.map(|a| a.duration_hours);
            let duration_delta = baseline_duration
.zip(current_duration)
.and_then(|(old, new)| {
                    let delta = i64::from(new.minutes()) - i64::from(old.minutes());
                    i32::try_from(delta).ok().map(sam_domain::schedule::SignedHours::from_minutes)
                });
            let float = reason
.is_none()
.then(|| float_delta(&a.total_float_hours, &b.total_float_hours))
.flatten();
            let baseline_labor = before.map(|activity| planned_labor(&old_view, &old_resources, old_view_activities.get(activity.id.as_str()).copied().unwrap_or(*activity)));
            let current_labor = after.map(|activity| planned_labor(&live_view, &live_resources, live_view_activities.get(activity.id.as_str()).copied().unwrap_or(*activity)));
            let labor_units_delta = baseline_labor.as_ref().and_then(|side| side.units_hours.as_deref())
.zip(current_labor.as_ref().and_then(|side| side.units_hours.as_deref()))
.and_then(|(before, after)| costs::difference(after, before).ok());
            let labor_cost_delta = planned_labor_cost_delta(baseline_labor.as_ref(), current_labor.as_ref());
            rows.push(BaselineComparisonRow {
                activity_id: aid.into(),
                baseline_activity_id: old_id.filter(|id| *id != aid).map(str::to_owned),
                baseline_name: old_id.and_then(|id| old.activity_names.get(id).cloned()),
                current_name: new_id.and_then(|id| live.activity_names.get(id).cloned()),
                presence,
                baseline_status: before.map(|a| a.status.clone()),
                current_status: after.map(|a| a.status.clone()),
                baseline_planned_duration_hours: baseline_duration,
                current_planned_duration_hours: current_duration,
                planned_duration_delta_hours: duration_delta,
                baseline_planned_labor: baseline_labor,
                current_planned_labor: current_labor,
                planned_labor_units_delta_hours: labor_units_delta,
                planned_labor_cost_delta_unavailable: labor_cost_delta.as_ref().err().copied(),
                planned_labor_cost_delta: labor_cost_delta.ok(),
                baseline: a,
                current: b,
                start_delta_elapsed_minutes: start,
                finish_delta_elapsed_minutes: finish,
                total_float_delta_hours: float,
                delta_unavailable: if compatible.is_some() { None } else {
                    reason.map(str::to_owned).or_else(|| (start.is_none() || finish.is_none() || float.is_none())
.then(|| "Missing or unsupported result field; unavailable deltas remain null".into()))
                },
            });
        }
        Ok(BaselineComparison {
            project_id: live.input.project.id.clone(),
            project_name: live.name.clone(),
            slot,
            baseline_id: id.cloned(),
            baseline_name: frozen
.as_ref()
.map_or_else(|| "Current project (live)".into(), |b| b.name.clone()),
            baseline_revision: frozen
.as_ref()
.map_or(self.revision(), |b| b.source_revision),
            current_revision: self.revision(),
            current_dirty: self.dirty(),
            baseline_data_date: old.input.project.data_date.clone(),
            current_data_date: live.input.project.data_date.clone(),
            baseline_engine: old_calc.map(|c| c.engine_source_sha256.clone()),
            current_engine: new_calc.map(|c| c.engine_source_sha256.clone()),
            baseline_profile: old_calc.map(|c| c.profile.clone()),
            current_profile: new_calc.map(|c| c.profile.clone()),
            notices,
            rows,
        })
    }
}
