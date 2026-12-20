//! Reviewed summarization (CONTROLS-011, headless): compute project, WBS and resource totals
//! at the data date from the saved project and its current saved calculation, preview them,
//! and store them beside the document. Shared by SQLite and Axum/PostgreSQL through Request,
//! stage, preview and report.
use crate::{Result, Session, lan::ProjectRevision};
use chrono::NaiveDateTime;
use sam_domain::{
    assignments::ResourceAssignment,
    costs,
    dated_costs::ExactMoney,
    schedule::Activity,
    summaries::{self as sm, StoredSummary},
    workspace::{ProjectState, ResourceType},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The storage limit of a saved project state on SQLite; summarization refuses at Preview
/// when the stored summary would take the project over it, on both stores.
pub const MAX_STATE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Summarize {
        #[serde(default)]
        period: Option<String>,
        /// With `period` `financial_period`: the financial calendar whose periods are the buckets.
        /// Optional when the project has exactly one calendar.
        #[serde(default)]
        financial_calendar: Option<String>,
    },
    ClearSummary,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub summary_report: Value,
    pub preview_sha256: String,
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one summarization change; use summary-report for a read-only view".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before summarizing".into());
    }
    for change in &r.changes {
        s.execute(match change.clone() {
            Change::Summarize { period, financial_calendar } => {
                let period = match financial_calendar {
                    Some(id) if period.as_deref() == Some(sm::PERIOD_FINANCIAL) => Some(format!("{}:{id}", sm::PERIOD_FINANCIAL)),
                    Some(_) => return Err("financial_calendar applies only with the period \"financial_period\". Nothing was written".into()),
                    None => period,
                };
                crate::Command::Summarize { period }
            }
            Change::ClearSummary => crate::Command::ClearSummary,
        })?;
    }
    Ok(s)
}

/// Read-only view: the stored summary and whether a fresh summarization of the current saved
/// state would give exactly the same values.
pub fn report(s: &Session) -> Result<Value> {
    let stored = match sm::edit_state(&s.state().summaries) {
        Ok(stored) => stored,
        Err(error) => return Ok(json!({"scope": sm::SCOPE, "unavailable": error, "records_retained": s.state().summaries.len()})),
    };
    let Some(stored) = stored else {
        return Ok(json!({"scope": sm::SCOPE, "stored": Value::Null, "current": Value::Null, "state_bytes": state_bytes(s.state())?, "state_limit_bytes": MAX_STATE_BYTES}));
    };
    let fresh = compute_period(s, &stored.period);
    let (current, stale_reasons, changed_rows) = match &fresh {
        Err(error) => (false, vec![format!("A fresh summary cannot be computed now: {error}")], vec![]),
        Ok(values) => {
            let mut reasons = vec![];
            for (key, label) in [("project_id", "the project ID"), ("project_name", "the project name"), ("data_date", "the data date"), ("leveled_dates_excluded", "accepted leveling"), ("period", "the summary period"), ("buckets", "the calendar buckets")] {
                if stored.values.get(key) != values.get(key) {
                    reasons.push(format!("{label} changed"));
                }
            }
            let rows = changed(&stored.values, values);
            // Any other difference in the stored values also makes the summary stale. WBS and
            // resource rows are compared by identity, so their document order alone never does.
            if !rows.is_empty() || (reasons.is_empty() && by_identity(&stored.values) != by_identity(values)) {
                reasons.push("summarized values changed".into());
            }
            (reasons.is_empty(), reasons, rows)
        }
    };
    let record = s.state().summaries[0].clone();
    Ok(json!({
        "scope": sm::SCOPE,
        "stored": record,
        "current": current,
        "stale_reasons": stale_reasons,
        "changed_rows": changed_rows,
        "basis": {"source_revision": stored.source_revision, "calculation_input_sha256": stored.calculation_input_sha256, "values_sha256": stored.values_sha256},
        "state_bytes": state_bytes(s.state())?,
        "state_limit_bytes": MAX_STATE_BYTES,
    }))
}

fn state_bytes(state: &ProjectState) -> Result<usize> {
    Ok(serde_json::to_vec(state).map_err(|e| e.to_string())?.len())
}

/// The values with WBS and resource rows ordered by their IDs. A WBS or resource deleted and
/// added again moves to the end of the document order; matching rows by identity keeps that move
/// from making an otherwise equal summary stale.
fn by_identity(values: &Value) -> Value {
    let mut values = values.clone();
    for (list, key) in [("wbs", "wbs_id"), ("resources", "resource_id")] {
        if let Some(rows) = values.get_mut(list).and_then(Value::as_array_mut) {
            rows.sort_by(|a, b| a.get(key).and_then(Value::as_str).cmp(&b.get(key).and_then(Value::as_str)));
        }
    }
    values
}

/// Identities of the rows whose stored values differ from a fresh computation.
fn changed(old: &Value, new: &Value) -> Vec<String> {
    let mut out = vec![];
    if old.get("project") != new.get("project") {
        out.push("project".to_owned());
    }
    for (list, key, label) in [("wbs", "wbs_id", "wbs"), ("resources", "resource_id", "resource")] {
        let index = |v: &Value| -> BTreeMap<String, Value> {
            v.get(list).and_then(Value::as_array).into_iter().flatten()
.filter_map(|row| Some((row.get(key)?.as_str()?.to_owned(), row.clone())))
.collect()
        };
        let (a, b) = (index(old), index(new));
        for id in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            if a.get(id) != b.get(id) {
                out.push(format!("{label}:{id}"));
            }
        }
    }
    out
}

pub fn preview(s: &Session) -> Result<Preview> {
    let summary_report = report(s)?;
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &summary_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, summary_report, preview_sha256 })
}

/// The period to store: totals, a calendar interval or a financial calendar's periods (the bare
/// `financial_period` is resolved to the project's only calendar by `summarize`); anything else is unknown.
fn require_period(period: Option<&str>) -> Result<&str> {
    match period.unwrap_or(sm::PERIOD_TOTALS) {
        p if sm::is_supported_period(p) || p == sm::PERIOD_FINANCIAL => Ok(p),
        other => Err(format!("Unknown summarization period {other:?}; the supported periods are \"totals\", \"week\", \"month\", \"quarter\", \"year\" and \"financial_period\". Nothing was written")),
    }
}

/// Exact non-negative fraction for hour spreads (the usage spreadsheet's integer or n/d text).
#[derive(Clone, Copy)]
struct Frac(u128, u128);

fn gcd(a: u128, b: u128) -> u128 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Frac {
    fn new(n: u128, d: u128) -> Result<Self> {
        if d == 0 {
            return Err("A spread value has a zero denominator".into());
        }
        let g = gcd(n, d).max(1);
        Ok(Self(n / g, d / g))
    }
    fn parse(text: &str) -> Result<Self> {
        let (n, d) = text.split_once('/').unwrap_or((text, "1"));
        let num = |t: &str| t.parse::<u128>().map_err(|_| format!("Unreadable usage value {text:?}"));
        Self::new(num(n)?, num(d)?)
    }
    fn add(self, other: Self) -> Result<Self> {
        let overflow = || "A spread sum is too large to keep exactly".to_string();
        let n = self.0.checked_mul(other.1).and_then(|a| other.0.checked_mul(self.1).and_then(|b| a.checked_add(b))).ok_or_else(overflow)?;
        let d = self.1.checked_mul(other.1).ok_or_else(overflow)?;
        Self::new(n, d)
    }
    fn text(self) -> String {
        if self.1 == 1 { self.0.to_string() } else { format!("{}/{}", self.0, self.1) }
    }
    fn mul(self, other: Self) -> Result<Self> {
        let overflow = || "A cost spread value is too large to keep exactly".to_string();
        let (a, b) = (gcd(self.0, other.1).max(1), gcd(other.0, self.1).max(1));
        let n = (self.0 / a).checked_mul(other.0 / b).ok_or_else(overflow)?;
        let d = (self.1 / b).checked_mul(other.1 / a).ok_or_else(overflow)?;
        Self::new(n, d)
    }
    /// A non-negative decimal amount ("45.5") exactly.
    fn decimal(text: &str) -> Result<Self> {
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        let digits = format!("{whole}{fraction}");
        let n = digits.parse::<u128>().map_err(|_| format!("Unreadable price {text:?}"))?;
        let d = 10u128.checked_pow(fraction.len() as u32).ok_or_else(|| format!("Price {text:?} has too many decimals"))?;
        Self::new(n, d)
    }
}

/// Labor planned, labor remaining, nonlabor planned, nonlabor remaining hours, then planned and
/// remaining Labor and Nonlabor cost (SUMM-3); one value per bucket.
type Series = [Vec<Frac>; 6];

fn zero_series(n: usize) -> Series {
    std::array::from_fn(|_| vec![Frac(0, 1); n])
}

fn add_series(into: &mut Series, other: &Series) -> Result<()> {
    for (a, b) in into.iter_mut().zip(other) {
        for (x, y) in a.iter_mut().zip(b) {
            *x = x.add(*y)?;
        }
    }
    Ok(())
}

/// Calendar-interval spreads of the usage spreadsheet (planned and remaining labor and nonlabor
/// hours per bucket from the data date), by activity and by resource.
struct Spread {
    period: String,
    buckets: Vec<Value>,
    by_activity: HashMap<String, Series>,
    by_resource: HashMap<String, Series>,
    /// The cost spreads' currency (None when no priced hours fall in the window), or why the cost
    /// spreads are not available (SUMM-3).
    cost: std::result::Result<Option<String>, String>,
    /// Material units per bucket by activity, then resource (planned, remaining), or why not (SUMM-3).
    material: std::result::Result<HashMap<String, BTreeMap<String, [Vec<Frac>; 2]>>, String>,
}

/// Material spreads (SUMM-3) of the given activities: one entry per material resource with its
/// planned and remaining units per bucket, summed over the activities.
fn material_spread(sp: &Spread, ids: &BTreeSet<&str>) -> Result<Value> {
    let map = match &sp.material {
        Ok(map) => map,
        Err(e) => return Ok(json!({"unavailable": e})),
    };
    let n = sp.buckets.len();
    let mut total: BTreeMap<&str, [Vec<Frac>; 2]> = BTreeMap::new();
    for id in ids {
        for (resource, series) in map.get(*id).into_iter().flatten() {
            let t = total.entry(resource.as_str()).or_insert_with(|| [vec![Frac(0, 1); n], vec![Frac(0, 1); n]]);
            for k in 0..2 {
                for i in 0..n {
                    t[k][i] = t[k][i].add(series[k][i])?;
                }
            }
        }
    }
    Ok(json!(total.into_iter().map(|(r, s)| json!({"resource_id": r, "planned": texts(&s[0]), "remaining": texts(&s[1])})).collect::<Vec<_>>()))
}

/// Prices the usage spreadsheet's daily hours at each day's dated resource price (SUMM-3): per
/// activity and resource the price of the latest dated-cost interval starting on or before the day
/// (the first interval for days before it). Adds planned and remaining cost into slots 4 and 5 of
/// the series, in the summary bucket `target_of` gives for the day. Returns the one currency.
fn add_cost_spreads(
    doc: &sam_domain::workspace::ProjectDocument,
    day_grid: &sam_domain::usage_grid::UsageGrid,
    target_of: &dyn Fn(&str) -> Option<usize>,
    n: usize,
    by_activity: &mut HashMap<String, Series>,
    by_resource: &mut HashMap<String, Series>,
) -> Result<Option<String>> {
    let report = crate::costs::dated_costs(doc).map_err(|e| format!("Cost spreads use the dated resource prices, which refused this project: {e}"))?;
    let mut prices: HashMap<(&str, &str), Vec<(&str, Option<&sam_domain::costs::Money>)>> = HashMap::new();
    for a in &report.assignments {
        let list = prices.entry((a.activity_id.as_str(), a.resource_id.as_str())).or_default();
        for iv in &a.intervals {
            list.push((iv.start.get(..10).unwrap_or(&iv.start), iv.price_per_hour.as_ref()));
        }
        list.sort_by(|x, y| x.0.cmp(y.0));
    }
    let mut currency: Option<String> = None;
    let mut add_activity: HashMap<String, Series> = HashMap::new();
    let mut add_resource: HashMap<String, Series> = HashMap::new();
    for row in day_grid.rows.iter().filter(|r| r.activity_id.is_some()) {
        let activity = row.activity_id.clone().unwrap_or_default();
        let list = prices.get(&(activity.as_str(), row.resource_id.as_str()));
        let mut mine = zero_series(n);
        for (j, bucket) in day_grid.buckets.iter().enumerate() {
            let planned = Frac::parse(row.planned_units_hours.get(j).ok_or("The usage spreadsheet returned a row that does not match its buckets")?)?;
            let remaining = Frac::parse(row.remaining_units_hours.get(j).ok_or("The usage spreadsheet returned a row that does not match its buckets")?)?;
            if planned.0 == 0 && remaining.0 == 0 {
                continue;
            }
            let day = bucket.start.as_str();
            let price = list
.and_then(|l| l.iter().rev().find(|(start, _)| *start <= day).or_else(|| l.first()))
.and_then(|(_, price)| *price)
.ok_or_else(|| format!("Resource {} has no price for activity {activity} on {day}", row.resource_id))?;
            match &currency {
                Some(c) if *c != price.currency => return Err(format!("Cost spreads need one currency; prices use {c} and {}", price.currency)),
                Some(_) => {}
                None => currency = Some(price.currency.clone()),
            }
            let rate = Frac::decimal(&price.amount)?;
            let slot = target_of(day).ok_or_else(|| format!("Day {day} falls outside the summary's buckets"))?;
            mine[4][slot] = mine[4][slot].add(planned.mul(rate)?)?;
            mine[5][slot] = mine[5][slot].add(remaining.mul(rate)?)?;
        }
        add_series(add_activity.entry(activity).or_insert_with(|| zero_series(n)), &mine)?;
        add_series(add_resource.entry(row.resource_id.clone()).or_insert_with(|| zero_series(n)), &mine)?;
    }
    // Only a complete pricing reaches the summary.
    for (k, s) in add_activity {
        add_series(by_activity.entry(k).or_insert_with(|| zero_series(n)), &s)?;
    }
    for (k, s) in add_resource {
        add_series(by_resource.entry(k).or_insert_with(|| zero_series(n)), &s)?;
    }
    Ok(currency)
}

/// One financial period of the chosen calendar (inclusive civil dates).
struct FinPeriod {
    id: String,
    name: String,
    start: String,
    end: String,
}

/// The financial calendar a period spelling names (the bare name needs exactly one calendar) and
/// its periods in start order, with the finance records that hold stored performance.
fn financial_periods(doc: &sam_domain::workspace::ProjectDocument, period: &str) -> Result<(String, Vec<FinPeriod>, Vec<sam_domain::finance::Record>)> {
    use sam_domain::finance::Record;
    let records = sam_domain::finance::read(doc)?;
    let calendars: Vec<&str> = records.iter().filter_map(|r| if let Record::Calendar { id, .. } = r { Some(id.as_str()) } else { None }).collect();
    let id = match sm::financial_calendar_of(period) {
        Some(id) if calendars.contains(&id) => id.to_owned(),
        Some(id) => return Err(format!("Financial calendar {id:?} is not in this project; its calendars are {calendars:?}")),
        None => match calendars.as_slice() {
            [only] => (*only).to_owned(),
            [] => return Err("This project has no financial calendar; add one with a financial period before a financial_period summary. Nothing was written.".into()),
            many => return Err(format!("This project has several financial calendars {many:?}; name one with financial_calendar")),
        },
    };
    let mut periods: Vec<FinPeriod> = records
.iter()
.filter_map(|r| match r {
            Record::Period { id: pid, calendar_id, name, start, end } if *calendar_id == id => Some(FinPeriod { id: pid.clone(), name: name.clone(), start: start.clone(), end: end.clone() }),
            _ => None,
        })
.collect();
    if periods.is_empty() {
        return Err(format!("Financial calendar {id:?} has no periods"));
    }
    periods.sort_by(|a, b| (&a.start, &a.id).cmp(&(&b.start, &b.id)));
    Ok((id, periods, records))
}

/// The day after an inclusive civil end date (the buckets' exclusive finish).
fn next_day(day: &str) -> Result<String> {
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| format!("Unreadable financial period date {day:?}"))?;
    Ok(d.succ_opt().ok_or("A financial period ends at the last supported date")?.format("%Y-%m-%d").to_string())
}

/// What a stored period holds, project-wide: stored actual hours and actual cost by currency.
fn stored_actuals(records: &[sam_domain::finance::Record], period_id: &str) -> Result<Value> {
    use sam_domain::finance::Record;
    let Some(rows) = records.iter().find_map(|r| match r {
        Record::PeriodPerformance { period_id: p, rows, .. } if p == period_id => Some(rows),
        _ => None,
    }) else {
        return Ok(Value::Null);
    };
    let mut hours = "0".to_owned();
    for h in rows.iter().filter_map(|r| r.actual_units_hours.as_deref()) {
        hours = costs::sum(&hours, h)?;
    }
    let cost = amounts(rows.iter().map(|r| r.actual_cost.as_ref().map(|m| ExactMoney { currency: m.currency.clone(), amount: m.amount.clone() })).collect())?;
    Ok(json!({"actual_units_hours": hours, "actual_cost": cost, "assignment_rows": rows.len()}))
}

fn compute_spread(doc: &sam_domain::workspace::ProjectDocument, period: &str) -> Result<Spread> {
    use sam_domain::usage_grid::{Request as GridRequest, Timescale};
    let financial = period == sm::PERIOD_FINANCIAL || sm::financial_calendar_of(period).is_some();
    // Financial periods are summed from the usage spreadsheet's daily hours.
    let scale = if financial { Timescale::Day } else { Timescale::parse(period)? };
    let grid = crate::usage_grid::report(doc, &GridRequest::new(scale))
.map_err(|e| format!("Period summaries use the resource usage spreadsheet, which refused this project: {e}"))?;
    // Where each spreadsheet bucket lands among the summary's buckets.
    let (period_name, buckets, target): (String, Vec<Value>, Vec<usize>) = if financial {
        let (calendar, periods, records) = financial_periods(doc, period)?;
        let mut buckets = vec![];
        for p in &periods {
            buckets.push(json!({
                "start": p.start,
                "finish": next_day(&p.end)?,
                "label": p.name,
                "period_id": p.id,
                "stored_performance": stored_actuals(&records, &p.id)?,
            }));
        }
        // Hours on days no period covers are kept in a last bucket, so the buckets add to the totals.
        buckets.push(json!({"start": null, "finish": null, "label": "Outside the financial periods", "period_id": null, "stored_performance": null}));
        let outside = periods.len();
        let target = grid.buckets.iter().map(|b| periods.iter().position(|p| p.start <= b.start && b.start <= p.end).unwrap_or(outside)).collect();
        (format!("{}:{calendar}", sm::PERIOD_FINANCIAL), buckets, target)
    } else {
        let buckets = grid.buckets.iter().map(|b| json!({"start": b.start, "finish": b.finish, "label": b.label})).collect();
        (period.to_owned(), buckets, (0..grid.buckets.len()).collect())
    };
    let n = buckets.len();
    let kinds: HashMap<&str, ResourceType> = doc.resource_directory.iter().map(|r| (r.id.as_str(), r.resource_type)).collect();
    let (mut by_activity, mut by_resource): (HashMap<String, Series>, HashMap<String, Series>) = (HashMap::new(), HashMap::new());
    for row in grid.rows.iter().filter(|r| r.activity_id.is_some()) {
        let offset = match kinds.get(row.resource_id.as_str()) {
            Some(ResourceType::Labor) => 0,
            Some(ResourceType::Nonlabor) => 2,
            _ => return Err(format!("Resource {} in the usage spreadsheet is not a Labor or Nonlabor resource", row.resource_id)),
        };
        let mut mine = zero_series(n);
        for (slot, values) in [(offset, &row.planned_units_hours), (offset + 1, &row.remaining_units_hours)] {
            if values.len() != target.len() {
                return Err("The usage spreadsheet returned a row that does not match its buckets".into());
            }
            for (i, text) in values.iter().enumerate() {
                mine[slot][target[i]] = mine[slot][target[i]].add(Frac::parse(text)?)?;
            }
        }
        let activity = row.activity_id.clone().unwrap_or_default();
        add_series(by_activity.entry(activity).or_insert_with(|| zero_series(n)), &mine)?;
        add_series(by_resource.entry(row.resource_id.clone()).or_insert_with(|| zero_series(n)), &mine)?;
    }
    // Cost spreads (SUMM-3) price the daily hours, so a price change inside a week or month is exact.
    let cost = (|| -> Result<Option<String>> {
        let daily;
        let day_grid = if financial {
            &grid
        } else {
            daily = crate::usage_grid::report(doc, &GridRequest::new(Timescale::Day))
.map_err(|e| format!("Cost spreads use the daily resource usage spreadsheet, which refused this project: {e}"))?;
            &daily
        };
        let target_of = |day: &str| -> Option<usize> {
            if financial {
                day_grid.buckets.iter().position(|b| b.start == day).and_then(|j| target.get(j).copied())
            } else {
                grid.buckets.iter().position(|b| b.start.as_str() <= day && day < b.finish.as_str())
            }
        };
        add_cost_spreads(doc, day_grid, &target_of, n, &mut by_activity, &mut by_resource)
    })();
    // Material spreads (SUMM-3): the material usage spreadsheet in the same buckets.
    let material = (|| -> Result<HashMap<String, BTreeMap<String, [Vec<Frac>; 2]>>> {
        let scale = if financial { Timescale::Day } else { Timescale::parse(period)? };
        let mg = crate::usage_grid::material_report(doc, &GridRequest::new(scale))
.map_err(|e| format!("Material spreads use the material usage spreadsheet, which refused this project: {e}"))?;
        let slot_of = |b: &sam_domain::usage_grid::Bucket| -> Option<usize> {
            if financial {
                let day = b.start.as_str();
                buckets.iter().take(n.saturating_sub(1)).position(|x| x["start"].as_str().is_some_and(|s| s <= day) && x["finish"].as_str().is_some_and(|f| day < f)).or(Some(n - 1))
            } else {
                buckets.iter().position(|x| x["start"].as_str() == Some(b.start.as_str()))
            }
        };
        let slots = mg.buckets.iter().map(slot_of).collect::<Option<Vec<usize>>>().ok_or("The material usage spreadsheet's buckets do not match the summary's")?;
        let mut out: HashMap<String, BTreeMap<String, [Vec<Frac>; 2]>> = HashMap::new();
        for row in mg.rows.iter().filter(|r| r.activity_id.is_some()) {
            let entry = out.entry(row.activity_id.clone().unwrap_or_default()).or_default().entry(row.resource_id.clone()).or_insert_with(|| [vec![Frac(0, 1); n], vec![Frac(0, 1); n]]);
            for (k, values) in [&row.planned_units_hours, &row.remaining_units_hours].into_iter().enumerate() {
                for (i, text) in values.iter().enumerate() {
                    let slot = *slots.get(i).ok_or("The material usage spreadsheet returned a row that does not match its buckets")?;
                    entry[k][slot] = entry[k][slot].add(Frac::parse(text)?)?;
                }
            }
        }
        Ok(out)
    })();
    Ok(Spread { period: period_name, buckets, by_activity, by_resource, cost, material })
}

fn texts(v: &[Frac]) -> Vec<String> {
    v.iter().map(|f| f.text()).collect()
}

/// `labor` and `nonlabor` choose which kinds a row shows; a resource shows only its own kind.
fn spread_json(period: &str, s: &Series, labor: bool, nonlabor: bool, cost: &std::result::Result<Option<String>, String>) -> Value {
    let mut out = json!({"timescale": period});
    match cost {
        Ok(Some(currency)) => out["cost"] = json!({"currency": currency, "planned": texts(&s[4]), "remaining": texts(&s[5])}),
        Ok(None) => out["cost"] = Value::Null,
        Err(e) => out["cost_unavailable"] = json!(e),
    }
    if labor {
        out["labor"] = json!({"planned": texts(&s[0]), "remaining": texts(&s[1])});
    }
    if nonlabor {
        out["nonlabor"] = json!({"planned": texts(&s[2]), "remaining": texts(&s[3])});
    }
    out
}

fn date(text: &str) -> Option<NaiveDateTime> {
    let d = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok()?;
    (d.format("%Y-%m-%d %H:%M").to_string() == text).then_some(d)
}

fn show(d: Option<NaiveDateTime>) -> Value {
    d.map_or(Value::Null, |d| json!(d.format("%Y-%m-%d %H:%M").to_string()))
}

/// Per-activity values a summary row adds up.
struct Facts {
    status: String,
    start: std::result::Result<NaiveDateTime, String>,
    finish: std::result::Result<NaiveDateTime, String>,
    actual_start: Option<NaiveDateTime>,
    actual_finish: Option<NaiveDateTime>,
    planned_minutes: i64,
    remaining_minutes: i64,
    total_float: Option<(i64, String)>,
    /// Late start and finish from the saved calculation; none for a completed activity (CONTROLS-011).
    late_start: Option<NaiveDateTime>,
    late_finish: Option<NaiveDateTime>,
}

#[derive(Clone)]
struct Hours {
    planned: String,
    actual: String,
    remaining: String,
    without_actual: usize,
}

impl Hours {
    fn zero() -> Self {
        Self { planned: "0".into(), actual: "0".into(), remaining: "0".into(), without_actual: 0 }
    }
    fn add(&mut self, row: &ResourceAssignment) -> Result<()> {
        self.planned = costs::sum(&self.planned, &row.planned_units_hours)?;
        self.remaining = costs::sum(&self.remaining, &row.remaining_units_hours)?;
        match &row.actual_units_hours {
            Some(actual) => self.actual = costs::sum(&self.actual, actual)?,
            None => self.without_actual += 1,
        }
        Ok(())
    }
    fn merge(&mut self, other: &Hours) -> Result<()> {
        self.planned = costs::sum(&self.planned, &other.planned)?;
        self.actual = costs::sum(&self.actual, &other.actual)?;
        self.remaining = costs::sum(&self.remaining, &other.remaining)?;
        self.without_actual += other.without_actual;
        Ok(())
    }
    fn value(&self) -> Value {
        json!({"planned": self.planned, "actual": self.actual, "remaining": self.remaining, "assignments_without_actual": self.without_actual})
    }
}

fn amounts(values: Vec<Option<ExactMoney>>) -> Result<Value> {
    let item_count = values.len();
    let unknown_items = values.iter().filter(|v| v.is_none()).count();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for money in values.into_iter().flatten() {
        groups.entry(money.currency).or_default().push(money.amount);
    }
    let known = groups
.into_iter()
.map(|(currency, values)| Ok(json!({"currency": currency, "amount": sam_engine::sum_exact_cost_amounts(&values)?})))
.collect::<Result<Vec<_>>>()?;
    let total = if unknown_items == 0 && known.len() == 1 { known[0].clone() } else { Value::Null };
    Ok(json!({"item_count": item_count, "unknown_items": unknown_items, "currency_conflict": known.len() > 1, "total": total, "known_by_currency": known}))
}

fn cost_totals(lines: &[&crate::cost_network::CostLine]) -> Result<Value> {
    Ok(json!({
        "planned": amounts(lines.iter().map(|l| l.planned.clone()).collect())?,
        "actual": amounts(lines.iter().map(|l| l.actual.clone()).collect())?,
        "remaining": amounts(lines.iter().map(|l| l.remaining.clone()).collect())?,
        "at_completion": amounts(lines.iter().map(|l| l.at_completion.clone()).collect())?,
    }))
}

fn material_totals(rows: &[&sam_domain::resource_details::MaterialResult], with_resource: bool) -> Result<Vec<Value>> {
    let mut groups: BTreeMap<(String, String), [String; 3]> = BTreeMap::new();
    for r in rows {
        let e = groups.entry((r.resource_id.clone(), r.base_unit.clone())).or_insert_with(|| ["0".into(), "0".into(), "0".into()]);
        e[0] = costs::sum(&e[0], &r.planned_base_quantity)?;
        e[1] = costs::sum(&e[1], &r.actual_base_quantity)?;
        e[2] = costs::sum(&e[2], &r.remaining_base_quantity)?;
    }
    Ok(groups
.into_iter()
.map(|((resource, unit), [p, a, r])| {
            let mut row = json!({"base_unit": unit, "planned": p, "actual": a, "remaining": r});
            if with_resource {
                row["resource_id"] = json!(resource);
            }
            row
        })
.collect())
}

struct Inputs<'a> {
    facts: HashMap<&'a str, Facts>,
    units: std::result::Result<HashMap<&'a str, (Hours, Hours)>, String>,
    materials: std::result::Result<Vec<sam_domain::resource_details::MaterialResult>, String>,
    costs: std::result::Result<Vec<crate::cost_network::CostLine>, String>,
    spread: Option<Spread>,
    /// Activity custom fields: None when the project defines none; Err names why they cannot be read.
    udf: Option<std::result::Result<Udf, String>>,
    /// The project baseline per activity (SUMM-3): planned duration minutes, start and finish. Err names
    /// why it cannot be read (no Project baseline assigned, an unreadable snapshot).
    baseline: std::result::Result<HashMap<String, (Option<i64>, Option<String>, Option<String>)>, String>,
    /// Earned value per activity from the saved performance inputs (SUMM-3): budget, earned, actual cost.
    earned: std::result::Result<HashMap<String, [Option<ExactMoney>; 3]>, String>,
}

/// Duration percent complete of a group, in hundredths: (planned - remaining) / planned, exact and
/// rounded half up; None when nothing is planned.
pub(crate) fn duration_percent(planned: i64, remaining: i64) -> Option<String> {
    if planned <= 0 {
        return None;
    }
    let done = i128::from((planned - remaining).clamp(0, planned));
    let hundredths = (done * 10_000 * 2 + i128::from(planned)) / (2 * i128::from(planned));
    Some(format!("{}.{:02}", hundredths / 100, hundredths % 100))
}

/// Definitions and, per field, the (activity, value) pairs.
struct Udf {
    definitions: Vec<sam_domain::activity_udf::Definition>,
    values: HashMap<String, Vec<(String, sam_domain::activity_udf::FieldValue)>>,
}

fn read_udf(doc: &sam_domain::workspace::ProjectDocument) -> Option<std::result::Result<Udf, String>> {
    // An imported project shows the Text fields its file holds.
    let shown = crate::resource_copy::view_document(doc);
    let doc: &sam_domain::workspace::ProjectDocument = &shown;
    if doc.activity_udf_definitions.is_empty() {
        return None;
    }
    Some(sam_domain::activity_udf::edit_document(doc).map(|(definitions, rows)| {
        let mut values: HashMap<String, Vec<(String, sam_domain::activity_udf::FieldValue)>> = HashMap::new();
        for v in rows {
            values.entry(v.field_id().to_owned()).or_default().push((v.activity_id().to_owned(), v));
        }
        Udf { definitions, values }
    }))
}

/// Exact hundredths of a canonical two-place decimal ("12.50", "-0.01").
fn hundredths(text: &str) -> Result<i128> {
    let negative = text.starts_with('-');
    let digits: String = text.trim_start_matches('-').chars().filter(|c| *c != '.').collect();
    let n = digits.parse::<i128>().map_err(|_| format!("Unreadable custom field number {text:?}"))?;
    Ok(if negative { -n } else { n })
}

fn hundredths_text(n: i128) -> String {
    format!("{}{}.{:02}", if n < 0 { "-" } else { "" }, n.unsigned_abs() / 100, n.unsigned_abs() % 100)
}

/// One value per activity custom field over the member activities: how many members have a value
/// and, by type, the sum (Integer, Number, Cost), the earliest (Start date) or the latest
/// (Finish date). Text and Indicator fields are counted only.
fn custom_field_values(udf: &Udf, ids: &BTreeSet<&str>) -> Result<Value> {
    use sam_domain::activity_udf::{DataType, FieldValue};
    let mut out = vec![];
    for d in &udf.definitions {
        let mine: Vec<&FieldValue> = udf.values.get(&d.id).map(|v| v.iter().filter(|(a, _)| ids.contains(a.as_str())).map(|(_, v)| v).collect()).unwrap_or_default();
        let mut field = json!({"field_id": d.id, "name": d.name, "data_type": d.data_type, "set_count": mine.len()});
        match d.data_type {
            DataType::Integer => {
                let mut sum = 0i128;
                for v in &mine {
                    if let FieldValue::Integer(i) = v {
                        sum = sum.checked_add(String::from(i.integer.clone()).parse::<i128>().map_err(|e| e.to_string())?).ok_or("A custom field sum is too large")?;
                    }
                }
                field["sum"] = json!(sum.to_string());
            }
            DataType::Number | DataType::Cost => {
                let mut sum = 0i128;
                for v in &mine {
                    let text = match v {
                        FieldValue::Number(n) => String::from(n.number.clone()),
                        FieldValue::Exact(e) => e.value.clone(),
                        _ => continue,
                    };
                    sum = sum.checked_add(hundredths(&text)?).ok_or("A custom field sum is too large")?;
                }
                field["sum"] = json!(hundredths_text(sum));
            }
            DataType::StartDate | DataType::FinishDate => {
                let dates = mine.iter().filter_map(|v| if let FieldValue::Exact(e) = v { Some(e.value.as_str()) } else { None });
                let pick = if d.data_type == DataType::StartDate { dates.min() } else { dates.max() };
                field[if d.data_type == DataType::StartDate { "earliest" } else { "latest" }] = json!(pick);
            }
            DataType::Text | DataType::Indicator => {}
        }
        out.push(field);
    }
    Ok(json!(out))
}

fn row(members: &[&Activity], inputs: &Inputs) -> Result<Value> {
    let ids: BTreeSet<&str> = members.iter().map(|a| a.id.as_str()).collect();
    let facts: Vec<&Facts> = members.iter().map(|a| &inputs.facts[a.id.as_str()]).collect();
    let count = |status: &str| facts.iter().filter(|f| f.status == status).count();
    let mut dates_unavailable = None;
    let (mut start, mut finish) = (None::<NaiveDateTime>, None::<NaiveDateTime>);
    for f in &facts {
        match (&f.start, &f.finish) {
            (Ok(s), Ok(e)) => {
                start = Some(start.map_or(*s, |v| v.min(*s)));
                finish = Some(finish.map_or(*e, |v| v.max(*e)));
            }
            (Err(reason), _) | (_, Err(reason)) => {
                dates_unavailable.get_or_insert_with(|| reason.clone());
            }
        }
    }
    if dates_unavailable.is_some() {
        (start, finish) = (None, None);
    }
    let actual_start = facts.iter().filter_map(|f| f.actual_start).min();
    let all_complete = !facts.is_empty() && facts.iter().all(|f| f.status == "completed" && f.actual_finish.is_some());
    let actual_finish = if all_complete { facts.iter().filter_map(|f| f.actual_finish).max() } else { None };
    let lowest_float = facts.iter().filter_map(|f| f.total_float.as_ref()).min_by_key(|(m, _)| *m).map(|(_, text)| text.clone());
    // A group's late start is its earliest member late start and its late finish the latest member late finish
    // (SAM's roll-up, unverified against the standard WBS and project Late dates).
    let late_start = facts.iter().filter_map(|f| f.late_start).min();
    let late_finish = facts.iter().filter_map(|f| f.late_finish).max();
    let planned: i64 = facts.iter().map(|f| f.planned_minutes).sum();
    let remaining: i64 = facts.iter().map(|f| f.remaining_minutes).sum();
    let (labor, nonlabor, units_unavailable) = match &inputs.units {
        Ok(units) => {
            let (mut l, mut n) = (Hours::zero(), Hours::zero());
            for id in &ids {
                if let Some((a, b)) = units.get(id) {
                    l.merge(a)?;
                    n.merge(b)?;
                }
            }
            (l.value(), n.value(), Value::Null)
        }
        Err(e) => (Value::Null, Value::Null, json!(e)),
    };
    let (materials, materials_unavailable) = match &inputs.materials {
        Ok(rows) => (json!(material_totals(&rows.iter().filter(|r| ids.contains(r.activity_id.as_str())).collect::<Vec<_>>(), true)?), Value::Null),
        Err(e) => (Value::Null, json!(e)),
    };
    let (costs, costs_unavailable) = match &inputs.costs {
        Ok(lines) => (cost_totals(&lines.iter().filter(|l| ids.contains(l.activity_id.as_str())).collect::<Vec<_>>())?, Value::Null),
        Err(e) => (Value::Null, json!(e)),
    };
    let spreads = match &inputs.spread {
        Some(sp) => {
            let mut total = zero_series(sp.buckets.len());
            for id in &ids {
                if let Some(series) = sp.by_activity.get(*id) {
                    add_series(&mut total, series)?;
                }
            }
            let mut value = spread_json(&sp.period, &total, true, true, &sp.cost);
            value["material"] = material_spread(sp, &ids)?;
            Some(value)
        }
        None => None,
    };
    let custom_fields = match &inputs.udf {
        Some(Ok(udf)) => Some((custom_field_values(udf, &ids)?, Value::Null)),
        Some(Err(e)) => Some((Value::Null, json!(e))),
        None => None,
    };
    // The project baseline over the same activities (SUMM-3): its planned duration sum and its dates.
    let (baseline_minutes, baseline_start, baseline_finish, baseline_unavailable) = match &inputs.baseline {
        Ok(map) => {
            let picked: Vec<_> = ids.iter().filter_map(|id| map.get(*id)).collect();
            let minutes: Option<i64> = if picked.is_empty() { None } else { Some(picked.iter().filter_map(|b| b.0).sum()) };
            let start = picked.iter().filter_map(|b| b.1.clone()).min();
            let finish = picked.iter().filter_map(|b| b.2.clone()).max();
            (json!(minutes), json!(start), json!(finish), Value::Null)
        }
        Err(e) => (Value::Null, Value::Null, Value::Null, json!(e)),
    };
    // Earned value over the same activities (SUMM-3): budget at completion, earned and actual cost.
    let (earned_value, earned_value_unavailable) = match &inputs.earned {
        Ok(map) => {
            let picked: Vec<_> = ids.iter().filter_map(|id| map.get(*id)).collect();
            let pick = |i: usize| picked.iter().map(|r| r[i].clone()).collect::<Vec<_>>();
            (json!({"budget": amounts(pick(0))?, "earned": amounts(pick(1))?, "actual": amounts(pick(2))?}), Value::Null)
        }
        Err(e) => (Value::Null, json!(e)),
    };
    let mut out = json!({
        "activities": {"total": facts.len(), "not_started": count("not_started"), "in_progress": count("in_progress"), "completed": count("completed")},
        "duration_percent_complete": duration_percent(planned, remaining),
        "baseline_planned_duration_sum_minutes": baseline_minutes,
        "baseline_start": baseline_start,
        "baseline_finish": baseline_finish,
        "baseline_unavailable": baseline_unavailable,
        "earned_value": earned_value,
        "earned_value_unavailable": earned_value_unavailable,
        "start": show(start),
        "finish": show(finish),
        "dates_unavailable": dates_unavailable,
        "actual_start": show(actual_start),
        "actual_finish": show(actual_finish),
        "late_start": show(late_start),
        "late_finish": show(late_finish),
        "lowest_total_float_hours": lowest_float,
        "planned_duration_sum_minutes": planned,
        "remaining_duration_sum_minutes": remaining,
        "labor_hours": labor,
        "nonlabor_hours": nonlabor,
        "units_unavailable": units_unavailable,
        "materials": materials,
        "materials_unavailable": materials_unavailable,
        "costs": costs,
        "costs_unavailable": costs_unavailable,
    });
    if let Some(spreads) = spreads {
        out["spreads"] = spreads;
    }
    if let Some((fields, unavailable)) = custom_fields {
        out["custom_fields"] = fields;
        out["custom_fields_unavailable"] = unavailable;
    }
    Ok(out)
}

/// Summarized values of the current saved state. Refuses a missing or stale calculation; an imported project is
/// summarized on the assignments typed from its retained file; nothing here writes.
pub fn compute(s: &Session) -> Result<Value> {
    compute_period(s, sm::PERIOD_TOTALS)
}

/// `compute` for a stored period: a calendar period adds a `spreads` value to the project, every
/// WBS row and every Labor or Nonlabor resource row, and the top-level `period` and `buckets`.
pub fn compute_period(s: &Session, period: &str) -> Result<Value> {
    let original = s.document();
    // (the typing its own Schedule uses), so labor, material and cost totals include them; the saved calculation is
    // checked against the document as it is.
    let typed_doc;
    let doc = match crate::schedule_projection_for(original)? {
        Some(projection) if original.source_xer.is_some() => {
            let mut typed = original.clone();
            typed.input = projection.input;
            typed.resource_directory = projection.directory;
            typed_doc = typed;
            &typed_doc
        }
        _ => original,
    };
    let calc = s
.state()
.calculation
.as_ref()
.filter(|c| crate::current(original, c).unwrap_or(false))
.ok_or("Summarization reads the saved calculation; Schedule and save before summarizing")?;
    let project = doc.input.project.id.as_str();
    let mut results: HashMap<&str, Option<&BTreeMap<String, String>>> = HashMap::new();
    for r in calc.activities.iter().filter(|r| r.key.project == project) {
        results.entry(r.key.activity.as_str()).and_modify(|v| *v = None).or_insert(Some(&r.values));
    }
    let mut facts = HashMap::new();
    for a in &doc.input.activities {
        let values = results.get(a.id.as_str()).copied().flatten();
        let saved = |key: &str| values.and_then(|v| v.get(key)).filter(|v| !v.is_empty()).map(String::as_str);
        let missing = |what: &str| format!("Activity {} has no {what} in the saved calculation or progress", a.id);
        let actual_start = a.actual_start.as_deref().and_then(date);
        let actual_finish = a.actual_finish.as_deref().and_then(date);
        let start = match (a.status.as_str(), actual_start) {
            ("not_started", _) => saved("early_start_date").and_then(date).ok_or_else(|| missing("start date")),
            (_, Some(d)) => Ok(d),
            _ => Err(missing("actual start")),
        };
        let finish = if a.status == "completed" {
            actual_finish.ok_or_else(|| missing("actual finish"))
        } else {
            saved("early_end_date").and_then(date).ok_or_else(|| missing("finish date"))
        };
        let total_float = (a.status != "completed")
.then(|| saved("total_float_hr_cnt"))
.flatten()
.and_then(|t| sam_domain::work_time::parse_minutes(t).ok().map(|m| (m, t.to_owned())));
        let late = |key: &str| if a.status == "completed" { None } else { saved(key).and_then(date) };
        let remaining = a.remaining_duration_hours.unwrap_or(if a.status == "completed" { sam_domain::schedule::Hours::from_minutes(0) } else { a.duration_hours });
        facts.insert(a.id.as_str(), Facts {
            status: a.status.clone(),
            start,
            finish,
            actual_start: if a.status == "not_started" { None } else { actual_start },
            actual_finish: if a.status == "completed" { actual_finish } else { None },
            planned_minutes: i64::from(a.duration_hours.minutes()),
            remaining_minutes: i64::from(remaining.minutes()),
            total_float,
            late_start: late("late_start_date"),
            late_finish: late("late_end_date"),
        });
    }
    // Hour units per activity and per resource; one unreadable assignment makes units
    // unavailable everywhere rather than partly summed.
    let directory: HashMap<&str, &sam_domain::workspace::LocalResource> = doc.resource_directory.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut by_resource: HashMap<&str, (Hours, usize)> = HashMap::new();
    let units = (|| -> std::result::Result<HashMap<&str, (Hours, Hours)>, String> {
        let mut out = HashMap::new();
        for a in &doc.input.activities {
            let (mut l, mut n) = (Hours::zero(), Hours::zero());
            for v in &a.resources {
                let row = ResourceAssignment::read(v)?;
                let resource = directory.get(row.resource_id.as_str()).ok_or_else(|| format!("Activity {} names resource {} that is not in the directory", a.id, row.resource_id))?;
                match resource.resource_type {
                    ResourceType::Labor => l.add(&row)?,
                    ResourceType::Nonlabor => n.add(&row)?,
                    ResourceType::Material => return Err("Material quantities must use explicit material records".into()),
                }
                let e = by_resource.entry(resource.id.as_str()).or_insert_with(|| (Hours::zero(), 0));
                e.0.add(&row)?;
                e.1 += 1;
            }
            out.insert(a.id.as_str(), (l, n));
        }
        Ok(out)
    })();
    if units.is_err() {
        by_resource.clear();
    }
    let materials = sam_domain::resource_details::report(doc).map(|r| r.materials);
    let costs = crate::cost_network::report(s).map(|r| r.lines);
    let spread = if period == sm::PERIOD_TOTALS { None } else { Some(compute_spread(doc, period)?) };
    let baseline = s.compare_baseline(sam_domain::baselines::BaselineSlot::Project).and_then(|c| {
        if c.baseline_id.is_none() {
            return Err("No Project baseline is assigned; Assign Baselines first".to_string());
        }
        Ok(c.rows
.into_iter()
.filter(|r| r.presence != "added")
.map(|r| (r.activity_id, (r.baseline_planned_duration_hours.map(|h| i64::from(h.minutes())), r.baseline.remaining_start, r.baseline.remaining_finish)))
.collect())
    });
    let earned = s.saved_earned_value_of_state().map(|report| {
        report.rows.into_iter().filter(|r| r.presence != "added").map(|r| (r.activity_id, [r.budget, r.earned, r.actual])).collect()
    });
    let inputs = Inputs { facts, units, materials, costs, spread, udf: read_udf(doc), baseline, earned };
    let all: Vec<&Activity> = doc.input.activities.iter().collect();
    let mut performance = crate::baseline_fields::summary_values(s, calc);
    let mut project_row = row(&all, &inputs)?;
    project_row["performance"] = performance.remove("").unwrap_or(Value::Null);
    let mut wbs = vec![];
    for node in &doc.input.wbs {
        let mut scope = BTreeSet::from([node.id.as_str()]);
        loop {
            let before = scope.len();
            for w in &doc.input.wbs {
                if w.parent.as_deref().is_some_and(|p| scope.contains(p)) {
                    scope.insert(w.id.as_str());
                }
            }
            if scope.len() == before {
                break;
            }
        }
        let members: Vec<&Activity> = doc.input.activities.iter().filter(|a| scope.contains(a.wbs.as_str())).collect();
        let mut values = row(&members, &inputs)?;
        values["performance"] = performance.remove(&node.id).unwrap_or(Value::Null);
        // WBS level (CONTROLS-011): the project's root node is 0 and each element is one below its parent.
        let mut level = 0usize;
        let mut parent = node.parent.as_deref();
        while let Some(p) = parent {
            level += 1;
            if level > doc.input.wbs.len() {
                return Err(format!("WBS {} has a parent loop; nothing was summarized", node.id));
            }
            parent = doc.input.wbs.iter().find(|w| w.id == p).and_then(|w| w.parent.as_deref());
        }
        wbs.push(json!({
            "wbs_id": node.id,
            "name": doc.wbs_names.get(&node.id),
            "parent": node.parent,
            "level": level,
            "values": values,
        }));
    }
    let mut resources = vec![];
    for r in &doc.resource_directory {
        let material_rows: Vec<&sam_domain::resource_details::MaterialResult> = inputs.materials.as_ref().map(|m| m.iter().filter(|x| x.resource_id == r.id).collect()).unwrap_or_default();
        let (hours, assignments) = match (&inputs.units, r.resource_type) {
            (_, ResourceType::Material) => (Value::Null, json!(material_rows.len())),
            (Ok(_), _) => {
                let (h, n) = by_resource.get(r.id.as_str()).cloned().unwrap_or((Hours::zero(), 0));
                (h.value(), json!(n))
            }
            (Err(_), _) => (Value::Null, Value::Null),
        };
        let materials = match (&inputs.materials, r.resource_type) {
            (Ok(_), ResourceType::Material) => json!(material_totals(&material_rows, false)?),
            _ => Value::Null,
        };
        let costs = match &inputs.costs {
            Ok(lines) => {
                let mine: Vec<&crate::cost_network::CostLine> = lines
.iter()
.filter(|l| {
                        ["resource:", "material:"].iter().any(|kind| {
                            l.source.strip_prefix(kind).and_then(|rest| rest.strip_prefix(l.activity_id.as_str())).and_then(|rest| rest.strip_prefix(':')) == Some(r.id.as_str())
                        })
                    })
.collect();
                cost_totals(&mine)?
            }
            Err(_) => Value::Null,
        };
        let mut resource_row = json!({
            "resource_id": r.id,
            "name": r.name,
            "resource_type": r.resource_type,
            "assignments": assignments,
            "hours": hours,
            "materials": materials,
            "costs": costs,
        });
        if let Some(sp) = &inputs.spread {
            let (labor, nonlabor) = (r.resource_type == ResourceType::Labor, r.resource_type == ResourceType::Nonlabor);
            if labor || nonlabor {
                let series = sp.by_resource.get(r.id.as_str()).cloned().unwrap_or_else(|| zero_series(sp.buckets.len()));
                resource_row["spreads"] = spread_json(&sp.period, &series, labor, nonlabor, &sp.cost);
            } else if r.resource_type == ResourceType::Material {
                // A material resource's own units per bucket over all its activities (SUMM-3).
                let all: BTreeSet<&str> = match &sp.material { Ok(m) => m.keys().map(String::as_str).collect(), Err(_) => BTreeSet::new() };
                let mine = material_spread(sp, &all)?;
                let own = mine.as_array().and_then(|v| v.iter().find(|x| x["resource_id"] == r.id.as_str()).cloned());
                resource_row["spreads"] = json!({"timescale": sp.period, "material": own.unwrap_or_else(|| mine.clone())});
            }
        }
        resources.push(resource_row);
    }
    let mut out = json!({
        "project_id": project,
        "project_name": doc.name,
        "data_date": doc.input.project.data_date,
        "leveled_dates_excluded": s.state().accepted_leveling.is_some(),
        "project": project_row,
        "wbs": wbs,
        "resources": resources,
    });
    if let Some(sp) = &inputs.spread {
        out["period"] = json!(sp.period);
        out["buckets"] = json!(sp.buckets);
    }
    Ok(out)
}

impl Session {
    /// Store a fresh summary of the saved state. Only `summaries` changes.
    pub(crate) fn summarize(&mut self, period: Option<&str>) -> Result<()> {
        let period = require_period(period)?;
        sm::edit_state(&self.state.summaries)?;
        // A bare financial_period is stored as the calendar it resolved to.
        let resolved;
        let period = if period == sm::PERIOD_FINANCIAL {
            resolved = format!("{}:{}", sm::PERIOD_FINANCIAL, financial_periods(self.document(), period)?.0);
            resolved.as_str()
        } else {
            period
        };
        let values = compute_period(self, period)?;
        let calculation_input_sha256 = self.state.calculation.as_ref().map(|c| c.input_sha256.clone()).ok_or("Summarization reads the saved calculation")?;
        let record = StoredSummary {
            kind: sm::KIND.into(),
            period: period.into(),
            source_revision: self.revision(),
            calculation_input_sha256,
            values_sha256: sm::values_sha256(&values)?,
            values,
        }
.write()?;
        let mut next = self.state.clone();
        next.summaries = vec![record];
        self.replace_summary_state(next)
    }

    /// Remove the stored summary. Only `summaries` changes.
    pub(crate) fn clear_summary(&mut self) -> Result<()> {
        if sm::edit_state(&self.state.summaries)?.is_none() {
            return Err("There is no stored summary to clear".into());
        }
        let mut next = self.state.clone();
        next.summaries.clear();
        self.replace_summary_state(next)
    }

    fn replace_summary_state(&mut self, next: ProjectState) -> Result<()> {
        let bytes = state_bytes(&next)?;
        if bytes > MAX_STATE_BYTES {
            return Err(format!(
                "With this summary the project would be {bytes} bytes, over the 16 MiB ({MAX_STATE_BYTES}-byte) storage limit. Nothing was written"
));
        }
        if crate::json(&next)? != crate::json(&self.state)? {
            self.replace(next);
        }
        Ok(())
    }
}
