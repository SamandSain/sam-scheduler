//! Reviewed thresholds: definitions, checks that generate ordinary project issues with
//! exact provenance, and durable undo of the newest check or removal. Shared by SQLite
//! and Axum/PostgreSQL through Request, stage, preview and report.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::{
    baselines::BaselineSlot,
    project_issues::{self as issues, IssueStatus, ProjectIssue},
    thresholds::{self as th, Check, Evaluated, Frac, Generated, Parameter, Positioned, Record, Removal, Reported, Status, Threshold, Unit, Window},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveThreshold { threshold: Threshold, replace: bool },
    RemoveThreshold { id: String },
    CheckThresholds {
        #[serde(default)]
        window: Option<Window>,
    },
    UndoLatest,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub thresholds_report: Value,
    pub preview_sha256: String,
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one threshold change; use thresholds-report for a read-only view".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before threshold editing".into());
    }
    for change in &r.changes {
        s.execute_reviewed(match change.clone() {
            Change::SaveThreshold { threshold, replace } => Command::SaveThreshold { threshold, replace },
            Change::RemoveThreshold { id } => Command::RemoveThreshold { id },
            Change::CheckThresholds { window } => Command::CheckThresholds { window },
            Change::UndoLatest => Command::UndoThresholds,
        })?;
    }
    Ok(s)
}

fn issue_records(doc: &ProjectDocument) -> HashMap<String, Value> {
    doc.project_issues
.iter()
.filter_map(|r| r.get("id").and_then(Value::as_str).map(|id| (id.to_owned(), r.clone())))
.collect()
}

/// Read-only view of definitions, history and every generated issue with its provenance.
/// `newest` lists the newest check or removal with the issues it generated or removed.
pub fn report(s: &Session) -> Result<Value> {
    // An imported project's thresholds are read as the file types them.
    let typed = crate::adopt::typed_view(s.document());
    let doc = &*typed;
    let records = match th::edit_document(doc) {
        Ok(records) => records,
        Err(error) => return Ok(json!({"scope": th::SCOPE, "unavailable": error, "records_retained": doc.thresholds.len()})),
    };
    let issues = issue_records(doc);
    let mut thresholds = vec![];
    let mut history = vec![];
    let mut generated = vec![];
    for (record, value) in records.iter().zip(&doc.thresholds) {
        match record {
            Record::Threshold(t) => thresholds.push(json!({"threshold": value, "threshold_sha256": th::threshold_sha256(t)?})),
            Record::Check(_) | Record::Removal(_) => history.push(value.clone()),
            Record::Generated(g) => {
                let issue = issues.get(&g.issue_id).cloned().unwrap_or(Value::Null);
                let unchanged = issue.is_object() && th::issue_sha256(&issue)? == g.issue_sha256 && g.links_unchanged(&issue);
                generated.push(json!({"provenance": value, "issue": issue, "unchanged_since_generation": unchanged}));
            }
        }
    }
    let newest = records.iter().zip(&doc.thresholds).filter(|(r, _)| r.sequence().is_some()).max_by_key(|(r, _)| r.sequence());
    let newest = newest.map(|(record, value)| {
        let rows: Vec<Value> = match record {
            Record::Check(c) => generated.iter().filter(|row| row["provenance"]["check"] == json!(c.sequence)).cloned().collect(),
            _ => vec![],
        };
        json!({"record": value, "generated": rows})
    });
    Ok(json!({"scope": th::SCOPE, "thresholds": thresholds, "history": history, "generated": generated, "newest": newest}))
}

pub fn preview(s: &Session) -> Result<Preview> {
    let thresholds_report = report(s)?;
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &thresholds_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, thresholds_report, preview_sha256 })
}

pub fn save(doc: &mut ProjectDocument, threshold: Threshold, replace: bool) -> Result<()> {
    let records = th::edit_document(doc)?;
    threshold.validate()?;
    let index = records.iter().position(|r| matches!(r, Record::Threshold(t) if t.id.eq_ignore_ascii_case(&threshold.id)));
    if index.is_some() != replace {
        return Err("Choose a new threshold ID or explicitly replace an existing threshold".into());
    }
    if let Some(i) = index {
        if !matches!(&records[i], Record::Threshold(t) if t.id == threshold.id) {
            return Err("Replace a threshold using its exact ID".into());
        }
    }
    let value = th::write_record(&Record::Threshold(threshold))?;
    match index {
        Some(i) => doc.thresholds[i] = value,
        None => doc.thresholds.push(value),
    }
    th::validate_document(doc)
}

/// Remove a threshold with its generated issues and their provenance, keeping all three
/// exactly in a durable removal record for Undo.
pub fn remove(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    let records = th::edit_document(doc)?;
    issues::edit_document(doc)?;
    let threshold = records
.iter()
.find_map(|r| match r { Record::Threshold(t) if t.id.eq_ignore_ascii_case(id) => Some(t.id.clone()), _ => None })
.ok_or("Unknown threshold")?;
    let sequence = th::next_sequence(&records);
    let (mut kept, mut moved) = (vec![], vec![]);
    let mut issue_ids = BTreeSet::new();
    for (position, (record, value)) in records.iter().zip(&doc.thresholds).enumerate() {
        let take = match record {
            Record::Threshold(t) => t.id == threshold,
            Record::Generated(g) => {
                let take = g.threshold_id == threshold;
                if take { issue_ids.insert(g.issue_id.clone()); }
                take
            }
            _ => false,
        };
        if take { moved.push(Positioned { position, record: value.clone() }); } else { kept.push(value.clone()); }
    }
    let (mut kept_issues, mut removed_issues) = (vec![], vec![]);
    for (position, value) in doc.project_issues.iter().enumerate() {
        if value.get("id").and_then(Value::as_str).is_some_and(|id| issue_ids.contains(id)) {
            removed_issues.push(Positioned { position, record: value.clone() });
        } else {
            kept_issues.push(value.clone());
        }
    }
    if removed_issues.len() != issue_ids.len() {
        return Err("Threshold issue provenance does not match the project issues; nothing removed".into());
    }
    kept.push(th::write_record(&Record::Removal(Removal { sequence, threshold_id: threshold, records: moved, issues: removed_issues, deleted_activity: None }))?);
    doc.thresholds = kept;
    doc.project_issues = kept_issues;
    th::prune_history(doc);
    th::validate_document(doc)?;
    issues::validate_document(doc)
}

fn insert_positioned(target: &mut Vec<Value>, mut rows: Vec<Positioned>) {
    rows.sort_by_key(|row| row.position);
    for row in rows {
        let at = row.position.min(target.len());
        target.insert(at, row.record);
    }
}

/// Undo the newest durable check or removal. A check's issues must be unchanged since
/// generation; a removal must not clash with IDs added since, and no activity its held
/// records name may have been deleted since. Otherwise nothing changes.
pub fn undo(doc: &mut ProjectDocument) -> Result<()> {
    let records = th::edit_document(doc)?;
    issues::edit_document(doc)?;
    let (index, newest) = records
.iter()
.enumerate()
.filter(|(_, r)| r.sequence().is_some())
.max_by_key(|(_, r)| r.sequence())
.ok_or("No threshold check or removal to undo")?;
    match newest.clone() {
        Record::Check(check) => {
            let issues_now = issue_records(doc);
            let mut remove_issues = BTreeSet::new();
            for record in &records {
                let Record::Generated(g) = record else { continue };
                if g.check != check.sequence { continue; }
                let issue = issues_now.get(&g.issue_id).ok_or_else(|| format!("Issue {} from threshold check {} is missing; undo refused and nothing changed", g.issue_id, check.sequence))?;
                if th::issue_sha256(issue)? != g.issue_sha256 || !g.links_unchanged(issue) {
                    return Err(format!("Issue {} changed after threshold check {}; undo refused and nothing changed", g.issue_id, check.sequence));
                }
                remove_issues.insert(g.issue_id.clone());
            }
            let keep: Vec<Value> = records
.iter()
.zip(&doc.thresholds)
.enumerate()
.filter(|(i, (r, _))| *i != index && !matches!(r, Record::Generated(g) if g.check == check.sequence))
.map(|(_, (_, v))| v.clone())
.collect();
            doc.thresholds = keep;
            doc.project_issues.retain(|v| !v.get("id").and_then(Value::as_str).is_some_and(|id| remove_issues.contains(id)));
        }
        Record::Removal(removal) => {
            if let Some(activity) = &removal.deleted_activity {
                return Err(format!("Activity {activity}, named by threshold removal {} of {}, was deleted; undo refused and nothing changed", removal.sequence, removal.threshold_id));
            }
            let existing: BTreeSet<String> = records.iter().filter_map(|r| match r { Record::Threshold(t) => Some(t.id.to_ascii_lowercase()), _ => None }).collect();
            if existing.contains(&removal.threshold_id.to_ascii_lowercase()) {
                return Err(format!("Threshold {} exists again; undo refused and nothing changed", removal.threshold_id));
            }
            let issue_ids: BTreeSet<String> = issue_records(doc).keys().map(|id| id.to_ascii_lowercase()).collect();
            for row in &removal.issues {
                let id = row.record.get("id").and_then(Value::as_str).unwrap_or_default();
                if issue_ids.contains(&id.to_ascii_lowercase()) {
                    return Err(format!("Issue {id} exists again; undo refused and nothing changed"));
                }
            }
            doc.thresholds.remove(index);
            insert_positioned(&mut doc.thresholds, removal.records);
            insert_positioned(&mut doc.project_issues, removal.issues);
        }
        _ => unreachable!("only history records carry a sequence"),
    }
    issues::validate_document(doc)?;
    th::validate_document(doc)
}

/// A check computed from the saved calculation before it is applied as one Session step.
#[derive(Clone, Debug)]
pub struct CheckPlan {
    issues: Vec<ProjectIssue>,
    records: Vec<Value>,
    /// (issue ID, threshold ID): a generated issue takes its threshold's responsible manager (STRUCTURE-004).
    managers: Vec<(String, String)>,
}

pub(crate) fn apply_check(doc: &mut ProjectDocument, plan: CheckPlan) -> Result<()> {
    for issue in plan.issues {
        crate::project_issues::save(doc, issue, false)?;
    }
    if let Some(record) = doc.project_record.as_mut() {
        for (issue, threshold) in plan.managers {
            if let Some(manager) = record.responsible_managers.get(&format!("threshold:{threshold}")).cloned() {
                record.responsible_managers.insert(format!("issue:{issue}"), manager);
            }
        }
    }
    doc.thresholds.extend(plan.records);
    th::prune_history(doc);
    th::validate_document(doc)
}

fn subtree(doc: &ProjectDocument, root: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::from([root.to_owned()]);
    loop {
        let before = found.len();
        for w in &doc.input.wbs {
            if w.parent.as_ref().is_some_and(|p| found.contains(p)) {
                found.insert(w.id.clone());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// One activity's saved-input amounts for the cost parameters. Money amounts carry their currency;
/// a parameter combining two amounts of different currencies has no value.
#[derive(Clone, Default)]
struct CostRow {
    budget: Option<(String, Frac)>,
    planned: Option<(String, Frac)>,
    earned: Option<(String, Frac)>,
    actual: Option<(String, Frac)>,
    cost_variance: Option<(String, Frac)>,
    schedule_variance: Option<(String, Frac)>,
    variance_at_completion: Option<(String, Frac)>,
    cpi: Option<Frac>,
    spi: Option<Frac>,
}

fn amount(m: &Option<sam_domain::dated_costs::ExactMoney>) -> Option<(String, Frac)> {
    m.as_ref().and_then(|m| Frac::parse_exact(&m.amount).map(|f| (m.currency.clone(), f)))
}

fn same_currency<'a>(a: &'a Option<(String, Frac)>, b: &'a Option<(String, Frac)>) -> Option<(&'a str, Frac, Frac)> {
    match (a, b) {
        (Some((ca, fa)), Some((cb, fb))) if ca == cb => Some((ca.as_str(), *fa, *fb)),
        _ => None,
    }
}

impl CostRow {
    /// The value of a cost parameter and its currency (money parameters only), or None when an
    /// input is unknown, a divisor is zero or two amounts are in different currencies.
    fn value(&self, parameter: Parameter) -> Option<(Frac, Option<String>)> {
        let money = |v: &Option<(String, Frac)>| v.as_ref().map(|(c, f)| (*f, Some(c.clone())));
        let ratio = |n: &Option<(String, Frac)>, d: &Option<(String, Frac)>| {
            let (_, n, d) = same_currency(n, d)?;
            if d.n == 0 { None } else { n.over(d).map(|f| (f, None)) }
        };
        match parameter {
            Parameter::AccountingVariance => {
                let (c, planned, actual) = same_currency(&self.planned, &self.actual)?;
                planned.minus(actual).map(|f| (f, Some(c.to_owned())))
            }
            Parameter::CostVariance => money(&self.cost_variance),
            Parameter::ScheduleVariance => money(&self.schedule_variance),
            Parameter::VarianceAtCompletion => money(&self.variance_at_completion),
            Parameter::CostPercentOfPlanned => {
                let (_, actual, budget) = same_currency(&self.actual, &self.budget)?;
                if budget.n == 0 { None } else { actual.over(budget)?.times(100).map(|f| (f, None)) }
            }
            Parameter::CostPerformanceIndex => self.cpi.map(|f| (f, None)),
            Parameter::CostVarianceIndex => ratio(&self.cost_variance, &self.earned),
            Parameter::SchedulePerformanceIndex => self.spi.map(|f| (f, None)),
            Parameter::ScheduleVarianceIndex => ratio(&self.schedule_variance, &self.planned),
            _ => None,
        }
    }
}

/// What one activity contributes to a parameter: its dates, its own value and the inputs a WBS
/// roll-up combines.
struct Probe<'a> {
    start: Option<String>,
    finish: Option<String>,
    found: Option<Frac>,
    currency: Option<String>,
    baseline_date: Option<String>,
    /// Actual and original duration in minutes, for Duration % of Original.
    duration: Option<(i128, i128)>,
    cost: Option<&'a CostRow>,
}

/// One thing a threshold judges: an activity, or a WBS element rolled up over its activities.
struct Subject {
    activity: Option<String>,
    wbs: Option<String>,
    start: Option<String>,
    finish: Option<String>,
    found: Option<Frac>,
    currency: Option<String>,
    baseline_date: Option<String>,
}

/// Actual duration (working time from Actual Start to Actual Finish, or to the data date while in
/// progress, on the activity's calendar) and original duration, both in minutes, for every started
/// activity with a nonzero original duration. An activity whose dates or calendar the engine cannot
/// count is left out and so has no value.
fn actual_and_original_minutes(doc: &ProjectDocument) -> HashMap<String, (i128, i128)> {
    let mut by_calendar: BTreeMap<&str, Vec<(&sam_domain::schedule::Activity, (String, String))>> = BTreeMap::new();
    for a in &doc.input.activities {
        let (Some(start), true) = (&a.actual_start, a.duration_hours.minutes() > 0) else { continue };
        let end = a.actual_finish.clone().unwrap_or_else(|| doc.input.project.data_date.clone());
        by_calendar.entry(a.calendar.as_str()).or_default().push((a, (start.clone(), end)));
    }
    let mut found = HashMap::new();
    for (calendar, members) in by_calendar {
        let Some(calendar) = doc.input.calendar_by_id(calendar) else { continue };
        let pairs: Vec<(String, String)> = members.iter().map(|(_, p)| p.clone()).collect();
        let Ok(hours) = sam_engine::working_hours_between_each(calendar, &pairs) else { continue };
        for ((a, _), hours) in members.iter().zip(hours) {
            if let Ok(hours) = hours {
                // An end before the start (a data date earlier than the actual start) is no time worked.
                found.insert(a.id.clone(), (i128::from(hours.max(0)) * 60, i128::from(a.duration_hours.minutes())));
            }
        }
    }
    found
}

fn sum_amount(rows: &[&CostRow], pick: fn(&CostRow) -> &Option<(String, Frac)>) -> Option<(String, Frac)> {
    let mut total: Option<(String, Frac)> = None;
    for row in rows {
        let (currency, value) = pick(row).as_ref()?;
        total = match total {
            None => Some((currency.clone(), *value)),
            Some((c, sum)) if &c == currency => Some((c, sum.plus(*value)?)),
            Some(_) => return None,
        };
    }
    total
}

/// A WBS element's value: the lowest float or variance beneath it; total actual over total original
/// duration; or the cost parameter of the summed amounts. An amount unknown or in another currency for
/// any activity with cost rows beneath the element leaves the element without a value, never zero.
fn roll_up(parameter: Parameter, probes: &[Probe<'_>]) -> (Option<Frac>, Option<String>) {
    match parameter.unit() {
        Unit::Hours | Unit::Days => {
            let lowest = probes.iter().filter_map(|p| p.found).reduce(|a, b| if b.compare(a) == Some(std::cmp::Ordering::Less) { b } else { a });
            (lowest, None)
        }
        _ if parameter.needs_duration() => {
            let (mut actual, mut original) = (0i128, 0i128);
            for (a, o) in probes.iter().filter_map(|p| p.duration) {
                actual = actual.saturating_add(a);
                original = original.saturating_add(o);
            }
            (if original > 0 { actual.checked_mul(100).and_then(|n| Frac::new(n, original)) } else { None }, None)
        }
        _ => {
            let rows: Vec<&CostRow> = probes.iter().filter_map(|p| p.cost).collect();
            if rows.is_empty() {
                return (None, None);
            }
            let (earned, actual, planned) = (sum_amount(&rows, |r| &r.earned), sum_amount(&rows, |r| &r.actual), sum_amount(&rows, |r| &r.planned));
            let ratio = |n: &Option<(String, Frac)>, d: &Option<(String, Frac)>| {
                let (_, n, d) = same_currency(n, d)?;
                if d.n == 0 { None } else { n.over(d) }
            };
            let sum = CostRow {
                budget: sum_amount(&rows, |r| &r.budget),
                cost_variance: sum_amount(&rows, |r| &r.cost_variance),
                schedule_variance: sum_amount(&rows, |r| &r.schedule_variance),
                variance_at_completion: sum_amount(&rows, |r| &r.variance_at_completion),
                cpi: ratio(&earned, &actual),
                spi: ratio(&earned, &planned),
                earned,
                actual,
                planned,
            };
            match sum.value(parameter) {
                Some((f, c)) => (Some(f), c),
                None => (None, None),
            }
        }
    }
}

impl Session {
    /// Amounts per activity from the saved performance inputs, the baseline they name and the
    /// same exact earned value, planned value and forecast code Finance reports. Requires a saved,
    /// current revision: a request that changes anything first cannot check cost parameters.
    fn threshold_cost_rows(&self) -> Result<HashMap<String, CostRow>> {
        if self.dirty() {
            return Err("Cost, schedule-cost and index thresholds read the saved performance inputs of a saved revision; run the check as its own request after saving, with the performance inputs staged against the current project".into());
        }
        let report = self
.saved_schedule_indicators()
.map_err(|e| format!("Cost, schedule-cost and index thresholds need current saved performance inputs and the baseline they name: {e}"))?;
        let mut rows = HashMap::new();
        for e in report.earned_cost.rows.iter().filter(|e| e.presence == "matched") {
            let indicator = report.rows.iter().find(|r| r.activity_id == e.activity_id);
            let planned = indicator.and_then(|r| r.planned_value.clone());
            let vac = sam_engine::earned_value_forecast(&e.activity_id, &e.budget, &planned, &e.earned, &e.actual)?
.forecasts
.into_iter()
.find(|f| f.technique == "budget_rate")
.and_then(|f| f.variance_at_completion);
            rows.insert(
                e.activity_id.clone(),
                CostRow {
                    budget: amount(&e.budget),
                    planned: amount(&planned),
                    earned: amount(&e.earned),
                    actual: amount(&e.actual),
                    cost_variance: amount(&e.cost_variance),
                    schedule_variance: amount(&indicator.and_then(|r| r.schedule_variance.clone())),
                    variance_at_completion: amount(&vac),
                    cpi: e.cost_performance_index.as_deref().and_then(Frac::parse_exact),
                    spi: indicator.and_then(|r| r.schedule_performance_index.as_deref()).and_then(Frac::parse_exact),
                },
);
        }
        Ok(rows)
    }

    /// Evaluate every enabled threshold against the saved calculation and, for variances,
    /// the assigned primary baseline. Nothing is written here.
    pub(crate) fn plan_threshold_check(&self, window_override: Option<Window>) -> Result<CheckPlan> {
        // An imported project's thresholds and issues are read as the file types them.
        let typed = crate::adopt::typed_view(self.document());
        let doc = &*typed;
        let records = th::edit_document(doc)?;
        issues::edit_document(doc)?;
        if let Some(window) = &window_override {
            window.validate()?;
        }
        let thresholds: Vec<&Threshold> = records.iter().filter_map(|r| match r { Record::Threshold(t) => Some(t), _ => None }).collect();
        if !thresholds.iter().any(|t| t.status == Status::Enabled) {
            return Err("Add or enable a threshold before checking".into());
        }
        let calc = self
.state
.calculation
.as_ref()
.filter(|c| crate::current(doc, c).unwrap_or(false))
.ok_or("Thresholds read the saved calculation; Schedule and save before checking")?;
        let needs_baseline = thresholds.iter().any(|t| t.status == Status::Enabled && Parameter::parse(&t.parameter).is_ok_and(Parameter::needs_baseline));
        let comparison = if needs_baseline {
            let comparison = self.compare_baseline(BaselineSlot::Primary)?;
            if comparison.baseline_id.is_none() {
                return Err("Start and finish variance thresholds need an assigned primary baseline".into());
            }
            Some(comparison)
        } else {
            None
        };
        let needs_cost = thresholds.iter().any(|t| t.status == Status::Enabled && Parameter::parse(&t.parameter).is_ok_and(Parameter::needs_cost));
        let cost_rows = if needs_cost { self.threshold_cost_rows()? } else { HashMap::new() };
        let rows: HashMap<&str, &crate::BaselineComparisonRow> = comparison.iter().flat_map(|c| &c.rows).map(|r| (r.activity_id.as_str(), r)).collect();
        let mut results: HashMap<&str, Option<&BTreeMap<String, String>>> = HashMap::new();
        for row in calc.activities.iter().filter(|r| r.key.project == doc.input.project.id) {
            results.entry(row.key.activity.as_str()).and_modify(|v| *v = None).or_insert(Some(&row.values));
        }
        let sequence = th::next_sequence(&records);
        let source_revision = self.revision();
        let data_date = doc.input.project.data_date.clone();
        let mut used: BTreeSet<String> = issue_records(doc).keys().map(|id| id.to_ascii_lowercase()).collect();
        let mut serial = 0u64;
        let (mut new_issues, mut new_records, mut evaluated) = (vec![], vec![], vec![]);
        let mut new_managers = Vec::new();
        // The day the check runs: the "current date" anchor of window expressions and the Date Identified of each
        // generated issue (CONTROLS-010). A Preview and a Commit on different days differ and the Commit is refused.
        let today = sam_domain::clock::system_time_now()
.duration_since(std::time::UNIX_EPOCH)
.ok()
.and_then(|d| chrono::DateTime::from_timestamp(i64::try_from(d.as_secs()).ok()?, 0))
.and_then(|t| t.date_naive().and_hms_opt(0, 0, 0))
.ok_or("The current date is unavailable")?;
        let needs_duration = thresholds.iter().any(|t| t.status == Status::Enabled && Parameter::parse(&t.parameter).is_ok_and(Parameter::needs_duration));
        let durations = if needs_duration { actual_and_original_minutes(doc) } else { HashMap::new() };
        // One activity's value for a parameter, with the evidence a WBS roll-up needs.
        let probe = |parameter: Parameter, activity: &sam_domain::schedule::Activity| -> Probe<'_> {
            let values = results.get(activity.id.as_str()).copied().flatten();
            let text = |key: &str| values.and_then(|v| v.get(key)).filter(|v| !v.is_empty()).cloned();
            let row = rows.get(activity.id.as_str());
            let minutes = match parameter {
                Parameter::TotalFloatHours | Parameter::TotalFloatDays => text("total_float_hr_cnt").and_then(|v| sam_domain::work_time::parse_minutes(&v).ok()),
                Parameter::FreeFloatHours | Parameter::FreeFloatDays => text("free_float_hr_cnt").and_then(|v| sam_domain::work_time::parse_minutes(&v).ok()),
                // Baseline minus current, as the standard public help defines date variance: negative is late.
                Parameter::StartVarianceHours | Parameter::StartVarianceDays => row.and_then(|r| r.start_delta_elapsed_minutes).and_then(i64::checked_neg),
                Parameter::FinishVarianceHours | Parameter::FinishVarianceDays => row.and_then(|r| r.finish_delta_elapsed_minutes).and_then(i64::checked_neg),
                _ => None,
            };
            let baseline_date = match parameter {
                Parameter::StartVarianceHours | Parameter::StartVarianceDays => row.and_then(|r| r.baseline.remaining_start.clone()),
                Parameter::FinishVarianceHours | Parameter::FinishVarianceDays => row.and_then(|r| r.baseline.remaining_finish.clone()),
                _ => None,
            };
            let duration = durations.get(activity.id.as_str()).copied();
            let cost = cost_rows.get(activity.id.as_str());
            let mut currency: Option<String> = None;
            let found: Option<Frac> = match parameter.unit() {
                Unit::Hours => minutes.and_then(|m| Frac::new(i128::from(m), 60)),
                // Days are the activity's own calendar days, as the standard behaviour shows float in the calendar's day.
                Unit::Days => minutes.and_then(|m| {
                    let day = doc.input.calendar_by_id(&activity.calendar)?.hours_per_day.minutes();
                    Frac::new(i128::from(m), i128::from(day))
                }),
                _ if parameter.needs_duration() => duration.and_then(|(actual, original)| Frac::new(actual.checked_mul(100)?, original)),
                _ => cost.and_then(|c| c.value(parameter)).map(|(f, c)| {
                    currency = c;
                    f
                }),
            };
            Probe { start: text("early_start_date"), finish: text("early_end_date"), found, currency, baseline_date, duration, cost }
        };
        for t in &thresholds {
            let parameter = t.validate()?;
            let threshold_sha256 = th::threshold_sha256(t)?;
            let mut outcome = Evaluated { threshold_id: t.id.clone(), threshold_sha256: threshold_sha256.clone(), status: t.status, activities_in_scope: 0, outside_window: 0, without_value: 0, within_bounds: 0, generated: vec![], already_reported: vec![] };
            if t.status == Status::Disabled {
                evaluated.push(outcome);
                continue;
            }
            // Window date expressions (ISSUES-THRESH-3) resolve on this check's anchors; the issue provenance keeps
            // the resolved dates.
            let resolved = match window_override.as_ref().or(t.window.as_ref()) {
                Some(w) => {
                    let project_finish = match doc.input.project.must_finish_by.as_deref() {
                        Some(text) => Some(th::date(text)?),
                        None => doc.input.activities.iter().filter_map(|a| probe(parameter, a).finish).filter_map(|f| th::date(&f).ok()).max(),
                    };
                    let anchors = th::Anchors {
                        current: today,
                        data_date: th::date(&doc.input.project.data_date)?,
                        project_start: th::date(&doc.input.project.planned_start)?,
                        project_finish,
                    };
                    Some(w.resolve(&anchors).map_err(|e| format!("Threshold {}: {e}", t.id))?)
                }
                None => None,
            };
            let window = resolved.as_ref();
            let scope = subtree(doc, &t.wbs_id);
            // The things this threshold judges: each activity of the subtree, or (detail WBS) the
            // monitored WBS element and each descendant, rolled up over the activities beneath it.
            let mut subjects: Vec<Subject> = vec![];
            if t.detail == th::Detail::Activity {
                for activity in doc.input.activities.iter().filter(|a| scope.contains(&a.wbs)) {
                    let p = probe(parameter, activity);
                    subjects.push(Subject { activity: Some(activity.id.clone()), wbs: None, start: p.start, finish: p.finish, found: p.found, currency: p.currency, baseline_date: p.baseline_date });
                }
            } else {
                for element in doc.input.wbs.iter().filter(|w| scope.contains(&w.id)) {
                    let beneath = subtree(doc, &element.id);
                    let probes: Vec<Probe> = doc.input.activities.iter().filter(|a| beneath.contains(&a.wbs)).map(|a| probe(parameter, a)).collect();
                    let (found, currency) = roll_up(parameter, &probes);
                    let start = probes.iter().filter_map(|p| p.start.clone()).min();
                    let finish = probes.iter().filter_map(|p| p.finish.clone()).max();
                    subjects.push(Subject { activity: None, wbs: Some(element.id.clone()), start, finish, found, currency, baseline_date: None });
                }
            }
            for subject in subjects {
                outcome.activities_in_scope += 1;
                let (start, finish) = (subject.start.clone(), subject.finish.clone());
                if let Some(window) = window {
                    let dates = start.as_deref().map(th::date).transpose().ok().flatten().zip(finish.as_deref().map(th::date).transpose().ok().flatten());
                    let Some((s, f)) = dates else {
                        outcome.without_value += 1;
                        continue;
                    };
                    if window.excludes(s, f)? {
                        outcome.outside_window += 1;
                        continue;
                    }
                }
                let Some(value_frac) = subject.found else {
                    outcome.without_value += 1;
                    continue;
                };
                let currency = subject.currency.clone();
                let baseline_date = subject.baseline_date.clone();
                if !t.violated_value(&value_frac)? {
                    outcome.within_bounds += 1;
                    continue;
                }
                let existing = records.iter().find_map(|r| match r {
                    Record::Generated(g) if g.threshold_id == t.id && g.activity_id.as_str() == subject.activity.as_deref().unwrap_or_default() && g.wbs_id == subject.wbs => Some(g.issue_id.clone()),
                    _ => None,
                });
                if let Some(issue_id) = existing {
                    outcome.already_reported.push(Reported { activity_id: subject.activity.clone().unwrap_or_default(), wbs_id: subject.wbs.clone(), issue_id });
                    continue;
                }
                let issue_id = loop {
                    serial += 1;
                    let candidate = format!("TH{sequence}-{serial}");
                    if used.insert(candidate.to_ascii_lowercase()) {
                        break candidate;
                    }
                };
                let unit = parameter.unit();
                let (value_hours, shown) = match unit {
                    Unit::Hours => {
                        let text = sam_domain::work_time::format_minutes(i64::try_from(value_frac.n * 60 / value_frac.d).map_err(|_| "Threshold value out of range")?);
                        (text.clone(), format!("{text} h"))
                    }
                    Unit::Days => (value_frac.exact(), format!("{} d", value_frac.decimal(2))),
                    Unit::Money => (value_frac.exact(), format!("{} {}", value_frac.decimal(2), currency.as_deref().unwrap_or_default())),
                    Unit::Percent => (value_frac.exact(), format!("{} %", value_frac.decimal(2))),
                    Unit::Ratio => (value_frac.exact(), value_frac.decimal(4)),
                };
                let label = parameter.label();
                let bounds = format!("lower {}, upper {}", t.lower.as_deref().unwrap_or("none"), t.upper.as_deref().unwrap_or("none"));
                let dates = format!("current start {}, current finish {}", start.as_deref().unwrap_or("none"), finish.as_deref().unwrap_or("none"));
                let baseline = match (&comparison, &baseline_date) {
                    (Some(c), Some(d)) => format!(" Primary baseline {} date {d}.", c.baseline_id.as_deref().unwrap_or_default()),
                    _ => String::new(),
                };
                let mut extra = String::new();
                if let Some(user) = &t.responsible_user {
                    extra.push_str(&format!(" Responsible user {user}."));
                }
                if let Some(layout) = &t.tracking_layout {
                    extra.push_str(&format!(" Tracking layout {layout}."));
                }
                let who = match (&subject.activity, &subject.wbs) {
                    (Some(a), _) => format!("Activity {a}"),
                    (None, Some(w)) => format!("WBS element {w} (rolled up over its activities)"),
                    (None, None) => String::new(),
                };
                let issue = ProjectIssue {
                    id: issue_id.clone(),
                    title: format!("{label} {shown} (threshold {})", t.id),
                    // One line: issue notes cannot carry line breaks into an XER.
                    description: format!(
                        "Generated by threshold {} in check {sequence} from saved revision {source_revision}, data date {data_date}. {who} when checked: {label} {shown}; {bounds}. {dates}.{baseline}{extra}",
                        t.id
),
                    status: IssueStatus::Open,
                    owner_resource_id: t.owner_resource_id.clone(),
                    priority: t.priority,
                    activity_ids: subject.activity.iter().cloned().collect(),
                    // SAM has no account name in a check; Identified By stays empty for the planner to fill in.
                    identified_by: None,
                    date_identified: Some(today.format("%Y-%m-%d").to_string()),
                    // Generated issues keep their provenance in the threshold records; UI-06 tracking starts empty.
                    tracking: Default::default(),
                };
                let issue_sha256 = th::issue_sha256(&issues::write_record(&issue)?)?;
                new_records.push(th::write_record(&Record::Generated(Generated {
                    check: sequence,
                    issue_id: issue_id.clone(),
                    issue_sha256,
                    threshold_id: t.id.clone(),
                    threshold_sha256: threshold_sha256.clone(),
                    parameter: t.parameter.clone(),
                    activity_id: subject.activity.clone().unwrap_or_default(),
                    wbs_id: subject.wbs.clone(),
                    value_hours,
                    unit: (unit != Unit::Hours).then(|| unit.name().to_owned()),
                    lower: t.lower.clone(),
                    upper: t.upper.clone(),
                    source_revision,
                    data_date: data_date.clone(),
                    calculation_input_sha256: calc.input_sha256.clone(),
                    current_start: start.clone(),
                    current_finish: finish.clone(),
                    baseline_id: comparison.as_ref().filter(|_| parameter.needs_baseline()).and_then(|c| c.baseline_id.clone()),
                    baseline_date,
                    window: window.cloned(),
                }))?);
                new_issues.push(issue);
                new_managers.push((issue_id.clone(), t.id.clone()));
                outcome.generated.push(issue_id);
                if new_issues.len() > th::MAX_GENERATED_PER_CHECK {
                    return Err(format!(
                        "This check would generate more than {} issues; narrow the WBS, window or bounds. Nothing was generated",
                        th::MAX_GENERATED_PER_CHECK
));
                }
            }
            evaluated.push(outcome);
        }
        new_records.push(th::write_record(&Record::Check(Check {
            sequence,
            source_revision,
            data_date,
            calculation_input_sha256: calc.input_sha256.clone(),
            baseline_id: comparison.as_ref().and_then(|c| c.baseline_id.clone()),
            window_override,
            thresholds: evaluated,
        }))?);
        Ok(CheckPlan { issues: new_issues, records: new_records, managers: new_managers })
    }
}

/// The standard threshold parameter names (THRSPARM thresh_parm_name, the database 22.12 help) and the SAM parameter each
/// imports as; durations import in hours as expected.
const COMPAT_PARAMETER_NAMES: [(&str, &str); 14] = [
    ("Accounting Variance", "accounting_variance"),
    ("Cost % of Planned", "cost_percent_of_planned"),
    ("Cost Performance Index (CPI)", "cost_performance_index"),
    ("Cost Variance (CV)", "cost_variance"),
    ("Cost Variance Index (CVI)", "cost_variance_index"),
    ("Duration % of Original", "duration_percent_of_original"),
    ("Finish Date Variance", "finish_variance_hours"),
    ("Free Float", "free_float_hours"),
    ("Schedule Performance Index (SPI)", "schedule_performance_index"),
    ("Schedule Variance (SV)", "schedule_variance"),
    ("Schedule Variance Index (SVI)", "schedule_variance_index"),
    ("Start Date Variance", "start_variance_hours"),
    ("Total Float", "total_float_hours"),
    ("Variance at Completion (VAC)", "variance_at_completion"),
];

/// A threshold parameter name without letter case, a leading "CPI - " style abbreviation, parenthesized units or
/// abbreviations, and with "percent" as "%" (schemacov5: The standard XER names are "CPI - Cost Performance Index (ratio)",
/// "Finish Date Variance (days)", "Total Float (days)", which the plain names above never matched; its XML schema names
/// "Duration Percent of Planned", read as SAM's "Duration % of Original").
fn parameter_key(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    let body = match lower.split_once(" - ") {
        Some((abbreviation, rest)) if !abbreviation.contains(' ') => rest.to_owned(),
        _ => lower,
    };
    let mut out = String::new();
    let mut depth = 0usize;
    for c in body.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("percent", "%").replace("of planned", "of original");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn xer_cell(row: &[String], i: usize) -> &str {
    row.get(i).map_or("", |v| v.trim())
}

/// A bound ("10", "-8.0000") in SAM's canonical spelling: trailing zeros removed, hours at minute precision.
fn xer_bound(text: &str, parameter: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if parameter.ends_with("_hours") {
        return sam_domain::work_time::parse_minutes(text).ok().map(sam_domain::work_time::format_minutes);
    }
    let trimmed = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { text };
    Some(if trimmed.is_empty() || trimmed == "-" { "0".into() } else { trimmed.to_owned() })
}

/// A window bound: a date ("2026-01-05 08:00", seconds dropped) or a date expression kept as written.
fn xer_window(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let date = text.get(..16).filter(|d| th::date(d).is_ok());
    Some(date.map_or_else(|| text.to_owned(), str::to_owned))
}

/// The thresholds of an XER (PROJTHRS with THRSPARM and PROJWBS) as a reviewed threshold request for this
/// native project (ISSUES-THRESH-3). WBS elements match by WBS ID (short name), then by name; the file's
/// project node is the project's root WBS. A threshold that cannot be matched or that SAM's rules refuse is left
/// out with a note. Threshold IDs are `XER-<thresh_id>`; an existing ID is replaced. Responsible Manager (an OBS
/// element) and the tracking layout are noted, not imported.
pub fn request_from_xer(
    doc: &sam_domain::workspace::ProjectDocument,
    xer: &sam_exchange::XerDocument,
    expected_revision: i64,
) -> Result<(Request, Vec<String>)> {
    let thresholds = xer.table("PROJTHRS").map_err(|_| "The file holds no thresholds (no PROJTHRS table)".to_string())?;
    let mut notes = vec![];
    let parameters: BTreeMap<String, String> = match xer.table("THRSPARM") {
        Ok(t) => {
            let (id, name) = (t.field("thresh_parm_id")?, t.field("thresh_parm_name")?);
            t.rows.iter().map(|r| (xer_cell(r, id).to_owned(), xer_cell(r, name).to_owned())).collect()
        }
        Err(_) => BTreeMap::new(),
    };
    let wbs: BTreeMap<String, (String, String, bool)> = match xer.table("PROJWBS") {
        Ok(t) => {
            let (id, short, name, node) = (t.field("wbs_id")?, t.field("wbs_short_name")?, t.field("wbs_name")?, t.field("proj_node_flag")?);
            t.rows.iter().map(|r| (xer_cell(r, id).to_owned(), (xer_cell(r, short).to_owned(), xer_cell(r, name).to_owned(), xer_cell(r, node) == "Y"))).collect()
        }
        Err(_) => BTreeMap::new(),
    };
    let root = doc.input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.clone());
    let existing: BTreeSet<String> = th::edit_document(doc)?
.iter()
.filter_map(|r| match r { Record::Threshold(t) => Some(t.id.to_ascii_lowercase()), _ => None })
.collect();
    let field = |name: &str| thresholds.field(name);
    let (id_i, parm_i, status_i, priority_i, type_i, wbs_i) = (field("thresh_id")?, field("thresh_parm_id")?, field("status_code")?, field("priority_type")?, field("thresh_type")?, field("wbs_id")?);
    let (lo_i, hi_i) = (field("lo_parm_value")?, field("hi_parm_value")?);
    let (from_i, to_i) = (field("window_start").ok(), field("window_end").ok());
    let (obs_i, view_i) = (field("obs_id").ok(), field("track_view_id").ok());
    let mut changes = vec![];
    for row in &thresholds.rows {
        let compat_id = xer_cell(row, id_i);
        let id = format!("XER-{compat_id}");
        let skip = |why: String| format!("Threshold {compat_id}: {why}; left out");
        let parm_name = parameters.get(xer_cell(row, parm_i)).map(String::as_str).unwrap_or_default();
        let Some((_, parameter)) = COMPAT_PARAMETER_NAMES.iter().find(|(name, _)| parameter_key(name) == parameter_key(parm_name)) else {
            notes.push(skip(format!("parameter {:?} is not one SAM monitors", if parm_name.is_empty() { xer_cell(row, parm_i) } else { parm_name })));
            continue;
        };
        let Some((short, name, node)) = wbs.get(xer_cell(row, wbs_i)) else {
            notes.push(skip(format!("its WBS {} is not in the file", xer_cell(row, wbs_i))));
            continue;
        };
        let wbs_id = if *node {
            root.clone()
        } else {
            doc.input.wbs.iter().find(|w| &w.id == short).map(|w| w.id.clone()).or_else(|| doc.wbs_names.iter().find(|(_, n)| *n == name).map(|(id, _)| id.clone()))
        };
        let Some(wbs_id) = wbs_id else {
            notes.push(skip(format!("its WBS {short} ({name}) is not in this project")));
            continue;
        };
        let priority = match xer_cell(row, priority_i) {
            "PT_Top" | "PT_High" => sam_domain::project_issues::IssuePriority::High,
            "PT_Low" | "PT_Lowest" => sam_domain::project_issues::IssuePriority::Low,
            _ => sam_domain::project_issues::IssuePriority::Normal,
        };
        if matches!(xer_cell(row, priority_i), "PT_Top" | "PT_Lowest") {
            notes.push(format!("Threshold {compat_id}: the file's priority {} imports as {:?}", xer_cell(row, priority_i), priority));
        }
        if obs_i.is_some_and(|i| !xer_cell(row, i).is_empty()) {
            notes.push(format!("Threshold {compat_id}: its Responsible Manager (OBS element) is not imported; SAM's thresholds name a responsible user"));
        }
        if view_i.is_some_and(|i| !xer_cell(row, i).is_empty()) {
            notes.push(format!("Threshold {compat_id}: its tracking layout is not in the file; choose one in SAM"));
        }
        let window = {
            let from = from_i.and_then(|i| xer_window(xer_cell(row, i)));
            let to = to_i.and_then(|i| xer_window(xer_cell(row, i)));
            (from.is_some() || to.is_some()).then_some(Window { from, to })
        };
        let threshold = Threshold {
            id: id.clone(),
            parameter: (*parameter).to_owned(),
            lower: xer_bound(xer_cell(row, lo_i), parameter),
            upper: xer_bound(xer_cell(row, hi_i), parameter),
            detail: if xer_cell(row, type_i) == "TM_WBS" { th::Detail::Wbs } else { th::Detail::Activity },
            wbs_id,
            status: if matches!(xer_cell(row, status_i), "TS_Enable" | "TS_Enabled") { Status::Enabled } else { Status::Disabled },
            priority,
            owner_resource_id: None,
            window,
            tracking_layout: None,
            responsible_user: None,
        };
        if let Err(e) = threshold.validate() {
            notes.push(skip(e));
            continue;
        }
        let replace = existing.contains(&id.to_ascii_lowercase());
        changes.push(Change::SaveThreshold { threshold, replace });
    }
    if changes.is_empty() {
        return Err(format!("No threshold of the file can be imported: {}", notes.join("; ")));
    }
    Ok((Request { expected_revision, changes }, notes))
}
