//! SAM access items and what a reader may see (ADMINISTRATION-002 part 2, SAM-only; not the standard security model).
//!
//! A security profile (apps/server) holds, next to its privileges, four access items. A grant may also name
//! resource access roots. This module is the pure part: the items, the roots, and `redact_value`, which removes
//! from any JSON the server is about to send what the reader's items and roots do not allow. It is applied to
//! every project response of the shared server (apps/server/src/visibility.rs), so a Preview or a read carries
//! the same redaction. SAM has no resource hierarchy, so a root is one resource ID of the project, not a branch.
use serde_json::{Map, Value};
use std::collections::BTreeSet;

pub const SCOPE: &str = "SAM access items on the shared server: see costs, see proficiency, see resources and edit secure codes, with per-grant resource access roots. A reader without see costs gets no prices, costs, expenses or finance; without see proficiency no resource proficiency or role-assignment minimums; without see resources no resource directory, assignments or resource detail records; with roots, only the named resources. SAM-only: no compatibility claim, no resource hierarchy (a root is one resource ID), and no per-field privileges beyond these items.";

/// Resource detail and assignment record kinds (the `kind` field) that the items govern.
pub const PROFICIENCY_KINDS: [&str; 2] = ["sam_resource_proficiency_v1", "sam_resource_role_assignment_v1"];
pub const ROLE_RATE_KIND: &str = "sam_role_rates_v1";
pub const CODE_ASSIGNMENT_KIND: &str = "sam_structure_code_assignment_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessItem {
    SeeCosts,
    SeeProficiency,
    SeeResources,
    EditSecureCodes,
    /// Post comments in an activity's Discussion (ACTIVITIES-020, SAM-only).
    PostComments,
}

impl AccessItem {
    pub const ALL: [AccessItem; 5] = [Self::SeeCosts, Self::SeeProficiency, Self::SeeResources, Self::EditSecureCodes, Self::PostComments];

    pub fn id(self) -> &'static str {
        match self {
            Self::SeeCosts => "see_costs",
            Self::SeeProficiency => "see_proficiency",
            Self::SeeResources => "see_resources",
            Self::EditSecureCodes => "edit_secure_codes",
            Self::PostComments => "post_comments",
        }
    }

    /// Plain words that finish "does not include the privilege to...".
    pub fn label(self) -> &'static str {
        match self {
            Self::SeeCosts => "see prices, costs, expenses and finance",
            Self::SeeProficiency => "see resource proficiency and role-assignment minimums",
            Self::SeeResources => "see resources, their assignments and details",
            Self::EditSecureCodes => "assign, edit or remove the values of secure code types",
            Self::PostComments => "post comments in an activity's Discussion",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.id() == id)
    }
}

/// Which resources a grant may see and write: every resource, or only those named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceRoots {
    All,
    Only(BTreeSet<String>),
}

impl ResourceRoots {
    /// `None` and an empty list both mean every resource.
    pub fn from_list(list: Option<Vec<String>>) -> Self {
        match list {
            Some(ids) if !ids.is_empty() => Self::Only(ids.into_iter().collect()),
            _ => Self::All,
        }
    }

    pub fn allows(&self, resource_id: &str) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => ids.contains(resource_id),
        }
    }

    pub fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }

    fn intersect(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::All, x) | (x, Self::All) => x.clone(),
            (Self::Only(a), Self::Only(b)) => Self::Only(a.intersection(b).cloned().collect()),
        }
    }
}

/// What one reader may see of one project (or, for a group of projects, the least any of their grants allows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visibility {
    pub costs: bool,
    pub proficiency: bool,
    pub resources: bool,
    pub roots: ResourceRoots,
}

impl Visibility {
    pub fn full() -> Self {
        Self { costs: true, proficiency: true, resources: true, roots: ResourceRoots::All }
    }

    pub fn from_items(items: &BTreeSet<AccessItem>, roots: ResourceRoots) -> Self {
        Self {
            costs: items.contains(&AccessItem::SeeCosts),
            proficiency: items.contains(&AccessItem::SeeProficiency),
            resources: items.contains(&AccessItem::SeeResources),
            roots,
        }
    }

    pub fn is_full(&self) -> bool {
        *self == Self::full()
    }

    /// The least of two visibilities (used for a response that spans several projects).
    pub fn intersect(&self, other: &Self) -> Self {
        Self {
            costs: self.costs && other.costs,
            proficiency: self.proficiency && other.proficiency,
            resources: self.resources && other.resources,
            roots: self.roots.intersect(&other.roots),
        }
    }

    pub fn allows_resource(&self, resource_id: &str) -> bool {
        self.resources && self.roots.allows(resource_id)
    }
}

/// Top-level project document keys that hold only costs.
const COST_DOCUMENT_KEYS: [&str; 5] = ["finance", "resource_cost_accounts", "cost_accounts", "activity_expenses", "assignment_pricing"];
/// Keys named exactly that hold a price or an actual cost wherever they appear.
const COST_KEYS: [&str; 8] = ["flat_price_per_hour", "dated_prices", "price_per_base_unit", "actual_cost", "role_rates", "pricing", "overtime_factor", "mspdi_rates"];

fn is_document(map: &Map<String, Value>) -> bool {
    map.contains_key("input") && map.contains_key("settings") && map.contains_key("activity_names")
}

/// A key whose name says it carries money. Booleans (switches such as a recalculation flag) stay.
fn money_key(key: &str, value: &Value) -> bool {
    is_money(value) || (!value.is_boolean() && (COST_KEYS.contains(&key) || key.contains("cost") || key.contains("price") || key.contains("expense")))
}

/// An amount with its currency, whatever it is called where it stands.
fn is_money(value: &Value) -> bool {
    value.as_object().is_some_and(|map| map.len() == 2 && map.contains_key("currency") && map.contains_key("amount"))
}

/// A record that only says something about a cost: a threshold on one, what a check found with it, an issue made for it, or
/// the removal of such a threshold.
fn about_costs(row: &Value) -> bool {
    let on_cost = |value: Option<&Value>| value.and_then(Value::as_str).and_then(|name| crate::thresholds::Parameter::parse(name).ok()).is_some_and(|parameter| parameter.needs_cost());
    on_cost(row.get("parameter")) || on_cost(row.get("threshold_parameter")) || on_cost(row.pointer("/tracking/threshold_parameter"))
        || row.get("records").and_then(Value::as_array).is_some_and(|held| held.iter().any(|one| one.get("record").is_some_and(about_costs)))
}

/// Whether a record speaks of costs anywhere in it. For records that hold values of any field side by side, before and after.
fn mentions_costs(value: &Value) -> bool {
    match value {
        Value::String(text) => ["cost", "price", "expense"].iter().any(|word| text.to_ascii_lowercase().contains(word)),
        Value::Array(rows) => rows.iter().any(mentions_costs),
        Value::Object(map) => is_money(value) || map.iter().any(|(key, inner)| money_key(key, inner) || mentions_costs(inner)),
        _ => false,
    }
}

fn row_visible(row: &Value, visibility: &Visibility) -> bool {
    let Some(map) = row.as_object() else { return true };
    let kind = map.get("kind").and_then(Value::as_str).unwrap_or_default();
    if !visibility.proficiency && PROFICIENCY_KINDS.contains(&kind) {
        return false;
    }
    if !visibility.costs && (kind == ROLE_RATE_KIND || crate::udf::COST_VALUE_KINDS.contains(&kind) || is_money(row) || about_costs(row)) {
        return false;
    }
    if let Some(resource) = map.get("resource_id").and_then(Value::as_str) && !visibility.allows_resource(resource) {
        return false;
    }
    if kind == CODE_ASSIGNMENT_KIND && map.get("subject").and_then(Value::as_str) == Some("resource") {
        let subject_id = map.get("subject_id").and_then(Value::as_str).unwrap_or_default();
        if !visibility.allows_resource(subject_id) {
            return false;
        }
    }
    true
}

/// Remove from `value` (any response JSON) what `visibility` does not allow. A full visibility changes nothing.
/// Returns how many rows and keys were removed, so a caller can say that a response was redacted.
pub fn redact_value(value: &mut Value, visibility: &Visibility) -> usize {
    if visibility.is_full() {
        return 0;
    }
    let mut removed = 0;
    walk(value, visibility, false, &mut removed);
    removed
}

fn walk(value: &mut Value, visibility: &Visibility, in_settings: bool, removed: &mut usize) {
    match value {
        Value::Array(rows) => {
            let before = rows.len();
            rows.retain(|row| row_visible(row, visibility));
            *removed += before - rows.len();
            for row in rows.iter_mut() {
                walk(row, visibility, in_settings, removed);
            }
        }
        Value::Object(map) => {
            let document = is_document(map);
            if !visibility.costs {
                // A rate row of a shifted resource also says how much of the resource there is, and is not one without a price.
                let shift_rate = map.contains_key("period_start") && map.contains_key("price_per_hour");
                if shift_rate && let Some(amount) = map.get_mut("price_per_hour").and_then(|price| price.get_mut("amount")) { *amount = Value::String("0".into()); }
                let doomed: Vec<String> = map.iter()
.filter(|(key, child)| !(shift_rate && key.as_str() == "price_per_hour") && {
                        (document && COST_DOCUMENT_KEYS.contains(&key.as_str()))
                            || (!in_settings && !document && money_key(key, child))
                            || (document && COST_KEYS.contains(&key.as_str()))
                    })
.map(|(key, _)| key.clone())
.collect();
                for key in doomed {
                    map.remove(&key);
                    *removed += 1;
                }
                if document {
                    *removed += strip_cost_udf_values(map) + strip_cost_records(map);
                }
                // What a merged reflection changed, field by field, beside the project as it was.
                if map.contains_key("before_document") && let Some(Value::Array(rows)) = map.get_mut("rows") {
                    let before = rows.len();
                    rows.retain(|row| !mentions_costs(row));
                    *removed += before - rows.len();
                }
            }
            if let Some(Value::Array(directory)) = map.get_mut("resource_directory") {
                let before = directory.len();
                directory.retain(|row| row.get("id").and_then(Value::as_str).is_some_and(|id| visibility.allows_resource(id)));
                *removed += before - directory.len();
            }
            for (key, child) in map.iter_mut() {
                walk(child, visibility, in_settings || key == "settings", removed);
            }
        }
        _ => {}
    }
}

/// Project, WBS and resource field values live in generic records, so a Cost value is found through
/// its field definition: remove every value of a Cost field (also those held by the undo record).
fn strip_cost_udf_values(document: &mut Map<String, Value>) -> usize {
    use crate::subject_udf::{DEFINITION_KIND, UNDO_KIND, VALUE_KIND};
    let Some(Value::Array(rows)) = document.get_mut("subject_udfs") else { return 0 };
    let text = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let mut cost_fields: BTreeSet<(String, String)> = BTreeSet::new();
    let mut collect = |rows: &[Value]| {
        for row in rows {
            if text(row, "kind") == DEFINITION_KIND && text(row, "data_type") == "cost" {
                cost_fields.insert((text(row, "subject"), text(row, "id")));
            }
        }
    };
    collect(&rows[..]);
    for row in rows.iter() {
        if let Some(Value::Array(before)) = row.get("before") {
            collect(before);
        }
    }
    if cost_fields.is_empty() {
        return 0;
    }
    let is_cost_value = |row: &Value| text(row, "kind") == VALUE_KIND && cost_fields.contains(&(text(row, "subject"), text(row, "field_id")));
    let mut removed = 0;
    let before_len = rows.len();
    rows.retain(|row| !is_cost_value(row));
    removed += before_len - rows.len();
    for row in rows.iter_mut() {
        if text(row, "kind") == UNDO_KIND && let Some(Value::Array(before)) = row.get_mut("before") {
            let n = before.len();
            before.retain(|r| !is_cost_value(r));
            removed += n - before.len();
        }
    }
    removed
}

/// Thresholds on a cost with the issues they made, and the global changes (with what they replaced) that touch one. An issue
/// goes together with every record that names it, so what is left still fits together.
fn strip_cost_records(document: &mut Map<String, Value>) -> usize {
    let text = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let issues: BTreeSet<String> = ["thresholds", "project_issues"].iter().flat_map(|list| document.get(*list).and_then(Value::as_array).into_iter().flatten()
.filter(|row| about_costs(row)).map(move |row| text(row, if *list == "thresholds" { "issue_id" } else { "id" }))).filter(|id| !id.is_empty()).collect();
    let mut removed = 0;
    let mut keep = |list: &str, stays: &dyn Fn(&Value) -> bool| if let Some(Value::Array(rows)) = document.get_mut(list) {
        let before = rows.len();
        rows.retain(stays);
        removed += before - rows.len();
    };
    keep("thresholds", &|row| !about_costs(row) && !issues.contains(&text(row, "issue_id")));
    keep("project_issues", &|row| !about_costs(row) && !issues.contains(&text(row, "id")));
    keep("global_changes", &|row| !mentions_costs(row));
    // An issue from a file does not say what its limits measure, so they may be amounts.
    for issue in document.get_mut("project_issues").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(Value::Object(tracking)) = issue.get_mut("tracking") && !tracking.contains_key("threshold_parameter") {
            for key in ["lower_value", "upper_value", "actual_value"] { removed += usize::from(tracking.remove(key).is_some()); }
        }
    }
    removed
}

/// A resource access list is valid when it holds only well-formed resource IDs, once each.
pub fn validate_roots(ids: &[String]) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if id.is_empty() || id.trim() != id || id.chars().count() > 64 || id.chars().any(char::is_control) {
            return Err(format!("{id:?} is not a resource ID: use 1 to 64 characters with no surrounding spaces."));
        }
        if !seen.insert(id) {
            return Err(format!("The resource {id} is listed twice."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({"project": {"revision": 3, "state": {"document": {
            "schema_version": 1, "name": "P", "input": {"activities": []}, "settings": {"recalculate_assignment_costs": true},
            "activity_names": {},
            "finance": [{"kind": "x"}],
            "cost_accounts": [{"id": "A"}],
            "resource_directory": [
                {"id": "R1", "name": "Ann", "flat_price_per_hour": {"amount": "10.00", "currency": "USD"}, "dated_prices": [1]},
                {"id": "R2", "name": "Bob"}],
            "resource_details": [
                {"kind": "sam_resource_proficiency_v1", "resource_id": "R1", "role_id": "L", "proficiency": "expert"},
                {"kind": "sam_role_rates_v1", "role_id": "L", "rates": []},
                {"kind": "sam_resource_role_v1", "id": "L", "name": "Lead"},
                {"kind": "sam_resource_role_assignment_v1", "activity_id": "A1", "role_id": "L", "resource_id": "R2", "minimum_proficiency": "proficient"},
                {"kind": "sam_resource_assignment_v1", "resource_id": "R1", "actual_cost": {"amount": "5.00", "currency": "USD"}, "planned_units_hours": "8"}],
            "structure_codes": [
                {"kind": "sam_structure_code_assignment_v1", "subject": "resource", "subject_id": "R1", "code_id": "C", "value_id": "V"},
                {"kind": "sam_structure_code_assignment_v1", "subject": "project", "subject_id": "P", "code_id": "C", "value_id": "V"}]}}}})
    }

    fn items(list: &[AccessItem]) -> BTreeSet<AccessItem> {
        list.iter().copied().collect()
    }

    #[test]
    fn item_ids_round_trip() {
        for item in AccessItem::ALL {
            assert_eq!(AccessItem::parse(item.id()), Some(item));
            assert!(!item.label().is_empty());
        }
        assert_eq!(AccessItem::parse("view"), None);
    }

    #[test]
    fn full_visibility_changes_nothing() {
        let mut value = sample();
        assert_eq!(redact_value(&mut value, &Visibility::full()), 0);
        assert_eq!(value, sample());
    }

    #[test]
    fn records_about_costs_go_with_everything_that_names_them() {
        let mut value = json!({"document": {
            "input": {}, "settings": {}, "activity_names": {},
            "assignment_pricing": {"on_schedule": true, "frozen": {"7": ["41.41", "0", "0", "9.25", "8", "8", "0"]}},
            "thresholds": [
                {"kind": "t", "id": "T1", "parameter": "total_float_hours", "lower": "0"},
                {"kind": "t", "id": "T2", "parameter": "cost_variance", "lower": "-4242.00"},
                {"kind": "g", "issue_id": "I1", "threshold_id": "T1", "parameter": "total_float_hours"},
                {"kind": "g", "issue_id": "I2", "threshold_id": "T2", "parameter": "cost_variance", "value_hours": "-5151"},
                {"kind": "r", "sequence": 3, "records": [{"position": 0, "record": {"parameter": "accounting_variance", "upper": "6161"}}], "issues": []}],
            "project_issues": [{"id": "I1", "title": "Float"}, {"id": "I2", "title": "Cost variance of -5151"}, {"id": "I3", "tracking": {"threshold_parameter": "variance_at_completion", "actual_value": "7171"}}, {"id": "I4", "tracking": {"wbs_id": "W", "actual_value": "2121"}}],
            "global_changes": [{"kind": "rule", "id": "G1", "then": [{"field": "name", "value": "x"}]}, {"kind": "applied", "rows": [{"changes": [{"field": "actual_cost", "before": "8181", "after": "9191"}]}]}],
            "note": [["paid", {"currency": "CAD", "amount": "3131"}]]}});
        let sees = Visibility { costs: false, ..Visibility::full() };
        redact_value(&mut value, &sees);
        let text = value.to_string();
        for hidden in ["41.41", "9.25", "4242", "5151", "6161", "7171", "8181", "9191", "3131", "2121", "T2", "I2", "I3"] { assert!(!text.contains(hidden), "{hidden}: {text}"); }
        for kept in ["T1", "I1", "I4", "G1"] { assert!(text.contains(kept), "{kept}: {text}"); }
    }

    #[test]
    fn a_resource_with_shift_rates_or_rate_sheets_stays_one_without_its_prices() {
        let mut value = json!([
            {"id": "R1", "name": "Crew", "resource_type": "labor", "shift": {"shift_id": "S", "rates": [{"effective": "2027-01-04 08:00", "period_start": 8, "price_per_hour": {"currency": "CAD", "amount": "4141.5"}, "other_prices": [{"currency": "CAD", "amount": "5252"}], "max_units_per_hour": "3"}]}},
            {"id": "R2", "name": "Crane", "resource_type": "nonlabor", "mspdi_rates": {"currency": "CAD", "standard": "6363", "rows": []}}]);
        redact_value(&mut value, &Visibility { costs: false, ..Visibility::full() });
        let text = value.to_string();
        for hidden in ["4141", "5252", "6363"] { assert!(!text.contains(hidden), "{hidden}: {text}"); }
        let resources: Vec<crate::workspace::LocalResource> = serde_json::from_value(value).unwrap();
        assert_eq!(resources[0].shift.as_ref().unwrap().rates[0].max_units_per_hour.as_deref(), Some("3"));
    }

    #[test]
    fn without_see_costs_no_price_cost_expense_or_finance_remains() {
        let mut value = sample();
        let visibility = Visibility::from_items(&items(&[AccessItem::SeeProficiency, AccessItem::SeeResources]), ResourceRoots::All);
        assert!(redact_value(&mut value, &visibility) > 0);
        let text = value.to_string();
        for needle in ["flat_price_per_hour", "dated_prices", "actual_cost", "finance", "cost_accounts", "sam_role_rates_v1", "10.00", "5.00"] {
            assert!(!text.contains(needle), "{needle} still present: {text}");
        }
        assert!(text.contains("recalculate_assignment_costs"), "a settings switch is not a cost");
        assert!(text.contains("Ann") && text.contains("sam_resource_proficiency_v1"));
    }

    #[test]
    fn without_see_proficiency_proficiency_and_minimums_go() {
        let mut value = sample();
        let visibility = Visibility::from_items(&items(&[AccessItem::SeeCosts, AccessItem::SeeResources]), ResourceRoots::All);
        redact_value(&mut value, &visibility);
        let text = value.to_string();
        assert!(!text.contains("sam_resource_proficiency_v1") && !text.contains("sam_resource_role_assignment_v1"));
        assert!(text.contains("10.00") && text.contains("sam_role_rates_v1"));
    }

    #[test]
    fn without_see_resources_no_resource_row_or_resource_code_remains() {
        let mut value = sample();
        let visibility = Visibility::from_items(&items(&[AccessItem::SeeCosts, AccessItem::SeeProficiency]), ResourceRoots::All);
        redact_value(&mut value, &visibility);
        let document = &value["project"]["state"]["document"];
        assert_eq!(document["resource_directory"].as_array().unwrap().len(), 0);
        let details = document["resource_details"].as_array().unwrap();
        assert!(details.iter().all(|row| row.get("resource_id").is_none()));
        assert_eq!(document["structure_codes"].as_array().unwrap().len(), 1, "the project code assignment stays");
    }

    #[test]
    fn roots_keep_only_the_named_resources() {
        let mut value = sample();
        let visibility = Visibility::from_items(&items(&[AccessItem::SeeCosts, AccessItem::SeeProficiency, AccessItem::SeeResources]),
            ResourceRoots::from_list(Some(vec!["R2".into()])));
        redact_value(&mut value, &visibility);
        let document = &value["project"]["state"]["document"];
        let directory = document["resource_directory"].as_array().unwrap();
        assert_eq!(directory.len(), 1);
        assert_eq!(directory[0]["id"], "R2");
        assert!(!value.to_string().contains("\"R1\""), "{value}");
    }

    #[test]
    fn group_visibility_is_the_least_of_its_grants() {
        let a = Visibility { costs: true, proficiency: false, resources: true, roots: ResourceRoots::All };
        let b = Visibility { costs: false, proficiency: true, resources: true, roots: ResourceRoots::from_list(Some(vec!["R1".into(), "R2".into()])) };
        let c = Visibility { costs: true, proficiency: true, resources: true, roots: ResourceRoots::from_list(Some(vec!["R2".into(), "R3".into()])) };
        let least = a.intersect(&b).intersect(&c);
        assert!(!least.costs && !least.proficiency && least.resources);
        assert_eq!(least.roots, ResourceRoots::Only(["R2".to_string()].into_iter().collect()));
        assert!(Visibility::full().intersect(&Visibility::full()).is_full());
    }

    #[test]
    fn a_reader_without_see_costs_gets_no_cost_field_values() {
        let mut value = serde_json::json!({"project": {"state": {"document": {
            "input": {}, "settings": {}, "activity_names": {},
            "activity_udf_values": [
                {"kind": "sam_activity_udf_cost_v1", "activity_id": "A", "field_id": "C", "value": "12.50"},
                {"kind": "sam_activity_udf_start_date_v1", "activity_id": "A", "field_id": "D", "value": "2027-03-01 08:00"}],
            "subject_udfs": [
                {"kind": "sam_udf_definition_v1", "subject": "project", "id": "BUD", "name": "Budget", "data_type": "cost"},
                {"kind": "sam_udf_definition_v1", "subject": "project", "id": "NOTE", "name": "Note", "data_type": "text"},
                {"kind": "sam_udf_value_v1", "subject": "project", "subject_id": "P", "field_id": "BUD", "value": "9.00"},
                {"kind": "sam_udf_value_v1", "subject": "project", "subject_id": "P", "field_id": "NOTE", "value": "hello"},
                {"kind": "sam_udf_undo_v1", "after_sha256": "0", "revision": 2, "before": [
                    {"kind": "sam_udf_definition_v1", "subject": "project", "id": "BUD", "name": "Budget", "data_type": "cost"},
                    {"kind": "sam_udf_value_v1", "subject": "project", "subject_id": "P", "field_id": "BUD", "value": "7.00"}]}]}}}});
        let visibility = Visibility::from_items(&items(&[AccessItem::SeeProficiency, AccessItem::SeeResources]), ResourceRoots::All);
        redact_value(&mut value, &visibility);
        let text = value.to_string();
        assert!(!text.contains("12.50") && !text.contains("9.00") && !text.contains("7.00"), "{text}");
        assert!(text.contains("hello") && text.contains("2027-03-01 08:00") && text.contains("Budget"), "{text}");
        let mut full = serde_json::json!({"a": 1});
        assert_eq!(redact_value(&mut full, &Visibility::full()), 0);
    }

    #[test]
    fn root_lists_are_validated() {
        assert!(validate_roots(&["R1".into(), "R2".into()]).is_ok());
        assert!(validate_roots(&["R1".into(), "R1".into()]).is_err());
        assert!(validate_roots(&[" R1".into()]).is_err());
        assert!(validate_roots(&["".into()]).is_err());
        assert_eq!(ResourceRoots::from_list(Some(vec![])), ResourceRoots::All);
    }
}
