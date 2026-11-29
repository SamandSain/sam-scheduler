//! Top-down estimation (CONTROLS-015): estimation weights on WBS elements and activities, saved
//! estimates, and the pure calculation that spreads resource units from a WBS element down to its
//! activities by those weights. The standard window (Tools > Top Down Estimation, TfrmEstMain) is the second
//! half of this module: one labor or nonlabor total for a WBS element, from prior experience or function
//! points, optionally adjusted, applied to the assignments in scope, and kept in the Estimation History.
//! The older per-resource estimates (`plan`, `Estimate`) stay for files and requests that carry them.
//!
//! Exact arithmetic: units are whole hundredths of an hour (two decimals) and weights are whole
//! ten-thousandths (four decimals). A share is `units * weight / total weight`; the cents left
//! over are given one each to the largest remainders (ties by display order), so the shares of a
//! split always add back to the total.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const KIND: &str = "sam_top_down_v1";
/// A weight no one entered: every WBS element and activity weighs 1.
pub const DEFAULT_WEIGHT: &str = "1";
const WEIGHT_SCALE: u128 = 10_000;
const MAX_UNITS_CENTS: u128 = 1_000_000_000_000_000;
const MAX_WEIGHT: u128 = 1_000_000 * WEIGHT_SCALE;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wbs_weights: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activity_weights: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub estimates: Vec<Estimate>,
    /// The standard Estimation History (Save As in the Top Down Estimation window), in saving order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<SavedEstimate>,
}

/// Total units for one resource at the estimated WBS element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub resource_id: String,
    pub units_hours: String,
}

/// Units one activity gets for one resource.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub activity_id: String,
    pub resource_id: String,
    pub units_hours: String,
}

/// Units a WBS element is allotted for one resource (the compare view at WBS level).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WbsRow {
    pub wbs_id: String,
    pub resource_id: String,
    pub units_hours: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Estimate {
    pub id: String,
    pub name: String,
    pub scope_wbs: String,
    pub lines: Vec<Line>,
    /// The calculated spread as it was when the estimate was saved.
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skip {
    pub activity_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub rows: Vec<Row>,
    pub wbs_rows: Vec<WbsRow>,
    /// Activities under the scope that receive nothing, with the reason.
    pub skipped: Vec<Skip>,
    /// A WBS element whose units cannot be placed (no activity with a positive weight below it).
    pub unplaced: Vec<WbsRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    /// `weight` None puts the WBS element back to the default weight 1.
    SetWbsWeight { id: String, weight: Option<String> },
    SetActivityWeight { id: String, weight: Option<String> },
    SaveEstimate { id: String, name: String, scope_wbs: String, lines: Vec<Line>, replace: bool },
    RemoveEstimate { id: String },
    /// Spread the lines over the scope and write the units to the activities now.
    Apply { scope_wbs: String, lines: Vec<Line> },
    /// Write a saved estimate's saved rows to the activities.
    ApplySaved { id: String },
    /// The standard Apply in the Top Down Estimation window: spread the window's Adjusted Units to the assignments in scope.
    ApplyEstimate { input: EstimateInput },
    /// The standard Save As: keep the window's values under a name, with assumptions and notes, in the Estimation History.
    /// `date` is when it was saved (`YYYY-MM-DD HH:MM`, the planner's clock).
    SaveEstimateAs {
        name: String,
        #[serde(default)]
        notes: String,
        input: EstimateInput,
        date: String,
    },
    /// Estimation History > Apply: spread a saved estimate's values again over the project as it is now; the entry's
    /// date and Total Activities become this apply's.
    ApplyHistory { id: String, date: String },
    /// Estimation History > Delete.
    RemoveHistory { id: String },
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

fn parse_fixed(text: &str, decimals: u32, label: &str) -> Result<u128, String> {
    let mut parts = text.split('.');
    let whole = parts.next().unwrap_or("");
    let frac = parts.next();
    if text.len() > 24 || !is_digits(whole) || parts.next().is_some() || frac.is_some_and(|f| !is_digits(f) || f.len() as u32 > decimals) {
        return Err(format!("{label} must be an unsigned decimal with at most {decimals} decimals (no signs, spaces or exponents)"));
    }
    let mut value: u128 = whole.parse().map_err(|_| format!("{label} is too large"))?;
    let frac = frac.unwrap_or("");
    for i in 0..decimals as usize {
        let digit = frac.as_bytes().get(i).map_or(0, |b| u128::from(b - b'0'));
        value = value.checked_mul(10).and_then(|v| v.checked_add(digit)).ok_or_else(|| format!("{label} is too large"))?;
    }
    Ok(value)
}

/// An Est Weight cell ("1", "2.50", "0", XML "1.0") as SAM's stored weight: None for the default 1, else the
/// weight without trailing zeros. A weight SAM cannot hold exactly (a sign, an exponent, more than four decimals) is
/// refused.
pub fn weight_from_compat(text: &str) -> Result<Option<String>, String> {
    let mut text = text.trim().to_owned();
    if text.is_empty() {
        return Ok(None);
    }
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
        if text.is_empty() {
            text = "0".into();
        }
    }
    parse_weight(&text)?;
    Ok((text != DEFAULT_WEIGHT).then_some(text))
}

/// Units text ("12.5", "12.50") to hundredths of an hour.
pub fn parse_units(text: &str) -> Result<u128, String> {
    let v = parse_fixed(text, 2, "Units")?;
    if v > MAX_UNITS_CENTS {
        return Err("Units are too large".into());
    }
    Ok(v)
}

pub fn format_units(cents: u128) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// Weight text to ten-thousandths. Zero is allowed: the element then receives nothing.
pub fn parse_weight(text: &str) -> Result<u128, String> {
    let v = parse_fixed(text, 4, "Estimation weight")?;
    if v > MAX_WEIGHT {
        return Err("Estimation weight is too large".into());
    }
    Ok(v)
}

fn is_top_down(value: &Value) -> bool {
    value.get("kind").and_then(Value::as_str) == Some(KIND)
}

/// The stored weights and estimates; an empty document gives the defaults. A malformed or
/// duplicated record is retained and refused rather than overwritten.
pub fn read(doc: &ProjectDocument) -> Result<Store, String> {
    match doc.top_down.as_slice() {
        [] => Ok(Store::default()),
        [one] if is_top_down(one) => {
            let mut copy = one.clone();
            if let Some(map) = copy.as_object_mut() {
                map.remove("kind");
            }
            serde_json::from_value(copy).map_err(|_| "Unrecognized top-down estimation record retained; editing unavailable".to_string())
        }
        _ => Err("Unrecognized top-down estimation records retained; editing unavailable".into()),
    }
}

/// The stored form of a store: no entry for the defaults, else the one `sam_top_down_v1` record.
pub fn record(store: &Store) -> Result<Vec<Value>, String> {
    let mut value = serde_json::to_value(store).map_err(|e| e.to_string())?;
    if let Some(map) = value.as_object_mut() {
        map.insert("kind".into(), Value::String(KIND.into()));
    }
    Ok(if *store == Store::default() { Vec::new() } else { vec![value] })
}

pub fn write(doc: &mut ProjectDocument, store: &Store) -> Result<(), String> {
    doc.top_down = record(store)?;
    Ok(())
}

/// Validate the stored weights and estimates against the document.
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    let store = read(doc)?;
    for (id, w) in &store.wbs_weights {
        if !doc.input.wbs.iter().any(|n| &n.id == id) {
            return Err(format!("Estimation weight names unknown WBS {id}"));
        }
        parse_weight(w)?;
    }
    for (id, w) in &store.activity_weights {
        if !doc.input.activities.iter().any(|a| &a.id == id) {
            return Err(format!("Estimation weight names unknown activity {id}"));
        }
        parse_weight(w)?;
    }
    let mut ids = BTreeSet::new();
    for e in &store.estimates {
        if e.id.trim().is_empty() || e.name.trim().is_empty() || !ids.insert(e.id.to_ascii_lowercase()) {
            return Err("Saved estimates need a unique ID and a name".into());
        }
        check_lines(doc, &e.scope_wbs, &e.lines)?;
        for r in &e.rows {
            parse_units(&r.units_hours)?;
        }
    }
    // The Estimation History keeps its values whatever happens to the WBS and resources since (lists the entry;
    // applying it checks the scope then).
    let mut ids = BTreeSet::new();
    for h in &store.history {
        if h.id.trim().is_empty() || !ids.insert(h.id.to_ascii_lowercase()) {
            return Err("Saved top-down estimates need a unique ID".into());
        }
        check_saved_text(&h.name, &h.notes)?;
        check_values(&h.input)?;
        crate::wbs_details::valid_date(&h.date).map_err(|e| format!("Saved estimate {}: date {e}", h.name))?;
    }
    Ok(())
}

/// Estimate Name (1 to 120 characters) and Assumptions and Notes (at most 4,000) of a saved estimate.
pub fn check_saved_text(name: &str, notes: &str) -> Result<(), String> {
    let chars = name.trim().chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS {
        return Err(format!("An estimate needs an Estimate Name of 1 to {MAX_NAME_CHARS} characters"));
    }
    if notes.chars().count() > MAX_NOTES_CHARS {
        return Err(format!("Assumptions and Notes hold at most {MAX_NOTES_CHARS} characters"));
    }
    Ok(())
}

pub fn wbs_weight(store: &Store, id: &str) -> Result<u128, String> {
    parse_weight(store.wbs_weights.get(id).map_or(DEFAULT_WEIGHT, String::as_str))
}

pub fn activity_weight(store: &Store, id: &str) -> Result<u128, String> {
    parse_weight(store.activity_weights.get(id).map_or(DEFAULT_WEIGHT, String::as_str))
}

pub fn check_lines(doc: &ProjectDocument, scope: &str, lines: &[Line]) -> Result<(), String> {
    if !doc.input.wbs.iter().any(|n| n.id == scope) {
        return Err("Unknown WBS element to estimate".into());
    }
    if lines.is_empty() {
        return Err("Add at least one resource with units".into());
    }
    let mut seen = BTreeSet::new();
    for l in lines {
        let Some(resource) = doc.resource_directory.iter().find(|r| r.id == l.resource_id) else {
            return Err(format!("Unknown resource {}", l.resource_id));
        };
        if resource.resource_type == crate::workspace::ResourceType::Material {
            return Err(format!("Resource {} is Material; local assignments support Labor and Nonlabor hours only", l.resource_id));
        }
        if !seen.insert(l.resource_id.as_str()) {
            return Err(format!("Resource {} appears twice", l.resource_id));
        }
        parse_units(&l.units_hours)?;
    }
    Ok(())
}

/// Largest-remainder split of `amount` by `weights`; the result adds up to `amount` exactly.
/// All weights zero gives None.
fn split(amount: u128, weights: &[u128]) -> Option<Vec<u128>> {
    let total: u128 = weights.iter().sum();
    if total == 0 {
        return None;
    }
    let mut shares: Vec<u128> = weights.iter().map(|w| amount * w / total).collect();
    let mut order: Vec<usize> = (0..weights.len()).filter(|i| weights[*i] > 0).collect();
    order.sort_by_key(|i| (std::cmp::Reverse(amount * weights[*i] % total), *i));
    let left = amount - shares.iter().sum::<u128>();
    for i in order.into_iter().take(left as usize) {
        shares[i] += 1;
    }
    Some(shares)
}

/// An activity can take estimated units: not started or in progress, and a type SAM's local hour
/// assignments support (Task Dependent, or Resource Dependent with Fixed Units/Time). Milestones,
/// Level of Effort and WBS Summary activities, and other types, receive nothing and are listed.
pub fn takes_units(a: &crate::schedule::Activity) -> Result<(), &'static str> {
    match a.activity_type.as_str() {
        "start_milestone" | "finish_milestone" => return Err("Milestone"),
        "wbs_summary" => return Err("WBS Summary activity"),
        "level_of_effort" => return Err("Level of Effort activity"),
        "task_dependent" => {}
        "resource_dependent" if a.duration_type == "fixed_units_per_time" => {}
        _ => return Err("Activity type does not take local hour assignments"),
    }
    match a.status.as_str() {
        "not_started" => Ok(()),
        "in_progress" if a.duration_type == "fixed_duration" => Err("In progress with Fixed Duration & Units/Time"),
        "in_progress" => Ok(()),
        _ => Err("Completed"),
    }
}

/// The scope WBS element and every element below it, depth-first in document order (the scope first).
fn subtree<'a>(doc: &'a ProjectDocument, scope: &'a str) -> Result<Vec<&'a str>, String> {
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for n in &doc.input.wbs {
        if let Some(parent) = n.parent.as_deref() {
            children.entry(parent).or_default().push(n.id.as_str());
        }
    }
    let mut out: Vec<&str> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut stack = vec![scope];
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            return Err("WBS hierarchy contains a cycle".into());
        }
        out.push(id);
        if let Some(c) = children.get(id) {
            stack.extend(c.iter().rev().copied());
        }
    }
    Ok(out)
}

/// Spread `total` from the first element of `tree` (the scope) down to the eligible activities, recording each WBS
/// element's allotment (and what cannot be placed) under `label`; the result is each eligible activity's share.
///
/// A WBS element splits its units among its peers: each child WBS element that has an eligible activity somewhere
/// below it (peer weight = the element's estimation weight) and each eligible activity placed directly in it (peer
/// weight = the activity's estimation weight). Zero-weight peers get nothing; an element with no positive-weight peer
/// is reported in `unplaced`.
fn spread<'a>(
    doc: &'a ProjectDocument, store: &Store, tree: &[&'a str], eligible: &BTreeMap<&'a str, Vec<(&'a str, u128)>>, total: u128, label: &str,
    out: &mut Plan,
) -> Result<BTreeMap<&'a str, u128>, String> {
    let mut units = BTreeMap::new();
    let Some(&scope) = tree.first() else { return Ok(units) };
    let in_tree: BTreeSet<&str> = tree.iter().copied().collect();
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for n in &doc.input.wbs {
        if let Some(parent) = n.parent.as_deref()
            && in_tree.contains(parent)
        {
            children.entry(parent).or_default().push(n.id.as_str());
        }
    }
    // Which elements have an eligible activity at or below them.
    let mut has: BTreeSet<&str> = BTreeSet::new();
    for id in tree.iter().rev() {
        if eligible.contains_key(id) || children.get(id).is_some_and(|c| c.iter().any(|k| has.contains(k))) {
            has.insert(*id);
        }
    }
    let mut work = vec![(scope, total)];
    while let Some((id, amount)) = work.pop() {
        out.wbs_rows.push(WbsRow { wbs_id: id.to_string(), resource_id: label.to_string(), units_hours: format_units(amount) });
        // Peers in a stable order: child WBS elements first, then activities.
        let kids: Vec<&str> = children.get(id).map(|c| c.iter().copied().filter(|k| has.contains(k)).collect()).unwrap_or_default();
        let acts: &[(&str, u128)] = eligible.get(id).map_or(&[], Vec::as_slice);
        let mut weights = Vec::new();
        for k in &kids {
            weights.push(wbs_weight(store, k)?);
        }
        weights.extend(acts.iter().map(|(_, w)| *w));
        let Some(shares) = split(amount, &weights) else {
            if amount > 0 {
                out.unplaced.push(WbsRow { wbs_id: id.to_string(), resource_id: label.to_string(), units_hours: format_units(amount) });
            }
            continue;
        };
        for ((act, _), share) in acts.iter().zip(shares.iter().skip(kids.len())) {
            units.insert(*act, *share);
        }
        let mut next: Vec<(&str, u128)> = kids.iter().copied().zip(shares.iter().copied()).collect();
        next.reverse();
        work.extend(next);
    }
    Ok(units)
}

/// Spread each line's units from the scope WBS element to its activities (SAM's per-resource estimate; see `spread`
/// for the rule).
pub fn plan(doc: &ProjectDocument, scope: &str, lines: &[Line]) -> Result<Plan, String> {
    check_lines(doc, scope, lines)?;
    let store = read(doc)?;
    let tree = subtree(doc, scope)?;
    let in_scope: BTreeSet<&str> = tree.iter().copied().collect();
    let mut out = Plan::default();
    let mut eligible: BTreeMap<&str, Vec<(&str, u128)>> = BTreeMap::new();
    for a in &doc.input.activities {
        if !in_scope.contains(a.wbs.as_str()) {
            continue;
        }
        if let Err(reason) = takes_units(a) {
            out.skipped.push(Skip { activity_id: a.id.clone(), reason: reason.into() });
            continue;
        }
        let w = activity_weight(&store, &a.id)?;
        if w == 0 {
            out.skipped.push(Skip { activity_id: a.id.clone(), reason: "Estimation weight 0".into() });
            continue;
        }
        eligible.entry(a.wbs.as_str()).or_default().push((a.id.as_str(), w));
    }
    let mut activity_units: BTreeMap<(&str, &str), u128> = BTreeMap::new();
    for line in lines {
        let total = parse_units(&line.units_hours)?;
        for (act, cents) in spread(doc, &store, &tree, &eligible, total, &line.resource_id, &mut out)? {
            activity_units.insert((act, line.resource_id.as_str()), cents);
        }
    }
    for a in &doc.input.activities {
        for line in lines {
            if let Some(cents) = activity_units.get(&(a.id.as_str(), line.resource_id.as_str())) {
                out.rows.push(Row { activity_id: a.id.clone(), resource_id: line.resource_id.clone(), units_hours: format_units(*cents) });
            }
        }
    }
    Ok(out)
}

// ---- The standard Top Down Estimation window ----
//
// help (Top Down Estimation dialog box; Performing Top-down Estimation; Performing top-down
// estimations using prior experience; Applying Saved Top-Down Estimations; Function Point Estimation dialog box;
// The window estimates one total of labor or nonlabor units for a WBS element (the project's own element estimates the
// whole project), optionally only the activities assigned one resource; the units come from prior experience or from
// function points, optionally adjusted by a percent; Apply spreads them down the WBS by estimation weight and writes
// the remaining units of the assignments in scope; Save As keeps the values under a name with assumptions and notes,
// and History applies or deletes a saved one.

/// Which resource units the window estimates ("Resource Units To Estimate"; the standard behaviour opens on Estimate Labor).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    #[default]
    Labor,
    Nonlabor,
}

impl UnitKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Labor => "Labor",
            Self::Nonlabor => "Nonlabor",
        }
    }

    pub fn matches(self, resource_type: crate::workspace::ResourceType) -> bool {
        use crate::workspace::ResourceType as T;
        matches!((self, resource_type), (Self::Labor, T::Labor) | (Self::Nonlabor, T::Nonlabor))
    }
}

/// How the units are estimated ("Estimation Method"; the standard behaviour opens on Prior Experience).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    #[default]
    PriorExperience,
    FunctionPoint,
}

impl Method {
    pub fn label(self) -> &'static str {
        match self {
            Self::PriorExperience => "Prior Experience",
            Self::FunctionPoint => "Function Point",
        }
    }
}

/// Total Degree of Influence: 14 general system characteristics, each rated 0 to 5.
pub const MAX_DEGREE_OF_INFLUENCE: u128 = 70;

/// Admin Preferences > Time Periods Hours/Month of a new database (172.0), in tenths.
pub const DEFAULT_HOURS_PER_MONTH_TENTHS: u32 = 1_720;

fn default_hours_per_month() -> u32 {
    DEFAULT_HOURS_PER_MONTH_TENTHS
}

/// The Function Point Estimation window's values:
/// Final FP Count = UFP X ( 0.65 + (0.01 X TDI )) as the window prints it; Average Productivity is in Function Points
/// / Person Month, so Estimated Units = Final Adjusted Function Point Count / Average Productivity person months, in
/// hours at the Admin Preferences Hours/Month (0 while the productivity is 0, as the window opens).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FunctionPoints {
    /// Unadjusted Function Point Count (UFP), at most two decimals.
    pub unadjusted_count: String,
    /// Total Degree of Influence (TDI), a whole number 0 to 70.
    pub total_degree_of_influence: String,
    /// Average Productivity (Function Points / Person Month), at most four decimals.
    pub average_productivity: String,
    /// The Hours/Month a person month was taken as when the units were figured (tenths of an hour), so a saved
    /// estimate gives the same units later.
    #[serde(default = "default_hours_per_month")]
    pub hours_per_month_tenths: u32,
}

impl Default for FunctionPoints {
    /// The window as expected: every value 0.
    fn default() -> Self {
        Self {
            unadjusted_count: "0".into(),
            total_degree_of_influence: "0".into(),
            average_productivity: "0".into(),
            hours_per_month_tenths: DEFAULT_HOURS_PER_MONTH_TENTHS,
        }
    }
}

/// The Data & Transactions window's elements, in its
/// order, with their weights for Low, Average and High complexity.
pub const FUNCTION_TYPES: [(&str, [u128; 3]); 5] = [
    ("Internal Logical File (ILF)", [7, 10, 15]),
    ("External Interface File (EIF)", [5, 7, 10]),
    ("External Input (EI)", [3, 4, 6]),
    ("External Output (EO)", [4, 5, 7]),
    ("External Inquiry (EQ)", [3, 4, 6]),
];

/// The complexity columns of the count.
pub const COMPLEXITY: [&str; 3] = ["Low", "Average", "High"];

/// The System Characteristics window's 14 characteristics, in its order (the 25.12 release TfrmEstCmplx, capture
pub const SYSTEM_CHARACTERISTICS: [&str; 14] = [
    "Distributed Data Processing",
    "Heavily Used Configuration",
    "Performance",
    "Transaction Rate",
    "Installation Ease",
    "Online Update",
    "Complex Processing",
    "Operational Ease",
    "End-user Efficiency",
    "Facilitate Change",
    "Multiple Sites",
    "Reusability",
    "On-line Data Entry",
    "Data Communications",
];

/// The rating every characteristic starts at in that window (capture: all 3, TDI 42 out of 70).
pub const DEFAULT_RATING: u8 = 3;

/// The Unadjusted Function Point Count of whole counts by function type (rows of `FUNCTION_TYPES`) and complexity.
pub fn unadjusted_count(counts: &[[u32; 3]; 5]) -> u128 {
    FUNCTION_TYPES.iter().zip(counts).map(|((_, weights), row)| (0..3).map(|i| weights[i] * u128::from(row[i])).sum::<u128>()).sum()
}

/// The Total Degree of Influence of the 14 ratings (rows of `SYSTEM_CHARACTERISTICS`), each 0 to 5.
pub fn degree_of_influence(ratings: &[u8; 14]) -> Result<u128, String> {
    ratings
.iter()
.zip(SYSTEM_CHARACTERISTICS)
.map(|(rating, name)| if *rating > 5 { Err(format!("{name} is rated 0 to 5")) } else { Ok(u128::from(*rating)) })
.sum()
}

/// `n / d` rounded half up.
fn half_up(n: u128, d: u128) -> u128 {
    (n * 2 + d) / (2 * d)
}

impl FunctionPoints {
    /// UFP in hundredths, TDI, and productivity in ten-thousandths.
    fn parts(&self) -> Result<(u128, u128, u128), String> {
        let ufp = parse_fixed(self.unadjusted_count.trim(), 2, "Unadjusted Function Point Count")?;
        let tdi = parse_fixed(self.total_degree_of_influence.trim(), 0, "Total Degree of Influence")?;
        if tdi > MAX_DEGREE_OF_INFLUENCE {
            return Err("Total Degree of Influence is 0 to 70 (14 characteristics, each rated 0 to 5)".into());
        }
        let productivity = parse_fixed(self.average_productivity.trim(), 4, "Average Productivity")?;
        if ufp > MAX_UNITS_CENTS || productivity > MAX_WEIGHT {
            return Err("Function point values are too large".into());
        }
        if !(1..=7_440).contains(&self.hours_per_month_tenths) {
            return Err("Hours/Month must be between 0.1 and 744".into());
        }
        Ok((ufp, tdi, productivity))
    }

    /// Final Adjusted Function Point Count, in hundredths (half up).
    pub fn final_count(&self) -> Result<u128, String> {
        let (ufp, tdi, _) = self.parts()?;
        Ok(half_up(ufp * (65 + tdi), 100))
    }

    /// Estimated Units in hundredths of an hour, half up from the exact quotient (not from the rounded count): the Final
    /// Adjusted Function Point Count over the Average Productivity, in person months of `hours_per_month_tenths`.
    pub fn estimated_units(&self) -> Result<u128, String> {
        let (ufp, tdi, productivity) = self.parts()?;
        if productivity == 0 {
            return Ok(0);
        }
        // ufp / 100 x (65 + tdi) / 100 function points, / (productivity / 10_000) person months,
        // x hours_per_month_tenths / 10 hours, x 100 hundredths.
        let cents = half_up(ufp * (65 + tdi) * u128::from(self.hours_per_month_tenths) * 10, productivity);
        if cents > MAX_UNITS_CENTS {
            return Err("Estimated Units are too large".into());
        }
        Ok(cents)
    }
}

/// The Top Down Estimation window's values: what to estimate (the WBS element, labor or nonlabor, optionally one
/// resource) and how many units (the method's units and the adjustment).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EstimateInput {
    pub scope_wbs: String,
    #[serde(default)]
    pub kind: UnitKind,
    /// The Resource field: only the activities assigned this resource are estimated, and only its assignments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<String>,
    #[serde(default)]
    pub method: Method,
    /// Prior Experience's Estimated Units (hours, two decimals); kept, unused, while Function Point is chosen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub estimated_units: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function_points: Option<FunctionPoints>,
    /// "Apply adjustment" marked: the percent added to the estimate (the standard example: 400.00h with 50 % gives
    /// 600.00h), at most two decimals; a negative percent takes units away, down to -100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustment_percent: Option<String>,
}

impl EstimateInput {
    /// The chosen method's Estimated Units, in hundredths of an hour.
    pub fn method_units(&self) -> Result<u128, String> {
        match self.method {
            Method::PriorExperience => parse_units(self.estimated_units.trim()),
            Method::FunctionPoint => self.function_points.as_ref().ok_or("Enter the function points first (Function Points...)")?.estimated_units(),
        }
    }

    /// Adjusted Units in hundredths of an hour: the Estimated Units plus the adjustment percent of them (half up), or
    /// the Estimated Units without an adjustment.
    pub fn adjusted_units(&self) -> Result<u128, String> {
        let units = self.method_units()?;
        let Some(text) = &self.adjustment_percent else { return Ok(units) };
        let text = text.trim();
        let (negative, digits) = text.strip_prefix('-').map_or((false, text), |rest| (true, rest));
        let percent = parse_fixed(digits, 2, "Adjustment percent")?;
        if negative && percent > 10_000 {
            return Err("An adjustment below -100 % would leave negative units".into());
        }
        if percent > 100_000_000 {
            return Err("Adjustment percent is too large".into());
        }
        let factor = if negative { 10_000 - percent } else { 10_000 + percent };
        let adjusted = half_up(units * factor, 10_000);
        if adjusted > MAX_UNITS_CENTS {
            return Err("Adjusted Units are too large".into());
        }
        Ok(adjusted)
    }
}

/// A saved estimate as the standard behaviour keeps one (Save As, then History; XER PROJEST): its name, assumptions and notes, the window's
/// values, the activities that qualified, and when it was saved or last applied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedEstimate {
    /// SAM's key for the entry (the standard proj_est_id): 1, 2, 3... in saving order.
    pub id: String,
    pub name: String,
    /// Assumptions and Notes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    pub input: EstimateInput,
    /// Total Activities when it was saved or last applied.
    pub total_activities: usize,
    /// When it was saved or last applied, `YYYY-MM-DD HH:MM`.
    pub date: String,
    /// Applied at least once (PROJEST.applied_flag).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub applied: bool,
}

// ---- The standard Estimation History in XER ----
//
// The 22.12 release and 25.12 keep the Estimation History in PROJEST (ppmSchema.xml; the standard XER Import/Export Data Map
// "PROJEST - (Estimate History)", the standard behaviour only). Columns in the order the XER writes them (the schema's, the
// same in both releases): proj_est_id, proj_id, wbs_id, applied_flag, rsrc_type, est_type, est_name, rsrc_id,
// bu_cmplx_value, adj_mult_pct, fp_cnt, fp_cmplx_value, fp_unadj_cnt, est_task_cnt, fp_prod_avg_value, est_qty,
// est_date, est_notes. The standard map names them: Applied, Method, Estimate Name, Size/Complexity, Adjustment Factor,
// Final Adjusted FP Count, Total Degree of Influence, Unadjusted FP Count, Total Activities, FP/Person-Month,
// Estimated Units, Date, Assumptions & Notes. fp_cnt, fp_cmplx_value, fp_unadj_cnt and adj_mult_pct are whole numbers
// in the standard database; est_qty is the unadjusted estimated units.

/// PROJEST column order (the 22.12 release and 25.12).
pub const PROJEST_COLUMNS: [&str; 18] = [
    "proj_est_id", "proj_id", "wbs_id", "applied_flag", "rsrc_type", "est_type", "est_name", "rsrc_id", "bu_cmplx_value",
    "adj_mult_pct", "fp_cnt", "fp_cmplx_value", "fp_unadj_cnt", "est_task_cnt", "fp_prod_avg_value", "est_qty", "est_date",
    "est_notes",
];

/// PROJEST.est_type codes SAM writes for its two methods. Not captured yet (the schema describes the values as "top-down
/// function point, top-down user-defined or bottom-up" without naming them): the capture of an export with a saved
/// names function points as Function Point and any other top-down code as Prior Experience.
pub const EST_TYPE_FUNCTION_POINT: &str = "ET_TopDownFP";
pub const EST_TYPE_PRIOR_EXPERIENCE: &str = "ET_TopDownUser";

impl Method {
    /// PROJEST.est_type of the method.
    pub fn compat_code(self) -> &'static str {
        match self {
            Self::PriorExperience => EST_TYPE_PRIOR_EXPERIENCE,
            Self::FunctionPoint => EST_TYPE_FUNCTION_POINT,
        }
    }

    /// The method of a PROJEST.est_type code; a bottom-up estimate (which SAM's window does not make) is refused.
    pub fn from_compat(code: &str) -> Result<Self, String> {
        let lower = code.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return Err("has no method (est_type)".into());
        }
        if lower.contains("bottom") || lower == "bu" || lower.ends_with("_bu") {
            return Err(format!("is a bottom-up estimate ({code:?}); SAM's Top Down Estimation holds top-down estimates only"));
        }
        Ok(if lower.contains("fp") || lower.contains("func") || lower.contains("point") { Self::FunctionPoint } else { Self::PriorExperience })
    }
}

impl UnitKind {
    /// PROJEST.rsrc_type (the standard resource type codes).
    pub fn compat_code(self) -> &'static str {
        match self {
            Self::Labor => "RT_Labor",
            Self::Nonlabor => "RT_Equip",
        }
    }

    pub fn from_compat(code: &str) -> Result<Self, String> {
        match code.trim() {
            "" | "RT_Labor" => Ok(Self::Labor),
            "RT_Equip" => Ok(Self::Nonlabor),
            other => Err(format!("estimates {other:?} units; SAM's Top Down Estimation estimates labor or nonlabor units")),
        }
    }
}

/// A number cell ("400", "400.5", "1.25E2" is refused) as decimal text with at most `places` decimals, half up.
pub fn number_from_compat(text: &str, places: u32, label: &str) -> Result<String, String> {
    let text = text.trim();
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |rest| (true, rest));
    if negative {
        return Err(format!("{label} {text:?} is negative"));
    }
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !part.bytes().all(|b| b.is_ascii_digit()) || digits.len() > 30 {
        return Err(format!("{label} {text:?} is not a plain number"));
    }
    let keep = (places as usize).min(part.len());
    let mut value: u128 = format!("{whole}{}", &part[..keep]).parse().map_err(|_| format!("{label} {text:?} is too large"))?;
    value *= 10u128.pow(places - keep as u32);
    if part.len() > keep && part.as_bytes()[keep] >= b'5' {
        value += 1;
    }
    let scale = 10u128.pow(places);
    let (w, mut f) = (value / scale, format!("{:0width$}", value % scale, width = places as usize));
    while f.ends_with('0') {
        f.pop();
    }
    Ok(if f.is_empty() { w.to_string() } else { format!("{w}.{f}") })
}

/// Decimal text rounded half up to a whole number (PROJEST's integer columns).
pub fn whole_for_compat(text: &str) -> String {
    number_from_compat(text, 0, "value").unwrap_or_else(|_| text.trim().to_owned())
}

/// Longest estimate name and Assumptions and Notes text SAM keeps.
pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_NOTES_CHARS: usize = 4_000;

/// The window's read-only Total Activities and Current Units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub total_activities: usize,
    /// Hundredths of an hour.
    pub current_units: u128,
}

/// Units text of any scale to hundredths, half up.
fn cents_of(text: &str) -> Result<u128, String> {
    let (value, scale) = crate::costs::decimal(text)?;
    Ok(if scale <= 2 { value * 10u128.pow(2 - scale) } else { half_up(value, 10u128.pow(scale - 2)) })
}

/// The activity's assignments in the estimate's scope (recognized local assignments of a labor or nonlabor resource as
/// chosen, and only the chosen resource's when one is chosen), each with its remaining units in hundredths and whether
/// it carries a distribution. An assignment SAM cannot read is `Err`.
fn in_scope(doc: &ProjectDocument, activity: &crate::schedule::Activity, input: &EstimateInput) -> Result<Vec<(String, u128, bool)>, String> {
    let mut out = Vec::new();
    for value in &activity.resources {
        if !crate::assignments::ResourceAssignment::recognized(value) {
            continue;
        }
        let row = crate::assignments::ResourceAssignment::read(value)?;
        if input.resource_id.as_ref().is_some_and(|id| *id != row.resource_id) {
            continue;
        }
        let Some(resource) = doc.resource_directory.iter().find(|r| r.id == row.resource_id) else { continue };
        if !input.kind.matches(resource.resource_type) {
            continue;
        }
        out.push((row.resource_id.clone(), cents_of(&row.remaining_units_hours)?, row.distribution.is_some()));
    }
    Ok(out)
}

/// The WBS element and resource exist, and the resource is of the kind estimated.
fn check_scope(doc: &ProjectDocument, input: &EstimateInput) -> Result<(), String> {
    if !doc.input.wbs.iter().any(|n| n.id == input.scope_wbs) {
        return Err("Unknown WBS element to estimate".into());
    }
    if let Some(id) = &input.resource_id {
        let resource = doc.resource_directory.iter().find(|r| r.id == *id).ok_or_else(|| format!("Unknown resource {id}"))?;
        if !input.kind.matches(resource.resource_type) {
            return Err(format!("Resource {id} is not a {} resource", input.kind.label().to_lowercase()));
        }
    }
    Ok(())
}

/// The window's values are complete: the scope, and units the method and the adjustment can give.
pub fn check_input(doc: &ProjectDocument, input: &EstimateInput) -> Result<(), String> {
    check_scope(doc, input)?;
    check_values(input)
}

/// The values alone (no document): every number the window holds reads, and the method and adjustment give units.
pub fn check_values(input: &EstimateInput) -> Result<(), String> {
    if let Some(points) = &input.function_points {
        points.parts()?;
    }
    if !input.estimated_units.trim().is_empty() {
        parse_units(input.estimated_units.trim())?;
    }
    input.adjusted_units().map(|_| ())
}

/// project's element, no resource) shows Current Units 136, the remaining labor units of its not-completed activities
/// (8 + 48 + 56 + 8 + 16), and Total Activities 7, its not-completed activities less one: here the milestones are left
/// out (whether the standard behaviour leaves out the finish milestone, the Level of Effort or the WBS Summary activity of that project is
/// asked of capture B). With a resource chosen, only the activities assigned that resource count.
pub fn summary(doc: &ProjectDocument, input: &EstimateInput) -> Result<Summary, String> {
    check_scope(doc, input)?;
    let subtree: BTreeSet<&str> = subtree(doc, &input.scope_wbs)?.into_iter().collect();
    let mut out = Summary::default();
    for a in &doc.input.activities {
        if !subtree.contains(a.wbs.as_str()) || a.status == "completed" || matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone") {
            continue;
        }
        let assignments = in_scope(doc, a, input).unwrap_or_default();
        if input.resource_id.is_some() && assignments.is_empty() {
            continue;
        }
        out.total_activities += 1;
        out.current_units += assignments.iter().map(|(_, units, _)| *units).sum::<u128>();
    }
    Ok(out)
}

/// The standard Apply: the Adjusted Units spread down the WBS by estimation weight (as `plan` spreads one line) to the
/// activities that can take units and have an assignment in scope; an activity's share is split among those
/// assignments by their current remaining units (evenly when all are zero). the database help: "remaining labor/nonlabor
/// units are updated for activities that are not started or are in progress and activity resource assignments within
/// the estimation scope"; no assignment is added.
pub fn plan_estimate(doc: &ProjectDocument, input: &EstimateInput) -> Result<Plan, String> {
    check_input(doc, input)?;
    let total = input.adjusted_units()?;
    let store = read(doc)?;
    let tree = subtree(doc, &input.scope_wbs)?;
    let in_tree: BTreeSet<&str> = tree.iter().copied().collect();
    let mut out = Plan::default();
    let mut eligible: BTreeMap<&str, Vec<(&str, u128)>> = BTreeMap::new();
    let mut assignments_of: BTreeMap<&str, Vec<(String, u128)>> = BTreeMap::new();
    for a in &doc.input.activities {
        if !in_tree.contains(a.wbs.as_str()) {
            continue;
        }
        let skip = |out: &mut Plan, reason: String| out.skipped.push(Skip { activity_id: a.id.clone(), reason });
        if let Err(reason) = takes_units(a) {
            skip(&mut out, reason.into());
            continue;
        }
        if a.resources.iter().any(|v| !crate::assignments::ResourceAssignment::recognized(v)) {
            skip(&mut out, "Has an assignment SAM cannot edit".into());
            continue;
        }
        let assignments = match in_scope(doc, a, input) {
            Ok(rows) => rows,
            Err(_) => {
                skip(&mut out, "Has an assignment SAM cannot edit".into());
                continue;
            }
        };
        let twice = {
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            assignments.iter().find(|(resource, _, _)| !seen.insert(resource.as_str())).map(|(resource, _, _)| resource.clone())
        };
        if let Some(twice) = twice {
            skip(&mut out, format!("Assigned {twice} twice; SAM's Apply writes one assignment per resource"));
            continue;
        }
        if assignments.is_empty() {
            skip(&mut out, match &input.resource_id {
                Some(id) => format!("Not assigned {id}"),
                None => format!("No {} assignment", input.kind.label().to_lowercase()),
            });
            continue;
        }
        if assignments.iter().any(|(_, _, distributed)| *distributed) {
            skip(&mut out, "Assignment has a distribution; clear it first".into());
            continue;
        }
        let w = activity_weight(&store, &a.id)?;
        if w == 0 {
            skip(&mut out, "Estimation weight 0".into());
            continue;
        }
        eligible.entry(a.wbs.as_str()).or_default().push((a.id.as_str(), w));
        assignments_of.insert(a.id.as_str(), assignments.into_iter().map(|(resource, units, _)| (resource, units)).collect());
    }
    let label = input.resource_id.clone().unwrap_or_else(|| input.kind.label().to_owned());
    let units = spread(doc, &store, &tree, &eligible, total, &label, &mut out)?;
    for a in &doc.input.activities {
        let (Some(share), Some(assignments)) = (units.get(a.id.as_str()), assignments_of.get(a.id.as_str())) else { continue };
        let by_remaining: Vec<u128> = assignments.iter().map(|(_, units)| *units).collect();
        let parts = split(*share, &by_remaining).or_else(|| split(*share, &vec![1; assignments.len()])).unwrap_or_default();
        for ((resource, _), part) in assignments.iter().zip(parts) {
            out.rows.push(Row { activity_id: a.id.clone(), resource_id: resource.clone(), units_hours: format_units(part) });
        }
    }
    Ok(out)
}
