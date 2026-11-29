//! retainedit S-1 refusal of every resource or role change, keeping its purpose: no edit is silently lost on export).
//!
//! Written into the file's own rows (`sam_exchange::source_schedule::merge_records`): a typed resource's name, General
//! fields (Active, contact), overtime factor, parent, calendar, prices and capacities (RSRC / RSRCRATE); a typed role's
//! name and parent and its rates (ROLES / ROLERATE); new resources and roles; added role demands (as before).
//! Refused where it is made, in plain words: removing a resource or role or changing its ID; a resource's type, shift,
//! rate sheet or notes; a resource or role its file holds but SAM did not type (its row has no typing to compare with);
//! rates SAM typed from another number of file rows, or of a shifted or Material resource; every other resource record
//! (qualifications, primary roles, role assignments, materials, curves, shifts).
use crate::Result;
use sam_domain::workspace::{LocalResource, ProjectDocument, ResourceType};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const ROLE: &str = "sam_resource_role_v1";
const ROLE_RATES: &str = "sam_role_rates_v1";
const ROLE_DEMAND: &str = "sam_role_demand_v1";

/// The start of every refusal here.
pub(crate) const NOT_WRITTEN: &str = "On an imported source project this change to its resources or roles is not written back into its XER yet, so nothing was changed";

fn kind(value: &Value) -> &str {
    value.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn json_value<T: serde::Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

/// The retained file's resources and roles: their short names, the resources its assignments use (the ones SAM's typing
/// of the file holds, so the export can compare them), and how many rate rows each has.
struct FileRecords {
    resources: BTreeSet<String>,
    used: BTreeSet<String>,
    roles: BTreeSet<String>,
    resource_rates: BTreeMap<String, usize>,
    role_rates: BTreeMap<String, usize>,
}

fn file_records(doc: &ProjectDocument) -> Result<FileRecords> {
    let source = doc.source_xer.as_ref().ok_or("The project holds no retained source file.")?;
    let encoding = sam_exchange::TextEncoding::parse(&source.encoding)?;
    let parsed = sam_exchange::XerDocument::parse_as_compat_loads_shared(&source.bytes, encoding)?;
    let xer = &parsed.0;
    let column = |table: &str, name: &str| -> Vec<String> {
        let Ok(t) = xer.table(table) else { return Vec::new() };
        let Ok(i) = t.field(name) else { return Vec::new() };
        t.rows.iter().map(|r| r[i].trim().to_owned()).collect()
    };
    let short = |table: &str, id: &str, name: &str| -> BTreeMap<String, String> {
        column(table, id).into_iter().zip(column(table, name)).collect()
    };
    let resources = short("RSRC", "rsrc_id", "rsrc_short_name");
    let roles = short("ROLES", "role_id", "role_short_name");
    let count = |table: &str, owner: &str, names: &BTreeMap<String, String>| -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for id in column(table, owner) {
            if let Some(name) = names.get(&id) {
                *out.entry(name.clone()).or_insert(0) += 1;
            }
        }
        out
    };
    Ok(FileRecords {
        used: column("TASKRSRC", "rsrc_id").iter().filter_map(|id| resources.get(id).cloned()).collect(),
        resource_rates: count("RSRCRATE", "rsrc_id", &resources),
        role_rates: count("ROLERATE", "role_id", &roles),
        resources: resources.into_values().collect(),
        roles: roles.into_values().collect(),
    })
}

/// The RSRCRATE rows the export projects for a resource (resource_export.rs), so they can be laid onto the file's own.
fn rate_rows(resource: &LocalResource) -> usize {
    if let Some(shift) = &resource.shift {
        return shift.rates.len();
    }
    match (&resource.flat_price_per_hour, resource.dated_prices.is_empty()) {
        (Some(_), true) => 1,
        (_, false) => resource.dated_prices.len(),
        (None, true) => usize::from(resource.capacity_units_per_hour.is_some()),
    }
}

fn rates_of(resource: &LocalResource) -> Result<Value> {
    json_value(&(&resource.flat_price_per_hour, &resource.dated_prices, &resource.capacity_units_per_hour, &resource.dated_capacities))
}

/// The resource directory and resource records of an imported project as they were (`directory`, `details`) and as
/// a command leaves them (`after`): refused, with what is not written back, unless the export writes every change.
pub(crate) fn require_written_back(directory: &[LocalResource], details: &[Value], after: &ProjectDocument) -> Result<()> {
    let same_directory = json_value(&directory)? == json_value(&after.resource_directory)?;
    if same_directory && details == after.resource_details.as_slice() {
        return Ok(());
    }
    // Role demands added after the records (retainedit): written as new TASKRSRC rows, as before.
    let appended_demands = after.resource_details.len() >= details.len()
        && after.resource_details[..details.len()] == *details
        && after.resource_details[details.len()..].iter().all(|v| kind(v) == ROLE_DEMAND);
    if same_directory && appended_demands {
        return Ok(());
    }
    let file = file_records(after)?;
    check_directory(directory, &after.resource_directory, &file)?;
    check_details(details, &after.resource_details, &file)
}

fn check_directory(before: &[LocalResource], after: &[LocalResource], file: &FileRecords) -> Result<()> {
    for was in before {
        let Some(now) = after.iter().find(|r| r.id == was.id) else {
            return Err(format!("{NOT_WRITTEN}: removing resource {} or changing its Resource ID.", was.id));
        };
        let was_value = json_value(was)?;
        if json_value(now)? == was_value {
            continue;
        }
        // Only the fields the export writes into the file's own rows may differ.
        let mut probe = now.clone();
        probe.name.clone_from(&was.name);
        probe.contact.clone_from(&was.contact);
        probe.active = was.active;
        probe.overtime_factor.clone_from(&was.overtime_factor);
        probe.parent_id.clone_from(&was.parent_id);
        probe.calendar_id.clone_from(&was.calendar_id);
        probe.flat_price_per_hour.clone_from(&was.flat_price_per_hour);
        probe.dated_prices.clone_from(&was.dated_prices);
        probe.capacity_units_per_hour.clone_from(&was.capacity_units_per_hour);
        probe.dated_capacities.clone_from(&was.dated_capacities);
        if json_value(&probe)? != was_value {
            return Err(format!("{NOT_WRITTEN}: resource {}'s type, shift, rate sheet or notes.", was.id));
        }
        if file.resources.contains(&was.id) && !file.used.contains(&was.id) {
            return Err(format!(
                "{NOT_WRITTEN}: resource {} is in its file but no assignment of the file uses it, so SAM holds no typing of its row to write the change into.",
                was.id
));
        }
        if rates_of(was)? != rates_of(now)? {
            if was.shift.is_some() || now.shift.is_some() || was.resource_type == ResourceType::Material {
                return Err(format!("{NOT_WRITTEN}: the rates of resource {}, a shifted or Material resource.", was.id));
            }
            let in_file = file.resource_rates.get(&was.id).copied().unwrap_or(0);
            if file.resources.contains(&was.id) && rate_rows(was) != in_file {
                return Err(format!(
                    "{NOT_WRITTEN}: resource {}'s rates were typed from its file's {in_file} rate rows as {} rows, so a change cannot be laid onto them.",
                    was.id, rate_rows(was)
));
            }
        }
    }
    for now in after {
        if !before.iter().any(|r| r.id == now.id) && file.resources.contains(&now.id) {
            return Err(format!(
                "{NOT_WRITTEN}: resource {} is in its file but not typed in the project; assign it first, so its row is typed.",
                now.id
));
        }
    }
    Ok(())
}

fn check_details(before: &[Value], after: &[Value], file: &FileRecords) -> Result<()> {
    let others = |records: &[Value]| -> Vec<Value> {
        records.iter().filter(|v| !matches!(kind(v), ROLE | ROLE_RATES | ROLE_DEMAND)).cloned().collect()
    };
    if others(before) != others(after) {
        return Err(format!("{NOT_WRITTEN}: of the resource records only a role's name, parent and rates, new roles and added role demands are written back so far."));
    }
    let demands = |records: &[Value]| -> Vec<Value> { records.iter().filter(|v| kind(v) == ROLE_DEMAND).cloned().collect() };
    let (demands_before, demands_after) = (demands(before), demands(after));
    if demands_after.len() < demands_before.len() || demands_after[..demands_before.len()] != demands_before[..] {
        return Err(format!("{NOT_WRITTEN}: changing or removing a role demand of the file."));
    }
    let by = |records: &[Value], wanted: &str, key: &str| -> BTreeMap<String, Value> {
        records.iter()
.filter(|v| kind(v) == wanted)
.map(|v| (v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned(), v.clone()))
.collect()
    };
    let (roles_before, roles_after) = (by(before, ROLE, "id"), by(after, ROLE, "id"));
    let strip = |value: &Value| -> Value {
        let mut value = value.clone();
        if let Some(object) = value.as_object_mut() {
            object.remove("name");
            object.remove("parent_id");
        }
        value
    };
    for (id, was) in &roles_before {
        match roles_after.get(id) {
            None => return Err(format!("{NOT_WRITTEN}: removing role {id} or changing its Role ID.")),
            Some(now) if strip(now) != strip(was) => return Err(format!("{NOT_WRITTEN}: role {id}'s records other than its name and parent.")),
            Some(_) => {}
        }
    }
    for id in roles_after.keys() {
        if !roles_before.contains_key(id) && file.roles.contains(id) {
            return Err(format!("{NOT_WRITTEN}: role {id} is in its file but not typed in the project."));
        }
    }
    let (rates_before, rates_after) = (by(before, ROLE_RATES, "role_id"), by(after, ROLE_RATES, "role_id"));
    let typed_rows = |value: &Value| value.get("rates").and_then(Value::as_array).map_or(0, Vec::len);
    for (id, was) in &rates_before {
        if rates_after.get(id) == Some(was) {
            continue;
        }
        let in_file = file.role_rates.get(id).copied().unwrap_or(0);
        if file.roles.contains(id) && typed_rows(was) != in_file {
            return Err(format!(
                "{NOT_WRITTEN}: role {id}'s rates were typed from its file's {in_file} rate rows as {} rows, so a change cannot be laid onto them.",
                typed_rows(was)
));
        }
    }
    for id in rates_after.keys() {
        if !rates_before.contains_key(id) && file.role_rates.get(id).copied().unwrap_or(0) > 0 {
            return Err(format!("{NOT_WRITTEN}: role {id}'s rates are in its file but were not typed."));
        }
    }
    Ok(())
}
