//! The enterprise (global) funding source dictionary (RESOURCES-012, SAM's own specification: The 22.12 release
//! behaviour is not retained, so only the rules below are claimed). One revisioned document for the
//! whole workspace or server. A project's funding source may name one entry of it through
//! `Record::Source.enterprise_id`; the dictionary never rewrites a project.
//!
//! Each source has an id, a name, an optional parent (an exact reference, no cycles) and an optional
//! default share percent (the same exact-decimal rules as an allocation share). The default is only an
//! entered suggestion: it never derives an allocation share or amount.
use crate::finance::Record;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Most sources one dictionary holds.
pub const MAX_SOURCES: usize = 500;
/// Parent chains deeper than this are refused (also bounds cycle checks).
pub const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub parent_id: Option<String>,
    /// Suggested allocation share in percent; absent when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_share_percent: Option<String>,
    /// The fund's total amount (FIN-BUDGET-3, funding source allocation); the enterprise report sets the
    /// projects' funding that names this source against it. Absent when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<crate::costs::Money>,
    /// The standard notes of the funding source (its General pane under the list, edited in the standard HTML editor; screenblk): the
    /// sanitized HTML, as the standard behaviour keeps fund_descr. Absent when there are none, so dictionaries saved before it read and
    /// digest as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// An EPS node's budget (FIN-BUDGET-3, EPS Budget Log: original and current budget). The enterprise report
/// distributes it over the node's child EPS nodes and projects.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EpsBudget {
    pub node_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub original: Option<crate::costs::Money>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub current: Option<crate::costs::Money>,
}

/// One period of an enterprise financial period calendar: inclusive civil dates.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EnterprisePeriod {
    pub id: String,
    pub name: String,
    pub start: String,
    pub end: String,
}

/// An enterprise financial period calendar (FIN-BUDGET-3, the 22.12 release Admin > Financial Period Calendars). A
/// project copies it into its own financial calendar and periods; the dictionary never rewrites a project.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EnterpriseCalendar {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub periods: Vec<EnterprisePeriod>,
    /// The standard Default calendar: the one a new or imported project takes (`default_calendar`). At most one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
}

impl EnterpriseCalendar {
    /// The project finance records that copy this calendar: one calendar and its periods, with the same IDs.
    pub fn project_records(&self) -> Vec<Record> {
        let mut out = vec![Record::Calendar { id: self.id.clone(), name: self.name.clone(), default: self.default }];
        for p in &self.periods {
            out.push(Record::Period { id: p.id.clone(), calendar_id: self.id.clone(), name: p.name.clone(), start: p.start.clone(), end: p.end.clone() });
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dictionary {
    #[serde(default)]
    pub sources: Vec<Source>,
    /// EPS budgets (FIN-BUDGET-3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eps_budgets: Vec<EpsBudget>,
    /// Enterprise financial period calendars (FIN-BUDGET-3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub period_calendars: Vec<EnterpriseCalendar>,
}

/// Revision 0 is the empty dictionary and is not stored.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    pub revision: i64,
    pub dictionary: Dictionary,
}

/// The complete new dictionary, saved only if the saved revision is still `expected_revision`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub dictionary: Dictionary,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    pub after: Saved,
    pub lines: Vec<String>,
}

fn id_ok(s: &str) -> Result<(), String> {
    crate::expenses::identity(s)
.map_err(|_| format!("The funding source ID {s:?} needs 1-40 ASCII letters, digits, dots, underscores or hyphens."))
}

fn name_ok(s: &str) -> Result<(), String> {
    if s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control) {
        return Err("A funding source name is 1-256 UTF-8 bytes without control characters.".into());
    }
    Ok(())
}

impl Dictionary {
    pub fn validate(&self) -> Result<(), String> {
        if self.sources.len() > MAX_SOURCES {
            return Err(format!("A funding source dictionary holds at most {MAX_SOURCES} sources."));
        }
        let mut folded = BTreeSet::new();
        for s in &self.sources {
            id_ok(&s.id)?;
            name_ok(&s.name)?;
            if !folded.insert(s.id.to_ascii_lowercase()) {
                return Err(format!("The funding source ID {} is used twice (letter case does not distinguish IDs).", s.id));
            }
            if let Some(share) = &s.default_share_percent {
                crate::finance_funding::validate_share(share).map_err(|e| format!("Source {}: {e}", s.id))?;
            }
            if let Some(amount) = &s.amount {
                amount.validate().map_err(|e| format!("Source {}: {e}", s.id))?;
            }
            // The notes are formatted text SAM's sanitizer accepts (screenblk; the standard HTML notes).
            if let Some(notes) = &s.description {
                crate::rich_text::sanitize(notes).map_err(|e| format!("Source {}: the notes: {e}", s.id))?;
            }
        }
        let mut nodes = BTreeSet::new();
        for b in &self.eps_budgets {
            id_ok(&b.node_id).map_err(|_| format!("EPS budget node {:?} is not an EPS node ID", b.node_id))?;
            if !nodes.insert(b.node_id.to_ascii_lowercase()) {
                return Err(format!("EPS node {} has two budgets", b.node_id));
            }
            for m in [&b.original, &b.current].into_iter().flatten() {
                m.validate().map_err(|e| format!("EPS budget {}: {e}", b.node_id))?;
            }
            if let (Some(o), Some(c)) = (&b.original, &b.current) {
                if o.currency != c.currency {
                    return Err(format!("EPS budget {}: original and current budget use one currency", b.node_id));
                }
            }
        }
        if self.period_calendars.iter().filter(|c| c.default).count() > 1 {
            return Err("Only one financial period calendar can be the default".into());
        }
        let mut calendars = BTreeSet::new();
        for c in &self.period_calendars {
            id_ok(&c.id).map_err(|_| format!("Financial calendar ID {:?} needs 1-40 ASCII letters, digits, dots, underscores or hyphens", c.id))?;
            name_ok(&c.name).map_err(|_| format!("Financial calendar {} needs a name of 1-256 bytes", c.id))?;
            if !calendars.insert(c.id.to_ascii_lowercase()) {
                return Err(format!("The financial calendar ID {} is used twice", c.id));
            }
            // Periods follow the project rules: unique IDs, real dates, start on or before end, no overlap.
            let mut ids = BTreeSet::new();
            let mut spans = vec![];
            for p in &c.periods {
                id_ok(&p.id).map_err(|_| format!("Financial calendar {}: period ID {:?} needs 1-40 ASCII letters, digits, dots, underscores or hyphens", c.id, p.id))?;
                name_ok(&p.name).map_err(|_| format!("Financial calendar {}: period {} needs a name of 1-256 bytes", c.id, p.id))?;
                if !ids.insert(p.id.to_ascii_lowercase()) {
                    return Err(format!("Financial calendar {}: period ID {} is used twice", c.id, p.id));
                }
                let (start, end) = (crate::finance::date(&p.start)?, crate::finance::date(&p.end)?);
                if start > end {
                    return Err(format!("Financial calendar {}: period {} ends before it starts", c.id, p.id));
                }
                spans.push((start, end, p.id.as_str()));
            }
            spans.sort();
            for pair in spans.windows(2) {
                if pair[1].0 <= pair[0].1 {
                    return Err(format!("Financial calendar {}: periods {} and {} overlap", c.id, pair[0].2, pair[1].2));
                }
            }
        }
        let parents: BTreeMap<&str, Option<&str>> =
            self.sources.iter().map(|s| (s.id.as_str(), s.parent_id.as_deref())).collect();
        for s in &self.sources {
            let mut at = s.parent_id.as_deref();
            let mut depth = 0;
            while let Some(cursor) = at {
                if cursor == s.id {
                    return Err(format!("Funding source {} is its own ancestor.", s.id));
                }
                let Some(next) = parents.get(cursor) else {
                    return Err(format!("Funding source {} has an unknown parent {cursor}.", s.id));
                };
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(format!("Funding source {} is nested deeper than {MAX_DEPTH} levels.", s.id));
                }
                at = *next;
            }
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    /// Plain-words differences from `before`, in id order (empty when identical).
    pub fn differences(&self, before: &Dictionary) -> Vec<String> {
        let old: BTreeMap<&str, &Source> = before.sources.iter().map(|s| (s.id.as_str(), s)).collect();
        let new: BTreeMap<&str, &Source> = self.sources.iter().map(|s| (s.id.as_str(), s)).collect();
        let none = |v: &Option<String>| v.clone().unwrap_or_else(|| "none".into());
        let mut lines = Vec::new();
        for (id, s) in &new {
            match old.get(id) {
                None => {
                    let mut text = format!("Add funding source {id}: {}", s.name);
                    if let Some(p) = &s.parent_id {
                        text.push_str(&format!(", under {p}"));
                    }
                    if let Some(d) = &s.default_share_percent {
                        text.push_str(&format!(", default share {d}%"));
                    }
                    lines.push(text);
                }
                Some(o) => {
                    if o.name != s.name {
                        lines.push(format!("Funding source {id}: name {:?} to {:?}", o.name, s.name));
                    }
                    if o.parent_id != s.parent_id {
                        lines.push(format!("Funding source {id}: parent {} to {}", none(&o.parent_id), none(&s.parent_id)));
                    }
                    if o.default_share_percent != s.default_share_percent {
                        lines.push(format!(
                            "Funding source {id}: default share {} to {}",
                            none(&o.default_share_percent),
                            none(&s.default_share_percent)
));
                    }
                }
            }
        }
        for (id, s) in &old {
            if !new.contains_key(id) {
                lines.push(format!("Remove funding source {id}: {}", s.name));
            }
        }
        for (id, s) in &new {
            if let Some(o) = old.get(id) {
                if o.amount != s.amount {
                    let shown = |m: &Option<crate::costs::Money>| m.as_ref().map_or_else(|| "none".to_string(), |m| format!("{} {}", m.amount, m.currency));
                    lines.push(format!("Funding source {id}: amount {} to {}", shown(&o.amount), shown(&s.amount)));
                }
            } else if let Some(m) = &s.amount {
                lines.push(format!("Funding source {id}: amount {} {}", m.amount, m.currency));
            }
        }
        let money = |m: &Option<crate::costs::Money>| m.as_ref().map_or_else(|| "none".to_string(), |m| format!("{} {}", m.amount, m.currency));
        let old_b: BTreeMap<&str, &EpsBudget> = before.eps_budgets.iter().map(|b| (b.node_id.as_str(), b)).collect();
        let new_b: BTreeMap<&str, &EpsBudget> = self.eps_budgets.iter().map(|b| (b.node_id.as_str(), b)).collect();
        for (id, b) in &new_b {
            match old_b.get(id) {
                None => lines.push(format!("Add EPS budget {id}: original {}, current {}", money(&b.original), money(&b.current))),
                Some(o) if o != b => lines.push(format!("EPS budget {id}: original {} to {}, current {} to {}", money(&o.original), money(&b.original), money(&o.current), money(&b.current))),
                _ => {}
            }
        }
        for id in old_b.keys().filter(|id| !new_b.contains_key(*id)) {
            lines.push(format!("Remove EPS budget {id}"));
        }
        let old_c: BTreeMap<&str, &EnterpriseCalendar> = before.period_calendars.iter().map(|c| (c.id.as_str(), c)).collect();
        let new_c: BTreeMap<&str, &EnterpriseCalendar> = self.period_calendars.iter().map(|c| (c.id.as_str(), c)).collect();
        for (id, c) in &new_c {
            match old_c.get(id) {
                None => lines.push(format!("Add financial calendar {id}: {} with {} period(s)", c.name, c.periods.len())),
                Some(o) if o != c => lines.push(format!("Financial calendar {id}: {} with {} period(s), was {} with {}", c.name, c.periods.len(), o.name, o.periods.len())),
                _ => {}
            }
        }
        for id in old_c.keys().filter(|id| !new_c.contains_key(*id)) {
            lines.push(format!("Remove financial calendar {id}"));
        }
        lines
    }
}

impl Saved {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("A revision is not negative.".into());
        }
        self.dictionary.validate()
    }

    pub fn plan(&self, change: &Change) -> Result<Plan, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "The funding source dictionary is now at revision {}, not {}. Review it again.",
                self.revision, change.expected_revision
));
        }
        change.dictionary.validate()?;
        let lines = change.dictionary.differences(&self.dictionary);
        if lines.is_empty() {
            return Err("The funding source dictionary already holds exactly these sources.".into());
        }
        Ok(Plan { after: Saved { revision: self.revision + 1, dictionary: change.dictionary.clone() }, lines })
    }
}

/// The project's funding sources that name an enterprise source the dictionary does not hold (empty when
/// every reference resolves). Used to refuse a dictionary change that would orphan a project.
pub fn dangling_references(records: &[Record], dictionary: &Dictionary) -> Vec<String> {
    records
.iter()
.filter_map(|r| match r {
            Record::Source { id, enterprise_id: Some(e), .. } if dictionary.get(e).is_none() => {
                Some(format!("source {id} names enterprise source {e}"))
            }
            _ => None,
        })
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, parent: Option<&str>, share: Option<&str>) -> Source {
        Source { id: id.into(), name: id.into(), parent_id: parent.map(Into::into), default_share_percent: share.map(Into::into), amount: None, description: None }
    }

    #[test]
    fn hierarchy_ids_and_shares_are_checked() {
        let ok = Dictionary { sources: vec![s("TOP", None, None), s("GRANT", Some("TOP"), Some("12.5"))], ..Default::default() };
        assert!(ok.validate().is_ok());
        assert!(Dictionary { sources: vec![s("A", Some("B"), None), s("B", Some("A"), None)], ..Default::default() }.validate().is_err());
        assert!(Dictionary { sources: vec![s("A", Some("MISSING"), None)], ..Default::default() }.validate().is_err());
        assert!(Dictionary { sources: vec![s("A", None, None), s("a", None, None)], ..Default::default() }.validate().is_err());
        assert!(Dictionary { sources: vec![s("A", None, Some("100.1"))], ..Default::default() }.validate().is_err());
        assert!(Dictionary { sources: vec![s("bad id", None, None)], ..Default::default() }.validate().is_err());
    }

    #[test]
    fn plan_needs_the_expected_revision_and_a_difference() {
        let saved = Saved::default();
        let one = Dictionary { sources: vec![s("TOP", None, None)], ..Default::default() };
        let plan = saved.plan(&Change { expected_revision: 0, dictionary: one.clone() }).unwrap();
        assert_eq!(plan.after.revision, 1);
        assert_eq!(plan.lines, vec!["Add funding source TOP: TOP".to_string()]);
        assert!(saved.plan(&Change { expected_revision: 1, dictionary: one }).is_err());
        assert!(saved.plan(&Change { expected_revision: 0, dictionary: Dictionary::default() }).is_err());
    }
}

/// One project as the enterprise report reads it (FIN-BUDGET-3).
#[derive(Clone, Debug)]
pub struct ProjectFinance {
    pub project_id: String,
    /// The EPS node the project sits under.
    pub eps_node_id: Option<String>,
    /// The project's current budget (its project-scope budget record).
    pub current_budget: Option<crate::costs::Money>,
    /// (enterprise source ID, amount) of each funding row whose project source names an enterprise source.
    pub funding: Vec<(String, crate::costs::Money)>,
}

/// One EPS node as the enterprise report reads it.
#[derive(Clone, Debug)]
pub struct EpsNode {
    pub id: String,
    pub parent_id: Option<String>,
}

fn signed_difference(a: &str, b: &str) -> Result<String, String> {
    crate::costs::difference(a, b)
}

/// The enterprise budget and funding report (FIN-BUDGET-3, SAM's reading of the standard EPS budget distribution and funding
/// allocation; the standard help names Distributed Current Budget, Undistributed Current Variance and the fund's
/// allocated amount, not an observed capture). For each budgeted EPS node: its current budget, the budget distributed
/// to its children (each child EPS node's current budget, else its own distributed figure, and each child project's
/// current budget) and the undistributed rest, in one currency (a child in another currency is named, not summed).
/// For each enterprise funding source with an amount: the projects' funding that names it and the unallocated rest.
pub fn enterprise_report(dictionary: &Dictionary, nodes: &[EpsNode], projects: &[ProjectFinance]) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let budgets: BTreeMap<&str, &EpsBudget> = dictionary.eps_budgets.iter().map(|b| (b.node_id.as_str(), b)).collect();
    let mut children_by_node: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for node in nodes {
        if let Some(parent) = node.parent_id.as_deref() {
            children_by_node.entry(parent).or_default().push(&node.id);
        }
    }
    let mut projects_by_node: BTreeMap<&str, Vec<&ProjectFinance>> = BTreeMap::new();
    for project in projects {
        if let Some(parent) = project.eps_node_id.as_deref() {
            projects_by_node.entry(parent).or_default().push(project);
        }
    }
    let mut eps_rows = vec![];
    for b in &dictionary.eps_budgets {
        let Some(current) = &b.current else {
            eps_rows.push(json!({"node_id": b.node_id, "original": b.original, "current": null, "notice": "No current budget to distribute"}));
            continue;
        };
        let mut distributed = "0".to_string();
        let mut children = vec![];
        let mut notices = vec![];
        let root = b.node_id.as_str();
        let mut pending = vec![root];
        let mut seen = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(node) {
                return Err(format!("EPS budget hierarchy repeats node {node}"));
            }
            for &child in children_by_node.get(node).into_iter().flatten() {
                match budgets.get(child).and_then(|b| b.current.as_ref()) {
                    Some(m) if m.currency == current.currency => {
                        distributed = crate::costs::sum(&distributed, &m.amount)?;
                        children.push(json!({"eps_node_id": child, "parent_node_id": node, "current": m}));
                    }
                    Some(m) => notices.push(format!("EPS node {child} is budgeted in {}, not {}", m.currency, current.currency)),
                    None => pending.push(child),
                }
            }
            for p in projects_by_node.get(node).into_iter().flatten() {
                match &p.current_budget {
                    Some(m) if m.currency == current.currency => {
                        distributed = crate::costs::sum(&distributed, &m.amount)?;
                        children.push(json!({"project_id": p.project_id, "parent_node_id": node, "current": m}));
                    }
                    Some(m) => notices.push(format!("Project {} is budgeted in {}, not {}", p.project_id, m.currency, current.currency)),
                    None => notices.push(format!("Project {} has no current budget", p.project_id)),
                }
            }
        }
        eps_rows.push(json!({
            "node_id": b.node_id, "original": b.original, "current": current,
            "distributed": distributed, "undistributed": signed_difference(&current.amount, &distributed)?,
            "children": children, "notices": notices,
        }));
    }
    let mut fund_rows = vec![];
    for s in &dictionary.sources {
        let mut by_currency = BTreeMap::<&str, String>::new();
        let mut projects_named = vec![];
        let mut notices = vec![];
        for p in projects {
            for (_, m) in p.funding.iter().filter(|(source, _)| source == &s.id) {
                let total = by_currency.entry(&m.currency).or_insert_with(|| "0".into());
                *total = crate::costs::sum(total, &m.amount)?;
                projects_named.push(json!({"project_id": p.project_id, "amount": m}));
                if let Some(source_total) = &s.amount
                    && source_total.currency != m.currency
                {
                    notices.push(format!("Project {} funds {} in {}, not {}", p.project_id, s.id, m.currency, source_total.currency));
                }
            }
        }
        if s.amount.is_none() && projects_named.is_empty() {
            continue;
        }
        let allocated = match &s.amount {
            Some(total) => Some(by_currency.get(total.currency.as_str()).cloned().unwrap_or_else(|| "0".into())),
            None if by_currency.len() == 1 => by_currency.values().next().cloned(),
            None => None,
        };
        let unallocated = s.amount.as_ref().zip(allocated.as_ref())
.map(|(total, allocated)| signed_difference(&total.amount, allocated)).transpose()?;
        fund_rows.push(json!({"source_id": s.id, "name": s.name, "amount": s.amount, "allocated": allocated,
            "allocated_by_currency": by_currency, "unallocated": unallocated, "projects": projects_named, "notices": notices}));
    }
    Ok(json!({"kind": "sam_enterprise_finance_report_v1", "eps_budgets": eps_rows, "funding_sources": fund_rows}))
}


#[cfg(test)]
#[test]
fn enterprise_report_keeps_currency_groups_and_counts_budgeted_branches_once() {
    use crate::costs::Money;
    let money = |currency: &str, amount: &str| Money { currency: currency.into(), amount: amount.into() };
    let source = Source { id: "F".into(), name: "Funding".into(), parent_id: None, default_share_percent: None, amount: None, description: None };
    let budget = |id: &str, amount| EpsBudget { node_id: id.into(), original: None, current: Some(money("USD", amount)) };
    let dictionary = Dictionary { sources: vec![source], eps_budgets: vec![budget("A", "100"), budget("C", "70")], ..Default::default() };
    let node = |id: &str, parent: Option<&str>| EpsNode { id: id.into(), parent_id: parent.map(str::to_owned) };
    let projects = [
        ProjectFinance { project_id: "ONE".into(), eps_node_id: Some("B".into()), current_budget: Some(money("USD", "40")), funding: vec![("F".into(), money("USD", "3.125"))] },
        ProjectFinance { project_id: "TWO".into(), eps_node_id: Some("C".into()), current_budget: Some(money("USD", "60")), funding: vec![("F".into(), money("CAD", "2"))] },
    ];
    let report = enterprise_report(&dictionary, &[node("A", None), node("B", Some("A")), node("C", Some("B"))], &projects).unwrap();
    assert_eq!(report["eps_budgets"][0]["distributed"], "110");
    assert_eq!(report["eps_budgets"][0]["undistributed"], "-10");
    assert_eq!(report["eps_budgets"][1]["distributed"], "60");
    assert!(report["funding_sources"][0]["allocated"].is_null());
    assert_eq!(report["funding_sources"][0]["allocated_by_currency"]["USD"], "3.125");
    assert_eq!(report["funding_sources"][0]["allocated_by_currency"]["CAD"], "2");
}
