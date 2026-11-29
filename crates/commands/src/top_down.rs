//! Top-down estimation commands (CONTROLS-015): estimation weights, saved estimates and applying
//! a spread to activity assignments. The pure spreads are `sam_domain::top_down::plan` (SAM's
//! per-resource estimate) and `sam_domain::top_down::plan_estimate` (the standard Top Down Estimation window:
//! Apply, Save As and the Estimation History).
use crate::{Result, assignments, identity, require_resource_directory_edit};
use sam_domain::{
    assignments::{AssignmentKind, ResourceAssignment},
    top_down::{self, Estimate, Op, Row, SavedEstimate, Store},
    workspace::ProjectDocument,
};

/// What `apply_rows` did, for the report line the desktop shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub updated: usize,
    pub created: usize,
    pub skipped: Vec<top_down::Skip>,
}

fn require_local(doc: &ProjectDocument) -> Result<()> {
    if doc.source_xer.is_some() {
        return Err("Top-down estimation accepts local documents only; retained source schedule is unchanged".into());
    }
    Ok(())
}

pub fn apply(doc: &mut ProjectDocument, op: Op) -> Result<()> {
    require_local(doc)?;
    let mut store = top_down::read(doc)?;
    match op {
        Op::SetWbsWeight { id, weight } => {
            if !doc.input.wbs.iter().any(|n| n.id == id) {
                return Err("Unknown WBS element".into());
            }
            set_weight(&mut store.wbs_weights, id, weight)?;
        }
        Op::SetActivityWeight { id, weight } => {
            if !doc.input.activities.iter().any(|a| a.id == id) {
                return Err("Unknown activity".into());
            }
            set_weight(&mut store.activity_weights, id, weight)?;
        }
        Op::SaveEstimate { id, name, scope_wbs, lines, replace } => {
            identity(&id)?;
            if name.trim().is_empty() || name.len() > 120 {
                return Err("An estimate needs a name of at most 120 characters".into());
            }
            let rows = top_down::plan(doc, &scope_wbs, &lines)?.rows;
            let index = store.estimates.iter().position(|e| e.id.eq_ignore_ascii_case(&id));
            if index.is_some() != replace {
                return Err("Choose a new estimate ID or explicitly replace an existing estimate".into());
            }
            let estimate = Estimate { id, name, scope_wbs, lines, rows };
            match index {
                Some(i) => store.estimates[i] = estimate,
                None => store.estimates.push(estimate),
            }
        }
        Op::RemoveEstimate { id } => {
            let before = store.estimates.len();
            store.estimates.retain(|e| !e.id.eq_ignore_ascii_case(&id));
            if store.estimates.len() == before {
                return Err("Unknown estimate".into());
            }
        }
        Op::Apply { scope_wbs, lines } => {
            let plan = top_down::plan(doc, &scope_wbs, &lines)?;
            apply_rows(doc, &plan.rows)?;
            return Ok(());
        }
        Op::ApplySaved { id } => {
            let estimate = store
.estimates
.iter()
.find(|e| e.id.eq_ignore_ascii_case(&id))
.ok_or("Unknown estimate")?;
            top_down::check_lines(doc, &estimate.scope_wbs, &estimate.lines)?;
            let rows = estimate.rows.clone();
            apply_rows(doc, &rows)?;
            return Ok(());
        }
        Op::ApplyEstimate { input } => {
            let plan = top_down::plan_estimate(doc, &input)?;
            apply_rows(doc, &plan.rows)?;
            return Ok(());
        }
        Op::SaveEstimateAs { name, notes, input, date } => {
            top_down::check_saved_text(&name, &notes)?;
            sam_domain::wbs_details::valid_date(&date)?;
            let total_activities = top_down::summary(doc, &input)?.total_activities;
            top_down::check_input(doc, &input)?;
            let id = next_history_id(&store);
            store.history.push(SavedEstimate { id, name: name.trim().to_owned(), notes, input, total_activities, date, applied: false });
        }
        Op::ApplyHistory { id, date } => {
            sam_domain::wbs_details::valid_date(&date)?;
            let index = store.history.iter().position(|h| h.id.eq_ignore_ascii_case(&id)).ok_or("Unknown saved estimate")?;
            let input = store.history[index].input.clone();
            let total_activities = top_down::summary(doc, &input)?.total_activities;
            let plan = top_down::plan_estimate(doc, &input)?;
            apply_rows(doc, &plan.rows)?;
            let entry = &mut store.history[index];
            entry.applied = true;
            entry.date = date;
            entry.total_activities = total_activities;
        }
        Op::RemoveHistory { id } => {
            let before = store.history.len();
            store.history.retain(|h| !h.id.eq_ignore_ascii_case(&id));
            if store.history.len() == before {
                return Err("Unknown saved estimate".into());
            }
        }
    }
    top_down::write(doc, &store)?;
    top_down::validate(doc)
}

/// The next Estimation History key: one more than the largest numeric key (1 for the first).
fn next_history_id(store: &Store) -> String {
    let last = store.history.iter().filter_map(|h| h.id.parse::<u64>().ok()).max().unwrap_or(0);
    (last + 1).to_string()
}

fn set_weight(map: &mut std::collections::BTreeMap<String, String>, id: String, weight: Option<String>) -> Result<()> {
    match weight {
        None => {
            map.remove(&id);
        }
        Some(w) => {
            top_down::parse_weight(&w)?;
            if w == top_down::DEFAULT_WEIGHT {
                map.remove(&id);
            } else {
                map.insert(id, w);
            }
        }
    }
    Ok(())
}

/// The activities a saved estimate or a plan would change, with what each would do, without
/// writing anything. Same decisions as `apply_rows`.
pub fn preview_rows(doc: &ProjectDocument, rows: &[Row]) -> Result<Applied> {
    let mut copy = doc.clone();
    apply_rows(&mut copy, rows)
}

/// Write the rows to the activities' local hour assignments: Remaining units of a not-started
/// activity and its Planned units are set to the row's units; an in-progress activity gets
/// Remaining units only. An assignment is created when the activity has none for the resource.
/// Completed activities are skipped (also if they completed after a saved estimate); expenses are
/// never touched. Nothing is written if the result fails the assignment checks.
pub fn apply_rows(doc: &mut ProjectDocument, rows: &[Row]) -> Result<Applied> {
    require_local(doc)?;
    require_resource_directory_edit(doc)?;
    let mut applied = Applied::default();
    let backup = doc.input.activities.clone();
    let mut skipped: std::collections::BTreeMap<String, String> = Default::default();
    // (updated, created) per activity, so a later skip drops what that activity already got.
    let mut counts: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    macro_rules! skip {
        ($index:expr, $id:expr, $reason:expr) => {{
            doc.input.activities[$index] = backup[$index].clone();
            counts.remove($id);
            skipped.insert($id.clone(), $reason.into());
            continue;
        }};
    }
    for row in rows {
        top_down::parse_units(&row.units_hours)?;
        let Some(index) = doc.input.activities.iter().position(|a| a.id == row.activity_id) else {
            skipped.entry(row.activity_id.clone()).or_insert_with(|| "Activity no longer exists".into());
            continue;
        };
        if skipped.contains_key(&row.activity_id) {
            continue;
        }
        let activity = &mut doc.input.activities[index];
        if let Err(reason) = top_down::takes_units(activity) {
            skip!(index, &row.activity_id, reason);
        }
        if activity.resources.iter().any(|v| !ResourceAssignment::recognized(v)) {
            skip!(index, &row.activity_id, "Has an assignment SAM cannot edit");
        }
        let progressed = activity.status == "in_progress";
        let position = activity.resources.iter().position(|v| {
            v.get("resource_id").and_then(serde_json::Value::as_str) == Some(row.resource_id.as_str())
        });
        match position {
            Some(i) => {
                let mut existing = ResourceAssignment::read(&activity.resources[i])?;
                if existing.distribution.is_some() {
                    skip!(index, &row.activity_id, "Assignment has a distribution; clear it first");
                }
                existing.remaining_units_hours = row.units_hours.clone();
                if !progressed {
                    existing.planned_units_hours = row.units_hours.clone();
                }
                activity.resources[i] = serde_json::to_value(existing).map_err(|e| e.to_string())?;
                counts.entry(row.activity_id.clone()).or_default().0 += 1;
            }
            None => {
                if progressed && activity.remaining_duration_hours.is_none() {
                    skip!(index, &row.activity_id, "In progress without a Remaining Duration");
                }
                let created = ResourceAssignment {
                    distribution: None,
                    pricing: None,
                    overtime_factor: None,
                    actual_overtime_units_hours: None,
                    kind: AssignmentKind::LocalHours,
                    actual_cost: None,
                    planned_cost: None,
                    resource_id: row.resource_id.clone(),
                    planned_units_hours: row.units_hours.clone(),
                    remaining_units_hours: row.units_hours.clone(),
                    actual_units_hours: progressed.then(|| "0.00".to_string()),
                    fixed_units_per_hour: None,
                    primary: false,
                    drives_activity: true,
                    actual_start: None,
                    actual_finish: None,
                    remaining_units_per_hour: None,
                    planned_duration_hours: None,
                    remaining_duration_hours: None,
                    lag_hours: None,
                    planned_start: None,
                    planned_finish: None,
                };
                activity.resources.push(serde_json::to_value(created).map_err(|e| e.to_string())?);
                counts.entry(row.activity_id.clone()).or_default().1 += 1;
            }
        }
    }
    if let Err(e) = assignments::validate(doc) {
        doc.input.activities = backup;
        return Err(e);
    }
    applied.updated = counts.values().map(|c| c.0).sum();
    applied.created = counts.values().map(|c| c.1).sum();
    applied.skipped = skipped.into_iter().map(|(activity_id, reason)| top_down::Skip { activity_id, reason }).collect();
    Ok(applied)
}

/// What the standard Apply (window or Estimation History) would write, for the report line and the Apply question; writes
/// nothing. None for an operation that writes no assignment.
pub fn preview_op(doc: &ProjectDocument, op: &Op) -> Result<Option<Applied>> {
    let rows = match op {
        Op::Apply { scope_wbs, lines } => top_down::plan(doc, scope_wbs, lines)?.rows,
        Op::ApplySaved { id } => {
            let store = top_down::read(doc)?;
            store.estimates.iter().find(|e| e.id.eq_ignore_ascii_case(id)).ok_or("Unknown estimate")?.rows.clone()
        }
        Op::ApplyEstimate { input } => top_down::plan_estimate(doc, input)?.rows,
        Op::ApplyHistory { id, .. } => {
            let store = top_down::read(doc)?;
            let saved = store.history.iter().find(|h| h.id.eq_ignore_ascii_case(id)).ok_or("Unknown saved estimate")?;
            top_down::plan_estimate(doc, &saved.input)?.rows
        }
        _ => return Ok(None),
    };
    preview_rows(doc, &rows).map(Some)
}

/// The stored weights and estimates, for display.
pub fn store(doc: &ProjectDocument) -> Result<Store> {
    top_down::read(doc)
}

/// Units and costs before and after an estimate, at one level (the cost compare view of CONTROLS-015: "compare
/// units and costs at affected WBS or activity levels").
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Level {
    Wbs,
    Activity,
}

/// One WBS element or activity and one resource: Remaining units (hours, two decimals) and Remaining cost, each
/// before and after Apply. A cost is a list because a project can hold more than one currency; it is empty when
/// costs could not be read (see `Compare::cost_note`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CompareLine {
    pub level: Level,
    pub id: String,
    pub resource_id: String,
    pub units_before: String,
    pub units_after: String,
    pub cost_before: Vec<sam_domain::dated_costs::ExactMoney>,
    pub cost_after: Vec<sam_domain::dated_costs::ExactMoney>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Compare {
    pub lines: Vec<CompareLine>,
    /// Why costs are missing, when the project's costs cannot be calculated; units are still compared.
    pub cost_note: Option<String>,
    /// Activities the apply would skip (they are not in the lines).
    pub skipped: Vec<top_down::Skip>,
}

type Costs = std::collections::BTreeMap<(String, String), sam_domain::dated_costs::ExactMoney>;

fn remaining_costs(doc: &ProjectDocument) -> Result<Costs> {
    Ok(crate::costs::dated_costs(doc)?
.assignments
.into_iter()
.filter_map(|a| a.remaining.map(|m| ((a.activity_id, a.resource_id), m)))
.collect())
}

fn remaining_cents(doc: &ProjectDocument, activity: &str, resource: &str) -> u128 {
    doc.input
.activities
.iter()
.find(|a| a.id == activity)
.and_then(|a| {
            a.resources.iter().find(|v| v.get("resource_id").and_then(serde_json::Value::as_str) == Some(resource))
        })
.and_then(|v| v.get("remaining_units_hours").and_then(serde_json::Value::as_str))
.and_then(|t| top_down::parse_units(t).ok())
.unwrap_or(0)
}

/// Sum amounts per currency; exact (reduced fraction text), in currency order.
fn total(amounts: &[&sam_domain::dated_costs::ExactMoney]) -> Result<Vec<sam_domain::dated_costs::ExactMoney>> {
    let mut by: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    for m in amounts {
        by.entry(m.currency.as_str()).or_default().push(m.amount.clone());
    }
    by.into_iter()
.map(|(currency, values)| {
            Ok(sam_domain::dated_costs::ExactMoney { currency: currency.into(), amount: sam_engine::sum_exact_cost_amounts(&values)? })
        })
.collect()
}

/// The compare view for a spread: what Apply would do to each affected activity and, rolled up, to each WBS
/// element above it, before and after, in Remaining units and Remaining cost. Reads the document and writes
/// nothing. Costs come from the dated cost calculation of the project (before and after); when it cannot run the
/// units are still compared and `cost_note` says why.
pub fn compare(doc: &ProjectDocument, rows: &[Row]) -> Result<Compare> {
    let mut after = doc.clone();
    let applied = apply_rows(&mut after, rows)?;
    let skipped: std::collections::BTreeSet<&str> = applied.skipped.iter().map(|s| s.activity_id.as_str()).collect();
    let costs = remaining_costs(doc).and_then(|b| remaining_costs(&after).map(|a| (b, a)));
    let (before_costs, after_costs, cost_note) = match costs {
        Ok((b, a)) => (b, a, None),
        Err(e) => (Costs::new(), Costs::new(), Some(format!("Costs are not compared: {e}"))),
    };
    // (activity, resource) pairs the rows reach, in the document's activity order.
    let mut pairs: Vec<(String, String)> = Vec::new();
    for a in &doc.input.activities {
        for r in rows.iter().filter(|r| r.activity_id == a.id && !skipped.contains(a.id.as_str())) {
            if !pairs.iter().any(|(x, y)| *x == r.activity_id && *y == r.resource_id) {
                pairs.push((r.activity_id.clone(), r.resource_id.clone()));
            }
        }
    }
    let wbs_of = |id: &str| doc.input.activities.iter().find(|a| a.id == id).map(|a| a.wbs.clone()).unwrap_or_default();
    let mut out = Compare { lines: Vec::new(), cost_note, skipped: applied.skipped };
    // Activity lines.
    let mut activity_lines = Vec::new();
    for (activity, resource) in &pairs {
        let key = (activity.clone(), resource.clone());
        activity_lines.push(CompareLine {
            level: Level::Activity,
            id: activity.clone(),
            resource_id: resource.clone(),
            units_before: top_down::format_units(remaining_cents(doc, activity, resource)),
            units_after: top_down::format_units(remaining_cents(&after, activity, resource)),
            cost_before: before_costs.get(&key).cloned().into_iter().collect(),
            cost_after: after_costs.get(&key).cloned().into_iter().collect(),
        });
    }
    // WBS lines: every element with an affected activity at or below it, in the WBS list's order.
    let ancestors = |start: &str| -> Vec<String> {
        let mut chain = Vec::new();
        let mut at = Some(start.to_string());
        while let Some(id) = at {
            if chain.contains(&id) {
                break;
            }
            at = doc.input.wbs.iter().find(|n| n.id == id).and_then(|n| n.parent.clone());
            chain.push(id);
        }
        chain
    };
    for node in &doc.input.wbs {
        let mut resources: Vec<&str> = Vec::new();
        for (activity, resource) in &pairs {
            if ancestors(&wbs_of(activity)).iter().any(|w| *w == node.id) && !resources.contains(&resource.as_str()) {
                resources.push(resource.as_str());
            }
        }
        for resource in resources {
            let members: Vec<&(String, String)> =
                pairs.iter().filter(|(a, r)| r == resource && ancestors(&wbs_of(a)).iter().any(|w| *w == node.id)).collect();
            let sum = |d: &ProjectDocument| members.iter().map(|(a, r)| remaining_cents(d, a, r)).sum::<u128>();
            let money = |map: &Costs| -> Result<Vec<sam_domain::dated_costs::ExactMoney>> {
                total(&members.iter().filter_map(|k| map.get(&((**k).0.clone(), (**k).1.clone()))).collect::<Vec<_>>())
            };
            out.lines.push(CompareLine {
                level: Level::Wbs,
                id: node.id.clone(),
                resource_id: resource.to_string(),
                units_before: top_down::format_units(sum(doc)),
                units_after: top_down::format_units(sum(&after)),
                cost_before: money(&before_costs)?,
                cost_after: money(&after_costs)?,
            });
        }
    }
    out.lines.extend(activity_lines);
    Ok(out)
}

/// The compare view for the operation, when it applies units (Apply or Apply Saved); None for other operations.
pub fn compare_op(doc: &ProjectDocument, op: &Op) -> Result<Option<Compare>> {
    match op {
        Op::Apply { scope_wbs, lines } => compare(doc, &top_down::plan(doc, scope_wbs, lines)?.rows).map(Some),
        Op::ApplySaved { id } => {
            let store = top_down::read(doc)?;
            let estimate = store.estimates.iter().find(|e| e.id.eq_ignore_ascii_case(id)).ok_or("Unknown estimate")?;
            compare(doc, &estimate.rows).map(Some)
        }
        Op::ApplyEstimate { input } => compare(doc, &top_down::plan_estimate(doc, input)?.rows).map(Some),
        Op::ApplyHistory { id, .. } => {
            let store = top_down::read(doc)?;
            let saved = store.history.iter().find(|h| h.id.eq_ignore_ascii_case(id)).ok_or("Unknown saved estimate")?;
            compare(doc, &top_down::plan_estimate(doc, &saved.input)?.rows).map(Some)
        }
        _ => Ok(None),
    }
}
